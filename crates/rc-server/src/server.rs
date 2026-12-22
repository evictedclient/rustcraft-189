//! Dedicated and integrated server runtime: TCP listener, status/login/play
//! handshake, per-player reader/writer tasks and the 20 TPS tick loop.

use crate::config::ServerConfig;
use crate::core::{chat_text, ServerCore};
use crate::md5::offline_uuid;
use crate::wire::{ConnReader, ConnWriter, Wire};
use anyhow::{bail, Context, Result};
use rc_proto::packets::login;
use rc_proto::status::{PlayersInfo, ServerStatus, VersionInfo};
use rc_proto::{
    decrypt_login_response, encode_legacy_ping_response, generate_verify_token,
    minecraft_server_hash, packets, ClientboundPacket, ServerKeypair, ServerboundPacket, State,
};
use serde::Deserialize;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{mpsc, watch};
use tokio::task::{JoinHandle, JoinSet};
use tracing::{debug, info, warn};
use uuid::Uuid;

const PROTOCOL_VERSION: i32 = 47;

pub(crate) struct Shared {
    pub config: ServerConfig,
    pub core: Mutex<ServerCore>,
    pub shutdown: watch::Sender<bool>,
    pub keypair: Option<ServerKeypair>,
}

fn lock_core(shared: &Shared) -> MutexGuard<'_, ServerCore> {
    shared.core.lock().unwrap_or_else(|e| e.into_inner())
}

/// Running server. Use [`ServerHandle::start`] and [`ServerHandle::shutdown`].
pub struct ServerHandle {
    addr: SocketAddr,
    shared: Arc<Shared>,
    accept_task: JoinHandle<()>,
    tick_task: JoinHandle<()>,
}

impl std::fmt::Debug for ServerHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ServerHandle")
            .field("addr", &self.addr)
            .finish()
    }
}

impl ServerHandle {
    /// Bind the listener, create/open the world and start the tick loop.
    pub async fn start(mut config: ServerConfig) -> Result<Self> {
        if config.seed.is_none() {
            config.seed = Some(rand::random());
        }
        let core = ServerCore::new(config.clone())?;
        let keypair = if config.online_mode {
            Some(ServerKeypair::generate()?)
        } else {
            None
        };
        let listener = TcpListener::bind((config.bind.as_str(), config.port))
            .await
            .with_context(|| format!("bind {}:{}", config.bind, config.port))?;
        let addr = listener.local_addr()?;
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let shared = Arc::new(Shared {
            config,
            core: Mutex::new(core),
            shutdown: shutdown_tx,
            keypair,
        });
        let tick_task = tokio::spawn(tick_loop(shared.clone(), shutdown_rx.clone()));
        let accept_task = tokio::spawn(accept_loop(listener, shared.clone(), shutdown_rx));
        info!("RustCraft server listening on {addr}");
        Ok(Self {
            addr,
            shared,
            accept_task,
            tick_task,
        })
    }

    /// Address the server is bound to.
    pub fn local_addr(&self) -> SocketAddr {
        self.addr
    }

    /// Number of players currently in Play state.
    pub fn online_players(&self) -> usize {
        let core = lock_core(&self.shared);
        core.player_count()
    }

    /// Kick all players, save the world and stop the listener.
    pub async fn shutdown(self) -> Result<()> {
        {
            let mut core = lock_core(&self.shared);
            core.kick_all("Server shutting down");
            core.save_world();
        }
        let _ = self.shared.shutdown.send(true);
        let _ = self.accept_task.await;
        let _ = self.tick_task.await;
        Ok(())
    }
}

/// In-process single-player server. It runs the same protocol-47 server on a
/// loopback port so the client uses one code path for local and remote play.
pub struct IntegratedServer {
    handle: ServerHandle,
}

impl IntegratedServer {
    /// Start the local server on `127.0.0.1` with an OS-assigned port and
    /// offline mode forced on.
    pub async fn start(mut config: ServerConfig) -> Result<Self> {
        config.bind = String::from("127.0.0.1");
        config.port = 0;
        config.online_mode = false;
        Ok(Self {
            handle: ServerHandle::start(config).await?,
        })
    }

    /// Loopback address to connect a client to.
    pub fn local_addr(&self) -> SocketAddr {
        self.handle.local_addr()
    }

