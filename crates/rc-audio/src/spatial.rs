//! Listener, sound instance, panning and distance attenuation.
//!
//! Volume follows the 1.8.9 `SoundManager.playSound` rules:
//!
//! * a sound's volume is clamped to `[0, 1]` before category and master
//!   multipliers are applied,
//! * a sound at a position is audible within a linear range of 16 blocks
//!   (`16.0F`, multiplied by the raw volume when that volume is above 1),
//! * within one block the sound has full volume, then volume falls linearly
//!   to zero at the end of its range,
//! * pitch is clamped to `[0.5, 2.0]`.

use glam::Vec3;

/// A point in the world, in blocks (feet position of the listener).
pub const EAR_OFFSET: f32 = 0.1;

/// The listener used for attenuation and stereo panning.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    /// Listener position (normally the player's eye position).
    pub position: Vec3,
    /// Body yaw in degrees. `0` faces `+Z` (south), `90` faces `-X` (west).
    pub yaw: f32,
    /// Head pitch in degrees, `-90` looks straight up.
    pub pitch: f32,
}

impl Default for Listener {
    fn default() -> Self {
        Self::new(Vec3::ZERO, 0.0, 0.0)
    }
}

impl Listener {
    pub const fn new(position: Vec3, yaw: f32, pitch: f32) -> Self {
        Self {
            position,
            yaw,
            pitch,
        }
    }

    pub fn at(position: Vec3) -> Self {
        Self::new(position, 0.0, 0.0)
    }

    pub fn with_position(mut self, position: Vec3) -> Self {
        self.position = position;
        self
    }

    pub fn with_rotation(mut self, yaw: f32, pitch: f32) -> Self {
        self.yaw = yaw;
        self.pitch = pitch;
        self
    }

    /// Unit vector the listener looks along.
    pub fn forward(&self) -> Vec3 {
        let yaw = self.yaw.to_radians();
        let pitch = self.pitch.to_radians();
        Vec3::new(
            -yaw.sin() * pitch.cos(),
            -pitch.sin(),
            yaw.cos() * pitch.cos(),
        )
    }

    /// Unit vector pointing to the listener's right ear.
    pub fn right(&self) -> Vec3 {
        let yaw = self.yaw.to_radians();
        Vec3::new(-yaw.cos(), 0.0, -yaw.sin())
    }

    /// Unit vector pointing to the listener's left ear.
    pub fn left(&self) -> Vec3 {
        -self.right()
    }

    /// World positions of the right and left ears, separated by `2 * EAR_OFFSET`.
    pub fn ear_positions(&self) -> (Vec3, Vec3) {
        let offset = self.right() * EAR_OFFSET;
        (self.position + offset, self.position - offset)
    }
}

/// Linear distance attenuation used by the 1.8.9 sound engine.
///
/// `distance <= 1` is heard at full volume; the volume then falls linearly to
/// zero at `max_distance`. Distances beyond the range are silent. A non-positive
/// range is always silent for distance > 1.
pub fn distance_attenuation(distance: f32, max_distance: f32) -> f32 {
    if distance.is_nan() || max_distance.is_nan() {
        return 0.0;
    }
    let distance = distance.max(0.0);
    if distance <= 1.0 {
        return 1.0;
    }
    if max_distance <= 1.0 || distance >= max_distance {
        return 0.0;
    }
    (1.0 - (distance - 1.0) / (max_distance - 1.0)).clamp(0.0, 1.0)
}

/// A single sound playback request.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundInstance {
    /// Sound event name (for example `dig.stone`).
    pub event: String,
    /// Playback category.
    pub category: super::SoundCategory,
    /// World position, or `None` for menu/UI sounds.
    pub position: Option<Vec3>,
    /// Position is relative to the listener (positional record with relative flag).
    pub relative: bool,
    /// Requested volume multiplier (may be above 1; the engine scales the range).
    pub volume: f32,
    /// Requested pitch multiplier.
    pub pitch: f32,
    /// Linear hearing range in blocks before the volume multiplier is applied.
    pub attenuation_distance: f32,
}

