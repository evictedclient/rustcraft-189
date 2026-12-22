//! Transport-agnostic server game core: players, world ticks, chunks, chat and
//! block edits. All output is queued on per-player unbounded channels so the
//! network layer can own the socket without holding the core lock.

use crate::config::ServerConfig;
use glam::DVec3;
use rc_core::{block_registry, Aabb, BlockPos, BlockState, ChunkPos, Direction, GameMode};
use rc_physics::{
    block_break_ticks, block_reach, can_place_at, distance_to_aabb, placement_position, DigParams,
    PLAYER_EYE_HEIGHT,
};
use rc_proto::packets::play::clientbound as cbk;
use rc_proto::packets::play::serverbound as sbk;
use rc_proto::{
    ClientboundPacket, EntityMetadata, EntityMetadataEntry, MetadataValue, Slot, Vec3i16, Writer,
};
use rc_world::{Chunk, World};
use std::collections::{HashMap, HashSet};
use std::time::Instant;
use tokio::sync::mpsc;
use tracing::{debug, info, warn};
use uuid::Uuid;

/// Keep-alive timeout: 30 seconds (600 ticks) without a reply.
pub const KEEPALIVE_TIMEOUT_TICKS: u64 = 600;
/// Height used for eye-position reach checks.
const EYE_HEIGHT: f64 = PLAYER_EYE_HEIGHT;
/// Player collision box width/height for placement checks.
const PLAYER_WIDTH: f64 = 0.6;
const PLAYER_HEIGHT: f64 = 1.8;

fn cb(packet: cbk::Packet) -> ClientboundPacket {
    ClientboundPacket::Play(packet)
}

/// Encode a plain chat component as JSON.
pub fn chat_text(text: impl Into<String>) -> String {
    let text: String = text.into();
    serde_json::to_string(&serde_json::json!({ "text": text }))
        .unwrap_or_else(|_| String::from("{\"text\":\"\"}"))
}

fn yaw_byte(yaw: f32) -> i8 {
    let yaw = yaw.rem_euclid(360.0);
    (yaw * 256.0 / 360.0) as u8 as i8
}

fn pitch_byte(pitch: f32) -> i8 {
    let pitch = pitch.clamp(-90.0, 90.0);
    (pitch * 256.0 / 360.0) as i8
}

/// Build the protocol 47 `map_chunk` packet body for a chunk column.
///
/// Sections are written in ascending Y order. Each included section carries
/// 4096 block ids, 2048 metadata bytes, 2048 block-light bytes and 2048
/// sky-light bytes; the 256-byte biome array follows when `ground_up` is set.
pub fn build_chunk_packet(chunk: &Chunk) -> cbk::MapChunk {
    let mut bit_map = 0u16;
    let mut data = Vec::new();
    for section_y in 0..16usize {
        let Some(section) = chunk.get_section(section_y) else {
            continue;
        };
        if section.is_completely_empty() {
            continue;
        }
        bit_map |= 1u16 << section_y;
        data.extend_from_slice(section.blocks());
        data.extend_from_slice(section.metadata());
        data.extend_from_slice(section.block_light());
        data.extend_from_slice(section.sky_light());
    }
    data.extend_from_slice(chunk.biomes());
    let pos = chunk.pos();
    cbk::MapChunk {
        x: pos.x,
        z: pos.z,
        ground_up: true,
        bit_map,
        chunk_data: data,
    }
}

fn abilities_flags(mode: GameMode) -> i8 {
    match mode {
        GameMode::Creative => 0x0c,  // allow flying | creative mode
        GameMode::Spectator => 0x0f, // invulnerable | flying | allow flying | creative
        GameMode::Survival | GameMode::Adventure => 0x00,
    }
}

/// One connected player in Play state.
pub(crate) struct Player {
    pub entity_id: i32,
    pub uuid: Uuid,
    pub name: String,
    pub tx: mpsc::UnboundedSender<ClientboundPacket>,
    pub pos: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub game_mode: GameMode,
    pub view_distance: i32,
    pub chunks_center: ChunkPos,
    pub chunks_sent: HashSet<ChunkPos>,
    pub inventory: Vec<Slot>,
    pub hotbar: u8,
    pub flags: u8,
    pub last_move: Instant,
    pub last_keepalive_sent: u64,
    pub keepalive_pending: Option<u64>,
    pub dig_start: Option<(BlockPos, u64)>,
}

impl Player {
    fn eye(&self) -> DVec3 {
        self.pos + DVec3::new(0.0, EYE_HEIGHT, 0.0)
    }

    fn held(&self) -> Slot {
        self.inventory
            .get(36 + self.hotbar as usize)
            .cloned()
            .unwrap_or_default()
    }

    fn metadata(&self) -> EntityMetadata {
        EntityMetadata(vec![
            EntityMetadataEntry {
                key: 0,
                value: MetadataValue::Byte(self.flags as i8),
            },
            EntityMetadataEntry {
                key: 1,
                value: MetadataValue::Short(300),
            },
            EntityMetadataEntry {
                key: 2,
                value: MetadataValue::String(self.name.clone()),
            },
            EntityMetadataEntry {
                key: 6,
                value: MetadataValue::Float(20.0),
            },
            EntityMetadataEntry {
                key: 10,
                value: MetadataValue::Byte(0x7f),
            },
        ])
    }

    fn info_entry(&self) -> cbk::PlayerInfoEntry {
        cbk::PlayerInfoEntry {
            uuid: self.uuid,
            data: cbk::PlayerInfoEntryData::AddPlayer {
                name: self.name.clone(),
                properties: Vec::new(),
                gamemode: self.game_mode.as_u8() as i32,
                ping: 0,
                display_name: None,
            },
        }
    }

