//! Behavioural tests for rc-physics against Minecraft Java Edition 1.8.9 rules.
//!
//! Expected numbers come from the vanilla formulas (for example walk speed
//! `0.1 * 0.98 / (1 - 0.6 * 0.91) * 20 = 4.317` blocks/s and the jump height
//! `1.252203` blocks computed with `v = (v - 0.08) * 0.98`) and from the
//! decompiled server's `Entity.moveEntity`, `EntityLivingBase.travel`,
//! `EntityLivingBase.jump`, `EntityLivingBase.fall` and `BlockSlime`.

use glam::DVec3;
use rc_core::aabb::Aabb;
use rc_core::{BlockAccess, BlockPos, BlockState, Direction, GameMode};
use rc_physics::*;
use std::collections::HashMap;

const AIR: BlockState = BlockState::AIR;
const STONE: BlockState = BlockState::new(1, 0);
const SLAB_BOTTOM: BlockState = BlockState::new(44, 0);
const SLAB_TOP: BlockState = BlockState::new(44, 8);
const WATER: BlockState = BlockState::new(9, 0);
const LADDER_WEST: BlockState = BlockState::new(65, 4);
const WEB: BlockState = BlockState::new(30, 0);
const SLIME: BlockState = BlockState::new(165, 0);
const FENCE: BlockState = BlockState::new(85, 0);
const TALLGRASS: BlockState = BlockState::new(31, 0);
const TORCH: BlockState = BlockState::new(50, 0);
const CARPET: BlockState = BlockState::new(171, 0);

/// Small deterministic world: flat stone below an optional height plus sparse
/// overrides (air overrides carve holes in the ground).
struct TestWorld {
    ground: Option<i32>,
    overrides: HashMap<(i32, i32, i32), BlockState>,
}

impl TestWorld {
    fn empty() -> Self {
        Self {
            ground: None,
            overrides: HashMap::new(),
        }
    }

    fn flat(ground_y: i32) -> Self {
        Self {
            ground: Some(ground_y),
            overrides: HashMap::new(),
        }
    }

    fn set(&mut self, x: i32, y: i32, z: i32, state: BlockState) {
        self.overrides.insert((x, y, z), state);
    }

    #[allow(clippy::too_many_arguments)]
    fn fill(&mut self, x0: i32, x1: i32, y0: i32, y1: i32, z0: i32, z1: i32, state: BlockState) {
        for x in x0..=x1 {
            for y in y0..=y1 {
                for z in z0..=z1 {
                    self.set(x, y, z, state);
                }
            }
        }
    }
}

impl BlockAccess for TestWorld {
    fn block_state(&self, pos: BlockPos) -> BlockState {
        if let Some(state) = self.overrides.get(&(pos.x, pos.y, pos.z)) {
            return *state;
        }
        match self.ground {
            Some(g) if pos.y <= g => STONE,
            _ => AIR,
        }
    }
}

fn settle(world: &TestWorld, p: &mut PlayerState) {
    let idle = MoveInput::default();
    for _ in 0..3 {
        tick_player(world, p, &idle);
    }
    assert!(p.on_ground, "player should be grounded after settling");
}

fn forward_input() -> MoveInput {
    MoveInput {
        forward: 1.0,
        ..MoveInput::default()
    }
}

// ---------------------------------------------------------------------------
// Gravity, drag and jumping
// ---------------------------------------------------------------------------

#[test]
fn gravity_and_drag_match_vanilla_per_tick() {
    let world = TestWorld::empty();
    let mut p = PlayerState::new(DVec3::new(0.5, 100.0, 0.5), 0.0, 0.0);
    let idle = MoveInput::default();

    // First tick: gravity is applied after movement, so the player does not
    // move yet. v = (0 - 0.08) * 0.98 = -0.0784.
    let v1 = -GRAVITY * VERTICAL_DRAG;
    let r1 = tick_player(&world, &mut p, &idle);
    assert_eq!(p.position, DVec3::new(0.5, 100.0, 0.5));
    assert!((p.motion.y - v1).abs() < 1e-12, "motion.y = {}", p.motion.y);
    assert!(!r1.on_ground);

    // Second tick: the stored velocity moves the player, then gravity again:
    // v = (v1 - gravity) * drag.
    tick_player(&world, &mut p, &idle);
    assert!((p.position.y - (100.0 + v1)).abs() < 1e-12);
    let v2 = (v1 - GRAVITY) * VERTICAL_DRAG;
    assert!((p.motion.y - v2).abs() < 1e-12, "motion.y = {}", p.motion.y);
    assert!((p.fall_distance as f64 + v1).abs() < 1e-6);
    assert!(!p.on_ground);
}

#[test]
fn free_fall_approaches_terminal_velocity() {
    let world = TestWorld::empty();
    let mut p = PlayerState::new(DVec3::new(0.5, 250.0, 0.5), 0.0, 0.0);
    for _ in 0..800 {
        tick_player(&world, &mut p, &MoveInput::default());
        // The world stops vertical movement outside 0..256, so wrap the
        // falling player back near the top without touching its velocity.
        if p.position.y < 30.0 {
            p.position.y = 250.0;
            p.prev_position.y = 250.0;
            p.fall_distance = 0.0;
        }
    }
    // v_next = (v - gravity) * drag has the fixed point
    // -gravity * drag / (1 - drag) = -3.9200038 blocks/tick.
    let terminal = -GRAVITY * VERTICAL_DRAG / (1.0 - VERTICAL_DRAG);
    assert!((terminal + 3.92).abs() < 1e-5);
    assert!(
        (p.motion.y - terminal).abs() < 1e-4,
        "terminal velocity = {}",
        p.motion.y
    );
}