    /// Number of players in Play state.
    pub fn online_players(&self) -> usize {
        self.handle.online_players()
    }

    /// Stop the server and save the world.
    pub async fn shutdown(self) -> Result<()> {
        self.handle.shutdown().await
    }
}

async fn tick_loop(shared: Arc<Shared>, mut shutdown_rx: watch::Receiver<bool>) {
    let mut interval = tokio::time::interval(Duration::from_millis(50));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            _ = interval.tick() => {
                let mut core = lock_core(&shared);
                core.tick();
            }
            _ = shutdown_rx.changed() => break,
        }
    }
}

async fn accept_loop(
    listener: TcpListener,
    shared: Arc<Shared>,
    mut shutdown_rx: watch::Receiver<bool>,
) {
    let mut connections: JoinSet<()> = JoinSet::new();
    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => break,
            Some(_) = connections.join_next(), if !connections.is_empty() => {}
            result = listener.accept() => {
                match result {
                    Ok((stream, peer)) => {
                        connections.spawn(handle_connection(shared.clone(), stream, peer));
                    }
                    Err(e) => {
                        warn!("accept failed: {e}");
                        tokio::time::sleep(Duration::from_millis(50)).await;
                    }
                }
            }
        }
    }
    connections.abort_all();
    while connections.join_next().await.is_some() {}
}

async fn handle_connection(shared: Arc<Shared>, mut stream: TcpStream, peer: SocketAddr) {
    let _ = stream.set_nodelay(true);

    // Legacy (pre-1.7) server list ping: raw 0xFE byte, not VarInt-framed.
    let mut first = [0u8; 1];
    if let Ok(Ok(1)) = tokio::time::timeout(Duration::from_secs(5), stream.peek(&mut first)).await {
        if first[0] == 0xfe {
            let mut buf = [0u8; 3];
            let _ = tokio::time::timeout(Duration::from_millis(500), stream.read(&mut buf)).await;
            let (online, max_players, motd) = {
                let core = lock_core(&shared);
                (
                    core.player_count() as i32,
                    core.config.max_players as i32,
                    core.config.motd.clone(),
                )
            };
            let response = encode_legacy_ping_response(&motd, online, max_players);
            let _ = stream.write_all(&response).await;
            let _ = stream.shutdown().await;
            return;
        }
    }

    let wire = Wire::new(stream);
    match handle_client(shared, wire).await {
        Ok(()) => {}
        Err(e) => debug!("connection {peer} ended: {e:#}"),
    }
}

async fn handle_client(shared: Arc<Shared>, mut wire: Wire) -> Result<()> {
    // Timeouts protect the handshake and login exchange only. Once a player
    // reaches Play state, the keep-alive timeout owns the connection lifetime.
    let handshake = match tokio::time::timeout(
        Duration::from_secs(30),
        wire.read_serverbound(State::Handshaking),
    )
    .await
    .context("handshake timed out")??
    {
        ServerboundPacket::Handshaking(packets::handshaking::serverbound::Packet::SetProtocol(
            handshake,
        )) => handshake,
        other => bail!("expected handshake, got {}", other.name()),
    };
    match handshake.next_state {
        1 => status_phase(&shared, &mut wire).await,
        2 => {
            let login = tokio::time::timeout(
                Duration::from_secs(60),
                login_phase(shared.clone(), wire, handshake.protocol_version),
            )
            .await
            .context("login timed out")?;
            if let Some((wire, username, uuid)) = login? {
                play_phase(shared, wire, username, uuid).await?;
            }
            Ok(())
        }
        other => bail!("invalid handshake next state {other}"),
    }
}

async fn status_phase(shared: &Arc<Shared>, wire: &mut Wire) -> Result<()> {
    let request = tokio::time::timeout(
        Duration::from_secs(30),
        wire.read_serverbound(State::Status),
    )
    .await??;
    match request {
        ServerboundPacket::Status(packets::status::serverbound::Packet::PingStart(_)) => {}
        other => bail!("unexpected status packet {}", other.name()),
    }
    let json = build_status_json(shared);
    wire.write_clientbound(&ClientboundPacket::Status(
        packets::status::clientbound::Packet::ServerInfo(
            packets::status::clientbound::ServerInfo { response: json },
        ),
    ))
    .await?;

    // An optional ping follows; echo it back.
    if let Ok(Ok(ServerboundPacket::Status(packets::status::serverbound::Packet::Ping(ping)))) =
        tokio::time::timeout(
            Duration::from_secs(30),
            wire.read_serverbound(State::Status),
        )
        .await
    {
        wire.write_clientbound(&ClientboundPacket::Status(
            packets::status::clientbound::Packet::Ping(packets::status::clientbound::Ping {
                time: ping.time,
            }),
        ))
        .await?;
    }
    Ok(())
}

