//! Resource loading for a legitimate Minecraft Java Edition 1.8.9 install.
//!
//! Nothing in this crate contains or downloads Mojang assets. Textures, fonts,
//! language files and sound definitions are read from the user's client JAR,
//! an enabled resource pack, and the official asset index directory.

pub mod blocks;
pub mod sound;

pub use blocks::{
    block_texture_set, item_texture_name, BlockRenderKind, BlockTextureSet, BLOCK_TEXTURE_NAMES,
};
use image::RgbaImage;
use std::collections::HashMap;
use std::env;
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use zip::ZipArchive;

pub use sound::SoundDef;

/// Environment variable holding the path to a legitimate 1.8.9 client JAR
/// (or a compatible resource pack archive/directory).
pub const CLIENT_JAR_ENV: &str = "RUSTCRAFT_CLIENT_JAR";
/// Environment variable holding the `.minecraft/assets` directory.
pub const ASSETS_DIR_ENV: &str = "RUSTCRAFT_ASSETS_DIR";
/// Optional overlay resource pack(s), separated by the platform path separator.
pub const RESOURCE_PACKS_ENV: &str = "RUSTCRAFT_RESOURCE_PACKS";

#[derive(Debug, thiserror::Error)]
pub enum ResourceError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("archive error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("image decode error: {0}")]
    Image(#[from] image::ImageError),
    #[error(
        "no Minecraft 1.8.9 client JAR was found. Set RUSTCRAFT_CLIENT_JAR to your own \
         1.8.9.jar (for example .minecraft/versions/1.8.9/1.8.9.jar) or RUSTCRAFT_RESOURCE_PACKS"
    )]
    NoClientJar,
    #[error("resource not found: {0}")]
    NotFound(String),
    #[error(
        "sounds are unavailable: set RUSTCRAFT_ASSETS_DIR to your .minecraft/assets directory"
    )]
    NoAssets,
    #[error("asset index error: {0}")]
    Asset(String),
    #[error("invalid sound definition: {0}")]
    BadSound(String),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, ResourceError>;

/// One resource layer: a directory or a zip/jar archive.
#[derive(Debug)]
enum Layer {
    Directory(PathBuf),
    Archive {
        path: PathBuf,
        archive: Mutex<ZipArchive<File>>,
    },
}

impl Layer {
    fn open(path: &Path) -> Result<Self> {
        if path.is_dir() {
            return Ok(Layer::Directory(path.to_path_buf()));
        }
        let file = File::open(path).map_err(|e| {
            ResourceError::Io(std::io::Error::new(
                e.kind(),
                format!("cannot open resource pack {}: {e}", path.display()),
            ))
        })?;
        match ZipArchive::new(file) {
            Ok(archive) => Ok(Layer::Archive {
                path: path.to_path_buf(),
                archive: Mutex::new(archive),
            }),
            Err(zip_err) => Err(ResourceError::Io(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!(
                    "resource pack {} is neither a directory nor a readable JAR/ZIP: {zip_err}",
                    path.display()
                ),
            ))),
        }
    }

    fn path_desc(&self) -> String {
        match self {
            Layer::Directory(p) => p.display().to_string(),
            Layer::Archive { path, .. } => path.display().to_string(),
        }
    }

    fn read(&self, resource_path: &str) -> Option<Vec<u8>> {
        match self {
            Layer::Directory(root) => std::fs::read(root.join(resource_path)).ok(),
            Layer::Archive { archive, .. } => {
                let mut guard = archive.lock().unwrap_or_else(|e| e.into_inner());
                let mut file = guard.by_name(resource_path).ok()?;
                let mut bytes = Vec::with_capacity(file.size() as usize);
                file.read_to_end(&mut bytes).ok()?;
                Some(bytes)
            }
        }
    }
}

/// Official `.minecraft/assets` store addressed through `indexes/1.8.json`.
#[derive(Debug)]
pub struct AssetsDir {
    root: PathBuf,
    objects: HashMap<String, String>,
}

