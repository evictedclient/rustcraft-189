//! Built-in procedural resource pack used when no Minecraft 1.8.9 client JAR
//! or resource pack is installed.
//!
//! The pack contains no Mojang assets: every texture is generated from a
//! deterministic colour pattern and the font is a small original 5x7 bitmap
//! font for ASCII. It is written once to a temporary directory and loaded
//! through the normal [`rc_resources::ResourcePack`] path, so the rest of the
//! client does not need a separate code path.

use anyhow::{Context, Result};
use image::{Rgba, RgbaImage};
use rc_resources::ResourcePack;
use std::fs;
use std::path::{Path, PathBuf};

const PACK_VERSION: &str = "v2";

/// Directory that holds the generated fallback resource pack.
pub fn fallback_pack_dir() -> PathBuf {
    std::env::temp_dir().join(format!("rustcraft-189-fallback-pack-{PACK_VERSION}"))
}

/// Open (creating on first use) the built-in fallback resource pack.
pub fn fallback_resource_pack() -> Result<ResourcePack> {
    let dir = fallback_pack_dir();
    let marker = dir.join(".complete");
    if !marker.is_file() {
        write_pack(&dir).context("failed to create the built-in fallback resource pack")?;
        fs::write(&marker, b"ok")?;
    }
    ResourcePack::open(&dir).context("failed to open the built-in fallback resource pack")
}

fn write_pack(dir: &Path) -> Result<()> {
    let blocks_dir = dir.join("assets/minecraft/textures/blocks");
    let font_dir = dir.join("assets/minecraft/textures/font");
    fs::create_dir_all(&blocks_dir)?;
    fs::create_dir_all(&font_dir)?;

    for name in rc_resources::BLOCK_TEXTURE_NAMES {
        let img = block_tile(name);
        img.save(blocks_dir.join(format!("{name}.png")))?;
    }
    font_sheet().save(font_dir.join("ascii.png"))?;
    Ok(())
}

/// Stable colour palette for well-known block textures; everything else uses a
/// hash-derived colour so every tile is distinguishable.
fn palette(name: &str) -> Option<[u8; 3]> {
    let base = name.split('_').next().unwrap_or(name);
    Some(match base {
        "grass" => {
            if name.ends_with("side") {
                [122, 92, 58]
            } else {
                [96, 158, 66]
            }
        }
        "dirt" => [134, 96, 67],
        "stone" | "cobblestone" | "stonebrick" | "furnace" => {
            if name == "cobblestone" || name == "furnace" {
                [112, 112, 112]
            } else {
                [128, 128, 128]
            }
        }
        "sand" => [219, 207, 163],
        "gravel" => [136, 126, 126],
        "bedrock" => [64, 64, 64],
        "water" | "flowing_water" => [54, 96, 210],
        "lava" | "flowing_lava" => [220, 110, 24],
        "log" | "planks" => {
            if name.starts_with("planks") {
                [168, 133, 84]
            } else {
                [104, 82, 50]
            }
        }
        "leaves" => [58, 128, 44],
        "brick" => [150, 74, 60],
        "glass" => [200, 225, 240],
        "snow" | "snow_layer" | "wool" => [240, 244, 248],
        "ice" | "packed_ice" => [150, 190, 245],
        "double_plant" | "tallgrass" | "vine" | "waterlily" => [70, 140, 50],
        "coal" | "diamond" | "gold" | "iron" | "lapis" | "emerald" | "redstone" => [120, 120, 120],
        "oak" | "birch" | "jungle" | "spruce" | "acacia" | "dark_oak" => [150, 120, 78],
        _ => return None,
    })
}

fn hash_color(name: &str) -> [u8; 3] {
    let mut h: u32 = 2166136261;
    for b in name.bytes() {
        h ^= b as u32;
        h = h.wrapping_mul(16777619);
    }
    let r = 70 + (h & 0x7f) as u8;
    let g = 70 + ((h >> 8) & 0x7f) as u8;
    let b = 70 + ((h >> 16) & 0x7f) as u8;
    [r, g, b]
}

