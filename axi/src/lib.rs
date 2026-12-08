//! An AXI4 VIP for Verald, ported from tvip-axi. It provides what a project
//! using the AXI interface needs:
//!
//! - the interface and the types of its signals, for Veryl
//!   (`axi_if.veryl`, `axi_pkg.veryl`, marked `#[export]`), generated here
//!   ([`axi_if`], [`axi_pkg`]) at the widths of the project's properties;
//! - the configuration of an agent ([`AxiConfig`]);
//! - the item ([`AxiItem`]), shared as an [`AxiItemHandle`];
//! - the monitor ([`AxiMonitor`]) and the master agent ([`AxiMasterAgent`]), with
//!   the master's sequences ([`AxiMasterSequence`], [`AxiMasterBfm`]);
//! - the slave agent ([`AxiSlaveAgent`]), with the slave's sequences
//!   ([`AxiSlaveSequence`], [`AxiSlaveDefaultSequence`]) and its memory
//!   ([`AxiStatus`]), which its data monitor ([`AxiSlaveDataMonitor`])
//!   writes;
//! - the register model's front door and subscriber, for AXI4-Lite
//!   ([`AxiRalSubscriber`]).

#![allow(async_fn_in_trait)]

// Generated from the description Veryl writes into this crate at each run
// (`veryl.types.json`).
veryl_component::import!(axi_pkg);
veryl_component::import!(axi_if, use(axi_pkg = crate::axi_pkg));

// The enums of the package as random variables.
verald::random::impl_rand_enum!(axi_pkg::BurstSize, axi_pkg::BurstType, axi_pkg::Response);

/// `axi_pkg`'s enums, named as the VIP's other types.
pub type AxiBurstSize = axi_pkg::BurstSize;
pub type AxiBurstType = axi_pkg::BurstType;
pub type AxiResponse = axi_pkg::Response;

mod channel;
mod config;
mod item;
mod master_agent;
mod master_sequence;
mod monitor;
mod payload;
mod ral;
mod slave_agent;
mod slave_sequence;

pub use config::{AxiConfig, AxiConfigError, AxiContext, AxiOrdering, AxiProtocol, AxiStatus};
pub use item::{
    AxiAccessType, AxiEventKind, AxiItem, AxiItemHandle, AxiMemoryType, burst_bytes, request_ended,
};
pub use master_agent::{AxiMasterAgent, AxiMasterDriver, AxiMasterSequencer};
pub use master_sequence::{AxiMasterBfm, AxiMasterSeqBase, AxiMasterSequence};
pub use monitor::AxiMonitor;
pub use ral::AxiRalSubscriber;
pub use slave_agent::{AxiSlaveAgent, AxiSlaveDataMonitor, AxiSlaveDriver, AxiSlaveSequencer};
pub use slave_sequence::{AxiSlaveDefaultSequence, AxiSlaveSeqBase, AxiSlaveSequence};

// The limits on the project's properties. Veryl has no check at compile
// time, so they are checked here, on the description it writes: a project
// setting a property beyond them fails to build its testbench.
const _: () = {
    use axi_pkg::{ADDRESS_WIDTH, DATA_WIDTH, ID_WIDTH};
    assert!(ID_WIDTH >= 1 && ID_WIDTH <= 32, "ID_WIDTH must be 1 to 32");
    assert!(
        ADDRESS_WIDTH >= 1 && ADDRESS_WIDTH <= 64,
        "ADDRESS_WIDTH must be 1 to 64"
    );
    assert!(
        DATA_WIDTH >= 8 && DATA_WIDTH <= 1024 && DATA_WIDTH.is_power_of_two(),
        "DATA_WIDTH must be one of 8, 16, 32, .., 1024"
    );
};