impl AssetsDir {
    pub fn open(root: impl AsRef<Path>) -> Result<Self> {
        let root = root.as_ref().to_path_buf();
        let index_path = root.join("indexes").join("1.8.json");
        let bytes = std::fs::read(&index_path).map_err(|e| {
            ResourceError::Asset(format!("cannot read {}: {e}", index_path.display()))
        })?;
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        let map = value
            .get("objects")
            .and_then(|v| v.as_object())
            .ok_or_else(|| ResourceError::Asset("asset index has no objects map".into()))?;
        let mut objects = HashMap::with_capacity(map.len());
        for (name, obj) in map {
            if let Some(hash) = obj.get("hash").and_then(|v| v.as_str()) {
                objects.insert(name.clone(), hash.to_string());
            }
        }
        Ok(Self { root, objects })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    pub fn object_path(&self, asset_name: &str) -> Option<PathBuf> {
        let hash = self.objects.get(asset_name)?;
        if hash.len() < 2 {
            return None;
        }
        Some(self.root.join("objects").join(&hash[..2]).join(hash))
    }

    pub fn read(&self, asset_name: &str) -> Result<Vec<u8>> {
        let path = self
            .object_path(asset_name)
            .ok_or_else(|| ResourceError::Asset(format!("asset not in index: {asset_name}")))?;
        let bytes = std::fs::read(&path).map_err(|e| {
            ResourceError::Asset(format!("cannot read asset object {}: {e}", path.display()))
        })?;
        Ok(bytes)
    }
}

/// Layered access to textures, language strings, fonts and sounds.
#[derive(Debug)]
pub struct ResourcePack {
    /// Highest precedence first. `sources[i]` describes `layers[i]`.
    layers: Vec<Arc<Layer>>,
    sources: Vec<PathBuf>,
    assets: Option<Arc<AssetsDir>>,
    texture_cache: Mutex<HashMap<String, RgbaImage>>,
    lang_cache: Mutex<Option<HashMap<String, String>>>,
    sounds_cache: Mutex<Option<serde_json::Value>>,
}

impl ResourcePack {
    /// Open a client JAR, resource pack zip, or directory pack as the base layer.
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let layer = Arc::new(Layer::open(path)?);
        Ok(Self {
            layers: vec![layer],
            sources: vec![path.to_path_buf()],
            assets: None,
            texture_cache: Mutex::new(HashMap::new()),
            lang_cache: Mutex::new(None),
            sounds_cache: Mutex::new(None),
        })
    }

