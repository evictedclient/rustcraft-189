//! Per-kind entity simulation for one 20 TPS game tick.
//!
//! `tick_entity` mutates one entity against a read-only world. Cross-entity
//! effects (melee hits, arrows, explosions) are emitted as `EntityAction`
//! values; `EntityManager` applies them after the entity is inserted back, so
//! there is never a mutable borrow across two entities.

use crate::ai;
use crate::entity::{ArrowPickup, Entity, EntityData, EntityId, MobData};
use crate::kind::{EntityClass, EntityKind};
use crate::manager::EntityEvent;
use crate::physics;
use glam::DVec3;
use rand::Rng;
use rc_core::{Aabb, BlockAccess, BlockPos};
use rc_physics::move_flying;

/// Immutable view of an entity for AI target selection during a tick.
#[derive(Clone, Debug)]
pub struct EntitySnapshot {
    pub id: EntityId,
    pub kind: EntityKind,
    pub position: DVec3,
    pub bbox: Aabb,
    pub is_player: bool,
    pub alive: bool,
    pub width: f64,
    pub eye_height: f64,
}

impl EntitySnapshot {
    #[inline]
    pub fn eye_position(&self) -> DVec3 {
        self.position + DVec3::new(0.0, self.eye_height, 0.0)
    }

    #[inline]
    pub fn center(&self) -> DVec3 {
        self.bbox.center()
    }
}

/// Snapshot list handed to each entity's tick.
pub struct TickContext<'a> {
    pub entities: &'a [EntitySnapshot],
}

impl<'a> TickContext<'a> {
    pub fn new(entities: &'a [EntitySnapshot]) -> Self {
        Self { entities }
    }

    pub fn get(&self, id: EntityId) -> Option<&'a EntitySnapshot> {
        self.entities.iter().find(|s| s.id == id && s.alive)
    }

    pub fn alive(&self) -> impl Iterator<Item = &'a EntitySnapshot> {
        self.entities.iter().filter(|s| s.alive)
    }

    /// Nearest living player within `max_distance` blocks (feet distance).
    pub fn nearest_player(&self, position: DVec3, max_distance: f64) -> Option<&'a EntitySnapshot> {
        let max_sq = max_distance * max_distance;
        let mut best: Option<(f64, &EntitySnapshot)> = None;
        for snap in self.entities.iter().filter(|s| s.alive && s.is_player) {
            let d = snap.position.distance_squared(position);
            if d <= max_sq && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, snap));
            }
        }
        best.map(|(_, s)| s)
    }

    /// Nearest living player other than `exclude`.
    pub fn nearest_player_excluding(
        &self,
        position: DVec3,
        max_distance: f64,
        exclude: Option<EntityId>,
    ) -> Option<&'a EntitySnapshot> {
        let max_sq = max_distance * max_distance;
        let mut best: Option<(f64, &EntitySnapshot)> = None;
        for snap in self
            .entities
            .iter()
            .filter(|s| s.alive && s.is_player && Some(s.id) != exclude)
        {
            let d = snap.position.distance_squared(position);
            if d <= max_sq && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, snap));
            }
        }
        best.map(|(_, s)| s)
    }
}

/// Cross-entity effects produced by `tick_entity`, applied by the manager.
#[derive(Clone, Debug, PartialEq)]
pub enum EntityAction {
    MeleeAttack {
        attacker: EntityId,
        target: EntityId,
        damage: f32,
        knockback_level: i32,
    },
    ShootArrow {
        owner: EntityId,
        position: DVec3,
        motion: DVec3,
        damage: f64,
        pickup: ArrowPickup,
        crit: bool,
    },
    Explode {
        entity: EntityId,
        position: DVec3,
        power: f32,
        fire: bool,
    },
}

