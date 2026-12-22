//! Optional smoke test against a locally installed legitimate 1.8.9 client JAR.
//! It skips cleanly when no JAR is available (for example on CI).

use rc_resources::{ResourceError, ResourcePack};

#[test]
#[ignore = "requires a local legitimate Minecraft 1.8.9 client JAR"]
fn mapped_textures_font_and_lang_load_from_legitimate_jar() {
    let pack = match ResourcePack::discover() {
        Ok(p) => p,
        Err(ResourceError::NoClientJar) => return,
        Err(e) => panic!("unexpected discovery error: {e}"),
    };

    let names = pack.block_texture_names();
    assert!(names.len() > 150, "expected a broad block texture set");
    let mut missing = Vec::new();
    for name in &names {
        if pack.texture(name).is_err() {
            missing.push(*name);
        }
    }
    assert!(
        missing.is_empty(),
        "block textures missing from pack: {missing:?}"
    );

    let font = pack.font().expect("ascii font");
    assert_eq!(font.dimensions(), (128, 128));
    let lang = pack.lang().expect("language map");
    assert_eq!(
        lang.get("tile.stone.stone.name").map(String::as_str),
        Some("Stone")
    );
    assert!(pack.has_texture("stone"));
    assert!(
        pack.has_texture("iron_pickaxe"),
        "item sprite should resolve"
    );
}
