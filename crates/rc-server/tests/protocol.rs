//! End-to-end tests against a real TCP server using the rc-proto client
//! connection layer (handshake, status, login, compression and Play state).

use rc_core::{BlockPos, BlockState, ChunkPos};
use rc_proto::packets::play::{clientbound as cbk, serverbound as sbk};
use rc_proto::{query_status, ClientboundPacket, Connection, ServerboundPacket, Slot};
use rc_server::{IntegratedServer, ServerConfig, ServerHandle};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

fn test_config() -> ServerConfig {
    ServerConfig {
        bind: String::from("127.0.0.1"),
        port: 0,
        seed: Some(4242),
        view_distance: 2,
        chunks_per_tick: 8,
        compression_threshold: Some(256),
        ..ServerConfig::default()
    }
}

fn creative_config() -> ServerConfig {
    ServerConfig {
        game_mode: rc_core::GameMode::Creative,
        ..test_config()
    }
}

/// Read the next Play packet, answering keep-alives from the server.
async fn next_packet(conn: &mut Connection) -> ClientboundPacket {
    loop {
        let packet = tokio::time::timeout(Duration::from_secs(10), conn.read_clientbound())
            .await
            .expect("timed out waiting for server packet")
            .expect("failed to read server packet");
        if let ClientboundPacket::Play(cbk::Packet::KeepAlive(keep_alive)) = &packet {
            conn.write_serverbound(&ServerboundPacket::Play(sbk::Packet::KeepAlive(
                sbk::KeepAlive {
                    keep_alive_id: keep_alive.keep_alive_id,
                },
            )))
            .await
            .expect("failed to answer keep-alive");
            continue;
        }
        return packet;
    }
}

async fn read_until<F>(conn: &mut Connection, limit: usize, mut done: F) -> Vec<ClientboundPacket>
where
    F: FnMut(&ClientboundPacket) -> bool,
{
    let mut seen = Vec::new();
    for _ in 0..limit {
        let packet = next_packet(conn).await;
        let matched = done(&packet);
        seen.push(packet);
        if matched {
            return seen;
        }
    }
    let names: Vec<&str> = seen.iter().map(|packet| packet.name()).collect();
    panic!("expected packet not seen within {limit} packets; seen: {names:?}");
}

/// Connect and finish the offline login handshake. Returns once Login and
/// SpawnPosition have been received (other join packets may still be queued).
async fn connect_player(
    addr: std::net::SocketAddr,
    name: &str,
) -> (Connection, cbk::Login, BlockPos) {
    let mut conn = Connection::connect(addr).await.expect("connect");
    conn.send_login_start("localhost", 25565, name)
        .await
        .expect("send login start");
    let mut login: Option<cbk::Login> = None;
    let mut spawn: Option<BlockPos> = None;
    for _ in 0..50 {
        let packet = next_packet(&mut conn).await;
        match &packet {
            ClientboundPacket::Play(cbk::Packet::Login(data)) => login = Some(data.clone()),
            ClientboundPacket::Play(cbk::Packet::SpawnPosition(data)) => {
                spawn = Some(data.location)
            }
            _ => {}
        }
        if login.is_some() && spawn.is_some() {
            break;
        }
    }
    (
        conn,
        login.expect("Join Game packet"),
        spawn.expect("Spawn Position packet"),
    )
}

async fn send_play(conn: &mut Connection, packet: sbk::Packet) {
    conn.write_serverbound(&ServerboundPacket::Play(packet))
        .await
        .expect("send play packet");
}

fn section_data_len(bit_map: u16) -> usize {
    bit_map.count_ones() as usize * (4096 + 2048 + 2048 + 2048) + 256
}

