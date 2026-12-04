//! What a response collects beat by beat, as tvip's `tvip_axi_payload_store`.

use std::cell::RefCell;
use std::collections::{HashMap, VecDeque};

use veryl_component::num_bigint::BigUint;

use crate::AxiResponse;
use crate::item::AxiItemHandle;

/// An item waiting for its response, and the beats it has had.
pub(crate) struct Payload {
    pub item: AxiItemHandle,
    responses: Vec<AxiResponse>,
    data: Vec<BigUint>,
}

impl Payload {
    pub fn new(item: AxiItemHandle) -> Self {
        Payload {
            item,
            responses: Vec::new(),
            data: Vec::new(),
        }
    }

    /// The beats received.
    pub fn beats(&self) -> usize {
        self.responses.len()
    }

    /// Stores a beat: its response, and a read's data.
    pub fn store(&mut self, response: AxiResponse, data: Option<BigUint>) {
        self.responses.push(response);
        if let Some(data) = data {
            self.data.push(data);
        }
    }

    /// Puts the beats into the item.
    pub fn pack(self) -> AxiItemHandle {
        {
            let mut item = self.item.borrow_mut();
            item.response = self.responses;
            if item.is_read() {
                item.data = self.data;
            }
        }
        self.item
    }
}

/// The items waiting for their responses, by ID, in order.
#[derive(Default)]
pub(crate) struct ResponseStore {
    by_id: RefCell<HashMap<u32, VecDeque<Payload>>>,
}

impl ResponseStore {
    pub fn push(&self, item: AxiItemHandle) {
        let id = item.borrow().id;
        self.by_id
            .borrow_mut()
            .entry(id)
            .or_default()
            .push_back(Payload::new(item));
    }

    /// The oldest item waiting with `id`.
    pub fn front(&self, id: u32) -> Option<AxiItemHandle> {
        let by_id = self.by_id.borrow();
        by_id.get(&id)?.front().map(|p| p.item.clone())
    }

    /// The beats the oldest item with `id` has had.
    pub fn beats(&self, id: u32) -> usize {
        let by_id = self.by_id.borrow();
        by_id
            .get(&id)
            .and_then(|q| q.front())
            .map_or(0, Payload::beats)
    }

    /// Stores a beat to the oldest item with `id`; at the last beat, takes
    /// the item out, its beats packed.
    pub fn store(
        &self,
        id: u32,
        response: AxiResponse,
        data: Option<BigUint>,
        last: bool,
    ) -> Option<AxiItemHandle> {
        let mut by_id = self.by_id.borrow_mut();
        let queue = by_id.get_mut(&id)?;
        queue.front_mut()?.store(response, data);
        if last {
            queue.pop_front().map(Payload::pack)
        } else {
            None
        }
    }

    /// Empties the store at a reset, ending the items left, which it
    /// returns.
    pub fn clear(&self) -> Vec<AxiItemHandle> {
        let mut items = Vec::new();
        for (_, queue) in self.by_id.borrow_mut().drain() {
            for payload in queue {
                end_unfinished(&payload.item);
                items.push(payload.item);
            }
        }
        items
    }
}

/// Ends an item a reset cut short, as tvip's `end_tr` at a reset.
pub(crate) fn end_unfinished(item: &AxiItemHandle) {
    if !item.ended() {
        item.mark_end();
    }
}
