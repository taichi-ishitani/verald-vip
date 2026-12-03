//! An AXI transaction, as tvip's `tvip_axi_item` with its master's and
//! slave's variants.

use veryl_component::num_bigint::BigUint;

use verald::prelude::{ItemEvent, RandEnum, constraint_fn, constraints, randomize, sequence_item};
use verald::random::{ConstraintName, FieldName};
use verald_vip_common::delay_constraint;

use crate::axi_pkg::{BurstSize, BurstType, Response};
use crate::config::{Config, Protocol};

/// A write or a read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, RandEnum)]
pub enum AccessType {
    #[default]
    Write,
    Read,
}

/// The memory type of a request, carried by its cache bits (`AxCACHE`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, RandEnum)]
pub enum MemoryType {
    #[default]
    DeviceNonBufferable,
    DeviceBufferable,
    NormalNonCacheableNonBufferable,
    NormalNonCacheableBufferable,
    WriteThroughNoAllocate,
    WriteThroughReadAllocate,
    WriteThroughWriteAllocate,
    WriteThroughReadWriteAllocate,
    WriteBackNoAllocate,
    WriteBackReadAllocate,
    WriteBackWriteAllocate,
    WriteBackReadWriteAllocate,
}

use MemoryType::*;

/// The memory types with their `AWCACHE` and `ARCACHE` (AXI's table of
/// memory types). Two types may share a value; decoding takes the first.
const CACHES: [(MemoryType, u8, u8); 12] = [
    (DeviceNonBufferable, 0b0000, 0b0000),
    (DeviceBufferable, 0b0001, 0b0001),
    (NormalNonCacheableNonBufferable, 0b0010, 0b0010),
    (NormalNonCacheableBufferable, 0b0011, 0b0011),
    (WriteThroughNoAllocate, 0b0110, 0b1010),
    (WriteThroughReadAllocate, 0b0110, 0b1110),
    (WriteThroughWriteAllocate, 0b1110, 0b1010),
    (WriteThroughReadWriteAllocate, 0b1110, 0b1110),
    (WriteBackNoAllocate, 0b0111, 0b1011),
    (WriteBackReadAllocate, 0b0111, 0b1111),
    (WriteBackWriteAllocate, 0b1111, 0b1011),
    (WriteBackReadWriteAllocate, 0b1111, 0b1111),
];

impl MemoryType {
    /// Its cache bits for a write (`AWCACHE`) or a read (`ARCACHE`).
    pub fn encode(self, access: AccessType) -> u8 {
        let (_, aw, ar) = CACHES[self as usize];
        match access {
            AccessType::Write => aw,
            AccessType::Read => ar,
        }
    }

    /// The memory type of cache bits; `None` for bits of none.
    pub fn decode(cache: u8, access: AccessType) -> Option<Self> {
        CACHES
            .iter()
            .find(|&&(t, ..)| t.encode(access) == cache)
            .map(|&(t, ..)| t)
    }
}

/// The events of an item's channels, each holding its time:
/// `item.event(EventKind::ResponseEnd).wait_on().await`. The item's
/// `Transfer::Begin` is at the first channel's begin (the address's, or a
/// write's data before it), its `Transfer::End` at the response's end.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ItemEvent)]
pub enum EventKind {
    AddressBegin,
    AddressEnd,
    WriteDataBegin,
    WriteDataEnd,
    ResponseBegin,
    ResponseEnd,
}

pub(crate) fn begin_address(item: &TransactionHandle) {
    if !item.began() {
        item.mark_begin();
    }
    item.trigger(EventKind::AddressBegin);
}

pub(crate) fn end_address(item: &TransactionHandle) {
    item.trigger(EventKind::AddressEnd);
}

pub(crate) fn begin_write_data(item: &TransactionHandle) {
    if !item.began() {
        item.mark_begin();
    }
    item.trigger(EventKind::WriteDataBegin);
}

pub(crate) fn end_write_data(item: &TransactionHandle) {
    item.trigger(EventKind::WriteDataEnd);
}

