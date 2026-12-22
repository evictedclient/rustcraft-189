//! Protocol-47 chunk column and section storage.
//!
//! Sections use the 1.8.9 on-disk and wire layout: 4096 block ids in
//! `y * 256 + z * 16 + x` order, 4-bit metadata nibbles and separate 4-bit
//! block-light and sky-light nibbles. Empty sections are skipped where safe.

use rc_core::{BlockPos, BlockState, ChunkPos};
use rc_nbt::{Compound, Tag};
use std::collections::HashMap;

pub const CHUNK_WIDTH: usize = 16;
pub const CHUNK_HEIGHT: usize = 256;
pub const SECTION_DIM: usize = 16;
pub const SECTION_COUNT: usize = 16;
pub const SECTION_VOLUME: usize = SECTION_DIM * SECTION_DIM * SECTION_DIM;
pub const SECTION_MASK_STRIDE: usize = SECTION_DIM * SECTION_DIM;

/// Local block index inside a section (`y * 256 + z * 16 + x`).
#[inline]
pub const fn section_index(x: usize, y: usize, z: usize) -> usize {
    (y << 8) | (z << 4) | x
}

fn nibble_get(data: &[u8; 2048], index: usize) -> u8 {
    let byte = data[index >> 1];
    if index & 1 == 0 {
        byte & 0x0f
    } else {
        byte >> 4
    }
}

fn nibble_set(data: &mut [u8; 2048], index: usize, value: u8) {
    let value = value & 0x0f;
    let slot = &mut data[index >> 1];
    if index & 1 == 0 {
        *slot = (*slot & 0xf0) | value;
    } else {
        *slot = (*slot & 0x0f) | (value << 4);
    }
}

#[inline]
fn nibble_get_linear(data: &[u8; 2048], index: usize) -> u8 {
    nibble_get(data, index)
}

#[inline]
fn nibble_set_linear(data: &mut [u8; 2048], index: usize, value: u8) {
    nibble_set(data, index, value);
}

/// One 16x16x16 chunk section.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkSection {
    /// Raw block ids (0..=255). 1.8.9 has no 4096-state global palette.
    blocks: Box<[u8; SECTION_VOLUME]>,
    metadata: Box<[u8; 2048]>,
    block_light: Box<[u8; 2048]>,
    sky_light: Box<[u8; 2048]>,
    non_air: u16,
}

impl Default for ChunkSection {
    fn default() -> Self {
        Self::new()
    }
}

impl ChunkSection {
    pub fn new() -> Self {
        Self {
            blocks: Box::new([0u8; SECTION_VOLUME]),
            metadata: Box::new([0u8; 2048]),
            block_light: Box::new([0u8; 2048]),
            sky_light: Box::new([0u8; 2048]),
            non_air: 0,
        }
    }

    #[inline]
    pub fn non_air_count(&self) -> u16 {
        self.non_air
    }

