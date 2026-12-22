//! Built-in 1.8.9 sound event table derived from the official `sounds.json`
//! event names (factual data; no Mojang code or assets are included).
//!
//! The categories are the default sound category used when the game plays
//! each event. Callers can override the category per playback request.

use crate::music::MusicState;

/// Default hearing range in blocks (`16.0F` in vanilla `SoundManager`).
pub const DEFAULT_ATTENUATION_DISTANCE: f32 = 16.0;

/// Sound categories in vanilla 1.8.9 (`SoundCategory`, ids 0..=8).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SoundCategory {
    Master,
    Music,
    Records,
    Weather,
    Blocks,
    Hostile,
    Neutral,
    Players,
    Ambient,
}

impl SoundCategory {
    /// All categories in vanilla id order.
    pub const ALL: [SoundCategory; 9] = [
        SoundCategory::Master,
        SoundCategory::Music,
        SoundCategory::Records,
        SoundCategory::Weather,
        SoundCategory::Blocks,
        SoundCategory::Hostile,
        SoundCategory::Neutral,
        SoundCategory::Players,
        SoundCategory::Ambient,
    ];

    /// Index into `ALL`, equal to the vanilla category id.
    pub const fn index(self) -> usize {
        self as usize
    }

    /// Vanilla numeric category id (`SoundCategory.b()`).
    pub const fn id(self) -> i32 {
        self as i32
    }

    /// Options key suffix (`options.soundCategory.<name>`).
    pub const fn name(self) -> &'static str {
        match self {
            SoundCategory::Master => "master",
            SoundCategory::Music => "music",
            SoundCategory::Records => "record",
            SoundCategory::Weather => "weather",
            SoundCategory::Blocks => "block",
            SoundCategory::Hostile => "hostile",
            SoundCategory::Neutral => "neutral",
            SoundCategory::Players => "player",
            SoundCategory::Ambient => "ambient",
        }
    }

    /// Parse a category name or numeric id string.
    pub fn from_name(name: &str) -> Option<SoundCategory> {
        match name.to_ascii_lowercase().as_str() {
            "master" => Some(SoundCategory::Master),
            "music" => Some(SoundCategory::Music),
            "record" => Some(SoundCategory::Records),
            "weather" => Some(SoundCategory::Weather),
            "block" => Some(SoundCategory::Blocks),
            "hostile" => Some(SoundCategory::Hostile),
            "neutral" => Some(SoundCategory::Neutral),
            "player" => Some(SoundCategory::Players),
            "ambient" => Some(SoundCategory::Ambient),
            "0" => Some(SoundCategory::Master),
            "1" => Some(SoundCategory::Music),
            "2" => Some(SoundCategory::Records),
            "3" => Some(SoundCategory::Weather),
            "4" => Some(SoundCategory::Blocks),
            "5" => Some(SoundCategory::Hostile),
            "6" => Some(SoundCategory::Neutral),
            "7" => Some(SoundCategory::Players),
            "8" => Some(SoundCategory::Ambient),
            _ => None,
        }
    }

    /// True for the `Master` bus, which multiplies every other category.
    pub const fn is_master(self) -> bool {
        matches!(self, SoundCategory::Master)
    }
}

/// One sound event definition.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SoundEvent {
    /// Event name as used in `sounds.json` (for example `dig.stone`).
    pub name: &'static str,
    /// Default category for this event.
    pub category: SoundCategory,
    /// Default volume before the per-play multiplier is applied.
    pub default_volume: f32,
    /// Default pitch before the per-play multiplier is applied.
    pub default_pitch: f32,
    /// Linear hearing range in blocks.
    pub attenuation_distance: f32,
}

impl SoundEvent {
    pub const fn new(name: &'static str, category: SoundCategory) -> Self {
        Self {
            name,
            category,
            default_volume: 1.0,
            default_pitch: 1.0,
            attenuation_distance: DEFAULT_ATTENUATION_DISTANCE,
        }
    }
}

