//! Deterministic 1.8.9-style overworld generator.
//!
//! The density field, interpolation, surface rules and cave carving are
//! original ports of the vanilla algorithms (`ChunkProviderGenerate`,
//! `BiomeGenBase.generateBiomeTerrain`, `MapGenCaves`) using the exact
//! `JavaRandom` sequence and noise layout. Ores, vegetation and small features
//! are generated per chunk so that a chunk is independent of generation order.

use crate::biome::{biome_info, BiomeSource};
use crate::chunk::Chunk;
use crate::java_random::JavaRandom;
use crate::math;
use crate::noise::{OctaveNoise, SimplexOctaves};
use rc_core::{BlockState, ChunkPos};
use std::f64::consts::PI;

pub const SEA_LEVEL: i32 = 63;
pub const CHUNK_VOLUME: usize = 16 * 256 * 16;

// Block ids used by the generator.
pub mod blocks {
    pub const AIR: u16 = 0;
    pub const STONE: u16 = 1;
    pub const GRASS: u16 = 2;
    pub const DIRT: u16 = 3;
    pub const BEDROCK: u16 = 7;
    pub const FLOWING_WATER: u16 = 8;
    pub const WATER: u16 = 9;
    pub const LAVA: u16 = 11;
    pub const SAND: u16 = 12;
    pub const GRAVEL: u16 = 13;
    pub const GOLD_ORE: u16 = 14;
    pub const IRON_ORE: u16 = 15;
    pub const COAL_ORE: u16 = 16;
    pub const LOG: u16 = 17;
    pub const LEAVES: u16 = 18;
    pub const SANDSTONE: u16 = 24;
    pub const TALLGRASS: u16 = 31;
    pub const DEADBUSH: u16 = 32;
    pub const YELLOW_FLOWER: u16 = 37;
    pub const RED_FLOWER: u16 = 38;
    pub const BROWN_MUSHROOM: u16 = 39;
    pub const RED_MUSHROOM: u16 = 40;
    pub const GOLD_BLOCK: u16 = 41;
    pub const IRON_BLOCK: u16 = 42;
    pub const TNT: u16 = 46;
    pub const MOSSY_COBBLESTONE: u16 = 48;
    pub const MOB_SPAWNER: u16 = 52;
    pub const DIAMOND_ORE: u16 = 56;
    pub const CRAFTING_TABLE: u16 = 58;
    pub const FURNACE: u16 = 61;
    pub const SNOW_LAYER: u16 = 78;
    pub const ICE: u16 = 79;
    pub const SNOW: u16 = 80;
    pub const CACTUS: u16 = 81;
    pub const CLAY: u16 = 82;
    pub const REEDS: u16 = 83;
    pub const FENCE: u16 = 85;
    pub const PUMPKIN: u16 = 86;
    pub const NETHERRACK: u16 = 87;
    pub const GLOWSTONE: u16 = 89;
    pub const STAINED_GLASS: u16 = 95;
    pub const MONSTER_EGG: u16 = 97;
    pub const STONEBRICK: u16 = 98;
    pub const BROWN_MUSHROOM_BLOCK: u16 = 99;
    pub const RED_MUSHROOM_BLOCK: u16 = 100;
    pub const MELON_BLOCK: u16 = 103;
    pub const VINE: u16 = 106;
    pub const MYCELIUM: u16 = 110;
    pub const WATERLILY: u16 = 111;
    pub const NETHER_BRICK: u16 = 112;
    pub const END_STONE: u16 = 121;
    pub const EMERALD_ORE: u16 = 129;
    pub const EMERALD_BLOCK: u16 = 133;
    pub const COBBLESTONE_WALL: u16 = 139;
    pub const HARDENED_CLAY: u16 = 172;
    pub const STAINED_HARDENED_CLAY: u16 = 159;
    pub const LEAVES2: u16 = 161;
    pub const LOG2: u16 = 162;
    pub const CARPET: u16 = 171;
    pub const DOUBLE_PLANT: u16 = 175;
    pub const RED_SANDSTONE: u16 = 179;
    pub const SPRUCE_FENCE: u16 = 188;
    pub const SPRUCE_FENCE_GATE: u16 = 193;
    pub const COARSE_DIRT: u16 = 88;
    pub const PODZOL: u16 = 3; // stored as dirt meta 2
    pub const STAINED_GLASS_PANE: u16 = 160;
    pub const REDSTONE_ORE: u16 = 73;
    pub const LAPIS_ORE: u16 = 21;
    pub const DIORITE: u16 = 1;
    pub const ANDESITE: u16 = 1;
    pub const GRANITE: u16 = 1;

    // Metadata values for stone 1.8 variants.
    pub const META_STONE: u8 = 0;
    pub const META_GRANITE: u8 = 1;
    pub const META_POLISHED_GRANITE: u8 = 2;
    pub const META_DIORITE: u8 = 3;
    pub const META_POLISHED_DIORITE: u8 = 4;
    pub const META_ANDESITE: u8 = 5;
    pub const META_POLISHED_ANDESITE: u8 = 6;

    pub const META_DIRT: u8 = 0;
    pub const META_COARSE_DIRT: u8 = 1;
    pub const META_PODZOL: u8 = 2;
    pub const META_RED_SAND: u8 = 1;
}

use blocks::*;

/// Generation toggles.
#[derive(Clone, Copy, Debug)]
pub struct WorldGenConfig {
    pub generate_caves: bool,
    pub generate_ores: bool,
    pub generate_vegetation: bool,
    pub generate_structures: bool,
    pub sea_level: i32,
}

impl Default for WorldGenConfig {
    fn default() -> Self {
        Self {
            generate_caves: true,
            generate_ores: true,
            generate_vegetation: true,
            generate_structures: true,
            sea_level: SEA_LEVEL,
        }
    }
}

/// Mutable 16x256x16 block buffer used while generating a chunk.
#[derive(Clone)]
pub struct ChunkPrimer {
    states: Box<[u16; CHUNK_VOLUME]>,
}

impl Default for ChunkPrimer {
    fn default() -> Self {
        Self::new()
    }
}

impl ChunkPrimer {
    pub fn new() -> Self {
        Self {
            states: Box::new([0u16; CHUNK_VOLUME]),
        }
    }

    #[inline]
    pub fn index(x: usize, y: usize, z: usize) -> usize {
        (y << 8) | (z << 4) | x
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize, z: usize) -> BlockState {
        if x >= 16 || z >= 16 || y >= 256 {
            return BlockState::AIR;
        }
        BlockState(self.states[Self::index(x, y, z)])
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, z: usize, state: BlockState) {
        if x < 16 && z < 16 && y < 256 {
            self.states[Self::index(x, y, z)] = state.0;
        }
    }

    #[inline]
    pub fn set_id(&mut self, x: usize, y: usize, z: usize, id: u16, meta: u8) {
        self.set(x, y, z, BlockState::new(id, meta));
    }

    #[inline]
    pub fn get_id(&self, x: usize, y: usize, z: usize) -> u16 {
        self.get(x, y, z).id()
    }

    pub fn states(&self) -> &[u16; CHUNK_VOLUME] {
        &self.states
    }

    /// Highest non-air y in a column, or None if the column is empty.
    pub fn top_y(&self, x: usize, z: usize) -> Option<usize> {
        (0..256).rev().find(|&y| self.get_id(x, y, z) != 0)
    }
}

#[derive(Clone)]
struct TerrainNoise {
    lower_limit: OctaveNoise,  // field_147431_j, 16 octaves
    upper_limit: OctaveNoise,  // field_147432_k, 16 octaves
    main: OctaveNoise,         // field_147429_l, 8 octaves
    surface: SimplexOctaves,   // field_147430_m, 4 octaves
    depth: OctaveNoise,        // noiseGen6, 16 octaves
    _scale: OctaveNoise,       // noiseGen5, 10 octaves
    _mob_spawner: OctaveNoise, // mobSpawnerNoise, 8 octaves
    parabolic: [f32; 25],
}