    /// True when the section has no blocks. It may still carry light.
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.non_air == 0
    }

    /// True when blocks and all light nibbles are zero, so the section can be
    /// omitted from storage.
    pub fn is_completely_empty(&self) -> bool {
        self.non_air == 0
            && self.block_light.iter().all(|b| *b == 0)
            && self.sky_light.iter().all(|b| *b == 0)
    }

    #[inline]
    pub fn get_block(&self, x: usize, y: usize, z: usize) -> BlockState {
        debug_assert!(x < 16 && y < 16 && z < 16);
        let index = section_index(x, y, z);
        let id = self.blocks[index] as u16;
        if id == 0 {
            BlockState::AIR
        } else {
            BlockState::new(id, nibble_get(&self.metadata, index))
        }
    }

    /// Set a block; returns the previous state.
    pub fn set_block(&mut self, x: usize, y: usize, z: usize, state: BlockState) -> BlockState {
        debug_assert!(x < 16 && y < 16 && z < 16);
        let index = section_index(x, y, z);
        let old = self.get_block(x, y, z);
        let new_id = state.id().min(255) as u8;
        let old_id = self.blocks[index];
        if old_id == 0 && new_id != 0 {
            self.non_air = self.non_air.saturating_add(1);
        } else if old_id != 0 && new_id == 0 {
            self.non_air = self.non_air.saturating_sub(1);
        }
        self.blocks[index] = new_id;
        nibble_set(&mut self.metadata, index, state.meta());
        old
    }

    /// Used when loading from storage (bulk replacement, recomputes count).
    pub fn load_raw(
        blocks: [u8; SECTION_VOLUME],
        metadata: [u8; 2048],
        block_light: [u8; 2048],
        sky_light: [u8; 2048],
    ) -> Self {
        let non_air = blocks.iter().filter(|b| **b != 0).count() as u16;
        Self {
            blocks: Box::new(blocks),
            metadata: Box::new(metadata),
            block_light: Box::new(block_light),
            sky_light: Box::new(sky_light),
            non_air,
        }
    }

    #[inline]
    pub fn id_at(&self, index: usize) -> u8 {
        self.blocks[index]
    }

    #[inline]
    pub fn set_id_at(&mut self, index: usize, id: u8) {
        let old = self.blocks[index];
        if old == 0 && id != 0 {
            self.non_air = self.non_air.saturating_add(1);
        } else if old != 0 && id == 0 {
            self.non_air = self.non_air.saturating_sub(1);
        }
        self.blocks[index] = id;
    }

    #[inline]
    pub fn meta_at(&self, index: usize) -> u8 {
        nibble_get_linear(&self.metadata, index)
    }

    #[inline]
    pub fn set_meta_at(&mut self, index: usize, value: u8) {
        nibble_set_linear(&mut self.metadata, index, value);
    }

    #[inline]
    pub fn block_light_at(&self, index: usize) -> u8 {
        nibble_get_linear(&self.block_light, index)
    }

    #[inline]
    pub fn set_block_light_at(&mut self, index: usize, value: u8) {
        nibble_set_linear(&mut self.block_light, index, value);
    }

    #[inline]
    pub fn sky_light_at(&self, index: usize) -> u8 {
        nibble_get_linear(&self.sky_light, index)
    }

    #[inline]
    pub fn set_sky_light_at(&mut self, index: usize, value: u8) {
        nibble_set_linear(&mut self.sky_light, index, value);
    }

    #[inline]
    pub fn get_block_light(&self, x: usize, y: usize, z: usize) -> u8 {
        nibble_get_linear(&self.block_light, section_index(x, y, z))
    }

    #[inline]
    pub fn set_block_light(&mut self, x: usize, y: usize, z: usize, value: u8) {
        nibble_set_linear(&mut self.block_light, section_index(x, y, z), value);
    }

    #[inline]
    pub fn get_sky_light(&self, x: usize, y: usize, z: usize) -> u8 {
        nibble_get_linear(&self.sky_light, section_index(x, y, z))
    }

    #[inline]
    pub fn set_sky_light(&mut self, x: usize, y: usize, z: usize, value: u8) {
        nibble_set_linear(&mut self.sky_light, section_index(x, y, z), value);
    }

    pub fn clear_block_light(&mut self) {
        self.block_light.fill(0);
    }

    pub fn clear_sky_light(&mut self) {
        self.sky_light.fill(0);
    }

    pub fn blocks(&self) -> &[u8; SECTION_VOLUME] {
        &self.blocks
    }

    pub fn metadata(&self) -> &[u8; 2048] {
        &self.metadata
    }

    pub fn block_light(&self) -> &[u8; 2048] {
        &self.block_light
    }

    pub fn sky_light(&self) -> &[u8; 2048] {
        &self.sky_light
    }

    /// Copy raw arrays out for saving.
    pub fn clone_raw(&self) -> ([u8; SECTION_VOLUME], [u8; 2048], [u8; 2048], [u8; 2048]) {
        (
            *self.blocks,
            *self.metadata,
            *self.block_light,
            *self.sky_light,
        )
    }
}

