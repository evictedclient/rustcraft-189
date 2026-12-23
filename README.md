# RustCraft 1.8.9

A native Rust reimplementation of Minecraft Java Edition 1.8.9 (protocol 47), including a client, an integrated single-player mode, and a standalone dedicated server.

> **Status:** working vertical slice, NOT feature-complete and NOT yet verified against the official Java client or server. See [FEATURE_PARITY.md](FEATURE_PARITY.md) for the item-by-item list with test evidence. No Mojang code, assets, or mappings are stored in this repository.

## What works today

- **Single-player and multiplayer client** (`rustcraft`): title, address, connecting, pause and chat screens; 20 TPS player movement with 1.8.9 physics; chunk streaming from the integrated or a remote server; block breaking and placing; hotbar; HUD, chat, F3 debug overlay; wgpu 1.8.9 block rendering with a real resource pack or a built-in fallback pack; positional audio through rodio.
- **Dedicated server** (`rustcraft-server`): protocol 47 status and legacy ping, offline-mode login (online-mode code path exists but live Mojang authentication is unverified), join sequence, chunk streaming, movement validation, block edits, chat, basic commands, world saving in Anvil format.
- **Libraries**: NBT/Anvil region files, 1.8.9 world generation and lighting, movement/collision physics, entity simulation, inventories/crafting/furnace/enchanting/effects, protocol-47 codecs, resource-pack reading, CPU meshing and wgpu renderer, audio, and cross-crate parity tests and benchmarks.

### Verified (2026-12-22)

- **GitHub Actions CI passed on `ubuntu-latest`, `windows-latest` and `macos-latest`** for commit `811605b` (run 51203299896): format check, clippy `-D warnings`, tests, benchmark compile check, release builds of `rustcraft` and `rustcraft-server`, and artifact upload.

- `cargo test --workspace`: **465 passed, 0 failed, 5 ignored** (ignored tests need a GPU adapter, git-ignored `reference/` assets or `RC_VANILLA_WORLD`, or the 65-second server session test; run them with `cargo test --workspace -- --ignored`).
- `rc-server` long-session test (`--ignored`, run manually): a player stays online for 65 seconds, disconnects cleanly and can reconnect with the same name.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean on Windows locally and on all three CI platforms.
- `cargo fmt --all -- --check`: clean.
- `rustcraft --self-test`: **PASS** (25 chunks, 453 ticks, walked 2.47 blocks with 0 server corrections, block break and place confirmed by the server, chat echo, world saved).
- The actual `rustcraft.exe` GUI was launched once by the client agent for 10 seconds against an unreachable server: the real 1.8.9 JAR was found, a Vulkan adapter was selected, renderer pipelines initialized, and the connection error screen was reached (agent-reported, no stored script). **No screenshot, mouse/keyboard input, or gameplay was visually checked.**

## Workspace

| Crate | Binary | Responsibility |
| --- | --- | --- |
| `rc-core` | library | Coordinates, AABB collision, protocol types, embedded 1.8.9 registries |
| `rc-nbt` | library | NBT tags, gzip/zlib encoding, Anvil `.mca` region files |
| `rc-world` | library | Chunk storage, terrain/biome/cave/ore/vegetation generation, lighting, block ticks, world saves |
| `rc-physics` | library | 1.8.9 movement, collision, swimming, sneaking, raycasting, knockback |
| `rc-proto` | library | Protocol 47 packets, framing, compression, AES/CFB8 encryption, auth helpers |
| `rc-entity` | library | Entity kinds, managers, mobs and simple AI, items, XP, projectiles, boats, TNT |
| `rc-game` | library | Inventories, crafting, furnace, enchanting, anvil, potions and status effects |
| `rc-resources` | library | Reads assets from a client JAR, official assets index, or resource pack |
| `rc-render` | library | CPU atlas/mesher/UI plus wgpu 0.19 chunk, sky, outline and UI pipelines |
| `rc-audio` | library | Sound registry, positional sound, music ticker, rodio playback |
| `rc-server` | `rustcraft-server` | Dedicated Tokio server and loopback integrated server |
| `rc-client` | `rustcraft` | Window, input, menus, HUD, single-player, multiplayer, self-test |
| `rc-parity-tests` | library | Cross-crate integration tests, evidence report, criterion benchmarks |

