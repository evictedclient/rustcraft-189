//! Block and entity ray tracing.

use crate::collision::{block_boxes_for_raycast, is_liquid, is_plain_full_cube};
use crate::constants::*;
use glam::DVec3;
use rc_core::aabb::Aabb;
use rc_core::{BlockAccess, BlockPos, BlockState, Direction, GameMode};

/// Result of tracing a ray against blocks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockRayHit {
    pub pos: BlockPos,
    pub state: BlockState,
    /// Exact world-space intersection point.
    pub point: DVec3,
    /// Outward face normal of the block that was hit.
    pub face: Direction,
    /// Distance along the normalised ray.
    pub distance: f64,
    /// True when the ray origin was already inside the target box.
    pub inside: bool,
}

/// Result of tracing a ray against entity boxes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EntityRayHit {
    /// Index into the slice passed to `raycast_entities`.
    pub index: usize,
    pub point: DVec3,
    pub face: Direction,
    pub distance: f64,
    pub inside: bool,
}

/// Result of a generic ray/AABB intersection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AabbRayHit {
    pub point: DVec3,
    pub face: Direction,
    pub distance: f64,
    pub inside: bool,
}

/// Intersect a ray with an AABB using the slab method.
///
/// `direction` must be normalised for `distance` to be in blocks. Returns the
/// nearest hit at or after the ray origin. When the origin is inside the box,
/// the hit is at distance 0 with `inside = true`; `face` is then the face the
/// ray is moving toward.
pub fn ray_intersect_aabb(
    origin: DVec3,
    direction: DVec3,
    max_distance: f64,
    aabb: Aabb,
) -> Option<AabbRayHit> {
    let mut t_min = 0.0_f64;
    let mut t_max = max_distance;
    let mut hit_axis = 0usize;
    let mut hit_sign = 0.0_f64;

    for axis in 0..3 {
        let o = origin[axis];
        let d = direction[axis];
        let (min, max) = (aabb.min[axis], aabb.max[axis]);
        if d.abs() < 1.0e-12 {
            if o < min || o > max {
                return None;
            }
            continue;
        }
        let mut t1 = (min - o) / d;
        let mut t2 = (max - o) / d;
        let mut sign = -1.0;
        if t1 > t2 {
            std::mem::swap(&mut t1, &mut t2);
            sign = 1.0;
        }
        if t1 > t_min {
            t_min = t1;
            hit_axis = axis;
            hit_sign = sign;
        }
        // sign > 0 means the ray enters through the max face of this axis
        // (e.g. moving in -X enters the +X/East face).
        if t2 < t_max {
            t_max = t2;
        }
        if t_min > t_max {
            return None;
        }
    }

    let inside = t_min <= 0.0;
    let distance = if inside { 0.0 } else { t_min };
    let point = if inside {
        origin
    } else {
        origin + direction * distance
    };

    let face = if inside {
        // Pointing opposite to the dominant ray direction.
        let dominant =
            if direction.x.abs() >= direction.y.abs() && direction.x.abs() >= direction.z.abs() {
                0
            } else if direction.y.abs() >= direction.z.abs() {
                1
            } else {
                2
            };
        match dominant {
            0 => {
                if direction.x > 0.0 {
                    Direction::West
                } else {
                    Direction::East
                }
            }
            1 => {
                if direction.y > 0.0 {
                    Direction::Down
                } else {
                    Direction::Up
                }
            }
            _ => {
                if direction.z > 0.0 {
                    Direction::North
                } else {
                    Direction::South
                }
            }
        }
    } else {
        face_from_axis_sign(hit_axis, hit_sign)
    };

    Some(AabbRayHit {
        point,
        face,
        distance,
        inside,
    })
}

/// `sign > 0` means entry through the positive (max) side of the axis.
fn face_from_axis_sign(axis: usize, sign: f64) -> Direction {
    match axis {
        0 => {
            if sign > 0.0 {
                Direction::East
            } else {
                Direction::West
            }
        }
        1 => {
            if sign > 0.0 {
                Direction::Up
            } else {
                Direction::Down
            }
        }
        _ => {
            if sign > 0.0 {
                Direction::South
            } else {
                Direction::North
            }
        }
    }
}

fn targetable(state: BlockState, include_fluids: bool) -> bool {
    if state.is_air() {
        return false;
    }
    if is_liquid(state) {
        include_fluids
    } else {
        true
    }
}

