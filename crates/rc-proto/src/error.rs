use crate::State;

/// Errors produced while encoding, decoding, framing or transporting protocol
/// 47 packets.
#[derive(Debug, thiserror::Error)]
pub enum ProtoError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("connection closed by peer")]
    ConnectionClosed,
    #[error("unexpected end of input: needed {needed} bytes, {remaining} remaining")]
    UnexpectedEof { needed: usize, remaining: usize },
    #[error("VarInt is longer than 5 bytes")]
    VarIntTooLong,
    #[error("VarLong is longer than 10 bytes")]
    VarLongTooLong,
    #[error("invalid packet: {0}")]
    InvalidPacket(String),
    #[error("invalid UTF-8 string: {0}")]
    InvalidUtf8(String),
    #[error("invalid NBT: {0}")]
    InvalidNbt(String),
    #[error("string has {chars} characters, maximum is {max}")]
    StringTooLong { chars: usize, max: usize },
    #[error("negative length {len} for {context}")]
    NegativeLength { context: &'static str, len: i64 },
    #[error("length {len} exceeds limit {limit} for {context}")]
    LengthLimit {
        context: &'static str,
        len: usize,
        limit: usize,
    },
    #[error("packet payload is {len} bytes, maximum is {max}")]
    PacketTooLarge { len: usize, max: usize },
    #[error("frame length {len} exceeds maximum {max}")]
    FrameTooLarge { len: usize, max: usize },
    #[error("compression error: {0}")]
    Compression(String),
    #[error("decompressed length {actual} does not match declared {declared}")]
    DecompressedSizeMismatch { declared: usize, actual: usize },
    #[error("encryption error: {0}")]
    Encryption(String),
    #[error("authentication error: {0}")]
    Authentication(String),
    #[error("unknown packet id {id:#04x} for {state:?} in this direction")]
    UnknownPacketId { state: State, id: i32 },
    #[error("packet has {remaining} trailing bytes")]
    TrailingBytes { remaining: usize },
    #[error("protocol error: {0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, ProtoError>;

impl ProtoError {
    pub fn invalid_packet(message: impl Into<String>) -> Self {
        Self::InvalidPacket(message.into())
    }

    pub fn other(message: impl Into<String>) -> Self {
        Self::Other(message.into())
    }
}
