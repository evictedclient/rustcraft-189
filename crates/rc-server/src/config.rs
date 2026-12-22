//! Server configuration shared by the dedicated and integrated servers.

use rc_core::GameMode;
use std::path::PathBuf;

/// Configuration for a RustCraft 1.8.9 server.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    /// Address to bind, for example `0.0.0.0` or `127.0.0.1`.
    pub bind: String,
    /// TCP port. Use `0` to let the OS choose a free port.
    pub port: u16,
    /// World directory. `None` runs an in-memory world with no persistence.
    pub world: Option<PathBuf>,
    /// Level name written to `level.dat` when a new world is created.
    pub world_name: String,
    /// World seed used when a new world is created. `None` is random.
    pub seed: Option<i64>,
    /// Maximum number of players in play state.
    pub max_players: usize,
    /// Enable Mojang session authentication and encryption.
    pub online_mode: bool,
    /// Message of the day shown in the server list.
    pub motd: String,
    /// Chunk radius sent to players (clamped to 2..=16).
    pub view_distance: i32,
    /// Default game mode for joining players.
    pub game_mode: GameMode,
    /// Difficulty id 0..=3 (peaceful, easy, normal, hard).
    pub difficulty: u8,
    /// Compression threshold sent after login. `None` disables compression.
    pub compression_threshold: Option<i32>,
    /// Keep-alive interval in ticks (20 ticks = 1 second).
    pub keep_alive_interval: u32,
    /// Autosave interval in ticks. `0` disables periodic saving.
    pub autosave_interval: u32,
    /// Maximum chunks streamed to one player per tick.
    pub chunks_per_tick: usize,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind: String::from("0.0.0.0"),
            port: 25565,
            world: None,
            world_name: String::from("world"),
            seed: None,
            max_players: 20,
            online_mode: false,
            motd: String::from("A RustCraft 1.8.9 server"),
            view_distance: 6,
            game_mode: GameMode::Survival,
            difficulty: 2,
            compression_threshold: Some(256),
            keep_alive_interval: 20,
            autosave_interval: 600,
            chunks_per_tick: 6,
        }
    }
}

impl ServerConfig {
    /// View distance clamped to the range clients and the server support.
    pub fn effective_view_distance(&self) -> i32 {
        self.view_distance.clamp(2, 16)
    }

    /// Difficulty clamped to 0..=3.
    pub fn effective_difficulty(&self) -> u8 {
        self.difficulty.min(3)
    }
}
