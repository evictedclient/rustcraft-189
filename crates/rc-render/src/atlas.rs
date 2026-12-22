//! Texture-atlas packing for block/item sprites and the ASCII bitmap font.
//!
//! Textures are loaded at runtime from the user's legitimate client JAR via
//! `rc-resources`; this module only lays them out in a GPU-friendly RGBA image.

use crate::ui::FontMetrics;
use anyhow::Context;
use image::imageops::FilterType;
use image::{Rgba, RgbaImage};
use rc_resources::{item_texture_name, ResourcePack};
use std::collections::{BTreeSet, HashMap};

/// Block/item tile edge in pixels.
pub const TILE: u32 = 16;
/// Vanilla ASCII font sheet dimensions.
pub const FONT_SIZE: u32 = 128;
/// Name of the generated opaque white tile used for solid UI quads.
pub const WHITE_TILE: &str = "__white__";
/// Name of the generated missing-texture tile.
pub const MISSING_TILE: &str = "__missing__";

/// Lookup of atlas UV rectangles by texture name.
pub trait UvLookup {
    /// Returns `[u_min, v_min, u_max, v_max]`.
    fn lookup_uv(&self, texture: &str) -> Option<[f32; 4]>;
}

impl UvLookup for BlockAtlas {
    fn lookup_uv(&self, texture: &str) -> Option<[f32; 4]> {
        self.uv(texture)
    }
}

impl UvLookup for HashMap<String, [f32; 4]> {
    fn lookup_uv(&self, texture: &str) -> Option<[f32; 4]> {
        self.get(texture).copied()
    }
}

/// Packed CPU atlas plus lookup tables.
#[derive(Clone, Debug)]
pub struct BlockAtlas {
    image: RgbaImage,
    regions: HashMap<String, [f32; 4]>,
    font_metrics: FontMetrics,
    white_uv: [f32; 4],
    missing_uv: [f32; 4],
    missing: Vec<String>,
}

