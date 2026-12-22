//! AI and physics constants plus small helpers shared by the entity tick loop.

use glam::DVec3;
use rand::Rng;
use rc_core::BlockAccess;

// Creeper (1.8.9 `EntityCreeper`): max fuse 30 ticks, explosion radius 3.0,
// swell goal triggers inside 3 blocks and resets outside 7 blocks.
pub const CREEPER_FUSE_TICKS: i32 = 30;
pub const CREEPER_EXPLOSION_POWER: f32 = 3.0;
pub const CREEPER_TRIGGER_RANGE_SQ: f64 = 9.0;
pub const CREEPER_DEFUSE_RANGE_SQ: f64 = 49.0;

// Melee and ranged AI.
pub const MELEE_COOLDOWN_TICKS: i32 = 20;
pub const SKELETON_SHOOT_INTERVAL: i32 = 40;
pub const SKELETON_RANGE: f64 = 15.0;
pub const SKELETON_STOP_RANGE: f64 = 8.0;
pub const SKELETON_ARROW_SPEED: f64 = 1.6;
/// Normal-difficulty skeleton aim error (vanilla `14 - difficulty * 4`).
pub const SKELETON_INACCURACY: f32 = 6.0;
pub const ARROW_BASE_DAMAGE: f64 = 2.0;
pub const ARROW_GRAVITY: f64 = 0.05;
pub const ARROW_DRAG: f64 = 0.99;
pub const ARROW_IN_WATER_DRAG: f64 = 0.6;
pub const ARROW_DESPAWN_TICKS: i32 = 1200;

// Item entities.
pub const ITEM_GRAVITY: f64 = 0.04;
pub const ITEM_DRAG: f64 = 0.98;
pub const ITEM_DESPAWN_AGE: i32 = 6000;
pub const ITEM_PICKUP_DELAY_DROP: i32 = 10;
pub const ITEM_PICKUP_DELAY_THROW: i32 = 40;
pub const ITEM_PICKUP_NEVER: i32 = -32768;
pub const ITEM_NO_PICKUP_OR_MERGE: i32 = 32767;

// Experience orbs.
pub const XP_GRAVITY: f64 = 0.03;
pub const XP_DRAG: f64 = 0.98;
pub const XP_ORB_DESPAWN_AGE: i32 = 6000;
pub const XP_ATTRACT_RANGE: f64 = 8.0;
pub const XP_ATTRACT_STRENGTH: f64 = 0.1;
pub const XP_GROUND_BOUNCE: f64 = 0.9;

// Explosives and falling blocks.
pub const TNT_DEFAULT_FUSE: i32 = 80;
pub const TNT_EXPLOSION_POWER: f32 = 4.0;
pub const FALLING_BLOCK_MAX_AGE: i32 = 600;

// Spawning and despawning.
pub const HOSTILE_DESPAWN_DISTANCE: f64 = 128.0;
pub const MOB_STEP_HEIGHT: f64 = 0.6;
pub const MOB_JUMP_VELOCITY: f64 = 0.42;

/// Melee reach between two entities of the given widths.
///
/// Vanilla `EntityAIAttackOnCollide` uses `width * 2.0` for the attacker's
/// range, which makes roughly 1.2 blocks for a zombie plus the target's own
/// half-width; we add 0.8 for the target radius and a small margin.
pub fn melee_reach(attacker_width: f64, target_width: f64) -> f64 {
    attacker_width + target_width * 0.5 + 0.8
}

/// True when the straight line between two points is not blocked by blocks.
pub fn has_line_of_sight(world: &dyn BlockAccess, from: DVec3, to: DVec3) -> bool {
    let delta = to - from;
    let distance = delta.length();
    if distance < 1.0e-9 {
        return true;
    }
    rc_physics::raycast_blocks(world, from, delta / distance, distance, false).is_none()
}

/// Yaw that points from `from` to `to` on the horizontal plane.
pub fn yaw_to(from: DVec3, to: DVec3) -> Option<f32> {
    let dx = to.x - from.x;
    let dz = to.z - from.z;
    if dx * dx + dz * dz < 1.0e-9 {
        return None;
    }
    Some(crate::entity::wrap_degrees(
        (dz.atan2(dx).to_degrees() - 90.0) as f32,
    ))
}

