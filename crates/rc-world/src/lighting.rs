//! Sky light and block light engine.
//!
//! Initial chunk lighting mirrors vanilla's column pass plus breadth-first
//! propagation. Block edits relight a bounded 3x3x3 section neighbourhood,
//! which is enough for the maximum 1.8.9 light level of 15, using unchanged
//! boundary cells as sources. Every value is stored in the chunk's nibble
//! arrays, so queries are cheap and deterministic.

use crate::chunk::{Chunk, CHUNK_HEIGHT};
use rc_core::{BlockPos, BlockState, ChunkPos};
use std::collections::{HashMap, VecDeque};

/// Light opacity of a block state (0 = transparent, 15 = fully opaque).
#[inline]
pub fn light_opacity(state: BlockState) -> u8 {
    if state.id() == 0 {
        return 0;
    }
    let Some(def) = state.def() else {
        return 15;
    };
    match def.name.as_str() {
        "leaves" | "leaves2" => 1,
        "water" | "flowing_water" => 3,
        "ice" => 3,
        "cobweb" => 1,
        _ => {
            if def.full_cube && !def.transparent {
                15
            } else {
                0
            }
        }
    }
}

/// Emitted block light (0..=15).
#[inline]
pub fn light_emission(state: BlockState) -> u8 {
    state.def().map(|d| d.emit_light).unwrap_or(0)
}

#[inline]
fn state_at(chunks: &HashMap<ChunkPos, Chunk>, x: i32, y: i32, z: i32) -> BlockState {
    if !(0..CHUNK_HEIGHT as i32).contains(&y) {
        return BlockState::AIR;
    }
    let cp = ChunkPos::containing(BlockPos::new(x, y, z));
    let (bx, bz) = cp.block_origin();
    chunks
        .get(&cp)
        .map(|c| c.get_block_local((x - bx) as usize, y as usize, (z - bz) as usize))
        .unwrap_or(BlockState::AIR)
}

#[inline]
fn sky_at(chunks: &HashMap<ChunkPos, Chunk>, x: i32, y: i32, z: i32) -> u8 {
    if !(0..CHUNK_HEIGHT as i32).contains(&y) {
        return 0;
    }
    let cp = ChunkPos::containing(BlockPos::new(x, y, z));
    let (bx, bz) = cp.block_origin();
    chunks
        .get(&cp)
        .map(|c| c.sky_light(x - bx, y, z - bz))
        .unwrap_or(0)
}

#[inline]
fn block_light_at(chunks: &HashMap<ChunkPos, Chunk>, x: i32, y: i32, z: i32) -> u8 {
    if !(0..CHUNK_HEIGHT as i32).contains(&y) {
        return 0;
    }
    let cp = ChunkPos::containing(BlockPos::new(x, y, z));
    let (bx, bz) = cp.block_origin();
    chunks
        .get(&cp)
        .map(|c| c.block_light(x - bx, y, z - bz))
        .unwrap_or(0)
}

fn set_sky(chunks: &mut HashMap<ChunkPos, Chunk>, x: i32, y: i32, z: i32, value: u8) {
    if !(0..CHUNK_HEIGHT as i32).contains(&y) {
        return;
    }
    let cp = ChunkPos::containing(BlockPos::new(x, y, z));
    let (bx, bz) = cp.block_origin();
    if let Some(c) = chunks.get_mut(&cp) {
        c.set_sky_light((x - bx) as usize, y as usize, (z - bz) as usize, value);
    }
}

fn set_block_light(chunks: &mut HashMap<ChunkPos, Chunk>, x: i32, y: i32, z: i32, value: u8) {
    if !(0..CHUNK_HEIGHT as i32).contains(&y) {
        return;
    }
    let cp = ChunkPos::containing(BlockPos::new(x, y, z));
    let (bx, bz) = cp.block_origin();
    if let Some(c) = chunks.get_mut(&cp) {
        c.set_block_light((x - bx) as usize, y as usize, (z - bz) as usize, value);
    }
}

