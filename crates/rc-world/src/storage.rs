//! World persistence in the vanilla 1.8.9 Anvil layout.
//!
//! The on-disk format is:
//! - `level.dat`: gzip NBT with `Data` (version 19133, seed, spawn, time, ...).
//! - `region/r.X.Z.mca`: 32x32 chunk regions of zlib-compressed `Level` compounds.
//! - `playerdata/` and `data/`: created by the server layer as needed.
//!
//! `rc-nbt` owns the byte-level codec and sector allocator. This module only
//! maps chunks and level metadata to and from NBT tags.

use crate::chunk::{section_index, BlockEntity, Chunk, ChunkSection, SECTION_VOLUME};
use crate::error::{Result, WorldError};
use rc_core::ChunkPos;
use rc_nbt::{RegionFile, Tag};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const ANVIL_DATA_VERSION: i32 = 19133;

/// Contents of `level.dat` that the world simulation needs.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelInfo {
    pub name: String,
    pub seed: i64,
    pub generator_name: String,
    pub generator_version: i32,
    pub game_type: i32,
    pub difficulty: u8,
    pub spawn_x: i32,
    pub spawn_y: i32,
    pub spawn_z: i32,
    pub time: i64,
    pub day_time: i64,
    pub last_played: i64,
    pub allow_commands: bool,
    pub map_features: bool,
    pub hardcore: bool,
    pub raining: bool,
    pub thundering: bool,
    pub difficulty_locked: bool,
}

impl LevelInfo {
    pub fn new(name: impl Into<String>, seed: i64) -> Self {
        Self {
            name: name.into(),
            seed,
            generator_name: "default".into(),
            generator_version: 1,
            game_type: 0,
            difficulty: 2,
            spawn_x: 0,
            spawn_y: 64,
            spawn_z: 0,
            time: 0,
            day_time: 0,
            last_played: 0,
            allow_commands: false,
            map_features: true,
            hardcore: false,
            raining: false,
            thundering: false,
            difficulty_locked: false,
        }
    }

    pub fn to_nbt(&self) -> Tag {
        let mut data = rc_nbt::Compound::new();
        data.insert("version".into(), Tag::Int(ANVIL_DATA_VERSION));
        data.insert("LevelName".into(), Tag::String(self.name.clone()));
        data.insert("Seed".into(), Tag::Long(self.seed));
        data.insert(
            "generatorName".into(),
            Tag::String(self.generator_name.clone()),
        );
        data.insert("generatorVersion".into(), Tag::Int(self.generator_version));
        data.insert("GameType".into(), Tag::Int(self.game_type));
        data.insert("Difficulty".into(), Tag::Byte(self.difficulty as i8));
        data.insert(
            "DifficultyLocked".into(),
            Tag::Byte(self.difficulty_locked as i8),
        );
        data.insert("SpawnX".into(), Tag::Int(self.spawn_x));
        data.insert("SpawnY".into(), Tag::Int(self.spawn_y));
        data.insert("SpawnZ".into(), Tag::Int(self.spawn_z));
        data.insert("Time".into(), Tag::Long(self.time));
        data.insert("DayTime".into(), Tag::Long(self.day_time));
        data.insert("LastPlayed".into(), Tag::Long(self.last_played));
        data.insert("allowCommands".into(), Tag::Byte(self.allow_commands as i8));
        data.insert("MapFeatures".into(), Tag::Byte(self.map_features as i8));
        data.insert("hardcore".into(), Tag::Byte(self.hardcore as i8));
        data.insert("raining".into(), Tag::Byte(self.raining as i8));
        data.insert("thundering".into(), Tag::Byte(self.thundering as i8));
        data.insert("initialized".into(), Tag::Byte(1));
        // Fields vanilla also writes, kept for round-trip compatibility.
        data.insert("GameRules".into(), Tag::Compound(rc_nbt::Compound::new()));
        data.insert("SizeOnDisk".into(), Tag::Long(0));
        data.insert("clearWeatherTime".into(), Tag::Int(0));
        data.insert("rainTime".into(), Tag::Int(0));
        data.insert("thunderTime".into(), Tag::Int(0));
        let mut root = rc_nbt::Compound::new();
        root.insert("Data".into(), Tag::Compound(data));
        Tag::Compound(root)
    }