/// A tile entity attached to a block position.
#[derive(Clone, Debug)]
pub struct BlockEntity {
    pub id: String,
    pub data: Compound,
}

impl BlockEntity {
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            data: Compound::new(),
        }
    }

    pub fn into_tag(&self, pos: BlockPos) -> Tag {
        let mut map = self.data.clone();
        map.insert("id".into(), Tag::String(self.id.clone()));
        map.insert("x".into(), Tag::Int(pos.x));
        map.insert("y".into(), Tag::Int(pos.y));
        map.insert("z".into(), Tag::Int(pos.z));
        Tag::Compound(map)
    }

    pub fn from_tag(tag: &Tag) -> Option<(BlockPos, Self)> {
        let map = tag.as_compound()?;
        let x = map.get("x")?.as_int()?;
        let y = map.get("y")?.as_int()?;
        let z = map.get("z")?.as_int()?;
        let id = map.get("id").and_then(Tag::as_str)?.to_string();
        let mut data = map.clone();
        data.remove("x");
        data.remove("y");
        data.remove("z");
        data.remove("id");
        Some((BlockPos::new(x, y, z), Self { id, data }))
    }
}

/// A full 16x256x16 chunk column.
#[derive(Clone, Debug)]
pub struct Chunk {
    pos: ChunkPos,
    sections: Vec<Option<ChunkSection>>,
    /// Highest non-air block + 1 per column, or 0 if empty. Index `x + z*16`.
    heightmap: Box<[u8; 256]>,
    /// Biome ids per column, index `x + z*16`.
    biomes: Box<[u8; 256]>,
    block_entities: HashMap<BlockPos, BlockEntity>,
    dirty: bool,
    dirty_sections: u16,
    light_dirty_sections: u16,
    last_update: i64,
    terrain_populated: bool,
    inhabited_time: i64,
}

impl Chunk {
    pub fn new(pos: ChunkPos) -> Self {
        Self {
            pos,
            sections: (0..SECTION_COUNT).map(|_| None).collect(),
            heightmap: Box::new([0u8; 256]),
            biomes: Box::new([0u8; 256]),
            block_entities: HashMap::new(),
            dirty: false,
            dirty_sections: 0,
            light_dirty_sections: 0,
            last_update: 0,
            terrain_populated: true,
            inhabited_time: 0,
        }
    }

    #[inline]
    pub fn pos(&self) -> ChunkPos {
        self.pos
    }

    pub fn set_pos(&mut self, pos: ChunkPos) {
        self.pos = pos;
    }

    #[inline]
    fn column_index(x: usize, z: usize) -> usize {
        (z << 4) | x
    }

    #[inline]
    pub fn get_section(&self, section_y: usize) -> Option<&ChunkSection> {
        self.sections.get(section_y).and_then(|s| s.as_ref())
    }

    #[inline]
    pub fn get_section_mut(&mut self, section_y: usize) -> Option<&mut ChunkSection> {
        self.sections.get_mut(section_y).and_then(|s| s.as_mut())
    }

    /// Get a section, creating an empty one if needed.
    pub fn section_or_create(&mut self, section_y: usize) -> &mut ChunkSection {
        if self.sections[section_y].is_none() {
            self.sections[section_y] = Some(ChunkSection::new());
        }
        self.sections[section_y].as_mut().unwrap()
    }

    pub fn sections(&self) -> impl Iterator<Item = (usize, &ChunkSection)> {
        self.sections
            .iter()
            .enumerate()
            .filter_map(|(y, s)| s.as_ref().map(|sec| (y, sec)))
    }

    pub fn sections_mut(&mut self) -> impl Iterator<Item = (usize, &mut ChunkSection)> {
        self.sections
            .iter_mut()
            .enumerate()
            .filter_map(|(y, s)| s.as_mut().map(|sec| (y, sec)))
    }

    pub fn section_count(&self) -> usize {
        self.sections.iter().filter(|s| s.is_some()).count()
    }

