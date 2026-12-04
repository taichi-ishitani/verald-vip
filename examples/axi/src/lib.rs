//! The AXI VIP's example testbench, as tvip-axi's sample: a master agent and
//! a slave agent on two buses joined by a delay, the master writing and
//! reading back through the slave's memory. One test, `WriteRead`, and its
//! variations as specs, chosen at run time (`VERALD_TESTNAME`):
//!
//! | Test | What it sets |
//! |---|---|
//! | `WriteRead` | nothing: in order, no delays |
//! | `RequestDelay` | the master's start and write data delays |
//! | `ResponseDelay` | the slave's start and beat delays |
//! | `ReadyDelay` | the readies' delays, both sides |
//! | `OutOfOrderResponse` | out-of-order responses, 2 to 5 outstanding |
//! | `ReadInterleave` | the same, read responses interleaved |
//! | `WvalidPrecedingAwvalid` | `ReadyDelay`'s, and the write data before its address |
//!
//! The test module also holds channels back on the bus, by runtime
//! arguments it reads (`--runtime-arg=WRITE_ADDRESS_DELAY`, ..).

#![allow(async_fn_in_trait)]

use std::cell::RefCell;

use verald::prelude::*;
use verald::random::urandom_range;
use verald_axi::{
    AxiAccessType, AxiConfig, AxiContext, AxiItem, AxiItemHandle, AxiMasterAgent, AxiMasterSeqBase,
    AxiMasterSequence, AxiMasterSequencer, AxiOrdering, AxiSlaveAgent, burst_bytes,
};
use verald_vip_common::DelayConfig;
use veryl_component::num_bigint::BigUint;

/// The configurations of the two agents, which the specs change.
pub struct Setup {
    pub master: AxiConfig,
    pub slave: AxiConfig,
}

/// Both sides at tvip's sample's widths: an 8-bit ID, a 64-bit address and
/// data; the slave in order, answering with each response by its weight.
impl Default for Setup {
    fn default() -> Self {
        let config = |driver_if, monitor_if| AxiConfig {
            driver_if,
            monitor_if,
            id_width: 8,
            address_width: 64,
            data_width: 64,
            qos_range: (0, 15),
            ..Default::default()
        };
        Setup {
            master: config("axi_master", "axi_master_monitor"),
            slave: AxiConfig {
                response_ordering: AxiOrdering::InOrder,
                response_weight_okay: 6,
                response_weight_exokay: 2,
                response_weight_slave_error: 1,
                response_weight_decode_error: 1,
                ..config("axi_slave", "axi_slave_monitor")
            },
        }
    }
}

/// Runs `WriteReadSequence` on the master; the slave answers on its own.
#[component(test)]
pub struct AxiTest {
    sequencer: SequencerHandle<AxiMasterSequencer>,
}

#[component(test)]
impl Component for AxiTest {
    type Context = Setup;

    fn setup(_setup_context: &mut SetupContext) -> Result<Setup, TestError> {
        Ok(Setup::default())
    }

    fn build(scope: &Scope, setup: Setup) -> Result<Self, TestError> {
        for config in [&setup.master, &setup.slave] {
            config
                .validate()
                .map_err(|e| TestError::new(e.to_string()))?;
        }
        // The scope keeps the agents; the test keeps only the master's
        // sequencer.
        let master: Instance<AxiMasterAgent> =
            scope.create_instance("master", AxiContext::from(setup.master))?;
        // Answers on its own, by its default sequence.
        scope.create_instance::<AxiSlaveAgent>("slave", AxiContext::from(setup.slave))?;
        Ok(AxiTest {
            sequencer: master.sequencer_handle(),
        })
    }

    async fn run(&mut self, _run_context: &mut RunContext) -> Result<(), TestError> {
        WriteReadSequence::new().start(&self.sequencer).await
    }
}

/// Writes and reads back as tvip's sample sequence, in three rounds: 20
/// writes then their reads; 20 writes and reads back in parallel, each
/// waiting for its response; the same by items, half of them asking for
/// their responses and half waiting for their ends. Each access has a
/// region of its own (the address's top 16 bits). A sequence sends one
/// item at a time, so the parallel rounds are child sequences, one per
/// region (`WriteReadAccess`).
#[sequence(sequencer = AxiMasterSequencer, base = AxiMasterSeqBase)]
pub struct WriteReadSequence {}

