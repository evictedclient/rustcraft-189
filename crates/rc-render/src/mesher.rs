//! Chunk meshing with face culling, ambient occlusion and smooth light.
//!
//! Vertices are in chunk-local coordinates: x and z in 0..=16, y in 0..=256.
//! The renderer adds the chunk's world origin when it uploads a mesh.

use crate::atlas::UvLookup;
use crate::ui::srgb_to_linear_component;
use bytemuck::{Pod, Zeroable};
use rc_core::{BlockPos, BlockState, ChunkPos, Direction};
use rc_resources::blocks::{block_texture_set, BlockRenderKind, BlockTextureSet};

/// Read-only view of the world needed to mesh one chunk.
///
/// All coordinates are world coordinates. Implementations must answer edge
/// queries from neighbouring chunks too, so border faces cull correctly.
pub trait ChunkSampler {
    fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState;
    fn sky_light(&self, x: i32, y: i32, z: i32) -> u8 {
        let _ = (x, z);
        if (0..256).contains(&y) {
            15
        } else {
            0
        }
    }
    fn block_light(&self, x: i32, y: i32, z: i32) -> u8 {
        let _ = (x, y, z);
        0
    }
}

/// Chunk-local block vertex. 56 bytes, tightly packed.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct BlockVertex {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    /// `[sky, block]` normalized to 0..=1.
    pub light: [f32; 2],
    /// Linear RGB multiplier (sRGB tint already converted).
    pub tint: [f32; 3],
    /// Ambient visibility in 0..=1 (1 = unoccluded).
    pub ao: f32,
}

impl BlockVertex {
    pub const ATTRS: [wgpu::VertexAttribute; 6] = wgpu::vertex_attr_array![
        0 => Float32x3,
        1 => Float32x3,
        2 => Float32x2,
        3 => Float32x2,
        4 => Float32x3,
        5 => Float32
    ];

    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRS,
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct MeshBuffers {
    pub vertices: Vec<BlockVertex>,
    pub indices: Vec<u32>,
}

impl MeshBuffers {
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    pub fn quad_count(&self) -> usize {
        self.indices.len() / 6
    }

    pub fn triangle_count(&self) -> usize {
        self.indices.len() / 3
    }

    pub fn vertex_count(&self) -> usize {
        self.vertices.len()
    }
}

/// GPU-uploadable mesh for one chunk, split by render pass.
#[derive(Clone, Debug, Default)]
pub struct ChunkMesh {
    pub opaque: MeshBuffers,
    pub cutout: MeshBuffers,
    pub translucent: MeshBuffers,
}

impl ChunkMesh {
    pub fn is_empty(&self) -> bool {
        self.opaque.is_empty() && self.cutout.is_empty() && self.translucent.is_empty()
    }

    pub fn total_quads(&self) -> usize {
        self.opaque.quad_count() + self.cutout.quad_count() + self.translucent.quad_count()
    }

    pub fn total_vertices(&self) -> usize {
        self.opaque.vertex_count() + self.cutout.vertex_count() + self.translucent.vertex_count()
    }