impl SoundInstance {
    pub fn new(event: impl Into<String>, category: super::SoundCategory) -> Self {
        Self {
            event: event.into(),
            category,
            position: None,
            relative: false,
            volume: 1.0,
            pitch: 1.0,
            attenuation_distance: super::DEFAULT_ATTENUATION_DISTANCE,
        }
    }

    /// A non-positional sound (menu, UI, music).
    pub fn ui(event: impl Into<String>, category: super::SoundCategory) -> Self {
        Self::new(event, category)
    }

    /// A sound at a fixed world position.
    pub fn at(mut self, position: Vec3) -> Self {
        self.position = Some(position);
        self.relative = false;
        self
    }

    /// A positional sound whose coordinates are relative to the listener.
    pub fn relative_to(mut self, offset: Vec3) -> Self {
        self.position = Some(offset);
        self.relative = true;
        self
    }

    pub fn with_category(mut self, category: super::SoundCategory) -> Self {
        self.category = category;
        self
    }

    pub fn with_volume(mut self, volume: f32) -> Self {
        self.volume = volume;
        self
    }

    pub fn with_pitch(mut self, pitch: f32) -> Self {
        self.pitch = pitch;
        self
    }

    pub fn with_attenuation_distance(mut self, distance: f32) -> Self {
        self.attenuation_distance = distance;
        self
    }

    /// Hearing range in blocks. Vanilla scales the range by the raw volume
    /// when the volume is above one (`SoundManager.playSound`).
    pub fn effective_range(&self) -> f32 {
        if self.volume > 1.0 {
            self.attenuation_distance * self.volume
        } else {
            self.attenuation_distance
        }
    }

    /// World-space position of the sound for the given listener.
    pub fn world_position(&self, listener: &Listener) -> Option<Vec3> {
        self.position.map(|position| {
            if self.relative {
                listener.position + position
            } else {
                position
            }
        })
    }

    /// Distance from the listener, or `None` for non-positional sounds.
    pub fn distance_to(&self, listener: &Listener) -> Option<f32> {
        self.world_position(listener)
            .map(|position| position.distance(listener.position))
    }

    /// Distance attenuation factor in `[0, 1]`.
    pub fn attenuation(&self, listener: &Listener) -> f32 {
        match self.distance_to(listener) {
            Some(distance) => distance_attenuation(distance, self.effective_range()),
            None => 1.0,
        }
    }

    /// Pitch after the sound-definition pitch is applied and clamped to
    /// `[0.5, 2.0]` (`SoundManager.calculatePitch`). Non-finite input is 1.0.
    pub fn effective_pitch(&self, definition_pitch: f32) -> f32 {
        let pitch = self.pitch * definition_pitch;
        if pitch.is_finite() {
            pitch.clamp(0.5, 2.0)
        } else {
            1.0
        }
    }

    /// Final gain passed to the audio sink.
    ///
    /// `definition_volume` is the `volume` field from `sounds.json`.
    pub fn gain(
        &self,
        definition_volume: f32,
        category_volume: f32,
        master_volume: f32,
        listener: &Listener,
    ) -> f32 {
        let raw = self.volume * definition_volume;
        let raw = if raw.is_finite() {
            raw.clamp(0.0, 1.0)
        } else {
            0.0
        };
        let factor = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        (raw * factor(category_volume) * factor(master_volume) * self.attenuation(listener))
            .clamp(0.0, 1.0)
    }

