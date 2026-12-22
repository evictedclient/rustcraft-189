//! Protocol 47 golden wire vectors.
//!
//! Every expected byte sequence and packet id below is a hard-coded factual
//! value from the Minecraft Java Edition 1.8.9/protocol 47 wire format (the
//! same facts published in PrismarineJS/minecraft-data `protocol.json`). The
//! tests never read `reference/` at runtime, so they pass in a clean checkout.

use rc_core::BlockPos;
use rc_proto::packets::play::{clientbound as cbk, serverbound as sbk};
use rc_proto::packets::{self, ClientboundPacket, ServerboundPacket};
use rc_proto::{State, MINECRAFT_VERSION, PROTOCOL_VERSION};

#[test]
fn protocol_version_constants_match_1_8_9() {
    assert_eq!(PROTOCOL_VERSION, 47);
    assert_eq!(MINECRAFT_VERSION, "1.8.9");
}

#[test]
fn handshake_exact_wire_bytes() {
    let packet =
        ServerboundPacket::Handshaking(packets::handshaking::serverbound::Packet::SetProtocol(
            packets::handshaking::serverbound::SetProtocol {
                protocol_version: 47,
                server_host: "localhost".into(),
                server_port: 25565,
                next_state: 2,
            },
        ));
    let mut expected = vec![0x00, 0x2f, 0x09];
    expected.extend_from_slice(b"localhost");
    // 25565 = 0x63dd, next state 2 (login).
    expected.extend_from_slice(&[0x63, 0xdd, 0x02]);
    let bytes = packet.encode().unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(
        ServerboundPacket::decode_bytes(State::Handshaking, &bytes).unwrap(),
        packet
    );

    // Legacy server list ping: a single raw 0xFE byte (not a VarInt) followed
    // by the 0x01 payload byte.
    let legacy = ServerboundPacket::Handshaking(
        packets::handshaking::serverbound::Packet::LegacyServerListPing(
            packets::handshaking::serverbound::LegacyServerListPing { payload: 0x01 },
        ),
    );
    assert_eq!(legacy.encode().unwrap(), vec![0xfe, 0x01]);
}

#[test]
fn status_exact_wire_bytes() {
    let start = ServerboundPacket::Status(packets::status::serverbound::Packet::PingStart(
        packets::status::serverbound::PingStart {},
    ));
    assert_eq!(start.encode().unwrap(), vec![0x00]);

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

    let pong = ClientboundPacket::Status(packets::status::clientbound::Packet::Ping(
        packets::status::clientbound::Ping { time: -1 },
    ));
    assert_eq!(
        pong.encode().unwrap(),
        vec![0x01, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff]
    );
}

#[test]
fn login_exact_wire_bytes() {
    let start = ServerboundPacket::Login(packets::login::serverbound::Packet::LoginStart(
        packets::login::serverbound::LoginStart {
            username: "Steve".into(),
        },
    ));
    assert_eq!(start.encode().unwrap(), b"\x00\x05Steve");

    let compress = ClientboundPacket::Login(packets::login::clientbound::Packet::Compress(
        packets::login::clientbound::Compress { threshold: 256 },
    ));
    // 256 as VarInt is 0x80 0x02.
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
}

#[test]
fn play_keepalive_and_chat_exact_wire_bytes() {
    // Clientbound Keep Alive: id 0x00, VarInt keepAliveId.
    // 123456 = 0x40 | (0x44 << 7) | (0x07 << 14) -> c0 c4 07.
    let keep_alive = ClientboundPacket::Play(cbk::Packet::KeepAlive(cbk::KeepAlive {
        keep_alive_id: 123456,
    }));
    assert_eq!(keep_alive.encode().unwrap(), vec![0x00, 0xc0, 0xc4, 0x07]);
    assert_eq!(
        ClientboundPacket::decode_bytes(State::Play, &[0x00, 0xc0, 0xc4, 0x07]).unwrap(),
        keep_alive
    );

    // Clientbound Chat: id 0x02, JSON string, position byte (0 = chat box).
    let json = br#"{"text":"<Steve> hi"}"#;
    let chat = ClientboundPacket::Play(cbk::Packet::Chat(cbk::Chat {
        message: String::from_utf8(json.to_vec()).unwrap(),
        position: 0,
    }));
    let mut expected = vec![0x02, json.len() as u8];
    expected.extend_from_slice(json);
    expected.push(0);
    assert_eq!(chat.encode().unwrap(), expected);
    assert_eq!(expected.len(), 2 + 21 + 1);

    // Serverbound Chat: id 0x01, string "hello".
    let chat_in = ServerboundPacket::Play(sbk::Packet::Chat(sbk::Chat {
        message: "hello".into(),
    }));
    assert_eq!(chat_in.encode().unwrap(), b"\x01\x05hello");
}

