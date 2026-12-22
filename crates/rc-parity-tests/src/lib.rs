//! Shared helpers for RustCraft 1.8.9 cross-crate parity tests and benchmarks.

use rc_core::BlockState;

/// Size in bytes of one 1.8.9 map chunk section: blocks (4096), metadata
/// (2048), block light (2048), sky light (2048).
pub const SECTION_DATA_LEN: usize = 4096 + 2048 + 2048 + 2048;
/// Size in bytes of the biome array at the end of a 1.8.9 map chunk packet.
pub const BIOME_DATA_LEN: usize = 256;

/// Expected `chunkData` length for a 1.8.9 Map Chunk packet with `bit_map`.
pub fn section_data_len(bit_map: u16) -> usize {
    bit_map.count_ones() as usize * SECTION_DATA_LEN + BIOME_DATA_LEN
}

/// Read one block from the raw 1.8.9 `chunkData` layout used by Map Chunk
/// (0x21) and Map Chunk Bulk (0x26): for each set bit in the primary bit mask
/// (lowest section first) come 4096 block ids, 2048 metadata nibbles, 2048
/// block-light nibbles and 2048 sky-light nibbles. The final 256 bytes are
/// biomes, not blocks.
///
/// `x` and `z` are world coordinates; the chunk is taken from the section
/// layout itself, so the caller passes the packet's chunk origin implicitly
/// through those values (`x.rem_euclid(16)`).
pub fn chunk_block_at(
    bit_map: u16,
    chunk_data: &[u8],
    x: i32,
    y: i32,
    z: i32,
) -> Option<BlockState> {
    if !(0..256).contains(&y) {
        return None;
    }
    let section_y = (y / 16) as usize;
    if bit_map & (1u16 << section_y) == 0 {
        return None;
    }
    let lx = x.rem_euclid(16) as usize;
    let lz = z.rem_euclid(16) as usize;
    let ly = (y % 16) as usize;
    let before = (bit_map & ((1u16 << section_y) - 1)).count_ones() as usize;
    let start = before * SECTION_DATA_LEN;
    if start + SECTION_DATA_LEN > chunk_data.len() {
        return None;
    }
    let index = ly * 256 + lz * 16 + lx;
    let id = chunk_data[start + index] as u16;
    let meta_byte = chunk_data[start + 4096 + (index >> 1)];
    let meta = if index & 1 == 0 {
        meta_byte & 0x0f
    } else {
        meta_byte >> 4
    };
    Some(BlockState::new(id, meta))
}

/// Extract the 256-byte biome array from raw 1.8.9 `chunkData`.
pub fn chunk_biomes(bit_map: u16, chunk_data: &[u8]) -> Option<&[u8]> {
    let len = section_data_len(bit_map);
    if chunk_data.len() < len {
        return None;
    }
    Some(&chunk_data[chunk_data.len() - BIOME_DATA_LEN..])
}