/// Advance one entity by one tick.
pub fn tick_entity(
    entity: &mut Entity,
    world: &dyn BlockAccess,
    ctx: &TickContext<'_>,
    rng: &mut impl Rng,
    events: &mut Vec<EntityEvent>,
    actions: &mut Vec<EntityAction>,
) {
    let kind = entity.kind;
    entity.prev_position = entity.position;
    entity.prev_yaw = entity.yaw;
    entity.prev_pitch = entity.pitch;
    entity.prev_head_yaw = entity.head_yaw;
    entity.age = entity.age.wrapping_add(1);
    entity.ticks_existed = entity.ticks_existed.wrapping_add(1);
    if entity.hurt_time > 0 {
        entity.hurt_time -= 1;
    }
    if entity.invulnerable_time > 0 {
        entity.invulnerable_time -= 1;
    }
    if entity.portal_cooldown > 0 {
        entity.portal_cooldown -= 1;
    }
    match kind.class() {
        EntityClass::Player => {}
        EntityClass::Item => tick_item(entity, world),
        EntityClass::Experience => tick_xp_orb(entity, world, ctx),
        EntityClass::Projectile => {
            if kind == EntityKind::Arrow {
                tick_arrow(entity, world, events);
            } else {
                tick_thrown(entity, world, events);
            }
        }
        EntityClass::Tnt => tick_tnt(entity, world, events, actions),
        EntityClass::FallingBlock => tick_falling_block(entity, world, events),
        EntityClass::Boat => tick_boat(entity, world),
        EntityClass::Minecart => tick_minecart(entity, world),
        EntityClass::ArmorStand => tick_armor_stand(entity, world),
        EntityClass::Hostile | EntityClass::Passive | EntityClass::Ambient => {
            tick_mob(entity, world, ctx, rng, events, actions);
        }
        EntityClass::Hanging | EntityClass::Other => {}
    }
}

fn push_sound(
    events: &mut Vec<EntityEvent>,
    name: &'static str,
    position: DVec3,
    volume: f32,
    pitch: f32,
) {
    events.push(EntityEvent::Sound {
        name,
        position,
        volume,
        pitch,
    });
}

// ---------------------------------------------------------------------------
// Items and experience
// ---------------------------------------------------------------------------

/// Vanilla `EntityItem.onUpdate`: gravity 0.04, drag 0.98, block slipperiness
/// friction, bounce `-0.5 * motionY` on the ground, pickup delay countdown,
/// despawn at age 6000.
fn tick_item(entity: &mut Entity, world: &dyn BlockAccess) {
    let def = *entity.kind.def();
    let in_water = physics::in_water(world, entity.position, def.width, def.height);
    let Entity {
        position,
        motion,
        on_ground,
        data,
        removed,
        ..
    } = entity;
    let EntityData::Item(item) = data else {
        return;
    };
    if item.stack.is_empty() {
        *removed = true;
        return;
    }
    if item.pickup_delay > 0 && item.pickup_delay != ai::ITEM_NO_PICKUP_OR_MERGE {
        item.pickup_delay -= 1;
    }
    item.age = item.age.saturating_add(1);
    if item.age >= ai::ITEM_DESPAWN_AGE {
        *removed = true;
        return;
    }
    if in_water {
        motion.y += 0.03999999910593033;
    }
    motion.y -= ai::ITEM_GRAVITY;
    let res = physics::move_entity(
        world, *position, *motion, def.width, def.height, 0.0, *on_ground,
    );
    *position += res.delta;
    if res.hit_x.is_some() {
        motion.x = 0.0;
    }
    if res.hit_z.is_some() {
        motion.z = 0.0;
    }
    let friction = if res.on_ground {
        physics::slipperiness_below(world, *position, def.width) * 0.98
    } else {
        0.98
    };
    motion.x *= friction as f64;
    motion.y *= ai::ITEM_DRAG;
    motion.z *= friction as f64;
    if res.on_ground {
        motion.y *= -0.5;
        if motion.y.abs() < 0.005 {
            motion.y = 0.0;
        }
    }
    *on_ground = res.on_ground;
}

