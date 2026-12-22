//! Combat knockback and entity pushing, following 1.8.9 formulas.

use crate::player::PlayerState;
use glam::DVec3;

/// Anything that can receive knockback.
pub trait KnockbackTarget {
    fn position(&self) -> DVec3;
    fn motion(&self) -> DVec3;
    fn set_motion(&mut self, motion: DVec3);
}

impl KnockbackTarget for PlayerState {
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

/// Parameters for one melee knockback event.
#[derive(Clone, Copy, Debug)]
pub struct Knockback {
    /// Attacker position at the time of the hit.
    pub attacker_pos: DVec3,
    /// Attacker yaw in degrees (used for the sprint/knockback-enchantment push).
    pub attacker_yaw: f32,
    /// Whether the attacker was sprinting. Adds one extra knockback level.
    pub sprinting: bool,
    /// Knockback enchantment level.
    pub knockback_level: i32,
    /// Victim knockback resistance attribute, 0.0..=1.0.
    pub resistance: f64,
    /// Uniform `[0, 1)` roll (`rand.nextDouble()` in vanilla). The base push
    /// applies when `roll >= resistance`.
    pub resistance_roll: f64,
}

impl Default for Knockback {
    fn default() -> Self {
        Self {
            attacker_pos: DVec3::ZERO,
            attacker_yaw: 0.0,
            sprinting: false,
            knockback_level: 0,
            resistance: 0.0,
            resistance_roll: 0.0,
        }
    }
}

impl Knockback {
    /// Direction vector from victim to attacker used for the base 0.4 push.
    /// Vanilla picks random jitter when the two entities are almost coincident;
    /// we use the attacker's facing direction so the result is deterministic.
    fn base_direction(&self, victim_pos: DVec3) -> (f64, f64) {
        let mut dx = self.attacker_pos.x - victim_pos.x;
        let mut dz = self.attacker_pos.z - victim_pos.z;
        if dx * dx + dz * dz < 1.0e-4 {
            let yaw = (self.attacker_yaw as f64).to_radians();
            dx = -yaw.sin() * 0.01;
            dz = yaw.cos() * 0.01;
        }
        (dx, dz)
    }
}

/// Apply 1.8.9 `EntityLivingBase.knockBack` plus the attack-time extra push.
///
/// The base push halves existing motion, then adds `0.4` away from the
/// attacker and `+0.4` upward (vertical capped at `0.4`). Knockback resistance
/// can skip that base push. Independently, `sprinting + knockback_level` applies
/// extra levels: each level adds `0.5` along the attacker's facing direction
/// and `+0.1` upward. Returns true when the base push was applied.
pub fn apply_knockback<T: KnockbackTarget + ?Sized>(victim: &mut T, kb: &Knockback) -> bool {
    let mut motion = victim.motion();
    let base_applied = if kb.resistance_roll >= kb.resistance {
        let (dx, dz) = kb.base_direction(victim.position());
        let f = (dx * dx + dz * dz).sqrt();
        motion.x /= 2.0;
        motion.y /= 2.0;
        motion.z /= 2.0;
        motion.x -= dx / f * 0.4;
        motion.y += 0.4;
        motion.z -= dz / f * 0.4;
        if motion.y > 0.4000000059604645 {
            motion.y = 0.4000000059604645;
        }
        true
    } else {
        false
    };

    let levels = kb.knockback_level + i32::from(kb.sprinting);
    if levels > 0 {
        let yaw = kb.attacker_yaw * (std::f32::consts::PI / 180.0);
        motion.x += (-yaw.sin() * levels as f32 * 0.5) as f64;
        motion.y += 0.1;
        motion.z += (yaw.cos() * levels as f32 * 0.5) as f64;
    }

    victim.set_motion(motion);
    base_applied
}

/// Full attack-time knockback between two players.
///
/// Mirrors `EntityPlayer.attackTargetEntityWithCurrentItem`: the victim gets
/// the base knockback (unless resisted), sprinting adds one knockback level,
/// the attacker's horizontal motion is multiplied by `0.6` when extra knockback
/// levels are applied, and the attacker stops sprinting. That last part is what
/// makes W-tapping work with the separate client/server sprint flags.
pub fn apply_attack_knockback(
    attacker: &mut PlayerState,
    victim: &mut PlayerState,
    knockback_level: i32,
    resistance_roll: f64,
) -> bool {
    let levels = knockback_level + i32::from(attacker.sprinting);
    let kb = Knockback {
        attacker_pos: attacker.position,
        attacker_yaw: attacker.yaw,
        sprinting: attacker.sprinting,
        knockback_level,
        resistance: victim.knockback_resistance,
        resistance_roll,
    };
    let base_applied = apply_knockback(victim, &kb);
    if levels > 0 {
        attacker.motion.x *= 0.6;
        attacker.motion.z *= 0.6;
        attacker.set_sprinting(false);
    }
    base_applied
}

/// Velocity added to the other entity by one `Entity.applyEntityCollision`
/// call. Returns `None` when the entities are too close horizontally.
pub fn entity_push_vector(
    self_pos: DVec3,
    other_pos: DVec3,
    collision_reduction: f32,
) -> Option<DVec3> {
    let dx = other_pos.x - self_pos.x;
    let dz = other_pos.z - self_pos.z;
    let distance: f64 = (dx * dx + dz * dz).sqrt();
    if distance < 0.009999999776482582 {
        return None;
    }
    // Vanilla divides the offset by the distance and clamps that factor to
    // 1.0, so pairs closer than one block push less than 0.05.
    let scale = (1.0 / distance).min(1.0);
    let nx = dx * scale;
    let nz = dz * scale;
    let factor = 0.05000000074505806 * (1.0 - collision_reduction as f64);
    if factor <= 0.0 {
        return None;
    }
    Some(DVec3::new(nx * factor, 0.0, nz * factor))
}

/// Push two overlapping entities apart, matching `applyEntityCollision`.
/// `self_reduction` is the colliding entity's `entityCollisionReduction`.
/// Returns true when a push was applied.
pub fn push_entity_pair(
    self_pos: DVec3,
    self_motion: &mut DVec3,
    other_pos: DVec3,
    other_motion: &mut DVec3,
    self_reduction: f32,
) -> bool {
    if let Some(push) = entity_push_vector(self_pos, other_pos, self_reduction) {
        self_motion.x -= push.x;
        self_motion.z -= push.z;
        other_motion.x += push.x;
        other_motion.z += push.z;
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::PlayerState;

    fn player_at(x: f64, z: f64) -> PlayerState {
        PlayerState::new(DVec3::new(x, 64.0, z), 0.0, 0.0)
    }

    #[test]
    fn plain_hit_matches_measured_values() {
        let mut attacker = player_at(0.5, 0.5);
        let mut victim = player_at(0.5, 2.5);
        victim.motion = DVec3::new(0.0, -0.0784, 0.0);
        let base = apply_attack_knockback(&mut attacker, &mut victim, 0, 0.0);
        assert!(base);
        assert!((victim.motion.x).abs() < 1e-12);
        assert!((victim.motion.y - 0.3608).abs() < 1e-9);
        assert!((victim.motion.z - 0.4).abs() < 1e-9);
        assert!(!attacker.sprinting);
    }

    #[test]
    fn sprint_hit_matches_measured_values_and_stops_sprint() {
        let mut attacker = player_at(0.5, 0.5);
        attacker.sprinting = true;
        attacker.motion = DVec3::new(0.0, 0.0, 0.2);
        let mut victim = player_at(0.5, 2.5);
        victim.motion = DVec3::new(0.0, -0.0784, 0.0);
        apply_attack_knockback(&mut attacker, &mut victim, 0, 0.0);
        assert!((victim.motion.z - 0.9).abs() < 1e-9);
        assert!((victim.motion.y - 0.4608).abs() < 1e-9);
        assert!(!attacker.sprinting);
        assert!((attacker.motion.z - 0.12).abs() < 1e-9);
    }

    #[test]
    fn knockback_enchantment_adds_levels() {
        let mut attacker = player_at(0.5, 0.5);
        let mut victim = player_at(0.5, 2.5);
        apply_attack_knockback(&mut attacker, &mut victim, 2, 0.0);
        assert!((victim.motion.z - (0.4 + 1.0)).abs() < 1e-9);
        assert!((victim.motion.y - 0.5).abs() < 1e-9);
    }

    #[test]
    fn resistance_can_skip_base_push_but_not_extra_push() {
        let mut attacker = player_at(0.5, 0.5);
        let mut victim = player_at(0.5, 2.5);
        victim.knockback_resistance = 0.5;
        victim.motion = DVec3::new(0.0, 0.0, 0.0);
        let base = apply_attack_knockback(&mut attacker, &mut victim, 0, 0.2);
        assert!(!base);
        assert_eq!(victim.motion, DVec3::ZERO);

        attacker.sprinting = true;
        apply_attack_knockback(&mut attacker, &mut victim, 0, 0.2);
        assert!((victim.motion.z - 0.5).abs() < 1e-9);
        assert!((victim.motion.y - 0.1).abs() < 1e-9);
        assert!(!attacker.sprinting);
    }

    #[test]
    fn entity_push_is_opposite_and_halves_near_zero() {
        let mut a = DVec3::ZERO;
        let mut b = DVec3::ZERO;
        assert!(push_entity_pair(
            DVec3::new(0.0, 0.0, 0.0),
            &mut a,
            DVec3::new(1.0, 0.0, 0.0),
            &mut b,
            0.0
        ));
        assert!((a.x + 0.05).abs() < 1e-9);
        assert!((b.x - 0.05).abs() < 1e-9);
        let mut c = DVec3::ZERO;
        let mut d = DVec3::ZERO;
        assert!(!push_entity_pair(
            DVec3::ZERO,
            &mut c,
            DVec3::new(0.001, 0.0, 0.001),
            &mut d,
            0.0
        ));
    }
}