impl TerrainNoise {
    fn new(seed: i64) -> Self {
        let mut random = JavaRandom::new(seed);
        // The construction order consumes the same JavaRandom stream as
        // ChunkProviderGenerate's constructor.
        let lower_limit = OctaveNoise::new(&mut random, 16);
        let upper_limit = OctaveNoise::new(&mut random, 16);
        let main = OctaveNoise::new(&mut random, 8);
        let surface = SimplexOctaves::new(&mut random, 4);
        let scale = OctaveNoise::new(&mut random, 10);
        let depth = OctaveNoise::new(&mut random, 16);
        let mob_spawner = OctaveNoise::new(&mut random, 8);
        let mut parabolic = [0.0f32; 25];
        for i in -2..=2i32 {
            for j in -2..=2i32 {
                let f = 10.0f32 / math::sqrt_float((i * i + j * j) as f32 + 0.2f32);
                parabolic[(i + 2 + (j + 2) * 5) as usize] = f;
            }
        }
        Self {
            lower_limit,
            upper_limit,
            main,
            surface,
            depth,
            _scale: scale,
            _mob_spawner: mob_spawner,
            parabolic,
        }
    }
}

/// World generator for one seed, shareable across threads.
#[derive(Clone)]
pub struct WorldGen {
    seed: i64,
    biomes: BiomeSource,
    noise: TerrainNoise,
    config: WorldGenConfig,
}

impl WorldGen {
    pub fn new(seed: i64) -> Self {
        Self::with_config(seed, WorldGenConfig::default())
    }

    pub fn with_config(seed: i64, config: WorldGenConfig) -> Self {
        Self {
            seed,
            biomes: BiomeSource::new(seed),
            noise: TerrainNoise::new(seed),
            config,
        }
    }

    #[inline]
    pub fn seed(&self) -> i64 {
        self.seed
    }

    #[inline]
    pub fn config(&self) -> WorldGenConfig {
        self.config
    }

    #[inline]
    pub fn biomes(&self) -> &BiomeSource {
        &self.biomes
    }

    /// Generate a complete chunk column. `base_biomes` is the 10x10 raw biome
    /// grid around the chunk for density weighting; `chunk_biomes` is the final
    /// block-resolution biome array for the column.
    pub fn generate_chunk(&self, pos: ChunkPos) -> Chunk {
        let mut primer = ChunkPrimer::new();
        let base_biomes = self
            .biomes
            .biomes_for_generation(pos.x * 4 - 2, pos.z * 4 - 2, 10, 10);
        self.fill_base_terrain(pos, &base_biomes, &mut primer);

        let chunk_biomes = self.biomes.chunk_biomes(pos.x, pos.z);
        let mut rand = JavaRandom::new(
            (pos.x as i64)
                .wrapping_mul(341_873_128_712)
                .wrapping_add((pos.z as i64).wrapping_mul(132_897_987_541)),
        );
        self.replace_surface(pos, &chunk_biomes, &mut primer, &mut rand);

        if self.config.generate_caves {
            carve_caves(self.seed, pos.x, pos.z, &mut primer, &self.biomes);
        }

        if self.config.generate_ores
            || self.config.generate_vegetation
            || self.config.generate_structures
        {
            let mut pop_rand = JavaRandom::new(self.seed);
            let k = pop_rand.next_long() / 2 * 2 + 1;
            let l = pop_rand.next_long() / 2 * 2 + 1;
            let pop_seed = (pos.x as i64)
                .wrapping_mul(k)
                .wrapping_add((pos.z as i64).wrapping_mul(l))
                ^ self.seed;
            let mut rng = JavaRandom::new(pop_seed);
            if self.config.generate_ores {
                self.generate_ores(&mut primer, &mut rng);
            }
            if self.config.generate_structures {
                self.generate_dungeons(&mut primer, &mut rng);
            }
            if self.config.generate_vegetation {
                self.generate_vegetation(&mut primer, &mut rng, &chunk_biomes);
            }
        }
        let mut chunk = self.primer_to_chunk(pos, &primer, &chunk_biomes);
        chunk.mark_all_sections_dirty();
        chunk
    }

    fn primer_to_chunk(&self, pos: ChunkPos, primer: &ChunkPrimer, biomes: &[u8; 256]) -> Chunk {
        let mut chunk = Chunk::new(pos);
        chunk.set_biomes(*biomes);
        for (index, raw) in primer.states().iter().enumerate() {
            if *raw == 0 {
                continue;
            }
            let x = index & 15;
            let z = (index >> 4) & 15;
            let y = index >> 8;
            chunk.set_block_generated(x, y, z, BlockState(*raw));
        }
        chunk.refresh_heightmap();
        chunk
    }

    /// Exact density pass from `ChunkProviderGenerate.func_147423_a` plus the
    /// interpolated stone/water fill from `setBlocksInChunk`.
    fn fill_base_terrain(&self, pos: ChunkPos, biomes_gen: &[i32], primer: &mut ChunkPrimer) {
        let x = pos.x * 4;
        let z = pos.z * 4;
        let coordinate_scale = 684.412f64;
        let height_scale = 684.412f64;
        let upper_limit_scale = 512.0f64;
        let lower_limit_scale = 512.0f64;
        let depth_scale = 200.0f64;
        let main_scale_x = 80.0f64;
        let main_scale_y = 160.0f64;
        let main_scale_z = 80.0f64;
        let base_size = 8.5f64;
        let stretch_y = 12.0f64;
        let sea_level = self.config.sea_level;

        // Depth noise uses the 2D overload: (x, z, 5, 5, 200, 200).
        let depth_noise =
            self.noise
                .depth
                .generate_noise_2d(None, x, z, 5, 5, depth_scale, depth_scale);
        let main_noise = self.noise.main.generate_noise_octaves(
            None,
            x,
            0,
            z,
            5,
            33,
            5,
            coordinate_scale / main_scale_x,
            height_scale / main_scale_y,
            coordinate_scale / main_scale_z,
        );
        let lower_noise = self.noise.lower_limit.generate_noise_octaves(
            None,
            x,
            0,
            z,
            5,
            33,
            5,
            coordinate_scale,
            height_scale,
            coordinate_scale,
        );
        let upper_noise = self.noise.upper_limit.generate_noise_octaves(
            None,
            x,
            0,
            z,
            5,
            33,
            5,
            coordinate_scale,
            height_scale,
            coordinate_scale,
        );

        let mut density = [0.0f64; 825];
        let mut depth_index = 0usize;
        let mut noise_index = 0usize;

        for k in 0..5usize {
            for l in 0..5usize {
                let mut f2 = 0.0f32;
                let mut f3 = 0.0f32;
                let mut f4 = 0.0f32;
                let center = biome_info(biomes_gen[k + 2 + (l + 2) * 10]);
                for j1 in -2..=2i32 {
                    for k1 in -2..=2i32 {
                        let neighbor = biome_info(
                            biomes_gen[(k as i32 + j1 + 2) as usize
                                + ((l as i32 + k1 + 2) as usize) * 10],
                        );
                        let f5 = neighbor.root_height;
                        let f6 = neighbor.height_variation;
                        let mut f7 =
                            self.noise.parabolic[(j1 + 2 + (k1 + 2) * 5) as usize] / (f5 + 2.0f32);
                        if neighbor.root_height > center.root_height {
                            f7 /= 2.0f32;
                        }
                        f2 += f6 * f7;
                        f3 += f5 * f7;
                        f4 += f7;
                    }
                }
                f2 /= f4;
                f3 /= f4;
                f2 = f2 * 0.9f32 + 0.1f32;
                f3 = (f3 * 4.0f32 - 1.0f32) / 8.0f32;
                let mut d7 = depth_noise[depth_index] / 8000.0;
                depth_index += 1;
                if d7 < 0.0 {
                    d7 = -d7 * 0.3;
                }
                d7 = d7 * 3.0 - 2.0;
                if d7 < 0.0 {
                    d7 /= 2.0;
                    if d7 < -1.0 {
                        d7 = -1.0;
                    }
                    d7 /= 1.4;
                    d7 /= 2.0;
                } else {
                    if d7 > 1.0 {
                        d7 = 1.0;
                    }
                    d7 /= 8.0;
                }
                let mut d8 = f3 as f64;
                let d9 = f2 as f64;
                d8 += d7 * 0.2;
                d8 = d8 * base_size / 8.0;
                let d0 = base_size + d8 * 4.0;

                for l1 in 0..33usize {
                    let mut d1 = (l1 as f64 - d0) * stretch_y * 128.0 / 256.0 / d9;
                    if d1 < 0.0 {
                        d1 *= 4.0;
                    }
                    let d2 = lower_noise[noise_index] / lower_limit_scale;
                    let d3 = upper_noise[noise_index] / upper_limit_scale;
                    let d4 = (main_noise[noise_index] / 10.0 + 1.0) / 2.0;
                    let mut d5 = math::denormalize_clamp(d2, d3, d4) - d1;
                    if l1 > 29 {
                        let d6 = ((l1 as f32 - 29.0) / 3.0f32) as f64;
                        d5 = d5 * (1.0 - d6) + -10.0 * d6;
                    }
                    density[noise_index] = d5;
                    noise_index += 1;
                }
            }
        }

        for i in 0..4usize {
            let j = i * 5;
            let k = (i + 1) * 5;
            for l in 0..4usize {
                let i1 = (j + l) * 33;
                let j1 = (j + l + 1) * 33;
                let k1 = (k + l) * 33;
                let l1 = (k + l + 1) * 33;
                for i2 in 0..32usize {
                    let d0 = 0.125;
                    let mut d1 = density[i1 + i2];
                    let mut d2 = density[j1 + i2];
                    let mut d3 = density[k1 + i2];
                    let mut d4 = density[l1 + i2];
                    let d5 = (density[i1 + i2 + 1] - d1) * d0;
                    let d6 = (density[j1 + i2 + 1] - d2) * d0;
                    let d7 = (density[k1 + i2 + 1] - d3) * d0;
                    let d8 = (density[l1 + i2 + 1] - d4) * d0;
                    for j2 in 0..8usize {
                        let d9 = 0.25;
                        let mut d10 = d1;
                        let mut d11 = d2;
                        let d12 = (d3 - d1) * d9;
                        let d13 = (d4 - d2) * d9;
                        for k2 in 0..4usize {
                            let d14 = 0.25;
                            let d16 = (d11 - d10) * d14;
                            let mut value = d10 - d16;
                            for l2 in 0..4usize {
                                value += d16;
                                let y = i2 * 8 + j2;
                                let bx = i * 4 + k2;
                                let bz = l * 4 + l2;
                                if value > 0.0 {
                                    primer.set(bx, y, bz, BlockState::new(STONE, 0));
                                } else if (y as i32) < sea_level {
                                    primer.set(bx, y, bz, BlockState::new(WATER, 0));
                                }
                            }
                            d10 += d12;
                            d11 += d13;
                        }
                        d1 += d5;
                        d2 += d6;
                        d3 += d7;
                        d4 += d8;
                    }
                }
            }
        }
    }

