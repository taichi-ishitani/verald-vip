//! What a driver's or a monitor's channel threads do on a channel's
//! clocking block, apart from which block it is: the write and the read
//! sides share their threads through these traits, as tvip's components
//! share theirs through `write_component` and virtual functions.

use veryl_component::num_bigint::BigUint;

use verald_vip_common::DelayConfig;

use crate::axi_pkg::Response;
use crate::config::Config;
use crate::transaction::{AccessType, Transaction};

/// A channel's clocking block.
pub(crate) trait Channel {
    /// Waits for `n` edges (`tick!(cb, n)`); none for 0.
    async fn wait_cycles(&mut self, n: u32);
}

/// An address channel (AW, AR), as a monitor samples it.
pub(crate) trait AddressSample: Channel {
    const ACCESS: AccessType;
    /// Ticks until `valid` is high (`tick_until!`).
    async fn wait_valid(&mut self);
    /// Waits until `ready` is high, now or at a later edge.
    async fn wait_ready(&mut self);
    /// The request at the address channel, into `item`.
    fn sample(&self, item: &mut Transaction, config: &Config);
}

/// An address channel, as a master drives it.
pub(crate) trait AddressDrive: Channel {
    /// Drives `item`'s request, or `valid` low, now (the clocking block's
    /// `drive`): a thread waiting for its next item next leaves the
    /// channel idle.
    fn drive_request(&mut self, item: Option<&Transaction>, config: &Config);
    /// Ticks until `ready` is high (`tick_until!`).
    async fn wait_ready(&mut self);
}

/// The write data channel (W), as a monitor samples it.
pub(crate) trait WriteDataSample: Channel {
    /// Ticks until `wvalid` is high (`tick_until!`).
    async fn wait_valid(&mut self);
    /// Waits until `wready` is high, now or at a later edge.
    async fn wait_ready(&mut self);
    /// The beat's data and strobe.
    fn sample(&self) -> (BigUint, u128);
    fn last(&self, config: &Config) -> bool;
}

/// The write data channel, as a master drives it.
pub(crate) trait WriteDataDrive: Channel {
    /// Drives the beat `beat` of `item`, or `wvalid` low, now.
    fn drive_beat(&mut self, beat: Option<(&Transaction, usize)>, config: &Config);
    /// Ticks until `wready` is high (`tick_until!`).
    async fn wait_ready(&mut self);
}

/// A response channel (B, R), as a master or a monitor samples it.
pub(crate) trait ResponseSample: Channel {
    const ACCESS: AccessType;
    /// Ticks until `valid` is high (`tick_until!`).
    async fn wait_valid(&mut self);
    /// Waits until `ready` is high, now or at a later edge.
    async fn wait_ready(&mut self);
    fn id(&self, config: &Config) -> u32;
    fn response(&self) -> Response;
    /// A read's data; `None` for a write's response.
    fn data(&self) -> Option<BigUint>;
    fn last(&self, config: &Config) -> bool;
}

/// A response channel's ready, as a master drives it.
pub(crate) trait ReadyDrive {
    fn set_ready(&mut self, ready: bool);
    /// The ready's value at rest.
    fn default_ready(config: &Config) -> bool;
    /// The delay before the ready of the beat `beat` of `item`.
    fn ready_delay(item: &Transaction, beat: usize) -> u32 {
        item.response_ready_delay.get(beat).copied().unwrap_or(0)
    }
}

/// A request channel's ready (AW, W, AR), as a slave drives it.
pub(crate) trait AcceptDrive: Channel {
    /// Ticks until `valid` is high (`tick_until!`).
    async fn wait_valid(&mut self);
    fn set_ready(&mut self, ready: bool);
    /// The ready's value at rest.
    fn default_ready(config: &Config) -> bool;
    /// How the ready's delay is drawn when no item gives it.
    fn ready_delay(config: &Config) -> DelayConfig;
}

