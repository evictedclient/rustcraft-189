# Progress Log

Newest entries are at the top. Each entry records what changed and how it was checked.

## 2026-12-22

- Created the Cargo workspace, twelve crates, CI workflow, and persistent docs.
- `rc-core`: shared coordinates, block state, AABB clipping, game types, and embedded protocol-47 registries. Embedded registry loads 198 blocks, 336 items, 61 biomes, 218 recipe groups. `cargo test -p rc-core` passes 11 tests.
- Reference setup: official 1.8.9 client/server JARs downloaded and SHA-1 verified into git-ignored `reference/`; MCP stable 22-1.8.9 and SRG mappings downloaded; Vineflower 1.11.1 available; open protocol/registry data cached for local reference.
- Remaining: all other crates are scaffolds awaiting first-wave implementation.
