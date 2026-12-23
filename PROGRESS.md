# Progress Log

Newest entries are at the top. Each entry records what changed and how it was checked.

## 2026-12-22

### Wave 2: entities, audio, server, GPU, client, parity (merged to `main`)

- `rc-entity` (56 tests): 63 1.8.9 entity kinds and network ids, entity manager, metadata, item/XP/arrow/projectile/TNT/falling-block/boat/minecart simulation, creeper/skeleton/melee mob behaviour, hurt/knockback/death/XP drops, bounded A* pathfinder (not yet wired into mob ticking). Uses its own strict-touch clipping because `rc-core::aabb::clip_axis` counts touching ground faces as horizontal blockers for entity-sized boxes. Partial-shape collision, NBT persistence, villagers/breeding/taming and charged creepers are not done.
- `rc-audio` (32 unit tests + 3 real-asset tests): 246 1.8.9 sound event names, sound categories, positional attenuation, music ticker with vanilla delays, rodio playback with graceful headless no-op, OGG/WAV decoding, real JAR/assets checks. Real device playback and stereo HRTF were not tested (no device in the agent environment).
- `rc-server` (5 unit + 9 integration + 1 doc test): dedicated `rustcraft-server` binary and `IntegratedServer` loopback server; protocol-47 status/legacy ping, offline login, optional online-mode encryption/auth code path, chunk streaming, 20 TPS loop, movement validation and corrections, block dig/place broadcast, chat and `/seed /list /time /gamemode /tp /help`, world persistence, automated save/reopen tests. Not implemented: item drops, mobs, inventory transaction logic, PvP, player-data files, `MapChunkBulk`. Uses a custom split `Wire` in `rc-server` because `rc-proto::Connection` is not safe for concurrent read and write from one task.
- `rc-render` wgpu backend (32 tests + 2 ignored GPU/real-JAR tests): `WindowGpu` and `GpuRenderer` for wgpu 0.19 with chunk opaque/cutout/translucent pipelines, sky gradient, fog, outline/entity line boxes, UI pass with scissor clipping, depth buffer and resize. A headless offscreen GPU smoke test passed on the agent machine with a real adapter; no window event loop or visual output was inspected.
- `rc-client` (40 unit + 2 asset + 1 integration self-test): native `rustcraft` binary with clap CLI, winit 0.29 window, wgpu rendering, protocol-47 session thread, integrated single-player or remote join, local world/chunk decode, player prediction and reconciliation, break/place, hotbar, chat, F3 overlay, menus, resources with built-in fallback pack, audio. `rustcraft --self-test`: PASS (25 chunks, 453 ticks, 2.47 blocks walked, 0 corrections, break/place confirmed, chat echo, world saved). A 10-second GUI smoke launch reached renderer and audio initialization with the real 1.8.9 JAR; no clicks, keys or screenshots were tested.
- `rc-parity-tests` (28 tests, criterion benches): cross-crate tests for protocol golden vectors, server/client round trips, world+NBT, entity+world+physics, game registries, render/audio. Benchmarks compiled and ran in quick mode (chunk generation ~6.5 ms, lighting ~2.0 ms, meshing ~7.3 ms, physics tick ~0.43 µs, NBT encode/decode ~2.3/6.0 µs, chunk packet encode/decode ~3.4/6.9 µs on this machine; not a comparison with Java).

### Wave 1: persistence, protocol, world, physics, game, render (merged to `main`)

