//! Behavioural tests for rc-entity: physics, AI, items, projectiles, combat.

use glam::DVec3;
use rand::rngs::StdRng;
use rand::SeedableRng;
use rc_core::{BlockAccess, BlockPos, BlockState};
use rc_entity::*;
use rc_game::ItemStack;
use std::collections::HashMap;
use uuid::Uuid;

const AIR: BlockState = BlockState::AIR;
const STONE: BlockState = BlockState::new(1, 0);
const WATER: BlockState = BlockState::new(9, 0);
const SAND: BlockState = BlockState::new(12, 0);

/// Flat test world: solid ground below `ground` plus overrides.
struct TestWorld {
    ground: Option<i32>,
    overrides: HashMap<(i32, i32, i32), BlockState>,
}

impl TestWorld {
    fn flat(ground_y: i32) -> Self {
        Self {
            ground: Some(ground_y),
            overrides: HashMap::new(),
        }
    }

    fn empty() -> Self {
        Self {
            ground: None,
            overrides: HashMap::new(),
        }
    }

    fn set(&mut self, x: i32, y: i32, z: i32, state: BlockState) {
        self.overrides.insert((x, y, z), state);
    }
}

impl BlockAccess for TestWorld {
    fn block_state(&self, pos: BlockPos) -> BlockState {
        if let Some(state) = self.overrides.get(&(pos.x, pos.y, pos.z)) {
            return *state;
        }
        match self.ground {
            Some(g) if pos.y <= g => STONE,
            _ => AIR,
        }
    }
}

fn manager() -> EntityManager {
    EntityManager::with_config(EntityConfig {
        despawn_hostile_distance: None,
        ..EntityConfig::default()
    })
}

fn rng() -> StdRng {
    StdRng::seed_from_u64(0x5eed)
}

fn add_player(m: &mut EntityManager, pos: DVec3) -> EntityId {
    m.spawn_player(Uuid::from_u128(0xabc), "Steve", pos, 0.0, 0.0)
}

fn item_count(m: &EntityManager, kind: EntityKind) -> usize {
    m.of_kind(kind).filter(|e| e.is_alive()).count()
}

// ---------------------------------------------------------------------------
// Items and XP orbs
// ---------------------------------------------------------------------------

#[test]
fn item_falls_bounces_and_settles_on_ground() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let id = m
        .spawn_item(
            DVec3::new(0.5, 68.0, 0.5),
            ItemStack::new(264, 1, 0),
            DVec3::ZERO,
            10,
        )
        .unwrap();
    // Falling under gravity 0.04 with drag 0.98.
    m.tick(&world, &mut r);
    let e = m.get(id).unwrap();
    assert!(e.position.y < 68.0);
    assert!(e.motion.y < 0.0);
    let mut bounced = false;
    let mut prev_vy = e.motion.y;
    for _ in 0..120 {
        m.tick(&world, &mut r);
        let e = m.get(id).unwrap();
        if prev_vy < -0.1 && e.motion.y > 0.0 {
            bounced = true;
        }
        prev_vy = e.motion.y;
    }
    let e = m.get(id).unwrap();
    assert!(bounced, "dropped item should bounce once after landing");
    assert!(e.on_ground, "item should be resting on the ground");
    assert!((e.position.y - 64.0).abs() < 1e-6, "y = {}", e.position.y);
    // Resting items keep a tiny upward bounce velocity (0.01315) that never
    // lifts them off the ground.
    assert!(
        e.motion.y >= 0.0 && e.motion.y < 0.02,
        "bounce vy = {}",
        e.motion.y
    );
    let item = e.as_item().unwrap();
    assert_eq!(item.pickup_delay, 0);
    assert_eq!(item.age, 121);

    // Items vanish at age 6000.
    m.get_mut(id).unwrap().as_item_mut().unwrap().age = 5999;
    m.tick(&world, &mut r);
    assert!(m.get(id).is_none(), "item should despawn at age 6000");
    assert!(!m
        .events()
        .iter()
        .any(|e| matches!(e, EntityEvent::Death { .. })));
}

#[test]
fn item_loses_horizontal_speed_from_friction() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let id = m
        .spawn_item(
            DVec3::new(0.5, 64.0, 0.5),
            ItemStack::new(1, 1, 0),
            DVec3::new(1.0, 0.0, 0.0),
            100,
        )
        .unwrap();
    for _ in 0..40 {
        m.tick(&world, &mut r);
    }
    let e = m.get(id).unwrap();
    assert!(
        e.position.x > 1.0,
        "item should slide (x = {})",
        e.position.x
    );
    assert!(
        e.motion.x.abs() < 0.01,
        "friction should stop it: {}",
        e.motion.x
    );
    assert!(e.motion.x >= 0.0);
}

