//! The register model over the AXI VIP: a master agent and a slave agent on
//! one AXI4-Lite bus, the slave's memory standing for a register block
//! (loaded with the registers' reset values, as a design's reset would). The
//! master is the model's front door, and the VIP's subscriber predicts the
//! model from the slave's monitor, the register block's side. Tests, chosen
//! at run time
//! (`VERALD_TESTNAME`):
//!
//! | Test | What it does |
//! |---|---|
//! | `RalTest` | accesses through the model: a register by its fields' values, `update`, reads |
//! | `HwResetTest` | every register's reset value (`HwResetSequence`) |
//! | `BitBashTest` | each bit of the fields written and read back (`BitBashSequence`) |

#![allow(async_fn_in_trait)]

use std::rc::Rc;

use verald::bnum::types::U1024;
use verald::prelude::*;
use verald::tb::ral::field_types::Rw;
use verald::tb::ral::{BitBashSequence, HasRegs, HwResetSequence, block, from_words, reg};
use verald_axi::{
    AxiConfig, AxiContext, AxiMasterAgent, AxiMasterSequencer, AxiOrdering, AxiProtocol,
    AxiRalSubscriber, AxiSlaveAgent,
};
use verald_vip_common::Memory;

// ---------------------------------------------------------------------------
// The register model
// ---------------------------------------------------------------------------

/// 0x00: bits 4 to 7 and 16 to 31 are no field's, so neither checked nor
/// bashed.
#[reg(width = 32)]
pub struct Ctrl {
    #[field(lsb = 0, width = 1)]
    pub enable: Rw,
    #[field(lsb = 1, width = 3)]
    pub mode: Rw,
    #[field(lsb = 8, width = 8, reset = 0x10)]
    pub threshold: Rw,
}

/// 0x04: a bit per channel, an arrayed field.
#[reg(width = 32)]
pub struct Mask {
    #[field(lsb = 0, width = 1, array = [16])]
    pub channel: Rw,
}

/// 0x08 to 0x14: an arrayed register.
#[reg(width = 32)]
pub struct Data {
    #[field(lsb = 0, width = 32)]
    pub value: Rw,
}

#[block]
pub struct RegModel {
    #[addrmap(0x00)]
    pub ctrl: Ctrl,
    #[addrmap(0x04)]
    pub mask: Mask,
    #[addrmap(0x08, array = [4])]
    pub data: Data,
}

// ---------------------------------------------------------------------------
// The tests
// ---------------------------------------------------------------------------

/// An agent on the bus, AXI4-Lite with a 32-bit data bus.
fn lite(driver_if: &'static str) -> AxiConfig {
    AxiConfig {
        driver_if,
        monitor_if: "axi_monitor",
        protocol: AxiProtocol::Axi4Lite,
        id_width: 0,
        address_width: 32,
        data_width: 32,
        max_burst_length: 1,
        response_ordering: AxiOrdering::InOrder,
        ..Default::default()
    }
}

/// The base of the tests: the agents, the model at 0x1000, and the
/// subscriber predicting it from the slave's monitor (checking reads too).
#[component(test, base)]
pub struct RalBase {
    sequencer: SequencerHandle<AxiMasterSequencer>,
    model: Rc<RegModel>,
}

#[component(test, base)]
impl Component for RalBase {
    type Context = ();

    fn setup(_setup_context: &mut SetupContext) -> Result<(), TestError> {
        Ok(())
    }

    fn build(scope: &Scope, (): ()) -> Result<Self, TestError> {
        let master_config = lite("axi_master");
        let slave_config = lite("axi_slave");
        for config in [&master_config, &slave_config] {
            config
                .validate()
                .map_err(|e| TestError::new(e.to_string()))?;
        }
        let model = Rc::new(RegModel::new(0x1000, Prediction::Explicit, ReadCheck::On)?);
        let master: Instance<AxiMasterAgent> =
            scope.create_instance("master", AxiContext::from(master_config))?;
        // Answers from its memory, by its default sequence.
        let slave_context = AxiContext::from(slave_config);
        slave_context.status_mut().memory = Some(reset_memory(&*model, 4));
        let slave: Instance<AxiSlaveAgent> =
            scope.create_instance("slave", slave_context.clone())?;
        // On the register block's side: the slave's context (its bus's width
        // and monitor) and its monitor's items.
        let ral = scope.create_instance::<AxiRalSubscriber<RegModel>>("ral", slave_context)?;
        ral.connect_model(&model)?;
        slave.analysis_port().connect(&ral, ());
        Ok(RalBase {
            sequencer: master.sequencer_handle(),
            model,
        })
    }
}

/// The slave's memory, behind a bus of `bus_bytes`, holding each register's
/// reset value at its address, as the design's reset would: bytes never
/// written read as random data.
fn reset_memory(model: &dyn HasRegs, bus_bytes: usize) -> Memory {
    let mut memory = Memory::new(bus_bytes);
    for reg in model.regs() {
        let value: U1024 = from_words(&reg.reset_value());
        let strobe = (1u128 << reg.width().div_ceil(8)) - 1;
        memory.put(&value, strobe, bus_bytes, reg.address(), 0);
    }
    memory
}

/// Accesses through the register model: a register written by its fields'
/// values, a field written alone (`update`, from the mirror), and reads,
/// checked by the model against its mirror (`ReadCheck::On`).
#[testcase(base = RalBase)]
async fn ral_test(test: &mut RalBase, run_context: &mut RunContext) -> Result<(), TestError> {
    let seqr = &test.sequencer;
    let m = &test.model;
    m.ctrl
        .write(
            seqr,
            CtrlValue {
                enable: true,
                mode: 5,
                threshold: 0x80,
            },
        )
        .await?;
    // written once, as `mode` differs from the mirror
    m.ctrl
        .update(
            seqr,
            CtrlValue {
                mode: 2,
                ..m.ctrl.get()
            },
        )
        .await?;
    let mut channel = [false; 16];
    channel[3] = true;
    m.mask.write(seqr, MaskValue { channel }).await?;
    for (i, data) in m.data.iter().enumerate() {
        data.write_raw(seqr, 0x1234_0000 + i as u32).await?;
    }
    let ctrl = m.ctrl.read(seqr).await?;
    run_context.info(format!("ctrl: {ctrl:?}"));
    m.mask.read(seqr).await?;
    for data in &m.data {
        data.read(seqr).await?;
    }
    Ok(())
}

/// Checks every register's reset value (`HwResetSequence`).
#[testcase(base = RalBase)]
async fn hw_reset_test(test: &mut RalBase, _run_context: &mut RunContext) -> Result<(), TestError> {
    HwResetSequence::new(&*test.model)
        .start(&test.sequencer)
        .await
}

/// Writes each bit of every register's fields to 0 and 1 and reads it back
/// (`BitBashSequence`), leaving out the data registers.
#[testcase(base = RalBase)]
async fn bit_bash_test(test: &mut RalBase, _run_context: &mut RunContext) -> Result<(), TestError> {
    BitBashSequence::new(&*test.model)
        .skip::<Data>()
        .start(&test.sequencer)
        .await
}

verald::export!("verald_axi_ral_example", testbench = Methodology);
