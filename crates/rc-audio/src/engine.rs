//! Audio engine: sound playback, category volumes, music and graceful
//! headless fallback.
//!
//! The engine owns an optional `rodio` output stream. When no output device
//! exists (servers, CI, a machine without sound hardware) every method is a
//! safe no-op that only updates statistics; nothing panics. Pure logic such as
//! variant selection, decoding, attenuation and music scheduling can be tested
//! without a device.

use std::io::Cursor;
use std::time::Duration;

use glam::Vec3;
use rc_resources::sound::pick_weighted;
use rc_resources::ResourcePack;
use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};

use crate::events::{lookup_event, SoundCategory};
use crate::music::{MusicState, MusicTick, MusicTicker};
use crate::spatial::{Listener, SoundInstance};

/// Errors returned by audio operations.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum AudioError {
    #[error("no audio output device is available")]
    NoDevice,
    #[error("no resource pack with sound assets is loaded")]
    NoResourcePack,
    #[error("unknown sound event: {0}")]
    UnknownEvent(String),
    #[error("sound resource error: {0}")]
    Resource(String),
    #[error("failed to decode audio: {0}")]
    Decode(String),
}

/// Handle for a sound started by the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SoundId(pub u64);

impl std::fmt::Display for SoundId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "sound#{}", self.0)
    }
}

/// Information about decoded audio data.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedInfo {
    pub channels: u16,
    pub sample_rate: u32,
    pub duration: Option<Duration>,
    /// Number of decoded samples (channels interleaved).
    pub samples: u64,
}

/// A sound resolved to concrete bytes, ready to play or inspect.
#[derive(Clone, Debug, PartialEq)]
pub struct PreparedSound {
    /// Canonical event name.
    pub event: String,
    /// Chosen file name from `sounds.json` (for example `random/click`).
    pub file: String,
    pub category: SoundCategory,
    /// Final gain after definition, category, master and distance scaling.
    pub volume: f32,
    /// Final playback speed after pitch clamping.
    pub pitch: f32,
    /// OGG (or WAV) bytes loaded from the resource pack or asset index.
    pub bytes: Vec<u8>,
}

/// Counters describing what the engine did. Useful for diagnostics and tests.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AudioStats {
    /// Playback requests (sounds and music) received.
    pub requested: u64,
    /// Sounds or music tracks that started on an output device.
    pub started: u64,
    /// Active sinks that were stopped explicitly.
    pub stopped: u64,
    /// Requests skipped because no output device is available.
    pub skipped_no_device: u64,
    /// Requests skipped because the effective volume was zero.
    pub skipped_muted: u64,
    /// Requests naming an event that is not in the vanilla table.
    pub unknown_events: u64,
    /// Requests whose sound data could not be loaded from the resource pack.
    pub missing_assets: u64,
    /// Requests whose audio data could not be decoded.
    pub decode_failures: u64,
    /// Sounds currently playing (finished sinks are removed by `cleanup`).
    pub active_sounds: usize,
}

struct Backend {
    _stream: OutputStream,
    handle: OutputStreamHandle,
}

struct ActiveSound {
    id: SoundId,
    category: SoundCategory,
    instance: SoundInstance,
    definition_volume: f32,
    sink: Sink,
}

struct ActiveMusic {
    sink: Sink,
    event: String,
    definition_volume: f32,
}

/// Decode arbitrary audio bytes (OGG Vorbis, WAV, FLAC, MP3) with `rodio`.
pub fn decode_info(bytes: &[u8]) -> Result<DecodedInfo, AudioError> {
    if bytes.is_empty() {
        return Err(AudioError::Decode("empty audio data".into()));
    }
    let decoder = Decoder::new(Cursor::new(bytes.to_vec()))
        .map_err(|error| AudioError::Decode(error.to_string()))?;
    let channels = decoder.channels();
    let sample_rate = decoder.sample_rate();
    let duration = decoder.total_duration();
    let samples = decoder.count() as u64;
    Ok(DecodedInfo {
        channels,
        sample_rate,
        duration,
        samples,
    })
}

