//! Protocol 47 packet id tables and exact wire-format checks.
//!
//! The id/name snapshot below is the protocol 47 packet list (factual
//! protocol data, matching PrismarineJS/minecraft-data protocol.json) and
//! guards the generated packets against accidental id or name changes.

use rc_core::BlockPos;
use rc_proto::packets::{self, ClientboundPacket, ServerboundPacket};
use rc_proto::{
    EntityMetadata, EntityMetadataEntry, MetadataValue, ProtoError, Reader, Slot, State, Writer,
};
use uuid::Uuid;

const PLAY_CLIENTBOUND: &[(i32, &str)] = &[
    (0x00, "keep_alive"),
    (0x01, "login"),
    (0x02, "chat"),
    (0x03, "update_time"),
    (0x04, "entity_equipment"),
    (0x05, "spawn_position"),
    (0x06, "update_health"),
    (0x07, "respawn"),
    (0x08, "position"),
    (0x09, "held_item_slot"),
    (0x0a, "bed"),
    (0x0b, "animation"),
    (0x0c, "named_entity_spawn"),
    (0x0d, "collect"),
    (0x0e, "spawn_entity"),
    (0x0f, "spawn_entity_living"),
    (0x10, "spawn_entity_painting"),
    (0x11, "spawn_entity_experience_orb"),
    (0x12, "entity_velocity"),
    (0x13, "entity_destroy"),
    (0x14, "entity"),
    (0x15, "rel_entity_move"),
    (0x16, "entity_look"),
    (0x17, "entity_move_look"),
    (0x18, "entity_teleport"),
    (0x19, "entity_head_rotation"),
    (0x1a, "entity_status"),
    (0x1b, "attach_entity"),
    (0x1c, "entity_metadata"),
    (0x1d, "entity_effect"),
    (0x1e, "remove_entity_effect"),
    (0x1f, "experience"),
    (0x20, "update_attributes"),
    (0x21, "map_chunk"),
    (0x22, "multi_block_change"),
    (0x23, "block_change"),
    (0x24, "block_action"),
    (0x25, "block_break_animation"),
    (0x26, "map_chunk_bulk"),
    (0x27, "explosion"),
    (0x28, "world_event"),
    (0x29, "named_sound_effect"),
    (0x2a, "world_particles"),
    (0x2b, "game_state_change"),
    (0x2c, "spawn_entity_weather"),
    (0x2d, "open_window"),
    (0x2e, "close_window"),
    (0x2f, "set_slot"),
    (0x30, "window_items"),
    (0x31, "craft_progress_bar"),
    (0x32, "transaction"),
    (0x33, "update_sign"),
    (0x34, "map"),
    (0x35, "tile_entity_data"),
    (0x36, "open_sign_entity"),
    (0x37, "statistics"),
    (0x38, "player_info"),
    (0x39, "abilities"),
    (0x3a, "tab_complete"),
    (0x3b, "scoreboard_objective"),
    (0x3c, "scoreboard_score"),
    (0x3d, "scoreboard_display_objective"),
    (0x3e, "scoreboard_team"),
    (0x3f, "custom_payload"),
    (0x40, "kick_disconnect"),
    (0x41, "difficulty"),
    (0x42, "combat_event"),
    (0x43, "camera"),
    (0x44, "world_border"),
    (0x45, "title"),
    (0x46, "set_compression"),
    (0x47, "playerlist_header"),
    (0x48, "resource_pack_send"),
    (0x49, "update_entity_nbt"),
];

const PLAY_SERVERBOUND: &[(i32, &str)] = &[
    (0x00, "keep_alive"),
    (0x01, "chat"),
    (0x02, "use_entity"),
    (0x03, "flying"),
    (0x04, "position"),
    (0x05, "look"),
    (0x06, "position_look"),
    (0x07, "block_dig"),
    (0x08, "block_place"),
    (0x09, "held_item_slot"),
    (0x0a, "arm_animation"),
    (0x0b, "entity_action"),
    (0x0c, "steer_vehicle"),
    (0x0d, "close_window"),
    (0x0e, "window_click"),
    (0x0f, "transaction"),
    (0x10, "set_creative_slot"),
    (0x11, "enchant_item"),
    (0x12, "update_sign"),
    (0x13, "abilities"),
    (0x14, "tab_complete"),
    (0x15, "settings"),
    (0x16, "client_command"),
    (0x17, "custom_payload"),
    (0x18, "spectate"),
    (0x19, "resource_pack_receive"),
];

