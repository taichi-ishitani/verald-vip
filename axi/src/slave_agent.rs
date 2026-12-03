//! The slave agent: its driver, sequencer and agent, as tvip's slave
//! driver (its write and read sub-drivers in one), sequencer and agent.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, VecDeque};
use std::convert::Infallible;

use verald::prelude::*;
use verald::random::{urandom, urandom_range};
use verald::tb::runtime::{fork_scope, run_with_reset};
use verald_vip_common::{DelayConfig, Memory, resize};

use crate::axi_if;
use crate::axi_pkg::{self, Response};
use crate::channel::{AcceptDrive, ResponseDrive, channel};
use crate::config::{Config, Context, Ordering};
use crate::monitor::Monitor;
use crate::transaction::{Transaction, TransactionHandle, burst_bytes, request_ended};

#[clocking]
struct AwCb {
    #[clock]
    aclk: Clock,
    #[modport]
    axi: axi_if::SlaveAw,
}

#[clocking]
struct WCb {
    #[clock]
    aclk: Clock,
    #[modport]
    axi: axi_if::SlaveW,
}

#[clocking]
struct BCb {
    #[clock]
    aclk: Clock,
    #[modport(init(bvalid = false))]
    axi: axi_if::SlaveB,
}

#[clocking]
struct ArCb {
    #[clock]
    aclk: Clock,
    #[modport]
    axi: axi_if::SlaveAr,
}

#[clocking]
struct RCb {
    #[clock]
    aclk: Clock,
    #[modport(init(rvalid = false))]
    axi: axi_if::SlaveR,
}

channel!(AwCb, WCb, BCb, ArCb, RCb);

/// `AcceptDrive` for a slave's clocking block over a request channel.
macro_rules! accept_drive {
    ($cb:ty, $valid:ident, $ready:ident, $default:ident, $delay:ident) => {
        impl AcceptDrive for $cb {
            async fn wait_valid(&mut self) {
                tick_until!(self.axi.$valid);
            }

            fn set_ready(&mut self, ready: bool) {
                self.axi.$ready = ready;
            }

            fn default_ready(config: &Config) -> bool {
                config.$default.get()
            }

            fn ready_delay(config: &Config) -> DelayConfig {
                config.$delay.get()
            }
        }
    };
}

accept_drive!(AwCb, awvalid, awready, default_awready, awready_delay);
accept_drive!(WCb, wvalid, wready, default_wready, wready_delay);
accept_drive!(ArCb, arvalid, arready, default_arready, arready_delay);

impl ResponseDrive for BCb {
    fn drive_beat(&mut self, beat: Option<(&Transaction, usize)>, _config: &Config) {
        let b = &mut self.axi;
        b.bvalid = beat.is_some();
        if let Some((item, _)) = beat {
            b.bid = resize(&item.id, axi_pkg::ID_WIDTH);
            b.bresp = item.response.first().copied().unwrap_or(Response::Okay);
        }
        self.drive();
    }

    async fn wait_ready(&mut self) {
        tick_until!(self.axi.bready);
    }
}

impl ResponseDrive for RCb {
    fn drive_beat(&mut self, beat: Option<(&Transaction, usize)>, _config: &Config) {
        let r = &mut self.axi;
        r.rvalid = beat.is_some();
        if let Some((item, beat)) = beat {
            r.rid = resize(&item.id, axi_pkg::ID_WIDTH);
            r.rresp = item.response.get(beat).copied().unwrap_or(Response::Okay);
            if let Some(data) = item.data.get(beat) {
                r.rdata = resize(data, axi_pkg::DATA_WIDTH);
            }
            r.rlast = beat + 1 == usize::from(item.burst_length);
        }
        self.drive();
    }

    async fn wait_ready(&mut self) {
        tick_until!(self.axi.rready);
    }
}

/// The ready delays of a request channel, in the order its requests came:
/// a valid seen before its item's delay is here draws one from the
/// configuration, and that item's delay is skipped when it comes (tvip's
/// `preceded_ready_count`).
#[derive(Default)]
struct ReadyDelays {
    delays: RefCell<VecDeque<u32>>,
    preceded: Cell<usize>,
}

