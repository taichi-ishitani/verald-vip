//! An AXI4 VIP for Verald, ported from tvip-axi. It provides what a project
//! using the AXI interface needs:
//!
//! - the interface and the types of its signals, for Veryl
//!   (`axi_if.veryl`, `axi_pkg.veryl`, marked `#[export]`), generated here
//!   ([`axi_if`], [`axi_pkg`]) at the widths of the project's properties;
//! - the configuration of an agent ([`Config`]);
//! - the transaction ([`Item`]).

#![allow(async_fn_in_trait)]

// Generated from the description Veryl writes into this crate at each run
// (`veryl.types.json`).
veryl_component::import!(axi_pkg);
veryl_component::import!(axi_if, use(axi_pkg = crate::axi_pkg));

// The enums of the package as random variables.
verald::random::impl_rand_enum!(axi_pkg::BurstSize, axi_pkg::BurstType, axi_pkg::Response);

mod config;
mod item;

pub use config::{Config, ConfigError, Ordering, Protocol};
pub use item::{AccessType, Item, MemoryType, burst_bytes};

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