fn handshake_packet() -> ServerboundPacket {
    ServerboundPacket::Handshaking(packets::handshaking::serverbound::Packet::SetProtocol(
        packets::handshaking::serverbound::SetProtocol {
            protocol_version: 47,
            server_host: "localhost".into(),
            server_port: 25565,
            next_state: 2,
        },
    ))
}

fn play_c2s(packet: packets::play::serverbound::Packet) -> ServerboundPacket {
    ServerboundPacket::Play(packet)
}

fn play_s2c(packet: packets::play::clientbound::Packet) -> ClientboundPacket {
    ClientboundPacket::Play(packet)
}

#[test]
fn packet_id_tables_match_protocol_47() {
    use packets::{handshaking, login, play, status};

    assert_eq!(
        handshaking::serverbound::Packet::PACKET_IDS,
        &[(0x00, "set_protocol"), (0xfe, "legacy_server_list_ping")]
    );
    assert_eq!(
        status::clientbound::Packet::PACKET_IDS,
        &[(0x00, "server_info"), (0x01, "ping")]
    );
    assert_eq!(
        status::serverbound::Packet::PACKET_IDS,
        &[(0x00, "ping_start"), (0x01, "ping")]
    );
    assert_eq!(
        login::clientbound::Packet::PACKET_IDS,
        &[
            (0x00, "disconnect"),
            (0x01, "encryption_begin"),
            (0x02, "success"),
            (0x03, "compress"),
        ]
    );
    assert_eq!(
        login::serverbound::Packet::PACKET_IDS,
        &[(0x00, "login_start"), (0x01, "encryption_begin")]
    );
    assert_eq!(play::clientbound::Packet::PACKET_IDS, PLAY_CLIENTBOUND);
    assert_eq!(play::serverbound::Packet::PACKET_IDS, PLAY_SERVERBOUND);
    // 2 + 2 + 2 + 4 + 2 + 74 + 26 = 112 packets.
    assert_eq!(PLAY_CLIENTBOUND.len(), 74);
    assert_eq!(PLAY_SERVERBOUND.len(), 26);
}

#[test]
fn handshake_exact_bytes_and_wrapper_roundtrip() {
    let packet = handshake_packet();
    let bytes = packet.encode().unwrap();
    let mut expected = vec![0x00, 0x2f, 0x09];
    expected.extend_from_slice(b"localhost");
    expected.extend_from_slice(&[0x63, 0xdd, 0x02]);
    assert_eq!(bytes, expected);
    assert_eq!(packet.state(), State::Handshaking);
    assert_eq!(packet.id(), 0x00);
    assert_eq!(packet.name(), "set_protocol");
    assert_eq!(
        ServerboundPacket::decode_bytes(State::Handshaking, &bytes).unwrap(),
        packet
    );

    let legacy = ServerboundPacket::Handshaking(
        packets::handshaking::serverbound::Packet::LegacyServerListPing(
            packets::handshaking::serverbound::LegacyServerListPing { payload: 0x01 },
        ),
    );
    assert_eq!(legacy.encode().unwrap(), vec![0xfe, 0x01]);
}

#[test]
fn status_exact_bytes() {
    let start = ServerboundPacket::Status(packets::status::serverbound::Packet::PingStart(
        packets::status::serverbound::PingStart {},
    ));
    assert_eq!(start.encode().unwrap(), vec![0x00]);
    assert_eq!(
        ServerboundPacket::decode_bytes(State::Status, &[0x00]).unwrap(),
        start
    );

    let ping = ServerboundPacket::Status(packets::status::serverbound::Packet::Ping(
        packets::status::serverbound::Ping {
            time: 0x0102_0304_0506_0708,
        },
    ));
    assert_eq!(ping.encode().unwrap(), vec![0x01, 1, 2, 3, 4, 5, 6, 7, 8]);

    let info = ClientboundPacket::Status(packets::status::clientbound::Packet::ServerInfo(
        packets::status::clientbound::ServerInfo {
            response: "{}".into(),
        },
    ));
    assert_eq!(info.encode().unwrap(), vec![0x00, 0x02, b'{', b'}']);
    assert_eq!(info.name(), "server_info");
    assert_eq!(
        ClientboundPacket::decode_bytes(State::Status, &info.encode().unwrap()).unwrap(),
        info
    );

    let pong = ClientboundPacket::Status(packets::status::clientbound::Packet::Ping(
        packets::status::clientbound::Ping { time: -1 },
    ));
    assert_eq!(
        pong.encode().unwrap(),
        vec![0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]
    );
}