impl Sequence for WriteReadSequence {
    async fn body(&mut self, run_context: &mut RunContext) -> Result<(), TestError> {
        let config = self.config();
        // 20 writes sent at once, then their reads, then the comparisons.
        let mut writes = Vec::new();
        for region in 0..20 {
            writes.push(self.send(write_request(&config, region)?).await?);
        }
        wait_for_end(writes.last().expect("20 writes")).await;
        let mut reads = Vec::new();
        for write in &writes {
            let read = read_request(&config, &write.borrow(), false)?;
            reads.push(self.send(read).await?);
        }
        for (write, read) in writes.iter().zip(&reads) {
            wait_for_end(read).await;
            compare(&config, &write.borrow(), &read.borrow(), run_context);
        }

        // 20 regions in parallel, by `access`, then by items.
        let sequencer = self.sequencer_handle().clone();
        let parent: &Self = self;
        for by_item in [false, true] {
            let failures = RefCell::new(Vec::new());
            fork_scope(async |scope| {
                for region in 0..20 {
                    let (sequencer, failures) = (&sequencer, &failures);
                    scope.fork(async move {
                        let mut access = WriteReadAccess::new(region, by_item);
                        if let Err(error) = access.start_from(sequencer, parent).await {
                            failures.borrow_mut().push(error);
                        }
                    });
                }
            })
            .await;
            if let Some(error) = failures.into_inner().into_iter().next() {
                return Err(error);
            }
        }
        Ok(())
    }
}

/// A write within `region` and a read of it: each waiting for its response
/// (tvip's write and read sequences, the read maybe longer), or by items,
/// the first ten regions asking for their responses and the others waiting
/// for their ends.
#[sequence(sequencer = AxiMasterSequencer, base = AxiMasterSeqBase)]
pub struct WriteReadAccess {
    region: u64,
    by_item: bool,
}

impl Sequence for WriteReadAccess {
    async fn body(&mut self, run_context: &mut RunContext) -> Result<(), TestError> {
        let config = self.config();
        let (write, read) = if self.by_item {
            let need_response = self.region < 10;
            let write = write_request(&config, self.region)?;
            let write = item_access(self, write, need_response).await?;
            let read = read_request(&config, &write, false)?;
            (write, item_access(self, read, need_response).await?)
        } else {
            let write = self.access(write_request(&config, self.region)?).await?;
            let read = read_request(&config, &write, true)?;
            (write, self.access(read).await?)
        };
        compare(&config, &write, &read, run_context);
        Ok(())
    }
}

/// Sends `item` and returns it with its response: by `get_response`, or
/// from the item itself at its end.
async fn item_access<S: AxiMasterSequence>(
    sequence: &mut S,
    mut item: AxiItem,
    need_response: bool,
) -> Result<AxiItem, TestError> {
    item.need_response = need_response;
    let request = sequence.send(item).await?;
    if need_response {
        Ok(sequence.get_response(&request).await?)
    } else {
        wait_for_end(&request).await;
        Ok(request.borrow().clone())
    }
}

/// A random write within `region`.
fn write_request(config: &AxiConfig, region: u64) -> Result<AxiItem, TestError> {
    let mut item = AxiItem::default();
    item.request_mode();
    randomize_with!(item, config, {
        access_type == AxiAccessType::Write;
        address >> 48 == { region };
    })
    .map_err(|e| TestError::new(e.report()))?;
    Ok(item)
}

/// A read of what `write` wrote: the same address, size and length, or a
/// length at least the write's when `longer`.
fn read_request(config: &AxiConfig, write: &AxiItem, longer: bool) -> Result<AxiItem, TestError> {
    let mut item = AxiItem::default();
    item.request_mode();
    let (address, size, length) = (write.address, write.burst_size, write.burst_length);
    let result = if longer {
        randomize_with!(item, config, {
            access_type == AxiAccessType::Read;
            address == { address };
            burst_size == { size };
            burst_length >= { length };
        })
    } else {
        randomize_with!(item, config, {
            access_type == AxiAccessType::Read;
            address == { address };
            burst_size == { size };
            burst_length == { length };
        })
    };
    result.map_err(|e| TestError::new(e.report()))?;
    Ok(item)
}

async fn wait_for_end(item: &AxiItemHandle) {
    item.end_event().wait_on().await;
}

