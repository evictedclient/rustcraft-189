//! Block collision shapes and combined collision clipping.
//!
//! `rc_core::aabb::clip_axis` handles plain full-cube blocks and world bounds.
//! Vanilla 1.8.9 also gives partial collision boxes to slabs, stairs, fences,
//! doors and a few other blocks. This module supplies those boxes and extends
//! the core clip with them without duplicating the full-cube algorithm.

use crate::constants::*;
use glam::DVec3;
use rc_core::aabb::{clip_axis, Aabb};
use rc_core::{BlockAccess, BlockPos, BlockState, Direction, BLOCK_AIR};

pub const BLOCK_WEB: u16 = 30;
pub const BLOCK_WATER_FLOWING: u16 = 8;
pub const BLOCK_WATER: u16 = 9;
pub const BLOCK_LAVA_FLOWING: u16 = 10;
pub const BLOCK_LAVA: u16 = 11;
pub const BLOCK_BED: u16 = 26;
pub const BLOCK_STONE_SLAB: u16 = 44;
pub const BLOCK_OAK_STAIRS: u16 = 53;
pub const BLOCK_CHEST: u16 = 54;
pub const BLOCK_FARMLAND: u16 = 60;
pub const BLOCK_WOODEN_DOOR: u16 = 64;
pub const BLOCK_LADDER: u16 = 65;
pub const BLOCK_STONE_STAIRS: u16 = 67;
pub const BLOCK_IRON_DOOR: u16 = 71;
pub const BLOCK_SNOW_LAYER: u16 = 78;
pub const BLOCK_CACTUS: u16 = 81;
pub const BLOCK_FENCE: u16 = 85;
pub const BLOCK_SOUL_SAND: u16 = 88;
pub const BLOCK_CAKE: u16 = 92;
pub const BLOCK_TRAPDOOR: u16 = 96;
pub const BLOCK_VINE: u16 = 106;
pub const BLOCK_FENCE_GATE: u16 = 107;
pub const BLOCK_BRICK_STAIRS: u16 = 108;
pub const BLOCK_STONE_BRICK_STAIRS: u16 = 109;
pub const BLOCK_NETHER_BRICK_FENCE: u16 = 113;
pub const BLOCK_NETHER_BRICK_STAIRS: u16 = 114;
pub const BLOCK_ENCHANTING_TABLE: u16 = 116;
pub const BLOCK_END_PORTAL_FRAME: u16 = 120;
pub const BLOCK_WOODEN_SLAB: u16 = 126;
pub const BLOCK_SANDSTONE_STAIRS: u16 = 128;
pub const BLOCK_SPRUCE_STAIRS: u16 = 134;
pub const BLOCK_BIRCH_STAIRS: u16 = 135;
pub const BLOCK_JUNGLE_STAIRS: u16 = 136;
pub const BLOCK_COBBLESTONE_WALL: u16 = 139;
pub const BLOCK_FLOWER_POT: u16 = 140;
pub const BLOCK_TRAPPED_CHEST: u16 = 146;
pub const BLOCK_DAYLIGHT_DETECTOR: u16 = 151;
pub const BLOCK_HOPPER: u16 = 154;
pub const BLOCK_QUARTZ_STAIRS: u16 = 156;
pub const BLOCK_ACACIA_STAIRS: u16 = 163;
pub const BLOCK_DARK_OAK_STAIRS: u16 = 164;
pub const BLOCK_IRON_TRAPDOOR: u16 = 167;
pub const BLOCK_CARPET: u16 = 171;
pub const BLOCK_RED_SANDSTONE_STAIRS: u16 = 180;
pub const BLOCK_STONE_SLAB2: u16 = 182;
pub const BLOCK_SPRUCE_FENCE_GATE: u16 = 183;
pub const BLOCK_BIRCH_FENCE_GATE: u16 = 184;
pub const BLOCK_JUNGLE_FENCE_GATE: u16 = 185;
pub const BLOCK_DARK_OAK_FENCE_GATE: u16 = 186;
pub const BLOCK_ACACIA_FENCE_GATE: u16 = 187;
pub const BLOCK_SPRUCE_FENCE: u16 = 188;
pub const BLOCK_BIRCH_FENCE: u16 = 189;
pub const BLOCK_JUNGLE_FENCE: u16 = 190;
pub const BLOCK_DARK_OAK_FENCE: u16 = 191;
pub const BLOCK_ACACIA_FENCE: u16 = 192;
pub const BLOCK_SPRUCE_DOOR: u16 = 193;
pub const BLOCK_BIRCH_DOOR: u16 = 194;
pub const BLOCK_JUNGLE_DOOR: u16 = 195;
pub const BLOCK_ACACIA_DOOR: u16 = 196;
pub const BLOCK_DARK_OAK_DOOR: u16 = 197;