    fn named_spawn(&self) -> cbk::NamedEntitySpawn {
        cbk::NamedEntitySpawn {
            entity_id: self.entity_id,
            player_uuid: self.uuid,
            x: (self.pos.x * 32.0).floor() as i32,
            y: (self.pos.y * 32.0).floor() as i32,
            z: (self.pos.z * 32.0).floor() as i32,
            yaw: yaw_byte(self.yaw),
            pitch: pitch_byte(self.pitch),
            current_item: 0,
            metadata: self.metadata(),
        }
    }
}

/// The complete server simulation. Protected by a mutex in the network layer.
pub(crate) struct ServerCore {
    pub config: ServerConfig,
    pub world: World,
    pub players: HashMap<i32, Player>,
    pub next_entity_id: i32,
    pub tick: u64,
    pub has_storage: bool,
}

impl ServerCore {
    /// Create the core and resolve the world spawn point.
    pub fn new(config: ServerConfig) -> anyhow::Result<Self> {
        let seed = config.seed.unwrap_or(0);
        let world = match &config.world {
            Some(dir) if dir.join("level.dat").is_file() => World::open(dir)?,
            Some(dir) => World::create(dir, &config.world_name, seed)?,
            None => World::new(seed),
        };
        let has_storage = config.world.is_some();
        let mut core = Self {
            config,
            world,
            players: HashMap::new(),
            next_entity_id: 1,
            tick: 0,
            has_storage,
        };
        // A brand-new world starts with the placeholder spawn (0, 64, 0).
        if core.world.spawn_point() == BlockPos::new(0, 64, 0) {
            let spawn = core.world.find_spawn_point();
            core.world.set_spawn_point(spawn);
            if core.has_storage {
                if let Err(e) = core.world.save_level() {
                    warn!("could not save level.dat: {e}");
                }
            }
        }
        let spawn_chunk = ChunkPos::containing(core.world.spawn_point());
        core.world.ensure_chunk(spawn_chunk);
        Ok(core)
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }

    // ---------------------------------------------------------------------
    // Broadcast helpers
    // ---------------------------------------------------------------------

    fn send_all(&self, packet: &ClientboundPacket) {
        for player in self.players.values() {
            let _ = player.tx.send(packet.clone());
        }
    }

    fn send_except(&self, skip_entity: i32, packet: &ClientboundPacket) {
        for (id, player) in &self.players {
            if *id != skip_entity {
                let _ = player.tx.send(packet.clone());
            }
        }
    }

    fn chat_component(text: impl Into<String>) -> cbk::Chat {
        cbk::Chat {
            message: chat_text(text),
            position: 0,
        }
    }

    pub fn system_message(&self, entity_id: i32, text: impl Into<String>) {
        if let Some(player) = self.players.get(&entity_id) {
            let _ = player.tx.send(cb(cbk::Packet::Chat(cbk::Chat {
                message: chat_text(text),
                position: 1,
            })));
        }
    }

    // ---------------------------------------------------------------------
    // Join / leave
    // ---------------------------------------------------------------------

    /// Register a player, queue the full join sequence and announce the player
    /// to everyone else. Returns the assigned entity id.
    pub fn add_player(
        &mut self,
        name: String,
        uuid: Uuid,
        tx: mpsc::UnboundedSender<ClientboundPacket>,
    ) -> i32 {
        let entity_id = self.next_entity_id;
        self.next_entity_id = self.next_entity_id.wrapping_add(1).max(1);
        let spawn = self.world.spawn_point();
        let pos = DVec3::new(spawn.x as f64 + 0.5, spawn.y as f64, spawn.z as f64 + 0.5);
        let spawn_chunk = ChunkPos::containing(spawn);
        let game_mode = self.config.game_mode;
        let view_distance = self.config.effective_view_distance();
        let difficulty = self.config.effective_difficulty();
        let player = Player {
            entity_id,
            uuid,
            name: name.clone(),
            tx,
            pos,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: false,
            game_mode,
            view_distance,
            chunks_center: spawn_chunk,
            chunks_sent: HashSet::new(),
            inventory: vec![Slot::empty(); 45],
            hotbar: 0,
            flags: 0,
            last_move: Instant::now(),
            last_keepalive_sent: 0,
            keepalive_pending: None,
            dig_start: None,
        };
        self.players.insert(entity_id, player);

        let spawn_chunk_packet = {
            let chunk = self.world.ensure_chunk(spawn_chunk);
            build_chunk_packet(chunk)
        };
        let all_info: Vec<cbk::PlayerInfoEntry> =
            self.players.values().map(Player::info_entry).collect();
        let existing: Vec<i32> = self
            .players
            .keys()
            .copied()
            .filter(|id| *id != entity_id)
            .collect();
        let existing_spawns: Vec<cbk::NamedEntitySpawn> = existing
            .iter()
            .filter_map(|id| self.players.get(id).map(Player::named_spawn))
            .collect();
        let new_entry = self.players.get(&entity_id).unwrap().info_entry();
        let new_spawn = self.players.get(&entity_id).unwrap().named_spawn();

        // Join sequence for the new player.
        {
            let player = self.players.get_mut(&entity_id).unwrap();
            let tx = &player.tx;
            let send = |packet: ClientboundPacket| {
                let _ = tx.send(packet);
            };
            send(cb(cbk::Packet::Login(cbk::Login {
                entity_id,
                game_mode: game_mode.as_u8(),
                dimension: 0,
                difficulty,
                max_players: self.config.max_players.min(255) as u8,
                level_type: String::from("default"),
                reduced_debug_info: false,
            })));
            send(cb(cbk::Packet::Difficulty(cbk::Difficulty { difficulty })));
            send(cb(cbk::Packet::SpawnPosition(cbk::SpawnPosition {
                location: spawn,
            })));
            send(cb(cbk::Packet::Abilities(cbk::Abilities {
                flags: abilities_flags(game_mode),
                flying_speed: 0.05,
                walking_speed: 0.1,
            })));
            send(cb(cbk::Packet::WindowItems(cbk::WindowItems {
                window_id: 0,
                items: vec![Slot::empty(); 45],
            })));
            send(cb(cbk::Packet::HeldItemSlot(cbk::HeldItemSlot { slot: 0 })));
            send(cb(cbk::Packet::UpdateHealth(cbk::UpdateHealth {
                health: 20.0,
                food: 20,
                food_saturation: 5.0,
            })));
            send(cb(cbk::Packet::UpdateTime(cbk::UpdateTime {
                age: self.world.time(),
                time: self.world.day_time(),
            })));
            let mut brand = Writer::new();
            let _ = brand.write_string("rustcraft");
            send(cb(cbk::Packet::CustomPayload(cbk::CustomPayload {
                channel: String::from("MC|Brand"),
                data: brand.into_inner(),
            })));
            send(cb(cbk::Packet::PlayerInfo(cbk::PlayerInfo {
                action: 0,
                data: all_info,
            })));
            for spawn_packet in existing_spawns {
                send(cb(cbk::Packet::NamedEntitySpawn(spawn_packet)));
            }
            send(cb(cbk::Packet::MapChunk(spawn_chunk_packet)));
            player.chunks_sent.insert(spawn_chunk);
        }

        // Announce the new player to everyone already online.
        if !existing.is_empty() {
            let info = cb(cbk::Packet::PlayerInfo(cbk::PlayerInfo {
                action: 0,
                data: vec![new_entry],
            }));
            let spawn_packet = cb(cbk::Packet::NamedEntitySpawn(new_spawn));
            for id in &existing {
                if let Some(player) = self.players.get(id) {
                    let _ = player.tx.send(info.clone());
                    let _ = player.tx.send(spawn_packet.clone());
                }
            }
        }
        info!("{name} joined the game ({entity_id})");
        entity_id
    }