#[test]
fn jump_velocity_and_height_match_vanilla() {
    let world = TestWorld::flat(63);
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    settle(&world, &mut p);

    let jump = MoveInput {
        jump: true,
        ..MoveInput::default()
    };
    let r = tick_player(&world, &mut p, &jump);
    assert!(r.jumped);
    assert_eq!(p.jump_ticks, JUMP_COOLDOWN_TICKS);
    // The jump tick moves 0.42 blocks and ends with v = (0.42 - 0.08) * 0.98.
    assert!((p.position.y - 64.42).abs() < 1e-9, "y = {}", p.position.y);
    let expected_v = (JUMP_VELOCITY - GRAVITY) * VERTICAL_DRAG;
    assert!(
        (p.motion.y - expected_v).abs() < 1e-9,
        "motion.y = {}",
        p.motion.y
    );
    assert!(r.events.iter().any(|e| matches!(e, MoveEvent::Jump)));

    let idle = MoveInput::default();
    let mut peak = p.position.y;
    let mut landing_tick = None;
    for i in 0..30 {
        let r = tick_player(&world, &mut p, &idle);
        peak = peak.max(p.position.y);
        if r.landed {
            landing_tick = Some(i + 2);
            break;
        }
    }
    let height = peak - 64.0;
    assert!((height - 1.2522).abs() < 0.01, "jump height = {height}");
    // 1.8.9: jump tick + 11 air ticks, landing on the 12th tick.
    assert_eq!(landing_tick, Some(12));
    assert!(p.on_ground);
    assert_eq!(p.position.y, 64.0);
    // A normal jump never deals fall damage.
    assert_eq!(p.last_fall_damage, 0.0);
}

#[test]
fn holding_jump_bhops_only_when_grounded_and_release_clears_cooldown() {
    let world = TestWorld::flat(63);
    let jump = MoveInput {
        jump: true,
        ..MoveInput::default()
    };

    // Release after one tick resets the cooldown immediately.
    let mut q = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    settle(&world, &mut q);
    let r = tick_player(&world, &mut q, &jump);
    assert!(r.jumped);
    assert_eq!(q.jump_ticks, JUMP_COOLDOWN_TICKS);
    tick_player(&world, &mut q, &MoveInput::default());
    assert_eq!(q.jump_ticks, 0);

    // Holding jump re-jumps only after landing (never in mid-air).
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    settle(&world, &mut p);
    let mut jumps = 0;
    for _ in 0..40 {
        let grounded_before = p.on_ground;
        let r = tick_player(&world, &mut p, &jump);
        if r.jumped {
            assert!(grounded_before, "jumped while airborne");
            jumps += 1;
        }
        assert!(p.position.y >= 64.0);
    }
    assert!((2..=4).contains(&jumps), "jumps in 40 ticks = {jumps}");
}

#[test]
fn jump_boost_adds_velocity_and_reduces_fall_damage() {
    let world = TestWorld::flat(63);
    let jump = MoveInput {
        jump: true,
        ..MoveInput::default()
    };

    // Jump Boost II adds 2 * 0.1 to the 0.42 jump velocity.
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    settle(&world, &mut p);
    p.jump_boost = 2;
    let r = tick_player(&world, &mut p, &jump);
    assert!(r.jumped);
    assert!((p.position.y - 64.62).abs() < 1e-9, "y = {}", p.position.y);
    // v = (0.62 - 0.08) * drag.
    let expected_v = (0.62 - GRAVITY) * VERTICAL_DRAG;
    assert!(
        (p.motion.y - expected_v).abs() < 1e-9,
        "motion.y = {}",
        p.motion.y
    );

    // Drop from y = 68.5 onto y = 64.0: falling ticks accumulate 4.0633 blocks.
    let mut no_boost = PlayerState::new(DVec3::new(0.5, 68.5, 0.5), 0.0, 0.0);
    let mut boosted = no_boost.clone();
    boosted.jump_boost = 1;
    let mut very_boosted = no_boost.clone();
    very_boosted.jump_boost = 4;

    let damage_of = |p: &mut PlayerState| -> f32 {
        for _ in 0..40 {
            let r = tick_player(&world, p, &MoveInput::default());
            if r.landed {
                return r.fall_damage;
            }
        }
        panic!("player never landed");
    };
    assert_eq!(damage_of(&mut no_boost), 2.0);
    // ceil(4.0633 - 3.0 - 1.0) = ceil(0.0633) = 1.
    assert_eq!(damage_of(&mut boosted), 1.0);
    assert_eq!(damage_of(&mut very_boosted), 0.0);
}

// ---------------------------------------------------------------------------
// Sprinting and speed modifiers
// ---------------------------------------------------------------------------

#[test]
fn sprint_key_starts_sprint_and_jump_adds_forward_boost() {
    let world = TestWorld::flat(63);
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    settle(&world, &mut p);

    let sprint_forward = MoveInput {
        forward: 1.0,
        sprint: true,
        ..MoveInput::default()
    };
    tick_player(&world, &mut p, &sprint_forward);
    assert!(
        p.sprinting,
        "holding sprint + forward should start sprinting"
    );

    // Reset motion to isolate the jump tick.
    p.motion = DVec3::ZERO;
    let sprint_jump = MoveInput {
        jump: true,
        ..sprint_forward
    };
    let r = tick_player(&world, &mut p, &sprint_jump);
    assert!(r.jumped && r.sprint_jumped);
    assert!(r.events.iter().any(|e| matches!(e, MoveEvent::SprintJump)));
    // yaw 0 faces +Z: vanilla adds 0.2 along the facing on a sprint jump.
    // Without the boost, motion.z after friction would be about 0.054.
    assert!(p.motion.z > 0.14, "sprint jump motion.z = {}", p.motion.z);
    // Vertical velocity is the same as a normal jump: (0.42 - 0.08) * drag.
    let expected_v = (JUMP_VELOCITY - GRAVITY) * VERTICAL_DRAG;
    assert!(
        (p.motion.y - expected_v).abs() < 1e-9,
        "motion.y = {}",
        p.motion.y
    );
    assert!(p.position.y > 64.4);
}

#[test]
fn sprint_stops_without_forward_input_and_on_wall_collision() {
    let world = TestWorld::flat(63);
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    settle(&world, &mut p);

    let sprint_forward = MoveInput {
        forward: 1.0,
        sprint: true,
        ..MoveInput::default()
    };
    for _ in 0..10 {
        tick_player(&world, &mut p, &sprint_forward);
    }
    assert!(p.sprinting);
    // Releasing forward cancels sprinting even while the sprint key is held.
    tick_player(&world, &mut p, &MoveInput::default());
    assert!(!p.sprinting);
    assert_eq!(p.sprint_toggle_timer, 0);

    // Walk into a wall at x = 1: the sprint must stop at the collision.
    let mut walled = TestWorld::flat(63);
    walled.set(1, 64, 0, STONE);
    let mut q = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), -90.0, 0.0); // faces +X
    settle(&walled, &mut q);
    for _ in 0..40 {
        tick_player(&walled, &mut q, &sprint_forward);
    }
    assert!(q.collided_horizontally);
    assert!(!q.sprinting, "hitting a wall must stop sprinting");
    assert!((q.position.x - 0.7).abs() < 1e-9, "x = {}", q.position.x);
    assert_eq!(q.position.y, 64.0);
}

