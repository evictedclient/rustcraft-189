//! Math helpers matching the `MathHelper` functions used by terrain and caves.

use std::sync::OnceLock;

const SIN_TABLE_LEN: usize = 65536;
static SIN_TABLE: OnceLock<Box<[f32; SIN_TABLE_LEN]>> = OnceLock::new();

fn sin_table() -> &'static [f32; SIN_TABLE_LEN] {
    SIN_TABLE.get_or_init(|| {
        let mut table = Box::new([0.0f32; SIN_TABLE_LEN]);
        for (i, slot) in table.iter_mut().enumerate() {
            *slot = ((i as f64) * std::f64::consts::PI * 2.0 / SIN_TABLE_LEN as f64).sin() as f32;
        }
        table
    })
}

/// `MathHelper.sin(float)`: lookup-table sine over 2*PI.
#[inline]
pub fn sin(value: f32) -> f32 {
    sin_table()[((value * 10430.378f32) as i32 & 0xffff) as usize]
}

/// `MathHelper.cos(float)`: lookup-table cosine over 2*PI.
#[inline]
pub fn cos(value: f32) -> f32 {
    sin_table()[((value * 10430.378f32 + 16384.0) as i32 & 0xffff) as usize]
}

/// `MathHelper.sqrt_float`.
#[inline]
pub fn sqrt_float(value: f32) -> f32 {
    if value < 0.0 {
        f32::NAN
    } else {
        value.sqrt()
    }
}

/// `MathHelper.denormalizeClamp(lower, upper, amount)`.
#[inline]
pub fn denormalize_clamp(lower: f64, upper: f64, amount: f64) -> f64 {
    if amount < 0.0 {
        lower
    } else if amount > 1.0 {
        upper
    } else {
        lower + (upper - lower) * amount
    }
}

/// `MathHelper.clamp_float`.
#[inline]
pub fn clamp_f32(value: f32, min: f32, max: f32) -> f32 {
    if value < min {
        min
    } else if value > max {
        max
    } else {
        value
    }
}

/// Java's `(int)double` cast: truncation toward zero, clamped to i32 range.
#[inline]
pub fn java_int_cast(value: f64) -> i32 {
    if value.is_nan() {
        return 0;
    }
    if value >= i32::MAX as f64 {
        i32::MAX
    } else if value <= i32::MIN as f64 {
        i32::MIN
    } else {
        value.trunc() as i32
    }
}

/// Java's `(int)float` cast.
#[inline]
pub fn java_float_to_int(value: f32) -> i32 {
    java_int_cast(value as f64)
}

/// `Math.floor(double)` returning a double.
#[inline]
pub fn floor(value: f64) -> f64 {
    value.floor()
}

/// (x + 0.5) rounded down, i.e. `MathHelper.floor_double(x + 0.5)`.
#[inline]
pub fn round_down(value: f64) -> i32 {
    ((value + 0.5).floor()) as i32
}

/// `MathHelper.lfloor(double)`.
#[inline]
pub fn lfloor(value: f64) -> i64 {
    value.floor() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trig_table_matches_java_mathhelper_values() {
        // Values from MathHelper.SIN_TABLE / COS_TABLE.
        assert!((sin(0.0) - 0.0).abs() < 1e-4);
        assert!((cos(0.0) - 1.0).abs() < 1e-4);
        assert!((sin(std::f32::consts::FRAC_PI_2) - 1.0).abs() < 1e-3);
        assert!((cos(std::f32::consts::PI) + 1.0).abs() < 1e-3);
    }

    #[test]
    fn clamp_and_denormalize() {
        assert_eq!(denormalize_clamp(2.0, 4.0, -1.0), 2.0);
        assert_eq!(denormalize_clamp(2.0, 4.0, 0.5), 3.0);
        assert_eq!(denormalize_clamp(2.0, 4.0, 2.0), 4.0);
        assert_eq!(clamp_f32(5.0, 0.0, 1.0), 1.0);
    }
}
