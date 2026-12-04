//! The master agent: its driver, sequencer and agent, as tvip's master
//! driver (its write and read sub-drivers in one), sequencer and agent.

use std::collections::HashSet;
use std::convert::Infallible;

use verald::prelude::*;
use verald::tb::runtime::{fork_scope, run_with_reset};

use crate::axi_if;
use crate::channel::{
    AddressDrive, ReadyDrive, ResponseSample, WriteDataDrive, address_drive, channel,
    read_response_sample, write_data_drive, write_response_sample,
};
use crate::config::{AxiConfig, AxiContext};
use crate::item::{
    AxiEventKind, AxiItem, AxiItemHandle, begin_address, begin_response, begin_write_data,
    end_address, end_response, end_write_data,
};
use crate::monitor::AxiMonitor;
use crate::payload::{ResponseStore, end_unfinished};

#[clocking]
struct AwCb {
    #[clock]
    aclk: Clock,
    #[modport(init(awvalid = false))]
    axi: axi_if::MasterAw,
}

#[clocking]
struct WCb {
    #[clock]
    aclk: Clock,
    #[modport(init(wvalid = false))]
    axi: axi_if::MasterW,
}

#[clocking]
struct BCb {
    #[clock]
    aclk: Clock,
    #[modport]
    axi: axi_if::MasterB,
}

#[clocking]
struct ArCb {
    #[clock]
    aclk: Clock,
    #[modport(init(arvalid = false))]
    axi: axi_if::MasterAr,
}

#[clocking]
struct RCb {
    #[clock]
    aclk: Clock,
    #[modport]
    axi: axi_if::MasterR,
}

channel!(AwCb, WCb, BCb, ArCb, RCb);
address_drive!(
    AwCb, awvalid, awready, awid, awaddr, awlen, awsize, awburst, awcache, awprot, awqos
);
address_drive!(
    ArCb, arvalid, arready, arid, araddr, arlen, arsize, arburst, arcache, arprot, arqos
);
write_data_drive!(WCb);
write_response_sample!(BCb);
read_response_sample!(RCb);

impl ReadyDrive for BCb {
    fn set_ready(&mut self, ready: bool) {
        self.axi.bready = ready;
    }

    fn default_ready(config: &AxiConfig) -> bool {
        config.default_bready.get()
    }
}

impl ReadyDrive for RCb {
    fn set_ready(&mut self, ready: bool) {
        self.axi.rready = ready;
    }

    fn default_ready(config: &AxiConfig) -> bool {
        config.default_rready.get()
    }
}

/// The items between the driver's threads.
struct Queues {
    aw: Fifo<AxiItemHandle>,
    w: Fifo<AxiItemHandle>,
    ar: Fifo<AxiItemHandle>,
    write_responses: ResponseStore,
    read_responses: ResponseStore,
}

impl Default for Queues {
    fn default() -> Self {
        Queues {
            aw: Fifo::new(),
            w: Fifo::new(),
            ar: Fifo::new(),
            write_responses: ResponseStore::default(),
            read_responses: ResponseStore::default(),
        }
    }
}

impl Queues {
    /// Empties the queues at a reset, ending the items in flight; an item
    /// asking for its response has it dropped (`drop_response`), so its
    /// sequence's `get_response` returns an error rather than waiting on.
    fn clear(&self, port: &SeqItemPort<AxiItem>) -> Result<(), TestError> {
        let mut items = Vec::new();
        for fifo in [&self.aw, &self.w, &self.ar] {
            while let Some(item) = fifo.try_get() {
                end_unfinished(&item);
                items.push(item);
            }
        }
        items.extend(self.write_responses.clear());
        items.extend(self.read_responses.clear());
        // A write may be in more than one queue.
        let mut dropped = HashSet::new();
        for item in items {
            if item.borrow().need_response && dropped.insert(item.transaction_id()) {
                port.drop_response(&item)?;
            }
        }
        Ok(())
    }
}

/// Drives the requests of the items it is given and takes their responses,
/// each channel in a thread of its own: the requests are taken as they
/// come (`item_done` at once), so several are outstanding, and the
/// responses are matched by ID. An item asking for its response
/// (`need_response`) gets it back (`put_response`) at its response's end.
#[component(driver)]
pub struct AxiMasterDriver {
    #[context]
    context: AxiContext,
    #[seq_item_port]
    port: SeqItemPort<AxiItem>,
    areset: Reset,
    aw: AwCb,
    w: WCb,
    b: BCb,
    ar: ArCb,
    r: RCb,
    queues: Queues,
}

#[component(driver)]
impl Component for AxiMasterDriver {
    type Context = AxiContext;