#[test]
fn double_tap_forward_starts_sprint_after_timer() {
    let world = TestWorld::flat(63);
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    settle(&world, &mut p);
    let forward = forward_input();
    // First press: starts the 7-tick double-tap window.
    tick_player(&world, &mut p, &forward);
    assert!(p.sprint_toggle_timer > 0);
    assert!(!p.sprinting);
    // Release and press again inside the window: sprint starts.
    tick_player(&world, &mut p, &MoveInput::default());
    tick_player(&world, &mut p, &forward);
    assert!(p.sprinting);
}

#[test]
fn speed_multiplier_and_profile_scale_walk_speed() {
    let world = TestWorld::flat(63);
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    settle(&world, &mut p);
    let profile = PhysicsProfile {
        speed_multiplier: 1.2,
        ..PhysicsProfile::default()
    };
    p.apply_profile(&profile);
    assert_eq!(p.profile(), profile);
    assert!((ai_move_speed(&p) as f64 - 0.1 * 1.2).abs() < 1e-6);

    let forward = forward_input();
    for _ in 0..80 {
        tick_player(&world, &mut p, &forward);
    }
    let start = p.position;
    for _ in 0..100 {
        tick_player(&world, &mut p, &forward);
    }
    let speed = (p.position.z - start.z) / 100.0 * 20.0;
    // Walk speed is 4.317 m/s; a 1.2x multiplier gives 5.180 m/s.
    assert!((speed - 4.317 * 1.2).abs() < 0.03, "speed = {speed}");
}

// ---------------------------------------------------------------------------
// Sneaking
// ---------------------------------------------------------------------------

/// Flat platform with its top at y = 64 for x <= 0 and a deep drop for x >= 1.
fn ledge_world() -> TestWorld {
    let mut world = TestWorld::flat(63);
    world.fill(1, 12, 0, 63, -12, 12, AIR);
    world
}

#[test]
fn sneaking_stops_at_ledge_without_falling() {
    let world = ledge_world();
    let sneak = MoveInput {
        forward: 1.0,
        sneak: true,
        ..MoveInput::default()
    };
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), -90.0, 0.0); // faces +X
    settle(&world, &mut p);
    for _ in 0..100 {
        tick_player(&world, &mut p, &sneak);
    }
    assert!(p.sneaking);
    // The sneaking player hangs at the edge but never steps past it.
    assert!(
        p.position.x > 1.0,
        "should reach the edge, x = {}",
        p.position.x
    );
    assert!(
        p.position.x <= 1.3 + 1e-6,
        "stepped past the edge, x = {}",
        p.position.x
    );
    assert!(
        p.position.y > 63.99,
        "sneaking player fell, y = {}",
        p.position.y
    );
    assert!(p.on_ground);
    // Sneaking eye height is 1.62 - 0.08 = 1.54.
    assert!((p.eye_height_current() - 1.54).abs() < 1e-9);
    assert!((p.eye_position().y - 65.54).abs() < 1e-9);

    // Without sneaking the same input walks off the platform.
    let mut walker = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), -90.0, 0.0);
    settle(&world, &mut walker);
    let walk = forward_input();
    for _ in 0..100 {
        tick_player(&world, &mut walker, &walk);
    }
    assert!(
        walker.position.y < 50.0,
        "walker should fall, y = {}",
        walker.position.y
    );
}

#[test]
fn sneaking_edge_protection_needs_ground_and_is_only_for_players() {
    // A non-player entity (is_player = false) gets no edge protection.
    let world = ledge_world();
    let sneak = MoveInput {
        forward: 1.0,
        sneak: true,
        ..MoveInput::default()
    };
    let mut mob = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), -90.0, 0.0);
    mob.is_player = false;
    settle(&world, &mut mob);
    for _ in 0..100 {
        tick_player(&world, &mut mob, &sneak);
    }
    assert!(
        mob.position.y < 50.0,
        "non-player should walk off, y = {}",
        mob.position.y
    );
}

// ---------------------------------------------------------------------------
// Ladders
// ---------------------------------------------------------------------------

/// Flat ground plus a ladder column at (0, 64..=90, 0) with its box on the
/// +X side of the cell (meta 4, west facing).
fn ladder_world() -> TestWorld {
    let mut world = TestWorld::flat(63);
    for y in 64..=90 {
        world.set(0, y, 0, LADDER_WEST);
    }
    world
}

#[test]
fn ladder_clamps_descent_and_allows_climbing() {
    let world = ladder_world();

    // Falling on a ladder is capped at 0.15 blocks/tick.
    let mut faller = PlayerState::new(DVec3::new(0.5, 78.0, 0.5), 0.0, 0.0);
    for _ in 0..10 {
        tick_player(&world, &mut faller, &MoveInput::default());
    }
    let start = faller.position.y;
    for _ in 0..10 {
        tick_player(&world, &mut faller, &MoveInput::default());
    }
    let rate = (faller.position.y - start) / 10.0;
    assert!((rate + 0.15).abs() < 1e-6, "ladder descent rate = {rate}");
    assert!(faller.is_on_ladder(&world));
    assert!(!faller.on_ground);

    // Holding forward into the ladder climbs it.
    let climb = MoveInput {
        forward: 1.0,
        ..MoveInput::default()
    };
    let mut climber = PlayerState::new(DVec3::new(0.5, 66.0, 0.5), -90.0, 0.0); // faces +X
    for _ in 0..40 {
        tick_player(&world, &mut climber, &climb);
    }
    assert!(
        climber.position.y > 68.5,
        "climber y = {}",
        climber.position.y
    );
    assert!(climber.collided_horizontally);
    assert!(climber.motion.x.abs() <= LADDER_MAX_HORIZONTAL + 1e-9);
    assert!(climber.is_on_ladder(&world));
}