    /// Remove a player and tell the remaining players.
    pub fn remove_player(&mut self, entity_id: i32) -> bool {
        let Some(player) = self.players.remove(&entity_id) else {
            return false;
        };
        let info = cb(cbk::Packet::PlayerInfo(cbk::PlayerInfo {
            action: 4,
            data: vec![cbk::PlayerInfoEntry {
                uuid: player.uuid,
                data: cbk::PlayerInfoEntryData::RemovePlayer,
            }],
        }));
        let destroy = cb(cbk::Packet::EntityDestroy(cbk::EntityDestroy {
            entity_ids: vec![entity_id],
        }));
        for other in self.players.values() {
            let _ = other.tx.send(info.clone());
            let _ = other.tx.send(destroy.clone());
        }
        info!("{} left the game", player.name);
        true
    }

    /// Send a disconnect message to every player and drop their channels.
    pub fn kick_all(&mut self, reason: &str) {
        let packet = cb(cbk::Packet::KickDisconnect(cbk::KickDisconnect {
            reason: chat_text(reason),
        }));
        for player in self.players.values() {
            let _ = player.tx.send(packet.clone());
        }
        self.players.clear();
    }

    /// Save dirty chunks and `level.dat` when the world is persistent.
    pub fn save_world(&mut self) {
        if !self.has_storage {
            return;
        }
        match self.world.save_dirty() {
            Ok(saved) => info!("saved {saved} chunks"),
            Err(e) => warn!("world save failed: {e}"),
        }
    }

    // ---------------------------------------------------------------------
    // Tick loop
    // ---------------------------------------------------------------------

    /// Advance the server simulation by one tick (50 ms).
    pub fn tick(&mut self) {
        self.tick = self.tick.wrapping_add(1);
        let _ = self.world.tick();

        if self.tick % 20 == 0 {
            let packet = cb(cbk::Packet::UpdateTime(cbk::UpdateTime {
                age: self.world.time(),
                time: self.world.day_time(),
            }));
            self.send_all(&packet);
        }

        let keep_alive_interval = self.config.keep_alive_interval.max(1) as u64;
        if self.tick % keep_alive_interval == 0 {
            let mut timed_out = Vec::new();
            for player in self.players.values_mut() {
                if let Some(sent) = player.keepalive_pending {
                    if self.tick.saturating_sub(sent) > KEEPALIVE_TIMEOUT_TICKS {
                        timed_out.push(player.entity_id);
                        continue;
                    }
                }
                player.keepalive_pending = Some(self.tick);
                player.last_keepalive_sent = self.tick;
                let _ = player.tx.send(cb(cbk::Packet::KeepAlive(cbk::KeepAlive {
                    keep_alive_id: self.tick as i32,
                })));
            }
            for entity_id in timed_out {
                if let Some(player) = self.players.get(&entity_id) {
                    let _ = player
                        .tx
                        .send(cb(cbk::Packet::KickDisconnect(cbk::KickDisconnect {
                            reason: chat_text("Timed out"),
                        })));
                }
                self.remove_player(entity_id);
            }
        }

        let ids: Vec<i32> = self.players.keys().copied().collect();
        for entity_id in ids {
            self.stream_chunks(entity_id);
        }

        let interval = self.config.autosave_interval as u64;
        if self.has_storage && interval > 0 && self.tick % interval == 0 {
            if let Err(e) = self.world.save_dirty() {
                warn!("autosave failed: {e}");
            }
        }
    }

