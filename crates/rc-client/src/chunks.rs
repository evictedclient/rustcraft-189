//! Protocol-47 chunk decoding and the client's loaded-chunk world.
//!
//! A 1.8.9 `map_chunk` packet carries one section per set bit of `bit_map` in
//! ascending Y order: 4096 block ids, 2048 metadata nibbles, 2048 block-light
//! nibbles and 2048 sky-light nibbles, followed by a 256-byte biome array when
//! `ground_up` is true. `map_chunk_bulk` concatenates the same data for many
//! chunks.

use rc_core::{BlockAccess, BlockPos, BlockState, ChunkPos};
use rc_proto::packets::play::clientbound as cbk;
use rc_render::ChunkSampler;
use rc_world::{Chunk, ChunkSection};

const SECTION_BLOCKS: usize = 4096;
const SECTION_NIBBLES: usize = 2048;
#[cfg(test)]
const SECTION_DATA: usize = SECTION_BLOCKS + SECTION_NIBBLES * 3;

/// Why a chunk packet could not be decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChunkError(pub String);

impl std::fmt::Display for ChunkError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ChunkError {}

/// Parse one `map_chunk` packet into a world chunk.
pub fn chunk_from_map_chunk(packet: &cbk::MapChunk) -> Result<Chunk, ChunkError> {
    let mut data = packet.chunk_data.as_slice();
    let mut chunk = Chunk::new(ChunkPos::new(packet.x, packet.z));
    for section_y in 0..16usize {
        if packet.bit_map & (1u16 << section_y) == 0 {
            continue;
        }
        let section = parse_section(&mut data, true, section_y)?;
        *chunk.section_or_create(section_y) = section;
    }
    if packet.ground_up {
        if data.len() < 256 {
            return Err(ChunkError(format!(
                "map_chunk ({}, {}) has no biome array ({} trailing bytes)",
                packet.x,
                packet.z,
                data.len()
            )));
        }
        chunk.set_biomes(read_biomes(&mut data));
    }
    if !data.is_empty() {
        return Err(ChunkError(format!(
            "map_chunk ({}, {}) has {} unexpected trailing bytes",
            packet.x,
            packet.z,
            data.len()
        )));
    }
    chunk.refresh_heightmap();
    Ok(chunk)
}

/// Parse a `map_chunk_bulk` packet into all its chunks.
pub fn chunks_from_bulk(packet: &cbk::MapChunkBulk) -> Result<Vec<Chunk>, ChunkError> {
    let mut data = packet.data.as_slice();
    let mut chunks = Vec::with_capacity(packet.meta.len());
    for (index, meta) in packet.meta.iter().enumerate() {
        let mut chunk = Chunk::new(ChunkPos::new(meta.x, meta.z));
        for section_y in 0..16usize {
            if meta.bit_map & (1u16 << section_y) == 0 {
                continue;
            }
            let section = parse_section(&mut data, packet.sky_light_sent, section_y)?;
            *chunk.section_or_create(section_y) = section;
        }
        if data.len() < 256 {
            return Err(ChunkError(format!(
                "map_chunk_bulk entry {index} ({}, {}) missing biome array",
                meta.x, meta.z
            )));
        }
        chunk.set_biomes(read_biomes(&mut data));
        chunk.refresh_heightmap();
        chunks.push(chunk);
    }
    if !data.is_empty() {
        return Err(ChunkError(format!(
            "map_chunk_bulk has {} unexpected trailing bytes",
            data.len()
        )));
    }
    Ok(chunks)
}

fn parse_section(
    data: &mut &[u8],
    has_sky_light: bool,
    section_y: usize,
) -> Result<ChunkSection, ChunkError> {
    let needed = SECTION_BLOCKS + SECTION_NIBBLES * if has_sky_light { 3 } else { 2 };
    let header = format!("section {section_y}");
    if data.len() < needed {
        return Err(ChunkError(format!(
            "{header} needs {needed} bytes, only {} available",
            data.len()
        )));
    }
    let (raw, rest) = data.split_at(needed);
    *data = rest;
    let mut blocks = [0u8; SECTION_BLOCKS];
    blocks.copy_from_slice(&raw[..SECTION_BLOCKS]);
    let mut meta = [0u8; SECTION_NIBBLES];
    meta.copy_from_slice(&raw[SECTION_BLOCKS..SECTION_BLOCKS + SECTION_NIBBLES]);
    let mut block_light = [0u8; SECTION_NIBBLES];
    let block_start = SECTION_BLOCKS + SECTION_NIBBLES;
    block_light.copy_from_slice(&raw[block_start..block_start + SECTION_NIBBLES]);
    let mut sky_light = [0u8; SECTION_NIBBLES];
    if has_sky_light {
        let sky_start = block_start + SECTION_NIBBLES;
        sky_light.copy_from_slice(&raw[sky_start..sky_start + SECTION_NIBBLES]);
    }
    Ok(ChunkSection::load_raw(blocks, meta, block_light, sky_light))
}

