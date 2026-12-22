//! Minecraft Java Edition 1.8.9 entities, mobs, AI, projectiles and pickups.
//!
//! `rc-entity` is pure simulation code. It reads blocks through
//! [`rc_core::BlockAccess`], reuses `rc-core`'s vanilla clipping and
//! `rc-physics` movement constants, and stores item stacks as
//! [`rc_game::ItemStack`]. The [`EntityManager`] ticks entities, resolves
//! combat, merging and pickups, and exposes results as [`EntityEvent`] values
//! for the server, renderer and audio layers.

pub mod ai;
pub mod entity;
pub mod kind;
pub mod manager;
pub mod metadata;
pub mod path;
pub mod physics;
pub mod tick;

pub use ai::{
    ARROW_BASE_DAMAGE, CREEPER_EXPLOSION_POWER, CREEPER_FUSE_TICKS, HOSTILE_DESPAWN_DISTANCE,
    ITEM_DESPAWN_AGE, ITEM_PICKUP_DELAY_DROP, ITEM_PICKUP_DELAY_THROW, MELEE_COOLDOWN_TICKS,
    TNT_DEFAULT_FUSE, TNT_EXPLOSION_POWER, XP_ORB_DESPAWN_AGE,
};
pub use entity::{
    horizontal_facing, look_vector, velocity_from_rotation, wrap_degrees, ArmorStandData,
    ArrowData, ArrowPickup, BoatData, DamageSource, Entity, EntityData, EntityId, FallingBlockData,
    ItemEntityData, ItemFrameData, MinecartData, MinecartKind, MobData, PaintingData, PlayerData,
    ThrownData, TntData, XpOrbData,
};
pub use kind::{EntityClass, EntityDef, EntityKind};
pub use manager::{DamageOutcome, EntityConfig, EntityEvent, EntityManager};
pub use metadata::{
    EntityMetadata, MetadataValue, FLAG_INVISIBLE, FLAG_ON_FIRE, FLAG_SNEAKING, FLAG_SPRINTING,
    FLAG_USING_ITEM,
};
pub use path::{can_stand, find_path, PathConfig};
pub use tick::{EntityAction, EntitySnapshot, TickContext};
