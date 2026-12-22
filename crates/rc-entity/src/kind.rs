//! Entity kinds, 1.8.9 network type ids and per-kind base properties.
//!
//! The numeric type ids and names match the 1.8.9 `EntityList` registry
//! (protocol 47 spawn packets). `Player` has no network type id because
//! players are spawned with `named_entity_spawn` instead of `spawn_entity`.

/// Every entity kind known to Minecraft Java Edition 1.8.9.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum EntityKind {
    Player,
    Item,
    XpOrb,
    ThrownEgg,
    LeashKnot,
    Painting,
    Arrow,
    Snowball,
    Fireball,
    SmallFireball,
    ThrownEnderpearl,
    EyeOfEnderSignal,
    ThrownPotion,
    ThrownExpBottle,
    ItemFrame,
    WitherSkull,
    PrimedTnt,
    FallingSand,
    FireworksRocket,
    ArmorStand,
    MinecartRideable,
    Boat,
    MinecartChest,
    MinecartFurnace,
    MinecartTnt,
    MinecartHopper,
    MinecartSpawner,
    MinecartCommandBlock,
    Mob,
    Monster,
    Creeper,
    Skeleton,
    Spider,
    Giant,
    Zombie,
    Slime,
    Ghast,
    PigZombie,
    Enderman,
    CaveSpider,
    Silverfish,
    Blaze,
    LavaSlime,
    EnderDragon,
    WitherBoss,
    Bat,
    Witch,
    Endermite,
    Guardian,
    Pig,
    Sheep,
    Cow,
    Chicken,
    Squid,
    Wolf,
    MushroomCow,
    SnowMan,
    Ozelot,
    VillagerGolem,
    EntityHorse,
    Rabbit,
    Villager,
    EnderCrystal,
}

/// Coarse behaviour class used by the tick loop and AI.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EntityClass {
    Player,
    Hostile,
    Passive,
    Ambient,
    Item,
    Experience,
    Projectile,
    Tnt,
    FallingBlock,
    Boat,
    Minecart,
    Hanging,
    ArmorStand,
    Other,
}

/// Static properties for one entity kind.
#[derive(Clone, Copy, Debug)]
pub struct EntityDef {
    pub kind: EntityKind,
    /// Protocol 47 spawn-entity type id, or -1 for kinds that are not sent
    /// with `spawn_entity` (players).
    pub network_id: i32,
    /// Registry name as used by 1.8.9 (`Creeper`, `EntityHorse`, ...).
    pub name: &'static str,
    pub class: EntityClass,
    pub width: f64,
    pub height: f64,
    pub eye_height: f64,
    /// Maximum health for living entities, 0.0 for non-living entities.
    pub max_health: f32,
    /// Melee attack damage in half-hearts; 0.0 when the mob has no melee.
    pub attack_damage: f32,
    /// Target search range in blocks.
    pub follow_range: f64,
    /// Vanilla movement speed attribute.
    pub speed: f64,
    /// Experience dropped on death, inclusive range. `(0, 0)` means none.
    pub xp: (u8, u8),
    /// True for entities that cannot burn (nether mobs, wither, etc.).
    pub fire_immune: bool,
}

macro_rules! def {
    ($kind:ident, $id:expr, $name:expr, $class:ident, $w:expr, $h:expr, $eye:expr, $hp:expr, $dmg:expr, $follow:expr, $speed:expr, $xp:expr, $fire:expr) => {
        EntityDef {
            kind: EntityKind::$kind,
            network_id: $id,
            name: $name,
            class: EntityClass::$class,
            width: $w,
            height: $h,
            eye_height: $eye,
            max_health: $hp,
            attack_damage: $dmg,
            follow_range: $follow,
            speed: $speed,
            xp: $xp,
            fire_immune: $fire,
        }
    };
}

// Hostile experience drop range is 5..=9 (5 + random 0..3 in vanilla).
const HOSTILE_XP: (u8, u8) = (5, 9);
const ANIMAL_XP: (u8, u8) = (1, 3);

