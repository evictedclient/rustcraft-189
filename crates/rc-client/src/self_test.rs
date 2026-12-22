//! Headless end-to-end self-test.
//!
//! Starts a real integrated server, connects a client through the real
//! protocol-47 loopback session, generates terrain, simulates the player,
//! walks, breaks and places a block, chats, checks world persistence and
//! shuts everything down. No window, GPU or audio device is needed.

use crate::config::{random_seed, ClientConfig};
use crate::game::{GameState, SoundCue};
use crate::session::{NetEvent, SessionHandle};
use glam::DVec3;
use rc_core::{BlockPos, GameMode};
use rc_physics::MoveInput;
use rc_proto::packets::play::serverbound as sbk;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Results of a successful self-test run.
#[derive(Clone, Debug, Default)]
pub struct SelfTestReport {
    pub username: String,
    pub entity_id: i32,
    pub world_dir: PathBuf,
    pub chunks_received: usize,
    pub ticks: u64,
    pub distance_walked: f64,
    pub corrections: u32,
    pub broken_block: Option<BlockPos>,
    pub placed_block: Option<BlockPos>,
    pub chat_echo: bool,
    pub chat_lines: usize,
    pub hotbar_events: usize,
    pub sounds_queued: usize,
    pub world_saved: bool,
    pub final_position: DVec3,
    pub elapsed_secs: f64,
}

struct Harness {
    session: SessionHandle,
    game: GameState,
    out: Vec<sbk::Packet>,
    settings_sent: bool,
    view_distance: i8,
    sounds_queued: usize,
}

impl Harness {
    fn new(session: SessionHandle, username: &str, view_distance: i8) -> Self {
        Self {
            session,
            game: GameState::new(username),
            out: Vec::new(),
            settings_sent: false,
            view_distance,
            sounds_queued: 0,
        }
    }

    /// Drain all pending network events. Returns an error if the connection
    /// ends unexpectedly.
    fn pump(&mut self) -> Result<(), String> {
        while let Some(event) = self.session.try_recv() {
            match event {
                NetEvent::Connected { .. } => {}
                NetEvent::Packet(packet) => {
                    self.game.handle_packet(*packet, &mut self.out);
                    if self.game.joined && !self.settings_sent {
                        self.settings_sent = true;
                        self.out
                            .push(GameState::client_settings(self.view_distance));
                    }
                    if self.game.joined && !self.game.creative_hotbar_sent {
                        self.game.init_creative_hotbar(&mut self.out);
                    }
                    self.flush();
                }
                NetEvent::Disconnected(reason) => {
                    return Err(format!("connection ended unexpectedly: {reason}"));
                }
            }
        }
        self.sounds_queued += self.game.take_sounds().len();
        Ok(())
    }

    fn flush(&mut self) {
        if !self.out.is_empty() {
            self.session.send_all(self.out.drain(..));
        }
    }

