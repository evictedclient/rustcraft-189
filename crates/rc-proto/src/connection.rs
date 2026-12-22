//! Async TCP connection with protocol 47 framing, compression, encryption and
//! automatic state transitions for typed packets.

use crate::codec::Writer;
use crate::crypto::{Cfb8Decryptor, Cfb8Encryptor};
use crate::error::{ProtoError, Result};
use crate::framing::{build_frame, parse_frame_body, RawPacket, MAX_FRAME_SIZE};
use crate::packets::{self, ClientboundPacket, ServerboundPacket};
use crate::state::State;
use crate::status::ServerStatus;
use std::net::SocketAddr;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpStream, ToSocketAddrs};

const PROTOCOL_VERSION: i32 = 47;

/// A single protocol 47 connection.
///
/// Framing order on the wire: packet payload (`id + data`) -> compression
/// header/body -> frame length -> AES-128/CFB8 encryption -> TCP. With
/// encryption enabled, the frame length is encrypted too, so the length VarInt
/// is read and decrypted byte by byte.
pub struct Connection {
    stream: TcpStream,
    state: State,
    compression_threshold: Option<usize>,
    encryptor: Option<Cfb8Encryptor>,
    decryptor: Option<Cfb8Decryptor>,
}

impl std::fmt::Debug for Connection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Connection")
            .field("peer", &self.stream.peer_addr().ok())
            .field("state", &self.state)
            .field("compression_threshold", &self.compression_threshold)
            .field("encrypted", &self.encryptor.is_some())
            .finish()
    }
}

impl Connection {
    /// Connect a client socket to `addr`. TCP_NODELAY is enabled.
    pub async fn connect<A: ToSocketAddrs>(addr: A) -> Result<Self> {
        let stream = TcpStream::connect(addr).await?;
        let _ = stream.set_nodelay(true);
        Ok(Self::from_stream(stream))
    }

    /// Wrap an accepted or already-connected TCP stream.
    pub fn from_stream(stream: TcpStream) -> Self {
        let _ = stream.set_nodelay(true);
        Self {
            stream,
            state: State::Handshaking,
            compression_threshold: None,
            encryptor: None,
            decryptor: None,
        }
    }

    pub fn state(&self) -> State {
        self.state
    }

    /// Override the state when using raw framing manually.
    pub fn set_state(&mut self, state: State) {
        self.state = state;
    }

    pub fn compression_threshold(&self) -> Option<usize> {
        self.compression_threshold
    }

    pub fn is_encrypted(&self) -> bool {
        self.encryptor.is_some()
    }

    pub fn peer_addr(&self) -> std::io::Result<SocketAddr> {
        self.stream.peer_addr()
    }

    pub fn local_addr(&self) -> std::io::Result<SocketAddr> {
        self.stream.local_addr()
    }

    pub fn get_ref(&self) -> &TcpStream {
        &self.stream
    }

    pub fn get_mut(&mut self) -> &mut TcpStream {
        &mut self.stream
    }

    pub fn into_inner(self) -> TcpStream {
        self.stream
    }

    /// Enable compression. Negative values disable it again.
    ///
    /// When the peer sends the Login Set Compression packet (0x03) or the Play
    /// Set Compression packet (0x46), typed methods call this automatically
    /// after that packet has been sent or received unmodified by compression.
    pub fn set_compression(&mut self, threshold: i32) {
        self.compression_threshold = if threshold < 0 {
            None
        } else {
            Some(threshold as usize)
        };
    }

    /// Enable AES-128/CFB8 encryption with a 16-byte shared secret.
    ///
    /// Call this on the client immediately after sending Encryption Response,
    /// and on the server immediately after receiving and validating it.
    pub fn enable_encryption(&mut self, secret: &[u8]) -> Result<()> {
        if self.encryptor.is_some() {
            return Err(ProtoError::Encryption(
                "encryption is already enabled on this connection".into(),
            ));
        }
        let encryptor = Cfb8Encryptor::new(secret)?;
        let decryptor = Cfb8Decryptor::new(secret)?;
        self.encryptor = Some(encryptor);
        self.decryptor = Some(decryptor);
        Ok(())
    }

    /// Disable encryption. Only useful for tests; the protocol has no disable step.
    #[doc(hidden)]
    pub fn disable_encryption_for_test(&mut self) {
        self.encryptor = None;
        self.decryptor = None;
    }