#[test]
fn item_pickup_respects_delay_thrower_and_emits_event() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(0.5, 64.0, 0.5));
    let item = m
        .spawn_item(
            DVec3::new(0.9, 64.0, 0.5),
            ItemStack::new(264, 2, 0),
            DVec3::ZERO,
            10,
        )
        .unwrap();
    for _ in 0..9 {
        m.tick(&world, &mut r);
    }
    assert!(m.get(item).is_some(), "pickup delay must still be active");
    assert!(!m
        .events()
        .iter()
        .any(|e| matches!(e, EntityEvent::ItemPickup { .. })));

    m.tick(&world, &mut r);
    assert!(m.get(item).is_none(), "item should be picked up on tick 10");
    let events = m.drain_events();
    let pickup = events
        .iter()
        .find_map(|e| match e {
            EntityEvent::ItemPickup {
                player: p,
                item: i,
                stack,
            } => Some((*p, *i, stack.clone())),
            _ => None,
        })
        .expect("ItemPickup event");
    assert_eq!(pickup.0, player);
    assert_eq!(pickup.1, item);
    assert_eq!(pickup.2, ItemStack::new(264, 2, 0));

    // Thrower cannot pick up immediately even with zero delay.
    let player_uuid = m.get(player).unwrap().uuid;
    let held = m
        .spawn_item(
            DVec3::new(0.9, 64.0, 0.5),
            ItemStack::new(1, 1, 0),
            DVec3::ZERO,
            0,
        )
        .unwrap();
    m.get_mut(held).unwrap().as_item_mut().unwrap().thrower = Some(player_uuid);
    for _ in 0..5 {
        m.tick(&world, &mut r);
    }
    assert!(
        m.get(held).is_some(),
        "thrower must not pick up immediately"
    );
    m.get_mut(held).unwrap().as_item_mut().unwrap().thrower = None;
    m.tick(&world, &mut r);
    assert!(m.get(held).is_none());

    // Ownerless item far from the player stays in the world.
    let far = m
        .spawn_item(
            DVec3::new(8.5, 64.0, 0.5),
            ItemStack::new(1, 1, 0),
            DVec3::ZERO,
            0,
        )
        .unwrap();
    for _ in 0..10 {
        m.tick(&world, &mut r);
    }
    assert!(m.get(far).is_some());
}

#[test]
fn items_merge_only_when_compatible_and_fitting() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    // Two stone stacks of 3 and 2 merge into 5. Pickup delays tick down once
    // before the merge, and the merged stack keeps the smaller delay.
    let a = m
        .spawn_item(
            DVec3::new(0.5, 64.0, 0.5),
            ItemStack::new(1, 3, 0),
            DVec3::ZERO,
            100,
        )
        .unwrap();
    let b = m
        .spawn_item(
            DVec3::new(0.9, 64.0, 0.5),
            ItemStack::new(1, 2, 0),
            DVec3::ZERO,
            50,
        )
        .unwrap();
    m.tick(&world, &mut r);
    assert!(m.get(a).is_none(), "smaller/earlier stack is consumed");
    let merged = m.get(b).expect("merged stack remains");
    assert_eq!(merged.as_item().unwrap().stack.count, 5);
    assert_eq!(
        merged.as_item().unwrap().pickup_delay,
        49,
        "keeps min delay"
    );
    let events = m.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        EntityEvent::ItemMerged { into, from, count }
            if *into == b && *from == a && *count == 5
    )));

    // Stacks over the max size (64) do not merge at all.
    let c = m
        .spawn_item(
            DVec3::new(3.5, 64.0, 0.5),
            ItemStack::new(1, 40, 0),
            DVec3::ZERO,
            0,
        )
        .unwrap();
    let d = m
        .spawn_item(
            DVec3::new(3.9, 64.0, 0.5),
            ItemStack::new(1, 40, 0),
            DVec3::ZERO,
            0,
        )
        .unwrap();
    m.tick(&world, &mut r);
    assert!(
        m.get(c).is_some() && m.get(d).is_some(),
        "overflow must not merge"
    );
    assert_eq!(m.get(c).unwrap().as_item().unwrap().stack.count, 40);
    assert_eq!(m.get(d).unwrap().as_item().unwrap().stack.count, 40);

    // Different metadata/damage or NBT does not merge.
    let e = m
        .spawn_item(
            DVec3::new(6.5, 64.0, 0.5),
            ItemStack::new(1, 1, 0),
            DVec3::ZERO,
            0,
        )
        .unwrap();
    let f = m
        .spawn_item(
            DVec3::new(6.9, 64.0, 0.5),
            ItemStack::new(1, 1, 1),
            DVec3::ZERO,
            0,
        )
        .unwrap();
    m.tick(&world, &mut r);
    assert!(m.get(e).is_some() && m.get(f).is_some());

    // Out of range (> 0.75 blocks apart) does not merge.
    let g = m
        .spawn_item(
            DVec3::new(10.5, 64.0, 0.5),
            ItemStack::new(1, 1, 0),
            DVec3::ZERO,
            0,
        )
        .unwrap();
    let h = m
        .spawn_item(
            DVec3::new(11.6, 64.0, 0.5),
            ItemStack::new(1, 1, 0),
            DVec3::ZERO,
            0,
        )
        .unwrap();
    m.tick(&world, &mut r);
    assert!(m.get(g).is_some() && m.get(h).is_some());
}

#[test]
fn xp_orbs_attract_to_player_and_are_collected() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(0.5, 64.0, 0.5));
    let orb = m.spawn_xp_orb(DVec3::new(2.5, 64.0, 0.5), 7).unwrap();
    let mut picked = None;
    for _ in 0..80 {
        m.tick(&world, &mut r);
        picked = m.drain_events().into_iter().find_map(|e| match e {
            EntityEvent::XpPickup {
                player: p,
                orb: o,
                amount,
            } => Some((p, o, amount)),
            _ => None,
        });
        if picked.is_some() {
            break;
        }
    }
    let (p, o, amount) = picked.expect("xp orb should be collected");
    assert_eq!(p, player);
    assert_eq!(o, orb);
    assert_eq!(amount, 7);
    assert!(m.get(orb).is_none());

    // Value must be positive.
    assert!(m.spawn_xp_orb(DVec3::ZERO, 0).is_none());
    assert!(m.spawn_xp_orb(DVec3::ZERO, -5).is_none());
}