/// True for water source and flowing water blocks.
#[inline]
pub fn is_water(state: BlockState) -> bool {
    matches!(state.id(), BLOCK_WATER_FLOWING | BLOCK_WATER)
}

/// True for lava source and flowing lava blocks.
#[inline]
pub fn is_lava(state: BlockState) -> bool {
    matches!(state.id(), BLOCK_LAVA_FLOWING | BLOCK_LAVA)
}

#[inline]
pub fn is_liquid(state: BlockState) -> bool {
    is_water(state) || is_lava(state)
}

/// Fraction of a block filled by a liquid, matching `BlockLiquid.getLiquidHeightPercent`.
#[inline]
pub fn liquid_height_percent(meta: u8) -> f64 {
    let level = if meta >= 8 { 0 } else { meta };
    (level as f64 + 1.0) / 9.0
}

/// Height of the liquid surface inside a block cell.
#[inline]
pub fn liquid_surface_height(meta: u8) -> f64 {
    1.0 - liquid_height_percent(meta)
}

/// Block slipperiness used for ground drag and acceleration scaling.
pub fn block_slipperiness(state: BlockState) -> f32 {
    match state.id() {
        79 | 174 => ICE_SLIPPERINESS, // ice, packed ice
        165 => SLIME_SLIPPERINESS,    // slime block
        _ => DEFAULT_SLIPPERINESS,
    }
}

#[inline]
pub fn is_slime_block(state: BlockState) -> bool {
    state.id() == 165
}

#[inline]
pub fn is_cobweb(state: BlockState) -> bool {
    state.id() == BLOCK_WEB
}

fn is_slab(id: u16) -> bool {
    matches!(id, BLOCK_STONE_SLAB | BLOCK_WOODEN_SLAB | BLOCK_STONE_SLAB2)
}

fn is_stairs(id: u16) -> bool {
    matches!(
        id,
        BLOCK_OAK_STAIRS
            | BLOCK_STONE_STAIRS
            | BLOCK_BRICK_STAIRS
            | BLOCK_STONE_BRICK_STAIRS
            | BLOCK_NETHER_BRICK_STAIRS
            | BLOCK_SANDSTONE_STAIRS
            | BLOCK_SPRUCE_STAIRS
            | BLOCK_BIRCH_STAIRS
            | BLOCK_JUNGLE_STAIRS
            | BLOCK_QUARTZ_STAIRS
            | BLOCK_ACACIA_STAIRS
            | BLOCK_DARK_OAK_STAIRS
            | BLOCK_RED_SANDSTONE_STAIRS
    )
}

fn is_fence(id: u16) -> bool {
    matches!(
        id,
        BLOCK_FENCE
            | BLOCK_NETHER_BRICK_FENCE
            | BLOCK_SPRUCE_FENCE
            | BLOCK_BIRCH_FENCE
            | BLOCK_JUNGLE_FENCE
            | BLOCK_DARK_OAK_FENCE
            | BLOCK_ACACIA_FENCE
    )
}

fn is_wall(id: u16) -> bool {
    id == BLOCK_COBBLESTONE_WALL
}

fn is_fence_gate(id: u16) -> bool {
    matches!(
        id,
        BLOCK_FENCE_GATE
            | BLOCK_SPRUCE_FENCE_GATE
            | BLOCK_BIRCH_FENCE_GATE
            | BLOCK_JUNGLE_FENCE_GATE
            | BLOCK_DARK_OAK_FENCE_GATE
            | BLOCK_ACACIA_FENCE_GATE
    )
}

fn is_door(id: u16) -> bool {
    matches!(
        id,
        BLOCK_WOODEN_DOOR
            | BLOCK_IRON_DOOR
            | BLOCK_SPRUCE_DOOR
            | BLOCK_BIRCH_DOOR
            | BLOCK_JUNGLE_DOOR
            | BLOCK_ACACIA_DOOR
            | BLOCK_DARK_OAK_DOOR
    )
}

fn is_trapdoor(id: u16) -> bool {
    matches!(id, BLOCK_TRAPDOOR | BLOCK_IRON_TRAPDOOR)
}