## Build and run

Requirements: Rust 1.80 or newer, a Cargo-compatible C linker on Windows (MSVC toolchain), and network access for the first dependency fetch.

```bash
cargo build --release -p rc-client -p rc-server
```

Binaries land in `target/release/` as `rustcraft` and `rustcraft-server` (`.exe` on Windows). For a quick local build use `cargo build -p rc-client -p rc-server` and `target/debug/`.

Headless end-to-end check (no window, no GPU, no audio device needed):

```bash
cargo run -p rc-client -- --self-test --username Tester
```

Single-player (uses the built-in fallback texture/font if no 1.8.9 assets are found):

```bash
cargo run --release -p rc-client -- --username Player --world worlds/default
```

Join a server directly:

```bash
cargo run --release -p rc-client -- --username Player --server 127.0.0.1:25565
```

## Assets

RustCraft ships no Minecraft art or audio. It loads them at runtime from your own legitimate Java Edition 1.8.9 installation, official asset tree, or a resource pack. Sources are auto-detected, or pass `--assets <path>`:

```bash
export RUSTCRAFT_CLIENT_JAR=/path/to/.minecraft/versions/1.8.9/1.8.9.jar
export RUSTCRAFT_ASSETS_DIR=/path/to/.minecraft/assets   # optional; needed for sounds and language files
export RUSTCRAFT_RESOURCE_PACKS=/path/to/resourcepacks  # optional overlay packs
cargo run --release -p rc-client
```

On Windows PowerShell use `$env:RUSTCRAFT_CLIENT_JAR = "C:\..."`. Without any 1.8.9 assets the client generates a small built-in procedural texture and font pack so it still runs (with placeholder visuals). It never downloads Mojang assets itself.

## Dedicated server

```bash
rustcraft-server --bind 127.0.0.1 --port 25565 --world worlds/default --max-players 20 --motd "RustCraft 1.8.9"
```

Useful flags: `--seed <i64>`, `--view-distance <2-16>`, `--gamemode survival|creative|adventure|spectator`, `--difficulty <0-3>`, `--online-mode`, `--no-compression`, `--in-memory`. The default bind address is `0.0.0.0`, so use `--bind 127.0.0.1` for local-only testing. Offline mode is the default. `--online-mode` enables Mojang session verification and encryption; that path has unit coverage for the encryption request step but has not been tested against a live Mojang session. Admin chat commands (`/time set`, `/gamemode`, `/tp`) are restricted to creative and spectator players until a real operator list exists; `/seed`, `/list` and `/help` work for everyone. Play sessions stay open under keep-alive supervision; handshake and login use short timeouts only.

## Known limitations

- Not verified against a vanilla 1.8.9 client or server. Packet layouts follow open protocol data (`PrismarineJS/minecraft-data`) and decompiled reference behaviour, but no packet capture comparison exists yet.
- Terrain generation is deterministic and 1.8.9-style, but seed-for-seed parity with Java has not been proven; Nether/End, villages, strongholds, mineshafts and other large structures are missing.
- No redstone, pistons, hoppers, brewing, villager trading, enchanting/anvil UI, container screens, player-data files, or server-side mob spawning.
- Client visuals: gradient sky only (no sun/moon/clouds/weather), entities draw as line boxes, hotbar items draw as coloured swatches, animated textures are not supported. The GUI has not been visually inspected or interacted with in an automated test.
- Online-mode login in the client is not implemented; connecting to an online-mode server reports a clear error.
- The client currently loads chunks and generates single-player chunks in a way that can hitch while streaming.
- Benchmarks exist (`cargo bench -p rc-parity-tests`) but have not been compared against Java 1.8.9.

## Reference material

Official client/server JARs and MCP mappings are downloaded by developers into the git-ignored `reference/` folder. See [docs/reference-setup.md](docs/reference-setup.md). They are never committed.

## Legal

RustCraft 1.8.9 is an independent, fan-made implementation. It is not affiliated with, endorsed by, or approved by Mojang Studios or Microsoft. Minecraft is a trademark of Mojang Synergies AB. You must own a legitimate copy of Minecraft Java Edition to use the game assets and online authentication.

Original source code is licensed under the MIT License. Embedded registry facts under `crates/rc-core/data/` derive from PrismarineJS/minecraft-data (MIT).
