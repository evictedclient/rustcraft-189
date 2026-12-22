//! Native window application: winit event loop, input, rendering and audio.
//!
//! The window loop owns the GPU surface, the menu state, the local
//! [`GameState`] and a [`SessionHandle`] for the network thread. Game logic is
//! advanced at 20 Hz; rendering happens whenever the window asks for a redraw.

use crate::assets::ClientAssets;
use crate::chunks::WorldSampler;
use crate::config::ClientConfig;
use crate::game::{GameState, SoundCue};
use crate::input::{map_key, InputState};
use crate::menu::{MenuAction, MenuInput, MenuState, Screen};
use crate::session::{NetEvent, SessionHandle};
use crate::ui::{self, HudInfo};
use anyhow::{Context, Result};
use glam::Vec3;
use rc_audio::{AudioEngine, Listener, MusicState};
use rc_core::ChunkPos;
use rc_physics::MoveInput;
use rc_proto::packets::play::serverbound as sbk;
use rc_render::{mesh_chunk, BlockAtlas, Camera, EntityBox, FrameScene, GpuRenderer, WindowGpu};
use std::collections::HashSet;
use std::sync::Arc;
use std::time::{Duration, Instant};
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, Event, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ControlFlow, EventLoop, EventLoopWindowTarget};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{CursorGrabMode, WindowBuilder};

const TICK: Duration = Duration::from_nanos(50_000_000);

/// Open the client window and run until the player quits.
pub fn run_gui(config: ClientConfig) -> Result<()> {
    let config = config.sanitized();
    let event_loop = EventLoop::new().context("failed to create the winit event loop")?;
    let window = Arc::new(
        WindowBuilder::new()
            .with_title("RustCraft 1.8.9")
            .with_inner_size(LogicalSize::new(config.width as f64, config.height as f64))
            .with_min_inner_size(LogicalSize::new(640.0, 360.0))
            .build(&event_loop)
            .context("failed to create the game window")?,
    );
    let size = window.inner_size();
    let assets = ClientAssets::load(config.assets.as_deref());
    let auto_join = config.server.clone();
    let mut app = App::new(config, window, size.width, size.height, assets)?;
    if let Some(remote) = auto_join {
        app.start_session(Some(remote));
    }
    event_loop
        .run(move |event, elwt| {
            app.handle_event(&event, elwt);
            if let Event::AboutToWait = event {
                app.about_to_wait(elwt);
            }
        })
        .context("window event loop failed")?;
    Ok(())
}

struct App {
    config: ClientConfig,
    menu: MenuState,
    game: Option<GameState>,
    session: Option<SessionHandle>,
    input: InputState,
    held_break: bool,
    settings_sent: bool,
    window: Arc<winit::window::Window>,
    gpu: WindowGpu,
    renderer: GpuRenderer,
    atlas: BlockAtlas,
    audio: AudioEngine,
    hud: HudInfo,
    sensitivity: f32,
    ui_scale: f32,
    view_w: f32,
    view_h: f32,
    mouse_virtual: (f32, f32),
    last_mouse: Option<PhysicalPosition<f64>>,
    captured: bool,
    loaded_chunks: HashSet<ChunkPos>,
    world_generation_seen: u32,
    next_tick: Instant,
    last_fps_time: Instant,
    frame_count: u32,
    quit: bool,
}