/// Blocks whose collision shape is not a plain unit cube.
///
/// Any block listed here is excluded from the full-cube fast path in
/// `FullCubeFilter` and supplied through `block_collision_boxes` instead.
pub fn uses_custom_shape(state: BlockState) -> bool {
    let id = state.id();
    is_slab(id)
        || is_stairs(id)
        || is_fence(id)
        || is_wall(id)
        || is_fence_gate(id)
        || is_door(id)
        || is_trapdoor(id)
        || matches!(
            id,
            BLOCK_BED
                | BLOCK_CHEST
                | BLOCK_FARMLAND
                | BLOCK_LADDER
                | BLOCK_SNOW_LAYER
                | BLOCK_CACTUS
                | BLOCK_SOUL_SAND
                | BLOCK_CAKE
                | BLOCK_VINE
                | BLOCK_ENCHANTING_TABLE
                | BLOCK_END_PORTAL_FRAME
                | BLOCK_FLOWER_POT
                | BLOCK_TRAPPED_CHEST
                | BLOCK_DAYLIGHT_DETECTOR
                | BLOCK_HOPPER
                | BLOCK_CARPET
        )
}

/// A block handled by the core full-cube clipping path.
#[inline]
pub fn is_plain_full_cube(state: BlockState) -> bool {
    state.is_solid() && !uses_custom_shape(state)
}

struct FullCubeFilter<'a> {
    world: &'a dyn BlockAccess,
}

impl BlockAccess for FullCubeFilter<'_> {
    fn block_state(&self, pos: BlockPos) -> BlockState {
        self.world.block_state(pos)
    }

    fn is_solid(&self, pos: BlockPos) -> bool {
        is_plain_full_cube(self.world.block_state(pos))
    }

    fn is_air(&self, pos: BlockPos) -> bool {
        let state = self.world.block_state(pos);
        state.is_air() || (state.is_solid() && uses_custom_shape(state))
    }
}

fn unit(pos: BlockPos) -> Aabb {
    Aabb::unit_block(pos.x, pos.y, pos.z)
}

