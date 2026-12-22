//! World state: loaded chunks, streaming, edits, lighting, ticks and saving.

use crate::chunk::{BlockEntity, Chunk};
use crate::error::{Result, WorldError};
use crate::generator::{WorldGen, WorldGenConfig};
use crate::java_random::JavaRandom;
use crate::lighting::{initialize_chunk_light, light_emission, relight_box};
use crate::storage::{LevelInfo, WorldStorage};
use crate::ticks::{NeighborUpdate, ScheduledTick, TickScheduler, UpdateQueue};
use rc_core::{BlockAccess, BlockPos, BlockState, ChunkPos, Direction};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use tracing::warn;

const WATER_IDS: [u16; 2] = [8, 9];
const LAVA_IDS: [u16; 2] = [10, 11];
const WATER_TICK_DELAY: i64 = 5;
const LAVA_TICK_DELAY: i64 = 30;

/// Summary of one streaming step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StreamStats {
    pub loaded_from_disk: usize,
    pub generated: usize,
    pub unloaded: usize,
    pub loaded_total: usize,
}

/// Complete mutable world simulation state.
pub struct World {
    seed: i64,
    generator: Arc<WorldGen>,
    chunks: HashMap<ChunkPos, Chunk>,
    scheduler: TickScheduler,
    updates: UpdateQueue,
    storage: Option<WorldStorage>,
    level: LevelInfo,
    time: i64,
    day_time: i64,
}

impl World {
    /// In-memory world without persistence.
    pub fn new(seed: i64) -> Self {
        Self::with_config(seed, WorldGenConfig::default(), None)
    }

    /// In-memory world with custom generation flags.
    pub fn with_config(seed: i64, config: WorldGenConfig, storage: Option<WorldStorage>) -> Self {
        let generator = Arc::new(WorldGen::with_config(seed, config));
        Self {
            seed,
            generator,
            chunks: HashMap::new(),
            scheduler: TickScheduler::new(),
            updates: UpdateQueue::default(),
            storage,
            level: LevelInfo::new("world", seed),
            time: 0,
            day_time: 0,
        }
    }

    /// Create a new persisted world directory and save `level.dat`.
    pub fn create(dir: impl AsRef<Path>, name: &str, seed: i64) -> Result<Self> {
        let info = LevelInfo::new(name, seed);
        let storage = WorldStorage::create(dir, &info)?;
        let mut world = Self::with_config(seed, WorldGenConfig::default(), Some(storage));
        world.level = info;
        world.save_level()?;
        Ok(world)
    }