    fn stream_chunks(&mut self, entity_id: i32) {
        let Some(player) = self.players.get(&entity_id) else {
            return;
        };
        let center = ChunkPos::containing(BlockPos::new(
            player.pos.x.floor() as i32,
            64,
            player.pos.z.floor() as i32,
        ));
        let view_distance = player.view_distance.clamp(2, 16);
        if player.chunks_center != center {
            let player = self.players.get_mut(&entity_id).unwrap();
            player.chunks_center = center;
            player.chunks_sent.retain(|pos| {
                (pos.x - center.x).abs() <= view_distance + 2
                    && (pos.z - center.z).abs() <= view_distance + 2
            });
        }

        let mut needed: Vec<ChunkPos> = Vec::new();
        {
            let player = self.players.get(&entity_id).unwrap();
            for dz in -view_distance..=view_distance {
                for dx in -view_distance..=view_distance {
                    let pos = ChunkPos::new(center.x + dx, center.z + dz);
                    if !player.chunks_sent.contains(&pos) {
                        needed.push(pos);
                    }
                }
            }
        }
        needed.sort_by_key(|pos| {
            let dx = pos.x - center.x;
            let dz = pos.z - center.z;
            (dx * dx + dz * dz, pos.x, pos.z)
        });

        let limit = self.config.chunks_per_tick.max(1);
        for pos in needed.into_iter().take(limit) {
            let packet = {
                let chunk = self.world.ensure_chunk(pos);
                build_chunk_packet(chunk)
            };
            if let Some(player) = self.players.get_mut(&entity_id) {
                let _ = player.tx.send(cb(cbk::Packet::MapChunk(packet)));
                player.chunks_sent.insert(pos);
            }
        }
    }

    // ---------------------------------------------------------------------
    // Inbound packets
    // ---------------------------------------------------------------------

    /// Handle one serverbound Play packet from `entity_id`.
    pub fn handle_packet(&mut self, entity_id: i32, packet: sbk::Packet) {
        if !self.players.contains_key(&entity_id) {
            return;
        }
        match packet {
            sbk::Packet::KeepAlive(p) => {
                debug!("keep alive reply {entity_id}: {}", p.keep_alive_id);
                if let Some(player) = self.players.get_mut(&entity_id) {
                    player.keepalive_pending = None;
                }
            }
            sbk::Packet::Chat(p) => self.handle_chat(entity_id, p.message),
            sbk::Packet::UseEntity(_) => {}
            sbk::Packet::Flying(p) => {
                self.handle_movement(entity_id, None, None, None, Some(p.on_ground));
            }
            sbk::Packet::Position(p) => {
                self.handle_movement(
                    entity_id,
                    Some(DVec3::new(p.x, p.y, p.z)),
                    None,
                    None,
                    Some(p.on_ground),
                );
            }
            sbk::Packet::Look(p) => {
                self.handle_movement(
                    entity_id,
                    None,
                    Some(p.yaw),
                    Some(p.pitch),
                    Some(p.on_ground),
                );
            }
            sbk::Packet::PositionLook(p) => {
                self.handle_movement(
                    entity_id,
                    Some(DVec3::new(p.x, p.y, p.z)),
                    Some(p.yaw),
                    Some(p.pitch),
                    Some(p.on_ground),
                );
            }
            sbk::Packet::BlockDig(p) => self.handle_block_dig(entity_id, p),
            sbk::Packet::BlockPlace(p) => self.handle_block_place(entity_id, p),
            sbk::Packet::HeldItemSlot(p) => self.handle_held_item_slot(entity_id, p.slot_id),
            sbk::Packet::ArmAnimation(_) => {
                let packet = cb(cbk::Packet::Animation(cbk::Animation {
                    entity_id,
                    animation: 0,
                }));
                self.send_except(entity_id, &packet);
            }
            sbk::Packet::EntityAction(p) => {
                let changed = if let Some(player) = self.players.get_mut(&entity_id) {
                    match p.action_id {
                        0 => {
                            player.flags |= 0x02;
                            true
                        }
                        1 => {
                            player.flags &= !0x02;
                            true
                        }
                        3 => {
                            player.flags |= 0x08;
                            true
                        }
                        4 => {
                            player.flags &= !0x08;
                            true
                        }
                        _ => false,
                    }
                } else {
                    false
                };
                if changed {
                    if let Some(flags) = self.players.get(&entity_id).map(|p| p.flags) {
                        let packet = cb(cbk::Packet::EntityMetadata(cbk::EntityMetadata {
                            entity_id,
                            metadata: EntityMetadata(vec![EntityMetadataEntry {
                                key: 0,
                                value: MetadataValue::Byte(flags as i8),
                            }]),
                        }));
                        self.send_except(entity_id, &packet);
                    }
                }
            }
            sbk::Packet::SteerVehicle(_)
            | sbk::Packet::CloseWindow(_)
            | sbk::Packet::Transaction(_)
            | sbk::Packet::EnchantItem(_)
            | sbk::Packet::UpdateSign(_)
            | sbk::Packet::Abilities(_)
            | sbk::Packet::TabComplete(_)
            | sbk::Packet::ClientCommand(_)
            | sbk::Packet::CustomPayload(_)
            | sbk::Packet::Spectate(_)
            | sbk::Packet::ResourcePackReceive(_) => {}
            sbk::Packet::WindowClick(p) => {
                if let Some(player) = self.players.get(&entity_id) {
                    let _ = player
                        .tx
                        .send(cb(cbk::Packet::Transaction(cbk::Transaction {
                            window_id: p.window_id as i8,
                            action: p.action,
                            accepted: true,
                        })));
                }
            }
            sbk::Packet::SetCreativeSlot(p) => {
                self.handle_set_creative_slot(entity_id, p.slot, p.item);
            }
            sbk::Packet::Settings(p) => {
                if let Some(player) = self.players.get_mut(&entity_id) {
                    let vd = p.view_distance as i32;
                    if vd > 0 {
                        player.view_distance = vd.clamp(2, 16);
                    }
                }
            }
        }
    }