    pub fn from_nbt(root: &Tag) -> Result<Self> {
        let data = root
            .get("Data")
            .and_then(Tag::as_compound)
            .ok_or_else(|| WorldError::InvalidWorld("level.dat has no Data compound".into()))?;
        let get_i64 =
            |key: &str, default: i64| data.get(key).and_then(Tag::as_long).unwrap_or(default);
        let get_i32 =
            |key: &str, default: i32| data.get(key).and_then(Tag::as_int).unwrap_or(default);
        let get_i8 =
            |key: &str, default: i8| data.get(key).and_then(Tag::as_byte).unwrap_or(default);
        let get_bool = |key: &str, default: bool| {
            data.get(key)
                .and_then(Tag::as_byte)
                .map(|v| v != 0)
                .unwrap_or(default)
        };
        let name = data
            .get("LevelName")
            .and_then(Tag::as_str)
            .unwrap_or("world")
            .to_string();
        let generator_name = data
            .get("generatorName")
            .and_then(Tag::as_str)
            .unwrap_or("default")
            .to_string();
        Ok(Self {
            name,
            seed: get_i64("Seed", 0),
            generator_name,
            generator_version: get_i32("generatorVersion", 1),
            game_type: get_i32("GameType", 0),
            difficulty: (get_i8("Difficulty", 2) as u8).min(3),
            spawn_x: get_i32("SpawnX", 0),
            spawn_y: get_i32("SpawnY", 64),
            spawn_z: get_i32("SpawnZ", 0),
            time: get_i64("Time", 0),
            day_time: get_i64("DayTime", 0),
            last_played: get_i64("LastPlayed", 0),
            allow_commands: get_bool("allowCommands", false),
            map_features: get_bool("MapFeatures", true),
            hardcore: get_bool("hardcore", false),
            raining: get_bool("raining", false),
            thundering: get_bool("thundering", false),
            difficulty_locked: get_bool("DifficultyLocked", false),
        })
    }
}

/// Serialize a chunk column to its 1.8.9 Anvil NBT root.
pub fn chunk_to_nbt(chunk: &Chunk) -> Result<Tag> {
    let mut level = rc_nbt::Compound::new();
    level.insert("xPos".into(), Tag::Int(chunk.pos().x));
    level.insert("zPos".into(), Tag::Int(chunk.pos().z));
    level.insert("LastUpdate".into(), Tag::Long(chunk.last_update()));
    level.insert(
        "TerrainPopulated".into(),
        Tag::Byte(chunk.terrain_populated() as i8),
    );
    level.insert("InhabitedTime".into(), Tag::Long(chunk.inhabited_time()));
    level.insert("Biomes".into(), Tag::ByteArray(chunk.biomes().to_vec()));

    let heights: Vec<i32> = chunk.heightmap().iter().map(|v| *v as i32).collect();
    level.insert("Heightmap".into(), Tag::IntArray(heights));

    let mut sections = Vec::new();
    for (sy, section) in chunk.sections() {
        if section.is_completely_empty() {
            continue;
        }
        let mut sec = rc_nbt::Compound::new();
        sec.insert("Y".into(), Tag::Byte(sy as i8));
        let (blocks, metadata, block_light, sky_light) = section.clone_raw();
        sec.insert("Blocks".into(), Tag::ByteArray(blocks.to_vec()));
        sec.insert("Data".into(), Tag::ByteArray(metadata.to_vec()));
        sec.insert("BlockLight".into(), Tag::ByteArray(block_light.to_vec()));
        sec.insert("SkyLight".into(), Tag::ByteArray(sky_light.to_vec()));
        sections.push(Tag::Compound(sec));
    }
    level.insert("Sections".into(), Tag::List(sections));

    let mut tile_entities: Vec<Tag> = chunk
        .block_entities()
        .iter()
        .map(|(pos, be)| be.into_tag(*pos))
        .collect();
    tile_entities.sort_by_key(|tag| {
        let map = tag.as_compound();
        let get = |k: &str| {
            map.and_then(|m| m.get(k))
                .and_then(Tag::as_int)
                .unwrap_or(0)
        };
        (get("x"), get("y"), get("z"))
    });
    level.insert("TileEntities".into(), Tag::List(tile_entities));
    level.insert("Entities".into(), Tag::List(Vec::new()));

    let mut root = rc_nbt::Compound::new();
    root.insert("Level".into(), Tag::Compound(level));
    Ok(Tag::Compound(root))
}