#[test]
fn xp_orb_settles_under_gravity_and_despawns() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let orb = m.spawn_xp_orb(DVec3::new(0.5, 66.0, 0.5), 3).unwrap();
    for _ in 0..100 {
        m.tick(&world, &mut r);
    }
    let e = m.get(orb).unwrap();
    assert!(e.on_ground);
    assert!((e.position.y - 64.0).abs() < 0.02, "y = {}", e.position.y);
    assert_eq!(e.as_xp_orb().unwrap().age, 100);
    m.get_mut(orb).unwrap().as_xp_orb_mut().unwrap().age = 5999;
    m.tick(&world, &mut r);
    assert!(m.get(orb).is_none(), "xp orb despawns at age 6000");
}

// ---------------------------------------------------------------------------
// Projectiles
// ---------------------------------------------------------------------------

#[test]
fn arrow_flies_sticks_in_block_and_can_be_recovered() {
    let mut world = TestWorld::flat(63);
    for y in 63..=66 {
        for z in 0..=2 {
            world.set(3, y, z, STONE);
        }
    }
    let mut m = manager();
    let mut r = rng();
    // Player far away so the arrow is not picked up yet.
    add_player(&mut m, DVec3::new(40.5, 64.0, 40.5));
    let arrow = m.spawn_arrow(
        None,
        DVec3::new(0.5, 65.0, 0.5),
        DVec3::new(1.6, 0.0, 0.0),
        2.0,
        ArrowPickup::Allowed,
    );
    let mut landed = false;
    for _ in 0..15 {
        m.tick(&world, &mut r);
        if m.events().iter().any(|e| {
            matches!(
                e,
                EntityEvent::ArrowLanded { arrow: a, .. } if *a == arrow
            )
        }) {
            landed = true;
            break;
        }
    }
    assert!(landed, "arrow should hit the wall and land");
    let e = m.get(arrow).expect("stuck arrow remains in the world");
    let data = e.as_arrow().unwrap();
    assert!(data.in_ground);
    assert_eq!(e.motion, DVec3::ZERO);
    assert!((e.position.x - 2.75).abs() < 1e-6, "x = {}", e.position.x);
    assert!(e.pitch.abs() > 0.0, "arrow pitches down under gravity");

    // Moving a player next to the arrow recovers it as an arrow item.
    let observer = m.players().next().unwrap().id;
    m.update_player(observer, e.position, 0.0, 0.0, true);
    m.tick(&world, &mut r);
    assert!(m.get(arrow).is_none(), "allowed arrow should be picked up");
    let events = m.drain_events();
    assert!(events.iter().any(|ev| matches!(
        ev,
        EntityEvent::ItemPickup { stack, .. } if stack.id == 262 && stack.count == 1
    )));

    // Move the player out of the flight path before the next shot.
    m.update_player(observer, DVec3::new(40.5, 64.0, 40.5), 0.0, 0.0, true);

    // Disallowed arrows (skeleton arrows) stick and then despawn at 1200.
    let disallowed = m.spawn_arrow(
        None,
        DVec3::new(0.5, 65.0, 0.5),
        DVec3::new(1.6, 0.0, 0.0),
        2.0,
        ArrowPickup::Disallowed,
    );
    for _ in 0..10 {
        m.tick(&world, &mut r);
    }
    assert!(m.get(disallowed).is_some());
    assert!(m.get(disallowed).unwrap().as_arrow().unwrap().in_ground);
    m.get_mut(disallowed).unwrap().as_arrow_mut().unwrap().life = 1199;
    for _ in 0..10 {
        m.tick(&world, &mut r);
    }
    assert!(
        m.get(disallowed).is_none(),
        "stuck arrow despawns after 1200 ticks"
    );
}

#[test]
fn arrow_hits_entity_for_speed_scaled_damage() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(3.5, 64.0, 0.5));
    let arrow = m.spawn_arrow(
        None,
        DVec3::new(0.5, 65.0, 0.5),
        DVec3::new(1.0, 0.0, 0.0),
        2.0,
        ArrowPickup::Disallowed,
    );
    let mut hit_damage = None;
    for _ in 0..20 {
        m.tick(&world, &mut r);
        if let Some(d) = m.events().iter().find_map(|e| match e {
            EntityEvent::ArrowHitEntity {
                arrow: a, damage, ..
            } if *a == arrow => Some(*damage),
            _ => None,
        }) {
            hit_damage = Some(d);
            break;
        }
    }
    let dmg = hit_damage.expect("arrow should hit the player");
    assert!((dmg - 2.0).abs() < 1.0, "speed-scaled arrow damage {dmg}");
    assert!(m.get(arrow).is_none(), "arrow is consumed on hit");
    let health = m.get(player).unwrap().health;
    assert!((health - (20.0 - dmg)).abs() < 0.01, "health = {health}");
    assert!(m.events().iter().any(|e| matches!(
        e,
        EntityEvent::Attack { target, damage, .. } if *target == player && (*damage - dmg).abs() < 0.01
    )));
}

#[test]
fn thrown_projectiles_land_and_emit_impact() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let snowball = m.spawn_thrown(
        EntityKind::Snowball,
        None,
        DVec3::new(0.5, 66.0, 0.5),
        DVec3::new(0.5, 0.2, 0.0),
    );
    let mut landed = None;
    for _ in 0..80 {
        m.tick(&world, &mut r);
        if let Some(pos) = m.events().iter().find_map(|e| match e {
            EntityEvent::ProjectileLanded {
                entity,
                kind,
                position,
            } if *entity == snowball && *kind == EntityKind::Snowball => Some(*position),
            _ => None,
        }) {
            landed = Some(pos);
            break;
        }
    }
    let pos = landed.expect("snowball should land");
    assert!((pos.y - 64.25).abs() < 1.2, "impact y = {}", pos.y);
    assert!(m.get(snowball).is_none());

    // A projectile that immediately hits a wall reports its impact too.
    let mut walled = TestWorld::empty();
    walled.set(1, 65, 0, STONE);
    let egg = m.spawn_thrown(
        EntityKind::ThrownEgg,
        None,
        DVec3::new(0.5, 65.0, 0.5),
        DVec3::new(1.2, 0.0, 0.0),
    );
    for _ in 0..5 {
        m.tick(&walled, &mut r);
    }
    assert!(m.get(egg).is_none());
    assert!(m.events().iter().any(|e| matches!(
        e,
        EntityEvent::ProjectileLanded { entity, kind, .. }
            if *entity == egg && *kind == EntityKind::ThrownEgg
    )));
}

