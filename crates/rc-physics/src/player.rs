//! Player movement for Minecraft Java Edition 1.8.9.
//!
//! `tick_player` follows the vanilla 20 TPS order: water/lava probes, input and
//! sprint/fly state, motion threshold, jump, input smoothing, then
//! `moveEntityWithHeading` (friction, acceleration, collision, step-up,
//! landing, gravity and drag).

use crate::collision::{
    any_liquid_in_aabb, block_collision_boxes, block_slipperiness, clip_with_colliders,
    collect_move_colliders, collides_world, for_each_block_in, handle_water_movement, is_cobweb,
    is_in_lava, is_offset_position_in_liquid, is_on_ladder, is_plain_full_cube, is_slime_block,
    is_water, uses_custom_shape,
};
use crate::constants::*;
use glam::DVec3;
use rc_core::aabb::Aabb;
use rc_core::{BlockAccess, BlockPos, BlockState, Direction};

/// Raw player input for one tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveInput {
    /// Forward (+) / back (-). Keyboard values are `1.0` and `-1.0`.
    pub forward: f32,
    /// Left (+) / right (-), matching 1.8.9 `MovementInput.moveStrafe`.
    pub strafe: f32,
    pub jump: bool,
    pub sneak: bool,
    /// The sprint key (Control in vanilla). Holding forward plus this sprints.
    pub sprint: bool,
    /// True while using an item (eating, blocking, drawing a bow).
    pub using_item: bool,
}

impl MoveInput {
    /// Build input from digital keyboard keys. `left`/`right` are from the
    /// player's perspective, so `left` maps to positive strafe.
    pub fn keyboard(
        forward: bool,
        back: bool,
        left: bool,
        right: bool,
        jump: bool,
        sneak: bool,
        sprint: bool,
    ) -> Self {
        Self {
            forward: (forward as i32 - back as i32) as f32,
            strafe: (left as i32 - right as i32) as f32,
            jump,
            sneak,
            sprint,
            using_item: false,
        }
    }
}

/// Tunable movement modifiers, e.g. from status effects or equipment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhysicsProfile {
    /// Base movement speed attribute (vanilla default `0.1`).
    pub walking_speed: f64,
    /// Creative / spectator flying speed (vanilla default `0.05`).
    pub flying_speed: f64,
    /// Multiplicative modifier for walking speed (Speed/Slowness potions).
    pub speed_multiplier: f64,
    /// Jump Boost level (0 = none, 1 = Jump Boost I adds `0.1`).
    pub jump_boost: u8,
    /// Depth Strider level, clamped to 0..=3.
    pub depth_strider: u8,
    /// Knockback resistance attribute, 0.0..=1.0.
    pub knockback_resistance: f64,
    /// Step height (vanilla player default `0.6`).
    pub step_height: f64,
    pub can_sprint: bool,
}

impl Default for PhysicsProfile {
    fn default() -> Self {
        Self {
            walking_speed: PLAYER_WALK_SPEED,
            flying_speed: DEFAULT_FLY_SPEED,
            speed_multiplier: 1.0,
            jump_boost: 0,
            depth_strider: 0,
            knockback_resistance: 0.0,
            step_height: DEFAULT_STEP_HEIGHT,
            can_sprint: true,
        }
    }
}

/// Complete simulated state of one player.
#[derive(Clone, Debug)]
pub struct PlayerState {
    /// Feet centre in world coordinates.
    pub position: DVec3,
    pub prev_position: DVec3,
    /// Position before the current tick's `step_motion`; used for fall checks.
    pub last_y: f64,
    pub motion: DVec3,
    /// Degrees. 0 looks toward +Z (south), 90 toward -X (west).
    pub yaw: f32,
    /// Degrees. Positive looks down.
    pub pitch: f32,
    pub prev_yaw: f32,
    pub prev_pitch: f32,

    pub on_ground: bool,
    pub prev_on_ground: bool,
    pub collided_horizontally: bool,
    pub collided_vertically: bool,

    pub sprinting: bool,
    pub sneaking: bool,
    pub flying: bool,
    pub allow_flying: bool,
    /// Spectators move through blocks. Gravity still applies unless flying.
    pub no_clip: bool,

    pub in_water: bool,
    pub in_lava: bool,
    /// Set when the entity ends a tick inside a cobweb; consumed next move.
    pub in_web: bool,

    pub fall_distance: f32,
    pub last_fall_distance: f32,
    pub last_fall_damage: f32,

    pub width: f64,
    pub height: f64,
    /// Base eye height (before the sneaking offset).
    pub eye_height: f64,
    pub step_height: f64,