impl ReadyDelays {
    fn push(&self, delay: u32) {
        self.delays.borrow_mut().push_back(delay);
    }

    fn next(&self, config: impl FnOnce() -> DelayConfig) -> u32 {
        let mut delays = self.delays.borrow_mut();
        while self.preceded.get() > 0 && delays.pop_front().is_some() {
            self.preceded.set(self.preceded.get() - 1);
        }
        delays.pop_front().unwrap_or_else(|| {
            self.preceded.set(self.preceded.get() + 1);
            config().pick()
        })
    }

    fn clear(&self) {
        self.delays.borrow_mut().clear();
        self.preceded.set(0);
    }
}

/// An access's items between the driver's threads: those taken, waiting
/// for their start delays, and those whose responses may start, with the
/// queue they go in (their ID, or one queue in order).
#[derive(Default)]
struct Side {
    taken: Fifo<TransactionHandle>,
    started: Fifo<(u32, TransactionHandle)>,
}

impl Side {
    fn clear(&self) {
        self.taken.clear();
        self.started.clear();
    }
}

/// What the driver's threads share.
#[derive(Default)]
struct Queues {
    aw_ready: ReadyDelays,
    w_ready: ReadyDelays,
    ar_ready: ReadyDelays,
    write: Side,
    read: Side,
}

impl Queues {
    fn clear(&self) {
        self.aw_ready.clear();
        self.w_ready.clear();
        self.ar_ready.clear();
        self.write.clear();
        self.read.clear();
    }
}

/// Answers the requests its sequence sends back (the monitor's items,
/// their responses randomized in place), each channel in a thread of its
/// own: it accepts the requests with the items' ready delays, starts each
/// response its start delay after its request ends, and drives the
/// responses in the configuration's order, outstanding and interleaved as
/// it allows. The items' events are the monitor's, which watches the same
/// bus: the driver triggers none.
#[component(driver)]
pub struct SlaveDriver {
    #[context]
    context: Context,
    #[seq_item_port]
    port: SeqItemPort<TransactionHandle>,
    areset: Reset,
    aclk: Clock,
    aw: AwCb,
    w: WCb,
    b: BCb,
    ar: ArCb,
    r: RCb,
    queues: Queues,
}

#[component(driver)]
impl Component for SlaveDriver {
    type Context = Context;

    fn build(scope: &Scope, context: Context) -> Result<Self, TestError> {
        let path = context.config().driver_if;
        let aclk = format!("{path}.aclk");
        let aclk = Some(aclk.as_str());
        let axi = Some(path);
        let aw: AwCb = scope.clocking_with(AwCbPaths {
            aclk,
            axi,
            ..Default::default()
        })?;
        Ok(SlaveDriver {
            port: SeqItemPort::new(),
            areset: scope.reset(&format!("{path}.areset"))?,
            aclk: aw.aclk,
            aw,
            w: scope.clocking_with(WCbPaths {
                aclk,
                axi,
                ..Default::default()
            })?,
            b: scope.clocking_with(BCbPaths {
                aclk,
                axi,
                ..Default::default()
            })?,
            ar: scope.clocking_with(ArCbPaths {
                aclk,
                axi,
                ..Default::default()
            })?,
            r: scope.clocking_with(RCbPaths {
                aclk,
                axi,
                ..Default::default()
            })?,
            queues: Queues::default(),
            context,
        })
    }

    async fn run(&mut self, _run_context: &mut RunContext) -> Result<(), TestError> {
        let areset = self.areset;
        let never: Result<Infallible, TestError> =
            run_with_reset(areset, self, SlaveDriver::reset, async |d| {
                let config = d.context.config();
                let q = &d.queues;
                let aclk = d.aclk;
                fork_scope(async |scope| {
                    scope.fork(receive_thread(&d.port, q));
                    scope.fork(ready_thread(&mut d.aw, &q.aw_ready, config));
                    scope.fork(ready_thread(&mut d.w, &q.w_ready, config));
                    scope.fork(ready_thread(&mut d.ar, &q.ar_ready, config));
                    scope.fork(start_delay_thread(aclk, &q.write, config));
                    scope.fork(start_delay_thread(aclk, &q.read, config));
                    scope.fork(response_thread(&mut d.b, &q.write.started, config));
                    scope.fork(response_thread(&mut d.r, &q.read.started, config));
                })
                .await;
                unreachable!("the channels' threads never end")
            })
            .await;
        never.map(|_| ())
    }
}