fn byte_array(tag: &Tag, key: &str, min_len: usize, max_len: usize) -> Result<Option<Vec<u8>>> {
    match tag.get(key) {
        None => Ok(None),
        Some(Tag::ByteArray(data)) => {
            if data.len() < min_len {
                Err(WorldError::InvalidChunk(format!(
                    "{key} too short: {} (expected at least {min_len})",
                    data.len()
                )))
            } else if data.len() > max_len {
                Err(WorldError::InvalidChunk(format!(
                    "{key} too long: {} (expected at most {max_len})",
                    data.len()
                )))
            } else {
                Ok(Some(data.clone()))
            }
        }
        Some(_) => Err(WorldError::InvalidChunk(format!(
            "{key} is not a byte array"
        ))),
    }
}

fn grow_copy<const N: usize>(src: &[u8]) -> [u8; N] {
    let mut out = [0u8; N];
    let n = src.len().min(N);
    out[..n].copy_from_slice(&src[..n]);
    out
}

/// Parse a 1.8.9 Anvil chunk NBT root into a chunk column.
///
/// If `expected_pos` is supplied, coordinates inside the tag must match it.
/// Unknown or newer fields are ignored. The root must contain a `Level`
/// compound, as written by vanilla 1.8.9. A legacy `Add` nibble array is
/// validated for length but ignored because 1.8.9 block ids fit in one byte.
pub fn chunk_from_nbt(root: &Tag, expected_pos: Option<ChunkPos>) -> Result<Chunk> {
    let level = root
        .get("Level")
        .and_then(Tag::as_compound)
        .ok_or_else(|| WorldError::InvalidChunk("chunk has no Level compound".into()))?;
    let level_tag = Tag::Compound(level.clone());
    let x = level.get("xPos").and_then(Tag::as_int).unwrap_or(0);
    let z = level.get("zPos").and_then(Tag::as_int).unwrap_or(0);
    let pos = ChunkPos::new(x, z);
    if let Some(expected) = expected_pos {
        if expected != pos {
            return Err(WorldError::InvalidChunk(format!(
                "chunk coordinates ({x},{z}) do not match expected ({},{})",
                expected.x, expected.z
            )));
        }
    }
    let mut chunk = Chunk::new(pos);
    chunk.set_last_update(level.get("LastUpdate").and_then(Tag::as_long).unwrap_or(0));
    chunk.set_terrain_populated(
        level
            .get("TerrainPopulated")
            .and_then(Tag::as_byte)
            .map(|v| v != 0)
            .unwrap_or(true),
    );
    chunk.set_inhabited_time(
        level
            .get("InhabitedTime")
            .and_then(Tag::as_long)
            .unwrap_or(0),
    );

    if let Some(biomes) = byte_array(&level_tag, "Biomes", 256, 256)
        .map_err(|_| WorldError::InvalidChunk("Biomes must be a 256-byte array".into()))?
    {
        chunk.set_biomes(grow_copy(&biomes));
    }

    let mut heights_loaded = false;
    if let Some(Tag::IntArray(values)) = level.get("Heightmap") {
        if values.len() == 256 {
            for (i, v) in values.iter().enumerate() {
                // Old worlds may use signed bytes; clamp to 0..=255.
                let h = (*v).clamp(0, 255) as u8;
                chunk.set_height_at(i % 16, (i / 16) % 16, h);
            }
            heights_loaded = true;
        }
    }

    let mut any_section_light = false;
    if let Some(Tag::List(section_tags)) = level.get("Sections") {
        for entry in section_tags {
            let Some(sec) = entry.as_compound() else {
                continue;
            };
            let sec_tag = Tag::Compound(sec.clone());
            let sy = sec.get("Y").and_then(Tag::as_byte).unwrap_or(0);
            if !(0..16).contains(&sy) {
                continue;
            }
            let sy = sy as usize;
            let blocks = match byte_array(&sec_tag, "Blocks", SECTION_VOLUME, SECTION_VOLUME) {
                Ok(Some(b)) => grow_copy::<SECTION_VOLUME>(&b),
                Ok(None) => continue,
                Err(_) => {
                    return Err(WorldError::InvalidChunk(format!(
                        "section {sy} has invalid Blocks"
                    )))
                }
            };
            let metadata = byte_array(&sec_tag, "Data", 2048, 2048)
                .map_err(|_| WorldError::InvalidChunk(format!("section {sy} has invalid Data")))?
                .map(|b| grow_copy::<2048>(&b))
                .unwrap_or([0u8; 2048]);
            // `Add` only exists for pre-1.2 worlds that stored 12-bit block ids.
            // 1.8.9 ids fit in one byte, so the array is validated and ignored.
            let _add = byte_array(&sec_tag, "Add", 2048, 2048)?;
            let block_light = byte_array(&sec_tag, "BlockLight", 2048, 2048)
                .map_err(|_| {
                    WorldError::InvalidChunk(format!("section {sy} has invalid BlockLight"))
                })?
                .map(|b| grow_copy::<2048>(&b))
                .unwrap_or([0u8; 2048]);
            let sky_light = byte_array(&sec_tag, "SkyLight", 2048, 2048)
                .map_err(|_| {
                    WorldError::InvalidChunk(format!("section {sy} has invalid SkyLight"))
                })?
                .map(|b| grow_copy::<2048>(&b));
            if sky_light.is_some() {
                any_section_light = true;
            }
            let sky_light = sky_light.unwrap_or([0u8; 2048]);
            let section = ChunkSection::load_raw(blocks, metadata, block_light, sky_light);
            if !section.is_completely_empty() {
                *chunk.ensure_section(sy) = section;
            }
        }
    }

    if let Some(Tag::List(tiles)) = level.get("TileEntities") {
        for tile in tiles {
            if let Some((bpos, be)) = BlockEntity::from_tag(tile) {
                if ChunkPos::containing(bpos) == pos {
                    chunk.set_block_entity(bpos, be);
                }
            }
        }
    }

    if !heights_loaded {
        chunk.refresh_heightmap();
    }
    if !any_section_light {
        crate::lighting::initialize_chunk_light(&mut chunk);
    }
    chunk.mark_all_sections_dirty();
    chunk.mark_clean();
    Ok(chunk)
}

