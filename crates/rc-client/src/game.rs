//! Client-side game state driven by protocol-47 packets and local input.
//!
//! [`GameState`] is window- and GPU-independent: it owns the loaded chunks, the
//! local player (predicted with `rc-physics`), remote entity tracking, chat,
//! inventory, health and the current target block. Every incoming play packet
//! goes through [`GameState::handle_packet`]; replies and interactions are
//! pushed into an output vector of serverbound packets.

use crate::chunks::{chunk_from_map_chunk, chunks_from_bulk, multi_block_change_entry, LocalWorld};
use glam::DVec3;
use rc_core::{BlockPos, BlockState, ChunkPos, GameMode};
use rc_physics::{
    block_break_ticks, can_place_at, placement_position, raycast_from_player, tick_player,
    DigParams, MoveInput, PlayerState,
};
use rc_proto::packets::play::clientbound as cbk;
use rc_proto::packets::play::serverbound as sbk;
use rc_proto::Slot;
use std::collections::{HashMap, HashSet, VecDeque};
use uuid::Uuid;

/// A sound that the presentation layer should play.
#[derive(Clone, Debug, PartialEq)]
pub struct SoundCue {
    pub name: String,
    /// World position, or `None` for a UI sound.
    pub pos: Option<[f32; 3]>,
    pub volume: f32,
    pub pitch: f32,
}

/// One line in the chat overlay.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatLine {
    pub text: String,
    /// 0 = chat, 1 = system, 2 = above hotbar.
    pub position: i8,
    /// Game ticks since the line arrived (lines fade after 200).
    pub age: u32,
}

/// What a tracked remote entity is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteKind {
    Player,
    Mob(u8),
    Object(i8),
    Item,
    XpOrb,
    Painting,
    Other,
}

/// A remote entity as seen by the client.
#[derive(Clone, Debug, PartialEq)]
pub struct RemoteEntity {
    pub id: i32,
    pub kind: RemoteKind,
    pub pos: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub on_ground: bool,
    pub uuid: Option<Uuid>,
    pub name: Option<String>,
    pub held_item: i16,
}

/// A player-list entry (tab list).
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerListEntry {
    pub uuid: Uuid,
    pub name: String,
    pub gamemode: i32,
    pub ping: i32,
    pub display_name: Option<String>,
}

/// In-progress survival block breaking.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DigState {
    pub pos: BlockPos,
    pub elapsed: u32,
    pub total: u32,
}

/// Last movement state sent to the server.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SentMovement {
    pub pos: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
}

/// All client-side gameplay state for one connection.
pub struct GameState {
    pub username: String,
    pub world: LocalWorld,
    pub player: PlayerState,
    pub entity_id: i32,
    pub game_mode: GameMode,
    pub dimension: i8,
    pub difficulty: u8,
    pub max_players: u8,
    pub level_type: String,
    pub spawn: BlockPos,
    pub world_time: i64,
    pub world_age: i64,
    pub health: f32,
    pub food: i32,
    pub food_saturation: f32,
    pub xp_bar: f32,
    pub xp_level: i32,
    pub xp_total: i32,
    pub inventory: Vec<Slot>,
    pub hotbar: u8,
    pub abilities_flags: i8,
    pub flying_speed: f32,
    pub walking_speed: f32,
    pub entities: HashMap<i32, RemoteEntity>,
    pub players: HashMap<Uuid, PlayerListEntry>,
    pub chat: VecDeque<ChatLine>,
    pub target: Option<rc_physics::BlockRayHit>,
    pub digging: Option<DigState>,
    pub dirty_chunks: HashSet<ChunkPos>,
    /// Incremented when the loaded world is reset (respawn); renderers should
    /// drop all uploaded chunk meshes.
    pub world_generation: u32,
    pub joined: bool,
    pub tick_count: u64,
    pub last_sent: Option<SentMovement>,
    pub sounds: Vec<SoundCue>,
    pub open_window: Option<u8>,
    pub server_disconnected: Option<String>,
    pub chunks_received: usize,
    pub chunk_errors: usize,
    pub corrections: u32,
    pub creative_hotbar_sent: bool,
    pub spawn_applied: bool,
    last_sprint_state: bool,
}

impl GameState {
    /// New state waiting for `Join Game`.
    pub fn new(username: impl Into<String>) -> Self {
        Self {
            username: username.into(),
            world: LocalWorld::new(),
            player: PlayerState::new(DVec3::new(0.5, 80.0, 0.5), 0.0, 0.0),
            entity_id: 0,
            game_mode: GameMode::Survival,
            dimension: 0,
            difficulty: 2,
            max_players: 20,
            level_type: String::from("default"),
            spawn: BlockPos::new(0, 64, 0),
            world_time: 0,
            world_age: 0,
            health: 20.0,
            food: 20,
            food_saturation: 5.0,
            xp_bar: 0.0,
            xp_level: 0,
            xp_total: 0,
            inventory: vec![Slot::empty(); 45],
            hotbar: 0,
            abilities_flags: 0,
            flying_speed: 0.05,
            walking_speed: 0.1,
            entities: HashMap::new(),
            players: HashMap::new(),
            chat: VecDeque::new(),
            target: None,
            digging: None,
            dirty_chunks: HashSet::new(),
            world_generation: 0,
            joined: false,
            tick_count: 0,
            last_sent: None,
            sounds: Vec::new(),
            open_window: None,
            server_disconnected: None,
            chunks_received: 0,
            chunk_errors: 0,
            corrections: 0,
            creative_hotbar_sent: false,
            spawn_applied: false,
            last_sprint_state: false,
        }
    }

    /// True for creative and spectator modes.
    pub fn is_creative(&self) -> bool {
        matches!(self.game_mode, GameMode::Creative | GameMode::Spectator)
    }

    /// Eye position of the local player.
    pub fn eye_position(&self) -> DVec3 {
        self.player.eye_position()
    }

    /// Held hotbar slot.
    pub fn selected_slot(&self) -> Slot {
        self.hotbar_slot(self.hotbar as usize).clone()
    }

    /// Inventory slot `36 + index` (hotbar), or an empty slot when out of range.
    pub fn hotbar_slot(&self, index: usize) -> &Slot {
        self.inventory.get(36 + index).unwrap_or(&EMPTY_SLOT)
    }

    /// Add a chat line, trimming the oldest lines.
    pub fn push_chat(&mut self, text: impl Into<String>, position: i8) {
        let text: String = text.into();
        if text.is_empty() {
            return;
        }
        self.chat.push_back(ChatLine {
            text,
            position,
            age: 0,
        });
        while self.chat.len() > 200 {
            self.chat.pop_front();
        }
    }

    fn sound(&mut self, name: &str, pos: Option<[f32; 3]>, volume: f32, pitch: f32) {
        if rc_audio::lookup_event(name).is_none() {
            return;
        }
        self.sounds.push(SoundCue {
            name: name.to_string(),
            pos,
            volume,
            pitch,
        });
    }

    fn mark_dirty(&mut self, pos: ChunkPos) {
        self.dirty_chunks.insert(pos);
    }