/// The client audio engine.
pub struct AudioEngine {
    backend: Option<Backend>,
    pack: Option<ResourcePack>,
    master_volume: f32,
    category_volumes: [f32; 9],
    listener: Listener,
    active: Vec<ActiveSound>,
    music: Option<ActiveMusic>,
    ticker: MusicTicker,
    next_id: u64,
    rng: u64,
    stats: AudioStats,
    last_error: Option<String>,
}

impl Default for AudioEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioEngine {
    /// Create an engine backed by the default output device, if one exists.
    pub fn new() -> Self {
        let backend = match OutputStream::try_default() {
            Ok((stream, handle)) => Some(Backend {
                _stream: stream,
                handle,
            }),
            Err(error) => {
                tracing::info!("audio output unavailable, running silent: {error}");
                None
            }
        };
        Self::with_backend(backend)
    }

    /// Create an engine that never opens an output device. All calls succeed
    /// without sound and update statistics. Useful for tests and servers.
    pub fn headless() -> Self {
        Self::with_backend(None)
    }

    /// Create an engine with a resource pack already attached.
    pub fn with_resource_pack(pack: ResourcePack) -> Self {
        let mut engine = Self::new();
        engine.set_resource_pack(pack);
        engine
    }

    /// Create a headless engine with a resource pack already attached.
    pub fn headless_with_resource_pack(pack: ResourcePack) -> Self {
        let mut engine = Self::headless();
        engine.set_resource_pack(pack);
        engine
    }

    fn with_backend(backend: Option<Backend>) -> Self {
        Self {
            backend,
            pack: None,
            master_volume: 1.0,
            category_volumes: [1.0; 9],
            listener: Listener::default(),
            active: Vec::new(),
            music: None,
            ticker: MusicTicker::new(),
            next_id: 1,
            rng: 0x9E37_79B9_7F4A_7C15,
            stats: AudioStats::default(),
            last_error: None,
        }
    }

    /// Attach a resource pack used to resolve sound files.
    pub fn set_resource_pack(&mut self, pack: ResourcePack) {
        self.pack = Some(pack);
    }

    /// Attached resource pack, if any.
    pub fn resource_pack(&self) -> Option<&ResourcePack> {
        self.pack.as_ref()
    }

    /// True when an output device is open.
    pub fn has_output_device(&self) -> bool {
        self.backend.is_some()
    }

    /// True when sound can be heard: a device is open and the master volume is
    /// above zero.
    pub fn is_available(&self) -> bool {
        self.backend.is_some() && self.master_volume > 0.0
    }

    /// Last resource or decode error seen while playing, for diagnostics.
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// Current statistics.
    pub fn stats(&self) -> &AudioStats {
        &self.stats
    }

    /// Current listener.
    pub fn listener(&self) -> &Listener {
        &self.listener
    }

    /// Move the listener. Volumes of playing positional sounds are updated.
    pub fn update_listener(&mut self, listener: Listener) {
        self.listener = listener;
        self.refresh_active_volumes();
    }

    /// Master volume in `[0, 1]`. Returns the clamped value.
    pub fn set_master_volume(&mut self, volume: f32) -> f32 {
        let volume = clamp_volume(volume);
        self.master_volume = volume;
        self.category_volumes[SoundCategory::Master.index()] = volume;
        self.refresh_active_volumes();
        volume
    }

    /// Master volume currently set.
    pub fn master_volume(&self) -> f32 {
        self.master_volume
    }

    /// Category volume in `[0, 1]`. `Master` maps to the master volume.
    pub fn category_volume(&self, category: SoundCategory) -> f32 {
        if category.is_master() {
            self.master_volume
        } else {
            self.category_volumes[category.index()]
        }
    }

    /// Change a category volume. Returns the clamped value.
    pub fn set_category_volume(&mut self, category: SoundCategory, volume: f32) -> f32 {
        let volume = clamp_volume(volume);
        if category.is_master() {
            self.master_volume = volume;
        }
        self.category_volumes[category.index()] = volume;
        self.refresh_active_volumes();
        volume
    }

    /// Number of sounds currently tracked (call [`AudioEngine::cleanup`] to
    /// drop finished ones).
    pub fn active_sound_count(&self) -> usize {
        self.active.len()
    }

    /// True if the sound with this id is still tracked and not finished.
    pub fn is_playing(&self, id: SoundId) -> bool {
        self.active
            .iter()
            .any(|sound| sound.id == id && !sound.sink.empty())
    }