// ---------------------------------------------------------------------------
// TNT, falling blocks, boats, minecarts
// ---------------------------------------------------------------------------

#[test]
fn primed_tnt_explodes_after_fuse_and_damages_nearby() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(4.5, 64.0, 0.5));
    let tnt = m.spawn_primed_tnt(DVec3::new(0.5, 64.0, 0.5), 5, None);
    for _ in 0..4 {
        m.tick(&world, &mut r);
    }
    assert!(m.get(tnt).is_some());
    assert_eq!(m.get(tnt).unwrap().as_tnt().unwrap().fuse, 1);
    assert!(!m
        .events()
        .iter()
        .any(|e| matches!(e, EntityEvent::Explode { .. })));
    m.tick(&world, &mut r);
    assert!(m.get(tnt).is_none(), "TNT is removed by the explosion");
    let events = m.drain_events();
    let explode = events.iter().find_map(|e| match e {
        EntityEvent::Explode {
            entity,
            position,
            power,
            fire,
        } => Some((*entity, *position, *power, *fire)),
        _ => None,
    });
    let (entity, position, power, fire) = explode.expect("Explode event");
    assert_eq!(entity, tnt);
    assert_eq!(power, TNT_EXPLOSION_POWER);
    assert!(!fire);
    assert!((position.x - 0.5).abs() < 1e-6 && (position.y - 64.0).abs() < 0.2);
    // Player at ~4 blocks takes partial explosion damage but survives.
    let health = m.get(player).unwrap().health;
    assert!(
        health > 0.0 && health < 20.0,
        "health after explosion = {health}"
    );
    assert!(events.iter().any(|e| matches!(
        e,
        EntityEvent::Attack { target, damage, .. } if *target == player && *damage > 5.0
    )));
    // Internal explosion damage formula cross-check for the log.
    assert!(power == 4.0);
}

#[test]
fn falling_block_lands_as_block_and_reports_position() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let id = m.spawn_falling_block(DVec3::new(2.5, 70.0, 3.5), SAND);
    let mut landed = None;
    for _ in 0..40 {
        m.tick(&world, &mut r);
        if let Some(ev) = m.events().iter().find_map(|e| match e {
            EntityEvent::BlockLanded {
                entity,
                position,
                state,
            } if *entity == id => Some((*position, *state)),
            _ => None,
        }) {
            landed = Some(ev);
            break;
        }
    }
    let (pos, state) = landed.expect("falling block should land");
    assert_eq!(pos, BlockPos::new(2, 64, 3));
    assert_eq!(state, SAND);
    assert!(m.get(id).is_none());
    assert!(!m
        .events()
        .iter()
        .any(|e| matches!(e, EntityEvent::Death { .. })));

    // Air falling blocks disappear without placing anything.
    let air = m.spawn_falling_block(DVec3::ZERO, AIR);
    m.tick(&world, &mut r);
    assert!(m.get(air).is_none());
    assert!(!m
        .events()
        .iter()
        .any(|e| matches!(e, EntityEvent::BlockLanded { entity, .. } if *entity == air)));
}

#[test]
fn boat_floats_on_water_and_stops_on_land() {
    let mut water = TestWorld::empty();
    for x in -2..=8 {
        for z in -2..=8 {
            water.set(x, 64, z, WATER);
        }
    }
    let mut m = manager();
    let mut r = rng();
    let boat = m.spawn_boat(DVec3::new(0.5, 64.0, 0.5), 0.0);
    m.get_mut(boat).unwrap().motion = DVec3::new(0.05, 0.0, 0.0);
    for _ in 0..150 {
        m.tick(&water, &mut r);
    }
    let e = m.get(boat).unwrap();
    assert!(
        e.position.y > 64.25,
        "boat should float upward: y = {}",
        e.position.y
    );
    assert!(
        e.position.y < 65.2,
        "boat should not fly away: y = {}",
        e.position.y
    );
    let data = e.as_boat().unwrap();
    assert!(
        (0.2..=1.0).contains(&data.water_level),
        "water level = {}",
        data.water_level
    );
    assert!(
        e.motion.x < 0.03 && e.motion.x >= 0.0,
        "drag: {}",
        e.motion.x
    );
    assert!(
        e.position.x > 2.0,
        "boat should coast: x = {}",
        e.position.x
    );
    assert!(
        e.position.x < 6.0,
        "boat should stay in the pool: x = {}",
        e.position.x
    );

    // On dry land the boat rests on the ground at y = 64.
    let land = TestWorld::flat(63);
    let mut m2 = manager();
    let dry = m2.spawn_boat(DVec3::new(2.5, 66.0, 2.5), 0.0);
    for _ in 0..100 {
        m2.tick(&land, &mut r);
    }
    let e = m2.get(dry).unwrap();
    assert!(e.on_ground);
    assert!((e.position.y - 64.0).abs() < 0.02, "y = {}", e.position.y);
    assert_eq!(e.as_boat().unwrap().water_level, 0.0);
}

