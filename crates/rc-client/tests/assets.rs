//! Asset loader checks. The real-JAR test skips itself when no legitimate
//! 1.8.9 client JAR is present (for example in CI without reference assets).

use rc_client::assets::ClientAssets;
use std::path::{Path, PathBuf};

fn find_reference_jar() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("RUSTCRAFT_TEST_JAR") {
        let path = PathBuf::from(path);
        if path.is_file() {
            return Some(path);
        }
    }
    let mut dir: &Path = Path::new(env!("CARGO_MANIFEST_DIR"));
    loop {
        let candidate = dir.join("reference").join("client-1.8.9.jar");
        if candidate.is_file() {
            return Some(candidate);
        }
        dir = dir.parent()?;
    }
}

#[test]
fn explicit_client_jar_builds_real_atlas() {
    let Some(jar) = find_reference_jar() else {
        eprintln!("skipping: no reference/client-1.8.9.jar found");
        return;
    };
    let assets = ClientAssets::load(Some(&jar));
    assert!(!assets.fallback, "real JAR must not use the fallback pack");
    assert!(
        assets.atlas.texture_count() > 100,
        "atlas should contain the block textures, got {}",
        assets.atlas.texture_count()
    );
    assert!(assets.atlas.contains("stone"));
    assert!(assets.atlas.font_metrics().available, "ASCII font loaded");
    assert!(
        assets.labels.contains_key("menu.singleplayer"),
        "en_US.lang translations loaded ({} entries)",
        assets.labels.len()
    );
    assert_eq!(assets.label("menu.singleplayer", "x"), "Singleplayer");
    eprintln!(
        "real pack: {} textures, {} labels",
        assets.atlas.texture_count(),
        assets.labels.len()
    );
}

#[test]
fn missing_asset_path_falls_back_to_a_working_pack() {
    let assets = ClientAssets::load(Some(Path::new("definitely-not-a-real-pack-path")));
    assert!(assets.atlas.texture_count() > 0);
    assert!(assets.atlas.font_metrics().available || assets.fallback);
}