    fn handle_movement(
        &mut self,
        entity_id: i32,
        new_position: Option<DVec3>,
        new_yaw: Option<f32>,
        new_pitch: Option<f32>,
        on_ground: Option<bool>,
    ) {
        let now = Instant::now();
        let old_pos;
        let old_yaw;
        let old_pitch;
        let mut new_pos;
        let correction;
        let mut yaw;
        let mut pitch;
        {
            let Some(player) = self.players.get_mut(&entity_id) else {
                return;
            };
            old_pos = player.pos;
            old_yaw = player.yaw;
            old_pitch = player.pitch;
            if let Some(yaw_in) = new_yaw {
                if yaw_in.is_finite() {
                    player.yaw = yaw_in.rem_euclid(360.0);
                }
            }
            if let Some(pitch_in) = new_pitch {
                if pitch_in.is_finite() {
                    player.pitch = pitch_in.clamp(-90.0, 90.0);
                }
            }
            yaw = player.yaw;
            pitch = player.pitch;
            new_pos = player.pos;
            correction = false;

            if let Some(target) = new_position {
                let finite = target.x.is_finite() && target.y.is_finite() && target.z.is_finite();
                let elapsed = now
                    .duration_since(player.last_move)
                    .as_secs_f64()
                    .clamp(0.0, 1.0);
                let ticks = elapsed * 20.0;
                let speed_scale = if player.game_mode == GameMode::Spectator {
                    2.0
                } else {
                    1.0
                };
                let dxz = ((target.x - old_pos.x).powi(2) + (target.z - old_pos.z).powi(2)).sqrt();
                let dy = target.y - old_pos.y;
                let max_horizontal = 0.75 + 0.65 * ticks * speed_scale;
                let max_up = 0.75 + 1.0 * ticks * speed_scale;
                let max_down = 0.75 + 4.5 * ticks * speed_scale;
                let y_ok = target.y > -32.0 && target.y < 320.0;
                let accepted =
                    finite && y_ok && dxz <= max_horizontal && dy <= max_up && -dy <= max_down;
                if accepted {
                    player.pos = target;
                    player.last_move = now;
                    new_pos = target;
                    if let Some(g) = on_ground {
                        player.on_ground = g;
                    }
                    yaw = player.yaw;
                    pitch = player.pitch;
                } else {
                    // Reject the movement and snap the client back.
                    player.last_move = now;
                    if let Some(ground) = on_ground {
                        let _ = ground;
                    }
                    let corr = cb(cbk::Packet::Position(cbk::Position {
                        x: player.pos.x,
                        y: player.pos.y,
                        z: player.pos.z,
                        yaw: player.yaw,
                        pitch: player.pitch,
                        flags: 0,
                    }));
                    let _ = player.tx.send(corr);
                    return;
                }
            } else if let Some(ground) = on_ground {
                player.on_ground = ground;
            }
        }

        if new_position.is_none() {
            // Look/Flying-only packets do not reset the movement budget clock.
        }
        let moved = new_pos != old_pos;
        let rotated = (yaw - old_yaw).abs() > 1e-4 || (pitch - old_pitch).abs() > 1e-4;
        if !moved && !rotated {
            return;
        }
        let _ = correction;
        let on_ground = self
            .players
            .get(&entity_id)
            .map(|p| p.on_ground)
            .unwrap_or(false);
        let yaw_b = yaw_byte(yaw);
        let pitch_b = pitch_byte(pitch);
        let (move_packet, head_packet) = if moved {
            let delta = new_pos - old_pos;
            if delta.x.abs() <= 3.9 && delta.y.abs() <= 3.9 && delta.z.abs() <= 3.9 {
                let dx = (delta.x * 32.0).round() as i8;
                let dy = (delta.y * 32.0).round() as i8;
                let dz = (delta.z * 32.0).round() as i8;
                if rotated {
                    (
                        Some(cb(cbk::Packet::EntityMoveLook(cbk::EntityMoveLook {
                            entity_id,
                            d_x: dx,
                            d_y: dy,
                            d_z: dz,
                            yaw: yaw_b,
                            pitch: pitch_b,
                            on_ground,
                        }))),
                        Some(cb(cbk::Packet::EntityHeadRotation(
                            cbk::EntityHeadRotation {
                                entity_id,
                                head_yaw: yaw_b,
                            },
                        ))),
                    )
                } else {
                    (
                        Some(cb(cbk::Packet::RelEntityMove(cbk::RelEntityMove {
                            entity_id,
                            d_x: dx,
                            d_y: dy,
                            d_z: dz,
                            on_ground,
                        }))),
                        None,
                    )
                }
            } else {
                (
                    Some(cb(cbk::Packet::EntityTeleport(cbk::EntityTeleport {
                        entity_id,
                        x: (new_pos.x * 32.0).floor() as i32,
                        y: (new_pos.y * 32.0).floor() as i32,
                        z: (new_pos.z * 32.0).floor() as i32,
                        yaw: yaw_b,
                        pitch: pitch_b,
                        on_ground,
                    }))),
                    Some(cb(cbk::Packet::EntityHeadRotation(
                        cbk::EntityHeadRotation {
                            entity_id,
                            head_yaw: yaw_b,
                        },
                    ))),
                )
            }
        } else {
            (
                Some(cb(cbk::Packet::EntityLook(cbk::EntityLook {
                    entity_id,
                    yaw: yaw_b,
                    pitch: pitch_b,
                    on_ground,
                }))),
                Some(cb(cbk::Packet::EntityHeadRotation(
                    cbk::EntityHeadRotation {
                        entity_id,
                        head_yaw: yaw_b,
                    },
                ))),
            )
        };
        if let Some(packet) = move_packet {
            self.send_except(entity_id, &packet);
        }
        if rotated {
            if let Some(packet) = head_packet {
                self.send_except(entity_id, &packet);
            }
        }
    }

    fn reach_ok(eye: DVec3, pos: BlockPos, mode: GameMode) -> bool {
        let distance = distance_to_aabb(eye, Aabb::unit_block(pos.x, pos.y, pos.z));
        distance <= block_reach(mode) + 0.25
    }