/// Vanilla `EntityXPOrb.onUpdate`: gravity 0.03, attraction toward the nearest
/// player within 8 blocks, drag 0.98, ground bounce `-0.9`, despawn at 6000.
fn tick_xp_orb(entity: &mut Entity, world: &dyn BlockAccess, ctx: &TickContext<'_>) {
    let def = *entity.kind.def();
    let in_water = physics::in_water(world, entity.position, def.width, def.height);
    let target: Option<(DVec3, DVec3)> = ctx
        .nearest_player(entity.position, ai::XP_ATTRACT_RANGE)
        .map(|p| (p.position, p.eye_position()));
    let Entity {
        position,
        motion,
        on_ground,
        data,
        removed,
        ..
    } = entity;
    let EntityData::XpOrb(orb) = data else {
        return;
    };
    if orb.pickup_delay > 0 {
        orb.pickup_delay -= 1;
    }
    if in_water {
        motion.y += 0.03999999910593033;
    }
    if let Some((player_pos, player_eye)) = target {
        let d = DVec3::new(
            player_pos.x - position.x,
            player_eye.y - position.y,
            player_pos.z - position.z,
        );
        let scaled = d / ai::XP_ATTRACT_RANGE;
        let len = scaled.length();
        if len > 1.0e-9 && len < 1.0 {
            let strength = 1.0 - len;
            motion.x += scaled.x / len * strength * strength * ai::XP_ATTRACT_STRENGTH;
            motion.y += scaled.y / len * strength * strength * ai::XP_ATTRACT_STRENGTH;
            motion.z += scaled.z / len * strength * strength * ai::XP_ATTRACT_STRENGTH;
        }
    }
    motion.y -= ai::XP_GRAVITY;
    let res = physics::move_entity(
        world, *position, *motion, def.width, def.height, 0.0, *on_ground,
    );
    *position += res.delta;
    if res.hit_x.is_some() {
        motion.x = 0.0;
    }
    if res.hit_z.is_some() {
        motion.z = 0.0;
    }
    let friction = if res.on_ground {
        physics::slipperiness_below(world, *position, def.width) * 0.98
    } else {
        0.98
    };
    motion.x *= friction as f64;
    motion.y *= ai::XP_DRAG;
    motion.z *= friction as f64;
    if res.on_ground {
        motion.y *= -ai::XP_GROUND_BOUNCE;
        if motion.y.abs() < 0.005 {
            motion.y = 0.0;
        }
    }
    *on_ground = res.on_ground;
    orb.age = orb.age.saturating_add(1);
    if orb.age >= ai::XP_ORB_DESPAWN_AGE {
        *removed = true;
    }
}

// ---------------------------------------------------------------------------
// Projectiles
// ---------------------------------------------------------------------------

/// Arrows: drag 0.99 (0.6 in water), gravity 0.05, stick into blocks.
fn tick_arrow(entity: &mut Entity, world: &dyn BlockAccess, events: &mut Vec<EntityEvent>) {
    let id = entity.id;
    let in_water = physics::in_water(world, entity.position, 0.5, 0.5);
    let Entity {
        position,
        motion,
        yaw,
        pitch,
        head_yaw,
        on_ground,
        data,
        removed,
        ..
    } = entity;
    let EntityData::Arrow(arrow) = data else {
        return;
    };
    arrow.life = arrow.life.saturating_add(1);
    if arrow.in_ground {
        if arrow.life >= ai::ARROW_DESPAWN_TICKS {
            *removed = true;
        }
        return;
    }
    let drag = if in_water {
        ai::ARROW_IN_WATER_DRAG
    } else {
        ai::ARROW_DRAG
    };
    motion.x *= drag;
    motion.y *= drag;
    motion.z *= drag;
    motion.y -= ai::ARROW_GRAVITY;
    let res = physics::move_entity(world, *position, *motion, 0.5, 0.5, 0.0, false);
    *position += res.delta;
    if res.collided_horizontally || res.collided_vertically {
        arrow.in_ground = true;
        *motion = DVec3::ZERO;
        *on_ground = true;
        events.push(EntityEvent::ArrowLanded {
            arrow: id,
            position: *position,
        });
        return;
    }
    if motion.length_squared() > 1.0e-12 {
        let horizontal = (motion.x * motion.x + motion.z * motion.z).sqrt();
        *yaw = motion.x.atan2(motion.z).to_degrees() as f32;
        *pitch = motion.y.atan2(horizontal).to_degrees() as f32;
        *head_yaw = *yaw;
    }
}

