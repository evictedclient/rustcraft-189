//! wgpu 0.19 rendering backend for RustCraft 1.8.9.
//!
//! [`GpuRenderer`] owns the GPU pipelines and resources for the block atlas,
//! chunk meshes, sky, selection outline, entity debug lines and the 2D UI pass.
//! It does not own the `wgpu::Device` or `wgpu::Queue`; pass them to the methods
//! that need them. For a winit window, [`WindowGpu`] creates the surface,
//! device and queue and frames the swapchain for you.
//!
//! Typical client loop:
//!
//! ```no_run
//! use std::sync::Arc;
//! use rc_render::{BlockAtlas, Camera, FrameScene, GpuRenderer, WindowGpu};
//!
//! # fn demo(window: Arc<winit::window::Window>, atlas: &BlockAtlas) -> anyhow::Result<()> {
//! let mut gpu = WindowGpu::new(window, 1280, 720)?;
//! let mut renderer = gpu.create_renderer(atlas);
//! let mut ui = renderer.make_ui(1280.0, 720.0);
//! ui.push_text(20.0, 20.0, "RustCraft 1.8.9", [1.0; 4], 1.0, true);
//! let scene = FrameScene::new(Camera::new(glam::Vec3::new(8.0, 80.0, 8.0), 0.0, 20.0, 16.0 / 9.0));
//! let stats = gpu.render(&mut renderer, &scene, Some(&ui), None);
//! # let _ = stats;
//! # Ok(())
//! # }
//! ```

use crate::atlas::BlockAtlas;
use crate::mesher::{BlockVertex, ChunkMesh, MeshBuffers};
use crate::scene::{
    daylight_factor, sun_direction, Camera, EntityBox, FrameScene, Frustum, RendererStats,
    TICKS_PER_DAY,
};
use crate::ui::{FontMetrics, UiDrawList, UiVertex};
use bytemuck::{Pod, Zeroable};
use glam::{Mat4, Vec3};
use rc_core::{BlockPos, ChunkPos};
use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::Arc;
use wgpu::util::DeviceExt;

/// Depth buffer format used by the world pass.
pub const DEPTH_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
/// Height of one chunk column in blocks.
pub const CHUNK_HEIGHT: f32 = 256.0;
/// Size of one chunk in blocks along X and Z.
pub const CHUNK_SIZE: f32 = 16.0;

const DEFAULT_NEAR_COLOR: [f32; 3] = [0.015, 0.02, 0.05];
const DEFAULT_DAY_TOP: [f32; 3] = [0.30, 0.52, 0.95];
const OUTLINE_COLOR: [f32; 4] = [0.0, 0.0, 0.0, 0.85];
const OUTLINE_EPSILON: f32 = 0.002;

/// Camera uniform shared by the sky, chunk and line pipelines (`224` bytes).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct CameraUniform {
    /// World-to-clip matrix (column-major, wgpu depth `0..=1`).
    pub view_proj: [[f32; 4]; 4],
    /// Inverse of `view_proj`, used by the sky shader to rebuild view rays.
    pub inv_view_proj: [[f32; 4]; 4],
    /// `xyz` = eye position, `w` = daylight factor `0..=1`.
    pub camera_pos: [f32; 4],
    /// `rgb` = fog colour, `w` = distance where fog starts.
    pub fog_color: [f32; 4],
    /// `x` = distance where fog is opaque, `y` = time of day, `z` = 1, `w` = 0.
    pub fog_params: [f32; 4],
    /// `xyz` = unit sun direction, `w` = 1.
    pub sun_dir: [f32; 4],
    /// `rgb` = zenith colour, `w` = 1.
    pub sky_top: [f32; 4],
    /// `rgb` = horizon colour, `w` = 1.
    pub sky_horizon: [f32; 4],
}

impl CameraUniform {
    /// Build the per-frame camera uniform from a scene.
    ///
    /// Fog ends at the render distance (clamped to the camera far plane) and
    /// starts at 65% of that distance. Sky colours follow the day/night cycle.
    pub fn from_scene(
        camera: &Camera,
        time_ticks: u64,
        render_distance: u8,
        fog_color: [f32; 3],
    ) -> Self {
        let far = camera.far.max(32.0);
        let view_proj = camera.view_projection_with_far(far);
        let inv_view_proj = view_proj.inverse();
        let daylight = daylight_factor(time_ticks);
        let (sky_top, sky_horizon) = sky_colors(daylight, fog_color);
        let fog_end = ((render_distance.max(1) as f32) * CHUNK_SIZE)
            .min(far)
            .max(CHUNK_SIZE);
        let fog_start = fog_end * 0.65;
        let sun = sun_direction(time_ticks);
        Self {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            camera_pos: [
                camera.position.x,
                camera.position.y,
                camera.position.z,
                daylight,
            ],
            fog_color: [fog_color[0], fog_color[1], fog_color[2], fog_start],
            fog_params: [fog_end, (time_ticks % TICKS_PER_DAY) as f32, 1.0, 0.0],
            sun_dir: [sun.x, sun.y, sun.z, 1.0],
            sky_top: [sky_top[0], sky_top[1], sky_top[2], 1.0],
            sky_horizon: [sky_horizon[0], sky_horizon[1], sky_horizon[2], 1.0],
        }
    }

    /// View-projection matrix as a `glam::Mat4`.
    pub fn view_projection(&self) -> Mat4 {
        Mat4::from_cols_array_2d(&self.view_proj)
    }
}

/// Zenith and horizon colours for a daylight factor and fog colour.
pub fn sky_colors(daylight: f32, fog_color: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let d = daylight.clamp(0.0, 1.0);
    let top = [
        DEFAULT_NEAR_COLOR[0] + (DEFAULT_DAY_TOP[0] - DEFAULT_NEAR_COLOR[0]) * d,
        DEFAULT_NEAR_COLOR[1] + (DEFAULT_DAY_TOP[1] - DEFAULT_NEAR_COLOR[1]) * d,
        DEFAULT_NEAR_COLOR[2] + (DEFAULT_DAY_TOP[2] - DEFAULT_NEAR_COLOR[2]) * d,
    ];
    let dim = 0.15 + 0.85 * d;
    let horizon = [fog_color[0] * dim, fog_color[1] * dim, fog_color[2] * dim];
    (top, horizon)
}