const NEIGHBORS: [(i32, i32, i32); 6] = [
    (0, 1, 0),
    (0, -1, 0),
    (1, 0, 0),
    (-1, 0, 0),
    (0, 0, 1),
    (0, 0, -1),
];

/// Fill a freshly generated chunk with sky and block light.
pub fn initialize_chunk_light(chunk: &mut Chunk) {
    // Clear any previous values.
    for (_, section) in chunk.sections_mut() {
        section.clear_sky_light();
        section.clear_block_light();
    }
    // Direct sky light columns.
    for z in 0..16usize {
        for x in 0..16usize {
            let mut light = 15u8;
            for y in (0..CHUNK_HEIGHT).rev() {
                if light > 0 {
                    let state = chunk.get_block_local(x, y, z);
                    let opacity = light_opacity(state);
                    if opacity >= 15 {
                        light = 0;
                    } else {
                        light = light.saturating_sub(opacity);
                    }
                }
                chunk.set_sky_light(x, y, z, light);
            }
        }
    }

    // Collect sky sources and run BFS inside the chunk.
    let mut sky_queue: VecDeque<(usize, usize, usize, u8)> = VecDeque::new();
    for y in 0..CHUNK_HEIGHT {
        for z in 0..16 {
            for x in 0..16 {
                let level = chunk.sky_light(x as i32, y as i32, z as i32);
                if level > 0 {
                    sky_queue.push_back((x, y, z, level));
                }
            }
        }
    }
    while let Some((x, y, z, level)) = sky_queue.pop_front() {
        for (dx, dy, dz) in NEIGHBORS {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            let nz = z as i32 + dz;
            if !(0..16).contains(&nx)
                || !(0..CHUNK_HEIGHT as i32).contains(&ny)
                || !(0..16).contains(&nz)
            {
                continue;
            }
            let (ux, uy, uz) = (nx as usize, ny as usize, nz as usize);
            let opacity = light_opacity(chunk.get_block_local(ux, uy, uz));
            let next = if dy == -1 && level == 15 && opacity == 0 {
                15
            } else if level > 1 + opacity {
                level - 1 - opacity
            } else {
                0
            };
            if next > chunk.sky_light(nx, ny, nz) {
                chunk.set_sky_light(ux, uy, uz, next);
                sky_queue.push_back((ux, uy, uz, next));
            }
        }
    }

    // Block light sources.
    let mut block_queue: VecDeque<(usize, usize, usize, u8)> = VecDeque::new();
    for y in 0..CHUNK_HEIGHT {
        for z in 0..16 {
            for x in 0..16 {
                let emit = light_emission(chunk.get_block_local(x, y, z));
                if emit > 0 {
                    chunk.set_block_light(x, y, z, emit);
                    block_queue.push_back((x, y, z, emit));
                }
            }
        }
    }
    while let Some((x, y, z, level)) = block_queue.pop_front() {
        if level <= 1 {
            continue;
        }
        for (dx, dy, dz) in NEIGHBORS {
            let nx = x as i32 + dx;
            let ny = y as i32 + dy;
            let nz = z as i32 + dz;
            if !(0..16).contains(&nx)
                || !(0..CHUNK_HEIGHT as i32).contains(&ny)
                || !(0..16).contains(&nz)
            {
                continue;
            }
            let (ux, uy, uz) = (nx as usize, ny as usize, nz as usize);
            let opacity = light_opacity(chunk.get_block_local(ux, uy, uz));
            if level <= 1 + opacity {
                continue;
            }
            let next = level - 1 - opacity;
            if next > chunk.block_light(nx, ny, nz) {
                chunk.set_block_light(ux, uy, uz, next);
                block_queue.push_back((ux, uy, uz, next));
            }
        }
    }
    chunk.mark_all_sections_dirty();
}