    /// Base walking speed attribute.
    pub walking_speed: f64,
    /// Creative / spectator flying speed.
    pub flying_speed: f64,
    /// Multiplicative modifier applied to walking speed.
    pub speed_multiplier: f64,
    /// Jump Boost level (each level adds `0.1` blocks/tick to jump velocity).
    pub jump_boost: u8,
    /// Depth Strider level, clamped to 0..=3.
    pub depth_strider: u8,
    /// Knockback resistance attribute, 0.0..=1.0.
    pub knockback_resistance: f64,
    /// False when food level is too low (<= 6) to start sprinting.
    pub can_sprint: bool,

    pub ticks_existed: u64,
    /// Vanilla jump cooldown. Prevents holding jump from bouncing instantly.
    pub jump_ticks: i32,
    /// Double-tap-W sprint timer.
    pub sprint_toggle_timer: i32,
    /// Double-tap-space flight toggle timer.
    pub fly_toggle_timer: i32,
    /// Raw forward input from the previous tick (for double-tap sprint).
    pub last_forward_raw: f32,
    /// Jump key state from the previous tick (for flight toggle edge).
    pub prev_jump_pressed: bool,
    /// True when the entity is a player (sneak edge protection, ladder sneak).
    pub is_player: bool,
}

impl PlayerState {
    /// New player standing at `position` (feet centre) with the given angles.
    pub fn new(position: DVec3, yaw: f32, pitch: f32) -> Self {
        Self {
            position,
            prev_position: position,
            last_y: position.y,
            motion: DVec3::ZERO,
            yaw,
            pitch,
            prev_yaw: yaw,
            prev_pitch: pitch,
            on_ground: false,
            prev_on_ground: false,
            collided_horizontally: false,
            collided_vertically: false,
            sprinting: false,
            sneaking: false,
            flying: false,
            allow_flying: false,
            no_clip: false,
            in_water: false,
            in_lava: false,
            in_web: false,
            fall_distance: 0.0,
            last_fall_distance: 0.0,
            last_fall_damage: 0.0,
            width: PLAYER_WIDTH,
            height: PLAYER_HEIGHT,
            eye_height: PLAYER_EYE_HEIGHT,
            step_height: DEFAULT_STEP_HEIGHT,
            walking_speed: PLAYER_WALK_SPEED,
            flying_speed: DEFAULT_FLY_SPEED,
            speed_multiplier: 1.0,
            jump_boost: 0,
            depth_strider: 0,
            knockback_resistance: 0.0,
            can_sprint: true,
            ticks_existed: 0,
            jump_ticks: 0,
            sprint_toggle_timer: 0,
            fly_toggle_timer: 0,
            last_forward_raw: 0.0,
            prev_jump_pressed: false,
            is_player: true,
        }
    }

    /// Apply profile modifiers to this state.
    pub fn apply_profile(&mut self, p: &PhysicsProfile) {
        self.walking_speed = p.walking_speed;
        self.flying_speed = p.flying_speed;
        self.speed_multiplier = p.speed_multiplier;
        self.jump_boost = p.jump_boost;
        self.depth_strider = p.depth_strider;
        self.knockback_resistance = p.knockback_resistance;
        self.step_height = p.step_height;
        self.can_sprint = p.can_sprint;
    }

    /// Current profile view of the movement modifiers.
    pub fn profile(&self) -> PhysicsProfile {
        PhysicsProfile {
            walking_speed: self.walking_speed,
            flying_speed: self.flying_speed,
            speed_multiplier: self.speed_multiplier,
            jump_boost: self.jump_boost,
            depth_strider: self.depth_strider,
            knockback_resistance: self.knockback_resistance,
            step_height: self.step_height,
            can_sprint: self.can_sprint,
        }
    }

    /// Axis-aligned collision box at the current feet position.
    #[inline]
    pub fn bbox(&self) -> Aabb {
        Aabb::from_entity(self.position, self.width, self.height)
    }

    /// Current eye height including the sneaking offset.
    #[inline]
    pub fn eye_height_current(&self) -> f64 {
        let mut h = self.eye_height;
        if self.sneaking {
            h -= SNEAK_EYE_OFFSET;
        }
        h
    }

    /// Eye position at the current tick.
    #[inline]
    pub fn eye_position(&self) -> DVec3 {
        DVec3::new(
            self.position.x,
            self.position.y + self.eye_height_current(),
            self.position.z,
        )
    }

    /// Interpolated eye position for rendering.
    pub fn eye_position_partial(&self, partial_ticks: f64) -> DVec3 {
        let t = partial_ticks.clamp(0.0, 1.0);
        let base = self.prev_position.lerp(self.position, t);
        DVec3::new(base.x, base.y + self.eye_height_current(), base.z)
    }

    /// Interpolated feet position for rendering.
    pub fn position_partial(&self, partial_ticks: f64) -> DVec3 {
        self.prev_position
            .lerp(self.position, partial_ticks.clamp(0.0, 1.0))
    }