    /// Surface replacement equivalent to `replaceBlocksForBiome` and
    /// `BiomeGenBase.generateBiomeTerrain`.
    fn replace_surface(
        &self,
        pos: ChunkPos,
        chunk_biomes: &[u8; 256],
        primer: &mut ChunkPrimer,
        rand: &mut JavaRandom,
    ) {
        let stone_noise = self.noise.surface.sample_2d(
            None,
            (pos.x * 16) as f64,
            (pos.z * 16) as f64,
            16,
            16,
            0.0625,
            0.0625,
            1.0,
        );
        let sea_level = self.config.sea_level;
        for i in 0..16usize {
            for j in 0..16usize {
                let biome_id = chunk_biomes[j + i * 16] as i32;
                let info = biome_info(biome_id);
                let noise_val = stone_noise[j + i * 16];
                let mut top = Some(BlockState::new(info.top_block, 0));
                let mut filler = BlockState::new(info.filler_block, 0);
                let mut j_depth = -1i32;
                let depth = (noise_val / 3.0 + 3.0 + rand.next_double() * 0.25) as i32;
                // Primer local coordinates: x = column j, z = row i.
                let local_x = j;
                let local_z = i;
                for y in (0..=255usize).rev() {
                    if (y as i32) <= rand.next_int_bound(5) {
                        primer.set(local_x, y, local_z, BlockState::new(BEDROCK, 0));
                        continue;
                    }
                    let current = primer.get(local_x, y, local_z);
                    if current.id() == 0 {
                        j_depth = -1;
                    } else if current.id() == STONE {
                        if j_depth == -1 {
                            if depth <= 0 {
                                top = None;
                                filler = BlockState::new(STONE, 0);
                            } else if (y as i32) >= sea_level - 4 && (y as i32) <= sea_level + 1 {
                                top = Some(BlockState::new(info.top_block, 0));
                                filler = BlockState::new(info.filler_block, 0);
                            }
                            if (y as i32) < sea_level && top.map_or(true, |s| s.id() == 0) {
                                if biome_info(biome_id).temperature < 0.15 {
                                    top = Some(BlockState::new(ICE, 0));
                                } else {
                                    top = Some(BlockState::new(WATER, 0));
                                }
                            }
                            j_depth = depth;
                            if (y as i32) >= sea_level - 1 {
                                primer.set(
                                    local_x,
                                    y,
                                    local_z,
                                    top.unwrap_or(BlockState::new(STONE, 0)),
                                );
                            } else if (y as i32) < sea_level - 7 - depth {
                                top = None;
                                filler = BlockState::new(STONE, 0);
                                primer.set(local_x, y, local_z, BlockState::new(GRAVEL, 0));
                            } else {
                                primer.set(local_x, y, local_z, filler);
                            }
                        } else if j_depth > 0 {
                            j_depth -= 1;
                            primer.set(local_x, y, local_z, filler);
                            if j_depth == 0 && filler.id() == SAND {
                                j_depth = rand.next_int_bound(4) + (y as i32 - 63).max(0);
                                filler = BlockState::new(SANDSTONE, 0);
                            }
                        }
                    }
                }
            }
        }

        // Ice and snow cover, matching the precipitation pass.
        for i in 0..16usize {
            for j in 0..16usize {
                let biome_id = chunk_biomes[j + i * 16] as i32;
                let info = biome_info(biome_id);
                if info.is_snowy {
                    // Find the highest non-air block in the column.
                    if let Some(top) = primer.top_y(j, i) {
                        let id = primer.get_id(j, top, i);
                        if top < 255
                            && id != WATER
                            && id != ICE
                            && id != SNOW_LAYER
                            && id != LAVA
                            && info.temperature < 0.15
                            && info.rainfall > 0.0
                        {
                            primer.set(j, top + 1, i, BlockState::new(SNOW_LAYER, 0));
                        }
                        if id == WATER && info.temperature < 0.15 {
                            primer.set(j, top, i, BlockState::new(ICE, 0));
                        }
                    }
                }
            }
        }
    }

    fn generate_ores(&self, primer: &mut ChunkPrimer, rand: &mut JavaRandom) {
        // (count, size, min_y, max_y, block, meta)
        let mut veins: [OreSpec; 12] = [
            OreSpec::new(20, 16, 0, 128, COAL_ORE, 0),
            OreSpec::new(20, 8, 0, 64, IRON_ORE, 0),
            OreSpec::new(2, 8, 0, 32, GOLD_ORE, 0),
            OreSpec::new(8, 7, 0, 16, REDSTONE_ORE, 0),
            OreSpec::new(1, 7, 0, 16, DIAMOND_ORE, 0),
            OreSpec::new(1, 6, 16, 32, LAPIS_ORE, 0),
            OreSpec::new(10, 33, 0, 256, DIRT, 0),
            OreSpec::new(8, 33, 0, 256, GRAVEL, 0),
            OreSpec::new(10, 33, 0, 80, GRANITE, META_GRANITE),
            OreSpec::new(10, 33, 0, 80, DIORITE, META_DIORITE),
            OreSpec::new(10, 33, 0, 80, ANDESITE, META_ANDESITE),
            OreSpec::new(2, 8, 0, 16, EMERALD_ORE, 0),
        ];
        for spec in &mut veins {
            if spec.block == EMERALD_ORE && rand.next_int_bound(4) != 0 {
                continue;
            }
            for _ in 0..spec.count {
                let x = rand.next_int_bound(16) as usize;
                let z = rand.next_int_bound(16) as usize;
                let span = (spec.max_y - spec.min_y).max(1);
                let y = (spec.min_y + rand.next_int_bound(span)) as usize;
                vein_blob(primer, rand, x, y, z, spec.size, spec.block, spec.meta);
            }
        }
    }