#[test]
fn login_exact_bytes() {
    let start = ServerboundPacket::Login(packets::login::serverbound::Packet::LoginStart(
        packets::login::serverbound::LoginStart {
            username: "Steve".into(),
        },
    ));
    assert_eq!(start.encode().unwrap(), b"\x00\x05Steve");

    let response = ServerboundPacket::Login(packets::login::serverbound::Packet::EncryptionBegin(
        packets::login::serverbound::EncryptionBegin {
            shared_secret: vec![0xaa; 16],
            verify_token: vec![1, 2, 3, 4],
        },
    ));
    let mut expected = vec![0x01, 0x10];
    expected.extend_from_slice(&[0xaa; 16]);
    expected.extend_from_slice(&[0x04, 1, 2, 3, 4]);
    assert_eq!(response.encode().unwrap(), expected);
    assert_eq!(
        ServerboundPacket::decode_bytes(State::Login, &expected).unwrap(),
        response
    );

    let request = ClientboundPacket::Login(packets::login::clientbound::Packet::EncryptionBegin(
        packets::login::clientbound::EncryptionBegin {
            server_id: String::new(),
            public_key: vec![1, 2, 3],
            verify_token: vec![4, 5],
        },
    ));
    assert_eq!(
        request.encode().unwrap(),
        vec![0x01, 0x00, 0x03, 1, 2, 3, 0x02, 4, 5]
    );

    let compress = ClientboundPacket::Login(packets::login::clientbound::Packet::Compress(
        packets::login::clientbound::Compress { threshold: 256 },
    ));
    assert_eq!(compress.encode().unwrap(), vec![0x03, 0x80, 0x02]);

    let success = ClientboundPacket::Login(packets::login::clientbound::Packet::Success(
        packets::login::clientbound::Success {
            uuid: "00000000-0000-0000-0000-000000000000".into(),
            username: "Steve".into(),
        },
    ));
    let mut expected = vec![0x02, 0x24];
    expected.extend_from_slice(b"00000000-0000-0000-0000-000000000000");
    expected.push(0x05);
    expected.extend_from_slice(b"Steve");
    assert_eq!(success.encode().unwrap(), expected);

    let disconnect = ClientboundPacket::Login(packets::login::clientbound::Packet::Disconnect(
        packets::login::clientbound::Disconnect {
            reason: "{\"text\":\"bye\"}".into(),
        },
    ));
    let mut expected = vec![0x00, 0x0e];
    expected.extend_from_slice(b"{\"text\":\"bye\"}");
    assert_eq!(disconnect.encode().unwrap(), expected);
}