fn chunk_block_at(packet: &cbk::MapChunk, x: i32, y: i32, z: i32) -> Option<BlockState> {
    if !(0..256).contains(&y) {
        return None;
    }
    let section_y = (y / 16) as usize;
    if packet.bit_map & (1u16 << section_y) == 0 {
        return None;
    }
    let lx = x.rem_euclid(16) as usize;
    let lz = z.rem_euclid(16) as usize;
    let ly = (y % 16) as usize;
    let section_len = 4096 + 2048 + 2048 + 2048;
    let before = (packet.bit_map & ((1u16 << section_y) - 1)).count_ones() as usize;
    let start = before * section_len;
    let index = ly * 256 + lz * 16 + lx;
    let id = packet.chunk_data[start + index] as u16;
    let meta_byte = packet.chunk_data[start + 4096 + (index >> 1)];
    let meta = if index & 1 == 0 {
        meta_byte & 0x0f
    } else {
        meta_byte >> 4
    };
    Some(BlockState::new(id, meta))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_ping_reports_protocol_and_online_players() {
    let server = ServerHandle::start(test_config()).await.unwrap();
    let status = query_status(server.local_addr()).await.unwrap();
    assert_eq!(status.version.protocol, 47);
    assert_eq!(status.version.name, "1.8.9");
    let players = status.players.as_ref().unwrap();
    assert_eq!(players.max, 20);
    assert_eq!(players.online, 0);
    assert_eq!(
        status.description,
        serde_json::json!("A RustCraft 1.8.9 server")
    );

    let (_steve, _login, _spawn) = connect_player(server.local_addr(), "Steve").await;
    let status = query_status(server.local_addr()).await.unwrap();
    assert_eq!(status.players.unwrap().online, 1);
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn legacy_ping_returns_utf16_response() {
    let server = ServerHandle::start(test_config()).await.unwrap();
    let mut stream = TcpStream::connect(server.local_addr()).await.unwrap();
    stream.write_all(&[0xfe, 0x01]).await.unwrap();
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), stream.read_to_end(&mut response))
        .await
        .expect("legacy ping read timeout")
        .expect("legacy ping read");
    assert_eq!(response[0], 0xff);
    let chars = u16::from_be_bytes([response[1], response[2]]) as usize;
    let units: Vec<u16> = response[3..]
        .chunks_exact(2)
        .map(|c| u16::from_be_bytes([c[0], c[1]]))
        .collect();
    assert_eq!(units.len(), chars);
    let text = String::from_utf16(&units).unwrap();
    let fields: Vec<&str> = text.split('\0').collect();
    assert_eq!(fields[0], "§1");
    assert_eq!(fields[1], "47");
    assert_eq!(fields[2], "1.8.9");
    assert_eq!(fields[3], "A RustCraft 1.8.9 server");
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_login_join_sequence_and_chunk_layout() {
    let server = ServerHandle::start(creative_config()).await.unwrap();
    let addr = server.local_addr();
    let (mut steve, login, spawn) = connect_player(addr, "Steve").await;
    assert!(login.entity_id > 0);
    assert_eq!(login.game_mode, 1);
    assert_eq!(login.dimension, 0);
    assert_eq!(login.difficulty, 2);
    assert_eq!(login.max_players, 20);
    assert_eq!(login.level_type, "default");
    assert!(!login.reduced_debug_info);

    // The rest of the join queue follows: PlayerInfo, NamedEntitySpawn and the
    // spawn chunk.
    let join_rest = read_until(&mut steve, 200, |packet| {
        matches!(packet, ClientboundPacket::Play(cbk::Packet::MapChunk(_)))
    })
    .await;
    let mut saw_player_info = false;
    let mut saw_abilities = false;
    let mut spawn_chunk: Option<cbk::MapChunk> = None;
    for packet in &join_rest {
        match packet {
            ClientboundPacket::Play(cbk::Packet::PlayerInfo(info)) => {
                assert_eq!(info.action, 0);
                assert!(info.data.iter().any(|entry| matches!(
                    &entry.data,
                    cbk::PlayerInfoEntryData::AddPlayer { name, .. } if name == "Steve"
                )));
                saw_player_info = true;
            }
            ClientboundPacket::Play(cbk::Packet::Abilities(abilities)) => {
                assert_eq!(abilities.flags, 0x0c);
                saw_abilities = true;
            }
            ClientboundPacket::Play(cbk::Packet::MapChunk(chunk)) => {
                spawn_chunk = Some(chunk.clone());
            }
            ClientboundPacket::Play(cbk::Packet::CustomPayload(payload)) => {
                assert_eq!(payload.channel, "MC|Brand");
            }
            _ => {}
        }
    }
    assert!(saw_player_info, "PlayerInfo AddPlayer for self");
    assert!(saw_abilities, "Abilities packet with creative flags");
    let spawn_chunk = spawn_chunk.expect("spawn chunk packet");
    assert_eq!(spawn_chunk.x, spawn.x.div_euclid(16));
    assert_eq!(spawn_chunk.z, spawn.z.div_euclid(16));
    assert!(spawn_chunk.ground_up);
    assert_eq!(
        spawn_chunk.chunk_data.len(),
        section_data_len(spawn_chunk.bit_map)
    );
    // The terrain below the spawn point is solid, and the biome array is 256 bytes.
    let below = spawn.offset(0, -1, 0);
    let state = chunk_block_at(&spawn_chunk, below.x, below.y, below.z).expect("section present");
    assert!(!state.is_air(), "block below spawn should be solid");
    let biomes = &spawn_chunk.chunk_data[spawn_chunk.chunk_data.len() - 256..];
    assert!(biomes.iter().any(|b| *b <= 39));

    // Second player sees the first player announced and spawned.
    let (_alex, alex_login, _alex_spawn) = connect_player(addr, "Alex").await;
    assert_ne!(alex_login.entity_id, login.entity_id);
    let alex_rest = read_until(&mut steve, 200, |packet| {
        matches!(packet, ClientboundPacket::Play(cbk::Packet::PlayerInfo(_)))
    })
    .await;
    assert!(alex_rest.iter().any(|packet| matches!(
        packet,
        ClientboundPacket::Play(cbk::Packet::PlayerInfo(info))
            if info.data.iter().any(|entry| matches!(&entry.data, cbk::PlayerInfoEntryData::AddPlayer { name, .. } if name == "Alex"))
    )));
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn creative_block_place_and_break_are_broadcast() {
    let server = ServerHandle::start(creative_config()).await.unwrap();
    let addr = server.local_addr();
    let (mut steve, login, spawn) = connect_player(addr, "Steve").await;
    let (mut alex, _alex_login, _alex_spawn) = connect_player(addr, "Alex").await;
    read_until(&mut steve, 200, |packet| {
        matches!(packet, ClientboundPacket::Play(cbk::Packet::MapChunk(_)))
    })
    .await;
    read_until(&mut alex, 200, |packet| {
        matches!(packet, ClientboundPacket::Play(cbk::Packet::MapChunk(_)))
    })
    .await;

    let target = spawn.offset(0, 2, 0);
    send_play(
        &mut steve,
        sbk::Packet::BlockPlace(sbk::BlockPlace {
            location: target,
            direction: 0,
            held_item: Slot::new(1, 64, 0),
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        }),
    )
    .await;

    let expected = BlockState::new(1, 0).0 as i32;
    let steve_seen = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::BlockChange(change))
                if change.location == target && change.type_ == expected
        )
    })
    .await;
    assert!(steve_seen.iter().any(|packet| matches!(
        packet,
        ClientboundPacket::Play(cbk::Packet::BlockChange(change))
            if change.location == target && change.type_ == expected
    )));
    let _ = read_until(&mut alex, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::BlockChange(change))
                if change.location == target && change.type_ == expected
        )
    })
    .await;

    // Break it again (creative, start digging breaks immediately).
    send_play(
        &mut steve,
        sbk::Packet::BlockDig(sbk::BlockDig {
            status: 0,
            location: target,
            face: 1,
        }),
    )
    .await;
    let _ = read_until(&mut alex, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::BlockChange(change))
                if change.location == target && change.type_ == 0
        )
    })
    .await;
    let steve_broken = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::WorldEvent(event))
                if event.effect_id == 2001 && event.location == target
        )
    })
    .await;
    assert!(steve_broken.iter().any(|packet| matches!(
        packet,
        ClientboundPacket::Play(cbk::Packet::BlockChange(change))
            if change.location == target && change.type_ == 0
    )));
    assert!(steve_broken.iter().any(|packet| matches!(
        packet,
        ClientboundPacket::Play(cbk::Packet::WorldEvent(event))
            if event.effect_id == 2001
                && event.location == target
                && event.data == 1
    )));
    let _ = login;
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn movement_broadcasts_and_rejects_teleport_cheats() {
    let server = ServerHandle::start(creative_config()).await.unwrap();
    let addr = server.local_addr();
    let (mut steve, login, spawn) = connect_player(addr, "Steve").await;
    let (mut alex, _alex_login, _alex_spawn) = connect_player(addr, "Alex").await;
    read_until(&mut steve, 200, |packet| {
        matches!(packet, ClientboundPacket::Play(cbk::Packet::MapChunk(_)))
    })
    .await;
    read_until(&mut alex, 200, |packet| {
        matches!(packet, ClientboundPacket::Play(cbk::Packet::MapChunk(_)))
    })
    .await;
    // Drain the announcement of Alex from Steve's queue.
    let _ = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::NamedEntitySpawn(spawn))
                if spawn.entity_id != login.entity_id
        )
    })
    .await;

    // Legitimate look + small move.
    let base = glam::DVec3::new(spawn.x as f64 + 0.5, spawn.y as f64, spawn.z as f64 + 0.5);
    send_play(
        &mut steve,
        sbk::Packet::PositionLook(sbk::PositionLook {
            x: base.x,
            y: base.y,
            z: base.z,
            yaw: 90.0,
            pitch: 10.0,
            on_ground: true,
        }),
    )
    .await;
    let _ = read_until(&mut alex, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::EntityLook(look))
                if look.entity_id == login.entity_id && look.yaw == 64
        )
    })
    .await;

    send_play(
        &mut steve,
        sbk::Packet::PositionLook(sbk::PositionLook {
            x: base.x + 0.3,
            y: base.y,
            z: base.z,
            yaw: 90.0,
            pitch: 10.0,
            on_ground: true,
        }),
    )
    .await;
    let _ = read_until(&mut alex, 200, |packet| match packet {
        ClientboundPacket::Play(cbk::Packet::RelEntityMove(movement)) => {
            movement.entity_id == login.entity_id && movement.d_x == 10
        }
        ClientboundPacket::Play(cbk::Packet::EntityMoveLook(movement)) => {
            movement.entity_id == login.entity_id && movement.d_x == 10
        }
        _ => false,
    })
    .await;

    // Cheat attempt: jump 100 blocks in one packet. The server snaps us back.
    send_play(
        &mut steve,
        sbk::Packet::PositionLook(sbk::PositionLook {
            x: base.x + 100.0,
            y: base.y + 50.0,
            z: base.z,
            yaw: 90.0,
            pitch: 10.0,
            on_ground: true,
        }),
    )
    .await;
    let corrections = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::Position(position))
                if (position.x - (base.x + 0.3)).abs() < 1e-6
                    && (position.y - base.y).abs() < 1e-6
        )
    })
    .await;
    assert!(corrections.iter().any(|packet| matches!(
        packet,
        ClientboundPacket::Play(cbk::Packet::Position(position)) if position.flags == 0
    )));
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn chat_and_commands_reach_players() {
    let server = ServerHandle::start(creative_config()).await.unwrap();
    let addr = server.local_addr();
    let (mut steve, _login, _spawn) = connect_player(addr, "Steve").await;
    let (mut alex, _alex_login, _alex_spawn) = connect_player(addr, "Alex").await;
    read_until(&mut steve, 200, |packet| {
        matches!(packet, ClientboundPacket::Play(cbk::Packet::MapChunk(_)))
    })
    .await;
    read_until(&mut alex, 200, |packet| {
        matches!(packet, ClientboundPacket::Play(cbk::Packet::MapChunk(_)))
    })
    .await;

    send_play(
        &mut steve,
        sbk::Packet::Chat(sbk::Chat {
            message: String::from("hello world"),
        }),
    )
    .await;
    let alex_chat = read_until(&mut alex, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::Chat(chat))
                if chat.message.contains("hello world")
        )
    })
    .await;
    let message = alex_chat
        .iter()
        .find_map(|packet| match packet {
            ClientboundPacket::Play(cbk::Packet::Chat(chat))
                if chat.message.contains("hello world") =>
            {
                Some(chat.message.clone())
            }
            _ => None,
        })
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&message).unwrap();
    assert_eq!(parsed["text"], "<Steve> hello world");

    send_play(
        &mut steve,
        sbk::Packet::Chat(sbk::Chat {
            message: String::from("/seed"),
        }),
    )
    .await;
    let steve_cmd = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::Chat(chat)) if chat.message.contains("Seed:")
        )
    })
    .await;
    assert!(steve_cmd.iter().any(|packet| matches!(
        packet,
        ClientboundPacket::Play(cbk::Packet::Chat(chat))
            if chat.message.contains("4242") && chat.position == 1
    )));

    // /gamemode switches the player and broadcasts Abilities + GameStateChange.
    send_play(
        &mut steve,
        sbk::Packet::Chat(sbk::Chat {
            message: String::from("/gamemode survival"),
        }),
    )
    .await;
    let _ = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::GameStateChange(change))
                if change.reason == 3 && (change.game_mode - 0.0).abs() < f32::EPSILON
        )
    })
    .await;
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn world_save_and_restart_preserve_block_edits() {
    let dir = tempfile::tempdir().unwrap();
    let world_dir = dir.path().join("save");
    let config = ServerConfig {
        world: Some(world_dir.clone()),
        world_name: String::from("save"),
        seed: Some(77),
        ..creative_config()
    };
    let server = ServerHandle::start(config.clone()).await.unwrap();
    let addr = server.local_addr();
    let (mut steve, _login, spawn) = connect_player(addr, "Steve").await;
    let target = spawn.offset(0, 2, 0);
    send_play(
        &mut steve,
        sbk::Packet::BlockPlace(sbk::BlockPlace {
            location: target,
            direction: 0,
            held_item: Slot::new(1, 64, 0),
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        }),
    )
    .await;
    let expected = BlockState::new(1, 0).0 as i32;
    let _ = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::BlockChange(change))
                if change.location == target && change.type_ == expected
        )
    })
    .await;
    server.shutdown().await.unwrap();

    // The edit was saved through rc-world's Anvil storage.
    {
        let mut world = rc_world::World::open(&world_dir).unwrap();
        world.ensure_chunk(ChunkPos::containing(target));
        assert_eq!(world.get_block(target), BlockState::new(1, 0));
    }

    // Restart on the same directory: the spawn chunk arrives with the edit.
    let server = ServerHandle::start(config).await.unwrap();
    let addr = server.local_addr();
    let (mut steve, _login, spawn2) = connect_player(addr, "Steve").await;
    assert_eq!(spawn2, spawn);
    let packets = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::MapChunk(chunk))
                if chunk.x == target.x.div_euclid(16) && chunk.z == target.z.div_euclid(16)
        )
    })
    .await;
    let chunk = packets
        .iter()
        .find_map(|packet| match packet {
            ClientboundPacket::Play(cbk::Packet::MapChunk(chunk)) => Some(chunk.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        chunk_block_at(&chunk, target.x, target.y, target.z),
        Some(BlockState::new(1, 0))
    );
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn online_mode_sends_encryption_request() {
    let config = ServerConfig {
        online_mode: true,
        ..test_config()
    };
    let server = ServerHandle::start(config).await.unwrap();
    let mut conn = Connection::connect(server.local_addr()).await.unwrap();
    conn.send_login_start("localhost", 25565, "Steve")
        .await
        .unwrap();
    let packet = tokio::time::timeout(Duration::from_secs(10), conn.read_clientbound())
        .await
        .unwrap()
        .unwrap();
    match packet {
        ClientboundPacket::Login(
            rc_proto::packets::login::clientbound::Packet::EncryptionBegin(request),
        ) => {
            assert_eq!(request.server_id, "");
            assert!(!request.public_key.is_empty());
            assert!(!request.verify_token.is_empty());
        }
        other => panic!("expected encryption request, got {}", other.name()),
    }
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn integrated_server_runs_on_loopback() {
    let server = IntegratedServer::start(ServerConfig {
        seed: Some(99),
        view_distance: 2,
        ..ServerConfig::default()
    })
    .await
    .unwrap();
    let addr = server.local_addr();
    assert!(addr.ip().is_loopback());
    assert_ne!(addr.port(), 0);
    let status = query_status(addr).await.unwrap();
    assert_eq!(status.version.protocol, 47);
    let (_player, login, _spawn) = connect_player(addr, "LocalPlayer").await;
    assert_eq!(login.game_mode, 0);
    assert_eq!(server.online_players(), 1);
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn survival_block_place_requires_server_side_item() {
    let server = ServerHandle::start(test_config()).await.unwrap();
    let addr = server.local_addr();
    let (mut steve, login, spawn) = connect_player(addr, "Steve").await;
    assert_eq!(login.game_mode, 0);
    read_until(&mut steve, 200, |packet| {
        matches!(packet, ClientboundPacket::Play(cbk::Packet::MapChunk(_)))
    })
    .await;
    let target = spawn.offset(0, 2, 0);

    // Claim to hold stone while the server-side inventory is empty.
    send_play(
        &mut steve,
        sbk::Packet::BlockPlace(sbk::BlockPlace {
            location: target,
            direction: 0,
            held_item: Slot::new(1, 64, 0),
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        }),
    )
    .await;

    // A survival player also cannot inject a slot through SetCreativeSlot.
    send_play(
        &mut steve,
        sbk::Packet::SetCreativeSlot(sbk::SetCreativeSlot {
            slot: 36,
            item: Slot::new(1, 64, 0),
        }),
    )
    .await;
    send_play(
        &mut steve,
        sbk::Packet::BlockPlace(sbk::BlockPlace {
            location: target,
            direction: 0,
            held_item: Slot::new(1, 64, 0),
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        }),
    )
    .await;

    // Packets from one player are handled in order, so any BlockChange for
    // the target would arrive before this /seed reply.
    send_play(
        &mut steve,
        sbk::Packet::Chat(sbk::Chat {
            message: String::from("/seed"),
        }),
    )
    .await;
    let seen = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::Chat(chat)) if chat.message.contains("Seed:")
        )
    })
    .await;
    assert!(
        !seen.iter().any(|packet| matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::BlockChange(change)) if change.location == target
        )),
        "survival placement with an empty server inventory must be rejected"
    );
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn survival_players_cannot_use_admin_commands() {
    let server = ServerHandle::start(test_config()).await.unwrap();
    let addr = server.local_addr();
    let (mut steve, _login, _spawn) = connect_player(addr, "Steve").await;
    read_until(&mut steve, 200, |packet| {
        matches!(packet, ClientboundPacket::Play(cbk::Packet::MapChunk(_)))
    })
    .await;
    send_play(
        &mut steve,
        sbk::Packet::Chat(sbk::Chat {
            message: String::from("/gamemode creative"),
        }),
    )
    .await;
    let seen = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::Chat(chat))
                if chat.message.contains("do not have permission")
        )
    })
    .await;
    assert!(
        !seen.iter().any(|packet| matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::GameStateChange(_))
        )),
        "a survival player must not switch game mode through chat"
    );

    // Public commands still work for survival players.
    send_play(
        &mut steve,
        sbk::Packet::Chat(sbk::Chat {
            message: String::from("/seed"),
        }),
    )
    .await;
    let seen = read_until(&mut steve, 200, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::Chat(chat)) if chat.message.contains("Seed:")
        )
    })
    .await;
    assert!(seen.iter().any(|packet| matches!(
        packet,
        ClientboundPacket::Play(cbk::Packet::Chat(chat)) if chat.message.contains("4242")
    )));
    server.shutdown().await.unwrap();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "takes about 65 seconds; run with --ignored to verify long play sessions"]
async fn long_play_session_outlives_login_timeout_and_cleans_up() {
    let server = ServerHandle::start(creative_config()).await.unwrap();
    let addr = server.local_addr();
    let (mut steve, _login, _spawn) = connect_player(addr, "Steve").await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(65);
    loop {
        let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
        if remaining.is_zero() {
            break;
        }
        if tokio::time::timeout(remaining, next_packet(&mut steve))
            .await
            .is_err()
        {
            break;
        }
    }
    assert_eq!(
        server.online_players(),
        1,
        "player must stay online past the old 60 second login timeout"
    );

    // Dropping the socket removes the player and frees the name for a reconnect.
    drop(steve);
    let mut removed = false;
    for _ in 0..50 {
        if server.online_players() == 0 {
            removed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(removed, "dropped connection must remove the player");
    let (steve2, login2, _spawn2) = connect_player(addr, "Steve").await;
    assert!(login2.entity_id > 0);
    assert_eq!(server.online_players(), 1);
    drop(steve2);
    server.shutdown().await.unwrap();
}