/// A response channel (B, R), as a slave drives it.
pub(crate) trait ResponseDrive: Channel {
    /// Drives the beat `beat` of `item`'s response, or `valid` low, now.
    fn drive_beat(&mut self, beat: Option<(&Transaction, usize)>, config: &Config);
    /// Ticks until `ready` is high (`tick_until!`).
    async fn wait_ready(&mut self);
}

macro_rules! channel {
    ($($cb:ty),*) => {
        $(impl $crate::channel::Channel for $cb {
            async fn wait_cycles(&mut self, n: u32) {
                verald::prelude::tick!(self, u64::from(n));
            }
        })*
    };
}

/// `AddressSample` for a clocking block over `aw*` or `ar*`.
macro_rules! address_sample {
    ($cb:ty, $access:expr, $valid:ident, $ready:ident, $id:ident, $addr:ident, $len:ident,
     $size:ident, $burst:ident, $cache:ident, $prot:ident, $qos:ident) => {
        impl $crate::channel::AddressSample for $cb {
            const ACCESS: $crate::transaction::AccessType = $access;

            async fn wait_valid(&mut self) {
                verald::prelude::tick_until!(self.axi.$valid);
            }

            async fn wait_ready(&mut self) {
                self.wait(|c| c.axi.$ready).await;
            }

            fn sample(
                &self,
                item: &mut $crate::transaction::Transaction,
                config: &$crate::config::Config,
            ) {
                use verald_vip_common::resize;
                use $crate::axi_pkg;
                use $crate::config::Protocol;
                let a = &self.axi;
                item.access_type = $access;
                item.id = if config.id_width > 0 {
                    resize(&a.$id, axi_pkg::ID_WIDTH)
                } else {
                    0
                };
                item.address = resize(&a.$addr, axi_pkg::ADDRESS_WIDTH);
                match config.protocol {
                    Protocol::Axi4 => {
                        item.burst_length = u16::from(a.$len) + 1;
                        item.burst_size = a.$size;
                        item.burst_type = a.$burst;
                    }
                    Protocol::Axi4Lite => {
                        item.burst_length = 1;
                        item.burst_size = resize(&config.max_burst_size(), 3);
                        item.burst_type = axi_pkg::BurstType::Fixed;
                    }
                }
                item.set_cache(a.$cache, config);
                item.protection = a.$prot;
                item.qos = a.$qos;
            }
        }
    };
}

/// `AddressDrive` for a master's clocking block over `aw*` or `ar*`.
macro_rules! address_drive {
    ($cb:ty, $valid:ident, $ready:ident, $id:ident, $addr:ident, $len:ident, $size:ident,
     $burst:ident, $cache:ident, $prot:ident, $qos:ident) => {
        impl $crate::channel::AddressDrive for $cb {
            fn drive_request(
                &mut self,
                item: Option<&$crate::transaction::Transaction>,
                config: &$crate::config::Config,
            ) {
                use verald_vip_common::resize;
                use $crate::axi_pkg;
                let a = &mut self.axi;
                a.$valid = item.is_some();
                if let Some(item) = item {
                    a.$id = resize(&item.id, axi_pkg::ID_WIDTH);
                    a.$addr = resize(&item.address, axi_pkg::ADDRESS_WIDTH);
                    a.$len = item.burst_length.saturating_sub(1) as u8;
                    a.$size = item.burst_size;
                    a.$burst = item.burst_type;
                    a.$cache = item.cache(config);
                    a.$prot = item.protection;
                    a.$qos = item.qos;
                }
                self.drive();
            }

            async fn wait_ready(&mut self) {
                verald::prelude::tick_until!(self.axi.$ready);
            }
        }
    };
}

/// `WriteDataSample` for a clocking block over `w*`.
macro_rules! write_data_sample {
    ($cb:ty) => {
        impl $crate::channel::WriteDataSample for $cb {
            async fn wait_valid(&mut self) {
                verald::prelude::tick_until!(self.axi.wvalid);
            }

            async fn wait_ready(&mut self) {
                self.wait(|c| c.axi.wready).await;
            }

            fn sample(&self) -> (veryl_component::num_bigint::BigUint, u128) {
                use verald_vip_common::resize;
                use $crate::axi_pkg;
                (
                    resize(&self.axi.wdata, axi_pkg::DATA_WIDTH),
                    resize(&self.axi.wstrb, axi_pkg::STROBE_WIDTH),
                )
            }

            fn last(&self, config: &$crate::config::Config) -> bool {
                config.protocol == $crate::config::Protocol::Axi4Lite || self.axi.wlast
            }
        }
    };
}