/// Compares the bytes `write` wrote (its strobes, on each beat's lanes)
/// with those `read` read, as tvip's sample.
fn compare(config: &AxiConfig, write: &AxiItem, read: &AxiItem, run_context: &RunContext) {
    let lanes = u64::from(config.strobe_width());
    let size = burst_bytes(write.burst_size) as u64;
    let start = write.address & !(size - 1);
    for beat in 0..usize::from(write.burst_length) {
        let offset = (start + size * beat as u64) % lanes;
        let strobe = write.strobe[beat];
        let read_data = read.data.get(beat).cloned().unwrap_or_default();
        for lane in offset..offset + size {
            if strobe >> lane & 1 == 0 {
                continue;
            }
            if byte(&write.data[beat], lane) != byte(&read_data, lane) {
                run_context.error(format!(
                    "{:#x} beat {beat}: read {:#x}, written {:#x} (strobe {strobe:#x})",
                    write.address, read_data, write.data[beat]
                ));
                return;
            }
        }
    }
}

fn byte(data: &BigUint, lane: u64) -> u32 {
    ((data >> (8 * lane)) & BigUint::from(0xffu8))
        .to_u32_digits()
        .first()
        .copied()
        .unwrap_or(0)
}

/// tvip's sample delays: 0 to 10 cycles, zero, short and long weighted 6,
/// 3 and 1.
fn sample_delay() -> Knob<DelayConfig> {
    Knob::new(DelayConfig::new(0, 10).with_weights(6, 3, 1))
}

pub struct RequestDelaySpec;

impl Spec<AxiTest> for RequestDelaySpec {
    fn pre_build(&self, setup: &mut Setup) {
        setup.master.request_start_delay = sample_delay();
        setup.master.write_data_delay = sample_delay();
    }
}

pub struct ResponseDelaySpec;

impl Spec<AxiTest> for ResponseDelaySpec {
    fn pre_build(&self, setup: &mut Setup) {
        setup.slave.response_start_delay = sample_delay();
        setup.slave.response_delay = sample_delay();
    }
}

pub struct ReadyDelaySpec;

impl Spec<AxiTest> for ReadyDelaySpec {
    fn pre_build(&self, setup: &mut Setup) {
        setup.slave.awready_delay = sample_delay();
        setup.slave.wready_delay = sample_delay();
        setup.slave.arready_delay = sample_delay();
        setup.master.bready_delay = sample_delay();
        setup.master.rready_delay = sample_delay();
    }
}

/// `ReadyDelaySpec`'s delays, and each write's data before its address:
/// bursts of at most 8 beats, each address 8 to 16 cycles after the one
/// before, so that the write data, flowing on meanwhile, comes first. (tvip
/// holds the address back on the bus instead, which brings the data first
/// after an idle bus only: the data of long bursts falls behind the
/// addresses.)
pub struct WvalidPrecedingAwvalidSpec;

impl Spec<AxiTest> for WvalidPrecedingAwvalidSpec {
    fn pre_build(&self, setup: &mut Setup) {
        ReadyDelaySpec.pre_build(setup);
        setup.master.max_burst_length = 8;
        setup.master.request_start_delay = Knob::new(DelayConfig::new(8, 16));
    }
}

/// Out-of-order responses, 2 to 5 outstanding; read responses interleaved
/// too when `interleave`.
pub struct OutOfOrderSpec {
    interleave: bool,
}

impl Spec<AxiTest> for OutOfOrderSpec {
    fn pre_build(&self, setup: &mut Setup) {
        setup.slave.response_ordering = AxiOrdering::OutOfOrder;
        setup.slave.outstanding_responses = urandom_range(2, 5);
        setup.slave.enable_response_interleaving = self.interleave;
    }
}

register_test!(WriteRead, AxiTest, ());
register_test!(RequestDelay, AxiTest, RequestDelaySpec);
register_test!(ResponseDelay, AxiTest, ResponseDelaySpec);
register_test!(ReadyDelay, AxiTest, ReadyDelaySpec);
register_test!(
    OutOfOrderResponse,
    AxiTest,
    OutOfOrderSpec { interleave: false }
);
register_test!(ReadInterleave, AxiTest, OutOfOrderSpec { interleave: true });
register_test!(WvalidPrecedingAwvalid, AxiTest, WvalidPrecedingAwvalidSpec);

verald::export!("verald_axi_example", testbench = Methodology);