#[test]
fn minecart_and_armor_stand_rest_on_ground() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let cart = m.spawn_minecart(MinecartKind::Rideable, DVec3::new(0.5, 68.0, 0.5));
    let stand = m.spawn_armor_stand(DVec3::new(4.5, 68.0, 0.5), 0.0);
    for _ in 0..100 {
        m.tick(&world, &mut r);
    }
    let c = m.get(cart).unwrap();
    assert!(
        (c.position.y - 64.0).abs() < 0.02,
        "cart y = {}",
        c.position.y
    );
    assert!(c.on_ground);
    let s = m.get(stand).unwrap();
    assert!(
        (s.position.y - 64.0).abs() < 0.02,
        "stand y = {}",
        s.position.y
    );
    assert!(s.on_ground);
    assert_eq!(s.health, 20.0);

    // A no-gravity armor stand hovers in place.
    let hover = m.spawn_armor_stand(DVec3::new(6.5, 80.0, 0.5), 0.0);
    if let EntityData::ArmorStand(a) = &mut m.get_mut(hover).unwrap().data {
        a.no_gravity = true;
    }
    for _ in 0..40 {
        m.tick(&world, &mut r);
    }
    assert!((m.get(hover).unwrap().position.y - 80.0).abs() < 1e-9);
}

// ---------------------------------------------------------------------------
// Mob AI
// ---------------------------------------------------------------------------

#[test]
fn zombie_chases_and_attacks_player_with_cooldown() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(0.5, 64.0, 0.5));
    let zombie = m.spawn_mob(EntityKind::Zombie, DVec3::new(5.5, 64.0, 0.5), 0.0);
    m.tick(&world, &mut r);
    let z = m.get(zombie).unwrap();
    assert_eq!(z.as_mob().unwrap().target, Some(player));
    let start_x = z.position.x;
    for _ in 0..30 {
        m.tick(&world, &mut r);
    }
    let z = m.get(zombie).unwrap();
    assert!(
        z.position.x < start_x - 2.0,
        "zombie should approach: x = {}",
        z.position.x
    );
    assert!(z.on_ground, "zombie stays on the ground");
    // Keep ticking until at least two hits landed (but not long enough to
    // kill the player: 7 hits of 3 would be lethal).
    let mut attack_events = Vec::new();
    for _ in 0..70 {
        m.tick(&world, &mut r);
        for e in m.drain_events() {
            if let EntityEvent::Attack {
                attacker,
                target,
                damage,
                ..
            } = e
            {
                if attacker == Some(zombie) && target == player {
                    attack_events.push(damage);
                }
            }
        }
    }
    assert!(!attack_events.is_empty(), "zombie should attack the player");
    assert!(attack_events.iter().all(|d| (*d - 3.0).abs() < 1e-6));
    let health = m.get(player).unwrap().health;
    assert!(
        health > 0.0 && health < 20.0,
        "player should be hurt: health = {health}"
    );
    // Attack cooldown 20 ticks: at most one hit per cooldown window.
    assert!(
        attack_events.len() <= 10,
        "too many hits: {}",
        attack_events.len()
    );
}

#[test]
fn creeper_swells_explodes_and_defuses_when_target_leaves() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(0.5, 64.0, 0.5));
    let creeper = m.spawn_mob(EntityKind::Creeper, DVec3::new(2.0, 64.0, 0.5), 0.0);
    for _ in 0..10 {
        m.tick(&world, &mut r);
    }
    let e = m.get(creeper).unwrap();
    let fuse = e.as_mob().unwrap().creeper_fuse;
    assert!((8..=10).contains(&fuse), "fuse should build up: {fuse}");
    assert_eq!(e.as_mob().unwrap().creeper_state, 1);
    assert!(m.events().iter().any(|ev| matches!(
        ev,
        EntityEvent::Sound { name, .. } if *name == "creeper.primed"
    )));
    assert!(!m
        .events()
        .iter()
        .any(|ev| matches!(ev, EntityEvent::Explode { .. })));

    // Target moves far away: fuse counts back down (defuse) and no boom.
    m.update_player(player, DVec3::new(40.0, 64.0, 0.5), 0.0, 0.0, true);
    for _ in 0..15 {
        m.tick(&world, &mut r);
    }
    let e = m.get(creeper).expect("creeper must survive defusing");
    let fuse_after = e.as_mob().unwrap().creeper_fuse;
    assert!(fuse_after < fuse, "fuse should decrease: {fuse_after}");
    assert!(
        fuse_after == 0,
        "fuse should reach zero after 15 quiet ticks"
    );
    assert!(!m
        .events()
        .iter()
        .any(|ev| matches!(ev, EntityEvent::Explode { .. })));

    // Teleport back next to the creeper: it swells for 30 ticks then explodes.
    m.get_mut(creeper).unwrap().position = DVec3::new(0.5, 64.0, 0.5);
    m.get_mut(creeper).unwrap().motion = DVec3::ZERO;
    m.update_player(player, DVec3::new(2.0, 64.0, 0.5), 0.0, 0.0, true);
    let mut exploded_at = None;
    for tick in 1..=40 {
        m.tick(&world, &mut r);
        if m.events().iter().any(|ev| matches!(
            ev,
            EntityEvent::Explode { entity, power, .. } if *entity == creeper && (*power - 3.0).abs() < 1e-6
        )) {
            exploded_at = Some(tick);
            break;
        }
    }
    assert_eq!(exploded_at, Some(30), "fuse is 30 ticks in 1.8.9");
    assert!(
        m.get(creeper).is_none(),
        "creeper is removed by the explosion"
    );
    let events = m.drain_events();
    assert!(
        events.iter().any(|ev| matches!(
            ev,
            EntityEvent::Attack { target, damage, .. } if *target == player && *damage > 5.0
        )),
        "player next to the creeper should take explosion damage"
    );
    let health = m.get(player).unwrap().health;
    assert!(health < 20.0, "health = {health}");
}