impl App {
    fn new(
        config: ClientConfig,
        window: Arc<winit::window::Window>,
        width: u32,
        height: u32,
        assets: ClientAssets,
    ) -> Result<Self> {
        let ClientAssets {
            pack,
            atlas,
            source,
            labels,
            fallback,
        } = assets;
        let gpu = WindowGpu::new(window.clone(), width.max(1), height.max(1))
            .context("failed to initialise the GPU surface")?;
        let renderer = gpu.create_renderer(&atlas);
        let audio = match pack {
            Some(pack) => AudioEngine::with_resource_pack(pack),
            None => AudioEngine::new(),
        };
        let scale = ui::ui_scale(width as f32, height as f32);
        let mut menu = MenuState::new();
        menu.debug = false;
        let _ = labels; // translations are embedded below in English defaults
        let hud = HudInfo {
            fps: 0.0,
            server_label: String::from("single-player"),
            asset_source: if fallback {
                format!("{source} ({})", atlas.texture_count())
            } else {
                source
            },
            username: config.username.clone(),
            sensitivity: 0.5,
        };
        tracing::info!(
            "renderer ready: {}x{}, ui scale {:.0}, {} atlas textures, audio device: {}",
            width,
            height,
            scale,
            atlas.texture_count(),
            audio.has_output_device()
        );
        Ok(Self {
            sensitivity: 0.5,
            config,
            menu,
            game: None,
            session: None,
            input: InputState::default(),
            held_break: false,
            settings_sent: false,
            window,
            gpu,
            renderer,
            atlas,
            audio,
            hud,
            ui_scale: scale,
            view_w: width as f32 / scale,
            view_h: height as f32 / scale,
            mouse_virtual: (0.0, 0.0),
            last_mouse: None,
            captured: false,
            loaded_chunks: HashSet::new(),
            world_generation_seen: 0,
            next_tick: Instant::now(),
            last_fps_time: Instant::now(),
            frame_count: 0,
            quit: false,
        })
    }

    // ------------------------------------------------------------------
    // Session control
    // ------------------------------------------------------------------

    fn start_session(&mut self, server: Option<String>) {
        self.stop_session();
        let mut cfg = self.config.clone();
        cfg.server = server;
        let session = SessionHandle::start(&cfg);
        self.session = Some(session);
        self.game = Some(GameState::new(&cfg.username));
        self.settings_sent = false;
        self.loaded_chunks.clear();
        self.renderer.clear_chunks();
        self.world_generation_seen = 0;
        self.hud.username = cfg.username.clone();
        self.hud.server_label = match &cfg.server {
            Some(addr) => addr.clone(),
            None => format!("single-player ({})", cfg.world.display()),
        };
        let message = match &cfg.server {
            Some(addr) => format!("Connecting to {addr}..."),
            None => String::from("Starting single-player world..."),
        };
        self.menu.show_connecting(message);
        self.sync_capture();
    }

