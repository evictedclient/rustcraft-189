//! World storage, deterministic terrain generation, lighting, block ticks and
//! 1.8.9 Anvil persistence for RustCraft.
//!
//! Layering:
//! - [`chunk`]: protocol-47 chunk columns and 16^3 sections, tile entities.
//! - [`generator`]: seed-deterministic terrain, surface rules, caves, ores,
//!   vegetation and dungeons.
//! - [`biome`]: vanilla-style GenLayer chain and biome terrain properties.
//! - [`lighting`]: sky light, block light and bounded relighting after edits.
//! - [`world`]: loaded chunk map, block edits, neighbour updates, fluid ticks,
//!   streaming and save/load orchestration.
//! - [`storage`]: `level.dat` and Anvil `.mca` conversion using `rc-nbt`.
//! - [`ticks`]: deterministic scheduled tick queue.
//! - [`noise`], [`java_random`], [`math`]: vanilla-compatible numeric cores.

pub mod biome;
pub mod chunk;
pub mod error;
pub mod generator;
pub mod java_random;
pub mod lighting;
pub mod math;
pub mod noise;
pub mod storage;
pub mod ticks;
pub mod world;

pub use biome::{biome_info, BiomeInfo, BiomeSource};
pub use chunk::{
    section_index, BlockEntity, Chunk, ChunkSection, CHUNK_HEIGHT, CHUNK_WIDTH, SECTION_COUNT,
    SECTION_DIM, SECTION_VOLUME,
};
pub use error::{Result, WorldError};
pub use generator::{ChunkPrimer, WorldGen, WorldGenConfig, SEA_LEVEL};
pub use java_random::JavaRandom;
pub use lighting::{initialize_chunk_light, light_emission, light_opacity, relight_box};
pub use storage::{chunk_from_nbt, chunk_to_nbt, LevelInfo, WorldStorage, ANVIL_DATA_VERSION};
pub use ticks::{NeighborUpdate, ScheduledTick, TickScheduler, UpdateQueue};
pub use world::{is_liquid, StreamStats, World};

/// Crate version marker used by integration smoke tests.
pub const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");
