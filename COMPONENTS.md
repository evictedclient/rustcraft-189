# Components

This map tracks crate owners, public entry points, and integration state. Update it when an API that other crates depend on changes.

## rc-core (shared interfaces - lead owned)

- `coords.rs`: `BlockPos`, `ChunkPos`, floor division, protocol Position packing.
- `types.rs`: `BlockState`, `BlockAccess`, `GameMode`, `Difficulty`, `Direction`.
- `aabb.rs`: `Aabb`, `clip_axis`, `clip_move`, `clip_aabb`.
- `registry.rs`: embedded block/item/biome/recipe data and `registry()`.

## rc-nbt (persistence)

- Planned: `Tag`, `read_named`/`write_named`, gzip/zlib helpers, `AnvilRegion`.
- No other crate may parse NBT or region files directly.

## rc-world

- Planned: `Chunk`, `ChunkSection`, `World`, `WorldGen`, `WorldStorage`, lighting and tick queue.
- Implement `rc_core::BlockAccess` for `World`.

## rc-physics

- Planned: `MovementInput`, `MovementState`, `PlayerPhysics`, `tick_player`, `raycast`.
- Uses `rc_core::aabb::clip_move`; must not duplicate collision code.

## rc-proto

- Planned: `Connection`, `RawPacket`, typed packet enums for all states and directions, codecs, encryption helpers, session authentication helpers.
- Depends on `rc-nbt` for item NBT only.

## rc-entity

- Planned: `Entity`, `EntityKind`, `EntityManager`, `Pathfinder`, spawning, AI, projectiles.

## rc-game

- Planned: `ItemStack`, `Inventory`, `RecipeBook`, `Combat`, `Enchantment`, `StatusEffect`, `BlockBehavior`.
- Reads recipes through `rc_core::recipes_json()`.

## rc-resources

- Planned: `ResourcePack`, texture lookup, language lookup, sound lookup, asset source discovery.

## rc-render

- Planned: `Renderer` (device/surface/pipelines), chunk mesher, UI draw list, camera/frustum, sky/fog.

## rc-audio

- Planned: `AudioEngine` with positional sound and music.

## rc-server

- Planned: `GameServer` simulation and Tokio network transport; binary `rustcraft-server`.

## rc-client

- Planned: `App` event loop, screens, gameplay session, local server bridge, network client, HUD.
- Binary `rustcraft`.
