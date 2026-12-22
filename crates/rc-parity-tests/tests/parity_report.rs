//! Evidence summary for the cross-crate parity suite.
//!
//! Run with `cargo test -p rc-parity-tests --test parity_report -- --nocapture`
//! to print the counts this workspace currently verifies.

use rc_audio::SOUND_EVENT_COUNT;
use rc_core::{biome_registry, block_registry, item_registry, ChunkPos, GameMode};
use rc_game::recipe::RecipeBook;
use rc_parity_tests::section_data_len;
use rc_proto::{MINECRAFT_VERSION, PROTOCOL_VERSION};
use rc_server::build_chunk_packet;
use rc_world::{initialize_chunk_light, WorldGen};

#[test]
fn parity_evidence_summary() {
    let blocks = block_registry().len();
    let items = item_registry().len();
    let biomes = biome_registry().len();
    let book = RecipeBook::vanilla();
    let shaped = book.recipes().iter().filter(|r| r.is_shaped()).count();
    let shapeless = book.len() - shaped;

    let mut chunk = WorldGen::new(1_089).generate_chunk(ChunkPos::new(0, 0));
    initialize_chunk_light(&mut chunk);
    let packet = build_chunk_packet(&chunk);
    let expected_len = section_data_len(packet.bit_map);
    assert_eq!(packet.chunk_data.len(), expected_len);
    assert_eq!(packet.chunk_data.len() % 2, 0);
    let sections = packet.bit_map.count_ones();
    let non_air = chunk
        .sections()
        .map(|(_, s)| s.non_air_count() as u64)
        .sum::<u64>();

    assert_eq!(blocks, 198);
    assert_eq!(items, 336);
    assert_eq!(biomes, 61);
    assert_eq!(book.group_count(), 218);
    assert_eq!(book.len(), 1031);
    assert_eq!(shaped, 818);
    assert_eq!(shapeless, 213);
    assert_eq!(SOUND_EVENT_COUNT, 246);
    assert_eq!(PROTOCOL_VERSION, 47);
    assert_eq!(MINECRAFT_VERSION, "1.8.9");

    println!("RustCraft 1.8.9 cross-crate parity evidence");
    println!("  protocol: {PROTOCOL_VERSION} ({MINECRAFT_VERSION})");
    println!("  block registry: {blocks}");
    println!("  item registry: {items}");
    println!("  biome registry: {biomes}");
    println!(
        "  recipe groups: {} (+{} crafting recipes: {shaped} shaped, {shapeless} shapeless)",
        book.group_count(),
        book.len()
    );
    println!("  sound events: {SOUND_EVENT_COUNT}");
    println!("  sample chunk (seed 1089, 0,0): {sections} sections, {non_air} non-air blocks, {} wire bytes, {} biome bytes", packet.chunk_data.len(), rc_parity_tests::BIOME_DATA_LEN);
    println!(
        "  game modes: {}, {}, {}",
        GameMode::Survival as u8,
        GameMode::Creative as u8,
        GameMode::Adventure as u8
    );
    assert!(sections > 0 && non_air > 0);
}
