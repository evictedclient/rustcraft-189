//! Network session: login handshake, split play-phase I/O and integrated server.
//!
//! The session runs on its own OS thread with a Tokio runtime. The UI thread
//! sends [`NetCommand`] values and polls [`NetEvent`] values; no async code or
//! socket handle ever enters the window event loop.

use crate::config::{parse_server_addr, ClientConfig};
use crate::game::chat_plain_text;
use rc_proto::framing::{build_frame, parse_frame_body, MAX_FRAME_SIZE};
use rc_proto::packets;
use rc_proto::packets::play::clientbound as cbk;
use rc_proto::packets::play::serverbound as sbk;
use rc_proto::{RawPacket, Reader, ServerboundPacket, Writer, PROTOCOL_VERSION};
use rc_server::{IntegratedServer, ServerConfig};
use std::net::SocketAddr;
use std::sync::mpsc as std_mpsc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::tcp::OwnedWriteHalf;
use tokio::net::TcpStream;
use tokio::sync::mpsc as tokio_mpsc;

/// Events sent from the network thread to the application.
#[derive(Debug)]
pub enum NetEvent {
    /// Login succeeded; play packets follow.
    Connected { username: String, uuid: String },
    /// One decoded clientbound play packet.
    Packet(Box<cbk::Packet>),
    /// The connection ended (cleanly, kicked, or with an error).
    Disconnected(String),
}

/// Commands sent from the application to the network thread.
#[derive(Debug)]
pub enum NetCommand {
    Send(sbk::Packet),
    Disconnect,
}

/// Handle to a running session.
pub struct SessionHandle {
    commands: tokio_mpsc::UnboundedSender<NetCommand>,
    events: std_mpsc::Receiver<NetEvent>,
    thread: Option<std::thread::JoinHandle<()>>,
    singleplayer: bool,
}

