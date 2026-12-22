use crate::{BlockAccess, BlockPos, Direction};
use glam::DVec3;

/// Axis-aligned bounding box in world units (blocks).
///
/// Minecraft 1.8.9 performs entity collision in double precision. This type is
/// shared by physics, entities, rendering selection and gameplay interaction.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Aabb {
    pub min: DVec3,
    pub max: DVec3,
}

impl Default for Aabb {
    fn default() -> Self {
        Self::new(DVec3::ZERO, DVec3::ZERO)
    }
}

impl Aabb {
    #[inline]
    pub const fn new(min: DVec3, max: DVec3) -> Self {
        Self { min, max }
    }

    #[inline]
    pub fn unit_block(x: i32, y: i32, z: i32) -> Self {
        let origin = DVec3::new(x as f64, y as f64, z as f64);
        Self::new(origin, origin + DVec3::ONE)
    }

    /// Box for an entity at `pos` (feet centre) with full `width` and `height`.
    #[inline]
    pub fn from_entity(pos: DVec3, width: f64, height: f64) -> Self {
        let half = width * 0.5;
        Self::new(
            DVec3::new(pos.x - half, pos.y, pos.z - half),
            DVec3::new(pos.x + half, pos.y + height, pos.z + half),
        )
    }

    #[inline]
    pub fn offset(self, delta: DVec3) -> Self {
        Self::new(self.min + delta, self.max + delta)
    }

    /// Vanilla `AABB.expand`: extend one side on each axis by the signed amounts.
    #[inline]
    pub fn expand(self, x: f64, y: f64, z: f64) -> Self {
        let mut out = self;
        if x < 0.0 {
            out.min.x += x;
        } else {
            out.max.x += x;
        }
        if y < 0.0 {
            out.min.y += y;
        } else {
            out.max.y += y;
        }
        if z < 0.0 {
            out.min.z += z;
        } else {
            out.max.z += z;
        }
        out
    }

    /// Grow equally on both sides by the given amounts.
    #[inline]
    pub fn grow(self, x: f64, y: f64, z: f64) -> Self {
        Self::new(
            self.min - DVec3::new(x, y, z),
            self.max + DVec3::new(x, y, z),
        )
    }

    #[inline]
    pub fn intersects(self, other: Self) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
            && self.min.z < other.max.z
            && self.max.z > other.min.z
    }

    #[inline]
    pub fn contains_point(self, p: DVec3) -> bool {
        p.x >= self.min.x
            && p.x <= self.max.x
            && p.y >= self.min.y
            && p.y <= self.max.y
            && p.z >= self.min.z
            && p.z <= self.max.z
    }

    #[inline]
    pub fn center(self) -> DVec3 {
        (self.min + self.max) * 0.5
    }

    #[inline]
    pub fn size(self) -> DVec3 {
        self.max - self.min
    }

    /// True when `self` sits on top of `other` with horizontal overlap.
    #[inline]
    pub fn touches_floor(self, other: Self) -> bool {
        self.min.y == other.max.y
            && self.max.x > other.min.x
            && self.min.x < other.max.x
            && self.max.z > other.min.z
            && self.min.z < other.max.z
    }
}

/// Clip a box moving along one axis against unit block cubes.
///
/// Returns the allowed signed offset (same sign as `delta`, or 0) and the
/// direction of the face hit. Matches vanilla `AxisAlignedBB.calculateX/Y/Z`
/// including its 1e-7 expansion: boxes that only touch do not block movement.
pub fn clip_axis(
    world: &dyn BlockAccess,
    bbox: Aabb,
    delta: f64,
    axis: usize,
) -> (f64, Option<Direction>) {
    if delta == 0.0 {
        return (0.0, None);
    }
    debug_assert!(axis < 3);
    let moved = bbox.offset(match axis {
        0 => DVec3::new(delta, 0.0, 0.0),
        1 => DVec3::new(0.0, delta, 0.0),
        _ => DVec3::new(0.0, 0.0, delta),
    });
    let swept =
        Aabb::new(bbox.min.min(moved.min), bbox.max.max(moved.max)).grow(1.0e-7, 1.0e-7, 1.0e-7);

    // Vanilla expands only the swept direction by epsilon; the slight extra
    // expansion on the other axes keeps boundary-touching blocks out.
    let eps = 1.0e-7;
    let min_x = (swept.min.x - eps).floor() as i32;
    let max_x = (swept.max.x + eps).floor() as i32;
    let min_y = (swept.min.y - eps).floor() as i32;
    let max_y = (swept.max.y + eps).floor() as i32;
    let min_z = (swept.min.z - eps).floor() as i32;
    let max_z = (swept.max.z + eps).floor() as i32;

    let mut best = delta;
    let mut hit: Option<Direction> = None;

    for y in min_y..=max_y {
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let pos = BlockPos::new(x, y, z);
                let solid = if (0..256).contains(&y) {
                    world.is_solid(pos)
                } else {
                    // Below bedrock and above build height only stop vertical
                    // movement; they must not create invisible walls at y=0.
                    axis == 1
                };
                if !solid {
                    continue;
                }
                // On the two axes perpendicular to movement, the block must
                // overlap the expanded box. The swept axis must not be screened.
                if (axis != 0
                    && (x as f64 >= bbox.max.x + eps || x as f64 + 1.0 <= bbox.min.x - eps))
                    || (axis != 1
                        && (y as f64 >= bbox.max.y + eps || y as f64 + 1.0 <= bbox.min.y - eps))
                    || (axis != 2
                        && (z as f64 >= bbox.max.z + eps || z as f64 + 1.0 <= bbox.min.z - eps))
                {
                    continue;
                }

                match axis {
                    0 => {
                        if delta > 0.0 && x as f64 >= bbox.max.x - eps {
                            let d = (x as f64 - bbox.max.x).max(0.0);
                            if d < best {
                                best = d;
                                hit = Some(Direction::West);
                            }
                        } else if delta < 0.0 && x as f64 + 1.0 <= bbox.min.x + eps {
                            let d = (x as f64 + 1.0 - bbox.min.x).min(0.0);
                            if d > best {
                                best = d;
                                hit = Some(Direction::East);
                            }
                        }
                    }
                    1 => {
                        if delta > 0.0 && y as f64 >= bbox.max.y - eps {
                            let d = (y as f64 - bbox.max.y).max(0.0);
                            if d < best {
                                best = d;
                                hit = Some(Direction::Down);
                            }
                        } else if delta < 0.0 && y as f64 + 1.0 <= bbox.min.y + eps {
                            let d = (y as f64 + 1.0 - bbox.min.y).min(0.0);
                            if d > best {
                                best = d;
                                hit = Some(Direction::Up);
                            }
                        }
                    }
                    _ => {
                        if delta > 0.0 && z as f64 >= bbox.max.z - eps {
                            let d = (z as f64 - bbox.max.z).max(0.0);
                            if d < best {
                                best = d;
                                hit = Some(Direction::North);
                            }
                        } else if delta < 0.0 && z as f64 + 1.0 <= bbox.min.z + eps {
                            let d = (z as f64 + 1.0 - bbox.min.z).min(0.0);
                            if d > best {
                                best = d;
                                hit = Some(Direction::South);
                            }
                        }
                    }
                }
            }
        }
    }
    (best, hit)
}

