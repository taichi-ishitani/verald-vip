//! The AXI VIP's example testbench: a master agent and a slave agent on one
//! bus, the master writing and reading back through the slave's memory.

#![allow(async_fn_in_trait)]

use verald::prelude::*;
use verald::random::urandom;
use verald_axi::{
    Config, Context, MasterAgent, MasterBfm, MasterSequence, MasterSequencer, SlaveAgent, axi_pkg,
};
use veryl_component::num_bigint::BigUint;

/// Writes bursts of random data and reads each back, checking the data and
/// the responses.
#[component(test)]
pub struct WriteReadTest {
    #[allow(dead_code)]
    master: Instance<MasterAgent>,
    sequencer: SequencerHandle<MasterSequencer>,
    /// Answers on its own, by its default sequence.
    #[allow(dead_code)]
    slave: Instance<SlaveAgent>,
}

#[component(test)]
impl Component for WriteReadTest {
    type Context = ();

    fn setup(_setup_context: &mut SetupContext) -> Result<(), TestError> {
        Ok(())
    }

    fn build(scope: &Scope, (): ()) -> Result<Self, TestError> {
        let config = |driver_if| Config {
            driver_if,
            monitor_if: "axi_monitor",
            ..Default::default()
        };
        let master: Instance<MasterAgent> =
            scope.create_instance("master", Context::from(config("axi_master")))?;
        Ok(WriteReadTest {
            sequencer: master.sequencer_handle(),
            master,
            slave: scope.create_instance("slave", Context::from(config("axi_slave")))?,
        })
    }

    async fn run(&mut self, run_context: &mut RunContext) -> Result<(), TestError> {
        let mut bfm = MasterBfm::new(&self.sequencer);
        for i in 0..8u64 {
            let beats = 1 + (urandom() % 8) as usize;
            let address = i * 0x100;
            let data: Vec<BigUint> = (0..beats).map(|_| random_data()).collect();
            let write = bfm.write(address, &data).await?;
            if write.response != [axi_pkg::Response::Okay] {
                run_context.error(format!("write {address:#x}: {:?}", write.response));
            }
            let read = bfm.read(address, beats).await?;
            if read.response.iter().any(|&r| r != axi_pkg::Response::Okay) {
                run_context.error(format!("read {address:#x}: {:?}", read.response));
            }
            if read.data != data {
                run_context.error(format!(
                    "read {address:#x}: {:x?}, written {:x?}",
                    read.data, data
                ));
            }
        }
        Ok(())
    }
}

/// A beat of random data, as wide as the bus.
fn random_data() -> BigUint {
    let words = axi_pkg::DATA_WIDTH.div_ceil(32);
    let digits: Vec<u32> = (0..words).map(|_| urandom()).collect();
    BigUint::from_slice(&digits) & ((BigUint::from(1u8) << axi_pkg::DATA_WIDTH) - 1u8)
}

register_test!(WriteReadTest);

verald::export!("verald_axi_example", testbench = Methodology);
