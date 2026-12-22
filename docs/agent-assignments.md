# Agent Assignments and Workflow

## Rules for every agent

- Work inside your own git worktree and branch from `main`, for example `.worktrees/proto` on `feat/proto`.
- Own only the files listed for you. Do not edit root manifests, other crates, or `rc-core` unless the lead reassigns them. If a shared interface is missing, report it and add a minimal local abstraction.
- Use workspace dependencies from the root `Cargo.toml`. Add a crate-local dependency only when it is already present in `[workspace.dependencies]`; avoid new third-party crates unless justified.
- Reference material is in `reference/` in the main checkout (`D:/projects/rustcraft-189/reference`). Never copy Mojang code or assets into source.
- Run `cargo fmt -p <crate>` and `cargo test -p <crate>` before committing. Run `cargo clippy -p <crate> --all-targets` where practical.
- Commit source, tests, and crate docs only. Do not commit `Cargo.lock`, `target/`, `reference/`, or `run/`.
- Finish with a report: what works, what is partial, test results, and any interface the lead must wire up.

## Wave 1

| Agent | Branch | Owns | Goal |
| --- | --- | --- | --- |
| nbt | `feat/nbt` | `crates/rc-nbt` | Full NBT codec + Anvil `.mca` region read/write with tests |
| proto | `feat/proto` | `crates/rc-proto` | Protocol 47 framing, compression, encryption, typed packets, codecs |
| world | `feat/world` | `crates/rc-world` | Chunk storage, 1.8.9-style terrain/biomes/caves/structures, lighting, save/load |
| physics | `feat/physics` | `crates/rc-physics` | Exact 1.8.9 movement, collision, raycasting, block interactions |
| game | `feat/game` | `crates/rc-game` | Inventories, recipes, combat, enchantments, effects, redstone behaviours |
| render | `feat/render` | `crates/rc-render`, `crates/rc-resources` | wgpu chunk renderer, sky, UI primitives, resource pack loading |

## Wave 2

| Agent | Branch | Owns | Goal |
| --- | --- | --- | --- |
| entity | `feat/entity` | `crates/rc-entity` | Entities, mobs, AI, pathfinding, projectiles |
| audio | `feat/audio` | `crates/rc-audio` | Positional audio and music through rodio |
| server | `feat/server` | `crates/rc-server` | Integrated `GameServer` + Tokio protocol-47 dedicated server |
| client | `feat/client` | `crates/rc-client` | winit/wgpu client, menus, HUD, single-player, multiplayer |
| parity | `feat/parity` | `crates/rc-parity-tests` (new), docs | Cross-crate integration and parity tests, benchmarks |
| review | - | nothing (read-only) | Review every PR against contracts, safety, tests |