fn build_status_json(shared: &Shared) -> String {
    let core = lock_core(shared);
    let status = ServerStatus {
        version: VersionInfo {
            name: String::from("1.8.9"),
            protocol: PROTOCOL_VERSION,
        },
        players: Some(PlayersInfo {
            max: core.config.max_players as i64,
            online: core.player_count() as i64,
            sample: None,
        }),
        description: serde_json::Value::String(core.config.motd.clone()),
        favicon: None,
    };
    serde_json::to_string(&status).unwrap_or_else(|_| String::from("{}"))
}

fn login_disconnect(reason: &str) -> ClientboundPacket {
    ClientboundPacket::Login(login::clientbound::Packet::Disconnect(
        login::clientbound::Disconnect {
            reason: chat_text(reason),
        },
    ))
}

fn valid_username(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 16
        && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[derive(Deserialize)]
struct MojangProfile {
    id: String,
    name: String,
}

async fn authenticate_mojang(username: &str, hash: &str) -> Result<Option<(Uuid, String)>> {
    let url = format!(
        "https://sessionserver.mojang.com/session/minecraft/hasJoined?username={username}&serverId={hash}"
    );
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()?;
    let response = client.get(&url).send().await?;
    if response.status().as_u16() == 204 {
        return Ok(None);
    }
    if !response.status().is_success() {
        bail!("session server returned {}", response.status());
    }
    let profile: MojangProfile = response.json().await?;
    let uuid = Uuid::parse_str(&profile.id)
        .with_context(|| format!("invalid profile id {}", profile.id))?;
    Ok(Some((uuid, profile.name)))
}

async fn login_phase(
    shared: Arc<Shared>,
    mut wire: Wire,
    protocol_version: i32,
) -> Result<Option<(Wire, String, Uuid)>> {
    if protocol_version != PROTOCOL_VERSION {
        let _ = wire
            .write_clientbound(&login_disconnect("Outdated client! Please use 1.8.9"))
            .await;
        return Ok(None);
    }
    let login_packet =
        match tokio::time::timeout(Duration::from_secs(30), wire.read_serverbound(State::Login))
            .await??
        {
            ServerboundPacket::Login(packets::login::serverbound::Packet::LoginStart(start)) => {
                start
            }
            other => bail!("expected login start, got {}", other.name()),
        };
    let mut username = login_packet.username;
    if !valid_username(&username) {
        let _ = wire
            .write_clientbound(&login_disconnect("Invalid username"))
            .await;
        return Ok(None);
    }

    let uuid;
    if shared.config.online_mode {
        let Some(keypair) = shared.keypair.as_ref() else {
            bail!("online mode requires a server keypair");
        };
        let token = generate_verify_token(4);
        wire.write_clientbound(&ClientboundPacket::Login(
            login::clientbound::Packet::EncryptionBegin(login::clientbound::EncryptionBegin {
                server_id: String::new(),
                public_key: keypair.public_key_der().to_vec(),
                verify_token: token.clone(),
            }),
        ))
        .await?;
        let response =
            tokio::time::timeout(Duration::from_secs(30), wire.read_serverbound(State::Login))
                .await??;
        let (encrypted_secret, encrypted_token) = match response {
            ServerboundPacket::Login(login::serverbound::Packet::EncryptionBegin(response)) => {
                (response.shared_secret, response.verify_token)
            }
            other => bail!("expected encryption response, got {}", other.name()),
        };
        let secret =
            match decrypt_login_response(keypair, &encrypted_secret, &encrypted_token, &token) {
                Ok(secret) => secret,
                Err(e) => {
                    debug!("login encryption failed: {e}");
                    let _ = wire
                        .write_clientbound(&login_disconnect("Failed to verify username!"))
                        .await;
                    return Ok(None);
                }
            };
        wire.enable_encryption(&secret)?;
        let hash = minecraft_server_hash("", &secret, keypair.public_key_der());
        match authenticate_mojang(&username, &hash).await {
            Ok(Some((profile_uuid, profile_name))) => {
                uuid = profile_uuid;
                username = profile_name;
            }
            Ok(None) => {
                let _ = wire
                    .write_clientbound(&login_disconnect("Failed to verify username!"))
                    .await;
                return Ok(None);
            }
            Err(e) => {
                warn!("Mojang authentication failed for {username}: {e}");
                let _ = wire
                    .write_clientbound(&login_disconnect(
                        "Authentication servers are down. Please try again later.",
                    ))
                    .await;
                return Ok(None);
            }
        }
    } else {
        uuid = offline_uuid(&username);
    }

    let (server_full, duplicate_name) = {
        let core = lock_core(&shared);
        (
            core.player_count() >= core.config.max_players,
            core.players
                .values()
                .any(|player| player.name.eq_ignore_ascii_case(&username)),
        )
    };
    if server_full {
        let _ = wire
            .write_clientbound(&login_disconnect("The server is full!"))
            .await;
        return Ok(None);
    }
    if duplicate_name {
        let _ = wire
            .write_clientbound(&login_disconnect("You are already online!"))
            .await;
        return Ok(None);
    }

    if let Some(threshold) = shared.config.compression_threshold {
        if threshold >= 0 {
            wire.write_clientbound(&ClientboundPacket::Login(
                login::clientbound::Packet::Compress(login::clientbound::Compress { threshold }),
            ))
            .await?;
            wire.set_compression(Some(threshold as usize));
        }
    }
    wire.write_clientbound(&ClientboundPacket::Login(
        login::clientbound::Packet::Success(login::clientbound::Success {
            uuid: uuid.to_string(),
            username: username.clone(),
        }),
    ))
    .await?;

    Ok(Some((wire, username, uuid)))
}

/// Removes the player from the core on every exit path, including task
/// cancellation or panic, so a dropped connection never leaves a ghost player.
struct PlayGuard {
    shared: Arc<Shared>,
    entity_id: i32,
}

impl Drop for PlayGuard {
    fn drop(&mut self) {
        lock_core(&self.shared).remove_player(self.entity_id);
    }
}

async fn play_phase(shared: Arc<Shared>, wire: Wire, username: String, uuid: Uuid) -> Result<()> {
    let (reader, writer) = wire.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<ClientboundPacket>();
    let entity_id = {
        let mut core = lock_core(&shared);
        core.add_player(username.clone(), uuid, out_tx)
    };
    info!("player {username} ({entity_id}) entered play state");
    let _guard = PlayGuard {
        shared: shared.clone(),
        entity_id,
    };

    // Writer task: drains the player's outbound queue until the core drops the
    // sender (disconnect/timeout/shutdown) and then closes the write half.
    let writer_task: JoinHandle<()> = tokio::spawn(async move {
        let mut writer: ConnWriter = writer;
        while let Some(packet) = out_rx.recv().await {
            if let Err(e) = writer.write_clientbound(&packet).await {
                debug!("write failed: {e}");
                break;
            }
        }
        writer.shutdown().await;
    });

    // Reader task: reads complete frames only, so no partial packet is lost.
    let (in_tx, mut in_rx) = mpsc::unbounded_channel::<packets::play::serverbound::Packet>();
    let reader_task = tokio::spawn(async move {
        let mut reader: ConnReader = reader;
        loop {
            match reader.read_play().await {
                Ok(packet) => {
                    if in_tx.send(packet).is_err() {
                        break;
                    }
                }
                Err(e) => {
                    debug!("read ended: {e}");
                    break;
                }
            }
        }
    });

    let mut shutdown_rx = shared.shutdown.subscribe();
    loop {
        tokio::select! {
            _ = shutdown_rx.changed() => break,
            incoming = in_rx.recv() => {
                match incoming {
                    Some(packet) => {
                        let mut core = lock_core(&shared);
                        core.handle_packet(entity_id, packet);
                    }
                    None => break,
                }
            }
        }
    }

    {
        let mut core = lock_core(&shared);
        core.remove_player(entity_id);
    }
    drop(in_rx);
    reader_task.abort();
    let _ = tokio::time::timeout(Duration::from_secs(2), writer_task).await;
    Ok(())
}
