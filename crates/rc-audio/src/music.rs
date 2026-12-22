//! Background music state and ticker, ported from the 1.8.9 `MusicTicker`.
//!
//! The vanilla ticker keeps at most one music track. On a state change it
//! stops the current track and waits a random delay in `[0, max/2]`. When a
//! track finishes normally it waits a random delay in `[min, max]`, capped by
//! the previous delay. Tracks start immediately when the state is `EndDragon`
//! or `EndCredits` (whose delays are zero or maximal).

use std::time::{SystemTime, UNIX_EPOCH};

/// Music contexts (`MusicTicker.MusicType` in 1.8.9).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MusicState {
    Menu,
    Game,
    Creative,
    EndCredits,
    Nether,
    EndDragon,
    End,
}

impl MusicState {
    /// All states in vanilla enum order.
    pub const ALL: [MusicState; 7] = [
        MusicState::Menu,
        MusicState::Game,
        MusicState::Creative,
        MusicState::EndCredits,
        MusicState::Nether,
        MusicState::EndDragon,
        MusicState::End,
    ];

    /// `sounds.json` event played in this state.
    pub const fn sound_name(self) -> &'static str {
        match self {
            MusicState::Menu => "music.menu",
            MusicState::Game => "music.game",
            MusicState::Creative => "music.game.creative",
            MusicState::EndCredits => "music.game.end.credits",
            MusicState::Nether => "music.game.nether",
            MusicState::EndDragon => "music.game.end.dragon",
            MusicState::End => "music.game.end",
        }
    }

    /// Minimum delay in ticks between tracks (`MusicType.b()`).
    pub const fn min_delay_ticks(self) -> i32 {
        match self {
            MusicState::Menu => 20,
            MusicState::Game => 12_000,
            MusicState::Creative => 1_200,
            MusicState::EndCredits => i32::MAX,
            MusicState::Nether => 1_200,
            MusicState::EndDragon => 0,
            MusicState::End => 6_000,
        }
    }

    /// Maximum delay in ticks between tracks (`MusicType.c()`).
    pub const fn max_delay_ticks(self) -> i32 {
        match self {
            MusicState::Menu => 600,
            MusicState::Game => 24_000,
            MusicState::Creative => 3_600,
            MusicState::EndCredits => i32::MAX,
            MusicState::Nether => 3_600,
            MusicState::EndDragon => 0,
            MusicState::End => 24_000,
        }
    }

    /// True for states that are expected to loop/repeat a single cue.
    pub const fn is_boss_music(self) -> bool {
        matches!(self, MusicState::EndDragon)
    }
}

/// What one tick of the music ticker wants the audio engine to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MusicTick {
    /// Stop the currently playing track before starting a new one.
    pub stop: bool,
    /// Music event to start on this tick, if any.
    pub play: Option<&'static str>,
}

impl MusicTick {
    pub fn is_empty(&self) -> bool {
        !self.stop && self.play.is_none()
    }
}

/// Vanilla-style background music ticker. Call [`MusicTicker::tick`] once per
/// game tick (20 times per second).
#[derive(Clone, Debug)]
pub struct MusicTicker {
    current: Option<&'static str>,
    delay: i32,
    rng: u64,
}

impl Default for MusicTicker {
    fn default() -> Self {
        Self::new()
    }
}

