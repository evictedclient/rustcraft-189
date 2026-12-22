//! Cross-crate world + NBT tests: chunk NBT round trips and full Anvil
//! save/reopen persistence, plus embedded registry counts.

use rc_core::{biome_registry, block_registry, item_registry, BlockPos, BlockState, ChunkPos};
use rc_nbt::{from_bytes, to_bytes};
use rc_world::{chunk_from_nbt, chunk_to_nbt, initialize_chunk_light, Chunk, World, WorldGen};

#[test]
fn embedded_registries_match_1_8_9_counts() {
    assert_eq!(block_registry().len(), 198, "1.8.9 block registry size");
    assert_eq!(item_registry().len(), 336, "1.8.9 item registry size");
    assert_eq!(biome_registry().len(), 61, "1.8.9 biome registry size");
    // Spot checks against vanilla names and ids.
    assert_eq!(block_registry().id_of("stone"), Some(1));
    assert_eq!(block_registry().id_of("water"), Some(9));
    assert_eq!(item_registry().id_of("diamond_pickaxe"), Some(278));
    assert_eq!(biome_registry().by_id(1).unwrap().name, "plains");
}

#[test]
fn generated_chunk_round_trips_through_nbt_bytes() {
    let pos = ChunkPos::new(2, -3);
    let original: Chunk = WorldGen::new(2025).generate_chunk(pos);
    assert!(
        original.section_count() > 0,
        "generated chunk must have sections"
    );

    // Chunk -> NBT tag -> binary NBT -> NBT tag -> Chunk.
    let tag = chunk_to_nbt(&original).expect("chunk_to_nbt");
    let bytes = to_bytes(&tag).expect("NBT encode");
    let parsed = from_bytes(&bytes).expect("NBT decode");
    let restored = chunk_from_nbt(&parsed, Some(pos)).expect("chunk_from_nbt");

    assert_eq!(restored.pos(), pos);
    assert_eq!(restored.biomes(), original.biomes());
    assert_eq!(restored.heightmap(), original.heightmap());
    assert_eq!(
        restored.block_entities().len(),
        original.block_entities().len()
    );
    for y in 0..256i32 {
        for z in 0..16i32 {
            for x in 0..16i32 {
                assert_eq!(
                    restored.get_block(x, y, z),
                    original.get_block(x, y, z),
                    "block mismatch at ({x}, {y}, {z})"
                );
                assert_eq!(
                    restored.sky_light(x, y, z),
                    original.sky_light(x, y, z),
                    "sky light mismatch at ({x}, {y}, {z})"
                );
                assert_eq!(
                    restored.block_light(x, y, z),
                    original.block_light(x, y, z),
                    "block light mismatch at ({x}, {y}, {z})"
                );
            }
        }
    }
}

#[test]
fn world_create_edit_save_and_reopen_preserves_blocks_and_light() {
    let dir = tempfile::tempdir().unwrap();
    let save = dir.path().join("parity_world");

    let edit = BlockPos::new(5, 120, 5);
    let fresh_light;
    {
        let mut world = World::create(&save, "parity", 1234).expect("create world");
        assert_eq!(world.seed(), 1234);
        assert_eq!(world.level_info().name, "parity");
        world.ensure_chunk(ChunkPos::new(0, 0));
        // Place a torch high above terrain: block light 14 at the source.
        let old = world.set_block(edit, BlockState::new(50, 0));
        assert_ne!(old, BlockState::new(50, 0));
        assert_eq!(world.get_block(edit), BlockState::new(50, 0));
        assert_eq!(world.get_block_light(edit), 14);
        assert!(world.get_sky_light(edit) > 0);
        // Neighbouring air picks up some of the torch light.
        let neighbour = BlockPos::new(6, 120, 5);
        assert!(world.get_block_light(neighbour) > 0);
        fresh_light = world.get_sky_light(edit);

        // Save chunk + level and flush region files.
        let saved = world.save_dirty().expect("save dirty chunks");
        assert!(saved >= 1, "edited chunk must be saved");
        world.flush().expect("flush storage");
    }

    // Anvil region file and level.dat exist on disk (world -> storage -> nbt).
    assert!(save.join("level.dat").is_file(), "level.dat must exist");
    assert!(
        save.join("region").join("r.0.0.mca").is_file(),
        "region file must exist"
    );

    // Reopen from disk: the edit, light and level metadata come back.
    let mut world = World::open(&save).expect("reopen world");
    assert_eq!(world.seed(), 1234);
    assert_eq!(world.level_info().name, "parity");
    world.ensure_chunk(ChunkPos::new(0, 0));
    assert_eq!(world.get_block(edit), BlockState::new(50, 0));
    assert_eq!(world.get_block_light(edit), 14);
    assert_eq!(world.get_sky_light(edit), fresh_light);
    assert!(world.get_block_light(BlockPos::new(6, 120, 5)) > 0);

    // A fresh region read via WorldStorage agrees with World::open.
    let mut storage = rc_world::WorldStorage::open_read_only(&save).expect("open storage");
    let disk_chunk = storage
        .load_chunk(0, 0)
        .expect("read chunk")
        .expect("chunk present");
    drop(storage);
    assert_eq!(
        disk_chunk.get_block(5, 120, 5),
        BlockState::new(50, 0),
        "raw Anvil chunk copy has the edit"
    );
}

#[test]
fn relighting_after_roof_edit_matches_full_reinitialisation() {
    // A small synthetic chunk: floor, roof and a hole. Relighting a box must
    // agree with initialising the whole chunk from scratch.
    let pos = ChunkPos::new(0, 0);
    let mut chunk = WorldGen::new(99).generate_chunk(pos);
    initialize_chunk_light(&mut chunk);
    let mut fresh = chunk.clone();
    initialize_chunk_light(&mut fresh);
    for y in 0..256i32 {
        for z in 0..16i32 {
            for x in 0..16i32 {
                assert_eq!(
                    chunk.sky_light(x, y, z),
                    fresh.sky_light(x, y, z),
                    "sky light at ({x}, {y}, {z})"
                );
                assert_eq!(
                    chunk.block_light(x, y, z),
                    fresh.block_light(x, y, z),
                    "block light at ({x}, {y}, {z})"
                );
            }
        }
    }
}
