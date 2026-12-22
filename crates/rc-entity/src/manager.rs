//! Entity manager: spawning, ticking, combat, pickups, merging and despawning.

use crate::ai;
use crate::entity::{ArrowPickup, DamageSource, Entity, EntityId, MinecartKind};
use crate::kind::EntityKind;
use crate::tick::{tick_entity, EntityAction, EntitySnapshot, TickContext};
use glam::DVec3;
use rand::Rng;
use rc_core::{Aabb, BlockAccess, BlockPos, BlockState};
use rc_game::ItemStack;
use rc_physics::{apply_knockback, Knockback};
use std::collections::BTreeMap;
use uuid::Uuid;

/// Events produced by the manager for the network, sound and rendering layers.
#[derive(Clone, Debug, PartialEq)]
pub enum EntityEvent {
    /// A living entity died. `killer` is the attacking entity when known.
    Death {
        entity: EntityId,
        kind: EntityKind,
        position: DVec3,
        killer: Option<EntityId>,
    },
    /// Damage was applied to an entity.
    Attack {
        attacker: Option<EntityId>,
        target: EntityId,
        damage: f32,
        health_after: f32,
        killed: bool,
    },
    /// An explosion happened (creeper or primed TNT). The server should break
    /// blocks within `power * 2` blocks and play the explosion.
    Explode {
        entity: EntityId,
        position: DVec3,
        power: f32,
        fire: bool,
    },
    /// A falling block landed and should be placed at `position`.
    BlockLanded {
        entity: EntityId,
        position: BlockPos,
        state: BlockState,
    },
    /// A thrown projectile hit a block or expired.
    ProjectileLanded {
        entity: EntityId,
        kind: EntityKind,
        position: DVec3,
    },
    /// An arrow hit a block and is now stuck in it.
    ArrowLanded { arrow: EntityId, position: DVec3 },
    /// An arrow hit an entity and dealt damage.
    ArrowHitEntity {
        arrow: EntityId,
        target: EntityId,
        damage: f32,
    },
    /// A player picked up an item entity (or a stuck arrow).
    ItemPickup {
        player: EntityId,
        item: EntityId,
        stack: ItemStack,
    },
    /// A player picked up an experience orb.
    XpPickup {
        player: EntityId,
        orb: EntityId,
        amount: i32,
    },
    /// Two item stacks merged into one item entity.
    ItemMerged {
        into: EntityId,
        from: EntityId,
        count: u8,
    },
    /// A mob despawned because no player is near.
    Despawn {
        entity: EntityId,
        kind: EntityKind,
        position: DVec3,
    },
    /// A named sound effect should be played at `position`.
    Sound {
        name: &'static str,
        position: DVec3,
        volume: f32,
        pitch: f32,
    },
}

/// Behaviour switches for the manager.
#[derive(Clone, Debug)]
pub struct EntityConfig {
    /// Hostile mobs farther than this from every player despawn. `None`
    /// disables hostile despawning.
    pub despawn_hostile_distance: Option<f64>,
    pub item_merge: bool,
    pub item_pickup: bool,
    pub xp_pickup: bool,
    /// Explosions push and damage nearby living entities.
    pub explosions_damage_entities: bool,
}

impl Default for EntityConfig {
    fn default() -> Self {
        Self {
            despawn_hostile_distance: Some(ai::HOSTILE_DESPAWN_DISTANCE),
            item_merge: true,
            item_pickup: true,
            xp_pickup: true,
            explosions_damage_entities: true,
        }
    }
}

/// Result of a damage call.
#[derive(Clone, Debug, PartialEq)]
pub struct DamageOutcome {
    pub target: EntityId,
    pub applied: f32,
    pub health_after: f32,
    pub killed: bool,
}

/// All entities in one world plus their tick loop.
#[derive(Debug)]
pub struct EntityManager {
    entities: BTreeMap<EntityId, Entity>,
    next_id: u32,
    events: Vec<EntityEvent>,
    pub config: EntityConfig,
    tick_count: u64,
}

impl Default for EntityManager {
    fn default() -> Self {
        Self::new()
    }
}

impl EntityManager {
    pub fn new() -> Self {
        Self::with_config(EntityConfig::default())
    }

