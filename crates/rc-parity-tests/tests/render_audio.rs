//! Cross-crate render and audio tests that need no GPU adapter, no window and
//! no audio device: renderer meshing/atlas/camera/UI data and the audio event,
//! attenuation and headless engine behaviour.

use glam::Vec3;
use rc_audio::{
    distance_attenuation, event_category, events_in_category, lookup_event, music_event_for,
    music_state_for, AudioEngine, Listener, MusicState, SoundCategory, SoundInstance,
    SOUND_EVENT_COUNT,
};
use rc_core::{BlockPos, BlockState, ChunkPos};
use rc_render::gpu::{
    chunk_aabb, chunk_origin, entity_box_vertices, layer_stats, outline_vertices, scissor_rect,
    sky_colors,
};
use rc_render::mesher::{mesh_chunk, ChunkSampler};
use rc_render::scene::{daylight_factor, sun_direction, Camera, EntityBox, Frustum};
use rc_render::ui::{FontMetrics, Rgba, UiDrawList, BLACK, WHITE};
use rc_world::World;
use std::collections::HashMap;

const AIR: BlockState = BlockState::AIR;

/// Small synthetic world for deterministic mesher checks.
struct MapSampler {
    blocks: HashMap<(i32, i32, i32), BlockState>,
}

impl MapSampler {
    fn new() -> Self {
        Self {
            blocks: HashMap::new(),
        }
    }

    fn set(&mut self, x: i32, y: i32, z: i32, state: BlockState) {
        self.blocks.insert((x, y, z), state);
    }
}

impl ChunkSampler for MapSampler {
    fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
        self.blocks.get(&(x, y, z)).copied().unwrap_or(AIR)
    }
}

/// Adapter from the real `rc-world` chunk store to the renderer.
struct WorldSampler<'a>(&'a World);

impl ChunkSampler for WorldSampler<'_> {
    fn block_state(&self, x: i32, y: i32, z: i32) -> BlockState {
        self.0.get_block_at(x, y, z)
    }

    fn sky_light(&self, x: i32, y: i32, z: i32) -> u8 {
        self.0.get_sky_light_at(x, y, z)
    }

    fn block_light(&self, x: i32, y: i32, z: i32) -> u8 {
        self.0.get_block_light_at(x, y, z)
    }
}

fn test_uvs() -> HashMap<String, [f32; 4]> {
    let names = [
        "stone",
        "dirt",
        "grass_top",
        "grass_side",
        "sand",
        "gravel",
        "log_oak",
        "log_oak_top",
        "leaves_oak",
        "glass",
        "water_still",
        "bedrock",
    ];
    names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let u = (i % 4) as f32 * 0.25;
            let v = (i / 4) as f32 * 0.25;
            (name.to_string(), [u, v, u + 0.25, v + 0.25])
        })
        .collect()
}