    /// Unit look vector from yaw and pitch.
    pub fn look_vector(&self) -> DVec3 {
        let yaw = (self.yaw as f64).to_radians();
        let pitch = (self.pitch as f64).to_radians();
        DVec3::new(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        )
    }

    /// Teleport without interpolating the previous position.
    pub fn teleport(&mut self, position: DVec3, yaw: f32, pitch: f32) {
        self.position = position;
        self.prev_position = position;
        self.last_y = position.y;
        self.yaw = yaw;
        self.pitch = pitch;
        self.prev_yaw = yaw;
        self.prev_pitch = pitch;
        self.motion = DVec3::ZERO;
        self.fall_distance = 0.0;
        self.on_ground = false;
        self.collided_horizontally = false;
        self.collided_vertically = false;
    }

    /// Set motion directly and clear the on-ground flag if moving upward.
    pub fn set_motion(&mut self, motion: DVec3) {
        self.motion = motion;
    }

    /// Set sprint state. Also clears the sprint toggle timer.
    pub fn set_sprinting(&mut self, sprinting: bool) {
        self.sprinting = sprinting;
        if !sprinting {
            self.sprint_toggle_timer = 0;
        }
    }

    /// True when the feet block is a ladder or vine.
    pub fn is_on_ladder(&self, world: &dyn BlockAccess) -> bool {
        is_on_ladder(world, self.bbox())
    }
}

/// Events emitted by one physics tick.
#[derive(Clone, Debug, PartialEq)]
pub enum MoveEvent {
    Jump,
    SprintJump,
    Land {
        fall_distance: f32,
        fall_damage: f32,
    },
    HitWall(Direction),
    HitCeiling,
    EnterWater,
    LeaveWater,
}

/// Result of one `tick_player` call.
#[derive(Clone, Debug, Default)]
pub struct TickResult {
    /// Actual displacement moved this tick.
    pub moved: DVec3,
    pub jumped: bool,
    pub sprint_jumped: bool,
    pub landed: bool,
    pub fall_distance: f32,
    pub fall_damage: f32,
    pub collided_horizontally: bool,
    pub collided_vertically: bool,
    pub on_ground: bool,
    pub in_water: bool,
    pub in_lava: bool,
    pub block_under_feet: BlockState,
    pub events: Vec<MoveEvent>,
}

/// Result of the collision portion of a move.
#[derive(Clone, Copy, Debug, Default)]
pub struct MoveOutcome {
    /// Actual displacement.
    pub moved: DVec3,
    pub horizontal_collision: bool,
    pub vertical_collision: bool,
    pub on_ground: bool,
    pub landed: bool,
    pub fall_distance: f32,
    pub fall_damage: f32,
    pub hit_x: Option<Direction>,
    pub hit_y: Option<Direction>,
    pub hit_z: Option<Direction>,
}

/// Vanilla `Entity.moveFlying`: turn strafe/forward into acceleration using
/// single-precision math, then add it to double-precision motion.
pub fn move_flying(strafe: f32, forward: f32, friction: f32, yaw: f32, motion: &mut DVec3) {
    let mut f = strafe * strafe + forward * forward;
    if f >= 1.0e-4 {
        f = f.sqrt();
        if f < 1.0 {
            f = 1.0;
        }
        f = friction / f;
        let strafe = strafe * f;
        let forward = forward * f;
        let yaw_rad = yaw * (std::f32::consts::PI / 180.0);
        let sin = yaw_rad.sin();
        let cos = yaw_rad.cos();
        motion.x += (strafe * cos - forward * sin) as f64;
        motion.z += (forward * cos + strafe * sin) as f64;
    }
}

/// Vanilla `EntityLivingBase.jump`.
fn do_jump(state: &mut PlayerState) {
    state.motion.y = JUMP_VELOCITY + state.jump_boost as f64 * JUMP_BOOST_PER_LEVEL;
    if state.sprinting {
        let yaw_rad = state.yaw * (std::f32::consts::PI / 180.0);
        state.motion.x -= (yaw_rad.sin() * SPRINT_JUMP_BOOST) as f64;
        state.motion.z += (yaw_rad.cos() * SPRINT_JUMP_BOOST) as f64;
    }
}

/// One 0.05-block step of the vanilla sneaking edge loop.
#[inline]
fn shrink_sneak_delta(delta: &mut f64, step: f64) {
    if *delta < step && *delta >= -step {
        *delta = 0.0;
    } else if *delta > 0.0 {
        *delta -= step;
    } else {
        *delta += step;
    }
}

#[inline]
fn sprint_speed_factor(state: &PlayerState) -> f64 {
    if state.sprinting {
        SPRINT_MULTIPLIER
    } else {
        1.0
    }
}