    pub fn with_config(config: EntityConfig) -> Self {
        Self {
            entities: BTreeMap::new(),
            next_id: 1,
            events: Vec::new(),
            config,
            tick_count: 0,
        }
    }

    /// Number of completed manager ticks.
    pub fn tick_count(&self) -> u64 {
        self.tick_count
    }

    /// Allocate a fresh entity id that is not in use.
    pub fn alloc_id(&mut self) -> EntityId {
        loop {
            let id = EntityId(self.next_id.max(1));
            self.next_id = id.0.wrapping_add(1).max(1);
            if !self.entities.contains_key(&id) {
                return id;
            }
        }
    }

    /// Insert an entity, assigning a fresh id when its id is zero or taken.
    pub fn insert(&mut self, mut entity: Entity) -> EntityId {
        if entity.id.0 == 0 || self.entities.contains_key(&entity.id) {
            entity.id = self.alloc_id();
        } else {
            self.next_id = self.next_id.max(entity.id.0.wrapping_add(1).max(1));
        }
        let id = entity.id;
        self.entities.insert(id, entity);
        id
    }

    /// Spawn a generic entity of `kind` with default data.
    pub fn spawn_kind(&mut self, kind: EntityKind, position: DVec3) -> EntityId {
        let id = self.alloc_id();
        self.insert(Entity::new(id, kind, position))
    }

    /// Add a player entity at the given position and rotation.
    pub fn spawn_player(
        &mut self,
        uuid: Uuid,
        name: impl Into<String>,
        position: DVec3,
        yaw: f32,
        pitch: f32,
    ) -> EntityId {
        let id = self.alloc_id();
        self.insert(Entity::new_player(id, uuid, name, position, yaw, pitch))
    }

    /// Update a player's position and rotation from a movement packet.
    pub fn update_player(
        &mut self,
        id: EntityId,
        position: DVec3,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    ) -> bool {
        let Some(e) = self.entities.get_mut(&id) else {
            return false;
        };
        if !e.is_player() {
            return false;
        }
        e.position = position;
        e.yaw = yaw;
        e.pitch = pitch;
        e.head_yaw = yaw;
        e.on_ground = on_ground;
        true
    }

    /// Remove a player entity (logout).
    pub fn remove_player(&mut self, id: EntityId) -> Option<Entity> {
        let entity = self.entities.get(&id)?;
        if !entity.is_player() {
            return None;
        }
        self.entities.remove(&id)
    }

    /// Spawn a mob of `kind` with default health and AI state.
    pub fn spawn_mob(&mut self, kind: EntityKind, position: DVec3, yaw: f32) -> EntityId {
        let id = self.alloc_id();
        self.insert(Entity::new_mob(id, kind, position, yaw))
    }

    /// Spawn a dropped item stack. Returns `None` for empty stacks.
    pub fn spawn_item(
        &mut self,
        position: DVec3,
        stack: ItemStack,
        velocity: DVec3,
        pickup_delay: i32,
    ) -> Option<EntityId> {
        if stack.is_empty() || stack.count == 0 {
            return None;
        }
        let id = self.alloc_id();
        Some(self.insert(Entity::new_item(
            id,
            position,
            stack,
            velocity,
            pickup_delay,
        )))
    }

    /// Spawn an experience orb worth `value` points.
    pub fn spawn_xp_orb(&mut self, position: DVec3, value: i32) -> Option<EntityId> {
        if value <= 0 {
            return None;
        }
        let id = self.alloc_id();
        Some(self.insert(Entity::new_xp_orb(id, position, value)))
    }

    /// Spawn an arrow with initial velocity.
    pub fn spawn_arrow(
        &mut self,
        owner: Option<EntityId>,
        position: DVec3,
        motion: DVec3,
        damage: f64,
        pickup: ArrowPickup,
    ) -> EntityId {
        let id = self.alloc_id();
        self.insert(Entity::new_arrow(
            id, owner, position, motion, damage, pickup,
        ))
    }

    /// Spawn a thrown projectile (egg, snowball, ender pearl, potion, ...).
    pub fn spawn_thrown(
        &mut self,
        kind: EntityKind,
        owner: Option<EntityId>,
        position: DVec3,
        motion: DVec3,
    ) -> EntityId {
        let id = self.alloc_id();
        self.insert(Entity::new_thrown(id, kind, owner, position, motion))
    }

