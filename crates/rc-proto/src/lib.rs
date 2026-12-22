//! Minecraft Java Edition 1.8.9 (protocol 47) packets, framing, compression,
//! AES-128/CFB8 encryption and an async connection layer.
//!
//! The packet structs in [`packets`] are generated from the MIT-licensed
//! PrismarineJS/minecraft-data protocol schema by `tools/gen_packets.py`.
//! Frame, crypto and connection code is hand-written original Rust.
//!
//! # Layering
//!
//! * [`Reader`] / [`Writer`] encode protocol primitives and composite values.
//! * [`packets::ServerboundPacket`] and [`packets::ClientboundPacket`] wrap all
//!   112 state-specific packets.
//! * [`Connection`] owns a `TcpStream` and applies framing, compression and
//!   encryption. Encryption covers the full frame, including the length VarInt.

pub mod codec;
pub mod connection;
pub mod crypto;
pub mod error;
pub mod framing;
pub mod packets;
pub mod state;
pub mod status;

pub use codec::{
    EntityMetadata, EntityMetadataEntry, MetadataValue, Reader, Slot, Vec3i16, Writer,
    MAX_ARRAY_LEN, MAX_PACKET_SIZE, MAX_STRING_BYTES, MAX_STRING_CHARS,
};
pub use connection::{query_status, query_status_on, Connection};
pub use crypto::{
    constant_time_eq, decrypt_login_response, encrypt_login_response, encrypt_with_public_key,
    generate_shared_secret, generate_verify_token, minecraft_digest, minecraft_server_hash,
    parse_public_key, Cfb8Decryptor, Cfb8Encryptor, ServerKeypair,
};
pub use error::{ProtoError, Result};
pub use framing::{
    build_frame, compress_payload, decode_frame, decode_packet_payload, decompress_payload,
    encode_packet_payload, parse_frame_body, RawPacket, DEFAULT_COMPRESSION_THRESHOLD,
    MAX_FRAME_SIZE,
};
pub use packets::{ClientboundPacket, ServerboundPacket};
pub use rc_core::BlockPos;
pub use state::State;
pub use status::{
    encode_legacy_ping_response, PlayerSample, PlayersInfo, ServerStatus, VersionInfo,
    DEFAULT_VERSION_NAME,
};

/// Protocol version for Minecraft Java Edition 1.8.9.
pub const PROTOCOL_VERSION: i32 = 47;
/// Human-readable Minecraft version handled by this crate.
pub const MINECRAFT_VERSION: &str = "1.8.9";
