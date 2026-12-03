//! The master's sequences: the base every one has, the protocol's methods
//! (tvip's access sequence and its write and read sequences), and the
//! proxy for calling them from a test.

use verald::prelude::*;
use veryl_component::num_bigint::BigUint;

use crate::axi_pkg::BurstType;
use crate::master_agent::MasterSequencer;
use crate::transaction::{AccessType, Transaction};

/// What every master sequence holds.
#[derive(Default)]
pub struct MasterSeqBase {}

/// The master's protocol, for any sequence on its sequencer.
pub trait MasterSequence:
    SequenceCore<Sequencer = MasterSequencer> + HasBase<MasterSeqBase>
{
    /// Sends `item` (a request, randomized in `request_mode`) and waits for
    /// its response, which it returns: tvip's access sequence.
    async fn access(&mut self, mut item: Transaction) -> Result<Transaction, TestError> {
        item.need_response = true;
        self.start_item(&mut item).await?;
        let request = self.finish_item(item).await?;
        Ok(self.get_response(&request).await)
    }

    /// A write of `data`, a beat each, from `address`: an incrementing
    /// burst of beats of the data's width, every byte written, the rest
    /// (ID, delays, ..) random. Returns the item with its response.
    async fn write(&mut self, address: u64, data: &[BigUint]) -> Result<Transaction, TestError> {
        let mut item = self.request(AccessType::Write, address, data.len())?;
        let strobe = full_strobe(self.config().strobe_width());
        item.data = data.to_vec();
        item.strobe = vec![strobe; data.len()];
        self.access(item).await
    }

    /// A read of `beats` beats from `address`, as `write`: returns the item
    /// with its data and responses.
    async fn read(&mut self, address: u64, beats: usize) -> Result<Transaction, TestError> {
        let item = self.request(AccessType::Read, address, beats)?;
        self.access(item).await
    }

    /// A request of the access, address and beats given, the rest random.
    #[doc(hidden)]
    fn request(
        &self,
        access: AccessType,
        address: u64,
        beats: usize,
    ) -> Result<Transaction, TestError> {
        let config = self.config();
        let beats = u16::try_from(beats)
            .map_err(|_| TestError::new(format!("{beats} beats are too many")))?;
        let size = config.max_burst_size();
        let mut item = Transaction::default();
        item.request_mode();
        randomize_with!(item, &config, {
            access_type == { access };
            address == { address };
            burst_length == { beats };
            burst_size == { size };
            burst_type == BurstType::Incrementing;
        })
        .map_err(|e| TestError::new(e.report()))?;
        Ok(item)
    }
}

impl<S> MasterSequence for S where
    S: SequenceCore<Sequencer = MasterSequencer> + HasBase<MasterSeqBase>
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
/// `MasterSequence`'s methods as tasks.
#[sequence(sequencer = MasterSequencer, base = MasterSeqBase, proxy)]
pub struct MasterBfm {}
