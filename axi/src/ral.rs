//! The bus for Verald's register model: the front door, on the master's
//! sequencer, and the subscriber predicting a model from the monitor's
//! items. AXI4-Lite only: an access is single beats, each register's
//! bytes on the lanes of their addresses.

use verald::bnum::types::U1024;
use verald::prelude::*;
use verald::tb::ral::ral_subscriber;

use crate::AxiResponse;
use crate::config::{AxiConfig, AxiContext, AxiProtocol};
use crate::item::{AxiAccessType, AxiItem, AxiItemHandle};
use crate::master_agent::AxiMasterSequencer;
use crate::master_sequence::{AxiMasterBfm, AxiMasterSequence};

/// Each access as single beats through the master's BFM, a beat per bus
/// word the register covers: a register narrower than the bus on the
/// lanes of its address, its bytes alone written (the strobes). An
/// error for AXI4, and for a register crossing a bus word.
impl RalFrontdoor for AxiMasterSequencer {
    async fn ral_access(
        sequencer: &SequencerHandle<Self>,
        access: &mut RalAccess<'_>,
    ) -> Result<(), TestError> {
        let mut bus = AxiMasterBfm::new(sequencer);
        let config = bus.config();
        lite_only(&config, "front door")?;
        let bus_bytes = config.strobe_width() as usize;
        let beat_bytes = access.n_bytes.min(bus_bytes);
        let mut status = Status::Ok;
        for mut beat in access.beats::<U1024, u128>(beat_bytes) {
            let lane = lane(beat.addr(), beat_bytes, bus_bytes)?;
            let shift = (lane * 8) as u32;
            let response = match beat.direction() {
                Direction::Write => {
                    let mut item = bus.request(AxiAccessType::Write, beat.addr(), 1)?;
                    item.data = vec![beat.data() << shift];
                    item.strobe = vec![beat.byte_enable() << lane];
                    bus.access(item).await?.response
                }
                Direction::Read => {
                    let item = bus.read(beat.addr(), 1).await?;
                    beat.set_data(item.data[0] >> shift);
                    item.response
                }
            };
            status |= status_of(&response);
        }
        access.status = status;
        Ok(())
    }
}

/// Predicts the model `M` from the monitor's items (the agent's analysis
/// port), its mirrors reset at each reset of the bus. An error at its
/// build for AXI4.
#[component(subscriber)]
#[ral_subscriber]
pub struct AxiRalSubscriber<M: RalModel> {
    #[context]
    context: AxiContext,
    #[ral_model]
    model: RalModelRef<M>,
}

#[component(subscriber, passive)]
#[ral_subscriber]
impl<M: RalModel> Component for AxiRalSubscriber<M> {
    type Context = AxiContext;

    fn build(scope: &Scope, context: AxiContext) -> Result<Self, TestError> {
        let config = context.config();
        lite_only(config, "subscriber")?;
        scope.reset(&format!("{}.areset", config.monitor_if))?;
        Ok(AxiRalSubscriber {
            context,
            model: RalModelRef::new(),
        })
    }
}

impl<M: RalModel> RalSubscriber for AxiRalSubscriber<M> {
    type Item = AxiItemHandle;

    fn convert(&self, item: &AxiItemHandle) -> Vec<RalObserved> {
        let bus_bytes = self.context.config().strobe_width() as usize;
        vec![observed(&item.borrow(), bus_bytes)]
    }
}

/// An error for a protocol other than AXI4-Lite.
fn lite_only(config: &AxiConfig, what: &str) -> Result<(), TestError> {
    if config.protocol == AxiProtocol::Axi4Lite {
        Ok(())
    } else {
        Err(TestError::new(format!(
            "the register model's {what} is for AXI4-Lite, not {:?}",
            config.protocol
        )))
    }
}

/// The lane of a beat of `beat_bytes` at `addr`: an error if it crosses a
/// bus word.
fn lane(addr: u64, beat_bytes: usize, bus_bytes: usize) -> Result<usize, TestError> {
    let lane = (addr % bus_bytes as u64) as usize;
    if lane + beat_bytes > bus_bytes {
        return Err(TestError::new(format!(
            "the access of {beat_bytes} bytes at {addr:#x} crosses a {bus_bytes}-byte bus word"
        )));
    }
    Ok(lane)
}

/// An error response for SLVERR and DECERR.
fn status_of(response: &[AxiResponse]) -> Status {
    let error = response
        .iter()
        .any(|r| matches!(r, AxiResponse::SlaveError | AxiResponse::DecodeError));
    if error { Status::Error } else { Status::Ok }
}

/// A single beat as the bytes from its address to the end of its bus word,
/// a write's enabled by its strobes.
fn observed(item: &AxiItem, bus_bytes: usize) -> RalObserved {
    let lane = (item.address % bus_bytes as u64) as usize;
    let n_bytes = bus_bytes - lane;
    let words = n_bytes.div_ceil(8);
    let data = item.data.first().copied().unwrap_or_default() >> (lane * 8) as u32;
    let direction = if item.is_write() {
        Direction::Write
    } else {
        Direction::Read
    };
    let mut observed = RalObserved::new(
        item.address,
        &data,
        n_bytes,
        direction,
        status_of(&item.response),
    );
    observed.data.truncate(words);
    if item.is_write() {
        let strobe = item.strobe.first().copied().unwrap_or(0) >> lane;
        observed.byte_enable = (0..words).map(|w| (strobe >> (w * 8)) as u8).collect();
    }
    observed
}

#[cfg(test)]
mod tests {
    use verald::bnum::cast::As;

    use super::*;

    fn beat(access_type: AxiAccessType, address: u64, data: u64, strobe: u128) -> AxiItem {
        AxiItem {
            access_type,
            address,
            burst_length: 1,
            data: vec![data.as_()],
            strobe: if access_type == AxiAccessType::Write {
                vec![strobe]
            } else {
                Vec::new()
            },
            response: vec![AxiResponse::Okay],
            ..Default::default()
        }
    }

    #[test]
    fn a_write_on_the_upper_lanes_is_its_address_s_bytes() {
        // 64-bit bus, a 32-bit register at 0x4: lanes 4 to 7
        let item = beat(AxiAccessType::Write, 0x1004, 0x1234_5678_0000_0000, 0xf0);
        let observed = observed(&item, 8);
        assert_eq!(observed.addr, 0x1004);
        assert_eq!(observed.n_bytes, 4);
        assert_eq!(observed.data, [0x1234_5678]);
        assert_eq!(observed.byte_enable, [0x0f]);
        assert_eq!(observed.status, Status::Ok);
    }

    #[test]
    fn a_read_enables_every_byte_and_an_error_response_is_kept() {
        let mut item = beat(AxiAccessType::Read, 0x2000, 0xabcd, 0);
        item.response = vec![AxiResponse::SlaveError];
        let observed = observed(&item, 4);
        assert_eq!((observed.n_bytes, observed.data.clone()), (4, vec![0xabcd]));
        assert!(observed.byte_enable.is_empty());
        assert_eq!(observed.status, Status::Error);
    }

    #[test]
    fn a_beat_crossing_a_bus_word_is_an_error() {
        assert_eq!(lane(0x4, 4, 8).unwrap(), 4);
        assert_eq!(lane(0x8, 8, 8).unwrap(), 0);
        assert!(lane(0x6, 4, 8).is_err());
    }
}
