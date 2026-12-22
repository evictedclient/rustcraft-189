# Architecture

## Shape

A single Cargo workspace with twelve runtime crates, a test/benchmark crate, and two binaries:

```
rc-core ─── rc-nbt ─── rc-world
   │             │          │
   ├── rc-proto  │          ├── rc-physics
   │      │      │          │      │
   │      │      └── (save) │      ├── rc-entity
   │      │                 │      │
   │      ├──────────── rc-server ┤
   │      │                 │      │
   ├── rc-game ─────────────┘      │
   │                              │
   ├── rc-resources ── rc-render ─┼── rc-client
   └────────────────── rc-audio ──┘
              rc-parity-tests (tests + benches, no binary)
```

- `rc-core` has no workspace dependencies. It holds registries, coordinates, block-state packing and shared collision clipping.
- `rc-proto` does not depend on `rc-world` or `rc-nbt`. Item slots keep raw network-NBT bytes because the protocol only needs to copy them.
- `rc-world` implements `BlockAccess` from `rc-core`; physics, entities, server and client code use the trait or adapters instead of a concrete `World`.
- `rc-server` depends on `rc-core`, `rc-world`, `rc-proto` and `rc-physics` (not `rc-entity` or `rc-game` yet).
- `rc-client` depends on all runtime crates and connects to the integrated server through a real loopback TCP connection (same protocol path as multiplayer).

## Coordinate and tick conventions

- Units are blocks (1 unit = 1 metre). Entity positions are at the feet centre.
- Y is vertical, 0..=255. Chunks are 16x16 columns with 16 sections of 16x16x16.
- Block state packing is `(id << 4) | (meta & 0xf)`, matching numeric ids 0..197.
- Game logic runs at 20 ticks per second. Physics follows Vanilla's double-precision `moveEntity` order (Y, X, Z clipping).
- The client runs one local player prediction tick per 50 ms and reconciles with server position packets.

## Persistence

`rc-nbt` provides tags, named streams, gzip/zlib and `RegionFile` (32x32 chunk region files, 4 KiB sectors). `rc-world::WorldStorage` writes `level.dat` (gzip NBT) and Anvil `.mca` chunks. Chunks hold 8-bit block ids, 4-bit metadata, block light and sky light nibbles, heightmap and biomes; empty sections are omitted. Optional sections keep memory use lower for sparse chunks. Player-data files and map items are not written yet.

## World generation and lighting

`rc-world` implements Java-compatible 64-bit LCG (`JavaRandom`) and the 1.8.9 noise generators, a `BiomeSource` layer stack, and `WorldGen` for terrain shape, caves, ores, vegetation and some decoration. `rc-world::lighting` initialises sky and block light per chunk and supports incremental box relighting for block edits, including propagation across loaded chunk borders. World generation can run in parallel (`rayon`) and is deterministic per seed; seed-for-seed equality with Java is not yet proven.

## Physics

`rc-physics::tick_player` runs one 1.8.9 player tick: input scaling (sneak/use item), sprint logic, jump cooldown, flying/water/lava/ladder/cobweb branches, movement acceleration, Y/X/Z collision, step-up, sneaking edge protection, fall distance and damage. Constants are grouped in `constants.rs` with references to the decompiled server fields they mirror. `rc-entity` carries its own strict-touch clipping for entity-sized boxes because the shared `clip_axis` treats a box that only touches the ground as horizontally blocked.

## Entities and game logic

`rc-entity` is a standalone simulation over `BlockAccess`: entity kinds and ids, manager, metadata, movement, simple mob steering, items/XP/projectiles/TNT/falling blocks/boats/minecarts, damage and death. It is not yet wired into `rc-server` or `rc-world` spawning.

`rc-game` holds item stacks, player/container slots and click rules, recipes loaded from embedded `minecraft-data` facts, furnace/smelting, enchantment table and anvil rules, 23 potions, status effects, attributes and food/hunger. Redstone and block behaviours are not implemented.

## Protocol

`rc-proto` separates framing from packets:

