//! Status effects, potions, attribute modifiers and food/hunger basics.

use crate::item::ItemStack;
use rc_core::item_registry;
use rc_core::Difficulty;

pub const SPEED: u8 = 1;
pub const SLOWNESS: u8 = 2;
pub const HASTE: u8 = 3;
pub const MINING_FATIGUE: u8 = 4;
pub const STRENGTH: u8 = 5;
pub const INSTANT_HEALTH: u8 = 6;
pub const INSTANT_DAMAGE: u8 = 7;
pub const JUMP_BOOST: u8 = 8;
pub const NAUSEA: u8 = 9;
pub const REGENERATION: u8 = 10;
pub const RESISTANCE: u8 = 11;
pub const FIRE_RESISTANCE: u8 = 12;
pub const WATER_BREATHING: u8 = 13;
pub const INVISIBILITY: u8 = 14;
pub const BLINDNESS: u8 = 15;
pub const NIGHT_VISION: u8 = 16;
pub const HUNGER: u8 = 17;
pub const WEAKNESS: u8 = 18;
pub const POISON: u8 = 19;
pub const WITHER: u8 = 20;
pub const HEALTH_BOOST: u8 = 21;
pub const ABSORPTION: u8 = 22;
pub const SATURATION: u8 = 23;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PotionDef {
    pub id: u8,
    pub name: &'static str,
    pub display_name: &'static str,
    pub bad: bool,
    pub instant: bool,
    pub color: u32,
}

macro_rules! potion {
    ($id:expr, $name:expr, $display:expr, $bad:expr, $instant:expr, $color:expr) => {
        PotionDef {
            id: $id,
            name: $name,
            display_name: $display,
            bad: $bad,
            instant: $instant,
            color: $color,
        }
    };
}

/// All 23 status effects that exist in 1.8.9 (ids 1..=23).
pub const POTIONS: &[PotionDef] = &[
    potion!(1, "speed", "Speed", false, false, 0x7cafc6),
    potion!(2, "slowness", "Slowness", true, false, 0x5a6c81),
    potion!(3, "haste", "Haste", false, false, 0xd9c043),
    potion!(4, "mining_fatigue", "Mining Fatigue", true, false, 0x4a4217),
    potion!(5, "strength", "Strength", false, false, 0x932423),
    potion!(6, "instant_health", "Instant Health", false, true, 0xf82423),
    potion!(7, "instant_damage", "Instant Damage", true, true, 0x430a09),
    potion!(8, "jump_boost", "Jump Boost", false, false, 0x22ff4c),
    potion!(9, "nausea", "Nausea", true, false, 0x551d4a),
    potion!(10, "regeneration", "Regeneration", false, false, 0xcd5cab),
    potion!(11, "resistance", "Resistance", false, false, 0x99453a),
    potion!(
        12,
        "fire_resistance",
        "Fire Resistance",
        false,
        false,
        0xe49a3a
    ),
    potion!(
        13,
        "water_breathing",
        "Water Breathing",
        false,
        false,
        0x2e5299
    ),
    potion!(14, "invisibility", "Invisibility", false, false, 0x7f8392),
    potion!(15, "blindness", "Blindness", true, false, 0x1f1f23),
    potion!(16, "night_vision", "Night Vision", false, false, 0x1f1fa1),
    potion!(17, "hunger", "Hunger", true, false, 0x587653),
    potion!(18, "weakness", "Weakness", true, false, 0x484d48),
    potion!(19, "poison", "Poison", true, false, 0x4e9331),
    potion!(20, "wither", "Wither", true, false, 0x352a27),
    potion!(21, "health_boost", "Health Boost", false, false, 0xf87d23),
    potion!(22, "absorption", "Absorption", false, false, 0x2552a5),
    potion!(23, "saturation", "Saturation", false, true, 0xf82423),
];

pub fn potion_def(id: u8) -> Option<&'static PotionDef> {
    POTIONS.iter().find(|p| p.id == id)
}

pub fn potion_by_name(name: &str) -> Option<&'static PotionDef> {
    POTIONS.iter().find(|p| p.name == name)
}

/// One active status effect. `amplifier` 0 means level I.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveEffect {
    pub id: u8,
    pub amplifier: u8,
    /// Remaining duration in game ticks. 0 only for instant effects.
    pub duration: i32,
    pub ambient: bool,
    pub show_particles: bool,
}

impl ActiveEffect {
    pub fn new(id: u8, duration: i32, amplifier: u8) -> Self {
        Self {
            id,
            amplifier,
            duration,
            ambient: false,
            show_particles: true,
        }
    }

    pub fn level(&self) -> u8 {
        self.amplifier + 1
    }
}

/// Mutable vitals of an entity affected by potions.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectTarget {
    pub health: f32,
    /// Maximum health without the Health Boost effect.
    pub base_max_health: f32,
    pub absorption: f32,
    pub food_level: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub is_undead: bool,
}