    /// Mark a changed block's chunk, plus neighbours when it lies on a border.
    fn mark_dirty_at(&mut self, pos: BlockPos) {
        let cx = pos.x.div_euclid(16);
        let cz = pos.z.div_euclid(16);
        self.mark_dirty(ChunkPos::new(cx, cz));
        let lx = pos.x.rem_euclid(16);
        let lz = pos.z.rem_euclid(16);
        if lx == 0 {
            self.mark_dirty(ChunkPos::new(cx - 1, cz));
        }
        if lx == 15 {
            self.mark_dirty(ChunkPos::new(cx + 1, cz));
        }
        if lz == 0 {
            self.mark_dirty(ChunkPos::new(cx, cz - 1));
        }
        if lz == 15 {
            self.mark_dirty(ChunkPos::new(cx, cz + 1));
        }
    }

    /// Take the set of chunks whose meshes must be rebuilt.
    pub fn take_dirty_chunks(&mut self) -> Vec<ChunkPos> {
        self.dirty_chunks.drain().collect()
    }

    /// Take queued sounds for playback.
    pub fn take_sounds(&mut self) -> Vec<SoundCue> {
        std::mem::take(&mut self.sounds)
    }

    /// Apply one clientbound play packet.
    pub fn handle_packet(&mut self, packet: cbk::Packet, out: &mut Vec<sbk::Packet>) {
        match packet {
            cbk::Packet::KeepAlive(p) => out.push(sbk::Packet::KeepAlive(sbk::KeepAlive {
                keep_alive_id: p.keep_alive_id,
            })),
            cbk::Packet::Login(login) => {
                self.entity_id = login.entity_id;
                self.game_mode = GameMode::from_id(login.game_mode).unwrap_or(GameMode::Survival);
                self.dimension = login.dimension;
                self.difficulty = login.difficulty;
                self.max_players = login.max_players;
                self.level_type = login.level_type;
                self.joined = true;
                self.player.allow_flying = self.is_creative();
            }
            cbk::Packet::Chat(chat) => {
                let text = chat_plain_text(&chat.message);
                self.push_chat(text, chat.position);
            }
            cbk::Packet::UpdateTime(time) => {
                self.world_age = time.age;
                self.world_time = time.time;
            }
            cbk::Packet::UpdateHealth(health) => {
                self.health = health.health;
                self.food = health.food;
                self.food_saturation = health.food_saturation;
                self.player.can_sprint = health.food > 6;
            }
            cbk::Packet::SpawnPosition(p) => {
                self.spawn = p.location;
                if !self.spawn_applied {
                    // The server starts the player at the centre of the spawn
                    // block and does not send an initial Position packet.
                    self.player.teleport(
                        DVec3::new(
                            p.location.x as f64 + 0.5,
                            p.location.y as f64,
                            p.location.z as f64 + 0.5,
                        ),
                        0.0,
                        0.0,
                    );
                    self.spawn_applied = true;
                    self.last_sent = None;
                }
            }
            cbk::Packet::MapChunk(chunk) => match chunk_from_map_chunk(&chunk) {
                Ok(parsed) => self.insert_chunk(parsed),
                Err(err) => {
                    self.chunk_errors += 1;
                    tracing::warn!("bad map_chunk: {err}");
                }
            },
            cbk::Packet::MapChunkBulk(bulk) => match chunks_from_bulk(&bulk) {
                Ok(chunks) => {
                    for chunk in chunks {
                        self.insert_chunk(chunk);
                    }
                }
                Err(err) => {
                    self.chunk_errors += 1;
                    tracing::warn!("bad map_chunk_bulk: {err}");
                }
            },
            cbk::Packet::MultiBlockChange(multi) => {
                for record in &multi.records {
                    let (pos, state) =
                        multi_block_change_entry(multi.chunk_x, multi.chunk_z, record);
                    if self.world.set_block(pos, state) {
                        self.mark_dirty_at(pos);
                    } else {
                        // The block may be in an unloaded chunk; nothing to do.
                    }
                }
            }
            cbk::Packet::BlockChange(change) => {
                let state = BlockState::new(
                    ((change.type_ as u32) >> 4) as u16 & 0x0fff,
                    ((change.type_ as u32) & 0x0f) as u8,
                );
                if self.world.set_block(change.location, state) {
                    self.mark_dirty_at(change.location);
                }
            }
            cbk::Packet::Position(pos) => {
                // Flags: 0x01 relative X, 0x02 relative Y, 0x04 relative Z,
                // 0x08 relative yaw/pitch (1.8.9 S08PacketPlayerPosLook).
                let flags = pos.flags as u8;
                let mut target = DVec3::new(pos.x, pos.y, pos.z);
                if flags & 0x01 != 0 {
                    target.x += self.player.position.x;
                }
                if flags & 0x02 != 0 {
                    target.y += self.player.position.y;
                }
                if flags & 0x04 != 0 {
                    target.z += self.player.position.z;
                }
                let mut yaw = pos.yaw;
                let mut pitch = pos.pitch;
                if flags & 0x08 != 0 {
                    yaw += self.player.yaw;
                    pitch += self.player.pitch;
                }
                // Teleport corrections arrive as absolute positions; only count
                // a correction when the server disagrees with our prediction.
                if self.joined
                    && (target.distance(self.player.position) > 0.05
                        || (yaw - self.player.yaw).abs() > 0.5
                        || (pitch - self.player.pitch).abs() > 0.5)
                {
                    self.corrections += 1;
                }
                self.player.teleport(target, yaw, pitch);
                self.last_sent = None;
                self.digging = None;
            }
            cbk::Packet::Abilities(a) => {
                self.abilities_flags = a.flags;
                self.flying_speed = a.flying_speed;
                self.walking_speed = a.walking_speed;
                self.player.allow_flying = a.flags & 0x04 != 0;
                self.player.flying_speed = a.flying_speed as f64;
                self.player.walking_speed = a.walking_speed as f64;
                if a.flags & 0x02 == 0 {
                    self.player.flying = false;
                }
            }
            cbk::Packet::HeldItemSlot(h) if (0..9).contains(&h.slot) => {
                self.hotbar = h.slot as u8;
            }
            cbk::Packet::WindowItems(items) if items.window_id == 0 => {
                for (index, slot) in items.items.into_iter().enumerate() {
                    if index < self.inventory.len() {
                        self.inventory[index] = slot;
                    }
                }
                // The join sequence sends the server's (empty) creative
                // inventory after Login; our SetCreativeSlot packets only
                // reach the server after that, so restore the local copy.
                if self.game_mode == GameMode::Creative && self.creative_hotbar_sent {
                    self.apply_creative_hotbar_local();
                }
            }
            cbk::Packet::SetSlot(slot)
                if slot.window_id == 0 && (0..self.inventory.len() as i16).contains(&slot.slot) =>
            {
                self.inventory[slot.slot as usize] = slot.item;
            }
            cbk::Packet::OpenWindow(window) => {
                self.open_window = Some(window.window_id);
            }
            cbk::Packet::CloseWindow(window) if self.open_window == Some(window.window_id) => {
                self.open_window = None;
            }
            cbk::Packet::PlayerInfo(info) => self.apply_player_info(info),
            cbk::Packet::NamedEntitySpawn(spawn) => {
                let name = self.players.get(&spawn.player_uuid).map(|p| p.name.clone());
                self.entities.insert(
                    spawn.entity_id,
                    RemoteEntity {
                        id: spawn.entity_id,
                        kind: RemoteKind::Player,
                        pos: fixed_pos(spawn.x, spawn.y, spawn.z),
                        yaw: byte_to_angle(spawn.yaw),
                        pitch: byte_to_angle(spawn.pitch),
                        head_yaw: byte_to_angle(spawn.yaw),
                        on_ground: false,
                        uuid: Some(spawn.player_uuid),
                        name,
                        held_item: spawn.current_item,
                    },
                );
            }
            cbk::Packet::SpawnEntity(e) => {
                let pos = fixed_pos(e.x, e.y, e.z);
                let kind = match e.type_ {
                    1 => RemoteKind::Object(1),
                    2 => RemoteKind::Item,
                    10..=12 => RemoteKind::Object(10),
                    _ => RemoteKind::Other,
                };
                self.entities.insert(
                    e.entity_id,
                    RemoteEntity {
                        id: e.entity_id,
                        kind,
                        pos,
                        yaw: byte_to_angle(e.yaw),
                        pitch: byte_to_angle(e.pitch),
                        head_yaw: 0.0,
                        on_ground: false,
                        uuid: None,
                        name: None,
                        held_item: 0,
                    },
                );
            }
            cbk::Packet::SpawnEntityLiving(e) => {
                self.entities.insert(
                    e.entity_id,
                    RemoteEntity {
                        id: e.entity_id,
                        kind: RemoteKind::Mob(e.type_),
                        pos: fixed_pos(e.x, e.y, e.z),
                        yaw: byte_to_angle(e.yaw),
                        pitch: byte_to_angle(e.pitch),
                        head_yaw: byte_to_angle(e.head_pitch),
                        on_ground: false,
                        uuid: None,
                        name: None,
                        held_item: 0,
                    },
                );
            }
            cbk::Packet::SpawnEntityExperienceOrb(orb) => {
                self.entities.insert(
                    orb.entity_id,
                    RemoteEntity {
                        id: orb.entity_id,
                        kind: RemoteKind::XpOrb,
                        pos: fixed_pos(orb.x, orb.y, orb.z),
                        yaw: 0.0,
                        pitch: 0.0,
                        head_yaw: 0.0,
                        on_ground: false,
                        uuid: None,
                        name: None,
                        held_item: 0,
                    },
                );
            }
            cbk::Packet::SpawnEntityPainting(p) => {
                self.entities.insert(
                    p.entity_id,
                    RemoteEntity {
                        id: p.entity_id,
                        kind: RemoteKind::Painting,
                        pos: DVec3::new(
                            p.location.x as f64 + 0.5,
                            p.location.y as f64,
                            p.location.z as f64 + 0.5,
                        ),
                        yaw: p.direction as f32 * 90.0,
                        pitch: 0.0,
                        head_yaw: 0.0,
                        on_ground: false,
                        uuid: None,
                        name: Some(p.title),
                        held_item: 0,
                    },
                );
            }
            cbk::Packet::RelEntityMove(m) => {
                if let Some(e) = self.entities.get_mut(&m.entity_id) {
                    e.pos += DVec3::new(m.d_x as f64, m.d_y as f64, m.d_z as f64) / 32.0;
                    e.on_ground = m.on_ground;
                }
            }
            cbk::Packet::EntityLook(l) => {
                if let Some(e) = self.entities.get_mut(&l.entity_id) {
                    e.yaw = byte_to_angle(l.yaw);
                    e.pitch = byte_to_angle(l.pitch);
                    e.on_ground = l.on_ground;
                }
            }
            cbk::Packet::EntityMoveLook(m) => {
                if let Some(e) = self.entities.get_mut(&m.entity_id) {
                    e.pos += DVec3::new(m.d_x as f64, m.d_y as f64, m.d_z as f64) / 32.0;
                    e.yaw = byte_to_angle(m.yaw);
                    e.pitch = byte_to_angle(m.pitch);
                    e.on_ground = m.on_ground;
                }
            }
            cbk::Packet::EntityTeleport(t) => {
                if let Some(e) = self.entities.get_mut(&t.entity_id) {
                    e.pos = fixed_pos(t.x, t.y, t.z);
                    e.yaw = byte_to_angle(t.yaw);
                    e.pitch = byte_to_angle(t.pitch);
                    e.on_ground = t.on_ground;
                }
            }
            cbk::Packet::EntityHeadRotation(h) => {
                if let Some(e) = self.entities.get_mut(&h.entity_id) {
                    e.head_yaw = byte_to_angle(h.head_yaw);
                }
            }
            cbk::Packet::EntityDestroy(destroy) => {
                for id in destroy.entity_ids {
                    self.entities.remove(&id);
                }
            }
            cbk::Packet::EntityEquipment(equipment) if equipment.slot == 0 => {
                if let Some(e) = self.entities.get_mut(&equipment.entity_id) {
                    e.held_item = equipment.item.item_id;
                }
            }
            cbk::Packet::Collect(c) => {
                self.entities.remove(&c.collected_entity_id);
            }
            cbk::Packet::Animation(a) if a.entity_id != self.entity_id && a.animation == 0 => {
                if let Some(e) = self.entities.get(&a.entity_id).cloned() {
                    let pos = e.pos;
                    self.sound(
                        "random.click",
                        Some([pos.x as f32, pos.y as f32, pos.z as f32]),
                        0.3,
                        1.0,
                    );
                }
            }
            cbk::Packet::EntityStatus(status) if status.entity_status == 2 => {
                let pos = if status.entity_id == self.entity_id {
                    self.player.position
                } else {
                    self.entities
                        .get(&status.entity_id)
                        .map(|e| e.pos)
                        .unwrap_or(self.player.position)
                };
                self.sound(
                    "random.hurt",
                    Some([pos.x as f32, pos.y as f32, pos.z as f32]),
                    0.6,
                    1.0,
                );
            }
            cbk::Packet::WorldEvent(event) => {
                let pos = event.location;
                let p = [pos.x as f32 + 0.5, pos.y as f32 + 0.5, pos.z as f32 + 0.5];
                match event.effect_id {
                    2001 => {
                        // Block break effect: data = block id | meta << 12.
                        let block_id = (event.data & 0x0fff) as u16;
                        let sound = break_sound_for(block_id);
                        self.sound(sound, Some(p), 1.0, 0.8);
                    }
                    1007 => self.sound("random.explode", Some(p), 1.0, 1.0),
                    1000..=1011 => {
                        // Doors, trapdoors, pistons, chests: generic click.
                        self.sound("random.click", Some(p), 0.8, 1.0);
                    }
                    2002 => self.sound("random.fizz", Some(p), 0.5, 1.0),
                    _ => {}
                }
            }
            cbk::Packet::NamedSoundEffect(s) => {
                let pos = [s.x as f32 / 8.0, s.y as f32 / 8.0, s.z as f32 / 8.0];
                let pitch = (s.pitch as f32 / 63.0).clamp(0.5, 2.0);
                self.sound(&s.sound_name, Some(pos), s.volume, pitch);
            }
            cbk::Packet::Experience(xp) => {
                self.xp_bar = xp.experience_bar;
                self.xp_level = xp.level;
                self.xp_total = xp.total_experience;
            }
            cbk::Packet::Respawn(respawn) => {
                self.game_mode = GameMode::from_id(respawn.gamemode).unwrap_or(self.game_mode);
                self.dimension = respawn.dimension as i8;
                self.difficulty = respawn.difficulty;
                self.level_type = respawn.level_type;
                self.world.clear();
                self.entities.clear();
                self.dirty_chunks.clear();
                self.digging = None;
                self.target = None;
                self.world_generation = self.world_generation.wrapping_add(1);
                self.last_sent = None;
                self.chunks_received = 0;
                self.spawn_applied = false;
            }
            cbk::Packet::ResourcePackSend(send) => {
                out.push(sbk::Packet::ResourcePackReceive(sbk::ResourcePackReceive {
                    hash: send.hash,
                    result: 3, // accepted
                }));
            }
            cbk::Packet::KickDisconnect(kick) => {
                self.server_disconnected = Some(chat_plain_text(&kick.reason));
            }
            cbk::Packet::OpenSignEntity(_) | cbk::Packet::UpdateSign(_) => {}
            cbk::Packet::BlockBreakAnimation(_) => {}
            cbk::Packet::Explosion(_) => {}
            cbk::Packet::GameStateChange(_) => {}
            cbk::Packet::EntityEffect(_) => {}
            cbk::Packet::RemoveEntityEffect(_) => {}
            cbk::Packet::EntityVelocity(v) if v.entity_id == self.entity_id => {
                self.player.motion = DVec3::new(
                    v.velocity.x as f64,
                    v.velocity.y as f64,
                    v.velocity.z as f64,
                ) / 8000.0;
            }
            _ => {}
        }
    }

