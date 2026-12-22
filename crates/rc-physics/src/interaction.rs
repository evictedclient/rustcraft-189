//! Reach, block breaking and placement rules.

use crate::collision::{block_boxes_for_raycast, block_collision_boxes};
use crate::constants::*;
use crate::raycast::BlockRayHit;
use glam::DVec3;
use rc_core::aabb::Aabb;
use rc_core::{BlockAccess, BlockPos, BlockState, GameMode};

/// Block interaction reach in blocks. Creative and spectator use 5.0; survival
/// and adventure use 4.5.
pub fn block_reach(game_mode: GameMode) -> f64 {
    match game_mode {
        GameMode::Creative | GameMode::Spectator => CREATIVE_BLOCK_REACH,
        GameMode::Survival | GameMode::Adventure => SURVIVAL_BLOCK_REACH,
    }
}

/// Entity attack reach in blocks (vanilla 1.8.9 uses 3.0).
pub fn attack_reach(_game_mode: GameMode) -> f64 {
    ENTITY_ATTACK_REACH
}

/// Parameters for `get_block_destroy_progress`, mirroring the inputs used by
/// `EntityPlayer.getToolDigEfficiency` and `Block.getPlayerRelativeBlockHardness`.
#[derive(Clone, Copy, Debug)]
pub struct DigParams {
    /// Raw tool harvest speed against this block (`ItemStack.getStrVsBlock`).
    /// Hand is `1.0`; a diamond pickaxe against stone is `8.0`.
    pub tool_speed: f32,
    /// True when the held tool is the correct harvest tool (e.g. pickaxe on
    /// stone). Controls the divisor: 30 when true, 100 when false.
    pub can_harvest: bool,
    /// Efficiency enchantment level. Adds `level^2 + 1` only when tool speed > 1.
    pub efficiency: u8,
    /// Haste amplifier (0 = Haste I). `None` when not active.
    pub haste_amplifier: Option<u8>,
    /// Mining Fatigue amplifier (0 = Mining Fatigue I). `None` when not active.
    pub fatigue_amplifier: Option<u8>,
    /// Aqua Affinity enchantment negates the underwater penalty.
    pub aqua_affinity: bool,
    /// True when the player stands on solid ground (airborne divides speed by 5).
    pub on_ground: bool,
    /// True when the player's head is in water (divides speed by 5 without Aqua Affinity).
    pub submerged: bool,
}

impl Default for DigParams {
    fn default() -> Self {
        Self {
            tool_speed: 1.0,
            can_harvest: true,
            efficiency: 0,
            haste_amplifier: None,
            fatigue_amplifier: None,
            aqua_affinity: false,
            on_ground: true,
            submerged: false,
        }
    }
}

/// 1.8.9 `EntityPlayer.getToolDigEfficiency`.
pub fn tool_dig_efficiency(p: &DigParams) -> f32 {
    let mut f = p.tool_speed;
    if f > 1.0 && p.efficiency > 0 {
        let e = p.efficiency as f32;
        f += e * e + 1.0;
    }
    if let Some(amp) = p.haste_amplifier {
        f *= 1.0 + (amp as f32 + 1.0) * 0.2;
    }
    if let Some(amp) = p.fatigue_amplifier {
        let factor = match amp {
            0 => 0.3,
            1 => 0.09,
            2 => 0.0027,
            _ => 0.00081,
        };
        f *= factor;
    }
    if p.submerged && !p.aqua_affinity {
        f /= 5.0;
    }
    if !p.on_ground {
        f /= 5.0;
    }
    f
}

/// Fraction of the block broken per tick (0.0..=1.0), matching
/// `Block.getPlayerRelativeBlockHardness`.
///
/// Returns 0.0 for unbreakable blocks (negative hardness, e.g. bedrock and
/// barriers). Accumulate this value each tick; the block breaks when the sum
/// reaches 1.0 (the client/server adds 0.5 ticks of progress on the first hit).
pub fn get_block_destroy_progress(state: BlockState, params: &DigParams) -> f32 {
    let Some(def) = state.def() else {
        return 0.0;
    };
    let hardness = def.hardness;
    if hardness < 0.0 {
        return 0.0;
    }
    if hardness == 0.0 {
        // Zero-hardness blocks (flowers, torches, redstone) break instantly.
        return 1.0;
    }
    let speed = tool_dig_efficiency(params);
    let divisor = if params.can_harvest { 30.0 } else { 100.0 };
    speed / hardness / divisor
}

/// Ticks required to break a block from zero progress, or `None` if unbreakable.
pub fn block_break_ticks(state: BlockState, params: &DigParams) -> Option<u32> {
    let def = state.def()?;
    if def.hardness < 0.0 {
        return None;
    }
    if def.hardness == 0.0 {
        return Some(1);
    }
    let progress = get_block_destroy_progress(state, params);
    if progress <= 0.0 {
        return None;
    }
    Some((1.0 / progress).ceil() as u32)
}

/// Vanilla survival block breaking time in seconds for the given parameters.
pub fn block_break_seconds(state: BlockState, params: &DigParams) -> Option<f32> {
    block_break_ticks(state, params).map(|t| t as f32 / TPS as f32)
}

/// True if a placed block at `pos` would intersect `player_bbox` using the
/// block's actual collision shape. Non-collidable blocks (torches, flowers)
/// return false.
pub fn player_intersects_block(
    world: &dyn BlockAccess,
    pos: BlockPos,
    placed: BlockState,
    player_bbox: Aabb,
) -> bool {
    let mut boxes = Vec::new();
    block_collision_boxes(world, pos, placed, &mut boxes);
    if boxes.is_empty() {
        block_boxes_for_raycast(world, pos, placed, &mut boxes);
    }
    boxes.iter().any(|b| b.intersects(player_bbox))
}