#[test]
fn play_clientbound_core_packets_exact_bytes() {
    // 0x00 keep_alive
    let p = play_s2c(packets::play::clientbound::Packet::KeepAlive(
        packets::play::clientbound::KeepAlive { keep_alive_id: 300 },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x00, 0xac, 0x02]);

    // 0x01 login (Join Game)
    let p = play_s2c(packets::play::clientbound::Packet::Login(
        packets::play::clientbound::Login {
            entity_id: 42,
            game_mode: 0,
            dimension: 0,
            difficulty: 2,
            max_players: 20,
            level_type: "default".into(),
            reduced_debug_info: false,
        },
    ));
    let mut expected = vec![0x01, 0, 0, 0, 42, 0, 0, 2, 20, 7];
    expected.extend_from_slice(b"default");
    expected.push(0);
    let bytes = p.encode().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(
        ClientboundPacket::decode_bytes(State::Play, &bytes).unwrap(),
        p
    );
    assert_eq!(p.state(), State::Play);
    assert_eq!(p.id(), 0x01);
    assert_eq!(p.name(), "login");

    // 0x02 chat
    let p = play_s2c(packets::play::clientbound::Packet::Chat(
        packets::play::clientbound::Chat {
            message: "hi".into(),
            position: 0,
        },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x02, 0x02, b'h', b'i', 0]);

    // 0x03 update_time
    let p = play_s2c(packets::play::clientbound::Packet::UpdateTime(
        packets::play::clientbound::UpdateTime {
            age: 100,
            time: 6000,
        },
    ));
    let mut expected = vec![0x03];
    expected.extend_from_slice(&100i64.to_be_bytes());
    expected.extend_from_slice(&6000i64.to_be_bytes());
    assert_eq!(p.encode().unwrap(), expected);

    // 0x05 spawn_position
    let pos = BlockPos::new(123, 45, -678);
    let p = play_s2c(packets::play::clientbound::Packet::SpawnPosition(
        packets::play::clientbound::SpawnPosition { location: pos },
    ));
    let mut expected = vec![0x05];
    expected.extend_from_slice(&pos.to_protocol_position().to_be_bytes());
    assert_eq!(p.encode().unwrap(), expected);

    // 0x06 update_health
    let p = play_s2c(packets::play::clientbound::Packet::UpdateHealth(
        packets::play::clientbound::UpdateHealth {
            health: 20.0,
            food: 20,
            food_saturation: 5.0,
        },
    ));
    let mut expected = vec![0x06];
    expected.extend_from_slice(&20.0f32.to_be_bytes());
    expected.push(20);
    expected.extend_from_slice(&5.0f32.to_be_bytes());
    assert_eq!(p.encode().unwrap(), expected);

    // 0x08 position
    let p = play_s2c(packets::play::clientbound::Packet::Position(
        packets::play::clientbound::Position {
            x: 1.5,
            y: 64.0,
            z: -2.5,
            yaw: 90.0,
            pitch: -45.0,
            flags: 0,
        },
    ));
    let mut expected = vec![0x08];
    expected.extend_from_slice(&1.5f64.to_be_bytes());
    expected.extend_from_slice(&64.0f64.to_be_bytes());
    expected.extend_from_slice(&(-2.5f64).to_be_bytes());
    expected.extend_from_slice(&90.0f32.to_be_bytes());
    expected.extend_from_slice(&(-45.0f32).to_be_bytes());
    expected.push(0);
    assert_eq!(p.encode().unwrap(), expected);

    // 0x1c entity_metadata
    let metadata = EntityMetadata(vec![
        EntityMetadataEntry {
            key: 0,
            value: MetadataValue::Byte(1),
        },
        EntityMetadataEntry {
            key: 3,
            value: MetadataValue::Float(2.5),
        },
    ]);
    let p = play_s2c(packets::play::clientbound::Packet::EntityMetadata(
        packets::play::clientbound::EntityMetadata {
            entity_id: 7,
            metadata,
        },
    ));
    let mut expected = vec![0x1c, 0x07, 0x00, 0x01, 0x63];
    expected.extend_from_slice(&2.5f32.to_be_bytes());
    expected.push(0x7f);
    assert_eq!(p.encode().unwrap(), expected);

    // 0x23 block_change
    let p = play_s2c(packets::play::clientbound::Packet::BlockChange(
        packets::play::clientbound::BlockChange {
            location: pos,
            type_: 1,
        },
    ));
    let mut expected = vec![0x23];
    expected.extend_from_slice(&pos.to_protocol_position().to_be_bytes());
    expected.push(0x01);
    assert_eq!(p.encode().unwrap(), expected);

    // 0x2f set_slot
    let p = play_s2c(packets::play::clientbound::Packet::SetSlot(
        packets::play::clientbound::SetSlot {
            window_id: 0,
            slot: 36,
            item: Slot::new(1, 64, 0),
        },
    ));
    assert_eq!(
        p.encode().unwrap(),
        vec![0x2f, 0x00, 0x00, 0x24, 0x00, 0x01, 64, 0x00, 0x00, 0x00]
    );

    // 0x35 tile_entity_data with and without NBT
    let p = play_s2c(packets::play::clientbound::Packet::TileEntityData(
        packets::play::clientbound::TileEntityData {
            location: pos,
            action: 1,
            nbt_data: None,
        },
    ));
    let mut expected = vec![0x35];
    expected.extend_from_slice(&pos.to_protocol_position().to_be_bytes());
    expected.extend_from_slice(&[0x01, 0x00]);
    assert_eq!(p.encode().unwrap(), expected);
    let with_nbt = play_s2c(packets::play::clientbound::Packet::TileEntityData(
        packets::play::clientbound::TileEntityData {
            location: pos,
            action: 1,
            nbt_data: Some(vec![0x0a, 0x00, 0x00, 0x00]),
        },
    ));
    let bytes = with_nbt.encode().unwrap();
    assert_eq!(&bytes[bytes.len() - 5..], &[0x01, 0x0a, 0x00, 0x00, 0x00]);
    assert_eq!(
        ClientboundPacket::decode_bytes(State::Play, &bytes).unwrap(),
        with_nbt
    );
    assert_eq!(
        ClientboundPacket::decode_bytes(State::Play, &p.encode().unwrap()).unwrap(),
        p
    );

    // 0x38 player_info (remove player, action 4)
    let uuid = Uuid::from_bytes([0x11; 16]);
    let p = play_s2c(packets::play::clientbound::Packet::PlayerInfo(
        packets::play::clientbound::PlayerInfo {
            action: 4,
            data: vec![packets::play::clientbound::PlayerInfoEntry {
                uuid,
                data: packets::play::clientbound::PlayerInfoEntryData::RemovePlayer,
            }],
        },
    ));
    let mut expected = vec![0x38, 0x04, 0x01];
    expected.extend_from_slice(&[0x11; 16]);
    assert_eq!(p.encode().unwrap(), expected);

    // 0x40 kick_disconnect
    let p = play_s2c(packets::play::clientbound::Packet::KickDisconnect(
        packets::play::clientbound::KickDisconnect { reason: "x".into() },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x40, 0x01, b'x']);

    // 0x46 set_compression
    let p = play_s2c(packets::play::clientbound::Packet::SetCompression(
        packets::play::clientbound::SetCompression { threshold: 256 },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x46, 0x80, 0x02]);

    // 0x49 update_entity_nbt
    let p = play_s2c(packets::play::clientbound::Packet::UpdateEntityNbt(
        packets::play::clientbound::UpdateEntityNbt {
            entity_id: 5,
            tag: vec![0x0a, 0x00, 0x00, 0x00],
        },
    ));
    assert_eq!(
        p.encode().unwrap(),
        vec![0x49, 0x05, 0x0a, 0x00, 0x00, 0x00]
    );
}