/// Resolve a movement vector against block collision in vanilla 1.8.9 order:
/// Y first, then X, then Z. Returns the allowed movement and per-axis hits.
pub fn clip_move(
    world: &dyn BlockAccess,
    bbox: Aabb,
    delta: DVec3,
) -> (DVec3, [Option<Direction>; 3]) {
    let (dy, hit_y) = clip_axis(world, bbox, delta.y, 1);
    let mut moved_box = bbox.offset(DVec3::new(0.0, dy, 0.0));
    let (dx, hit_x) = clip_axis(world, moved_box, delta.x, 0);
    moved_box = moved_box.offset(DVec3::new(dx, 0.0, 0.0));
    let (dz, hit_z) = clip_axis(world, moved_box, delta.z, 2);
    (DVec3::new(dx, dy, dz), [hit_x, hit_y, hit_z])
}

/// Sweep `bbox` along `delta` and return the last unblocked position delta.
pub fn clip_aabb(world: &dyn BlockAccess, bbox: Aabb, delta: DVec3) -> DVec3 {
    clip_move(world, bbox, delta).0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{BlockState, BLOCK_AIR};

    struct Floor;
    impl BlockAccess for Floor {
        fn block_state(&self, pos: BlockPos) -> BlockState {
            if pos.y < 0 {
                BlockState::new(1, 0)
            } else {
                BlockState(BLOCK_AIR)
            }
        }
    }

    struct Wall;
    impl BlockAccess for Wall {
        fn block_state(&self, pos: BlockPos) -> BlockState {
            if pos.y == 1 && pos.x == 1 && pos.z == 0 {
                BlockState::new(1, 0)
            } else {
                BlockState(BLOCK_AIR)
            }
        }
    }

    struct Pillars;
    impl BlockAccess for Pillars {
        fn block_state(&self, pos: BlockPos) -> BlockState {
            // A solid block at y=2 but not overlapping in Y for a box at y=0.
            if pos.x == 1 && pos.y == 3 && pos.z == 0 {
                BlockState::new(1, 0)
            } else {
                BlockState(BLOCK_AIR)
            }
        }
    }

    #[test]
    fn intersects_is_strict() {
        let a = Aabb::new(DVec3::ZERO, DVec3::ONE);
        assert!(a.intersects(Aabb::new(DVec3::splat(0.5), DVec3::splat(1.5))));
        assert!(!a.intersects(Aabb::new(DVec3::splat(1.0), DVec3::splat(2.0))));
        assert!(a.touches_floor(Aabb::new(
            DVec3::new(0.25, -1.0, 0.25),
            DVec3::new(0.75, 0.0, 0.75)
        )));
    }

    #[test]
    fn falling_stops_on_floor() {
        let bbox = Aabb::from_entity(DVec3::new(0.5, 2.0, 0.5), 0.6, 1.8);
        let delta = clip_aabb(&Floor, bbox, DVec3::new(0.0, -5.0, 0.0));
        assert_eq!(delta.y, -2.0);
    }

    #[test]
    fn horizontal_move_stops_at_wall() {
        let bbox = Aabb::from_entity(DVec3::new(0.5, 1.0, 0.5), 0.6, 1.8);
        let delta = clip_aabb(&Wall, bbox, DVec3::new(3.0, 0.0, 0.0));
        assert!((delta.x - 0.2).abs() < 1e-9, "delta.x = {}", delta.x);
    }

    #[test]
    fn blocks_not_overlapping_in_y_do_not_block_x_movement() {
        let bbox = Aabb::from_entity(DVec3::new(0.5, 0.0, 0.5), 0.6, 1.8);
        let delta = clip_aabb(&Pillars, bbox, DVec3::new(3.0, 0.0, 0.0));
        assert_eq!(delta.x, 3.0);
    }

    #[test]
    fn zero_motion_does_not_block() {
        let bbox = Aabb::from_entity(DVec3::new(0.5, 0.0, 0.5), 0.6, 1.8);
        let (delta, hits) = clip_move(&Wall, bbox, DVec3::ZERO);
        assert_eq!(delta, DVec3::ZERO);
        assert_eq!(hits, [None, None, None]);
    }
}
