//! The AXI VIP's example testbench. For now a smoke test: it binds clocking
//! blocks to the interface's master and monitor modports and runs a few
//! cycles after the reset.

#![allow(async_fn_in_trait)]

use verald::prelude::*;
use verald_axi::axi_if;

#[clocking]
pub struct MasterCb {
    #[clock]
    clk: Clock,
    #[modport(init(
        awvalid = false,
        wvalid = false,
        bready = false,
        arvalid = false,
        rready = false
    ))]
    axi: axi_if::Master,
}

#[clocking]
pub struct MonitorCb {
    #[clock]
    clk: Clock,
    #[modport]
    axi: axi_if::Monitor,
}

#[component(test)]
pub struct SmokeTest {
    master: MasterCb,
    monitor: MonitorCb,
    rst: Reset,
}

#[component(test)]
impl Component for SmokeTest {
    type Context = ();

    fn setup(_setup_context: &mut SetupContext) -> Result<(), TestError> {
        Ok(())
    }

    fn build(scope: &Scope, (): ()) -> Result<Self, TestError> {
        Ok(SmokeTest {
            master: scope.clocking_with(MasterCbPaths {
                axi: Some("axi_master"),
                ..Default::default()
            })?,
            monitor: scope.clocking_with(MonitorCbPaths {
                axi: Some("axi_monitor"),
                ..Default::default()
            })?,
            rst: scope.reset("rst")?,
        })
    }

    async fn run(&mut self, run_context: &mut RunContext) -> Result<(), TestError> {
        self.rst.asserted().await;
        self.master.init();
        self.rst.released().await;
        for _ in 0..10 {
            tick!(self.monitor);
            if self.monitor.axi.awvalid || self.monitor.axi.arvalid {
                run_context.error("a request while the master is idle");
            }
        }
        Ok(())
    }
}

register_test!(SmokeTest);

verald::export!("verald_axi_example", testbench = Methodology);
