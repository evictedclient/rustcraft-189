//! Dedicated RustCraft 1.8.9 server binary.

use anyhow::{bail, Context, Result};
use clap::Parser;
use rc_core::GameMode;
use rc_server::{ServerConfig, ServerHandle};
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "rustcraft-server",
    version,
    about = "RustCraft 1.8.9 dedicated server (protocol 47)"
)]
struct Args {
    /// Address to bind.
    #[arg(long, default_value = "0.0.0.0")]
    bind: String,
    /// TCP port.
    #[arg(long, short, default_value_t = 25565)]
    port: u16,
    /// World directory (created when it does not exist).
    #[arg(long, default_value = "world")]
    world: PathBuf,
    /// World seed for a new world. Random when omitted.
    #[arg(long)]
    seed: Option<i64>,
    /// Maximum number of players.
    #[arg(long, default_value_t = 20)]
    max_players: usize,
    /// Enable Mojang session authentication and encryption.
    #[arg(long)]
    online_mode: bool,
    /// Message of the day.
    #[arg(long, default_value = "A RustCraft 1.8.9 server")]
    motd: String,
    /// Chunk view distance (2-16).
    #[arg(long, default_value_t = 6)]
    view_distance: i32,
    /// Default game mode: survival, creative, adventure or spectator.
    #[arg(long, default_value = "survival")]
    gamemode: String,
    /// Difficulty: 0 peaceful, 1 easy, 2 normal, 3 hard.
    #[arg(long, default_value_t = 2)]
    difficulty: u8,
    /// Disable network compression.
    #[arg(long)]
    no_compression: bool,
    /// Run an in-memory world and do not write anything to disk.
    #[arg(long)]
    in_memory: bool,
}

fn parse_gamemode(value: &str) -> Result<GameMode> {
    match value.to_ascii_lowercase().as_str() {
        "survival" | "0" => Ok(GameMode::Survival),
        "creative" | "1" => Ok(GameMode::Creative),
        "adventure" | "2" => Ok(GameMode::Adventure),
        "spectator" | "3" => Ok(GameMode::Spectator),
        other => bail!(
            "unknown game mode '{other}' (expected survival, creative, adventure or spectator)"
        ),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();

    let args = Args::parse();
    let world_name = args
        .world
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| String::from("world"));
    let config = ServerConfig {
        bind: args.bind,
        port: args.port,
        world: if args.in_memory {
            None
        } else {
            Some(args.world)
        },
        world_name,
        seed: args.seed,
        max_players: args.max_players,
        online_mode: args.online_mode,
        motd: args.motd,
        view_distance: args.view_distance,
        game_mode: parse_gamemode(&args.gamemode)?,
        difficulty: args.difficulty,
        compression_threshold: if args.no_compression { None } else { Some(256) },
        ..ServerConfig::default()
    };

    let server = ServerHandle::start(config)
        .await
        .context("failed to start server")?;
    println!(
        "RustCraft 1.8.9 server listening on {}",
        server.local_addr()
    );

    tokio::signal::ctrl_c()
        .await
        .context("failed to listen for Ctrl+C")?;
    println!("Shutting down, saving world...");
    server.shutdown().await.context("shutdown failed")?;
    Ok(())
}
