//! Native Rust client for Minecraft Java Edition 1.8.9 (protocol 47).
//!
//! The crate is split so the window layer is thin and everything else can be
//! tested headlessly:
//!
//! * [`config`] — command-line configuration and address parsing.
//! * [`assets`] / [`fallback`] — resource pack selection and the built-in
//!   procedural texture/font pack used when no 1.8.9 assets are installed.
//! * [`chunks`] — `map_chunk` / `map_chunk_bulk` decoding and [`chunks::LocalWorld`].
//! * [`game`] — [`game::GameState`]: packet handling, local player prediction,
//!   block breaking/placing, chat, inventory and remote entities.
//! * [`session`] — Tokio network session: integrated single-player server or
//!   remote server login, split reader/writer tasks and event channels.
//! * [`menu`], [`input`], [`ui`] — pure screen state machine, key mapping and
//!   UI draw-list builders.
//! * [`app`] — winit window loop, wgpu rendering, audio playback and input.
//! * [`self_test`] — headless end-to-end test against the integrated server.

pub mod app;
pub mod assets;
pub mod chunks;
pub mod config;
pub mod fallback;
pub mod game;
pub mod input;
pub mod menu;
pub mod self_test;
pub mod session;
pub mod ui;

pub use config::ClientConfig;

/// Client crate version.
pub fn client_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