    /// Music currently playing, if any.
    pub fn now_playing_music(&self) -> Option<&str> {
        self.music
            .as_ref()
            .filter(|music| !music.sink.empty())
            .map(|music| music.event.as_str())
    }

    /// Background music scheduler.
    pub fn music_ticker(&self) -> &MusicTicker {
        &self.ticker
    }

    /// Play a vanilla sound event by name using its registry category and
    /// defaults. Returns `None` when the sound is unknown, muted, has no
    /// assets, or no device exists.
    pub fn play_sound(
        &mut self,
        event: &str,
        position: Option<Vec3>,
        volume: f32,
        pitch: f32,
    ) -> Option<SoundId> {
        self.stats.requested += 1;
        let Some(event_def) = lookup_event(event) else {
            self.stats.unknown_events += 1;
            return None;
        };
        let mut instance = SoundInstance::new(event_def.name, event_def.category)
            .with_volume(volume)
            .with_pitch(pitch)
            .with_attenuation_distance(event_def.attenuation_distance);
        instance.position = position;
        instance.relative = false;
        self.play_instance_inner(&instance, event_def.default_volume, event_def.default_pitch)
    }

    /// Play a non-positional sound with a category override (UI, music stingers).
    pub fn play_ui_sound(&mut self, event: &str, volume: f32, pitch: f32) -> Option<SoundId> {
        self.stats.requested += 1;
        let Some(event_def) = lookup_event(event) else {
            self.stats.unknown_events += 1;
            return None;
        };
        let instance = SoundInstance::ui(event_def.name, event_def.category)
            .with_volume(volume)
            .with_pitch(pitch);
        self.play_instance_inner(&instance, event_def.default_volume, event_def.default_pitch)
    }

    /// Play a prepared [`SoundInstance`] (position, relative flag, category
    /// and attenuation range control).
    pub fn play_instance(&mut self, instance: &SoundInstance) -> Option<SoundId> {
        self.stats.requested += 1;
        let (def_volume, def_pitch) = match lookup_event(&instance.event) {
            Some(event) => (event.default_volume, event.default_pitch),
            None => {
                self.stats.unknown_events += 1;
                return None;
            }
        };
        self.play_instance_inner(instance, def_volume, def_pitch)
    }

    fn play_instance_inner(
        &mut self,
        instance: &SoundInstance,
        event_default_volume: f32,
        event_default_pitch: f32,
    ) -> Option<SoundId> {
        // Muted requests are dropped before touching assets or the device.
        let category_factor = if instance.category.is_master() {
            1.0
        } else {
            self.category_volume(instance.category)
        };
        // This preliminary check uses the event's default volume. The final
        // gain is computed once the selected variant's volume is known.
        if self.master_volume <= 0.0
            || category_factor <= 0.0
            || event_default_volume <= 0.0
            || !instance.volume.is_finite()
            || instance.volume <= 0.0
            || instance.attenuation(&self.listener) <= 0.0
        {
            self.stats.skipped_muted += 1;
            return None;
        }

        if self.backend.is_none() {
            self.stats.skipped_no_device += 1;
            return None;
        }

        let (file, def_volume, def_pitch, bytes) = match self.select_sound(&instance.event) {
            Ok(selected) => selected,
            Err(error) => {
                self.record_resource_error(error);
                return None;
            }
        };
        let gain = instance.gain(
            def_volume * event_default_volume,
            category_factor,
            self.master_volume,
            &self.listener,
        );
        if gain.is_nan() || gain <= 0.0 {
            self.stats.skipped_muted += 1;
            return None;
        }
        let pitch = instance.effective_pitch(def_pitch * event_default_pitch);
        let decoder = match Decoder::new(Cursor::new(bytes)) {
            Ok(decoder) => decoder,
            Err(error) => {
                self.stats.decode_failures += 1;
                self.last_error = Some(format!("decode {} ({file}): {error}", instance.event));
                return None;
            }
        };
        let Some(backend) = self.backend.as_ref() else {
            self.stats.skipped_no_device += 1;
            return None;
        };
        let sink = match Sink::try_new(&backend.handle) {
            Ok(sink) => sink,
            Err(error) => {
                self.stats.skipped_no_device += 1;
                self.last_error = Some(format!("output stream lost: {error}"));
                return None;
            }
        };
        sink.set_volume(gain);
        sink.set_speed(pitch);
        sink.append(decoder);
        let id = SoundId(self.next_id);
        self.next_id = self.next_id.wrapping_add(1);
        self.active.push(ActiveSound {
            id,
            category: instance.category,
            instance: instance.clone(),
            definition_volume: def_volume * event_default_volume,
            sink,
        });
        self.stats.started += 1;
        self.stats.active_sounds = self.active.len();
        Some(id)
    }

