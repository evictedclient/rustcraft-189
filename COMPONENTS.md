# Components

This map tracks crate owners, public entry points, and integration state. Update it when an API that other crates depend on changes.

## rc-core (shared interfaces)

- `coords.rs`: `BlockPos`, `ChunkPos`, floor division, protocol Position packing.
- `types.rs`: `BlockState`, `BlockAccess`, `GameMode`, `Difficulty`, `Direction`.
- `aabb.rs`: `Aabb`, `clip_axis`, `clip_move`, `clip_aabb`.
- `registry.rs`: embedded block/item/biome/recipe data and registries.
- 11 unit tests.

## rc-nbt (persistence)

- `Tag`, `Compound`, named read/write codecs, gzip/zlib helpers, `RegionFile` (Anvil `.mca`).
- All 13 tag types, modified UTF-8, limits for depth and collection sizes.
- 28 tests + 1 ignored vanilla-data test. No other crate parses region files directly.

## rc-world

- `Chunk`, `ChunkSection`, `ChunkPos` storage with nibble metadata/light arrays and heightmap.
- `BiomeSource` (1.8.9 layer stack), `WorldGen`/`WorldGenConfig`, `ChunkPrimer`, noise generators, `JavaRandom`.
- Lighting: initial chunk light, incremental `relight_box`, sky/block light.
- `TickScheduler`, fluid flow in `World`, streaming/loading, `WorldStorage` (`level.dat`, Anvil regions).
- Implements `rc_core::BlockAccess` for `World`.
- 70 tests, including save/reopen round trips.

## rc-physics

- `PlayerState`, `MoveInput`, `TickResult`, `MoveEvent`, `tick_player`, `tick_player_with_colliders`.
- Collision helpers, step motion, raycast (`raycast_block`, entity reach), interaction/placement rules, knockback/push.
- Constants in `constants.rs` documented against decompiled 1.8.9 fields.
- 50 tests.

## rc-proto

- `Connection` (async handshake/status/login/play, compression, encryption, state changes), `Reader`/`Writer`.
- Generated typed packets for all 112 protocol-47 packets under `packets::{handshaking,status,login,play}::{clientbound,serverbound}`, plus `ClientboundPacket`/`ServerboundPacket` wrappers and `PACKET_IDS` tables.
- Legacy `0xFE` ping encoding/decoding; crypto helpers (RSA, CFB8, Mojang server hash); status query.
- Slots keep raw network-NBT bytes; `rc-proto` does not depend on `rc-nbt`.
- 46 tests; regenerate with `python crates/rc-proto/tools/gen_packets.py <protocol.json> crates/rc-proto/src/packets/mod.rs` (input stays out of Git).

## rc-entity

- `EntityKind` (63 1.8.9 kinds and network ids), `Entity`, `EntityData`, metadata helpers, `DamageSource`.
- `EntityManager` (spawn/despawn/tick/query/events), item/XP/arrow/projectile/TNT/falling-block/boat/minecart simulation, creeper/skeleton/melee behaviour, pathfinder (not yet wired to AI).
- Own strict-touch clipping for entity boxes.
- 56 tests.

## rc-game

- `ItemStack`, `Inventory` and container click logic, armor slots.
- `RecipeBook` (218 recipe groups, 1031 recipes), `SmeltingRecipe`/furnace state, enchantment registry/table/anvil, potions and status effects, attributes, food/hunger.
- 42 tests. No redstone or block-behaviour module yet.

## rc-resources

- `ResourcePack` discovery (`RUSTCRAFT_CLIENT_JAR`, `RUSTCRAFT_ASSETS_DIR`, `RUSTCRAFT_RESOURCE_PACKS`, workspace paths), texture/font/lang loading from client JAR or pack, block mappings, sound definitions.
- 6 tests + 1 ignored real-asset test (passes locally against `reference/client-1.8.9.jar`).

## rc-render

- CPU: `BlockAtlas`, `mesher` (face culling, AO, light, opaque/cutout/translucent), `scene` (camera/frustum), `ui::DrawList`, bitmap font, vertex layouts.
- GPU (`gpu` module): `WindowGpu` (winit window + wgpu surface/device/queue), `GpuRenderer` (chunk, sky, outline/line, UI pipelines; depth; resize; atlas swap; `render_frame`/`render`), `FrameScene`, `CameraUniform`.
- 32 tests + 2 ignored (offscreen GPU smoke test and real-JAR atlas; both passed on the agent's GPU machine).

## rc-audio

- `AudioEngine` (`play_sound`, `play_ui_sound`, music ticker, listener update, volumes, graceful no-output mode), `SOUND_EVENTS` (246 names), categories, attenuation/spatial helpers, OGG/WAV decode.
- 32 unit tests + 3 real-asset tests. Real playback on a sound device is unverified.

## rc-server

- `ServerConfig`, `ServerHandle` (Tokio TCP dedicated server), `IntegratedServer` (loopback server on `127.0.0.1:0` for single-player), `build_chunk_packet`, `offline_uuid`.
- Protocol 47 status/legacy ping/login/play, chunk streaming, movement validation, block dig/place, chat, commands, autosave/shutdown save.
- Binary `rustcraft-server`.
- 5 unit + 11 integration + 1 ignored long-session + 1 doc test. Custom split `Wire` handles concurrent read/write; handshake/login timeouts only, keep-alive governs Play; non-creative placement validates the server-side hotbar item; admin commands need creative/spectator; no `rc-entity` integration yet.

## rc-client

- `ClientConfig` CLI, `assets`/`fallback` pack selection, `chunks::LocalWorld` (map_chunk/map_chunk_bulk decode), `game::GameState` (packets, prediction, break/place, chat, inventory, remote entities), `session` (integrated or remote connection on a Tokio thread), `menu`/`input`/`ui` state and draw lists, `app` (winit + wgpu + audio), `self_test::run`.
- Binary `rustcraft`.
- 40 unit + 2 asset + 1 integration test (`--self-test`). GUI rendering and input are not covered by automated visual tests.

## rc-parity-tests

- Cross-crate integration tests (`protocol_golden`, `server_client`, `world_nbt`, `entity_world`, `game_registry`, `render_audio`, `parity_report`) and criterion benchmarks (`benches/parity.rs`).
- 28 tests.