/// Per-chunk uniform holding the chunk origin added to local vertex positions.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
struct ChunkOriginUniform {
    origin: [f32; 4],
}

/// UI uniform: physical target size and virtual canvas size in pixels.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct UiUniform {
    pub screen_size: [f32; 2],
    pub virtual_size: [f32; 2],
}

/// Coloured line vertex for selection outlines and entity debug boxes.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct LineVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
}

impl LineVertex {
    const ATTRS: [wgpu::VertexAttribute; 2] =
        wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4];

    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &Self::ATTRS,
        }
    }
}

/// Triangle counts per chunk render layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayerStats {
    pub opaque_triangles: u64,
    pub cutout_triangles: u64,
    pub translucent_triangles: u64,
}

impl LayerStats {
    pub fn total(&self) -> u64 {
        self.opaque_triangles + self.cutout_triangles + self.translucent_triangles
    }
}

/// Triangles that a [`ChunkMesh`] contributes to each render layer.
pub fn layer_stats(mesh: &ChunkMesh) -> LayerStats {
    LayerStats {
        opaque_triangles: (mesh.opaque.indices.len() / 3) as u64,
        cutout_triangles: (mesh.cutout.indices.len() / 3) as u64,
        translucent_triangles: (mesh.translucent.indices.len() / 3) as u64,
    }
}

/// World-space origin of a chunk column's local vertex coordinates.
pub fn chunk_origin(pos: ChunkPos) -> [f32; 4] {
    [
        pos.x as f32 * CHUNK_SIZE,
        0.0,
        pos.z as f32 * CHUNK_SIZE,
        1.0,
    ]
}

/// Conservative world-space bounds of one chunk column.
pub fn chunk_aabb(pos: ChunkPos) -> (Vec3, Vec3) {
    let x = pos.x as f32 * CHUNK_SIZE;
    let z = pos.z as f32 * CHUNK_SIZE;
    (
        Vec3::new(x, 0.0, z),
        Vec3::new(x + CHUNK_SIZE, CHUNK_HEIGHT, z + CHUNK_SIZE),
    )
}

/// Selection outline for one block: 12 edges (24 line vertices).
pub fn outline_vertices(pos: BlockPos) -> Vec<LineVertex> {
    let min = [
        pos.x as f32 - OUTLINE_EPSILON,
        pos.y as f32 - OUTLINE_EPSILON,
        pos.z as f32 - OUTLINE_EPSILON,
    ];
    let max = [
        pos.x as f32 + 1.0 + OUTLINE_EPSILON,
        pos.y as f32 + 1.0 + OUTLINE_EPSILON,
        pos.z as f32 + 1.0 + OUTLINE_EPSILON,
    ];
    let mut out = Vec::with_capacity(24);
    push_box_edges(&mut out, min, max, OUTLINE_COLOR);
    out
}

/// Line boxes for entity/debug volumes: 12 edges (24 vertices) per box.
pub fn entity_box_vertices(entities: &[EntityBox]) -> Vec<LineVertex> {
    let mut out = Vec::with_capacity(entities.len() * 24);
    for entity in entities {
        push_box_edges(
            &mut out,
            entity.min.to_array(),
            entity.max.to_array(),
            entity.color,
        );
    }
    out
}

fn push_edge(out: &mut Vec<LineVertex>, a: [f32; 3], b: [f32; 3], color: [f32; 4]) {
    out.push(LineVertex { position: a, color });
    out.push(LineVertex { position: b, color });
}

fn push_box_edges(out: &mut Vec<LineVertex>, min: [f32; 3], max: [f32; 3], color: [f32; 4]) {
    let corners = [
        [min[0], min[1], min[2]],
        [max[0], min[1], min[2]],
        [max[0], min[1], max[2]],
        [min[0], min[1], max[2]],
        [min[0], max[1], min[2]],
        [max[0], max[1], min[2]],
        [max[0], max[1], max[2]],
        [min[0], max[1], max[2]],
    ];
    const EDGES: [(usize, usize); 12] = [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ];
    for (a, b) in EDGES {
        push_edge(out, corners[a], corners[b], color);
    }
}

/// Convert a clip rectangle in virtual pixels into a physical scissor rect
/// `[x, y, width, height]`. Returns `None` when the clip is empty or off-screen.
pub fn scissor_rect(
    clip: [f32; 4],
    virtual_size: [f32; 2],
    screen_size: [u32; 2],
) -> Option<[u32; 4]> {
    let vw = virtual_size[0].max(1.0);
    let vh = virtual_size[1].max(1.0);
    let (sw, sh) = (screen_size[0], screen_size[1]);
    if sw == 0 || sh == 0 {
        return None;
    }
    let x0 = clip[0].clamp(0.0, vw);
    let y0 = clip[1].clamp(0.0, vh);
    let x1 = (clip[0] + clip[2]).clamp(0.0, vw);
    let y1 = (clip[1] + clip[3]).clamp(0.0, vh);
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let sx = sw as f32 / vw;
    let sy = sh as f32 / vh;
    let px0 = ((x0 * sx).floor().max(0.0) as u32).min(sw);
    let py0 = ((y0 * sy).floor().max(0.0) as u32).min(sh);
    let px1 = (((x1 * sx).ceil()).max(0.0) as u32).min(sw);
    let py1 = (((y1 * sy).ceil()).max(0.0) as u32).min(sh);
    if px1 <= px0 || py1 <= py0 {
        return None;
    }
    Some([px0, py0, px1 - px0, py1 - py0])
}

struct GpuMesh {
    vertex_buffer: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    index_count: u32,
    triangle_count: u64,
}

struct GpuChunk {
    pos: ChunkPos,
    origin_bind_group: wgpu::BindGroup,
    _origin_buffer: wgpu::Buffer,
    opaque: Option<GpuMesh>,
    cutout: Option<GpuMesh>,
    translucent: Option<GpuMesh>,
}

struct Pipelines {
    sky: wgpu::RenderPipeline,
    opaque: wgpu::RenderPipeline,
    cutout: wgpu::RenderPipeline,
    translucent: wgpu::RenderPipeline,
    line: wgpu::RenderPipeline,
    ui: wgpu::RenderPipeline,
}