/// Thrown items (snowballs, eggs, pearls, potions, fireballs, ...).
fn tick_thrown(entity: &mut Entity, world: &dyn BlockAccess, events: &mut Vec<EntityEvent>) {
    let id = entity.id;
    let kind = entity.kind;
    let (gravity, drag) = match kind {
        EntityKind::Fireball | EntityKind::SmallFireball | EntityKind::WitherSkull => (0.0, 0.95),
        _ => (0.03, 0.99),
    };
    let Entity {
        position,
        motion,
        data,
        removed,
        ..
    } = entity;
    let EntityData::Thrown(thrown) = data else {
        return;
    };
    thrown.life = thrown.life.saturating_add(1);
    if in_liquid(world, *position) {
        *removed = true;
        return;
    }
    motion.y -= gravity;
    motion.x *= drag;
    motion.y *= drag;
    motion.z *= drag;
    let def = *kind.def();
    let res = physics::move_entity(world, *position, *motion, def.width, def.height, 0.0, false);
    *position += res.delta;
    if res.collided() || !(0.0..256.0).contains(&position.y) || thrown.life > 1200 {
        *removed = true;
        events.push(EntityEvent::ProjectileLanded {
            entity: id,
            kind,
            position: *position,
        });
    }
}

fn in_liquid(world: &dyn BlockAccess, position: DVec3) -> bool {
    let state = world.block_state(BlockPos::new(
        position.x.floor() as i32,
        position.y.floor() as i32,
        position.z.floor() as i32,
    ));
    rc_physics::is_liquid(state)
}

// ---------------------------------------------------------------------------
// TNT, falling blocks, boats and minecarts
// ---------------------------------------------------------------------------

fn tick_tnt(
    entity: &mut Entity,
    world: &dyn BlockAccess,
    events: &mut Vec<EntityEvent>,
    actions: &mut Vec<EntityAction>,
) {
    let id = entity.id;
    let Entity {
        position,
        motion,
        on_ground,
        data,
        removed,
        ..
    } = entity;
    let EntityData::PrimedTnt(tnt) = data else {
        return;
    };
    motion.y -= 0.03999999910593033;
    let res = physics::move_entity(world, *position, *motion, 0.98, 0.98, 0.0, *on_ground);
    *position += res.delta;
    *on_ground = res.on_ground;
    if res.hit_x.is_some() {
        motion.x = 0.0;
    }
    if res.hit_z.is_some() {
        motion.z = 0.0;
    }
    motion.x *= 0.98;
    motion.y *= 0.98;
    motion.z *= 0.98;
    if res.on_ground {
        motion.x *= 0.7;
        motion.z *= 0.7;
        motion.y *= -0.5;
        if motion.y.abs() < 0.005 {
            motion.y = 0.0;
        }
    }
    tnt.fuse -= 1;
    if tnt.fuse <= 0 {
        let center = *position + DVec3::new(0.0, 0.98 * 0.0625, 0.0);
        *removed = true;
        actions.push(EntityAction::Explode {
            entity: id,
            position: center,
            power: ai::TNT_EXPLOSION_POWER,
            fire: false,
        });
        push_sound(events, "random.explode", *position, 4.0, 1.0);
    }
}