/// Effective AI movement speed from the walking speed attribute and modifiers.
#[inline]
pub fn ai_move_speed(state: &PlayerState) -> f32 {
    (state.walking_speed * state.speed_multiplier * sprint_speed_factor(state)) as f32
}

/// `EntityPlayer.jumpMovementFactor` for the current state.
#[inline]
fn jump_movement_factor(state: &PlayerState) -> f32 {
    let mut f = SPEED_IN_AIR;
    if state.sprinting {
        f = (f as f64 + SPEED_IN_AIR as f64 * 0.3) as f32;
    }
    f
}

fn slipperiness_below(world: &dyn BlockAccess, bbox: Aabb) -> f32 {
    let centre = bbox.center();
    let pos = BlockPos::new(
        centre.x.floor() as i32,
        bbox.min.y.floor() as i32 - 1,
        centre.z.floor() as i32,
    );
    block_slipperiness(world.block_state(pos))
}

fn block_pos_under_feet(world: &dyn BlockAccess, bbox: Aabb) -> (BlockPos, BlockState) {
    let centre = bbox.center();
    let mut pos = BlockPos::new(
        centre.x.floor() as i32,
        (bbox.min.y - 0.2).floor() as i32,
        centre.z.floor() as i32,
    );
    let mut state = world.block_state(pos);
    if state.is_air() {
        let below = pos.down();
        let below_state = world.block_state(below);
        if matches!(below_state.id(), 85 | 113 | 107 | 139 | 183..=192) {
            pos = below;
            state = below_state;
        }
    }
    (pos, state)
}