/// GPU resources and pipelines for one surface format.
///
/// The renderer keeps a copy of the [`BlockAtlas`] so `make_ui`, `atlas_uv`
/// and similar helpers work without re-reading the resource pack.
pub struct GpuRenderer {
    format: wgpu::TextureFormat,
    width: u32,
    height: u32,
    atlas: BlockAtlas,
    _atlas_texture: wgpu::Texture,
    atlas_view: wgpu::TextureView,
    atlas_sampler: wgpu::Sampler,
    camera_buffer: wgpu::Buffer,
    chunk_bgl: wgpu::BindGroupLayout,
    origin_bgl: wgpu::BindGroupLayout,
    ui_bgl: wgpu::BindGroupLayout,
    chunk_bind_group: wgpu::BindGroup,
    pipelines: Pipelines,
    depth_view: wgpu::TextureView,
    chunks: HashMap<ChunkPos, GpuChunk>,
    last_stats: RendererStats,
}

impl GpuRenderer {
    /// Create pipelines and GPU resources for a target with `format` and size.
    ///
    /// Use an sRGB format (for example `Rgba8UnormSrgb` or `Bgra8UnormSrgb`)
    /// so atlas textures and linear UI vertex colours blend correctly.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        width: u32,
        height: u32,
        atlas: &BlockAtlas,
    ) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        let (atlas_texture, atlas_view, atlas_sampler) =
            create_atlas_resources(device, queue, atlas);

        let chunk_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rc-chunk-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<CameraUniform>() as u64,
                        ),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let origin_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rc-chunk-origin-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(
                        std::mem::size_of::<ChunkOriginUniform>() as u64,
                    ),
                },
                count: None,
            }],
        });

        let ui_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rc-ui-bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: wgpu::BufferSize::new(
                            std::mem::size_of::<UiUniform>() as u64
                        ),
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let camera_uniform = CameraUniform::zeroed();
        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rc-camera-uniform"),
            contents: bytemuck::bytes_of(&camera_uniform),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let chunk_bind_group = create_chunk_bind_group(
            device,
            &chunk_bgl,
            &camera_buffer,
            &atlas_view,
            &atlas_sampler,
        );

        let world_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rc-world-shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("world.wgsl"))),
        });
        let ui_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rc-ui-shader"),
            source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(include_str!("ui.wgsl"))),
        });

        let sky_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rc-sky-layout"),
            bind_group_layouts: &[&chunk_bgl],
            push_constant_ranges: &[],
        });
        let chunk_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rc-chunk-layout"),
            bind_group_layouts: &[&chunk_bgl, &origin_bgl],
            push_constant_ranges: &[],
        });
        let ui_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rc-ui-layout"),
            bind_group_layouts: &[&ui_bgl],
            push_constant_ranges: &[],
        });

        let sky = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rc-sky-pipeline"),
            layout: Some(&sky_layout),
            vertex: wgpu::VertexState {
                module: &world_shader,
                entry_point: "vs_sky",
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::Always,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &world_shader,
                entry_point: "fs_sky",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
        });

        let opaque = build_chunk_pipeline(
            device,
            &chunk_layout,
            &world_shader,
            format,
            ChunkPipelineOptions {
                label: "rc-chunk-opaque-pipeline",
                fragment_entry: "fs_opaque",
                cull_mode: Some(wgpu::Face::Back),
                depth_write: true,
                depth_compare: wgpu::CompareFunction::Less,
                blend: None,
            },
        );
        let cutout = build_chunk_pipeline(
            device,
            &chunk_layout,
            &world_shader,
            format,
            ChunkPipelineOptions {
                label: "rc-chunk-cutout-pipeline",
                fragment_entry: "fs_cutout",
                cull_mode: None,
                depth_write: true,
                depth_compare: wgpu::CompareFunction::Less,
                blend: None,
            },
        );
        let translucent = build_chunk_pipeline(
            device,
            &chunk_layout,
            &world_shader,
            format,
            ChunkPipelineOptions {
                label: "rc-chunk-translucent-pipeline",
                fragment_entry: "fs_translucent",
                cull_mode: None,
                depth_write: false,
                depth_compare: wgpu::CompareFunction::Less,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            },
        );

        let line = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rc-line-pipeline"),
            layout: Some(&sky_layout),
            vertex: wgpu::VertexState {
                module: &world_shader,
                entry_point: "vs_line",
                buffers: &[LineVertex::layout()],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH_FORMAT,
                depth_write_enabled: false,
                depth_compare: wgpu::CompareFunction::LessEqual,
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &world_shader,
                entry_point: "fs_line",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
        });

        let ui = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rc-ui-pipeline"),
            layout: Some(&ui_layout),
            vertex: wgpu::VertexState {
                module: &ui_shader,
                entry_point: "vs_ui",
                buffers: &[UiVertex::layout()],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &ui_shader,
                entry_point: "fs_ui",
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview: None,
        });

        let depth_view = create_depth_view(device, width, height);

        Self {
            format,
            width,
            height,
            atlas: atlas.clone(),
            _atlas_texture: atlas_texture,
            atlas_view,
            atlas_sampler,
            camera_buffer,
            chunk_bgl,
            origin_bgl,
            ui_bgl,
            chunk_bind_group,
            pipelines: Pipelines {
                sky,
                opaque,
                cutout,
                translucent,
                line,
                ui,
            },
            depth_view,
            chunks: HashMap::new(),
            last_stats: RendererStats::default(),
        }
    }

    /// Target format this renderer was built for.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// Target size in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// Resize the depth buffer after the surface is resized.
    pub fn resize(&mut self, device: &wgpu::Device, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if width == self.width && height == self.height {
            return;
        }
        self.width = width;
        self.height = height;
        self.depth_view = create_depth_view(device, width, height);
    }

    /// Replace the atlas texture (for example after a resource-pack reload).
    pub fn set_atlas(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, atlas: &BlockAtlas) {
        let (texture, view, sampler) = create_atlas_resources(device, queue, atlas);
        self.atlas = atlas.clone();
        self._atlas_texture = texture;
        self.atlas_view = view;
        self.atlas_sampler = sampler;
        self.chunk_bind_group = create_chunk_bind_group(
            device,
            &self.chunk_bgl,
            &self.camera_buffer,
            &self.atlas_view,
            &self.atlas_sampler,
        );
    }

    /// Upload (or replace) the mesh for one chunk column.
    ///
    /// Vertex positions are chunk-local as produced by
    /// [`crate::mesher::mesh_chunk`]; the shader adds [`chunk_origin`].
    pub fn upload_chunk(&mut self, device: &wgpu::Device, pos: ChunkPos, mesh: &ChunkMesh) {
        let origin = ChunkOriginUniform {
            origin: chunk_origin(pos),
        };
        let origin_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rc-chunk-origin"),
            contents: bytemuck::bytes_of(&origin),
            usage: wgpu::BufferUsages::UNIFORM,
        });
        let origin_bind_group = create_origin_bind_group(device, &self.origin_bgl, &origin_buffer);
        let opaque = upload_mesh(device, "opaque", &mesh.opaque);
        let cutout = upload_mesh(device, "cutout", &mesh.cutout);
        let translucent = upload_mesh(device, "translucent", &mesh.translucent);
        if opaque.is_none() && cutout.is_none() && translucent.is_none() {
            self.chunks.remove(&pos);
            return;
        }
        self.chunks.insert(
            pos,
            GpuChunk {
                pos,
                origin_bind_group,
                _origin_buffer: origin_buffer,
                opaque,
                cutout,
                translucent,
            },
        );
    }

    /// Remove one uploaded chunk. Returns `true` when a chunk was removed.
    pub fn remove_chunk(&mut self, pos: ChunkPos) -> bool {
        self.chunks.remove(&pos).is_some()
    }

    /// Remove every uploaded chunk.
    pub fn clear_chunks(&mut self) {
        self.chunks.clear();
    }

    /// Number of chunks currently uploaded to the GPU.
    pub fn chunk_count(&self) -> usize {
        self.chunks.len()
    }

    /// Whether a chunk is currently uploaded.
    pub fn has_chunk(&self, pos: ChunkPos) -> bool {
        self.chunks.contains_key(&pos)
    }

    /// Positions of all uploaded chunks.
    pub fn chunk_positions(&self) -> Vec<ChunkPos> {
        self.chunks.keys().copied().collect()
    }

    /// UV rectangle of a texture name in the block atlas.
    pub fn atlas_uv(&self, name: &str) -> Option<[f32; 4]> {
        self.atlas.uv(name)
    }

    /// UV rectangle of the generated opaque white tile.
    pub fn white_uv(&self) -> [f32; 4] {
        self.atlas.white_uv()
    }

    /// Font metrics for drawing text with [`UiDrawList`].
    pub fn font_metrics(&self) -> FontMetrics {
        self.atlas.font_metrics()
    }

    /// New UI draw list sized in virtual pixels with the atlas font and white UV.
    pub fn make_ui(&self, width: f32, height: f32) -> UiDrawList {
        UiDrawList::with_font(
            width,
            height,
            self.atlas.font_metrics(),
            self.atlas.white_uv(),
        )
    }

    /// Alias for [`GpuRenderer::make_ui`].
    pub fn ui_draw_list(&self, width: f32, height: f32) -> UiDrawList {
        self.make_ui(width, height)
    }

    /// Counters from the last rendered frame.
    pub fn stats(&self) -> RendererStats {
        self.last_stats
    }

    /// Record the full frame into `encoder`: sky, chunks, outline/lines, then UI.
    ///
    /// `clip` is an optional `[x, y, width, height]` rectangle in the UI draw
    /// list's virtual pixels; UI draws are scissored to it.
    #[allow(clippy::too_many_arguments)]
    pub fn render_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        scene: &FrameScene<'_>,
        ui: Option<&UiDrawList>,
        clip: Option<[f32; 4]>,
    ) -> RendererStats {
        let camera_uniform = CameraUniform::from_scene(
            &scene.camera,
            scene.time_ticks,
            scene.render_distance,
            scene.fog_color,
        );
        queue.write_buffer(&self.camera_buffer, 0, bytemuck::bytes_of(&camera_uniform));

        let view_proj = camera_uniform.view_projection();
        let frustum = Frustum::from_view_projection(&view_proj);
        let eye = scene.camera.position;

        let mut stats = RendererStats {
            chunks_total: self.chunks.len() as u32,
            ..RendererStats::default()
        };

        let visible: Vec<(&GpuChunk, f32)> = self
            .chunks
            .values()
            .filter(|chunk| {
                let (min, max) = chunk_aabb(chunk.pos);
                frustum.intersects_aabb(min, max)
            })
            .map(|chunk| {
                let centre = Vec3::new(
                    chunk.pos.x as f32 * CHUNK_SIZE + CHUNK_SIZE * 0.5,
                    CHUNK_HEIGHT * 0.5,
                    chunk.pos.z as f32 * CHUNK_SIZE + CHUNK_SIZE * 0.5,
                );
                (chunk, centre.distance_squared(eye))
            })
            .collect();

        let mut translucent: Vec<(&GpuChunk, f32)> = visible
            .iter()
            .filter(|(chunk, _)| chunk.translucent.is_some())
            .map(|(chunk, dist)| (*chunk, *dist))
            .collect();
        translucent.sort_by(|a, b| b.1.total_cmp(&a.1));

        let mut line_vertices: Vec<LineVertex> = Vec::new();
        if let Some((pos, _face)) = scene.outline {
            line_vertices.extend(outline_vertices(pos));
        }
        line_vertices.extend(entity_box_vertices(scene.entities));
        let line_buffer = if line_vertices.is_empty() {
            None
        } else {
            Some(
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("rc-line-vertices"),
                    contents: bytemuck::cast_slice(&line_vertices),
                    usage: wgpu::BufferUsages::VERTEX,
                }),
            )
        };

        let clear = if scene.render_sky {
            wgpu::Color {
                r: camera_uniform.sky_horizon[0] as f64,
                g: camera_uniform.sky_horizon[1] as f64,
                b: camera_uniform.sky_horizon[2] as f64,
                a: 1.0,
            }
        } else {
            wgpu::Color {
                r: scene.fog_color[0] as f64,
                g: scene.fog_color[1] as f64,
                b: scene.fog_color[2] as f64,
                a: 1.0,
            }
        };

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("rc-world-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(clear),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations {
                        load: wgpu::LoadOp::Clear(1.0),
                        store: wgpu::StoreOp::Store,
                    }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
            });

            pass.set_bind_group(0, &self.chunk_bind_group, &[]);

            if scene.render_sky {
                pass.set_pipeline(&self.pipelines.sky);
                pass.draw(0..3, 0..1);
                stats.draw_calls += 1;
                stats.triangles += 1;
            }

            if !visible.is_empty() {
                pass.set_pipeline(&self.pipelines.opaque);
                for (chunk, _) in &visible {
                    if let Some(mesh) = &chunk.opaque {
                        pass.set_bind_group(1, &chunk.origin_bind_group, &[]);
                        pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                        pass.set_index_buffer(
                            mesh.index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                        stats.draw_calls += 1;
                        stats.triangles += mesh.triangle_count;
                    }
                }
                pass.set_pipeline(&self.pipelines.cutout);
                for (chunk, _) in &visible {
                    if let Some(mesh) = &chunk.cutout {
                        pass.set_bind_group(1, &chunk.origin_bind_group, &[]);
                        pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                        pass.set_index_buffer(
                            mesh.index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                        stats.draw_calls += 1;
                        stats.triangles += mesh.triangle_count;
                    }
                }
                pass.set_pipeline(&self.pipelines.translucent);
                for (chunk, _) in &translucent {
                    if let Some(mesh) = &chunk.translucent {
                        pass.set_bind_group(1, &chunk.origin_bind_group, &[]);
                        pass.set_vertex_buffer(0, mesh.vertex_buffer.slice(..));
                        pass.set_index_buffer(
                            mesh.index_buffer.slice(..),
                            wgpu::IndexFormat::Uint32,
                        );
                        pass.draw_indexed(0..mesh.index_count, 0, 0..1);
                        stats.draw_calls += 1;
                        stats.triangles += mesh.triangle_count;
                    }
                }
                stats.chunks_drawn = visible.len() as u32;
            }

            if let Some(buffer) = &line_buffer {
                pass.set_pipeline(&self.pipelines.line);
                pass.set_vertex_buffer(0, buffer.slice(..));
                pass.draw(0..line_vertices.len() as u32, 0..1);
                stats.draw_calls += 1;
            }
        }

        if let Some(ui) = ui {
            if !ui.is_empty() {
                let virtual_size = ui.virtual_size();
                let screen_size = [self.width, self.height];
                let scissor = match clip {
                    Some(rect) => scissor_rect(rect, virtual_size, screen_size),
                    None => None,
                };
                let clipped_out = clip.is_some() && scissor.is_none();
                if !clipped_out {
                    let ui_uniform = UiUniform {
                        screen_size: [self.width as f32, self.height as f32],
                        virtual_size,
                    };
                    let ui_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("rc-ui-uniform"),
                        contents: bytemuck::bytes_of(&ui_uniform),
                        usage: wgpu::BufferUsages::UNIFORM,
                    });
                    let ui_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: Some("rc-ui-bind-group"),
                        layout: &self.ui_bgl,
                        entries: &[
                            wgpu::BindGroupEntry {
                                binding: 0,
                                resource: ui_buffer.as_entire_binding(),
                            },
                            wgpu::BindGroupEntry {
                                binding: 1,
                                resource: wgpu::BindingResource::TextureView(&self.atlas_view),
                            },
                            wgpu::BindGroupEntry {
                                binding: 2,
                                resource: wgpu::BindingResource::Sampler(&self.atlas_sampler),
                            },
                        ],
                    });
                    let ui_vertex_buffer =
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("rc-ui-vertices"),
                            contents: bytemuck::cast_slice(ui.vertices()),
                            usage: wgpu::BufferUsages::VERTEX,
                        });
                    let ui_index_buffer =
                        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                            label: Some("rc-ui-indices"),
                            contents: bytemuck::cast_slice(ui.indices()),
                            usage: wgpu::BufferUsages::INDEX,
                        });

                    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        label: Some("rc-ui-pass"),
                        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                            view: target,
                            resolve_target: None,
                            ops: wgpu::Operations {
                                load: wgpu::LoadOp::Load,
                                store: wgpu::StoreOp::Store,
                            },
                        })],
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    pass.set_pipeline(&self.pipelines.ui);
                    pass.set_bind_group(0, &ui_bind_group, &[]);
                    pass.set_vertex_buffer(0, ui_vertex_buffer.slice(..));
                    pass.set_index_buffer(ui_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    if let Some([x, y, w, h]) = scissor {
                        pass.set_scissor_rect(x, y, w, h);
                    }
                    pass.draw_indexed(0..ui.indices().len() as u32, 0, 0..1);
                    stats.draw_calls += 1;
                    stats.triangles += (ui.indices().len() / 3) as u64;
                }
            }
        }

        self.last_stats = stats;
        stats
    }

    /// Render one frame into an acquired swapchain texture and present it.
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        frame: wgpu::SurfaceTexture,
        scene: &FrameScene<'_>,
        ui: Option<&UiDrawList>,
        clip: Option<[f32; 4]>,
    ) -> RendererStats {
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rc-frame-encoder"),
        });
        let stats = self.render_frame(device, queue, &mut encoder, &view, scene, ui, clip);
        queue.submit(std::iter::once(encoder.finish()));
        frame.present();
        stats
    }
}