fn tick_falling_block(entity: &mut Entity, world: &dyn BlockAccess, events: &mut Vec<EntityEvent>) {
    let id = entity.id;
    let Entity {
        position,
        motion,
        on_ground,
        data,
        removed,
        ..
    } = entity;
    let EntityData::FallingBlock(fall) = data else {
        return;
    };
    if fall.state.is_air() {
        *removed = true;
        return;
    }
    fall.age = fall.age.saturating_add(1);
    motion.y -= 0.03999999910593033;
    let res = physics::move_entity(world, *position, *motion, 0.98, 0.98, 0.0, *on_ground);
    *position += res.delta;
    *on_ground = res.on_ground;
    if res.hit_x.is_some() {
        motion.x = 0.0;
    }
    if res.hit_z.is_some() {
        motion.z = 0.0;
    }
    motion.x *= 0.98;
    motion.y *= 0.98;
    motion.z *= 0.98;
    if res.on_ground {
        motion.x *= 0.7;
        motion.z *= 0.7;
        motion.y *= -0.5;
        let block_pos = BlockPos::new(
            position.x.floor() as i32,
            position.y.floor() as i32,
            position.z.floor() as i32,
        );
        *removed = true;
        events.push(EntityEvent::BlockLanded {
            entity: id,
            position: block_pos,
            state: fall.state,
        });
        return;
    }
    if fall.age > 100 && (position.y < 1.0 || position.y > 256.0)
        || fall.age > ai::FALLING_BLOCK_MAX_AGE
    {
        *removed = true;
    }
}

fn tick_boat(entity: &mut Entity, world: &dyn BlockAccess) {
    let Entity {
        position,
        motion,
        on_ground,
        data,
        ..
    } = entity;
    let EntityData::Boat(boat) = data else {
        return;
    };
    let bbox = Aabb::from_entity(*position, 1.5, 0.6);
    let mut water_slices = 0;
    for i in 0..5 {
        let y0 = bbox.min.y + (bbox.max.y - bbox.min.y) * (i as f64) / 5.0 - 0.125;
        let y1 = bbox.min.y + (bbox.max.y - bbox.min.y) * ((i + 1) as f64) / 5.0 - 0.125;
        let slice = Aabb::new(
            DVec3::new(bbox.min.x, y0, bbox.min.z),
            DVec3::new(bbox.max.x, y1, bbox.max.z),
        );
        if physics::water_in_aabb(world, slice) {
            water_slices += 1;
        }
    }
    boat.water_level = water_slices as f64 / 5.0;
    if boat.water_level < 1.0 {
        motion.y += 0.04 * (2.0 * boat.water_level - 1.0);
    } else {
        if motion.y < 0.0 {
            motion.y /= 2.0;
        }
        motion.y += 0.007;
    }
    let res = physics::move_entity(world, *position, *motion, 1.5, 0.6, 0.0, *on_ground);
    *position += res.delta;
    if res.hit_x.is_some() {
        motion.x = 0.0;
    }
    if res.hit_z.is_some() {
        motion.z = 0.0;
    }
    *on_ground = res.on_ground;
    if res.on_ground {
        motion.x *= 0.5;
        motion.y *= 0.5;
        motion.z *= 0.5;
    }
    motion.x *= 0.99;
    motion.y *= 0.95;
    motion.z *= 0.99;
    if res.on_ground && motion.y.abs() < 0.005 {
        motion.y = 0.0;
    }
}

fn tick_minecart(entity: &mut Entity, world: &dyn BlockAccess) {
    let Entity {
        position,
        motion,
        on_ground,
        data,
        ..
    } = entity;
    let EntityData::Minecart(cart) = data else {
        return;
    };
    motion.y -= 0.03999999910593033;
    let res = physics::move_entity(world, *position, *motion, 0.98, 0.7, 0.0, *on_ground);
    *position += res.delta;
    *on_ground = res.on_ground;
    cart.in_ground = res.on_ground;
    if res.hit_x.is_some() {
        motion.x = 0.0;
    }
    if res.hit_z.is_some() {
        motion.z = 0.0;
    }
    if res.on_ground {
        motion.x *= 0.5;
        motion.z *= 0.5;
        motion.y *= -0.5;
        if motion.y.abs() < 0.005 {
            motion.y = 0.0;
        }
    }
    motion.x *= 0.95;
    motion.y *= 0.95;
    motion.z *= 0.95;
    if res.on_ground && motion.y.abs() < 0.005 {
        motion.y = 0.0;
    }
}

