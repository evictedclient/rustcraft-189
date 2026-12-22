//! Resource pack selection for the client: explicit `--assets`, environment
//! variables, an installed 1.8.9 client JAR, or the built-in fallback pack.

use crate::fallback::fallback_resource_pack;
use anyhow::Result;
use rc_render::BlockAtlas;
use rc_resources::ResourcePack;
use std::collections::HashMap;
use std::path::Path;

/// Resolved client resources.
pub struct ClientAssets {
    /// Resource pack used for sounds/translations (handed to the audio engine).
    pub pack: Option<ResourcePack>,
    /// Texture + font atlas for the renderer.
    pub atlas: BlockAtlas,
    /// Human-readable description of the loaded source.
    pub source: String,
    /// English translation table from the pack.
    pub labels: HashMap<String, String>,
    /// True when no real pack was found and the built-in pack is in use.
    pub fallback: bool,
}

impl ClientAssets {
    /// Load the best available pack and build the block atlas from it.
    pub fn load(assets_arg: Option<&Path>) -> Self {
        let mut errors: Vec<String> = Vec::new();
        if let Some(pack) =
            open_explicit(assets_arg, &mut errors).or_else(|| open_discovered(&mut errors))
        {
            let source = pack.source_description();
            match BlockAtlas::load(&pack) {
                Ok(atlas) => {
                    let labels = pack.lang().unwrap_or_default();
                    tracing::info!("resource pack: {source}");
                    return Self {
                        pack: Some(pack),
                        atlas,
                        source,
                        labels,
                        fallback: false,
                    };
                }
                Err(err) => errors.push(format!("atlas build failed: {err:#}")),
            }
        }
        match fallback_resource_pack() {
            Ok(pack) => match BlockAtlas::load(&pack) {
                Ok(atlas) => {
                    for e in &errors {
                        tracing::debug!("resource pack candidate rejected: {e}");
                    }
                    tracing::info!("using built-in fallback texture pack");
                    let source = String::from("built-in fallback pack (no 1.8.9 assets found)");
                    return Self {
                        pack: Some(pack),
                        atlas,
                        source,
                        labels: HashMap::new(),
                        fallback: true,
                    };
                }
                Err(err) => {
                    tracing::error!("fallback atlas failed: {err:#}");
                }
            },
            Err(err) => tracing::error!("fallback pack failed: {err:#}"),
        }
        // Last resort: the fallback pack could not be written or built.
        // This only happens when the temporary directory is unusable.
        let pack = fallback_resource_pack().expect("fallback resource pack must be writable");
        let atlas = BlockAtlas::load(&pack).expect("fallback atlas must build");
        Self {
            pack: Some(pack),
            atlas,
            source: String::from("built-in fallback pack"),
            labels: HashMap::new(),
            fallback: true,
        }
    }

    /// Translate a language key, using `fallback` when the pack has no entry.
    pub fn label(&self, key: &str, fallback: &str) -> String {
        match self.labels.get(key) {
            Some(value) => value.clone(),
            None => fallback.to_string(),
        }
    }
}

fn open_explicit(path: Option<&Path>, errors: &mut Vec<String>) -> Option<ResourcePack> {
    let path = path?;
    if !path.exists() {
        errors.push(format!("asset path does not exist: {}", path.display()));
        return None;
    }
    if path.is_dir() {
        // A directory containing an official asset index can be attached to a
        // discovered client JAR; otherwise it is a directory resource pack.
        if path.join("indexes").join("1.8.json").is_file() {
            if let Ok(pack) = ResourcePack::discover().and_then(|p| p.with_assets_dir(path)) {
                return Some(pack);
            }
            errors.push(format!(
                "assets directory {} needs a 1.8.9 client JAR (set RUSTCRAFT_CLIENT_JAR or --assets <jar>)",
                path.display()
            ));
            return None;
        }
        return match ResourcePack::open(path) {
            Ok(pack) => Some(pack),
            Err(err) => {
                errors.push(format!("{}: {err}", path.display()));
                None
            }
        };
    }
    match ResourcePack::open(path) {
        Ok(pack) => Some(pack),
        Err(err) => {
            errors.push(format!("{}: {err}", path.display()));
            None
        }
    }
}

fn open_discovered(errors: &mut Vec<String>) -> Option<ResourcePack> {
    match ResourcePack::discover() {
        Ok(pack) => Some(pack),
        Err(err) => {
            errors.push(format!("discover: {err}"));
            None
        }
    }
}

/// Convenience for tests and callers that want only the atlas.
pub fn load_atlas(assets_arg: Option<&Path>) -> Result<(BlockAtlas, String)> {
    let assets = ClientAssets::load(assets_arg);
    Ok((assets.atlas, assets.source))
}