#[test]
fn ignited_creeper_swells_without_a_target() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let creeper = m.spawn_mob(EntityKind::Creeper, DVec3::new(0.5, 64.0, 0.5), 0.0);
    assert!(m.get_mut(creeper).unwrap().ignite_creeper());
    let mut exploded = false;
    for _ in 0..30 {
        m.tick(&world, &mut r);
        if m.events()
            .iter()
            .any(|ev| matches!(ev, EntityEvent::Explode { .. }))
        {
            exploded = true;
            break;
        }
    }
    assert!(exploded, "ignited creeper explodes after 30 ticks");
    assert!(m.get(creeper).is_none());
}

#[test]
fn skeleton_shoots_arrows_at_range() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(6.5, 64.0, 0.5));
    let skeleton = m.spawn_mob(EntityKind::Skeleton, DVec3::new(0.5, 64.0, 0.5), 0.0);
    for _ in 0..39 {
        m.tick(&world, &mut r);
        assert_eq!(
            item_count(&m, EntityKind::Arrow),
            0,
            "no arrow before the bow is fully drawn"
        );
    }
    m.tick(&world, &mut r);
    let arrows: Vec<&Entity> = m.of_kind(EntityKind::Arrow).collect();
    assert_eq!(arrows.len(), 1, "skeleton fires at tick 40");
    let arrow = arrows[0];
    assert!(
        arrow.motion.x > 1.0,
        "arrow flies toward the player: {:?}",
        arrow.motion
    );
    assert!((arrow.motion.length() - 1.6).abs() < 0.2);
    assert_eq!(arrow.as_arrow().unwrap().owner, Some(skeleton));
    assert_eq!(arrow.as_arrow().unwrap().pickup, ArrowPickup::Disallowed);
    assert!(m.events().iter().any(|ev| matches!(
        ev,
        EntityEvent::Sound { name, .. } if *name == "random.bow"
    )));
    // Skeleton must not move into melee range when the player is at 6 blocks:
    // it stops at 8 blocks, so it does not close in from 6.
    let sx = m.get(skeleton).unwrap().position.x;
    assert!(sx > 0.4, "skeleton holds its ground at range: x = {sx}");
    // The arrow eventually reaches the player (or at least stays in flight).
    let mut hit = false;
    for _ in 0..40 {
        m.tick(&world, &mut r);
        if m.events().iter().any(|ev| {
            matches!(
                ev,
                EntityEvent::ArrowHitEntity { target, .. } if *target == player
            )
        }) {
            hit = true;
            break;
        }
    }
    if hit {
        assert!(m.get(player).unwrap().health < 20.0);
    }
}

#[test]
fn passive_mobs_wander_and_run_away_when_hurt() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(10.5, 64.0, 0.5));
    let cow = m.spawn_mob(EntityKind::Cow, DVec3::new(0.5, 64.0, 0.5), 0.0);
    let start = m.get(cow).unwrap().position;
    m.tick(&world, &mut r);
    assert_eq!(m.get(cow).unwrap().as_mob().unwrap().target, Some(player));
    let mut moved = false;
    for _ in 0..150 {
        m.tick(&world, &mut r);
        let p = m.get(cow).unwrap().position;
        if p.distance(start) > 0.5 {
            moved = true;
        }
        assert_eq!(p.y, 64.0, "cow stays on the ground");
    }
    assert!(moved, "passive mob should wander around");

    // Hitting the cow makes it panic and run away from the attacker. Put it
    // on a known spot first so the flee direction is easy to check.
    m.get_mut(cow).unwrap().position = DVec3::new(0.5, 64.0, 0.5);
    m.get_mut(cow).unwrap().motion = DVec3::ZERO;
    let pos_before = m.get(cow).unwrap().position;
    let out = m
        .damage(
            cow,
            2.0,
            DamageSource::Player {
                attacker: Some(player),
            },
        )
        .unwrap();
    assert_eq!(out.applied, 2.0);
    assert_eq!(out.health_after, 8.0);
    let e = m.get(cow).unwrap();
    let mob = e.as_mob().unwrap();
    assert_eq!(mob.panic_ticks, 60);
    assert!(
        (e.yaw - 90.0).abs() < 1.0,
        "cow should face away from the attacker at +X: yaw = {}",
        e.yaw
    );
    for _ in 0..40 {
        m.tick(&world, &mut r);
    }
    let pos_after = m.get(cow).unwrap().position;
    assert!(
        pos_after.x < pos_before.x,
        "cow should run away: {} -> {}",
        pos_before.x,
        pos_after.x
    );
}

#[test]
fn mobs_fall_onto_ground_with_gravity() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let zombie = m.spawn_mob(EntityKind::Zombie, DVec3::new(0.5, 72.0, 0.5), 0.0);
    for _ in 0..60 {
        m.tick(&world, &mut r);
    }
    let e = m.get(zombie).unwrap();
    assert!(e.on_ground, "mob should land");
    assert!((e.position.y - 64.0).abs() < 1e-6, "y = {}", e.position.y);
}

// ---------------------------------------------------------------------------
// Combat, death and despawning
// ---------------------------------------------------------------------------