/// Check whether `placed` may be put at `pos` without trapping the player or
/// an entity in `extra_occupants`.
///
/// The current block must be air or replaceable (water, lava, tall grass,
/// flowers, snow, ... per `BlockDef::is_replaceable`). The placed block's
/// collision shape may not intersect the player or any extra occupant box.
pub fn can_place_at(
    world: &dyn BlockAccess,
    pos: BlockPos,
    placed: BlockState,
    player_bbox: Aabb,
    extra_occupants: &[Aabb],
) -> bool {
    if placed.is_air() || !(0..256).contains(&pos.y) {
        return false;
    }
    let current = world.block_state(pos);
    if !current.is_air() {
        let replaceable = current.def().map(|d| d.is_replaceable()).unwrap_or(false);
        if !replaceable {
            return false;
        }
    }

    let mut boxes = Vec::new();
    block_collision_boxes(world, pos, placed, &mut boxes);
    if boxes.is_empty() {
        block_boxes_for_raycast(world, pos, placed, &mut boxes);
    }
    if boxes.iter().any(|b| b.intersects(player_bbox)) {
        return false;
    }
    for &occupant in extra_occupants {
        if boxes.iter().any(|b| b.intersects(occupant)) {
            return false;
        }
    }
    true
}

/// Compute the block position affected by using an item on a block hit.
/// Liquids and replaceable blocks are replaced in place; otherwise the
/// neighbour on the hit face is used. Returns `None` when out of build height.
pub fn placement_position(
    world: &dyn BlockAccess,
    hit: &BlockRayHit,
    held: BlockState,
) -> Option<BlockPos> {
    let hit_replaceable = world
        .block_state(hit.pos)
        .def()
        .map(|d| d.is_replaceable())
        .unwrap_or(false);
    let target = if hit_replaceable
        || (held.def().map(|d| d.is_liquid()).unwrap_or(false) && hit.state.is_air())
    {
        hit.pos
    } else {
        hit.pos.relative(hit.face)
    };
    if (0..256).contains(&target.y) {
        Some(target)
    } else {
        None
    }
}

/// Closest distance from a point to an AABB.
pub fn distance_to_aabb(point: DVec3, aabb: Aabb) -> f64 {
    let clamped = point.clamp(aabb.min, aabb.max);
    point.distance(clamped)
}

/// True when `point` is within entity attack reach of any point on the target.
pub fn within_attack_reach(point: DVec3, target: Aabb) -> bool {
    distance_to_aabb(point, target) <= ENTITY_ATTACK_REACH
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::block_registry;

    #[test]
    fn bare_hand_stone_break_time_matches_vanilla() {
        let stone = BlockState::new(block_registry().id_of("stone").unwrap(), 0);
        let params = DigParams {
            tool_speed: 1.0,
            can_harvest: false,
            ..DigParams::default()
        };
        let ticks = block_break_ticks(stone, &params).unwrap();
        assert_eq!(ticks, 150, "stone by hand is 7.5 seconds = 150 ticks");
    }

    #[test]
    fn diamond_pick_stone_break_time_matches_vanilla() {
        let stone = BlockState::new(block_registry().id_of("stone").unwrap(), 0);
        let params = DigParams {
            tool_speed: 8.0,
            can_harvest: true,
            ..DigParams::default()
        };
        let ticks = block_break_ticks(stone, &params).unwrap();
        assert_eq!(ticks, 6, "1.5 * 30 / 8 = 5.625 ticks, ceiled to 6");
        assert!((get_block_destroy_progress(stone, &params) - 8.0 / 1.5 / 30.0).abs() < 1e-6);
    }

    #[test]
    fn dirt_by_hand_breaks_in_fifteen_ticks() {
        let dirt = BlockState::new(block_registry().id_of("dirt").unwrap(), 0);
        let params = DigParams {
            tool_speed: 1.0,
            can_harvest: true,
            ..DigParams::default()
        };
        assert_eq!(block_break_ticks(dirt, &params), Some(15));
    }

    #[test]
    fn unbreakable_blocks_never_break() {
        let bedrock = BlockState::new(block_registry().id_of("bedrock").unwrap(), 0);
        let params = DigParams {
            tool_speed: 100.0,
            ..DigParams::default()
        };
        assert_eq!(get_block_destroy_progress(bedrock, &params), 0.0);
        assert_eq!(block_break_ticks(bedrock, &params), None);
    }

    #[test]
    fn haste_fatigue_water_and_air_penalties_apply() {
        let stone = BlockState::new(1, 0);
        let base = DigParams {
            tool_speed: 8.0,
            can_harvest: true,
            ..DigParams::default()
        };
        let p0 = get_block_destroy_progress(stone, &base);
        let mut haste = base;
        haste.haste_amplifier = Some(1); // Haste II: * 1.4
        assert!((get_block_destroy_progress(stone, &haste) - p0 * 1.4).abs() < 1e-6);

        let mut fatigue = base;
        fatigue.fatigue_amplifier = Some(1); // Mining Fatigue II: * 0.09
        assert!((get_block_destroy_progress(stone, &fatigue) - p0 * 0.09).abs() < 1e-6);

        let mut wet = base;
        wet.submerged = true;
        assert!((get_block_destroy_progress(stone, &wet) - p0 / 5.0).abs() < 1e-6);
        wet.aqua_affinity = true;
        assert!((get_block_destroy_progress(stone, &wet) - p0).abs() < 1e-6);

        let mut air = base;
        air.on_ground = false;
        assert!((get_block_destroy_progress(stone, &air) - p0 / 5.0).abs() < 1e-6);
    }
}