    fn break_block(&mut self, pos: BlockPos) {
        let old = self.world.set_block(pos, BlockState::AIR);
        if old.is_air() {
            return;
        }
        let change = cb(cbk::Packet::BlockChange(cbk::BlockChange {
            location: pos,
            type_: 0,
        }));
        let effect = cb(cbk::Packet::WorldEvent(cbk::WorldEvent {
            effect_id: 2001,
            location: pos,
            data: (old.id() as i32) | ((old.meta() as i32) << 12),
            global: false,
        }));
        self.send_all(&change);
        self.send_all(&effect);
    }

    fn handle_block_dig(&mut self, entity_id: i32, p: sbk::BlockDig) {
        let Some(player) = self.players.get(&entity_id) else {
            return;
        };
        let eye = player.eye();
        let mode = player.game_mode;
        if !Self::reach_ok(eye, p.location, mode) {
            return;
        }
        let state = self.world.get_block(p.location);
        match p.status {
            0 => {
                // Start digging.
                if state.is_air() {
                    return;
                }
                let Some(def) = state.def() else {
                    return;
                };
                if !def.diggable || def.hardness < 0.0 {
                    return;
                }
                if mode == GameMode::Creative {
                    self.break_block(p.location);
                } else {
                    let tick = self.tick;
                    if let Some(player) = self.players.get_mut(&entity_id) {
                        player.dig_start = Some((p.location, tick));
                    }
                }
            }
            1 => {
                // Cancel digging.
                if let Some(player) = self.players.get_mut(&entity_id) {
                    player.dig_start = None;
                }
            }
            2 => {
                // Finish digging.
                if state.is_air() {
                    return;
                }
                let Some(def) = state.def() else {
                    return;
                };
                if !def.diggable || def.hardness < 0.0 {
                    return;
                }
                let mut allowed = false;
                match mode {
                    GameMode::Creative => allowed = true,
                    GameMode::Survival => {
                        if let Some((start_pos, start_tick)) =
                            self.players.get(&entity_id).and_then(|p| p.dig_start)
                        {
                            if start_pos == p.location {
                                let required = block_break_ticks(state, &DigParams::default())
                                    .unwrap_or(1)
                                    as u64;
                                allowed = self.tick.saturating_sub(start_tick) + 1 >= required;
                            }
                        } else if def.hardness == 0.0 {
                            allowed = true;
                        }
                    }
                    GameMode::Adventure | GameMode::Spectator => {}
                }
                if let Some(player) = self.players.get_mut(&entity_id) {
                    player.dig_start = None;
                }
                if allowed {
                    self.break_block(p.location);
                }
            }
            _ => {}
        }
    }

    fn handle_block_place(&mut self, entity_id: i32, p: sbk::BlockPlace) {
        let Some(player) = self.players.get(&entity_id) else {
            return;
        };
        if player.game_mode == GameMode::Spectator {
            return;
        }
        if !(0..=5).contains(&p.direction) {
            return;
        }
        let Some(face) = Direction::from_index(p.direction as usize) else {
            return;
        };
        let eye = player.eye();
        let mode = player.game_mode;
        let player_pos = player.pos;
        let hotbar = player.hotbar;
        // Creative may place any registered block. Other modes use the
        // server's authoritative hotbar slot and only accept the packet when
        // it matches what the client claims to be holding.
        let item = if mode == GameMode::Creative {
            p.held_item
        } else {
            let slot = player.held();
            if slot.count <= 0
                || slot.item_id != p.held_item.item_id
                || slot.damage != p.held_item.damage
            {
                return;
            }
            slot
        };
        if item.item_id <= 0 || item.count <= 0 {
            return;
        }
        let block_id = item.item_id as u16;
        if block_id == 0 || block_id > 255 {
            return;
        }
        if block_registry().by_id(block_id).is_none() {
            return;
        }
        let meta = (item.damage.rem_euclid(16)) as u8;
        let placed = BlockState::new(block_id, meta);
        if !Self::reach_ok(eye, p.location, mode) {
            return;
        }
        let current = self.world.get_block(p.location);
        let hit = rc_physics::raycast::BlockRayHit {
            pos: p.location,
            state: current,
            point: eye,
            face,
            distance: 0.0,
            inside: false,
        };
        let Some(target) = placement_position(&self.world, &hit, placed) else {
            return;
        };
        let manhattan = (target.x - p.location.x).abs()
            + (target.y - p.location.y).abs()
            + (target.z - p.location.z).abs();
        if manhattan > 1 {
            return;
        }
        if !(0..256).contains(&target.y) || !Self::reach_ok(eye, target, mode) {
            return;
        }
        let player_box = Aabb::from_entity(player_pos, PLAYER_WIDTH, PLAYER_HEIGHT);
        let others: Vec<Aabb> = self
            .players
            .values()
            .filter(|other| other.entity_id != entity_id && other.pos.distance(player_pos) < 8.0)
            .map(|other| Aabb::from_entity(other.pos, PLAYER_WIDTH, PLAYER_HEIGHT))
            .collect();
        if !can_place_at(&self.world, target, placed, player_box, &others) {
            return;
        }
        let old = self.world.set_block(target, placed);
        if old == placed {
            return;
        }
        let change = cb(cbk::Packet::BlockChange(cbk::BlockChange {
            location: target,
            type_: placed.0 as i32,
        }));
        self.send_all(&change);

        let mut equipment: Option<cbk::EntityEquipment> = None;
        if let Some(player) = self.players.get_mut(&entity_id) {
            let index = 36 + hotbar as usize;
            if mode == GameMode::Survival {
                let updated = if item.count > 1 {
                    Slot {
                        item_id: item.item_id,
                        count: item.count - 1,
                        damage: item.damage,
                        nbt: item.nbt.clone(),
                    }
                } else {
                    Slot::empty()
                };
                if let Some(slot) = player.inventory.get_mut(index) {
                    *slot = updated.clone();
                }
                let _ = player.tx.send(cb(cbk::Packet::SetSlot(cbk::SetSlot {
                    window_id: 0,
                    slot: index as i16,
                    item: updated.clone(),
                })));
                equipment = Some(cbk::EntityEquipment {
                    entity_id,
                    slot: 0,
                    item: updated,
                });
            } else {
                equipment = Some(cbk::EntityEquipment {
                    entity_id,
                    slot: 0,
                    item: player.held(),
                });
            }
        }
        if let Some(equipment) = equipment {
            self.send_except(entity_id, &cb(cbk::Packet::EntityEquipment(equipment)));
        }
    }