#[test]
fn synthetic_mesh_layers_and_face_culling() {
    let uvs = test_uvs();

    // Two adjacent stone blocks: 12 faces minus 2 hidden = 10 opaque quads.
    let mut s = MapSampler::new();
    s.set(5, 64, 5, BlockState::new(1, 0));
    s.set(6, 64, 5, BlockState::new(1, 0));
    let m = mesh_chunk(&s, ChunkPos::new(0, 0), &uvs);
    assert_eq!(m.opaque.quad_count(), 10);
    assert_eq!(m.opaque.vertex_count(), 40);
    assert_eq!(m.opaque.indices.len(), 60);
    assert!(m.cutout.is_empty());
    assert!(m.translucent.is_empty());
    // Every index is in range and every triangle is non-degenerate.
    assert!(m
        .opaque
        .indices
        .iter()
        .all(|&i| (i as usize) < m.opaque.vertices.len()));
    for tri in m.opaque.indices.chunks_exact(3) {
        let p0 = m.opaque.vertices[tri[0] as usize].position;
        let p1 = m.opaque.vertices[tri[1] as usize].position;
        let p2 = m.opaque.vertices[tri[2] as usize].position;
        let area = (Vec3::from_array(p1) - Vec3::from_array(p0))
            .cross(Vec3::from_array(p2) - Vec3::from_array(p0))
            .length();
        assert!(area > 1e-6);
    }
    // Vertices stay local to the chunk (0..=16 in x/z, 0..=256 in y).
    for v in &m.opaque.vertices {
        assert!((5.0..=7.0).contains(&v.position[0]));
        assert!((64.0..=65.0).contains(&v.position[1]));
        assert!((5.0..=6.0).contains(&v.position[2]));
    }
    let stats = layer_stats(&m);
    assert_eq!(stats.opaque_triangles, 20);
    assert_eq!(stats.cutout_triangles, 0);
    assert_eq!(stats.translucent_triangles, 0);

    // Neighbour across a chunk border culls the shared face on both sides.
    let mut border = MapSampler::new();
    border.set(15, 64, 3, BlockState::new(1, 0));
    let alone = mesh_chunk(&border, ChunkPos::new(0, 0), &uvs);
    assert_eq!(alone.opaque.quad_count(), 6);
    border.set(16, 64, 3, BlockState::new(1, 0));
    assert_eq!(
        mesh_chunk(&border, ChunkPos::new(0, 0), &uvs)
            .opaque
            .quad_count(),
        5
    );
    assert_eq!(
        mesh_chunk(&border, ChunkPos::new(1, 0), &uvs)
            .opaque
            .quad_count(),
        5
    );

    // Render layers: glass goes to cutout, water to translucent, plants to cutout.
    let mut layers = MapSampler::new();
    layers.set(2, 64, 2, BlockState::new(1, 0)); // stone
    layers.set(4, 64, 2, BlockState::new(20, 0)); // glass
    layers.set(6, 64, 2, BlockState::new(9, 0)); // water
    layers.set(8, 64, 2, BlockState::new(37, 0)); // dandelion
    let m = mesh_chunk(&layers, ChunkPos::new(0, 0), &uvs);
    let stats = layer_stats(&m);
    assert_eq!(stats.opaque_triangles, 12, "single stone cube = 6 quads");
    assert!(
        stats.cutout_triangles >= 15,
        "glass cube + cross plant in cutout"
    );
    assert_eq!(stats.translucent_triangles, 12, "water cube = 6 quads");
    // Water surface is lowered below the full block height.
    let water_top = m
        .translucent
        .vertices
        .iter()
        .map(|v| v.position[1])
        .fold(f32::MIN, f32::max);
    assert!((64.0..=65.0).contains(&water_top));
}

