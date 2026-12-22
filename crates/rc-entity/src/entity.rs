//! Core entity value types, per-kind data, metadata snapshots and damage types.

use crate::kind::{EntityClass, EntityKind};
use crate::metadata::{
    EntityMetadata, MetadataValue, FLAG_INVISIBLE, FLAG_ON_FIRE, FLAG_SNEAKING, FLAG_SPRINTING,
    FLAG_USING_ITEM, INDEX_AIR, INDEX_BAT_HANGING, INDEX_CREEPER_IGNITED, INDEX_CREEPER_POWERED,
    INDEX_CREEPER_STATE, INDEX_CUSTOM_NAME, INDEX_FLAGS, INDEX_HEALTH, INDEX_ITEM_FRAME_ITEM,
    INDEX_ITEM_FRAME_ROTATION, INDEX_NAME_VISIBLE, INDEX_SILENT, INDEX_SKELETON_TYPE,
    INDEX_SLIME_SIZE, INDEX_ZOMBIE_BABY, INDEX_ZOMBIE_CONVERTING, INDEX_ZOMBIE_VILLAGER,
};
use glam::DVec3;
use rc_core::{Aabb, BlockState, Direction, GameMode};
use rc_game::ItemStack;
use rc_physics::KnockbackTarget;
use uuid::Uuid;

/// Unique runtime entity id (protocol entity id).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct EntityId(pub u32);

impl EntityId {
    #[inline]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    #[inline]
    pub const fn raw(self) -> u32 {
        self.0
    }
}

impl std::fmt::Display for EntityId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Player-specific entity data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlayerData {
    pub name: String,
    pub game_mode: GameMode,
    pub flying: bool,
}

/// Mob runtime state shared by all living mobs.
#[derive(Clone, Debug, PartialEq)]
pub struct MobData {
    /// Current attack target.
    pub target: Option<EntityId>,
    /// Ticks until the next melee attack is allowed.
    pub attack_cooldown: i32,
    /// Ticks of random walking left.
    pub wander_ticks: i32,
    /// Ticks of panic running (after being hurt) left.
    pub panic_ticks: i32,
    /// Forward input for the current tick, 0.0..=1.0.
    pub move_forward: f32,
    /// True when the mob should jump this tick (blocked by a one-block ledge).
    pub wants_jump: bool,
    /// Creeper fuse length (30 in 1.8.9).
    pub creeper_fuse: i32,
    /// Creeper swell state: -1 idle, 0..=fuse swelling.
    pub creeper_state: i8,
    pub creeper_powered: bool,
    pub creeper_ignited: bool,
    /// Skeleton bow draw time (0..40) and ticks since the target was seen.
    pub bow_ticks: i32,
    pub see_time: i32,
    pub baby: bool,
    /// Slime / magma cube size.
    pub size: i32,
}

impl Default for MobData {
    fn default() -> Self {
        Self {
            target: None,
            attack_cooldown: 0,
            wander_ticks: 0,
            panic_ticks: 0,
            move_forward: 0.0,
            wants_jump: false,
            creeper_fuse: 0,
            creeper_state: -1,
            creeper_powered: false,
            creeper_ignited: false,
            bow_ticks: 0,
            see_time: 0,
            baby: false,
            size: 4,
        }
    }
}

/// Dropped item entity data.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemEntityData {
    pub stack: ItemStack,
    /// Ticks before a player may pick the item up (10 after a drop, 40 after a
    /// throw, -32768 = never, 32767 = never/merge blocked).
    pub pickup_delay: i32,
    /// Owner uuid that cannot pick the item up yet (thrower), if any.
    pub thrower: Option<Uuid>,
    /// Runtime age in ticks; removed at 6000.
    pub age: i32,
}

impl ItemEntityData {
    pub fn new(stack: ItemStack) -> Self {
        Self {
            stack,
            pickup_delay: 10,
            thrower: None,
            age: 0,
        }
    }
}

/// Experience orb data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct XpOrbData {
    pub value: i32,
    pub age: i32,
    pub pickup_delay: i32,
}

/// Arrow pickup rules (1.8.9 `EntityArrow.canBePickedUp`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ArrowPickup {
    #[default]
    Disallowed,
    Allowed,
    CreativeOnly,
}

/// Arrow projectile data.
#[derive(Clone, Debug, PartialEq)]
pub struct ArrowData {
    pub owner: Option<EntityId>,
    /// Base damage before the speed multiplier (2.0 for player arrows).
    pub damage: f64,
    pub pickup: ArrowPickup,
    pub in_ground: bool,
    pub crit: bool,
    /// Knockback enchantment level applied to hit entities.
    pub knockback: i32,
    /// Lifetime in ticks.
    pub life: i32,
}

impl Default for ArrowData {
    fn default() -> Self {
        Self {
            owner: None,
            damage: 2.0,
            pickup: ArrowPickup::Disallowed,
            in_ground: false,
            crit: false,
            knockback: 0,
            life: 0,
        }
    }
}

/// Generic thrown projectile data (snowball, egg, ender pearl, potion, ...).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ThrownData {
    pub owner: Option<EntityId>,
    pub life: i32,
}

