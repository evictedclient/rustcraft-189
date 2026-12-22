//! Micro-benchmarks for the hot paths shared across RustCraft crates.
//!
//! Run with `cargo bench -p rc-parity-tests` (small sample sizes keep the
//! whole suite short) or `cargo bench -p rc-parity-tests -- --test` to check
//! that every benchmark compiles and runs one iteration.

use criterion::{black_box, criterion_group, criterion_main, Criterion};
use glam::DVec3;
use rc_core::{BlockAccess, BlockPos, BlockState, ChunkPos};
use rc_nbt::{from_bytes, to_bytes, Compound, Tag};
use rc_physics::{tick_player, MoveInput, PlayerState};
use rc_proto::packets::play::clientbound as cbk;
use rc_proto::{ClientboundPacket, State};
use rc_render::mesher::{mesh_chunk, ChunkSampler};
use rc_server::build_chunk_packet;
use rc_world::{initialize_chunk_light, World, WorldGen};
use std::collections::HashMap;
use std::time::Duration;

/// Flat stone world below y=64; used for the physics tick benchmark.
struct FlatWorld;

impl BlockAccess for FlatWorld {
    fn block_state(&self, pos: BlockPos) -> BlockState {
        if pos.y <= 63 {
            BlockState::new(1, 0)
        } else {
            BlockState::AIR
        }
    }
}

/// Adapts an `rc-world` `World` to the renderer's read-only chunk sampler.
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

fn quick(group: &mut criterion::BenchmarkGroup<'_, criterion::measurement::WallTime>) {
    group
        .sample_size(10)
        .warm_up_time(Duration::from_millis(200))
        .measurement_time(Duration::from_millis(600));
}

fn feature_chunk(seed: i64) -> (rc_world::Chunk, cbk::MapChunk, Vec<u8>) {
    let mut chunk = WorldGen::new(seed).generate_chunk(ChunkPos::new(2, -3));
    initialize_chunk_light(&mut chunk);
    let packet = build_chunk_packet(&chunk);
    let wire = ClientboundPacket::Play(cbk::Packet::MapChunk(packet.clone()))
        .encode()
        .expect("encode chunk packet");
    (chunk, packet, wire)
}

fn chunk_generation(c: &mut Criterion) {
    let gen = WorldGen::new(2025);
    let mut group = c.benchmark_group("world");
    quick(&mut group);
    let mut counter = 0i32;
    group.bench_function("chunk_generation", |b| {
        b.iter(|| {
            counter = counter.wrapping_add(1);
            let pos = ChunkPos::new(counter.rem_euclid(64), counter.div_euclid(64));
            black_box(gen.generate_chunk(pos))
        })
    });
    group.finish();
}

fn chunk_lighting(c: &mut Criterion) {
    let gen = WorldGen::new(2025);
    let template = gen.generate_chunk(ChunkPos::new(1, 1));
    let mut group = c.benchmark_group("world");
    quick(&mut group);
    group.bench_function("chunk_lighting_init", |b| {
        b.iter(|| {
            let mut chunk = template.clone();
            initialize_chunk_light(&mut chunk);
            black_box(chunk)
        })
    });
    group.finish();
}

fn chunk_meshing(c: &mut Criterion) {
    let mut world = World::new(4242);
    for cx in -1..=1 {
        for cz in -1..=1 {
            world.ensure_chunk(ChunkPos::new(cx, cz));
        }
    }
    // Missing textures fall back to the atlas's built-in stone UV, which is
    // enough to exercise the real mesher path without asset files.
    let uvs: HashMap<String, [f32; 4]> = HashMap::new();
    let sampler = WorldSampler(&world);
    let mut group = c.benchmark_group("render");
    quick(&mut group);
    group.bench_function("chunk_meshing", |b| {
        b.iter(|| black_box(mesh_chunk(&sampler, ChunkPos::new(0, 0), &uvs)))
    });
    group.finish();
}

fn player_physics_tick(c: &mut Criterion) {
    let world = FlatWorld;
    let mut player = PlayerState::new(DVec3::new(0.5, 64.0, 0.5), 0.0, 0.0);
    let input = MoveInput {
        forward: 1.0,
        ..MoveInput::default()
    };
    // Settle on the ground before measuring.
    for _ in 0..10 {
        tick_player(&world, &mut player, &input);
    }
    let mut group = c.benchmark_group("physics");
    quick(&mut group);
    group.bench_function("player_tick_walking", |b| {
        b.iter(|| black_box(tick_player(&world, &mut player, &input)))
    });
    group.finish();
}

fn sample_nbt() -> Tag {
    let mut level = Compound::new();
    level.insert("xPos".into(), Tag::Int(2));
    level.insert("zPos".into(), Tag::Int(-3));
    level.insert("Blocks".into(), Tag::ByteArray(vec![7u8; 4096]));
    level.insert("Heightmap".into(), Tag::IntArray(vec![64; 256]));
    level.insert(
        "Biomes".into(),
        Tag::ByteArray((0..256).map(|i| (i % 40) as u8).collect()),
    );
    level.insert(
        "Entities".into(),
        Tag::List(
            (0..8)
                .map(|i| {
                    let mut e = Compound::new();
                    e.insert("id".into(), Tag::String(format!("entity_{i}")));
                    e.insert("Pos".into(), Tag::List(vec![Tag::Double(i as f64)]));
                    Tag::Compound(e)
                })
                .collect(),
        ),
    );
    let mut root = Compound::new();
    root.insert("Level".into(), Tag::Compound(level));
    Tag::Compound(root)
}

fn nbt_round_trip(c: &mut Criterion) {
    let tag = sample_nbt();
    let encoded = to_bytes(&tag).expect("encode sample NBT");
    let mut group = c.benchmark_group("nbt");
    quick(&mut group);
    group.bench_function("encode_chunk_like", |b| {
        b.iter(|| black_box(to_bytes(&tag).expect("encode NBT")))
    });
    group.bench_function("decode_chunk_like", |b| {
        b.iter(|| black_box(from_bytes(&encoded).expect("decode NBT")))
    });
    group.finish();
}

fn protocol_chunk_codec(c: &mut Criterion) {
    let (_chunk, packet, wire) = feature_chunk(77);
    let full = ClientboundPacket::Play(cbk::Packet::MapChunk(packet));
    let mut group = c.benchmark_group("protocol");
    quick(&mut group);
    group.bench_function("map_chunk_encode", |b| {
        b.iter(|| black_box(full.encode().expect("encode map_chunk")))
    });
    group.bench_function("map_chunk_decode", |b| {
        b.iter(|| black_box(ClientboundPacket::decode_bytes(State::Play, &wire).expect("decode")))
    });
    group.bench_function("keep_alive_round_trip", |b| {
        let keep_alive = ClientboundPacket::Play(cbk::Packet::KeepAlive(cbk::KeepAlive {
            keep_alive_id: 123_456,
        }));
        b.iter(|| {
            let encoded = black_box(keep_alive.encode().expect("encode"));
            black_box(ClientboundPacket::decode_bytes(State::Play, &encoded).expect("decode"))
        })
    });
    group.finish();
}

criterion_group!(
    benches,
    chunk_generation,
    chunk_lighting,
    chunk_meshing,
    player_physics_tick,
    nbt_round_trip,
    protocol_chunk_codec
);
criterion_main!(benches);