/// Resolve a displacement against the world and update `state` position,
/// collision flags, on-ground flag and fall state.
///
/// This is the 1.8.9 `Entity.moveEntity` algorithm: cobweb scaling, sneaking
/// edge protection in 0.05-block steps, Y/X/Z clipping (plain cubes through
/// `rc_core::aabb::clip_axis`, partial shapes through extra boxes), the 0.6
/// step-up path, landing and fall distance.
pub fn step_motion(
    world: &dyn BlockAccess,
    state: &mut PlayerState,
    delta: DVec3,
    extra: &[Aabb],
) -> MoveOutcome {
    let mut x = delta.x;
    let mut y = delta.y;
    let mut z = delta.z;

    if state.no_clip {
        state.position += delta;
        state.collided_horizontally = false;
        state.collided_vertically = false;
        state.on_ground = false;
        state.in_web = bbox_has_cobweb(world, state.bbox());
        return MoveOutcome {
            moved: delta,
            ..MoveOutcome::default()
        };
    }

    if state.in_web {
        state.in_web = false;
        x *= WEB_MOTION_SCALE_XZ;
        y *= WEB_MOTION_SCALE_Y;
        z *= WEB_MOTION_SCALE_XZ;
        state.motion = DVec3::ZERO;
    }

    // `d3`, `d4`, `d5` are the pre-collision deltas used for collision flags.
    let mut d3 = x;
    let d4 = y;
    let mut d5 = z;

    let start_bbox = state.bbox();
    let start_pos = state.position;

    if state.on_ground && state.sneaking && state.is_player {
        let step = SNEAK_EDGE_STEP;
        // Shrink each delta in 0.05-block steps while the shifted box would
        // have no block below it. `d3`/`d5` end as the last safe delta and are
        // what both clipping and the horizontal-collision flag use.
        while d3 != 0.0
            && !collides_world(world, extra, start_bbox.offset(DVec3::new(d3, -1.0, 0.0)))
        {
            shrink_sneak_delta(&mut d3, step);
        }
        while d5 != 0.0
            && !collides_world(world, extra, start_bbox.offset(DVec3::new(0.0, -1.0, d5)))
        {
            shrink_sneak_delta(&mut d5, step);
        }
        while d3 != 0.0
            && d5 != 0.0
            && !collides_world(world, extra, start_bbox.offset(DVec3::new(d3, -1.0, d5)))
        {
            shrink_sneak_delta(&mut d3, step);
            shrink_sneak_delta(&mut d5, step);
        }
        x = d3;
        z = d5;
    }

    // Collect colliders covering the normal move and the step-up attempt.
    let colliders = collect_move_colliders(
        world,
        extra,
        start_bbox,
        d3,
        y.max(state.step_height),
        d5,
        state.step_height,
    );

    // Normal Y, X, Z resolution.
    let (ny, hit_y0) = clip_with_colliders(world, &colliders, start_bbox, y, 1);
    let mut work = start_bbox.offset(DVec3::new(0.0, ny, 0.0));
    let (nx, hit_x0) = clip_with_colliders(world, &colliders, work, x, 0);
    work = work.offset(DVec3::new(nx, 0.0, 0.0));
    let (nz, hit_z0) = clip_with_colliders(world, &colliders, work, z, 2);
    work = work.offset(DVec3::new(0.0, 0.0, nz));

    let mut final_x = nx;
    let mut final_y = ny;
    let mut final_z = nz;
    let mut final_box = work;
    let mut hit_x = hit_x0;
    let mut hit_y = hit_y0;
    let mut hit_z = hit_z0;

    // Step-up: only when we were on ground or falling before the move, and a
    // horizontal delta was lost to a collision.
    let can_step_up = state.step_height > 0.0 && (state.on_ground || (d4 != ny && d4 < 0.0));
    if can_step_up && (d3 != nx || d5 != nz) {
        // 1. Lift from the original box by up to step_height.
        let (up, _) = clip_axis_wrapped(world, &colliders, start_bbox, state.step_height);
        if up > 0.0 {
            // 2. Move horizontally at the lifted height using the intended delta.
            let up_box = start_bbox.offset(DVec3::new(0.0, up, 0.0));
            let (sx, _) = clip_with_colliders(world, &colliders, up_box, d3, 0);
            let lifted = up_box.offset(DVec3::new(sx, 0.0, 0.0));
            let (sz, _) = clip_with_colliders(world, &colliders, lifted, d5, 2);
            let stepped_box = lifted.offset(DVec3::new(0.0, 0.0, sz));
            // 3. Drop as far as free space allows (at most the lift height).
            let (drop, _) = clip_with_colliders(world, &colliders, stepped_box, -up, 1);
            let settled_box = stepped_box.offset(DVec3::new(0.0, drop, 0.0));
            let candidate_h2 = sx * sx + sz * sz;
            let normal_h2 = nx * nx + nz * nz;
            if candidate_h2 > normal_h2 + 1.0e-12 {
                final_x = sx;
                final_y = up + drop;
                final_z = sz;
                final_box = settled_box;
                // Directions are only informational here.
                hit_x = None;
                hit_y = None;
                hit_z = None;
            }
        }
    }

    // Recompute collision flags from the pre-collision deltas.
    let collided_horizontally = d3 != final_x || d5 != final_z;
    // For vanilla, d4 is the pre-collision vertical delta. Step-up produces a
    // positive final_y while d4 is the small negative grounded delta, so a
    // grounded step still counts as a vertical collision and keeps onGround.
    let collided_vertically = d4 != final_y;
    let on_ground = collided_vertically && d4 < 0.0;

    state.position = DVec3::new(final_box.center().x, final_box.min.y, final_box.center().z);
    state.collided_horizontally = collided_horizontally;
    state.collided_vertically = collided_vertically;
    state.on_ground = on_ground;

    // Landing behaviour (Block.onLanded / Block.onFallenUpon).
    let (_, under) = block_pos_under_feet(world, final_box);
    let on_slime = is_slime_block(under);
    if collided_vertically {
        if on_slime && !state.sneaking && state.motion.y < 0.0 {
            state.motion.y = -state.motion.y;
        } else {
            state.motion.y = 0.0;
        }
    }
    if d3 != final_x {
        state.motion.x = 0.0;
    }
    if d5 != final_z {
        state.motion.z = 0.0;
    }

    // Fall state and damage. `EntityLivingBase.fall` computes
    // `ceil((distance - 3 - jumpBoostLevel) * multiplier)`; a slime block
    // gives multiplier 0.0 unless the player sneaks.
    let mut landed = false;
    let mut fall_damage = 0.0;
    if state.on_ground {
        if state.fall_distance > 0.0 {
            let distance = state.fall_distance;
            state.fall_distance = 0.0;
            state.last_fall_distance = distance;
            let jump_boost = state.jump_boost as f32;
            let multiplier = if on_slime && !state.sneaking {
                0.0
            } else {
                1.0
            };
            let dmg = (((distance - 3.0 - jump_boost) * multiplier).ceil()).max(0.0);
            state.last_fall_damage = dmg;
            fall_damage = dmg;
            landed = true;
        }
    } else if final_y < 0.0 {
        state.fall_distance = (state.fall_distance as f64 - final_y) as f32;
    }

    // Cobweb flag for the next tick.
    state.in_web = bbox_has_cobweb(world, final_box);

    let moved = state.position - start_pos;
    let _ = (hit_x, hit_y, hit_z);
    MoveOutcome {
        moved,
        horizontal_collision: collided_horizontally,
        vertical_collision: collided_vertically,
        on_ground,
        landed,
        fall_distance: if landed {
            state.last_fall_distance
        } else {
            state.fall_distance
        },
        fall_damage,
        hit_x,
        hit_y,
        hit_z,
    }
}