pub(crate) fn begin_response(item: &TransactionHandle) {
    item.trigger(EventKind::ResponseBegin);
}

pub(crate) fn end_response(item: &TransactionHandle) {
    item.trigger(EventKind::ResponseEnd);
    item.mark_end();
}

/// Whether the request has ended: its address, and a write's data.
pub fn request_ended(item: &TransactionHandle) -> bool {
    item.is_on(EventKind::AddressEnd)
        && (item.borrow().is_read() || item.is_on(EventKind::WriteDataEnd))
}

/// The bytes of a beat of a burst size.
pub fn burst_bytes(size: BurstSize) -> usize {
    1 << (size as u8)
}

/// Whether a burst stays within its 4KB page: its start, aligned to the
/// beat, plus its bytes.
#[constraint_fn]
fn within_4kb(address: u64, burst_length: u16, burst_size: u8) -> bool {
    let bytes: u16 = { 1u16 } << burst_size;
    (address & (4096 - bytes)) + burst_length * bytes <= 4096
}

/// An AXI transaction: its request (address, burst, write data) and its
/// response, with the delays a master or a slave drives it with.
///
/// The constraints are tvip's, on the configuration given as the
/// randomization's context. A master's sequence randomizes the request
/// ([`request_mode`]), a slave's the response to a request
/// ([`response_mode`]).
///
/// [`request_mode`]: Transaction::request_mode
/// [`response_mode`]: Transaction::response_mode
#[randomize(context = Config)]
#[sequence_item]
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Transaction {
    #[rand]
    pub access_type: AccessType,
    #[rand]
    pub id: u32,
    #[rand]
    pub address: u64,
    /// Beats, 1 to 256 (`AxLEN + 1`).
    #[rand]
    pub burst_length: u16,
    #[rand]
    pub burst_size: BurstSize,
    #[rand]
    pub burst_type: BurstType,
    #[rand]
    pub memory_type: MemoryType,
    /// `AxPROT`.
    #[rand]
    pub protection: u8,
    #[rand]
    pub qos: u8,
    /// A beat each, at most 1024 bits.
    #[rand(width = 1024)]
    pub data: Vec<BigUint>,
    #[rand]
    pub strobe: Vec<u128>,
    /// A beat each for a read, one for a write.
    #[rand]
    pub response: Vec<Response>,
    /// Cycles before the address (a master), or before the response (a
    /// slave).
    #[rand]
    pub start_delay: u32,
    /// Cycles before each write data beat.
    #[rand]
    pub write_data_delay: Vec<u32>,
    /// Cycles before each response beat.
    #[rand]
    pub response_delay: Vec<u32>,
    /// Cycles before the slave's address ready.
    #[rand]
    pub address_ready_delay: u32,
    /// Cycles before the slave's ready of each write data beat.
    #[rand]
    pub write_data_ready_delay: Vec<u32>,
    /// Cycles before the master's ready of each response beat.
    #[rand]
    pub response_ready_delay: Vec<u32>,
    /// Whether the master's sequence waits for the response.
    #[rand]
    pub need_response: bool,
}

#[constraints]
impl Transaction {
    /// The access and the length first: the arrays are then solved with
    /// them as constants, each element alone where its constraints allow.
    fn solve_order() {
        solve_before(
            [access_type, burst_length],
            [
                data,
                strobe,
                response,
                write_data_delay,
                response_delay,
                write_data_ready_delay,
                response_ready_delay,
            ],
        );
    }

    // ---- the request ----

    fn valid_id() {
        id >> { context.id_width } == 0;
    }

    fn valid_address() {
        address >> { context.address_width } == 0;
    }

    fn valid_burst_length() {
        burst_length >= 1;
        burst_length <= { context.max_burst_length };
    }

    fn valid_burst_size() {
        if { context.protocol == Protocol::Axi4 } {
            burst_size <= { context.max_burst_size() };
        } else {
            burst_size == { context.max_burst_size() };
        }
    }

