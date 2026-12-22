//! Cancel-safe split packet I/O for a protocol 47 connection.
//!
//! The login phase runs on a single [`Wire`] (no concurrent writes). Once the
//! player is in Play state the stream is split into a reader and a writer task:
//! the reader never has a pending read cancelled, so partially received frames
//! cannot be lost.

use rc_proto::framing::{parse_frame_body, MAX_FRAME_SIZE};
use rc_proto::{
    build_frame, packets, Cfb8Decryptor, Cfb8Encryptor, ClientboundPacket, ProtoError, RawPacket,
    Result, ServerboundPacket, State, Writer,
};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::TcpStream;

async fn read_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
    decryptor: &mut Option<Cfb8Decryptor>,
    threshold: Option<usize>,
) -> Result<RawPacket> {
    let mut value: u32 = 0;
    let mut count = 0usize;
    loop {
        let mut byte = [0u8; 1];
        match reader.read_exact(&mut byte).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(ProtoError::ConnectionClosed)
            }
            Err(e) => return Err(e.into()),
        }
        if let Some(dec) = decryptor.as_mut() {
            dec.apply(&mut byte);
        }
        value |= ((byte[0] & 0x7f) as u32) << (7 * count);
        count += 1;
        if byte[0] & 0x80 == 0 {
            break;
        }
        if count >= 5 {
            return Err(ProtoError::VarIntTooLong);
        }
    }
    let len = value as i32;
    if len < 0 {
        return Err(ProtoError::NegativeLength {
            context: "frame length",
            len: len as i64,
        });
    }
    let len = len as usize;
    if len > MAX_FRAME_SIZE {
        return Err(ProtoError::FrameTooLarge {
            len,
            max: MAX_FRAME_SIZE,
        });
    }
    let mut body = vec![0u8; len];
    match reader.read_exact(&mut body).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(ProtoError::ConnectionClosed)
        }
        Err(e) => return Err(e.into()),
    }
    if let Some(dec) = decryptor.as_mut() {
        dec.apply(&mut body);
    }
    parse_frame_body(&body, threshold)
}

async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    encryptor: &mut Option<Cfb8Encryptor>,
    threshold: Option<usize>,
    id: i32,
    data: &[u8],
) -> Result<()> {
    let mut frame = build_frame(id, data, threshold)?;
    if let Some(enc) = encryptor.as_mut() {
        enc.apply(&mut frame);
    }
    writer.write_all(&frame).await?;
    writer.flush().await?;
    Ok(())
}

fn encode_clientbound(packet: &ClientboundPacket) -> Result<(i32, Vec<u8>)> {
    let mut writer = Writer::new();
    packet.encode_payload(&mut writer)?;
    Ok((packet.id(), writer.into_inner()))
}

/// Decode a raw serverbound packet according to the current protocol state.
pub fn decode_serverbound(state: State, raw: RawPacket) -> Result<ServerboundPacket> {
    match state {
        State::Handshaking => Ok(ServerboundPacket::Handshaking(
            packets::handshaking::serverbound::Packet::decode_payload(raw.id, &raw.data)?,
        )),
        State::Status => Ok(ServerboundPacket::Status(
            packets::status::serverbound::Packet::decode_payload(raw.id, &raw.data)?,
        )),
        State::Login => Ok(ServerboundPacket::Login(
            packets::login::serverbound::Packet::decode_payload(raw.id, &raw.data)?,
        )),
        State::Play => Ok(ServerboundPacket::Play(
            packets::play::serverbound::Packet::decode_payload(raw.id, &raw.data)?,
        )),
    }
}

/// Login-phase connection: exclusive access to both stream directions.
pub struct Wire {
    reader: Option<OwnedReadHalf>,
    writer: Option<OwnedWriteHalf>,
    decryptor: Option<Cfb8Decryptor>,
    encryptor: Option<Cfb8Encryptor>,
    threshold: Option<usize>,
}

impl Wire {
    /// Split a connected TCP stream.
    pub fn new(stream: TcpStream) -> Self {
        let (reader, writer) = stream.into_split();
        Self {
            reader: Some(reader),
            writer: Some(writer),
            decryptor: None,
            encryptor: None,
            threshold: None,
        }
    }

    /// Enable AES-128/CFB8 encryption with a 16-byte shared secret.
    pub fn enable_encryption(&mut self, secret: &[u8]) -> Result<()> {
        self.decryptor = Some(Cfb8Decryptor::new(secret)?);
        self.encryptor = Some(Cfb8Encryptor::new(secret)?);
        Ok(())
    }

    /// Set the compression threshold used for following frames.
    pub fn set_compression(&mut self, threshold: Option<usize>) {
        self.threshold = threshold;
    }

    /// Read one raw packet (automatic decryption and decompression).
    pub async fn read_raw(&mut self) -> Result<RawPacket> {
        let reader = self.reader.as_mut().expect("wire reader present");
        read_frame(reader, &mut self.decryptor, self.threshold).await
    }

    /// Decode the next packet for `state`.
    pub async fn read_serverbound(&mut self, state: State) -> Result<ServerboundPacket> {
        let raw = self.read_raw().await?;
        decode_serverbound(state, raw)
    }

    /// Write packet id plus payload.
    pub async fn write_packet(&mut self, id: i32, data: &[u8]) -> Result<()> {
        let writer = self.writer.as_mut().expect("wire writer present");
        write_frame(writer, &mut self.encryptor, self.threshold, id, data).await
    }

    /// Encode and write a clientbound packet.
    pub async fn write_clientbound(&mut self, packet: &ClientboundPacket) -> Result<()> {
        let (id, data) = encode_clientbound(packet)?;
        self.write_packet(id, &data).await
    }

    /// Split into concurrent reader and writer halves for the Play state.
    pub fn split(mut self) -> (ConnReader, ConnWriter) {
        (
            ConnReader {
                reader: self.reader.take().expect("wire reader present"),
                decryptor: self.decryptor.take(),
                threshold: self.threshold,
            },
            ConnWriter {
                writer: self.writer.take().expect("wire writer present"),
                encryptor: self.encryptor.take(),
                threshold: self.threshold,
            },
        )
    }
}

/// Play-phase packet reader.
pub struct ConnReader {
    reader: OwnedReadHalf,
    decryptor: Option<Cfb8Decryptor>,
    threshold: Option<usize>,
}

impl ConnReader {
    /// Read the next serverbound Play packet.
    pub async fn read_play(&mut self) -> Result<packets::play::serverbound::Packet> {
        let raw = read_frame(&mut self.reader, &mut self.decryptor, self.threshold).await?;
        packets::play::serverbound::Packet::decode_payload(raw.id, &raw.data)
    }
}

/// Play-phase packet writer.
pub struct ConnWriter {
    writer: OwnedWriteHalf,
    encryptor: Option<Cfb8Encryptor>,
    threshold: Option<usize>,
}

impl ConnWriter {
    /// Encode and write a clientbound packet.
    pub async fn write_clientbound(&mut self, packet: &ClientboundPacket) -> Result<()> {
        let (id, data) = encode_clientbound(packet)?;
        write_frame(
            &mut self.writer,
            &mut self.encryptor,
            self.threshold,
            id,
            &data,
        )
        .await
    }

    /// Flush and close the TCP write half.
    pub async fn shutdown(&mut self) {
        let _ = self.writer.shutdown().await;
    }
}
