use serde::{Deserialize, Serialize};

/// Floor division that rounds toward negative infinity (Java's `Math.floorDiv`).
#[inline]
pub fn floor_div(a: i32, b: i32) -> i32 {
    debug_assert!(b > 0);
    a.div_euclid(b)
}

/// Floor modulus with a positive divisor (Java's `Math.floorMod`).
#[inline]
pub fn floor_mod(a: i32, b: i32) -> i32 {
    debug_assert!(b > 0);
    a.rem_euclid(b)
}

/// Integer block position in world space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    #[inline]
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn chunk(self) -> ChunkPos {
        ChunkPos::containing(self)
    }

    #[inline]
    pub const fn offset(self, x: i32, y: i32, z: i32) -> Self {
        Self {
            x: self.x + x,
            y: self.y + y,
            z: self.z + z,
        }
    }

    #[inline]
    pub const fn relative(self, dir: crate::Direction) -> Self {
        let (dx, dy, dz) = dir.offset();
        self.offset(dx, dy, dz)
    }

    #[inline]
    pub const fn down(self) -> Self {
        self.offset(0, -1, 0)
    }

    #[inline]
    pub const fn up(self) -> Self {
        self.offset(0, 1, 0)
    }

    #[inline]
    pub fn center(self) -> [f64; 3] {
        [
            self.x as f64 + 0.5,
            self.y as f64 + 0.5,
            self.z as f64 + 0.5,
        ]
    }

    /// Packed 64-bit form used by protocol 47's `Position` type.
    #[inline]
    pub fn to_protocol_position(self) -> i64 {
        ((self.x as i64 & 0x3ff_ffff) << 38)
            | ((self.y as i64 & 0xfff) << 26)
            | (self.z as i64 & 0x3ff_ffff)
    }

    /// Unpack protocol 47's `Position` type, sign-extending each field.
    #[inline]
    pub fn from_protocol_position(v: i64) -> Self {
        let x = (v >> 38) as i32;
        let y = ((v << 26) >> 52) as i32;
        let z = ((v << 38) >> 38) as i32;
        Self { x, y, z }
    }
}

impl std::ops::Add for BlockPos {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
}

impl std::ops::Sub for BlockPos {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
}

/// Column position (x, z) of a 16x16 chunk.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    #[inline]
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }

    #[inline]
    pub fn containing(pos: BlockPos) -> Self {
        Self::new(floor_div(pos.x, 16), floor_div(pos.z, 16))
    }

    #[inline]
    pub const fn block_origin(self) -> (i32, i32) {
        (self.x * 16, self.z * 16)
    }

    #[inline]
    pub fn to_region_coords(self) -> (i32, i32) {
        (floor_div(self.x, 32), floor_div(self.z, 32))
    }

    #[inline]
    pub fn region_local(self) -> (usize, usize) {
        (
            floor_mod(self.x, 32) as usize,
            floor_mod(self.z, 32) as usize,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn negative_chunk_coordinates_floor() {
        assert_eq!(
            ChunkPos::containing(BlockPos::new(-1, 0, -16)),
            ChunkPos::new(-1, -1)
        );
        assert_eq!(
            ChunkPos::containing(BlockPos::new(-17, 0, 15)),
            ChunkPos::new(-2, 0)
        );
        assert_eq!(floor_mod(-1, 16), 15);
        assert_eq!(floor_mod(-16, 16), 0);
    }

    #[test]
    fn protocol_position_round_trips_signed_values() {
        for pos in [
            BlockPos::new(0, 0, 0),
            BlockPos::new(-1, 64, -1),
            BlockPos::new(29_999_984, 255, -29_999_984),
            BlockPos::new(12_345, 100, -54_321),
        ] {
            assert_eq!(
                BlockPos::from_protocol_position(pos.to_protocol_position()),
                pos
            );
        }
    }
}