#[test]
fn sneaking_on_ladder_holds_position() {
    let world = ladder_world();
    let mut p = PlayerState::new(DVec3::new(0.5, 76.0, 0.5), 0.0, 0.0);
    let sneak = MoveInput {
        sneak: true,
        ..MoveInput::default()
    };
    for _ in 0..10 {
        tick_player(&world, &mut p, &sneak);
    }
    assert_eq!(p.position.y, 76.0, "sneaking on a ladder must hold still");
    assert!(p.sneaking);
    assert!(!p.on_ground);
    assert!(p.is_on_ladder(&world));
}

// ---------------------------------------------------------------------------
// Water
// ---------------------------------------------------------------------------

/// Ground at y = 49 with a deep water column from y = 50 to y = 90.
fn pool_world() -> TestWorld {
    let mut world = TestWorld::flat(49);
    world.fill(-1, 1, 50, 90, -1, 1, WATER);
    world
}

#[test]
fn water_sink_and_swim_rates_match_vanilla() {
    let world = pool_world();
    let idle = MoveInput::default();

    // Sinking: v_next = 0.8 * v - 0.02 has the fixed point -0.1 blocks/tick.
    let mut sinker = PlayerState::new(DVec3::new(0.5, 80.0, 0.5), 0.0, 0.0);
    for _ in 0..100 {
        tick_player(&world, &mut sinker, &idle);
    }
    assert!(sinker.in_water);
    assert!(
        (sinker.motion.y + 0.1).abs() < 1e-6,
        "sink velocity = {}",
        sinker.motion.y
    );
    let start = sinker.position.y;
    for _ in 0..20 {
        tick_player(&world, &mut sinker, &idle);
    }
    let rate = (sinker.position.y - start) / 20.0;
    assert!((rate + 0.1).abs() < 1e-6, "sink rate = {rate}");

    // Holding jump adds 0.04 before movement; the move speed settles at 0.1
    // blocks/tick upward and the stored velocity at 0.06.
    let mut swimmer = PlayerState::new(DVec3::new(0.5, 55.0, 0.5), 0.0, 0.0);
    let jump = MoveInput {
        jump: true,
        ..MoveInput::default()
    };
    for _ in 0..100 {
        tick_player(&world, &mut swimmer, &jump);
    }
    assert!(swimmer.in_water);
    assert!(
        (swimmer.motion.y - 0.06).abs() < 1e-6,
        "swim velocity = {}",
        swimmer.motion.y
    );
    let start = swimmer.position.y;
    for _ in 0..20 {
        tick_player(&world, &mut swimmer, &jump);
    }
    let rate = (swimmer.position.y - start) / 20.0;
    assert!((rate - 0.1).abs() < 1e-6, "swim rate = {rate}");
    assert!(!swimmer.on_ground);
}

#[test]
fn dry_land_is_not_water_and_entering_water_emits_events() {
    let mut world = TestWorld::flat(63);
    world.fill(-1, 1, 64, 66, -1, 1, WATER);
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 2.5), 0.0, 0.0);
    settle(&world, &mut p);
    assert!(!p.in_water);
    assert!(!any_liquid_in_aabb(&world, p.bbox()));
    assert!((liquid_surface_height(0) - 8.0 / 9.0).abs() < 1e-12);
    assert!((liquid_surface_height(8) - 8.0 / 9.0).abs() < 1e-12);

    // Walking into the water pool switches the water flag and emits EnterWater.
    let input = MoveInput {
        forward: 1.0,
        ..MoveInput::default()
    };
    let mut entered = false;
    let mut q = PlayerState::new(DVec3::new(0.5, 64.0, 2.5), 180.0, 0.0); // faces -Z
    settle(&world, &mut q);
    for _ in 0..40 {
        let r = tick_player(&world, &mut q, &input);
        if r.events.iter().any(|e| matches!(e, MoveEvent::EnterWater)) {
            entered = true;
            break;
        }
    }
    assert!(entered, "walking into water should emit EnterWater");
    assert!(q.in_water);
}

#[test]
fn falling_into_water_resets_fall_distance() {
    let mut world = TestWorld::flat(59); // ground top at y = 60
    world.fill(-1, 1, 60, 63, -1, 1, WATER);
    let mut p = PlayerState::new(DVec3::new(0.5, 68.0, 0.5), 0.0, 0.0);
    let mut damage = 0.0_f32;
    let mut landed = false;
    for _ in 0..200 {
        let r = tick_player(&world, &mut p, &MoveInput::default());
        damage = damage.max(r.fall_damage);
        if r.landed {
            landed = true;
        }
    }
    assert!(p.on_ground);
    assert!((p.position.y - 60.0).abs() < 1e-9, "y = {}", p.position.y);
    assert_eq!(damage, 0.0, "water must remove fall damage");
    assert_eq!(p.last_fall_damage, 0.0);
    assert_eq!(p.last_fall_distance, 0.0);
    assert!(
        !landed,
        "falling into water should not report a dry landing"
    );
}

// ---------------------------------------------------------------------------
// Fall damage, slime and cobwebs
// ---------------------------------------------------------------------------

#[test]
fn fall_damage_matches_vanilla_formula() {
    let world = TestWorld::flat(63);
    // Short fall from y = 65: vanilla measures 0.768 blocks, no damage.
    let mut short = PlayerState::new(DVec3::new(0.5, 65.0, 0.5), 0.0, 0.0);
    let mut short_damage: f32 = 0.0;
    for _ in 0..30 {
        let r = tick_player(&world, &mut short, &MoveInput::default());
        short_damage = short_damage.max(r.fall_damage);
    }
    assert!(short.on_ground);
    assert!((short.last_fall_distance - 0.7685).abs() < 0.01);
    assert_eq!(short_damage, 0.0);

    // Fall from y = 68.5: vanilla accumulates 4.0633 blocks before landing,
    // ceil(4.0633 - 3.0) = 2 damage.
    let mut p = PlayerState::new(DVec3::new(0.5, 68.5, 0.5), 0.0, 0.0);
    let mut landing = None;
    for i in 0..40 {
        let r = tick_player(&world, &mut p, &MoveInput::default());
        if r.landed {
            landing = Some((i + 1, r.fall_distance, r.fall_damage, r.clone()));
            break;
        }
    }
    let (tick, distance, damage, r) = landing.expect("player should land");
    assert_eq!(tick, 12);
    assert!(
        (distance - 4.0633).abs() < 0.01,
        "fall distance = {distance}"
    );
    assert_eq!(damage, 2.0);
    assert_eq!(p.last_fall_distance, distance);
    assert_eq!(p.last_fall_damage, 2.0);
    assert!(r.events.iter().any(|e| matches!(e, MoveEvent::Land { .. })));
    assert!(p.on_ground);
    assert_eq!(p.position.y, 64.0);
}