/// Trace a ray against blocks.
///
/// The ray is tested cell by cell with a 3D DDA. Cells are checked in order,
/// and inside each cell the ray is tested against the block's collision boxes
/// (or a small selection box for non-collidable decorations such as torches
/// and flowers). Liquids are skipped unless `include_fluids` is true, in which
/// case a liquid is treated as a full cell. Returns the first hit within
/// `max_distance`, or `None`.
pub fn raycast_blocks(
    world: &dyn BlockAccess,
    origin: DVec3,
    direction: DVec3,
    max_distance: f64,
    include_fluids: bool,
) -> Option<BlockRayHit> {
    if !origin.is_finite() || !direction.is_finite() || max_distance < 0.0 {
        return None;
    }
    let len = direction.length();
    if len < 1.0e-12 {
        return None;
    }
    let dir = direction / len;

    // Very large coordinates can overflow i32; clamp and reject.
    if origin.x.abs() > 3.0e7 || origin.z.abs() > 3.0e7 || origin.y.abs() > 1.0e6 {
        return None;
    }

    let mut cell = BlockPos::new(
        origin.x.floor() as i32,
        origin.y.floor() as i32,
        origin.z.floor() as i32,
    );
    let mut step = [0_i32; 3];
    let mut t_max = [f64::INFINITY; 3];
    let mut t_delta = [f64::INFINITY; 3];
    let cell_xyz = [cell.x, cell.y, cell.z];
    for axis in 0..3 {
        let d = dir[axis];
        if d > 0.0 {
            step[axis] = 1;
            t_max[axis] = ((cell_xyz[axis] + 1) as f64 - origin[axis]) / d;
            t_delta[axis] = 1.0 / d;
        } else if d < 0.0 {
            step[axis] = -1;
            t_max[axis] = (cell_xyz[axis] as f64 - origin[axis]) / d;
            t_delta[axis] = -1.0 / d;
        }
    }

    let end_cell = BlockPos::new(
        (origin.x + dir.x * max_distance).floor() as i32,
        (origin.y + dir.y * max_distance).floor() as i32,
        (origin.z + dir.z * max_distance).floor() as i32,
    );

    let mut boxes = Vec::new();
    let mut t_enter = 0.0;
    // Bound iterations by distance in cells plus a safety margin.
    let cell_span = (end_cell.x - cell.x).unsigned_abs()
        + (end_cell.y - cell.y).unsigned_abs()
        + (end_cell.z - cell.z).unsigned_abs();
    let max_steps = cell_span.min(4096) as usize + 8;

    for _ in 0..max_steps {
        if t_enter > max_distance + 1.0e-9 {
            break;
        }
        let state = world.block_state(cell);
        if targetable(state, include_fluids) {
            boxes.clear();
            if is_liquid(state) || is_plain_full_cube(state) {
                boxes.push(Aabb::unit_block(cell.x, cell.y, cell.z));
            } else {
                block_boxes_for_raycast(world, cell, state, &mut boxes);
            }

            let mut best: Option<AabbRayHit> = None;
            for b in &boxes {
                if let Some(hit) = ray_intersect_aabb(origin, dir, max_distance, *b) {
                    // Ignore hits behind where the ray entered this cell
                    // (except for floating-point noise).
                    if hit.distance + 1.0e-6 < t_enter && !hit.inside {
                        continue;
                    }
                    if best.map_or(true, |cur| hit.distance < cur.distance) {
                        best = Some(hit);
                    }
                }
            }
            if let Some(hit) = best {
                return Some(BlockRayHit {
                    pos: cell,
                    state,
                    point: hit.point,
                    face: hit.face,
                    distance: hit.distance,
                    inside: hit.inside,
                });
            }
        }

        if cell == end_cell {
            break;
        }
        // Advance to the next cell along the smallest t_max.
        let (axis, next_t) = if t_max[0] <= t_max[1] && t_max[0] <= t_max[2] {
            (0, t_max[0])
        } else if t_max[1] <= t_max[2] {
            (1, t_max[1])
        } else {
            (2, t_max[2])
        };
        if next_t > max_distance {
            break;
        }
        t_enter = next_t;
        match axis {
            0 => cell.x += step[0],
            1 => cell.y += step[1],
            _ => cell.z += step[2],
        }
        t_max[axis] += t_delta[axis];
    }
    None
}