#[test]
fn generated_chunk_meshes_deterministically_with_lighting() {
    let mut world = World::new(4242);
    for cx in -1..=1 {
        for cz in -1..=1 {
            world.ensure_chunk(ChunkPos::new(cx, cz));
        }
    }
    let sampler = WorldSampler(&world);
    let uvs = test_uvs();
    let pos = ChunkPos::new(0, 0);
    let a = mesh_chunk(&sampler, pos, &uvs);
    let b = mesh_chunk(&sampler, pos, &uvs);
    assert!(!a.is_empty(), "generated terrain must produce geometry");
    assert!(
        a.total_quads() > 100,
        "terrain mesh too small: {}",
        a.total_quads()
    );
    assert_eq!(a.total_quads(), b.total_quads());
    assert_eq!(a.opaque.indices, b.opaque.indices);
    assert_eq!(a.cutout.indices, b.cutout.indices);
    assert_eq!(a.translucent.indices, b.translucent.indices);
    assert_eq!(a.total_vertices(), b.total_vertices());
    let stats = layer_stats(&a);
    assert_eq!(
        stats.opaque_triangles + stats.cutout_triangles + stats.translucent_triangles,
        a.total_indices() as u64 / 3
    );
    assert!(stats.opaque_triangles > 0);
    for v in &a.opaque.vertices {
        assert!(v.position[0] >= 0.0 && v.position[0] <= 16.0);
        assert!(v.position[1] >= 0.0 && v.position[1] <= 256.0);
        assert!(v.position[2] >= 0.0 && v.position[2] <= 16.0);
        assert!(v.light[0] >= 0.0 && v.light[0] <= 1.0, "sky light in range");
        assert!(
            v.light[1] >= 0.0 && v.light[1] <= 1.0,
            "block light in range"
        );
        assert!(v.ao >= 0.0 && v.ao <= 1.0, "AO in range");
        assert!(v.uv[0].is_finite() && v.uv[1].is_finite());
    }

    // A torch placed in the open air above the terrain adds block light to
    // the nearby surface faces.
    let surface = world.height_at(8, 8) as i32;
    let lit_pos = BlockPos::new(8, surface + 1, 8);
    assert!(world.get_block_at(8, surface + 1, 8).is_air());
    let before = mesh_chunk(&sampler, pos, &uvs);
    // Generated terrain can already contain a few bright blocks (lava,
    // glowstone), so compare the number of strongly lit vertices instead of
    // the single brightest one.
    let bright_vertices = |m: &rc_render::ChunkMesh| {
        m.opaque
            .vertices
            .iter()
            .chain(m.cutout.vertices.iter())
            .chain(m.translucent.vertices.iter())
            .filter(|v| v.light[1] >= 0.8)
            .count()
    };
    let before_bright = bright_vertices(&before);
    // Mutate the world copy used by the sampler.
    let mut lit_world = world;
    lit_world.ensure_chunk(pos);
    lit_world.set_block(lit_pos, BlockState::new(50, 0));
    // The torch emits level 14 into itself and 13 into the cells around it.
    assert_eq!(
        lit_world.get_block_light_at(lit_pos.x, lit_pos.y, lit_pos.z),
        14
    );
    assert_eq!(lit_world.get_block_light_at(8, surface, 8), 13);
    let after = mesh_chunk(&WorldSampler(&lit_world), pos, &uvs);
    assert!(
        bright_vertices(&after) > before_bright,
        "torch light must reach mesh vertices (before {before_bright}, after {})",
        bright_vertices(&after)
    );
}

