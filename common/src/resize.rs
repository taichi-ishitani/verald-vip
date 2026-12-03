//! Moving a value between `Packed` types.

use veryl_component::Packed;

/// The low `width` bits of `value` as another type: a clocking block's
/// signal (whose type follows the bus's width) to or from the fixed type an
/// item holds. Truncated as a SystemVerilog assignment is, when `U` holds
/// fewer bits.
///
/// To be replaced by the component SDK's, once it gives one.
///
/// # Panics
///
/// If the bits are no value of `U` (an enum's).
pub fn resize<T: Packed, U: Packed>(value: &T, width: u32) -> U {
    let words = width.div_ceil(64) as usize;
    if words <= 2 {
        let mut buffer = [0u64; 2];
        convert(value, &mut buffer[..words], width)
    } else {
        convert(value, &mut vec![0; words], width)
    }
}

fn convert<T: Packed, U: Packed>(value: &T, words: &mut [u64], width: u32) -> U {
    value.pack(words, 0, width);
    U::unpack(words, 0, width)
        .unwrap_or_else(|e| panic!("resizing to `{}`: {e}", std::any::type_name::<U>()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use veryl_component::num_bigint::BigUint;

    #[test]
    fn between_integers() {
        assert_eq!(resize::<u64, u8>(&0x1234, 8), 0x34);
        assert_eq!(resize::<u8, u64>(&0xab, 8), 0xab);
        assert_eq!(resize::<u32, u32>(&0xffff_ffff, 4), 0xf);
        assert_eq!(resize::<u128, u128>(&u128::MAX, 128), u128::MAX);
    }

    #[test]
    fn with_biguint() {
        let wide = (BigUint::from(1u8) << 1000) | BigUint::from(0x55u8);
        assert_eq!(resize::<BigUint, BigUint>(&wide, 1024), wide);
        assert_eq!(resize::<BigUint, u32>(&wide, 32), 0x55);
        assert_eq!(
            resize::<u128, BigUint>(&u128::MAX, 128),
            BigUint::from(u128::MAX)
        );
        assert_eq!(resize::<u128, BigUint>(&u128::MAX, 4), BigUint::from(0xfu8));
    }
}
