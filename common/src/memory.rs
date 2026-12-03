//! A sparse memory of bytes written with strobes, as tvip's `tvip_memory`.

use std::collections::HashMap;

use verald::random::urandom;
use veryl_component::num_bigint::BigUint;

/// The bytes of a line: as many as the widest bus's (1024 bits). A beat
/// never crosses a line: it starts aligned to its size, which is at most
/// the bus's bytes, which divide a line's.
const LINE_BYTES: usize = 128;

/// What a byte never written reads as.
#[derive(Clone, Debug)]
pub enum DefaultData {
    /// The byte of this value on the byte's lane (the default: 0).
    Value(BigUint),
    /// A random byte at each read (tvip's `default_data` left unknown).
    Random,
}

impl Default for DefaultData {
    fn default() -> Self {
        DefaultData::Value(BigUint::ZERO)
    }
}

/// A sparse memory behind a bus of `byte_width` bytes, read and written a
/// beat at a time: the beat `index` of a burst of `burst_size`-byte beats
/// from `base`, its bytes on their lanes of the bus's data (the address
/// modulo the bus's bytes), written where the strobe is set.
///
/// Kept in lines of 128 bytes with a mask of the bytes written, so a beat
/// looks up one line.
#[derive(Debug)]
pub struct Memory {
    lines: HashMap<u64, Line>,
    byte_width: usize,
    default: DefaultData,
    /// `default` as bytes of the bus, when a value.
    default_bytes: [u8; LINE_BYTES],
}

#[derive(Debug)]
struct Line {
    bytes: [u8; LINE_BYTES],
    written: u128,
}

impl Memory {
    /// A memory behind a bus of `byte_width` bytes, its bytes reading 0
    /// until written.
    ///
    /// # Panics
    ///
    /// Unless `byte_width` is a power of two up to 128.
    pub fn new(byte_width: usize) -> Self {
        assert!(
            byte_width.is_power_of_two() && byte_width <= LINE_BYTES,
            "a memory's byte width ({byte_width}) must be a power of two up to {LINE_BYTES}"
        );
        Memory {
            lines: HashMap::new(),
            byte_width,
            default: DefaultData::default(),
            default_bytes: [0; LINE_BYTES],
        }
    }

    /// What the bytes never written read as.
    pub fn set_default(&mut self, default: DefaultData) {
        self.default_bytes = match &default {
            DefaultData::Value(value) => to_bytes(value),
            DefaultData::Random => [0; LINE_BYTES],
        };
        self.default = default;
    }

    pub fn byte_width(&self) -> usize {
        self.byte_width
    }

    /// Writes a beat: the bytes of `data` on the beat's lanes, where
    /// `strobe` is set.
    pub fn put(
        &mut self,
        data: &BigUint,
        strobe: u128,
        burst_size: usize,
        base: u64,
        index: usize,
    ) {
        let start = self.start_address(burst_size, base, index);
        let (key, offset) = split(start);
        // The beat's lanes: `burst_size` bytes from the start's, within the
        // bus's.
        let first_lane = self.lane(start);
        let lanes = (u128::MAX >> (LINE_BYTES - burst_size)) << first_lane;
        if strobe & lanes == 0 {
            return;
        }
        let data = to_bytes(data);
        let line = self.lines.entry(key).or_insert(Line {
            bytes: [0; LINE_BYTES],
            written: 0,
        });
        for i in 0..burst_size {
            let lane = first_lane + i;
            if strobe >> lane & 1 != 0 {
                line.bytes[offset + i] = data[lane];
                line.written |= 1 << (offset + i);
            }
        }
    }

    /// Reads a beat: its bytes on their lanes, the other lanes 0.
    pub fn get(&self, burst_size: usize, base: u64, index: usize) -> BigUint {
        let start = self.start_address(burst_size, base, index);
        let (key, offset) = split(start);
        let line = self.lines.get(&key);
        let mut data = [0; LINE_BYTES];
        for i in 0..burst_size {
            let lane = self.lane(start + i as u64);
            data[lane] = match line {
                Some(line) if line.written >> (offset + i) & 1 != 0 => line.bytes[offset + i],
                _ => self.default_byte(lane),
            };
        }
        BigUint::from_bytes_le(&data[..self.byte_width])
    }

    /// Whether any byte of a beat has been written.
    pub fn exists(&self, burst_size: usize, base: u64, index: usize) -> bool {
        let start = self.start_address(burst_size, base, index);
        let (key, offset) = split(start);
        let mask = (u128::MAX >> (LINE_BYTES - burst_size)) << offset;
        self.lines
            .get(&key)
            .is_some_and(|line| line.written & mask != 0)
    }