    fn boundary_4kb() {
        within_4kb(address, burst_length, burst_size);
    }

    fn valid_memory_type() {
        if { context.protocol == Protocol::Axi4Lite } {
            memory_type == MemoryType::DeviceNonBufferable;
        }
    }

    fn valid_protection() {
        protection <= 7;
    }

    fn valid_qos() {
        qos >= { context.qos_range.0 };
        qos <= { context.qos_range.1 };
    }

    fn valid_write_data() {
        if access_type == AccessType::Write {
            data.len() == burst_length;
        } else {
            data.len() == 0;
        }
        for i in 0..data.len() {
            data[i] >> { context.data_width } == 0;
        }
    }

    fn valid_strobe() {
        if access_type == AccessType::Write {
            strobe.len() == burst_length;
        } else {
            strobe.len() == 0;
        }
        for i in 0..strobe.len() {
            strobe[i] >> { context.strobe_width() } == 0;
        }
    }

    fn address_start_delay() {
        delay_constraint(start_delay, { context.request_start_delay.get() });
    }

    fn write_data_delays() {
        if access_type == AccessType::Write {
            write_data_delay.len() == burst_length;
        } else {
            write_data_delay.len() == 0;
        }
        for i in 0..write_data_delay.len() {
            delay_constraint(write_data_delay[i], { context.write_data_delay.get() });
        }
    }

    fn response_ready_delays() {
        if access_type == AccessType::Write {
            response_ready_delay.len() == 1;
        } else {
            response_ready_delay.len() == burst_length;
        }
        for i in 0..response_ready_delay.len() {
            if access_type == AccessType::Write {
                delay_constraint(response_ready_delay[i], { context.bready_delay.get() });
            } else {
                delay_constraint(response_ready_delay[i], { context.rready_delay.get() });
            }
        }
    }

    fn request_need_response() {
        soft(!need_response);
    }

    // ---- the response ----

    fn valid_read_data() {
        data.len() == burst_length;
        for i in 0..data.len() {
            data[i] >> { context.data_width } == 0;
        }
    }

    fn valid_response() {
        if access_type == AccessType::Write {
            response.len() == 1;
        } else {
            response.len() == burst_length;
        }
        for i in 0..response.len() {
            dist!(response[i],
                Response::Okay => each { context.response_weight_okay },
                Response::Exokay => each { context.response_weight_exokay },
                Response::SlaveError => each { context.response_weight_slave_error },
                Response::DecodeError => each { context.response_weight_decode_error });
        }
    }

    fn address_ready_delays() {
        if access_type == AccessType::Write {
            delay_constraint(address_ready_delay, { context.awready_delay.get() });
        } else {
            delay_constraint(address_ready_delay, { context.arready_delay.get() });
        }
    }

    fn write_data_ready_delays() {
        if access_type == AccessType::Write {
            write_data_ready_delay.len() == burst_length;
        } else {
            write_data_ready_delay.len() == 0;
        }
        for i in 0..write_data_ready_delay.len() {
            delay_constraint(write_data_ready_delay[i], { context.wready_delay.get() });
        }
    }

    fn response_start_delay() {
        delay_constraint(start_delay, { context.response_start_delay.get() });
    }

    fn response_delays() {
        if access_type == AccessType::Write {
            response_delay.len() == 1;
        } else {
            response_delay.len() == burst_length;
        }
        for i in 0..response_delay.len() {
            delay_constraint(response_delay[i], { context.response_delay.get() });
        }
    }

    fn response_need_response() {
        soft(need_response);
    }
}