/// Read/write access to a world directory's Anvil regions and `level.dat`.
#[derive(Debug)]
pub struct WorldStorage {
    root: PathBuf,
    regions: HashMap<(i32, i32), RegionFile>,
    read_only: bool,
}

impl WorldStorage {
    /// Open a world directory. The directory must already contain `level.dat`
    /// unless [`Self::create`] is used.
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        if !root.join("level.dat").is_file() {
            return Err(WorldError::InvalidWorld(format!(
                "{} does not contain level.dat",
                root.display()
            )));
        }
        Ok(Self {
            root,
            regions: HashMap::new(),
            read_only: false,
        })
    }

    /// Create a new world directory with an initial `level.dat`.
    pub fn create(root: impl AsRef<Path>, info: &LevelInfo) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        std::fs::create_dir_all(root.join("region"))?;
        std::fs::create_dir_all(root.join("playerdata"))?;
        std::fs::create_dir_all(root.join("data"))?;
        let storage = Self {
            root,
            regions: HashMap::new(),
            read_only: false,
        };
        storage.save_level(info)?;
        Ok(storage)
    }

    pub fn open_read_only(root: impl AsRef<Path>) -> Result<Self> {
        let mut storage = Self::open(root)?;
        storage.read_only = true;
        Ok(storage)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn region_dir(&self) -> PathBuf {
        self.root.join("region")
    }

    pub fn read_only(&self) -> bool {
        self.read_only
    }

    fn ensure_writable(&self) -> Result<()> {
        if self.read_only {
            Err(WorldError::ReadOnly(self.root.display().to_string()))
        } else {
            Ok(())
        }
    }

    pub fn load_level(&self) -> Result<LevelInfo> {
        let (_, tag) = rc_nbt::read_file(&self.root.join("level.dat"))?;
        LevelInfo::from_nbt(&tag)
    }

    pub fn save_level(&self, info: &LevelInfo) -> Result<()> {
        self.ensure_writable()?;
        let mut updated = info.clone();
        updated.last_played = current_unix_millis();
        rc_nbt::write_file(&self.root.join("level.dat"), "", &updated.to_nbt())?;
        Ok(())
    }

    /// Load a chunk from `region/r.X.Z.mca`, if it exists.
    pub fn load_chunk(&mut self, cx: i32, cz: i32) -> Result<Option<Chunk>> {
        let rx = cx.div_euclid(32);
        let rz = cz.div_euclid(32);
        let lx = cx.rem_euclid(32) as usize;
        let lz = cz.rem_euclid(32) as usize;
        let path = self.region_path(rx, rz);
        if !self.regions.contains_key(&(rx, rz)) {
            if !path.is_file() {
                return Ok(None);
            }
            let region = if self.read_only {
                RegionFile::open_readonly(&path)?
            } else {
                RegionFile::open(&path)?
            };
            self.regions.insert((rx, rz), region);
        }
        let region = self.regions.get_mut(&(rx, rz)).unwrap();
        if !region.has_chunk(lx, lz) {
            return Ok(None);
        }
        let Some(tag) = region.read_chunk(lx, lz)? else {
            return Ok(None);
        };
        Ok(Some(chunk_from_nbt(&tag, Some(ChunkPos::new(cx, cz)))?))
    }

    /// Save a chunk into its region file.
    pub fn save_chunk(&mut self, chunk: &Chunk) -> Result<()> {
        self.ensure_writable()?;
        let pos = chunk.pos();
        let (rx, rz) = pos.to_region_coords();
        let (lx, lz) = pos.region_local();
        let path = self.region_path(rx, rz);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if let std::collections::hash_map::Entry::Vacant(slot) = self.regions.entry((rx, rz)) {
            let region = RegionFile::open(&path)?;
            slot.insert(region);
        }
        let tag = chunk_to_nbt(chunk)?;
        let region = self.regions.get_mut(&(rx, rz)).unwrap();
        region.write_chunk(lx, lz, &tag)?;
        Ok(())
    }

    pub fn flush(&mut self) -> Result<()> {
        self.ensure_writable()?;
        for region in self.regions.values_mut() {
            region.flush()?;
        }
        Ok(())
    }

    pub fn region_path(&self, rx: i32, rz: i32) -> PathBuf {
        self.root.join("region").join(format!("r.{rx}.{rz}.mca"))
    }

    pub fn cached_region_count(&self) -> usize {
        self.regions.len()
    }
}

