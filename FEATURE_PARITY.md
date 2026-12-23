# Feature Parity Checklist

Legend: `[x]` implemented and checked by a test or observed run; `[~]` partial; `[ ]` not done. Evidence is named next to each entry. This file must stay truthful: do not mark an item `[x]` without a test or observed run. As of 2026-12-22 the workspace passes 465 tests with 5 ignored (GPU adapter, local reference assets, and a 65-second server session test that passes when run with `--ignored`), clippy and fmt are clean, and `rustcraft --self-test` passes.

## Core and data

- [x] Protocol 47 registries embedded (198 blocks, 336 items, 61 biomes, 218 recipe groups) - `rc-core` tests; `rc-parity-tests` report
- [x] Block state id + metadata packing - `rc-core` tests
- [x] Protocol Position pack/unpack with signed fields - `rc-core` tests
- [x] AABB clipping on Y/X/Z with world bounds - `rc-core` tests
- [~] Block properties beyond collision (shape, hardness, drops, harvest tools) - basic registry data and collision shapes only; no drop/harvest system

## Source research and reference setup

- [x] Official client and server 1.8.9 JARs downloaded, SHA-1 verified, git-ignored - `docs/reference-setup.md`
- [x] MCP stable 22-1.8.9 and SRG mappings downloaded - `reference/mappings/` (git-ignored)
- [x] Vineflower decompiler downloaded and local decompile produced - `reference/tools/`, `reference/decompiled/` (git-ignored)
- [x] Protocol-47 and registry facts catalogued from open data - `crates/rc-core/data/`, `crates/rc-proto/src/packets/`
- [~] Subsystem-by-subsystem class catalogue from decompiled sources - partial checks only (physics constants, biome/gen layers, messages, packets); no full catalogue

## Persistence

- [x] NBT tags (all 13 types), modified UTF-8, gzip/zlib - `rc-nbt` tests (28 passed + 1 ignored vanilla-data test)
- [x] Anvil region read/write, sector allocation, location/timestamp tables - `rc-nbt` tests; 661 real vanilla chunks round-tripped by the agent locally
- [~] `level.dat`, player data, map items - `level.dat` written by `rc-world`; player data and map items not implemented
- [~] Load an existing vanilla 1.8.9 world - vanilla-shaped region files and chunk NBT load in tests and agent round-tripped real region data; not tested against a full vanilla save in automated tests

## World

- [x] Chunk storage, palette-free 1.8.9 sections, heightmap, biomes - `rc-world` tests
- [x] Java-compatible 64-bit LCG and noise generators - `rc-world` tests
- [~] Vanilla seeded overworld generation (terrain, biomes, caves, ores, trees) - deterministic 1.8.9-style generation with tests; seed-for-seed parity with Java not verified
- [ ] Nether and End generation
- [ ] Villages, strongholds, mineshafts, temples, dungeons, ravines
- [x] Lighting (sky and block light) with propagation and incremental relight - `rc-world` tests
- [~] Fluid flow, scheduled ticks, random ticks, growth - fluid flow and tick scheduler tested; random ticks and growth not implemented
- [x] World streaming, loading and saving - `rc-world` tests; server save/reopen test
- [ ] World border and spawn selection - spawn point exists; world border not implemented

## Physics

- [x] 20 TPS player movement, gravity, drag, friction - `rc-physics` tests; numerical tests for vanilla formulas
- [x] Collision, step-up, sneak edge clamp - `rc-physics` tests
- [~] Sprinting, jumping, critical hits, knockback - sprint/jump/knockback tested; critical hits not implemented
- [x] Water, lava, ladders, cobwebs - `rc-physics` tests (vines not separately tested)
- [~] Creative flight and spectator movement - flight branch implemented; no dedicated flight test
- [x] Block raycasting and interactions - `rc-physics` tests

## Protocol 47

- [x] VarInt/VarLong/String/Position/UUID/Slot/metadata codecs - `rc-proto` tests
- [x] Framing, compression, AES-128/CFB8 encryption - `rc-proto` tests
- [x] Handshake, status, legacy ping - `rc-proto` tests; `rc-server` status test; `rustcraft-server` answered a raw status ping in agent check
- [~] Login (offline and online-mode encryption/verification) - offline login tested end to end; online-mode encryption/auth code path exists, live Mojang verification unverified
- [x] All 112 protocol-47 packets generated with codecs - `rc-proto` `packets_wire` tests (play: 74 clientbound ids 0x00-0x49, 26 serverbound 0x00-0x19)
- [x] Keep-alive, timeouts, disconnect handling - `rc-server` tests
- [ ] Microsoft account authentication and session join - client online-mode login not implemented
- [ ] Verified connection to a vanilla 1.8.9 server
- [ ] Verified vanilla 1.8.9 client connection to `rustcraft-server`

## Gameplay