1. Length-prefixed frame (VarInt).
2. Optional zlib stage after `Set Compression` (`dataLength == 0` means uncompressed payload).
3. Optional AES-128/CFB8 stream cipher with separate encrypt/decrypt state after encryption is enabled.
4. Packet id VarInt plus payload fields. The legacy handshake ping id `0xFE` is sent as a raw byte, not a VarInt.

Typed packet structs and enums are generated for all 112 protocol-47 packets by `tools/gen_packets.py` from a local `minecraft-data` `protocol.json` (the input file is never committed). `Connection` owns a `TcpStream` for sequential request/response use. The server uses its own split `Wire` so one task can read and another can write on the same connection.

## Renderer

`rc-render` has two layers:

- **CPU layer** (headless-testable): `BlockAtlas` built from resource-pack textures, block mappings, chunk mesher with face culling, ambient occlusion and sky/block light, opaque/cutout/translucent separation, camera/frustum, bitmap font and `ui::DrawList`.
- **GPU layer** (`gpu` module, wgpu 0.19): `WindowGpu` creates the winit surface, device and queue; `GpuRenderer` owns the depth texture, camera and per-chunk uniforms, an sRGB atlas texture and pipelines for sky gradient with sun glow, opaque/cutout/translucent chunks, selection outline and entity line boxes, and UI quads with scissor clipping. Translucent chunks are sorted per chunk, not per face; there are no mipmaps or animated frames.

The client builds meshes from received chunks, uploads them, rebuilds on block changes and draws HUD/menus through the UI pass. Missing 1.8.9 assets fall back to a generated procedural texture and 5x7 font pack.

## Server

`rc-server` exposes:

- `ServerHandle::start(ServerConfig)` for a Tokio TCP server on any bind address (binary `rustcraft-server`).
- `IntegratedServer::start(...)` for single-player: a real loopback TCP server on `127.0.0.1:0` with offline mode and in-memory or on-disk world.

The server tick loop runs at 20 TPS and handles keep-alives/timeouts, time sync, chunk streaming in bounded batches, movement validation with teleport corrections, block digging (creative instant, survival timed) and placing with reach/placement checks, chat broadcast, a few commands, autosave and shutdown save. Entity simulation, item drops, PvP, inventory transactions and player-data files are not implemented. Online-mode encryption and Mojang `hasJoined` verification exist but are not verified against live Mojang services.

## Client

`rc-client` keeps the window layer thin:

- `config` CLI, `assets`/`fallback` resource selection, `chunks::LocalWorld` for `map_chunk`/`map_chunk_bulk`.
- `session` runs a Tokio runtime on a worker thread, starts `IntegratedServer` for single-player or connects to `--server`, performs handshake/login and exchanges packets with split reader/writer tasks.
- `game::GameState` applies server packets, predicts the local player with `rc-physics`, raycasts, breaks/places blocks, tracks hotbar/chat/entities.
- `menu`, `input`, `ui` are pure state machines and draw-list builders tested without a window.
- `app` owns the winit event loop, `WindowGpu`/`GpuRenderer`, audio listener/sounds and input capture.
- `self_test::run` drives the full loop headlessly against the integrated server with no window, GPU or audio device.

## Performance and verification

`rc-parity-tests` holds cross-crate integration tests, an evidence report test and criterion benchmarks for chunk generation, lighting init, meshing, physics ticks, NBT round trips and chunk packet encode/decode. The benchmarks produce local reference numbers only; there is no Java 1.8.9 comparison yet. Parallel generation is implemented; meshing in the client is not yet on a separate worker pool. All claims in `FEATURE_PARITY.md` must name a test or an observed run.

## Data ownership and licensing

- `crates/rc-core/data/*.json`: PrismarineJS/minecraft-data, MIT. Factual block, item, biome, and recipe data.
- `reference/`: official JARs, MCP mappings, decompiled bytecode and cached protocol/registry data used only for local behavioural reference. Git-ignored and never redistributed.
- `RUSTCRAFT_CLIENT_JAR`, `RUSTCRAFT_ASSETS_DIR`, `RUSTCRAFT_RESOURCE_PACKS` and `--assets`: loaded at runtime from the user's own Minecraft installation or resource packs.
- No Mojang class files, textures, sounds, language files, or mappings are committed.