fn current_unix_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Format an offline/local player data file path for an undashed UUID string.
pub fn player_data_path(root: &Path, uuid_hex: &str) -> PathBuf {
    let clean: String = uuid_hex.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    root.join("playerdata").join(format!("{clean}.dat"))
}

/// Basic chunk coordinates helper shared by world and storage tests.
pub fn locate_chunk_in_region(cx: i32, cz: i32) -> (i32, i32, usize, usize) {
    let rx = cx.div_euclid(32);
    let rz = cz.div_euclid(32);
    (
        rx,
        rz,
        cx.rem_euclid(32) as usize,
        cz.rem_euclid(32) as usize,
    )
}

// Re-export section_index usage for downstream callers building custom sections.
pub const _SECTION_INDEX_STRIDE: usize = section_index(0, 1, 0);

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::{BlockPos, BlockState};

    #[test]
    fn level_info_round_trips_through_nbt() {
        let mut info = LevelInfo::new("Test World", -987_654_321_012_345);
        info.spawn_x = 12;
        info.spawn_y = 70;
        info.spawn_z = -34;
        info.time = 6000;
        info.day_time = 6000;
        info.raining = true;
        info.allow_commands = true;
        let tag = info.to_nbt();
        let parsed = LevelInfo::from_nbt(&tag).unwrap();
        assert_eq!(parsed.name, "Test World");
        assert_eq!(parsed.seed, -987_654_321_012_345);
        assert_eq!(parsed.spawn_x, 12);
        assert_eq!(parsed.spawn_y, 70);
        assert_eq!(parsed.spawn_z, -34);
        assert_eq!(parsed.time, 6000);
        assert!(parsed.raining);
        assert!(parsed.allow_commands);
        assert_eq!(parsed.generator_name, "default");
        let data = tag.get("Data").and_then(Tag::as_compound).unwrap();
        assert_eq!(data.get("version").and_then(Tag::as_int), Some(19133));
    }

    #[test]
    fn chunk_nbt_round_trips_without_byte_codec() {
        let pos = ChunkPos::new(-4, 7);
        let mut chunk = Chunk::new(pos);
        chunk.set_biomes([7u8; 256]);
        chunk.set_block_generated(3, 64, 5, BlockState::new(1, 0));
        chunk.set_block_generated(3, 65, 5, BlockState::new(2, 0));
        chunk.set_biome_at(3, 5, 1);
        chunk.set_sky_light(3, 65, 5, 15);
        chunk.set_block_light(3, 65, 5, 9);
        chunk.refresh_heightmap();
        let mut chest = BlockEntity::new("Chest");
        chest.data.insert(
            "LootTable".into(),
            Tag::String("minecraft:chests/simple_dungeon".into()),
        );
        chunk.set_block_entity(BlockPos::new(-4 * 16 + 3, 65, 7 * 16 + 5), chest);
        chunk.mark_clean();

        let tag = chunk_to_nbt(&chunk).unwrap();
        let parsed = chunk_from_nbt(&tag, Some(pos)).unwrap();
        assert_eq!(parsed.pos(), pos);
        assert_eq!(parsed.biomes(), chunk.biomes());
        assert_eq!(parsed.heightmap(), chunk.heightmap());
        assert_eq!(parsed.get_block(3, 64, 5), BlockState::new(1, 0));
        assert_eq!(parsed.get_block(3, 65, 5), BlockState::new(2, 0));
        assert_eq!(parsed.sky_light(3, 65, 5), 15);
        assert_eq!(parsed.block_light(3, 65, 5), 9);
        assert_eq!(parsed.block_entities().len(), 1);
        let be = parsed.block_entity(BlockPos::new(-61, 65, 117)).unwrap();
        assert_eq!(be.id, "Chest");
        // Section Y and arrays follow the 1.8 Anvil naming.
        let level = tag.get("Level").and_then(Tag::as_compound).unwrap();
        let sections = level.get("Sections").and_then(Tag::as_list).unwrap();
        assert_eq!(sections.len(), 1);
        let sec = sections[0].as_compound().unwrap();
        assert_eq!(sec.get("Y").and_then(Tag::as_byte), Some(4));
        assert_eq!(
            sec.get("Blocks").and_then(|t| match t {
                Tag::ByteArray(b) => Some(b.len()),
                _ => None,
            }),
            Some(4096)
        );
        assert_eq!(
            sec.get("Data").and_then(|t| match t {
                Tag::ByteArray(b) => Some(b.len()),
                _ => None,
            }),
            Some(2048)
        );
    }

    #[test]
    fn malformed_chunk_tags_are_rejected() {
        let root = Tag::compound();
        assert!(chunk_from_nbt(&root, None).is_err());

        let mut level = rc_nbt::Compound::new();
        level.insert("xPos".into(), Tag::Int(1));
        level.insert("zPos".into(), Tag::Int(2));
        level.insert(
            "Sections".into(),
            Tag::List(vec![Tag::Compound({
                let mut s = rc_nbt::Compound::new();
                s.insert("Y".into(), Tag::Byte(0));
                s.insert("Blocks".into(), Tag::ByteArray(vec![0; 10]));
                s
            })]),
        );
        let mut root = rc_nbt::Compound::new();
        root.insert("Level".into(), Tag::Compound(level));
        assert!(chunk_from_nbt(&Tag::Compound(root), None).is_err());

        // Coordinates mismatch when expected_pos is supplied.
        let mut valid = Chunk::new(ChunkPos::new(100, 200));
        valid.refresh_heightmap();
        let tag = chunk_to_nbt(&valid).unwrap();
        assert!(chunk_from_nbt(&tag, Some(ChunkPos::new(1, 2))).is_err());
    }

    fn chunk_root(mut level: rc_nbt::Compound, x: i32, z: i32) -> Tag {
        level.entry("xPos".to_string()).or_insert(Tag::Int(x));
        level.entry("zPos".to_string()).or_insert(Tag::Int(z));
        let mut root = rc_nbt::Compound::new();
        root.insert("Level".into(), Tag::Compound(level));
        Tag::Compound(root)
    }

    #[test]
    fn bare_level_defaults_and_height_clamping() {
        let mut level = rc_nbt::Compound::new();
        level.insert("Biomes".into(), Tag::ByteArray(vec![7u8; 256]));
        let mut heights = vec![90i32; 256];
        heights[0] = -5;
        heights[1] = 300;
        level.insert("Heightmap".into(), Tag::IntArray(heights));
        let chunk = chunk_from_nbt(&chunk_root(level, -4, 9), None).unwrap();
        assert_eq!(chunk.pos(), ChunkPos::new(-4, 9));
        assert_eq!(chunk.height_at(0, 0), 0);
        assert_eq!(chunk.height_at(1, 0), 255);
        assert_eq!(chunk.height_at(5, 5), 90);
        assert_eq!(chunk.biome_at(2, 2), 7);
        // No sections in the tag: every block is air and fresh sky light is
        // computed so the chunk is immediately usable.
        assert!(chunk.get_block(0, 64, 0).is_air());
        assert_eq!(chunk.sky_light(0, 100, 0), 15);
        assert!(chunk.terrain_populated());
    }

    #[test]
    fn invalid_sections_and_array_types_are_rejected() {
        // Biomes of the wrong length.
        let mut level = rc_nbt::Compound::new();
        level.insert("Biomes".into(), Tag::ByteArray(vec![1u8; 10]));
        assert!(chunk_from_nbt(&chunk_root(level, 0, 0), None).is_err());

        // Biomes of the wrong type.
        let mut level = rc_nbt::Compound::new();
        level.insert("Biomes".into(), Tag::Int(5));
        assert!(chunk_from_nbt(&chunk_root(level, 0, 0), None).is_err());

        // Section with valid Blocks but a too-short Data array.
        let mut sec = rc_nbt::Compound::new();
        sec.insert("Y".into(), Tag::Byte(1));
        sec.insert("Blocks".into(), Tag::ByteArray(vec![0u8; SECTION_VOLUME]));
        sec.insert("Data".into(), Tag::ByteArray(vec![0u8; 10]));
        let mut level = rc_nbt::Compound::new();
        level.insert("Sections".into(), Tag::List(vec![Tag::Compound(sec)]));
        assert!(chunk_from_nbt(&chunk_root(level, 0, 0), None).is_err());

        // Section with an Add array of the wrong type.
        let mut sec = rc_nbt::Compound::new();
        sec.insert("Y".into(), Tag::Byte(1));
        sec.insert("Blocks".into(), Tag::ByteArray(vec![0u8; SECTION_VOLUME]));
        sec.insert("Add".into(), Tag::Int(1));
        let mut level = rc_nbt::Compound::new();
        level.insert("Sections".into(), Tag::List(vec![Tag::Compound(sec)]));
        assert!(chunk_from_nbt(&chunk_root(level, 0, 0), None).is_err());
    }

    #[test]
    fn unknown_section_heights_and_foreign_tile_entities_are_ignored() {
        let mut out_of_range = rc_nbt::Compound::new();
        out_of_range.insert("Y".into(), Tag::Byte(42));
        out_of_range.insert("Blocks".into(), Tag::ByteArray(vec![1u8; SECTION_VOLUME]));
        let mut missing_blocks = rc_nbt::Compound::new();
        missing_blocks.insert("Y".into(), Tag::Byte(0));
        missing_blocks.insert("Data".into(), Tag::ByteArray(vec![0u8; 2048]));

        let mut inside = rc_nbt::Compound::new();
        inside.insert("id".into(), Tag::String("Chest".into()));
        inside.insert("x".into(), Tag::Int(1));
        inside.insert("y".into(), Tag::Int(64));
        inside.insert("z".into(), Tag::Int(2));
        let mut outside = rc_nbt::Compound::new();
        outside.insert("id".into(), Tag::String("Chest".into()));
        outside.insert("x".into(), Tag::Int(1000));
        outside.insert("y".into(), Tag::Int(64));
        outside.insert("z".into(), Tag::Int(0));

        let mut level = rc_nbt::Compound::new();
        level.insert(
            "Sections".into(),
            Tag::List(vec![
                Tag::Compound(out_of_range),
                Tag::Compound(missing_blocks),
            ]),
        );
        level.insert(
            "TileEntities".into(),
            Tag::List(vec![Tag::Compound(inside), Tag::Compound(outside)]),
        );
        let chunk = chunk_from_nbt(&chunk_root(level, 0, 0), None).unwrap();
        // Only light-only sections may exist (sky light initialisation); no
        // block from the ignored sections may be present.
        assert!(chunk.sections().all(|(_, sec)| sec.is_empty()));
        assert!(chunk.get_block(0, 64, 0).is_air());
        assert_eq!(chunk.block_entities().len(), 1);
        assert!(chunk.block_entity(BlockPos::new(1000, 64, 0)).is_none());
        assert_eq!(
            chunk.block_entity(BlockPos::new(1, 64, 2)).unwrap().id,
            "Chest"
        );
    }

    #[test]
    fn region_coordinates_handle_negatives() {
        assert_eq!(locate_chunk_in_region(-1, -33), (-1, -2, 31, 31));
        assert_eq!(locate_chunk_in_region(0, 0), (0, 0, 0, 0));
        assert_eq!(locate_chunk_in_region(31, 32), (0, 1, 31, 0));
        let root = Path::new("world");
        assert_eq!(
            player_data_path(root, "0123-4567"),
            PathBuf::from("world/playerdata/01234567.dat")
        );
    }

    #[test]
    fn handcrafted_vanilla_shape_loads() {
        // Build a minimal tag by hand in the exact shape produced by vanilla.
        let mut section = rc_nbt::Compound::new();
        section.insert("Y".into(), Tag::Byte(4));
        let mut blocks = vec![0u8; 4096];
        blocks[section_index(1, 0, 2)] = 9; // water at local y=64
        let mut data = vec![0u8; 2048];
        data[section_index(1, 0, 2) >> 1] = 0x30; // meta 3
        section.insert("Blocks".into(), Tag::ByteArray(blocks));
        section.insert("Data".into(), Tag::ByteArray(data));
        section.insert("BlockLight".into(), Tag::ByteArray(vec![0u8; 2048]));
        let mut sky = vec![0xffu8; 2048];
        sky[0] = 0x0f;
        section.insert("SkyLight".into(), Tag::ByteArray(sky));

        let mut level = rc_nbt::Compound::new();
        level.insert("xPos".into(), Tag::Int(2));
        level.insert("zPos".into(), Tag::Int(3));
        level.insert("Biomes".into(), Tag::ByteArray(vec![1u8; 256]));
        level.insert("Heightmap".into(), Tag::IntArray(vec![90i32; 256]));
        level.insert("Sections".into(), Tag::List(vec![Tag::Compound(section)]));
        level.insert("TileEntities".into(), Tag::List(vec![]));
        let mut root = rc_nbt::Compound::new();
        root.insert("Level".into(), Tag::Compound(level));
        let chunk = chunk_from_nbt(&Tag::Compound(root), Some(ChunkPos::new(2, 3))).unwrap();
        assert_eq!(chunk.get_block(1, 64, 2), BlockState::new(9, 3));
        assert_eq!(chunk.biome_at(1, 2), 1);
        assert_eq!(chunk.height_at(5, 5), 90);
    }

    #[test]
    #[ignore = "requires rc-nbt merge"]
    fn region_round_trip_uses_anvil_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("world");
        let info = LevelInfo::new("Region Test", 42);
        let mut storage = WorldStorage::create(&root, &info).unwrap();
        let mut chunk = Chunk::new(ChunkPos::new(-33, 70));
        chunk.set_block_generated(2, 70, 3, BlockState::new(1, 0));
        chunk.set_biomes([2u8; 256]);
        chunk.refresh_heightmap();
        storage.save_chunk(&chunk).unwrap();
        storage.flush().unwrap();
        drop(storage);
        assert!(root.join("region/r.-2.2.mca").is_file());
        let mut reopened = WorldStorage::open(&root).unwrap();
        let loaded = reopened.load_chunk(-33, 70).unwrap().unwrap();
        assert_eq!(loaded.get_block(2, 70, 3), BlockState::new(1, 0));
        assert_eq!(loaded.biomes(), chunk.biomes());
        assert_eq!(reopened.load_level().unwrap().seed, 42);
    }

    #[test]
    #[ignore = "requires rc-nbt merge"]
    fn read_only_storage_rejects_writes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ro");
        let _storage = WorldStorage::create(&root, &LevelInfo::new("ro", 1)).unwrap();
        let mut ro = WorldStorage::open_read_only(&root).unwrap();
        let chunk = Chunk::new(ChunkPos::new(0, 0));
        assert!(ro.save_chunk(&chunk).is_err());
    }
}