    /// Local block access. Out-of-range coordinates return air.
    pub fn get_block(&self, x: i32, y: i32, z: i32) -> BlockState {
        if !(0..16).contains(&x) || !(0..16).contains(&z) || !(0..256).contains(&y) {
            return BlockState::AIR;
        }
        let sy = (y as usize) >> 4;
        match &self.sections[sy] {
            Some(section) => section.get_block(x as usize, (y as usize) & 15, z as usize),
            None => BlockState::AIR,
        }
    }

    /// Fast local access with `usize` coordinates; returns air for out-of-range.
    #[inline]
    pub fn get_block_local(&self, x: usize, y: usize, z: usize) -> BlockState {
        if x >= 16 || z >= 16 || y >= 256 {
            return BlockState::AIR;
        }
        let sy = y >> 4;
        match &self.sections[sy] {
            Some(section) => section.get_block(x, y & 15, z),
            None => BlockState::AIR,
        }
    }

    /// Set a local block. Returns the previous state. Marks the section and
    /// chunk dirty and updates the heightmap column.
    pub fn set_block(&mut self, x: i32, y: i32, z: i32, state: BlockState) -> BlockState {
        if !(0..16).contains(&x) || !(0..16).contains(&z) || !(0..256).contains(&y) {
            return BlockState::AIR;
        }
        let (xu, yu, zu) = (x as usize, y as usize, z as usize);
        let sy = yu >> 4;
        let old = self.get_block(x, y, z);
        if old == state {
            return old;
        }
        let section = self.section_or_create(sy);
        section.set_block(xu, yu & 15, zu, state);
        if self.sections[sy]
            .as_ref()
            .is_some_and(|s| s.is_completely_empty())
        {
            self.sections[sy] = None;
        }
        self.update_height(xu, zu);
        self.dirty = true;
        self.dirty_sections |= 1u16 << sy;
        old
    }

    /// Set a block during initial chunk generation without dirty bookkeeping.
    pub fn set_block_generated(&mut self, x: usize, y: usize, z: usize, state: BlockState) {
        if x >= 16 || z >= 16 || y >= 256 {
            return;
        }
        let sy = y >> 4;
        if state.id() == 0 {
            if let Some(section) = self.sections[sy].as_mut() {
                section.set_block(x, y & 15, z, state);
            }
            return;
        }
        self.section_or_create(sy).set_block(x, y & 15, z, state);
    }

    pub fn refresh_heightmap(&mut self) {
        for z in 0..16 {
            for x in 0..16 {
                self.update_height(x, z);
            }
        }
    }

    fn update_height(&mut self, x: usize, z: usize) {
        let mut height = 0u8;
        for y in (0..CHUNK_HEIGHT).rev() {
            let sy = y >> 4;
            let block = self.sections[sy]
                .as_ref()
                .map(|s| s.id_at(section_index(x, y & 15, z)))
                .unwrap_or(0);
            if block != 0 {
                height = (y + 1).min(255) as u8;
                break;
            }
        }
        self.heightmap[Self::column_index(x, z)] = height;
    }

    #[inline]
    pub fn heightmap(&self) -> &[u8; 256] {
        &self.heightmap
    }

    #[inline]
    pub fn height_at(&self, x: usize, z: usize) -> u8 {
        self.heightmap[Self::column_index(x & 15, z & 15)]
    }

    pub fn set_height_at(&mut self, x: usize, z: usize, height: u8) {
        self.heightmap[Self::column_index(x & 15, z & 15)] = height;
    }

    #[inline]
    pub fn biomes(&self) -> &[u8; 256] {
        &self.biomes
    }

    pub fn set_biomes(&mut self, biomes: [u8; 256]) {
        *self.biomes = biomes;
    }

    #[inline]
    pub fn biome_at(&self, x: usize, z: usize) -> u8 {
        self.biomes[Self::column_index(x & 15, z & 15)]
    }