    fn handle_held_item_slot(&mut self, entity_id: i32, slot: i16) {
        let Some(player) = self.players.get_mut(&entity_id) else {
            return;
        };
        player.hotbar = slot.clamp(0, 8) as u8;
        let held = player.held();
        let packet = cb(cbk::Packet::EntityEquipment(cbk::EntityEquipment {
            entity_id,
            slot: 0,
            item: held,
        }));
        self.send_except(entity_id, &packet);
    }

    fn handle_set_creative_slot(&mut self, entity_id: i32, slot: i16, item: Slot) {
        let selected = self.players.get(&entity_id).map(|p| p.hotbar).unwrap_or(0);
        let Some(player) = self.players.get_mut(&entity_id) else {
            return;
        };
        // Only creative players may overwrite inventory slots from the client.
        if player.game_mode != GameMode::Creative {
            return;
        }
        if !(0..45).contains(&slot) {
            return;
        }
        player.inventory[slot as usize] = item.clone();
        let is_selected = slot >= 36 && (slot - 36) as u8 == selected;
        if is_selected {
            let packet = cb(cbk::Packet::EntityEquipment(cbk::EntityEquipment {
                entity_id,
                slot: 0,
                item: player.held(),
            }));
            self.send_except(entity_id, &packet);
        }
    }

    // ---------------------------------------------------------------------
    // Chat and commands
    // ---------------------------------------------------------------------

    fn handle_chat(&mut self, entity_id: i32, message: String) {
        let message = message.trim().to_string();
        if message.is_empty() || message.chars().count() > 100 {
            return;
        }
        let Some(name) = self.players.get(&entity_id).map(|p| p.name.clone()) else {
            return;
        };
        if let Some(command) = message.strip_prefix('/') {
            self.handle_command(entity_id, command);
            return;
        }
        let text = format!("<{name}> {message}");
        let chat = Self::chat_component(text);
        self.send_all(&cb(cbk::Packet::Chat(chat)));
    }