#[test]
fn slime_block_bounces_without_damage_unless_sneaking() {
    let mut world = TestWorld::flat(63);
    world.set(0, 63, 0, SLIME);

    // Normal landing: bounce with no damage.
    let mut p = PlayerState::new(DVec3::new(0.5, 68.5, 0.5), 0.0, 0.0);
    let mut bounced = false;
    for _ in 0..30 {
        let r = tick_player(&world, &mut p, &MoveInput::default());
        if r.landed {
            assert_eq!(r.fall_damage, 0.0, "slime removes fall damage");
            assert!(p.motion.y > 0.5, "bounce velocity = {}", p.motion.y);
            bounced = true;
            break;
        }
    }
    assert!(bounced, "player should bounce on a slime block");
    assert_eq!(p.last_fall_damage, 0.0);

    // Sneaking on slime: no bounce and normal fall damage.
    let sneak = MoveInput {
        sneak: true,
        ..MoveInput::default()
    };
    let mut q = PlayerState::new(DVec3::new(0.5, 68.5, 0.5), 0.0, 0.0);
    let mut landed = false;
    for _ in 0..30 {
        let r = tick_player(&world, &mut q, &sneak);
        if r.landed {
            assert_eq!(r.fall_damage, 2.0);
            assert!(q.motion.y <= 0.0, "no bounce while sneaking");
            landed = true;
            break;
        }
    }
    assert!(landed);
    assert!(q.on_ground);
}

#[test]
fn cobweb_scales_movement_and_stops_motion() {
    let clean = TestWorld::flat(63);
    let mut webbed = TestWorld::flat(63);
    webbed.set(0, 64, 0, WEB);
    let forward = forward_input();

    let mut normal = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), -90.0, 0.0);
    settle(&clean, &mut normal);
    let mut stuck = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), -90.0, 0.0);
    settle(&webbed, &mut stuck);
    assert!(stuck.in_web, "standing in a cobweb sets the web flag");

    for _ in 0..6 {
        tick_player(&clean, &mut normal, &forward);
        tick_player(&webbed, &mut stuck, &forward);
    }
    let normal_dx = normal.position.x - 0.5;
    let web_dx = stuck.position.x - 0.5;
    assert!(web_dx > 0.0, "web movement should still be possible");
    assert!(
        web_dx < normal_dx * 0.5,
        "cobweb should slow movement: web = {web_dx}, normal = {normal_dx}"
    );
    assert!(stuck.in_web);
}

// ---------------------------------------------------------------------------
// Block collision
// ---------------------------------------------------------------------------

#[test]
fn partial_block_collision_shapes_match_vanilla() {
    let mut world = TestWorld::empty();
    let pos = BlockPos::new(0, 64, 0);
    let mut boxes = Vec::new();

    block_collision_boxes(&world, pos, STONE, &mut boxes);
    assert_eq!(boxes, vec![Aabb::unit_block(0, 64, 0)]);

    boxes.clear();
    block_collision_boxes(&world, pos, SLAB_BOTTOM, &mut boxes);
    assert_eq!(
        boxes,
        vec![Aabb::new(
            DVec3::new(0.0, 64.0, 0.0),
            DVec3::new(1.0, 64.5, 1.0)
        )]
    );

    boxes.clear();
    block_collision_boxes(&world, pos, SLAB_TOP, &mut boxes);
    assert_eq!(
        boxes,
        vec![Aabb::new(
            DVec3::new(0.0, 64.5, 0.0),
            DVec3::new(1.0, 65.0, 1.0)
        )]
    );

    // A lone fence is a 0.25-wide post 1.5 blocks tall.
    boxes.clear();
    block_collision_boxes(&world, pos, FENCE, &mut boxes);
    assert_eq!(
        boxes,
        vec![Aabb::new(
            DVec3::new(0.375, 64.0, 0.375),
            DVec3::new(0.625, 65.5, 0.625)
        )]
    );

    // Solid neighbours on +X and +Z add two arms.
    world.set(1, 64, 0, STONE);
    world.set(0, 64, 1, STONE);
    boxes.clear();
    block_collision_boxes(&world, pos, FENCE, &mut boxes);
    assert_eq!(boxes.len(), 3);
    assert!(boxes
        .iter()
        .any(|b| (b.min.x - 0.5).abs() < 1e-12 && (b.max.x - 1.0).abs() < 1e-12));
    assert!(boxes
        .iter()
        .any(|b| (b.min.z - 0.5).abs() < 1e-12 && (b.max.z - 1.0).abs() < 1e-12));

    boxes.clear();
    block_collision_boxes(&world, pos, CARPET, &mut boxes);
    assert_eq!(
        boxes,
        vec![Aabb::new(
            DVec3::new(0.0, 64.0, 0.0),
            DVec3::new(1.0, 64.0625, 1.0)
        )]
    );

    // Fence gates: closed has a thin 1.5-high box, open has none.
    boxes.clear();
    block_collision_boxes(&world, pos, BlockState::new(107, 0), &mut boxes);
    assert_eq!(
        boxes,
        vec![Aabb::new(
            DVec3::new(0.0, 64.0, 0.375),
            DVec3::new(1.0, 65.5, 0.625)
        )]
    );
    boxes.clear();
    block_collision_boxes(&world, pos, BlockState::new(107, 4), &mut boxes);
    assert!(boxes.is_empty());

    // A ladder box sits on the side named by its metadata (meta 4 = west).
    boxes.clear();
    block_collision_boxes(&world, pos, LADDER_WEST, &mut boxes);
    assert_eq!(
        boxes,
        vec![Aabb::new(
            DVec3::new(0.875, 64.0, 0.0),
            DVec3::new(1.0, 65.0, 1.0)
        )]
    );

    // Air, cobwebs and torches have no collision shape.
    for state in [AIR, WEB, TORCH] {
        boxes.clear();
        block_collision_boxes(&world, pos, state, &mut boxes);
        assert!(boxes.is_empty(), "{state:?} should have no collision box");
    }
}

