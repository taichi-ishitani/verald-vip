//! The slave's sequences: the base every one has, the protocol's methods,
//! and the default sequence, which answers every request (tvip's slave
//! default sequence).

use verald::prelude::*;

use crate::slave_agent::SlaveSequencer;
use crate::transaction::{TransactionHandle, burst_bytes};

/// What every slave sequence holds.
#[derive(Default)]
pub struct SlaveSeqBase {}

/// The slave's protocol, for any sequence on its sequencer. A request
/// (`get_request`, at its address's begin) is the monitor's item: its
/// response is randomized in it, and the same item is sent back to the
/// driver, which answers with it.
pub trait SlaveSequence: SequenceCore<Sequencer = SlaveSequencer> + HasBase<SlaveSeqBase> {
    /// Randomizes the response to `request` in it (`response_mode`): the
    /// ready delays, the start and beat delays, the responses and a read's
    /// data.
    fn randomize_response(&self, request: &TransactionHandle) -> Result<(), TestError> {
        let mut item = request.borrow_mut();
        item.response_mode();
        self.randomize_item(&mut *item)
            .map_err(|e| TestError::new(e.report()))
    }

    /// Puts into a read's data the beats the memory holds (those written
    /// before), as tvip's default sequence; the others keep their random
    /// data.
    fn read_memory(&self, request: &TransactionHandle) {
        let mut item = request.borrow_mut();
        if !item.is_read() {
            return;
        }
        let sequencer = self.sequencer();
        let status = sequencer.context().status();
        let Some(memory) = status.memory.as_ref() else {
            return;
        };
        let size = burst_bytes(item.burst_size);
        let address = item.address;
        for (beat, data) in item.data.iter_mut().enumerate() {
            if memory.exists(size, address, beat) {
                *data = memory.get(size, address, beat);
            }
        }
    }

    /// Sends `request`, its response set, to the driver.
    async fn respond(&mut self, request: TransactionHandle) -> Result<(), TestError> {
        let mut item = request;
        self.start_item(&mut item).await?;
        self.finish_item(item).await?;
        Ok(())
    }
}

impl<S> SlaveSequence for S where S: SequenceCore<Sequencer = SlaveSequencer> + HasBase<SlaveSeqBase>
{}

/// Answers every request as it comes: its response random by the
/// configuration, a read's data from the memory where written.
#[sequence(sequencer = SlaveSequencer, base = SlaveSeqBase)]
pub struct SlaveDefaultSequence {}

impl Sequence for SlaveDefaultSequence {
    async fn body(&mut self) -> Result<(), TestError> {
        loop {
            let request = self.get_request().await;
            self.randomize_response(&request)?;
            self.read_memory(&request);
            self.respond(request).await?;
        }
    }
}