fn tick_armor_stand(entity: &mut Entity, world: &dyn BlockAccess) {
    let no_gravity = match &entity.data {
        EntityData::ArmorStand(a) => a.no_gravity,
        _ => false,
    };
    let Entity {
        position,
        motion,
        on_ground,
        ..
    } = entity;
    if !no_gravity {
        motion.y -= 0.08;
    }
    let res = physics::move_entity(world, *position, *motion, 0.5, 1.975, 0.0, *on_ground);
    *position += res.delta;
    *on_ground = res.on_ground;
    if res.hit_x.is_some() {
        motion.x = 0.0;
    }
    if res.hit_z.is_some() {
        motion.z = 0.0;
    }
    if res.collided_vertically {
        motion.y = 0.0;
    }
    let friction = if res.on_ground {
        physics::slipperiness_below(world, *position, 0.5) * 0.91
    } else {
        0.91
    };
    motion.x *= friction as f64;
    motion.z *= friction as f64;
    if !no_gravity && res.on_ground {
        motion.y = 0.0;
    }
}

// ---------------------------------------------------------------------------
// Mobs
// ---------------------------------------------------------------------------

fn face_position(position: DVec3, eye_height: f64, target: DVec3, yaw: &mut f32, pitch: &mut f32) {
    if let Some(y) = ai::yaw_to(position, target) {
        *yaw = y;
    }
    *pitch = ai::pitch_to(position + DVec3::new(0.0, eye_height, 0.0), target);
}

fn wander<R: Rng>(mob: &mut MobData, yaw: &mut f32, rng: &mut R) -> f32 {
    if mob.wander_ticks <= 0 {
        if rng.gen_bool(0.7) {
            *yaw = ai::random_yaw(rng);
            mob.wander_ticks = rng.gen_range(40..=100);
            mob.move_forward = 0.8;
        } else {
            mob.wander_ticks = rng.gen_range(20..=50);
            mob.move_forward = 0.0;
        }
    }
    mob.move_forward
}