/// All 246 vanilla 1.8.9 sound events, sorted by name.
pub const SOUND_EVENTS: [SoundEvent; 246] = [
    SoundEvent::new("ambient.cave.cave", SoundCategory::Ambient),
    SoundEvent::new("ambient.weather.rain", SoundCategory::Weather),
    SoundEvent::new("ambient.weather.thunder", SoundCategory::Weather),
    SoundEvent::new("creeper.primed", SoundCategory::Hostile),
    SoundEvent::new("dig.cloth", SoundCategory::Blocks),
    SoundEvent::new("dig.glass", SoundCategory::Blocks),
    SoundEvent::new("dig.grass", SoundCategory::Blocks),
    SoundEvent::new("dig.gravel", SoundCategory::Blocks),
    SoundEvent::new("dig.sand", SoundCategory::Blocks),
    SoundEvent::new("dig.snow", SoundCategory::Blocks),
    SoundEvent::new("dig.stone", SoundCategory::Blocks),
    SoundEvent::new("dig.wood", SoundCategory::Blocks),
    SoundEvent::new("fire.fire", SoundCategory::Blocks),
    SoundEvent::new("fire.ignite", SoundCategory::Blocks),
    SoundEvent::new("fireworks.blast", SoundCategory::Players),
    SoundEvent::new("fireworks.blast_far", SoundCategory::Players),
    SoundEvent::new("fireworks.largeBlast", SoundCategory::Players),
    SoundEvent::new("fireworks.largeBlast_far", SoundCategory::Players),
    SoundEvent::new("fireworks.launch", SoundCategory::Players),
    SoundEvent::new("fireworks.twinkle", SoundCategory::Players),
    SoundEvent::new("fireworks.twinkle_far", SoundCategory::Players),
    SoundEvent::new("game.hostile.die", SoundCategory::Hostile),
    SoundEvent::new("game.hostile.hurt", SoundCategory::Hostile),
    SoundEvent::new("game.hostile.hurt.fall.big", SoundCategory::Hostile),
    SoundEvent::new("game.hostile.hurt.fall.small", SoundCategory::Hostile),
    SoundEvent::new("game.hostile.swim", SoundCategory::Hostile),
    SoundEvent::new("game.hostile.swim.splash", SoundCategory::Hostile),
    SoundEvent::new("game.neutral.die", SoundCategory::Neutral),
    SoundEvent::new("game.neutral.hurt", SoundCategory::Neutral),
    SoundEvent::new("game.neutral.hurt.fall.big", SoundCategory::Neutral),
    SoundEvent::new("game.neutral.hurt.fall.small", SoundCategory::Neutral),
    SoundEvent::new("game.neutral.swim", SoundCategory::Neutral),
    SoundEvent::new("game.neutral.swim.splash", SoundCategory::Neutral),
    SoundEvent::new("game.player.die", SoundCategory::Players),
    SoundEvent::new("game.player.hurt", SoundCategory::Players),
    SoundEvent::new("game.player.hurt.fall.big", SoundCategory::Players),
    SoundEvent::new("game.player.hurt.fall.small", SoundCategory::Players),
    SoundEvent::new("game.player.swim", SoundCategory::Players),
    SoundEvent::new("game.player.swim.splash", SoundCategory::Players),
    SoundEvent::new("game.potion.smash", SoundCategory::Blocks),
    SoundEvent::new("game.tnt.primed", SoundCategory::Blocks),
    SoundEvent::new("gui.button.press", SoundCategory::Master),
    SoundEvent::new("item.fireCharge.use", SoundCategory::Blocks),
    SoundEvent::new("liquid.lava", SoundCategory::Blocks),
    SoundEvent::new("liquid.lavapop", SoundCategory::Blocks),
    SoundEvent::new("liquid.water", SoundCategory::Blocks),
    SoundEvent::new("minecart.base", SoundCategory::Neutral),
    SoundEvent::new("minecart.inside", SoundCategory::Neutral),
    SoundEvent::new("mob.bat.death", SoundCategory::Neutral),
    SoundEvent::new("mob.bat.hurt", SoundCategory::Neutral),
    SoundEvent::new("mob.bat.idle", SoundCategory::Neutral),
    SoundEvent::new("mob.bat.loop", SoundCategory::Neutral),
    SoundEvent::new("mob.bat.takeoff", SoundCategory::Neutral),
    SoundEvent::new("mob.blaze.breathe", SoundCategory::Hostile),
    SoundEvent::new("mob.blaze.death", SoundCategory::Hostile),
    SoundEvent::new("mob.blaze.hit", SoundCategory::Hostile),
    SoundEvent::new("mob.cat.hiss", SoundCategory::Neutral),
    SoundEvent::new("mob.cat.hitt", SoundCategory::Neutral),
    SoundEvent::new("mob.cat.meow", SoundCategory::Neutral),
    SoundEvent::new("mob.cat.purr", SoundCategory::Neutral),
    SoundEvent::new("mob.cat.purreow", SoundCategory::Neutral),
    SoundEvent::new("mob.chicken.hurt", SoundCategory::Neutral),
    SoundEvent::new("mob.chicken.plop", SoundCategory::Neutral),
    SoundEvent::new("mob.chicken.say", SoundCategory::Neutral),
    SoundEvent::new("mob.chicken.step", SoundCategory::Neutral),
    SoundEvent::new("mob.cow.hurt", SoundCategory::Neutral),
    SoundEvent::new("mob.cow.say", SoundCategory::Neutral),
    SoundEvent::new("mob.cow.step", SoundCategory::Neutral),
    SoundEvent::new("mob.creeper.death", SoundCategory::Hostile),
    SoundEvent::new("mob.creeper.say", SoundCategory::Hostile),
    SoundEvent::new("mob.enderdragon.end", SoundCategory::Hostile),
    SoundEvent::new("mob.enderdragon.growl", SoundCategory::Hostile),
    SoundEvent::new("mob.enderdragon.hit", SoundCategory::Hostile),
    SoundEvent::new("mob.enderdragon.wings", SoundCategory::Hostile),
    SoundEvent::new("mob.endermen.death", SoundCategory::Hostile),
    SoundEvent::new("mob.endermen.hit", SoundCategory::Hostile),
    SoundEvent::new("mob.endermen.idle", SoundCategory::Hostile),
    SoundEvent::new("mob.endermen.portal", SoundCategory::Hostile),
    SoundEvent::new("mob.endermen.scream", SoundCategory::Hostile),
    SoundEvent::new("mob.endermen.stare", SoundCategory::Hostile),
    SoundEvent::new("mob.ghast.affectionate_scream", SoundCategory::Hostile),
    SoundEvent::new("mob.ghast.charge", SoundCategory::Hostile),
    SoundEvent::new("mob.ghast.death", SoundCategory::Hostile),
    SoundEvent::new("mob.ghast.fireball", SoundCategory::Hostile),
    SoundEvent::new("mob.ghast.moan", SoundCategory::Hostile),
    SoundEvent::new("mob.ghast.scream", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.attack", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.curse", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.death", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.elder.death", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.elder.hit", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.elder.idle", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.flop", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.hit", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.idle", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.land.death", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.land.hit", SoundCategory::Hostile),
    SoundEvent::new("mob.guardian.land.idle", SoundCategory::Hostile),
    SoundEvent::new("mob.horse.angry", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.armor", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.breathe", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.death", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.donkey.angry", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.donkey.death", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.donkey.hit", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.donkey.idle", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.gallop", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.hit", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.idle", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.jump", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.land", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.leather", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.skeleton.death", SoundCategory::Hostile),
    SoundEvent::new("mob.horse.skeleton.hit", SoundCategory::Hostile),
    SoundEvent::new("mob.horse.skeleton.idle", SoundCategory::Hostile),
    SoundEvent::new("mob.horse.soft", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.wood", SoundCategory::Neutral),
    SoundEvent::new("mob.horse.zombie.death", SoundCategory::Hostile),
    SoundEvent::new("mob.horse.zombie.hit", SoundCategory::Hostile),
    SoundEvent::new("mob.horse.zombie.idle", SoundCategory::Hostile),
    SoundEvent::new("mob.irongolem.death", SoundCategory::Neutral),
    SoundEvent::new("mob.irongolem.hit", SoundCategory::Neutral),
    SoundEvent::new("mob.irongolem.throw", SoundCategory::Neutral),
    SoundEvent::new("mob.irongolem.walk", SoundCategory::Neutral),
    SoundEvent::new("mob.magmacube.big", SoundCategory::Hostile),
    SoundEvent::new("mob.magmacube.jump", SoundCategory::Hostile),
    SoundEvent::new("mob.magmacube.small", SoundCategory::Hostile),
    SoundEvent::new("mob.pig.death", SoundCategory::Neutral),
    SoundEvent::new("mob.pig.say", SoundCategory::Neutral),
    SoundEvent::new("mob.pig.step", SoundCategory::Neutral),
    SoundEvent::new("mob.rabbit.death", SoundCategory::Neutral),
    SoundEvent::new("mob.rabbit.hop", SoundCategory::Neutral),
    SoundEvent::new("mob.rabbit.hurt", SoundCategory::Neutral),
    SoundEvent::new("mob.rabbit.idle", SoundCategory::Neutral),
    SoundEvent::new("mob.sheep.say", SoundCategory::Neutral),
    SoundEvent::new("mob.sheep.shear", SoundCategory::Neutral),
    SoundEvent::new("mob.sheep.step", SoundCategory::Neutral),
    SoundEvent::new("mob.silverfish.hit", SoundCategory::Hostile),
    SoundEvent::new("mob.silverfish.kill", SoundCategory::Hostile),
    SoundEvent::new("mob.silverfish.say", SoundCategory::Hostile),
    SoundEvent::new("mob.silverfish.step", SoundCategory::Hostile),
    SoundEvent::new("mob.skeleton.death", SoundCategory::Hostile),
    SoundEvent::new("mob.skeleton.hurt", SoundCategory::Hostile),
    SoundEvent::new("mob.skeleton.say", SoundCategory::Hostile),
    SoundEvent::new("mob.skeleton.step", SoundCategory::Hostile),
    SoundEvent::new("mob.slime.attack", SoundCategory::Hostile),
    SoundEvent::new("mob.slime.big", SoundCategory::Hostile),
    SoundEvent::new("mob.slime.small", SoundCategory::Hostile),
    SoundEvent::new("mob.spider.death", SoundCategory::Hostile),
    SoundEvent::new("mob.spider.say", SoundCategory::Hostile),
    SoundEvent::new("mob.spider.step", SoundCategory::Hostile),
    SoundEvent::new("mob.villager.death", SoundCategory::Neutral),
    SoundEvent::new("mob.villager.haggle", SoundCategory::Neutral),
    SoundEvent::new("mob.villager.hit", SoundCategory::Neutral),
    SoundEvent::new("mob.villager.idle", SoundCategory::Neutral),
    SoundEvent::new("mob.villager.no", SoundCategory::Neutral),
    SoundEvent::new("mob.villager.yes", SoundCategory::Neutral),
    SoundEvent::new("mob.wither.death", SoundCategory::Hostile),
    SoundEvent::new("mob.wither.hurt", SoundCategory::Hostile),
    SoundEvent::new("mob.wither.idle", SoundCategory::Hostile),
    SoundEvent::new("mob.wither.shoot", SoundCategory::Hostile),
    SoundEvent::new("mob.wither.spawn", SoundCategory::Hostile),
    SoundEvent::new("mob.wolf.bark", SoundCategory::Neutral),
    SoundEvent::new("mob.wolf.death", SoundCategory::Neutral),
    SoundEvent::new("mob.wolf.growl", SoundCategory::Neutral),
    SoundEvent::new("mob.wolf.howl", SoundCategory::Neutral),
    SoundEvent::new("mob.wolf.hurt", SoundCategory::Neutral),
    SoundEvent::new("mob.wolf.panting", SoundCategory::Neutral),
    SoundEvent::new("mob.wolf.shake", SoundCategory::Neutral),
    SoundEvent::new("mob.wolf.step", SoundCategory::Neutral),
    SoundEvent::new("mob.wolf.whine", SoundCategory::Neutral),
    SoundEvent::new("mob.zombie.death", SoundCategory::Hostile),
    SoundEvent::new("mob.zombie.hurt", SoundCategory::Hostile),
    SoundEvent::new("mob.zombie.infect", SoundCategory::Hostile),
    SoundEvent::new("mob.zombie.metal", SoundCategory::Hostile),
    SoundEvent::new("mob.zombie.remedy", SoundCategory::Hostile),
    SoundEvent::new("mob.zombie.say", SoundCategory::Hostile),
    SoundEvent::new("mob.zombie.step", SoundCategory::Hostile),
    SoundEvent::new("mob.zombie.unfect", SoundCategory::Hostile),
    SoundEvent::new("mob.zombie.wood", SoundCategory::Hostile),
    SoundEvent::new("mob.zombie.woodbreak", SoundCategory::Hostile),
    SoundEvent::new("mob.zombiepig.zpig", SoundCategory::Hostile),
    SoundEvent::new("mob.zombiepig.zpigangry", SoundCategory::Hostile),
    SoundEvent::new("mob.zombiepig.zpigdeath", SoundCategory::Hostile),
    SoundEvent::new("mob.zombiepig.zpighurt", SoundCategory::Hostile),
    SoundEvent::new("music.game", SoundCategory::Music),
    SoundEvent::new("music.game.creative", SoundCategory::Music),
    SoundEvent::new("music.game.end", SoundCategory::Music),
    SoundEvent::new("music.game.end.credits", SoundCategory::Music),
    SoundEvent::new("music.game.end.dragon", SoundCategory::Music),
    SoundEvent::new("music.game.nether", SoundCategory::Music),
    SoundEvent::new("music.menu", SoundCategory::Music),
    SoundEvent::new("note.bass", SoundCategory::Records),
    SoundEvent::new("note.bassattack", SoundCategory::Records),
    SoundEvent::new("note.bd", SoundCategory::Records),
    SoundEvent::new("note.harp", SoundCategory::Records),
    SoundEvent::new("note.hat", SoundCategory::Records),
    SoundEvent::new("note.pling", SoundCategory::Records),
    SoundEvent::new("note.snare", SoundCategory::Records),
    SoundEvent::new("portal.portal", SoundCategory::Blocks),
    SoundEvent::new("portal.travel", SoundCategory::Blocks),
    SoundEvent::new("portal.trigger", SoundCategory::Blocks),
    SoundEvent::new("random.anvil_break", SoundCategory::Blocks),
    SoundEvent::new("random.anvil_land", SoundCategory::Blocks),
    SoundEvent::new("random.anvil_use", SoundCategory::Blocks),
    SoundEvent::new("random.bow", SoundCategory::Players),
    SoundEvent::new("random.bowhit", SoundCategory::Players),
    SoundEvent::new("random.break", SoundCategory::Players),
    SoundEvent::new("random.burp", SoundCategory::Players),
    SoundEvent::new("random.chestclosed", SoundCategory::Blocks),
    SoundEvent::new("random.chestopen", SoundCategory::Blocks),
    SoundEvent::new("random.click", SoundCategory::Master),
    SoundEvent::new("random.door_close", SoundCategory::Blocks),
    SoundEvent::new("random.door_open", SoundCategory::Blocks),
    SoundEvent::new("random.drink", SoundCategory::Players),
    SoundEvent::new("random.eat", SoundCategory::Players),
    SoundEvent::new("random.explode", SoundCategory::Blocks),
    SoundEvent::new("random.fizz", SoundCategory::Blocks),
    SoundEvent::new("random.levelup", SoundCategory::Players),
    SoundEvent::new("random.orb", SoundCategory::Players),
    SoundEvent::new("random.pop", SoundCategory::Players),
    SoundEvent::new("random.splash", SoundCategory::Blocks),
    SoundEvent::new("random.successful_hit", SoundCategory::Players),
    SoundEvent::new("random.wood_click", SoundCategory::Blocks),
    SoundEvent::new("records.11", SoundCategory::Records),
    SoundEvent::new("records.13", SoundCategory::Records),
    SoundEvent::new("records.blocks", SoundCategory::Records),
    SoundEvent::new("records.cat", SoundCategory::Records),
    SoundEvent::new("records.chirp", SoundCategory::Records),
    SoundEvent::new("records.far", SoundCategory::Records),
    SoundEvent::new("records.mall", SoundCategory::Records),
    SoundEvent::new("records.mellohi", SoundCategory::Records),
    SoundEvent::new("records.stal", SoundCategory::Records),
    SoundEvent::new("records.strad", SoundCategory::Records),
    SoundEvent::new("records.wait", SoundCategory::Records),
    SoundEvent::new("records.ward", SoundCategory::Records),
    SoundEvent::new("step.cloth", SoundCategory::Blocks),
    SoundEvent::new("step.grass", SoundCategory::Blocks),
    SoundEvent::new("step.gravel", SoundCategory::Blocks),
    SoundEvent::new("step.ladder", SoundCategory::Blocks),
    SoundEvent::new("step.sand", SoundCategory::Blocks),
    SoundEvent::new("step.snow", SoundCategory::Blocks),
    SoundEvent::new("step.stone", SoundCategory::Blocks),
    SoundEvent::new("step.wood", SoundCategory::Blocks),
    SoundEvent::new("tile.piston.in", SoundCategory::Blocks),
    SoundEvent::new("tile.piston.out", SoundCategory::Blocks),
];

/// Number of registered vanilla sound events.
pub const SOUND_EVENT_COUNT: usize = SOUND_EVENTS.len();

/// Look up an event by name. A leading `minecraft:` is accepted and ignored.
pub fn lookup_event(name: &str) -> Option<&'static SoundEvent> {
    let name = name.strip_prefix("minecraft:").unwrap_or(name);
    SOUND_EVENTS
        .binary_search_by(|event| event.name.cmp(name))
        .ok()
        .map(|index| &SOUND_EVENTS[index])
}

/// Default category for an event, or `None` if the event is unknown.
pub fn event_category(name: &str) -> Option<SoundCategory> {
    lookup_event(name).map(|event| event.category)
}

/// Iterate over every event that belongs to `category`.
pub fn events_in_category(category: SoundCategory) -> impl Iterator<Item = &'static SoundEvent> {
    SOUND_EVENTS
        .iter()
        .filter(move |event| event.category == category)
}