    /// The address of the beat's first byte: `base` aligned to the beat's
    /// size, and `index` beats on.
    fn start_address(&self, burst_size: usize, base: u64, index: usize) -> u64 {
        assert!(
            burst_size.is_power_of_two() && burst_size <= self.byte_width,
            "a beat's size ({burst_size}) must be a power of two up to the bus's bytes ({})",
            self.byte_width
        );
        let size = burst_size as u64;
        (base & !(size - 1)).wrapping_add(size.wrapping_mul(index as u64))
    }

    fn lane(&self, address: u64) -> usize {
        (address % self.byte_width as u64) as usize
    }

    fn default_byte(&self, lane: usize) -> u8 {
        match self.default {
            DefaultData::Value(_) => self.default_bytes[lane],
            DefaultData::Random => urandom() as u8,
        }
    }
}

/// A line's key and the offset of `address` in it.
fn split(address: u64) -> (u64, usize) {
    (
        address / LINE_BYTES as u64,
        (address % LINE_BYTES as u64) as usize,
    )
}

/// The low 128 bytes of `value`, least significant first.
fn to_bytes(value: &BigUint) -> [u8; LINE_BYTES] {
    let mut bytes = [0; LINE_BYTES];
    for (i, digit) in value.iter_u64_digits().take(LINE_BYTES / 8).enumerate() {
        bytes[8 * i..8 * i + 8].copy_from_slice(&digit.to_le_bytes());
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn big(value: u128) -> BigUint {
        BigUint::from(value)
    }

    #[test]
    fn full_beats() {
        let mut memory = Memory::new(4);
        memory.put(&big(0x4433_2211), 0xf, 4, 0x100, 0);
        memory.put(&big(0x8877_6655), 0xf, 4, 0x100, 1);
        assert_eq!(memory.get(4, 0x100, 0), big(0x4433_2211));
        assert_eq!(memory.get(4, 0x100, 1), big(0x8877_6655));
        // The same bytes, a byte at a time, each on its lane.
        assert_eq!(memory.get(1, 0x105, 0), big(0x0000_6600));
        assert_eq!(memory.get(2, 0x102, 0), big(0x4433_0000));
    }

    #[test]
    fn strobes() {
        let mut memory = Memory::new(4);
        memory.put(&big(0xffff_ffff), 0b0101, 4, 0, 0);
        assert_eq!(memory.get(4, 0, 0), big(0x00ff_00ff));
        assert!(memory.exists(1, 0, 0));
        assert!(!memory.exists(1, 1, 0));
    }

    #[test]
    fn narrow_beats() {
        let mut memory = Memory::new(8);
        // Two-byte beats from 0x13: aligned to 0x12, on lanes 2..3, 4..5, ..
        for (i, value) in [0x2211u128, 0x4433, 0x6655].into_iter().enumerate() {
            let lane = (0x12 + 2 * i) % 8;
            memory.put(&big(value << (8 * lane)), 0b11 << lane, 2, 0x13, i);
        }
        assert_eq!(memory.get(8, 0x10, 0), big(0x6655_4433_2211_0000));
    }

    #[test]
    fn crossing_lines() {
        let mut memory = Memory::new(128);
        let data = (BigUint::from(1u8) << 1023) | big(0xab);
        memory.put(&data, u128::MAX, 128, 0x80, 0);
        memory.put(&big(0xcd), 1, 128, 0x80, 1);
        assert_eq!(memory.get(128, 0x80, 0), data);
        assert_eq!(memory.get(128, 0x100, 0), big(0xcd));
        assert!(!memory.exists(128, 0, 0));
    }

    #[test]
    fn defaults() {
        let mut memory = Memory::new(4);
        assert_eq!(memory.get(4, 0, 0), big(0));
        memory.set_default(DefaultData::Value(big(0xdead_beef)));
        memory.put(&big(0x11), 0b0001, 4, 0, 0);
        assert_eq!(memory.get(4, 0, 0), big(0xdead_be11));
        assert_eq!(memory.get(1, 2, 0), big(0x00ad_0000));
        memory.set_default(DefaultData::Random);
        // The written byte stays; at least one of the others differs from 0
        // across reads, almost surely.
        let reads: Vec<_> = (0..8).map(|_| memory.get(4, 0, 0)).collect();
        assert!(
            reads
                .iter()
                .all(|r| r.iter_u64_digits().next().unwrap_or(0) & 0xff == 0x11)
        );
        assert!(reads.iter().any(|r| *r != big(0x11)));
    }

    #[test]
    #[should_panic(expected = "up to the bus's bytes")]
    fn beat_wider_than_bus() {
        Memory::new(4).get(8, 0, 0);
    }
}