/// `WriteDataDrive` for a master's clocking block over `w*`.
macro_rules! write_data_drive {
    ($cb:ty) => {
        impl $crate::channel::WriteDataDrive for $cb {
            fn drive_beat(
                &mut self,
                beat: Option<(&$crate::transaction::Transaction, usize)>,
                config: &$crate::config::Config,
            ) {
                use verald_vip_common::resize;
                use $crate::axi_pkg;
                let w = &mut self.axi;
                w.wvalid = beat.is_some();
                if let Some((item, beat)) = beat {
                    if let Some(data) = item.data.get(beat) {
                        w.wdata = resize(data, axi_pkg::DATA_WIDTH);
                    }
                    if let Some(strobe) = item.strobe.get(beat) {
                        w.wstrb = resize(strobe, axi_pkg::STROBE_WIDTH);
                    }
                    if config.protocol == $crate::config::Protocol::Axi4 {
                        w.wlast = beat + 1 == usize::from(item.burst_length);
                    }
                }
                self.drive();
            }

            async fn wait_ready(&mut self) {
                verald::prelude::tick_until!(self.axi.wready);
            }
        }
    };
}

/// `ResponseSample` for a clocking block over `b*`.
macro_rules! write_response_sample {
    ($cb:ty) => {
        impl $crate::channel::ResponseSample for $cb {
            const ACCESS: $crate::transaction::AccessType = $crate::transaction::AccessType::Write;

            async fn wait_valid(&mut self) {
                verald::prelude::tick_until!(self.axi.bvalid);
            }

            async fn wait_ready(&mut self) {
                self.wait(|c| c.axi.bready).await;
            }

            fn id(&self, config: &$crate::config::Config) -> u32 {
                if config.id_width > 0 {
                    verald_vip_common::resize(&self.axi.bid, $crate::axi_pkg::ID_WIDTH)
                } else {
                    0
                }
            }

            fn response(&self) -> $crate::axi_pkg::Response {
                self.axi.bresp
            }

            fn data(&self) -> Option<veryl_component::num_bigint::BigUint> {
                None
            }

            fn last(&self, _config: &$crate::config::Config) -> bool {
                true
            }
        }
    };
}

/// `ResponseSample` for a clocking block over `r*`.
macro_rules! read_response_sample {
    ($cb:ty) => {
        impl $crate::channel::ResponseSample for $cb {
            const ACCESS: $crate::transaction::AccessType = $crate::transaction::AccessType::Read;

            async fn wait_valid(&mut self) {
                verald::prelude::tick_until!(self.axi.rvalid);
            }

            async fn wait_ready(&mut self) {
                self.wait(|c| c.axi.rready).await;
            }

            fn id(&self, config: &$crate::config::Config) -> u32 {
                if config.id_width > 0 {
                    verald_vip_common::resize(&self.axi.rid, $crate::axi_pkg::ID_WIDTH)
                } else {
                    0
                }
            }

            fn response(&self) -> $crate::axi_pkg::Response {
                self.axi.rresp
            }

            fn data(&self) -> Option<veryl_component::num_bigint::BigUint> {
                Some(verald_vip_common::resize(
                    &self.axi.rdata,
                    $crate::axi_pkg::DATA_WIDTH,
                ))
            }

            fn last(&self, config: &$crate::config::Config) -> bool {
                config.protocol == $crate::config::Protocol::Axi4Lite || self.axi.rlast
            }
        }
    };
}

pub(crate) use {
    address_drive, address_sample, channel, read_response_sample, write_data_drive,
    write_data_sample, write_response_sample,
};