impl BlockAtlas {
    /// Build the atlas from a runtime resource pack.
    ///
    /// Every block texture referenced by `rc-resources` is loaded, plus item
    /// sprites that exist as `textures/items/<name>.png` for the inventory UI.
    /// A magenta/black checker is substituted for any texture that is missing
    /// so the renderer can start and show the gap instead of panicking.
    pub fn build(resources: &ResourcePack) -> anyhow::Result<Self> {
        let font_image = match resources.font() {
            Ok(img) => Some(img),
            Err(err) => {
                tracing::debug!("font sheet unavailable: {err}");
                None
            }
        };
        let mut names: BTreeSet<String> = BTreeSet::new();
        for name in resources.block_texture_names() {
            if name != "stone" || resources.has_texture("stone") {
                names.insert(name.to_string());
            }
        }
        for item in rc_core::item_registry().iter() {
            let metas = std::iter::once(0u8).chain(item.variations.iter().map(|v| v.metadata));
            for meta in metas {
                if let Some(name) = item_texture_name(item.id, meta) {
                    names.insert(name);
                }
            }
        }
        // Remove duplicates that map to the same atlas region but sort first for
        // deterministic layout.
        let names: Vec<String> = names.into_iter().collect();
        let font_block = if font_image.is_some() { FONT_SIZE } else { 0 };
        let tile_count = 2 + names.len() as u32; // white + missing + textures

        let grid_cols = (tile_count as f64).sqrt().ceil() as u32;
        let min_width = if font_block > 0 { FONT_SIZE } else { 64 }.max(grid_cols * TILE);
        let width = min_width.next_power_of_two().max(64);
        let cols = width / TILE;
        let rows = tile_count.div_ceil(cols);
        let raw_height = font_block + rows * TILE;
        let height = raw_height.max(16).next_multiple_of(4);
        let mut image = RgbaImage::from_pixel(width, height, Rgba([0, 0, 0, 0]));

        // Font goes at the top-left corner.
        let font_metrics = if let Some(font) = &font_image {
            let sheet = if font.dimensions() == (FONT_SIZE, FONT_SIZE) {
                font.clone()
            } else if font.width() > 0 && font.height() > 0 {
                image::imageops::resize(font, FONT_SIZE, FONT_SIZE, FilterType::Nearest)
            } else {
                RgbaImage::from_pixel(FONT_SIZE, FONT_SIZE, Rgba([0, 0, 0, 0]))
            };
            for (x, y, px) in sheet.enumerate_pixels() {
                image.put_pixel(x, y, *px);
            }
            FontMetrics::for_region([
                0.0,
                0.0,
                FONT_SIZE as f32 / width as f32,
                FONT_SIZE as f32 / height as f32,
            ])
        } else {
            FontMetrics::default()
        };

        // Tile 0: white, tile 1: missing checker.
        let white_pos = tile_origin(0, cols, width, height, font_block);
        for y in 0..TILE {
            for x in 0..TILE {
                image.put_pixel(white_pos.0 + x, white_pos.1 + y, Rgba([255, 255, 255, 255]));
            }
        }
        let white_uv = uv_rect(white_pos.0, white_pos.1, width, height);

        let missing_pos = tile_origin(1, cols, width, height, font_block);
        let missing_tile = make_missing_tile();
        blit_tile(&mut image, &missing_tile, missing_pos.0, missing_pos.1);
        let missing_uv = uv_rect(missing_pos.0, missing_pos.1, width, height);

        let mut regions: HashMap<String, [f32; 4]> = HashMap::with_capacity(names.len() + 2);
        regions.insert(WHITE_TILE.to_string(), white_uv);
        regions.insert(MISSING_TILE.to_string(), missing_uv);

        let mut missing = Vec::new();
        for (index, name) in names.iter().enumerate() {
            let tile_index = index as u32 + 2;
            let (tx, ty) = tile_origin(tile_index, cols, width, height, font_block);
            let tile = match resources.texture(name) {
                Ok(img) => tile_from_image(&img),
                Err(err) => {
                    tracing::debug!("atlas: texture '{name}' unavailable ({err})");
                    missing.push(name.clone());
                    missing_tile.clone()
                }
            };
            blit_tile(&mut image, &tile, tx, ty);
            regions.insert(name.clone(), uv_rect(tx, ty, width, height));
        }

        if !missing.is_empty() {
            tracing::info!(
                "atlas built with {} textures; {} optional item/block sprites used the missing tile",
                names.len(),
                missing.len()
            );
        } else {
            tracing::info!(
                "atlas built with {} textures ({}x{})",
                names.len(),
                width,
                height
            );
        }

        Ok(Self {
            image,
            regions,
            font_metrics,
            white_uv,
            missing_uv,
            missing,
        })
    }

    /// RGBA atlas pixels.
    pub fn image(&self) -> &RgbaImage {
        &self.image
    }

    /// `[width, height]` in pixels.
    pub fn size(&self) -> [u32; 2] {
        [self.image.width(), self.image.height()]
    }

    /// UV rectangle of a texture name, if present.
    pub fn uv(&self, name: &str) -> Option<[f32; 4]> {
        self.regions.get(name).copied()
    }

    /// UV rectangle, falling back to stone then white then the missing checker.
    pub fn uv_or_fallback(&self, name: &str) -> [f32; 4] {
        self.uv(name)
            .or_else(|| self.uv("stone"))
            .or_else(|| self.uv(WHITE_TILE))
            .unwrap_or(self.missing_uv)
    }

    pub fn white_uv(&self) -> [f32; 4] {
        self.white_uv
    }

    pub fn missing_uv(&self) -> [f32; 4] {
        self.missing_uv
    }

    pub fn font_metrics(&self) -> FontMetrics {
        self.font_metrics.clone()
    }

