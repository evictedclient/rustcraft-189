# RustCraft 1.8.9

A native Rust reimplementation of Minecraft Java Edition 1.8.9 (protocol 47), including a client, an integrated single-player mode, and a standalone dedicated server.

> **Status:** active development. This is not yet feature-complete. See [FEATURE_PARITY.md](FEATURE_PARITY.md) for the item-by-item list with test evidence. No Mojang code, assets, or mappings are stored in this repository.

## Goals

- Native Rust client and server. No Java runtime, JNI bridge, or modified Mojang client.
- Protocol 47 compatibility with vanilla 1.8.9 clients and servers.
- Vanilla world generation, physics, combat, redstone, and saving behaviour.
- Loaded textures, language files, sounds, and models from a legitimate Minecraft 1.8.9 installation or a resource pack.
- Better chunk throughput, memory use, and frame pacing through Rust, `wgpu`, and multithreading.

## Workspace

| Crate | Binary | Responsibility |
| --- | --- | --- |
| `rc-core` | library | Shared coordinates, AABB collision, protocol types, embedded 1.8.9 registries |
| `rc-nbt` | library | NBT tags, gzip/zlib encoding, Anvil `.mca` region files |
| `rc-world` | library | Chunk storage, terrain and structure generation, lighting, block ticks, world saves |
| `rc-physics` | library | 1.8.9 movement, collision, swimming, sneaking, knockback |
| `rc-proto` | library | Protocol 47 packets, framing, compression, AES/CFB8 encryption, authentication helpers |
| `rc-entity` | library | Mobs, AI, pathfinding, projectiles, item entities |
| `rc-game` | library | Inventories, crafting, combat, enchantments, effects, redstone and block behaviour |
| `rc-resources` | library | Reads assets from a legitimate client JAR, asset index, or resource pack |
| `rc-render` | library | `wgpu` chunk renderer, sky, fog, entities, particles, UI primitives |
| `rc-audio` | library | Positional sound, music, resource-pack audio |
| `rc-server` | `rustcraft-server` | Standalone dedicated server and reusable integrated-server engine |
| `rc-client` | `rustcraft` | Window, input, menus, HUD, single-player, multiplayer, authentication |

## Build

Requirements: Rust 1.80 or newer, a Cargo-compatible C linker on Windows (MSVC toolchain), and network access for the first dependency fetch.

```bash
cargo build --release -p rc-client -p rc-server
```

Binaries land in `target/release/` as `rustcraft` and `rustcraft-server` (`.exe` on Windows).

Run the tests for one crate while developing:

```bash
cargo test -p rc-world
cargo test -p rc-proto
```

## Assets

RustCraft ships no Minecraft art or audio. Point it at a legitimate Java Edition 1.8.9 installation or extracted asset tree:

```bash
export RUSTCRAFT_CLIENT_JAR=/path/to/.minecraft/versions/1.8.9/1.8.9.jar
export RUSTCRAFT_ASSETS_DIR=/path/to/.minecraft/assets   # optional; needed for sounds and language files
cargo run --release -p rc-client
```

On Windows PowerShell use `$env:RUSTCRAFT_CLIENT_JAR = "C:\..."`. Without the required texture assets the client explains where to put them and exits; it never downloads Mojang assets itself.

## Dedicated server

```bash
rustcraft-server --world worlds/default --port 25565 --max-players 20 --online-mode false
```

`--online-mode true` verifies Mojang session-server authentication for online clients. Offline mode exists for local development and LAN play with `online-mode=false` servers.

## Reference material

Official client/server JARs and MCP mappings are downloaded by developers into the git-ignored `reference/` folder. See [docs/reference-setup.md](docs/reference-setup.md). They are never committed.

## Legal

RustCraft 1.8.9 is an independent, fan-made implementation. It is not affiliated with, endorsed by, or approved by Mojang Studios or Microsoft. Minecraft is a trademark of Mojang Synergies AB. You must own a legitimate copy of Minecraft Java Edition to use the game assets and online authentication.

Original source code is licensed under the MIT License. Embedded registry facts under `crates/rc-core/data/` derive from PrismarineJS/minecraft-data (MIT).