impl MusicTicker {
    /// New ticker with a time-derived RNG seed and the vanilla initial delay.
    pub fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self::with_seed(seed)
    }

    /// New ticker with an explicit RNG seed (deterministic for tests).
    pub fn with_seed(seed: u64) -> Self {
        let rng = if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        };
        Self {
            current: None,
            delay: 100,
            rng,
        }
    }

    /// Track currently selected by the ticker, if any.
    pub fn current(&self) -> Option<&'static str> {
        self.current
    }

    /// Remaining delay before the next track starts.
    pub fn delay(&self) -> i32 {
        self.delay
    }

    /// Mark a track as playing without changing the RNG (for manual starts).
    pub fn note_playing(&mut self, event: &'static str) {
        self.current = Some(event);
        self.delay = i32::MAX;
    }

    /// Clear the current track without changing the delay. Used when a track
    /// ends on its own and the ticker has already scheduled the next delay.
    pub fn clear_current(&mut self) {
        self.current = None;
    }

    /// Clear the current track and reset the delay (vanilla `MusicTicker.stop`).
    pub fn stop(&mut self) {
        self.current = None;
        self.delay = 0;
    }

    /// Advance one tick for `state`. `current_playing` must be true only when
    /// the previously selected track is still audible.
    pub fn tick(&mut self, state: MusicState, current_playing: bool) -> MusicTick {
        let mut result = MusicTick::default();

        if let Some(track) = self.current {
            if track != state.sound_name() {
                result.stop = true;
                self.current = None;
                self.delay = self.next_bounded(0, state.max_delay_ticks() / 2);
            } else if !current_playing {
                self.current = None;
                let next = self.next_bounded(state.min_delay_ticks(), state.max_delay_ticks());
                self.delay = next.min(self.delay);
            }
        }

        if self.current.is_none() {
            let due = self.delay <= 0;
            self.delay = self.delay.saturating_sub(1);
            if due {
                self.note_playing(state.sound_name());
                result.play = Some(state.sound_name());
            }
        }

        result
    }

    /// Uniform integer in `[min, max]` like vanilla `MathHelper.getRandomIntegerInRange`.
    fn next_bounded(&mut self, min: i32, max: i32) -> i32 {
        if max <= min {
            return min;
        }
        let span = (max as i64 - min as i64 + 1) as u64;
        min + (self.next_u64() % span) as i32
    }

    /// Xorshift64* step: small, fast, deterministic and dependency-free.
    fn next_u64(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_delays_match_music_types() {
        assert_eq!(MusicState::Menu.sound_name(), "music.menu");
        assert_eq!(MusicState::Game.sound_name(), "music.game");
        assert_eq!(MusicState::Creative.sound_name(), "music.game.creative");
        assert_eq!(
            MusicState::EndCredits.sound_name(),
            "music.game.end.credits"
        );
        assert_eq!(MusicState::Nether.sound_name(), "music.game.nether");
        assert_eq!(MusicState::EndDragon.sound_name(), "music.game.end.dragon");
        assert_eq!(MusicState::End.sound_name(), "music.game.end");
        let expected = [
            (MusicState::Menu, 20, 600),
            (MusicState::Game, 12_000, 24_000),
            (MusicState::Creative, 1_200, 3_600),
            (MusicState::EndCredits, i32::MAX, i32::MAX),
            (MusicState::Nether, 1_200, 3_600),
            (MusicState::EndDragon, 0, 0),
            (MusicState::End, 6_000, 24_000),
        ];
        assert_eq!(MusicState::ALL.len(), expected.len());
        for (state, min, max) in expected {
            assert_eq!(state.min_delay_ticks(), min, "{state:?} min");
            assert_eq!(state.max_delay_ticks(), max, "{state:?} max");
            assert!(MusicState::ALL.contains(&state));
        }
    }

    #[test]
    fn delay_counts_down_then_starts_track_once() {
        let mut ticker = MusicTicker::with_seed(7);
        assert_eq!(ticker.delay(), 100);
        let mut first_tick = None;
        for tick in 1..=200i32 {
            let decision = ticker.tick(MusicState::Game, false);
            if decision.play.is_some() {
                first_tick = Some(tick);
                break;
            }
            assert!(!decision.stop);
        }
        // Initial delay is 100, so the first tick with delay <= 0 (after
        // decrementing 100 times) is tick 101.
        assert_eq!(first_tick, Some(101));
        assert_eq!(ticker.current(), Some("music.game"));
        assert_eq!(ticker.delay(), i32::MAX);

        // While the track plays, further ticks change nothing.
        for _ in 0..100 {
            assert!(ticker.tick(MusicState::Game, true).is_empty());
        }
        assert_eq!(ticker.current(), Some("music.game"));
    }

    #[test]
    fn finishing_track_waits_within_state_range() {
        let mut ticker = MusicTicker::with_seed(12345);
        ticker.note_playing("music.game");
        let decision = ticker.tick(MusicState::Game, false);
        assert!(!decision.stop);
        assert!(decision.play.is_none());
        assert_eq!(ticker.current(), None);
        assert!(
            (12_000..=24_000).contains(&ticker.delay()),
            "delay {}",
            ticker.delay()
        );

        // The next track starts exactly when the delay expires.
        let delay = ticker.delay();
        let mut tick_count = 0;
        loop {
            tick_count += 1;
            let d = ticker.tick(MusicState::Game, false);
            if d.play == Some("music.game") {
                break;
            }
            assert!(tick_count <= delay + 1);
        }
        assert_eq!(tick_count, delay + 1);
    }

    #[test]
    fn state_change_stops_track_and_waits_within_half_range() {
        let mut ticker = MusicTicker::with_seed(99);
        ticker.note_playing("music.game");
        let d = ticker.tick(MusicState::Creative, true);
        assert!(d.stop, "track change must stop the old track");
        assert_eq!(ticker.current().is_some(), d.play.is_some());
        if d.play.is_none() {
            // The new state waits a random delay in [0, max/2]. The ticker
            // decrements once per tick, so the delay is now at least 1.
            assert_eq!(ticker.current(), None);
            let remaining = ticker.delay();
            assert!((1..=1_800).contains(&remaining), "delay {remaining}");
            // Even when `current_playing` is false after a stop, the new track
            // does not start before the delay expires.
            let remaining = remaining.max(0);
            for _ in 0..remaining {
                let d = ticker.tick(MusicState::Creative, false);
                assert!(d.is_empty(), "{d:?}");
            }
            let d = ticker.tick(MusicState::Creative, false);
            assert_eq!(d.play, Some("music.game.creative"));
        }
        assert_eq!(ticker.current(), Some("music.game.creative"));
    }

    #[test]
    fn end_dragon_starts_immediately_and_stays() {
        let mut ticker = MusicTicker::with_seed(3);
        ticker.stop();
        let d = ticker.tick(MusicState::EndDragon, false);
        assert_eq!(d.play, Some("music.game.end.dragon"));
        assert!(!d.stop);
        for _ in 0..50 {
            let d = ticker.tick(MusicState::EndDragon, true);
            assert!(d.is_empty());
        }
        assert_eq!(ticker.current(), Some("music.game.end.dragon"));
    }

    #[test]
    fn stop_resets_delay_and_seed_is_deterministic() {
        let mut a = MusicTicker::with_seed(55);
        let mut b = MusicTicker::with_seed(55);
        a.note_playing("music.menu");
        b.note_playing("music.menu");
        let da = a.tick(MusicState::Nether, false);
        let db = b.tick(MusicState::Nether, false);
        assert_eq!(da, db);
        assert_eq!(a.delay(), b.delay());
        a.stop();
        assert_eq!(a.current(), None);
        assert_eq!(a.delay(), 0);
        // With delay 0 the menu track starts on the very first tick.
        let d = a.tick(MusicState::Menu, false);
        assert_eq!(d.play, Some("music.menu"));
    }

    #[test]
    fn end_credits_waits_forever_after_track_ends() {
        let mut ticker = MusicTicker::with_seed(1);
        ticker.note_playing("music.game.end.credits");
        let d = ticker.tick(MusicState::EndCredits, false);
        assert!(d.is_empty());
        assert!(ticker.current().is_none());
        assert!(ticker.delay() >= i32::MAX - 1);
        for _ in 0..1000 {
            assert!(ticker.tick(MusicState::EndCredits, false).is_empty());
        }
        assert!(ticker.delay() > i32::MAX - 1002);
    }
}