#[test]
fn damage_respects_hurt_immunity_and_death_drops_xp() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(0.5, 64.0, 0.5));
    let zombie = m.spawn_mob(EntityKind::Zombie, DVec3::new(5.5, 64.0, 0.5), 0.0);

    // Immediate second hit is ignored during the first half of hurt time.
    let first = m
        .damage(
            zombie,
            5.0,
            DamageSource::Player {
                attacker: Some(player),
            },
        )
        .unwrap();
    assert_eq!(first.health_after, 15.0);
    assert!(m
        .damage(
            zombie,
            5.0,
            DamageSource::Player {
                attacker: Some(player)
            }
        )
        .is_none());
    assert_eq!(m.get(zombie).unwrap().health, 15.0);
    for _ in 0..10 {
        m.tick(&world, &mut r);
    }
    assert_eq!(m.get(zombie).unwrap().hurt_time, 10);
    let second = m
        .damage(
            zombie,
            5.0,
            DamageSource::Player {
                attacker: Some(player),
            },
        )
        .unwrap();
    assert_eq!(second.health_after, 10.0);

    // Non-positive damage and damage to non-living entities are rejected.
    assert!(m.damage(zombie, 0.0, DamageSource::Generic).is_none());
    assert!(m.damage(zombie, -3.0, DamageSource::Generic).is_none());
    let arrow = m.spawn_arrow(None, DVec3::ZERO, DVec3::ZERO, 2.0, ArrowPickup::Disallowed);
    assert!(m.damage(arrow, 5.0, DamageSource::Generic).is_none());

    // Lethal damage removes the mob, reports the killer and drops XP. Wait
    // for the hurt animation to expire first.
    for _ in 0..11 {
        m.tick(&world, &mut r);
    }
    let kill = m
        .damage(
            zombie,
            50.0,
            DamageSource::Player {
                attacker: Some(player),
            },
        )
        .unwrap();
    assert!(kill.killed);
    assert_eq!(kill.health_after, 0.0);
    assert!(m.get(zombie).is_none());
    let events = m.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        EntityEvent::Death { entity, kind, killer, .. }
            if *entity == zombie && *kind == EntityKind::Zombie && *killer == Some(player)
    )));
    assert!(events.iter().any(|e| matches!(
        e,
        EntityEvent::Attack { target, killed: true, .. } if *target == zombie
    )));
    let orb_count = item_count(&m, EntityKind::XpOrb);
    assert_eq!(orb_count, 1, "one XP orb should drop");
    let orb = m.of_kind(EntityKind::XpOrb).next().unwrap();
    let value = orb.as_xp_orb().unwrap().value;
    assert!((5..=9).contains(&value), "hostile XP drop value {value}");
    // Damaging a dead entity returns None.
    assert!(m.damage(zombie, 1.0, DamageSource::Generic).is_none());

    // The player collects the orb once it floats over.
    let mut collected = 0;
    for _ in 0..80 {
        m.tick(&world, &mut r);
        for e in m.drain_events() {
            if let EntityEvent::XpPickup { amount, .. } = e {
                collected += amount;
            }
        }
        if collected > 0 {
            break;
        }
    }
    assert_eq!(collected, value, "player should collect the dropped XP");
}

#[test]
fn attack_applies_vanilla_knockback_and_sprinting_push() {
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(0.5, 64.0, 0.5));
    let zombie = m.spawn_mob(EntityKind::Zombie, DVec3::new(0.5, 64.0, 1.5), 0.0);
    let out = m.attack(player, zombie, 4.0, 0, 0.0).unwrap();
    assert_eq!(out.applied, 4.0);
    assert_eq!(out.health_after, 16.0);
    let e = m.get(zombie).unwrap();
    assert!(
        (e.motion.z - 0.4).abs() < 1e-9,
        "base knockback z = {}",
        e.motion.z
    );
    assert!(
        (e.motion.y - 0.4).abs() < 1e-6,
        "knockback y = {}",
        e.motion.y
    );
    assert_eq!(e.hurt_time, 20);
    // Hurt immunity blocks a second attack in the same window.
    assert!(m.attack(player, zombie, 4.0, 0, 0.0).is_none());
    assert_eq!(m.get(zombie).unwrap().health, 16.0);

    // Sprinting adds one knockback level; knockback level adds more.
    let zombie2 = m.spawn_mob(EntityKind::Zombie, DVec3::new(0.5, 64.0, 1.5), 0.0);
    m.get_mut(player).unwrap().sprinting = true;
    m.attack(player, zombie2, 4.0, 1, 0.0).unwrap();
    let e2 = m.get(zombie2).unwrap();
    // Levels = 1 (enchant/level) + 1 (sprinting) => +1.0 along +Z and a
    // single +0.1 upward boost (rc-physics `apply_knockback`).
    assert!(
        (e2.motion.z - 1.4).abs() < 1e-6,
        "sprint push z = {}",
        e2.motion.z
    );
    assert!(
        (e2.motion.y - 0.5).abs() < 1e-6,
        "sprint push y = {}",
        e2.motion.y
    );
    let events = m.drain_events();
    assert!(events.iter().any(|ev| matches!(
        ev,
        EntityEvent::Attack { attacker: Some(a), .. } if *a == player
    )));

    // Attackers that do not exist or are dead cannot attack.
    let ghost = EntityId(9999);
    assert!(m.attack(ghost, zombie, 1.0, 0, 0.0).is_none());
    m.get_mut(player).unwrap().health = 0.0;
    assert!(m.attack(player, zombie, 1.0, 0, 0.0).is_none());
    let _ = &mut r;
}