    pub fn set_biome_at(&mut self, x: usize, z: usize, biome: u8) {
        self.biomes[Self::column_index(x & 15, z & 15)] = biome;
    }

    pub fn sky_light(&self, x: i32, y: i32, z: i32) -> u8 {
        if !(0..16).contains(&x) || !(0..16).contains(&z) || !(0..256).contains(&y) {
            return 0;
        }
        let sy = (y as usize) >> 4;
        match &self.sections[sy] {
            Some(section) => section.get_sky_light(x as usize, (y as usize) & 15, z as usize),
            None => 0,
        }
    }

    pub fn set_sky_light(&mut self, x: usize, y: usize, z: usize, value: u8) {
        if x >= 16 || z >= 16 || y >= 256 {
            return;
        }
        if value == 0 && self.sections[y >> 4].is_none() {
            return;
        }
        self.section_or_create(y >> 4)
            .set_sky_light(x, y & 15, z, value);
        self.light_dirty_sections |= 1u16 << (y >> 4);
    }

    pub fn block_light(&self, x: i32, y: i32, z: i32) -> u8 {
        if !(0..16).contains(&x) || !(0..16).contains(&z) || !(0..256).contains(&y) {
            return 0;
        }
        let sy = (y as usize) >> 4;
        match &self.sections[sy] {
            Some(section) => section.get_block_light(x as usize, (y as usize) & 15, z as usize),
            None => 0,
        }
    }

    pub fn set_block_light(&mut self, x: usize, y: usize, z: usize, value: u8) {
        if x >= 16 || z >= 16 || y >= 256 {
            return;
        }
        if value == 0 && self.sections[y >> 4].is_none() {
            return;
        }
        self.section_or_create(y >> 4)
            .set_block_light(x, y & 15, z, value);
        self.light_dirty_sections |= 1u16 << (y >> 4);
    }

    pub fn block_entities(&self) -> &HashMap<BlockPos, BlockEntity> {
        &self.block_entities
    }

    pub fn block_entities_mut(&mut self) -> &mut HashMap<BlockPos, BlockEntity> {
        &mut self.block_entities
    }

    pub fn block_entity(&self, pos: BlockPos) -> Option<&BlockEntity> {
        self.block_entities.get(&pos)
    }

    pub fn set_block_entity(&mut self, pos: BlockPos, entity: BlockEntity) {
        self.block_entities.insert(pos, entity);
        self.dirty = true;
    }

    pub fn remove_block_entity(&mut self, pos: BlockPos) -> Option<BlockEntity> {
        let removed = self.block_entities.remove(&pos);
        if removed.is_some() {
            self.dirty = true;
        }
        removed
    }

