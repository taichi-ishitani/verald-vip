//! The configuration of an AXI agent, as tvip's `tvip_axi_configuration`.

use std::fmt;

use verald::prelude::{AgentConfig, DefaultSequence, InstanceContext, Knob};
use verald_vip_common::{DelayConfig, Memory};

use crate::axi_pkg;
use crate::slave_agent::AxiSlaveSequencer;
use crate::slave_sequence::AxiSlaveDefaultSequence;

/// The protocol: AXI4, or AXI4-Lite (single beats, no ID, no QoS).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AxiProtocol {
    #[default]
    Axi4,
    Axi4Lite,
}

/// The order a slave responds in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AxiOrdering {
    InOrder,
    #[default]
    OutOfOrder,
}

/// The configuration of an AXI agent (master or slave). Not randomized,
/// unlike tvip's: a test sets the values it wants, and [`validate`]
/// checks them as tvip's constraints do. The delays and the readies at
/// rest are [`Knob`]s, which a test may change while it runs.
///
/// [`validate`]: AxiConfig::validate
#[derive(Clone)]
pub struct AxiConfig {
    /// Whether the agent drives the bus (a driver and a sequencer), or
    /// only watches it (a monitor).
    pub active: bool,
    /// The path the test module registered the driver's modport under
    /// (`tb.set_modport`): the master's, or the slave's. Its clock and reset
    /// (`<path>.aclk`, `<path>.areset`) are the bus's.
    pub driver_if: &'static str,
    /// The path of the monitor's modport.
    pub monitor_if: &'static str,
    pub protocol: AxiProtocol,
    /// The widths in use, at most the project's properties
    /// (`axi_pkg::ID_WIDTH`, ..). An ID width of 0: no ID.
    pub id_width: u32,
    pub address_width: u32,
    pub data_width: u32,
    pub max_burst_length: u16,
    /// The QoS values a request takes, inclusive.
    pub qos_range: (u8, u8),
    pub response_ordering: AxiOrdering,
    /// The responses a slave keeps outstanding; 0: no limit.
    pub outstanding_responses: u32,
    pub enable_response_interleaving: bool,
    pub min_interleave_size: u32,
    pub max_interleave_size: u32,
    /// The weights of the responses a slave draws.
    pub response_weight_okay: u32,
    pub response_weight_exokay: u32,
    pub response_weight_slave_error: u32,
    pub response_weight_decode_error: u32,
    pub request_start_delay: Knob<DelayConfig>,
    pub write_data_delay: Knob<DelayConfig>,
    pub response_start_delay: Knob<DelayConfig>,
    pub response_delay: Knob<DelayConfig>,
    /// A ready's value at rest, and its delay after a valid.
    pub default_awready: Knob<bool>,
    pub awready_delay: Knob<DelayConfig>,
    pub default_wready: Knob<bool>,
    pub wready_delay: Knob<DelayConfig>,
    pub default_bready: Knob<bool>,
    pub bready_delay: Knob<DelayConfig>,
    pub default_arready: Knob<bool>,
    pub arready_delay: Knob<DelayConfig>,
    pub default_rready: Knob<bool>,
    pub rready_delay: Knob<DelayConfig>,
    /// The sequence a slave's sequencer runs in the background: by
    /// default [`AxiSlaveDefaultSequence`], which answers every request.
    pub default_sequence: DefaultSequence<AxiSlaveSequencer>,
}

/// An active agent, AXI4 at the project's widths, bursts up to 256 beats,
/// out-of-order responses without limit or interleaving, every response
/// `OKAY`, no delays, the readies high at rest, and a slave answering by
/// [`AxiSlaveDefaultSequence`].
impl Default for AxiConfig {
    fn default() -> Self {
        AxiConfig {
            active: true,
            driver_if: "",
            monitor_if: "",
            protocol: AxiProtocol::Axi4,
            id_width: axi_pkg::ID_WIDTH,
            address_width: axi_pkg::ADDRESS_WIDTH,
            data_width: axi_pkg::DATA_WIDTH,
            max_burst_length: 256,
            qos_range: (0, 0),
            response_ordering: AxiOrdering::OutOfOrder,
            outstanding_responses: 0,
            enable_response_interleaving: false,
            min_interleave_size: 0,
            max_interleave_size: 0,
            response_weight_okay: 1,
            response_weight_exokay: 0,
            response_weight_slave_error: 0,
            response_weight_decode_error: 0,
            request_start_delay: Knob::default(),
            write_data_delay: Knob::default(),
            response_start_delay: Knob::default(),
            response_delay: Knob::default(),
            default_awready: Knob::new(true),
            awready_delay: Knob::default(),
            default_wready: Knob::new(true),
            wready_delay: Knob::default(),
            default_bready: Knob::new(true),
            bready_delay: Knob::default(),
            default_arready: Knob::new(true),
            arready_delay: Knob::default(),
            default_rready: Knob::new(true),
            rready_delay: Knob::default(),
            default_sequence: DefaultSequence::new(AxiSlaveDefaultSequence::new),
        }
    }
}

