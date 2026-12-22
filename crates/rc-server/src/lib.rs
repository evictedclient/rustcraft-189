//! Minecraft Java Edition 1.8.9 compatible server.
//!
//! Two entry points share the same protocol-47 implementation:
//!
//! * [`ServerHandle`] — a Tokio TCP server for dedicated hosting. It handles
//!   legacy and modern server-list pings, offline and online-mode logins,
//!   chunk streaming from `rc-world`, player movement, block edits, chat and
//!   world persistence.
//! * [`IntegratedServer`] — an in-process single-player server bound to
//!   `127.0.0.1` on an OS-assigned port, used by the native client.
//!
//! ```no_run
//! use rc_server::{ServerConfig, ServerHandle};
//!
//! # async fn example() -> anyhow::Result<()> {
//! let config = ServerConfig {
//!     bind: "127.0.0.1".into(),
//!     port: 0,
//!     ..ServerConfig::default()
//! };
//! let server = ServerHandle::start(config).await?;
//! println!("listening on {}", server.local_addr());
//! server.shutdown().await?;
//! # Ok(())
//! # }
//! ```

pub mod config;
pub mod core;
mod md5;
mod server;
mod wire;

pub use config::ServerConfig;
pub use core::{build_chunk_packet, chat_text, KEEPALIVE_TIMEOUT_TICKS};
pub use md5::offline_uuid;
pub use server::{IntegratedServer, ServerHandle};