/// Pitch (degrees, positive down) from `from` to `to`.
pub fn pitch_to(from: DVec3, to: DVec3) -> f32 {
    let d = to - from;
    let horizontal = (d.x * d.x + d.z * d.z).sqrt();
    if horizontal < 1.0e-9 && d.y.abs() < 1.0e-9 {
        return 0.0;
    }
    crate::entity::wrap_degrees(-(d.y.atan2(horizontal).to_degrees()) as f32)
}

fn triangular<R: Rng>(rng: &mut R) -> f64 {
    rng.gen_range(-1.0..1.0) + rng.gen_range(-1.0..1.0)
}

/// Arrow velocity aimed from `from` toward `target` with vanilla inaccuracy.
///
/// Mirrors `EntityArrow.setAim`: the normalised direction gets a random
/// gaussian-like offset scaled by `0.0075 * inaccuracy`, then the whole vector
/// is scaled by `speed`.
pub fn aimed_velocity<R: Rng>(
    from: DVec3,
    target: DVec3,
    speed: f64,
    inaccuracy: f32,
    rng: &mut R,
) -> DVec3 {
    let delta = target - from;
    let len = delta.length();
    let dir = if len > 1.0e-9 {
        delta / len
    } else {
        DVec3::new(0.0, 0.0, 1.0)
    };
    let spread = 0.0075 * inaccuracy as f64;
    let noisy = dir + DVec3::new(triangular(rng), triangular(rng), triangular(rng)) * spread;
    noisy.normalize() * speed
}

/// Vanilla arrow damage: `ceil(speed * baseDamage)`, plus a random bonus on
/// critical hits (`rand.nextInt(damage / 2 + 2)`).
pub fn arrow_damage<R: Rng>(base_damage: f64, speed: f64, crit: bool, rng: &mut R) -> f32 {
    let mut damage = (speed * base_damage).ceil() as i32;
    if crit {
        damage += rng.gen_range(0..=(damage / 2 + 1));
    }
    damage.max(1) as f32
}

/// Whether a creeper should swell at the given squared distance to its target.
#[inline]
pub fn creeper_wants_swell(distance_sq: f64) -> bool {
    distance_sq < CREEPER_TRIGGER_RANGE_SQ
}

/// Whether a swelling creeper should reset because the target escaped.
#[inline]
pub fn creeper_should_defuse(distance_sq: f64) -> bool {
    distance_sq > CREEPER_DEFUSE_RANGE_SQ || !distance_sq.is_finite()
}

/// Explosion radius in blocks for a given explosion power.
#[inline]
pub fn explosion_radius(power: f32) -> f64 {
    power as f64 * 2.0
}

/// Damage from an explosion at `distance` from its centre.
///
/// Follows the 1.8.9 explosion formula shape: `(1 - d / (2 * power)) * 7 *
/// power`, clamped to zero outside the radius. Exposure is treated as 1.0.
pub fn explosion_damage(power: f32, distance: f64) -> f32 {
    let radius = explosion_radius(power);
    if distance >= radius || radius <= 0.0 {
        return 0.0;
    }
    (((1.0 - distance / radius) * 7.0 * power as f64).max(0.0)) as f32
}

/// Knockback impulse from an explosion at `distance` from the victim.
pub fn explosion_knockback(center: DVec3, victim: DVec3, power: f32) -> DVec3 {
    let radius = explosion_radius(power);
    let delta = victim - center;
    let distance = delta.length();
    if distance >= radius || distance < 1.0e-9 {
        return DVec3::ZERO;
    }
    let strength = 1.0 - distance / radius;
    let dir = delta / distance;
    dir * strength * (power as f64)
}