fn clip_axis_wrapped(
    world: &dyn BlockAccess,
    colliders: &[Aabb],
    bbox: Aabb,
    delta: f64,
) -> (f64, Option<Direction>) {
    clip_with_colliders(world, colliders, bbox, delta, 1)
}

fn bbox_has_cobweb(world: &dyn BlockAccess, bbox: Aabb) -> bool {
    let mut found = false;
    for_each_block_in(bbox, |pos| {
        if found {
            return;
        }
        let state = world.block_state(pos);
        if is_cobweb(state) && Aabb::unit_block(pos.x, pos.y, pos.z).intersects(bbox) {
            found = true;
        }
    });
    found
}

/// Advance one player by exactly one 1.8.9 tick.
pub fn tick_player(
    world: &dyn BlockAccess,
    state: &mut PlayerState,
    input: &MoveInput,
) -> TickResult {
    tick_player_with_colliders(world, state, input, &[])
}

/// Advance one player tick, also colliding against extra AABBs (other entities).
pub fn tick_player_with_colliders(
    world: &dyn BlockAccess,
    state: &mut PlayerState,
    input: &MoveInput,
    extra: &[Aabb],
) -> TickResult {
    let mut result = TickResult::default();

    // Start-of-tick bookkeeping.
    state.prev_position = state.position;
    state.prev_yaw = state.yaw;
    state.prev_pitch = state.pitch;
    state.prev_on_ground = state.on_ground;
    state.last_y = state.position.y;
    state.ticks_existed += 1;
    let prev_jump = state.prev_jump_pressed;
    let was_in_water = state.in_water;

    if !state.allow_flying {
        state.flying = false;
    }
    if state.no_clip {
        state.on_ground = false;
    }

    // Entity base tick: water first, then lava.
    let bbox = state.bbox();
    state.in_water = handle_water_movement(world, bbox);
    if state.in_water {
        state.fall_distance = 0.0;
    }
    state.in_lava = is_in_lava(world, bbox);
    if state.in_lava {
        state.fall_distance *= 0.5;
    }
    if state.in_water != was_in_water {
        result.events.push(if state.in_water {
            MoveEvent::EnterWater
        } else {
            MoveEvent::LeaveWater
        });
    }

    // Input state (EntityPlayerSP.onLivingUpdate).
    if state.sprint_toggle_timer > 0 {
        state.sprint_toggle_timer -= 1;
    }
    if state.fly_toggle_timer > 0 {
        state.fly_toggle_timer -= 1;
    }

    let prev_forward_ge_08 = state.last_forward_raw >= 0.8;
    let raw_forward = input.forward;
    let raw_strafe = input.strafe;
    state.sneaking = input.sneak;

    if state.sneaking {
        // MovementInputFromOptions scales strafe/forward by 0.3 (double -> float).
        // `raw_forward` stays the physical key value for the double-tap checks;
        // the scaled value below is what vanilla compares after update.
    }
    let mut forward_scaled = if state.sneaking {
        (raw_forward as f64 * SNEAK_INPUT_SCALE as f64) as f32
    } else {
        raw_forward
    };
    let mut strafe_scaled = if state.sneaking {
        (raw_strafe as f64 * SNEAK_INPUT_SCALE as f64) as f32
    } else {
        raw_strafe
    };

    if input.using_item {
        forward_scaled *= ITEM_USE_INPUT_SCALE;
        strafe_scaled *= ITEM_USE_INPUT_SCALE;
        state.sprint_toggle_timer = 0;
    }

    let can_sprint = state.can_sprint && !input.using_item;

    // Sprinting: double-tap forward on the ground, or hold the sprint key.
    if state.on_ground
        && !input.sneak
        && !prev_forward_ge_08
        && forward_scaled >= 0.8
        && !state.sprinting
        && can_sprint
    {
        if state.sprint_toggle_timer <= 0 && !input.sprint {
            state.sprint_toggle_timer = 7;
        } else {
            state.set_sprinting(true);
        }
    }
    if !state.sprinting && forward_scaled >= 0.8 && can_sprint && input.sprint {
        state.set_sprinting(true);
    }
    if state.sprinting && (forward_scaled < 0.8 || state.collided_horizontally || !can_sprint) {
        state.set_sprinting(false);
    }

    state.last_forward_raw = raw_forward;
    state.prev_jump_pressed = input.jump;

    // Creative flight toggle on a fresh jump press.
    if state.allow_flying && !prev_jump && input.jump {
        if state.fly_toggle_timer == 0 {
            state.fly_toggle_timer = 7;
        } else {
            state.flying = !state.flying;
            state.fly_toggle_timer = 0;
        }
    }
    if state.flying {
        if input.sneak {
            state.motion.y -= state.flying_speed * FLY_VERTICAL_MULTIPLIER;
        }
        if input.jump {
            state.motion.y += state.flying_speed * FLY_VERTICAL_MULTIPLIER;
        }
    }

    // Zero out tiny motion before jump and travel.
    for component in [
        &mut state.motion.x,
        &mut state.motion.y,
        &mut state.motion.z,
    ] {
        if component.abs() < MIN_MOTION {
            *component = 0.0;
        }
    }

    // Jump / swim-up block.
    if state.jump_ticks > 0 {
        state.jump_ticks -= 1;
    }
    if input.jump {
        if state.in_water || state.in_lava {
            state.motion.y += FLUID_JUMP_BOOST;
        } else if state.on_ground && state.jump_ticks == 0 {
            do_jump(state);
            state.jump_ticks = JUMP_COOLDOWN_TICKS;
            result.jumped = true;
            result.events.push(if state.sprinting {
                MoveEvent::SprintJump
            } else {
                MoveEvent::Jump
            });
            if state.sprinting {
                result.sprint_jumped = true;
            }
        }
    } else {
        state.jump_ticks = 0;
    }

    // EntityLivingBase scales move input by 0.98 before travel.
    let strafe_in = strafe_scaled * INPUT_SMOOTHING;
    let forward_in = forward_scaled * INPUT_SMOOTHING;

    let start_pos = state.position;

    if state.flying {
        // EntityPlayer.moveEntityWithHeading flying branch.
        let saved_vertical = state.motion.y;
        let fly_factor = (state.flying_speed as f32) * if state.sprinting { 2.0 } else { 1.0 };
        let outcome =
            normal_or_flying_branch(world, state, strafe_in, forward_in, fly_factor, extra);
        state.motion.y = saved_vertical * FLY_VERTICAL_RETENTION;
        collect_outcome(&mut result, outcome);
    } else if state.in_water {
        let outcome = water_branch(world, state, strafe_in, forward_in, extra);
        collect_outcome(&mut result, outcome);
    } else if state.in_lava {
        let outcome = lava_branch(world, state, strafe_in, forward_in, extra);
        collect_outcome(&mut result, outcome);
    } else {
        let jmf = jump_movement_factor(state);
        let outcome = normal_or_flying_branch(world, state, strafe_in, forward_in, jmf, extra);
        collect_outcome(&mut result, outcome);
    }

    // EntityPlayerSP disables flight when a non-spectator lands.
    if state.flying && state.on_ground && !state.no_clip {
        state.flying = false;
    }

    let moved = state.position - start_pos;
    result.moved = moved;
    result.collided_horizontally = state.collided_horizontally;
    result.collided_vertically = state.collided_vertically;
    result.on_ground = state.on_ground;
    result.in_water = state.in_water;
    result.in_lava = state.in_lava;

    let (_, under) = block_pos_under_feet(world, state.bbox());
    result.block_under_feet = under;
    result
}