/// Music events for a game state, if the state has music.
pub fn music_event_for(state: MusicState) -> &'static str {
    state.sound_name()
}

/// Resolve a music event name back to its state.
pub fn music_state_for(event: &str) -> Option<MusicState> {
    MusicState::ALL
        .into_iter()
        .find(|state| state.sound_name() == event)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_unique_and_complete() {
        assert_eq!(SOUND_EVENTS.len(), 246);
        for pairs in SOUND_EVENTS.windows(2) {
            assert!(
                pairs[0].name < pairs[1].name,
                "{} !< {}",
                pairs[0].name,
                pairs[1].name
            );
        }
        for event in &SOUND_EVENTS {
            let found = lookup_event(event.name).expect("lookup");
            assert_eq!(found.name, event.name);
            assert_eq!(event.default_volume, 1.0);
            assert_eq!(event.default_pitch, 1.0);
            assert_eq!(event.attenuation_distance, 16.0);
        }
    }

    #[test]
    fn lookup_handles_namespace_and_unknown_names() {
        let dig = lookup_event("dig.stone").unwrap();
        assert_eq!(dig.category, SoundCategory::Blocks);
        assert_eq!(lookup_event("minecraft:dig.stone"), Some(dig));
        assert_eq!(lookup_event("does.not.exist"), None);
        assert_eq!(lookup_event(""), None);
        assert_eq!(
            lookup_event("music.game"),
            Some(
                &SOUND_EVENTS[SOUND_EVENTS
                    .binary_search_by(|e| e.name.cmp("music.game"))
                    .unwrap()]
            )
        );
    }

    #[test]
    fn categories_follow_vanilla_defaults() {
        let cat = |name: &str| event_category(name).unwrap();
        assert_eq!(cat("gui.button.press"), SoundCategory::Master);
        assert_eq!(cat("music.menu"), SoundCategory::Music);
        assert_eq!(cat("records.cat"), SoundCategory::Records);
        assert_eq!(cat("note.harp"), SoundCategory::Records);
        assert_eq!(cat("ambient.weather.rain"), SoundCategory::Weather);
        assert_eq!(cat("ambient.cave.cave"), SoundCategory::Ambient);
        assert_eq!(cat("dig.stone"), SoundCategory::Blocks);
        assert_eq!(cat("step.grass"), SoundCategory::Blocks);
        assert_eq!(cat("random.explode"), SoundCategory::Blocks);
        assert_eq!(cat("mob.zombie.say"), SoundCategory::Hostile);
        assert_eq!(cat("mob.creeper.say"), SoundCategory::Hostile);
        assert_eq!(cat("creeper.primed"), SoundCategory::Hostile);
        assert_eq!(cat("mob.cow.say"), SoundCategory::Neutral);
        assert_eq!(cat("mob.villager.idle"), SoundCategory::Neutral);
        assert_eq!(cat("game.player.hurt"), SoundCategory::Players);
        assert_eq!(cat("random.levelup"), SoundCategory::Players);
        assert_eq!(cat("game.neutral.hurt"), SoundCategory::Neutral);
        assert_eq!(cat("game.hostile.hurt"), SoundCategory::Hostile);
    }

    #[test]
    fn category_ids_and_names_round_trip() {
        for (index, category) in SoundCategory::ALL.into_iter().enumerate() {
            assert_eq!(category.index(), index);
            assert_eq!(category.id(), index as i32);
            assert_eq!(SoundCategory::from_name(category.name()), Some(category));
            assert_eq!(SoundCategory::from_name(&index.to_string()), Some(category));
        }
        assert_eq!(SoundCategory::from_name("bogus"), None);
        assert_eq!(
            SoundCategory::from_name("Music"),
            Some(SoundCategory::Music)
        );
        assert_eq!(SoundCategory::ALL[0].name(), "master");
        assert_eq!(SoundCategory::Blocks.name(), "block");
        assert_eq!(SoundCategory::Players.name(), "player");
        assert_eq!(SoundCategory::Records.name(), "record");
        assert!(SoundCategory::Master.is_master());
        assert!(!SoundCategory::Blocks.is_master());
    }

    #[test]
    fn every_category_is_used_by_at_least_one_event() {
        for category in SoundCategory::ALL {
            assert!(
                events_in_category(category).next().is_some(),
                "{category:?}"
            );
        }
        let total: usize = SoundCategory::ALL
            .into_iter()
            .map(|c| events_in_category(c).count())
            .sum();
        assert_eq!(total, SOUND_EVENT_COUNT);
    }

    #[test]
    fn music_events_map_both_ways() {
        for state in MusicState::ALL {
            let name = music_event_for(state);
            assert_eq!(music_state_for(name), Some(state));
            assert_eq!(event_category(name), Some(SoundCategory::Music));
        }
    }
}