    fn insert_chunk(&mut self, chunk: rc_world::Chunk) {
        let pos = chunk.pos();
        self.world.insert(chunk);
        self.chunks_received += 1;
        // Mark the chunk and its four neighbours: face culling and AO at the
        // borders depend on adjacent chunks.
        self.mark_dirty(pos);
        self.mark_dirty(ChunkPos::new(pos.x - 1, pos.z));
        self.mark_dirty(ChunkPos::new(pos.x + 1, pos.z));
        self.mark_dirty(ChunkPos::new(pos.x, pos.z - 1));
        self.mark_dirty(ChunkPos::new(pos.x, pos.z + 1));
    }

    fn apply_player_info(&mut self, info: cbk::PlayerInfo) {
        for entry in info.data {
            match entry.data {
                cbk::PlayerInfoEntryData::AddPlayer {
                    name,
                    gamemode,
                    ping,
                    display_name,
                    ..
                } => {
                    self.players.insert(
                        entry.uuid,
                        PlayerListEntry {
                            uuid: entry.uuid,
                            name,
                            gamemode,
                            ping,
                            display_name,
                        },
                    );
                }
                cbk::PlayerInfoEntryData::UpdateGameMode { gamemode } => {
                    if let Some(p) = self.players.get_mut(&entry.uuid) {
                        p.gamemode = gamemode;
                    }
                }
                cbk::PlayerInfoEntryData::UpdateLatency { ping } => {
                    if let Some(p) = self.players.get_mut(&entry.uuid) {
                        p.ping = ping;
                    }
                }
                cbk::PlayerInfoEntryData::UpdateDisplayName { display_name } => {
                    if let Some(p) = self.players.get_mut(&entry.uuid) {
                        p.display_name = display_name;
                    }
                }
                cbk::PlayerInfoEntryData::RemovePlayer => {
                    self.players.remove(&entry.uuid);
                }
            }
        }
    }