#[test]
fn play_clientbound_chunk_packets_exact_bytes() {
    // 0x21 map_chunk: x i32, z i32, groundUp bool, bitMap u16, data length VarInt, data.
    let p = play_s2c(packets::play::clientbound::Packet::MapChunk(
        packets::play::clientbound::MapChunk {
            x: 3,
            z: -4,
            ground_up: true,
            bit_map: 0x0001,
            chunk_data: vec![1, 2, 3],
        },
    ));
    let mut expected = vec![0x21];
    expected.extend_from_slice(&3i32.to_be_bytes());
    expected.extend_from_slice(&(-4i32).to_be_bytes());
    expected.extend_from_slice(&[0x01, 0x00, 0x01, 0x03, 1, 2, 3]);
    let bytes = p.encode().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(
        ClientboundPacket::decode_bytes(State::Play, &bytes).unwrap(),
        p
    );

    // 0x22 multi_block_change
    let p = play_s2c(packets::play::clientbound::Packet::MultiBlockChange(
        packets::play::clientbound::MultiBlockChange {
            chunk_x: -1,
            chunk_z: 2,
            records: vec![packets::play::clientbound::MultiBlockChangeRecordsItem {
                horizontal_pos: 0x12,
                y: 64,
                block_id: 1,
            }],
        },
    ));
    let mut expected = vec![0x22];
    expected.extend_from_slice(&(-1i32).to_be_bytes());
    expected.extend_from_slice(&2i32.to_be_bytes());
    expected.extend_from_slice(&[0x01, 0x12, 64, 0x01]);
    let bytes = p.encode().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(
        ClientboundPacket::decode_bytes(State::Play, &bytes).unwrap(),
        p
    );

    // 0x26 map_chunk_bulk: bool, column count VarInt, metadata, then raw data.
    let p = play_s2c(packets::play::clientbound::Packet::MapChunkBulk(
        packets::play::clientbound::MapChunkBulk {
            sky_light_sent: true,
            meta: vec![packets::play::clientbound::MapChunkBulkMetaItem {
                x: 0,
                z: 1,
                bit_map: 0x00ff,
            }],
            data: vec![9, 8, 7],
        },
    ));
    let mut expected = vec![0x26, 0x01, 0x01];
    expected.extend_from_slice(&0i32.to_be_bytes());
    expected.extend_from_slice(&1i32.to_be_bytes());
    expected.extend_from_slice(&[0x00, 0xff, 9, 8, 7]);
    let bytes = p.encode().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(
        ClientboundPacket::decode_bytes(State::Play, &bytes).unwrap(),
        p
    );
}