fn read_biomes(data: &mut &[u8]) -> [u8; 256] {
    let (raw, rest) = data.split_at(256);
    *data = rest;
    let mut biomes = [0u8; 256];
    biomes.copy_from_slice(raw);
    biomes
}

/// Decode the `blockId` varint field of a multi-block-change record.
///
/// 1.8.9 packs the block state as `id << 4 | meta` in the same varint
/// (`S22PacketMultiBlockChange` reads `blockId >> 4` and `blockId & 15`), and
/// the horizontal position byte as `x << 4 | z`.
pub fn block_state_from_wire(value: i32) -> BlockState {
    let raw = (value as u32) & 0xffff;
    BlockState(raw as u16)
}

/// Decode a multi-block-change record into a world position and state.
pub fn multi_block_change_entry(
    chunk_x: i32,
    chunk_z: i32,
    record: &cbk::MultiBlockChangeRecordsItem,
) -> (BlockPos, BlockState) {
    let local_x = ((record.horizontal_pos >> 4) & 0x0f) as i32;
    let local_z = (record.horizontal_pos & 0x0f) as i32;
    let pos = BlockPos::new(
        chunk_x * 16 + local_x,
        record.y as i32,
        chunk_z * 16 + local_z,
    );
    (pos, block_state_from_wire(record.block_id))
}

/// All chunks currently loaded on the client.
#[derive(Default)]
pub struct LocalWorld {
    chunks: std::collections::HashMap<ChunkPos, Chunk>,
}

impl LocalWorld {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&mut self, chunk: Chunk) -> Option<Chunk> {
        let pos = chunk.pos();
        self.chunks.insert(pos, chunk)
    }

    pub fn chunk(&self, pos: ChunkPos) -> Option<&Chunk> {
        self.chunks.get(&pos)
    }

    pub fn chunk_mut(&mut self, pos: ChunkPos) -> Option<&mut Chunk> {
        self.chunks.get_mut(&pos)
    }

    pub fn remove(&mut self, pos: ChunkPos) -> Option<Chunk> {
        self.chunks.remove(&pos)
    }

    pub fn clear(&mut self) {
        self.chunks.clear();
    }

    pub fn len(&self) -> usize {
        self.chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.chunks.is_empty()
    }

    pub fn positions(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.chunks.keys().copied()
    }

    pub fn chunks(&self) -> impl Iterator<Item = &Chunk> {
        self.chunks.values()
    }

    pub fn is_loaded(&self, x: i32, z: i32) -> bool {
        self.chunks
            .contains_key(&ChunkPos::new(x.div_euclid(16), z.div_euclid(16)))
    }

    /// Block state at world coordinates; air for unloaded chunks or out-of-range Y.
    pub fn get_block(&self, pos: BlockPos) -> BlockState {
        if !(0..256).contains(&pos.y) {
            return BlockState::AIR;
        }
        let chunk = match self
            .chunks
            .get(&ChunkPos::new(pos.x.div_euclid(16), pos.z.div_euclid(16)))
        {
            Some(c) => c,
            None => return BlockState::AIR,
        };
        chunk.get_block(pos.x.rem_euclid(16), pos.y, pos.z.rem_euclid(16))
    }

    /// Set a block in a loaded chunk. Returns true when the block changed.
    pub fn set_block(&mut self, pos: BlockPos, state: BlockState) -> bool {
        if !(0..256).contains(&pos.y) {
            return false;
        }
        let Some(chunk) = self
            .chunks
            .get_mut(&ChunkPos::new(pos.x.div_euclid(16), pos.z.div_euclid(16)))
        else {
            return false;
        };
        let local_x = pos.x.rem_euclid(16);
        let local_z = pos.z.rem_euclid(16);
        chunk.set_block(local_x, pos.y, local_z, state) != state
    }

    /// Sky light 0..15; open air in unloaded or lightless sections is 15.
    pub fn sky_light(&self, pos: BlockPos) -> u8 {
        if !(0..256).contains(&pos.y) {
            return if pos.y >= 256 { 15 } else { 0 };
        }
        let Some(chunk) = self
            .chunks
            .get(&ChunkPos::new(pos.x.div_euclid(16), pos.z.div_euclid(16)))
        else {
            return 15;
        };
        let section_y = (pos.y >> 4) as usize;
        if chunk.get_section(section_y).is_none() {
            return 15;
        }
        chunk.sky_light(pos.x.rem_euclid(16), pos.y, pos.z.rem_euclid(16))
    }

    /// Block light 0..15.
    pub fn block_light(&self, pos: BlockPos) -> u8 {
        if !(0..256).contains(&pos.y) {
            return 0;
        }
        let Some(chunk) = self
            .chunks
            .get(&ChunkPos::new(pos.x.div_euclid(16), pos.z.div_euclid(16)))
        else {
            return 0;
        };
        chunk.block_light(pos.x.rem_euclid(16), pos.y, pos.z.rem_euclid(16))
    }

    /// Biome id at world coordinates (0 = ocean when the chunk is not loaded).
    pub fn biome_at(&self, x: i32, z: i32) -> u8 {
        self.chunks
            .get(&ChunkPos::new(x.div_euclid(16), z.div_euclid(16)))
            .map(|c| c.biome_at(x.rem_euclid(16) as usize, z.rem_euclid(16) as usize))
            .unwrap_or(0)
    }

    /// Highest solid block + 1 at world coordinates.
    pub fn height_at(&self, x: i32, z: i32) -> u8 {
        self.chunks
            .get(&ChunkPos::new(x.div_euclid(16), z.div_euclid(16)))
            .map(|c| c.height_at(x.rem_euclid(16) as usize, z.rem_euclid(16) as usize))
            .unwrap_or(0)
    }
}

