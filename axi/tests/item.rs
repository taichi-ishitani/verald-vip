//! The configuration's checks and the item's constraints.

use std::collections::HashSet;

use verald::bnum::types::U1024;
use verald::prelude::randomize_with;
use verald::random::set_seed;
use verald_axi::{
    AxiAccessType, AxiBurstSize, AxiConfig, AxiItem, AxiMemoryType, AxiOrdering, AxiProtocol,
    AxiResponse, burst_bytes,
};
use verald_vip_common::DelayConfig;

fn config() -> AxiConfig {
    AxiConfig {
        id_width: 4,
        address_width: 32,
        data_width: 64,
        max_burst_length: 16,
        qos_range: (2, 5),
        ..AxiConfig::default()
    }
}

#[test]
fn the_default_configuration_is_valid() {
    AxiConfig::default().validate().unwrap();
    config().validate().unwrap();
}

#[test]
fn settings_out_of_range_are_reported() {
    let bad = |c: AxiConfig| c.validate().unwrap_err().to_string();
    assert!(
        bad(AxiConfig {
            data_width: 48,
            ..config()
        })
        .contains("data_width 48")
    );
    assert!(
        bad(AxiConfig {
            qos_range: (6, 5),
            ..config()
        })
        .contains("qos_range")
    );
    let lite = AxiConfig {
        protocol: AxiProtocol::Axi4Lite,
        max_burst_length: 1,
        qos_range: (0, 0),
        response_ordering: AxiOrdering::InOrder,
        ..config()
    };
    lite.validate().unwrap();
    assert!(
        bad(AxiConfig {
            max_burst_length: 2,
            ..lite.clone()
        })
        .contains("max_burst_length")
    );
    assert!(
        bad(AxiConfig {
            data_width: 128,
            ..lite
        })
        .contains("32 or 64")
    );
}

#[test]
fn a_request_follows_the_configuration() {
    set_seed(1);
    let c = config();
    let mut item = AxiItem::default();
    item.request_mode();
    let (mut kinds, mut sizes) = (HashSet::new(), HashSet::new());
    for _ in 0..200 {
        item.randomize(&c).unwrap();
        kinds.insert(item.access_type);
        sizes.insert(item.burst_size);
        assert!(item.id < 16);
        assert!(item.address >> 32 == 0);
        assert!((1..=16).contains(&item.burst_length));
        let bytes = burst_bytes(item.burst_size);
        assert!(bytes <= 8, "{:?}", item.burst_size);
        let start = (item.address as usize & 0xfff) & !(bytes - 1);
        assert!(start + item.burst_length as usize * bytes <= 4096);
        assert!((2..=5).contains(&item.qos));
        assert!(item.protection <= 7);
        let beats = item.burst_length as usize;
        if item.is_write() {
            assert_eq!(item.data.len(), beats);
            assert_eq!(item.strobe.len(), beats);
            assert_eq!(item.write_data_delay.len(), beats);
            assert_eq!(item.response_ready_delay.len(), 1);
            assert!(
                item.data
                    .iter()
                    .all(|d| U1024::BITS - d.leading_zeros() <= 64)
            );
            assert!(item.strobe.iter().all(|s| *s < 256));
        } else {
            assert!(item.data.is_empty() && item.strobe.is_empty());
            assert_eq!(item.response_ready_delay.len(), beats);
        }
        assert!(item.response.is_empty(), "the response is the slave's");
        assert!(!item.need_response);
    }
    assert_eq!(kinds.len(), 2);
    assert_eq!(sizes.len(), 4, "1 to 8 bytes: {sizes:?}");
}