- `rc-nbt` (28 tests + 1 ignored): all NBT tag types, modified UTF-8, gzip/zlib, Anvil region read/write, sector allocation. Agent also round-tripped 661 chunks from real vanilla server region data locally (reference files are git-ignored).
- `rc-proto` (46 tests): all 112 protocol-47 packets generated from MIT-licensed `minecraft-data` by `tools/gen_packets.py`, framing, compression, CFB8/RSA/Mojang SHA-1 helpers, async connection with encryption and state transitions, legacy `0xFE` ping handling. Slots keep raw network-NBT bytes, so `rc-proto` does not depend on `rc-nbt`.
- `rc-world` (70 tests): chunk sections, nibble arrays, heightmaps, biomes, Java LCG and noise, deterministic 1.8.9-style terrain with caves/ores/vegetation, biome layers, sky/block lighting with incremental relight, fluid flow, scheduled ticks, Anvil world storage and save/reopen. Seed-for-seed Java parity and Nether/End/large structures are not verified or missing.
- `rc-physics` (50 tests): 1.8.9 movement constants and order, gravity/drag, jump and sprint, step-up, sneak edge protection, water/lava/ladders/cobwebs, flying branch, collision, raycasting, placement rules, knockback. Constants checked against the decompiled 1.8.9 server.
- `rc-game` (42 tests): item stacks, inventories and click logic, all 1031 loaded recipes (818 shaped, 213 shapeless), furnace/smelting, enchantment table and anvil logic, 23 potions and status effects, attributes, food/hunger.
- `rc-resources` + `rc-render` CPU layer (6 + real assets): resource-pack/JAR reading, 457 atlas textures from the real 1.8.9 JAR, block mappings, sound definitions, chunk mesher with AO/light, camera/frustum, UI draw list, bitmap font.

### Post-audit fixes (2026-12-22)

- `rc-server`: the 60-second connection timeout wrapped the whole connection, including Play state, so every session died at 60 seconds and the player was left behind as a ghost (blocking reconnects with the same name). Timeouts now cover only the handshake (30 s) and login (60 s); Play state is governed by keep-alives. A `PlayGuard` removes the player on every exit path, including task cancellation. Verified with a new ignored 65-second test (`long_play_session_outlives_login_timeout_and_cleans_up`) that passed locally.
- `rc-proto`: NBT skipping depth limit reduced from 512 to 64 to match `rc-nbt`; the recursive skipper no longer overflows the 2 MiB test stack on macOS with 600-deep nested NBT.
- `rc-server`: block placement outside creative mode now validates the client's held item against the server-side hotbar slot; `SetCreativeSlot` is ignored for non-creative players; admin commands (`/time`, `/gamemode`, `/tp`) require creative or spectator mode. Covered by two new integration tests.
- CI: added `libasound2-dev` and `pkg-config` installation for Ubuntu (needed by `alsa-sys` from rodio); the test step now runs `--lib --bins --tests` because `cargo test --all-targets` tried to execute the criterion bench with `--test-threads`, and a separate step compiles the benches.
- Docs: fixed the ignored-test note and labelled the GUI smoke launch as agent-reported.

### Verification after merge

- `cargo test --workspace`: 465 passed, 0 failed, 5 ignored (ignored: GPU/real-asset tests and the 65-second server session test, which passed when run with `--ignored`).
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `cargo fmt --all -- --check`: clean (after formatting `rc-core` and other crates).
- `rustcraft --self-test`: PASS.
- Fixed a flaky server integration test that read only 10 packets while chunk streaming could deliver more before the awaited `PlayerInfo`; packet limits raised to 200 and reran `rc-server` tests 3 times green.
- Earlier GitHub Actions runs failed on formatting, the missing Ubuntu ALSA headers, the macOS stack overflow and the bench target under `cargo test --all-targets`. All four causes are fixed. **GitHub Actions run 51203299896 passed on `ubuntu-latest`, `windows-latest` and `macos-latest` for commit `811605b`**: format, clippy, tests, benchmark compile check, release builds of both binaries and artifact upload.

## Earlier (2026-12-21 / setup)

- Created the Cargo workspace, twelve crates, CI workflow, and persistent docs.
- `rc-core`: coordinates, block state, AABB clipping, game types, embedded registries (198 blocks, 336 items, 61 biomes, 218 recipe groups).
- Reference setup: official 1.8.9 client/server JARs downloaded and SHA-1 verified into git-ignored `reference/`; MCP stable 22-1.8.9 and SRG mappings; Vineflower; open protocol data cached locally.
