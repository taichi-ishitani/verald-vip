//! How a delay is drawn, as tvip's `tvip_delay_configuration` and its
//! `tvip_delay_constraint`.

use verald::random::{constraint_fn, std_randomize};

/// The range of a delay, in cycles, and the weights of its parts: a delay
/// is zero, short (`min..=mid[0]`, or `1..=mid[0]` when `min` is 0) or
/// long (`mid[1]..=max`), each part chosen by its weight and a value within
/// it uniformly.
///
/// The default is a delay of 0, always. A configuration holds one in a
/// `Knob` so that a test may change it while it runs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DelayConfig {
    min: u32,
    mid: [u32; 2],
    max: u32,
    weight_zero: u32,
    weight_short: u32,
    weight_long: u32,
}

impl DelayConfig {
    /// A delay in `min..=max`, split in the middle, every part weighted 1.
    ///
    /// # Panics
    ///
    /// If `min` is above `max`.
    pub fn new(min: u32, max: u32) -> Self {
        assert!(min <= max, "a delay's min ({min}) is above its max ({max})");
        let mut mid = min + (max - min) / 2;
        // With 0 a part of its own, the short part starts at 1.
        if min == 0 && max > 0 {
            mid = mid.max(1);
        }
        DelayConfig {
            min,
            mid: [mid, mid],
            max,
            weight_zero: 1,
            weight_short: 1,
            weight_long: 1,
        }
    }

    /// The end of the short part (`mid0`) and the start of the long one
    /// (`mid1`).
    ///
    /// # Panics
    ///
    /// Unless `min <= mid0 <= mid1 <= max`, and `mid0` is 1 or more when
    /// `min` is 0 and `max` is not.
    pub fn with_mid(mut self, mid0: u32, mid1: u32) -> Self {
        let (min, max) = (self.min, self.max);
        assert!(
            min <= mid0 && mid0 <= mid1 && mid1 <= max,
            "a delay's mid ({mid0}, {mid1}) is not within {min}..={max} in order"
        );
        assert!(
            !(min == 0 && max > 0 && mid0 == 0),
            "a delay's short part starts at 1: its mid ({mid0}) must be 1 or more"
        );
        self.mid = [mid0, mid1];
        self
    }

    /// The weights of the zero, short and long parts. The zero part's
    /// counts only when `min` is 0.
    pub fn with_weights(mut self, zero: u32, short: u32, long: u32) -> Self {
        self.weight_zero = zero;
        self.weight_short = short;
        self.weight_long = long;
        self
    }

    pub fn min(&self) -> u32 {
        self.min
    }

    pub fn mid(&self) -> [u32; 2] {
        self.mid
    }

    pub fn max(&self) -> u32 {
        self.max
    }

    /// The weights of the zero, short and long parts.
    pub fn weights(&self) -> (u32, u32, u32) {
        (self.weight_zero, self.weight_short, self.weight_long)
    }

    /// Draws a delay by [`delay_constraint`], from the random numbers of
    /// the component or the sequence calling it: for the delays a driver
    /// draws itself.
    pub fn pick(&self) -> u32 {
        let mut delay = 0u32;
        std_randomize!([delay], {
            delay_constraint(delay, { self });
        })
        .expect("a delay's constraint always has a solution");
        delay
    }
}

/// The constraint on a random delay by a [`DelayConfig`], tvip's
/// `tvip_delay_constraint`: for an item's delay field, so that a test may
/// add its own constraints to it (`randomize_with!`).
///
/// ```ignore
/// delay_constraint(start_delay, context.start_delay);
/// ```
#[constraint_fn]
pub fn delay_constraint(delay: u32, #[constant] config: DelayConfig) {
    if config.max > config.min {
        if config.min == 0 {
            if config.weight_zero + config.weight_short + config.weight_long == 0 {
                delay == 0;
            } else {
                dist!(delay,
                    0 => each config.weight_zero,
                    1..=config.mid[0] => total config.weight_short,
                    config.mid[1]..=config.max => total config.weight_long);
            }
        } else if config.weight_short + config.weight_long == 0 {
            delay == config.min;
        } else {
            dist!(delay,
                config.min..=config.mid[0] => total config.weight_short,
                config.mid[1]..=config.max => total config.weight_long);
        }
    } else {
        delay == config.min;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use verald::random::{constraints, randomize, randomize_with};

    fn picks(config: &DelayConfig) -> Vec<u32> {
        (0..300).map(|_| config.pick()).collect()
    }

    #[test]
    fn default_is_zero() {
        assert!(picks(&DelayConfig::default()).iter().all(|&d| d == 0));
    }

    #[test]
    fn fixed() {
        assert!(picks(&DelayConfig::new(3, 3)).iter().all(|&d| d == 3));
    }

    #[test]
    fn mid_by_default() {
        assert_eq!(DelayConfig::new(2, 10).mid(), [6, 6]);
        assert_eq!(DelayConfig::new(0, 1).mid(), [1, 1]);
        assert_eq!(DelayConfig::new(0, 0).mid(), [0, 0]);
    }

    #[test]
    fn within_range_and_every_part() {
        let ds = picks(&DelayConfig::new(0, 10).with_mid(2, 8));
        assert!(ds.iter().all(|&d| d <= 2 || (8..=10).contains(&d)));
        assert!(ds.contains(&0));
        assert!(ds.iter().any(|&d| (1..=2).contains(&d)));
        assert!(ds.iter().any(|&d| (8..=10).contains(&d)));
    }

    #[test]
    fn weights_select_parts() {
        let short = DelayConfig::new(0, 10).with_mid(2, 8).with_weights(0, 1, 0);
        assert!(picks(&short).iter().all(|&d| (1..=2).contains(&d)));
        let long = DelayConfig::new(0, 10).with_mid(2, 8).with_weights(0, 0, 1);
        assert!(picks(&long).iter().all(|&d| (8..=10).contains(&d)));
        let zero = DelayConfig::new(0, 10).with_weights(1, 0, 0);
        assert!(picks(&zero).iter().all(|&d| d == 0));
    }

    #[test]
    fn no_zero_part_above_zero() {
        let config = DelayConfig::new(4, 8).with_weights(100, 1, 1);
        assert!(picks(&config).iter().all(|&d| (4..=8).contains(&d)));
    }

    #[test]
    fn no_weight_gives_min() {
        let config = DelayConfig::new(4, 8).with_weights(0, 0, 0);
        assert!(picks(&config).iter().all(|&d| d == 4));
    }

    #[randomize(context = DelayConfig)]
    #[derive(Default)]
    struct Delayed {
        #[rand]
        delay: u32,
    }

    #[constraints]
    impl Delayed {
        fn delay_by_config() {
            delay_constraint(delay, context);
        }
    }

    #[test]
    fn constraint_takes_inline_ones() {
        let config = DelayConfig::new(0, 10);
        let mut d = Delayed::default();
        randomize_with!(d, &config, {
            delay == 7;
        })
        .unwrap();
        assert_eq!(d.delay, 7);
        // Out of the configuration's range: no solution.
        assert!(
            randomize_with!(d, &config, {
                delay == 11;
            })
            .is_err()
        );
    }

    #[test]
    #[should_panic(expected = "above its max")]
    fn min_above_max() {
        DelayConfig::new(5, 4);
    }

    #[test]
    #[should_panic(expected = "not within")]
    fn mid_out_of_order() {
        let _ = DelayConfig::new(0, 10).with_mid(6, 5);
    }

    #[test]
    #[should_panic(expected = "starts at 1")]
    fn mid_zero_with_zero_part() {
        let _ = DelayConfig::new(0, 10).with_mid(0, 5);
    }
}