    async fn read_wire_byte(&mut self) -> Result<u8> {
        let mut byte = [0u8; 1];
        loop {
            match self.stream.read(&mut byte).await {
                Ok(0) => return Err(ProtoError::ConnectionClosed),
                Ok(_) => break,
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e.into()),
            }
        }
        if let Some(dec) = self.decryptor.as_mut() {
            dec.apply(&mut byte);
        }
        Ok(byte[0])
    }

    async fn read_wire_exact(&mut self, buf: &mut [u8]) -> Result<()> {
        match self.stream.read_exact(buf).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(ProtoError::ConnectionClosed)
            }
            Err(e) => return Err(e.into()),
        }
        if let Some(dec) = self.decryptor.as_mut() {
            dec.apply(buf);
        }
        Ok(())
    }

    async fn read_wire_varint(&mut self) -> Result<i32> {
        let mut result: u32 = 0;
        for shift in (0..35).step_by(7) {
            let byte = self.read_wire_byte().await?;
            result |= ((byte & 0x7f) as u32) << shift;
            if byte & 0x80 == 0 {
                return Ok(result as i32);
            }
        }
        Err(ProtoError::VarIntTooLong)
    }

    /// Read one raw packet (automatic decryption and decompression applied).
    pub async fn read_raw(&mut self) -> Result<RawPacket> {
        let frame_len = self.read_wire_varint().await?;
        if frame_len < 0 {
            return Err(ProtoError::NegativeLength {
                context: "frame length",
                len: frame_len as i64,
            });
        }
        let frame_len = frame_len as usize;
        if frame_len > MAX_FRAME_SIZE {
            return Err(ProtoError::FrameTooLarge {
                len: frame_len,
                max: MAX_FRAME_SIZE,
            });
        }
        let mut body = vec![0u8; frame_len];
        self.read_wire_exact(&mut body).await?;
        parse_frame_body(&body, self.compression_threshold)
    }

    /// Write one raw packet id + payload (automatic compression and encryption).
    pub async fn write_raw(&mut self, id: i32, data: &[u8]) -> Result<()> {
        let mut frame = build_frame(id, data, self.compression_threshold)?;
        if let Some(enc) = self.encryptor.as_mut() {
            enc.apply(&mut frame);
        }
        self.stream.write_all(&frame).await?;
        self.stream.flush().await?;
        Ok(())
    }

    /// Raw alias for [`Connection::read_raw`].
    pub async fn read_packet(&mut self) -> Result<RawPacket> {
        self.read_raw().await
    }

    /// Raw alias for [`Connection::write_raw`].
    pub async fn write_packet(&mut self, id: i32, data: &[u8]) -> Result<()> {
        self.write_raw(id, data).await
    }

    /// Read a clientbound packet using the connection's current state, applying
    /// automatic state/compression transitions.
    pub async fn read_clientbound(&mut self) -> Result<ClientboundPacket> {
        let state = self.state;
        let raw = self.read_raw().await?;
        let packet = match state {
            State::Handshaking => {
                return Err(ProtoError::invalid_packet(
                    "no clientbound packets exist in the handshaking state",
                ))
            }
            State::Status => ClientboundPacket::Status(
                packets::status::clientbound::Packet::decode_payload(raw.id, &raw.data)?,
            ),
            State::Login => ClientboundPacket::Login(
                packets::login::clientbound::Packet::decode_payload(raw.id, &raw.data)?,
            ),
            State::Play => ClientboundPacket::Play(
                packets::play::clientbound::Packet::decode_payload(raw.id, &raw.data)?,
            ),
        };
        self.apply_clientbound_transition(&packet);
        Ok(packet)
    }

    /// Write a clientbound packet, applying automatic state/compression
    /// transitions after it is sent.
    pub async fn write_clientbound(&mut self, packet: &ClientboundPacket) -> Result<()> {
        if packet.state() != self.state {
            return Err(ProtoError::invalid_packet(format!(
                "cannot send clientbound {:?} packet while connection is in {:?} state",
                packet.state(),
                self.state
            )));
        }
        let mut payload = Writer::new();
        packet.encode_payload(&mut payload)?;
        self.write_raw(packet.id(), payload.as_slice()).await?;
        self.apply_clientbound_transition(packet);
        Ok(())
    }

    /// Read a serverbound packet using the connection's current state.
    /// A Handshake Set Protocol packet advances the state after decoding.
    pub async fn read_serverbound(&mut self) -> Result<ServerboundPacket> {
        let state = self.state;
        let raw = self.read_raw().await?;
        match state {
            State::Handshaking => {
                let packet =
                    packets::handshaking::serverbound::Packet::decode_payload(raw.id, &raw.data)?;
                if let packets::handshaking::serverbound::Packet::SetProtocol(ref handshake) =
                    packet
                {
                    self.state = next_state_from_id(handshake.next_state)?;
                }
                Ok(ServerboundPacket::Handshaking(packet))
            }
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

    /// Write a serverbound packet. A Handshake Set Protocol packet advances
    /// the state after it is sent.
    pub async fn write_serverbound(&mut self, packet: &ServerboundPacket) -> Result<()> {
        if packet.state() != self.state {
            return Err(ProtoError::invalid_packet(format!(
                "cannot send serverbound {:?} packet while connection is in {:?} state",
                packet.state(),
                self.state
            )));
        }
        if let ServerboundPacket::Handshaking(
            packets::handshaking::serverbound::Packet::SetProtocol(handshake),
        ) = packet
        {
            // Validate before writing so an invalid value never reaches the wire.
            let _ = next_state_from_id(handshake.next_state)?;
        }
        let mut payload = Writer::new();
        packet.encode_payload(&mut payload)?;
        self.write_raw(packet.id(), payload.as_slice()).await?;
        if let ServerboundPacket::Handshaking(
            packets::handshaking::serverbound::Packet::SetProtocol(handshake),
        ) = packet
        {
            self.state = next_state_from_id(handshake.next_state)?;
        }
        Ok(())
    }

    fn apply_clientbound_transition(&mut self, packet: &ClientboundPacket) {
        match packet {
            ClientboundPacket::Login(packets::login::clientbound::Packet::Success(_)) => {
                self.state = State::Play;
            }
            ClientboundPacket::Login(packets::login::clientbound::Packet::Compress(c)) => {
                self.set_compression(c.threshold);
            }
            ClientboundPacket::Play(packets::play::clientbound::Packet::SetCompression(c)) => {
                self.set_compression(c.threshold);
            }
            _ => {}
        }
    }

    /// Send Handshake (next state = Login) followed by Login Start.
    pub async fn send_login_start(&mut self, host: &str, port: u16, username: &str) -> Result<()> {
        let handshake = packets::handshaking::serverbound::SetProtocol {
            protocol_version: PROTOCOL_VERSION,
            server_host: host.to_string(),
            server_port: port,
            next_state: 2,
        };
        self.write_serverbound(&ServerboundPacket::Handshaking(
            packets::handshaking::serverbound::Packet::SetProtocol(handshake),
        ))
        .await?;
        self.write_serverbound(&ServerboundPacket::Login(
            packets::login::serverbound::Packet::LoginStart(
                packets::login::serverbound::LoginStart {
                    username: username.to_string(),
                },
            ),
        ))
        .await?;
        Ok(())
    }
}

fn next_state_from_id(id: i32) -> Result<State> {
    match id {
        1 => Ok(State::Status),
        2 => Ok(State::Login),
        other => Err(ProtoError::invalid_packet(format!(
            "invalid handshake next state {other} (expected 1 for status or 2 for login)"
        ))),
    }
}

/// Query a server's status with a complete handshake/status/ping exchange.
///
/// The handshake uses `localhost:25565` as the virtual host, which all vanilla
/// servers accept for status pings.
pub async fn query_status<A: ToSocketAddrs>(addr: A) -> Result<ServerStatus> {
    let mut conn = Connection::connect(addr).await?;
    query_status_on(&mut conn).await
}

/// Run the status exchange on an already connected `Connection`.
pub async fn query_status_on(conn: &mut Connection) -> Result<ServerStatus> {
    let handshake = packets::handshaking::serverbound::SetProtocol {
        protocol_version: PROTOCOL_VERSION,
        server_host: String::from("localhost"),
        server_port: 25565,
        next_state: 1,
    };
    conn.write_serverbound(&ServerboundPacket::Handshaking(
        packets::handshaking::serverbound::Packet::SetProtocol(handshake),
    ))
    .await?;
    conn.write_serverbound(&ServerboundPacket::Status(
        packets::status::serverbound::Packet::PingStart(packets::status::serverbound::PingStart {}),
    ))
    .await?;
    let response = conn.read_clientbound().await?;
    let json = match response {
        ClientboundPacket::Status(packets::status::clientbound::Packet::ServerInfo(info)) => {
            info.response
        }
        other => {
            return Err(ProtoError::invalid_packet(format!(
                "expected status server_info, got {}",
                other.name()
            )))
        }
    };
    let status: ServerStatus = serde_json::from_str(&json)
        .map_err(|e| ProtoError::invalid_packet(format!("invalid status JSON: {e}")))?;

    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    conn.write_serverbound(&ServerboundPacket::Status(
        packets::status::serverbound::Packet::Ping(packets::status::serverbound::Ping { time }),
    ))
    .await?;
    match conn.read_clientbound().await? {
        ClientboundPacket::Status(packets::status::clientbound::Packet::Ping(pong))
            if pong.time == time => {}
        other => {
            return Err(ProtoError::invalid_packet(format!(
                "unexpected status pong: {}",
                other.name()
            )))
        }
    }
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crypto::{
        decrypt_login_response, encrypt_login_response, generate_shared_secret,
        generate_verify_token, minecraft_server_hash, ServerKeypair,
    };
    use crate::DEFAULT_COMPRESSION_THRESHOLD;
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn status_query_roundtrip() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut conn = Connection::from_stream(stream);
            let handshake = conn.read_serverbound().await.unwrap();
            assert_eq!(conn.state(), State::Status);
            assert_eq!(handshake.id(), 0x00);
            let request = conn.read_serverbound().await.unwrap();
            assert_eq!(request.id(), 0x00);
            let status = ServerStatus::default();
            conn.write_clientbound(&ClientboundPacket::Status(
                packets::status::clientbound::Packet::ServerInfo(
                    packets::status::clientbound::ServerInfo {
                        response: serde_json::to_string(&status).unwrap(),
                    },
                ),
            ))
            .await
            .unwrap();
            let ping = conn.read_serverbound().await.unwrap();
            match ping {
                ServerboundPacket::Status(packets::status::serverbound::Packet::Ping(p)) => {
                    conn.write_clientbound(&ClientboundPacket::Status(
                        packets::status::clientbound::Packet::Ping(
                            packets::status::clientbound::Ping { time: p.time },
                        ),
                    ))
                    .await
                    .unwrap();
                }
                other => panic!("unexpected packet {:?}", other),
            }
        });
        let status = query_status(addr).await.unwrap();
        assert_eq!(status.version.protocol, 47);
        server.await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn encrypted_compressed_login_and_play_roundtrip() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let keypair = ServerKeypair::generate().unwrap();
        let public_key = keypair.public_key_der().to_vec();
        let verify_token = generate_verify_token(4);

        let server_token = verify_token.clone();
        let server_public = public_key.clone();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut conn = Connection::from_stream(stream);
            let _handshake = conn.read_serverbound().await.unwrap();
            assert_eq!(conn.state(), State::Login);
            let login = conn.read_serverbound().await.unwrap();
            match login {
                ServerboundPacket::Login(packets::login::serverbound::Packet::LoginStart(p)) => {
                    assert_eq!(p.username, "Steve");
                }
                other => panic!("unexpected login packet {:?}", other),
            }
            conn.write_clientbound(&ClientboundPacket::Login(
                packets::login::clientbound::Packet::EncryptionBegin(
                    packets::login::clientbound::EncryptionBegin {
                        server_id: String::new(),
                        public_key: server_public,
                        verify_token: server_token.clone(),
                    },
                ),
            ))
            .await
            .unwrap();
            let response = conn.read_serverbound().await.unwrap();
            let (enc_secret, enc_token) = match response {
                ServerboundPacket::Login(packets::login::serverbound::Packet::EncryptionBegin(
                    r,
                )) => (r.shared_secret, r.verify_token),
                other => panic!("unexpected encryption response {:?}", other),
            };
            let secret =
                decrypt_login_response(&keypair, &enc_secret, &enc_token, &server_token).unwrap();
            let hash = minecraft_server_hash("", &secret, keypair.public_key_der());
            assert!(!hash.is_empty());
            conn.enable_encryption(&secret).unwrap();

            conn.write_clientbound(&ClientboundPacket::Login(
                packets::login::clientbound::Packet::Compress(
                    packets::login::clientbound::Compress {
                        threshold: DEFAULT_COMPRESSION_THRESHOLD,
                    },
                ),
            ))
            .await
            .unwrap();
            assert_eq!(
                conn.compression_threshold(),
                Some(DEFAULT_COMPRESSION_THRESHOLD as usize)
            );
            conn.write_clientbound(&ClientboundPacket::Login(
                packets::login::clientbound::Packet::Success(
                    packets::login::clientbound::Success {
                        uuid: "00000000-0000-0000-0000-000000000000".into(),
                        username: "Steve".into(),
                    },
                ),
            ))
            .await
            .unwrap();
            assert_eq!(conn.state(), State::Play);

            conn.write_clientbound(&ClientboundPacket::Play(
                packets::play::clientbound::Packet::KeepAlive(
                    packets::play::clientbound::KeepAlive {
                        keep_alive_id: 123456,
                    },
                ),
            ))
            .await
            .unwrap();
            let reply = conn.read_serverbound().await.unwrap();
            match reply {
                ServerboundPacket::Play(packets::play::serverbound::Packet::KeepAlive(p)) => {
                    assert_eq!(p.keep_alive_id, 123456);
                }
                other => panic!("unexpected play packet {:?}", other),
            }
        });

        let mut client = Connection::connect(addr).await.unwrap();
        client
            .send_login_start("localhost", 25565, "Steve")
            .await
            .unwrap();
        assert_eq!(client.state(), State::Login);
        let request = client.read_clientbound().await.unwrap();
        let (server_id, public_key, verify_token) = match request {
            ClientboundPacket::Login(packets::login::clientbound::Packet::EncryptionBegin(req)) => {
                (req.server_id, req.public_key, req.verify_token)
            }
            other => panic!("unexpected request {}", other.name()),
        };
        let secret = generate_shared_secret();
        let (shared_secret, verify_token_enc) =
            encrypt_login_response(&public_key, &secret, &verify_token).unwrap();
        let hash = minecraft_server_hash(&server_id, &secret, &public_key);
        assert!(!hash.is_empty());
        client
            .write_serverbound(&ServerboundPacket::Login(
                packets::login::serverbound::Packet::EncryptionBegin(
                    packets::login::serverbound::EncryptionBegin {
                        shared_secret,
                        verify_token: verify_token_enc,
                    },
                ),
            ))
            .await
            .unwrap();
        client.enable_encryption(&secret).unwrap();

        let compress = client.read_clientbound().await.unwrap();
        assert_eq!(compress.name(), "compress");
        assert_eq!(
            client.compression_threshold(),
            Some(DEFAULT_COMPRESSION_THRESHOLD as usize)
        );
        let success = client.read_clientbound().await.unwrap();
        assert_eq!(success.name(), "success");
        assert_eq!(client.state(), State::Play);

        let keep_alive = client.read_clientbound().await.unwrap();
        match keep_alive {
            ClientboundPacket::Play(packets::play::clientbound::Packet::KeepAlive(p)) => {
                client
                    .write_serverbound(&ServerboundPacket::Play(
                        packets::play::serverbound::Packet::KeepAlive(
                            packets::play::serverbound::KeepAlive {
                                keep_alive_id: p.keep_alive_id,
                            },
                        ),
                    ))
                    .await
                    .unwrap();
            }
            other => panic!("unexpected keep alive {}", other.name()),
        }
        server.await.unwrap();
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn compression_used_for_large_play_packets() {
        // Dedicated compression framing is covered by framing tests; this test
        // verifies typed writes when both sides enable compression.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr2 = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut conn = Connection::from_stream(stream);
            conn.set_compression(64);
            conn.set_state(State::Play);
            let packet = conn.read_serverbound().await.unwrap();
            match packet {
                ServerboundPacket::Play(packets::play::serverbound::Packet::Chat(p)) => {
                    assert_eq!(p.message.len(), 4096);
                    conn.write_clientbound(&ClientboundPacket::Play(
                        packets::play::clientbound::Packet::Chat(
                            packets::play::clientbound::Chat {
                                message: p.message,
                                position: 0,
                            },
                        ),
                    ))
                    .await
                    .unwrap();
                }
                other => panic!("unexpected packet {}", other.name()),
            }
        });
        let mut client = Connection::connect(addr2).await.unwrap();
        client.set_compression(64);
        client.set_state(State::Play);
        let msg = "x".repeat(4096);
        client
            .write_serverbound(&ServerboundPacket::Play(
                packets::play::serverbound::Packet::Chat(packets::play::serverbound::Chat {
                    message: msg.clone(),
                }),
            ))
            .await
            .unwrap();
        let response = client.read_clientbound().await.unwrap();
        match response {
            ClientboundPacket::Play(packets::play::clientbound::Packet::Chat(p)) => {
                assert_eq!(p.message, msg)
            }
            other => panic!("unexpected response {}", other.name()),
        }
        server.await.unwrap();
    }
}
