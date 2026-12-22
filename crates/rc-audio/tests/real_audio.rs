//! Real-asset checks against a legitimate 1.8.9 client JAR and asset objects.
//!
//! These tests are skipped when the git-ignored `reference/` material is not
//! available (for example on CI). Nothing from `reference/` is committed.

use std::path::{Path, PathBuf};

use glam::Vec3;
use rc_audio::{
    decode_info, lookup_event, AudioEngine, Listener, MusicState, SoundCategory, SoundInstance,
};
use rc_resources::ResourcePack;

fn reference_dir() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("RUSTCRAFT_REFERENCE_DIR") {
        let path = PathBuf::from(dir);
        if path.is_dir() {
            return Some(path);
        }
    }
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    [
        manifest.join("../../reference"),
        manifest.join("../../../../reference"),
    ]
    .into_iter()
    .find(|candidate| candidate.is_dir())
}

fn real_pack() -> Option<ResourcePack> {
    let reference = reference_dir()?;
    let jar = reference.join("client-1.8.9.jar");
    let assets = reference.join("assets");
    let sounds_json = assets.join("objects/5e/5e06ca070067486427a3167ade2ffe01623e5591");
    if !jar.is_file()
        || !assets.join("indexes/1.8.json").is_file()
        || !sounds_json.is_file()
        || !assets
            .join("objects/2f/2fe092579d9637e2d160319820ee08e60a237bb7")
            .is_file()
    {
        return None;
    }
    let pack = ResourcePack::open(&jar)
        .ok()?
        .with_assets_dir(&assets)
        .ok()?;
    Some(pack)
}

#[test]
fn real_pack_resolves_and_decodes_vanilla_sounds() {
    let Some(pack) = real_pack() else {
        eprintln!("skipping real audio test: reference assets are not present");
        return;
    };

    let click_variants = pack.sound_variants("random.click").expect("random.click");
    assert!(!click_variants.is_empty());
    let dig_variants = pack.sound_variants("dig.stone").expect("dig.stone");
    assert_eq!(
        dig_variants.len(),
        4,
        "dig.stone has four variants in 1.8.9"
    );
    for def in &dig_variants {
        assert!(!def.is_event());
        assert!(def.name.starts_with("dig/stone"), "{}", def.name);
    }

    let music_variants = pack.sound_variants("music.menu").expect("music.menu");
    assert!(!music_variants.is_empty());
    assert!(music_variants
        .iter()
        .all(|d| d.name.starts_with("music/menu/")));

    // Decode the real OGG files through the same code path as playback.
    let click = pack.sound_data("random.click", 0).expect("click ogg bytes");
    let info = decode_info(&click).expect("decode click.ogg");
    assert!(
        (1..=2).contains(&info.channels),
        "click channels {}",
        info.channels
    );
    assert_eq!(info.sample_rate, 44100);
    assert!(info.samples > 1000, "click samples {}", info.samples);
    let seconds = info.samples as f64 / (info.channels as f64 * info.sample_rate as f64);
    assert!(seconds > 0.02 && seconds < 2.0, "click duration {seconds}s");
    if let Some(duration) = info.duration {
        assert!(
            (duration.as_secs_f64() - seconds).abs() < 0.05,
            "{duration:?} vs {seconds}s"
        );
    }

    for variant in 0..4 {
        let stone = pack
            .sound_data("dig.stone", variant)
            .expect("stone ogg bytes");
        let info = decode_info(&stone).expect("decode stone ogg");
        assert!(
            (1..=2).contains(&info.channels),
            "stone channels {}",
            info.channels
        );
        assert_eq!(info.sample_rate, 44100);
        assert!(info.samples > 1000);
    }

    // A corrupt buffer is rejected cleanly.
    assert!(decode_info(b"OggS not really vorbis").is_err());
}

#[test]
fn real_pack_prepare_sound_applies_volumes_and_pans() {
    let Some(pack) = real_pack() else {
        eprintln!("skipping real audio test: reference assets are not present");
        return;
    };

    let mut engine = AudioEngine::headless_with_resource_pack(pack);
    engine.update_listener(Listener::new(Vec3::new(0.0, 64.0, 0.0), 0.0, 0.0));
    assert!(!engine.has_output_device());

    // `random.click` maps to a single stereo OGG file; play it on the Neutral
    // bus to exercise distance and category scaling.
    let near = SoundInstance::new("random.click", SoundCategory::Neutral)
        .at(Vec3::new(0.5, 64.0, 0.5))
        .with_volume(0.8)
        .with_pitch(1.2);
    let prepared = engine.prepare_sound(&near).expect("prepare click");
    assert_eq!(prepared.event, "random.click");
    assert!(
        prepared.file.starts_with("random/click"),
        "{}",
        prepared.file
    );
    assert!(
        (prepared.volume - 0.8).abs() < 1e-5,
        "volume {}",
        prepared.volume
    );
    assert!(
        (prepared.pitch - 1.2).abs() < 1e-5,
        "pitch {}",
        prepared.pitch
    );
    assert!(
        prepared.bytes.starts_with(b"OggS"),
        "expected Ogg Vorbis bytes"
    );
    let info = decode_info(&prepared.bytes).expect("decode click");
    assert_eq!(info.sample_rate, 44100);
    assert!(info.channels >= 1);

    // Distance attenuation and category volume.
    engine.set_category_volume(SoundCategory::Neutral, 0.5);
    let far = SoundInstance::new("random.click", SoundCategory::Neutral)
        .at(Vec3::new(0.0, 64.0, 8.5))
        .with_volume(0.8);
    let prepared_far = engine.prepare_sound(&far).expect("prepare far click");
    // 0.8 volume * 0.5 category * 0.5 attenuation (8.5 blocks in a 16 range).
    assert!(
        (prepared_far.volume - 0.2).abs() < 1e-4,
        "volume {}",
        prepared_far.volume
    );

    engine.set_master_volume(0.0);
    let muted = engine.prepare_sound(&near).expect("prepare muted click");
    assert_eq!(muted.volume, 0.0);

    // Weighted variant selection cycles through several files.
    engine.set_master_volume(1.0);
    let stone = SoundInstance::new("dig.stone", SoundCategory::Blocks);
    let mut files = std::collections::BTreeSet::new();
    for _ in 0..32 {
        files.insert(engine.prepare_sound(&stone).expect("prepare stone").file);
    }
    assert!(
        files.len() >= 2,
        "expected multiple dig.stone variants, got {files:?}"
    );
}

#[test]
fn real_pack_music_events_exist_in_registry() {
    let Some(pack) = real_pack() else {
        eprintln!("skipping real audio test: reference assets are not present");
        return;
    };
    for state in MusicState::ALL {
        let event = lookup_event(state.sound_name()).expect("music event in registry");
        assert_eq!(event.category, SoundCategory::Music);
        let variants = pack.sound_variants(state.sound_name());
        assert!(variants.is_ok(), "{state:?}: {variants:?}");
    }
}