#[test]
fn play_serverbound_core_packets_exact_bytes() {
    // 0x00 keep_alive
    let p = play_c2s(packets::play::serverbound::Packet::KeepAlive(
        packets::play::serverbound::KeepAlive { keep_alive_id: 300 },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x00, 0xac, 0x02]);

    // 0x01 chat
    let p = play_c2s(packets::play::serverbound::Packet::Chat(
        packets::play::serverbound::Chat {
            message: "hello".into(),
        },
    ));
    let bytes = p.encode().unwrap();
    assert_eq!(bytes, b"\x01\x05hello");
    assert_eq!(
        ServerboundPacket::decode_bytes(State::Play, &bytes).unwrap(),
        p
    );

    // 0x02 use_entity (attack and interact-at)
    let p = play_c2s(packets::play::serverbound::Packet::UseEntity(
        packets::play::serverbound::UseEntity {
            target: 2,
            mouse: 1,
            x: None,
            y: None,
            z: None,
        },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x02, 0x02, 0x01]);
    let p = play_c2s(packets::play::serverbound::Packet::UseEntity(
        packets::play::serverbound::UseEntity {
            target: 2,
            mouse: 2,
            x: Some(1.0),
            y: Some(2.0),
            z: Some(3.0),
        },
    ));
    let mut expected = vec![0x02, 0x02, 0x02];
    for v in [1.0f32, 2.0, 3.0] {
        expected.extend_from_slice(&v.to_be_bytes());
    }
    assert_eq!(p.encode().unwrap(), expected);

    // 0x03 flying
    let p = play_c2s(packets::play::serverbound::Packet::Flying(
        packets::play::serverbound::Flying { on_ground: true },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x03, 0x01]);

    // 0x04 position
    let p = play_c2s(packets::play::serverbound::Packet::Position(
        packets::play::serverbound::Position {
            x: 1.5,
            y: 64.0,
            z: -2.5,
            on_ground: true,
        },
    ));
    let mut expected = vec![0x04];
    expected.extend_from_slice(&1.5f64.to_be_bytes());
    expected.extend_from_slice(&64.0f64.to_be_bytes());
    expected.extend_from_slice(&(-2.5f64).to_be_bytes());
    expected.push(0x01);
    let bytes = p.encode().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(
        ServerboundPacket::decode_bytes(State::Play, &bytes).unwrap(),
        p
    );

    // 0x05 look
    let p = play_c2s(packets::play::serverbound::Packet::Look(
        packets::play::serverbound::Look {
            yaw: 90.0,
            pitch: 0.0,
            on_ground: false,
        },
    ));
    let mut expected = vec![0x05];
    expected.extend_from_slice(&90.0f32.to_be_bytes());
    expected.extend_from_slice(&0.0f32.to_be_bytes());
    expected.push(0);
    assert_eq!(p.encode().unwrap(), expected);

    // 0x06 position_look
    let p = play_c2s(packets::play::serverbound::Packet::PositionLook(
        packets::play::serverbound::PositionLook {
            x: 1.5,
            y: 64.0,
            z: -2.5,
            yaw: 90.0,
            pitch: -45.0,
            on_ground: true,
        },
    ));
    let mut expected = vec![0x06];
    expected.extend_from_slice(&1.5f64.to_be_bytes());
    expected.extend_from_slice(&64.0f64.to_be_bytes());
    expected.extend_from_slice(&(-2.5f64).to_be_bytes());
    expected.extend_from_slice(&90.0f32.to_be_bytes());
    expected.extend_from_slice(&(-45.0f32).to_be_bytes());
    expected.push(0x01);
    let bytes = p.encode().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(
        ServerboundPacket::decode_bytes(State::Play, &bytes).unwrap(),
        p
    );

    let pos = BlockPos::new(123, 45, -678);

    // 0x07 block_dig
    let p = play_c2s(packets::play::serverbound::Packet::BlockDig(
        packets::play::serverbound::BlockDig {
            status: 0,
            location: pos,
            face: 1,
        },
    ));
    let mut expected = vec![0x07, 0x00];
    expected.extend_from_slice(&pos.to_protocol_position().to_be_bytes());
    expected.push(0x01);
    let bytes = p.encode().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(
        ServerboundPacket::decode_bytes(State::Play, &bytes).unwrap(),
        p
    );

    // 0x08 block_place
    let p = play_c2s(packets::play::serverbound::Packet::BlockPlace(
        packets::play::serverbound::BlockPlace {
            location: pos,
            direction: 1,
            held_item: Slot::new(1, 1, 0),
            cursor_x: 8,
            cursor_y: 8,
            cursor_z: 8,
        },
    ));
    let mut expected = vec![0x08];
    expected.extend_from_slice(&pos.to_protocol_position().to_be_bytes());
    expected.extend_from_slice(&[0x01, 0x00, 0x01, 0x01, 0x00, 0x00, 0x00, 8, 8, 8]);
    let bytes = p.encode().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(
        ServerboundPacket::decode_bytes(State::Play, &bytes).unwrap(),
        p
    );

    // 0x09 held_item_slot (i16 in 1.8.9)
    let p = play_c2s(packets::play::serverbound::Packet::HeldItemSlot(
        packets::play::serverbound::HeldItemSlot { slot_id: 2 },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x09, 0x00, 0x02]);

    // 0x0a arm_animation
    let p = play_c2s(packets::play::serverbound::Packet::ArmAnimation(
        packets::play::serverbound::ArmAnimation {},
    ));
    assert_eq!(p.encode().unwrap(), vec![0x0a]);

    // 0x0b entity_action
    let p = play_c2s(packets::play::serverbound::Packet::EntityAction(
        packets::play::serverbound::EntityAction {
            entity_id: 1,
            action_id: 0,
            jump_boost: 0,
        },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x0b, 0x01, 0x00, 0x00]);

    // 0x0e window_click
    let p = play_c2s(packets::play::serverbound::Packet::WindowClick(
        packets::play::serverbound::WindowClick {
            window_id: 0,
            slot: 36,
            mouse_button: 0,
            action: 1,
            mode: 0,
            item: Slot::empty(),
        },
    ));
    assert_eq!(
        p.encode().unwrap(),
        vec![0x0e, 0x00, 0x00, 0x24, 0x00, 0x00, 0x01, 0x00, 0xff, 0xff]
    );

    // 0x0f transaction
    let p = play_c2s(packets::play::serverbound::Packet::Transaction(
        packets::play::serverbound::Transaction {
            window_id: 0,
            action: 1,
            accepted: false,
        },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x0f, 0x00, 0x00, 0x01, 0x00]);

    // 0x15 settings
    let p = play_c2s(packets::play::serverbound::Packet::Settings(
        packets::play::serverbound::Settings {
            locale: "en_US".into(),
            view_distance: 8,
            chat_flags: 0,
            chat_colors: true,
            skin_parts: 0x7f,
        },
    ));
    let mut expected = vec![0x15, 0x05];
    expected.extend_from_slice(b"en_US");
    expected.extend_from_slice(&[8, 0, 1, 0x7f]);
    assert_eq!(p.encode().unwrap(), expected);

    // 0x16 client_command
    let p = play_c2s(packets::play::serverbound::Packet::ClientCommand(
        packets::play::serverbound::ClientCommand { payload: 0 },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x16, 0x00]);

    // 0x17 custom_payload
    let p = play_c2s(packets::play::serverbound::Packet::CustomPayload(
        packets::play::serverbound::CustomPayload {
            channel: "MC|Brand".into(),
            data: b"rustcraft".to_vec(),
        },
    ));
    let mut expected = vec![0x17, 0x08];
    expected.extend_from_slice(b"MC|Brand");
    expected.extend_from_slice(b"rustcraft");
    assert_eq!(p.encode().unwrap(), expected);

    // 0x19 resource_pack_receive
    let p = play_c2s(packets::play::serverbound::Packet::ResourcePackReceive(
        packets::play::serverbound::ResourcePackReceive {
            hash: String::new(),
            result: 3,
        },
    ));
    assert_eq!(p.encode().unwrap(), vec![0x19, 0x00, 0x03]);
}