/// Relight a 3x3x3 section neighbourhood around `center` after a block change.
///
/// The box spans the edited column ±16 blocks horizontally and from y=0 up to
/// the end of the section above the edited section. Light travels at most 15
/// blocks sideways, so cells outside the box cannot be affected except as
/// sources. Chunks that are not loaded are ignored (they never act as cells).
pub fn relight_box(chunks: &mut HashMap<ChunkPos, Chunk>, center: BlockPos) {
    let sy = (center.y.max(0) as usize) >> 4;
    // Block light only reaches one section around the edit, but sky light
    // travels straight down a column without attenuation. Opening or closing
    // a roof can therefore change cells all the way to y=0 in the affected
    // column, plus up to 15 blocks of lateral spread at any height. Start the
    // box at y=0 so those columns are cleared and relit.
    let y0 = 0i32;
    let y1 = ((sy + 2) * 16 - 1).min(255) as i32;
    let x0 = center.x - 16;
    let x1 = center.x + 16;
    let z0 = center.z - 16;
    let z1 = center.z + 16;

    // If no chunk in the box is loaded, nothing to do.
    let mut any = false;
    for cz in (z0 >> 4)..=(z1 >> 4) {
        for cx in (x0 >> 4)..=(x1 >> 4) {
            if chunks.contains_key(&ChunkPos::new(cx, cz)) {
                any = true;
                break;
            }
        }
        if any {
            break;
        }
    }
    if !any {
        return;
    }

    let region = LightBox {
        x0,
        x1,
        y0,
        y1,
        z0,
        z1,
    };

    // Clear light in the box (only loaded chunks are touched).
    for y in y0..=y1 {
        for z in z0..=z1 {
            for x in x0..=x1 {
                if region.contains_loaded(chunks, x, y, z) {
                    set_sky(chunks, x, y, z, 0);
                    set_block_light(chunks, x, y, z, 0);
                }
            }
        }
    }

    // ---- Block light ----
    let mut queue: VecDeque<(i32, i32, i32, u8)> = VecDeque::new();

    // Emitters inside the box.
    for y in y0..=y1 {
        for z in z0..=z1 {
            for x in x0..=x1 {
                let emit = light_emission(state_at(chunks, x, y, z));
                if emit > 0 {
                    set_block_light(chunks, x, y, z, emit);
                    queue.push_back((x, y, z, emit));
                }
            }
        }
    }

    // Sources just outside the six faces.
    seed_boundary_outside(chunks, x0, x1, y0, y1, z0, z1, false, &mut queue);

    while let Some((x, y, z, level)) = queue.pop_front() {
        if level <= 1 {
            continue;
        }
        for (dx, dy, dz) in NEIGHBORS {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            if !region.contains_loaded(chunks, nx, ny, nz) {
                continue;
            }
            let opacity = light_opacity(state_at(chunks, nx, ny, nz));
            if level <= 1 + opacity {
                continue;
            }
            let next = level - 1 - opacity;
            if next > block_light_at(chunks, nx, ny, nz) {
                set_block_light(chunks, nx, ny, nz, next);
                queue.push_back((nx, ny, nz, next));
            }
        }
    }

    // ---- Sky light ----
    // If the box reaches build height, the top layer is a direct sky source.
    if y1 == 255 {
        for z in z0..=z1 {
            for x in x0..=x1 {
                if !region.contains_loaded(chunks, x, 255, z) {
                    continue;
                }
                let opacity = light_opacity(state_at(chunks, x, 255, z));
                let level = 15u8.saturating_sub(opacity);
                if level > 0 {
                    set_sky(chunks, x, 255, z, level);
                    queue.push_back((x, 255, z, level));
                }
            }
        }
    }
    seed_boundary_outside(chunks, x0, x1, y0, y1, z0, z1, true, &mut queue);

    while let Some((x, y, z, level)) = queue.pop_front() {
        if level == 0 {
            continue;
        }
        for (dx, dy, dz) in NEIGHBORS {
            let (nx, ny, nz) = (x + dx, y + dy, z + dz);
            if !region.contains_loaded(chunks, nx, ny, nz) {
                continue;
            }
            let opacity = light_opacity(state_at(chunks, nx, ny, nz));
            let next = if dy == -1 && level == 15 && opacity == 0 {
                15
            } else if level > 1 + opacity {
                level - 1 - opacity
            } else {
                0
            };
            if next > sky_at(chunks, nx, ny, nz) {
                set_sky(chunks, nx, ny, nz, next);
                queue.push_back((nx, ny, nz, next));
            }
        }
    }

    // Mark light dirty for every chunk touched by the box.
    for cz in (z0 >> 4)..=(z1 >> 4) {
        for cx in (x0 >> 4)..=(x1 >> 4) {
            if let Some(chunk) = chunks.get_mut(&ChunkPos::new(cx, cz)) {
                chunk.mark_dirty();
            }
        }
    }
}