    fn generate_vegetation(
        &self,
        primer: &mut ChunkPrimer,
        rand: &mut JavaRandom,
        biomes: &[u8; 256],
    ) {
        // Ground cover and flowers.
        for _ in 0..18 {
            let x = rand.next_int_bound(16) as usize;
            let z = rand.next_int_bound(16) as usize;
            let biome = biome_info(biomes[x + z * 16] as i32);
            if biome.temperature < 0.15 || biome.root_height < -0.1 || biome.is_mesa {
                continue;
            }
            let ground = match top_solid(primer, x, z) {
                Some(y) if primer.get_id(x, y, z) == GRASS => y,
                _ => continue,
            };
            if ground + 1 >= 255 || !primer.get(x, ground + 1, z).is_air() {
                continue;
            }
            let pick = rand.next_int_bound(10);
            if pick < 7 {
                let meta = if rand.next_int_bound(3) == 0 { 2 } else { 1 };
                primer.set(x, ground + 1, z, BlockState::new(TALLGRASS, meta));
            } else if pick == 7 {
                primer.set(x, ground + 1, z, BlockState::new(YELLOW_FLOWER, 0));
            } else if pick == 8 {
                primer.set(
                    x,
                    ground + 1,
                    z,
                    BlockState::new(RED_FLOWER, rand.next_int_bound(9) as u8),
                );
            } else {
                primer.set(x, ground + 1, z, BlockState::new(DOUBLE_PLANT, 2));
                primer.set(x, ground + 2, z, BlockState::new(DOUBLE_PLANT, 10));
            }
        }

        // Trees.
        for _ in 0..12 {
            let x = rand.next_int_bound(16) as usize;
            let z = rand.next_int_bound(16) as usize;
            let biome = biome_info(biomes[x + z * 16] as i32);
            let density = match biomes[x + z * 16] {
                4 | 18 | 27 | 28 | 29 | 32 | 33 => 6, // forests / taiga
                21..=23 => 5,                         // jungle
                5 | 19 | 30 | 31 => 4,                // taiga
                1 | 35 | 36 | 2 | 17 => 1,            // plains / savanna / desert
                6 => 2,                               // swamp
                3 | 20 | 34 => 2,                     // hills
                _ => 1,
            };
            if rand.next_int_bound(8) >= density {
                continue;
            }
            if biome.temperature < 0.15 || biome.root_height < -0.1 || biome.is_mesa {
                continue;
            }
            let ground = match top_solid(primer, x, z) {
                Some(y) if primer.get_id(x, y, z) == GRASS => y,
                _ => continue,
            };
            let height = ground + 1;
            if height + 8 >= 255 {
                continue;
            }
            if !can_place_tree(primer, x, z, height, 2) {
                continue;
            }
            let species = tree_species(biomes[x + z * 16], rand);
            place_tree(primer, x, height, z, species, rand);
        }

        // Cacti in hot dry biomes.
        for _ in 0..4 {
            let x = rand.next_int_bound(16) as usize;
            let z = rand.next_int_bound(16) as usize;
            let biome = biome_info(biomes[x + z * 16] as i32);
            if biome.temperature < 1.0 || biome.rainfall > 0.1 {
                continue;
            }
            if rand.next_int_bound(3) != 0 {
                continue;
            }
            if let Some(y) = top_solid(primer, x, z) {
                if primer.get_id(x, y, z) == SAND {
                    let h = 1 + rand.next_int_bound(3) as usize;
                    if x > 0 && x < 15 && z > 0 && z < 15 {
                        for dy in 1..=h {
                            if primer.get(x, y + dy, z).is_air() {
                                primer.set(x, y + dy, z, BlockState::new(CACTUS, 0));
                            }
                        }
                    }
                }
            }
        }

        // Sugar cane on shore columns.
        for _ in 0..4 {
            let x = rand.next_int_bound(16) as usize;
            let z = rand.next_int_bound(16) as usize;
            if rand.next_int_bound(4) != 0 {
                continue;
            }
            let ground = match top_solid(primer, x, z) {
                Some(y) => y,
                None => continue,
            };
            let gid = primer.get_id(x, ground, z);
            if gid != SAND && gid != GRASS && gid != DIRT {
                continue;
            }
            let mut near_water = false;
            for (dx, dz) in [
                (-2i32, 0),
                (2, 0),
                (0, -2),
                (0, 2),
                (-1, 0),
                (1, 0),
                (0, -1),
                (0, 1),
            ] {
                let nx = x as i32 + dx;
                let nz = z as i32 + dz;
                if (0..16).contains(&nx)
                    && (0..16).contains(&nz)
                    && primer.get_id(nx as usize, ground, nz as usize) == WATER
                {
                    near_water = true;
                    break;
                }
            }
            if near_water {
                let h = 1 + rand.next_int_bound(3) as usize;
                for dy in 1..=h {
                    if primer.get(x, ground + dy, z).is_air() {
                        primer.set(x, ground + dy, z, BlockState::new(REEDS, 0));
                    }
                }
            }
        }

        // Pumpkins, melons, lily pads and mushrooms.
        for _ in 0..8 {
            let x = rand.next_int_bound(16) as usize;
            let z = rand.next_int_bound(16) as usize;
            let biome_id = biomes[x + z * 16];
            let biome = biome_info(biome_id as i32);
            if biome_id == 6 && rand.next_int_bound(4) == 0 {
                if let Some(top) = primer.top_y(x, z) {
                    if primer.get_id(x, top, z) == WATER && primer.get(x, top + 1, z).is_air() {
                        primer.set(x, top + 1, z, BlockState::new(WATERLILY, 0));
                    }
                }
            } else if matches!(biome_id, 21..=23) && rand.next_int_bound(12) == 0 {
                if let Some(g) = top_solid(primer, x, z) {
                    if primer.get_id(x, g, z) == GRASS && primer.get(x, g + 1, z).is_air() {
                        primer.set(x, g + 1, z, BlockState::new(MELON_BLOCK, 0));
                    }
                }
            } else if matches!(biome_id, 29 | 6) && rand.next_int_bound(6) == 0 {
                if let Some(g) = top_solid(primer, x, z) {
                    if primer.get_id(x, g, z) == GRASS && primer.get(x, g + 1, z).is_air() {
                        primer.set(
                            x,
                            g + 1,
                            z,
                            BlockState::new(
                                if rand.next_boolean() {
                                    BROWN_MUSHROOM
                                } else {
                                    RED_MUSHROOM
                                },
                                0,
                            ),
                        );
                    }
                }
            } else if biome.temperature > 0.5
                && (biome_id == 1 || biome_id == 4)
                && rand.next_int_bound(24) == 0
            {
                if let Some(g) = top_solid(primer, x, z) {
                    if primer.get_id(x, g, z) == GRASS && primer.get(x, g + 1, z).is_air() {
                        primer.set(
                            x,
                            g + 1,
                            z,
                            BlockState::new(PUMPKIN, rand.next_int_bound(4) as u8),
                        );
                    }
                }
            }
        }

        // Dead bushes in deserts.
        for _ in 0..6 {
            let x = rand.next_int_bound(16) as usize;
            let z = rand.next_int_bound(16) as usize;
            let biome = biome_info(biomes[x + z * 16] as i32);
            if biome.temperature >= 1.5 && rand.next_int_bound(4) == 0 {
                if let Some(g) = top_solid(primer, x, z) {
                    if primer.get_id(x, g, z) == SAND && primer.get(x, g + 1, z).is_air() {
                        primer.set(x, g + 1, z, BlockState::new(DEADBUSH, 0));
                    }
                }
            }
        }
    }