#[test]
fn scene_camera_frustum_outline_and_ui_data() {
    let camera = Camera::new(Vec3::new(8.0, 80.0, 8.0), 30.0, 15.0, 16.0 / 9.0);
    let vp = camera.view_projection();
    assert!(vp.is_finite());
    let forward = camera.forward();
    assert!((forward.length() - 1.0).abs() < 1e-5);
    let ahead = camera.position + forward * 10.0;
    let frustum = Frustum::from_view_projection(&vp);
    assert!(
        frustum.intersects_point(ahead),
        "point ahead of camera is visible"
    );
    assert!(!frustum.intersects_point(camera.position - forward * 10.0));

    let (min, max) = chunk_aabb(ChunkPos::new(2, -1));
    assert_eq!(chunk_origin(ChunkPos::new(2, -1)), [32.0, 0.0, -16.0, 1.0]);
    assert_eq!(min, Vec3::new(32.0, 0.0, -16.0));
    assert_eq!(max, Vec3::new(48.0, 256.0, 0.0));

    let outline = outline_vertices(BlockPos::new(3, 64, 5));
    assert_eq!(outline.len() % 2, 0);
    assert!(outline.len() >= 24, "selection box wireframe");
    let entity = EntityBox::from_entity(Vec3::new(0.5, 65.0, 0.5), 0.6, 1.8, [1.0, 0.0, 0.0, 1.0]);
    let box_lines = entity_box_vertices(&[entity]);
    assert_eq!(box_lines.len() % 2, 0);
    assert!(box_lines.len() >= 24);

    // Day/night sky and sun position.
    let (top_day, horizon_day) = sky_colors(1.0, [0.7, 0.8, 1.0]);
    let (top_night, horizon_night) = sky_colors(0.0, [0.02, 0.02, 0.05]);
    assert!(top_day.iter().sum::<f32>() > top_night.iter().sum::<f32>());
    assert!(horizon_day[2] >= horizon_day[0]);
    assert_ne!(top_night, horizon_night);
    assert_eq!(daylight_factor(6000), daylight_factor(6000));
    assert!(daylight_factor(6000) > daylight_factor(18000));
    assert!((sun_direction(0).length() - 1.0).abs() < 1e-4);
    assert!((sun_direction(6000).length() - 1.0).abs() < 1e-4);

    // Scissor clipping for UI: fully onscreen, partially clipped, offscreen.
    assert_eq!(
        scissor_rect([0.0, 0.0, 100.0, 50.0], [800.0, 600.0], [1600, 1200]),
        Some([0, 0, 200, 100])
    );
    assert_eq!(
        scissor_rect([-10.0, -10.0, 40.0, 40.0], [800.0, 600.0], [800, 600]),
        Some([0, 0, 30, 30])
    );
    assert_eq!(
        scissor_rect([900.0, 0.0, 50.0, 50.0], [800.0, 600.0], [800, 600]),
        None
    );

    // UI draw list: quads, text, gradients, outlines and textures.
    let font = FontMetrics::for_region([0.0, 0.0, 1.0, 1.0]);
    let mut ui = UiDrawList::with_font(854.0, 480.0, font, [0.0, 0.0, 0.01, 0.01]);
    assert!(ui.is_empty());
    ui.push_rect(10.0, 10.0, 100.0, 20.0, BLACK);
    ui.push_outline(10.0, 10.0, 100.0, 20.0, 2.0, WHITE);
    ui.push_gradient(0.0, 0.0, 854.0, 60.0, BLACK, WHITE);
    ui.push_texture(5.0, 5.0, 16.0, 16.0, [0.0, 0.0, 0.25, 0.25], WHITE);
    let before_text = ui.quad_count();
    ui.push_text(20.0, 100.0, "RustCraft 1.8.9", WHITE, 2.0, true);
    let after_text = ui.quad_count();
    assert!(after_text > before_text, "text emits glyph quads");
    assert_eq!(ui.vertices().len(), ui.quad_count() * 4);
    assert_eq!(ui.indices().len(), ui.quad_count() * 6);
    assert!(ui.text_width("RustCraft", 2.0) > 0.0);
    ui.push_text_centered(427.0, 200.0, "Singleplayer", WHITE, 1.0, true);
    let tooltip = ui.push_tooltip(100.0, 100.0, &["Stone", "Mine with a pickaxe"]);
    assert!(tooltip[0] > 0.0 && tooltip[1] > 0.0);
    let font = FontMetrics::default();
    assert!(font.advance_px('A', 1.0) > 0.0);
    assert!(font.line_height(1.0) > 0.0);
    let color: Rgba = [1.0, 0.5, 0.25, 1.0];
    ui.push_rect(0.0, 0.0, 1.0, 1.0, color);
    ui.clear();
    assert!(ui.is_empty());
}