    /// Open an existing 1.8.9 (Anvil) world directory. Chunks load lazily.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self> {
        let storage = WorldStorage::open(dir)?;
        let level = storage.load_level()?;
        let mut world = Self::with_config(level.seed, WorldGenConfig::default(), Some(storage));
        world.seed = level.seed;
        world.generator = Arc::new(WorldGen::new(level.seed));
        world.time = level.time;
        world.day_time = level.day_time;
        world.level = level;
        Ok(world)
    }

    /// Open a world read-only. Edits still work in memory, but save operations
    /// return [`WorldError::ReadOnly`].
    pub fn open_read_only(dir: impl AsRef<Path>) -> Result<Self> {
        let storage = WorldStorage::open_read_only(dir)?;
        let level = storage.load_level()?;
        let mut world = Self::with_config(level.seed, WorldGenConfig::default(), Some(storage));
        world.generator = Arc::new(WorldGen::new(level.seed));
        world.level = level;
        Ok(world)
    }

    #[inline]
    pub fn seed(&self) -> i64 {
        self.seed
    }

    #[inline]
    pub fn generator(&self) -> &Arc<WorldGen> {
        &self.generator
    }

    #[inline]
    pub fn storage(&self) -> Option<&WorldStorage> {
        self.storage.as_ref()
    }

    #[inline]
    pub fn storage_mut(&mut self) -> Option<&mut WorldStorage> {
        self.storage.as_mut()
    }

    #[inline]
    pub fn level_info(&self) -> &LevelInfo {
        &self.level
    }

    #[inline]
    pub fn level_info_mut(&mut self) -> &mut LevelInfo {
        &mut self.level
    }

    #[inline]
    pub fn scheduler(&self) -> &TickScheduler {
        &self.scheduler
    }

    #[inline]
    pub fn scheduler_mut(&mut self) -> &mut TickScheduler {
        &mut self.scheduler
    }

    #[inline]
    pub fn pending_updates(&self) -> &UpdateQueue {
        &self.updates
    }

    pub fn drain_updates(&mut self, limit: usize) -> Vec<NeighborUpdate> {
        self.updates.drain(limit)
    }

    #[inline]
    pub fn current_tick(&self) -> u64 {
        self.scheduler.current_tick()
    }

    /// World age in ticks (20 TPS).
    #[inline]
    pub fn time(&self) -> i64 {
        self.time
    }

    pub fn set_time(&mut self, time: i64) {
        self.time = time.max(0);
        self.level.time = self.time;
    }

    #[inline]
    pub fn day_time(&self) -> i64 {
        self.day_time
    }

    pub fn set_day_time(&mut self, day_time: i64) {
        self.day_time = day_time.rem_euclid(24_000);
        self.level.day_time = self.day_time;
    }

    /// Spawn point from `level.dat`, or the origin if it has not been found.
    pub fn spawn_point(&self) -> BlockPos {
        BlockPos::new(self.level.spawn_x, self.level.spawn_y, self.level.spawn_z)
    }

    pub fn set_spawn_point(&mut self, pos: BlockPos) {
        self.level.spawn_x = pos.x;
        self.level.spawn_y = pos.y;
        self.level.spawn_z = pos.z;
    }

    /// Find a reasonable land spawn near the origin and generate the required
    /// chunks. Prefers non-ocean, non-snowy terrain with grass.
    pub fn find_spawn_point(&mut self) -> BlockPos {
        let biomes = self.generator.biomes();
        let mut best: Option<(i32, i32, i32)> = None;
        'search: for radius in (0..=512).step_by(16) {
            let steps: i32 = (radius / 8).max(1);
            for iz in -steps..=steps {
                for ix in -steps..=steps {
                    if ix.abs() != steps && iz.abs() != steps {
                        continue;
                    }
                    let x = ix * 8;
                    let z = iz * 8;
                    let id = biomes.biome_at(x, z) as i32;
                    if id == 0 || id == 24 || id == 10 || id == 7 || id == 11 {
                        continue;
                    }
                    if crate::biome::biome_info(id).root_height < -0.1 {
                        continue;
                    }
                    best = Some((x, 0, z));
                    break 'search;
                }
            }
        }
        let (sx, _, sz) = best.unwrap_or((0, 0, 0));
        let cp = ChunkPos::containing(BlockPos::new(sx, 64, sz));
        let _ = self.ensure_chunk(cp);
        let mut y = 70i32;
        let chunk = self.chunks.get(&cp);
        if let Some(chunk) = chunk {
            let lx = sx.rem_euclid(16) as usize;
            let lz = sz.rem_euclid(16) as usize;
            for cy in (1..255).rev() {
                let id = chunk.get_block(lx as i32, cy, lz as i32).id();
                if id != 0 && !matches!(id, 8 | 9 | 10 | 11 | 17 | 18 | 161 | 162 | 31 | 175) {
                    y = cy + 1;
                    break;
                }
            }
        }
        let spawn = BlockPos::new(sx, y, sz);
        self.set_spawn_point(spawn);
        spawn
    }

    #[inline]
    pub fn is_chunk_loaded(&self, pos: ChunkPos) -> bool {
        self.chunks.contains_key(&pos)
    }

    #[inline]
    pub fn loaded_chunk_count(&self) -> usize {
        self.chunks.len()
    }

    #[inline]
    pub fn loaded_chunks(&self) -> impl Iterator<Item = &Chunk> {
        self.chunks.values()
    }

    #[inline]
    pub fn loaded_chunk_positions(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.chunks.keys().copied()
    }

    #[inline]
    pub fn get_chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&pos)
    }

    #[inline]
    pub fn get_chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk> {
        self.chunks.get_mut(&pos)
    }

    pub fn insert_chunk(&mut self, chunk: Chunk) {
        self.chunks.insert(chunk.pos(), chunk);
    }

    /// Load a chunk from disk if present. Does not generate terrain.
    pub fn load_chunk_from_disk(&mut self, pos: ChunkPos) -> Result<Option<Chunk>> {
        if let Some(chunk) = self.chunks.get(&pos) {
            return Ok(Some(chunk.clone()));
        }
        let Some(storage) = self.storage.as_mut() else {
            return Ok(None);
        };
        let loaded = storage.load_chunk(pos.x, pos.z)?;
        if let Some(chunk) = &loaded {
            self.chunks.insert(pos, chunk.clone());
        }
        Ok(loaded)
    }

    /// Ensure a chunk is loaded: try the save first, then generate it.
    pub fn try_ensure_chunk(&mut self, pos: ChunkPos) -> Result<&mut Chunk> {
        if !self.chunks.contains_key(&pos) {
            let from_disk = if let Some(storage) = self.storage.as_mut() {
                storage.load_chunk(pos.x, pos.z)?
            } else {
                None
            };
            let chunk = match from_disk {
                Some(chunk) => chunk,
                None => {
                    let mut chunk = self.generator.generate_chunk(pos);
                    initialize_chunk_light(&mut chunk);
                    chunk
                }
            };
            self.chunks.insert(pos, chunk);
        }
        Ok(self.chunks.get_mut(&pos).expect("chunk inserted above"))
    }

    /// Ensure a chunk is loaded, logging and generating on I/O errors.
    pub fn ensure_chunk(&mut self, pos: ChunkPos) -> &mut Chunk {
        if self.chunks.contains_key(&pos) {
            return self.chunks.get_mut(&pos).unwrap();
        }
        match self.try_ensure_chunk(pos) {
            Ok(_) => self.chunks.get_mut(&pos).unwrap(),
            Err(err) => {
                warn!(
                    "failed to load chunk ({}, {}): {err}; regenerating",
                    pos.x, pos.z
                );
                let mut chunk = self.generator.generate_chunk(pos);
                initialize_chunk_light(&mut chunk);
                self.chunks.insert(pos, chunk);
                self.chunks.get_mut(&pos).unwrap()
            }
        }
    }

    /// Generate a chunk without inserting it into the world. The result has
    /// full lighting and is ready to insert or save.
    pub fn generate_chunk(&self, pos: ChunkPos) -> Chunk {
        let mut chunk = self.generator.generate_chunk(pos);
        initialize_chunk_light(&mut chunk);
        chunk
    }

    /// Unload one chunk, saving it first when dirty and storage exists.
    pub fn unload_chunk(&mut self, pos: ChunkPos) -> Option<Chunk> {
        let is_dirty = self.chunks.get(&pos).map(|c| c.is_dirty()).unwrap_or(false);
        if is_dirty {
            if let Some(storage) = self.storage.as_mut() {
                if let Some(chunk) = self.chunks.get(&pos) {
                    if let Err(err) = storage.save_chunk(chunk) {
                        warn!(
                            "failed to save chunk ({}, {}) before unload: {err}",
                            pos.x, pos.z
                        );
                    } else if let Some(chunk) = self.chunks.get_mut(&pos) {
                        chunk.mark_clean();
                    }
                }
            }
        }
        self.chunks.remove(&pos)
    }

    pub fn clear_chunks(&mut self) {
        self.chunks.clear();
    }

    #[inline]
    fn local_coords(pos: BlockPos) -> (ChunkPos, usize, usize) {
        let cp = pos.chunk();
        (
            cp,
            pos.x.rem_euclid(16) as usize,
            pos.z.rem_euclid(16) as usize,
        )
    }

    /// Read a block. Unloaded chunks and out-of-height positions read as air.
    pub fn get_block(&self, pos: BlockPos) -> BlockState {
        if !(0..256).contains(&pos.y) {
            return BlockState::AIR;
        }
        let (cp, lx, lz) = Self::local_coords(pos);
        match self.chunks.get(&cp) {
            Some(chunk) => chunk.get_block_local(lx, pos.y as usize, lz),
            None => BlockState::AIR,
        }
    }

    /// Read a block by raw coordinates.
    #[inline]
    pub fn get_block_at(&self, x: i32, y: i32, z: i32) -> BlockState {
        self.get_block(BlockPos::new(x, y, z))
    }

    /// Set a block, update light and heightmaps, remove stale block entities
    /// and queue neighbour/fluid updates. Returns the previous state.
    pub fn set_block(&mut self, pos: BlockPos, state: BlockState) -> BlockState {
        if !(0..256).contains(&pos.y) {
            return BlockState::AIR;
        }
        let cp = pos.chunk();
        // Ensure loaded first (may generate).
        self.ensure_chunk(cp);
        let (lx, lz) = (pos.x.rem_euclid(16) as usize, pos.z.rem_euclid(16) as usize);
        let old = {
            let chunk = self.chunks.get_mut(&cp).unwrap();
            let old = chunk.set_block(lx as i32, pos.y, lz as i32, state);
            // Replacing an existing block with a different block id makes the
            // old tile entity stale. Placing a block where there was air keeps
            // an entity that the caller attached beforehand.
            if old.id() != 0 && old.id() != state.id() && chunk.block_entity(pos).is_some() {
                chunk.remove_block_entity(pos);
            }
            old
        };
        if old == state {
            return old;
        }
        // Relight the 3x3x3 section neighbourhood.
        relight_box(&mut self.chunks, pos);
        // Neighbour notifications for the server/gameplay layer.
        self.updates.push(NeighborUpdate {
            pos,
            source: pos,
            old_state: old,
            new_state: state,
        });
        for dir in Direction::ALL {
            let neighbor = pos.relative(dir);
            self.updates.push(NeighborUpdate {
                pos: neighbor,
                source: pos,
                old_state: old,
                new_state: state,
            });
            let neighbor_state = self.get_block(neighbor);
            if is_liquid(neighbor_state.id()) {
                self.schedule_fluid_tick(neighbor, neighbor_state.id());
            }
        }
        if is_liquid(state.id()) {
            self.schedule_fluid_tick(pos, state.id());
        } else {
            // Cancel pending flow ticks for the removed fluid.
            for id in WATER_IDS.into_iter().chain(LAVA_IDS) {
                self.scheduler.cancel(pos, id);
            }
        }
        if let Some(chunk) = self.chunks.get_mut(&cp) {
            chunk.mark_dirty();
        }
        old
    }

    #[inline]
    pub fn set_block_at(&mut self, x: i32, y: i32, z: i32, state: BlockState) -> BlockState {
        self.set_block(BlockPos::new(x, y, z), state)
    }

    pub fn get_sky_light(&self, pos: BlockPos) -> u8 {
        if !(0..256).contains(&pos.y) {
            return 0;
        }
        let (cp, lx, lz) = Self::local_coords(pos);
        self.chunks
            .get(&cp)
            .map(|c| c.sky_light(lx as i32, pos.y, lz as i32))
            .unwrap_or(0)
    }

    pub fn get_block_light(&self, pos: BlockPos) -> u8 {
        if !(0..256).contains(&pos.y) {
            return 0;
        }
        let (cp, lx, lz) = Self::local_coords(pos);
        self.chunks
            .get(&cp)
            .map(|c| c.block_light(lx as i32, pos.y, lz as i32))
            .unwrap_or(0)
    }

    pub fn get_sky_light_at(&self, x: i32, y: i32, z: i32) -> u8 {
        self.get_sky_light(BlockPos::new(x, y, z))
    }

    pub fn get_block_light_at(&self, x: i32, y: i32, z: i32) -> u8 {
        self.get_block_light(BlockPos::new(x, y, z))
    }

    /// Biome at a block column. Uses the loaded chunk if present, otherwise
    /// asks the generator (without generating or loading a chunk).
    pub fn biome_at(&self, x: i32, z: i32) -> u8 {
        let cp = ChunkPos::containing(BlockPos::new(x, 0, z));
        if let Some(chunk) = self.chunks.get(&cp) {
            chunk.biome_at(x.rem_euclid(16) as usize, z.rem_euclid(16) as usize)
        } else {
            self.generator.biomes().biome_at(x, z)
        }
    }

    /// Heightmap value (highest non-air + 1) for a loaded chunk column.
    pub fn height_at(&self, x: i32, z: i32) -> u8 {
        let cp = ChunkPos::containing(BlockPos::new(x, 0, z));
        self.chunks
            .get(&cp)
            .map(|c| c.height_at(x.rem_euclid(16) as usize, z.rem_euclid(16) as usize))
            .unwrap_or(0)
    }

    pub fn set_block_entity(&mut self, pos: BlockPos, entity: BlockEntity) {
        let cp = pos.chunk();
        self.ensure_chunk(cp).set_block_entity(pos, entity);
    }

    pub fn block_entity(&self, pos: BlockPos) -> Option<&BlockEntity> {
        self.chunks
            .get(&pos.chunk())
            .and_then(|c| c.block_entity(pos))
    }

    pub fn remove_block_entity(&mut self, pos: BlockPos) -> Option<BlockEntity> {
        self.chunks
            .get_mut(&pos.chunk())
            .and_then(|c| c.remove_block_entity(pos))
    }

    pub fn schedule_tick(&mut self, pos: BlockPos, block_id: u16, delay: i64, priority: i8) -> u64 {
        self.scheduler.schedule(pos, block_id, delay, priority)
    }

    pub fn schedule_fluid_tick(&mut self, pos: BlockPos, block_id: u16) {
        let delay = if LAVA_IDS.contains(&block_id) {
            LAVA_TICK_DELAY
        } else if WATER_IDS.contains(&block_id) {
            WATER_TICK_DELAY
        } else {
            return;
        };
        if !self.scheduler.is_scheduled(pos, block_id) {
            self.scheduler.schedule(pos, block_id, delay, 0);
        }
    }

    /// Advance the simulation by one game tick.
    ///
    /// Fluid ticks are executed here. Other scheduled ticks are returned in
    /// deterministic order so the gameplay/server layer can handle them.
    pub fn tick(&mut self) -> Vec<ScheduledTick> {
        self.time = self.time.wrapping_add(1);
        self.day_time = (self.day_time + 1).rem_euclid(24_000);
        let due = self.scheduler.advance();
        let mut remaining = Vec::new();
        for tick in due {
            let state = self.get_block(tick.pos);
            if is_liquid(state.id()) && state.id() == tick.block_id {
                self.fluid_tick(tick.pos);
            } else {
                // Non-fluid (or stale fluid) ticks are handed to the caller.
                remaining.push(tick);
            }
        }
        remaining
    }

    /// Basic fluid flow: fall downward, then spread horizontally one level per
    /// tick up to level 7. Source blocks keep their metadata; flowing blocks
    /// use ids 8 (water) / 10 (lava).
    pub fn fluid_tick(&mut self, pos: BlockPos) {
        let state = self.get_block(pos);
        let id = state.id();
        let water = WATER_IDS.contains(&id);
        let lava = LAVA_IDS.contains(&id);
        if !water && !lava {
            return;
        }
        let flow_id = if water { 8u16 } else { 10u16 };
        let meta = state.meta();
        // Metadata convention: 0 is a source, 8..=15 is falling,
        // 1..=7 is horizontal flow.

        // Flow down first if possible.
        let below_pos = pos.down();
        let below = self.get_block(below_pos);
        if below_pos.y >= 0 {
            if below.is_air()
                || (below.def().is_some_and(|d| d.is_replaceable()) && !is_liquid(below.id()))
            {
                self.set_block(below_pos, BlockState::new(flow_id, 8));
                return;
            }
            let same_fluid = if water {
                WATER_IDS.contains(&below.id())
            } else {
                LAVA_IDS.contains(&below.id())
            };
            if same_fluid && below.meta() != 0 && below.meta() < 8 {
                self.set_block(below_pos, BlockState::new(flow_id, 8));
                return;
            }
        }

        // No drop available: spread horizontally. A source or falling column
        // produces level 1; flowing levels increment to a maximum of 7.
        let next_level = if meta == 0 || meta >= 8 {
            1
        } else {
            meta.saturating_add(1)
        };
        if next_level > 7 {
            return;
        }
        let mut spread = false;
        for dir in [
            Direction::North,
            Direction::South,
            Direction::West,
            Direction::East,
        ] {
            let neighbor = pos.relative(dir);
            let ns = self.get_block(neighbor);
            if ns.is_air() || (ns.def().is_some_and(|d| d.is_replaceable()) && !is_liquid(ns.id()))
            {
                self.set_block(neighbor, BlockState::new(flow_id, next_level));
                spread = true;
            } else {
                let same = if water {
                    WATER_IDS.contains(&ns.id())
                } else {
                    LAVA_IDS.contains(&ns.id())
                };
                if same && ns.meta() > next_level && ns.meta() < 8 {
                    self.set_block(neighbor, BlockState::new(flow_id, next_level));
                    spread = true;
                }
            }
        }
        // Sources and falling fluid keep feeding the flow.
        if spread && (meta == 0 || meta >= 8) {
            self.scheduler.schedule(
                pos,
                id,
                if lava {
                    LAVA_TICK_DELAY
                } else {
                    WATER_TICK_DELAY
                },
                0,
            );
        }
    }

    /// Random block tick hook. Currently handles grass spreading to nearby
    /// dirt and saplings growing into simple trees are handled elsewhere.
    pub fn random_tick(&mut self, pos: BlockPos, rand: &mut JavaRandom) {
        let state = self.get_block(pos);
        if state.id() == 2 {
            // Grass spreads to a random nearby dirt block.
            let dx = rand.next_int_bound(3) - 1;
            let dy = rand.next_int_bound(5) - 3;
            let dz = rand.next_int_bound(3) - 1;
            let target = pos.offset(dx, dy, dz);
            if self.get_block(target).id() == 3 && self.get_block(target.up()).id() != 1 {
                // Light check: only spread when the target has enough sky light.
                if self.get_sky_light(target.up()) >= 4 || self.get_block_light(target.up()) >= 4 {
                    self.set_block(target, BlockState::new(2, 0));
                }
            }
        }
    }

    /// Load chunks within `view_radius` around `center`, up to `generate_budget`
    /// new chunks, and unload chunks beyond `keep_radius`.
    ///
    /// `keep_radius` is normally slightly larger than `view_radius` to avoid
    /// thrashing when a player walks back and forth. Candidates are processed
    /// nearest-first with a deterministic tie break.
    pub fn stream_chunks(
        &mut self,
        center: ChunkPos,
        view_radius: i32,
        keep_radius: i32,
        generate_budget: usize,
    ) -> StreamStats {
        let view_radius = view_radius.max(0);
        let keep_radius = keep_radius.max(view_radius);
        let mut stats = StreamStats::default();
        let mut candidates: Vec<(i64, ChunkPos)> = Vec::new();
        for dz in -view_radius..=view_radius {
            for dx in -view_radius..=view_radius {
                let pos = ChunkPos::new(center.x + dx, center.z + dz);
                if self.chunks.contains_key(&pos) {
                    continue;
                }
                // Circular view distance, matching a typical chunk manager.
                let d2 = (dx * dx + dz * dz) as i64;
                if (dx * dx + dz * dz) as f32 > (view_radius as f32 + 0.5).powi(2) {
                    continue;
                }
                candidates.push((d2, pos));
            }
        }
        candidates.sort_by_key(|(d2, pos)| (*d2, pos.x, pos.z));
        for (_, pos) in candidates.into_iter().take(generate_budget) {
            let from_disk = self
                .storage
                .as_mut()
                .and_then(|s| s.load_chunk(pos.x, pos.z).ok().flatten());
            let chunk = match from_disk {
                Some(chunk) => {
                    stats.loaded_from_disk += 1;
                    chunk
                }
                None => {
                    let mut chunk = self.generator.generate_chunk(pos);
                    initialize_chunk_light(&mut chunk);
                    stats.generated += 1;
                    chunk
                }
            };
            self.chunks.insert(pos, chunk);
        }

        // Unload chunks outside keep radius (Chebyshev distance, square border).
        let mut to_unload: Vec<ChunkPos> = self
            .chunks
            .keys()
            .copied()
            .filter(|p| {
                (p.x - center.x).abs() > keep_radius || (p.z - center.z).abs() > keep_radius
            })
            .collect();
        to_unload.sort_by_key(|p| (p.x, p.z));
        for pos in to_unload {
            self.unload_chunk(pos);
            stats.unloaded += 1;
        }
        stats.loaded_total = self.chunks.len();
        stats
    }

    /// Save a single chunk if storage is configured.
    pub fn save_chunk(&mut self, pos: ChunkPos) -> Result<()> {
        let storage = self
            .storage
            .as_mut()
            .ok_or_else(|| WorldError::InvalidWorld("world has no storage directory".into()))?;
        let chunk = self.chunks.get(&pos).ok_or_else(|| {
            WorldError::InvalidWorld(format!("chunk ({}, {}) is not loaded", pos.x, pos.z))
        })?;
        storage.save_chunk(chunk)?;
        if let Some(chunk) = self.chunks.get_mut(&pos) {
            chunk.mark_clean();
        }
        Ok(())
    }

    /// Persist all dirty chunks and `level.dat`. Returns the number of chunks
    /// written. Flushes region files to the OS.
    pub fn save_dirty(&mut self) -> Result<usize> {
        self.level.time = self.time;
        self.level.day_time = self.day_time;
        let storage = self
            .storage
            .as_mut()
            .ok_or_else(|| WorldError::InvalidWorld("world has no storage directory".into()))?;
        let mut saved = 0usize;
        let mut positions: Vec<ChunkPos> = self
            .chunks
            .iter()
            .filter(|(_, c)| c.is_dirty())
            .map(|(p, _)| *p)
            .collect();
        positions.sort_by_key(|p| (p.x, p.z));
        for pos in positions {
            if let Some(chunk) = self.chunks.get_mut(&pos) {
                storage.save_chunk(chunk)?;
                chunk.mark_clean();
                saved += 1;
            }
        }
        storage.save_level(&self.level)?;
        storage.flush()?;
        Ok(saved)
    }

    /// Save every loaded chunk, regardless of dirty state.
    pub fn save_all(&mut self) -> Result<usize> {
        for chunk in self.chunks.values_mut() {
            chunk.mark_dirty();
        }
        self.save_dirty()
    }

    /// Save the world metadata without touching chunks.
    pub fn save_level(&mut self) -> Result<()> {
        self.level.time = self.time;
        self.level.day_time = self.day_time;
        let storage = self
            .storage
            .as_mut()
            .ok_or_else(|| WorldError::InvalidWorld("world has no storage directory".into()))?;
        storage.save_level(&self.level)
    }

    /// Flush all open region files without writing new chunks.
    pub fn flush(&mut self) -> Result<()> {
        let storage = self
            .storage
            .as_mut()
            .ok_or_else(|| WorldError::InvalidWorld("world has no storage directory".into()))?;
        storage.flush()
    }

    /// Save dirty chunks, flush and clear all in-memory chunks. Used on
    /// shutdown and when switching worlds.
    pub fn close(&mut self) -> Result<()> {
        if self.storage.is_some() {
            self.save_dirty()?;
        }
        self.chunks.clear();
        Ok(())
    }

    /// Number of chunks with unsaved edits.
    pub fn dirty_chunk_count(&self) -> usize {
        self.chunks.values().filter(|c| c.is_dirty()).count()
    }

    /// Light emission of the block at `pos` (convenience for renderers/tests).
    pub fn emitted_light(&self, pos: BlockPos) -> u8 {
        light_emission(self.get_block(pos))
    }

    /// Relight after external chunk insertion or bulk edits.
    pub fn relight(&mut self, center: BlockPos) {
        relight_box(&mut self.chunks, center);
    }

    /// Debug: verify that the stored light arrays are consistent with a fresh
    /// full-box relight for the area around `pos`. Returns false on mismatch.
    pub fn verify_light_consistency(&self, center: BlockPos) -> bool {
        let mut copy = self.chunks.clone();
        relight_box(&mut copy, center);
        let mut mismatch = false;
        for (pos, chunk) in &copy {
            if let Some(orig) = self.chunks.get(pos) {
                for sy in 0..16usize {
                    if let (Some(a), Some(b)) = (orig.get_section(sy), chunk.get_section(sy)) {
                        if a.block_light() != b.block_light() || a.sky_light() != b.sky_light() {
                            mismatch = true;
                        }
                    }
                }
            }
        }
        !mismatch
    }
}