impl SessionHandle {
    /// Start a single-player integrated server or connect to a remote server.
    /// Events arrive on the returned handle's channel; this function never
    /// blocks on network I/O.
    pub fn start(config: &ClientConfig) -> Self {
        let (cmd_tx, cmd_rx) = tokio_mpsc::unbounded_channel::<NetCommand>();
        let (evt_tx, evt_rx) = std_mpsc::channel::<NetEvent>();
        let thread_config = config.clone();
        let singleplayer = thread_config.server.is_none();
        let thread = std::thread::Builder::new()
            .name(String::from("rc-net"))
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(err) => {
                        let _ = evt_tx.send(NetEvent::Disconnected(format!(
                            "failed to start network runtime: {err}"
                        )));
                        return;
                    }
                };
                runtime.block_on(run_session(thread_config, cmd_rx, evt_tx));
            })
            .ok();
        Self {
            commands: cmd_tx,
            events: evt_rx,
            thread,
            singleplayer,
        }
    }

    /// Queue a serverbound play packet.
    pub fn send(&self, packet: sbk::Packet) -> bool {
        self.commands.send(NetCommand::Send(packet)).is_ok()
    }

    /// Queue several packets in order.
    pub fn send_all(&self, packets: impl IntoIterator<Item = sbk::Packet>) {
        for packet in packets {
            let _ = self.commands.send(NetCommand::Send(packet));
        }
    }

    /// Ask the network thread to close the connection.
    pub fn disconnect(&self) {
        let _ = self.commands.send(NetCommand::Disconnect);
    }

    /// Poll the next event without blocking.
    pub fn try_recv(&self) -> Option<NetEvent> {
        self.events.try_recv().ok()
    }

    /// Block for the next event (used by headless tests).
    pub fn recv_timeout(&self, timeout: Duration) -> Option<NetEvent> {
        self.events.recv_timeout(timeout).ok()
    }

    /// True for a single-player session.
    pub fn is_singleplayer(&self) -> bool {
        self.singleplayer
    }

    /// Wait for the network thread to finish (after `disconnect`).
    pub fn join(&mut self) {
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for SessionHandle {
    fn drop(&mut self) {
        let _ = self.commands.send(NetCommand::Disconnect);
        if let Some(thread) = self.thread.take() {
            // The network thread exits promptly after Disconnect; join so the
            // integrated server world is saved before the process moves on.
            let _ = thread.join();
        }
    }
}

async fn run_session(
    config: ClientConfig,
    mut commands: tokio_mpsc::UnboundedReceiver<NetCommand>,
    events: std_mpsc::Sender<NetEvent>,
) {
    let mut server: Option<IntegratedServer> = None;
    let addr = if let Some(remote) = config.server.as_deref() {
        let (host, port) = match parse_server_addr(remote) {
            Ok(v) => v,
            Err(err) => {
                let _ = events.send(NetEvent::Disconnected(err));
                return;
            }
        };
        match resolve_addr(&host, port).await {
            Ok(addr) => addr,
            Err(err) => {
                let _ = events.send(NetEvent::Disconnected(err));
                return;
            }
        }
    } else {
        let server_config = ServerConfig {
            bind: String::from("127.0.0.1"),
            port: 0,
            world: Some(config.world.clone()),
            world_name: String::from("world"),
            seed: Some(config.effective_seed()),
            max_players: 8,
            online_mode: false,
            motd: format!("RustCraft single-player ({})", config.username),
            view_distance: config.view_distance,
            game_mode: config.game_mode,
            difficulty: 2,
            compression_threshold: Some(256),
            keep_alive_interval: 20,
            autosave_interval: 600,
            chunks_per_tick: 8,
        };
        match IntegratedServer::start(server_config).await {
            Ok(srv) => {
                let addr = srv.local_addr();
                server = Some(srv);
                addr
            }
            Err(err) => {
                let _ = events.send(NetEvent::Disconnected(format!(
                    "failed to start single-player server: {err:#}"
                )));
                return;
            }
        }
    };

    let host = addr.ip().to_string();
    let port = addr.port();
    let connect_timeout = if server.is_some() {
        Duration::from_secs(30)
    } else {
        Duration::from_secs(10)
    };
    let login = tokio::time::timeout(connect_timeout, async {
        let mut stream = TcpStream::connect(addr)
            .await
            .map_err(|e| format!("cannot connect to {host}:{port}: {e}"))?;
        let _ = stream.set_nodelay(true);
        let (threshold, uuid, username) =
            login_phase(&mut stream, &host, port, &config.username).await?;
        Ok::<_, String>((stream, threshold, uuid, username))
    })
    .await;
    let (stream, threshold, uuid, username) = match login {
        Ok(Ok(v)) => v,
        Ok(Err(err)) => {
            let _ = events.send(NetEvent::Disconnected(err));
            if let Some(srv) = server.take() {
                let _ = srv.shutdown().await;
            }
            return;
        }
        Err(_) => {
            let _ = events.send(NetEvent::Disconnected(String::from(
                "timed out while connecting to the server",
            )));
            if let Some(srv) = server.take() {
                let _ = srv.shutdown().await;
            }
            return;
        }
    };
    let _ = events.send(NetEvent::Connected { username, uuid });

    let (mut reader, mut writer) = stream.into_split();
    let writer_task = tokio::spawn(async move {
        writer_loop(&mut writer, &mut commands, threshold).await;
    });

    // Reader loop: never cancel a partially received frame.
    let mut play_threshold = threshold;
    let disconnect_reason: String = 'read: loop {
        let raw = match read_frame(&mut reader, play_threshold).await {
            Ok(raw) => raw,
            Err(err) => break 'read err,
        };
        if raw.id == 0x46 {
            // Play-state Set Compression: apply to following frames.
            let mut r = Reader::new(&raw.data);
            if let Ok(threshold) = r.read_varint() {
                if threshold >= 0 {
                    play_threshold = Some(threshold as usize);
                }
            }
            continue;
        }
        match cbk::Packet::decode_payload(raw.id, &raw.data) {
            Ok(packet) => {
                let kick = match &packet {
                    cbk::Packet::KickDisconnect(kick) => Some(chat_plain_text(&kick.reason)),
                    _ => None,
                };
                let _ = events.send(NetEvent::Packet(Box::new(packet)));
                if let Some(reason) = kick {
                    break 'read reason;
                }
            }
            Err(err) => break 'read format!("protocol error: {err}"),
        }
    };

    writer_task.abort();
    let _ = events.send(NetEvent::Disconnected(disconnect_reason));
    if let Some(srv) = server.take() {
        let _ = srv.shutdown().await;
    }
}

async fn resolve_addr(host: &str, port: u16) -> Result<SocketAddr, String> {
    if let Ok(ip) = host.parse::<std::net::IpAddr>() {
        return Ok(SocketAddr::new(ip, port));
    }
    let mut addrs = tokio::net::lookup_host((host, port))
        .await
        .map_err(|e| format!("cannot resolve {host}: {e}"))?;
    addrs
        .next()
        .ok_or_else(|| format!("cannot resolve {host}: no addresses"))
}

