//! The master's sequences: the base every one has, the protocol's methods
//! (tvip's access sequence and its write and read sequences), and the
//! proxy for calling them from a test.

use verald::prelude::*;
use veryl_component::num_bigint::BigUint;

use crate::AxiBurstType;
use crate::item::{AxiAccessType, AxiItem, AxiItemHandle};
use crate::master_agent::AxiMasterSequencer;

/// What every master sequence holds.
#[derive(Default)]
pub struct AxiMasterSeqBase {}

/// The master's protocol, for any sequence on its sequencer.
pub trait AxiMasterSequence:
    SequenceCore<Sequencer = AxiMasterSequencer> + HasBase<AxiMasterSeqBase>
{
    /// Sends `item` (a request, randomized in `request_mode`) and waits for
    /// its response, which it returns: tvip's access sequence. An error if
    /// a reset cut it short (`ResponseDropped`).
    async fn access(&mut self, mut item: AxiItem) -> Result<AxiItem, TestError> {
        item.need_response = true;
        let request = self.send(item).await?;
        Ok(self.get_response(&request).await?)
    }

    /// Sends `item` (a request) without waiting for its response, and
    /// returns its handle: the driver fills the response in, and marks its
    /// end (`item.end_event().wait_on().await`). An item with
    /// `need_response` also gets it back (`get_response`), or an error if
    /// a reset cut it short.
    async fn send(&mut self, mut item: AxiItem) -> Result<AxiItemHandle, TestError> {
        self.start_item(&mut item).await?;
        self.finish_item(item).await
    }

    /// A write of `data`, a beat each, from `address`: an incrementing
    /// burst of beats of the data's width, every byte written, the rest
    /// (ID, delays, ..) random. Returns the item with its response.
    async fn write(&mut self, address: u64, data: &[BigUint]) -> Result<AxiItem, TestError> {
        let mut item = self.request(AxiAccessType::Write, address, data.len())?;
        let strobe = full_strobe(self.config().strobe_width());
        item.data = data.to_vec();
        item.strobe = vec![strobe; data.len()];
        self.access(item).await
    }

    /// A read of `beats` beats from `address`, as `write`: returns the item
    /// with its data and responses.
    async fn read(&mut self, address: u64, beats: usize) -> Result<AxiItem, TestError> {
        let item = self.request(AxiAccessType::Read, address, beats)?;
        self.access(item).await
    }

    /// A request of the access, address and beats given, the rest random.
    #[doc(hidden)]
    fn request(
        &self,
        access: AxiAccessType,
        address: u64,
        beats: usize,
    ) -> Result<AxiItem, TestError> {
        let config = self.config();
        let beats = u16::try_from(beats)
            .map_err(|_| TestError::new(format!("{beats} beats are too many")))?;
        let size = config.max_burst_size();
        let mut item = AxiItem::default();
        item.request_mode();
        randomize_with!(item, &config, {
            access_type == { access };
            address == { address };
            burst_length == { beats };
            burst_size == { size };
            burst_type == AxiBurstType::Incrementing;
        })
        .map_err(|e| TestError::new(e.report()))?;
        Ok(item)
    }
}

impl<S> AxiMasterSequence for S where
    S: SequenceCore<Sequencer = AxiMasterSequencer> + HasBase<AxiMasterSeqBase>
{
}

/// The bytes of a beat all written.
fn full_strobe(width: u32) -> u128 {
    if width >= 128 {
        u128::MAX
    } else {
        (1u128 << width) - 1
    }
}

/// The master as a BFM: a sequence with no body, on which a test calls
/// `AxiMasterSequence`'s methods as tasks.
#[sequence(sequencer = AxiMasterSequencer, base = AxiMasterSeqBase, proxy)]
pub struct AxiMasterBfm {}