fn tick_mob(
    entity: &mut Entity,
    world: &dyn BlockAccess,
    ctx: &TickContext<'_>,
    rng: &mut impl Rng,
    events: &mut Vec<EntityEvent>,
    actions: &mut Vec<EntityAction>,
) {
    let def = *entity.kind.def();
    let kind = entity.kind;
    let id = entity.id;
    let bbox = entity.bbox();
    let in_water = rc_physics::handle_water_movement(world, bbox);
    let in_lava = rc_physics::is_in_lava(world, bbox);
    let in_web = physics::in_cobweb(world, entity.position, def.width, def.height);

    let target_snap = ctx.nearest_player(entity.position, def.follow_range);

    let Entity {
        position,
        motion,
        yaw,
        pitch,
        head_yaw,
        on_ground,
        fire_ticks,
        air_ticks,
        data,
        health,
        removed,
        fall_distance,
        ..
    } = entity;
    let EntityData::Mob(mob) = data else {
        return;
    };
    if *health <= 0.0 {
        *removed = true;
        return;
    }
    if in_water {
        *fire_ticks = 0;
    } else if *fire_ticks > 0 {
        *fire_ticks -= 1;
    }
    if in_water {
        *air_ticks = air_ticks.saturating_sub(1).max(-20);
    } else if *air_ticks < 300 {
        *air_ticks = 300;
    }
    if mob.attack_cooldown > 0 {
        mob.attack_cooldown -= 1;
    }
    if mob.panic_ticks > 0 {
        mob.panic_ticks -= 1;
    }
    if mob.wander_ticks > 0 {
        mob.wander_ticks -= 1;
    }
    mob.target = target_snap.map(|s| s.id);

    let mut forward: f32 = 0.0;
    let mut explode: Option<EntityAction> = None;

    match kind {
        EntityKind::Creeper => {
            let (dist_sq, los) = match target_snap {
                Some(t) => {
                    let d2 = t.position.distance_squared(*position);
                    let eye = *position + DVec3::new(0.0, def.eye_height, 0.0);
                    let visible = d2 <= ai::CREEPER_TRIGGER_RANGE_SQ + 9.0
                        && ai::has_line_of_sight(world, eye, t.eye_position());
                    (d2, visible)
                }
                None => (f64::INFINITY, false),
            };
            let swell = mob.creeper_ignited
                || (target_snap.is_some() && ai::creeper_wants_swell(dist_sq) && los);
            if swell {
                if mob.creeper_fuse == 0 {
                    push_sound(events, "creeper.primed", *position, 1.0, 0.5);
                }
                mob.creeper_state = 1;
                mob.creeper_fuse = (mob.creeper_fuse + 1).min(ai::CREEPER_FUSE_TICKS);
            } else {
                mob.creeper_state = -1;
                mob.creeper_fuse = (mob.creeper_fuse - 1).max(0);
            }
            if mob.creeper_fuse >= ai::CREEPER_FUSE_TICKS {
                *removed = true;
                explode = Some(EntityAction::Explode {
                    entity: id,
                    position: *position,
                    power: ai::CREEPER_EXPLOSION_POWER,
                    fire: false,
                });
                push_sound(events, "random.explode", *position, 4.0, 1.0);
            } else if swell {
                if let Some(t) = target_snap {
                    face_position(*position, def.eye_height, t.eye_position(), yaw, pitch);
                }
                forward = 0.0;
            } else if let Some(t) = target_snap {
                face_position(*position, def.eye_height, t.eye_position(), yaw, pitch);
                forward = if dist_sq > ai::CREEPER_TRIGGER_RANGE_SQ {
                    1.0
                } else {
                    0.0
                };
            } else {
                forward = wander(mob, yaw, rng);
            }
        }
        EntityKind::Skeleton => {
            let mut shooting = false;
            let eye = *position + DVec3::new(0.0, def.eye_height, 0.0);
            if let Some(t) = target_snap {
                let dist = position.distance(t.position);
                let target_eye = t.eye_position();
                if dist <= ai::SKELETON_RANGE && ai::has_line_of_sight(world, eye, target_eye) {
                    shooting = true;
                    face_position(*position, def.eye_height, target_eye, yaw, pitch);
                    mob.bow_ticks += 1;
                    forward = if dist > ai::SKELETON_STOP_RANGE {
                        0.8
                    } else {
                        0.0
                    };
                    if mob.bow_ticks >= ai::SKELETON_SHOOT_INTERVAL {
                        let from = *position + DVec3::new(0.0, def.eye_height - 0.1, 0.0);
                        let velocity = ai::aimed_velocity(
                            from,
                            target_eye,
                            ai::SKELETON_ARROW_SPEED,
                            ai::SKELETON_INACCURACY,
                            rng,
                        );
                        actions.push(EntityAction::ShootArrow {
                            owner: id,
                            position: from,
                            motion: velocity,
                            damage: ai::ARROW_BASE_DAMAGE,
                            pickup: ArrowPickup::Disallowed,
                            crit: false,
                        });
                        push_sound(
                            events,
                            "random.bow",
                            *position,
                            1.0,
                            1.0 / (rng.gen::<f32>() * 0.4 + 0.8),
                        );
                        mob.bow_ticks = 0;
                    }
                }
            }
            if !shooting {
                mob.bow_ticks = (mob.bow_ticks - 2).max(0);
                if let Some(t) = target_snap {
                    face_position(*position, def.eye_height, t.eye_position(), yaw, pitch);
                    let dist = position.distance(t.position);
                    forward = if dist > 6.0 {
                        1.0
                    } else if dist > 3.0 {
                        0.5
                    } else {
                        0.0
                    };
                } else {
                    forward = wander(mob, yaw, rng);
                }
            }
        }
        k if k.is_hostile() => {
            if let Some(t) = target_snap {
                face_position(*position, def.eye_height, t.eye_position(), yaw, pitch);
                let dist = position.distance(t.position);
                let reach = ai::melee_reach(def.width, t.width);
                if dist <= reach {
                    forward = 0.0;
                    if mob.attack_cooldown <= 0 && def.attack_damage > 0.0 {
                        actions.push(EntityAction::MeleeAttack {
                            attacker: id,
                            target: t.id,
                            damage: def.attack_damage,
                            knockback_level: 0,
                        });
                        mob.attack_cooldown = ai::MELEE_COOLDOWN_TICKS;
                    }
                } else {
                    forward = 1.0;
                }
            } else {
                forward = wander(mob, yaw, rng);
            }
        }
        EntityKind::Bat => {
            // Simple bat wander: occasional upward flap when grounded.
            if let Some(t) = target_snap {
                let _ = t;
                forward = wander(mob, yaw, rng);
            } else {
                forward = wander(mob, yaw, rng);
            }
            if *on_ground && rng.gen_bool(0.2) {
                *motion = DVec3::new(motion.x, 0.25, motion.z);
            }
        }
        _ => {
            // Passive and ambient land mobs: panic when recently hurt,
            // otherwise wander.
            if mob.panic_ticks > 0 {
                forward = 1.0;
            } else {
                forward = wander(mob, yaw, rng);
            }
        }
    }

    if let Some(action) = explode {
        actions.push(action);
        return;
    }

    // Travel.
    if in_web {
        *motion *= DVec3::new(0.25, 0.05000000074505806, 0.25);
        if motion.y > 0.0 {
            motion.y = 0.0;
        }
    } else if in_water || in_lava {
        let liquid_drag = if in_water { 0.8 } else { 0.5 };
        move_flying(0.0, forward * 0.98, 0.02, *yaw, motion);
        motion.y -= 0.02;
        let res = physics::move_entity(
            world, *position, *motion, def.width, def.height, 0.0, *on_ground,
        );
        *position += res.delta;
        *on_ground = res.on_ground;
        if res.hit_x.is_some() {
            motion.x = 0.0;
        }
        if res.hit_z.is_some() {
            motion.z = 0.0;
        }
        if forward > 0.0 && res.collided_horizontally {
            motion.y = 0.3;
        }
        *motion *= liquid_drag;
        *fall_distance = 0.0;
    } else {
        // Vanilla EntityLivingBase.travel: gravity 0.08 before the move,
        // then vertical drag 0.98 when the move was not clipped.
        motion.y -= 0.08;
        let slip = physics::slipperiness_below(world, *position, def.width);
        let accel = if *on_ground {
            let f = slip * 0.91;
            def.speed as f32 * 0.16277136 / (f * f * f)
        } else {
            0.02
        };
        move_flying(0.0, forward * 0.98, accel, *yaw, motion);
        let res = physics::move_entity(
            world,
            *position,
            *motion,
            def.width,
            def.height,
            ai::MOB_STEP_HEIGHT,
            *on_ground,
        );
        *position += res.delta;
        *on_ground = res.on_ground;
        if res.hit_x.is_some() {
            motion.x = 0.0;
        }
        if res.hit_z.is_some() {
            motion.z = 0.0;
        }
        if res.collided_vertically {
            motion.y = 0.0;
            *fall_distance = 0.0;
        } else {
            motion.y *= 0.98;
            if res.delta.y < 0.0 {
                *fall_distance += (-res.delta.y) as f32;
            }
        }
        let friction = if res.on_ground { slip * 0.91 } else { 0.91 };
        motion.x *= friction as f64;
        motion.z *= friction as f64;
    }

    if forward.abs() < 1.0e-6 && *on_ground && motion.x.abs() < 0.002 && motion.z.abs() < 0.002 {
        motion.x = 0.0;
        motion.z = 0.0;
    }
    mob.move_forward = forward;
    *head_yaw = *yaw;
}