fn upload_mesh(device: &wgpu::Device, label: &str, buffers: &MeshBuffers) -> Option<GpuMesh> {
    if buffers.indices.is_empty() || buffers.vertices.is_empty() {
        return None;
    }
    let vertex_label = format!("rc-{label}-vertices");
    let index_label = format!("rc-{label}-indices");
    let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(&vertex_label),
        contents: bytemuck::cast_slice(&buffers.vertices),
        usage: wgpu::BufferUsages::VERTEX,
    });
    let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(&index_label),
        contents: bytemuck::cast_slice(&buffers.indices),
        usage: wgpu::BufferUsages::INDEX,
    });
    Some(GpuMesh {
        vertex_buffer,
        index_buffer,
        index_count: buffers.indices.len() as u32,
        triangle_count: (buffers.indices.len() / 3) as u64,
    })
}

struct ChunkPipelineOptions<'a> {
    label: &'a str,
    fragment_entry: &'a str,
    cull_mode: Option<wgpu::Face>,
    depth_write: bool,
    depth_compare: wgpu::CompareFunction,
    blend: Option<wgpu::BlendState>,
}

fn build_chunk_pipeline(
    device: &wgpu::Device,
    layout: &wgpu::PipelineLayout,
    shader: &wgpu::ShaderModule,
    format: wgpu::TextureFormat,
    options: ChunkPipelineOptions<'_>,
) -> wgpu::RenderPipeline {
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(options.label),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: shader,
            entry_point: "vs_chunk",
            buffers: &[BlockVertex::layout()],
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: options.cull_mode,
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: DEPTH_FORMAT,
            depth_write_enabled: options.depth_write,
            depth_compare: options.depth_compare,
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: shader,
            entry_point: options.fragment_entry,
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: options.blend,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview: None,
    })
}

