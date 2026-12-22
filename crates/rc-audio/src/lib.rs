//! Positional sound, music and resource-pack audio playback for RustCraft 1.8.9.
//!
//! The crate is split into:
//!
//! * [`events`] — the 246 vanilla 1.8.9 sound events, their default sound
//!   categories and the [`SoundCategory`] enum,
//! * [`spatial`] — listener, [`SoundInstance`], pitch clamping, stereo pan and
//!   linear distance attenuation,
//! * [`music`] — the vanilla background [`MusicState`] delays and
//!   [`MusicTicker`],
//! * [`engine`] — [`AudioEngine`], which plays sounds through `rodio` and
//!   degrades to a safe no-op when no output device exists.
//!
//! Create [`AudioEngine::new`] in the client, attach a resource pack with
//! [`AudioEngine::set_resource_pack`], update the listener each frame with
//! [`AudioEngine::update_listener`], call [`AudioEngine::tick_music`] once per
//! game tick and call [`AudioEngine::play_sound`] for world events.

pub mod engine;
pub mod events;
pub mod music;
pub mod spatial;

pub use engine::{
    decode_info, AudioEngine, AudioError, AudioStats, DecodedInfo, PreparedSound, SoundId,
};
pub use events::{
    event_category, events_in_category, lookup_event, music_event_for, music_state_for,
    SoundCategory, SoundEvent, DEFAULT_ATTENUATION_DISTANCE, SOUND_EVENTS, SOUND_EVENT_COUNT,
};
pub use music::{MusicState, MusicTick, MusicTicker};
pub use spatial::{distance_attenuation, Listener, SoundInstance, EAR_OFFSET};
