//! Native renderer support for RustCraft 1.8.9 on wgpu.
//!
//! The modules here are CPU-side and headless-testable: resource-pack texture
//! atlas packing, chunk meshing, camera/frustum/scene description, and the 2D
//! UI draw-list used by menus, HUD, chat and debug text. GPU upload is left to
//! the client binary, which consumes the `bytemuck`-compatible vertex types
//! and the wgpu vertex layouts exposed by [`mesher::BlockVertex`] and
//! [`ui::UiVertex`].

pub mod atlas;
pub mod mesher;
pub mod scene;
pub mod ui;

pub use atlas::{BlockAtlas, UvLookup, FONT_SIZE, MISSING_TILE, TILE, WHITE_TILE};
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