fn shape(pos: BlockPos, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Aabb {
    let o = DVec3::new(pos.x as f64, pos.y as f64, pos.z as f64);
    Aabb::new(o + DVec3::new(x0, y0, z0), o + DVec3::new(x1, y1, z1))
}

#[allow(clippy::too_many_arguments)]
fn push(out: &mut Vec<Aabb>, pos: BlockPos, x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) {
    out.push(shape(pos, x0, y0, z0, x1, y1, z1));
}

fn connects_to_fence(world: &dyn BlockAccess, pos: BlockPos) -> bool {
    let state = world.block_state(pos);
    if state.is_air() {
        return false;
    }
    is_plain_full_cube(state)
        || is_fence(state.id())
        || is_wall(state.id())
        || is_fence_gate(state.id())
}

fn add_fence_like(
    world: &dyn BlockAccess,
    pos: BlockPos,
    state: BlockState,
    half_width: f64,
    out: &mut Vec<Aabb>,
) {
    let lo = 0.5 - half_width;
    let hi = 0.5 + half_width;
    let arm_lo = 0.5 - half_width * 0.75;
    let arm_hi = 0.5 + half_width * 0.75;
    push(out, pos, lo, 0.0, lo, hi, 1.5, hi);
    if connects_to_fence(world, pos.offset(0, 0, -1)) {
        push(out, pos, arm_lo, 0.0, 0.0, arm_hi, 1.5, 0.5);
    }
    if connects_to_fence(world, pos.offset(0, 0, 1)) {
        push(out, pos, arm_lo, 0.0, 0.5, arm_hi, 1.5, 1.0);
    }
    if connects_to_fence(world, pos.offset(-1, 0, 0)) {
        push(out, pos, 0.0, 0.0, arm_lo, 0.5, 1.5, arm_hi);
    }
    if connects_to_fence(world, pos.offset(1, 0, 0)) {
        push(out, pos, 0.5, 0.0, arm_lo, 1.0, 1.5, arm_hi);
    }
    let _ = state;
}

fn add_door_boxes(world: &dyn BlockAccess, pos: BlockPos, state: BlockState, out: &mut Vec<Aabb>) {
    let id = state.id();
    let meta = state.meta();
    let lower_meta = if meta & 8 != 0 {
        let below = world.block_state(pos.down());
        if below.id() == id {
            below.meta()
        } else {
            0
        }
    } else {
        meta
    };
    let hinge_right = meta & 1 != 0;
    let open = lower_meta & 4 != 0;
    // getStateFromMeta: horizontal(meta & 3).rotateYCCW() => East, South, West, North.
    let facing = match lower_meta & 3 {
        0 => Direction::East,
        1 => Direction::South,
        2 => Direction::West,
        _ => Direction::North,
    };
    let f = 0.1875;
    let (x0, z0, x1, z1) = if open {
        match facing {
            Direction::East => {
                if !hinge_right {
                    (0.0, 0.0, 1.0, f)
                } else {
                    (0.0, 1.0 - f, 1.0, 1.0)
                }
            }
            Direction::South => {
                if !hinge_right {
                    (1.0 - f, 0.0, 1.0, 1.0)
                } else {
                    (0.0, 0.0, f, 1.0)
                }
            }
            Direction::West => {
                if !hinge_right {
                    (0.0, 1.0 - f, 1.0, 1.0)
                } else {
                    (0.0, 0.0, 1.0, f)
                }
            }
            _ => {
                if !hinge_right {
                    (0.0, 0.0, f, 1.0)
                } else {
                    (1.0 - f, 0.0, 1.0, 1.0)
                }
            }
        }
    } else {
        match facing {
            Direction::East => (0.0, 0.0, f, 1.0),
            Direction::South => (0.0, 0.0, 1.0, f),
            Direction::West => (1.0 - f, 0.0, 1.0, 1.0),
            _ => (0.0, 1.0 - f, 1.0, 1.0),
        }
    };
    push(out, pos, x0, 0.0, z0, x1, 1.0, z1);
}

/// Append the collision boxes of `state` at `pos` to `out`.
///
/// Blocks without collision (air, water, lava, plants, torches, vines) add
/// nothing. Plain full cubes add one unit box. Partial blocks use 1.8.9 shape
/// rules, including fence/wall connections read from `world`.
pub fn block_collision_boxes(
    world: &dyn BlockAccess,
    pos: BlockPos,
    state: BlockState,
    out: &mut Vec<Aabb>,
) {
    let id = state.id();
    if id == BLOCK_AIR {
        return;
    }

    // Non-solid blocks have no collision unless they are one of the thin
    // blocks below. `transparent` blocks like stairs and slabs are solid in
    // the registry but use custom shapes.
    if !uses_custom_shape(state) {
        if state.is_solid() {
            out.push(unit(pos));
        }
        return;
    }

    let meta = state.meta();

    if is_slab(id) {
        if meta & 8 != 0 {
            push(out, pos, 0.0, 0.5, 0.0, 1.0, 1.0, 1.0);
        } else {
            push(out, pos, 0.0, 0.0, 0.0, 1.0, 0.5, 1.0);
        }
        return;
    }

    if is_stairs(id) {
        let top = meta & 4 != 0;
        let (base_y0, base_y1, step_y0, step_y1) = if top {
            (0.5, 1.0, 0.0, 0.5)
        } else {
            (0.0, 0.5, 0.5, 1.0)
        };
        push(out, pos, 0.0, base_y0, 0.0, 1.0, base_y1, 1.0);
        match meta & 3 {
            0 => push(out, pos, 0.5, step_y0, 0.0, 1.0, step_y1, 1.0), // east
            1 => push(out, pos, 0.0, step_y0, 0.0, 0.5, step_y1, 1.0), // west
            2 => push(out, pos, 0.0, step_y0, 0.5, 1.0, step_y1, 1.0), // south
            _ => push(out, pos, 0.0, step_y0, 0.0, 1.0, step_y1, 0.5), // north
        }
        return;
    }

    if is_fence(id) {
        add_fence_like(world, pos, state, 0.125, out);
        return;
    }

    if is_wall(id) {
        add_fence_like(world, pos, state, 0.25, out);
        return;
    }

    if is_fence_gate(id) {
        // Open gates have no collision. Closed gates are 1.5 blocks tall.
        if meta & 4 != 0 {
            return;
        }
        if meta & 1 == 0 {
            push(out, pos, 0.0, 0.0, 0.375, 1.0, 1.5, 0.625);
        } else {
            push(out, pos, 0.375, 0.0, 0.0, 0.625, 1.5, 1.0);
        }
        return;
    }

    if is_door(id) {
        add_door_boxes(world, pos, state, out);
        return;
    }

    if is_trapdoor(id) {
        let f = 0.1875;
        let top = meta & 8 != 0;
        let open = meta & 4 != 0;
        if !open {
            if top {
                push(out, pos, 0.0, 1.0 - f, 0.0, 1.0, 1.0, 1.0);
            } else {
                push(out, pos, 0.0, 0.0, 0.0, 1.0, f, 1.0);
            }
        } else {
            match meta & 3 {
                0 => push(out, pos, 0.0, 0.0, 0.0, 1.0, 1.0, f),
                1 => push(out, pos, 1.0 - f, 0.0, 0.0, 1.0, 1.0, 1.0),
                2 => push(out, pos, 0.0, 0.0, 1.0 - f, 1.0, 1.0, 1.0),
                _ => push(out, pos, 0.0, 0.0, 0.0, f, 1.0, 1.0),
            }
        }
        return;
    }

    match id {
        BLOCK_LADDER => {
            let f = 0.125;
            // getStateFromMeta: meta is an EnumFacing index; Y values map to NORTH.
            match meta {
                3 => push(out, pos, 0.0, 0.0, 0.0, 1.0, 1.0, f), // SOUTH
                4 => push(out, pos, 1.0 - f, 0.0, 0.0, 1.0, 1.0, 1.0), // WEST
                5 => push(out, pos, 0.0, 0.0, 0.0, f, 1.0, 1.0), // EAST
                _ => push(out, pos, 0.0, 0.0, 1.0 - f, 1.0, 1.0, 1.0), // NORTH (and default)
            }
        }
        BLOCK_VINE => {}
        BLOCK_SNOW_LAYER => {
            let layers = (meta & 7) as f64 + 1.0;
            push(out, pos, 0.0, 0.0, 0.0, 1.0, layers * 0.125, 1.0);
        }
        BLOCK_CARPET => push(out, pos, 0.0, 0.0, 0.0, 1.0, 0.0625, 1.0),
        BLOCK_SOUL_SAND | BLOCK_FARMLAND => push(out, pos, 0.0, 0.0, 0.0, 1.0, 0.9375, 1.0),
        BLOCK_CACTUS => push(out, pos, 0.0625, 0.0, 0.0625, 0.9375, 1.0, 0.9375),
        BLOCK_BED => push(out, pos, 0.0, 0.0, 0.0, 1.0, 0.5625, 1.0),
        BLOCK_CHEST | BLOCK_TRAPPED_CHEST => push(out, pos, 0.0, 0.0, 0.0, 1.0, 0.875, 1.0),
        BLOCK_ENCHANTING_TABLE => push(out, pos, 0.0, 0.0, 0.0, 1.0, 0.75, 1.0),
        BLOCK_END_PORTAL_FRAME => push(out, pos, 0.0, 0.0, 0.0, 1.0, 0.8125, 1.0),
        BLOCK_DAYLIGHT_DETECTOR => push(out, pos, 0.0, 0.0, 0.0, 1.0, 0.375, 1.0),
        BLOCK_HOPPER => push(out, pos, 0.0, 0.0, 0.0, 1.0, 0.625, 1.0),
        BLOCK_FLOWER_POT => push(out, pos, 0.3125, 0.0, 0.3125, 0.6875, 0.375, 0.6875),
        BLOCK_CAKE => push(out, pos, 0.0625, 0.0, 0.0625, 0.9375, 0.5, 0.9375),
        _ => {
            if state.is_solid() {
                out.push(unit(pos));
            }
        }
    }
}

/// Boxes used for block targeting by rays. Blocks without collision still need
/// a small box so survival players can break flowers, torches and redstone.
pub fn block_boxes_for_raycast(
    world: &dyn BlockAccess,
    pos: BlockPos,
    state: BlockState,
    out: &mut Vec<Aabb>,
) {
    let id = state.id();
    if id == BLOCK_AIR || is_liquid(state) {
        return;
    }
    if is_plain_full_cube(state) {
        out.push(unit(pos));
        return;
    }
    if uses_custom_shape(state) {
        let before = out.len();
        block_collision_boxes(world, pos, state, out);
        if out.len() != before {
            return;
        }
    }
    // Non-collidable decoration: torches, flowers, crops, buttons, signs, rails.
    match id {
        50 | 75 | 76 => push(out, pos, 0.375, 0.0, 0.375, 0.625, 0.625, 0.625),
        140 => push(out, pos, 0.3125, 0.0, 0.3125, 0.6875, 0.375, 0.6875),
        37 | 38 | 31 | 32 | 175 | 6 | 39 | 40 | 59 | 141 | 142 | 115 => {
            push(out, pos, 0.2, 0.0, 0.2, 0.8, 0.8, 0.8)
        }
        _ => {
            if state.def().map(|d| d.solid).unwrap_or(false) {
                out.push(unit(pos));
            } else if !state.is_air() {
                // Rails, buttons, pressure plates, repeaters, comparators, signs.
                push(out, pos, 0.0, 0.0, 0.0, 1.0, 0.25, 1.0);
            }
        }
    }
}

/// Vanilla `AxisAlignedBB.calculateX/Y/ZOffset`.
fn box_axis_offset(block: Aabb, entity: Aabb, offset: f64, axis: usize) -> Option<f64> {
    let overlaps = match axis {
        0 => {
            entity.max.y > block.min.y
                && entity.min.y < block.max.y
                && entity.max.z > block.min.z
                && entity.min.z < block.max.z
        }
        1 => {
            entity.max.x > block.min.x
                && entity.min.x < block.max.x
                && entity.max.z > block.min.z
                && entity.min.z < block.max.z
        }
        _ => {
            entity.max.x > block.min.x
                && entity.min.x < block.max.x
                && entity.max.y > block.min.y
                && entity.min.y < block.max.y
        }
    };
    if !overlaps {
        return None;
    }
    let (bmin, bmax, emin, emax) = match axis {
        0 => (block.min.x, block.max.x, entity.min.x, entity.max.x),
        1 => (block.min.y, block.max.y, entity.min.y, entity.max.y),
        _ => (block.min.z, block.max.z, entity.min.z, entity.max.z),
    };
    if offset > 0.0 && emax <= bmin {
        let d = bmin - emax;
        if d < offset {
            return Some(d);
        }
    } else if offset < 0.0 && emin >= bmax {
        let d = bmax - emin;
        if d > offset {
            return Some(d);
        }
    }
    None
}

fn face_for_axis(axis: usize, delta: f64) -> Direction {
    match axis {
        0 => {
            if delta > 0.0 {
                Direction::West
            } else {
                Direction::East
            }
        }
        1 => {
            if delta > 0.0 {
                Direction::Down
            } else {
                Direction::Up
            }
        }
        _ => {
            if delta > 0.0 {
                Direction::North
            } else {
                Direction::South
            }
        }
    }
}

/// Clip one axis against plain full cubes and a list of extra boxes.
pub(crate) fn clip_with_colliders(
    world: &dyn BlockAccess,
    colliders: &[Aabb],
    bbox: Aabb,
    delta: f64,
    axis: usize,
) -> (f64, Option<Direction>) {
    if delta == 0.0 {
        return (0.0, None);
    }
    let filter = FullCubeFilter { world };
    let (mut allowed, mut hit) = clip_axis(&filter, bbox, delta, axis);
    for &block in colliders {
        if let Some(d) = box_axis_offset(block, bbox, allowed, axis) {
            allowed = d;
            hit = Some(face_for_axis(axis, delta));
        }
    }
    (allowed, hit)
}

/// Collect partial-block collision boxes and external boxes near a move.
pub(crate) fn collect_move_colliders(
    world: &dyn BlockAccess,
    extra: &[Aabb],
    start: Aabb,
    dx: f64,
    dy: f64,
    dz: f64,
    step_height: f64,
) -> Vec<Aabb> {
    let moved = start.offset(DVec3::new(dx, dy, dz));
    let stepped = start.offset(DVec3::new(dx, step_height, dz));
    let region = union_boxes(start, union_boxes(moved, stepped)).grow(0.05, 0.05, 0.05);

    let mut out = Vec::new();
    for &b in extra {
        if b.intersects(region) {
            out.push(b);
        }
    }
    for_each_block_in(region, |pos| {
        let state = world.block_state(pos);
        if state.is_air() || is_plain_full_cube(state) {
            return;
        }
        let before = out.len();
        block_collision_boxes(world, pos, state, &mut out);
        // Drop boxes that cannot touch any part of this sweep.
        if out.len() > before {
            let mut write = before;
            for read in before..out.len() {
                let b = out[read];
                if b.intersects(region) {
                    out[write] = b;
                    write += 1;
                }
            }
            out.truncate(write);
        }
    });
    out
}

fn union_boxes(a: Aabb, b: Aabb) -> Aabb {
    Aabb::new(a.min.min(b.min), a.max.max(b.max))
}

/// Visit each block position whose unit cell can intersect `region`.
pub(crate) fn for_each_block_in(region: Aabb, mut f: impl FnMut(BlockPos)) {
    let min_x = region.min.x.floor() as i32;
    let max_x = (region.max.x - 1.0e-9).floor() as i32;
    let min_y = region.min.y.floor() as i32;
    let max_y = (region.max.y - 1.0e-9).floor() as i32;
    let min_z = region.min.z.floor() as i32;
    let max_z = (region.max.z - 1.0e-9).floor() as i32;
    for y in min_y..=max_y {
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                f(BlockPos::new(x, y, z));
            }
        }
    }
}