impl BlockAccess for LocalWorld {
    fn block_state(&self, pos: BlockPos) -> BlockState {
        self.get_block(pos)
    }
}

/// Adapter for [`rc_render::mesh_chunk`] that reads world coordinates.
pub struct WorldSampler<'a> {
    pub world: &'a LocalWorld,
}

impl<'a> WorldSampler<'a> {
    pub fn new(world: &'a LocalWorld) -> Self {
        Self { world }
    }
}

impl ChunkSampler for WorldSampler<'_> {
    fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
        self.world.get_block(BlockPos::new(x, y, z))
    }

    fn sky_light(&self, x: i32, y: i32, z: i32) -> u8 {
        self.world.sky_light(BlockPos::new(x, y, z))
    }

    fn block_light(&self, x: i32, y: i32, z: i32) -> u8 {
        self.world.block_light(BlockPos::new(x, y, z))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_section(block: u8, sky: u8, block_light: u8) -> Vec<u8> {
        let mut out = Vec::with_capacity(SECTION_DATA);
        out.extend(std::iter::repeat(block).take(SECTION_BLOCKS));
        out.extend(std::iter::repeat(0).take(SECTION_NIBBLES));
        out.extend(std::iter::repeat(block_light | (block_light << 4)).take(SECTION_NIBBLES));
        out.extend(std::iter::repeat(sky | (sky << 4)).take(SECTION_NIBBLES));
        out
    }

    fn sample_packet() -> cbk::MapChunk {
        let mut data = Vec::new();
        // Section 0: stone at index 0 (meta 2) and index 1 (id 2, meta 1).
        let mut s0 = encode_section(0, 0, 0);
        s0[0] = 1;
        s0[1] = 2;
        s0[SECTION_BLOCKS] = 0x12; // low nibble 2 at index 0, high nibble 1 at index 1
        data.extend(s0);
        // Section 4 (y 64..80): dirt everywhere in the first cell; sky 15.
        let mut s4 = encode_section(0, 0, 0);
        s4[0] = 3;
        for b in &mut s4[SECTION_BLOCKS + SECTION_NIBBLES * 2..] {
            *b = 0xff;
        }
        data.extend(s4);
        // Biomes: z * 16 + x, last entry distinct.
        let mut biomes = [1u8; 256];
        biomes[255] = 4;
        data.extend(biomes);
        cbk::MapChunk {
            x: -2,
            z: 3,
            ground_up: true,
            bit_map: (1 << 0) | (1 << 4),
            chunk_data: data,
        }
    }

    #[test]
    fn parses_sections_lights_and_biomes() {
        let chunk = chunk_from_map_chunk(&sample_packet()).unwrap();
        assert_eq!(chunk.pos(), ChunkPos::new(-2, 3));
        assert_eq!(chunk.get_block(0, 0, 0), BlockState::new(1, 2));
        assert_eq!(chunk.get_block(1, 0, 0), BlockState::new(2, 1));
        assert_eq!(chunk.get_block(5, 0, 7), BlockState::AIR);
        assert_eq!(chunk.get_block(0, 64, 0), BlockState::new(3, 0));
        assert_eq!(chunk.sky_light(0, 64, 0), 15);
        assert_eq!(chunk.sky_light(0, 0, 0), 0);
        assert_eq!(chunk.biome_at(15, 15), 4);
        assert_eq!(chunk.biome_at(0, 0), 1);
        assert_eq!(chunk.height_at(0, 0), 65);
        assert_eq!(chunk.section_count(), 2);
    }

    #[test]
    fn rejects_truncated_and_trailing_data() {
        let mut p = sample_packet();
        p.chunk_data.truncate(100);
        assert!(chunk_from_map_chunk(&p).is_err());
        let mut p = sample_packet();
        p.chunk_data.push(0);
        assert!(chunk_from_map_chunk(&p).is_err());
        let mut p = sample_packet();
        p.ground_up = false;
        p.chunk_data.truncate(p.chunk_data.len() - 256);
        assert!(chunk_from_map_chunk(&p).is_ok());
        p.chunk_data.truncate(p.chunk_data.len() - 10);
        assert!(chunk_from_map_chunk(&p).is_err());
    }

    #[test]
    fn parses_bulk_packets() {
        let a = sample_packet();
        let b = cbk::MapChunk {
            x: 7,
            z: -4,
            ground_up: true,
            bit_map: 1,
            chunk_data: {
                let mut d = encode_section(0, 0, 0);
                d[5] = 9;
                d.extend([2u8; 256]);
                d
            },
        };
        let mut data = a.chunk_data.clone();
        data.extend(&b.chunk_data);
        let bulk = cbk::MapChunkBulk {
            sky_light_sent: true,
            meta: vec![
                cbk::MapChunkBulkMetaItem {
                    x: a.x,
                    z: a.z,
                    bit_map: a.bit_map,
                },
                cbk::MapChunkBulkMetaItem {
                    x: b.x,
                    z: b.z,
                    bit_map: b.bit_map,
                },
            ],
            data,
        };
        let chunks = chunks_from_bulk(&bulk).unwrap();
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].get_block(0, 64, 0).id(), 3);
        assert_eq!(chunks[1].get_block(5, 0, 0).id(), 9);
        assert_eq!(chunks[1].biome_at(15, 15), 2);
        let mut broken = bulk.clone();
        broken.data.push(1);
        assert!(chunks_from_bulk(&broken).is_err());
    }

    #[test]
    fn local_world_block_and_light_access() {
        let mut world = LocalWorld::new();
        assert_eq!(world.get_block(BlockPos::new(0, 64, 0)), BlockState::AIR);
        assert_eq!(world.sky_light(BlockPos::new(35, 70, -20)), 15);
        let chunk = chunk_from_map_chunk(&sample_packet()).unwrap();
        world.insert(chunk);
        // Chunk (-2, 3) covers x -32..-17, z 48..63; local (0,64,0) is (-32,64,48).
        let pos = BlockPos::new(-32, 64, 48);
        assert_eq!(world.get_block(pos), BlockState::new(3, 0));
        assert_eq!(world.sky_light(pos), 15);
        assert_eq!(world.biome_at(-17, 63), 4);
        assert!(world.is_loaded(-17, 63));
        assert!(!world.is_loaded(-16, 63));
        assert!(world.set_block(pos, BlockState::new(4, 0)));
        assert!(!world.set_block(pos, BlockState::new(4, 0)));
        assert_eq!(world.get_block(pos), BlockState::new(4, 0));
        assert!(world.set_block(BlockPos::new(-32, 64, 48), BlockState::AIR));
        assert_eq!(
            world.sky_light(pos),
            15,
            "missing section reads as open sky"
        );
        assert_eq!(world.sky_light(BlockPos::new(1000, 70, 1000)), 15);
        assert!(!world.set_block(BlockPos::new(1000, 70, 1000), BlockState::new(1, 0)));
    }

    #[test]
    fn multi_block_change_unpacks_state_and_coordinates() {
        let rec = cbk::MultiBlockChangeRecordsItem {
            horizontal_pos: (5u8 << 4) | 11,
            y: 70,
            block_id: (4 << 4) | 3,
        };
        let (pos, state) = multi_block_change_entry(-2, 3, &rec);
        assert_eq!(pos, BlockPos::new(-32 + 5, 70, 48 + 11));
        assert_eq!(state, BlockState::new(4, 3));
        // Out-of-range ids are masked to 12 bits by rc-core BlockState.
        assert_eq!(block_state_from_wire(0x1234), BlockState(0x1234));
    }

    #[test]
    fn sampler_reads_world_coordinates() {
        let mut world = LocalWorld::new();
        world.insert(chunk_from_map_chunk(&sample_packet()).unwrap());
        let sampler = WorldSampler::new(&world);
        assert_eq!(sampler.block_state(-32, 64, 48), BlockState::new(3, 0));
        assert_eq!(sampler.sky_light(-32, 64, 48), 15);
        assert_eq!(sampler.sky_light(-32, 0, 48), 0);
        assert_eq!(sampler.block_light(-32, 64, 48), 0);
    }
}