    /// Small cobblestone rooms with a spawner and chest, generated whole inside
    /// the chunk so no cross-chunk writes or ordering dependencies exist.
    fn generate_dungeons(&self, primer: &mut ChunkPrimer, rand: &mut JavaRandom) {
        if rand.next_int_bound(8) != 0 {
            return;
        }
        let w = 5 + rand.next_int_bound(3) as usize;
        let h = 3 + rand.next_int_bound(2) as usize;
        let d = 5 + rand.next_int_bound(3) as usize;
        if w >= 15 || d >= 15 {
            return;
        }
        let x0 = 1 + rand.next_int_bound(16 - w as i32 - 1) as usize;
        let z0 = 1 + rand.next_int_bound(16 - d as i32 - 1) as usize;
        let y0 = 8 + rand.next_int_bound(48) as usize;
        // Require solid stone around the room.
        for y in y0.saturating_sub(1)..(y0 + h + 2).min(256) {
            for z in z0.saturating_sub(1)..(z0 + d + 1).min(16) {
                for x in x0.saturating_sub(1)..(x0 + w + 1).min(16) {
                    let id = primer.get_id(x, y, z);
                    let is_edge = y == y0.saturating_sub(1)
                        || y == y0 + h
                        || x == x0.saturating_sub(1)
                        || x == x0 + w
                        || z == z0.saturating_sub(1)
                        || z == z0 + d;
                    if is_edge
                        && id != STONE
                        && id != DIRT
                        && id != ANDESITE
                        && id != GRANITE
                        && id != DIORITE
                    {
                        return;
                    }
                }
            }
        }
        for y in y0..y0 + h {
            for z in z0..z0 + d {
                for x in x0..x0 + w {
                    let edge = y == y0
                        || y == y0 + h - 1
                        || z == z0
                        || z == z0 + d - 1
                        || x == x0
                        || x == x0 + w - 1;
                    if edge {
                        let r = rand.next_int_bound(10);
                        let id = if r < 7 {
                            4
                        } else if r < 9 {
                            MOSSY_COBBLESTONE
                        } else {
                            STONE
                        };
                        primer.set(x, y, z, BlockState::new(id, 0));
                    } else {
                        primer.set(x, y, z, BlockState::AIR);
                    }
                }
            }
        }
        // Floor pattern and pillars.
        for z in z0 + 1..z0 + d - 1 {
            for x in x0 + 1..x0 + w - 1 {
                primer.set(
                    x,
                    y0,
                    z,
                    BlockState::new(
                        if rand.next_int_bound(4) == 0 {
                            MOSSY_COBBLESTONE
                        } else {
                            4
                        },
                        0,
                    ),
                );
            }
        }
        let sx = x0 + 1 + rand.next_int_bound((w as i32 - 2).max(1)) as usize;
        let sz = z0 + 1 + rand.next_int_bound((d as i32 - 2).max(1)) as usize;
        primer.set(sx, y0 + 1, sz, BlockState::new(MOB_SPAWNER, 0));
        let cx = if sx + 1 < x0 + w - 1 {
            sx + 1
        } else {
            sx.saturating_sub(1)
        };
        primer.set(cx, y0 + 1, sz, BlockState::new(54, 0));
    }
}

struct OreSpec {
    count: i32,
    size: i32,
    min_y: i32,
    max_y: i32,
    block: u16,
    meta: u8,
}