fn collect_outcome(result: &mut TickResult, outcome: MoveOutcome) {
    if outcome.landed {
        result.landed = true;
        result.fall_distance = outcome.fall_distance;
        result.fall_damage = outcome.fall_damage;
        result.events.push(MoveEvent::Land {
            fall_distance: outcome.fall_distance,
            fall_damage: outcome.fall_damage,
        });
    }
    if let Some(dir) = outcome.hit_x {
        result.events.push(MoveEvent::HitWall(dir));
    }
    if let Some(dir) = outcome.hit_z {
        result.events.push(MoveEvent::HitWall(dir));
    }
    if let Some(dir) = outcome.hit_y {
        if dir == Direction::Down {
            result.events.push(MoveEvent::HitCeiling);
        }
    }
}

fn normal_or_flying_branch(
    world: &dyn BlockAccess,
    state: &mut PlayerState,
    strafe: f32,
    forward: f32,
    jump_factor: f32,
    extra: &[Aabb],
) -> MoveOutcome {
    let slipperiness = slipperiness_below(world, state.bbox());
    let f4a: f32 = if state.on_ground {
        slipperiness * FRICTION_FACTOR
    } else {
        FRICTION_FACTOR
    };
    let accel_scale = GROUND_ACCELERATION_BASE / (f4a * f4a * f4a);
    let f5 = if state.on_ground {
        ai_move_speed(state) * accel_scale
    } else {
        jump_factor
    };

    move_flying(strafe, forward, f5, state.yaw, &mut state.motion);

    // Vanilla recomputes ground friction before moveEntity.
    let f4b: f32 = if state.on_ground {
        slipperiness * FRICTION_FACTOR
    } else {
        FRICTION_FACTOR
    };

    if is_on_ladder(world, state.bbox()) {
        state.motion.x = state
            .motion
            .x
            .clamp(-LADDER_MAX_HORIZONTAL, LADDER_MAX_HORIZONTAL);
        state.motion.z = state
            .motion
            .z
            .clamp(-LADDER_MAX_HORIZONTAL, LADDER_MAX_HORIZONTAL);
        state.fall_distance = 0.0;
        if state.motion.y < -LADDER_MAX_DESCENT {
            state.motion.y = -LADDER_MAX_DESCENT;
        }
        if state.sneaking && state.is_player && state.motion.y < 0.0 {
            state.motion.y = 0.0;
        }
    }

    let delta = state.motion;
    let mut outcome = step_motion(world, state, delta, extra);

    if outcome.horizontal_collision && is_on_ladder(world, state.bbox()) {
        state.motion.y = LADDER_CLIMB_VELOCITY;
    }

    state.motion.y -= GRAVITY;
    state.motion.y *= VERTICAL_DRAG;
    state.motion.x *= f4b as f64;
    state.motion.z *= f4b as f64;

    // Caller reads collision flags from state; keep outcome in sync.
    outcome.horizontal_collision = state.collided_horizontally;
    outcome.vertical_collision = state.collided_vertically;
    outcome.on_ground = state.on_ground;
    outcome
}