    fn build(scope: &Scope, context: AxiContext) -> Result<Self, TestError> {
        let path = context.config().driver_if;
        let aclk = format!("{path}.aclk");
        let aclk = Some(aclk.as_str());
        let axi = Some(path);
        Ok(AxiMasterDriver {
            port: SeqItemPort::new(),
            areset: scope.reset(&format!("{path}.areset"))?,
            aw: scope.clocking_with(AwCbPaths {
                aclk,
                axi,
                ..Default::default()
            })?,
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

    async fn run(&mut self, run_context: &mut RunContext) -> Result<(), TestError> {
        let run_context: &RunContext = run_context;
        let areset = self.areset;
        let never: Result<Infallible, TestError> =
            run_with_reset(areset, self, AxiMasterDriver::reset, async |d| {
                let config = d.context.config();
                let q = &d.queues;
                fork_scope(async |scope| {
                    scope.fork(receive_thread(&d.port, q));
                    scope.fork(address_thread(&mut d.aw, &q.aw, config));
                    scope.fork(write_data_thread(&mut d.w, &q.w, config));
                    scope.fork(response_thread(
                        &mut d.b,
                        &q.write_responses,
                        &d.port,
                        config,
                        run_context,
                    ));
                    scope.fork(address_thread(&mut d.ar, &q.ar, config));
                    scope.fork(response_thread(
                        &mut d.r,
                        &q.read_responses,
                        &d.port,
                        config,
                        run_context,
                    ));
                })
                .await;
                unreachable!("the channels' threads never end")
            })
            .await;
        never.map(|_| ())
    }
}

impl AxiMasterDriver {
    /// At a reset: the items in flight are ended and dropped (their
    /// responses too), the valids low and the readies at rest.
    fn reset(&mut self) {
        self.queues
            .clear(&self.port)
            .expect("the driver's port is connected");
        let config = self.context.config();
        self.aw.init();
        self.w.init();
        self.ar.init();
        self.b.set_ready(BCb::default_ready(config));
        self.b.drive();
        self.r.set_ready(RCb::default_ready(config));
        self.r.drive();
    }
}

/// Takes each item as it comes and hands it to the channels.
async fn receive_thread(port: &SeqItemPort<AxiItem>, q: &Queues) {
    loop {
        // The agent connects the port: neither fails.
        let item = port
            .get_next_item()
            .await
            .expect("the driver's port is connected");
        port.item_done().expect("the driver's port is connected");
        if item.borrow().is_write() {
            q.aw.push(item.clone());
            q.w.push(item.clone());
            q.write_responses.push(item);
        } else {
            q.ar.push(item.clone());
            q.read_responses.push(item);
        }
    }
}

/// An address channel: each request after its start delay, held until the
/// slave accepts it.
async fn address_thread<C: AddressDrive>(
    cb: &mut C,
    queue: &Fifo<AxiItemHandle>,
    config: &AxiConfig,
) {
    loop {
        let item = queue.get().await;
        let delay = item.borrow().start_delay;
        cb.wait_cycles(delay).await;
        begin_address(&item);
        cb.drive_request(Some(&item.borrow()), config);
        cb.wait_ready().await;
        cb.drive_request(None, config);
        end_address(&item);
    }
}

/// The write data channel: each beat after its delay, held until the slave
/// accepts it.
async fn write_data_thread<C: WriteDataDrive>(
    cb: &mut C,
    queue: &Fifo<AxiItemHandle>,
    config: &AxiConfig,
) {
    loop {
        let item = queue.get().await;
        let beats = usize::from(item.borrow().burst_length);
        for beat in 0..beats {
            let delay = item
                .borrow()
                .write_data_delay
                .get(beat)
                .copied()
                .unwrap_or(0);
            cb.wait_cycles(delay).await;
            if beat == 0 {
                begin_write_data(&item);
            }
            cb.drive_beat(Some((&item.borrow(), beat)), config);
            cb.wait_ready().await;
            cb.drive_beat(None, config);
        }
        end_write_data(&item);
    }
}

/// A response channel: each beat into the oldest item waiting with its ID,
/// the ready driven by the item's delays: at rest high, it goes low for
/// the delay after each beat; at rest low, it goes high for one beat after
/// the delay.
async fn response_thread<C: ResponseSample + ReadyDrive>(
    cb: &mut C,
    store: &ResponseStore,
    port: &SeqItemPort<AxiItem>,
    config: &AxiConfig,
    run_context: &RunContext,
) {
    let mut current: Option<u32> = None;
    loop {
        cb.wait_valid().await;
        let id = cb.id(config);
        if current != Some(id) {
            let Some(item) = store.front(id) else {
                current = None;
                run_context.warning(format!("unexpected response: id {id:#x}"));
                continue;
            };
            current = Some(id);
            if !item.is_on(AxiEventKind::ResponseBegin) {
                begin_response(&item);
            }
        }
        let delay = match store.front(id) {
            Some(item) => C::ready_delay(&item.borrow(), store.beats(id)),
            None => 0,
        };
        if C::default_ready(config) {
            if !sample(cb, store, port, config, id) {
                current = None;
            }
            if delay > 0 {
                cb.set_ready(false);
                cb.wait_cycles(delay).await;
                cb.set_ready(true);
            }
        } else {
            cb.wait_cycles(delay).await;
            cb.set_ready(true);
            cb.wait_cycles(1).await;
            if !sample(cb, store, port, config, id) {
                current = None;
            }
            cb.set_ready(false);
        }
    }
}

/// Stores a beat; at the last, ends the item and returns it to its
/// sequence if it asked. Whether the burst goes on.
fn sample<C: ResponseSample>(
    cb: &C,
    store: &ResponseStore,
    port: &SeqItemPort<AxiItem>,
    config: &AxiConfig,
    id: u32,
) -> bool {
    let Some(item) = store.store(id, cb.response(), cb.data(), cb.last(config)) else {
        return true;
    };
    end_response(&item);
    if item.borrow().need_response {
        let response = item.borrow().clone();
        port.put_response(&item, response)
            .expect("the driver's port is connected");
    }
    false
}

#[component(sequencer(item = AxiItem))]
pub struct AxiMasterSequencer {
    #[context]
    context: AxiContext,
}

/// The master agent: a monitor, and when active a sequencer and a driver.
#[component(agent(monitor = AxiMonitor, sequencer = AxiMasterSequencer, driver = AxiMasterDriver))]
pub struct AxiMasterAgent {}