impl SlaveDriver {
    /// At a reset: the items in flight are dropped (the monitor ends them),
    /// the valids low and the readies at rest.
    fn reset(&mut self) {
        self.queues.clear();
        let config = self.context.config();
        self.aw.set_ready(AwCb::default_ready(config));
        self.aw.drive();
        self.w.set_ready(WCb::default_ready(config));
        self.w.drive();
        self.ar.set_ready(ArCb::default_ready(config));
        self.ar.drive();
        self.b.init();
        self.r.init();
    }
}

/// Takes each item as it comes: its ready delays to the request channels,
/// the item to its access's start delay.
async fn receive_thread(port: &SeqItemPort<TransactionHandle>, q: &Queues) {
    loop {
        // The agent connects the port: neither fails.
        let item = port
            .get_next_item()
            .await
            .expect("the driver's port is connected");
        port.item_done().expect("the driver's port is connected");
        let item = item.borrow().clone();
        // A request a reset cut short, sent after it.
        if item.ended() {
            continue;
        }
        let side = {
            let t = item.borrow();
            if t.is_write() {
                q.aw_ready.push(t.address_ready_delay);
                for &delay in &t.write_data_ready_delay {
                    q.w_ready.push(delay);
                }
                &q.write
            } else {
                q.ar_ready.push(t.address_ready_delay);
                &q.read
            }
        };
        side.taken.push(item);
    }
}

/// A request channel's ready: at rest high, it goes low for the delay after
/// each valid; at rest low, it goes high for one cycle after the delay.
async fn ready_thread<C: AcceptDrive>(cb: &mut C, delays: &ReadyDelays, config: &Config) {
    loop {
        cb.wait_valid().await;
        let delay = delays.next(|| C::ready_delay(config));
        if C::default_ready(config) {
            if delay > 0 {
                cb.set_ready(false);
                cb.wait_cycles(delay).await;
                cb.set_ready(true);
            }
        } else {
            cb.wait_cycles(delay).await;
            cb.set_ready(true);
            cb.wait_cycles(1).await;
            cb.set_ready(false);
        }
    }
}

/// The start delays of an access's responses, in one thread: the items wait
/// in a queue per response queue, and only each queue's first counts its
/// delay down, an edge at a time from its request's end. At 0 it may start,
/// and the next in its queue begins counting.
async fn start_delay_thread(aclk: Clock, side: &Side, config: &Config) {
    let mut waiting: BTreeMap<u32, VecDeque<(TransactionHandle, u32)>> = BTreeMap::new();
    loop {
        if waiting.is_empty() {
            side.taken.peek().await;
        }
        while let Some(item) = side.taken.try_get() {
            let (queue, delay) = {
                let t = item.borrow();
                (queue_of(&t, config), t.start_delay)
            };
            waiting.entry(queue).or_default().push_back((item, delay));
        }
        for (&queue, items) in &mut waiting {
            while let Some((item, left)) = items.front_mut() {
                if !request_ended(item) {
                    break;
                }
                if *left > 0 {
                    *left -= 1;
                    break;
                }
                let (item, _) = items.pop_front().expect("a first item");
                side.started.push((queue, item));
            }
        }
        waiting.retain(|_, items| !items.is_empty());
        if !waiting.is_empty() {
            aclk.edge().await;
        }
    }
}

/// The queue a response waits in: its ID, or one for all in order.
fn queue_of(item: &Transaction, config: &Config) -> u32 {
    match config.response_ordering {
        Ordering::OutOfOrder => item.id,
        Ordering::InOrder => 0,
    }
}

/// A response being driven, and the beats it has driven.
struct Active {
    item: TransactionHandle,
    queue: u32,
    beat: usize,
}

impl Active {
    fn beats(&self) -> usize {
        let item = self.item.borrow();
        if item.is_write() {
            1
        } else {
            usize::from(item.burst_length)
        }
    }
}