- [~] Inventory, hotbar, crafting grid, furnace, chest, enchanting table - `rc-game` logic and click tests; client has hotbar only, no container screens; server inventory handling is minimal
- [x] All 1.8.9 crafting recipes from loaded data (1031 recipes in 218 groups) - `rc-game` tests; parity report
- [~] Mining and placing blocks with tool tiers and drops - server reach/time/placement and broadcast tested, including rejection of survival placement with an empty server-side hotbar; drops and tool tiers not on server
- [~] Survival, Creative, Adventure, Spectator - modes, abilities and creative/survival break rules tested; spectator behaviour partial
- [~] Combat, damage, armor, invulnerability frames, knockback - `rc-entity` and `rc-game` logic tests; server PvP not implemented
- [x] Enchantments and anvil logic - `rc-game` tests (logic only, no UI)
- [x] Potions, status effects, food and hunger logic - `rc-game` tests (no server hunger simulation)
- [ ] Redstone, pistons, dispensers, hoppers, comparators
- [~] Railways, boats, minecarts - `rc-entity` boat/minecart motion tests; rails and world integration missing
- [ ] Villagers and trading
- [~] Commands, achievements, statistics - server chat commands `/seed /list /time /gamemode /tp /help` (admin commands limited to creative/spectator, tested); achievements and statistics missing
- [ ] Nether portals and End portal

## Entities

- [~] Entity tracker and metadata - `rc-entity` manager/metadata tests; client tracks basic spawn/move/destroy; server does not stream entities yet
- [ ] Passive mobs and spawning - mob kinds and wander/panic behaviour exist in `rc-entity`; no world spawning
- [~] Hostile mobs and pathfinding - zombie/skeleton/creeper/slime/bat logic and bounded A* exist; A* not wired into mob ticks; server has no mobs
- [~] AI goals (zombie, skeleton, creeper, spider and the rest) - direct steering for a few mobs only; spiders and most others missing
- [x] Items, XP orbs, arrows, fireballs, boats, minecarts - `rc-entity` tests; some projectile entity hits not implemented
- [~] Animations, damage, death and drops - damage/death/XP drops tested in `rc-entity`; client draws line boxes, no models or animations

## Client

- [~] `winit` window and input - code compiles and a short smoke launch reached renderer initialization; no interactive input test or screenshot
- [x] `wgpu` pipeline, depth, resize, vsync - `rc-render` tests + ignored offscreen `headless_gpu_frame_smoke` passed on the agent's GPU
- [x] Textured block rendering from legitimate assets - atlas built from real `client-1.8.9.jar` (457 textures, ignored test passed); chunk pipeline covered by offscreen GPU smoke test; full client frame not visually inspected
- [x] Chunk meshing with ambient occlusion and smooth lighting - `rc-render` and `rc-parity-tests` mesher tests
- [~] Sky, sun, moon, stars, clouds, fog, weather - gradient sky with sun glow and fog; no sun/moon objects, stars, clouds or weather
- [~] Entities, particles, block outline, hand - block outline and entity line boxes; no models, particles or hand
- [~] Frustum and occlusion culling - camera frustum in `rc-render::scene`; no occlusion culling
- [~] Title, world select, server list, settings, pause, inventory screens - title, multiplayer address, connecting, disconnected, pause and chat screens; no world select, server list, settings or inventory screens
- [~] HUD, chat, debug overlay (F3), pixel font - draw-list builders and state tests; pixel font from assets and built-in fallback; runtime visuals unverified
- [x] Resource packs - `rc-resources` tests including real JAR; pack directory/JAR/asset-index loading
- [~] Sound and music - `rc-audio` unit tests + 3 real-asset tests decode real OGG data; real sound-device playback unverified; client queues sounds in self-test

## Server

- [~] Dedicated server CLI, config, console - `rustcraft-server` CLI flags and `--help` work; no interactive console
- [x] Integrated single-player server - `rustcraft --self-test` and client integration test
- [ ] LAN discovery and broadcast
- [x] Player sessions, movement validation, chunk streaming - `rc-server` integration tests (including a 65-second session and disconnect cleanup); client self-test
- [~] Server-side block edits, inventory, chat - block dig/place/chat tested; survival placement validates the server-side held slot and rejects creative-slot injection; inventory transactions partial
- [ ] Mob spawning and simulation
- [x] World saving, shutdown safety - persistence and restart tests in `rc-server`; self-test save
- [~] Online-mode authentication - encryption request/auth code exists; not verified against live Mojang sessions

## Performance and platforms

- [~] Parallel chunk generation and meshing - parallel generation tested in `rc-world`; client meshing not on a worker pool
- [~] Benchmark suite - criterion benches for chunk generation, lighting, meshing, physics tick, NBT and chunk packet codec compiled and ran; no comparison against Java 1.8.9 yet
- [x] Windows, Linux and macOS release builds - CI run 51203299896 built release `rustcraft` and `rustcraft-server` and uploaded artifacts on ubuntu-latest, windows-latest and macos-latest
- [ ] Packaging and release workflow

## Verification

- [ ] Seed-for-seed terrain comparison with Vanilla
- [~] Movement and combat numerical comparison with Vanilla - unit tests use vanilla formulas and decompiled constants; no live side-by-side capture
- [~] Protocol packet capture comparison - golden wire-vector tests from open protocol data; no packet capture from the official client/server
- [ ] Visual screenshot comparison
- [ ] Redstone/tick consistency test
- [ ] Vanilla server and client interoperability