    #[inline]
    pub fn is_dirty(&self) -> bool {
        self.dirty
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    pub fn mark_clean(&mut self) {
        self.dirty = false;
        self.dirty_sections = 0;
        self.light_dirty_sections = 0;
    }

    pub fn dirty_sections(&self) -> u16 {
        self.dirty_sections
    }

    pub fn light_dirty_sections(&self) -> u16 {
        self.light_dirty_sections
    }

    pub fn take_dirty_sections(&mut self) -> u16 {
        std::mem::take(&mut self.dirty_sections)
    }

    pub fn take_light_dirty_sections(&mut self) -> u16 {
        std::mem::take(&mut self.light_dirty_sections)
    }

    pub fn mark_all_sections_dirty(&mut self) {
        self.dirty = true;
        self.dirty_sections = 0xffff;
        self.light_dirty_sections = 0xffff;
    }

    pub fn last_update(&self) -> i64 {
        self.last_update
    }

    pub fn set_last_update(&mut self, value: i64) {
        self.last_update = value;
    }

    pub fn terrain_populated(&self) -> bool {
        self.terrain_populated
    }

    pub fn set_terrain_populated(&mut self, value: bool) {
        self.terrain_populated = value;
    }

    pub fn inhabited_time(&self) -> i64 {
        self.inhabited_time
    }

    pub fn set_inhabited_time(&mut self, value: i64) {
        self.inhabited_time = value;
    }

    /// Materialize an empty section at `section_y` if absent and return it.
    pub fn ensure_section(&mut self, section_y: usize) -> &mut ChunkSection {
        self.section_or_create(section_y)
    }

    /// Drop sections that contain neither blocks nor light.
    pub fn prune_empty_sections(&mut self) {
        for slot in &mut self.sections {
            if slot.as_ref().is_some_and(|s| s.is_completely_empty()) {
                *slot = None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn section_nibbles_pack_and_unpack() {
        let mut section = ChunkSection::new();
        for (i, state) in [
            BlockState::new(1, 0),
            BlockState::new(2, 5),
            BlockState::new(18, 9),
            BlockState::new(159, 15),
        ]
        .into_iter()
        .enumerate()
        {
            let old = section.set_block(i, 0, 0, state);
            assert!(old.is_air());
        }
        assert_eq!(section.non_air_count(), 4);
        for (i, expected) in [
            BlockState::new(1, 0),
            BlockState::new(2, 5),
            BlockState::new(18, 9),
            BlockState::new(159, 15),
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(section.get_block(i, 0, 0), expected);
        }
        section.set_block_light(3, 4, 5, 13);
        section.set_sky_light(3, 4, 5, 7);
        assert_eq!(section.get_block_light(3, 4, 5), 13);
        assert_eq!(section.get_block_light(4, 4, 5), 0);
        assert_eq!(section.get_sky_light(3, 4, 5), 7);
        assert_eq!(section.get_sky_light(2, 4, 5), 0);
    }

    #[test]
    fn section_index_matches_vanilla_yzx_order() {
        // Vanilla 1.8.9 uses `y << 8 | z << 4 | x` (y is the slowest axis).
        assert_eq!(section_index(1, 0, 0), 1);
        assert_eq!(section_index(0, 0, 1), 16);
        assert_eq!(section_index(0, 1, 0), 256);
        assert_eq!(section_index(15, 15, 15), 4095);
        assert_eq!(section_index(3, 5, 7), (5 << 8) | (7 << 4) | 3);
    }

    #[test]
    fn chunk_negative_world_columns() {
        let pos = ChunkPos::new(-2, 3);
        let mut chunk = Chunk::new(pos);
        chunk.set_block(0, 64, 15, BlockState::new(1, 0));
        chunk.set_block(15, 255, 0, BlockState::new(2, 0));
        assert_eq!(chunk.get_block(0, 64, 15), BlockState::new(1, 0));
        assert_eq!(chunk.get_block(15, 255, 0), BlockState::new(2, 0));
        assert_eq!(chunk.height_at(0, 15), 65);
        assert_eq!(chunk.height_at(15, 0), 255);
        // Out of range returns air and does not panic.
        assert!(chunk.get_block(-1, 64, 0).is_air());
        assert!(chunk.get_block(16, 64, 0).is_air());
        assert!(chunk.get_block(0, 256, 0).is_air());
        // Breaking the top block lowers the heightmap.
        chunk.set_block(0, 64, 15, BlockState::AIR);
        assert_eq!(chunk.height_at(0, 15), 0);
    }

    #[test]
    fn empty_section_is_removed_after_last_block_breaks() {
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        chunk.set_block(4, 4, 4, BlockState::new(1, 0));
        assert_eq!(chunk.section_count(), 1);
        chunk.set_block(4, 4, 4, BlockState::AIR);
        assert_eq!(chunk.section_count(), 0);
    }

    #[test]
    fn block_entities_round_trip_through_tag() {
        let pos = BlockPos::new(10, 64, -3);
        let mut be = BlockEntity::new("Chest");
        be.data
            .insert("CustomName".into(), Tag::String("Base".into()));
        let tag = be.into_tag(pos);
        let (parsed_pos, parsed) = BlockEntity::from_tag(&tag).unwrap();
        assert_eq!(parsed_pos, pos);
        assert_eq!(parsed.id, "Chest");
        assert_eq!(
            parsed.data.get("CustomName").and_then(Tag::as_str),
            Some("Base")
        );
    }

    #[test]
    fn dirty_masks_track_sections() {
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        chunk.set_block(0, 33, 0, BlockState::new(1, 0));
        assert!(chunk.is_dirty());
        assert_eq!(chunk.take_dirty_sections(), 1 << 2);
        assert_eq!(chunk.take_dirty_sections(), 0);
        chunk.set_sky_light(0, 200, 0, 15);
        assert_eq!(chunk.take_light_dirty_sections(), 1 << 12);
    }

    #[test]
    fn section_nibbles_span_byte_boundaries() {
        let mut section = ChunkSection::new();
        for i in 0..=255usize {
            section.set_meta_at(i, (i % 15) as u8);
            section.set_block_light_at(i, ((i * 7) % 15) as u8);
            section.set_sky_light_at(i, ((i * 5) % 16) as u8);
        }
        for i in 0..=255usize {
            assert_eq!(section.meta_at(i), (i % 15) as u8, "meta {i}");
            assert_eq!(section.block_light_at(i), ((i * 7) % 15) as u8, "block {i}");
            assert_eq!(section.sky_light_at(i), ((i * 5) % 16) as u8, "sky {i}");
        }
        // Two nibbles share one byte: even index in the low nibble, odd in
        // the high nibble.
        let mut pair = ChunkSection::new();
        pair.set_meta_at(0, 0x0a);
        pair.set_meta_at(1, 0x05);
        assert_eq!(pair.metadata()[0], 0x5a);
        pair.set_meta_at(0, 0x03);
        assert_eq!(pair.metadata()[0], 0x53);
    }

    #[test]
    fn section_load_raw_and_light_only_sections() {
        let mut blocks = [0u8; SECTION_VOLUME];
        blocks[section_index(1, 2, 3)] = 1;
        blocks[section_index(4, 5, 6)] = 9;
        let sec = ChunkSection::load_raw(blocks, [0x11; 2048], [0u8; 2048], [0u8; 2048]);
        assert_eq!(sec.non_air_count(), 2);
        assert!(!sec.is_empty());
        assert!(!sec.is_completely_empty());
        assert_eq!(sec.id_at(section_index(4, 5, 6)), 9);
        assert_eq!(sec.clone_raw().0, blocks);

        // A section holding only light is kept until explicitly pruned.
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        let mut lit = ChunkSection::new();
        lit.set_sky_light(3, 4, 5, 12);
        assert!(lit.is_empty());
        assert!(!lit.is_completely_empty());
        *chunk.ensure_section(5) = lit;
        chunk.prune_empty_sections();
        assert_eq!(chunk.section_count(), 1);
        assert_eq!(chunk.sky_light(3, 5 * 16 + 4, 5), 12);
    }

    #[test]
    fn heightmap_tracks_top_layer_and_sections_are_pruned() {
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        chunk.set_block(2, 255, 7, BlockState::new(1, 0));
        assert_eq!(chunk.get_block(2, 255, 7).id(), 1);
        assert_eq!(chunk.height_at(2, 7), 255);
        // Metadata is replaced along with the block state.
        chunk.set_block(2, 128, 7, BlockState::new(1, 7));
        assert_eq!(chunk.get_block(2, 128, 7), BlockState::new(1, 7));
        chunk.set_block(2, 128, 7, BlockState::new(1, 0));
        assert_eq!(chunk.get_block(2, 128, 7).meta(), 0);
        chunk.set_block(2, 128, 7, BlockState::AIR);
        assert_eq!(chunk.get_block(2, 128, 7), BlockState::AIR);
        assert_eq!(chunk.height_at(2, 7), 255);
        chunk.set_block(2, 255, 7, BlockState::AIR);
        assert_eq!(chunk.height_at(2, 7), 0);
        assert_eq!(chunk.section_count(), 0);
    }
}