impl AgentConfig for AxiConfig {
    fn active(&self) -> bool {
        self.active
    }
}

/// What an agent keeps while it runs, as tvip's `tvip_axi_status`: the
/// slave's memory.
#[derive(Debug, Default)]
pub struct AxiStatus {
    /// What the writes a slave answered wrote, and its reads read: made at
    /// the slave agent's build, at the configuration's data width, unless
    /// the test set one first.
    pub memory: Option<Memory>,
}

/// The context the agent's parts share: the configuration and the status,
/// as an instance's (`AxiContext::from(config)`).
pub type AxiContext = InstanceContext<AxiConfig, AxiStatus>;

/// A setting out of its range, as [`AxiConfig::validate`] reports it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AxiConfigError(pub String);

impl fmt::Display for AxiConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "AXI configuration: {}", self.0)
    }
}

impl std::error::Error for AxiConfigError {}

impl AxiConfig {
    /// The width of a beat's strobe.
    pub fn strobe_width(&self) -> u32 {
        self.data_width / 8
    }

    /// The largest burst size (log2 of the bytes of a beat).
    pub fn max_burst_size(&self) -> u8 {
        (self.data_width / 8).trailing_zeros() as u8
    }

    /// Checks the settings, as tvip's constraints: the widths within the
    /// project's and AXI's, and AXI4-Lite's limits.
    pub fn validate(&self) -> Result<(), AxiConfigError> {
        let fail = |what: String| Err(AxiConfigError(what));
        if self.id_width > axi_pkg::ID_WIDTH {
            return fail(format!(
                "id_width {} is above the interface's {}",
                self.id_width,
                axi_pkg::ID_WIDTH
            ));
        }
        if !(1..=axi_pkg::ADDRESS_WIDTH).contains(&self.address_width) {
            return fail(format!(
                "address_width {} is not within 1..={}",
                self.address_width,
                axi_pkg::ADDRESS_WIDTH
            ));
        }
        if !(8..=axi_pkg::DATA_WIDTH).contains(&self.data_width)
            || !self.data_width.is_power_of_two()
        {
            return fail(format!(
                "data_width {} is not a power of two within 8..={}",
                self.data_width,
                axi_pkg::DATA_WIDTH
            ));
        }
        if !(1..=256).contains(&self.max_burst_length) {
            return fail(format!(
                "max_burst_length {} is not within 1..=256",
                self.max_burst_length
            ));
        }
        let (qos_min, qos_max) = self.qos_range;
        if qos_min > qos_max || qos_max > 15 {
            return fail(format!(
                "qos_range ({qos_min}, {qos_max}) is not in order within 0..=15"
            ));
        }
        if self.min_interleave_size > self.max_interleave_size {
            return fail(format!(
                "min_interleave_size {} is above max_interleave_size {}",
                self.min_interleave_size, self.max_interleave_size
            ));
        }
        if self.protocol == AxiProtocol::Axi4Lite {
            if !matches!(self.data_width, 32 | 64) {
                return fail(format!(
                    "AXI4-Lite's data_width is 32 or 64, not {}",
                    self.data_width
                ));
            }
            if self.max_burst_length != 1 {
                return fail("AXI4-Lite's max_burst_length is 1".into());
            }
            if self.qos_range != (0, 0) {
                return fail("AXI4-Lite has no QoS: qos_range is (0, 0)".into());
            }
            if self.response_ordering != AxiOrdering::InOrder {
                return fail("AXI4-Lite responds in order".into());
            }
        }
        Ok(())
    }
}