#[test]
fn sound_event_table_and_spatial_rules() {
    assert_eq!(SOUND_EVENT_COUNT, 246);
    let dig = lookup_event("dig.stone").expect("dig.stone is a vanilla 1.8.9 event");
    assert_eq!(dig.category, SoundCategory::Blocks);
    assert_eq!(dig.name, "dig.stone");
    assert_eq!(event_category("dig.stone"), Some(SoundCategory::Blocks));
    assert_eq!(event_category("random.click"), Some(SoundCategory::Master));
    assert_eq!(event_category("music.game"), Some(SoundCategory::Music));
    assert_eq!(
        event_category("mob.zombie.say"),
        Some(SoundCategory::Hostile)
    );
    assert!(lookup_event("not.a.real.event").is_none());
    assert_eq!(event_category("not.a.real.event"), None);
    assert!(events_in_category(SoundCategory::Blocks).count() >= 20);
    assert!(events_in_category(SoundCategory::Weather).count() >= 2);
    // Event names are unique and sorted.
    let mut names: Vec<&str> = rc_audio::SOUND_EVENTS.iter().map(|e| e.name).collect();
    let sorted = {
        let mut s = names.clone();
        s.sort_unstable();
        s
    };
    assert_eq!(names, sorted, "SOUND_EVENTS stays sorted");
    names.dedup();
    assert_eq!(names.len(), SOUND_EVENT_COUNT, "no duplicate sound events");

    // Music selection maps each state to a valid music event.
    for state in MusicState::ALL {
        let event = music_event_for(state);
        assert!(lookup_event(event).is_some(), "unknown music event {event}");
        assert_eq!(music_state_for(event), Some(state), "round trip {event}");
    }

    // Vanilla attenuation: full volume within 1 block, linear falloff to zero
    // at 16 blocks, silent beyond.
    assert_eq!(distance_attenuation(0.0, 16.0), 1.0);
    assert_eq!(distance_attenuation(1.0, 16.0), 1.0);
    assert!((distance_attenuation(8.5, 16.0) - 0.5).abs() < 1e-6);
    assert_eq!(distance_attenuation(16.0, 16.0), 0.0);
    assert_eq!(distance_attenuation(40.0, 16.0), 0.0);
    assert_eq!(distance_attenuation(4.0, 0.0), 0.0);

    let listener = Listener::at(Vec3::new(10.0, 64.0, 10.0)).with_rotation(0.0, 0.0);
    let inst =
        SoundInstance::new("dig.stone", SoundCategory::Blocks).at(Vec3::new(12.0, 65.0, 10.0));
    assert_eq!(
        inst.world_position(&listener),
        Some(Vec3::new(12.0, 65.0, 10.0))
    );
    assert_eq!(inst.effective_range(), 16.0);
    let loud = SoundInstance::new("dig.stone", SoundCategory::Blocks)
        .with_volume(2.0)
        .with_attenuation_distance(16.0);
    assert!(loud.effective_range() > 16.0, "volume > 1 extends range");
    let ui_sound = SoundInstance::ui("random.click", SoundCategory::Master);
    assert!(ui_sound.world_position(&listener).is_none());
    assert_eq!(ui_sound.position, None);
    assert!(listener.ear_positions().0.distance(listener.position) < 1.0);
}

#[test]
fn headless_audio_engine_is_safe_and_tracks_stats() {
    let mut engine = AudioEngine::headless();
    assert!(!engine.has_output_device());
    assert!(!engine.is_available());
    assert_eq!(engine.stats().requested, 0);

    // Put the listener next to the sound so it is in range.
    engine.update_listener(Listener::at(Vec3::new(2.0, 64.0, 2.0)));
    // Known event without a device: counted as skipped, never panics.
    let id = engine.play_sound("dig.stone", Some(Vec3::new(2.0, 64.0, 2.0)), 1.0, 1.0);
    assert!(id.is_none());
    assert_eq!(engine.stats().requested, 1);
    assert_eq!(engine.stats().skipped_no_device, 1);
    assert_eq!(engine.stats().started, 0);

    // Unknown event: counted separately.
    assert!(engine.play_sound("bogus.event", None, 1.0, 1.0).is_none());
    assert_eq!(engine.stats().unknown_events, 1);

    // Muted requests are dropped before the device check.
    let before_muted = engine.stats().skipped_muted;
    engine.set_master_volume(0.0);
    assert_eq!(engine.master_volume(), 0.0);
    assert!(engine.play_ui_sound("random.click", 1.0, 1.0).is_none());
    assert_eq!(engine.stats().skipped_muted, before_muted + 1);
    assert_eq!(engine.set_master_volume(2.5), 1.0);
    assert_eq!(engine.set_master_volume(-3.0), 0.0);
    engine.set_master_volume(0.8);
    assert!((engine.master_volume() - 0.8).abs() < 1e-6);
    assert_eq!(engine.set_category_volume(SoundCategory::Blocks, 5.0), 1.0);
    assert_eq!(engine.category_volume(SoundCategory::Blocks), 1.0);

    engine.update_listener(Listener::at(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(engine.listener().position, Vec3::new(1.0, 2.0, 3.0));
    // Music ticking and playback requests are safe without a device.
    for state in MusicState::ALL {
        let tick = engine.tick_music(state, true);
        let _ = format!("{tick:?}");
    }
    let _ = engine.play_music_event("music.game");
    assert!(engine.now_playing_music().is_none());
    engine.stop_all();
    engine.cleanup();
    assert_eq!(engine.active_sound_count(), 0);
}