    /// Spawn primed TNT with the given fuse (80 ticks is vanilla).
    pub fn spawn_primed_tnt(
        &mut self,
        position: DVec3,
        fuse: i32,
        owner: Option<EntityId>,
    ) -> EntityId {
        let id = self.alloc_id();
        self.insert(Entity::new_primed_tnt(id, position, fuse, owner))
    }

    /// Spawn a falling block entity.
    pub fn spawn_falling_block(&mut self, position: DVec3, state: BlockState) -> EntityId {
        let id = self.alloc_id();
        self.insert(Entity::new_falling_block(id, position, state))
    }

    pub fn spawn_boat(&mut self, position: DVec3, yaw: f32) -> EntityId {
        let id = self.alloc_id();
        self.insert(Entity::new_boat(id, position, yaw))
    }

    pub fn spawn_minecart(&mut self, variant: MinecartKind, position: DVec3) -> EntityId {
        let id = self.alloc_id();
        self.insert(Entity::new_minecart(id, variant, position))
    }

    /// Spawn an armor stand.
    pub fn spawn_armor_stand(&mut self, position: DVec3, yaw: f32) -> EntityId {
        let id = self.alloc_id();
        self.insert(Entity::new_armor_stand(id, position, yaw))
    }

    /// Remove an entity immediately.
    pub fn remove(&mut self, id: EntityId) -> Option<Entity> {
        self.entities.remove(&id)
    }