#[test]
fn wall_blocks_movement_and_full_blocks_are_not_stepped() {
    let mut world = TestWorld::flat(63);
    world.set(1, 64, 0, STONE);
    world.set(1, 65, 0, STONE);
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), -90.0, 0.0); // faces +X
    settle(&world, &mut p);
    let forward = forward_input();
    for _ in 0..40 {
        let r = tick_player(&world, &mut p, &forward);
        // Never tunnel through the wall.
        assert!(p.position.x <= 0.7 + 1e-9);
        assert!(p.position.y <= 64.0 + 1e-9);
        let _ = r;
    }
    assert!((p.position.x - 0.7).abs() < 1e-9, "x = {}", p.position.x);
    assert_eq!(p.position.y, 64.0);
    assert!(p.collided_horizontally);
    assert_eq!(p.motion.x, 0.0);
    assert!(!p.collided_vertically || p.on_ground);
}

#[test]
fn slab_step_up_moves_onto_half_block_and_back_down() {
    let mut world = TestWorld::flat(63);
    world.set(1, 64, 0, SLAB_BOTTOM);
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), -90.0, 0.0); // faces +X
    settle(&world, &mut p);
    let forward = forward_input();
    let mut max_y = p.position.y;
    let mut stood_on_slab = false;
    for _ in 0..60 {
        tick_player(&world, &mut p, &forward);
        max_y = max_y.max(p.position.y);
        if p.on_ground && (p.position.y - 64.5).abs() < 1e-6 {
            stood_on_slab = true;
        }
    }
    assert!(stood_on_slab, "player should step onto the 0.5-high slab");
    assert!((max_y - 64.5).abs() < 1e-6, "max y = {max_y}");
    assert!(p.position.x > 2.0, "x = {}", p.position.x);
    assert!((p.position.y - 64.0).abs() < 1e-9, "y = {}", p.position.y);
    assert!(p.on_ground);
}

#[test]
fn ceiling_stops_jump_and_reports_hit_ceiling() {
    let mut world = TestWorld::flat(63);
    world.set(0, 66, 0, STONE); // underside at y = 66; player head starts at 65.8
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    settle(&world, &mut p);
    let jump = MoveInput {
        jump: true,
        ..MoveInput::default()
    };
    let r = tick_player(&world, &mut p, &jump);
    assert!(r.jumped);
    assert!(r.events.iter().any(|e| matches!(e, MoveEvent::HitCeiling)));
    assert!(p.collided_vertically);
    assert!(!p.on_ground, "moving up into a ceiling is not ground");
    // Head stops exactly under the ceiling: 66.0 - 1.8 = 64.2 feet height.
    assert!((p.position.y - 64.2).abs() < 1e-9, "y = {}", p.position.y);
    assert!(p.bbox().max.y <= 66.0 + 1e-9);
    // Upward motion is cancelled and gravity applies on the same tick.
    let expected_v = -GRAVITY * VERTICAL_DRAG;
    assert!(
        (p.motion.y - expected_v).abs() < 1e-9,
        "motion.y = {}",
        p.motion.y
    );

    for _ in 0..10 {
        tick_player(&world, &mut p, &MoveInput::default());
    }
    assert!(p.on_ground);
    assert_eq!(p.position.y, 64.0);
}

#[test]
fn collides_world_handles_partial_shapes_and_extra_boxes() {
    let mut world = TestWorld::empty();
    world.set(0, 64, 0, SLAB_BOTTOM);
    let inside_lower = Aabb::from_entity(DVec3::new(0.5, 64.2, 0.5), 0.6, 0.3);
    assert!(collides_world(&world, &[], inside_lower));
    let above = Aabb::from_entity(DVec3::new(0.5, 64.5, 0.5), 0.6, 0.3);
    assert!(!collides_world(&world, &[], above));
    let blocker = Aabb::new(DVec3::new(0.0, 0.0, 0.0), DVec3::new(0.2, 0.2, 0.2));
    assert!(collides_world(&world, &[blocker], blocker));
    assert!(!collides_world(&world, &[blocker], above));
}

// ---------------------------------------------------------------------------
// Ray tracing
// ---------------------------------------------------------------------------

#[test]
fn block_raycast_hits_full_and_partial_blocks() {
    let mut world = TestWorld::empty();
    world.set(2, 64, 0, STONE);
    let hit = raycast_blocks(&world, DVec3::new(0.5, 64.5, 0.5), DVec3::X, 10.0, false).unwrap();
    assert_eq!(hit.pos, BlockPos::new(2, 64, 0));
    assert_eq!(hit.state, STONE);
    assert_eq!(hit.face, Direction::West);
    assert!((hit.distance - 1.5).abs() < 1e-12);
    assert!((hit.point - DVec3::new(2.0, 64.5, 0.5)).length() < 1e-12);
    assert!(!hit.inside);

    // A bottom slab only fills the lower half of its cell.
    let mut world = TestWorld::empty();
    world.set(2, 64, 0, SLAB_BOTTOM);
    let hit = raycast_blocks(&world, DVec3::new(0.5, 64.25, 0.5), DVec3::X, 10.0, false).unwrap();
    assert_eq!(hit.pos, BlockPos::new(2, 64, 0));
    assert_eq!(hit.face, Direction::West);
    assert!((hit.point.x - 2.0).abs() < 1e-12);
    assert!(
        raycast_blocks(&world, DVec3::new(0.5, 64.75, 0.5), DVec3::X, 10.0, false).is_none(),
        "ray above the slab should pass over it"
    );
    // Looking down onto the slab hits its top face at y = 64.5.
    let hit = raycast_blocks(
        &world,
        DVec3::new(2.5, 66.0, 0.5),
        DVec3::new(0.0, -1.0, 0.0),
        10.0,
        false,
    )
    .unwrap();
    assert_eq!(hit.pos, BlockPos::new(2, 64, 0));
    assert_eq!(hit.face, Direction::Up);
    assert!((hit.point.y - 64.5).abs() < 1e-12);
    assert!((hit.distance - 1.5).abs() < 1e-12);

    // A ray starting inside a block reports distance zero.
    let inside =
        raycast_blocks(&world, DVec3::new(2.5, 64.25, 0.5), DVec3::X, 10.0, false).unwrap();
    assert!(inside.inside);
    assert_eq!(inside.distance, 0.0);
    assert_eq!(inside.pos, BlockPos::new(2, 64, 0));

    // Respect the maximum distance.
    assert!(raycast_blocks(&world, DVec3::new(0.5, 64.25, 0.5), DVec3::X, 1.0, false).is_none());
}