fn water_branch(
    world: &dyn BlockAccess,
    state: &mut PlayerState,
    strafe: f32,
    forward: f32,
    extra: &[Aabb],
) -> MoveOutcome {
    let old_y = state.position.y;

    let mut f1: f32 = 0.8;
    let mut f2: f32 = WATER_ACCELERATION;
    let mut depth = state.depth_strider.min(3) as f32;
    if !state.on_ground {
        depth *= 0.5;
    }
    if depth > 0.0 {
        f1 += (WATER_DEPTH_STRIDER_FRICTION - f1) * depth / 3.0;
        f2 += (ai_move_speed(state) - f2) * depth / 3.0;
    }

    move_flying(strafe, forward, f2, state.yaw, &mut state.motion);
    let delta = state.motion;
    let outcome = step_motion(world, state, delta, extra);

    state.motion.x *= f1 as f64;
    state.motion.y *= WATER_DRAG;
    state.motion.z *= f1 as f64;
    state.motion.y -= WATER_GRAVITY;

    if outcome.horizontal_collision {
        let moved_y = state.position.y - old_y;
        let probe = state.bbox().offset(DVec3::new(
            state.motion.x,
            state.motion.y + FLUID_CLIMB_OUT_OFFSET - moved_y,
            state.motion.z,
        ));
        if is_offset_position_in_liquid(world, extra, probe) {
            state.motion.y = FLUID_CLIMB_OUT_IMPULSE;
        }
    }
    outcome
}

fn lava_branch(
    world: &dyn BlockAccess,
    state: &mut PlayerState,
    strafe: f32,
    forward: f32,
    extra: &[Aabb],
) -> MoveOutcome {
    let old_y = state.position.y;
    move_flying(
        strafe,
        forward,
        WATER_ACCELERATION,
        state.yaw,
        &mut state.motion,
    );
    let delta = state.motion;
    let outcome = step_motion(world, state, delta, extra);

    state.motion.x *= LAVA_DRAG;
    state.motion.y *= LAVA_DRAG;
    state.motion.z *= LAVA_DRAG;
    state.motion.y -= WATER_GRAVITY;

    if outcome.horizontal_collision {
        let moved_y = state.position.y - old_y;
        let probe = state.bbox().offset(DVec3::new(
            state.motion.x,
            state.motion.y + FLUID_CLIMB_OUT_OFFSET - moved_y,
            state.motion.z,
        ));
        if is_offset_position_in_liquid(world, extra, probe) {
            state.motion.y = FLUID_CLIMB_OUT_IMPULSE;
        }
    }
    outcome
}

/// True when the player's box currently intersects water.
#[allow(dead_code)]
pub(crate) fn box_in_water(world: &dyn BlockAccess, bbox: Aabb) -> bool {
    let mut found = false;
    for_each_block_in(bbox, |pos| {
        if found {
            return;
        }
        let s = world.block_state(pos);
        if is_water(s) {
            found = true;
        }
    });
    found
}

/// True when the player's box currently intersects lava or any liquid.
pub fn box_in_liquid(world: &dyn BlockAccess, bbox: Aabb) -> bool {
    any_liquid_in_aabb(world, bbox)
}

#[allow(dead_code)]
fn _shape_helper_used(
    world: &dyn BlockAccess,
    pos: BlockPos,
    state: BlockState,
    out: &mut Vec<Aabb>,
) {
    if !is_plain_full_cube(state) && uses_custom_shape(state) {
        block_collision_boxes(world, pos, state, out);
    }
}