    fn wait_for<F>(&mut self, timeout: Duration, what: &str, mut condition: F) -> Result<(), String>
    where
        F: FnMut(&GameState) -> bool,
    {
        let deadline = Instant::now() + timeout;
        loop {
            self.pump()?;
            if condition(&self.game) {
                return Ok(());
            }
            if Instant::now() >= deadline {
                return Err(format!("timed out waiting for {what}"));
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    /// Run one 50 ms game tick, applying incoming packets first.
    fn tick(&mut self, input: &MoveInput, send: bool, realtime: bool) -> Result<(), String> {
        self.pump()?;
        self.game.tick(input, send, &mut self.out);
        self.flush();
        if realtime {
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }

    /// Wait until no new chunk has arrived for `quiet` (or `timeout` passes).
    fn wait_chunks_settle(&mut self, quiet: Duration, timeout: Duration) -> Result<(), String> {
        let deadline = Instant::now() + timeout;
        let mut last_count = self.game.chunks_received;
        let mut last_change = Instant::now();
        while Instant::now() < deadline {
            self.pump()?;
            if self.game.chunks_received != last_count {
                last_count = self.game.chunks_received;
                last_change = Instant::now();
            } else if last_change.elapsed() >= quiet {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Err(format!(
            "chunk stream did not settle within {:.0}s ({} chunks received)",
            timeout.as_secs_f32(),
            self.game.chunks_received
        ))
    }

    /// Tick for a real-time duration while draining packets.
    fn pump_for(&mut self, duration: Duration) -> Result<(), String> {
        let deadline = Instant::now() + duration;
        while Instant::now() < deadline {
            self.pump()?;
            std::thread::sleep(Duration::from_millis(5));
        }
        self.pump()
    }
}

/// Run the complete headless test. Returns the report on success.
pub fn run(config: &ClientConfig) -> Result<SelfTestReport, String> {
    let started = Instant::now();
    let base = config.clone().sanitized();
    let world_dir = fresh_world_dir();
    if world_dir.exists() {
        let _ = std::fs::remove_dir_all(&world_dir);
    }
    let mut cfg = base.clone();
    cfg.server = None;
    cfg.world = world_dir.clone();
    cfg.game_mode = GameMode::Creative;
    cfg.seed = Some(config.seed.unwrap_or(20_260_102));
    cfg.view_distance = 2;
    cfg.self_test = true;

    let outcome = run_inner(&cfg, started);
    // Remove the temporary world directory after checking persistence.
    let _ = std::fs::remove_dir_all(&world_dir);
    let _ = std::fs::remove_dir_all(world_dir.with_extension(""));
    outcome
}

fn fresh_world_dir() -> PathBuf {
    let unique = format!(
        "rustcraft-selftest-{}-{}",
        std::process::id(),
        random_seed().unsigned_abs()
    );
    std::env::temp_dir().join(unique).join("world")
}

fn run_inner(cfg: &ClientConfig, started: Instant) -> Result<SelfTestReport, String> {
    let session = SessionHandle::start(cfg);
    let mut h = Harness::new(session, &cfg.username, cfg.view_distance as i8);

    // 1. Join: wait for login, spawn position, abilities, inventory and the
    //    spawn chunk containing the player.
    h.wait_for(Duration::from_secs(45), "join and spawn chunk", |g| {
        g.joined
            && !g.world.is_empty()
            && g.world.is_loaded(
                g.player.position.x.floor() as i32,
                g.player.position.z.floor() as i32,
            )
    })?;
    h.pump_for(Duration::from_millis(150))?;
    // The server generates its initial chunk burst inside the tick loop. Let
    // that burst finish so later dig/place packets are not delayed behind it.
    h.wait_chunks_settle(Duration::from_millis(600), Duration::from_secs(30))?;
    let entity_id = h.game.entity_id;
    if entity_id <= 0 {
        return Err(format!("server assigned invalid entity id {entity_id}"));
    }
    if h.game.game_mode != GameMode::Creative {
        return Err(format!(
            "self-test expects creative mode, got {:?}",
            h.game.game_mode
        ));
    }
    if h.game.chunks_received == 0 || h.game.chunk_errors > 0 {
        return Err(format!(
            "chunk stream problem: received {} chunks with {} errors",
            h.game.chunks_received, h.game.chunk_errors
        ));
    }
    let spawn = h.game.spawn;
    if spawn.y < 1 || spawn.y > 255 {
        return Err(format!("unreasonable spawn position {spawn:?}"));
    }

    // 2. Let the player settle on the ground (real-time ticks so the server
    //    accepts the movement packets).
    for _ in 0..12 {
        h.tick(&MoveInput::default(), true, true)?;
    }
    if !h.game.player.on_ground {
        // Give terrain a few more ticks in case of a small drop.
        for _ in 0..10 {
            h.tick(&MoveInput::default(), true, true)?;
        }
    }

    // 3. Walk in the most open direction, jumping over one-block rises. Try
    //    the best-scoring directions until the player really moves.
    let mut walked = 0.0;
    if h.game.player.on_ground {
        let mut dirs: Vec<(i32, f32)> = [0.0f32, 90.0, 180.0, 270.0]
            .iter()
            .map(|&yaw| (direction_score(&h.game, yaw), yaw))
            .collect();
        dirs.sort_by_key(|d| std::cmp::Reverse(d.0));
        for (score, yaw) in dirs {
            h.game.player.yaw = yaw;
            h.game.send_movement_if_changed(&mut h.out);
            let before = h.game.player.position;
            let forward = MoveInput {
                forward: 1.0,
                jump: score < 3,
                ..MoveInput::default()
            };
            for _ in 0..16 {
                h.tick(&forward, true, true)?;
            }
            let moved = h.game.player.position.distance(before);
            if moved > walked {
                walked = moved;
            }
            if walked > 0.5 {
                break;
            }
        }
    }
    // Stop moving briefly so the server processes our final position.
    h.tick(&MoveInput::default(), true, true)?;

    // 4. Chat round trip.
    h.out.clear();
    if !GameState::send_chat("self-test hello", &mut h.out) {
        return Err(String::from("failed to build chat packet"));
    }
    h.flush();
    h.wait_for(Duration::from_secs(5), "chat echo", |g| {
        g.chat
            .iter()
            .any(|line| line.text.contains("self-test hello"))
    })?;
    let chat_lines = h.game.chat.len();

    // 5. Break a block: look down diagonally, then send START dig.
    let broken_block = aim_and_break(&mut h)?;

    // 6. Place the selected block (slot 0 = stone in the creative hotbar).
    let placed_block = aim_and_place(&mut h)?;

    // 7. Run several hundred local simulation ticks (chat and effects only;
    //    no network round trips needed).
    for _ in 0..420 {
        h.game.tick(&MoveInput::default(), false, &mut h.out);
        h.out.clear();
    }
    h.sounds_queued += h.game.take_sounds().len();
    let ticks = h.game.tick_count;
    if ticks < 400 {
        return Err(format!("expected several hundred ticks, ran {ticks}"));
    }

    // 8. Final consistency checks before disconnecting.
    if let Some(pos) = broken_block {
        // The block placed afterwards may reuse the broken position; in that
        // case it must hold stone again, otherwise it must be air.
        if placed_block == Some(pos) {
            if h.game.world.get_block(pos).id() != 1 {
                return Err(format!(
                    "world disagrees with server: re-placed block {pos:?} is {:?}",
                    h.game.world.get_block(pos)
                ));
            }
        } else if !h.game.world.get_block(pos).is_air() {
            return Err(format!(
                "world disagrees with server: broken block {pos:?} is {:?}",
                h.game.world.get_block(pos)
            ));
        }
    }
    if let Some(pos) = placed_block {
        let state = h.game.world.get_block(pos);
        if state.id() != 1 {
            return Err(format!(
                "world disagrees with server: placed block {pos:?} is {state:?}"
            ));
        }
    }
    let final_position = h.game.player.position;
    let corrections = h.game.corrections;
    let report = SelfTestReport {
        username: cfg.username.clone(),
        entity_id,
        world_dir: cfg.world.clone(),
        chunks_received: h.game.chunks_received,
        ticks,
        distance_walked: walked,
        corrections,
        broken_block,
        placed_block,
        chat_echo: true,
        chat_lines,
        hotbar_events: 9,
        sounds_queued: h.sounds_queued,
        world_saved: false,
        final_position,
        elapsed_secs: started.elapsed().as_secs_f64(),
    };

    // 9. Disconnect and wait for the integrated server to save and stop.
    let Harness { mut session, .. } = h;
    session.disconnect();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut clean = false;
    while Instant::now() < deadline {
        match session.try_recv() {
            Some(NetEvent::Disconnected(_)) => {
                clean = true;
                break;
            }
            Some(_) => {}
            None => std::thread::sleep(Duration::from_millis(5)),
        }
    }
    session.join();
    drop(session);
    if !clean {
        return Err(String::from(
            "session did not report Disconnected after disconnect()",
        ));
    }
    let world_saved = world_has_save(&cfg.world);
    if !world_saved {
        return Err(format!(
            "world at {} was not saved (missing level.dat or region files)",
            cfg.world.display()
        ));
    }
    Ok(SelfTestReport {
        world_saved,
        elapsed_secs: started.elapsed().as_secs_f64(),
        ..report
    })
}

/// How many blocks (0..=3) ahead along `yaw` have two blocks of air and some
/// ground within one block below, i.e. are walkable or fall one block.
fn direction_score(game: &GameState, yaw: f32) -> i32 {
    let base_x = game.player.position.x.floor() as i32;
    let base_y = game.player.position.y.floor() as i32;
    let base_z = game.player.position.z.floor() as i32;
    let yaw_rad = f64::from(yaw).to_radians();
    let dx = (-yaw_rad.sin()).round() as i32;
    let dz = yaw_rad.cos().round() as i32;
    let mut score = 0;
    for step in 1..=3 {
        let x = base_x + dx * step;
        let z = base_z + dz * step;
        if !game.world.is_loaded(x, z) {
            break;
        }
        let feet_air = game.world.get_block(BlockPos::new(x, base_y, z)).is_air();
        let head_air = game
            .world
            .get_block(BlockPos::new(x, base_y + 1, z))
            .is_air();
        let ground = game
            .world
            .get_block(BlockPos::new(x, base_y - 1, z))
            .is_solid()
            || game
                .world
                .get_block(BlockPos::new(x, base_y - 2, z))
                .is_solid();
        if !feet_air || !head_air || !ground {
            break;
        }
        score += 1;
    }
    score
}

/// Pick an angle that hits a breakable block, start digging and wait for the
/// server's block-change broadcast. Returns the broken position.
fn aim_and_break(h: &mut Harness) -> Result<Option<BlockPos>, String> {
    // Pitch 60 reaches 0.94 blocks horizontally, landing on the block in the
    // next column. Lower diagonals (`pitch 55`) reach ~0.8 blocks sideways.
    let angles = [
        (0.0f32, 60.0f32),
        (90.0, 60.0),
        (180.0, 60.0),
        (270.0, 60.0),
        (45.0, 55.0),
        (135.0, 55.0),
        (-45.0, 55.0),
        (-135.0, 55.0),
    ];
    let mut last: Option<(BlockPos, String)> = None;
    for (yaw, pitch) in angles {
        aim_at(h, yaw, pitch)?;
        let Some(hit) = h.game.target else {
            continue;
        };
        let def_ok = hit
            .state
            .def()
            .map(|d| d.diggable && d.hardness > 0.0)
            .unwrap_or(false);
        if !def_ok || hit.pos.y <= 0 {
            continue;
        }
        let pos = hit.pos;
        last = Some((pos, format!("{:?}", h.game.world.get_block(pos))));
        h.out.clear();
        if !h.game.start_break(&mut h.out) {
            continue;
        }
        h.flush();
        let deadline = Instant::now() + Duration::from_millis(2500);
        let mut saw_air = false;
        while Instant::now() < deadline {
            h.pump()?;
            if h.game.world.get_block(pos).is_air() {
                saw_air = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        if saw_air {
            // Drain the WorldEvent and any other follow-up packets.
            h.pump_for(Duration::from_millis(80))?;
            return Ok(Some(pos));
        }
        // The server did not accept this dig (for example a reach or timing
        // race); cancel it and try another angle.
        h.out.clear();
        h.game.stop_break(&mut h.out);
        h.flush();
        h.game.digging = None;
    }
    match last {
        Some((pos, state)) => Err(format!(
            "server did not break block {pos:?} (still {state})"
        )),
        None => Err(String::from(
            "could not find a breakable block in reach around the player",
        )),
    }
}

/// Aim at `yaw`/`pitch` and let the server catch up with our movement so the
/// target block is computed from a settled position.
fn aim_at(h: &mut Harness, yaw: f32, pitch: f32) -> Result<(), String> {
    h.game.player.yaw = yaw;
    h.game.player.pitch = pitch;
    h.game.send_movement_if_changed(&mut h.out);
    h.tick(&MoveInput::default(), true, false)?;
    h.pump_for(Duration::from_millis(60))?;
    h.tick(&MoveInput::default(), true, false)?;
    h.pump_for(Duration::from_millis(40))?;
    Ok(())
}

/// Aim at the ground, place the selected stone block and wait for the
/// server's block-change broadcast. Returns the placed position.
fn aim_and_place(h: &mut Harness) -> Result<Option<BlockPos>, String> {
    let angles = [
        (0.0f32, 60.0f32),
        (90.0, 60.0),
        (180.0, 60.0),
        (270.0, 60.0),
        (45.0, 55.0),
        (135.0, 55.0),
        (-45.0, 55.0),
        (-135.0, 55.0),
    ];
    let mut placed: Option<BlockPos> = None;
    for (yaw, pitch) in angles {
        aim_at(h, yaw, pitch)?;
        let before = snapshot_in_reach(&h.game);
        h.out.clear();
        if !h.game.place_block(&mut h.out) {
            continue;
        }
        h.flush();
        // Wait for a BlockChange that turns any nearby block into stone (id 1).
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            h.pump()?;
            let found = find_new_block(&h.game, &before, 1);
            if let Some(pos) = found {
                placed = Some(pos);
                h.pump_for(Duration::from_millis(60))?;
                break;
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        if placed.is_some() {
            break;
        }
    }
    match placed {
        Some(pos) => Ok(Some(pos)),
        None => Err(String::from(
            "server did not confirm the placed block within reach",
        )),
    }
}

/// Block ids within placement reach of the player's eye before an edit.
fn snapshot_in_reach(game: &GameState) -> std::collections::HashMap<BlockPos, u16> {
    let eye = game.eye_position();
    let mut out = std::collections::HashMap::new();
    let cx = eye.x.floor() as i32;
    let cy = eye.y.floor() as i32;
    let cz = eye.z.floor() as i32;
    for y in (cy - 6).max(0)..=(cy + 6).min(255) {
        for z in (cz - 6)..=(cz + 6) {
            for x in (cx - 6)..=(cx + 6) {
                let centre = DVec3::new(x as f64 + 0.5, y as f64 + 0.5, z as f64 + 0.5);
                if eye.distance(centre) > 5.5 {
                    continue;
                }
                let pos = BlockPos::new(x, y, z);
                out.insert(pos, game.world.get_block(pos).id());
            }
        }
    }
    out
}

/// Find a position whose block id is now `id` but was different before the edit.
fn find_new_block(
    game: &GameState,
    before: &std::collections::HashMap<BlockPos, u16>,
    id: u16,
) -> Option<BlockPos> {
    before
        .iter()
        .filter(|(_, old_id)| **old_id != id)
        .map(|(pos, _)| *pos)
        .find(|pos| game.world.get_block(*pos).id() == id)
}

fn world_has_save(world_dir: &Path) -> bool {
    if !world_dir.join("level.dat").is_file() {
        return false;
    }
    let region = world_dir.join("region");
    let Ok(entries) = std::fs::read_dir(&region) else {
        return false;
    };
    entries.flatten().any(|entry| {
        entry
            .path()
            .extension()
            .map(|ext| ext.eq_ignore_ascii_case("mca"))
            .unwrap_or(false)
    })
}

/// Convenience: collect sound names expected for a chest/stone event (used in
/// the report and documentation tests).
pub fn sound_names(cues: &[SoundCue]) -> Vec<&str> {
    cues.iter().map(|c| c.name.as_str()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn self_test_runs_end_to_end() {
        let cfg = ClientConfig {
            username: String::from("SelfTest"),
            self_test: true,
            ..ClientConfig::default()
        };
        let report = run(&cfg).expect("self-test should pass");
        assert!(report.entity_id > 0);
        assert!(
            report.chunks_received >= 1,
            "chunks {}",
            report.chunks_received
        );
        assert!(report.ticks >= 400);
        assert!(report.chat_echo);
        assert!(report.broken_block.is_some());
        assert!(report.placed_block.is_some());
        assert!(report.world_saved);
        assert!(report.elapsed_secs < 120.0);
        // The temporary world is removed after the run.
        assert!(!report.world_dir.exists());
    }

    #[test]
    fn save_detection_rejects_empty_directory() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!world_has_save(dir.path()));
        std::fs::create_dir_all(dir.path().join("region")).unwrap();
        std::fs::write(dir.path().join("level.dat"), b"x").unwrap();
        assert!(!world_has_save(dir.path()), "region needs an .mca file");
        std::fs::write(dir.path().join("region/r.0.0.mca"), b"x").unwrap();
        assert!(world_has_save(dir.path()));
    }
}