#[test]
fn a_request_takes_inline_constraints_and_delays() {
    set_seed(2);
    let c = config();
    c.request_start_delay.set(DelayConfig::new(3, 3));
    c.write_data_delay.set(DelayConfig::new(1, 4));
    c.bready_delay.set(DelayConfig::new(7, 7));
    let mut item = AxiItem::default();
    item.request_mode();
    randomize_with!(item, &c, {
        access_type == AxiAccessType::Write;
        burst_length == 8;
        burst_size == AxiBurstSize::BurstSize4Bytes;
        need_response;
    })
    .unwrap();
    assert_eq!(item.start_delay, 3);
    assert_eq!(item.write_data_delay.len(), 8);
    assert!(item.write_data_delay.iter().all(|d| (1..=4).contains(d)));
    assert_eq!(item.response_ready_delay, [7]);
    assert!(item.need_response, "the soft default gives way");
}

#[test]
fn axi4_lite_requests() {
    set_seed(3);
    let c = AxiConfig {
        protocol: AxiProtocol::Axi4Lite,
        data_width: 32,
        max_burst_length: 1,
        qos_range: (0, 0),
        response_ordering: AxiOrdering::InOrder,
        ..config()
    };
    let mut item = AxiItem::default();
    item.request_mode();
    for _ in 0..50 {
        item.randomize(&c).unwrap();
        assert_eq!(item.burst_length, 1);
        assert_eq!(item.burst_size, AxiBurstSize::BurstSize4Bytes);
        assert_eq!(item.memory_type, AxiMemoryType::DeviceNonBufferable);
        assert_eq!(item.qos, 0);
    }
}

#[test]
fn a_response_keeps_the_request() {
    set_seed(4);
    let c = AxiConfig {
        response_weight_okay: 3,
        response_weight_slave_error: 1,
        ..config()
    };
    c.response_delay.set(DelayConfig::new(2, 2));
    let mut item = AxiItem::default();
    item.request_mode();
    randomize_with!(item, &c, {
        access_type == AxiAccessType::Read;
        burst_length == 4;
    })
    .unwrap();
    let request = item.clone();
    item.response_mode();
    let mut okay = 0;
    for _ in 0..100 {
        item.randomize(&c).unwrap();
        assert_eq!(
            (item.id, item.address, item.burst_length, item.burst_size),
            (
                request.id,
                request.address,
                request.burst_length,
                request.burst_size
            )
        );
        assert_eq!(item.data.len(), 4);
        assert!(
            item.data
                .iter()
                .all(|d| U1024::BITS - d.leading_zeros() <= 64)
        );
        assert_eq!(item.response.len(), 4);
        assert!(
            item.response
                .iter()
                .all(|r| matches!(r, AxiResponse::Okay | AxiResponse::SlaveError))
        );
        okay += item
            .response
            .iter()
            .filter(|r| **r == AxiResponse::Okay)
            .count();
        assert_eq!(item.response_delay, [2, 2, 2, 2]);
        assert!(item.need_response);
    }
    // 3 : 1 over 400 beats.
    assert!((240..360).contains(&okay), "{okay}");

    // A write: one response, the data kept.
    item.request_mode();
    randomize_with!(item, &c, {
        access_type == AxiAccessType::Write;
    })
    .unwrap();
    let data: Vec<U1024> = item.data.clone();
    item.response_mode();
    item.randomize(&c).unwrap();
    assert_eq!(item.data, data);
    assert_eq!(item.response.len(), 1);
}

#[test]
fn memory_types_and_caches() {
    use AxiAccessType::{Read, Write};
    assert_eq!(AxiMemoryType::WriteBackNoAllocate.encode(Write), 0b0111);
    assert_eq!(AxiMemoryType::WriteBackNoAllocate.encode(Read), 0b1011);
    assert_eq!(
        AxiMemoryType::decode(0b1110, Read),
        Some(AxiMemoryType::WriteThroughReadAllocate)
    );
    assert_eq!(AxiMemoryType::decode(0b0100, Write), None);
    let lite = AxiConfig {
        protocol: AxiProtocol::Axi4Lite,
        ..config()
    };
    let item = AxiItem {
        memory_type: AxiMemoryType::DeviceBufferable,
        ..AxiItem::default()
    };
    assert_eq!(item.cache(&config()), 0b0001);
    assert_eq!(item.cache(&lite), 0);
}
