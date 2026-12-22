//! Minecraft Java Edition 1.8.9 movement, collision, ray tracing and combat
//! physics.
//!
//! The crate is pure simulation code: it takes a `rc_core::BlockAccess` and
//! never touches the network, renderer or filesystem. `PlayerState` plus
//! `tick_player` reproduce the vanilla 20 TPS player movement order, including
//! its float/double precision mix, sprint rules, step-up, sneaking edge
//! protection, fluids, ladders, cobwebs, slime bounce, flying and fall damage.

pub mod collision;
pub mod constants;
pub mod interaction;
pub mod knockback;
pub mod player;
pub mod raycast;

pub use collision::{
    any_liquid_in_aabb, block_boxes_for_raycast, block_collision_boxes, block_slipperiness,
    collides_world, handle_water_movement, is_in_lava, is_liquid, is_on_ladder, is_plain_full_cube,
    is_water, liquid_height_percent, liquid_surface_height, uses_custom_shape,
};
pub use constants::*;
pub use interaction::{
    attack_reach, block_break_seconds, block_break_ticks, block_reach, can_place_at,
    distance_to_aabb, get_block_destroy_progress, placement_position, player_intersects_block,
    tool_dig_efficiency, within_attack_reach, DigParams,
};
pub use knockback::{
    apply_attack_knockback, apply_knockback, entity_push_vector, push_entity_pair, Knockback,
    KnockbackTarget,
};
pub use player::{
    ai_move_speed, move_flying, step_motion, tick_player, tick_player_with_colliders, MoveEvent,
    MoveInput, MoveOutcome, PhysicsProfile, PlayerState, TickResult,
};
pub use raycast::{
    ray_intersect_aabb, raycast_blocks, raycast_entities, raycast_entity_from_player,
    raycast_from_player, AabbRayHit, BlockRayHit, EntityRayHit,
};

/// True when the player is in a spectator-like state.
pub fn is_spectator_state(state: &PlayerState) -> bool {
    state.no_clip
}

/// Applies a teleport to a player state.
pub fn teleport_player(state: &mut PlayerState, position: glam::DVec3, yaw: f32, pitch: f32) {
    state.teleport(position, yaw, pitch);
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::DVec3;
    use rc_core::{BlockAccess, BlockPos, BlockState};

    struct Flat {
        ground: i32,
    }
    impl BlockAccess for Flat {
        fn block_state(&self, pos: BlockPos) -> BlockState {
            if pos.y <= self.ground {
                BlockState::new(1, 0) // stone
            } else {
                BlockState::AIR
            }
        }
    }

    #[test]
    fn player_reaches_vanilla_walk_speed() {
        let world = Flat { ground: 63 };
        let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
        let idle = MoveInput::default();
        let input = MoveInput {
            forward: 1.0,
            ..MoveInput::default()
        };
        // Settle on the ground first (first tick applies gravity, second lands).
        tick_player(&world, &mut p, &idle);
        tick_player(&world, &mut p, &idle);
        assert!(p.on_ground);
        // Run long enough to reach steady state.
        for _ in 0..80 {
            tick_player(&world, &mut p, &input);
        }
        let start = p.position;
        for _ in 0..100 {
            tick_player(&world, &mut p, &input);
        }
        let speed = (p.position.z - start.z) / 100.0 * 20.0;
        assert!((speed - 4.317).abs() < 0.02, "walk speed = {speed}");
    }

    #[test]
    fn player_reaches_vanilla_sprint_speed() {
        let world = Flat { ground: 63 };
        let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
        let idle = MoveInput::default();
        let sprint = MoveInput {
            forward: 1.0,
            sprint: true,
            ..MoveInput::default()
        };
        tick_player(&world, &mut p, &idle);
        tick_player(&world, &mut p, &idle);
        for _ in 0..80 {
            tick_player(&world, &mut p, &sprint);
        }
        assert!(p.sprinting);
        let start = p.position;
        for _ in 0..100 {
            tick_player(&world, &mut p, &sprint);
        }
        let speed = (p.position.z - start.z) / 100.0 * 20.0;
        assert!((speed - 5.612).abs() < 0.02, "sprint speed = {speed}");
    }

    #[test]
    fn player_reaches_vanilla_sneak_speed() {
        let world = Flat { ground: 63 };
        let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
        let idle = MoveInput::default();
        let sneak = MoveInput {
            forward: 1.0,
            sneak: true,
            ..MoveInput::default()
        };
        tick_player(&world, &mut p, &idle);
        tick_player(&world, &mut p, &idle);
        for _ in 0..80 {
            tick_player(&world, &mut p, &sneak);
        }
        let start = p.position;
        for _ in 0..100 {
            tick_player(&world, &mut p, &sneak);
        }
        let speed = (p.position.z - start.z) / 100.0 * 20.0;
        assert!((speed - 1.295).abs() < 0.01, "sneak speed = {speed}");
    }
}
