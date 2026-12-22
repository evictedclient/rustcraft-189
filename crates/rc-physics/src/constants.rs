//! Constants from Minecraft Java Edition 1.8.9 physics.
//!
//! The float/double mix is intentional. Vanilla computes horizontal movement
//! acceleration in `f32` and stores motion, position and gravity in `f64`.
//! Keeping the same precision avoids drift from the reference client.
//!
//! Provenance: values were checked against the deobfuscated MCP stable-22
//! names and the obfuscated 1.8.9 server code (`pr` = EntityLivingBase travel
//! and jump, `pk` = Entity.moveEntity and applyEntityCollision, `ahr` =
//! BlockLadder, `ajn` = BlockSlime). Reference files stay outside this repo.

/// Server and client simulation rate.
pub const TPS: u32 = 20;
/// Seconds in one tick.
pub const TICK_SECONDS: f64 = 0.05;

// Player body dimensions.
pub const PLAYER_WIDTH: f64 = 0.6;
pub const PLAYER_HEIGHT: f64 = 1.8;
pub const PLAYER_EYE_HEIGHT: f64 = 1.62;
pub const SNEAK_EYE_OFFSET: f64 = 0.08;
pub const DEFAULT_STEP_HEIGHT: f64 = 0.6;

// Ground and air movement.
/// Base `movementSpeed` attribute for players (`0.10000000149011612`).
pub const PLAYER_WALK_SPEED: f64 = 0.10000000149011612;
/// Sprinting attribute modifier: multiply total by `1.3`.
pub const SPRINT_MULTIPLIER: f64 = 1.300000011920929;
/// `EntityPlayer.speedOnGround`.
pub const DEFAULT_WALK_SPEED: f64 = 0.1;
/// `EntityPlayer.speedInAir` / `jumpMovementFactor` base.
pub const SPEED_IN_AIR: f32 = 0.02;
/// Default block slipperiness (`Block.slipperiness`).
pub const DEFAULT_SLIPPERINESS: f32 = 0.6;
/// Ice and packed ice slipperiness.
pub const ICE_SLIPPERINESS: f32 = 0.98;
/// Slime block slipperiness.
pub const SLIME_SLIPPERINESS: f32 = 0.8;
/// Horizontal friction multiplier applied after moving.
pub const FRICTION_FACTOR: f32 = 0.91;
/// `0.16277136F / friction^3` constant used for ground acceleration.
pub const GROUND_ACCELERATION_BASE: f32 = 0.16277136;
/// EntityLivingBase multiplies raw move input by this before travelling.
pub const INPUT_SMOOTHING: f32 = 0.98;
/// Sneaking scales movement input by this factor.
pub const SNEAK_INPUT_SCALE: f32 = 0.3;
/// Using an item scales movement input by this factor.
pub const ITEM_USE_INPUT_SCALE: f32 = 0.2;
/// Motion components with magnitude below this are zeroed each tick.
pub const MIN_MOTION: f64 = 0.005;

// Vertical movement.
pub const GRAVITY: f64 = 0.08;
/// Float `0.9800000190734863F` promoted to double in travel code.
pub const VERTICAL_DRAG: f64 = 0.9800000190734863;
pub const JUMP_VELOCITY: f64 = 0.42;
pub const JUMP_BOOST_PER_LEVEL: f64 = 0.1;
pub const JUMP_COOLDOWN_TICKS: i32 = 10;
/// Horizontal boost added to a sprint jump along the facing direction.
pub const SPRINT_JUMP_BOOST: f32 = 0.2;

// Flying.
pub const DEFAULT_FLY_SPEED: f64 = 0.05;
pub const FLY_VERTICAL_MULTIPLIER: f64 = 3.0;
/// Vertical motion is multiplied by this after a flying move.
pub const FLY_VERTICAL_RETENTION: f64 = 0.6;

// Fluids.
pub const WATER_DRAG: f64 = 0.8;
pub const WATER_ACCELERATION: f32 = 0.02;
pub const WATER_GRAVITY: f64 = 0.02;
pub const LAVA_DRAG: f64 = 0.5;
/// Holding jump in water or lava adds this to vertical motion.
pub const FLUID_JUMP_BOOST: f64 = 0.03999999910593033;
/// Climb-out impulse when pressing against a block while swimming.
pub const FLUID_CLIMB_OUT_IMPULSE: f64 = 0.30000001192092896;
/// Vertical offset probed when leaving water or lava.
pub const FLUID_CLIMB_OUT_OFFSET: f64 = 0.6000000238418579;
pub const WATER_DEPTH_STRIDER_FRICTION: f32 = 0.54600006;

// Climbing and webs.
pub const LADDER_MAX_HORIZONTAL: f64 = 0.15;
pub const LADDER_MAX_DESCENT: f64 = 0.15;
pub const LADDER_CLIMB_VELOCITY: f64 = 0.2;
pub const WEB_MOTION_SCALE_XZ: f64 = 0.25;
pub const WEB_MOTION_SCALE_Y: f64 = 0.05000000074505806;

// Sneaking edge protection.
pub const SNEAK_EDGE_STEP: f64 = 0.05;

// Interaction reach.
pub const SURVIVAL_BLOCK_REACH: f64 = 4.5;
pub const CREATIVE_BLOCK_REACH: f64 = 5.0;
pub const ENTITY_ATTACK_REACH: f64 = 3.0;
/// Default entity interaction range.
pub const ENTITY_INTERACT_REACH: f64 = 3.0;