fn create_depth_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rc-depth-texture"),
        size: wgpu::Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: DEPTH_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

fn create_atlas_resources(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    atlas: &BlockAtlas,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
    let image = atlas.image();
    let (width, height) = image.dimensions();
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rc-atlas-texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::ImageCopyTexture {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        image.as_raw().as_slice(),
        wgpu::ImageDataLayout {
            offset: 0,
            bytes_per_row: Some(4 * width),
            rows_per_image: Some(height),
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("rc-atlas-sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Nearest,
        mipmap_filter: wgpu::FilterMode::Nearest,
        ..Default::default()
    });
    (texture, view, sampler)
}

fn create_chunk_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    camera_buffer: &wgpu::Buffer,
    atlas_view: &wgpu::TextureView,
    atlas_sampler: &wgpu::Sampler,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rc-chunk-bind-group"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: camera_buffer.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::TextureView(atlas_view),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: wgpu::BindingResource::Sampler(atlas_sampler),
            },
        ],
    })
}

fn create_origin_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    origin_buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("rc-chunk-origin-bind-group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: origin_buffer.as_entire_binding(),
        }],
    })
}

/// Window, surface, device and queue for a winit application.
///
/// Create it once with an `Arc<winit::window::Window>`, build a
/// [`GpuRenderer`] with [`WindowGpu::create_renderer`], then call
/// [`WindowGpu::render`] each frame. Call [`WindowGpu::resize`] (and
/// `renderer.resize`) when the window size changes.
pub struct WindowGpu {
    pub window: Arc<winit::window::Window>,
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
}