    /// Resolve a sound event to concrete bytes and final gain/pitch without
    /// starting playback. Does not require an output device.
    pub fn prepare_sound(&mut self, instance: &SoundInstance) -> Result<PreparedSound, AudioError> {
        let event = lookup_event(&instance.event)
            .ok_or_else(|| AudioError::UnknownEvent(instance.event.clone()))?;
        let (file, def_volume, def_pitch, bytes) = self.select_sound(event.name)?;
        let category_factor = if instance.category.is_master() {
            1.0
        } else {
            self.category_volume(instance.category)
        };
        let volume = instance.gain(
            def_volume * event.default_volume,
            category_factor,
            self.master_volume,
            &self.listener,
        );
        let pitch = instance.effective_pitch(def_pitch * event.default_pitch);
        Ok(PreparedSound {
            event: event.name.to_string(),
            file,
            category: instance.category,
            volume,
            pitch,
            bytes,
        })
    }

    /// Select a weighted variant for `event` and load its file bytes.
    fn select_sound(&mut self, event: &str) -> Result<(String, f32, f32, Vec<u8>), AudioError> {
        let variants = {
            let pack = self.pack.as_ref().ok_or(AudioError::NoResourcePack)?;
            pack.sound_variants(event)
                .map_err(|error| AudioError::Resource(error.to_string()))?
        };
        let seed = self.next_random() as usize;
        let def = pick_weighted(&variants, seed);
        let pack = self.pack.as_ref().ok_or(AudioError::NoResourcePack)?;
        let bytes = pack
            .sound_file(&def.name)
            .map_err(|error| AudioError::Resource(error.to_string()))?;
        Ok((def.name, def.volume, def.pitch, bytes))
    }

    fn record_resource_error(&mut self, error: AudioError) {
        match error {
            AudioError::NoResourcePack => {
                self.stats.missing_assets += 1;
                self.last_error = Some("no resource pack loaded".into());
            }
            AudioError::Decode(message) => {
                self.stats.decode_failures += 1;
                self.last_error = Some(message);
            }
            other => {
                self.stats.missing_assets += 1;
                self.last_error = Some(other.to_string());
            }
        }
    }