/// Trace a ray against entity boxes, returning the nearest hit.
pub fn raycast_entities(
    origin: DVec3,
    direction: DVec3,
    max_distance: f64,
    targets: &[Aabb],
) -> Option<EntityRayHit> {
    let len = direction.length();
    if len < 1.0e-12 || max_distance < 0.0 {
        return None;
    }
    let dir = direction / len;
    let mut best: Option<EntityRayHit> = None;
    for (index, &aabb) in targets.iter().enumerate() {
        if let Some(hit) = ray_intersect_aabb(origin, dir, max_distance, aabb) {
            if best.map_or(true, |cur| hit.distance < cur.distance) {
                best = Some(EntityRayHit {
                    index,
                    point: hit.point,
                    face: hit.face,
                    distance: hit.distance,
                    inside: hit.inside,
                });
            }
        }
    }
    best
}

/// Trace from the player's eye along their look vector against blocks.
pub fn raycast_from_player(
    world: &dyn BlockAccess,
    state: &crate::player::PlayerState,
    game_mode: GameMode,
    include_fluids: bool,
) -> Option<BlockRayHit> {
    let reach = if matches!(game_mode, GameMode::Creative | GameMode::Spectator) {
        CREATIVE_BLOCK_REACH
    } else {
        SURVIVAL_BLOCK_REACH
    };
    raycast_blocks(
        world,
        state.eye_position(),
        state.look_vector(),
        reach,
        include_fluids,
    )
}

/// Trace from the player's eye for entity attacks (3.0 block reach).
pub fn raycast_entity_from_player(
    state: &crate::player::PlayerState,
    targets: &[Aabb],
    max_distance: Option<f64>,
) -> Option<EntityRayHit> {
    raycast_entities(
        state.eye_position(),
        state.look_vector(),
        max_distance.unwrap_or(ENTITY_ATTACK_REACH),
        targets,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ray_intersects_unit_cube_faces_correctly() {
        let cube = Aabb::unit_block(2, 0, 0);
        // Moving +X into the cube hits the West face at x=2.
        let hit = ray_intersect_aabb(
            DVec3::new(0.5, 0.5, 0.5),
            DVec3::new(1.0, 0.0, 0.0),
            10.0,
            cube,
        )
        .unwrap();
        assert_eq!(hit.face, Direction::West);
        assert!((hit.distance - 1.5).abs() < 1e-12);
        assert!(!hit.inside);
        // Moving +Y into the bottom hits Down.
        let hit = ray_intersect_aabb(
            DVec3::new(2.5, -2.0, 0.5),
            DVec3::new(0.0, 1.0, 0.0),
            10.0,
            cube,
        )
        .unwrap();
        assert_eq!(hit.face, Direction::Down);
        // Moving -Z from south hits South.
        let hit = ray_intersect_aabb(
            DVec3::new(2.5, 0.5, 3.0),
            DVec3::new(0.0, 0.0, -1.0),
            10.0,
            cube,
        )
        .unwrap();
        assert_eq!(hit.face, Direction::South);
        assert!((hit.point.z - 1.0).abs() < 1e-12);
    }

    #[test]
    fn inside_origin_reports_zero_distance() {
        let cube = Aabb::unit_block(0, 0, 0);
        let hit =
            ray_intersect_aabb(DVec3::splat(0.5), DVec3::new(0.0, 0.0, -1.0), 5.0, cube).unwrap();
        assert!(hit.inside);
        assert_eq!(hit.distance, 0.0);
        assert_eq!(hit.face, Direction::South);
    }

    #[test]
    fn entity_raycast_picks_nearest_index() {
        let targets = [Aabb::unit_block(2, 0, 0), Aabb::unit_block(4, 0, 0)];
        let hit = raycast_entities(DVec3::new(0.5, 0.5, 0.5), DVec3::X, 10.0, &targets).unwrap();
        assert_eq!(hit.index, 0);
        assert!((hit.distance - 1.5).abs() < 1e-12);
    }

    #[test]
    fn missing_ray_returns_none() {
        let cube = Aabb::unit_block(2, 0, 0);
        assert!(ray_intersect_aabb(DVec3::new(0.5, 5.0, 0.5), DVec3::X, 10.0, cube).is_none());
    }
}