/// The fields of the request, and of the response.
const REQUEST_FIELDS: [FieldName; 12] = [
    Transaction::ACCESS_TYPE,
    Transaction::ID,
    Transaction::ADDRESS,
    Transaction::BURST_LENGTH,
    Transaction::BURST_SIZE,
    Transaction::BURST_TYPE,
    Transaction::MEMORY_TYPE,
    Transaction::PROTECTION,
    Transaction::QOS,
    Transaction::STROBE,
    Transaction::WRITE_DATA_DELAY,
    Transaction::RESPONSE_READY_DELAY,
];
const RESPONSE_FIELDS: [FieldName; 4] = [
    Transaction::RESPONSE,
    Transaction::RESPONSE_DELAY,
    Transaction::ADDRESS_READY_DELAY,
    Transaction::WRITE_DATA_READY_DELAY,
];
const REQUEST_CONSTRAINTS: [ConstraintName; 13] = [
    Transaction::VALID_ID,
    Transaction::VALID_ADDRESS,
    Transaction::VALID_BURST_LENGTH,
    Transaction::VALID_BURST_SIZE,
    Transaction::BOUNDARY_4KB,
    Transaction::VALID_MEMORY_TYPE,
    Transaction::VALID_PROTECTION,
    Transaction::VALID_QOS,
    Transaction::VALID_WRITE_DATA,
    Transaction::VALID_STROBE,
    Transaction::ADDRESS_START_DELAY,
    Transaction::WRITE_DATA_DELAYS,
    Transaction::RESPONSE_READY_DELAYS,
];
const RESPONSE_CONSTRAINTS: [ConstraintName; 6] = [
    Transaction::VALID_READ_DATA,
    Transaction::VALID_RESPONSE,
    Transaction::ADDRESS_READY_DELAYS,
    Transaction::WRITE_DATA_READY_DELAYS,
    Transaction::RESPONSE_START_DELAY,
    Transaction::RESPONSE_DELAYS,
];

impl Transaction {
    /// For a master's sequence: the request is randomized, and the
    /// response's fields are left as they are (tvip's master item).
    pub fn request_mode(&mut self) -> &mut Self {
        self.rand_on_all();
        for f in RESPONSE_FIELDS {
            self.rand_off(f);
        }
        for c in REQUEST_CONSTRAINTS {
            self.constraint_on(c);
        }
        for c in RESPONSE_CONSTRAINTS {
            self.constraint_off(c);
        }
        self.constraint_on(Transaction::REQUEST_NEED_RESPONSE);
        self.constraint_off(Transaction::RESPONSE_NEED_RESPONSE);
        self
    }

    /// For a slave's sequence: the response to the request this item
    /// holds is randomized, the request left as it is (tvip's slave item).
    /// The data is randomized for a read only.
    pub fn response_mode(&mut self) -> &mut Self {
        self.rand_on_all();
        for f in REQUEST_FIELDS {
            self.rand_off(f);
        }
        let read = self.is_read();
        if read {
            self.rand_on(Transaction::DATA);
            self.constraint_on(Transaction::VALID_READ_DATA);
        } else {
            self.rand_off(Transaction::DATA);
            self.constraint_off(Transaction::VALID_READ_DATA);
        }
        for c in REQUEST_CONSTRAINTS {
            self.constraint_off(c);
        }
        for c in &RESPONSE_CONSTRAINTS[1..] {
            self.constraint_on(*c);
        }
        self.constraint_off(Transaction::REQUEST_NEED_RESPONSE);
        self.constraint_on(Transaction::RESPONSE_NEED_RESPONSE);
        self
    }

    pub fn is_write(&self) -> bool {
        self.access_type == AccessType::Write
    }

    pub fn is_read(&self) -> bool {
        self.access_type == AccessType::Read
    }

    /// `AxCACHE` of the request; 0 for AXI4-Lite.
    pub fn cache(&self, config: &Config) -> u8 {
        match config.protocol {
            Protocol::Axi4 => self.memory_type.encode(self.access_type),
            Protocol::Axi4Lite => 0,
        }
    }

    /// Sets the memory type from `AxCACHE`; a value of no type leaves it.
    pub fn set_cache(&mut self, cache: u8, config: &Config) {
        self.memory_type = match config.protocol {
            Protocol::Axi4 => {
                MemoryType::decode(cache, self.access_type).unwrap_or(self.memory_type)
            }
            Protocol::Axi4Lite => MemoryType::DeviceNonBufferable,
        };
    }
}