    fn next_random(&mut self) -> u64 {
        let mut x = self.rng;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.rng = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Start a music event immediately, replacing any current track.
    pub fn play_music_event(&mut self, event: &str) -> bool {
        self.stats.requested += 1;
        let Some(event_def) = lookup_event(event) else {
            self.stats.unknown_events += 1;
            return false;
        };
        self.stop_music_sink();
        if self.backend.is_none() {
            self.stats.skipped_no_device += 1;
            return false;
        }
        let (file, def_volume, def_pitch, bytes) = match self.select_sound(event_def.name) {
            Ok(selected) => selected,
            Err(error) => {
                self.record_resource_error(error);
                return false;
            }
        };
        let gain = clamp_volume(def_volume * event_def.default_volume)
            * self.category_volume(SoundCategory::Music)
            * self.master_volume;
        if gain <= 0.0 {
            self.stats.skipped_muted += 1;
            return false;
        }
        let decoder = match Decoder::new(Cursor::new(bytes)) {
            Ok(decoder) => decoder,
            Err(error) => {
                self.stats.decode_failures += 1;
                self.last_error =
                    Some(format!("decode music {} ({file}): {error}", event_def.name));
                return false;
            }
        };
        let backend = self.backend.as_ref().expect("checked above");
        let sink = match Sink::try_new(&backend.handle) {
            Ok(sink) => sink,
            Err(error) => {
                self.stats.skipped_no_device += 1;
                self.last_error = Some(format!("output stream lost: {error}"));
                return false;
            }
        };
        sink.set_volume(gain);
        sink.set_speed(
            SoundInstance::ui(event_def.name, SoundCategory::Music)
                .effective_pitch(def_pitch * event_def.default_pitch),
        );
        sink.append(decoder);
        self.music = Some(ActiveMusic {
            sink,
            event: event_def.name.to_string(),
            definition_volume: def_volume * event_def.default_volume,
        });
        self.ticker.note_playing(event_def.name);
        self.stats.started += 1;
        true
    }

    /// Advance the background music scheduler by one game tick (20 Hz).
    ///
    /// `active` should be false while paused or unfocused; the ticker does
    /// not advance then. `state` selects the vanilla track and delays.
    pub fn tick_music(&mut self, state: MusicState, active: bool) -> MusicTick {
        if !active {
            return MusicTick::default();
        }
        self.cleanup_music();
        let current_playing = self
            .music
            .as_ref()
            .map(|music| !music.sink.empty() && music.event == state.sound_name())
            .unwrap_or(false);
        let tick = self.ticker.tick(state, current_playing);
        if tick.stop {
            self.stop_music_sink();
        }
        if let Some(event) = tick.play {
            self.stats.requested += 1;
            if self.backend.is_none() {
                self.stats.skipped_no_device += 1;
            } else if let Some(event_def) = lookup_event(event) {
                // `play_music_event` would count the request twice and reset
                // the ticker delay, so start the track directly here.
                self.start_music_for_ticker(event_def.name);
            }
        }
        tick
    }

    fn start_music_for_ticker(&mut self, event_name: &'static str) {
        self.stop_music_sink();
        self.ticker.note_playing(event_name);
        let Some(event_def) = lookup_event(event_name) else {
            return;
        };
        let event_name = event_def.name;
        let (file, def_volume, def_pitch, bytes) = match self.select_sound(event_name) {
            Ok(selected) => selected,
            Err(error) => {
                self.record_resource_error(error);
                return;
            }
        };
        let gain = clamp_volume(def_volume * event_def.default_volume)
            * self.category_volume(SoundCategory::Music)
            * self.master_volume;
        if gain <= 0.0 {
            self.stats.skipped_muted += 1;
            return;
        }
        let decoder = match Decoder::new(Cursor::new(bytes)) {
            Ok(decoder) => decoder,
            Err(error) => {
                self.stats.decode_failures += 1;
                self.last_error =
                    Some(format!("decode music {} ({file}): {error}", event_def.name));
                return;
            }
        };
        let Some(backend) = self.backend.as_ref() else {
            return;
        };
        let sink = match Sink::try_new(&backend.handle) {
            Ok(sink) => sink,
            Err(error) => {
                self.stats.skipped_no_device += 1;
                self.last_error = Some(format!("output stream lost: {error}"));
                return;
            }
        };
        sink.set_volume(gain);
        sink.set_speed(
            SoundInstance::ui(event_def.name, SoundCategory::Music)
                .effective_pitch(def_pitch * event_def.default_pitch),
        );
        sink.append(decoder);
        self.music = Some(ActiveMusic {
            sink,
            event: event_def.name.to_string(),
            definition_volume: def_volume * event_def.default_volume,
        });
        self.stats.started += 1;
    }

    /// Stop music playback and reset the ticker so the next call can start a
    /// track immediately when its delay is zero.
    pub fn stop_music(&mut self) {
        self.stop_music_sink();
        self.ticker.stop();
    }

    fn stop_music_sink(&mut self) {
        if let Some(music) = self.music.take() {
            music.sink.stop();
            self.stats.stopped += 1;
        }
    }

    fn cleanup_music(&mut self) {
        if let Some(music) = &self.music {
            if music.sink.empty() && !music.sink.is_paused() {
                if let Some(music) = self.music.take() {
                    music.sink.stop();
                    self.ticker.clear_current();
                }
            }
        }
    }

    /// Stop one sound by id. Returns true if it was tracked.
    pub fn stop_sound(&mut self, id: SoundId) -> bool {
        if let Some(index) = self.active.iter().position(|sound| sound.id == id) {
            let sound = self.active.remove(index);
            sound.sink.stop();
            self.stats.stopped += 1;
            self.stats.active_sounds = self.active.len();
            true
        } else {
            false
        }
    }

    /// Stop all active sounds but leave background music alone.
    pub fn stop_all_sounds(&mut self) {
        for sound in self.active.drain(..) {
            sound.sink.stop();
            self.stats.stopped += 1;
        }
        self.stats.active_sounds = 0;
    }

    /// Stop every sound and the music, and reset the music ticker.
    pub fn stop_all(&mut self) {
        self.stop_all_sounds();
        self.stop_music();
    }

    /// Remove finished sounds from the active list.
    pub fn cleanup(&mut self) {
        self.active.retain(|sound| !sound.sink.empty());
        self.stats.active_sounds = self.active.len();
        self.cleanup_music();
    }

    fn refresh_active_volumes(&self) {
        for sound in &self.active {
            let category_factor = if sound.category.is_master() {
                1.0
            } else {
                self.category_volume(sound.category)
            };
            let gain = sound.instance.gain(
                sound.definition_volume,
                category_factor,
                self.master_volume,
                &self.listener,
            );
            sound.sink.set_volume(gain);
        }
        if let Some(music) = &self.music {
            let gain = clamp_volume(music.definition_volume)
                * self.category_volume(SoundCategory::Music)
                * self.master_volume;
            music.sink.set_volume(gain);
        }
    }
}

fn clamp_volume(volume: f32) -> f32 {
    if volume.is_finite() {
        volume.clamp(0.0, 1.0)
    } else if volume.is_infinite() && volume.is_sign_positive() {
        1.0
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::SoundCategory;

    /// Build a tiny mono 16-bit PCM WAV file in memory.
    fn wav_mono(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut out = Vec::with_capacity(44 + data_len as usize);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(36 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVE");
        out.extend_from_slice(b"fmt ");
        out.extend_from_slice(&16u32.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes()); // PCM
        out.extend_from_slice(&1u16.to_le_bytes()); // mono
        out.extend_from_slice(&sample_rate.to_le_bytes());
        out.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
        out.extend_from_slice(&2u16.to_le_bytes()); // block align
        out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            out.extend_from_slice(&sample.to_le_bytes());
        }
        out
    }

    #[test]
    fn decode_info_reads_pcm_wav() {
        let samples: Vec<i16> = (0..800).map(|i| ((i * 97) % 2000 - 1000) as i16).collect();
        let wav = wav_mono(8000, &samples);
        let info = decode_info(&wav).unwrap();
        assert_eq!(info.channels, 1);
        assert_eq!(info.sample_rate, 8000);
        assert_eq!(info.samples, 800);
        let duration = info.duration.expect("wav duration");
        assert!((duration.as_secs_f64() - 0.1).abs() < 0.002, "{duration:?}");

        let stereo: Vec<i16> = (0..1600).map(|i| (i % 500) as i16 - 250).collect();
        let mut stereo_wav = wav_mono(16000, &stereo);
        // Patch channel count to 2 and the byte rate/block align fields.
        stereo_wav[22..24].copy_from_slice(&2u16.to_le_bytes());
        stereo_wav[28..32].copy_from_slice(&(16000u32 * 4).to_le_bytes());
        stereo_wav[32..34].copy_from_slice(&4u16.to_le_bytes());
        let info = decode_info(&stereo_wav).unwrap();
        assert_eq!(info.channels, 2);
        assert_eq!(info.sample_rate, 16000);
        assert_eq!(info.samples, 1600);
    }

    #[test]
    fn decode_info_rejects_garbage_and_empty_data() {
        assert!(matches!(decode_info(&[]), Err(AudioError::Decode(_))));
        assert!(matches!(
            decode_info(b"this is definitely not audio data"),
            Err(AudioError::Decode(_))
        ));
        let mut truncated = wav_mono(8000, &[0; 100]);
        truncated.truncate(20);
        assert!(matches!(
            decode_info(&truncated),
            Err(AudioError::Decode(_))
        ));
    }

    #[test]
    fn headless_engine_is_safe_and_tracks_stats() {
        let mut engine = AudioEngine::headless();
        assert!(!engine.has_output_device());
        assert!(!engine.is_available());

        assert_eq!(engine.play_sound("dig.stone", None, 1.0, 1.0), None);
        assert_eq!(engine.stats().requested, 1);
        assert_eq!(engine.stats().skipped_no_device, 1);

        assert_eq!(engine.play_ui_sound("gui.button.press", 1.0, 1.0), None);
        assert_eq!(engine.stats().requested, 2);
        assert_eq!(engine.stats().skipped_no_device, 2);

        assert_eq!(engine.play_sound("not.a.sound", None, 1.0, 1.0), None);
        assert_eq!(engine.stats().requested, 3);
        assert_eq!(engine.stats().unknown_events, 1);
        assert_eq!(engine.stats().skipped_no_device, 2);

        let instance =
            SoundInstance::new("mob.cow.say", SoundCategory::Neutral).at(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(engine.play_instance(&instance), None);
        assert_eq!(engine.stats().skipped_no_device, 3);
        assert_eq!(engine.stats().started, 0);
        assert_eq!(engine.active_sound_count(), 0);
        assert!(!engine.stop_sound(SoundId(1)));

        engine.update_listener(Listener::new(Vec3::new(5.0, 70.0, 5.0), 90.0, 12.0));
        assert_eq!(engine.listener().yaw, 90.0);
        engine.cleanup();
        engine.stop_all();
        engine.stop_all_sounds();
        engine.stop_music();
        assert_eq!(engine.stats().stopped, 0);
        assert_eq!(engine.now_playing_music(), None);
    }

    #[test]
    fn headless_engine_treats_muted_requests_as_muted() {
        let mut engine = AudioEngine::headless();
        engine.set_master_volume(0.0);
        assert_eq!(engine.play_sound("dig.stone", None, 1.0, 1.0), None);
        assert_eq!(engine.stats().skipped_muted, 1);
        assert_eq!(engine.stats().skipped_no_device, 0);

        engine.set_master_volume(1.0);
        engine.set_category_volume(SoundCategory::Blocks, 0.0);
        assert_eq!(engine.play_sound("dig.stone", None, 1.0, 1.0), None);
        assert_eq!(engine.stats().skipped_muted, 2);
        assert_eq!(engine.stats().skipped_no_device, 0);

        // A different category still reaches the device check.
        assert_eq!(engine.play_sound("mob.cow.say", None, 1.0, 1.0), None);
        assert_eq!(engine.stats().skipped_no_device, 1);

        // Zero volume or out of range is muted.
        assert_eq!(engine.play_sound("dig.stone", None, 0.0, 1.0), None);
        let far =
            SoundInstance::new("dig.stone", SoundCategory::Blocks).at(Vec3::new(100.0, 0.0, 0.0));
        assert_eq!(engine.play_instance(&far), None);
        assert_eq!(engine.stats().skipped_muted, 4);
        assert_eq!(engine.stats().skipped_no_device, 1);
    }

    #[test]
    fn volumes_clamp_and_master_category_stays_in_sync() {
        let mut engine = AudioEngine::headless();
        assert_eq!(engine.master_volume(), 1.0);
        for category in SoundCategory::ALL {
            assert_eq!(engine.category_volume(category), 1.0, "{category:?}");
        }
        assert_eq!(engine.set_master_volume(0.4), 0.4);
        assert_eq!(engine.master_volume(), 0.4);
        assert_eq!(engine.category_volume(SoundCategory::Master), 0.4);
        assert_eq!(engine.category_volume(SoundCategory::Music), 1.0);

        assert_eq!(engine.set_master_volume(5.0), 1.0);
        assert_eq!(engine.set_master_volume(-2.0), 0.0);
        assert_eq!(engine.set_master_volume(f32::NAN), 0.0);
        assert_eq!(engine.set_master_volume(f32::INFINITY), 1.0);

        assert_eq!(engine.set_category_volume(SoundCategory::Music, 0.25), 0.25);
        assert_eq!(engine.category_volume(SoundCategory::Music), 0.25);
        assert_eq!(engine.master_volume(), 1.0);
        assert_eq!(engine.set_category_volume(SoundCategory::Master, 0.7), 0.7);
        assert_eq!(engine.master_volume(), 0.7);
        assert_eq!(engine.category_volume(SoundCategory::Master), 0.7);
        assert_eq!(engine.set_category_volume(SoundCategory::Hostile, 9.0), 1.0);
        assert_eq!(engine.category_volume(SoundCategory::Hostile), 1.0);
        assert_eq!(
            engine.set_category_volume(SoundCategory::Hostile, -1.0),
            0.0
        );
    }

    #[test]
    fn prepare_sound_requires_known_event_and_pack() {
        let mut engine = AudioEngine::headless();
        let instance = SoundInstance::new("not.a.sound", SoundCategory::Blocks);
        assert_eq!(
            engine.prepare_sound(&instance),
            Err(AudioError::UnknownEvent("not.a.sound".into()))
        );
        let instance = SoundInstance::new("dig.stone", SoundCategory::Blocks);
        assert_eq!(
            engine.prepare_sound(&instance),
            Err(AudioError::NoResourcePack)
        );
        // Preparing never touches the output device or changes its own stats.
        assert_eq!(engine.stats(), &AudioStats::default());
    }

    #[test]
    fn prepare_sound_handles_missing_assets_gracefully() {
        // A directory pack with sounds.json but no sound files.
        let dir = tempfile::tempdir().unwrap();
        let sounds_dir = dir.path().join("assets/minecraft");
        std::fs::create_dir_all(&sounds_dir).unwrap();
        std::fs::write(
            sounds_dir.join("sounds.json"),
            r#"{"dig.stone":{"sounds":[{"name":"dig/stone1","type":"file"}]}}"#,
        )
        .unwrap();
        let pack = ResourcePack::open(dir.path()).unwrap();
        let mut engine = AudioEngine::headless_with_resource_pack(pack);
        let instance = SoundInstance::new("dig.stone", SoundCategory::Blocks);
        // `sounds.json` resolves, but the OGG file is absent in all layers.
        let error = engine.prepare_sound(&instance).unwrap_err();
        assert!(matches!(error, AudioError::Resource(_)), "{error:?}");
        // The event itself is still known and can be looked up.
        assert_eq!(engine.stats().requested, 0);
        assert!(engine.resource_pack().is_some());
    }

    #[test]
    fn music_tick_is_inert_when_inactive_or_headless() {
        let mut engine = AudioEngine::headless();
        let tick = engine.tick_music(MusicState::Menu, false);
        assert!(tick.is_empty());
        assert_eq!(engine.music_ticker().delay(), 100);

        // Menu delay starts at 100 ticks. Advance until the ticker fires.
        let mut fired = None;
        for tick_index in 1..=200 {
            let tick = engine.tick_music(MusicState::Menu, true);
            if let Some(event) = tick.play {
                fired = Some((tick_index, event));
                break;
            }
        }
        assert_eq!(fired, Some((101, "music.menu")));
        assert_eq!(engine.music_ticker().current(), Some("music.menu"));
        assert_eq!(
            engine.now_playing_music(),
            None,
            "headless has no music sink"
        );
        assert_eq!(engine.stats().requested, 1);
        assert_eq!(engine.stats().skipped_no_device, 1);

        // With no sink, the next tick sees the track as stopped and waits.
        let tick = engine.tick_music(MusicState::Menu, true);
        assert!(tick.is_empty());
        assert_eq!(engine.music_ticker().current(), None);
        let delay = engine.music_ticker().delay();
        assert!((20..=600).contains(&delay), "delay {delay}");
    }

    #[test]
    fn manual_music_event_validates_name_in_headless_mode() {
        let mut engine = AudioEngine::headless();
        assert!(!engine.play_music_event("bogus.music"));
        assert_eq!(engine.stats().unknown_events, 1);
        assert!(!engine.play_music_event("music.game"));
        assert_eq!(engine.stats().skipped_no_device, 1);
        assert!(!engine.play_music_event("music.menu"));
        assert_eq!(engine.stats().skipped_no_device, 2);
        assert_eq!(engine.now_playing_music(), None);
        assert_eq!(engine.music_ticker().current(), None);
    }

    #[test]
    fn wav_decode_info_reports_expected_sample_rate_with_varied_rates() {
        for rate in [8_000u32, 22_050, 44_100] {
            let samples: Vec<i16> = (0..rate / 100).map(|i| (i % 100) as i16).collect();
            let wav = wav_mono(rate, &samples);
            let info = decode_info(&wav).unwrap();
            assert_eq!(info.sample_rate, rate);
            assert_eq!(info.samples, (rate / 100) as u64);
            assert_eq!(info.channels, 1);
        }
    }
}