impl WindowGpu {
    /// Create a surface and request a high-performance GPU adapter.
    ///
    /// The surface prefers an sRGB swapchain format so atlas textures and UI
    /// colours blend in linear space.
    pub fn new(
        window: Arc<winit::window::Window>,
        width: u32,
        height: u32,
    ) -> anyhow::Result<Self> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: Some(&surface),
            force_fallback_adapter: false,
        }))
        .ok_or_else(|| anyhow::anyhow!("no suitable GPU adapter for the window surface"))?;
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("rustcraft-device"),
                required_features: wgpu::Features::empty(),
                required_limits: wgpu::Limits::default(),
            },
            None,
        ))
        .map_err(|err| anyhow::anyhow!("failed to create GPU device: {err}"))?;
        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|format| format.is_srgb())
            .unwrap_or_else(|| caps.formats[0]);
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps
                .alpha_modes
                .first()
                .copied()
                .unwrap_or(wgpu::CompositeAlphaMode::Auto),
            desired_maximum_frame_latency: 2,
            view_formats: Vec::new(),
        };
        surface.configure(&device, &config);
        Ok(Self {
            window,
            surface,
            device,
            queue,
            config,
        })
    }

    /// Swapchain format chosen for this window.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.config.format
    }

    /// Current surface size in physical pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    /// Reconfigure the swapchain for a new window size (zero sizes are ignored).
    pub fn resize(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        if width == self.config.width && height == self.config.height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.surface.configure(&self.device, &self.config);
    }

    /// Build a [`GpuRenderer`] for this window's surface format and size.
    pub fn create_renderer(&self, atlas: &BlockAtlas) -> GpuRenderer {
        GpuRenderer::new(
            &self.device,
            &self.queue,
            self.config.format,
            self.config.width,
            self.config.height,
            atlas,
        )
    }

    /// Acquire the next swapchain frame and render the scene and UI into it.
    ///
    /// Lost or outdated surfaces are reconfigured and the call returns empty
    /// stats for that frame. Call [`GpuRenderer::resize`] as well when the
    /// window size changed.
    pub fn render(
        &mut self,
        renderer: &mut GpuRenderer,
        scene: &FrameScene<'_>,
        ui: Option<&UiDrawList>,
        clip: Option<[f32; 4]>,
    ) -> RendererStats {
        match self.surface.get_current_texture() {
            Ok(frame) => renderer.render(&self.device, &self.queue, frame, scene, ui, clip),
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                RendererStats::default()
            }
            Err(err) => {
                tracing::warn!("surface error: {err}");
                RendererStats::default()
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::WHITE;
    use glam::Vec3;
    use image::{Rgba, RgbaImage};
    use rc_core::Direction;

    fn synthetic_atlas() -> BlockAtlas {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("pack");
        std::fs::create_dir_all(root.join("assets/minecraft/textures/blocks")).unwrap();
        std::fs::create_dir_all(root.join("assets/minecraft/textures/font")).unwrap();
        RgbaImage::from_pixel(16, 16, Rgba([120, 130, 140, 255]))
            .save(root.join("assets/minecraft/textures/blocks/stone.png"))
            .unwrap();
        RgbaImage::from_pixel(128, 128, Rgba([255, 255, 255, 255]))
            .save(root.join("assets/minecraft/textures/font/ascii.png"))
            .unwrap();
        let pack = rc_resources::ResourcePack::open(&root).unwrap();
        BlockAtlas::build(&pack).unwrap()
    }

    #[test]
    fn uniform_layouts_match_shader_sizes() {
        assert_eq!(std::mem::size_of::<CameraUniform>(), 224);
        assert_eq!(std::mem::size_of::<ChunkOriginUniform>(), 16);
        assert_eq!(std::mem::size_of::<UiUniform>(), 16);
        assert_eq!(std::mem::size_of::<LineVertex>(), 28);
        assert_eq!(std::mem::size_of::<BlockVertex>(), 56);
        assert_eq!(std::mem::size_of::<UiVertex>(), 32);
        assert!(bytemuck::bytes_of(&CameraUniform::zeroed()).len() == 224);
        let ui = UiUniform {
            screen_size: [640.0, 360.0],
            virtual_size: [320.0, 180.0],
        };
        let bytes = bytemuck::bytes_of(&ui);
        assert_eq!(&bytes[0..4], &640.0f32.to_ne_bytes());
        assert_eq!(&bytes[8..12], &320.0f32.to_ne_bytes());
    }

    #[test]
    fn camera_uniform_tracks_camera_fog_daylight_and_sky() {
        let cam = Camera::new(Vec3::new(10.0, 70.0, -5.0), 30.0, 15.0, 16.0 / 9.0);
        let noon = CameraUniform::from_scene(&cam, 6000, 8, [0.56, 0.72, 0.96]);
        let midnight = CameraUniform::from_scene(&cam, 18000, 8, [0.56, 0.72, 0.96]);
        let vp = cam.view_projection_with_far(cam.far.max(32.0));
        assert_eq!(noon.view_proj, vp.to_cols_array_2d());
        let eye = [10.0, 70.0, -5.0];
        assert_eq!(&noon.camera_pos[..3], &eye);
        assert!((noon.camera_pos[3] - 1.0).abs() < 1e-6);
        assert!(midnight.camera_pos[3] < 0.01);
        // Fog ends at render distance (8 chunks = 128 blocks), starts at 65%.
        assert!((noon.fog_params[0] - 128.0).abs() < 1e-5);
        assert!((noon.fog_color[3] - 128.0 * 0.65).abs() < 1e-5);
        assert_eq!(&noon.fog_color[..3], &[0.56, 0.72, 0.96]);
        // Sky is brighter at noon than at midnight.
        let noon_lum: f32 = noon.sky_top[..3].iter().sum();
        let night_lum: f32 = midnight.sky_top[..3].iter().sum();
        assert!(noon_lum > night_lum);
        assert!(noon.sky_horizon[0] > midnight.sky_horizon[0]);
        // Smaller render distances shorten the fog.
        let near = CameraUniform::from_scene(&cam, 6000, 2, [0.56, 0.72, 0.96]);
        assert!((near.fog_params[0] - 32.0).abs() < 1e-5);
        // View rays reconstructed from inv_view_proj point back at the camera position.
        let inv = Mat4::from_cols_array_2d(&noon.inv_view_proj);
        let recovered = inv * glam::Vec4::new(0.0, 0.0, 1.0, 1.0);
        let recovered = recovered.truncate() / recovered.w;
        assert!((recovered - Vec3::new(10.0, 70.0, -5.0)).length() > 5.0);
        // Applying view_proj to the eye position lands on the centre of the clip volume.
        let clip = vp * glam::Vec4::new(10.0, 70.0, -5.0, 1.0);
        assert!(clip.x.abs() < 1e-4 && clip.y.abs() < 1e-4);
    }

    #[test]
    fn scissor_rect_maps_virtual_pixels_and_clamps() {
        let v = [320.0, 180.0];
        let s = [640, 360];
        // Full virtual screen scales by 2.
        assert_eq!(
            scissor_rect([0.0, 0.0, 320.0, 180.0], v, s),
            Some([0, 0, 640, 360])
        );
        assert_eq!(
            scissor_rect([10.0, 20.0, 100.0, 50.0], v, s),
            Some([20, 40, 200, 100])
        );
        // Partially off-screen clips are clamped to the canvas.
        assert_eq!(
            scissor_rect([-10.0, -5.0, 30.0, 15.0], v, s),
            Some([0, 0, 40, 20])
        );
        // Clips beyond the right/bottom edge clamp to the screen size.
        let r = scissor_rect([300.0, 170.0, 100.0, 100.0], v, s).unwrap();
        assert_eq!(r, [600, 340, 40, 20]);
        assert!(r[0] + r[2] <= s[0] && r[1] + r[3] <= s[1]);
        // Empty or fully off-screen clips produce no scissor.
        assert_eq!(scissor_rect([50.0, 50.0, 0.0, 10.0], v, s), None);
        assert_eq!(scissor_rect([400.0, 0.0, 10.0, 10.0], v, s), None);
        assert_eq!(scissor_rect([0.0, 0.0, 10.0, 10.0], v, [0, 0]), None);
        // Half-resolution screens scale down.
        assert_eq!(
            scissor_rect([10.0, 20.0, 100.0, 50.0], v, [320, 180]),
            Some([10, 20, 100, 50])
        );
    }

    #[test]
    fn outline_and_entity_boxes_emit_twelve_edges() {
        let outline = outline_vertices(BlockPos::new(4, 65, -7));
        assert_eq!(outline.len(), 24);
        assert_eq!(outline[0].position, [3.998, 64.998, -7.002]);
        assert_eq!(outline[0].color, OUTLINE_COLOR);
        for v in &outline {
            assert!(v.position[0] >= 3.99 && v.position[0] <= 5.01);
            assert!(v.position[1] >= 64.99 && v.position[1] <= 66.01);
            assert!(v.position[2] >= -7.01 && v.position[2] <= -5.99);
        }
        // 12 distinct edges per box.
        for edge in outline.chunks_exact(2) {
            assert_ne!(edge[0].position, edge[1].position);
        }

        let boxes = [
            EntityBox::from_entity(Vec3::new(0.0, 64.0, 0.0), 0.6, 1.8, [1.0, 0.0, 0.0, 1.0]),
            EntityBox::from_bounds(Vec3::ZERO, Vec3::ONE, [0.0, 1.0, 0.0, 1.0]),
        ];
        let lines = entity_box_vertices(&boxes);
        assert_eq!(lines.len(), 48);
        assert_eq!(lines[0].color, [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(lines[24].color, [0.0, 1.0, 0.0, 1.0]);
        assert!(entity_box_vertices(&[]).is_empty());
    }

    #[test]
    fn chunk_origin_bounds_and_layer_stats() {
        assert_eq!(chunk_origin(ChunkPos::new(0, 0)), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(chunk_origin(ChunkPos::new(-2, 3)), [-32.0, 0.0, 48.0, 1.0]);
        let (min, max) = chunk_aabb(ChunkPos::new(-2, 3));
        assert_eq!(min, Vec3::new(-32.0, 0.0, 48.0));
        assert_eq!(max, Vec3::new(-16.0, 256.0, 64.0));

        let mesh = ChunkMesh {
            opaque: MeshBuffers {
                vertices: Vec::new(),
                indices: vec![0, 1, 2, 0, 2, 3, 4, 5, 6],
            },
            cutout: MeshBuffers {
                vertices: Vec::new(),
                indices: vec![0, 1, 2],
            },
            translucent: MeshBuffers {
                vertices: Vec::new(),
                indices: vec![0, 1, 2, 0, 2, 3, 0, 1, 2, 0, 2, 3],
            },
        };
        let stats = layer_stats(&mesh);
        assert_eq!(stats.opaque_triangles, 3);
        assert_eq!(stats.cutout_triangles, 1);
        assert_eq!(stats.translucent_triangles, 4);
        assert_eq!(stats.total(), 8);
        assert_eq!(layer_stats(&ChunkMesh::default()), LayerStats::default());
    }

    fn test_target(
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("rc-test-target"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        (texture, view)
    }

    #[test]
    #[ignore = "requires a GPU adapter; run with cargo test -p rc-render -- --ignored"]
    fn headless_gpu_frame_smoke() {
        let atlas = synthetic_atlas();
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::default());
        let primary = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
        }));
        let adapter = match primary {
            Some(adapter) => adapter,
            None => pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: None,
                force_fallback_adapter: true,
            }))
            .expect("no GPU adapter, even a fallback adapter"),
        };
        let limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
        let (device, queue) = pollster::block_on(adapter.request_device(
            &wgpu::DeviceDescriptor {
                label: Some("rc-test-device"),
                required_features: wgpu::Features::empty(),
                required_limits: limits,
            },
            None,
        ))
        .expect("failed to create test device");

        let format = wgpu::TextureFormat::Rgba8UnormSrgb;
        let (width, height) = (320u32, 180u32);
        let mut renderer = GpuRenderer::new(&device, &queue, format, width, height, &atlas);
        assert_eq!(renderer.format(), format);
        assert_eq!(renderer.size(), (width, height));
        assert!(renderer.atlas_uv("stone").is_some());
        assert_eq!(renderer.white_uv(), atlas.white_uv());

        let stone = renderer.atlas_uv("stone").unwrap();
        let quad = |z: f32, uv: [f32; 4]| BlockVertex {
            position: [0.0, 0.0, z],
            normal: [0.0, 1.0, 0.0],
            uv: [uv[0], uv[1]],
            light: [1.0, 0.0],
            tint: [1.0, 1.0, 1.0],
            ao: 1.0,
        };
        let vertices = vec![
            quad(0.0, stone),
            BlockVertex {
                position: [16.0, 0.0, 0.0],
                uv: [stone[2], stone[1]],
                ..quad(0.0, stone)
            },
            BlockVertex {
                position: [16.0, 0.0, 16.0],
                uv: [stone[2], stone[3]],
                ..quad(0.0, stone)
            },
            BlockVertex {
                position: [0.0, 0.0, 16.0],
                uv: [stone[0], stone[3]],
                ..quad(0.0, stone)
            },
        ];
        let mesh = ChunkMesh {
            opaque: MeshBuffers {
                vertices,
                indices: vec![0, 1, 2, 0, 2, 3],
            },
            cutout: MeshBuffers {
                vertices: vec![
                    quad(4.0, stone),
                    BlockVertex {
                        position: [4.0, 4.0, 4.0],
                        uv: [stone[2], stone[3]],
                        ..quad(4.0, stone)
                    },
                    BlockVertex {
                        position: [8.0, 4.0, 4.0],
                        uv: [stone[2], stone[3]],
                        ..quad(4.0, stone)
                    },
                ],
                indices: vec![0, 1, 2],
            },
            translucent: MeshBuffers::default(),
        };
        renderer.upload_chunk(&device, ChunkPos::new(0, 0), &mesh);
        assert_eq!(renderer.chunk_count(), 1);
        assert!(renderer.has_chunk(ChunkPos::new(0, 0)));
        assert!(renderer.chunk_positions().contains(&ChunkPos::new(0, 0)));

        let (target, view) = test_target(&device, width, height);
        let camera = Camera::new(
            Vec3::new(8.0, 12.0, -6.0),
            0.0,
            35.0,
            width as f32 / height as f32,
        );
        let mut scene = FrameScene::new(camera);
        scene.outline = Some((BlockPos::new(4, 64, 4), Direction::Up));
        let boxes = [EntityBox::from_entity(
            Vec3::new(8.0, 66.0, 8.0),
            0.6,
            1.8,
            [1.0, 0.0, 0.0, 1.0],
        )];
        let scene = scene.with_entities(&boxes);

        let mut ui = renderer.make_ui(width as f32, height as f32);
        ui.push_rect(4.0, 4.0, 80.0, 14.0, [0.0, 0.0, 0.0, 0.6]);
        ui.push_text(8.0, 7.0, "RustCraft 1.8.9", WHITE, 1.0, true);
        ui.push_gradient(200.0, 120.0, 80.0, 30.0, WHITE, [0.2, 0.2, 0.2, 1.0]);
        assert!(!ui.is_empty());

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("rc-test-encoder"),
        });
        let stats = renderer.render_frame(
            &device,
            &queue,
            &mut encoder,
            &view,
            &scene,
            Some(&ui),
            Some([0.0, 0.0, width as f32, height as f32]),
        );
        queue.submit(std::iter::once(encoder.finish()));
        let _ = device.poll(wgpu::Maintain::Wait);

        assert_eq!(stats.chunks_total, 1);
        assert!(stats.chunks_drawn >= 1, "camera should see the test chunk");
        // sky + opaque + cutout + outline + entity lines + UI
        assert!(stats.draw_calls >= 5, "draw calls = {}", stats.draw_calls);
        assert!(stats.triangles >= 1 + 2 + 1 + ui.indices().len() as u64 / 3);
        assert_eq!(renderer.stats(), stats);

        // A clip rectangle outside the virtual canvas skips the UI pass.
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        let clipped = renderer.render_frame(
            &device,
            &queue,
            &mut encoder,
            &view,
            &scene,
            Some(&ui),
            Some([500.0, 500.0, 10.0, 10.0]),
        );
        queue.submit(std::iter::once(encoder.finish()));
        let _ = device.poll(wgpu::Maintain::Wait);
        assert!(clipped.draw_calls >= 4 && clipped.draw_calls <= 5);

        // Resize, replace the atlas, and remove all chunks.
        renderer.resize(&device, 400, 300);
        assert_eq!(renderer.size(), (400, 300));
        renderer.set_atlas(&device, &queue, &atlas);
        assert!(renderer.remove_chunk(ChunkPos::new(0, 0)));
        assert!(!renderer.remove_chunk(ChunkPos::new(0, 0)));
        renderer.clear_chunks();
        assert_eq!(renderer.chunk_count(), 0);
        drop(target);
    }
}