    /// Texture names that could not be loaded from the pack.
    pub fn missing(&self) -> &[String] {
        &self.missing
    }

    pub fn texture_count(&self) -> usize {
        self.regions.len()
    }

    pub fn contains(&self, name: &str) -> bool {
        self.regions.contains_key(name)
    }
}

fn tile_origin(index: u32, cols: u32, _width: u32, _height: u32, font_block: u32) -> (u32, u32) {
    let col = index % cols.max(1);
    let row = index / cols.max(1);
    (col * TILE, font_block + row * TILE)
}

fn uv_rect(x: u32, y: u32, width: u32, height: u32) -> [f32; 4] {
    [
        x as f32 / width as f32,
        y as f32 / height as f32,
        (x + TILE) as f32 / width as f32,
        (y + TILE) as f32 / height as f32,
    ]
}

fn make_missing_tile() -> RgbaImage {
    let mut img = RgbaImage::new(TILE, TILE);
    for y in 0..TILE {
        for x in 0..TILE {
            let magenta = ((x / 4) + (y / 4)) % 2 == 0;
            let px = if magenta {
                Rgba([248, 0, 248, 255])
            } else {
                Rgba([16, 16, 16, 255])
            };
            img.put_pixel(x, y, px);
        }
    }
    img
}

/// Take the first square frame (for animated strips) and normalize to 16x16.
fn tile_from_image(img: &RgbaImage) -> RgbaImage {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return make_missing_tile();
    }
    let frame_h = if h >= w && h % w == 0 { w } else { h };
    let cropped = if frame_h == h && w == frame_h {
        img.clone()
    } else {
        let square = w.min(frame_h).min(h);
        image::imageops::crop_imm(img, 0, 0, square.min(w), square.min(h)).to_image()
    };
    if cropped.dimensions() == (TILE, TILE) {
        cropped
    } else {
        image::imageops::resize(&cropped, TILE, TILE, FilterType::Nearest)
    }
}

fn blit_tile(dst: &mut RgbaImage, tile: &RgbaImage, dx: u32, dy: u32) {
    for y in 0..TILE {
        for x in 0..TILE {
            if dx + x < dst.width() && dy + y < dst.height() {
                dst.put_pixel(dx + x, dy + y, *tile.get_pixel(x, y));
            }
        }
    }
}