/// A response channel: the first of each queue becomes active, within the
/// outstanding limit; one active response is chosen (any, out of order;
/// the oldest, in order) and drives some of its beats (all, or a random
/// part when interleaving), each after its delay.
async fn response_thread<C: ResponseDrive>(
    cb: &mut C,
    started: &Fifo<(u32, TransactionHandle)>,
    config: &Config,
) {
    let mut queues: BTreeMap<u32, VecDeque<TransactionHandle>> = BTreeMap::new();
    let mut active: Vec<Active> = Vec::new();
    loop {
        if active.is_empty() && queues.is_empty() {
            started.peek().await;
        }
        while let Some((queue, item)) = started.try_get() {
            queues.entry(queue).or_default().push_back(item);
        }
        let limit = config.outstanding_responses as usize;
        for (&queue, items) in &mut queues {
            if limit > 0 && active.len() >= limit {
                break;
            }
            if active.iter().any(|a| a.queue == queue) {
                continue;
            }
            if let Some(item) = items.pop_front() {
                active.push(Active {
                    item,
                    queue,
                    beat: 0,
                });
            }
        }
        queues.retain(|_, items| !items.is_empty());
        if active.is_empty() {
            continue;
        }
        let current = select_response(active.len(), config);
        let response = &mut active[current];
        for _ in 0..response_size(response, config) {
            let delay = {
                let item = response.item.borrow();
                item.response_delay.get(response.beat).copied().unwrap_or(0)
            };
            cb.wait_cycles(delay).await;
            cb.drive_beat(Some((&response.item.borrow(), response.beat)), config);
            cb.wait_ready().await;
            cb.drive_beat(None, config);
            response.beat += 1;
        }
        if response.beat >= response.beats() {
            active.remove(current);
        }
    }
}

/// The active response to drive: out of order, each in turn taken at even
/// odds (the first if none is), as tvip; in order, the oldest.
fn select_response(active: usize, config: &Config) -> usize {
    if config.response_ordering == Ordering::OutOfOrder {
        (0..active).find(|_| urandom() & 1 == 0).unwrap_or(0)
    } else {
        0
    }
}

/// The beats to drive at once: the rest of the burst, or with interleaving
/// a random number of them within the configuration's sizes.
fn response_size(response: &Active, config: &Config) -> usize {
    let remaining = response.beats() - response.beat;
    if remaining <= 1 || !config.enable_response_interleaving {
        return remaining;
    }
    let (min, max) = (
        config.min_interleave_size as usize,
        config.max_interleave_size as usize,
    );
    let lo = if min > 0 && remaining >= min { min } else { 1 };
    let hi = if max > 0 {
        max.min(remaining)
    } else {
        remaining
    };
    urandom_range(lo as u32, hi.max(lo) as u32) as usize
}

#[component(sequencer(
    item = TransactionHandle,
    request = TransactionHandle,
    default_sequence = default_sequence
))]
pub struct SlaveSequencer {
    #[context]
    context: Context,
}

/// The slave agent: a monitor, and when active a sequencer and a driver;
/// the monitor's requests go to the sequencer, whose default sequence
/// answers them. The writes it sees are written to the status's memory,
/// which it makes at the configuration's data width if the test has not.
#[component(agent(
    reactive,
    monitor = Monitor,
    sequencer = SlaveSequencer,
    driver = SlaveDriver,
    post_build
))]
pub struct SlaveAgent {}

impl SlaveAgent {
    fn post_build(&mut self, _scope: &Scope) -> Result<(), TestError> {
        let context = self.context().clone();
        {
            let mut status = context.status_mut();
            if status.memory.is_none() {
                let bytes = context.config().strobe_width() as usize;
                status.memory = Some(Memory::new(bytes));
            }
        }
        self.monitor
            .request_item_port()
            .subscribe(move |item: &TransactionHandle| {
                let item = item.borrow();
                if !item.is_write() {
                    return;
                }
                let mut status = context.status_mut();
                let memory = status.memory.as_mut().expect("made at the build");
                let size = burst_bytes(item.burst_size);
                for (beat, (data, &strobe)) in item.data.iter().zip(&item.strobe).enumerate() {
                    memory.put(data, strobe, size, item.address, beat);
                }
            });
        Ok(())
    }
}