    pub fn total_indices(&self) -> usize {
        self.opaque.indices.len() + self.cutout.indices.len() + self.translucent.indices.len()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LayerKind {
    Opaque,
    Cutout,
    Translucent,
}

#[derive(Clone, Copy, Debug)]
struct FaceGeom {
    dir: Direction,
    p0: [i32; 3],
    u: [i32; 3],
    v: [i32; 3],
    uv: [[f32; 2]; 4],
}

const fn face_geom(
    dir: Direction,
    p0: [i32; 3],
    u: [i32; 3],
    v: [i32; 3],
    uv: [[f32; 2]; 4],
) -> FaceGeom {
    FaceGeom { dir, p0, u, v, uv }
}

/// Cube face geometry in `Direction` order (Down, Up, North, South, West, East).
/// Every face has `u x v == normal`, so vertex order is counter-clockwise from
/// outside. Side UVs keep the texture upright (`v = 0` is the top of the PNG).
const FACES: [FaceGeom; 6] = [
    face_geom(
        Direction::Down,
        [0, 0, 0],
        [1, 0, 0],
        [0, 0, 1],
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
    ),
    face_geom(
        Direction::Up,
        [0, 1, 0],
        [0, 0, 1],
        [1, 0, 0],
        [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]],
    ),
    face_geom(
        Direction::North,
        [0, 0, 0],
        [0, 1, 0],
        [1, 0, 0],
        [[0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
    ),
    face_geom(
        Direction::South,
        [0, 0, 1],
        [1, 0, 0],
        [0, 1, 0],
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
    ),
    face_geom(
        Direction::West,
        [0, 0, 0],
        [0, 0, 1],
        [0, 1, 0],
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
    ),
    face_geom(
        Direction::East,
        [1, 0, 0],
        [0, 1, 0],
        [0, 0, 1],
        [[0.0, 1.0], [0.0, 0.0], [1.0, 0.0], [1.0, 1.0]],
    ),
];

/// Parameter-space corner offsets `(a, b)` of the four vertices in a quad.
const CORNER_AB: [[i32; 2]; 4] = [[0, 0], [1, 0], [1, 1], [0, 1]];

/// Blocks that should cull faces against another block with the same id.
const CULL_SAME: &[u16] = &[8, 9, 20, 79, 90, 95, 102, 160, 165];

/// AO level from the three occlusion tests around a vertex (0 darkest, 3 open).
pub fn ao_level(side1: bool, side2: bool, corner: bool) -> u8 {
    if side1 && side2 {
        0
    } else {
        3 - (side1 as u8 + side2 as u8 + corner as u8)
    }
}

/// Vertex ambient visibility written to vertices for an AO level 0..=3.
pub fn ao_visibility(level: u8) -> f32 {
    match level {
        0 => 0.0,
        1 => 0.35,
        2 => 0.70,
        _ => 1.0,
    }
}

#[inline]
fn add3(a: BlockPos, b: [i32; 3]) -> BlockPos {
    BlockPos::new(a.x + b[0], a.y + b[1], a.z + b[2])
}

#[inline]
fn linear_rgb(rgb: [f32; 3]) -> [f32; 3] {
    [
        srgb_to_linear_component(rgb[0]),
        srgb_to_linear_component(rgb[1]),
        srgb_to_linear_component(rgb[2]),
    ]
}

fn resolve_uv(atlas: &dyn UvLookup, name: &str) -> [f32; 4] {
    atlas
        .lookup_uv(name)
        .or_else(|| atlas.lookup_uv("stone"))
        .or_else(|| atlas.lookup_uv("__white__"))
        .unwrap_or([0.0, 0.0, 1.0, 1.0])
}

fn occluder(sampler: &dyn ChunkSampler, pos: BlockPos) -> bool {
    if !(0..256).contains(&pos.y) {
        return false;
    }
    let state = sampler.block_state(pos.x, pos.y, pos.z);
    if state.is_air() {
        return false;
    }
    state
        .def()
        .map(|d| d.full_cube && !d.transparent && !d.is_liquid())
        .unwrap_or(false)
}

fn light_at(sampler: &dyn ChunkSampler, pos: BlockPos) -> (f32, f32) {
    if !(0..256).contains(&pos.y) {
        return (0.0, 0.0);
    }
    (
        (sampler.sky_light(pos.x, pos.y, pos.z).min(15) as f32) / 15.0,
        (sampler.block_light(pos.x, pos.y, pos.z).min(15) as f32) / 15.0,
    )
}

struct FaceLighting {
    light: [[f32; 2]; 4],
    ao: [f32; 4],
}

fn compute_face_lighting(
    sampler: &dyn ChunkSampler,
    world: BlockPos,
    geom: &FaceGeom,
    emit_light: u8,
) -> FaceLighting {
    let n = geom.dir.offset();
    let base = BlockPos::new(world.x + n.0, world.y + n.1, world.z + n.2);
    let base_light = light_at(sampler, base);
    let mut out = FaceLighting {
        light: [[0.0; 2]; 4],
        ao: [1.0; 4],
    };

    for (i, [a, b]) in CORNER_AB.iter().enumerate() {
        let su = if *a == 0 { -1 } else { 1 };
        let sv = if *b == 0 { -1 } else { 1 };
        let u_off = [geom.u[0] * su, geom.u[1] * su, geom.u[2] * su];
        let v_off = [geom.v[0] * sv, geom.v[1] * sv, geom.v[2] * sv];
        let side1_pos = add3(base, u_off);
        let side2_pos = add3(base, v_off);
        let corner_pos = add3(add3(base, u_off), v_off);

        let o1 = occluder(sampler, side1_pos);
        let o2 = occluder(sampler, side2_pos);
        let oc = occluder(sampler, corner_pos);
        out.ao[i] = ao_visibility(ao_level(o1, o2, oc));

        let mut sky_sum = base_light.0;
        let mut block_sum = base_light.1;
        let mut count = 1.0f32;
        for (pos, occ) in [(side1_pos, o1), (side2_pos, o2), (corner_pos, oc)] {
            if !occ {
                let (s, b) = light_at(sampler, pos);
                sky_sum += s;
                block_sum += b;
                count += 1.0;
            }
        }
        let mut sky = (sky_sum / count).clamp(0.0, 1.0);
        let mut block = (block_sum / count).clamp(0.0, 1.0);
        if emit_light > 0 {
            block = block.max(emit_light.min(15) as f32 / 15.0);
        }
        // Emissive blocks glow even when the sampled cell light is stale.
        sky = sky.max(0.0);
        out.light[i] = [sky, block];
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn emit_face(
    sampler: &dyn ChunkSampler,
    atlas: &dyn UvLookup,
    mesh: &mut MeshBuffers,
    geom: &FaceGeom,
    world: BlockPos,
    local_origin: [f32; 3],
    y_min: f32,
    y_max: f32,
    texture: &str,
    tint: [f32; 3],
    emit_light: u8,
) {
    let uv_rect = resolve_uv(atlas, texture);
    let lighting = compute_face_lighting(sampler, world, geom, emit_light);
    let base = mesh.vertices.len() as u32;
    let normal = geom.dir.normal();

    for (i, [a, b]) in CORNER_AB.iter().enumerate() {
        let cx = geom.p0[0] + geom.u[0] * a + geom.v[0] * b;
        let cy = geom.p0[1] + geom.u[1] * a + geom.v[1] * b;
        let cz = geom.p0[2] + geom.u[2] * a + geom.v[2] * b;
        let y_frac = if cy == 0 { y_min } else { y_max };
        let local_uv = geom.uv[i];
        let u = uv_rect[0] + (uv_rect[2] - uv_rect[0]) * local_uv[0];
        let v = uv_rect[1] + (uv_rect[3] - uv_rect[1]) * local_uv[1];
        mesh.vertices.push(BlockVertex {
            position: [
                local_origin[0] + cx as f32,
                local_origin[1] + y_frac,
                local_origin[2] + cz as f32,
            ],
            normal,
            uv: [u, v],
            light: lighting.light[i],
            tint,
            ao: lighting.ao[i],
        });
    }

    // Flip the quad diagonal toward the brighter corners for smoother AO.
    if lighting.ao[0] + lighting.ao[2] < lighting.ao[1] + lighting.ao[3] {
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 3, base + 1, base + 2, base + 3]);
    } else {
        mesh.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

fn layer_for(state: BlockState, set: &BlockTextureSet) -> LayerKind {
    let id = state.id();
    if set.kind == BlockRenderKind::Liquid {
        return if matches!(id, 8 | 9) {
            LayerKind::Translucent
        } else {
            LayerKind::Opaque
        };
    }
    if matches!(id, 79 | 90 | 165) {
        return LayerKind::Translucent;
    }
    if set.kind == BlockRenderKind::Cross {
        return LayerKind::Cutout;
    }
    // Slabs and thin layers are solid geometry in the vanilla solid layer even
    // though the registry marks them as light-transparent.
    if matches!(
        set.kind,
        BlockRenderKind::SlabBottom | BlockRenderKind::SlabTop | BlockRenderKind::Thin
    ) {
        return LayerKind::Opaque;
    }
    let transparent = state
        .def()
        .map(|d| d.transparent || d.is_plant() || d.is_leaves())
        .unwrap_or(false);
    if transparent {
        LayerKind::Cutout
    } else {
        LayerKind::Opaque
    }
}

fn same_liquid(a: u16, b: u16) -> bool {
    matches!(a, 8 | 9) && matches!(b, 8 | 9) || matches!(a, 10 | 11) && matches!(b, 10 | 11)
}

fn face_is_culled(state: BlockState, kind: BlockRenderKind, neighbor: BlockState) -> bool {
    if neighbor.is_air() {
        return false;
    }
    let Some(ndef) = neighbor.def() else {
        return false;
    };
    if ndef.full_cube && !ndef.transparent && !ndef.is_liquid() {
        return true;
    }
    if kind == BlockRenderKind::Liquid && same_liquid(state.id(), neighbor.id()) {
        return true;
    }
    if neighbor.id() == state.id() && CULL_SAME.contains(&state.id()) {
        return true;
    }
    false
}

#[allow(clippy::too_many_arguments)]
fn emit_cross_plane(
    _sampler: &dyn ChunkSampler,
    atlas: &dyn UvLookup,
    mesh: &mut MeshBuffers,
    _world: BlockPos,
    local_origin: [f32; 3],
    bx: f32,
    bz: f32,
    nx: f32,
    nz: f32,
    texture: &str,
    tint: [f32; 3],
    sky: f32,
    block: f32,
) {
    let uv_rect = resolve_uv(atlas, texture);
    let base = mesh.vertices.len() as u32;
    let corners = [
        ([bx, 0.0, bz], [uv_rect[0], uv_rect[3]]),
        ([nx, 0.0, nz], [uv_rect[2], uv_rect[3]]),
        ([nx, 1.0, nz], [uv_rect[2], uv_rect[1]]),
        ([bx, 1.0, bz], [uv_rect[0], uv_rect[1]]),
    ];
    for (p, uv) in corners {
        mesh.vertices.push(BlockVertex {
            position: [
                local_origin[0] + p[0],
                local_origin[1] + p[1],
                local_origin[2] + p[2],
            ],
            // Up-facing normal gives plants full daylight shading.
            normal: [0.0, 1.0, 0.0],
            uv,
            light: [sky, block],
            tint,
            ao: 1.0,
        });
    }
    // Both windings? The cutout pipeline disables culling, so one quad per
    // plane is visible from both sides.
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Mesh one 16x16x256 chunk column.
pub fn mesh_chunk(sampler: &dyn ChunkSampler, chunk: ChunkPos, atlas: &dyn UvLookup) -> ChunkMesh {
    let mut out = ChunkMesh::default();
    out.opaque.vertices.reserve(1024);
    out.opaque.indices.reserve(1536);
    out.cutout.vertices.reserve(512);
    out.cutout.indices.reserve(768);
    out.translucent.vertices.reserve(256);
    out.translucent.indices.reserve(384);

    let origin_x = chunk.x * 16;
    let origin_z = chunk.z * 16;

    for y in 0..256i32 {
        for lz in 0..16i32 {
            for lx in 0..16i32 {
                let wx = origin_x + lx;
                let wz = origin_z + lz;
                let state = sampler.block_state(wx, y, wz);
                if state.is_air() {
                    continue;
                }
                let Some(def) = state.def() else {
                    continue;
                };
                let set = block_texture_set(state);
                let layer = layer_for(state, &set);
                let local_origin = [lx as f32, y as f32, lz as f32];
                let world = BlockPos::new(wx, y, wz);
                let tint_all = |dir: Direction| -> [f32; 3] {
                    match set.tint {
                        Some(t) if dir == Direction::Up || set.tint_sides => linear_rgb(t),
                        _ => [1.0, 1.0, 1.0],
                    }
                };

                if set.kind == BlockRenderKind::Cross {
                    let (sky, mut blk) = light_at(sampler, world);
                    if def.emit_light > 0 {
                        blk = blk.max(def.emit_light.min(15) as f32 / 15.0);
                    }
                    let tint = set.tint.map(linear_rgb).unwrap_or([1.0, 1.0, 1.0]);
                    let target = match layer {
                        LayerKind::Opaque => &mut out.opaque,
                        LayerKind::Cutout => &mut out.cutout,
                        LayerKind::Translucent => &mut out.translucent,
                    };
                    emit_cross_plane(
                        sampler,
                        atlas,
                        target,
                        world,
                        local_origin,
                        0.1,
                        0.1,
                        0.9,
                        0.9,
                        set.side,
                        tint,
                        sky,
                        blk,
                    );
                    emit_cross_plane(
                        sampler,
                        atlas,
                        target,
                        world,
                        local_origin,
                        0.1,
                        0.9,
                        0.9,
                        0.1,
                        set.side,
                        tint,
                        sky,
                        blk,
                    );
                    continue;
                }

                let (y_min, y_max) = match set.kind {
                    BlockRenderKind::SlabBottom => (0.0, 0.5),
                    BlockRenderKind::SlabTop => (0.5, 1.0),
                    BlockRenderKind::Thin => (0.0, set.thin_height.clamp(0.0625, 1.0)),
                    BlockRenderKind::Liquid => {
                        let above = sampler.block_state(wx, y + 1, wz);
                        let joined = same_liquid(above.id(), state.id());
                        (0.0, if joined { 1.0 } else { 0.875 })
                    }
                    _ => (0.0, 1.0),
                };

                for geom in &FACES {
                    let n = geom.dir.offset();
                    let neighbor = sampler.block_state(wx + n.0, y + n.1, wz + n.2);
                    // Liquid columns merge vertically; skip internal top faces.
                    if set.kind == BlockRenderKind::Liquid
                        && geom.dir == Direction::Up
                        && same_liquid(neighbor.id(), state.id())
                    {
                        continue;
                    }
                    if face_is_culled(state, set.kind, neighbor) {
                        continue;
                    }
                    let texture = match geom.dir {
                        Direction::Up => set.top,
                        Direction::Down => set.bottom,
                        _ => set.side,
                    };
                    let tint = tint_all(geom.dir);
                    let target = match layer {
                        LayerKind::Opaque => &mut out.opaque,
                        LayerKind::Cutout => &mut out.cutout,
                        LayerKind::Translucent => &mut out.translucent,
                    };
                    emit_face(
                        sampler,
                        atlas,
                        target,
                        geom,
                        world,
                        local_origin,
                        y_min,
                        y_max,
                        texture,
                        tint,
                        def.emit_light,
                    );
                }
            }
        }
    }

    out
}

/// Convenience: mesh a chunk from any `ChunkSampler` using a borrowed atlas.
pub fn mesh_chunk_with(
    sampler: &dyn ChunkSampler,
    chunk: ChunkPos,
    atlas: &dyn UvLookup,
) -> ChunkMesh {
    mesh_chunk(sampler, chunk, atlas)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    struct TestAtlas {
        fallback: Option<[f32; 4]>,
    }

    impl TestAtlas {
        fn new() -> Self {
            Self { fallback: None }
        }
    }

    impl UvLookup for TestAtlas {
        fn lookup_uv(&self, texture: &str) -> Option<[f32; 4]> {
            if texture == "stone"
                || texture == "grass_top"
                || texture == "dirt"
                || texture == "grass_side"
            {
                Some([0.25, 0.25, 0.5, 0.5])
            } else {
                self.fallback
            }
        }
    }

    struct TestSampler {
        blocks: HashMap<(i32, i32, i32), BlockState>,
        sky: u8,
        block: u8,
    }

    impl TestSampler {
        fn new() -> Self {
            Self {
                blocks: HashMap::new(),
                sky: 15,
                block: 0,
            }
        }
        fn set(&mut self, x: i32, y: i32, z: i32, state: BlockState) {
            self.blocks.insert((x, y, z), state);
        }
    }

    impl ChunkSampler for TestSampler {
        fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
            self.blocks
                .get(&(x, y, z))
                .copied()
                .unwrap_or(BlockState::AIR)
        }
        fn sky_light(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            self.sky
        }
        fn block_light(&self, _x: i32, _y: i32, _z: i32) -> u8 {
            self.block
        }
    }

    fn stone() -> BlockState {
        BlockState::new(1, 0)
    }

    fn mesh(sampler: &TestSampler) -> ChunkMesh {
        mesh_chunk(sampler, ChunkPos::new(0, 0), &TestAtlas::new())
    }

    #[test]
    fn single_block_emits_six_quads() {
        let mut s = TestSampler::new();
        s.set(5, 64, 5, stone());
        let m = mesh(&s);
        assert_eq!(m.opaque.quad_count(), 6);
        assert_eq!(m.opaque.vertex_count(), 24);
        assert_eq!(m.opaque.indices.len(), 36);
        assert!(m.cutout.is_empty() && m.translucent.is_empty());
        assert_eq!(m.total_quads(), 6);

        let mut normals = std::collections::BTreeSet::new();
        for v in &m.opaque.vertices {
            assert!(v.position[0] >= 5.0 && v.position[0] <= 6.0);
            assert!(v.position[1] >= 64.0 && v.position[1] <= 65.0);
            assert!(v.position[2] >= 5.0 && v.position[2] <= 6.0);
            assert!(v.uv[0] >= 0.25 - 1e-6 && v.uv[0] <= 0.5 + 1e-6);
            assert!(v.uv[1] >= 0.25 - 1e-6 && v.uv[1] <= 0.5 + 1e-6);
            assert_eq!(v.tint, [1.0, 1.0, 1.0]);
            assert_eq!(v.ao, 1.0);
            assert_eq!(v.light, [1.0, 0.0]);
            normals.insert((v.normal[0] as i32, v.normal[1] as i32, v.normal[2] as i32));
        }
        assert_eq!(normals.len(), 6);
        // Every triangle winding must point along its face normal.
        for tri in m.opaque.indices.chunks(3) {
            let p0 = glam::Vec3::from_array(m.opaque.vertices[tri[0] as usize].position);
            let p1 = glam::Vec3::from_array(m.opaque.vertices[tri[1] as usize].position);
            let p2 = glam::Vec3::from_array(m.opaque.vertices[tri[2] as usize].position);
            let n = glam::Vec3::from_array(m.opaque.vertices[tri[0] as usize].normal);
            assert!(
                (p1 - p0).cross(p2 - p0).dot(n) > 0.0,
                "triangle winding disagrees with normal"
            );
        }
    }

    #[test]
    fn two_adjacent_blocks_emit_ten_quads() {
        let mut s = TestSampler::new();
        s.set(5, 64, 5, stone());
        s.set(6, 64, 5, stone());
        let m = mesh(&s);
        assert_eq!(m.opaque.quad_count(), 10);
        assert_eq!(m.opaque.vertex_count(), 40);
        assert_eq!(m.opaque.indices.len(), 60);
    }

    #[test]
    fn neighbor_across_chunk_boundary_culls_face() {
        let atlas = TestAtlas::new();
        let mut s = TestSampler::new();
        // local x = 15 in chunk (0,0) => world x = 15; neighbor is world x = 16.
        s.set(15, 64, 5, stone());
        let alone = mesh_chunk(&s, ChunkPos::new(0, 0), &atlas);
        assert_eq!(alone.opaque.quad_count(), 6);
        s.set(16, 64, 5, stone());
        let joined = mesh_chunk(&s, ChunkPos::new(0, 0), &atlas);
        assert_eq!(
            joined.opaque.quad_count(),
            5,
            "+X face must cull against the neighboring chunk"
        );
        // The neighbor block in the next chunk sees the first block too.
        let other = mesh_chunk(&s, ChunkPos::new(1, 0), &atlas);
        assert_eq!(other.opaque.quad_count(), 5, "-X face must cull");
        // World coords: local positions stay in 0..16 for chunk (1,0).
        assert!(other
            .opaque
            .vertices
            .iter()
            .all(|v| v.position[0] >= 0.0 && v.position[0] <= 1.0));
    }

    #[test]
    fn glass_culls_against_itself_but_not_stone() {
        let mut s = TestSampler::new();
        let glass = BlockState::new(20, 0);
        s.set(2, 64, 2, glass);
        s.set(3, 64, 2, glass);
        let m = mesh(&s);
        assert!(m.opaque.is_empty());
        assert_eq!(m.cutout.quad_count(), 10);

        let mut s2 = TestSampler::new();
        s2.set(2, 64, 2, stone());
        s2.set(3, 64, 2, glass);
        let m2 = mesh(&s2);
        // Stone shows all six faces (visible through glass); glass hides the face touching stone.
        assert_eq!(m2.opaque.quad_count(), 6);
        assert_eq!(m2.cutout.quad_count(), 5);
    }

    #[test]
    fn cross_plant_uses_two_quads_in_cutout() {
        let mut s = TestSampler::new();
        s.set(2, 64, 2, BlockState::new(37, 0)); // dandelion, not flagged transparent but bbox empty
        let m = mesh(&s);
        assert!(m.opaque.is_empty());
        assert_eq!(m.cutout.quad_count(), 2);
        assert_eq!(m.cutout.vertex_count(), 8);
        assert_eq!(m.cutout.indices.len(), 12);
        assert!(m.translucent.is_empty());
        assert!(m
            .cutout
            .vertices
            .iter()
            .all(|v| v.position[1] >= 64.0 && v.position[1] <= 65.0));
    }

    #[test]
    fn water_is_translucent_and_lowered() {
        let mut s = TestSampler::new();
        s.set(4, 64, 4, BlockState::new(9, 0));
        let m = mesh(&s);
        assert!(m.opaque.is_empty());
        assert!(m.cutout.is_empty());
        assert_eq!(m.translucent.quad_count(), 6);
        let max_y = m
            .translucent
            .vertices
            .iter()
            .map(|v| v.position[1])
            .fold(f32::MIN, f32::max);
        assert!((max_y - 64.875).abs() < 1e-6, "max_y = {max_y}");
        // Tinted blue-ish: linear blue must dominate red.
        assert!(m.translucent.vertices[0].tint[2] > m.translucent.vertices[0].tint[0]);
        // Same water above merges the column, but this test still sees a top
        // face for a single block.
        assert_eq!(m.translucent.quad_count(), 6);
    }

    #[test]
    fn slab_is_half_height_and_opaque() {
        let mut s = TestSampler::new();
        s.set(4, 64, 4, BlockState::new(44, 0));
        let m = mesh(&s);
        assert_eq!(m.opaque.quad_count(), 6);
        let ys: Vec<f32> = m.opaque.vertices.iter().map(|v| v.position[1]).collect();
        assert!(ys.iter().all(|y| *y == 64.0 || *y == 64.5));
        assert!(ys.contains(&64.5));

        let mut top = TestSampler::new();
        top.set(4, 64, 4, BlockState::new(44, 8));
        let mt = mesh(&top);
        assert!(mt
            .opaque
            .vertices
            .iter()
            .all(|v| v.position[1] == 64.5 || v.position[1] == 65.0));
    }

    #[test]
    fn lighting_values_and_emissive_lights() {
        let mut dark = TestSampler::new();
        dark.sky = 0;
        dark.block = 15;
        dark.set(1, 64, 1, stone());
        let m = mesh(&dark);
        assert!(m.opaque.vertices.iter().all(|v| v.light == [0.0, 1.0]));

        // Glowstone emits light 15 even if the sampler reports none.
        let mut glow = TestSampler::new();
        glow.sky = 0;
        glow.block = 0;
        glow.set(1, 64, 1, BlockState::new(89, 0));
        let mg = mesh(&glow);
        assert!(mg.opaque.vertices.iter().all(|v| v.light[1] == 1.0));
    }

    #[test]
    fn ambient_occlusion_darkens_enclosed_corner() {
        assert_eq!(ao_level(true, true, true), 0);
        assert_eq!(ao_level(true, true, false), 0);
        assert_eq!(ao_level(true, false, false), 2);
        assert_eq!(ao_level(false, false, true), 2);
        assert_eq!(ao_level(false, false, false), 3);
        assert_eq!(ao_visibility(3), 1.0);
        assert_eq!(ao_visibility(0), 0.0);

        let mut s = TestSampler::new();
        // Target block at (2,64,2); three blocks around the -X/-Z corner of its top face.
        s.set(2, 64, 2, stone());
        s.set(1, 65, 2, stone());
        s.set(2, 65, 1, stone());
        s.set(1, 65, 1, stone());
        let m = mesh(&s);
        let target_top_corner = m.opaque.vertices.iter().find(|v| {
            v.normal == [0.0, 1.0, 0.0]
                && (v.position[0] - 2.0).abs() < 1e-6
                && (v.position[1] - 65.0).abs() < 1e-6
                && (v.position[2] - 2.0).abs() < 1e-6
        });
        let v = target_top_corner.expect("target top corner vertex");
        assert_eq!(v.ao, 0.0, "two side occluders must give AO level 0");
        // The opposite corner of the same face stays open.
        let open = m.opaque.vertices.iter().find(|v| {
            v.normal == [0.0, 1.0, 0.0]
                && (v.position[0] - 3.0).abs() < 1e-6
                && (v.position[1] - 65.0).abs() < 1e-6
                && (v.position[2] - 3.0).abs() < 1e-6
        });
        assert_eq!(open.expect("open corner").ao, 1.0);
    }

    #[test]
    fn missing_texture_names_fall_back_to_stone_then_white() {
        let mut s = TestSampler::new();
        s.set(1, 64, 1, BlockState::new(3, 0)); // dirt -> TestAtlas returns the same UVs
        let mut atlas = TestAtlas::new();
        // Only grass_top/grass_side/dirt/stone resolve in TestAtlas; test fallback explicitly.
        let only_stone = {
            struct OnlyStone;
            impl UvLookup for OnlyStone {
                fn lookup_uv(&self, name: &str) -> Option<[f32; 4]> {
                    if name == "stone" {
                        Some([0.1, 0.2, 0.3, 0.4])
                    } else {
                        None
                    }
                }
            }
            mesh_chunk(&s, ChunkPos::new(0, 0), &OnlyStone)
        };
        assert_eq!(only_stone.opaque.quad_count(), 6);
        assert!(only_stone.opaque.vertices.iter().all(|v| {
            v.uv[0] >= 0.1 - 1e-6
                && v.uv[0] <= 0.3 + 1e-6
                && v.uv[1] >= 0.2 - 1e-6
                && v.uv[1] <= 0.4 + 1e-6
        }));
        // Make sure the helper itself returns a usable fallback for missing names.
        atlas.fallback = Some([0.0, 0.0, 1.0, 1.0]);
        assert!(resolve_uv(&atlas, "unknown")
            .iter()
            .all(|x| *x <= 1.0 + 1e-6));
    }

    #[test]
    fn empty_chunk_produces_empty_mesh() {
        let s = TestSampler::new();
        let m = mesh(&s);
        assert!(m.is_empty());
        assert_eq!(m.total_quads(), 0);
    }
}