    fn stop_session(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.disconnect();
            session.join();
        }
        self.game = None;
        self.loaded_chunks.clear();
        self.renderer.clear_chunks();
        self.audio.stop_all();
        self.input.clear();
        self.held_break = false;
        self.settings_sent = false;
        self.sync_capture();
    }

    fn poll_network(&mut self) {
        let mut events: Vec<NetEvent> = Vec::new();
        if let Some(session) = &self.session {
            while let Some(event) = session.try_recv() {
                events.push(event);
            }
        }
        for event in events {
            match event {
                NetEvent::Connected { .. } => {}
                NetEvent::Packet(packet) => {
                    let Some(game) = self.game.as_mut() else {
                        continue;
                    };
                    let mut out: Vec<sbk::Packet> = Vec::new();
                    game.handle_packet(*packet, &mut out);
                    if game.joined && !self.settings_sent {
                        self.settings_sent = true;
                        out.push(GameState::client_settings(self.config.view_distance as i8));
                    }
                    if game.joined && !game.creative_hotbar_sent {
                        game.init_creative_hotbar(&mut out);
                    }
                    if let Some(session) = &self.session {
                        session.send_all(out);
                    }
                }
                NetEvent::Disconnected(reason) => {
                    let was_connecting = matches!(self.menu.screen, Screen::Connecting { .. });
                    self.session = None;
                    self.game = None;
                    self.loaded_chunks.clear();
                    self.renderer.clear_chunks();
                    self.audio.stop_all();
                    self.input.clear();
                    self.held_break = false;
                    self.menu.disconnect(reason);
                    self.sync_capture();
                    if was_connecting {
                        tracing::info!("connection failed");
                    }
                }
            }
        }
        // Once the spawn chunk is loaded, leave the connecting screen.
        let ready = self.game.as_ref().is_some_and(|g| {
            g.joined
                && !g.world.is_empty()
                && g.world.is_loaded(
                    g.player.position.x.floor() as i32,
                    g.player.position.z.floor() as i32,
                )
        });
        if ready && matches!(self.menu.screen, Screen::Connecting { .. }) {
            self.menu.enter_game();
            self.next_tick = Instant::now();
            self.sync_capture();
            self.audio.play_ui_sound("random.click", 0.5, 1.0);
        }
    }

    // ------------------------------------------------------------------
    // Cursor capture
    // ------------------------------------------------------------------

    fn sync_capture(&mut self) {
        let want = self.menu.in_game();
        if want == self.captured {
            return;
        }
        self.captured = want;
        if want {
            let locked = self.window.set_cursor_grab(CursorGrabMode::Locked);
            if locked.is_err() {
                let _ = self.window.set_cursor_grab(CursorGrabMode::Confined);
            }
            self.window.set_cursor_visible(false);
            self.last_mouse = None;
        } else {
            let _ = self.window.set_cursor_grab(CursorGrabMode::None);
            self.window.set_cursor_visible(true);
            self.last_mouse = None;
            self.held_break = false;
        }
    }

    // ------------------------------------------------------------------
    // Menu actions and input
    // ------------------------------------------------------------------

    fn apply_menu_action(&mut self, action: MenuAction) {
        match action {
            MenuAction::None | MenuAction::OpenMultiplayer => {}
            MenuAction::StartSingleplayer => self.start_session(None),
            MenuAction::Connect { host, port } => {
                self.start_session(Some(format!("{host}:{port}")))
            }
            MenuAction::CancelConnect => self.stop_session(),
            MenuAction::Quit => self.quit = true,
            MenuAction::QuitToTitle => self.stop_session(),
            MenuAction::SendChat(message) => {
                let mut out = Vec::new();
                if GameState::send_chat(&message, &mut out) {
                    if let Some(session) = &self.session {
                        session.send_all(out);
                    }
                }
            }
        }
        self.input.clear();
        self.sync_capture();
    }

    fn handle_key(&mut self, key: &winit::event::KeyEvent) {
        if key.repeat {
            return;
        }
        let PhysicalKey::Code(code) = key.physical_key else {
            return;
        };
        if key.state == ElementState::Released {
            if let Some(action) = map_key(code) {
                self.input.apply(action, false);
            }
            return;
        }
        let in_game = self.menu.in_game();
        let chat_open = self.menu.chat_open();

        if in_game {
            match code {
                KeyCode::Escape => {
                    self.input.clear();
                    let action = self.menu.handle_input(MenuInput::Cancel);
                    self.audio.play_ui_sound("random.click", 0.5, 1.0);
                    self.apply_menu_action(action);
                    return;
                }
                KeyCode::KeyT => {
                    self.input.clear();
                    self.menu.open_chat("");
                    self.sync_capture();
                    return;
                }
                KeyCode::Slash => {
                    self.input.clear();
                    self.menu.open_chat("/");
                    self.sync_capture();
                    return;
                }
                KeyCode::F3 => {
                    self.menu.debug = !self.menu.debug;
                    return;
                }
                KeyCode::KeyE => {
                    if let Some(game) = self.game.as_mut() {
                        if game.open_window.is_some() {
                            let mut out = Vec::new();
                            game.close_window(&mut out);
                            if let Some(session) = &self.session {
                                session.send_all(out);
                            }
                            return;
                        }
                    }
                }
                _ => {}
            }
            if let Some(action) = map_key(code) {
                if let Some(slot) = self.input.apply(action, true) {
                    self.select_hotbar(slot);
                }
            }
            return;
        }

        // Chat and menu text/keys.
        let input = match code {
            KeyCode::Enter | KeyCode::NumpadEnter => Some(MenuInput::Confirm),
            KeyCode::Escape => Some(MenuInput::Cancel),
            KeyCode::Backspace => Some(MenuInput::Backspace),
            KeyCode::ArrowUp => Some(MenuInput::Up),
            KeyCode::ArrowDown => Some(MenuInput::Down),
            _ => None,
        };
        if let Some(input) = input {
            let action = self.menu.handle_input(input);
            if matches!(code, KeyCode::Enter | KeyCode::NumpadEnter) {
                self.audio.play_ui_sound("random.click", 0.5, 1.0);
            }
            if action != MenuAction::None {
                self.apply_menu_action(action);
            }
            return;
        }
        if chat_open || matches!(self.menu.screen, Screen::Multiplayer { .. }) {
            if let Some(text) = &key.text {
                let mut last_action = MenuAction::None;
                for ch in text.chars() {
                    if ch.is_control() {
                        continue;
                    }
                    last_action = self.menu.handle_input(MenuInput::Char(ch));
                }
                if last_action != MenuAction::None {
                    self.apply_menu_action(last_action);
                }
            }
        }
    }

    fn select_hotbar(&mut self, slot: u8) {
        let mut out = Vec::new();
        if let Some(game) = self.game.as_mut() {
            if game.select_hotbar(slot, &mut out) {
                if let Some(session) = &self.session {
                    session.send_all(out);
                }
            }
        }
    }

    fn on_mouse_button(&mut self, state: ElementState, button: MouseButton) {
        if self.menu.in_game() {
            if button == MouseButton::Left {
                match state {
                    ElementState::Pressed => {
                        let mut out = Vec::new();
                        if let Some(game) = self.game.as_mut() {
                            if game.start_break(&mut out) {
                                self.held_break = true;
                            }
                        }
                        if let Some(session) = &self.session {
                            session.send_all(out);
                        }
                    }
                    ElementState::Released => {
                        if self.held_break {
                            self.held_break = false;
                            let mut out = Vec::new();
                            if let Some(game) = self.game.as_mut() {
                                game.stop_break(&mut out);
                            }
                            if let Some(session) = &self.session {
                                session.send_all(out);
                            }
                        }
                    }
                }
            } else if button == MouseButton::Right && state == ElementState::Pressed {
                let mut out = Vec::new();
                if let Some(game) = self.game.as_mut() {
                    game.place_block(&mut out);
                }
                if let Some(session) = &self.session {
                    session.send_all(out);
                }
            }
        } else if button == MouseButton::Left && state == ElementState::Pressed {
            let (vx, vy) = self.mouse_virtual;
            let action = self.menu.click(vx, vy, self.view_w, self.view_h);
            if action != MenuAction::None {
                self.audio.play_ui_sound("random.click", 0.5, 1.0);
                self.apply_menu_action(action);
            }
        }
    }

    fn on_mouse_wheel(&mut self, delta: MouseScrollDelta) {
        if !self.menu.in_game() {
            return;
        }
        let scroll = match delta {
            MouseScrollDelta::LineDelta(_, y) => y,
            MouseScrollDelta::PixelDelta(pos) => (pos.y / 40.0) as f32,
        };
        if scroll == 0.0 {
            return;
        }
        let Some(game) = self.game.as_ref() else {
            return;
        };
        let next = if scroll > 0.0 {
            (game.hotbar + 8) % 9
        } else {
            (game.hotbar + 1) % 9
        };
        self.select_hotbar(next);
    }

    // ------------------------------------------------------------------
    // Winit events
    // ------------------------------------------------------------------

    fn handle_event(&mut self, event: &Event<()>, elwt: &EventLoopWindowTarget<()>) {
        if let Event::WindowEvent { window_id, event } = event {
            if *window_id != self.window.id() {
                return;
            }
            match event {
                WindowEvent::CloseRequested => {
                    self.stop_session();
                    elwt.exit();
                }
                WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                    self.gpu.resize(size.width, size.height);
                    self.renderer
                        .resize(&self.gpu.device, size.width, size.height);
                    self.ui_scale = ui::ui_scale(size.width as f32, size.height as f32);
                    self.view_w = size.width as f32 / self.ui_scale;
                    self.view_h = size.height as f32 / self.ui_scale;
                    self.sync_capture();
                }
                WindowEvent::Focused(false) => {
                    self.input.clear();
                }
                WindowEvent::KeyboardInput { event: key, .. } => {
                    self.handle_key(key);
                }
                WindowEvent::CursorMoved { position, .. } => {
                    self.mouse_virtual = (
                        (position.x as f32) / self.ui_scale,
                        (position.y as f32) / self.ui_scale,
                    );
                    if self.captured && self.menu.in_game() {
                        if let Some(last) = self.last_mouse {
                            let dx = position.x - last.x;
                            let dy = position.y - last.y;
                            let (dyaw, dpitch) =
                                crate::input::mouse_look_delta(dx, dy, self.sensitivity);
                            if let Some(game) = self.game.as_mut() {
                                game.rotate(dyaw, dpitch);
                            }
                        }
                        self.last_mouse = Some(*position);
                    } else {
                        self.last_mouse = Some(*position);
                    }
                }
                WindowEvent::MouseInput { state, button, .. } => {
                    self.on_mouse_button(*state, *button);
                }
                WindowEvent::MouseWheel { delta, .. } => {
                    self.on_mouse_wheel(*delta);
                }
                WindowEvent::RedrawRequested => {
                    self.render();
                }
                _ => {}
            }
        }
    }

    fn about_to_wait(&mut self, elwt: &EventLoopWindowTarget<()>) {
        if self.quit {
            self.stop_session();
            elwt.exit();
            return;
        }
        self.poll_network();
        let now = Instant::now();
        if now >= self.next_tick {
            let behind = now.duration_since(self.next_tick);
            if behind > Duration::from_millis(250) {
                self.next_tick = now + TICK;
            } else {
                self.next_tick += TICK;
            }
            self.do_tick();
        }
        elwt.set_control_flow(ControlFlow::WaitUntil(self.next_tick));
        self.window.request_redraw();
    }

    // ------------------------------------------------------------------
    // Simulation tick
    // ------------------------------------------------------------------

    fn do_tick(&mut self) {
        // Background music scheduler follows the current screen.
        if self.menu.in_game() {
            self.audio.tick_music(MusicState::Game, true);
        } else {
            self.audio.tick_music(
                MusicState::Menu,
                matches!(self.menu.screen, Screen::Title { .. }),
            );
        }

        let send_movement = self.menu.in_game();
        let active = send_movement && self.captured;
        let input: MoveInput = self.input.move_input(active);

        if let Some(game) = self.game.as_mut() {
            let mut out: Vec<sbk::Packet> = Vec::new();
            game.tick(&input, send_movement, &mut out);
            if let Some(session) = &self.session {
                session.send_all(out);
            }
            let eye = game.eye_position();
            self.audio.update_listener(Listener::new(
                Vec3::new(eye.x as f32, eye.y as f32, eye.z as f32),
                game.player.yaw,
                game.player.pitch,
            ));
            let cues = game.take_sounds();
            for cue in cues {
                self.play_sound(&cue);
            }
            self.sync_chunks();
        }
    }

    fn play_sound(&mut self, cue: &SoundCue) {
        match cue.pos {
            Some([x, y, z]) => {
                self.audio
                    .play_sound(&cue.name, Some(Vec3::new(x, y, z)), cue.volume, cue.pitch);
            }
            None => {
                self.audio.play_ui_sound(&cue.name, cue.volume, cue.pitch);
            }
        }
    }

    fn sync_chunks(&mut self) {
        let Some(game) = self.game.as_mut() else {
            return;
        };
        if game.world_generation != self.world_generation_seen {
            self.world_generation_seen = game.world_generation;
            self.loaded_chunks.clear();
            self.renderer.clear_chunks();
            let positions: Vec<ChunkPos> = game.world.positions().collect();
            for pos in positions {
                game.dirty_chunks.insert(pos);
                game.dirty_chunks.insert(ChunkPos::new(pos.x - 1, pos.z));
                game.dirty_chunks.insert(ChunkPos::new(pos.x + 1, pos.z));
                game.dirty_chunks.insert(ChunkPos::new(pos.x, pos.z - 1));
                game.dirty_chunks.insert(ChunkPos::new(pos.x, pos.z + 1));
            }
        }
        let dirty = game.take_dirty_chunks();
        if !dirty.is_empty() {
            let sampler = WorldSampler::new(&game.world);
            let world = &game.world;
            for pos in dirty {
                if world.chunk(pos).is_none() {
                    if self.loaded_chunks.remove(&pos) {
                        self.renderer.remove_chunk(pos);
                    }
                    continue;
                };
                let mesh = mesh_chunk(&sampler, pos, &self.atlas);
                if mesh.is_empty() {
                    if self.loaded_chunks.remove(&pos) {
                        self.renderer.remove_chunk(pos);
                    }
                } else {
                    self.renderer.upload_chunk(&self.gpu.device, pos, &mesh);
                    self.loaded_chunks.insert(pos);
                }
            }
        }
        // Unload GPU meshes that are far outside the view distance.
        let center = game.player_chunk();
        let limit = self.config.view_distance.clamp(2, 16) + 2;
        let stale: Vec<ChunkPos> = self
            .loaded_chunks
            .iter()
            .copied()
            .filter(|c| (c.x - center.x).abs() > limit || (c.z - center.z).abs() > limit)
            .collect();
        for pos in stale {
            self.renderer.remove_chunk(pos);
            self.loaded_chunks.remove(&pos);
        }
    }

    // ------------------------------------------------------------------
    // Rendering
    // ------------------------------------------------------------------

    fn render(&mut self) {
        self.poll_network();
        let (width, height) = self.gpu.size();
        if width == 0 || height == 0 {
            return;
        }
        self.frame_count += 1;
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_fps_time).as_secs_f32();
        if elapsed >= 0.5 {
            self.hud.fps = self.frame_count as f32 / elapsed;
            self.frame_count = 0;
            self.last_fps_time = now;
        }

        let mut ui = self.renderer.make_ui(self.view_w, self.view_h);
        ui::draw(&mut ui, &self.menu, self.game.as_ref(), &self.hud);

        let aspect = width as f32 / height as f32;
        let render_distance = self.config.view_distance.clamp(2, 16) as u8;
        let mut boxes: Vec<EntityBox> = Vec::new();
        let world_ready = self.game.as_ref().is_some_and(|g| g.joined);
        let stats = if let Some(game) = self.game.as_ref().filter(|_| world_ready) {
            let eye = game.player.eye_position();
            let mut camera = Camera::new(
                Vec3::new(eye.x as f32, eye.y as f32, eye.z as f32),
                game.player.yaw,
                game.player.pitch,
                aspect,
            );
            camera.far = render_distance as f32 * 16.0 + 64.0;
            let mut scene = FrameScene::new(camera);
            scene.time_ticks = game.world_time.rem_euclid(24_000) as u64;
            scene.render_distance = render_distance;
            scene.render_sky = true;
            scene.fog_color = [0.56, 0.72, 0.96];
            if self.menu.in_game() {
                scene.outline = game.target.map(|hit| (hit.pos, hit.face));
            }
            for entity in game.entities.values() {
                let color = match entity.kind {
                    crate::game::RemoteKind::Player => [0.2, 0.9, 1.0, 0.9],
                    crate::game::RemoteKind::Mob(_) => [1.0, 0.3, 0.3, 0.9],
                    crate::game::RemoteKind::Item => [1.0, 0.9, 0.3, 0.9],
                    crate::game::RemoteKind::XpOrb => [0.4, 1.0, 0.4, 0.9],
                    _ => [0.85, 0.85, 0.85, 0.8],
                };
                let (w, h) = match entity.kind {
                    crate::game::RemoteKind::Player => (0.6, 1.8),
                    crate::game::RemoteKind::Mob(_) => (0.8, 1.4),
                    _ => (0.4, 0.4),
                };
                boxes.push(EntityBox::from_entity(
                    Vec3::new(
                        entity.pos.x as f32,
                        entity.pos.y as f32,
                        entity.pos.z as f32,
                    ),
                    w,
                    h,
                    color,
                ));
            }
            scene.entities = &boxes;
            self.gpu.render(&mut self.renderer, &scene, Some(&ui), None)
        } else {
            let mut scene = FrameScene::new(Camera {
                aspect,
                ..Camera::default()
            });
            scene.render_sky = false;
            scene.fog_color = [0.035, 0.045, 0.08];
            self.gpu.render(&mut self.renderer, &scene, Some(&ui), None)
        };
        tracing::trace!(
            "frame: {} chunks drawn / {}, {} triangles, {} draw calls",
            stats.chunks_drawn,
            stats.chunks_total,
            stats.triangles,
            stats.draw_calls
        );
    }
}

impl Drop for App {
    fn drop(&mut self) {
        if let Some(mut session) = self.session.take() {
            session.disconnect();
            session.join();
        }
    }
}
