//! Cross-crate entity + physics + world tests on real generated terrain.

use glam::DVec3;
use rand::rngs::StdRng;
use rand::SeedableRng;
use rc_core::{BlockAccess, BlockPos, ChunkPos, GameMode};
use rc_entity::{EntityConfig, EntityKind, EntityManager};
use rc_game::ItemStack;
use rc_physics::{tick_player, MoveInput, PlayerState};
use rc_world::World;

/// Find a generated column whose top block is plain ground with clear air
/// above it. Returns `(x, z, top_air_y)` in world coordinates.
fn plain_ground_column(world: &mut World, seed_offset: i32) -> (i32, i32, i32) {
    let spawn = world.find_spawn_point();
    for radius in 0..=16 {
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                let x = spawn.x + dx + seed_offset;
                let z = spawn.z + dz;
                world.ensure_chunk(ChunkPos::containing(BlockPos::new(x, 64, z)));
                let h = world.height_at(x, z);
                if h == 0 {
                    continue;
                }
                let state = world.get_block_at(x, h as i32 - 1, z);
                let is_plain_ground =
                    matches!(state.id(), 1 | 2 | 3 | 12 | 13 | 24 | 80 | 110 | 172);
                if is_plain_ground
                    && world.get_block_at(x, h as i32, z).is_air()
                    && world.get_block_at(x, h as i32 + 1, z).is_air()
                    && world.get_block_at(x, h as i32 + 2, z).is_air()
                {
                    return (x, z, h as i32);
                }
            }
        }
    }
    panic!("generated chunk should contain a clear plain ground column");
}

#[test]
fn entity_manager_ticks_items_and_mobs_on_generated_terrain() {
    let mut world = World::new(12345);
    let (x, z, top) = plain_ground_column(&mut world, 0);
    let column = DVec3::new(x as f64 + 0.5, 0.0, z as f64 + 0.5);
    let top_f = top as f64;

    let mut manager = EntityManager::with_config(EntityConfig {
        despawn_hostile_distance: None,
        ..EntityConfig::default()
    });
    let mut rng = StdRng::seed_from_u64(9);
    let item = manager
        .spawn_item(
            column + DVec3::new(0.0, top_f + 3.0, 0.0),
            ItemStack::new(264, 1, 0), // diamond
            DVec3::ZERO,
            100,
        )
        .expect("spawn item");
    let zombie = manager.spawn_mob(
        EntityKind::Zombie,
        column + DVec3::new(0.0, top_f + 4.0, 0.0),
        0.0,
    );
    assert_eq!(manager.len(), 2);
    assert!(matches!(
        manager.get(zombie).unwrap().kind,
        EntityKind::Zombie
    ));

    for _ in 0..80 {
        manager.tick(&world, &mut rng);
    }

    let item_e = manager.get(item).expect("item should still exist");
    assert!(item_e.on_ground, "dropped item should rest on terrain");
    assert!(
        (item_e.position.y - top_f).abs() < 0.01,
        "item y = {} expected {top_f}",
        item_e.position.y
    );
    assert!(
        item_e
            .position
            .distance(column + DVec3::new(0.0, top_f, 0.0))
            < 0.05
    );

    let zombie_e = manager.get(zombie).expect("zombie should still exist");
    assert!(zombie_e.position.y < top_f + 4.0, "zombie should fall");
    assert!(
        zombie_e.position.y >= 1.0,
        "zombie must not fall into the void"
    );
    assert!(zombie_e.position.is_finite());
    assert!((zombie_e.health - 20.0).abs() < 1e-6);
}

#[test]
fn player_physics_collides_with_generated_terrain() {
    let mut world = World::new(777);
    let (x, z, top) = plain_ground_column(&mut world, 0);
    let ground = rc_core::BlockAccess::block_state(&world, BlockPos::new(x, top - 1, z));
    assert!(!ground.is_air());

    let mut player = PlayerState::new(
        DVec3::new(x as f64 + 0.5, top as f64 + 4.0, z as f64 + 0.5),
        0.0,
        0.0,
    );
    assert!(!player.allow_flying);
    let idle = MoveInput::default();
    let mut landed = false;
    for _ in 0..60 {
        let result = tick_player(&world, &mut player, &idle);
        if result.on_ground {
            landed = true;
        }
        assert!(player.position.is_finite());
    }
    assert!(landed, "player must land on generated terrain");
    assert!(player.on_ground, "player should be standing after settling");
    assert!(
        (player.position.y - top as f64).abs() < 0.01,
        "player feet y = {} expected top {top}",
        player.position.y
    );
    assert!(player.fall_distance == 0.0 || player.prev_on_ground);

    // Walk forward on the terrain: the player stays above ground and finite.
    let start = player.position;
    let input = MoveInput {
        forward: 1.0,
        ..MoveInput::default()
    };
    for _ in 0..40 {
        tick_player(&world, &mut player, &input);
        assert!(player.position.is_finite());
        assert!(player.position.y > 0.0, "player fell out of the world");
    }
    let moved = (player.position - start).length();
    assert!(
        moved > 0.5,
        "player should walk on generated terrain, moved {moved}"
    );

    // Game modes exist and affect reach constants in rc-physics.
    assert_ne!(GameMode::Survival, GameMode::Creative);
    let _ = &world as &dyn BlockAccess;
}
