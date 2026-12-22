# Feature Parity Checklist

Legend: `[x]` implemented and checked by a test or observed run; `[~]` partial; `[ ]` not done. Evidence is named next to each entry. This file must stay truthful: do not mark an item `[x]` without a test or observed run.

## Core and data

- [x] Protocol 47 registries embedded (198 blocks, 336 items, 61 biomes, 218 recipe groups) - `rc-core` tests
- [x] Block state id + metadata packing - `rc-core` tests
- [x] Protocol Position pack/unpack with signed fields - `rc-core` tests
- [x] AABB clipping on Y/X/Z with world bounds - `rc-core` tests
- [~] Block properties beyond collision (shape, hardness, drops, harvest tools) - basic registry data only

## Source research and reference setup

- [x] Official client and server 1.8.9 JARs downloaded, SHA-1 verified, git-ignored - `docs/reference-setup.md`
- [x] MCP stable 22-1.8.9 and SRG mappings downloaded - `reference/mappings/`
- [x] Vineflower decompiler downloaded and local decompile attempted - `reference/tools/`
- [x] Protocol-47 and registry facts catalogued from open data - `crates/rc-core/data/`, `docs/reference/`
- [ ] Subsystem-by-subsystem class catalogue from decompiled sources

## Persistence

- [ ] NBT tags (all 13 types), modified UTF-8, gzip/zlib
- [ ] Anvil region read/write, sector allocation, location/timestamp tables
- [ ] `level.dat`, player data, map items
- [ ] Load an existing vanilla 1.8.9 world

## World

- [ ] Chunk storage, palette-free 1.8.9 sections, heightmap, biomes
- [ ] Java-compatible 64-bit LCG and noise generators
- [ ] Vanilla seeded overworld generation (terrain, biomes, caves, ores, trees)
- [ ] Nether and End generation
- [ ] Villages, strongholds, mineshafts, temples, dungeons, ravines
- [ ] Lighting (sky and block light) with vanilla propagation
- [ ] Fluid flow, scheduled ticks, random ticks, growth
- [ ] World streaming, loading and saving
- [ ] World border and spawn selection

## Physics

- [ ] 20 TPS player movement, gravity, drag, friction
- [ ] Collision, step-up, sneak edge clamp
- [ ] Sprinting, jumping, critical hits, knockback
- [ ] Water, lava, ladders, vines, cobwebs
- [ ] Creative flight and spectator movement
- [ ] Block raycasting and interactions

## Protocol 47

- [ ] VarInt/VarLong/String/Position/UUID/Slot/metadata codecs
- [ ] Framing, compression, AES-128/CFB8 encryption
- [ ] Handshake, status, legacy ping
- [ ] Login (offline and online-mode encryption/verification)
- [ ] All 75 clientbound and 27 serverbound play packets
- [ ] Keep-alive, timeouts, disconnect handling
- [ ] Microsoft account authentication and session join
- [ ] Verified connection to a vanilla 1.8.9 server
- [ ] Verified vanilla 1.8.9 client connection to `rustcraft-server`

## Gameplay

- [ ] Inventory, hotbar, crafting grid, furnace, chest, enchanting table
- [ ] All 1.8.9 crafting recipes
- [ ] Mining and placing blocks with tool tiers and drops
- [ ] Survival, Creative, Adventure, Spectator
- [ ] Combat, damage, armor, invulnerability frames, knockback
- [ ] Enchantments and anvil
- [ ] Potions, status effects, food and hunger
- [ ] Redstone, pistons, dispensers, hoppers, comparators
- [ ] Railways, boats, minecarts
- [ ] Villagers and trading
- [ ] Commands, achievements, statistics
- [ ] Nether portals and End portal

## Entities

- [ ] Entity tracker and metadata
- [ ] Passive mobs and spawning
- [ ] Hostile mobs and pathfinding
- [ ] AI goals (zombie, skeleton, creeper, spider and the rest)
- [ ] Items, XP orbs, arrows, fireballs, boats, minecarts
- [ ] Animations, damage, death and drops

## Client

- [ ] `winit` window and input
- [ ] `wgpu` pipeline, depth, resize, vsync
- [ ] Textured block rendering from legitimate assets
- [ ] Chunk meshing with ambient occlusion and smooth lighting
- [ ] Sky, sun, moon, stars, clouds, fog, weather
- [ ] Entities, particles, block outline, hand
- [ ] Frustum and occlusion culling
- [ ] Title, world select, server list, settings, pause, inventory screens
- [ ] HUD, chat, debug overlay (F3), pixel font
- [ ] Resource packs
- [ ] Sound and music

## Server

- [ ] Dedicated server CLI, config, console
- [ ] Integrated single-player server
- [ ] LAN discovery and broadcast
- [ ] Player sessions, movement validation, chunk streaming
- [ ] Server-side block edits, inventory, chat
- [ ] Mob spawning and simulation
- [ ] World saving, shutdown safety
- [ ] Online-mode authentication

## Performance and platforms

- [ ] Parallel chunk generation and meshing
- [ ] Benchmark suite vs. Java 1.8.9 (FPS, frame time, RAM, startup, chunk gen, tick)
- [ ] Windows, Linux and macOS builds
- [ ] Packaging and release workflow

## Verification

- [ ] Seed-for-seed terrain comparison with Vanilla
- [ ] Movement and combat numerical comparison with Vanilla
- [ ] Protocol packet capture comparison
- [ ] Visual screenshot comparison
- [ ] Redstone/tick consistency test
- [ ] Vanilla server and client interoperability