    pub fn get(&self, id: EntityId) -> Option<&Entity> {
        self.entities.get(&id)
    }

    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        self.entities.get_mut(&id)
    }

    pub fn contains(&self, id: EntityId) -> bool {
        self.entities.contains_key(&id)
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    /// Iterate over all entities in id order.
    pub fn entities(&self) -> impl Iterator<Item = &Entity> {
        self.entities.values()
    }

    /// Iterate over all entity ids in order.
    pub fn ids(&self) -> Vec<EntityId> {
        self.entities.keys().copied().collect()
    }

    pub fn players(&self) -> impl Iterator<Item = &Entity> {
        self.entities.values().filter(|e| e.is_player())
    }

    pub fn mobs(&self) -> impl Iterator<Item = &Entity> {
        self.entities.values().filter(|e| e.is_mob())
    }

    /// All entities of one kind.
    pub fn of_kind(&self, kind: EntityKind) -> impl Iterator<Item = &Entity> {
        self.entities.values().filter(move |e| e.kind == kind)
    }

    /// Events collected since the last `drain_events`.
    pub fn events(&self) -> &[EntityEvent] {
        &self.events
    }

    /// Take all pending events.
    pub fn drain_events(&mut self) -> Vec<EntityEvent> {
        std::mem::take(&mut self.events)
    }

    /// Nearest living player within `max_distance` blocks of `position`.
    pub fn nearest_player(&self, position: DVec3, max_distance: f64) -> Option<&Entity> {
        let max_sq = max_distance * max_distance;
        let mut best: Option<(f64, &Entity)> = None;
        for e in self.players().filter(|p| p.is_alive()) {
            let d = e.position.distance_squared(position);
            if d <= max_sq && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, e));
            }
        }
        best.map(|(_, e)| e)
    }

    /// Nearest living entity (optionally of one kind) within `max_distance`.
    pub fn nearest_entity(
        &self,
        position: DVec3,
        max_distance: f64,
        kind: Option<EntityKind>,
    ) -> Option<&Entity> {
        let max_sq = max_distance * max_distance;
        let mut best: Option<(f64, &Entity)> = None;
        for e in self.entities.values().filter(|e| e.is_alive()) {
            if kind.is_some_and(|k| e.kind != k) {
                continue;
            }
            let d = e.position.distance_squared(position);
            if d <= max_sq && best.map(|(bd, _)| d < bd).unwrap_or(true) {
                best = Some((d, e));
            }
        }
        best.map(|(_, e)| e)
    }

    /// Ids of living entities whose bounding boxes intersect `aabb`.
    pub fn entities_in_aabb(&self, aabb: Aabb) -> Vec<EntityId> {
        self.entities
            .values()
            .filter(|e| e.is_alive() && e.bbox().intersects(aabb))
            .map(|e| e.id)
            .collect()
    }

    /// Ids of living entities within `radius` blocks of `position`.
    pub fn entities_in_radius(&self, position: DVec3, radius: f64) -> Vec<EntityId> {
        let r2 = radius * radius;
        self.entities
            .values()
            .filter(|e| e.is_alive() && e.position.distance_squared(position) <= r2)
            .map(|e| e.id)
            .collect()
    }

    /// Advance every entity by one tick and resolve interactions.
    pub fn tick(&mut self, world: &dyn BlockAccess, rng: &mut impl Rng) {
        self.tick_count += 1;
        let snapshots: Vec<EntitySnapshot> = self
            .entities
            .values()
            .filter(|e| e.is_alive())
            .map(|e| EntitySnapshot {
                id: e.id,
                kind: e.kind,
                position: e.position,
                bbox: e.bbox(),
                is_player: e.is_player(),
                alive: e.is_alive(),
                width: e.width(),
                eye_height: e.eye_height(),
            })
            .collect();
        let ids: Vec<EntityId> = self.entities.keys().copied().collect();
        let mut actions = Vec::new();
        for id in ids {
            let Some(mut entity) = self.entities.remove(&id) else {
                continue;
            };
            if entity.removed || !entity.is_alive() {
                continue;
            }
            {
                let ctx = TickContext::new(&snapshots);
                tick_entity(
                    &mut entity,
                    world,
                    &ctx,
                    rng,
                    &mut self.events,
                    &mut actions,
                );
            }
            if !entity.removed && entity.is_alive() {
                self.entities.insert(id, entity);
            } else if entity.is_living() && entity.health <= 0.0 {
                self.events.push(EntityEvent::Death {
                    entity: id,
                    kind: entity.kind,
                    position: entity.position,
                    killer: None,
                });
            }
            if !actions.is_empty() {
                let pending = std::mem::take(&mut actions);
                self.apply_actions(world, pending);
            }
        }
        self.resolve_arrow_hits(rng);
        if self.config.item_merge {
            self.merge_items();
        }
        self.pickup_pass();
        self.despawn_pass();
    }

    fn apply_actions(&mut self, world: &dyn BlockAccess, actions: Vec<EntityAction>) {
        let _ = world;
        for action in actions {
            match action {
                EntityAction::MeleeAttack {
                    attacker,
                    target,
                    damage,
                    knockback_level,
                } => {
                    let in_reach = match (self.entities.get(&attacker), self.entities.get(&target))
                    {
                        (Some(a), Some(t)) if a.is_alive() && t.is_alive() => {
                            let reach = ai::melee_reach(a.width(), t.width()) + 0.5;
                            a.position.distance(t.position) <= reach
                        }
                        _ => false,
                    };
                    if in_reach {
                        self.attack(attacker, target, damage, knockback_level, 0.0);
                    }
                }
                EntityAction::ShootArrow {
                    owner,
                    position,
                    motion,
                    damage,
                    pickup,
                    crit,
                } => {
                    let id = self.spawn_arrow(Some(owner), position, motion, damage, pickup);
                    if crit {
                        if let Some(arrow) =
                            self.entities.get_mut(&id).and_then(|e| e.as_arrow_mut())
                        {
                            arrow.crit = true;
                        }
                    }
                }
                EntityAction::Explode {
                    entity,
                    position,
                    power,
                    fire,
                } => {
                    self.explode(entity, position, power, fire);
                }
            }
        }
    }

    /// Apply damage from `source` to `target`.
    ///
    /// Returns `None` when the target does not exist, is not living, is
    /// already dead, or is in the first half of its hurt animation. Lethal
    /// damage removes the entity, emits `Death`, and drops experience orbs.
    pub fn damage(
        &mut self,
        target: EntityId,
        amount: f32,
        source: DamageSource,
    ) -> Option<DamageOutcome> {
        if !amount.is_finite() || amount <= 0.0 {
            return None;
        }
        let attacker_pos = source
            .attacker()
            .and_then(|a| self.entities.get(&a))
            .map(|e| e.position);
        let (kind, pos, is_living, can_hurt) = {
            let e = self.entities.get(&target)?;
            if !e.is_alive() {
                return None;
            }
            (e.kind, e.position, e.is_living(), e.can_be_hurt())
        };
        if !is_living || !can_hurt {
            return None;
        }
        let (applied, health_after, killed) = {
            let e = self.entities.get_mut(&target)?;
            let before = e.health;
            e.health = (e.health - amount).max(0.0);
            e.mark_hurt();
            if let Some(a_pos) = attacker_pos {
                if !e.is_hostile() && e.is_mob() {
                    // Run directly away from the attacker: yaw_to(attacker, victim)
                    // already points from the attacker toward the victim.
                    if let Some(yaw) = ai::yaw_to(a_pos, pos) {
                        e.yaw = yaw;
                    }
                    if let Some(mob) = e.as_mob_mut() {
                        mob.panic_ticks = 60;
                        mob.wander_ticks = 0;
                    }
                }
            }
            (before - e.health, e.health, e.health <= 0.0)
        };
        self.events.push(EntityEvent::Attack {
            attacker: source.attacker(),
            target,
            damage: applied,
            health_after,
            killed,
        });
        if killed {
            let entity = self.entities.remove(&target)?;
            self.events.push(EntityEvent::Death {
                entity: target,
                kind,
                position: entity.position,
                killer: source.attacker(),
            });
            let xp = entity.kind.def().xp;
            if xp.1 > 0 {
                let range = (xp.1 - xp.0) as u32 + 1;
                let value = xp.0 as i32 + (target.0 % range) as i32;
                self.spawn_xp_orb(entity.position + DVec3::new(0.0, 0.2, 0.0), value);
            }
        }
        Some(DamageOutcome {
            target,
            applied,
            health_after,
            killed,
        })
    }

    /// Entity melee attack with 1.8.9 knockback.
    ///
    /// Returns `None` when either entity is missing or dead, or when the
    /// target is hurt-immune. Attackers can be players or mobs.
    pub fn attack(
        &mut self,
        attacker: EntityId,
        target: EntityId,
        amount: f32,
        knockback_level: i32,
        resistance_roll: f64,
    ) -> Option<DamageOutcome> {
        let (attacker_pos, attacker_yaw, attacker_sprinting, attacker_is_player) = {
            let a = self.entities.get(&attacker)?;
            if !a.is_alive() {
                return None;
            }
            (a.position, a.yaw, a.sprinting, a.is_player())
        };
        {
            let target_entity = self.entities.get(&target)?;
            if !target_entity.is_alive() || !target_entity.is_living() {
                return None;
            }
        }
        if self.entities.get(&target)?.can_be_hurt() {
            let kb = Knockback {
                attacker_pos,
                attacker_yaw,
                sprinting: attacker_sprinting,
                knockback_level,
                resistance: 0.0,
                resistance_roll,
            };
            if let Some(t) = self.entities.get_mut(&target) {
                apply_knockback(t, &kb);
            }
        }
        let source = if attacker_is_player {
            DamageSource::Player {
                attacker: Some(attacker),
            }
        } else {
            DamageSource::Mob { attacker }
        };
        self.damage(target, amount, source)
    }

    fn explode(&mut self, entity: EntityId, position: DVec3, power: f32, fire: bool) {
        self.entities.remove(&entity);
        self.events.push(EntityEvent::Explode {
            entity,
            position,
            power,
            fire,
        });
        if !self.config.explosions_damage_entities {
            return;
        }
        let radius = ai::explosion_radius(power);
        let hits: Vec<(EntityId, f32, DVec3)> = self
            .entities
            .values()
            .filter(|e| e.is_alive() && e.is_living())
            .filter_map(|e| {
                let center = e.center();
                let dist = center.distance(position);
                if dist >= radius {
                    return None;
                }
                let dmg = ai::explosion_damage(power, dist);
                let kb = ai::explosion_knockback(position, center, power);
                Some((e.id, dmg, kb))
            })
            .collect();
        for (id, dmg, kb) in hits {
            if let Some(e) = self.entities.get_mut(&id) {
                e.motion += kb;
            }
            self.damage(
                id,
                dmg,
                DamageSource::Explosion {
                    owner: Some(entity),
                },
            );
        }
    }

    /// Arrows in flight hit the first living entity their swept box overlaps.
    fn resolve_arrow_hits(&mut self, rng: &mut impl Rng) {
        let arrow_ids: Vec<EntityId> = self
            .entities
            .values()
            .filter(|e| {
                e.kind == EntityKind::Arrow
                    && e.is_alive()
                    && e.as_arrow().is_some_and(|a| !a.in_ground)
            })
            .map(|e| e.id)
            .collect();
        for arrow_id in arrow_ids {
            let (swept, arrow_pos, owner, base_damage, knockback, crit, speed) =
                match self.entities.get(&arrow_id) {
                    Some(a) => {
                        let Some(arrow) = a.as_arrow() else {
                            continue;
                        };
                        (
                            a.swept_bbox().grow(0.3, 0.3, 0.3),
                            a.position,
                            arrow.owner,
                            arrow.damage,
                            arrow.knockback,
                            arrow.crit,
                            a.motion.length(),
                        )
                    }
                    None => continue,
                };
            let mut best: Option<(f64, EntityId)> = None;
            for e in self.entities.values() {
                if e.id == arrow_id || Some(e.id) == owner || !e.is_alive() || !e.is_living() {
                    continue;
                }
                if !swept.intersects(e.bbox()) {
                    continue;
                }
                let d = e.center().distance_squared(arrow_pos);
                if best.map(|(bd, _)| d < bd).unwrap_or(true) {
                    best = Some((d, e.id));
                }
            }
            let Some((_, target_id)) = best else {
                continue;
            };
            let mut damage = ai::arrow_damage(base_damage, speed, crit, rng);
            if crit {
                // Vanilla crits roll a bonus; arrow_damage already included it.
                damage = damage.max(1.0);
            }
            if knockback > 0 {
                let dir = self
                    .entities
                    .get(&arrow_id)
                    .map(|a| a.motion)
                    .unwrap_or(DVec3::ZERO);
                if let Some(t) = self.entities.get_mut(&target_id) {
                    if t.can_be_hurt() {
                        let horizontal = (dir.x * dir.x + dir.z * dir.z).sqrt();
                        if horizontal > 1.0e-9 {
                            let strength = 0.5 * knockback as f64;
                            let kb = DVec3::new(
                                dir.x / horizontal * strength,
                                0.1,
                                dir.z / horizontal * strength,
                            );
                            t.motion += kb;
                        }
                    }
                }
            }
            self.entities.remove(&arrow_id);
            self.events.push(EntityEvent::ArrowHitEntity {
                arrow: arrow_id,
                target: target_id,
                damage,
            });
            self.damage(target_id, damage, DamageSource::Arrow { owner });
        }
    }

    /// Merge nearby compatible item stacks (vanilla range: boxes grown 0.5).
    fn merge_items(&mut self) {
        let item_ids: Vec<EntityId> = self
            .entities
            .values()
            .filter(|e| e.kind == EntityKind::Item && e.is_alive())
            .map(|e| e.id)
            .collect();
        let mut removed = Vec::new();
        for (i, &a_id) in item_ids.iter().enumerate() {
            if removed.contains(&a_id) {
                continue;
            }
            let Some(a) = self.entities.get(&a_id) else {
                continue;
            };
            let Some(a_item) = a.as_item() else {
                continue;
            };
            if a_item.stack.is_empty()
                || a_item.pickup_delay == ai::ITEM_NO_PICKUP_OR_MERGE
                || a_item.pickup_delay == ai::ITEM_PICKUP_NEVER
            {
                continue;
            }
            let a_grown = a.bbox().grow(0.5, 0.0, 0.5);
            let a_stack = a_item.stack.clone();
            let a_delay = a_item.pickup_delay;
            let max = a_stack.max_stack_size() as i32;
            let mut partner: Option<(EntityId, u8, i32)> = None;
            for &b_id in &item_ids[i + 1..] {
                if removed.contains(&b_id) {
                    continue;
                }
                let Some(b) = self.entities.get(&b_id) else {
                    continue;
                };
                let Some(b_item) = b.as_item() else {
                    continue;
                };
                if b_item.stack.is_empty()
                    || b_item.pickup_delay == ai::ITEM_NO_PICKUP_OR_MERGE
                    || b_item.pickup_delay == ai::ITEM_PICKUP_NEVER
                {
                    continue;
                }
                if !a_grown.intersects(b.bbox()) {
                    continue;
                }
                if b_item.stack.id != a_stack.id
                    || b_item.stack.damage != a_stack.damage
                    || b_item.stack.nbt != a_stack.nbt
                {
                    continue;
                }
                let total = a_stack.count as i32 + b_item.stack.count as i32;
                if total > max {
                    continue;
                }
                partner = Some((b_id, total as u8, b_item.pickup_delay.min(a_delay)));
                break;
            }
            if let Some((b_id, total, delay)) = partner {
                self.entities.remove(&a_id);
                removed.push(a_id);
                if let Some(b) = self.entities.get_mut(&b_id) {
                    if let Some(item) = b.as_item_mut() {
                        item.stack.count = total;
                        item.pickup_delay = delay;
                    }
                }
                self.events.push(EntityEvent::ItemMerged {
                    into: b_id,
                    from: a_id,
                    count: total,
                });
            }
        }
    }

    /// Players pick up nearby items, arrows and experience orbs.
    fn pickup_pass(&mut self) {
        if !self.config.item_pickup && !self.config.xp_pickup {
            return;
        }
        let players: Vec<(EntityId, Aabb, Uuid)> = self
            .entities
            .values()
            .filter(|e| e.is_player() && e.is_alive())
            .map(|e| (e.id, e.bbox(), e.uuid))
            .collect();
        if players.is_empty() {
            return;
        }
        let ids: Vec<EntityId> = self.entities.keys().copied().collect();
        let mut remove = Vec::new();
        for id in ids {
            let Some(e) = self.entities.get(&id) else {
                continue;
            };
            if !e.is_alive() {
                continue;
            }
            let grown = e.bbox().grow(1.0, 0.5, 1.0);
            let Some((player_id, _, player_uuid)) =
                players.iter().find(|(_, pbox, _)| pbox.intersects(grown))
            else {
                continue;
            };
            match e.kind {
                EntityKind::Item if self.config.item_pickup => {
                    let Some(item) = e.as_item() else {
                        continue;
                    };
                    if item.pickup_delay != 0 {
                        continue;
                    }
                    if item.thrower == Some(*player_uuid) {
                        continue;
                    }
                    let stack = item.stack.clone();
                    self.events.push(EntityEvent::ItemPickup {
                        player: *player_id,
                        item: id,
                        stack,
                    });
                    remove.push(id);
                }
                EntityKind::XpOrb if self.config.xp_pickup => {
                    let Some(orb) = e.as_xp_orb() else {
                        continue;
                    };
                    if orb.pickup_delay > 0 {
                        continue;
                    }
                    let amount = orb.value;
                    self.events.push(EntityEvent::XpPickup {
                        player: *player_id,
                        orb: id,
                        amount,
                    });
                    remove.push(id);
                }
                EntityKind::Arrow if self.config.item_pickup => {
                    let Some(arrow) = e.as_arrow() else {
                        continue;
                    };
                    if !arrow.in_ground || arrow.pickup != ArrowPickup::Allowed {
                        continue;
                    }
                    self.events.push(EntityEvent::ItemPickup {
                        player: *player_id,
                        item: id,
                        stack: ItemStack::new(262, 1, 0),
                    });
                    remove.push(id);
                }
                _ => {}
            }
        }
        for id in remove {
            self.entities.remove(&id);
        }
    }

    /// Hostile mobs far from every player despawn.
    fn despawn_pass(&mut self) {
        let Some(distance) = self.config.despawn_hostile_distance else {
            return;
        };
        let players: Vec<DVec3> = self
            .entities
            .values()
            .filter(|e| e.is_player() && e.is_alive())
            .map(|e| e.position)
            .collect();
        let d2 = distance * distance;
        let mut remove = Vec::new();
        for e in self.entities.values() {
            if e.is_mob() && e.is_hostile() && e.is_alive() {
                let far = players.iter().all(|p| p.distance_squared(e.position) > d2);
                if far {
                    remove.push(e.id);
                }
            }
        }
        for id in remove {
            if let Some(e) = self.entities.remove(&id) {
                self.events.push(EntityEvent::Despawn {
                    entity: id,
                    kind: e.kind,
                    position: e.position,
                });
            }
        }
    }
}