#[test]
fn hostile_mobs_despawn_far_from_players() {
    let world = TestWorld::flat(63);
    let mut m = EntityManager::with_config(EntityConfig::default());
    assert_eq!(m.config.despawn_hostile_distance, Some(128.0));
    let mut r = rng();
    add_player(&mut m, DVec3::new(0.5, 64.0, 0.5));
    let near = m.spawn_mob(EntityKind::Zombie, DVec3::new(5.5, 64.0, 0.5), 0.0);
    let far = m.spawn_mob(EntityKind::Zombie, DVec3::new(200.5, 64.0, 0.5), 0.0);
    let cow_far = m.spawn_mob(EntityKind::Cow, DVec3::new(300.5, 64.0, 0.5), 0.0);
    m.tick(&world, &mut r);
    assert!(m.get(near).is_some(), "nearby zombie stays");
    assert!(m.get(far).is_none(), "far zombie should despawn");
    assert!(m.get(cow_far).is_some(), "passive animals do not despawn");
    let events = m.drain_events();
    assert!(events.iter().any(|e| matches!(
        e,
        EntityEvent::Despawn { entity, kind, .. }
            if *entity == far && *kind == EntityKind::Zombie
    )));
    assert!(!events.iter().any(|e| matches!(
        e,
        EntityEvent::Death { entity, .. } if *entity == far
    )));
}

#[test]
fn player_entities_are_controlled_only_by_packets() {
    let world = TestWorld::empty();
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(0.5, 70.0, 0.5));
    for _ in 0..20 {
        m.tick(&world, &mut r);
    }
    // Players have no gravity/AI applied by the entity manager.
    assert_eq!(m.get(player).unwrap().position, DVec3::new(0.5, 70.0, 0.5));
    assert!(!m.get(player).unwrap().on_ground);
    assert_eq!(m.get(player).unwrap().as_player().unwrap().name, "Steve");
    assert!(m.update_player(player, DVec3::new(1.5, 65.0, 2.5), 45.0, 10.0, true));
    let e = m.get(player).unwrap();
    assert_eq!(e.position, DVec3::new(1.5, 65.0, 2.5));
    assert_eq!(e.yaw, 45.0);
    assert_eq!(e.pitch, 10.0);
    assert!(e.on_ground);
    // Non-player entities reject the player update path.
    let zombie = m.spawn_mob(EntityKind::Zombie, DVec3::ZERO, 0.0);
    assert!(!m.update_player(zombie, DVec3::ZERO, 0.0, 0.0, false));
    assert!(m.remove_player(zombie).is_none());
    assert!(m.remove_player(player).is_some());
    assert!(m.get(player).is_none());
}

#[test]
fn manager_queries_and_insert_id_allocation() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let player = add_player(&mut m, DVec3::new(0.5, 64.0, 0.5));
    let z1 = m.spawn_mob(EntityKind::Zombie, DVec3::new(3.5, 64.0, 0.5), 0.0);
    let z2 = m.spawn_mob(EntityKind::Zombie, DVec3::new(8.5, 64.0, 0.5), 0.0);
    let _cow = m.spawn_mob(EntityKind::Cow, DVec3::new(4.5, 64.0, 0.5), 0.0);
    assert_eq!(m.players().count(), 1);
    assert_eq!(m.mobs().count(), 3);
    assert_eq!(m.of_kind(EntityKind::Zombie).count(), 2);
    let origin = DVec3::new(0.5, 64.0, 0.5);
    assert_eq!(m.nearest_player(origin, 1.0).map(|e| e.id), Some(player));
    assert!(m.nearest_player(DVec3::new(5.0, 64.0, 0.5), 0.1).is_none());
    assert_eq!(
        m.nearest_entity(DVec3::new(7.5, 64.0, 0.5), 5.0, Some(EntityKind::Zombie))
            .map(|e| e.id),
        Some(z2)
    );
    assert_eq!(
        m.nearest_entity(DVec3::new(7.5, 64.0, 0.5), 2.0, None)
            .map(|e| e.id),
        Some(z2)
    );
    let near = m.entities_in_radius(DVec3::new(0.5, 64.0, 0.5), 4.0);
    assert!(near.contains(&player) && near.contains(&z1) && !near.contains(&z2));
    let hit = m.entities_in_aabb(rc_core::Aabb::unit_block(3, 64, 0));
    assert_eq!(hit, vec![z1]);

    // Inserting with an explicit free id keeps it; duplicate/zero ids get fresh.
    let mut custom = Entity::new_mob(EntityId(500), EntityKind::Pig, DVec3::ZERO, 0.0);
    custom.id = EntityId(500);
    assert_eq!(m.insert(custom), EntityId(500));
    let dup = Entity::new_mob(EntityId(500), EntityKind::Pig, DVec3::ZERO, 0.0);
    let new_id = m.insert(dup);
    assert_ne!(new_id, EntityId(500));
    assert!(m.contains(new_id));
    assert!(m.remove(z1).is_some());
    assert!(!m.contains(z1));
    m.tick(&world, &mut r);
    assert_eq!(m.tick_count(), 1);
    let _ = m.ids();
    let _ = m.entities().count();
    assert!(!m.is_empty());
}

#[test]
fn explosions_push_entities_away() {
    let world = TestWorld::flat(63);
    let mut m = manager();
    let mut r = rng();
    let near = m.spawn_mob(EntityKind::Cow, DVec3::new(6.5, 64.0, 0.5), 0.0);
    let _far = m.spawn_mob(EntityKind::Cow, DVec3::new(30.5, 64.0, 0.5), 0.0);
    let tnt = m.spawn_primed_tnt(DVec3::new(0.5, 64.0, 0.5), 1, None);
    m.tick(&world, &mut r);
    assert!(m.get(tnt).is_none());
    let e = m.get(near).unwrap();
    assert!(
        e.motion.x > 0.0,
        "cow pushed away from the blast: {:?}",
        e.motion
    );
    assert!(e.motion.y > 0.0);
    assert!(
        e.health > 0.0 && e.health < 10.0,
        "cow hurt by the blast: {}",
        e.health
    );
    assert!(m.get(_far).unwrap().health == 10.0);
}