#[test]
fn play_position_and_position_packing_exact_wire_bytes() {
    // Protocol 47 packs a block position into the low 64 bits:
    // x (26 bits) << 38 | y (12 bits) << 26 | z (26 bits), as signed i64.
    assert_eq!(BlockPos::new(0, 0, 0).to_protocol_position(), 0);
    assert_eq!(
        BlockPos::new(1, 2, 3).to_protocol_position(),
        0x40_0800_0003
    );
    assert_eq!(BlockPos::new(-1, -1, -1).to_protocol_position(), -1);
    for pos in [
        BlockPos::new(1, 2, 3),
        BlockPos::new(100, 64, -100),
        BlockPos::new(-30_000_000, 255, 30_000_000),
        BlockPos::new(0, 0, -1),
    ] {
        assert_eq!(
            BlockPos::from_protocol_position(pos.to_protocol_position()),
            pos
        );
    }

    // Serverbound Block Dig (0x07): status VarInt, Position, face i8.
    let dig = ServerboundPacket::Play(sbk::Packet::BlockDig(sbk::BlockDig {
        status: 0,
        location: BlockPos::new(1, 2, 3),
        face: 1,
    }));
    assert_eq!(
        dig.encode().unwrap(),
        vec![0x07, 0x00, 0x00, 0x00, 0x00, 0x40, 0x08, 0x00, 0x00, 0x03, 0x01]
    );

    // Clientbound Player Position (0x08): three big-endian f64, two f32,
    // flags i8. x = 1.5, y = 64.0, z = -2.25, yaw = 90.0, pitch = 0.0.
    let pos = ClientboundPacket::Play(cbk::Packet::Position(cbk::Position {
        x: 1.5,
        y: 64.0,
        z: -2.25,
        yaw: 90.0,
        pitch: 0.0,
        flags: 0,
    }));
    let mut expected = vec![0x08];
    expected.extend_from_slice(&1.5f64.to_be_bytes());
    expected.extend_from_slice(&64.0f64.to_be_bytes());
    expected.extend_from_slice(&(-2.25f64).to_be_bytes());
    expected.extend_from_slice(&90.0f32.to_be_bytes());
    expected.extend_from_slice(&0.0f32.to_be_bytes());
    expected.push(0);
    assert_eq!(expected[1..9], [0x3f, 0xf8, 0, 0, 0, 0, 0, 0]);
    assert_eq!(expected[9..17], [0x40, 0x50, 0, 0, 0, 0, 0, 0]);
    assert_eq!(expected[17..25], [0xc0, 0x02, 0, 0, 0, 0, 0, 0]);
    assert_eq!(expected[25..29], [0x42, 0xb4, 0, 0]);
    assert_eq!(pos.encode().unwrap(), expected);
    assert_eq!(
        ClientboundPacket::decode_bytes(State::Play, &expected).unwrap(),
        pos
    );
}

