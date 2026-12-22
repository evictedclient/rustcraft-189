//! Native renderer for RustCraft 1.8.9 on wgpu.
//!
//! - [`atlas`]: resource-pack texture atlas packing (CPU, headless-testable).
//! - [`mesher`]: chunk meshing with face culling, ambient occlusion and light.
//! - [`scene`]: camera, frustum, scene description and renderer settings.
//! - [`ui`]: immediate-mode 2D draw list for menus, HUD, chat and debug text.
//! - [`gpu`]: wgpu 0.19 backend ([`GpuRenderer`], [`WindowGpu`]) with chunk,
//!   sky, outline/debug-line and UI passes.
//!
//! The client owns the `winit` window and event loop. [`WindowGpu`] creates the
//! surface, device and queue for an `Arc<winit::window::Window>`, and
//! [`GpuRenderer`] records the frame; all CPU modules stay testable without a
//! GPU adapter.

pub mod atlas;
pub mod gpu;
pub mod mesher;
pub mod scene;
pub mod ui;

pub use atlas::{BlockAtlas, UvLookup, FONT_SIZE, MISSING_TILE, TILE, WHITE_TILE};
pub use gpu::{
    chunk_aabb, chunk_origin, entity_box_vertices, layer_stats, outline_vertices, scissor_rect,
    sky_colors, CameraUniform, GpuRenderer, LayerStats, LineVertex, UiUniform, WindowGpu,
    CHUNK_HEIGHT, CHUNK_SIZE, DEPTH_FORMAT,
};
pub use mesher::{mesh_chunk, mesh_chunk_with, BlockVertex, ChunkMesh, ChunkSampler, MeshBuffers};
pub use scene::{
    daylight_factor, sun_direction, Camera, EntityBox, FrameScene, Frustum, RenderConfig,
    RendererStats,
};
pub use ui::{FontMetrics, Rgba, UiDrawList, UiVertex};

/// Version string used by diagnostics and tests.
pub fn renderer_version() -> &'static str {
    concat!("rc-render ", env!("CARGO_PKG_VERSION"))
}