    /// Locate a legitimate installation automatically.
    ///
    /// Search order: `RUSTCRAFT_CLIENT_JAR`, then `~/.minecraft/versions/1.8.9/1.8.9.jar`,
    /// then a `reference/client-1.8.9.jar` development copy next to the executable,
    /// workspace, or manifest directory. `RUSTCRAFT_RESOURCE_PACKS` overlays are
    /// applied on top in the listed order.
    pub fn discover() -> Result<Self> {
        let base = if let Some(explicit) = env::var_os(CLIENT_JAR_ENV) {
            let p = PathBuf::from(explicit);
            if !p.exists() {
                return Err(ResourceError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("{CLIENT_JAR_ENV} points to a missing path: {}", p.display()),
                )));
            }
            p
        } else {
            candidate_client_jars()
                .into_iter()
                .find(|p| p.is_file())
                .ok_or(ResourceError::NoClientJar)?
        };

        let mut pack = Self::open(base)?;

        if let Some(list) = env::var_os(RESOURCE_PACKS_ENV) {
            for overlay in env::split_paths(&list) {
                if overlay.as_os_str().is_empty() {
                    continue;
                }
                pack = pack.with_overlay(overlay)?;
            }
        }

        if let Some(assets) = env::var_os(ASSETS_DIR_ENV) {
            pack = pack.with_assets_dir(PathBuf::from(assets))?;
        } else if let Some(default_assets) = candidate_assets_dirs()
            .into_iter()
            .find(|p| p.join("indexes").join("1.8.json").is_file())
        {
            if let Ok(assets) = AssetsDir::open(default_assets) {
                pack.assets = Some(Arc::new(assets));
            }
        }

        Ok(pack)
    }

    /// Add a higher-precedence overlay pack (directory, zip or JAR).
    pub fn with_overlay(mut self, path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let layer = Arc::new(Layer::open(path)?);
        self.layers.insert(0, layer);
        self.sources.insert(0, path.to_path_buf());
        self.texture_cache = Mutex::new(HashMap::new());
        self.lang_cache = Mutex::new(None);
        self.sounds_cache = Mutex::new(None);
        Ok(self)
    }

    /// Attach the official asset objects directory (needed for sounds).
    pub fn with_assets_dir(mut self, root: impl AsRef<Path>) -> Result<Self> {
        self.assets = Some(Arc::new(AssetsDir::open(root)?));
        self.sounds_cache = Mutex::new(None);
        Ok(self)
    }

    /// Paths of the base layer and overlays, highest precedence first.
    pub fn sources(&self) -> &[PathBuf] {
        &self.sources
    }

    pub fn source_description(&self) -> String {
        self.layers
            .iter()
            .map(|l| l.path_desc())
            .collect::<Vec<_>>()
            .join(" + ")
    }

    pub fn assets(&self) -> Option<&AssetsDir> {
        self.assets.as_deref()
    }

    pub fn has_assets(&self) -> bool {
        self.assets.is_some()
    }

    /// Read a raw resource by full resource path (for example
    /// `assets/minecraft/textures/blocks/stone.png`), searching overlays first.
    pub fn read_resource(&self, resource_path: &str) -> Option<Vec<u8>> {
        for layer in &self.layers {
            if let Some(bytes) = layer.read(resource_path) {
                return Some(bytes);
            }
        }
        None
    }

    fn texture_candidates(path: &str) -> Vec<String> {
        let raw = path.trim().trim_start_matches('/');
        let raw = raw.strip_prefix("minecraft:").unwrap_or(raw);
        if raw.starts_with("assets/") {
            let mut v = vec![raw.to_string()];
            if !raw.ends_with(".png") {
                v.push(format!("{raw}.png"));
            }
            return v;
        }
        let with_ext = if raw.ends_with(".png") {
            raw.to_string()
        } else {
            format!("{raw}.png")
        };
        if raw.starts_with("textures/") {
            let p = if raw.ends_with(".png") {
                raw.to_string()
            } else {
                with_ext.clone()
            };
            return vec![format!("assets/minecraft/{p}")];
        }
        if raw.starts_with("blocks/")
            || raw.starts_with("items/")
            || raw.starts_with("font/")
            || raw.starts_with("gui/")
        {
            let p = if raw.ends_with(".png") {
                raw.to_string()
            } else {
                with_ext.clone()
            };
            return vec![format!("assets/minecraft/textures/{p}")];
        }
        vec![
            format!("assets/minecraft/textures/blocks/{with_ext}"),
            format!("assets/minecraft/textures/items/{with_ext}"),
            format!("assets/minecraft/textures/{with_ext}"),
        ]
    }

    /// Resolve a texture name to a decoded RGBA image.
    ///
    /// Accepts names such as `"stone"`, `"blocks/stone"`, `"items/iron_sword"`,
    /// `"font/ascii.png"` or a complete `assets/minecraft/...` path.
    pub fn texture(&self, path: &str) -> Result<RgbaImage> {
        if let Some(img) = self
            .texture_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(path)
            .cloned()
        {
            return Ok(img);
        }
        let candidates = Self::texture_candidates(path);
        for layer in &self.layers {
            for candidate in &candidates {
                if let Some(bytes) = layer.read(candidate) {
                    let img = image::load_from_memory(&bytes)?.to_rgba8();
                    self.texture_cache
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(path.to_string(), img.clone());
                    return Ok(img);
                }
            }
        }
        Err(ResourceError::NotFound(format!(
            "texture '{path}' (tried {})",
            candidates.join(", ")
        )))
    }

    pub fn has_texture(&self, path: &str) -> bool {
        if self
            .texture_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(path)
        {
            return true;
        }
        let candidates = Self::texture_candidates(path);
        for layer in &self.layers {
            for candidate in &candidates {
                if layer.read(candidate).is_some() {
                    return true;
                }
            }
        }
        false
    }

    /// Block texture set (top/bottom/side names plus geometry hint).
    pub fn block_textures(&self, state: rc_core::BlockState) -> BlockTextureSet {
        block_texture_set(state)
    }

    /// Load a single face texture for a block state.
    pub fn texture_for_block_face(
        &self,
        state: rc_core::BlockState,
        face: rc_core::Direction,
    ) -> Result<RgbaImage> {
        let set = block_texture_set(state);
        let name = match face {
            rc_core::Direction::Up => set.top,
            rc_core::Direction::Down => set.bottom,
            _ => set.side,
        };
        self.texture(name)
    }

    /// Load the side texture for a block state.
    pub fn texture_for_block(&self, state: rc_core::BlockState) -> Result<RgbaImage> {
        let set = block_texture_set(state);
        self.texture(set.side)
    }

    /// Load an inventory icon for an item id + damage value.
    pub fn item_texture(&self, item_id: u16, meta: u8) -> Result<RgbaImage> {
        let name = item_texture_name(item_id, meta).ok_or_else(|| {
            ResourceError::NotFound(format!("no icon mapping for item {item_id}:{meta}"))
        })?;
        self.texture(&name)
    }

    /// The 128x128 ASCII bitmap font (`textures/font/ascii.png`).
    pub fn font(&self) -> Result<RgbaImage> {
        self.texture("font/ascii.png")
    }

    /// Merge `en_US.lang` from all layers, lowest precedence first.
    pub fn lang(&self) -> Result<HashMap<String, String>> {
        if let Some(cached) = self
            .lang_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Ok(cached);
        }
        let mut merged = HashMap::new();
        for layer in self.layers.iter().rev() {
            if let Some(bytes) = layer.read("assets/minecraft/lang/en_US.lang") {
                let text = String::from_utf8_lossy(&bytes);
                for line in text.lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    if let Some((key, value)) = line.split_once('=') {
                        merged.insert(key.trim().to_string(), value.trim().to_string());
                    }
                }
            }
        }
        *self.lang_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(merged.clone());
        Ok(merged)
    }

    /// Translate a language key, falling back to the key itself.
    pub fn translate(&self, key: &str) -> String {
        self.lang()
            .ok()
            .and_then(|m| m.get(key).cloned())
            .unwrap_or_else(|| key.to_string())
    }

    /// List of all block texture names the mesher may ask for. Also useful for
    /// preflight checks before building the GPU atlas.
    pub fn block_texture_names(&self) -> Vec<&'static str> {
        let mut names: Vec<&'static str> = BLOCK_TEXTURE_NAMES.to_vec();
        // Include every texture referenced by a metadata variant.
        for id in 0..=197u16 {
            for meta in 0..16u8 {
                let set = block_texture_set(rc_core::BlockState::new(id, meta));
                for n in [set.top, set.bottom, set.side] {
                    if !names.contains(&n) {
                        names.push(n);
                    }
                }
            }
        }
        names.sort_unstable();
        names.dedup();
        names
    }

    /// Collect the file names that exist in the block-textures directory of
    /// the highest-precedence archive that exposes one (diagnostics/tests).
    pub fn block_geometry_kind(&self, state: rc_core::BlockState) -> BlockRenderKind {
        block_texture_set(state).kind
    }

    pub(crate) fn sounds_document(&self) -> Result<serde_json::Value> {
        if let Some(cached) = self
            .sounds_cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            return Ok(cached);
        }
        let bytes = if let Some(b) = self.read_resource("assets/minecraft/sounds.json") {
            b
        } else if let Some(assets) = &self.assets {
            assets.read("minecraft/sounds.json")?
        } else {
            return Err(ResourceError::NoAssets);
        };
        let value: serde_json::Value = serde_json::from_slice(&bytes)?;
        *self.sounds_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(value.clone());
        Ok(value)
    }

    /// All weighted variants for a sound event name (e.g. `"dig.stone"`).
    pub fn sound_variants(&self, event: &str) -> Result<Vec<SoundDef>> {
        let root = self.sounds_document()?;
        let mut out = Vec::new();
        sound::collect_event(&root, event, 1.0, 1.0, &mut out, 0)?;
        if out.is_empty() {
            return Err(ResourceError::NotFound(format!(
                "sound event '{event}' has no variants"
            )));
        }
        Ok(out)
    }

    /// Pick a weighted variant by index.
    pub fn sound_event(&self, event: &str, variant: usize) -> Result<SoundDef> {
        let variants = self.sound_variants(event)?;
        Ok(sound::pick_weighted(&variants, variant))
    }

    /// Load OGG bytes for a sound event (or a direct sound name such as
    /// `"dig/stone1"`). Resource-pack files win over the asset index.
    pub fn sound_data(&self, event_or_name: &str, variant: usize) -> Result<Vec<u8>> {
        let name = match self.sound_event(event_or_name, variant) {
            Ok(def) => def.name,
            Err(ResourceError::NotFound(_)) | Err(ResourceError::NoAssets) => {
                event_or_name.to_string()
            }
            Err(other) => return Err(other),
        };
        self.sound_file(&name)
    }

    /// Load OGG bytes for a concrete sound file name (no `.ogg` suffix).
    pub fn sound_file(&self, name: &str) -> Result<Vec<u8>> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        let name = name.strip_prefix("minecraft/sounds/").unwrap_or(name);
        let name = name.strip_prefix("sounds/").unwrap_or(name);
        let name = name.strip_suffix(".ogg").unwrap_or(name);
        let pack_path = format!("assets/minecraft/sounds/{name}.ogg");
        if let Some(bytes) = self.read_resource(&pack_path) {
            return Ok(bytes);
        }
        if let Some(assets) = &self.assets {
            let asset_name = format!("minecraft/sounds/{name}.ogg");
            if assets.object_path(&asset_name).is_some() {
                return assets.read(&asset_name);
            }
        }
        if self.assets.is_none() {
            // If the direct file was also not in a layer, say why we are stuck.
            return Err(ResourceError::NoAssets);
        }
        Err(ResourceError::NotFound(format!("sound file '{name}'")))
    }
}