#[test]
fn block_raycast_skips_liquids_unless_requested() {
    let mut world = TestWorld::empty();
    world.set(2, 64, 0, WATER);
    let origin = DVec3::new(0.5, 64.5, 0.5);
    assert!(raycast_blocks(&world, origin, DVec3::X, 10.0, false).is_none());
    let hit = raycast_blocks(&world, origin, DVec3::X, 10.0, true).unwrap();
    assert_eq!(hit.pos, BlockPos::new(2, 64, 0));
    assert_eq!(hit.face, Direction::West);
    assert!((hit.distance - 1.5).abs() < 1e-12);
}

#[test]
fn block_raycast_targets_decorations() {
    // Torches use a small selection box (0.375..0.625 in each axis).
    let mut world = TestWorld::empty();
    world.set(2, 64, 0, TORCH);
    let hit = raycast_blocks(&world, DVec3::new(0.5, 64.5, 0.5), DVec3::X, 10.0, false).unwrap();
    assert_eq!(hit.pos, BlockPos::new(2, 64, 0));
    assert_eq!(hit.face, Direction::West);
    assert!((hit.distance - 1.875).abs() < 1e-12);

    // A flower can be targeted even though it has no collision box.
    let mut world = TestWorld::empty();
    world.set(2, 64, 0, BlockState::new(37, 0)); // yellow flower
    let hit = raycast_blocks(&world, DVec3::new(0.5, 64.4, 0.5), DVec3::X, 10.0, false).unwrap();
    assert_eq!(hit.pos, BlockPos::new(2, 64, 0));
    assert_eq!(hit.face, Direction::West);

    // Empty world rays miss.
    assert!(raycast_blocks(
        &TestWorld::empty(),
        DVec3::new(0.5, 64.5, 0.5),
        DVec3::X,
        10.0,
        false
    )
    .is_none());
    // Zero-length and negative reach rays miss.
    let world = TestWorld::empty();
    assert!(raycast_blocks(&world, DVec3::ZERO, DVec3::ZERO, 10.0, false).is_none());
    assert!(raycast_blocks(&world, DVec3::ZERO, DVec3::X, -1.0, false).is_none());
}

#[test]
fn player_raycast_reach_is_mode_dependent() {
    let mut world = TestWorld::empty();
    world.set(0, 65, 5, STONE); // 4.5 blocks in front of the eye
    let mut p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0); // yaw 0 faces +Z
    assert!(raycast_from_player(&world, &p, GameMode::Survival, false).is_some());
    assert!(raycast_from_player(&world, &p, GameMode::Adventure, false).is_some());
    assert!(raycast_from_player(&world, &p, GameMode::Creative, false).is_some());

    p.position.z = 0.4; // now 4.6 blocks away
    assert!(raycast_from_player(&world, &p, GameMode::Survival, false).is_none());
    assert!(raycast_from_player(&world, &p, GameMode::Adventure, false).is_none());
    let hit = raycast_from_player(&world, &p, GameMode::Creative, false).unwrap();
    assert_eq!(hit.pos, BlockPos::new(0, 65, 5));

    assert_eq!(block_reach(GameMode::Survival), 4.5);
    assert_eq!(block_reach(GameMode::Adventure), 4.5);
    assert_eq!(block_reach(GameMode::Creative), 5.0);
    assert_eq!(block_reach(GameMode::Spectator), 5.0);
    assert_eq!(attack_reach(GameMode::Survival), 3.0);
    assert_eq!(attack_reach(GameMode::Creative), 3.0);
}

// ---------------------------------------------------------------------------
// Interaction rules
// ---------------------------------------------------------------------------

#[test]
fn placement_rules_and_block_intersection() {
    let mut world = TestWorld::flat(63);
    let player_box = Aabb::from_entity(DVec3::new(0.5, 64.0, 0.5), 0.6, 1.8);

    // Cannot place a solid block inside the player.
    assert!(!can_place_at(
        &world,
        BlockPos::new(0, 64, 0),
        STONE,
        player_box,
        &[]
    ));
    // Free spot next to the player.
    assert!(can_place_at(
        &world,
        BlockPos::new(2, 64, 0),
        STONE,
        player_box,
        &[]
    ));
    // Existing solid blocks cannot be replaced.
    assert!(!can_place_at(
        &world,
        BlockPos::new(0, 63, 0),
        STONE,
        player_box,
        &[]
    ));
    // Tall grass and water are replaceable.
    world.set(2, 64, 0, TALLGRASS);
    assert!(can_place_at(
        &world,
        BlockPos::new(2, 64, 0),
        STONE,
        player_box,
        &[]
    ));
    world.set(2, 64, 0, WATER);
    assert!(can_place_at(
        &world,
        BlockPos::new(2, 64, 0),
        STONE,
        player_box,
        &[]
    ));
    // The player box itself still blocks the target when it overlaps.
    let mut world = TestWorld::flat(63);
    world.set(2, 64, 0, TALLGRASS);
    assert!(can_place_at(
        &world,
        BlockPos::new(2, 64, 0),
        STONE,
        player_box,
        &[]
    ));
    // Out of build height or air target.
    assert!(!can_place_at(
        &world,
        BlockPos::new(2, 256, 0),
        STONE,
        player_box,
        &[]
    ));
    assert!(!can_place_at(
        &world,
        BlockPos::new(2, 64, 0),
        AIR,
        player_box,
        &[]
    ));
    // Another entity occupying the cell blocks placement.
    let occupant = Aabb::from_entity(DVec3::new(2.5, 64.0, 0.5), 0.6, 1.8);
    assert!(!can_place_at(
        &world,
        BlockPos::new(2, 64, 0),
        STONE,
        player_box,
        &[occupant]
    ));

    // Thin shapes: a bottom slab intersects the player's feet, a top slab
    // only reaches the lower part of a raised box.
    assert!(player_intersects_block(
        &world,
        BlockPos::new(0, 64, 0),
        SLAB_BOTTOM,
        player_box
    ));
    let raised = Aabb::from_entity(DVec3::new(0.5, 64.5, 0.5), 0.6, 1.8);
    assert!(!player_intersects_block(
        &world,
        BlockPos::new(0, 64, 0),
        SLAB_BOTTOM,
        raised
    ));
    assert!(player_intersects_block(
        &world,
        BlockPos::new(0, 64, 0),
        SLAB_TOP,
        raised
    ));
}