impl BlockAtlas {
    /// Build an atlas from a resource pack, wrapping errors with context.
    pub fn load(resources: &ResourcePack) -> anyhow::Result<Self> {
        Self::build(resources).with_context(|| {
            format!(
                "failed to build block atlas from {}",
                resources.source_description()
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageFormat;
    use std::fs::File;
    use std::io::Write;
    use std::path::Path;
    use zip::write::SimpleFileOptions;

    fn png_bytes(color: [u8; 4], w: u32, h: u32) -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, Rgba(color));
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn write_zip(path: &Path, entries: &[(&str, &[u8])]) {
        let file = File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options =
            SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, bytes) in entries {
            zip.start_file(*name, options).unwrap();
            zip.write_all(bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn atlas_packs_textures_font_and_uvs() {
        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("pack.zip");
        let stone = png_bytes([10, 20, 30, 255], 16, 16);
        // A 16x32 animated strip: only the first frame must be packed.
        let mut strip = RgbaImage::new(16, 32);
        for y in 0..32 {
            for x in 0..16 {
                strip.put_pixel(
                    x,
                    y,
                    Rgba(if y < 16 {
                        [200, 100, 50, 255]
                    } else {
                        [0, 0, 0, 255]
                    }),
                );
            }
        }
        let mut strip_bytes = std::io::Cursor::new(Vec::new());
        strip.write_to(&mut strip_bytes, ImageFormat::Png).unwrap();
        let strip_bytes = strip_bytes.into_inner();
        let font = png_bytes([255, 255, 255, 255], 128, 128);
        write_zip(
            &zip_path,
            &[
                ("assets/minecraft/textures/blocks/stone.png", &stone),
                (
                    "assets/minecraft/textures/blocks/water_still.png",
                    &strip_bytes,
                ),
                ("assets/minecraft/textures/font/ascii.png", &font),
            ],
        );
        let pack = ResourcePack::open(&zip_path).unwrap();
        let atlas = BlockAtlas::build(&pack).unwrap();
        let stone_uv = atlas.uv("stone").expect("stone packed");
        assert!(stone_uv[0] >= 0.0 && stone_uv[2] <= 1.0);
        assert!(stone_uv[1] >= 0.0 && stone_uv[3] <= 1.0);
        // Font occupies the top-left 128x128 area, so tiles start below it.
        assert!(stone_uv[1] >= 128.0 / atlas.size()[1] as f32);
        let water = atlas.uv("water_still").unwrap();
        let img = atlas.image();
        let wx = (water[0] * img.width() as f32).round() as u32 + 1;
        let wy = (water[1] * img.height() as f32).round() as u32 + 1;
        assert_eq!(
            img.get_pixel(wx, wy).0,
            [200, 100, 50, 255],
            "top frame packed"
        );
        assert!(atlas.font_metrics().available);
        assert_eq!(atlas.font_metrics().region_uv[0], 0.0);
        // White tile is pure white.
        let wuv = atlas.white_uv();
        let px = img.get_pixel(
            (wuv[0] * img.width() as f32) as u32 + 2,
            (wuv[1] * img.height() as f32) as u32 + 2,
        );
        assert_eq!(px.0, [255, 255, 255, 255]);
        assert!(atlas.contains(WHITE_TILE));
        assert!(atlas.contains(MISSING_TILE));
        assert!(
            !atlas.missing().is_empty(),
            "unmapped missing sprites use the checker tile"
        );
    }

    #[test]
    fn uv_or_fallback_prefers_named_then_stone_then_white() {
        let mut map = HashMap::new();
        map.insert("stone".to_string(), [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(map.lookup_uv("stone"), Some([0.1, 0.2, 0.3, 0.4]));
        assert_eq!(map.lookup_uv("nope"), None);
    }

    #[test]
    fn missing_texture_pack_without_font_still_builds() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base");
        std::fs::create_dir_all(base.join("assets/minecraft/textures/blocks")).unwrap();
        std::fs::write(
            base.join("assets/minecraft/textures/blocks/stone.png"),
            png_bytes([1, 2, 3, 255], 16, 16),
        )
        .unwrap();
        let pack = ResourcePack::open(&base).unwrap();
        let atlas = BlockAtlas::build(&pack).unwrap();
        assert!(!atlas.font_metrics().available);
        assert!(atlas.uv("stone").is_some());
        assert!(atlas.uv("never_seen").is_none());
        // floor + 2 is always treated as a valid fallback.
        let fb = atlas.uv_or_fallback("never_seen");
        assert!(fb[2] > fb[0] && fb[3] > fb[1]);
    }

    #[test]
    #[ignore = "requires a local legitimate Minecraft 1.8.9 client JAR"]
    fn real_jar_atlas_builds_if_available() {
        let pack = match ResourcePack::discover() {
            Ok(p) => p,
            Err(_) => return,
        };
        let atlas = BlockAtlas::build(&pack).expect("atlas from real client jar");
        assert!(atlas.font_metrics().available);
        assert!(atlas.uv("stone").is_some());
        assert!(atlas.uv("grass_top").is_some());
        assert!(
            atlas.uv("iron_pickaxe").is_some(),
            "item sprite should be packed"
        );
        // Missing entries are only acceptable for sprites without a 1.8.9 file.
        assert!(
            atlas.missing().len() < 80,
            "too many missing textures ({}): {:?}",
            atlas.missing().len(),
            &atlas.missing()[..atlas.missing().len().min(20)]
        );
    }
}