fn unique_paths(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for p in paths {
        if !out.iter().any(|q| q == &p) {
            out.push(p);
        }
    }
    out
}

fn candidate_client_jars() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(appdata) = env::var_os("APPDATA") {
        paths.push(PathBuf::from(appdata).join(".minecraft/versions/1.8.9/1.8.9.jar"));
    }
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        paths.push(PathBuf::from(home).join(".minecraft/versions/1.8.9/1.8.9.jar"));
    }
    if let Ok(cwd) = env::current_dir() {
        for anc in cwd.ancestors().take(5) {
            paths.push(anc.join("reference/client-1.8.9.jar"));
            paths.push(anc.join(".minecraft/versions/1.8.9/1.8.9.jar"));
        }
    }
    if let Ok(exe) = env::current_exe() {
        for anc in exe.ancestors().take(6) {
            paths.push(anc.join("reference/client-1.8.9.jar"));
            paths.push(anc.join(".minecraft/versions/1.8.9/1.8.9.jar"));
        }
    }
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    for anc in manifest_dir.ancestors().take(7) {
        paths.push(anc.join("reference/client-1.8.9.jar"));
        paths.push(anc.join(".minecraft/versions/1.8.9/1.8.9.jar"));
    }
    unique_paths(paths)
}

fn candidate_assets_dirs() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(appdata) = env::var_os("APPDATA") {
        paths.push(PathBuf::from(appdata).join(".minecraft/assets"));
    }
    if let Some(home) = env::var_os("HOME").or_else(|| env::var_os("USERPROFILE")) {
        paths.push(PathBuf::from(home).join(".minecraft/assets"));
    }
    unique_paths(paths)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};
    use std::io::Write;
    use zip::write::SimpleFileOptions;

    fn tiny_png_bytes(rgba: [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_pixel(2, 2, Rgba(rgba));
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
    fn directory_pack_loads_textures_lang_and_font() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("assets/minecraft/textures/blocks")).unwrap();
        std::fs::create_dir_all(root.join("assets/minecraft/textures/font")).unwrap();
        std::fs::create_dir_all(root.join("assets/minecraft/lang")).unwrap();
        std::fs::write(
            root.join("assets/minecraft/textures/blocks/stone.png"),
            tiny_png_bytes([1, 2, 3, 255]),
        )
        .unwrap();
        std::fs::write(
            root.join("assets/minecraft/textures/font/ascii.png"),
            tiny_png_bytes([9, 9, 9, 255]),
        )
        .unwrap();
        std::fs::write(
            root.join("assets/minecraft/lang/en_US.lang"),
            "# comment\ntile.stone.name=Stone\ntile.dirt.name=Dirt\n",
        )
        .unwrap();

        let pack = ResourcePack::open(root).unwrap();
        let stone = pack.texture("stone").unwrap();
        assert_eq!(stone.dimensions(), (2, 2));
        assert_eq!(stone.get_pixel(0, 0).0, [1, 2, 3, 255]);
        let via_path = pack.texture("blocks/stone").unwrap();
        assert_eq!(via_path.get_pixel(1, 1).0, [1, 2, 3, 255]);
        assert!(pack.has_texture("stone"));
        assert!(!pack.has_texture("diamond_ore"));
        assert_eq!(pack.translate("tile.stone.name"), "Stone");
        assert_eq!(pack.translate("missing.key"), "missing.key");
        assert_eq!(pack.font().unwrap().width(), 2);
        assert!(matches!(
            pack.texture("definitely_missing"),
            Err(ResourceError::NotFound(_))
        ));
    }

    #[test]
    fn overlay_archive_wins_for_textures_and_lang_merges() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("base");
        std::fs::create_dir_all(base.join("assets/minecraft/textures/blocks")).unwrap();
        std::fs::create_dir_all(base.join("assets/minecraft/lang")).unwrap();
        std::fs::write(
            base.join("assets/minecraft/textures/blocks/stone.png"),
            tiny_png_bytes([10, 10, 10, 255]),
        )
        .unwrap();
        std::fs::write(
            base.join("assets/minecraft/textures/blocks/dirt.png"),
            tiny_png_bytes([20, 20, 20, 255]),
        )
        .unwrap();
        std::fs::write(
            base.join("assets/minecraft/lang/en_US.lang"),
            "a=base-a\nb=base-b\n",
        )
        .unwrap();

        let overlay = dir.path().join("overlay.zip");
        let stone = tiny_png_bytes([99, 88, 77, 255]);
        write_zip(
            &overlay,
            &[
                ("assets/minecraft/textures/blocks/stone.png", &stone),
                (
                    "assets/minecraft/lang/en_US.lang",
                    b"b=overlay-b\nc=overlay-c\n",
                ),
            ],
        );

        let pack = ResourcePack::open(&base)
            .unwrap()
            .with_overlay(&overlay)
            .unwrap();
        assert_eq!(
            pack.texture("stone").unwrap().get_pixel(0, 0).0,
            [99, 88, 77, 255]
        );
        assert_eq!(
            pack.texture("dirt").unwrap().get_pixel(0, 0).0,
            [20, 20, 20, 255]
        );
        let lang = pack.lang().unwrap();
        assert_eq!(lang.get("a").map(String::as_str), Some("base-a"));
        assert_eq!(lang.get("b").map(String::as_str), Some("overlay-b"));
        assert_eq!(lang.get("c").map(String::as_str), Some("overlay-c"));
        assert_eq!(pack.sources().len(), 2);
        // Overlay is first, base is second.
        assert!(pack.sources()[0].ends_with("overlay.zip"));
    }

    #[test]
    fn synthetic_assets_index_serves_sound_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("indexes")).unwrap();
        let ogg = b"OggS-fake-bytes";
        let hash = "abcdef0123456789";
        std::fs::create_dir_all(root.join("objects/ab")).unwrap();
        std::fs::write(root.join("objects/ab").join(hash), ogg).unwrap();
        std::fs::write(
            root.join("indexes/1.8.json"),
            format!(
                r#"{{"objects":{{"minecraft/sounds/dig/stone1.ogg":{{"hash":"{hash}","size":{}}},"minecraft/sounds.json":{{"hash":"{hash}","size":1}}}}}}"#,
                ogg.len()
            ),
        )
        .unwrap();
        std::fs::write(
            root.join("objects/ab").join(hash),
            format!("{}{}", String::from_utf8_lossy(ogg), ""),
        )
        .unwrap();
        // sounds.json shares the same hash file above for this tiny test, so add a separate hash.
        let sounds_json = br#"{"dig.stone":{"sounds":[{"name":"dig/stone1","volume":0.8,"pitch":0.9},"dig/stone2"]}}"#;
        let hash2 = "1234567890abcdef";
        std::fs::create_dir_all(root.join("objects/12")).unwrap();
        std::fs::write(root.join("objects/12").join(hash2), sounds_json).unwrap();
        std::fs::write(
            root.join("indexes/1.8.json"),
            format!(
                r#"{{"objects":{{"minecraft/sounds/dig/stone1.ogg":{{"hash":"{hash}","size":{}}},"minecraft/sounds.json":{{"hash":"{hash2}","size":{}}}}}}}"#,
                ogg.len(),
                sounds_json.len()
            ),
        )
        .unwrap();

        let assets = AssetsDir::open(root).unwrap();
        assert_eq!(assets.object_count(), 2);
        assert_eq!(assets.read("minecraft/sounds/dig/stone1.ogg").unwrap(), ogg);

        let pack_dir = dir.path().join("pack");
        std::fs::create_dir_all(&pack_dir).unwrap();
        let pack = ResourcePack::open(&pack_dir)
            .unwrap()
            .with_assets_dir(root)
            .unwrap();
        let def = pack.sound_event("dig.stone", 0).unwrap();
        assert_eq!(def.name, "dig/stone1");
        assert!((def.volume - 0.8).abs() < 1e-6);
        let def2 = pack.sound_event("dig.stone", 1).unwrap();
        assert_eq!(def2.name, "dig/stone2");
        // dig/stone2 has no object in this fixture, but dig/stone1 does.
        assert_eq!(pack.sound_data("dig.stone", 0).unwrap(), ogg);
    }

    #[test]
    fn asset_dir_creation_requires_18_index() {
        let dir = tempfile::tempdir().unwrap();
        let err = AssetsDir::open(dir.path()).unwrap_err();
        assert!(matches!(err, ResourceError::Asset(_)));
    }
}