#[test]
fn spawn_entity_velocity_rule_matches_vanilla() {
    let base = packets::play::clientbound::SpawnEntity {
        entity_id: 9,
        type_: 2,
        x: 8,
        y: 16,
        z: 24,
        pitch: 0,
        yaw: 0,
        object_data: 0,
        velocity: None,
    };
    let mut w = Writer::new();
    base.encode(&mut w).unwrap();
    // 1 (id) + 1 (type) + 12 (coords) + 1 + 1 + 4 (data) = 20 bytes, no velocity.
    assert_eq!(w.len(), 20);
    let mut r = Reader::new(w.as_slice());
    assert_eq!(
        packets::play::clientbound::SpawnEntity::decode(&mut r).unwrap(),
        base
    );

    // Negative object data also omits velocity in vanilla.
    let negative = packets::play::clientbound::SpawnEntity {
        object_data: -1,
        ..base.clone()
    };
    let mut w = Writer::new();
    negative.encode(&mut w).unwrap();
    assert_eq!(w.len(), 20);
    let mut r = Reader::new(w.as_slice());
    assert_eq!(
        packets::play::clientbound::SpawnEntity::decode(&mut r).unwrap(),
        negative
    );

    // objectData > 0 carries a 6-byte velocity.
    let moving = packets::play::clientbound::SpawnEntity {
        object_data: 1,
        velocity: Some(rc_proto::Vec3i16 {
            x: 100,
            y: -200,
            z: 300,
        }),
        ..base.clone()
    };
    let mut w = Writer::new();
    moving.encode(&mut w).unwrap();
    assert_eq!(w.len(), 26);
    let mut r = Reader::new(w.as_slice());
    assert_eq!(
        packets::play::clientbound::SpawnEntity::decode(&mut r).unwrap(),
        moving
    );

    // Velocity with objectData <= 0 is rejected on encode.
    let invalid = packets::play::clientbound::SpawnEntity {
        velocity: Some(Default::default()),
        ..base
    };
    assert!(matches!(
        invalid.encode(&mut Writer::new()),
        Err(ProtoError::InvalidPacket(_))
    ));
}