#[test]
fn placement_position_uses_face_or_replaces_block() {
    let mut world = TestWorld::flat(63);
    let on_top = BlockRayHit {
        pos: BlockPos::new(1, 63, 0),
        state: STONE,
        point: DVec3::new(1.5, 64.0, 0.5),
        face: Direction::Up,
        distance: 3.0,
        inside: false,
    };
    assert_eq!(
        placement_position(&world, &on_top, STONE),
        Some(BlockPos::new(1, 64, 0))
    );

    world.set(2, 64, 0, STONE);
    let side = BlockRayHit {
        pos: BlockPos::new(2, 64, 0),
        state: STONE,
        point: DVec3::new(2.0, 64.5, 0.5),
        face: Direction::West,
        distance: 1.5,
        inside: false,
    };
    assert_eq!(
        placement_position(&world, &side, STONE),
        Some(BlockPos::new(1, 64, 0))
    );

    // Clicking tall grass replaces it in place.
    world.set(2, 64, 0, TALLGRASS);
    let grass = BlockRayHit {
        pos: BlockPos::new(2, 64, 0),
        state: TALLGRASS,
        point: DVec3::new(2.2, 64.4, 0.5),
        face: Direction::West,
        distance: 1.7,
        inside: false,
    };
    assert_eq!(
        placement_position(&world, &grass, STONE),
        Some(BlockPos::new(2, 64, 0))
    );

    // There is no block above y = 255.
    world.set(0, 255, 0, STONE);
    let top = BlockRayHit {
        pos: BlockPos::new(0, 255, 0),
        state: STONE,
        point: DVec3::new(0.5, 256.0, 0.5),
        face: Direction::Up,
        distance: 1.0,
        inside: false,
    };
    assert_eq!(placement_position(&world, &top, STONE), None);
}

#[test]
fn attack_reach_and_distance_to_aabb() {
    let target = Aabb::unit_block(0, 64, 0);
    let point = DVec3::new(0.5, 64.5, 3.5);
    assert!((distance_to_aabb(point, target) - 2.5).abs() < 1e-12);
    assert!(within_attack_reach(point, target));
    assert!(!within_attack_reach(DVec3::new(0.5, 64.5, 4.1), target));
    // A point inside the box is at distance zero.
    assert_eq!(distance_to_aabb(DVec3::new(0.5, 64.5, 0.5), target), 0.0);
    assert!(within_attack_reach(DVec3::new(0.5, 64.5, 0.5), target));

    // Entity raycast from the eye uses the 3.0-block attack reach.
    let p = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0); // eye z = 0.5
    let near = Aabb::from_entity(DVec3::new(0.5, 64.0, 3.0), 0.6, 1.8); // front at z = 2.7
    let hit = raycast_entity_from_player(&p, &[near], None).unwrap();
    assert!((hit.distance - 2.2).abs() < 1e-12);
    let far = Aabb::from_entity(DVec3::new(0.5, 64.0, 4.0), 0.6, 1.8); // front at z = 3.7
    assert!(raycast_entity_from_player(&p, &[far], None).is_none());
    assert!(raycast_entity_from_player(&p, &[far], Some(4.0)).is_some());
}

// ---------------------------------------------------------------------------
// Knockback helpers
// ---------------------------------------------------------------------------

#[test]
fn knockback_uses_attacker_facing_for_extra_push() {
    // Attacker faces +X (yaw -90) and stands west of the victim.
    let mut attacker = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), -90.0, 0.0);
    attacker.sprinting = true;
    let mut victim = PlayerState::new(DVec3::new(2.5, 64.0, 0.5), 0.0, 0.0);
    victim.motion = DVec3::new(0.0, -0.0784, 0.0);
    let base = apply_attack_knockback(&mut attacker, &mut victim, 0, 0.0);
    assert!(base);
    // Base push goes away from the attacker (+0.4 X); sprint adds +0.5 X.
    assert!(
        (victim.motion.x - 0.9).abs() < 1e-9,
        "victim x = {}",
        victim.motion.x
    );
    assert!(
        (victim.motion.y - 0.4608).abs() < 1e-9,
        "victim y = {}",
        victim.motion.y
    );
    assert!(!attacker.sprinting);
    assert!((attacker.motion.x).abs() < 1e-12);
}

#[test]
fn entity_push_scales_and_respects_collision_reduction() {
    // Distance 2 gets clamped to a unit direction, so the impulse stays 0.05.
    let mut a = DVec3::ZERO;
    let mut b = DVec3::ZERO;
    assert!(push_entity_pair(
        DVec3::ZERO,
        &mut a,
        DVec3::new(2.0, 0.0, 0.0),
        &mut b,
        0.0
    ));
    assert!((a.x + 0.05).abs() < 1e-9);
    assert!((b.x - 0.05).abs() < 1e-9);

    let mut a = DVec3::ZERO;
    let mut b = DVec3::ZERO;
    assert!(push_entity_pair(
        DVec3::ZERO,
        &mut a,
        DVec3::new(1.0, 0.0, 0.0),
        &mut b,
        0.5
    ));
    assert!((a.x + 0.025).abs() < 1e-9);
    assert!((b.x - 0.025).abs() < 1e-9);

    // Full collision reduction means no push at all.
    let mut a = DVec3::ZERO;
    let mut b = DVec3::ZERO;
    assert!(!push_entity_pair(
        DVec3::ZERO,
        &mut a,
        DVec3::new(1.0, 0.0, 0.0),
        &mut b,
        1.0
    ));
    assert_eq!(a, DVec3::ZERO);
    assert_eq!(b, DVec3::ZERO);
}