/// 16x16 procedural tile with a little per-pixel noise.
pub fn block_tile(name: &str) -> RgbaImage {
    let base = palette(name).unwrap_or_else(|| hash_color(name));
    let mut img = RgbaImage::new(16, 16);
    let seed = hash_color(name)[0] as u32 ^ (name.len() as u32) << 8;
    let grass_side = name == "grass_side";
    for y in 0..16u32 {
        for x in 0..16u32 {
            let n = ((x * 31 + y * 17 + seed) % 13) as i16 - 6;
            let mut rgb = [
                (base[0] as i16 + n).clamp(0, 255) as u8,
                (base[1] as i16 + n * 2).clamp(0, 255) as u8,
                (base[2] as i16 + n / 2).clamp(0, 255) as u8,
            ];
            if grass_side && y < 4 {
                rgb = [
                    (96i16 + n).clamp(0, 255) as u8,
                    (158i16 + n).clamp(0, 255) as u8,
                    (66i16 + n).clamp(0, 255) as u8,
                ];
            }
            let alpha = if name == "glass" || name == "water" || name == "flowing_water" {
                if (x + y) % 5 == 0 || x == 0 || y == 0 {
                    200
                } else {
                    140
                }
            } else {
                255
            };
            img.put_pixel(x, y, Rgba([rgb[0], rgb[1], rgb[2], alpha]));
        }
    }
    img
}

/// 128x128 ASCII font sheet in the vanilla 16x16 grid of 8x8 cells.
pub fn font_sheet() -> RgbaImage {
    let mut img = RgbaImage::new(128, 128);
    for code in 32u8..=126 {
        let rows = glyph_rows(code as char);
        let cx = (code as u32 % 16) * 8;
        let cy = (code as u32 / 16) * 8;
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..5u32 {
                if bits & (1 << (4 - col)) != 0 {
                    let px = cx + 1 + col;
                    let py = cy + 1 + row as u32;
                    if px < 128 && py < 128 {
                        img.put_pixel(px, py, Rgba([255, 255, 255, 255]));
                    }
                }
            }
        }
    }
    img
}

/// Original 5x7 bitmap glyphs for the printable ASCII range. Lowercase letters
/// reuse the uppercase shapes.
fn glyph_rows(ch: char) -> [u8; 7] {
    let up = ch.to_ascii_uppercase();
    match up {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x15, 0x0A],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0x08],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        ';' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x04, 0x08],
        '!' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
        '?' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '\\' => [0x10, 0x08, 0x08, 0x04, 0x02, 0x02, 0x01],
        '\'' => [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
        '"' => [0x0A, 0x0A, 0x0A, 0x00, 0x00, 0x00, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        '<' => [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
        '>' => [0x08, 0x04, 0x02, 0x01, 0x02, 0x04, 0x08],
        '#' => [0x0A, 0x1F, 0x0A, 0x0A, 0x1F, 0x0A, 0x00],
        '%' => [0x19, 0x1A, 0x02, 0x04, 0x08, 0x0B, 0x13],
        '*' => [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00],
        '@' => [0x0E, 0x11, 0x17, 0x15, 0x17, 0x10, 0x0E],
        '&' => [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '~' => [0x00, 0x00, 0x08, 0x15, 0x02, 0x00, 0x00],
        '^' => [0x04, 0x0A, 0x11, 0x00, 0x00, 0x00, 0x00],
        '$' => [0x04, 0x0F, 0x14, 0x0E, 0x05, 0x1E, 0x04],
        _ => [0; 7],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_tiles_and_font_are_generated() {
        let stone = block_tile("stone");
        let grass = block_tile("grass_top");
        assert_eq!(stone.dimensions(), (16, 16));
        assert_ne!(stone.get_pixel(0, 0), grass.get_pixel(0, 0));
        let font = font_sheet();
        assert_eq!(font.dimensions(), (128, 128));
        // 'A' is code 65: cell column 1, row 4; some pixels must be opaque.
        let opaque = (0..8u32)
            .flat_map(|y| (0..8u32).map(move |x| (x, y)))
            .filter(|&(x, y)| font.get_pixel(8 + x, 32 + y)[3] > 0)
            .count();
        assert!(opaque > 8, "glyph A should have pixels, got {opaque}");
    }

    #[test]
    fn fallback_pack_opens_and_has_textures() {
        let pack = fallback_resource_pack().unwrap();
        assert!(pack.has_texture("stone"));
        assert!(pack.font().is_ok());
        assert!(pack.source_description().contains("fallback-pack"));
    }
}