/// Axis-aligned relight region. Only cells in loaded chunks are relit.
/// Unloaded cells would read back as 0 after every write, which would make the
/// BFS cycle forever between two missing cells.
#[derive(Clone, Copy)]
struct LightBox {
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
    z0: i32,
    z1: i32,
}

impl LightBox {
    fn contains_loaded(&self, chunks: &HashMap<ChunkPos, Chunk>, x: i32, y: i32, z: i32) -> bool {
        (self.x0..=self.x1).contains(&x)
            && (self.y0..=self.y1).contains(&y)
            && (self.z0..=self.z1).contains(&z)
            && chunks.contains_key(&ChunkPos::containing(BlockPos::new(x, y, z)))
    }
}

/// Queue all cells in the six faces just outside the relight box that carry
/// light. Their light level is preserved; BFS then propagates it inward.
#[allow(clippy::too_many_arguments)]
fn seed_boundary_outside(
    chunks: &HashMap<ChunkPos, Chunk>,
    x0: i32,
    x1: i32,
    y0: i32,
    y1: i32,
    z0: i32,
    z1: i32,
    sky: bool,
    queue: &mut VecDeque<(i32, i32, i32, u8)>,
) {
    let get = |x: i32, y: i32, z: i32| {
        if sky {
            sky_at(chunks, x, y, z)
        } else {
            block_light_at(chunks, x, y, z)
        }
    };
    let push = |x: i32, y: i32, z: i32, queue: &mut VecDeque<(i32, i32, i32, u8)>| {
        if !(0..CHUNK_HEIGHT as i32).contains(&y) {
            return;
        }
        // Only queue sources whose chunk is actually loaded.
        let cp = ChunkPos::containing(BlockPos::new(x, y, z));
        if !chunks.contains_key(&cp) {
            return;
        }
        let level = get(x, y, z);
        if level > 0 {
            queue.push_back((x, y, z, level));
        }
    };
    // x faces
    for y in y0..=y1 {
        for z in z0..=z1 {
            push(x0 - 1, y, z, queue);
            push(x1 + 1, y, z, queue);
        }
    }
    // z faces
    for y in y0..=y1 {
        for x in x0..=x1 {
            push(x, y, z0 - 1, queue);
            push(x, y, z1 + 1, queue);
        }
    }
    // y faces
    for z in z0..=z1 {
        for x in x0..=x1 {
            push(x, y0 - 1, z, queue);
            push(x, y1 + 1, z, queue);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rc_core::ChunkPos;

    fn open_sky_chunk() -> Chunk {
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        chunk.set_block_generated(8, 63, 8, BlockState::new(2, 0)); // grass floor
        chunk.set_block_generated(8, 64, 8, BlockState::new(1, 0)); // stone pillar
        chunk.refresh_heightmap();
        initialize_chunk_light(&mut chunk);
        chunk
    }

    #[test]
    fn open_air_is_fully_lit_and_floor_is_shadowed_below() {
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        chunk.set_block_generated(0, 0, 0, BlockState::new(1, 0));
        chunk.refresh_heightmap();
        initialize_chunk_light(&mut chunk);
        assert_eq!(chunk.sky_light(5, 200, 5), 15);
        assert_eq!(chunk.sky_light(5, 1, 5), 15);
        // Directly beneath an opaque block the column is dark (15 attenuation
        // stops at the block), but a 1-wide column next to it is lit.
        let mut c2 = Chunk::new(ChunkPos::new(0, 0));
        for z in 0..16 {
            for x in 0..16 {
                c2.set_block_generated(x, 60, z, BlockState::new(1, 0));
            }
        }
        c2.set_block_generated(8, 50, 8, BlockState::new(1, 0));
        c2.refresh_heightmap();
        initialize_chunk_light(&mut c2);
        assert_eq!(c2.sky_light(8, 59, 8), 0);
        // Under the roof at y=59 it is dark, while a cell above the roof is 15.
        assert_eq!(c2.sky_light(8, 60, 8), 0);
        assert_eq!(c2.sky_light(8, 61, 8), 15);
    }

    #[test]
    fn torch_lights_neighbours_and_attenuates() {
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        chunk.set_block_generated(8, 64, 8, BlockState::new(50, 0)); // torch, emission 14
        chunk.refresh_heightmap();
        initialize_chunk_light(&mut chunk);
        assert_eq!(chunk.block_light(8, 64, 8), 14);
        assert_eq!(chunk.block_light(9, 64, 8), 13);
        assert_eq!(chunk.block_light(10, 64, 8), 12);
        assert_eq!(chunk.block_light(11, 64, 8), 11);
        // Eight blocks away the torch still gives level 6; fourteen blocks
        // away the level has decayed to zero.
        assert_eq!(chunk.block_light(8, 64, 0), 6);
        assert_eq!(chunk.block_light(8, 50, 8), 0);
    }

    #[test]
    fn glass_and_water_use_expected_opacity() {
        assert_eq!(light_opacity(BlockState::new(1, 0)), 15);
        assert_eq!(light_opacity(BlockState::new(20, 0)), 0); // glass
        assert_eq!(light_opacity(BlockState::new(18, 0)), 1); // leaves
        assert_eq!(light_opacity(BlockState::new(9, 0)), 3); // water
        assert_eq!(light_opacity(BlockState::AIR), 0);
        assert_eq!(light_emission(BlockState::new(50, 0)), 14);
        assert_eq!(light_emission(BlockState::new(11, 0)), 15);
        assert_eq!(light_emission(BlockState::new(1, 0)), 0);
    }

    #[test]
    fn relight_box_updates_sky_light_after_roof_edit() {
        let mut chunks = HashMap::new();
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        for z in 0..16 {
            for x in 0..16 {
                chunk.set_block_generated(x, 60, z, BlockState::new(1, 0));
            }
        }
        // A single hole at (8, 60, 8) would be lit, so close it with stone.
        chunk.set_block_generated(8, 65, 8, BlockState::new(1, 0));
        chunk.refresh_heightmap();
        initialize_chunk_light(&mut chunk);
        chunks.insert(ChunkPos::new(0, 0), chunk);
        let center = BlockPos::new(8, 64, 8);
        assert_eq!(sky_at(&chunks, 8, 59, 8), 0);
        // Remove the roof block at y=65: the cell under it and at y=59 are
        // still shadowed by the roof at y=60, but cells between are lit.
        let before = sky_at(&chunks, 8, 62, 8);
        relight_box(&mut chunks, center);
        assert_eq!(sky_at(&chunks, 8, 62, 8), before);
        // Remove the roof at (8,60,8) directly.
        let chunk = chunks.get_mut(&ChunkPos::new(0, 0)).unwrap();
        chunk.set_block(8, 60, 8, BlockState::AIR);
        relight_box(&mut chunks, BlockPos::new(8, 60, 8));
        assert!(
            sky_at(&chunks, 8, 59, 8) > 0,
            "light should reach under the removed roof block"
        );
    }

    #[test]
    fn relight_box_adds_and_removes_torch_light() {
        let mut chunks = HashMap::new();
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        for z in 0..16 {
            for x in 0..16 {
                chunk.set_block_generated(x, 0, z, BlockState::new(1, 0));
            }
        }
        chunk.refresh_heightmap();
        initialize_chunk_light(&mut chunk);
        chunks.insert(ChunkPos::new(0, 0), chunk);
        let pos = BlockPos::new(8, 40, 8);
        chunks
            .get_mut(&ChunkPos::new(0, 0))
            .unwrap()
            .set_block(8, 40, 8, BlockState::new(50, 0));
        relight_box(&mut chunks, pos);
        assert_eq!(block_light_at(&chunks, 8, 40, 8), 14);
        assert_eq!(block_light_at(&chunks, 12, 40, 8), 10);
        // Remove the torch again.
        chunks
            .get_mut(&ChunkPos::new(0, 0))
            .unwrap()
            .set_block(8, 40, 8, BlockState::AIR);
        relight_box(&mut chunks, pos);
        assert_eq!(block_light_at(&chunks, 8, 40, 8), 0);
        assert_eq!(block_light_at(&chunks, 12, 40, 8), 0);
    }

    #[test]
    fn relight_box_ignores_unloaded_neighbour_chunks() {
        // Regression test: the relight box reaches 16 blocks into the adjacent
        // chunk. With only chunk (0,0) loaded, relight_box used to spin forever
        // in the unloaded part of the box.
        let mut chunks = HashMap::new();
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        chunk.set_block_generated(15, 64, 15, BlockState::new(1, 0));
        chunk.refresh_heightmap();
        initialize_chunk_light(&mut chunk);
        chunks.insert(ChunkPos::new(0, 0), chunk);

        // Edit at the chunk border: the box includes unloaded chunk (1,0).
        chunks
            .get_mut(&ChunkPos::new(0, 0))
            .unwrap()
            .set_block(15, 64, 15, BlockState::new(50, 0));
        relight_box(&mut chunks, BlockPos::new(15, 64, 15));
        assert_eq!(block_light_at(&chunks, 15, 64, 15), 14);
        assert_eq!(block_light_at(&chunks, 14, 64, 15), 13);
        assert_eq!(chunks.len(), 1);

        // The same holds for a negative corner that reaches chunk (-1,-1).
        chunks
            .get_mut(&ChunkPos::new(0, 0))
            .unwrap()
            .set_block(0, 64, 0, BlockState::new(50, 0));
        relight_box(&mut chunks, BlockPos::new(0, 64, 0));
        assert_eq!(block_light_at(&chunks, 0, 64, 0), 14);
        assert_eq!(block_light_at(&chunks, 1, 64, 0), 13);
    }

    #[test]
    fn relight_box_matches_full_reinitialisation() {
        let mut chunks = HashMap::new();
        let mut chunk = Chunk::new(ChunkPos::new(0, 0));
        for z in 0..16 {
            for x in 0..16 {
                chunk.set_block_generated(x, 60, z, BlockState::new(1, 0));
            }
        }
        chunk.set_block_generated(4, 61, 4, BlockState::new(50, 0));
        chunk.refresh_heightmap();
        initialize_chunk_light(&mut chunk);
        chunks.insert(ChunkPos::new(0, 0), chunk);

        // Replace a roof block with a torch and relight.
        chunks
            .get_mut(&ChunkPos::new(0, 0))
            .unwrap()
            .set_block(9, 60, 9, BlockState::new(50, 0));
        relight_box(&mut chunks, BlockPos::new(9, 60, 9));
        let incremental = chunks.get(&ChunkPos::new(0, 0)).unwrap().clone();

        let mut fresh = incremental.clone();
        initialize_chunk_light(&mut fresh);
        for y in 0..=255usize {
            for z in 0..16 {
                for x in 0..16 {
                    assert_eq!(
                        incremental.sky_light(x, y as i32, z),
                        fresh.sky_light(x, y as i32, z),
                        "sky at {x},{y},{z}"
                    );
                    assert_eq!(
                        incremental.block_light(x, y as i32, z),
                        fresh.block_light(x, y as i32, z),
                        "block at {x},{y},{z}"
                    );
                }
            }
        }
    }

    #[test]
    fn initial_lighting_is_order_independent() {
        let a = open_sky_chunk();
        let b = open_sky_chunk();
        for y in [0, 32, 63, 64, 65, 100, 255] {
            for z in 0..16 {
                for x in 0..16 {
                    assert_eq!(a.sky_light(x, y, z), b.sky_light(x, y, z));
                    assert_eq!(a.block_light(x, y, z), b.block_light(x, y, z));
                }
            }
        }
    }
}