/// Boat runtime data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BoatData {
    /// Water level under the hull, 0.0..=1.0.
    pub water_level: f64,
    /// True when the boat is damaged enough to break on impact.
    pub damaged: bool,
    /// Current paddle speed of the last driver input (0.0..=1.0).
    pub paddle: f32,
    pub hurt_time: i32,
    pub hurt_dir: i32,
}

/// Minecart variants sharing the generic minecart physics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinecartKind {
    Rideable,
    Chest,
    Furnace,
    Tnt,
    Hopper,
    Spawner,
    CommandBlock,
}

impl MinecartKind {
    /// Protocol 47 spawn-entity type id for this cart variant.
    pub fn network_id(self) -> i32 {
        match self {
            MinecartKind::Rideable => 40,
            MinecartKind::Chest => 42,
            MinecartKind::Furnace => 43,
            MinecartKind::Tnt => 44,
            MinecartKind::Hopper => 45,
            MinecartKind::Spawner => 46,
            MinecartKind::CommandBlock => 47,
        }
    }

    pub fn kind(self) -> EntityKind {
        match self {
            MinecartKind::Rideable => EntityKind::MinecartRideable,
            MinecartKind::Chest => EntityKind::MinecartChest,
            MinecartKind::Furnace => EntityKind::MinecartFurnace,
            MinecartKind::Tnt => EntityKind::MinecartTnt,
            MinecartKind::Hopper => EntityKind::MinecartHopper,
            MinecartKind::Spawner => EntityKind::MinecartSpawner,
            MinecartKind::CommandBlock => EntityKind::MinecartCommandBlock,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MinecartData {
    pub variant: MinecartKind,
    pub in_ground: bool,
    pub hurt_time: i32,
    pub hurt_dir: i32,
    pub shake: i32,
}

/// Primed TNT data.
#[derive(Clone, Debug, PartialEq)]
pub struct TntData {
    pub fuse: i32,
    pub owner: Option<EntityId>,
}

impl Default for TntData {
    fn default() -> Self {
        Self {
            fuse: 80,
            owner: None,
        }
    }
}

/// Falling block entity data (`FallingSand`).
#[derive(Clone, Debug, PartialEq)]
pub struct FallingBlockData {
    pub state: BlockState,
    pub age: i32,
    /// False when the block should not drop as an item after landing.
    pub drop_item: bool,
    /// Damage dealt to entities the block falls on.
    pub hurt_entities: f32,
    pub hurt_time: i32,
}

impl FallingBlockData {
    pub fn new(state: BlockState) -> Self {
        Self {
            state,
            age: 0,
            drop_item: true,
            hurt_entities: 0.0,
            hurt_time: 0,
        }
    }
}

/// Item frame data.
#[derive(Clone, Debug, PartialEq)]
pub struct ItemFrameData {
    pub facing: Direction,
    pub stack: Option<ItemStack>,
    pub rotation: u8,
}

impl Default for ItemFrameData {
    fn default() -> Self {
        Self {
            facing: Direction::North,
            stack: None,
            rotation: 0,
        }
    }
}

/// Painting data. The actual motive size is resolved by the renderer.
#[derive(Clone, Debug, PartialEq)]
pub struct PaintingData {
    pub motive: String,
    pub facing: Direction,
}

impl Default for PaintingData {
    fn default() -> Self {
        Self {
            motive: "Kebab".to_string(),
            facing: Direction::North,
        }
    }
}

/// Armor stand data.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ArmorStandData {
    pub small: bool,
    pub arms: bool,
    pub no_gravity: bool,
    pub no_base_plate: bool,
}

/// Per-kind payload stored on every entity.
#[derive(Clone, Debug, PartialEq)]
pub enum EntityData {
    Player(PlayerData),
    Mob(MobData),
    Item(ItemEntityData),
    XpOrb(XpOrbData),
    Arrow(ArrowData),
    Thrown(ThrownData),
    Boat(BoatData),
    Minecart(MinecartData),
    PrimedTnt(TntData),
    FallingBlock(FallingBlockData),
    ItemFrame(ItemFrameData),
    Painting(PaintingData),
    ArmorStand(ArmorStandData),
    Other,
}

fn default_data(kind: EntityKind) -> EntityData {
    match kind.class() {
        EntityClass::Player => EntityData::Player(PlayerData::default()),
        EntityClass::Hostile | EntityClass::Passive | EntityClass::Ambient => {
            EntityData::Mob(MobData::default())
        }
        EntityClass::Item => EntityData::Item(ItemEntityData::new(ItemStack::empty())),
        EntityClass::Experience => EntityData::XpOrb(XpOrbData::default()),
        EntityClass::Projectile => {
            if kind == EntityKind::Arrow {
                EntityData::Arrow(ArrowData::default())
            } else {
                EntityData::Thrown(ThrownData::default())
            }
        }
        EntityClass::Tnt => EntityData::PrimedTnt(TntData::default()),
        EntityClass::FallingBlock => {
            EntityData::FallingBlock(FallingBlockData::new(BlockState::AIR))
        }
        EntityClass::Boat => EntityData::Boat(BoatData::default()),
        EntityClass::Minecart => EntityData::Minecart(MinecartData {
            variant: match kind {
                EntityKind::MinecartChest => MinecartKind::Chest,
                EntityKind::MinecartFurnace => MinecartKind::Furnace,
                EntityKind::MinecartTnt => MinecartKind::Tnt,
                EntityKind::MinecartHopper => MinecartKind::Hopper,
                EntityKind::MinecartSpawner => MinecartKind::Spawner,
                EntityKind::MinecartCommandBlock => MinecartKind::CommandBlock,
                _ => MinecartKind::Rideable,
            },
            in_ground: false,
            hurt_time: 0,
            hurt_dir: 0,
            shake: 0,
        }),
        EntityClass::Hanging => {
            if kind == EntityKind::ItemFrame {
                EntityData::ItemFrame(ItemFrameData::default())
            } else if kind == EntityKind::Painting {
                EntityData::Painting(PaintingData::default())
            } else {
                EntityData::Other
            }
        }
        EntityClass::ArmorStand => EntityData::ArmorStand(ArmorStandData::default()),
        EntityClass::Other => EntityData::Other,
    }
}

/// A runtime entity in the world.
#[derive(Clone, Debug)]
pub struct Entity {
    pub id: EntityId,
    pub uuid: Uuid,
    pub kind: EntityKind,
    /// Feet centre position.
    pub position: DVec3,
    pub prev_position: DVec3,
    pub motion: DVec3,
    /// Yaw in degrees; 0 looks toward +Z, 90 toward -X.
    pub yaw: f32,
    pub pitch: f32,
    pub prev_yaw: f32,
    pub prev_pitch: f32,
    pub head_yaw: f32,
    pub prev_head_yaw: f32,
    pub on_ground: bool,
    /// Ticks since spawn (wraps at i32 like vanilla `ticksExisted`).
    pub age: i32,
    pub ticks_existed: i32,
    pub fire_ticks: i32,
    pub air_ticks: i16,
    /// Remaining invulnerability animation ticks (set to 20 on hurt).
    pub hurt_time: i32,
    pub invulnerable_time: i32,
    pub fall_distance: f32,
    pub portal_cooldown: i32,
    pub custom_name: Option<String>,
    pub custom_name_visible: bool,
    pub silent: bool,
    pub invisible: bool,
    pub sneaking: bool,
    pub sprinting: bool,
    pub using_item: bool,
    /// True once the entity must be removed at the next manager pass.
    pub removed: bool,
    pub health: f32,
    pub max_health: f32,
    pub data: EntityData,
}

impl Entity {
    /// Create an entity with default per-kind data. For items, arrows, players
    /// and other kinds with required payload use the dedicated constructors.
    pub fn new(id: EntityId, kind: EntityKind, position: DVec3) -> Self {
        let def = kind.def();
        let mut uuid_bytes = [0u8; 16];
        uuid_bytes[8..16].copy_from_slice(&(id.0 as u64).to_be_bytes());
        uuid_bytes[0..8].copy_from_slice(&(kind as u64 ^ 0x5243_5243).to_be_bytes());
        Self {
            id,
            uuid: Uuid::from_bytes(uuid_bytes),
            kind,
            position,
            prev_position: position,
            motion: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            prev_yaw: 0.0,
            prev_pitch: 0.0,
            head_yaw: 0.0,
            prev_head_yaw: 0.0,
            on_ground: false,
            age: 0,
            ticks_existed: 0,
            fire_ticks: 0,
            air_ticks: 300,
            hurt_time: 0,
            invulnerable_time: 0,
            fall_distance: 0.0,
            portal_cooldown: 0,
            custom_name: None,
            custom_name_visible: false,
            silent: false,
            invisible: false,
            sneaking: false,
            sprinting: false,
            using_item: false,
            removed: false,
            health: def.max_health,
            max_health: def.max_health,
            data: default_data(kind),
        }
    }

    pub fn new_player(
        id: EntityId,
        uuid: Uuid,
        name: impl Into<String>,
        position: DVec3,
        yaw: f32,
        pitch: f32,
    ) -> Self {
        let mut e = Self::new(id, EntityKind::Player, position);
        e.uuid = uuid;
        e.yaw = yaw;
        e.pitch = pitch;
        e.prev_yaw = yaw;
        e.prev_pitch = pitch;
        e.head_yaw = yaw;
        e.prev_head_yaw = yaw;
        e.data = EntityData::Player(PlayerData {
            name: name.into(),
            game_mode: GameMode::Survival,
            flying: false,
        });
        e
    }

    pub fn new_mob(id: EntityId, kind: EntityKind, position: DVec3, yaw: f32) -> Self {
        let mut e = Self::new(id, kind, position);
        e.yaw = yaw;
        e.prev_yaw = yaw;
        e.head_yaw = yaw;
        e.prev_head_yaw = yaw;
        e
    }

    pub fn new_item(
        id: EntityId,
        position: DVec3,
        stack: ItemStack,
        velocity: DVec3,
        pickup_delay: i32,
    ) -> Self {
        let mut e = Self::new(id, EntityKind::Item, position);
        e.motion = velocity;
        e.data = EntityData::Item(ItemEntityData {
            stack,
            pickup_delay,
            thrower: None,
            age: 0,
        });
        e
    }

    pub fn new_xp_orb(id: EntityId, position: DVec3, value: i32) -> Self {
        let mut e = Self::new(id, EntityKind::XpOrb, position);
        e.data = EntityData::XpOrb(XpOrbData {
            value,
            age: 0,
            pickup_delay: 0,
        });
        e
    }

    pub fn new_arrow(
        id: EntityId,
        owner: Option<EntityId>,
        position: DVec3,
        motion: DVec3,
        damage: f64,
        pickup: ArrowPickup,
    ) -> Self {
        let mut e = Self::new(id, EntityKind::Arrow, position);
        e.motion = motion;
        e.data = EntityData::Arrow(ArrowData {
            owner,
            damage,
            pickup,
            ..ArrowData::default()
        });
        e
    }

    pub fn new_thrown(
        id: EntityId,
        kind: EntityKind,
        owner: Option<EntityId>,
        position: DVec3,
        motion: DVec3,
    ) -> Self {
        let mut e = Self::new(id, kind, position);
        e.motion = motion;
        e.data = EntityData::Thrown(ThrownData { owner, life: 0 });
        e
    }

    pub fn new_primed_tnt(
        id: EntityId,
        position: DVec3,
        fuse: i32,
        owner: Option<EntityId>,
    ) -> Self {
        let mut e = Self::new(id, EntityKind::PrimedTnt, position);
        e.data = EntityData::PrimedTnt(TntData { fuse, owner });
        e
    }

    pub fn new_falling_block(id: EntityId, position: DVec3, state: BlockState) -> Self {
        let mut e = Self::new(id, EntityKind::FallingSand, position);
        e.data = EntityData::FallingBlock(FallingBlockData::new(state));
        e
    }

    pub fn new_boat(id: EntityId, position: DVec3, yaw: f32) -> Self {
        let mut e = Self::new(id, EntityKind::Boat, position);
        e.yaw = yaw;
        e.prev_yaw = yaw;
        e
    }

    pub fn new_minecart(id: EntityId, variant: MinecartKind, position: DVec3) -> Self {
        let mut e = Self::new(id, variant.kind(), position);
        e.data = EntityData::Minecart(MinecartData {
            variant,
            in_ground: false,
            hurt_time: 0,
            hurt_dir: 0,
            shake: 0,
        });
        e
    }

    pub fn new_armor_stand(id: EntityId, position: DVec3, yaw: f32) -> Self {
        let mut e = Self::new(id, EntityKind::ArmorStand, position);
        e.yaw = yaw;
        e.prev_yaw = yaw;
        e.head_yaw = yaw;
        e.prev_head_yaw = yaw;
        e
    }

    #[inline]
    pub fn width(&self) -> f64 {
        self.kind.def().width
    }

    #[inline]
    pub fn height(&self) -> f64 {
        self.kind.def().height
    }

    #[inline]
    pub fn eye_height(&self) -> f64 {
        self.kind.def().eye_height
    }

    #[inline]
    pub fn bbox(&self) -> Aabb {
        Aabb::from_entity(self.position, self.width(), self.height())
    }

    /// Swept bounding box between the previous and current tick positions.
    pub fn swept_bbox(&self) -> Aabb {
        let a = Aabb::from_entity(self.prev_position, self.width(), self.height());
        let b = self.bbox();
        Aabb::new(a.min.min(b.min), a.max.max(b.max))
    }

    #[inline]
    pub fn eye_position(&self) -> DVec3 {
        self.position + DVec3::new(0.0, self.eye_height(), 0.0)
    }

    /// Center of the entity's bounding box (used for explosion distance).
    #[inline]
    pub fn center(&self) -> DVec3 {
        self.position + DVec3::new(0.0, self.height() * 0.5, 0.0)
    }

    #[inline]
    pub fn is_alive(&self) -> bool {
        !self.removed && (!self.is_living() || self.health > 0.0)
    }

    #[inline]
    pub fn is_living(&self) -> bool {
        self.kind.is_living()
    }

    #[inline]
    pub fn is_player(&self) -> bool {
        self.kind == EntityKind::Player
    }

    #[inline]
    pub fn is_mob(&self) -> bool {
        self.kind.is_mob()
    }

    #[inline]
    pub fn is_hostile(&self) -> bool {
        self.kind.is_hostile()
    }

    #[inline]
    pub fn is_item(&self) -> bool {
        self.kind.is_item()
    }

    #[inline]
    pub fn is_projectile(&self) -> bool {
        self.kind.is_projectile()
    }

    pub fn discard(&mut self) {
        self.removed = true;
    }

    /// Mark the entity as hurt for 20 ticks (hurt animation + immunity).
    pub fn mark_hurt(&mut self) {
        self.hurt_time = 20;
    }

    /// True while the hurt animation is in its first 10 ticks.
    pub fn is_hurt(&self) -> bool {
        self.hurt_time > 10
    }

    /// True when the entity can currently take damage: never during the first
    /// half of the hurt animation (vanilla `hurtResistantTime > max / 2`).
    pub fn can_be_hurt(&self) -> bool {
        self.hurt_time <= 10 && self.invulnerable_time <= 0
    }

    pub fn teleport(&mut self, position: DVec3, yaw: f32, pitch: f32) {
        self.position = position;
        self.prev_position = position;
        self.yaw = yaw;
        self.pitch = pitch;
        self.prev_yaw = yaw;
        self.prev_pitch = pitch;
        self.head_yaw = yaw;
        self.prev_head_yaw = yaw;
        self.motion = DVec3::ZERO;
        self.fall_distance = 0.0;
    }

    /// Point yaw/pitch from the entity's eyes toward `target`.
    pub fn look_at(&mut self, target: DVec3) {
        let eye = self.eye_position();
        let d = target - eye;
        let horizontal = (d.x * d.x + d.z * d.z).sqrt();
        if horizontal > 1.0e-9 {
            self.yaw = wrap_degrees((d.z.atan2(d.x).to_degrees() - 90.0) as f32);
        }
        if horizontal > 1.0e-9 || d.y.abs() > 1.0e-9 {
            self.pitch = wrap_degrees((-d.y.atan2(horizontal).to_degrees()) as f32);
        }
    }

    /// Distance squared between the feet positions.
    pub fn distance_sq_to(&self, other: DVec3) -> f64 {
        self.position.distance_squared(other)
    }

    /// Distance between the two entities' bounding-box centres.
    pub fn center_distance_to(&self, other: &Entity) -> f64 {
        self.center().distance(other.center())
    }

    /// Vanilla sneaking eye height (1.62 - 0.08).
    pub fn effective_eye_height(&self) -> f64 {
        if self.sneaking {
            self.eye_height() - 0.08
        } else {
            self.eye_height()
        }
    }

    /// Build the 1.8.9 data-watcher metadata snapshot for this entity.
    pub fn build_metadata(&self) -> EntityMetadata {
        let mut meta = EntityMetadata::new();
        let mut flags = 0u8;
        if self.fire_ticks > 0 && !self.kind.def().fire_immune {
            flags |= FLAG_ON_FIRE;
        }
        if self.sneaking {
            flags |= FLAG_SNEAKING;
        }
        if self.sprinting {
            flags |= FLAG_SPRINTING;
        }
        if self.using_item {
            flags |= FLAG_USING_ITEM;
        }
        if self.invisible {
            flags |= FLAG_INVISIBLE;
        }
        meta.set_byte(INDEX_FLAGS, flags as i8);
        meta.set_short(INDEX_AIR, self.air_ticks);
        if let Some(name) = &self.custom_name {
            meta.set_string(INDEX_CUSTOM_NAME, name.clone());
        }
        meta.set_byte(INDEX_NAME_VISIBLE, self.custom_name_visible as i8);
        meta.set_byte(INDEX_SILENT, self.silent as i8);
        if self.is_living() {
            meta.set_float(INDEX_HEALTH, self.health);
        }
        if let EntityData::Mob(mob) = &self.data {
            match self.kind {
                EntityKind::Creeper => {
                    let state = if mob.creeper_state > 0 || mob.creeper_fuse > 0 {
                        mob.creeper_fuse.clamp(0, 30) as i8
                    } else {
                        -1
                    };
                    meta.set_byte(INDEX_CREEPER_STATE, state);
                    meta.set_byte(INDEX_CREEPER_POWERED, mob.creeper_powered as i8);
                    meta.set_byte(INDEX_CREEPER_IGNITED, mob.creeper_ignited as i8);
                }
                EntityKind::Zombie => {
                    meta.set_byte(INDEX_ZOMBIE_BABY, mob.baby as i8);
                    meta.set_byte(INDEX_ZOMBIE_VILLAGER, 0);
                    meta.set_byte(INDEX_ZOMBIE_CONVERTING, 0);
                }
                EntityKind::Skeleton => {
                    meta.set_byte(INDEX_SKELETON_TYPE, 0);
                }
                EntityKind::Slime | EntityKind::LavaSlime => {
                    meta.set_byte(INDEX_SLIME_SIZE, mob.size.clamp(0, 127) as i8);
                }
                EntityKind::Bat => {
                    meta.set_byte(INDEX_BAT_HANGING, 0);
                }
                _ => {}
            }
        }
        if let EntityData::ItemFrame(frame) = &self.data {
            meta.set(
                INDEX_ITEM_FRAME_ITEM,
                MetadataValue::Slot(frame.stack.clone()),
            );
            meta.set_byte(INDEX_ITEM_FRAME_ROTATION, frame.rotation as i8);
        }
        meta
    }

    pub fn as_mob(&self) -> Option<&MobData> {
        match &self.data {
            EntityData::Mob(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_mob_mut(&mut self) -> Option<&mut MobData> {
        match &mut self.data {
            EntityData::Mob(m) => Some(m),
            _ => None,
        }
    }

    pub fn as_item(&self) -> Option<&ItemEntityData> {
        match &self.data {
            EntityData::Item(i) => Some(i),
            _ => None,
        }
    }

    pub fn as_item_mut(&mut self) -> Option<&mut ItemEntityData> {
        match &mut self.data {
            EntityData::Item(i) => Some(i),
            _ => None,
        }
    }

    pub fn as_xp_orb(&self) -> Option<&XpOrbData> {
        match &self.data {
            EntityData::XpOrb(x) => Some(x),
            _ => None,
        }
    }

    pub fn as_xp_orb_mut(&mut self) -> Option<&mut XpOrbData> {
        match &mut self.data {
            EntityData::XpOrb(x) => Some(x),
            _ => None,
        }
    }

    pub fn as_arrow(&self) -> Option<&ArrowData> {
        match &self.data {
            EntityData::Arrow(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_arrow_mut(&mut self) -> Option<&mut ArrowData> {
        match &mut self.data {
            EntityData::Arrow(a) => Some(a),
            _ => None,
        }
    }

    pub fn as_tnt(&self) -> Option<&TntData> {
        match &self.data {
            EntityData::PrimedTnt(t) => Some(t),
            _ => None,
        }
    }

    pub fn as_tnt_mut(&mut self) -> Option<&mut TntData> {
        match &mut self.data {
            EntityData::PrimedTnt(t) => Some(t),
            _ => None,
        }
    }

    pub fn as_falling_block(&self) -> Option<&FallingBlockData> {
        match &self.data {
            EntityData::FallingBlock(f) => Some(f),
            _ => None,
        }
    }

    pub fn as_boat(&self) -> Option<&BoatData> {
        match &self.data {
            EntityData::Boat(b) => Some(b),
            _ => None,
        }
    }

    pub fn as_boat_mut(&mut self) -> Option<&mut BoatData> {
        match &mut self.data {
            EntityData::Boat(b) => Some(b),
            _ => None,
        }
    }

    pub fn as_player(&self) -> Option<&PlayerData> {
        match &self.data {
            EntityData::Player(p) => Some(p),
            _ => None,
        }
    }

    pub fn as_player_mut(&mut self) -> Option<&mut PlayerData> {
        match &mut self.data {
            EntityData::Player(p) => Some(p),
            _ => None,
        }
    }

    pub fn as_item_frame(&self) -> Option<&ItemFrameData> {
        match &self.data {
            EntityData::ItemFrame(f) => Some(f),
            _ => None,
        }
    }

    pub fn as_item_frame_mut(&mut self) -> Option<&mut ItemFrameData> {
        match &mut self.data {
            EntityData::ItemFrame(f) => Some(f),
            _ => None,
        }
    }

    /// Ignite a creeper (flint and steel): it starts swelling immediately.
    pub fn ignite_creeper(&mut self) -> bool {
        if self.kind != EntityKind::Creeper {
            return false;
        }
        if let EntityData::Mob(mob) = &mut self.data {
            mob.creeper_ignited = true;
            true
        } else {
            false
        }
    }
}

impl KnockbackTarget for Entity {
    fn position(&self) -> DVec3 {
        self.position
    }

    fn motion(&self) -> DVec3 {
        self.motion
    }

    fn set_motion(&mut self, motion: DVec3) {
        self.motion = motion;
    }
}

/// Wrap an angle in degrees to `[-180, 180)`.
pub fn wrap_degrees(angle: f32) -> f32 {
    let mut a = angle % 360.0;
    if a >= 180.0 {
        a -= 360.0;
    } else if a < -180.0 {
        a += 360.0;
    }
    a
}

/// Unit look vector for a 1.8.9 yaw/pitch pair.
///
/// Yaw 0 looks toward +Z, yaw 90 toward -X; positive pitch looks down.
pub fn look_vector(yaw: f32, pitch: f32) -> DVec3 {
    let yaw_r = (yaw as f64).to_radians();
    let pitch_r = (pitch as f64).to_radians();
    DVec3::new(
        -yaw_r.sin() * pitch_r.cos(),
        -pitch_r.sin(),
        yaw_r.cos() * pitch_r.cos(),
    )
}

/// Velocity for a projectile launched with the given rotation and speed.
pub fn velocity_from_rotation(yaw: f32, pitch: f32, speed: f64) -> DVec3 {
    look_vector(yaw, pitch) * speed
}

/// Direction an entity's horizontal facing points to (cardinal).
pub fn horizontal_facing(yaw: f32) -> Direction {
    let yaw = wrap_degrees(yaw);
    if (-45.0..45.0).contains(&yaw) {
        Direction::South
    } else if (45.0..135.0).contains(&yaw) {
        Direction::West
    } else if (-135.0..-45.0).contains(&yaw) {
        Direction::East
    } else {
        Direction::North
    }
}

/// Where damage came from, used for death messages and AI reactions.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DamageSource {
    Generic,
    Player { attacker: Option<EntityId> },
    Mob { attacker: EntityId },
    Arrow { owner: Option<EntityId> },
    Explosion { owner: Option<EntityId> },
    Fall,
    Fire,
    Drowning,
    Cactus,
    Void,
    Starve,
    Magic { owner: Option<EntityId> },
    Thorns { owner: Option<EntityId> },
}

impl DamageSource {
    /// Entity that caused this damage, if any.
    pub fn attacker(&self) -> Option<EntityId> {
        match *self {
            DamageSource::Player { attacker } => attacker,
            DamageSource::Mob { attacker } => Some(attacker),
            DamageSource::Arrow { owner } => owner,
            DamageSource::Explosion { owner } => owner,
            DamageSource::Magic { owner } | DamageSource::Thorns { owner } => owner,
            _ => None,
        }
    }

    pub fn is_projectile(&self) -> bool {
        matches!(self, DamageSource::Arrow { .. })
    }

    pub fn is_fire(&self) -> bool {
        matches!(self, DamageSource::Fire)
    }

    pub fn is_explosion(&self) -> bool {
        matches!(self, DamageSource::Explosion { .. })
    }

    pub fn is_unblockable(&self) -> bool {
        matches!(
            self,
            DamageSource::Void | DamageSource::Starve | DamageSource::Drowning
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_vector_matches_vanilla_yaw_conventions() {
        let north = look_vector(180.0, 0.0);
        assert!((north - DVec3::new(0.0, 0.0, -1.0)).length() < 1e-12);
        let south = look_vector(0.0, 0.0);
        assert!((south - DVec3::new(0.0, 0.0, 1.0)).length() < 1e-12);
        let west = look_vector(90.0, 0.0);
        assert!((west - DVec3::new(-1.0, 0.0, 0.0)).length() < 1e-12);
        let east = look_vector(-90.0, 0.0);
        assert!((east - DVec3::new(1.0, 0.0, 0.0)).length() < 1e-12);
        let down = look_vector(0.0, 90.0);
        assert!((down - DVec3::new(0.0, -1.0, 0.0)).length() < 1e-12);
        assert!((look_vector(37.0, 22.0).length() - 1.0).abs() < 1e-12);
        assert!(
            (velocity_from_rotation(0.0, 0.0, 1.6) - DVec3::new(0.0, 0.0, 1.6)).length() < 1e-12
        );
    }

    #[test]
    fn look_at_roundtrips_through_look_vector() {
        let mut e = Entity::new_mob(
            EntityId(1),
            EntityKind::Zombie,
            DVec3::new(0.5, 64.0, 0.5),
            0.0,
        );
        for target in [
            DVec3::new(10.5, 65.0, 3.5),
            DVec3::new(-4.0, 66.0, -9.0),
            DVec3::new(0.5, 100.0, 0.5),
            DVec3::new(3.5, 64.0, 0.5),
        ] {
            e.look_at(target);
            let eye = e.eye_position();
            let dir = look_vector(e.yaw, e.pitch);
            let desired = (target - eye).normalize();
            assert!(
                (dir - desired).length() < 1e-6,
                "dir={dir:?} desired={desired:?}"
            );
        }
    }

    #[test]
    fn horizontal_facing_uses_cardinal_sectors() {
        assert_eq!(horizontal_facing(0.0), Direction::South);
        assert_eq!(horizontal_facing(44.9), Direction::South);
        assert_eq!(horizontal_facing(45.0), Direction::West);
        assert_eq!(horizontal_facing(90.0), Direction::West);
        assert_eq!(horizontal_facing(180.0), Direction::North);
        assert_eq!(horizontal_facing(-90.0), Direction::East);
        assert_eq!(horizontal_facing(-179.0), Direction::North);
    }

    #[test]
    fn constructors_set_dimensions_and_payloads() {
        let item = Entity::new_item(
            EntityId(2),
            DVec3::new(0.0, 64.0, 0.0),
            ItemStack::new(264, 3, 0),
            DVec3::new(0.1, 0.2, 0.0),
            10,
        );
        assert_eq!(item.kind, EntityKind::Item);
        assert_eq!(item.width(), 0.25);
        assert_eq!(item.as_item().unwrap().stack.count, 3);
        assert_eq!(item.as_item().unwrap().pickup_delay, 10);
        assert_eq!(item.motion, DVec3::new(0.1, 0.2, 0.0));
        assert_eq!(item.health, 0.0);

        let zombie = Entity::new_mob(EntityId(3), EntityKind::Zombie, DVec3::ZERO, 90.0);
        assert_eq!(zombie.health, 20.0);
        assert_eq!(zombie.max_health, 20.0);
        assert_eq!(zombie.width(), 0.6);
        assert_eq!(zombie.height(), 1.95);
        assert_eq!(zombie.as_mob().unwrap().size, 4);
        assert_eq!(zombie.head_yaw, 90.0);

        let arrow = Entity::new_arrow(
            EntityId(4),
            Some(EntityId(3)),
            DVec3::ZERO,
            DVec3::new(0.0, 0.0, 1.6),
            2.0,
            ArrowPickup::Allowed,
        );
        assert_eq!(arrow.as_arrow().unwrap().owner, Some(EntityId(3)));
        assert_eq!(arrow.as_arrow().unwrap().pickup, ArrowPickup::Allowed);

        let tnt = Entity::new_primed_tnt(EntityId(5), DVec3::ZERO, 80, None);
        assert_eq!(tnt.as_tnt().unwrap().fuse, 80);

        let falling = Entity::new_falling_block(EntityId(6), DVec3::ZERO, BlockState::new(12, 0));
        assert_eq!(falling.as_falling_block().unwrap().state.id(), 12);

        let boat = Entity::new_boat(EntityId(7), DVec3::ZERO, 45.0);
        assert_eq!((boat.width(), boat.height()), (1.5, 0.6));

        let cart = Entity::new_minecart(EntityId(8), MinecartKind::Chest, DVec3::ZERO);
        assert_eq!(cart.kind, EntityKind::MinecartChest);
        assert_eq!(MinecartKind::Tnt.network_id(), 44);
        for variant in [
            MinecartKind::Rideable,
            MinecartKind::Chest,
            MinecartKind::Furnace,
            MinecartKind::Tnt,
            MinecartKind::Hopper,
            MinecartKind::Spawner,
            MinecartKind::CommandBlock,
        ] {
            assert_eq!(variant.kind().network_id(), Some(variant.network_id()));
        }
    }

    #[test]
    fn metadata_snapshot_includes_base_and_kind_fields() {
        let mut player = Entity::new_player(
            EntityId(1),
            Uuid::from_u128(7),
            "Steve",
            DVec3::new(0.0, 64.0, 0.0),
            0.0,
            0.0,
        );
        player.sneaking = true;
        player.fire_ticks = 5;
        player.health = 13.5;
        player.custom_name = Some("Hero".into());
        player.custom_name_visible = true;
        player.air_ticks = 220;
        let meta = player.build_metadata();
        assert_eq!(
            meta.get_byte(INDEX_FLAGS),
            Some((FLAG_ON_FIRE | FLAG_SNEAKING) as i8)
        );
        assert_eq!(meta.get_short(INDEX_AIR), Some(220));
        assert_eq!(meta.get_str(INDEX_CUSTOM_NAME), Some("Hero"));
        assert_eq!(meta.get_byte(INDEX_NAME_VISIBLE), Some(1));
        assert_eq!(meta.get_float(INDEX_HEALTH), Some(13.5));
        assert_eq!(meta.get_byte(INDEX_SILENT), Some(0));

        let mut creeper = Entity::new_mob(EntityId(2), EntityKind::Creeper, DVec3::ZERO, 0.0);
        {
            let mob = creeper.as_mob_mut().unwrap();
            mob.creeper_fuse = 12;
            mob.creeper_state = 1;
        }
        let meta = creeper.build_metadata();
        assert_eq!(meta.get_byte(INDEX_CREEPER_STATE), Some(12));
        assert_eq!(meta.get_byte(INDEX_CREEPER_POWERED), Some(0));
        assert_eq!(meta.get_byte(INDEX_CREEPER_IGNITED), Some(0));
        assert!(creeper.ignite_creeper());
        assert_eq!(
            creeper.build_metadata().get_byte(INDEX_CREEPER_IGNITED),
            Some(1)
        );
        assert!(
            !Entity::new_mob(EntityId(3), EntityKind::Zombie, DVec3::ZERO, 0.0).ignite_creeper()
        );

        let mut zombie = Entity::new_mob(EntityId(4), EntityKind::Zombie, DVec3::ZERO, 0.0);
        zombie.as_mob_mut().unwrap().baby = true;
        let meta = zombie.build_metadata();
        assert_eq!(meta.get_byte(INDEX_ZOMBIE_BABY), Some(1));
        assert_eq!(meta.get_byte(INDEX_ZOMBIE_VILLAGER), Some(0));
        assert_eq!(meta.get_byte(INDEX_ZOMBIE_CONVERTING), Some(0));

        let mut slime = Entity::new_mob(EntityId(5), EntityKind::Slime, DVec3::ZERO, 0.0);
        slime.as_mob_mut().unwrap().size = 2;
        assert_eq!(slime.build_metadata().get_byte(INDEX_SLIME_SIZE), Some(2));
        let skeleton = Entity::new_mob(EntityId(6), EntityKind::Skeleton, DVec3::ZERO, 0.0);
        assert_eq!(
            skeleton.build_metadata().get_byte(INDEX_SKELETON_TYPE),
            Some(0)
        );
        let bat = Entity::new_mob(EntityId(7), EntityKind::Bat, DVec3::ZERO, 0.0);
        assert_eq!(bat.build_metadata().get_byte(INDEX_BAT_HANGING), Some(0));
        // Fire immune entities never show the on-fire flag.
        let mut blaze = Entity::new_mob(EntityId(8), EntityKind::Blaze, DVec3::ZERO, 0.0);
        blaze.fire_ticks = 20;
        assert_eq!(blaze.build_metadata().get_byte(INDEX_FLAGS), Some(0));
    }

    #[test]
    fn hurt_immunity_and_liveness() {
        let mut zombie = Entity::new_mob(EntityId(1), EntityKind::Zombie, DVec3::ZERO, 0.0);
        assert!(zombie.is_alive());
        assert!(zombie.can_be_hurt());
        zombie.mark_hurt();
        assert_eq!(zombie.hurt_time, 20);
        assert!(zombie.is_hurt());
        assert!(!zombie.can_be_hurt());
        zombie.hurt_time = 10;
        assert!(zombie.can_be_hurt());
        assert!(!zombie.is_hurt());
        zombie.health = 0.0;
        assert!(!zombie.is_alive());
        // Non-living entities have no health requirement.
        let arrow = Entity::new_arrow(
            EntityId(2),
            None,
            DVec3::ZERO,
            DVec3::ZERO,
            2.0,
            ArrowPickup::Allowed,
        );
        assert!(arrow.is_alive());
    }
}