async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    threshold: Option<usize>,
    id: i32,
    data: &[u8],
) -> Result<(), String> {
    let frame = build_frame(id, data, threshold).map_err(|e| e.to_string())?;
    writer
        .write_all(&frame)
        .await
        .map_err(|e| format!("write failed: {e}"))?;
    writer
        .flush()
        .await
        .map_err(|e| format!("flush failed: {e}"))
}

async fn writer_loop(
    writer: &mut OwnedWriteHalf,
    commands: &mut tokio_mpsc::UnboundedReceiver<NetCommand>,
    threshold: Option<usize>,
) {
    while let Some(command) = commands.recv().await {
        match command {
            NetCommand::Send(packet) => {
                let full = ServerboundPacket::Play(packet);
                let mut payload = Writer::new();
                if full.encode_payload(&mut payload).is_err() {
                    continue;
                }
                if write_frame(writer, threshold, full.id(), payload.as_slice())
                    .await
                    .is_err()
                {
                    break;
                }
            }
            NetCommand::Disconnect => break,
        }
    }
    let _ = writer.shutdown().await;
}

async fn read_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
    threshold: Option<usize>,
) -> Result<RawPacket, String> {
    let mut value: u32 = 0;
    let mut count = 0usize;
    loop {
        let mut byte = [0u8; 1];
        match reader.read_exact(&mut byte).await {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                return Err(String::from("connection closed by server"));
            }
            Err(e) => return Err(format!("read failed: {e}")),
        }
        value |= ((byte[0] & 0x7f) as u32) << (7 * count);
        count += 1;
        if byte[0] & 0x80 == 0 {
            break;
        }
        if count >= 5 {
            return Err(String::from("frame length VarInt is too long"));
        }
    }
    let len = value as i32;
    if len < 0 {
        return Err(String::from("negative frame length"));
    }
    let len = len as usize;
    if len > MAX_FRAME_SIZE {
        return Err(format!("frame too large: {len} bytes"));
    }
    let mut body = vec![0u8; len];
    match reader.read_exact(&mut body).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
            return Err(String::from("connection closed by server"));
        }
        Err(e) => return Err(format!("read failed: {e}")),
    }
    parse_frame_body(&body, threshold).map_err(|e| e.to_string())
}

/// Handshake + login exchange. Returns `(compression_threshold, uuid, name)`.
async fn login_phase(
    stream: &mut TcpStream,
    host: &str,
    port: u16,
    username: &str,
) -> Result<(Option<usize>, String, String), String> {
    let handshake =
        ServerboundPacket::Handshaking(packets::handshaking::serverbound::Packet::SetProtocol(
            packets::handshaking::serverbound::SetProtocol {
                protocol_version: PROTOCOL_VERSION,
                server_host: host.to_string(),
                server_port: port,
                next_state: 2,
            },
        ));
    let mut payload = Writer::new();
    handshake
        .encode_payload(&mut payload)
        .map_err(|e| e.to_string())?;
    write_frame(stream, None, handshake.id(), payload.as_slice()).await?;

    let start = ServerboundPacket::Login(packets::login::serverbound::Packet::LoginStart(
        packets::login::serverbound::LoginStart {
            username: username.to_string(),
        },
    ));
    let mut payload = Writer::new();
    start
        .encode_payload(&mut payload)
        .map_err(|e| e.to_string())?;
    write_frame(stream, None, start.id(), payload.as_slice()).await?;

    let mut threshold: Option<usize> = None;
    for _ in 0..16 {
        let raw = read_frame(stream, threshold).await?;
        let packet = packets::login::clientbound::Packet::decode_payload(raw.id, &raw.data)
            .map_err(|e| format!("bad login packet: {e}"))?;
        match packet {
            packets::login::clientbound::Packet::Compress(c) => {
                if c.threshold >= 0 {
                    threshold = Some(c.threshold as usize);
                }
            }
            packets::login::clientbound::Packet::EncryptionBegin(_) => {
                return Err(String::from(
                    "this server uses online-mode authentication, which RustCraft does not support yet",
                ));
            }
            packets::login::clientbound::Packet::Success(success) => {
                return Ok((threshold, success.uuid, success.username));
            }
            packets::login::clientbound::Packet::Disconnect(disconnect) => {
                return Err(format!(
                    "disconnected during login: {}",
                    chat_plain_text(&disconnect.reason)
                ));
            }
        }
    }
    Err(String::from("server sent too many login packets"))
}
