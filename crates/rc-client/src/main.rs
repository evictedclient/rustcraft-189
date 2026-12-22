//! `rustcraft` — native Minecraft Java Edition 1.8.9 client.

use anyhow::{Context, Result};
use clap::Parser;
use rc_client::config::{parse_game_mode, ClientConfig};
use rc_client::fallback::fallback_pack_dir;
use rc_client::self_test::SelfTestReport;
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "rustcraft",
    version,
    about = "RustCraft: a native Rust client for Minecraft Java Edition 1.8.9 (protocol 47)"
)]
struct Args {
    /// Player name sent at login (1-16 letters, digits or underscores).
    #[arg(long, default_value = "Player")]
    username: String,
    /// Join a remote server directly (host or host:port). Omit for single-player.
    #[arg(long)]
    server: Option<String>,
    /// Single-player world directory (created when missing).
    #[arg(long)]
    world: Option<PathBuf>,
    /// Seed for a new single-player world (random when omitted).
    #[arg(long)]
    seed: Option<i64>,
    /// Resource source: 1.8.9 client JAR, resource pack file/directory, or
    /// official assets directory. Auto-detected when omitted; falls back to a
    /// built-in procedural pack when no 1.8.9 assets exist.
    #[arg(long)]
    assets: Option<PathBuf>,
    /// Window width in pixels.
    #[arg(long, default_value_t = 1280)]
    width: u32,
    /// Window height in pixels.
    #[arg(long, default_value_t = 720)]
    height: u32,
    /// View distance in chunks (2-16).
    #[arg(long, default_value_t = 6)]
    view_distance: i32,
    /// Single-player game mode: survival, creative, adventure or spectator.
    #[arg(long, default_value = "creative")]
    gamemode: String,
    /// Run the headless end-to-end self-test and exit.
    #[arg(long)]
    self_test: bool,
    /// Print extra diagnostics (repeat for more detail).
    #[arg(short, long, action = clap::ArgAction::Count)]
    verbose: u8,
}

fn main() -> Result<()> {
    let args = Args::parse();
    let filter = match args.verbose {
        0 => "warn",
        1 => "info",
        _ => "debug",
    };
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(filter)),
        )
        .with_target(false)
        .try_init();

    let game_mode = parse_game_mode(&args.gamemode).map_err(|e| anyhow::anyhow!(e))?;
    let config = ClientConfig {
        username: args.username,
        server: args.server,
        world: args
            .world
            .unwrap_or_else(|| PathBuf::from("worlds/default")),
        seed: args.seed,
        assets: args.assets,
        width: args.width,
        height: args.height,
        view_distance: args.view_distance,
        game_mode,
        self_test: args.self_test,
    }
    .sanitized();

    if config.self_test {
        match rc_client::self_test::run(&config) {
            Ok(report) => {
                print_report(&report);
                Ok(())
            }
            Err(err) => {
                eprintln!("SELF-TEST FAILED: {err}");
                std::process::exit(1);
            }
        }
    } else {
        if config.server.is_none() {
            println!("RustCraft 1.8.9");
            println!("  player: {}", config.username);
            println!("  world:  {}", config.world.display());
            if let Some(path) = &config.assets {
                println!("  assets: {}", path.display());
            }
        }
        rc_client::app::run_gui(config).context("rustcraft exited with an error")
    }
}

fn print_report(r: &SelfTestReport) {
    println!("RustCraft 1.8.9 self-test: PASS");
    println!(
        "  player:        {} (entity id {})",
        r.username, r.entity_id
    );
    println!("  chunks:        {} received, 0 errors", r.chunks_received);
    println!("  ticks:         {} simulated", r.ticks);
    println!(
        "  walked:        {:.2} blocks (server corrections: {})",
        r.distance_walked, r.corrections
    );
    println!(
        "  broken block:  {}",
        r.broken_block
            .map(|p| format!("({}, {}, {})", p.x, p.y, p.z))
            .unwrap_or_else(|| String::from("none"))
    );
    println!(
        "  placed block:  {}",
        r.placed_block
            .map(|p| format!("({}, {}, {})", p.x, p.y, p.z))
            .unwrap_or_else(|| String::from("none"))
    );
    println!("  chat echo:     {} ({} lines)", r.chat_echo, r.chat_lines);
    println!("  sounds queued: {}", r.sounds_queued);
    println!("  world saved:   {}", r.world_saved);
    println!(
        "  final position: {:.2} / {:.2} / {:.2}",
        r.final_position.x, r.final_position.y, r.final_position.z
    );
    println!("  elapsed:       {:.2} s", r.elapsed_secs);
    println!(
        "  note: GUI rendering and sound output need a display/audio device and were not part of this headless run."
    );
    println!("  fallback pack cache: {}", fallback_pack_dir().display());
}