    /// Create a default creative hotbar (stone, dirt, grass, cobblestone,
    /// planks, logs, bricks, glass, sand) by sending `SetCreativeSlot`.
    ///
    /// The server starts with an empty inventory in creative, so the client
    /// fills its own hotbar like the vanilla creative inventory screen does.
    pub fn init_creative_hotbar(&mut self, out: &mut Vec<sbk::Packet>) {
        if self.creative_hotbar_sent || self.game_mode != GameMode::Creative {
            return;
        }
        self.apply_creative_hotbar_local();
        for (index, id) in CREATIVE_HOTBAR.iter().enumerate() {
            out.push(sbk::Packet::SetCreativeSlot(sbk::SetCreativeSlot {
                slot: (36 + index) as i16,
                item: Slot::new(*id, 64, 0),
            }));
        }
        self.creative_hotbar_sent = true;
    }

    /// Restore the default creative hotbar locally without sending packets.
    fn apply_creative_hotbar_local(&mut self) {
        for (index, id) in CREATIVE_HOTBAR.iter().enumerate() {
            self.inventory[36 + index] = Slot::new(*id, 64, 0);
        }
    }

    /// Select a hotbar slot (0..=8) and notify the server.
    pub fn select_hotbar(&mut self, slot: u8, out: &mut Vec<sbk::Packet>) -> bool {
        if slot >= 9 || slot == self.hotbar {
            return false;
        }
        self.hotbar = slot;
        out.push(sbk::Packet::HeldItemSlot(sbk::HeldItemSlot {
            slot_id: slot as i16,
        }));
        true
    }

    /// Send the client settings packet.
    pub fn client_settings(view_distance: i8) -> sbk::Packet {
        sbk::Packet::Settings(sbk::Settings {
            locale: String::from("en_US"),
            view_distance: view_distance.clamp(2, 16),
            chat_flags: 0,
            chat_colors: true,
            skin_parts: 0x7f,
        })
    }

    /// Advance one client tick. `input` is zeroed by the caller when a menu or
    /// chat line has focus. When `send_movement` is true, movement packets are
    /// pushed to `out`.
    pub fn tick(&mut self, input: &MoveInput, send_movement: bool, out: &mut Vec<sbk::Packet>) {
        if !self.joined {
            return;
        }
        self.tick_count += 1;
        for line in &mut self.chat {
            line.age = line.age.saturating_add(1);
        }
        while self
            .chat
            .front()
            .is_some_and(|line| line.age > 200 && line.position != 1)
        {
            self.chat.pop_front();
        }

        // Refresh abilities that the server owns.
        self.player.allow_flying = self.abilities_flags & 0x04 != 0;
        self.player.is_player = true;

        // Target block under the crosshair (before moving; one tick of lag is
        // imperceptible and keeps interaction consistent with the sent state).
        self.target = raycast_from_player(&self.world, &self.player, self.game_mode, false);

        // Survival digging progresses while the button is held.
        if let Some(dig) = self.digging {
            if self.is_creative() {
                self.digging = None;
            } else if dig.elapsed + 1 >= dig.total {
                out.push(sbk::Packet::BlockDig(sbk::BlockDig {
                    status: 2, // FINISHED
                    location: dig.pos,
                    face: 1,
                }));
                self.digging = None;
            } else {
                self.digging = Some(DigState {
                    elapsed: dig.elapsed + 1,
                    ..dig
                });
            }
        }

        // Local prediction only when the chunk under the player is loaded.
        let under_loaded = self.world.is_loaded(
            self.player.position.x.floor() as i32,
            self.player.position.z.floor() as i32,
        );
        if under_loaded {
            let result = tick_player(&self.world, &mut self.player, input);
            if result.jumped {
                out.push(sbk::Packet::ArmAnimation(sbk::ArmAnimation {}));
            }
            if self.player.sprinting != self.last_sprint_state {
                self.last_sprint_state = self.player.sprinting;
                out.push(sbk::Packet::EntityAction(sbk::EntityAction {
                    entity_id: self.entity_id,
                    action_id: if self.player.sprinting { 3 } else { 4 },
                    jump_boost: 0,
                }));
            }
            if result.fall_damage > 0.0 {
                self.sound("random.hurt", None, 0.8, 1.0);
            }
        }

        if send_movement {
            self.send_movement_if_changed(out);
        }
    }