/// True if `bbox` intersects any collidable block or extra box.
pub fn collides_world(world: &dyn BlockAccess, extra: &[Aabb], bbox: Aabb) -> bool {
    for &b in extra {
        if b.intersects(bbox) {
            return true;
        }
    }
    let mut hit = false;
    let mut boxes = Vec::new();
    for_each_block_in(bbox, |pos| {
        if hit {
            return;
        }
        let state = world.block_state(pos);
        if state.is_air() {
            return;
        }
        if is_plain_full_cube(state) {
            if unit(pos).intersects(bbox) {
                hit = true;
            }
            return;
        }
        boxes.clear();
        block_collision_boxes(world, pos, state, &mut boxes);
        if boxes.iter().any(|b| b.intersects(bbox)) {
            hit = true;
        }
    });
    hit
}

/// True if any water or lava volume overlaps `bbox`.
pub fn any_liquid_in_aabb(world: &dyn BlockAccess, bbox: Aabb) -> bool {
    let mut found = false;
    for_each_block_in(bbox, |pos| {
        if found {
            return;
        }
        let state = world.block_state(pos);
        if !is_liquid(state) {
            return;
        }
        let height = liquid_surface_height(state.meta());
        let liquid = shape(pos, 0.0, 0.0, 0.0, 1.0, height, 1.0);
        if liquid.intersects(bbox) {
            found = true;
        }
    });
    found
}

