//! Entity movement against blocks, built on `rc-core`'s vanilla clipping.
//!
//! 1.8.9 `Entity.moveEntity` resolves Y first, then X, then Z, keeps vertical
//! motion on landing (entity classes decide whether to bounce), zeroes the
//! blocked horizontal component and marks `onGround` when moving down into a
//! collision. Living entities also try a `stepHeight` (0.6) step-up.

use glam::DVec3;
use rc_core::aabb::Aabb;
use rc_core::{BlockAccess, BlockPos, BlockState, Direction};

/// Tolerance for faces that only touch (they must not collide).
const TOUCH_EPS: f64 = 1.0e-9;
/// Epsilon used when collecting candidate blocks along a sweep.
const SWEEP_EPS: f64 = 1.0e-7;

/// Clip one axis against solid unit cubes.
///
/// Unlike a naive use of `rc_core::aabb::clip_axis`, blocks that only touch
/// the box on a perpendicular axis are skipped (strict AABB overlap). This is
/// what lets an entity whose feet sit exactly on y = 64 walk across blocks
/// whose top face is y = 64.
fn clip_axis_blocks(
    world: &dyn BlockAccess,
    bbox: Aabb,
    delta: f64,
    axis: usize,
) -> (f64, Option<Direction>) {
    if delta == 0.0 {
        return (0.0, None);
    }
    let moved = match axis {
        0 => bbox.offset(DVec3::new(delta, 0.0, 0.0)),
        1 => bbox.offset(DVec3::new(0.0, delta, 0.0)),
        _ => bbox.offset(DVec3::new(0.0, 0.0, delta)),
    };
    let swept = Aabb::new(bbox.min.min(moved.min), bbox.max.max(moved.max));
    let min_x = (swept.min.x - SWEEP_EPS).floor() as i32;
    let max_x = (swept.max.x + SWEEP_EPS).floor() as i32;
    let min_y = (swept.min.y - SWEEP_EPS).floor() as i32;
    let max_y = (swept.max.y + SWEEP_EPS).floor() as i32;
    let min_z = (swept.min.z - SWEEP_EPS).floor() as i32;
    let max_z = (swept.max.z + SWEEP_EPS).floor() as i32;
    let mut best = delta;
    let mut hit = None;

    for y in min_y..=max_y {
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let pos = BlockPos::new(x, y, z);
                let solid = if (0..256).contains(&y) {
                    world.is_solid(pos)
                } else {
                    // Only vertical motion is stopped outside the build height.
                    axis == 1
                };
                if !solid {
                    continue;
                }
                // Perpendicular overlap is strict: touching faces are not hits.
                if (axis != 0
                    && ((x as f64 + 1.0) <= bbox.min.x + TOUCH_EPS
                        || (x as f64) >= bbox.max.x - TOUCH_EPS))
                    || (axis != 1
                        && ((y as f64 + 1.0) <= bbox.min.y + TOUCH_EPS
                            || (y as f64) >= bbox.max.y - TOUCH_EPS))
                    || (axis != 2
                        && ((z as f64 + 1.0) <= bbox.min.z + TOUCH_EPS
                            || (z as f64) >= bbox.max.z - TOUCH_EPS))
                {
                    continue;
                }
                match axis {
                    0 => {
                        if delta > 0.0 && x as f64 >= bbox.max.x - SWEEP_EPS {
                            let d = (x as f64 - bbox.max.x).max(0.0);
                            if d < best {
                                best = d;
                                hit = Some(Direction::West);
                            }
                        } else if delta < 0.0 && (x as f64 + 1.0) <= bbox.min.x + SWEEP_EPS {
                            let d = ((x as f64 + 1.0) - bbox.min.x).min(0.0);
                            if d > best {
                                best = d;
                                hit = Some(Direction::East);
                            }
                        }
                    }
                    1 => {
                        if delta > 0.0 && y as f64 >= bbox.max.y - SWEEP_EPS {
                            let d = (y as f64 - bbox.max.y).max(0.0);
                            if d < best {
                                best = d;
                                hit = Some(Direction::Down);
                            }
                        } else if delta < 0.0 && (y as f64 + 1.0) <= bbox.min.y + SWEEP_EPS {
                            let d = ((y as f64 + 1.0) - bbox.min.y).min(0.0);
                            if d > best {
                                best = d;
                                hit = Some(Direction::Up);
                            }
                        }
                    }
                    _ => {
                        if delta > 0.0 && z as f64 >= bbox.max.z - SWEEP_EPS {
                            let d = (z as f64 - bbox.max.z).max(0.0);
                            if d < best {
                                best = d;
                                hit = Some(Direction::North);
                            }
                        } else if delta < 0.0 && (z as f64 + 1.0) <= bbox.min.z + SWEEP_EPS {
                            let d = ((z as f64 + 1.0) - bbox.min.z).min(0.0);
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

/// Vanilla Y, X, Z clipping order against full blocks.
fn clip_move_blocks(
    world: &dyn BlockAccess,
    bbox: Aabb,
    delta: DVec3,
) -> (DVec3, [Option<Direction>; 3]) {
    let (dy, hy) = clip_axis_blocks(world, bbox, delta.y, 1);
    let mut moved_box = bbox.offset(DVec3::new(0.0, dy, 0.0));
    let (dx, hx) = clip_axis_blocks(world, moved_box, delta.x, 0);
    moved_box = moved_box.offset(DVec3::new(dx, 0.0, 0.0));
    let (dz, hz) = clip_axis_blocks(world, moved_box, delta.z, 2);
    (DVec3::new(dx, dy, dz), [hx, hy, hz])
}

/// Outcome of one `moveEntity`-style displacement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveResult {
    /// Allowed displacement after collision.
    pub delta: DVec3,
    pub hit_x: Option<Direction>,
    pub hit_y: Option<Direction>,
    pub hit_z: Option<Direction>,
    pub collided_horizontally: bool,
    pub collided_vertically: bool,
    pub on_ground: bool,
    pub hit_ceiling: bool,
}

impl MoveResult {
    pub fn moved_horizontally(&self) -> bool {
        self.delta.x != 0.0 || self.delta.z != 0.0
    }

    /// True when movement was stopped by a block on any axis.
    pub fn collided(&self) -> bool {
        self.hit_x.is_some() || self.hit_y.is_some() || self.hit_z.is_some()
    }
}

/// Move an entity box by `motion`, with optional step-up.
///
/// `position` is not modified; add `result.delta` to the entity position. The
/// bounding box is derived from `position` (feet centre) and `width`/`height`.
/// When `step_height > 0` and a horizontal move is blocked while grounded (or
/// while falling), the box tries to rise by up to `step_height`, move, and drop
/// onto the ledge, keeping the step when it moves farther horizontally.
pub fn move_entity(
    world: &dyn BlockAccess,
    position: DVec3,
    motion: DVec3,
    width: f64,
    height: f64,
    step_height: f64,
    was_on_ground: bool,
) -> MoveResult {
    let start = Aabb::from_entity(position, width, height);
    let (delta, hits) = clip_move_blocks(world, start, motion);
    let mut final_delta = delta;
    let mut hit_x = hits[0];
    let mut hit_y = hits[1];
    let mut hit_z = hits[2];

    let horizontal_blocked = hit_x.is_some() || hit_z.is_some();
    let can_step = step_height > 0.0
        && horizontal_blocked
        && (was_on_ground || (hits[1].is_some() && motion.y < 0.0));
    if can_step {
        let (up, _) = clip_axis_blocks(world, start, step_height, 1);
        if up > 0.0 {
            let lifted = start.offset(DVec3::new(0.0, up, 0.0));
            let (sx, hx) = clip_axis_blocks(world, lifted, motion.x, 0);
            let after_x = lifted.offset(DVec3::new(sx, 0.0, 0.0));
            let (sz, hz) = clip_axis_blocks(world, after_x, motion.z, 2);
            let stepped = after_x.offset(DVec3::new(0.0, 0.0, sz));
            let (drop, hy) = clip_axis_blocks(world, stepped, -up, 1);
            let normal_h2 = final_delta.x * final_delta.x + final_delta.z * final_delta.z;
            let step_h2 = sx * sx + sz * sz;
            if step_h2 > normal_h2 + 1.0e-12 {
                final_delta = DVec3::new(sx, up + drop, sz);
                hit_x = hx;
                hit_y = hy;
                hit_z = hz;
            }
        }
    }

    let collided_vertically = final_delta.y != motion.y;
    let collided_horizontally = final_delta.x != motion.x || final_delta.z != motion.z;
    let on_ground = collided_vertically && motion.y < 0.0;
    MoveResult {
        delta: final_delta,
        hit_x,
        hit_y,
        hit_z,
        collided_horizontally,
        collided_vertically,
        on_ground,
        hit_ceiling: collided_vertically && motion.y > 0.0,
    }
}

/// True when the entity is supported by a block just below its feet.
pub fn is_supported(world: &dyn BlockAccess, position: DVec3, width: f64) -> bool {
    let half = width * 0.5;
    let bbox = Aabb::new(
        DVec3::new(position.x - half, position.y - 0.02, position.z - half),
        DVec3::new(position.x + half, position.y, position.z + half),
    );
    rc_physics::collides_world(world, &[], bbox)
}

/// Block state directly below the entity's feet (used for friction).
pub fn state_below(world: &dyn BlockAccess, position: DVec3, width: f64) -> BlockState {
    let _ = width;
    let pos = BlockPos::new(
        position.x.floor() as i32,
        (position.y - 0.2).floor() as i32,
        position.z.floor() as i32,
    );
    let state = world.block_state(pos);
    if state.is_air() {
        world.block_state(pos.down())
    } else {
        state
    }
}

/// Vanilla `Block.slipperiness` for the block under the entity, as f32.
pub fn slipperiness_below(world: &dyn BlockAccess, position: DVec3, width: f64) -> f32 {
    rc_physics::block_slipperiness(state_below(world, position, width))
}

/// True when the entity's box is in water (vanilla `handleWaterMovement`).
pub fn in_water(world: &dyn BlockAccess, position: DVec3, width: f64, height: f64) -> bool {
    rc_physics::handle_water_movement(world, Aabb::from_entity(position, width, height))
}

/// True when the entity's box is in lava.
pub fn in_lava(world: &dyn BlockAccess, position: DVec3, width: f64, height: f64) -> bool {
    rc_physics::is_in_lava(world, Aabb::from_entity(position, width, height))
}

/// True when any water block volume overlaps `bbox`.
pub fn water_in_aabb(world: &dyn BlockAccess, bbox: Aabb) -> bool {
    if bbox.min.x >= bbox.max.x || bbox.min.y >= bbox.max.y || bbox.min.z >= bbox.max.z {
        return false;
    }
    let min_x = (bbox.min.x + 1.0e-7).floor() as i32;
    let max_x = (bbox.max.x - 1.0e-7).floor() as i32;
    let min_y = (bbox.min.y + 1.0e-7).floor() as i32;
    let max_y = (bbox.max.y - 1.0e-7).floor() as i32;
    let min_z = (bbox.min.z + 1.0e-7).floor() as i32;
    let max_z = (bbox.max.z - 1.0e-7).floor() as i32;
    for y in min_y..=max_y {
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let pos = BlockPos::new(x, y, z);
                let state = world.block_state(pos);
                if rc_physics::is_water(state) {
                    let height = rc_physics::liquid_surface_height(state.meta());
                    let liquid = Aabb::new(
                        DVec3::new(x as f64, y as f64, z as f64),
                        DVec3::new(x as f64 + 1.0, y as f64 + height, z as f64 + 1.0),
                    );
                    if liquid.intersects(bbox) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

/// True when the entity's box contains a cobweb block.
pub fn in_cobweb(world: &dyn BlockAccess, position: DVec3, width: f64, height: f64) -> bool {
    let bbox = Aabb::from_entity(position, width, height);
    let min_x = (bbox.min.x - 1.0e-7).floor() as i32;
    let max_x = (bbox.max.x + 1.0e-7).floor() as i32;
    let min_y = (bbox.min.y - 1.0e-7).floor() as i32;
    let max_y = (bbox.max.y + 1.0e-7).floor() as i32;
    let min_z = (bbox.min.z - 1.0e-7).floor() as i32;
    let max_z = (bbox.max.z + 1.0e-7).floor() as i32;
    for y in min_y..=max_y {
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                let pos = BlockPos::new(x, y, z);
                if world.block_state(pos).id() == 30 && Aabb::unit_block(x, y, z).intersects(bbox) {
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Flat {
        ground: i32,
    }
    impl BlockAccess for Flat {
        fn block_state(&self, pos: BlockPos) -> BlockState {
            if pos.y <= self.ground {
                BlockState::new(1, 0)
            } else {
                BlockState::AIR
            }
        }
    }

    struct Wall {
        x: i32,
        top: i32,
    }
    impl BlockAccess for Wall {
        fn block_state(&self, pos: BlockPos) -> BlockState {
            if pos.y <= 63 || (pos.x == self.x && pos.y <= self.top) {
                BlockState::new(1, 0)
            } else {
                BlockState::AIR
            }
        }
    }

    #[test]
    fn falling_box_stops_on_ground() {
        let world = Flat { ground: 63 };
        let res = move_entity(
            &world,
            DVec3::new(0.5, 70.0, 0.5),
            DVec3::new(0.0, -10.0, 0.0),
            0.6,
            1.8,
            0.0,
            false,
        );
        assert!((res.delta.y - -6.0).abs() < 1e-12);
        assert!(res.on_ground);
        assert!(res.collided_vertically);
        assert_eq!(res.hit_y, Some(Direction::Up));
    }

    #[test]
    fn horizontal_move_into_wall_stops_and_zeroes_component() {
        let world = Wall { x: 2, top: 70 };
        let res = move_entity(
            &world,
            DVec3::new(0.5, 64.0, 0.5),
            DVec3::new(2.0, 0.0, 0.0),
            0.6,
            1.8,
            0.6,
            true,
        );
        // Block starts at x=2, box max width half 0.3 -> reaches 1.7.
        assert!((res.delta.x - 1.2).abs() < 1e-12);
        assert!(
            res.delta.y.abs() < 1e-12,
            "a 0.6 step cannot climb a full block"
        );
        assert!(res.hit_x.is_some());
        assert!(!res.on_ground);
    }

    #[test]
    fn step_up_climbs_one_block_ledge() {
        let world = Wall { x: 2, top: 64 };
        // Ground at y=63, ledge block at y=64, top surface y=65.
        let res = move_entity(
            &world,
            DVec3::new(0.5, 64.0, 0.5),
            DVec3::new(1.5, 0.0, 0.0),
            0.6,
            1.8,
            1.05,
            true,
        );
        // Stepped onto the block top (y = 65) and moved the full distance.
        assert!((res.delta.y - 1.0).abs() < 1e-9, "delta = {:?}", res.delta);
        assert!((res.delta.x - 1.5).abs() < 1e-9, "delta = {:?}", res.delta);
    }

    #[test]
    fn no_step_when_in_air_or_step_height_zero() {
        let world = Wall { x: 2, top: 64 };
        let no_step = move_entity(
            &world,
            DVec3::new(0.5, 64.0, 0.5),
            DVec3::new(1.5, 0.0, 0.0),
            0.6,
            1.8,
            0.0,
            true,
        );
        assert!(no_step.delta.y == 0.0);
        let in_air = move_entity(
            &world,
            DVec3::new(0.5, 64.0, 0.5),
            DVec3::new(1.5, 0.0, 0.0),
            0.6,
            1.8,
            0.6,
            false,
        );
        assert!(in_air.delta.y == 0.0);
    }

    #[test]
    fn ceiling_stops_upward_move() {
        struct Roof;
        impl BlockAccess for Roof {
            fn block_state(&self, pos: BlockPos) -> BlockState {
                if pos.y == 67 {
                    BlockState::new(1, 0)
                } else {
                    BlockState::AIR
                }
            }
        }
        let res = move_entity(
            &Roof,
            DVec3::new(0.5, 64.0, 0.5),
            DVec3::new(0.0, 3.0, 0.0),
            0.6,
            1.8,
            0.0,
            false,
        );
        assert!((res.delta.y - 1.2).abs() < 1e-12);
        assert!(res.hit_ceiling);
        assert!(!res.on_ground);
    }

    #[test]
    fn water_lava_and_cobweb_detection() {
        struct Blocks;
        impl BlockAccess for Blocks {
            fn block_state(&self, pos: BlockPos) -> BlockState {
                match (pos.x, pos.y, pos.z) {
                    (0, 64, 0) => BlockState::new(9, 0),
                    (2, 64, 0) => BlockState::new(11, 0),
                    (4, 64, 0) => BlockState::new(30, 0),
                    _ => BlockState::AIR,
                }
            }
        }
        let at = |x, y| DVec3::new(x, y, 0.5);
        assert!(in_water(&Blocks, at(0.5, 64.0), 0.6, 1.8));
        assert!(!in_water(&Blocks, at(0.5, 66.0), 0.6, 1.8));
        assert!(in_lava(&Blocks, at(2.5, 64.0), 0.6, 1.8));
        assert!(in_cobweb(&Blocks, at(4.5, 64.0), 0.6, 1.8));
        assert!(!in_cobweb(&Blocks, at(5.5, 64.0), 0.6, 1.8));
        assert_eq!(state_below(&Blocks, at(9.5, 64.0), 0.6), BlockState::AIR);
        let flat = Flat { ground: 63 };
        assert_eq!(slipperiness_below(&flat, at(9.5, 64.0), 0.6), 0.6);
        assert!(is_supported(&flat, at(9.5, 64.0), 0.6));
        assert!(!is_supported(&flat, at(9.5, 64.5), 0.6));
    }
}