    /// Send a position/look packet when the player moved or turned.
    pub fn send_movement_if_changed(&mut self, out: &mut Vec<sbk::Packet>) {
        if !self.joined {
            return;
        }
        let current = SentMovement {
            pos: self.player.position,
            yaw: self.player.yaw,
            pitch: self.player.pitch,
            on_ground: self.player.on_ground,
        };
        let changed = match self.last_sent {
            None => true,
            Some(last) => {
                last.pos.distance(current.pos) > 1e-6
                    || (last.yaw - current.yaw).abs() > 1e-4
                    || (last.pitch - current.pitch).abs() > 1e-4
                    || last.on_ground != current.on_ground
            }
        };
        if !changed {
            return;
        }
        out.push(sbk::Packet::PositionLook(sbk::PositionLook {
            x: current.pos.x,
            y: current.pos.y,
            z: current.pos.z,
            yaw: current.yaw,
            pitch: current.pitch,
            on_ground: current.on_ground,
        }));
        self.last_sent = Some(current);
    }

    /// Apply mouse-look rotation (degrees). Pitch is clamped to +-90.
    pub fn rotate(&mut self, delta_yaw: f32, delta_pitch: f32) {
        self.player.yaw = (self.player.yaw + delta_yaw).rem_euclid(360.0);
        self.player.pitch = (self.player.pitch + delta_pitch).clamp(-90.0, 90.0);
    }

    /// Begin breaking the targeted block.
    pub fn start_break(&mut self, out: &mut Vec<sbk::Packet>) -> bool {
        let Some(hit) = self.target else {
            return false;
        };
        let state = hit.state;
        let def = match state.def() {
            Some(def) if def.diggable && def.hardness >= 0.0 => def,
            _ => return false,
        };
        out.push(sbk::Packet::BlockDig(sbk::BlockDig {
            status: 0, // STARTED
            location: hit.pos,
            face: hit.face.index() as i8,
        }));
        if self.is_creative() {
            return true;
        }
        let params = DigParams {
            tool_speed: 1.0,
            can_harvest: false,
            efficiency: 0,
            haste_amplifier: None,
            fatigue_amplifier: None,
            aqua_affinity: false,
            on_ground: self.player.on_ground,
            submerged: self.player.in_water,
        };
        let total = match block_break_ticks(state, &params) {
            Some(ticks) if ticks > 0 && def.diggable => ticks,
            _ => return true,
        };
        self.digging = Some(DigState {
            pos: hit.pos,
            elapsed: 0,
            total,
        });
        true
    }

    /// Release the mouse button while breaking.
    pub fn stop_break(&mut self, out: &mut Vec<sbk::Packet>) {
        if let Some(dig) = self.digging.take() {
            if !self.is_creative() {
                out.push(sbk::Packet::BlockDig(sbk::BlockDig {
                    status: 1, // ABORTED
                    location: dig.pos,
                    face: 1,
                }));
            }
        }
    }

    /// Place the selected hotbar block on the targeted face.
    pub fn place_block(&mut self, out: &mut Vec<sbk::Packet>) -> bool {
        let Some(hit) = self.target else {
            return false;
        };
        let held = self.selected_slot();
        if held.item_id <= 0 || held.count <= 0 {
            return false;
        }
        let block_id = held.item_id as u16;
        if block_id == 0 || block_id > 255 {
            return false;
        }
        if rc_core::block_registry().by_id(block_id).is_none() {
            return false;
        }
        let placed = BlockState::new(block_id, (held.damage.rem_euclid(16)) as u8);
        let Some(target) = placement_position(&self.world, &hit, placed) else {
            return false;
        };
        let player_box = self.player.bbox();
        let others: Vec<rc_core::Aabb> = self
            .entities
            .values()
            .filter(|e| e.pos.distance(self.player.position) < 8.0)
            .map(|e| rc_core::Aabb::from_entity(e.pos, 0.6, 1.8))
            .collect();
        if !can_place_at(&self.world, target, placed, player_box, &others) {
            return false;
        }
        out.push(sbk::Packet::BlockPlace(sbk::BlockPlace {
            location: hit.pos,
            direction: hit.face.index() as i8,
            held_item: held,
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        }));
        true
    }

    /// Send a chat message (server commands start with `/`).
    pub fn send_chat(message: &str, out: &mut Vec<sbk::Packet>) -> bool {
        let trimmed = message.trim();
        if trimmed.is_empty() || trimmed.chars().count() > 100 {
            return false;
        }
        out.push(sbk::Packet::Chat(sbk::Chat {
            message: trimmed.to_string(),
        }));
        true
    }

    /// Close an open container window.
    pub fn close_window(&mut self, out: &mut Vec<sbk::Packet>) {
        if let Some(id) = self.open_window.take() {
            out.push(sbk::Packet::CloseWindow(sbk::CloseWindow { window_id: id }));
        }
    }

    /// Block coordinates of the local player's chunk.
    pub fn player_chunk(&self) -> ChunkPos {
        ChunkPos::new(
            self.player.position.x.floor() as i32 >> 4,
            self.player.position.z.floor() as i32 >> 4,
        )
    }
}

static EMPTY_SLOT: Slot = Slot {
    item_id: -1,
    count: 0,
    damage: 0,
    nbt: None,
};

/// Default creative hotbar: stone, dirt, grass, cobblestone, planks, logs,
/// bricks, glass, sand.
const CREATIVE_HOTBAR: [i16; 9] = [1, 2, 3, 4, 5, 17, 45, 20, 12];

/// Convert a fixed-point entity coordinate (1/32 block) to blocks.
fn fixed_pos(x: i32, y: i32, z: i32) -> DVec3 {
    DVec3::new(x as f64, y as f64, z as f64) / 32.0
}

/// Convert a protocol angle byte to degrees (0..360; signed values are wrapped
/// by the caller's trigonometry and by `rem_euclid` for yaw).
pub fn byte_to_angle(byte: i8) -> f32 {
    byte as f32 * 360.0 / 256.0
}

/// Map a broken block id to a 1.8.9 dig sound event.
pub fn break_sound_for(block_id: u16) -> &'static str {
    match block_id {
        2 => "dig.grass",
        12 => "dig.sand",
        13 | 3 | 82 => "dig.gravel",
        20 | 95 | 102 | 160 | 89 => "random.glass",
        5
        | 17
        | 25
        | 47
        | 53
        | 54
        | 64
        | 65
        | 68
        | 84
        | 85
        | 96
        | 107
        | 125..=126
        | 134..=136
        | 145..=147
        | 162
        | 183..=188
        | 193..=197 => "dig.wood",
        49 | 90 | 122 => "dig.glass",
        _ => "dig.stone",
    }
}