/// Vanilla `Entity.isOffsetPositionInLiquid` check (despite the name, it
/// returns true when the offset box has neither collision nor liquid).
pub(crate) fn is_offset_position_in_liquid(
    world: &dyn BlockAccess,
    extra: &[Aabb],
    bbox: Aabb,
) -> bool {
    !collides_world(world, extra, bbox) && !any_liquid_in_aabb(world, bbox)
}

/// Handle water movement check from `Entity.handleWaterMovement`.
pub fn handle_water_movement(world: &dyn BlockAccess, bbox: Aabb) -> bool {
    let probe = bbox.expand(0.0, -0.4, 0.0).grow(-0.001, -0.001, -0.001);
    let mut found = false;
    for_each_block_in(probe, |pos| {
        if found {
            return;
        }
        let state = world.block_state(pos);
        if !is_water(state) {
            return;
        }
        let surface = liquid_surface_height(state.meta());
        let cell = shape(pos, 0.0, 0.0, 0.0, 1.0, surface, 1.0);
        if cell.intersects(probe) {
            found = true;
        }
    });
    found
}

/// Vanilla `Entity.isInLava`: box expanded (-0.1, -0.4, -0.1) contains lava.
pub fn is_in_lava(world: &dyn BlockAccess, bbox: Aabb) -> bool {
    let probe = bbox.expand(
        -0.10000000149011612,
        -0.4000000059604645,
        -0.10000000149011612,
    );
    let mut found = false;
    for_each_block_in(probe, |pos| {
        if found {
            return;
        }
        let state = world.block_state(pos);
        if is_lava(state) && unit(pos).intersects(probe) {
            found = true;
        }
    });
    found
}

/// True when the block at the entity's feet is a ladder or vine.
pub fn is_on_ladder(world: &dyn BlockAccess, bbox: Aabb) -> bool {
    // Vanilla uses posX/posZ, which is the centre of the feet box.
    let centre = bbox.center();
    let feet = BlockPos::new(
        centre.x.floor() as i32,
        bbox.min.y.floor() as i32,
        centre.z.floor() as i32,
    );
    matches!(world.block_state(feet).id(), BLOCK_LADDER | BLOCK_VINE)
}