    fn handle_command(&mut self, entity_id: i32, command: &str) {
        let mut parts = command.split_whitespace();
        let name = parts.next().unwrap_or("").to_ascii_lowercase();
        // Destructive world/player commands need creative or spectator mode
        // until a real operator list exists.
        if matches!(
            name.as_str(),
            "time" | "gamemode" | "gm" | "tp" | "teleport"
        ) {
            let allowed = self
                .players
                .get(&entity_id)
                .map(|player| matches!(player.game_mode, GameMode::Creative | GameMode::Spectator))
                .unwrap_or(false);
            if !allowed {
                self.system_message(
                    entity_id,
                    "You do not have permission to use this command (switch to creative first).",
                );
                return;
            }
        }
        match name.as_str() {
            "seed" => {
                let seed = self.world.seed();
                self.system_message(entity_id, format!("Seed: [{seed}]"));
            }
            "list" => {
                let names: Vec<String> = self.players.values().map(|p| p.name.clone()).collect();
                self.system_message(
                    entity_id,
                    format!("{} players online: {}", names.len(), names.join(", ")),
                );
            }
            "help" => {
                self.system_message(
                    entity_id,
                    "Commands: /seed, /list, /time set <day|noon|night|midnight|ticks>, /gamemode <survival|creative|adventure|spectator>, /tp <x> <y> <z>",
                );
            }
            "time" => match (parts.next(), parts.next()) {
                (Some("set"), Some(value)) => {
                    let ticks = match value {
                        "day" | "daytime" => Some(1000),
                        "noon" => Some(6000),
                        "night" => Some(13000),
                        "midnight" => Some(18000),
                        other => other.parse::<i64>().ok(),
                    };
                    if let Some(ticks) = ticks {
                        self.world.set_day_time(ticks.rem_euclid(24_000));
                        let packet = cb(cbk::Packet::UpdateTime(cbk::UpdateTime {
                            age: self.world.time(),
                            time: self.world.day_time(),
                        }));
                        self.send_all(&packet);
                        self.system_message(
                            entity_id,
                            format!("Set the time to {}", self.world.day_time()),
                        );
                    } else {
                        self.system_message(
                            entity_id,
                            "Usage: /time set <day|noon|night|midnight|ticks>",
                        );
                    }
                }
                (Some("query"), _) => {
                    let time = self.world.day_time();
                    self.system_message(entity_id, format!("It is now day time {time}"));
                }
                _ => {
                    self.system_message(entity_id, "Usage: /time set <value> | /time query daytime")
                }
            },
            "gamemode" | "gm" => {
                let target = parts.next().unwrap_or("");
                let mode = match target.to_ascii_lowercase().as_str() {
                    "survival" | "s" | "0" => Some(GameMode::Survival),
                    "creative" | "c" | "1" => Some(GameMode::Creative),
                    "adventure" | "a" | "2" => Some(GameMode::Adventure),
                    "spectator" | "sp" | "3" => Some(GameMode::Spectator),
                    _ => None,
                };
                let Some(mode) = mode else {
                    self.system_message(
                        entity_id,
                        "Usage: /gamemode <survival|creative|adventure|spectator>",
                    );
                    return;
                };
                if let Some(player) = self.players.get_mut(&entity_id) {
                    player.game_mode = mode;
                    let _ = player.tx.send(cb(cbk::Packet::Abilities(cbk::Abilities {
                        flags: abilities_flags(mode),
                        flying_speed: 0.05,
                        walking_speed: 0.1,
                    })));
                    let _ =
                        player
                            .tx
                            .send(cb(cbk::Packet::GameStateChange(cbk::GameStateChange {
                                reason: 3,
                                game_mode: mode.as_u8() as f32,
                            })));
                }
                let update = cb(cbk::Packet::PlayerInfo(cbk::PlayerInfo {
                    action: 1,
                    data: vec![cbk::PlayerInfoEntry {
                        uuid: self.players[&entity_id].uuid,
                        data: cbk::PlayerInfoEntryData::UpdateGameMode {
                            gamemode: mode.as_u8() as i32,
                        },
                    }],
                }));
                self.send_all(&update);
                self.system_message(entity_id, format!("Set own game mode to {:?}", mode));
            }
            "tp" | "teleport" => {
                let coords: Vec<f64> = parts.filter_map(|p| p.parse::<f64>().ok()).collect();
                if coords.len() != 3
                    || coords.iter().any(|c| !c.is_finite())
                    || !(-16.0..320.0).contains(&coords[1])
                {
                    self.system_message(entity_id, "Usage: /tp <x> <y> <z>");
                    return;
                }
                let target = DVec3::new(coords[0], coords[1], coords[2]);
                let target_chunk = ChunkPos::containing(BlockPos::new(
                    target.x.floor() as i32,
                    64,
                    target.z.floor() as i32,
                ));
                self.world.ensure_chunk(target_chunk);
                let (yaw, pitch) = match self.players.get_mut(&entity_id) {
                    Some(player) => {
                        player.pos = target;
                        player.last_move = Instant::now();
                        (player.yaw, player.pitch)
                    }
                    None => return,
                };
                if let Some(player) = self.players.get(&entity_id) {
                    let _ = player.tx.send(cb(cbk::Packet::Position(cbk::Position {
                        x: target.x,
                        y: target.y,
                        z: target.z,
                        yaw,
                        pitch,
                        flags: 0,
                    })));
                }
                let teleport = cb(cbk::Packet::EntityTeleport(cbk::EntityTeleport {
                    entity_id,
                    x: (target.x * 32.0).floor() as i32,
                    y: (target.y * 32.0).floor() as i32,
                    z: (target.z * 32.0).floor() as i32,
                    yaw: yaw_byte(yaw),
                    pitch: pitch_byte(pitch),
                    on_ground: false,
                }));
                self.send_except(entity_id, &teleport);
                self.system_message(
                    entity_id,
                    format!(
                        "Teleported to {:.2}, {:.2}, {:.2}",
                        target.x, target.y, target.z
                    ),
                );
            }
            _ => self.system_message(entity_id, "Unknown command. Type /help for help."),
        }
    }
}

/// Encode a velocity vector for tests and future movement broadcasts.
pub fn velocity_i16(v: DVec3) -> Vec3i16 {
    Vec3i16 {
        x: (v.x * 8000.0).clamp(i16::MIN as f64, i16::MAX as f64) as i16,
        y: (v.y * 8000.0).clamp(i16::MIN as f64, i16::MAX as f64) as i16,
        z: (v.z * 8000.0).clamp(i16::MIN as f64, i16::MAX as f64) as i16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_packet_layout_matches_protocol_47() {
        let mut chunk = Chunk::new(ChunkPos::new(2, -3));
        chunk.set_block(1, 64, 2, BlockState::new(1, 3));
        // A light-only section is still serialized.
        chunk.set_sky_light(4, 5, 6, 11);
        let packet = build_chunk_packet(&chunk);
        assert_eq!((packet.x, packet.z), (2, -3));
        assert!(packet.ground_up);
        assert_eq!(packet.bit_map, (1 << 4) | (1 << 0));
        let section_len = 4096 + 2048 + 2048 + 2048;
        assert_eq!(packet.chunk_data.len(), section_len * 2 + 256);
        // Section 4 holds the block at local y = 0; section order is ascending
        // Y, so it starts after the light-only section 0.
        let sec0 = &packet.chunk_data[..section_len];
        let sec4 = &packet.chunk_data[section_len..section_len * 2];
        let block_index = 2 * 16 + 1;
        assert_eq!(sec4[block_index], 1);
        // Section 0 is light-only: its sky light sits after blocks + metadata
        // + block light.
        let light_index = 5 * 256 + 6 * 16 + 4;
        let byte = sec0[4096 + 2048 + 2048 + (light_index >> 1)];
        let value = if light_index & 1 == 0 {
            byte & 0x0f
        } else {
            byte >> 4
        };
        assert_eq!(value, 11);
        // Biomes are appended after all sections.
        assert_eq!(&packet.chunk_data[section_len * 2..], chunk.biomes());
    }

    #[test]
    fn abilities_flags_follow_gamemode() {
        assert_eq!(abilities_flags(GameMode::Survival), 0);
        assert_eq!(abilities_flags(GameMode::Creative), 0x0c);
        assert_eq!(abilities_flags(GameMode::Spectator) & 0x04, 0x04);
    }

    #[test]
    fn chunk_reach_is_bounded() {
        let eye = DVec3::new(0.5, 65.62, 0.5);
        let near = BlockPos::new(3, 64, 0);
        let far = BlockPos::new(6, 64, 0);
        assert!(ServerCore::reach_ok(eye, near, GameMode::Survival));
        assert!(!ServerCore::reach_ok(eye, far, GameMode::Survival));
    }
}