#[test]
fn decode_rejects_unknown_ids_trailing_bytes_and_bad_payloads() {
    let err = ServerboundPacket::decode_bytes(State::Play, &[0x7f, 0x00]).unwrap_err();
    assert!(matches!(
        err,
        ProtoError::UnknownPacketId {
            state: State::Play,
            id: 0x7f
        }
    ));
    let err = ClientboundPacket::decode_bytes(State::Status, &[0x05]).unwrap_err();
    assert!(matches!(
        err,
        ProtoError::UnknownPacketId {
            state: State::Status,
            id: 5
        }
    ));
    // No clientbound packets exist in the handshaking state.
    assert!(matches!(
        ClientboundPacket::decode(State::Handshaking, 0, &[]),
        Err(ProtoError::InvalidPacket(_))
    ));
    // Trailing bytes inside a packet payload are rejected.
    assert!(matches!(
        ServerboundPacket::decode(
            State::Play,
            0x01,
            &[0x05, b'h', b'e', b'l', b'l', b'o', 0x00]
        ),
        Err(ProtoError::TrailingBytes { remaining: 1 })
    ));
    // Truncated packet payload.
    assert!(matches!(
        ServerboundPacket::decode(State::Play, 0x04, &[]),
        Err(ProtoError::UnexpectedEof { .. })
    ));
    // Empty payload cannot hold a packet id.
    assert!(matches!(
        ServerboundPacket::decode_bytes(State::Play, &[]),
        Err(ProtoError::UnexpectedEof { .. })
    ));
    // A two-byte VarInt id is decoded before dispatch.
    assert!(matches!(
        ServerboundPacket::decode_bytes(State::Play, &[0xff, 0x01]),
        Err(ProtoError::UnknownPacketId { id: 255, .. })
    ));
}
