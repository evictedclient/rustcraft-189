//! Bit-exact port of `java.util.Random` (48-bit LCG).
//!
//! The 1.8.9 terrain generator, cave carver, biome layers and structure seeds
//! all depend on this sequence. It is kept separate and tested against the
//! well-known JDK output values.

const MULTIPLIER: u64 = 0x5_deece66d;
const ADDEND: u64 = 0xb;
const MASK_48: u64 = (1u64 << 48) - 1;

#[derive(Clone, Debug)]
pub struct JavaRandom {
    seed: u64,
}

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        let mut r = Self { seed: 0 };
        r.set_seed(seed);
        r
    }

    /// Equivalent to `new Random()` with an unpredictable seed (splitmix-style
    /// entropy). Used only where Vanilla itself uses an unseeded `Random`.
    pub fn from_entropy() -> Self {
        use std::time::{SystemTime, UNIX_EPOCH};
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9e37_79b9_7f4a_7c15);
        let mut z = nanos ^ (std::process::id() as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        Self::new(z as i64)
    }

    pub fn set_seed(&mut self, seed: i64) {
        self.seed = (seed as u64 ^ MULTIPLIER) & MASK_48;
    }

    #[inline]
    pub fn next(&mut self, bits: u32) -> i32 {
        debug_assert!(bits > 0 && bits <= 32);
        self.seed = self.seed.wrapping_mul(MULTIPLIER).wrapping_add(ADDEND) & MASK_48;
        (self.seed >> (48 - bits)) as i32
    }

    #[inline]
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }

    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        assert!(bound > 0, "bound must be positive");
        if (bound & bound.wrapping_neg()) == bound {
            // Power of two: (bound * (long)next(31)) >> 31.
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            // Reject the top incomplete bucket, avoiding signed overflow.
            if bits - val + (bound - 1) >= 0 {
                return val;
            }
        }
    }

    /// Uniform integer in `0..bound` using a helper `bound > 0`.
    #[inline]
    pub fn next_i32(&mut self, bound: i32) -> i32 {
        self.next_int_bound(bound)
    }

    #[inline]
    pub fn next_long(&mut self) -> i64 {
        ((self.next(32) as i64) << 32).wrapping_add(self.next(32) as i64)
    }

    #[inline]
    pub fn next_boolean(&mut self) -> bool {
        self.next(1) != 0
    }

    #[inline]
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1u32 << 24) as f32
    }

    #[inline]
    pub fn next_double(&mut self) -> f64 {
        let hi = self.next(26) as i64;
        let lo = self.next(27) as i64;
        (((hi << 27) + lo) as f64) / ((1i64 << 53) as f64)
    }

    #[inline]
    pub fn next_gaussian(&mut self) -> f64 {
        // Marsaglia polar method, matching java.util.Random.nextGaussian.
        loop {
            let v1 = 2.0 * self.next_double() - 1.0;
            let v2 = 2.0 * self.next_double() - 1.0;
            let s = v1 * v1 + v2 * v2;
            if s < 1.0 && s != 0.0 {
                let multiplier = (-2.0 * s.ln() / s).sqrt();
                return v1 * multiplier;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_jdk_seed_zero_sequence() {
        // Values verified with `new java.util.Random(0L)` on a local JDK.
        let mut r = JavaRandom::new(0);
        assert_eq!(r.next_int(), -1155484576);
        assert_eq!(r.next_int(), -723955400);
        assert_eq!(r.next_int_bound(100), 29);
        assert_eq!(r.next_int_bound(100), 47);
        assert_eq!(r.next_int_bound(100), 15);
        assert_eq!(r.next_long(), 5700976833288827063);
    }

    #[test]
    fn matches_jdk_float_double_and_gaussian() {
        // Values verified with a local JDK for Random(42L) and Random(1L).
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int_bound(10), 0);
        assert_eq!(r.next_int_bound(10), 3);
        assert_eq!(r.next_float(), 0.6832234_f32);
        assert_eq!(r.next_double(), 0.047939305137387644_f64);
        let mut g = JavaRandom::new(1);
        assert!((g.next_gaussian() - 1.561581040188955).abs() < 1e-12);
    }

    #[test]
    fn power_of_two_bounds_use_high_bits_without_rejection() {
        let mut a = JavaRandom::new(77);
        let mut b = JavaRandom::new(77);
        for _ in 0..100 {
            assert_eq!(a.next_int_bound(16), b.next_int_bound(16));
        }
        // nextInt(2^k) == next(31) >> (31 - k).
        let mut c = JavaRandom::new(5);
        let mut d = JavaRandom::new(5);
        for shift in [1u32, 2, 4, 8] {
            let bits = d.next(31);
            assert_eq!(c.next_int_bound(1 << (31 - shift)), bits >> shift);
        }
    }

    #[test]
    fn next_int_bound_power_of_two_and_range() {
        let mut r = JavaRandom::new(42);
        for bound in [1, 2, 3, 4, 5, 7, 8, 13, 16, 256, 1000, 299_999] {
            for _ in 0..200 {
                let v = r.next_int_bound(bound);
                assert!(
                    (0..bound).contains(&v),
                    "value {v} out of range for {bound}"
                );
            }
        }
    }

    #[test]
    fn set_seed_reproduces_sequence() {
        let mut a = JavaRandom::new(123);
        let first: Vec<i32> = (0..8).map(|_| a.next_int()).collect();
        a.set_seed(123);
        let second: Vec<i32> = (0..8).map(|_| a.next_int()).collect();
        assert_eq!(first, second);
    }

    #[test]
    fn next_float_and_double_are_in_unit_interval() {
        let mut r = JavaRandom::new(7);
        for _ in 0..1000 {
            let f = r.next_float();
            let d = r.next_double();
            assert!((0.0..1.0).contains(&f));
            assert!((0.0..1.0).contains(&d));
        }
    }
}