impl Default for EffectTarget {
    fn default() -> Self {
        Self {
            health: 20.0,
            base_max_health: 20.0,
            absorption: 0.0,
            food_level: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            is_undead: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum EffectEvent {
    Healed(f32),
    /// Magic damage (poison, wither, instant damage). The caller may route it
    /// through combat so armor/protection and death handling stay authoritative.
    MagicDamage(f32),
    Exhaustion(f32),
    Expired(u8),
}

/// Active effects on one entity.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EffectManager {
    pub active: Vec<ActiveEffect>,
}

impl EffectManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn has(&self, id: u8) -> bool {
        self.active.iter().any(|e| e.id == id)
    }

    pub fn get(&self, id: u8) -> Option<&ActiveEffect> {
        self.active.iter().find(|e| e.id == id)
    }

    pub fn amplifier(&self, id: u8) -> Option<u8> {
        self.get(id).map(|e| e.amplifier)
    }

    pub fn duration(&self, id: u8) -> i32 {
        self.get(id).map_or(0, |e| e.duration)
    }

    /// Extra maximum health from Health Boost (4 HP = 2 hearts per level).
    pub fn health_boost_bonus(&self) -> f32 {
        self.amplifier(HEALTH_BOOST)
            .map_or(0.0, |amp| 4.0 * (amp as f32 + 1.0))
    }

    /// Total max health for `target` including Health Boost.
    pub fn max_health(&self, target: &EffectTarget) -> f32 {
        target.base_max_health + self.health_boost_bonus()
    }

    /// Apply an effect. Instant effects resolve immediately and are not stored.
    /// Re-applying the same effect merges levels and durations like vanilla.
    pub fn apply(&mut self, effect: ActiveEffect, target: &mut EffectTarget) -> Vec<EffectEvent> {
        let mut events = Vec::new();
        if potion_def(effect.id).is_none() {
            return events;
        }
        let max_hp = self.max_health(target);
        if effect.id == INSTANT_HEALTH {
            let amount = (4u32 << effect.amplifier.min(20)) as f32;
            if target.is_undead {
                let dmg = (6u32 << effect.amplifier.min(20)) as f32;
                target.health = (target.health - dmg).max(0.0);
                events.push(EffectEvent::MagicDamage(dmg));
            } else if target.health > 0.0 {
                let before = target.health;
                target.health = (target.health + amount).min(max_hp);
                events.push(EffectEvent::Healed(target.health - before));
            }
            return events;
        }
        if effect.id == INSTANT_DAMAGE {
            let amount = (6u32 << effect.amplifier.min(20)) as f32;
            if target.is_undead {
                let heal = (4u32 << effect.amplifier.min(20)) as f32;
                let before = target.health;
                target.health = (target.health + heal).min(max_hp);
                events.push(EffectEvent::Healed(target.health - before));
            } else {
                target.health = (target.health - amount).max(0.0);
                events.push(EffectEvent::MagicDamage(amount));
            }
            return events;
        }
        if effect.id == SATURATION {
            let amount = effect.amplifier + 1;
            FoodStats {
                food_level: target.food_level,
                saturation: target.saturation,
                exhaustion: target.exhaustion,
                ..FoodStats::default()
            }
            .apply_to(target, amount as i32, 1.0);
            return events;
        }
        if effect.duration <= 0 {
            return events;
        }

        let old_absorption = self
            .get(ABSORPTION)
            .map_or(0.0, |e| 4.0 * (e.amplifier as f32 + 1.0));

        if let Some(existing) = self.active.iter_mut().find(|e| e.id == effect.id) {
            if effect.amplifier > existing.amplifier {
                existing.amplifier = effect.amplifier;
                existing.duration = effect.duration;
            } else if effect.amplifier == existing.amplifier {
                existing.duration = existing.duration.max(effect.duration);
            } else if effect.duration > existing.duration {
                // Hidden-effect approximation: a weaker, longer effect keeps
                // the stronger amplifier but extends the remaining time.
                existing.duration = effect.duration;
            }
            existing.show_particles |= effect.show_particles;
            existing.ambient |= effect.ambient;
        } else {
            self.active.push(effect);
        }

        if self.has(ABSORPTION) {
            let new_absorption = self
                .get(ABSORPTION)
                .map_or(0.0, |e| 4.0 * (e.amplifier as f32 + 1.0));
            target.absorption = (target.absorption - old_absorption + new_absorption).max(0.0);
        }
        // Health Boost only raises the cap; current health is not healed.
        // Clamp in case base health was above the cap for other reasons.
        target.health = target.health.min(self.max_health(target));
        events
    }

    /// Apply a potion's effect by id. Instant effects resolve immediately.
    pub fn apply_id(
        &mut self,
        id: u8,
        duration: i32,
        amplifier: u8,
        target: &mut EffectTarget,
    ) -> Vec<EffectEvent> {
        self.apply(ActiveEffect::new(id, duration, amplifier), target)
    }

    /// Remove an effect, undoing Absorption and clamping health if Health
    /// Boost ends.
    pub fn remove(&mut self, id: u8, target: &mut EffectTarget) -> bool {
        let Some(index) = self.active.iter().position(|e| e.id == id) else {
            return false;
        };
        let removed = self.active.remove(index);
        self.after_removed(&removed, target);
        true
    }

    fn after_removed(&self, removed: &ActiveEffect, target: &mut EffectTarget) {
        if removed.id == ABSORPTION {
            let bonus = 4.0 * (removed.amplifier as f32 + 1.0);
            target.absorption = (target.absorption - bonus).max(0.0);
        }
        if removed.id == HEALTH_BOOST {
            target.health = target.health.min(self.max_health(target));
        }
    }

    pub fn clear(&mut self, target: &mut EffectTarget) {
        let old = std::mem::take(&mut self.active);
        for effect in old {
            self.after_removed(&effect, target);
        }
    }

    /// Advance every effect by one game tick.
    ///
    /// Vanilla applies periodic effects before decrementing duration, so a
    /// Regeneration effect with duration 900 heals at durations 900, 850, ...,
    /// 50 (18 times, 18 HP total).
    pub fn tick(&mut self, target: &mut EffectTarget) -> Vec<EffectEvent> {
        let mut events = Vec::new();
        let max_before = self.max_health(target);
        let mut expired = Vec::new();
        for effect in self.active.iter_mut() {
            if effect.duration > 0 {
                if is_ready(effect.id, effect.duration, effect.amplifier) {
                    perform_periodic(effect, target, max_before, &mut events);
                }
                effect.duration -= 1;
            }
            if effect.duration <= 0 {
                expired.push(effect.clone());
            }
        }
        if !expired.is_empty() {
            self.active.retain(|e| e.duration > 0);
            for removed in &expired {
                self.after_removed(removed, target);
                events.push(EffectEvent::Expired(removed.id));
            }
        }
        target.health = target.health.clamp(0.0, self.max_health(target));
        target.absorption = target.absorption.max(0.0);
        events
    }

    // ---- Attribute modifiers -------------------------------------------------

    /// Movement speed multiplier from Speed and Slowness (operation 2
    /// modifiers applied sequentially, as in `ModifiableAttributeInstance`).
    pub fn movement_speed_multiplier(&self) -> f32 {
        let mut value = 1.0f32;
        if let Some(amp) = self.amplifier(SPEED) {
            value *= 1.0 + 0.2 * (amp as f32 + 1.0);
        }
        if let Some(amp) = self.amplifier(SLOWNESS) {
            value *= 1.0 - 0.15 * (amp as f32 + 1.0);
        }
        value.max(0.0)
    }

    /// Attack damage after Weakness (flat, operation 0) then Strength
    /// (multiplicative, operation 2). `base` includes the player's 1.0 base.
    pub fn attack_damage(&self, base: f32) -> f32 {
        let mut value = base;
        if let Some(amp) = self.amplifier(WEAKNESS) {
            value -= 0.5 * (amp as f32 + 1.0);
        }
        if let Some(amp) = self.amplifier(STRENGTH) {
            value *= 1.0 + 1.3 * (amp as f32 + 1.0);
        }
        value.max(0.0)
    }

    /// Mining speed multiplier from Haste and Mining Fatigue.
    pub fn mining_speed_multiplier(&self) -> f32 {
        let mut value = 1.0f32;
        if let Some(amp) = self.amplifier(HASTE) {
            value *= 1.0 + 0.2 * (amp as f32 + 1.0);
        }
        if let Some(amp) = self.amplifier(MINING_FATIGUE) {
            value *= match amp {
                0 => 0.3,
                1 => 0.09,
                2 => 0.0027,
                _ => 0.00081,
            };
        }
        value
    }

    /// Resistance damage multiplier: 20% per level, capped at 100% at level V
    /// (`25 - (amplifier + 1) * 5` divided by 25, as in `EntityLivingBase`).
    pub fn resistance_multiplier(&self) -> f32 {
        match self.amplifier(RESISTANCE) {
            Some(amp) => (25 - (((amp as i32) + 1) * 5).min(25)) as f32 / 25.0,
            None => 1.0,
        }
    }

    /// Jump Boost amplifier for jump/fall calculations (0 when absent).
    pub fn jump_boost(&self) -> u8 {
        self.amplifier(JUMP_BOOST).unwrap_or(0)
    }

    /// Fall damage after Jump Boost: `ceil(distance - 3 - (amplifier + 1))`.
    pub fn fall_damage(&self, distance: f32) -> i32 {
        let bonus = self.amplifier(JUMP_BOOST).map_or(0.0, |a| a as f32 + 1.0);
        let raw = distance - 3.0 - bonus;
        if raw > 0.0 {
            raw.ceil() as i32
        } else {
            0
        }
    }

    pub fn has_night_vision(&self) -> bool {
        self.has(NIGHT_VISION)
    }

    pub fn has_invisibility(&self) -> bool {
        self.has(INVISIBILITY)
    }

    pub fn has_fire_resistance(&self) -> bool {
        self.has(FIRE_RESISTANCE)
    }

    pub fn has_water_breathing(&self) -> bool {
        self.has(WATER_BREATHING)
    }

    pub fn has_blindness(&self) -> bool {
        self.has(BLINDNESS)
    }
}

/// Periodic trigger schedule from `Potion.isReady`: Regeneration every
/// 50 >> amp, Poison every 25 >> amp, Wither every 40 >> amp, Hunger every tick.
pub fn is_ready(id: u8, duration: i32, amplifier: u8) -> bool {
    let k = match id {
        REGENERATION => 50i32 >> amplifier.min(31),
        POISON => 25i32 >> amplifier.min(31),
        WITHER => 40i32 >> amplifier.min(31),
        HUNGER => return true,
        _ => return false,
    };
    if k <= 0 {
        true
    } else {
        duration % k == 0
    }
}

fn perform_periodic(
    effect: &ActiveEffect,
    target: &mut EffectTarget,
    max_hp: f32,
    events: &mut Vec<EffectEvent>,
) {
    match effect.id {
        REGENERATION if target.health > 0.0 && target.health < max_hp => {
            let before = target.health;
            target.health = (target.health + 1.0).min(max_hp);
            events.push(EffectEvent::Healed(target.health - before));
        }
        // Poison never kills: it only damages while health is above 1 HP.
        POISON if target.health > 1.0 => {
            target.health = (target.health - 1.0).max(0.0);
            events.push(EffectEvent::MagicDamage(1.0));
        }
        WITHER if target.health > 0.0 => {
            target.health = (target.health - 1.0).max(0.0);
            events.push(EffectEvent::MagicDamage(1.0));
        }
        HUNGER => {
            let add = 0.025 * (effect.amplifier as f32 + 1.0);
            target.exhaustion += add;
            events.push(EffectEvent::Exhaustion(add));
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Potion items (damage-value encoding used in 1.8.9)
// ---------------------------------------------------------------------------

/// A decoded drinkable or splash potion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PotionInfo {
    pub damage: u16,
    pub name: &'static str,
    pub splash: bool,
    pub extended: bool,
    pub level_two: bool,
    /// `None` for water, awkward, thick and mundane potions.
    pub effect: Option<ActiveEffect>,
}

/// Decode a potion item's metadata into its effect.
///
/// 1.8.9 encodes potion type in bits 0..=3, amplifier in bit 5, extended
/// duration in bit 6, normal/splash in bit 13/14. The mapping table below
/// comes from the 1.8 brewing data values.
pub fn decode_potion(damage: u16) -> PotionInfo {
    let index = damage & 0x1fff;
    let splash = damage & 0x4000 != 0;
    let level_two = index & 0x20 != 0;
    let extended = index & 0x40 != 0;
    let kind = index & 0x0f;
    let amp = level_two as u8;

    if level_two && extended || matches!(index, 16 | 32 | 64) && kind == 0 {
        let name = match index {
            16 => "awkward",
            32 => "thick",
            64 => "mundane",
            _ => "mundane",
        };
        return PotionInfo {
            damage,
            name,
            splash,
            extended,
            level_two,
            effect: None,
        };
    }
    let (name, effect_id, base, two, ext): (&'static str, Option<u8>, i32, i32, i32) = match kind {
        1 => ("regeneration", Some(REGENERATION), 900, 450, 2400),
        2 => ("swiftness", Some(SPEED), 3600, 1800, 9600),
        3 => ("fire_resistance", Some(FIRE_RESISTANCE), 3600, 0, 9600),
        4 => ("poison", Some(POISON), 900, 432, 1800),
        5 => ("healing", Some(INSTANT_HEALTH), 1, 1, 1),
        6 => ("night_vision", Some(NIGHT_VISION), 3600, 0, 9600),
        8 => ("weakness", Some(WEAKNESS), 1800, 0, 4800),
        9 => ("strength", Some(STRENGTH), 3600, 1800, 9600),
        10 => ("slowness", Some(SLOWNESS), 1800, 0, 4800),
        11 => ("leaping", Some(JUMP_BOOST), 3600, 1800, 9600),
        12 => ("harming", Some(INSTANT_DAMAGE), 1, 1, 1),
        13 => ("water_breathing", Some(WATER_BREATHING), 3600, 0, 9600),
        14 => ("invisibility", Some(INVISIBILITY), 3600, 0, 9600),
        7 => ("mundane", None, 0, 0, 0),
        _ if index == 0 || index == 16 || index == 32 || index == 64 => ("water", None, 0, 0, 0),
        _ => ("mundane", None, 0, 0, 0),
    };
    let effect = effect_id.map(|id| {
        let instant = id == INSTANT_HEALTH || id == INSTANT_DAMAGE;
        let mut duration = if instant {
            1
        } else if extended && ext > 0 {
            ext
        } else if level_two && two > 0 {
            two
        } else {
            base
        };
        if splash && !instant {
            // Splash potions last 3/4 as long as drinkable ones in 1.8.
            duration = (duration * 3) / 4;
        }
        ActiveEffect::new(id, duration, amp) // amp is 0 unless level_two
    });
    PotionInfo {
        damage,
        name,
        splash,
        extended,
        level_two,
        effect,
    }
}

/// Build a potion item stack (id 373) from a metadata value.
pub fn potion_item(damage: u16) -> ItemStack {
    let id = item_registry().id_of("potion").unwrap_or(373);
    ItemStack::new(id, 1, damage)
}

/// Common 1.8.9 potion metadata values for drinkable potions.
pub mod potion_meta {
    pub const WATER: u16 = 8192;
    pub const AWKWARD: u16 = 8208;
    pub const THICK: u16 = 8224;
    pub const MUNDANE: u16 = 8256;
    pub const REGENERATION: u16 = 8193;
    pub const REGENERATION_II: u16 = 8225;
    pub const REGENERATION_EXTENDED: u16 = 8257;
    pub const SWIFTNESS: u16 = 8194;
    pub const SWIFTNESS_II: u16 = 8226;
    pub const SWIFTNESS_EXTENDED: u16 = 8258;
    pub const FIRE_RESISTANCE: u16 = 8195;
    pub const FIRE_RESISTANCE_EXTENDED: u16 = 8259;
    pub const POISON: u16 = 8196;
    pub const POISON_II: u16 = 8228;
    pub const POISON_EXTENDED: u16 = 8260;
    pub const HEALING: u16 = 8197;
    pub const HEALING_II: u16 = 8229;
    pub const NIGHT_VISION: u16 = 8198;
    pub const NIGHT_VISION_EXTENDED: u16 = 8262;
    pub const WEAKNESS: u16 = 8200;
    pub const WEAKNESS_EXTENDED: u16 = 8264;
    pub const STRENGTH: u16 = 8201;
    pub const STRENGTH_II: u16 = 8233;
    pub const STRENGTH_EXTENDED: u16 = 8265;
    pub const SLOWNESS: u16 = 8202;
    pub const SLOWNESS_EXTENDED: u16 = 8266;
    pub const LEAPING: u16 = 8203;
    pub const LEAPING_II: u16 = 8235;
    pub const LEAPING_EXTENDED: u16 = 8267;
    pub const HARMING: u16 = 8204;
    pub const HARMING_II: u16 = 8236;
    pub const WATER_BREATHING: u16 = 8205;
    pub const WATER_BREATHING_EXTENDED: u16 = 8269;
    pub const INVISIBILITY: u16 = 8206;
    pub const INVISIBILITY_EXTENDED: u16 = 8270;
    pub const SPLASH_BIT: u16 = 16384;
}

// ---------------------------------------------------------------------------
// Food / hunger
// ---------------------------------------------------------------------------

/// Player food statistics, following vanilla 1.8.9 `FoodStats`.
#[derive(Clone, Debug, PartialEq)]
pub struct FoodStats {
    pub food_level: i32,
    pub saturation: f32,
    pub exhaustion: f32,
    pub tick_timer: i32,
    pub prev_food_level: i32,
}

impl Default for FoodStats {
    fn default() -> Self {
        Self {
            food_level: 20,
            saturation: 5.0,
            exhaustion: 0.0,
            tick_timer: 0,
            prev_food_level: 20,
        }
    }
}

impl FoodStats {
    /// Add food and saturation: `food = min(food + amount, 20)` and
    /// `saturation = min(sat + amount * modifier * 2, food)`.
    pub fn add_stats(&mut self, food: i32, saturation_modifier: f32) {
        self.food_level = (self.food_level + food).clamp(0, 20);
        self.saturation =
            (self.saturation + food as f32 * saturation_modifier * 2.0).min(self.food_level as f32);
    }

    pub fn apply_to(&self, target: &mut EffectTarget, food: i32, saturation_modifier: f32) {
        let mut stats = FoodStats {
            food_level: target.food_level,
            saturation: target.saturation,
            exhaustion: target.exhaustion,
            ..FoodStats::default()
        };
        stats.add_stats(food, saturation_modifier);
        target.food_level = stats.food_level;
        target.saturation = stats.saturation;
        target.exhaustion = stats.exhaustion;
    }

    pub fn add_exhaustion(&mut self, amount: f32) {
        self.exhaustion += amount;
    }

    pub fn need_food(&self) -> bool {
        self.food_level < 20
    }

    /// Advance one tick. Returns `(healed, starve_damage)` that the caller must
    /// apply to the player. `natural_regeneration` is the game rule.
    pub fn tick(
        &mut self,
        difficulty: Difficulty,
        health: f32,
        max_health: f32,
        natural_regeneration: bool,
    ) -> (f32, f32) {
        self.prev_food_level = self.food_level;
        if self.exhaustion > 4.0 {
            self.exhaustion -= 4.0;
            if self.saturation > 0.0 {
                self.saturation = (self.saturation - 1.0).max(0.0);
            } else if difficulty != Difficulty::Peaceful {
                self.food_level = (self.food_level - 1).max(0);
            }
        }
        let mut healed = 0.0;
        let mut starved = 0.0;
        if natural_regeneration && self.food_level >= 18 && health > 0.0 && health < max_health {
            self.tick_timer += 1;
            if self.tick_timer >= 80 {
                healed = 1.0;
                self.add_exhaustion(3.0);
                self.tick_timer = 0;
            }
        } else if self.food_level <= 0 {
            self.tick_timer += 1;
            if self.tick_timer >= 80 {
                if health > 10.0
                    || difficulty == Difficulty::Hard
                    || (health > 1.0 && difficulty == Difficulty::Normal)
                {
                    starved = 1.0;
                }
                self.tick_timer = 0;
            }
        } else {
            self.tick_timer = 0;
        }
        (healed, starved)
    }
}

/// Food definitions for common 1.8.9 foods: (item name, metadata, hunger, saturation modifier).
pub const FOODS: &[(&str, u16, i32, f32)] = &[
    ("apple", 0, 4, 0.3),
    ("golden_apple", 0, 4, 1.2),
    ("golden_apple", 1, 4, 2.4),
    ("bread", 0, 5, 0.6),
    ("porkchop", 0, 3, 0.3),
    ("cooked_porkchop", 0, 8, 0.8),
    ("fish", 0, 2, 0.1),
    ("fish", 1, 2, 0.1),
    ("fish", 2, 1, 0.1),
    ("fish", 3, 1, 0.1),
    ("cooked_fish", 0, 5, 0.6),
    ("cooked_fish", 1, 6, 0.8),
    ("beef", 0, 3, 0.3),
    ("cooked_beef", 0, 8, 0.8),
    ("chicken", 0, 2, 0.3),
    ("cooked_chicken", 0, 6, 0.6),
    ("mutton", 0, 2, 0.3),
    ("cooked_mutton", 0, 6, 0.8),
    ("rabbit", 0, 3, 0.3),
    ("cooked_rabbit", 0, 5, 0.6),
    ("potato", 0, 1, 0.3),
    ("baked_potato", 0, 5, 0.6),
    ("carrot", 0, 3, 0.6),
    ("melon", 0, 2, 0.3),
    ("cookie", 0, 2, 0.1),
    ("pumpkin_pie", 0, 8, 0.3),
    ("beetroot", 0, 1, 0.6),
    ("beetroot_soup", 0, 6, 0.6),
    ("mushroom_stew", 0, 6, 0.6),
    ("rabbit_stew", 0, 10, 0.6),
    ("rotten_flesh", 0, 4, 0.1),
    ("spider_eye", 0, 2, 0.8),
];

/// Food value `(hunger, saturation modifier)` for an item stack, if edible.
pub fn food_value(stack: &ItemStack) -> Option<(i32, f32)> {
    let name = stack.name();
    FOODS
        .iter()
        .find(|(n, meta, _, _)| *n == name && *meta == stack.damage)
        .map(|(_, _, hunger, sat)| (*hunger, *sat))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::item_registry;

    fn item(name: &str) -> u16 {
        item_registry().id_of(name).unwrap()
    }

    #[test]
    fn registry_contains_every_1_8_9_effect() {
        assert_eq!(POTIONS.len(), 23);
        for id in 1..=23u8 {
            assert!(potion_def(id).is_some(), "missing potion id {id}");
        }
        assert_eq!(potion_def(REGENERATION).unwrap().name, "regeneration");
        assert_eq!(potion_by_name("strength").unwrap().id, STRENGTH);
        assert!(potion_def(INSTANT_HEALTH).unwrap().instant);
        assert!(!potion_def(REGENERATION).unwrap().instant);
        assert!(potion_def(POISON).unwrap().bad);
    }

    #[test]
    fn instant_health_and_harm_follow_1_8_rules() {
        let mut fx = EffectManager::new();
        let mut target = EffectTarget {
            health: 10.0,
            ..EffectTarget::default()
        };
        let ev = fx.apply_id(INSTANT_HEALTH, 1, 0, &mut target);
        assert_eq!(target.health, 14.0);
        assert_eq!(ev, vec![EffectEvent::Healed(4.0)]);
        assert!(!fx.has(INSTANT_HEALTH));

        let ev = fx.apply_id(INSTANT_HEALTH, 1, 1, &mut target);
        assert_eq!(target.health, 20.0, "clamped to max health");
        assert_eq!(ev, vec![EffectEvent::Healed(6.0)]);

        let ev = fx.apply_id(INSTANT_DAMAGE, 1, 1, &mut target);
        assert_eq!(target.health, 8.0);
        assert_eq!(ev, vec![EffectEvent::MagicDamage(12.0)]);

        // Undead are healed by Harming and hurt by Healing.
        let mut zombie = EffectTarget {
            health: 10.0,
            base_max_health: 20.0,
            is_undead: true,
            ..EffectTarget::default()
        };
        fx.apply_id(INSTANT_DAMAGE, 1, 0, &mut zombie);
        assert_eq!(zombie.health, 14.0);
        fx.apply_id(INSTANT_HEALTH, 1, 0, &mut zombie);
        assert_eq!(zombie.health, 8.0);
    }

    #[test]
    fn regeneration_ticks_on_the_vanilla_schedule() {
        let mut fx = EffectManager::new();
        let mut target = EffectTarget {
            health: 10.0,
            ..EffectTarget::default()
        };
        fx.apply_id(REGENERATION, 100, 0, &mut target);
        let mut total_healed = 0.0;
        for _ in 0..99 {
            for e in fx.tick(&mut target) {
                if let EffectEvent::Healed(h) = e {
                    total_healed += h;
                }
            }
        }
        // Both the duration-100 and duration-50 triggers have fired by now.
        assert_eq!(total_healed, 2.0);
        assert_eq!(target.health, 12.0);
        assert!(fx.has(REGENERATION));
        let events = fx.tick(&mut target);
        assert!(
            !events.iter().any(|e| matches!(e, EffectEvent::Healed(_))),
            "{events:?}"
        );
        assert!(events.contains(&EffectEvent::Expired(REGENERATION)));
        assert!(!fx.has(REGENERATION));
        assert_eq!(target.health, 12.0);
    }

    #[test]
    fn poison_never_kills_and_wither_does() {
        let mut fx = EffectManager::new();
        let mut target = EffectTarget {
            health: 2.0,
            ..EffectTarget::default()
        };
        fx.apply_id(POISON, 100, 0, &mut target);
        for _ in 0..100 {
            fx.tick(&mut target);
        }
        // Poison hits at 100, 75, 50, 25; health goes 2 -> 1 and then stops.
        assert_eq!(target.health, 1.0);

        let mut target = EffectTarget {
            health: 2.0,
            ..EffectTarget::default()
        };
        fx.apply_id(WITHER, 40, 0, &mut target);
        for _ in 0..40 {
            fx.tick(&mut target);
        }
        assert_eq!(target.health, 1.0, "wither hits at 40");
    }

    #[test]
    fn absorption_and_health_boost_modify_vitals() {
        let mut fx = EffectManager::new();
        let mut target = EffectTarget::default();
        fx.apply_id(ABSORPTION, 100, 0, &mut target);
        assert_eq!(target.absorption, 4.0);
        fx.apply_id(ABSORPTION, 100, 1, &mut target); // upgrade to level II
        assert_eq!(target.absorption, 8.0);
        assert_eq!(fx.get(ABSORPTION).unwrap().amplifier, 1);
        fx.remove(ABSORPTION, &mut target);
        assert_eq!(target.absorption, 0.0);

        fx.apply_id(HEALTH_BOOST, 100, 1, &mut target);
        assert_eq!(fx.max_health(&target), 28.0); // 20 + 4*2
        target.health = 28.0;
        for _ in 0..100 {
            fx.tick(&mut target);
        }
        assert!(!fx.has(HEALTH_BOOST));
        assert_eq!(fx.max_health(&target), 20.0);
        assert_eq!(target.health, 20.0, "clamped when Health Boost expires");
    }

    #[test]
    fn attribute_modifiers_match_vanilla_formulas() {
        let mut fx = EffectManager::new();
        let mut target = EffectTarget::default();
        fx.apply_id(SPEED, 100, 0, &mut target);
        assert!((fx.movement_speed_multiplier() - 1.2).abs() < 1e-6);
        fx.apply_id(SLOWNESS, 100, 0, &mut target);
        assert!((fx.movement_speed_multiplier() - 1.2 * 0.85).abs() < 1e-5);

        let mut fx = EffectManager::new();
        fx.apply_id(STRENGTH, 100, 0, &mut target);
        assert!((fx.attack_damage(8.0) - 8.0 * 2.3).abs() < 1e-4);
        let mut fx = EffectManager::new();
        fx.apply_id(WEAKNESS, 100, 0, &mut target);
        assert!((fx.attack_damage(8.0) - 7.5).abs() < 1e-6);
        fx.apply_id(STRENGTH, 100, 0, &mut target);
        // Weakness is applied before Strength's multiplicative modifier.
        assert!((fx.attack_damage(8.0) - 7.5 * 2.3).abs() < 1e-4);

        let mut fx = EffectManager::new();
        fx.apply_id(HASTE, 100, 1, &mut target);
        assert!((fx.mining_speed_multiplier() - 1.4).abs() < 1e-5);
        fx.apply_id(MINING_FATIGUE, 100, 0, &mut target);
        assert!((fx.mining_speed_multiplier() - 1.4 * 0.3).abs() < 1e-5);
    }

    #[test]
    fn resistance_and_fall_formulas() {
        let mut fx = EffectManager::new();
        let mut target = EffectTarget::default();
        fx.apply_id(RESISTANCE, 100, 1, &mut target); // level II: 20% per level -> 60% taken
        assert!((fx.resistance_multiplier() - 0.6).abs() < 1e-6);
        fx.apply_id(RESISTANCE, 100, 4, &mut target); // level V: full immunity
        assert_eq!(fx.resistance_multiplier(), 0.0);

        let mut fx = EffectManager::new();
        fx.apply_id(JUMP_BOOST, 100, 0, &mut target);
        assert_eq!(fx.fall_damage(5.0), 1); // 5 - 3 - 1 = 1
        assert_eq!(fx.fall_damage(4.0), 0);
        fx.apply_id(JUMP_BOOST, 100, 1, &mut target);
        assert_eq!(fx.fall_damage(5.0), 0); // 5 - 3 - 2 = 0
    }

    #[test]
    fn hunger_effect_and_saturation_effect() {
        let mut fx = EffectManager::new();
        let mut target = EffectTarget::default();
        fx.apply_id(HUNGER, 20, 1, &mut target); // level II, 0.05 per tick
        for _ in 0..20 {
            fx.tick(&mut target);
        }
        assert!((target.exhaustion - 1.0).abs() < 1e-5);
        assert!(!fx.has(HUNGER));

        fx.apply_id(SATURATION, 1, 1, &mut target);
        assert_eq!(target.food_level, 20);
        assert!((target.saturation - 9.0).abs() < 1e-5); // 5 + 2*2
    }

    #[test]
    fn potion_metadata_decodes_like_1_8_9() {
        use potion_meta as pm;
        let p = decode_potion(pm::STRENGTH);
        assert_eq!(p.name, "strength");
        assert_eq!(p.effect, Some(ActiveEffect::new(STRENGTH, 3600, 0)));
        assert!(!p.splash && !p.level_two && !p.extended);

        let p = decode_potion(pm::STRENGTH_II);
        assert_eq!(p.effect, Some(ActiveEffect::new(STRENGTH, 1800, 1)));
        assert!(p.level_two);
        let p = decode_potion(pm::STRENGTH_EXTENDED);
        assert_eq!(p.effect, Some(ActiveEffect::new(STRENGTH, 9600, 0)));
        assert!(p.extended);

        let p = decode_potion(pm::HEALING_II);
        assert_eq!(p.effect, Some(ActiveEffect::new(INSTANT_HEALTH, 1, 1)));
        let p = decode_potion(pm::HEALING_II | pm::SPLASH_BIT);
        assert!(p.splash);
        assert_eq!(p.name, "healing");
        assert_eq!(p.effect.unwrap().id, INSTANT_HEALTH);

        assert_eq!(
            decode_potion(pm::NIGHT_VISION).effect.unwrap().duration,
            3600
        );
        assert_eq!(
            decode_potion(pm::NIGHT_VISION_EXTENDED)
                .effect
                .unwrap()
                .duration,
            9600
        );
        assert_eq!(
            decode_potion(pm::REGENERATION).effect.unwrap().duration,
            900
        );
        assert_eq!(
            decode_potion(pm::REGENERATION_II).effect.unwrap().duration,
            450
        );
        assert_eq!(
            decode_potion(pm::REGENERATION_EXTENDED)
                .effect
                .unwrap()
                .duration,
            2400
        );
        assert!(decode_potion(pm::WATER).effect.is_none());
        assert!(decode_potion(pm::AWKWARD).effect.is_none());

        // Splash duration is three quarters of drinkable for non-instant effects.
        let p = decode_potion(pm::SWIFTNESS | pm::SPLASH_BIT);
        assert_eq!(p.effect.unwrap().duration, 2700);

        assert_eq!(potion_item(pm::STRENGTH).id, item("potion"));
        assert_eq!(potion_item(pm::STRENGTH).damage, pm::STRENGTH);
    }

    #[test]
    fn food_stats_follow_vanilla() {
        let mut food = FoodStats {
            food_level: 14,
            saturation: 2.0,
            ..FoodStats::default()
        };
        food.add_stats(8, 0.8);
        assert_eq!(food.food_level, 20);
        assert!((food.saturation - (2.0 + 8.0 * 0.8 * 2.0)).abs() < 1e-5);

        // Exhaustion over 4 burns one saturation first, then food.
        let mut food = FoodStats {
            food_level: 20,
            saturation: 5.0,
            exhaustion: 4.5,
            ..FoodStats::default()
        };
        let (healed, starved) = food.tick(Difficulty::Normal, 15.0, 20.0, true);
        assert_eq!((healed, starved), (0.0, 0.0));
        assert_eq!(food.saturation, 4.0);
        assert_eq!(food.food_level, 20);
        assert!((food.exhaustion - 0.5).abs() < 1e-6);

        // Natural regeneration at food >= 18 heals 1 HP every 80 ticks.
        let mut food = FoodStats {
            food_level: 18,
            saturation: 0.0,
            ..FoodStats::default()
        };
        let mut total_heal = 0.0;
        for _ in 0..80 {
            let (h, _) = food.tick(Difficulty::Normal, 15.0, 20.0, true);
            total_heal += h;
        }
        assert_eq!(total_heal, 1.0);
        assert!((food.exhaustion - 3.0).abs() < 1e-6);

        // Starvation at food 0 damages on normal only above 1 HP (to 1 HP cap).
        let mut food = FoodStats {
            food_level: 0,
            ..FoodStats::default()
        };
        let mut starve = 0.0;
        for _ in 0..80 {
            let (_, s) = food.tick(Difficulty::Normal, 5.0, 20.0, true);
            starve += s;
        }
        assert_eq!(starve, 1.0);
    }

    #[test]
    fn food_values_resolve_from_registry() {
        assert_eq!(
            food_value(&ItemStack::new(item("bread"), 1, 0)),
            Some((5, 0.6))
        );
        assert_eq!(
            food_value(&ItemStack::new(item("golden_apple"), 1, 1)),
            Some((4, 2.4))
        );
        assert_eq!(food_value(&ItemStack::new(item("diamond"), 1, 0)), None);
        assert_eq!(decode_potion(potion_meta::AWKWARD).name, "awkward");
    }
}