impl OreSpec {
    const fn new(count: i32, size: i32, min_y: i32, max_y: i32, block: u16, meta: u8) -> Self {
        Self {
            count,
            size,
            min_y,
            max_y,
            block,
            meta,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn vein_blob(
    primer: &mut ChunkPrimer,
    rand: &mut JavaRandom,
    x: usize,
    y: usize,
    z: usize,
    size: i32,
    block: u16,
    meta: u8,
) {
    let angle = rand.next_float() as f64 * PI;
    let half = size as f64 / 8.0;
    let sin_a = angle.sin();
    let cos_a = angle.cos();
    let xs = x as f64 + ((rand.next_double() - 0.5) * 2.0) * half * 0.5;
    let ys = y as f64 + ((rand.next_double() - 0.5) * 2.0) * half * 0.5;
    let zs = z as f64 + ((rand.next_double() - 0.5) * 2.0) * half * 0.5;
    let xe = xs + sin_a * size as f64;
    let ye = ys;
    let ze = zs + cos_a * size as f64;
    for t in 0..=size {
        let f = t as f64 / size as f64;
        let cx = xs + (xe - xs) * f;
        let cy = ys + (ye - ys) * f;
        let cz = zs + (ze - zs) * f;
        let radius = half * (f * 3.0 + 1.0) * 0.5 + 0.5;
        let min_x = (cx - radius).floor() as i32;
        let max_x = (cx + radius).ceil() as i32;
        let min_y = (cy - radius).floor() as i32;
        let max_y = (cy + radius).ceil() as i32;
        let min_z = (cz - radius).floor() as i32;
        let max_z = (cz + radius).ceil() as i32;
        for by in min_y..=max_y {
            for bz in min_z..=max_z {
                for bx in min_x..=max_x {
                    if !(0..16).contains(&bx) || !(0..16).contains(&bz) || !(0..256).contains(&by) {
                        continue;
                    }
                    let dx = (bx as f64 + 0.5 - cx) / radius;
                    let dy = (by as f64 + 0.5 - cy) / radius;
                    let dz = (bz as f64 + 0.5 - cz) / radius;
                    if dx * dx + dy * dy + dz * dz <= 1.0 {
                        let (ux, uy, uz) = (bx as usize, by as usize, bz as usize);
                        let id = primer.get_id(ux, uy, uz);
                        if id == STONE && primer.get(ux, uy, uz).meta() == 0 {
                            primer.set(ux, uy, uz, BlockState::new(block, meta));
                        }
                    }
                }
            }
        }
    }
}

fn top_solid(primer: &ChunkPrimer, x: usize, z: usize) -> Option<usize> {
    for y in (0..256).rev() {
        let id = primer.get_id(x, y, z);
        if id != 0 && id != WATER && id != FLOWING_WATER && id != LEAVES && id != LOG {
            return Some(y);
        }
    }
    None
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TreeSpecies {
    Oak,
    Birch,
    Spruce,
    Jungle,
    Acacia,
    DarkOak,
}

fn tree_species(biome_id: u8, rand: &mut JavaRandom) -> TreeSpecies {
    match biome_id {
        27 | 28 => TreeSpecies::Birch,
        5 | 19 | 30 | 31 | 32 | 33 | 13 | 12 => TreeSpecies::Spruce,
        21..=23 => TreeSpecies::Jungle,
        35 | 36 => TreeSpecies::Acacia,
        29 => TreeSpecies::DarkOak,
        4 | 18 => {
            if rand.next_int_bound(4) == 0 {
                TreeSpecies::Birch
            } else {
                TreeSpecies::Oak
            }
        }
        _ => TreeSpecies::Oak,
    }
}

fn can_place_tree(primer: &ChunkPrimer, x: usize, z: usize, height: usize, radius: usize) -> bool {
    if x < radius || x + radius >= 16 || z < radius || z + radius >= 16 {
        return false;
    }
    if height + 12 >= 256 {
        return false;
    }
    for dz in 0..=2 {
        for dx in 0..=1 {
            if !primer.get(x + dx, height + 8 + dz, z).is_air() {
                return false;
            }
        }
    }
    true
}

fn place_tree(
    primer: &mut ChunkPrimer,
    x: usize,
    base_y: usize,
    z: usize,
    species: TreeSpecies,
    rand: &mut JavaRandom,
) {
    let (trunk_id, trunk_meta, leaf_id, leaf_meta, trunk_height): (u16, u8, u16, u8, usize) =
        match species {
            TreeSpecies::Oak => (LOG, 0, LEAVES, 0, 4 + rand.next_int_bound(3) as usize),
            TreeSpecies::Birch => (LOG, 2, LEAVES, 2, 5 + rand.next_int_bound(3) as usize),
            TreeSpecies::Spruce => (LOG, 1, LEAVES, 1, 6 + rand.next_int_bound(4) as usize),
            TreeSpecies::Jungle => (LOG, 3, LEAVES, 3, 7 + rand.next_int_bound(5) as usize),
            TreeSpecies::Acacia => (LOG2, 0, LEAVES2, 0, 5 + rand.next_int_bound(2) as usize),
            TreeSpecies::DarkOak => (LOG2, 1, LEAVES2, 1, 6 + rand.next_int_bound(3) as usize),
        };
    let trunk_height = trunk_height.min(12);
    if base_y + trunk_height + 3 >= 256 {
        return;
    }

    for dy in 0..trunk_height {
        primer.set(x, base_y + dy, z, BlockState::new(trunk_id, trunk_meta));
    }

    let top = base_y + trunk_height;
    if species == TreeSpecies::Spruce {
        let mut radius = 0usize;
        let mut y = top + 2;
        let mut layer = 0;
        while y > base_y + 2 {
            let r = if layer == 0 {
                0
            } else if radius >= 2 && layer % 2 == 0 {
                radius - 1
            } else {
                radius
            };
            for dz in 0..=2 * r {
                for dx in 0..=2 * r {
                    let px = x + dx - r;
                    let pz = z + dz - r;
                    if (dx == 0 || dx == 2 * r) && (dz == 0 || dz == 2 * r) && r > 0 {
                        continue;
                    }
                    if primer.get_id(px, y, pz) == 0 {
                        primer.set(px, y, pz, BlockState::new(leaf_id, leaf_meta));
                    }
                }
            }
            y = y.saturating_sub(1);
            layer += 1;
            if layer % 2 == 0 {
                radius = (radius + 1).min(2);
            }
        }
    } else if species == TreeSpecies::Acacia {
        // Angled canopy: simple flat top layers.
        for dy in 0..=2 {
            let r = if dy == 0 { 2 } else { 1 };
            let y = top + dy;
            for dz in 0..=2 * r {
                for dx in 0..=2 * r {
                    let px = x + dx - r;
                    let pz = z + dz - r;
                    if species == TreeSpecies::Acacia
                        && (dy == 2 || dy == 0)
                        && r == 2
                        && (dx == 0 || dx == 4)
                        && (dz == 0 || dz == 4)
                    {
                        continue;
                    }
                    if primer.get(px, y, pz).is_air() {
                        primer.set(px, y, pz, BlockState::new(leaf_id, leaf_meta));
                    }
                }
            }
        }
    } else {
        let start = top.saturating_sub(3);
        for y in start..=top + 1 {
            let distance = if y >= top { 1 } else { top - y };
            let radius = if distance >= 3 { 1 } else { 2 };
            for dz in 0..=2 * radius {
                for dx in 0..=2 * radius {
                    let px = x + dx - radius;
                    let pz = z + dz - radius;
                    if px == x && pz == z && y < top {
                        continue;
                    }
                    if radius == 2
                        && (dx == 0 || dx == 4)
                        && (dz == 0 || dz == 4)
                        && y > top - 2
                        && rand.next_int_bound(2) == 0
                    {
                        continue;
                    }
                    if primer.get(px, y, pz).is_air() {
                        primer.set(px, y, pz, BlockState::new(leaf_id, leaf_meta));
                    }
                }
            }
        }
    }
    // Occasional vines on jungle trees.
    if species == TreeSpecies::Jungle {
        for dy in 2..trunk_height {
            if rand.next_int_bound(3) == 0 {
                let side = rand.next_int_bound(4);
                let (vx, vz) = match side {
                    0 => (x.saturating_sub(1), z),
                    1 => (x + 1, z),
                    2 => (x, z.saturating_sub(1)),
                    _ => (x, z + 1),
                };
                if vx < 16 && vz < 16 && primer.get(vx, base_y + dy, vz).is_air() {
                    primer.set(vx, base_y + dy, vz, BlockState::new(VINE, 1 << side));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Cave carver (MapGenCaves port)
// ---------------------------------------------------------------------------

struct CaveCarver<'a> {
    seed: i64,
    biomes: &'a BiomeSource,
}

fn carve_caves(
    seed: i64,
    chunk_x: i32,
    chunk_z: i32,
    primer: &mut ChunkPrimer,
    biomes: &BiomeSource,
) {
    let carver = CaveCarver { seed, biomes };
    carver.generate(chunk_x, chunk_z, primer);
}

impl<'a> CaveCarver<'a> {
    fn generate(&self, target_x: i32, target_z: i32, primer: &mut ChunkPrimer) {
        let mut rand = JavaRandom::new(self.seed);
        let j = rand.next_long();
        let k = rand.next_long();
        let range = 8i32;
        for l in target_x - range..=target_x + range {
            for i1 in target_z - range..=target_z + range {
                let chunk_seed =
                    (l as i64).wrapping_mul(j) ^ (i1 as i64).wrapping_mul(k) ^ self.seed;
                let mut local_rand = JavaRandom::new(chunk_seed);
                // Cave origins belong to the source chunk (l, i1). Only the
                // carver's bounds check uses the target chunk being generated.
                // Using the target as origin for all 17x17 neighbours carves
                // far too many caves and breaks continuity at chunk borders.
                self.recursive_generate(&mut local_rand, l, i1, target_x, target_z, primer);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn recursive_generate(
        &self,
        rand: &mut JavaRandom,
        source_x: i32,
        source_z: i32,
        target_x: i32,
        target_z: i32,
        primer: &mut ChunkPrimer,
    ) {
        let room_bound = rand.next_int_bound(15) + 1;
        let outer_bound = rand.next_int_bound(room_bound) + 1;
        let mut count = rand.next_int_bound(outer_bound);
        if rand.next_int_bound(7) != 0 {
            count = 0;
        }
        for _ in 0..count {
            let x = (source_x * 16 + rand.next_int_bound(16)) as f64;
            let height_bound = rand.next_int_bound(120) + 8;
            let y = rand.next_int_bound(height_bound) as f64;
            let z = (source_z * 16 + rand.next_int_bound(16)) as f64;
            let mut branches = 1;
            if rand.next_int_bound(4) == 0 {
                let tunnel_seed = rand.next_long();
                let radius = 1.0 + rand.next_float() * 6.0;
                self.carve_tunnel(
                    tunnel_seed,
                    target_x,
                    target_z,
                    primer,
                    x,
                    y,
                    z,
                    radius,
                    0.0,
                    0.0,
                    -1,
                    -1,
                    0.5,
                );
                branches += rand.next_int_bound(4);
            }
            for _ in 0..branches {
                let yaw = rand.next_float() * (std::f32::consts::PI * 2.0);
                let pitch_step = (rand.next_float() - 0.5) * 2.0 / 8.0;
                let mut radius = rand.next_float() * 2.0 + rand.next_float();
                if rand.next_int_bound(10) == 0 {
                    radius *= rand.next_float() * rand.next_float() * 3.0 + 1.0;
                }
                let tunnel_seed = rand.next_long();
                self.carve_tunnel(
                    tunnel_seed,
                    target_x,
                    target_z,
                    primer,
                    x,
                    y,
                    z,
                    radius,
                    yaw,
                    pitch_step,
                    0,
                    0,
                    1.0,
                );
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn carve_tunnel(
        &self,
        seed: i64,
        target_x: i32,
        target_z: i32,
        primer: &mut ChunkPrimer,
        mut x: f64,
        mut y: f64,
        mut z: f64,
        radius: f32,
        mut yaw: f32,
        mut pitch_step: f32,
        mut start: i32,
        mut end: i32,
        height_scale: f64,
    ) {
        let mut rand = JavaRandom::new(seed);
        let center_x = (target_x * 16 + 8) as f64;
        let center_z = (target_z * 16 + 8) as f64;
        let mut yaw_change = 0.0f32;
        let mut pitch = 0.0f32;
        if end <= 0 {
            let i = 8 * 16 - 16;
            end = i - rand.next_int_bound(i / 4);
        }
        let mut branched = false;
        if start == -1 {
            start = end / 2;
            branched = true;
        }
        let split_at = rand.next_int_bound(end / 2) + end / 4;
        let widen = rand.next_int_bound(6) == 0;
        let mut step = start;
        while step < end {
            let d2 = 1.5
                + (math::sin(step as f32 * std::f32::consts::PI / end as f32) * radius * 1.0)
                    as f64;
            let d3 = d2 * height_scale;
            let f2 = math::cos(pitch);
            let f3 = math::sin(pitch);
            x += (math::cos(yaw) * f2) as f64;
            y += f3 as f64;
            z += (math::sin(yaw) * f2) as f64;
            if widen {
                pitch *= 0.92;
            } else {
                pitch *= 0.7;
            }
            pitch += pitch_step * 0.1;
            yaw += yaw_change * 0.1;
            pitch_step *= 0.9;
            yaw_change *= 0.75;
            pitch_step += (rand.next_float() - rand.next_float()) * rand.next_float() * 2.0;
            yaw_change += (rand.next_float() - rand.next_float()) * rand.next_float() * 4.0;

            if !branched && step == split_at && radius > 1.0 && end > 0 {
                let s1 = rand.next_long();
                let r1 = rand.next_float() * 0.5 + 0.5;
                self.carve_tunnel(
                    s1,
                    target_x,
                    target_z,
                    primer,
                    x,
                    y,
                    z,
                    r1,
                    yaw - std::f32::consts::FRAC_PI_2,
                    pitch_step / 3.0,
                    step,
                    end,
                    1.0,
                );
                let s2 = rand.next_long();
                let r2 = rand.next_float() * 0.5 + 0.5;
                self.carve_tunnel(
                    s2,
                    target_x,
                    target_z,
                    primer,
                    x,
                    y,
                    z,
                    r2,
                    yaw + std::f32::consts::FRAC_PI_2,
                    pitch_step / 3.0,
                    step,
                    end,
                    1.0,
                );
                return;
            }

            if branched || rand.next_int_bound(4) != 0 {
                let d4 = x - center_x;
                let d5 = z - center_z;
                let d6 = (end - step) as f64;
                let d7 = (radius + 2.0 + 16.0) as f64;
                if d4 * d4 + d5 * d5 - d6 * d6 > d7 * d7 {
                    return;
                }
                if x >= center_x - 16.0 - d2 * 2.0
                    && z >= center_z - 16.0 - d2 * 2.0
                    && x <= center_x + 16.0 + d2 * 2.0
                    && z <= center_z + 16.0 + d2 * 2.0
                {
                    let base_x = target_x * 16;
                    let base_z = target_z * 16;
                    let min_x = ((x - d2).floor() as i32 - base_x - 1).max(0);
                    let max_x = ((x + d2).floor() as i32 - base_x + 1).min(16);
                    let min_y = ((y - d3).floor() as i32 - 1).max(1);
                    let max_y = ((y + d3).floor() as i32 + 1).min(248);
                    let min_z = ((z - d2).floor() as i32 - base_z - 1).max(0);
                    let max_z = ((z + d2).floor() as i32 - base_z + 1).min(16);

                    let mut hit_water = false;
                    'check: for cx in min_x..max_x {
                        for cz in min_z..max_z {
                            for cy in (min_y - 1)..=(max_y + 1) {
                                if (0..256).contains(&cy) {
                                    let id = primer.get_id(cx as usize, cy as usize, cz as usize);
                                    if id == FLOWING_WATER || id == WATER {
                                        hit_water = true;
                                        break 'check;
                                    }
                                }
                            }
                        }
                    }
                    if !hit_water {
                        for bx in min_x..max_x {
                            let d10 = ((bx + base_x) as f64 + 0.5 - x) / d2;
                            for bz in min_z..max_z {
                                let d8 = ((bz + base_z) as f64 + 0.5 - z) / d2;
                                let mut carved_grass = false;
                                if d10 * d10 + d8 * d8 < 1.0 {
                                    // Vanilla walks from maxY down to minY + 1.
                                    for by in ((min_y + 1)..=max_y).rev() {
                                        let d9 = ((by - 1) as f64 + 0.5 - y) / d3;
                                        if d9 > -0.7 && d10 * d10 + d9 * d9 + d8 * d8 < 1.0 {
                                            let ux = bx as usize;
                                            let uz = bz as usize;
                                            let uy = by as usize;
                                            let current = primer.get_id(ux, uy, uz);
                                            let above = primer.get(ux, (uy + 1).min(255), uz);
                                            if current == GRASS || current == MYCELIUM {
                                                carved_grass = true;
                                            }
                                            if is_carvable(current, above.id()) {
                                                if by - 1 < 10 {
                                                    primer.set(
                                                        ux,
                                                        uy,
                                                        uz,
                                                        BlockState::new(LAVA, 0),
                                                    );
                                                } else {
                                                    primer.set(ux, uy, uz, BlockState::AIR);
                                                    if above.id() == SAND {
                                                        let meta = above.meta();
                                                        primer.set(
                                                            ux,
                                                            uy + 1,
                                                            uz,
                                                            BlockState::new(
                                                                if meta == META_RED_SAND {
                                                                    RED_SANDSTONE
                                                                } else {
                                                                    SANDSTONE
                                                                },
                                                                0,
                                                            ),
                                                        );
                                                    }
                                                    if carved_grass
                                                        && by > 0
                                                        && primer.get_id(ux, uy - 1, uz) == DIRT
                                                    {
                                                        let world_x = bx + base_x;
                                                        let world_z = bz + base_z;
                                                        let biome =
                                                            self.biomes.biome_at(world_x, world_z)
                                                                as i32;
                                                        let top = biome_info(biome).top_block;
                                                        primer.set(
                                                            ux,
                                                            uy - 1,
                                                            uz,
                                                            BlockState::new(top, 0),
                                                        );
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        if branched {
                            break;
                        }
                    }
                }
            }
            step += 1;
        }
    }
}

fn is_carvable(current: u16, above: u16) -> bool {
    let base = matches!(
        current,
        STONE
            | DIRT
            | GRASS
            | HARDENED_CLAY
            | STAINED_HARDENED_CLAY
            | SANDSTONE
            | RED_SANDSTONE
            | MYCELIUM
            | SNOW_LAYER
    );
    if base {
        return true;
    }
    (current == SAND || current == GRAVEL) && above != WATER && above != FLOWING_WATER
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_chunks_are_deterministic_and_seed_dependent() {
        let gen_a = WorldGen::new(12345);
        let gen_b = WorldGen::new(12345);
        let gen_c = WorldGen::new(54321);
        let pos = ChunkPos::new(3, -7);
        let a = gen_a.generate_chunk(pos);
        let b = gen_b.generate_chunk(pos);
        let c = gen_c.generate_chunk(pos);
        assert_eq!(a.biomes(), b.biomes());
        let mut same = true;
        let mut different = false;
        for y in 0..128 {
            for z in 0..16 {
                for x in 0..16 {
                    if a.get_block(x, y, z) != b.get_block(x, y, z) {
                        same = false;
                    }
                    if a.get_block(x, y, z) != c.get_block(x, y, z) {
                        different = true;
                    }
                }
            }
        }
        assert!(same, "same seed must produce identical chunks");
        assert!(different, "different seeds must produce different terrain");
    }

    #[test]
    fn generated_chunk_has_terrain_water_and_bedrock() {
        let gen = WorldGen::new(1_234_567);
        let mut solid = 0usize;
        let mut water = 0usize;
        let mut bedrock = 0usize;
        for cx in -2..=2 {
            for cz in -2..=2 {
                let chunk = gen.generate_chunk(ChunkPos::new(cx, cz));
                for y in 0..=63 {
                    for z in 0..16 {
                        for x in 0..16 {
                            let id = chunk.get_block(x, y, z).id();
                            if id == WATER {
                                water += 1;
                            } else if id != 0 {
                                solid += 1;
                            }
                        }
                    }
                }
                for z in 0..16 {
                    for x in 0..16 {
                        for y in 0..5 {
                            if chunk.get_block(x, y, z).id() == BEDROCK {
                                bedrock += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(solid > 1000, "expected solid terrain, got {solid}");
        assert!(bedrock > 100, "expected bedrock, got {bedrock}");
        // Ocean or rivers are common in a 5x5 chunk area.
        assert!(water > 0, "expected water somewhere in 5x5 chunks");
    }

    #[test]
    fn chunk_borders_are_continuous() {
        let gen = WorldGen::new(777);
        let a = gen.generate_chunk(ChunkPos::new(0, 0));
        let b = gen.generate_chunk(ChunkPos::new(1, 0));
        // Compare surface height of border columns. Caves/trees can locally
        // differ, so compare the median height difference across the border.
        let mut diffs = Vec::new();
        for z in 0..16 {
            let mut ya = 0;
            for y in (0..256).rev() {
                if a.get_block(15, y, z).id() != 0 {
                    ya = y;
                    break;
                }
            }
            let mut yb = 0;
            for y in (0..256).rev() {
                if b.get_block(0, y, z).id() != 0 {
                    yb = y;
                    break;
                }
            }
            diffs.push((ya - yb).abs());
        }
        diffs.sort_unstable();
        assert!(
            diffs[8] <= 3,
            "border height discontinuity too large: {diffs:?}"
        );
        // Biomes must be continuous at the boundary.
        let biomes = gen.biomes().biomes(0, 0, 32, 16);
        for z in 0..16 {
            assert_eq!(biomes[15 + z * 32], a.biome_at(15, z) as i32);
            assert_eq!(biomes[16 + z * 32], b.biome_at(0, z) as i32);
        }
    }

    #[test]
    fn generated_chunks_contain_caves_and_ores_across_area() {
        let gen = WorldGen::new(424242);
        let mut ores = std::collections::BTreeSet::new();
        let mut air_below_surface = 0usize;
        for cx in -2..=2 {
            for cz in -2..=2 {
                let chunk = gen.generate_chunk(ChunkPos::new(cx, cz));
                for z in 0..16 {
                    for x in 0..16 {
                        let mut saw_solid = false;
                        for y in (1..60).rev() {
                            let id = chunk.get_block(x, y, z).id();
                            if id != 0 && id != WATER {
                                saw_solid = true;
                                if matches!(
                                    id,
                                    COAL_ORE
                                        | IRON_ORE
                                        | GOLD_ORE
                                        | DIAMOND_ORE
                                        | REDSTONE_ORE
                                        | LAPIS_ORE
                                        | EMERALD_ORE
                                        | GRAVEL
                                        | DIRT
                                ) {
                                    ores.insert(id);
                                }
                            } else if saw_solid && id == 0 && y > 8 {
                                air_below_surface += 1;
                            }
                        }
                    }
                }
            }
        }
        assert!(
            air_below_surface > 50,
            "expected carved caves, got {air_below_surface} air cells"
        );
        assert!(
            ores.contains(&COAL_ORE),
            "expected coal ore, found {ores:?}"
        );
        assert!(
            ores.contains(&IRON_ORE),
            "expected iron ore, found {ores:?}"
        );
        assert!(
            ores.len() >= 3,
            "expected several ore types, found {ores:?}"
        );
    }

    #[test]
    fn parallel_generation_matches_sequential() {
        let gen = WorldGen::new(98765);
        let positions: Vec<ChunkPos> = (0..8).map(|i| ChunkPos::new(i - 4, i * 3 - 5)).collect();
        let sequential: Vec<Chunk> = positions.iter().map(|p| gen.generate_chunk(*p)).collect();
        use rayon::prelude::*;
        let parallel: Vec<Chunk> = positions
            .par_iter()
            .map(|p| gen.generate_chunk(*p))
            .collect();
        for (a, b) in sequential.iter().zip(&parallel) {
            assert_eq!(a.biomes(), b.biomes());
            for y in (0..128).step_by(4) {
                for z in 0..16 {
                    for x in 0..16 {
                        assert_eq!(a.get_block(x, y, z), b.get_block(x, y, z));
                    }
                }
            }
        }
    }

    #[test]
    fn bedrock_floor_is_present_everywhere() {
        let gen = WorldGen::new(5);
        for (cx, cz) in [(0, 0), (-3, 2), (7, -9)] {
            let chunk = gen.generate_chunk(ChunkPos::new(cx, cz));
            for z in 0..16 {
                for x in 0..16 {
                    assert_eq!(
                        chunk.get_block(x, 0, z).id(),
                        BEDROCK,
                        "no bedrock at ({x}, 0, {z}) in chunk ({cx}, {cz})"
                    );
                }
            }
        }
    }

    fn is_decorated_block(id: u16) -> bool {
        matches!(
            id,
            COAL_ORE
                | IRON_ORE
                | GOLD_ORE
                | DIAMOND_ORE
                | REDSTONE_ORE
                | LAPIS_ORE
                | EMERALD_ORE
                | LOG
                | LEAVES
                | TALLGRASS
                | YELLOW_FLOWER
                | RED_FLOWER
                | DOUBLE_PLANT
                | CACTUS
                | REEDS
                | PUMPKIN
                | MELON_BLOCK
                | DEADBUSH
                | WATERLILY
                | BROWN_MUSHROOM
                | RED_MUSHROOM
                | MOB_SPAWNER
                | 54
        )
    }

    #[test]
    fn config_toggles_control_decoration() {
        let quiet = WorldGenConfig {
            generate_caves: false,
            generate_ores: false,
            generate_vegetation: false,
            generate_structures: false,
            sea_level: SEA_LEVEL,
        };
        let a = WorldGen::with_config(321, quiet);
        let b = WorldGen::with_config(321, quiet);
        let full = WorldGen::with_config(321, WorldGenConfig::default());
        assert_eq!(quiet.sea_level, 63);
        assert_eq!(a.seed(), 321);
        assert!(!a.config().generate_ores);
        let pos = ChunkPos::new(2, -3);
        let ca = a.generate_chunk(pos);
        let cb = b.generate_chunk(pos);
        let cf = full.generate_chunk(pos);
        assert_eq!(ca.biomes(), cb.biomes());
        let mut quiet_decor = 0usize;
        let mut full_decor = 0usize;
        for y in 0..=80usize {
            for z in 0..16 {
                for x in 0..16 {
                    let sa = ca.get_block(x, y as i32, z);
                    let sb = cb.get_block(x, y as i32, z);
                    assert_eq!(sa, sb, "quiet generation must be deterministic");
                    if is_decorated_block(sa.id()) {
                        quiet_decor += 1;
                    }
                    if is_decorated_block(cf.get_block(x, y as i32, z).id()) {
                        full_decor += 1;
                    }
                }
            }
        }
        assert_eq!(
            quiet_decor, 0,
            "disabled config must not add ores, plants or structures"
        );
        assert!(
            full_decor > 0,
            "default config must add ores, plants or structures"
        );
    }

    #[test]
    fn chunk_primer_bounds_and_indexing() {
        let mut primer = ChunkPrimer::new();
        primer.set(3, 70, 9, BlockState::new(2, 1));
        assert_eq!(primer.get(3, 70, 9), BlockState::new(2, 1));
        assert_eq!(primer.get_id(3, 70, 9), 2);
        assert_eq!(primer.top_y(3, 9), Some(70));
        // Out-of-range writes are ignored and reads return air.
        primer.set(16, 70, 9, BlockState::new(1, 0));
        primer.set(3, 256, 9, BlockState::new(1, 0));
        assert!(primer.get(16, 70, 9).is_air());
        assert!(primer.get(3, 256, 9).is_air());
        assert_eq!(primer.get(0, 0, 0), BlockState::AIR);
    }
}
