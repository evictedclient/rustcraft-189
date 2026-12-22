# Architecture

## Shape

A single Cargo workspace, twelve crates, two binaries. Dependencies point inward:

```
                 rc-core
                /   |    \
          rc-world rc-nbt rc-physics
           /   \     |        \
      rc-render  rc-proto   rc-entity
           |       |  \        |
    rc-resources   |   rc-game |
           \       |      |    /
            rc-audio   rc-server
                 \       /
                  rc-client
```

`rc-core` has no dependency on any other workspace crate. It holds the 1.8.9 registries, coordinate helpers, block-state bit packing, and the collision clipping code shared by physics and entities.

`rc-proto` depends on `rc-nbt` only for item-stack NBT. It does not depend on the world or game crates.

`rc-world` implements `BlockAccess` from `rc-core`; physics, entities, gameplay, and the server use the trait rather than a concrete `World`.

## Coordinate and tick conventions

- Units are blocks (1 unit = 1 metre). Entity positions are at the feet centre.
- Y is vertical, 0..=255. Chunk columns are 16x16; chunks have 16 sections of 16x16x16.
- Block state packing is `(id << 4) | (meta & 0xf)`, matching 1.8.9 numeric ids (0..197).
- Game logic runs at 20 ticks per second. Physics uses Vanilla's double-precision `moveEntity` order.
- Client entity ids and dimension ids are plain integers from protocol 47.

## World storage

Each chunk stores 16 sections. A section holds 4096 block ids (8-bit), 2048-byte metadata nibbles, 2048-byte block-light nibbles, and 2048-byte sky-light nibbles, plus heightmap and biome arrays. Empty sections are omitted. Optional sections keep memory use close to Vanilla for the same view distance.

Saves use Anvil `.mca` region files (32x32 chunks, 4 KiB sectors, zlib), `level.dat` (gzip NBT), and `playerdata/<uuid>.dat` (gzip NBT) in the same layout as 1.8.9. The NBT layer is isolated in `rc-nbt`.

## Rendering

`rc-render` owns a `wgpu` device, queue, surface, depth buffer, block atlas, and chunk mesh cache. Meshing runs on worker threads; results return as vertex/index buffers. Per-face ambient occlusion and vanilla smooth lighting are computed while meshing. Opaque, cutout, and translucent passes are separate; translucent geometry is sorted back to front.

The renderer exposes a 2D primitive list for pixel-accurate menus and HUD. World-space rendering and UI rendering share one frame submission.

## Networking

`rc-proto` splits framing from packets:

1. Length-prefixed frame (VarInt).
2. Optional zlib stage after `Set Compression` (`dataLength == 0` means uncompressed payload).
3. Optional AES-128/CFB8 stream cipher with separate encrypt/decrypt state after encryption is enabled.
4. Packet id VarInt plus payload fields.

`Connection` owns a `TcpStream` and the current state (`Handshaking`, `Status`, `Login`, `Play`). Typed packet enums cover every 1.8.9 packet in both directions; `RawPacket` is available for tests and custom payloads.

## Physics

`rc-physics` models players and generic bodies. Per tick:

1. Read input and derive movement intent (forward, strafe, jump, sneak, sprint).
2. Apply 1.8.9 gravity, drag, friction, jump impulse, and sprint speed multiplier.
3. Clip motion axis by axis: Y, X, Z against `BlockAccess`.
4. Handle step-up (0.6 blocks), sneaking edge protection, ladders, water, lava, on-ground state, and fall distance.
5. Produce state for networking and rendering.

Constants live in one module with comments pointing to the Vanilla fields they mirror.

## Server

`rc-server` has two layers:

- `GameServer`: deterministic 20 TPS simulation, world, players, entities, inventories, block changes, chat and commands. It is transport-independent so the client can host it in-process for single-player.
- Transport: Tokio listeners accept connections, perform handshake/status/login (offline or Mojang session verification), then attach sessions to `GameServer`.

Sessions send chunk data, entity updates, time, health, inventory and chat. Client packets update the authoritative simulation. Block edits go through `GameServer` so single-player and multiplayer use the same rules.

## Client

`rc-client` owns the `winit` event loop. It supports a title screen, world creation/loading, server browser/direct connect, in-game HUD, pause and inventory screens, and settings. Single-player starts `GameServer` in a worker thread and connects a local transport; multiplayer uses `rc-proto::Connection`.

Window, simulation, meshing, and networking stay decoupled. The main thread does not do file I/O or compression.

## Performance rules

- Chunk generation, lighting, and meshing run off the main thread through `rayon` and bounded queues.
- Only dirty sections are re-meshed.
- Meshes are allocated once and reused; the vertex format is 16 bytes per vertex or less where possible.
- Frustum culling runs per section; distant sections use a smaller update budget.
- The network reader and writer are separate tasks. Packet parsing avoids allocating when a borrowed slice is enough.
- These changes must not change world generation, physics, or protocol bytes. Parity tests compare those directly.

## Data ownership and licensing

- `crates/rc-core/data/*.json`: PrismarineJS/minecraft-data, MIT. Factual block, item, biome, and recipe data.
- `reference/`: official JARs, MCP mappings, and decompiled bytecode used only for local behavioural reference. Git-ignored and never redistributed.
- `RUSTCRAFT_CLIENT_JAR` / `RUSTCRAFT_ASSETS_DIR`: loaded at runtime from the user's own Minecraft installation.
- No Mojang class files, textures, sounds, language files, or mappings are committed.