/// Table in `EntityKind` declaration order; checked by a unit test.
static DEFS: [EntityDef; 63] = [
    def!(
        Player,
        -1,
        "Player",
        Player,
        0.6,
        1.8,
        1.62,
        20.0,
        0.0,
        0.0,
        0.1,
        (0, 0),
        false
    ),
    def!(
        Item,
        1,
        "Item",
        Item,
        0.25,
        0.25,
        0.2125,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        XpOrb,
        2,
        "XPOrb",
        Experience,
        0.25,
        0.25,
        0.2125,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        ThrownEgg,
        7,
        "ThrownEgg",
        Projectile,
        0.25,
        0.25,
        0.2125,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        LeashKnot,
        8,
        "LeashKnot",
        Hanging,
        0.375,
        0.5,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        Painting,
        9,
        "Painting",
        Hanging,
        0.5,
        0.5,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        Arrow,
        10,
        "Arrow",
        Projectile,
        0.5,
        0.5,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        Snowball,
        11,
        "Snowball",
        Projectile,
        0.25,
        0.25,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        Fireball,
        12,
        "Fireball",
        Projectile,
        1.0,
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        true
    ),
    def!(
        SmallFireball,
        13,
        "SmallFireball",
        Projectile,
        0.3125,
        0.3125,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        true
    ),
    def!(
        ThrownEnderpearl,
        14,
        "ThrownEnderpearl",
        Projectile,
        0.25,
        0.25,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        EyeOfEnderSignal,
        15,
        "EyeOfEnderSignal",
        Projectile,
        0.25,
        0.25,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        ThrownPotion,
        16,
        "ThrownPotion",
        Projectile,
        0.25,
        0.25,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        ThrownExpBottle,
        17,
        "ThrownExpBottle",
        Projectile,
        0.25,
        0.25,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        ItemFrame,
        18,
        "ItemFrame",
        Hanging,
        0.5,
        0.5,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        WitherSkull,
        19,
        "WitherSkull",
        Projectile,
        0.3125,
        0.3125,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        true
    ),
    def!(
        PrimedTnt,
        20,
        "PrimedTnt",
        Tnt,
        0.98,
        0.98,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        FallingSand,
        21,
        "FallingSand",
        FallingBlock,
        0.98,
        0.98,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        FireworksRocket,
        22,
        "FireworksRocketEntity",
        Projectile,
        0.25,
        0.25,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        ArmorStand,
        30,
        "ArmorStand",
        ArmorStand,
        0.5,
        1.975,
        1.7775,
        20.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        MinecartRideable,
        40,
        "MinecartRideable",
        Minecart,
        0.98,
        0.7,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        Boat,
        41,
        "Boat",
        Boat,
        1.5,
        0.6,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        MinecartChest,
        42,
        "MinecartChest",
        Minecart,
        0.98,
        0.7,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        MinecartFurnace,
        43,
        "MinecartFurnace",
        Minecart,
        0.98,
        0.7,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        MinecartTnt,
        44,
        "MinecartTNT",
        Minecart,
        0.98,
        0.7,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        MinecartHopper,
        45,
        "MinecartHopper",
        Minecart,
        0.98,
        0.7,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        MinecartSpawner,
        46,
        "MinecartSpawner",
        Minecart,
        0.98,
        0.7,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(
        MinecartCommandBlock,
        47,
        "MinecartCommandBlock",
        Minecart,
        0.98,
        0.7,
        0.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        false
    ),
    def!(Mob, 48, "Mob", Hostile, 0.6, 1.95, 1.74, 20.0, 2.0, 16.0, 0.25, HOSTILE_XP, false),
    def!(
        Monster, 49, "Monster", Hostile, 0.6, 1.95, 1.74, 20.0, 2.0, 16.0, 0.25, HOSTILE_XP, false
    ),
    def!(Creeper, 50, "Creeper", Hostile, 0.6, 1.7, 1.53, 20.0, 0.0, 16.0, 0.25, HOSTILE_XP, false),
    def!(
        Skeleton, 51, "Skeleton", Hostile, 0.6, 1.99, 1.74, 20.0, 4.0, 16.0, 0.25, HOSTILE_XP,
        false
    ),
    def!(Spider, 52, "Spider", Hostile, 1.4, 0.9, 0.65, 16.0, 2.0, 16.0, 0.3, HOSTILE_XP, false),
    def!(Giant, 53, "Giant", Hostile, 3.6, 10.8, 9.72, 100.0, 0.0, 16.0, 0.5, HOSTILE_XP, false),
    def!(Zombie, 54, "Zombie", Hostile, 0.6, 1.95, 1.74, 20.0, 3.0, 35.0, 0.23, HOSTILE_XP, false),
    def!(Slime, 55, "Slime", Hostile, 2.04, 2.04, 1.76, 16.0, 2.0, 16.0, 0.2, HOSTILE_XP, false),
    def!(Ghast, 56, "Ghast", Hostile, 4.0, 4.0, 3.6, 10.0, 0.0, 64.0, 0.2, HOSTILE_XP, true),
    def!(
        PigZombie,
        57,
        "PigZombie",
        Hostile,
        0.6,
        1.95,
        1.74,
        20.0,
        5.0,
        16.0,
        0.23,
        HOSTILE_XP,
        true
    ),
    def!(
        Enderman, 58, "Enderman", Hostile, 0.6, 2.9, 2.55, 40.0, 7.0, 16.0, 0.3, HOSTILE_XP, false
    ),
    def!(
        CaveSpider,
        59,
        "CaveSpider",
        Hostile,
        0.7,
        0.5,
        0.45,
        12.0,
        2.0,
        16.0,
        0.3,
        HOSTILE_XP,
        false
    ),
    def!(
        Silverfish,
        60,
        "Silverfish",
        Hostile,
        0.4,
        0.3,
        0.2,
        8.0,
        1.0,
        16.0,
        0.25,
        HOSTILE_XP,
        false
    ),
    def!(Blaze, 61, "Blaze", Hostile, 0.6, 1.8, 1.62, 20.0, 0.0, 48.0, 0.23, HOSTILE_XP, true),
    def!(
        LavaSlime,
        62,
        "LavaSlime",
        Hostile,
        0.52,
        0.52,
        0.45,
        16.0,
        4.0,
        16.0,
        0.2,
        HOSTILE_XP,
        true
    ),
    def!(
        EnderDragon,
        63,
        "EnderDragon",
        Hostile,
        16.0,
        8.0,
        6.5,
        200.0,
        0.0,
        64.0,
        0.1,
        (0, 0),
        true
    ),
    def!(
        WitherBoss,
        64,
        "WitherBoss",
        Hostile,
        0.9,
        3.5,
        3.15,
        300.0,
        0.0,
        64.0,
        0.6,
        (0, 0),
        true
    ),
    def!(
        Bat,
        65,
        "Bat",
        Ambient,
        0.5,
        0.9,
        0.8,
        6.0,
        0.0,
        16.0,
        0.2,
        (0, 0),
        false
    ),
    def!(Witch, 66, "Witch", Hostile, 0.6, 1.95, 1.74, 26.0, 0.0, 16.0, 0.25, HOSTILE_XP, false),
    def!(
        Endermite,
        67,
        "Endermite",
        Hostile,
        0.4,
        0.3,
        0.2,
        8.0,
        2.0,
        16.0,
        0.25,
        HOSTILE_XP,
        false
    ),
    def!(
        Guardian, 68, "Guardian", Hostile, 0.85, 0.85, 0.8, 30.0, 0.0, 16.0, 0.2, HOSTILE_XP, true
    ),
    def!(Pig, 90, "Pig", Passive, 0.9, 0.9, 0.8, 10.0, 0.0, 16.0, 0.25, ANIMAL_XP, false),
    def!(Sheep, 91, "Sheep", Passive, 0.9, 1.3, 1.2, 8.0, 0.0, 16.0, 0.23, ANIMAL_XP, false),
    def!(Cow, 92, "Cow", Passive, 0.9, 1.4, 1.3, 10.0, 0.0, 16.0, 0.2, ANIMAL_XP, false),
    def!(Chicken, 93, "Chicken", Passive, 0.4, 0.7, 0.64, 4.0, 0.0, 16.0, 0.25, ANIMAL_XP, false),
    def!(Squid, 94, "Squid", Passive, 0.95, 0.95, 0.9, 10.0, 0.0, 16.0, 0.2, ANIMAL_XP, false),
    def!(
        Wolf,
        95,
        "Wolf",
        Passive,
        0.6,
        0.85,
        0.7,
        8.0,
        2.0,
        16.0,
        0.3,
        (1, 3),
        false
    ),
    def!(
        MushroomCow,
        96,
        "MushroomCow",
        Passive,
        0.9,
        1.4,
        1.3,
        10.0,
        0.0,
        16.0,
        0.25,
        ANIMAL_XP,
        false
    ),
    def!(
        SnowMan,
        97,
        "SnowMan",
        Passive,
        0.7,
        1.9,
        1.8,
        4.0,
        0.0,
        16.0,
        0.2,
        (0, 0),
        false
    ),
    def!(
        Ozelot,
        98,
        "Ozelot",
        Passive,
        0.6,
        0.7,
        0.6,
        10.0,
        3.0,
        16.0,
        0.3,
        (1, 3),
        false
    ),
    def!(
        VillagerGolem,
        99,
        "VillagerGolem",
        Passive,
        1.4,
        2.9,
        2.62,
        100.0,
        7.0,
        16.0,
        0.25,
        (0, 0),
        false
    ),
    def!(
        EntityHorse,
        100,
        "EntityHorse",
        Passive,
        1.4,
        1.6,
        1.52,
        22.0,
        0.0,
        16.0,
        0.2,
        (1, 3),
        false
    ),
    def!(
        Rabbit,
        101,
        "Rabbit",
        Passive,
        0.4,
        0.7,
        0.6,
        3.0,
        0.0,
        16.0,
        0.3,
        (1, 3),
        false
    ),
    def!(
        Villager,
        120,
        "Villager",
        Passive,
        0.6,
        1.95,
        1.62,
        20.0,
        0.0,
        16.0,
        0.5,
        (0, 0),
        false
    ),
    def!(
        EnderCrystal,
        200,
        "EnderCrystal",
        Other,
        2.0,
        2.0,
        1.0,
        0.0,
        0.0,
        0.0,
        0.0,
        (0, 0),
        true
    ),
];

impl EntityKind {
    /// All kinds in registry order.
    pub const fn all() -> &'static [EntityDef] {
        &DEFS
    }

    /// Static definition for this kind.
    #[inline]
    pub fn def(self) -> &'static EntityDef {
        &DEFS[self as usize]
    }

    /// Look up a kind from a protocol 47 spawn-entity type id.
    pub fn from_network_id(id: i32) -> Option<EntityKind> {
        DEFS.iter().find(|d| d.network_id == id).map(|d| d.kind)
    }

    /// Network id used in `spawn_entity`, or `None` for players.
    #[inline]
    pub fn network_id(self) -> Option<i32> {
        let id = self.def().network_id;
        if id >= 0 {
            Some(id)
        } else {
            None
        }
    }

    #[inline]
    pub fn name(self) -> &'static str {
        self.def().name
    }

    #[inline]
    pub fn class(self) -> EntityClass {
        self.def().class
    }

    #[inline]
    pub fn is_player(self) -> bool {
        self == EntityKind::Player
    }

    /// Living entities have health and can be damaged.
    pub fn is_living(self) -> bool {
        match self {
            EntityKind::Player | EntityKind::ArmorStand => true,
            EntityKind::EnderCrystal => false,
            k => k.def().network_id >= 48 && k.def().network_id != 200 && k.def().max_health > 0.0,
        }
    }

    pub fn is_mob(self) -> bool {
        self.is_living() && !matches!(self, EntityKind::Player | EntityKind::ArmorStand)
    }

    pub fn is_hostile(self) -> bool {
        matches!(self.class(), EntityClass::Hostile)
    }

    pub fn is_passive(self) -> bool {
        matches!(self.class(), EntityClass::Passive)
    }

    pub fn is_ambient(self) -> bool {
        matches!(self.class(), EntityClass::Ambient)
    }

    pub fn is_projectile(self) -> bool {
        matches!(self.class(), EntityClass::Projectile)
    }

    pub fn is_item(self) -> bool {
        self == EntityKind::Item
    }

    pub fn is_xp_orb(self) -> bool {
        self == EntityKind::XpOrb
    }

    pub fn is_minecart(self) -> bool {
        matches!(self.class(), EntityClass::Minecart)
    }

    /// True when the mob uses the bow AI (skeleton).
    pub fn is_ranged(self) -> bool {
        self == EntityKind::Skeleton
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defs_table_matches_enum_order_and_unique_ids() {
        assert_eq!(DEFS.len(), 63);
        for (i, def) in DEFS.iter().enumerate() {
            assert_eq!(def.kind as usize, i, "table order mismatch at {i}");
        }
        let mut ids: Vec<i32> = DEFS
            .iter()
            .filter(|d| d.network_id >= 0)
            .map(|d| d.network_id)
            .collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "duplicate network ids");
    }

    #[test]
    fn known_1_8_9_network_ids() {
        let expected = [
            (1, EntityKind::Item),
            (2, EntityKind::XpOrb),
            (9, EntityKind::Painting),
            (10, EntityKind::Arrow),
            (18, EntityKind::ItemFrame),
            (20, EntityKind::PrimedTnt),
            (21, EntityKind::FallingSand),
            (30, EntityKind::ArmorStand),
            (40, EntityKind::MinecartRideable),
            (41, EntityKind::Boat),
            (42, EntityKind::MinecartChest),
            (47, EntityKind::MinecartCommandBlock),
            (50, EntityKind::Creeper),
            (51, EntityKind::Skeleton),
            (52, EntityKind::Spider),
            (54, EntityKind::Zombie),
            (55, EntityKind::Slime),
            (57, EntityKind::PigZombie),
            (58, EntityKind::Enderman),
            (62, EntityKind::LavaSlime),
            (65, EntityKind::Bat),
            (68, EntityKind::Guardian),
            (90, EntityKind::Pig),
            (91, EntityKind::Sheep),
            (92, EntityKind::Cow),
            (93, EntityKind::Chicken),
            (95, EntityKind::Wolf),
            (100, EntityKind::EntityHorse),
            (101, EntityKind::Rabbit),
            (120, EntityKind::Villager),
            (200, EntityKind::EnderCrystal),
        ];
        for (id, kind) in expected {
            assert_eq!(EntityKind::from_network_id(id), Some(kind), "id {id}");
            assert_eq!(kind.network_id(), Some(id));
            assert_eq!(kind.name(), kind.def().name);
        }
        assert_eq!(EntityKind::Player.network_id(), None);
        assert_eq!(EntityKind::from_network_id(0), None);
        assert_eq!(EntityKind::from_network_id(999), None);
    }

    #[test]
    fn every_network_kind_roundtrips() {
        for def in EntityKind::all() {
            if def.network_id >= 0 {
                assert_eq!(EntityKind::from_network_id(def.network_id), Some(def.kind));
            }
        }
    }

    #[test]
    fn classes_and_flags_are_consistent() {
        assert!(EntityKind::Creeper.is_hostile());
        assert!(EntityKind::Creeper.is_mob());
        assert!(EntityKind::Zombie.is_living());
        assert!(EntityKind::Cow.is_passive());
        assert!(EntityKind::Bat.is_ambient());
        assert!(EntityKind::Arrow.is_projectile());
        assert!(EntityKind::Item.is_item());
        assert!(EntityKind::XpOrb.is_xp_orb());
        assert!(!EntityKind::Boat.is_mob());
        assert!(EntityKind::MinecartTnt.is_minecart());
        assert!(!EntityKind::EnderCrystal.is_living());
        assert!(!EntityKind::Painting.is_living());
        assert!(EntityKind::Player.is_living());
        assert!(!EntityKind::Player.is_mob());
        assert!(EntityKind::Skeleton.is_ranged());
        assert!(!EntityKind::Zombie.def().fire_immune);
        assert!(EntityKind::PigZombie.def().fire_immune);
    }

    #[test]
    fn key_dimensions_and_combat_stats() {
        let creeper = EntityKind::Creeper.def();
        assert_eq!((creeper.width, creeper.height), (0.6, 1.7));
        assert_eq!(creeper.max_health, 20.0);
        assert_eq!(creeper.speed, 0.25);
        assert_eq!(creeper.follow_range, 16.0);

        let zombie = EntityKind::Zombie.def();
        assert_eq!(zombie.max_health, 20.0);
        assert_eq!(zombie.attack_damage, 3.0);
        assert_eq!(zombie.speed, 0.23);
        assert_eq!(zombie.follow_range, 35.0);

        let skeleton = EntityKind::Skeleton.def();
        assert_eq!(skeleton.speed, 0.25);
        assert_eq!(skeleton.attack_damage, 4.0);

        let boat = EntityKind::Boat.def();
        assert_eq!((boat.width, boat.height), (1.5, 0.6));
        assert_eq!(EntityKind::PrimedTnt.def().width, 0.98);
        assert_eq!(EntityKind::Player.def().height, 1.8);
        assert_eq!(EntityKind::Player.def().eye_height, 1.62);
        assert_eq!(EntityKind::Item.def().width, 0.25);
    }
}