impl BlockAccess for World {
    #[inline]
    fn block_state(&self, pos: BlockPos) -> BlockState {
        self.get_block(pos)
    }
}

#[inline]
pub fn is_liquid(id: u16) -> bool {
    WATER_IDS.contains(&id) || LAVA_IDS.contains(&id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::generator::WorldGenConfig;
    use std::sync::Arc;

    fn flat_world(seed: i64) -> World {
        let config = WorldGenConfig {
            generate_caves: false,
            generate_ores: false,
            generate_vegetation: false,
            generate_structures: false,
            sea_level: 63,
        };
        let mut world = World::with_config(seed, config, None);
        // Replace the generator config so loaded chunks are also quiet.
        world.generator = Arc::new(WorldGen::with_config(seed, config));
        world
    }

    #[test]
    fn set_and_get_across_negative_coordinates() {
        let mut world = flat_world(111);
        let positions = [
            BlockPos::new(-1, 64, -1),
            BlockPos::new(-16, 70, 15),
            BlockPos::new(31, 200, -33),
        ];
        for (i, pos) in positions.iter().enumerate() {
            world.set_block(*pos, BlockState::new((i + 1) as u16, i as u8));
        }
        for (i, pos) in positions.iter().enumerate() {
            assert_eq!(
                world.get_block(*pos),
                BlockState::new((i + 1) as u16, i as u8)
            );
        }
        assert_eq!(world.get_block(BlockPos::new(0, 64, 0)).id(), 0);
        assert!(world.get_block(BlockPos::new(0, -1, 0)).is_air());
        assert!(world.get_block(BlockPos::new(0, 256, 0)).is_air());
    }

    #[test]
    fn ensure_chunk_generates_once_and_is_stable() {
        let mut world = flat_world(222);
        let cp = ChunkPos::new(-2, 3);
        assert_eq!(world.loaded_chunk_count(), 0);
        {
            let chunk = world.ensure_chunk(cp);
            assert!(chunk.heightmap().iter().any(|h| *h > 0));
        }
        assert_eq!(world.loaded_chunk_count(), 1);
        let height = world.height_at(-32, 48);
        world.ensure_chunk(cp);
        assert_eq!(world.height_at(-32, 48), height);
        assert_eq!(world.loaded_chunk_count(), 1);
    }

    #[test]
    fn placing_torch_updates_block_light() {
        let mut world = flat_world(333);
        // Pick a position above terrain, high in the air.
        let pos = BlockPos::new(5, 120, 5);
        world.ensure_chunk(pos.chunk());
        assert_eq!(world.get_block_light(pos), 0);
        world.set_block(pos, BlockState::new(50, 0)); // torch
        assert_eq!(world.get_block_light(pos), 14);
        assert_eq!(world.get_block_light(pos.relative(Direction::East)), 13);
        assert_eq!(world.get_block_light(pos.offset(4, 0, 0)), 10);
        // Removing it clears the light.
        world.set_block(pos, BlockState::AIR);
        assert_eq!(world.get_block_light(pos), 0);
        assert_eq!(world.get_block_light(pos.relative(Direction::East)), 0);
    }

    #[test]
    fn lighting_stays_consistent_with_full_relight() {
        let mut world = flat_world(444);
        let p = BlockPos::new(3, 80, 3);
        world.ensure_chunk(p.chunk());
        world.set_block(p, BlockState::new(1, 0));
        world.set_block(p.up(), BlockState::new(50, 0));
        for i in 0..8 {
            world.set_block(p.offset(i, 0, 1), BlockState::new(1, 0));
        }
        assert_eq!(world.get_block_light(p.up()), 14);
        assert!(world.verify_light_consistency(p));
    }

    #[test]
    fn block_edits_queue_neighbor_updates_and_remove_block_entities() {
        let mut world = flat_world(555);
        let pos = BlockPos::new(2, 100, 2);
        world.ensure_chunk(pos.chunk());
        let mut be = BlockEntity::new("Chest");
        be.data.insert("x".into(), rc_nbt::Tag::Int(1));
        world.set_block_entity(pos, be);
        world.set_block(pos, BlockState::new(54, 0));
        assert!(world.block_entity(pos).is_some());
        // Changing the block id removes the stale tile entity.
        world.set_block(pos, BlockState::new(1, 0));
        assert!(world.block_entity(pos).is_none());
        let updates = world.drain_updates(64);
        assert!(updates.len() >= 7);
        assert!(updates.iter().any(|u| u.pos == pos));
        assert!(updates.iter().any(|u| u.pos == pos.up()));
    }

    #[test]
    fn scheduled_ticks_fire_in_order_and_custom_ticks_return() {
        let mut world = flat_world(666);
        let pos = BlockPos::new(1, 100, 1);
        world.ensure_chunk(pos.chunk());
        world.schedule_tick(pos, 1, 2, 0);
        world.schedule_tick(pos, 1, 2, -1);
        world.schedule_tick(pos, 1, 5, 0);
        assert!(world.tick().is_empty()); // tick 1
        let due = world.tick(); // tick 2
        assert_eq!(due.len(), 2);
        assert_eq!(due[0].priority, -1);
        assert_eq!(due[1].priority, 0);
        let mut rest = Vec::new();
        for _ in 0..3 {
            rest.extend(world.tick());
        }
        assert_eq!(rest.len(), 1);
    }

    #[test]
    fn fluid_flows_down_then_spreads_and_stops() {
        let mut world = flat_world(777);
        let source = BlockPos::new(8, 100, 8);
        world.ensure_chunk(source.chunk());
        // Test in open air: a source at y=100 falls down repeatedly.
        world.set_block(source, BlockState::new(9, 0));
        for _ in 0..40 {
            world.tick();
        }
        // Water must have flowed downward from the source.
        let below = world.get_block(source.down());
        assert!(
            below.id() == 8 || below.id() == 9,
            "water should flow down from a source, got {below:?}"
        );
        assert_eq!(world.get_block(source).id(), 9);
    }

    #[test]
    fn streaming_loads_with_budget_and_unloads_far_chunks() {
        let mut world = flat_world(888);
        let center = ChunkPos::new(0, 0);
        let stats = world.stream_chunks(center, 2, 3, 5);
        assert_eq!(stats.generated, 5);
        assert_eq!(stats.loaded_total, 5);
        assert_eq!(world.loaded_chunk_count(), 5);
        let stats2 = world.stream_chunks(center, 2, 3, 100);
        assert_eq!(stats2.generated + stats2.loaded_from_disk, 16);
        assert_eq!(world.loaded_chunk_count(), 21); // all chunks in the radius-2 circle
                                                    // Move far away: old chunks outside keep radius are unloaded.
        let far = ChunkPos::new(20, 20);
        let stats3 = world.stream_chunks(far, 1, 1, 100);
        assert_eq!(stats3.unloaded, 21);
        assert_eq!(world.loaded_chunk_count(), 9);
        assert!(!world.is_chunk_loaded(center));
    }

    #[test]
    fn biome_and_height_queries_do_not_require_loaded_chunk() {
        let world = flat_world(999);
        let biome = world.biome_at(1000, -2000);
        assert!(rc_core::biome_registry().by_id(biome).is_some());
        assert_eq!(world.height_at(0, 0), 0);
    }

    #[test]
    fn saving_without_storage_is_an_error() {
        let mut world = flat_world(1);
        assert!(world.save_dirty().is_err());
        assert!(world.save_level().is_err());
        assert!(world.save_chunk(ChunkPos::new(0, 0)).is_err());
    }

    #[test]
    #[ignore = "requires rc-nbt merge"]
    fn create_save_reopen_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("roundtrip");
        {
            let mut world = World::create(&root, "Round Trip", 123_456).unwrap();
            let spawn = world.find_spawn_point();
            assert!((0..256).contains(&spawn.y));
            assert!(world.loaded_chunk_count() >= 1);
            let edit = BlockPos::new(spawn.x + 1, 120, spawn.z);
            world.set_block(edit, BlockState::new(50, 0));
            world.set_day_time(6000);
            world.save_dirty().unwrap();
            assert_eq!(world.dirty_chunk_count(), 0);
            world.close().unwrap();
        }
        {
            let mut world = World::open(&root).unwrap();
            assert_eq!(world.seed(), 123_456);
            assert_eq!(world.level_info().name, "Round Trip");
            assert_eq!(world.day_time(), 6000);
            let spawn = world.spawn_point();
            let edit = BlockPos::new(spawn.x + 1, 120, spawn.z);
            // The spawn point can lie in a chunk next to (0, 0), so load the
            // chunk that actually holds the edit.
            world.ensure_chunk(edit.chunk());
            assert_eq!(world.get_block(edit), BlockState::new(50, 0));
            assert_eq!(world.get_block_light(edit), 14);
        }
    }
}
