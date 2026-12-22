//! Integration with the generated world from rc-world.

use glam::DVec3;
use rand::rngs::StdRng;
use rand::SeedableRng;
use rc_core::ChunkPos;
use rc_entity::*;
use rc_game::ItemStack;
use rc_world::World;

#[test]
fn entities_simulate_against_generated_terrain() {
    let mut world = World::new(12345);
    let spawn = world.find_spawn_point();
    let _ = ChunkPos::new(0, 0);

    // Find a column near spawn with a plain full ground block on top (no
    // plants, water, leaves or partial blocks).
    let mut chosen = None;
    'outer: for radius in 0..=16 {
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                let x = spawn.x + dx;
                let z = spawn.z + dz;
                world.ensure_chunk(ChunkPos::containing(rc_core::BlockPos::new(x, 64, z)));
                let h = world.height_at(x, z);
                if h == 0 {
                    continue;
                }
                // `height_at` is the first air y above the top block, which is
                // also the y an entity stands on.
                let state = world.get_block_at(x, h as i32 - 1, z);
                let is_plain_ground =
                    matches!(state.id(), 1 | 2 | 3 | 12 | 13 | 24 | 80 | 110 | 172);
                if is_plain_ground && world.get_block_at(x, h as i32, z).is_air() {
                    chosen = Some((x, z, h));
                    break 'outer;
                }
            }
        }
    }
    let (x, z, h) = chosen.expect("generated chunks should have a plain ground column");
    let top = h as f64;
    let column = DVec3::new(x as f64 + 0.5, 0.0, z as f64 + 0.5);

    let mut manager = EntityManager::with_config(EntityConfig {
        despawn_hostile_distance: None,
        ..EntityConfig::default()
    });
    let mut rng = StdRng::seed_from_u64(9);
    let item = manager
        .spawn_item(
            column + DVec3::new(0.0, top + 3.0, 0.0),
            ItemStack::new(264, 1, 0),
            DVec3::ZERO,
            100,
        )
        .unwrap();
    let zombie = manager.spawn_mob(
        EntityKind::Zombie,
        column + DVec3::new(0.0, top + 4.0, 0.0),
        0.0,
    );
    for _ in 0..80 {
        manager.tick(&world, &mut rng);
    }

    let item_e = manager.get(item).expect("item should still exist");
    assert!(item_e.on_ground, "dropped item should rest on terrain");
    assert!(
        (item_e.position.y - top).abs() < 0.01,
        "item y = {} expected {top}",
        item_e.position.y
    );
    assert!(item_e.position.distance(column + DVec3::new(0.0, top, 0.0)) < 0.05);

    let zombie_e = manager.get(zombie).expect("zombie should still exist");
    assert!(
        zombie_e.position.y < top + 4.0,
        "zombie should fall onto terrain"
    );
    assert!(
        zombie_e.position.y >= 1.0,
        "zombie should stay above the void"
    );
    assert!(zombie_e.position.is_finite());
    // No player exists, so the zombie has no target.
    assert_eq!(zombie_e.as_mob().unwrap().target, None);
}