#[test]
fn packet_id_tables_match_protocol_47() {
    // Handshake: 0x00 set_protocol, 0xFE legacy_server_list_ping.
    assert_eq!(
        packets::handshaking::serverbound::Packet::PACKET_IDS,
        &[(0x00, "set_protocol"), (0xfe, "legacy_server_list_ping")]
    );
    // Status: serverbound 0x00 ping_start, 0x01 ping; clientbound 0x00
    // server_info, 0x01 ping.
    assert_eq!(
        packets::status::serverbound::Packet::PACKET_IDS,
        &[(0x00, "ping_start"), (0x01, "ping")]
    );
    assert_eq!(
        packets::status::clientbound::Packet::PACKET_IDS,
        &[(0x00, "server_info"), (0x01, "ping")]
    );
    // Login: serverbound 0x00 login_start, 0x01 encryption_begin;
    // clientbound 0x00 disconnect, 0x01 encryption_begin, 0x02 success,
    // 0x03 compress.
    assert_eq!(
        packets::login::serverbound::Packet::PACKET_IDS,
        &[(0x00, "login_start"), (0x01, "encryption_begin")]
    );
    assert_eq!(
        packets::login::clientbound::Packet::PACKET_IDS,
        &[
            (0x00, "disconnect"),
            (0x01, "encryption_begin"),
            (0x02, "success"),
            (0x03, "compress")
        ]
    );

    // Play: 74 clientbound and 26 serverbound packets in protocol 47.
    let cb = cbk::Packet::PACKET_IDS;
    let sb = sbk::Packet::PACKET_IDS;
    assert_eq!(cb.len(), 74);
    assert_eq!(sb.len(), 26);
    assert_eq!(cb.last().unwrap(), &(0x49, "update_entity_nbt"));
    assert_eq!(sb.last().unwrap(), &(0x19, "resource_pack_receive"));

    let cb_id = |name: &str| {
        cb.iter()
            .find(|(_, n)| *n == name)
            .map(|(id, _)| *id)
            .unwrap_or_else(|| panic!("missing clientbound {name}"))
    };
    let sb_id = |name: &str| {
        sb.iter()
            .find(|(_, n)| *n == name)
            .map(|(id, _)| *id)
            .unwrap_or_else(|| panic!("missing serverbound {name}"))
    };
    // Well-known 1.8.9 play ids.
    assert_eq!(cb_id("keep_alive"), 0x00);
    assert_eq!(cb_id("login"), 0x01);
    assert_eq!(cb_id("chat"), 0x02);
    assert_eq!(cb_id("update_time"), 0x03);
    assert_eq!(cb_id("spawn_position"), 0x05);
    assert_eq!(cb_id("update_health"), 0x06);
    assert_eq!(cb_id("respawn"), 0x07);
    assert_eq!(cb_id("position"), 0x08);
    assert_eq!(cb_id("named_entity_spawn"), 0x0c);
    assert_eq!(cb_id("spawn_entity_living"), 0x0f);
    assert_eq!(cb_id("map_chunk"), 0x21);
    assert_eq!(cb_id("multi_block_change"), 0x22);
    assert_eq!(cb_id("block_change"), 0x23);
    assert_eq!(cb_id("map_chunk_bulk"), 0x26);
    assert_eq!(cb_id("open_window"), 0x2d);
    assert_eq!(cb_id("window_items"), 0x30);
    assert_eq!(cb_id("player_info"), 0x38);
    assert_eq!(cb_id("custom_payload"), 0x3f);
    assert_eq!(cb_id("kick_disconnect"), 0x40);
    assert_eq!(cb_id("set_compression"), 0x46);

    assert_eq!(sb_id("keep_alive"), 0x00);
    assert_eq!(sb_id("chat"), 0x01);
    assert_eq!(sb_id("use_entity"), 0x02);
    assert_eq!(sb_id("flying"), 0x03);
    assert_eq!(sb_id("position"), 0x04);
    assert_eq!(sb_id("look"), 0x05);
    assert_eq!(sb_id("position_look"), 0x06);
    assert_eq!(sb_id("block_dig"), 0x07);
    assert_eq!(sb_id("block_place"), 0x08);
    assert_eq!(sb_id("held_item_slot"), 0x09);
    assert_eq!(sb_id("arm_animation"), 0x0a);
    assert_eq!(sb_id("window_click"), 0x0e);
    assert_eq!(sb_id("settings"), 0x15);
    assert_eq!(sb_id("client_command"), 0x16);
    assert_eq!(sb_id("custom_payload"), 0x17);
    assert_eq!(sb_id("resource_pack_receive"), 0x19);

    // Ids are strictly increasing and unique within each table.
    for table in [cb, sb] {
        for pair in table.windows(2) {
            assert!(pair[0].0 < pair[1].0, "ids not ascending: {pair:?}");
        }
    }
}

#[test]
fn map_chunk_wire_roundtrip_preserves_payload() {
    // Small synthetic 1.8.9 chunk packet: two set sections + 256 biome bytes.
    let mut data = Vec::new();
    for section in 0..2 {
        data.extend(std::iter::repeat_n(section as u8 + 1, 4096));
        data.extend(std::iter::repeat_n(0u8, 2048));
        data.extend(std::iter::repeat_n(0u8, 2048));
        data.extend(std::iter::repeat_n(0xffu8, 2048));
    }
    data.extend(std::iter::repeat_n(1u8, 256));
    let packet = ClientboundPacket::Play(cbk::Packet::MapChunk(cbk::MapChunk {
        x: -3,
        z: 7,
        ground_up: true,
        bit_map: 0b11,
        chunk_data: data.clone(),
    }));
    let bytes = packet.encode().unwrap();
    // 0x21, x i32, z i32, groundUp bool, primary bit mask u16, VarInt size.
    assert_eq!(bytes[0], 0x21);
    assert_eq!(&bytes[1..5], &(-3i32).to_be_bytes());
    assert_eq!(&bytes[5..9], &7i32.to_be_bytes());
    assert_eq!(bytes[9], 1);
    assert_eq!(&bytes[10..12], &0b11u16.to_be_bytes());
    // 2 sections * (4096 + 2048 + 2048 + 2048) bytes + 256 biome bytes
    // = 20736 = VarInt 0x80 0xA2 0x01.
    assert_eq!(data.len(), 20_736);
    assert_eq!(data.len(), rc_parity_tests::section_data_len(0b11));
    assert_eq!(&bytes[12..15], &[0x80, 0xA2, 0x01]);
    assert_eq!(&bytes[15..], &data[..]);
    let decoded = ClientboundPacket::decode_bytes(State::Play, &bytes).unwrap();
    match decoded {
        ClientboundPacket::Play(cbk::Packet::MapChunk(c)) => {
            assert_eq!((c.x, c.z), (-3, 7));
            assert!(c.ground_up);
            assert_eq!(c.bit_map, 0b11);
            assert_eq!(c.chunk_data, data);
            assert_eq!(
                c.chunk_data.len(),
                rc_parity_tests::section_data_len(c.bit_map)
            );
        }
        other => panic!("unexpected packet {}", other.name()),
    }
}