/// Flatten a 1.8.9 JSON chat component into plain text and strip legacy `§`
/// formatting codes (the built-in font has no colour glyphs).
pub fn chat_plain_text(json: &str) -> String {
    let trimmed = json.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let value: serde_json::Value = match serde_json::from_str(trimmed) {
        Ok(v) => v,
        Err(_) => return strip_formatting(trimmed),
    };
    let mut out = String::new();
    flatten_component(&value, &mut out);
    strip_formatting(&out)
}

fn flatten_component(value: &serde_json::Value, out: &mut String) {
    match value {
        serde_json::Value::String(s) => out.push_str(s),
        serde_json::Value::Array(items) => {
            for item in items {
                flatten_component(item, out);
            }
        }
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::String(text)) = map.get("text") {
                out.push_str(text);
            }
            if let Some(serde_json::Value::String(key)) = map.get("translate") {
                out.push_str(&translate_key(key));
                if let Some(serde_json::Value::Array(args)) = map.get("with") {
                    let mut first = true;
                    for arg in args {
                        out.push(if first { ' ' } else { ',' });
                        first = false;
                        flatten_component(arg, out);
                    }
                }
            }
            if let Some(serde_json::Value::Array(extra)) = map.get("extra") {
                for item in extra {
                    flatten_component(item, out);
                }
            }
        }
        _ => {}
    }
}

/// Common vanilla chat translation keys, used when a component uses
/// `translate` instead of plain `text`.
fn translate_key(key: &str) -> String {
    match key {
        "multiplayer.player.joined" => String::from("joined the game"),
        "multiplayer.player.left" => String::from("left the game"),
        "chat.type.text" => String::from("<"),
        "chat.type.admin" => String::from("["),
        "chat.type.announcement" => String::from("["),
        "death.attack.generic" => String::from("died"),
        _ => key.to_string(),
    }
}

