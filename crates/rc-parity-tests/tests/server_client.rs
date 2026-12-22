//! Cross-crate server <-> client tests: an `rc-server` listening on loopback
//! and an `rc-proto` connection acting as a vanilla 1.8.9 client.
//!
//! These tests exercise status ping, offline login, the join sequence, chunk
//! streaming and decoding, movement broadcast, block placement/breaking,
//! chat, shutdown, and world persistence through `rc-world`/`rc-nbt`.

use rc_core::{BlockPos, BlockState, ChunkPos, GameMode};
use rc_parity_tests::{chunk_biomes, chunk_block_at, section_data_len};
use rc_proto::packets::play::{clientbound as cbk, serverbound as sbk};
use rc_proto::{query_status, ClientboundPacket, Connection, ServerboundPacket, Slot};
use rc_server::{ServerConfig, ServerHandle};
use std::time::Duration;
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
        game_mode: GameMode::Creative,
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

/// Connect and finish the offline login handshake. Returns once Join Game and
/// Spawn Position have been received (other join packets may still be queued).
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

/// Read until the spawn chunk packet arrives and return it.
async fn read_spawn_chunk(conn: &mut Connection, spawn: BlockPos) -> cbk::MapChunk {
    let packets = read_until(conn, 40, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::MapChunk(chunk))
                if chunk.x == spawn.x.div_euclid(16) && chunk.z == spawn.z.div_euclid(16)
        )
    })
    .await;
    packets
        .into_iter()
        .find_map(|packet| match packet {
            ClientboundPacket::Play(cbk::Packet::MapChunk(chunk)) => Some(chunk),
            _ => None,
        })
        .expect("spawn chunk")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn status_ping_reports_protocol_47_and_player_counts() {
    let server = ServerHandle::start(test_config()).await.unwrap();
    let status = query_status(server.local_addr()).await.unwrap();
    assert_eq!(status.version.protocol, 47);
    assert_eq!(status.version.name, "1.8.9");
    let players = status.players.as_ref().expect("players info");
    assert_eq!(players.max, 20);
    assert_eq!(players.online, 0);
    assert_eq!(
        status.description,
        serde_json::json!("A RustCraft 1.8.9 server")
    );

    let (steve, login, _spawn) = connect_player(server.local_addr(), "Steve").await;
    assert!(login.entity_id > 0);
    let status = query_status(server.local_addr()).await.unwrap();
    assert_eq!(status.players.unwrap().online, 1);

    // The raw TCP socket closes when the server shuts down cleanly.
    server.shutdown().await.unwrap();
    drop(steve);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn legacy_ping_returns_utf16_fields() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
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
async fn join_chunk_layout_movement_blocks_and_chat() {
    let server = ServerHandle::start(creative_config()).await.unwrap();
    let addr = server.local_addr();

    let (mut steve, steve_login, spawn) = connect_player(addr, "Steve").await;
    assert_eq!(steve_login.game_mode, 1);
    assert_eq!(steve_login.dimension, 0);
    assert_eq!(steve_login.max_players, 20);
    assert_eq!(steve_login.level_type, "default");
    let steve_chunk = read_spawn_chunk(&mut steve, spawn).await;
    assert!(steve_chunk.ground_up);
    assert_eq!(
        steve_chunk.chunk_data.len(),
        section_data_len(steve_chunk.bit_map)
    );
    let below = spawn.offset(0, -1, 0);
    let ground = chunk_block_at(
        steve_chunk.bit_map,
        &steve_chunk.chunk_data,
        below.x,
        below.y,
        below.z,
    )
    .expect("section containing the block below spawn");
    assert!(!ground.is_air(), "block below spawn must be solid");
    let biomes = chunk_biomes(steve_chunk.bit_map, &steve_chunk.chunk_data).expect("biome array");
    assert_eq!(biomes.len(), 256);
    assert!(biomes.iter().any(|b| *b <= 39), "known 1.8.9 biome id");

    let (mut alex, alex_login, alex_spawn) = connect_player(addr, "Alex").await;
    assert_ne!(alex_login.entity_id, steve_login.entity_id);
    let _alex_chunk = read_spawn_chunk(&mut alex, alex_spawn).await;
    // Drain the announcement of Alex from Steve's queue.
    let _ = read_until(&mut steve, 30, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::NamedEntitySpawn(spawn))
                if spawn.entity_id != steve_login.entity_id
        )
    })
    .await;

    // --- Movement: look and small step are broadcast to the other player. ---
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
    let _ = read_until(&mut alex, 60, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::EntityLook(look))
                if look.entity_id == steve_login.entity_id && look.yaw == 64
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
    let _ = read_until(&mut alex, 80, |packet| match packet {
        ClientboundPacket::Play(cbk::Packet::RelEntityMove(movement)) => {
            movement.entity_id == steve_login.entity_id && movement.d_x == 10
        }
        ClientboundPacket::Play(cbk::Packet::EntityMoveLook(movement)) => {
            movement.entity_id == steve_login.entity_id && movement.d_x == 10
        }
        _ => false,
    })
    .await;

    // Cheat attempt: jump 100 blocks in one packet; the server snaps us back.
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
    let corrections = read_until(&mut steve, 80, |packet| {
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

    // --- Block placement is applied by the server and broadcast. ---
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
    let stone = BlockState::new(1, 0).0 as i32;
    let steve_seen = read_until(&mut steve, 80, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::BlockChange(change))
                if change.location == target && change.type_ == stone
        )
    })
    .await;
    assert!(steve_seen.iter().any(|packet| matches!(
        packet,
        ClientboundPacket::Play(cbk::Packet::BlockChange(change))
            if change.location == target && change.type_ == stone
    )));
    let _ = read_until(&mut alex, 100, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::BlockChange(change))
                if change.location == target && change.type_ == stone
        )
    })
    .await;

    // --- Block breaking in creative mode is broadcast with the break effect. ---
    send_play(
        &mut steve,
        sbk::Packet::BlockDig(sbk::BlockDig {
            status: 0,
            location: target,
            face: 1,
        }),
    )
    .await;
    let _ = read_until(&mut alex, 100, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::BlockChange(change))
                if change.location == target && change.type_ == 0
        )
    })
    .await;
    let steve_broken = read_until(&mut steve, 100, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::WorldEvent(event))
                if event.effect_id == 2001 && event.location == target
        )
    })
    .await;
    assert!(steve_broken.iter().any(|packet| matches!(
        packet,
        ClientboundPacket::Play(cbk::Packet::WorldEvent(event))
            if event.effect_id == 2001 && event.location == target && event.data == 1
    )));

    // --- Chat is broadcast as a JSON text component. ---
    send_play(
        &mut steve,
        sbk::Packet::Chat(sbk::Chat {
            message: String::from("hello parity"),
        }),
    )
    .await;
    let alex_chat = read_until(&mut alex, 100, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::Chat(chat))
                if chat.message.contains("hello parity")
        )
    })
    .await;
    let message = alex_chat
        .iter()
        .find_map(|packet| match packet {
            ClientboundPacket::Play(cbk::Packet::Chat(chat))
                if chat.message.contains("hello parity") =>
            {
                Some(chat.message.clone())
            }
            _ => None,
        })
        .unwrap();
    let parsed: serde_json::Value = serde_json::from_str(&message).unwrap();
    assert_eq!(parsed["text"], "<Steve> hello parity");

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
    let (mut steve, _login, spawn) = connect_player(server.local_addr(), "Steve").await;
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
    let stone = BlockState::new(1, 0).0 as i32;
    let _ = read_until(&mut steve, 80, |packet| {
        matches!(
            packet,
            ClientboundPacket::Play(cbk::Packet::BlockChange(change))
                if change.location == target && change.type_ == stone
        )
    })
    .await;
    server.shutdown().await.unwrap();

    // The edit was saved through rc-world's Anvil storage (rc-nbt inside).
    {
        let mut world = rc_world::World::open(&world_dir).unwrap();
        assert_eq!(world.seed(), 77);
        world.ensure_chunk(ChunkPos::containing(target));
        assert_eq!(world.get_block(target), BlockState::new(1, 0));
    }

    // Restart on the same directory: the spawn chunk arrives with the edit.
    let server = ServerHandle::start(config).await.unwrap();
    let (mut steve, _login, spawn2) = connect_player(server.local_addr(), "Steve").await;
    assert_eq!(spawn2, spawn);
    let chunk = read_spawn_chunk(&mut steve, spawn2).await;
    assert_eq!(
        chunk_block_at(
            chunk.bit_map,
            &chunk.chunk_data,
            target.x,
            target.y,
            target.z
        ),
        Some(BlockState::new(1, 0))
    );
    server.shutdown().await.unwrap();
}