/// Random walking direction for passive mobs.
pub fn random_yaw<R: Rng>(rng: &mut R) -> f32 {
    rng.gen_range(-180.0..180.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::rngs::StdRng;
    use rand::SeedableRng;
    use rc_core::{BlockPos, BlockState};

    #[test]
    fn creeper_ranges_match_vanilla() {
        assert_eq!(CREEPER_FUSE_TICKS, 30);
        assert_eq!(CREEPER_EXPLOSION_POWER, 3.0);
        assert!(creeper_wants_swell(0.0));
        assert!(creeper_wants_swell(8.99));
        assert!(!creeper_wants_swell(9.0));
        assert!(!creeper_should_defuse(49.0));
        assert!(creeper_should_defuse(49.01));
        assert!(creeper_should_defuse(f64::INFINITY));
    }

    #[test]
    fn arrow_damage_uses_speed_and_crit_bonus() {
        let mut rng = StdRng::seed_from_u64(7);
        // Full-charge arrow: speed ~3, base 2 -> 6 damage.
        assert_eq!(arrow_damage(2.0, 3.0, false, &mut rng), 6.0);
        assert_eq!(arrow_damage(2.0, 1.6, false, &mut rng), 4.0);
        assert_eq!(arrow_damage(2.0, 0.1, false, &mut rng), 1.0);
        // Crits add 0..=(damage / 2 + 1) (vanilla nextInt(damage / 2 + 2)).
        for _ in 0..50 {
            let d = arrow_damage(2.0, 3.0, true, &mut rng);
            assert!((6.0..=10.0).contains(&d), "crit damage {d}");
        }
    }

    #[test]
    fn aimed_velocity_has_requested_speed_and_direction() {
        let mut rng = StdRng::seed_from_u64(11);
        let from = DVec3::new(0.5, 65.0, 0.5);
        let target = DVec3::new(6.5, 65.0, 0.5);
        let exact = aimed_velocity(from, target, 1.6, 0.0, &mut rng);
        assert!((exact.length() - 1.6).abs() < 1e-12);
        assert!((exact - DVec3::new(1.6, 0.0, 0.0)).length() < 1e-12);
        // Inaccuracy 6 should scatter the shot but keep its speed.
        let noisy = aimed_velocity(from, target, 1.6, 6.0, &mut rng);
        assert!((noisy.length() - 1.6).abs() < 1e-9);
        assert!((noisy - exact).length() > 0.0);
        // Tiny spread (difficulty-based) stays close to the ideal line.
        let tight = aimed_velocity(from, target, 1.6, 1.0, &mut rng);
        assert!((tight - exact).length() < 0.05);
        // Coincident points still produce a valid unit-based velocity.
        let flat = aimed_velocity(from, from, 1.6, 0.0, &mut rng);
        assert!((flat.length() - 1.6).abs() < 1e-12);
    }

    #[test]
    fn explosion_damage_and_knockback_fall_off_with_distance() {
        assert_eq!(explosion_damage(3.0, 6.0), 0.0);
        assert_eq!(explosion_damage(3.0, 10.0), 0.0);
        let near = explosion_damage(3.0, 0.5);
        let far = explosion_damage(3.0, 4.0);
        assert!(near > far && far > 0.0);
        assert!((explosion_damage(4.0, 0.0) - 28.0).abs() < 1e-6);
        let kb = explosion_knockback(DVec3::ZERO, DVec3::new(1.0, 0.0, 0.0), 3.0);
        assert!(kb.x > 0.0 && kb.y == 0.0);
        assert_eq!(
            explosion_knockback(DVec3::ZERO, DVec3::new(7.0, 0.0, 0.0), 3.0),
            DVec3::ZERO
        );
        assert_eq!(explosion_radius(4.0), 8.0);
    }

    #[test]
    fn line_of_sight_and_angles() {
        struct World;
        impl BlockAccess for World {
            fn block_state(&self, pos: BlockPos) -> BlockState {
                if pos.x == 3 && pos.y == 65 && pos.z == 0 {
                    BlockState::new(1, 0)
                } else {
                    BlockState::AIR
                }
            }
        }
        let from = DVec3::new(0.5, 65.0, 0.5);
        assert!(!has_line_of_sight(&World, from, DVec3::new(6.5, 65.0, 0.5)));
        assert!(has_line_of_sight(&World, from, DVec3::new(1.5, 65.0, 0.5)));
        assert!(has_line_of_sight(&World, from, from));
        assert_eq!(yaw_to(DVec3::ZERO, DVec3::ZERO), None);
        let yaw = yaw_to(DVec3::new(0.0, 0.0, 0.0), DVec3::new(0.0, 0.0, 5.0)).unwrap();
        assert!((yaw - 0.0).abs() < 1e-4);
        let yaw = yaw_to(DVec3::ZERO, DVec3::new(5.0, 0.0, 0.0)).unwrap();
        assert!((yaw + 90.0).abs() < 1e-4);
        assert!(pitch_to(DVec3::ZERO, DVec3::new(0.0, -5.0, 0.0)) > 89.0);
        assert!(pitch_to(DVec3::ZERO, DVec3::new(0.0, 5.0, 0.0)) < -89.0);
        assert_eq!(melee_reach(0.6, 0.6), 1.7);
        assert!(melee_reach(1.4, 0.6) > 1.7);
    }
}
