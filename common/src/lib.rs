//! Parts shared by Verald's VIPs, ported from tvip-common:
//!
//! - [`DelayConfig`]: how a delay is drawn (tvip's
//!   `tvip_delay_configuration`), and [`delay_constraint`], the same as a
//!   constraint on an item's delay (`tvip_delay_constraint`);
//! - [`Memory`]: a sparse memory of bytes written with strobes
//!   (`tvip_memory`);
//! - [`resize`]: moving a value between the types of a clocking block's
//!   signals, which follow the bus's widths, and the fixed types a VIP's
//!   items hold.

mod delay;
mod memory;
mod resize;

pub use delay::{DelayConfig, delay_constraint};
pub use memory::{DefaultData, Memory};
pub use resize::resize;
