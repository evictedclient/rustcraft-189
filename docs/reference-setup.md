# Reference Setup

All files described here live in `reference/`, which is git-ignored. They are for local behavioural comparison only and must never be committed, published, or bundled.

## 1. Official game JARs

Downloaded through Mojang's public version manifest:

1. Fetch `https://piston-meta.mojang.com/mc/game/version_manifest_v2.json`.
2. Find `"id": "1.8.9"` and fetch its version JSON.
3. Download the `downloads.client` and `downloads.server` URLs into `reference/`.
4. Check SHA-1 against the version JSON.

Expected 1.8.9 hashes:

| File | SHA-1 | Size |
| --- | --- | --- |
| `client-1.8.9.jar` | `3870888a6c3d349d3771a3e9d16c9bf5e076b908` | 8,461,484 bytes |
| `server-1.8.9.jar` | `b58b2ceb36e01bcd8dbf49c8fb66c55a9f0676cd` | 8,320,755 bytes |

The asset index for 1.8 is `f6ad102bcaa53b1a58358f16e376d548d44933ec`. Client textures and language files can be read directly from `client-1.8.9.jar`; sounds and some language data come from the indexed asset objects.

## 2. Mappings (MCP stable 22-1.8.9 / SRG)

Downloaded from the Forge Maven archive (the MCPBot exports are mirrored there):

- `https://maven.minecraftforge.net/de/oceanlabs/mcp/mcp_stable/22-1.8.9/mcp_stable-22-1.8.9.zip`
  - Provides `fields.csv`, `methods.csv`, `params.csv`.
- `https://maven.minecraftforge.net/de/oceanlabs/mcp/mcp/1.8.9/mcp-1.8.9-srg.zip`
  - Provides `joined.srg`, `joined.exc`, and patches.

Unpacked under `reference/mappings/stable` and `reference/mappings/srg`.

## 3. Decompiler

Vineflower 1.11.1 is downloaded to `reference/tools/vineflower.jar` from Maven Central. A basic decompile:

```bash
java -Xmx2G -jar reference/tools/vineflower.jar -dgs=1 -hdc=0 -rsy=1 \
  reference/server-1.8.9.jar reference/decompiled/server
```

Decompiled names are obfuscated unless remapped with MCP/SRG or cross-referenced with `fields.csv` / `methods.csv`. Use decompiled output only to confirm mechanics and constants. Write original Rust code.

## 4. Open protocol and registry data

Protocol-47 packet layouts and registry facts are cached from PrismarineJS/minecraft-data (MIT) under `reference/mc-data/`. The block, item, biome, and recipe JSON files are copied into `crates/rc-core/data/` with attribution. Packet layout remains reference-only; `rc-proto` implements its own codecs.

Additional references worth checking for wire details:

- wiki.vg protocol 47 archive: `https://c4k3.github.io/wiki.vg/Protocol.html` (archived revision 7368 for 1.8.9)
- Minecraft 1.8.9 packet reference: `https://realcrystalnight.github.io/mc-packet-reference/`

## 5. Asset loading at runtime

The client and resource crate locate textures in this order:

1. `RUSTCRAFT_CLIENT_JAR` (a path to `1.8.9.jar` or a compatible resource pack JAR).
2. A `1.8.9.jar` under a `.minecraft/versions/1.8.9` directory next to the user profile.
3. `reference/client-1.8.9.jar` relative to the repository (development only).

Sounds and full language files use `RUSTCRAFT_ASSETS_DIR` (a `.minecraft/assets` directory containing `indexes/1.8.json` and `objects/`). The client never downloads or redistributes Mojang assets.

## 6. Legal notes

- Keep every downloaded JAR, mapping file, decompiled class, and extracted asset out of Git.
- Do not copy Java source into Rust files. Read it, understand the rule, then write an original implementation with tests.
- Do not bundle assets in releases. Users load them from their own installation.