    /// Stereo pan from `-1.0` (left ear) to `1.0` (right ear).
    /// Non-positional or zero-distance sounds pan to the centre.
    pub fn pan(&self, listener: &Listener) -> f32 {
        match self.distance_to(listener) {
            Some(distance) if distance > 1.0e-4 => {
                let direction =
                    (self.world_position(listener).unwrap() - listener.position) / distance;
                direction.dot(listener.right()).clamp(-1.0, 1.0)
            }
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SoundCategory;

    fn listener_south() -> Listener {
        Listener::new(Vec3::new(0.0, 64.0, 0.0), 0.0, 0.0)
    }

    #[test]
    fn attenuation_is_full_within_one_block_then_linear() {
        assert_eq!(distance_attenuation(0.0, 16.0), 1.0);
        assert_eq!(distance_attenuation(0.5, 16.0), 1.0);
        assert_eq!(distance_attenuation(1.0, 16.0), 1.0);
        assert!((distance_attenuation(8.5, 16.0) - 0.5).abs() < 1e-6);
        assert!((distance_attenuation(4.0, 16.0) - 0.8).abs() < 1e-6);
        assert_eq!(distance_attenuation(16.0, 16.0), 0.0);
        assert_eq!(distance_attenuation(20.0, 16.0), 0.0);
        assert_eq!(distance_attenuation(5.0, 0.0), 0.0);
        assert_eq!(distance_attenuation(f32::NAN, 16.0), 0.0);
    }

    #[test]
    fn positional_instances_attenuate_from_listener() {
        let listener = listener_south();
        let near =
            SoundInstance::new("dig.stone", SoundCategory::Blocks).at(Vec3::new(0.5, 64.0, 0.5));
        assert_eq!(near.attenuation(&listener), 1.0);
        let far =
            SoundInstance::new("dig.stone", SoundCategory::Blocks).at(Vec3::new(0.0, 64.0, 8.5));
        assert!((far.attenuation(&listener) - 0.5).abs() < 1e-6);
        let beyond =
            SoundInstance::new("dig.stone", SoundCategory::Blocks).at(Vec3::new(0.0, 64.0, 16.0));
        assert_eq!(beyond.attenuation(&listener), 0.0);
        assert_eq!(beyond.distance_to(&listener), Some(16.0));
    }

    #[test]
    fn non_positional_sounds_never_attenuate() {
        let listener = Listener::at(Vec3::new(100.0, 10.0, -50.0));
        let ui = SoundInstance::ui("gui.button.press", SoundCategory::Master);
        assert_eq!(ui.distance_to(&listener), None);
        assert_eq!(ui.attenuation(&listener), 1.0);
        assert_eq!(ui.pan(&listener), 0.0);
        assert_eq!(ui.gain(1.0, 1.0, 1.0, &listener), 1.0);
    }

    #[test]
    fn relative_sound_follows_listener() {
        let listener = Listener::new(Vec3::new(30.0, 70.0, -4.0), 45.0, 10.0);
        let rel = SoundInstance::new("mob.cow.say", SoundCategory::Neutral)
            .relative_to(Vec3::new(0.0, 0.0, 8.5));
        assert_eq!(rel.distance_to(&listener), Some(8.5));
        assert!((rel.attenuation(&listener) - 0.5).abs() < 1e-6);
        assert_eq!(
            rel.world_position(&listener),
            Some(Vec3::new(30.0, 70.0, 4.5))
        );
    }

    #[test]
    fn loud_requests_extend_range() {
        let listener = listener_south();
        let loud = SoundInstance::new("random.explode", SoundCategory::Blocks)
            .at(Vec3::new(0.0, 64.0, 16.0))
            .with_volume(2.0);
        assert_eq!(loud.effective_range(), 32.0);
        // At 16 blocks in a 32 block range: 1 - (16-1)/(32-1) = 16/31.
        let expected_atten = 16.0 / 31.0;
        assert!((loud.attenuation(&listener) - expected_atten).abs() < 1e-6);
        // The same position is silent without the extended range.
        let normal = SoundInstance::new("random.explode", SoundCategory::Blocks)
            .at(Vec3::new(0.0, 64.0, 16.0));
        assert_eq!(normal.attenuation(&listener), 0.0);
        // Raw volume is clamped to 1.0 before category and master multipliers.
        let gain = loud.gain(1.0, 0.5, 0.8, &listener);
        assert!((gain - 0.4 * expected_atten).abs() < 1e-6);
    }

    #[test]
    fn gain_applies_definition_category_and_master_volumes() {
        let listener = listener_south();
        let sound = SoundInstance::new("dig.stone", SoundCategory::Blocks)
            .at(Vec3::new(0.0, 64.0, 8.5))
            .with_volume(0.8);
        // 0.8 * 0.5 definition = 0.4, * 0.5 category * 0.5 master * 0.5 attenuation.
        let gain = sound.gain(0.5, 0.5, 0.5, &listener);
        assert!((gain - 0.05).abs() < 1e-6);
        assert_eq!(sound.gain(1.0, 1.0, 0.0, &listener), 0.0);
        assert_eq!(sound.gain(1.0, 0.0, 1.0, &listener), 0.0);
        // Negative or excessive category/master values clamp to 0..1.
        assert!(
            (sound.gain(1.0, 2.0, 1.0, &listener) - sound.gain(1.0, 1.0, 1.0, &listener)).abs()
                < 1e-6
        );
        assert_eq!(sound.gain(1.0, -1.0, 1.0, &listener), 0.0);
        assert_eq!(sound.gain(1.0, f32::NAN, 1.0, &listener), 0.0);
        assert_eq!(sound.gain(1.0, 1.0, f32::NAN, &listener), 0.0);
    }

    #[test]
    fn pitch_is_multiplied_and_clamped() {
        let sound = SoundInstance::new("mob.cow.say", SoundCategory::Neutral);
        let pitched = |pitch: f32| {
            SoundInstance::new("mob.cow.say", SoundCategory::Neutral).with_pitch(pitch)
        };
        assert_eq!(sound.effective_pitch(1.0), 1.0);
        assert_eq!(sound.effective_pitch(0.7), 0.7);
        assert_eq!(pitched(2.5).effective_pitch(1.0), 2.0);
        assert_eq!(pitched(0.1).effective_pitch(1.0), 0.5);
        assert!((pitched(1.2).effective_pitch(0.8) - 0.96).abs() < 1e-6);
        assert_eq!(pitched(f32::NAN).effective_pitch(1.0), 1.0);
        assert_eq!(pitched(f32::INFINITY).effective_pitch(1.0), 1.0);
    }

    #[test]
    fn listener_orientation_vectors() {
        let south = Listener::new(Vec3::ZERO, 0.0, 0.0);
        assert!((south.forward() - Vec3::new(0.0, 0.0, 1.0)).length() < 1e-5);
        assert!((south.right() - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
        assert!((south.left() - Vec3::new(1.0, 0.0, 0.0)).length() < 1e-5);

        let west = Listener::new(Vec3::ZERO, 90.0, 0.0);
        assert!((west.forward() - Vec3::new(-1.0, 0.0, 0.0)).length() < 1e-5);
        assert!((west.right() - Vec3::new(0.0, 0.0, -1.0)).length() < 1e-5);

        let up = Listener::new(Vec3::ZERO, 0.0, -90.0);
        assert!((up.forward() - Vec3::new(0.0, 1.0, 0.0)).length() < 1e-5);

        let (right_ear, left_ear) = south.ear_positions();
        assert!((right_ear - Vec3::new(-EAR_OFFSET, 0.0, 0.0)).length() < 1e-5);
        assert!((left_ear - Vec3::new(EAR_OFFSET, 0.0, 0.0)).length() < 1e-5);
    }

    #[test]
    fn pan_reports_side_of_sound() {
        let listener = listener_south(); // facing +Z, right is -X, left is +X
        let left =
            SoundInstance::new("mob.cow.say", SoundCategory::Neutral).at(Vec3::new(5.0, 64.0, 0.0));
        let right = SoundInstance::new("mob.cow.say", SoundCategory::Neutral)
            .at(Vec3::new(-5.0, 64.0, 0.0));
        let front =
            SoundInstance::new("mob.cow.say", SoundCategory::Neutral).at(Vec3::new(0.0, 64.0, 5.0));
        assert!((left.pan(&listener) + 1.0).abs() < 1e-5);
        assert!((right.pan(&listener) - 1.0).abs() < 1e-5);
        assert!(front.pan(&listener).abs() < 1e-5);
        let here = SoundInstance::new("mob.cow.say", SoundCategory::Neutral).at(listener.position);
        assert_eq!(here.pan(&listener), 0.0);
    }
}