/// Remove `§x` formatting codes from a string.
pub fn strip_formatting(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '§' {
            chars.next();
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_chunk(stone_floor: bool) -> rc_world::Chunk {
        let mut chunk = rc_world::Chunk::new(ChunkPos::new(0, 0));
        chunk.set_biomes([1u8; 256]);
        if stone_floor {
            for z in 0..16 {
                for x in 0..16 {
                    for y in 0..=63 {
                        chunk.set_block_generated(x, y, z, BlockState::new(1, 0));
                    }
                }
            }
            // Target block to break within reach of the player.
            chunk.set_block_generated(7, 65, 6, BlockState::new(1, 0));
            chunk.refresh_heightmap();
        }
        chunk
    }

    fn ready_state() -> (GameState, Vec<sbk::Packet>) {
        let mut g = GameState::new("Tester");
        let mut out = Vec::new();
        g.handle_packet(
            cbk::Packet::Login(cbk::Login {
                entity_id: 7,
                game_mode: GameMode::Creative.as_u8(),
                dimension: 0,
                difficulty: 2,
                max_players: 20,
                level_type: String::from("default"),
                reduced_debug_info: false,
            }),
            &mut out,
        );
        g.handle_packet(
            cbk::Packet::SpawnPosition(cbk::SpawnPosition {
                location: BlockPos::new(8, 64, 8),
            }),
            &mut out,
        );
        g.handle_packet(
            cbk::Packet::Abilities(cbk::Abilities {
                flags: 0x0c,
                flying_speed: 0.05,
                walking_speed: 0.1,
            }),
            &mut out,
        );
        g.world.insert(test_chunk(true));
        g.player.teleport(DVec3::new(8.5, 64.0, 8.5), 0.0, 0.0);
        // Let the player settle on the floor.
        for _ in 0..4 {
            g.tick(&MoveInput::default(), false, &mut out);
        }
        (g, out)
    }

    #[test]
    fn login_and_abilities_set_state() {
        let (g, _) = ready_state();
        assert_eq!(g.entity_id, 7);
        assert_eq!(g.game_mode, GameMode::Creative);
        assert!(g.joined);
        assert!(g.is_creative());
        assert!(g.player.allow_flying);
        assert!(g.player.on_ground, "player should settle on the floor");
        assert_eq!(g.player.position.y, 64.0);
    }

    #[test]
    fn keepalive_is_echoed() {
        let (mut g, mut out) = ready_state();
        g.handle_packet(
            cbk::Packet::KeepAlive(cbk::KeepAlive {
                keep_alive_id: 12345,
            }),
            &mut out,
        );
        assert!(matches!(
            out.last(),
            Some(sbk::Packet::KeepAlive(k)) if k.keep_alive_id == 12345
        ));
    }

    #[test]
    fn chunk_packet_inserts_chunk_and_marks_neighbours_dirty() {
        let mut g = GameState::new("Tester");
        let mut out = Vec::new();
        // Build a minimal packet: one section (y=0) of stone below y=16 and biomes.
        let mut data = Vec::new();
        let mut blocks = vec![0u8; 4096];
        for (i, block) in blocks.iter_mut().enumerate() {
            if (i / 256) < 4 {
                *block = 1;
            }
        }
        data.extend(&blocks);
        data.extend(vec![0u8; 2048]); // meta
        data.extend(vec![0u8; 2048]); // block light
        data.extend(vec![0xffu8; 2048]); // sky light
        data.extend([1u8; 256]); // biomes
        g.handle_packet(
            cbk::Packet::MapChunk(cbk::MapChunk {
                x: 0,
                z: 0,
                ground_up: true,
                bit_map: 1,
                chunk_data: data,
            }),
            &mut out,
        );
        assert_eq!(g.world.len(), 1);
        assert_eq!(g.chunks_received, 1);
        assert!(g.world.is_loaded(4, 4));
        assert_eq!(
            g.world.get_block(BlockPos::new(4, 2, 4)),
            BlockState::new(1, 0)
        );
        let dirty = g.take_dirty_chunks();
        assert_eq!(dirty.len(), 5);
        assert!(g.take_dirty_chunks().is_empty());
    }

    #[test]
    fn block_change_and_multi_block_change_update_world() {
        let (mut g, mut out) = ready_state();
        g.handle_packet(
            cbk::Packet::BlockChange(cbk::BlockChange {
                location: BlockPos::new(2, 64, 2),
                type_: BlockState::new(4, 1).0 as i32,
            }),
            &mut out,
        );
        assert_eq!(
            g.world.get_block(BlockPos::new(2, 64, 2)),
            BlockState::new(4, 1)
        );
        assert!(g.take_dirty_chunks().contains(&ChunkPos::new(0, 0)));
        assert!(g
            .world
            .set_block(BlockPos::new(4, 65, 0), BlockState::new(4, 0)));
        assert!(g
            .world
            .set_block(BlockPos::new(4, 65, 0), BlockState::new(1, 0)));
        g.handle_packet(
            cbk::Packet::MultiBlockChange(cbk::MultiBlockChange {
                chunk_x: 0,
                chunk_z: 0,
                records: vec![
                    cbk::MultiBlockChangeRecordsItem {
                        horizontal_pos: 6 << 4 | 2,
                        y: 65,
                        block_id: BlockState::new(5, 2).0 as i32,
                    },
                    cbk::MultiBlockChangeRecordsItem {
                        horizontal_pos: 15 << 4 | 15,
                        y: 70,
                        block_id: 0,
                    },
                ],
            }),
            &mut out,
        );
        assert_eq!(
            g.world.get_block(BlockPos::new(6, 65, 2)),
            BlockState::new(5, 2)
        );
        assert!(g.take_dirty_chunks().contains(&ChunkPos::new(0, 0)));
    }

    #[test]
    fn movement_is_predicted_and_sent() {
        let (mut g, mut out) = ready_state();
        let fwd = MoveInput {
            forward: 1.0,
            ..MoveInput::default()
        };
        let start = g.player.position;
        for _ in 0..20 {
            g.tick(&fwd, true, &mut out);
        }
        assert!(
            g.player.position.z > start.z + 1.0,
            "player should walk forward"
        );
        let position_packets = out
            .iter()
            .filter(|p| matches!(p, sbk::Packet::PositionLook(_)))
            .count();
        assert!(
            position_packets >= 15,
            "expected movement packets, got {position_packets}"
        );
        // Let the player come to rest; afterwards no extra packets are sent.
        for _ in 0..20 {
            g.tick(&MoveInput::default(), false, &mut out);
        }
        out.clear();
        g.tick(&MoveInput::default(), true, &mut out);
        out.clear();
        g.tick(&MoveInput::default(), true, &mut out);
        assert!(
            out.is_empty(),
            "idle tick should not resend unchanged movement"
        );
    }

    #[test]
    fn server_position_correction_applies_flags() {
        let (mut g, mut out) = ready_state();
        let before = g.player.position;
        g.handle_packet(
            cbk::Packet::Position(cbk::Position {
                x: 10.0,
                y: 70.0,
                z: 10.0,
                yaw: 90.0,
                pitch: 10.0,
                flags: 0,
            }),
            &mut out,
        );
        assert_eq!(g.player.position, DVec3::new(10.0, 70.0, 10.0));
        assert_eq!(g.player.yaw, 90.0);
        assert!(g.corrections >= 1);
        // Relative flags add to the current position.
        g.handle_packet(
            cbk::Packet::Position(cbk::Position {
                x: 0.5,
                y: 0.0,
                z: -1.0,
                yaw: 10.0,
                pitch: 0.0,
                flags: 0x01 | 0x02 | 0x04 | 0x08,
            }),
            &mut out,
        );
        assert_eq!(g.player.position, DVec3::new(10.5, 70.0, 9.0));
        assert_eq!(g.player.yaw, 100.0);
        assert_eq!(g.player.pitch, 10.0);
        assert_ne!(before, g.player.position);
        assert!(g.last_sent.is_none());
    }

    #[test]
    fn chat_health_time_and_xp_are_tracked() {
        let (mut g, mut out) = ready_state();
        g.handle_packet(
            cbk::Packet::Chat(cbk::Chat {
                message: String::from(r#"{"text":"§aHello §lworld"}"#),
                position: 0,
            }),
            &mut out,
        );
        assert_eq!(g.chat.back().unwrap().text, "Hello world");
        g.handle_packet(
            cbk::Packet::UpdateHealth(cbk::UpdateHealth {
                health: 12.5,
                food: 15,
                food_saturation: 2.0,
            }),
            &mut out,
        );
        assert_eq!(g.health, 12.5);
        assert_eq!(g.food, 15);
        assert!(g.player.can_sprint);
        g.handle_packet(
            cbk::Packet::UpdateTime(cbk::UpdateTime { age: 7, time: 6000 }),
            &mut out,
        );
        assert_eq!(g.world_time, 6000);
        assert_eq!(g.world_age, 7);
        g.handle_packet(
            cbk::Packet::Experience(cbk::Experience {
                experience_bar: 0.5,
                level: 3,
                total_experience: 40,
            }),
            &mut out,
        );
        assert_eq!(g.xp_level, 3);
        assert_eq!(g.xp_bar, 0.5);
        // Old chat lines expire after 200 ticks.
        for _ in 0..205 {
            g.tick(&MoveInput::default(), false, &mut out);
        }
        assert!(g.chat.is_empty());
    }

    #[test]
    fn entities_spawn_move_and_destroy() {
        let (mut g, mut out) = ready_state();
        let uuid = Uuid::from_u128(0x1234);
        g.handle_packet(
            cbk::Packet::PlayerInfo(cbk::PlayerInfo {
                action: 0,
                data: vec![cbk::PlayerInfoEntry {
                    uuid,
                    data: cbk::PlayerInfoEntryData::AddPlayer {
                        name: String::from("Alex"),
                        properties: vec![],
                        gamemode: 0,
                        ping: 5,
                        display_name: None,
                    },
                }],
            }),
            &mut out,
        );
        assert_eq!(g.players.get(&uuid).unwrap().name, "Alex");
        g.handle_packet(
            cbk::Packet::NamedEntitySpawn(cbk::NamedEntitySpawn {
                entity_id: 99,
                player_uuid: uuid,
                x: 100 * 32,
                y: 64 * 32,
                z: 200 * 32,
                yaw: 64,
                pitch: 0,
                current_item: 0,
                metadata: rc_proto::EntityMetadata(vec![]),
            }),
            &mut out,
        );
        let e = g.entities.get(&99).unwrap();
        assert_eq!(e.kind, RemoteKind::Player);
        assert_eq!(e.name.as_deref(), Some("Alex"));
        assert_eq!(e.pos, DVec3::new(100.0, 64.0, 200.0));
        assert_eq!(e.yaw, 90.0);
        g.handle_packet(
            cbk::Packet::RelEntityMove(cbk::RelEntityMove {
                entity_id: 99,
                d_x: 32,
                d_y: 0,
                d_z: -16,
                on_ground: true,
            }),
            &mut out,
        );
        assert_eq!(g.entities[&99].pos, DVec3::new(101.0, 64.0, 199.5));
        assert!(g.entities[&99].on_ground);
        g.handle_packet(
            cbk::Packet::EntityTeleport(cbk::EntityTeleport {
                entity_id: 99,
                x: 0,
                y: 70 * 32,
                z: 0,
                yaw: 0,
                pitch: 0,
                on_ground: false,
            }),
            &mut out,
        );
        assert_eq!(g.entities[&99].pos, DVec3::new(0.0, 70.0, 0.0));
        g.handle_packet(
            cbk::Packet::EntityDestroy(cbk::EntityDestroy {
                entity_ids: vec![99],
            }),
            &mut out,
        );
        assert!(g.entities.is_empty());
        g.handle_packet(
            cbk::Packet::PlayerInfo(cbk::PlayerInfo {
                action: 4,
                data: vec![cbk::PlayerInfoEntry {
                    uuid,
                    data: cbk::PlayerInfoEntryData::RemovePlayer,
                }],
            }),
            &mut out,
        );
        assert!(g.players.is_empty());
    }

    #[test]
    fn creative_hotbar_and_breaking_and_placing() {
        let (mut g, mut out) = ready_state();
        g.init_creative_hotbar(&mut out);
        assert_eq!(out.len(), 9);
        assert!(out
            .iter()
            .all(|p| matches!(p, sbk::Packet::SetCreativeSlot(_))));
        g.init_creative_hotbar(&mut out);
        assert_eq!(out.len(), 9, "hotbar is only initialised once");
        g.select_hotbar(3, &mut out);
        assert!(matches!(
            out.last(),
            Some(sbk::Packet::HeldItemSlot(h)) if h.slot_id == 3
        ));
        assert_eq!(g.selected_slot().item_id, 4);

        // Break: aim at the block at (7, 65, 6) from (8.5, 65.62, 8.5).
        g.player.teleport(DVec3::new(8.5, 64.0, 8.5), 0.0, 0.0);
        let eye = g.player.eye_position();
        let dir = (DVec3::new(7.5, 65.5, 6.5) - eye).normalize();
        let yaw = (-dir.x).atan2(dir.z).to_degrees() as f32;
        let pitch = (-dir.y).asin().to_degrees() as f32;
        g.player.yaw = yaw;
        g.player.pitch = pitch;
        g.tick(&MoveInput::default(), false, &mut out);
        let target = g.target.expect("raycast should hit the test block");
        assert_eq!(target.pos, BlockPos::new(7, 65, 6), "hit {:?}", target.pos);
        out.clear();
        assert!(g.start_break(&mut out));
        assert!(matches!(
            out.last(),
            Some(sbk::Packet::BlockDig(d)) if d.status == 0 && d.location == BlockPos::new(7, 65, 6)
        ));

        // Place: aim down at the floor one block ahead (pitch 60 from the
        // eye reaches z + 0.94, so the target block is in the next column and
        // does not intersect the player).
        g.player.teleport(DVec3::new(8.5, 64.0, 8.5), 0.0, 60.0);
        g.tick(&MoveInput::default(), false, &mut out);
        let hit = g.target.expect("raycast should hit the floor");
        assert_eq!(hit.pos, BlockPos::new(8, 63, 9), "floor hit {:?}", hit.pos);
        assert_eq!(
            hit.face,
            rc_core::Direction::Up,
            "hit should be top face, got {:?}",
            hit.face
        );
        out.clear();
        assert!(g.place_block(&mut out));
        match out.last() {
            Some(sbk::Packet::BlockPlace(p)) => {
                assert_eq!(p.held_item.item_id, 4);
                assert_eq!(p.location, hit.pos);
                assert_eq!(p.direction, 1);
            }
            other => panic!("expected BlockPlace, got {other:?}"),
        }
    }

    #[test]
    fn survival_breaking_tracks_time_and_finishes() {
        let (mut g, mut out) = ready_state();
        g.game_mode = GameMode::Survival;
        g.player.teleport(DVec3::new(8.5, 64.0, 8.5), 0.0, 0.0);
        // Aim at stone at (7,65,6).
        let eye = g.player.eye_position();
        let dir = (DVec3::new(7.5, 65.5, 6.5) - eye).normalize();
        g.player.yaw = (-dir.x).atan2(dir.z).to_degrees() as f32;
        g.player.pitch = (-dir.y).asin().to_degrees() as f32;
        g.tick(&MoveInput::default(), false, &mut out);
        assert_eq!(g.target.unwrap().pos, BlockPos::new(7, 65, 6));
        out.clear();
        assert!(g.start_break(&mut out));
        assert!(matches!(out.last(), Some(sbk::Packet::BlockDig(d)) if d.status == 0));
        let dig = g.digging.expect("survival digging state");
        assert!(dig.total > 1);
        // Releasing sends ABORT.
        g.stop_break(&mut out);
        assert!(matches!(out.last(), Some(sbk::Packet::BlockDig(d)) if d.status == 1));
        assert!(g.digging.is_none());
        // Press again and hold for the full duration: FINISH is sent once.
        g.start_break(&mut out);
        let total = g.digging.unwrap().total;
        out.clear();
        for _ in 0..total {
            g.tick(&MoveInput::default(), false, &mut out);
        }
        assert!(out
            .iter()
            .any(|p| matches!(p, sbk::Packet::BlockDig(d) if d.status == 2)));
        assert!(g.digging.is_none());
    }

    #[test]
    fn placing_needs_a_placeable_selected_slot() {
        let (mut g, mut out) = ready_state();
        // Creative server inventory starts empty: placing does nothing.
        g.player.teleport(DVec3::new(8.5, 64.0, 8.5), 0.0, 60.0);
        g.tick(&MoveInput::default(), false, &mut out);
        assert!(!g.place_block(&mut out));
        g.init_creative_hotbar(&mut out);
        assert!(g.place_block(&mut out));
    }

    #[test]
    fn respawn_clears_world_and_bumps_generation() {
        let (mut g, mut out) = ready_state();
        let gen_before = g.world_generation;
        g.handle_packet(
            cbk::Packet::Respawn(cbk::Respawn {
                dimension: -1,
                difficulty: 3,
                gamemode: 0,
                level_type: String::from("flat"),
            }),
            &mut out,
        );
        assert!(g.world.is_empty());
        assert_eq!(g.world_generation, gen_before + 1);
        assert_eq!(g.dimension, -1);
        assert_eq!(g.game_mode, GameMode::Survival);
    }

    #[test]
    fn kick_and_chat_component_flattening() {
        let (mut g, mut out) = ready_state();
        g.handle_packet(
            cbk::Packet::KickDisconnect(cbk::KickDisconnect {
                reason: String::from(r#"{"text":"Server closed"}"#),
            }),
            &mut out,
        );
        assert_eq!(g.server_disconnected.as_deref(), Some("Server closed"));
        assert_eq!(
            chat_plain_text(r#"{"text":"Hi ","extra":[{"text":"there"}]}"#),
            "Hi there"
        );
        assert_eq!(
            chat_plain_text(
                r#"{"translate":"multiplayer.player.joined","with":[{"text":"Alex"}]}"#
            ),
            "joined the game Alex"
        );
        assert_eq!(chat_plain_text("plain §cRED"), "plain RED");
        assert_eq!(
            chat_plain_text(r#"{"text":"<Alex> hello"}"#),
            "<Alex> hello"
        );
    }

    #[test]
    fn window_items_set_slot_and_open_window() {
        let (mut g, mut out) = ready_state();
        let mut items = vec![Slot::empty(); 45];
        items[36] = Slot::new(1, 64, 0);
        items[37] = Slot::new(3, 32, 0);
        g.handle_packet(
            cbk::Packet::WindowItems(cbk::WindowItems {
                window_id: 0,
                items,
            }),
            &mut out,
        );
        assert_eq!(g.hotbar_slot(0).item_id, 1);
        assert_eq!(g.hotbar_slot(1).count, 32);
        g.handle_packet(
            cbk::Packet::SetSlot(cbk::SetSlot {
                window_id: 0,
                slot: 36,
                item: Slot::empty(),
            }),
            &mut out,
        );
        assert_eq!(g.hotbar_slot(0).item_id, -1);
        g.handle_packet(
            cbk::Packet::OpenWindow(cbk::OpenWindow {
                window_id: 2,
                inventory_type: String::from("minecraft:chest"),
                window_title: String::from("Chest"),
                slot_count: 27,
                entity_id: None,
            }),
            &mut out,
        );
        assert_eq!(g.open_window, Some(2));
        g.close_window(&mut out);
        assert_eq!(g.open_window, None);
        assert!(matches!(out.last(), Some(sbk::Packet::CloseWindow(c)) if c.window_id == 2));
    }
}
