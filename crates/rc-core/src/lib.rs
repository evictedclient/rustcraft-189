//! Shared types and the vanilla 1.8.9 data registry.
//!
//! Everything here is original Rust code. The embedded JSON registries in
//! `data/` come from the MIT-licensed PrismarineJS/minecraft-data project and
//! describe protocol-47 block, item, biome and recipe facts.

pub mod aabb;
pub mod coords;
pub mod registry;
pub mod types;

pub use aabb::Aabb;
pub use coords::{BlockPos, ChunkPos, floor_div, floor_mod};
pub use registry::{
    BiomeDef, BlockDef, BlockRegistry, ItemDef, ItemRegistry, Registry, Variation,
    biome_registry, block_registry, item_registry, recipes_json, BLOCKS_JSON, ITEMS_JSON,
    BIOMES_JSON, RECIPES_JSON,
};
pub use types::{BlockAccess, BlockState, Difficulty, Direction, GameMode, BLOCK_AIR};
