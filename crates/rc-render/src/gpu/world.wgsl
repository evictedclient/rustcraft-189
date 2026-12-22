// World rendering shaders: sky gradient, opaque/cutout/translucent chunks,
// selection outline and debug/entity line boxes.
//
// Bind group 0 is shared by every world pipeline:
//   binding 0: camera uniform
//   binding 1: block/font atlas (sRGB texture, sampled as linear)
//   binding 2: nearest-neighbour sampler
// Chunk pipelines add bind group 1:
//   binding 0: chunk world origin (xyz, 1.0)

struct CameraUniform {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,    // xyz = eye, w = daylight 0..1
    fog_color: vec4<f32>,     // rgb = fog, w = fog start distance
    fog_params: vec4<f32>,    // x = fog end distance, y = time of day, z = 1, w = 0
    sun_dir: vec4<f32>,       // xyz = sun direction, w = 1
    sky_top: vec4<f32>,       // rgb = zenith colour, w = 1
    sky_horizon: vec4<f32>,   // rgb = horizon colour, w = 1
};

struct ChunkOrigin {
    origin: vec4<f32>,
};

@group(0) @binding(0) var<uniform> cam: CameraUniform;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
@group(1) @binding(0) var<uniform> chunk_origin: ChunkOrigin;

// ---------------------------------------------------------------------------
// Sky
// ---------------------------------------------------------------------------

struct SkyOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_sky(@builtin(vertex_index) vid: u32) -> SkyOut {
    var p = vec2<f32>(-1.0, -1.0);
    if (vid == 1u) {
        p = vec2<f32>(3.0, -1.0);
    } else if (vid == 2u) {
        p = vec2<f32>(-1.0, 3.0);
    }
    var out: SkyOut;
    out.clip = vec4<f32>(p, 1.0, 1.0);
    out.ndc = p;
    return out;
}

@fragment
fn fs_sky(v: SkyOut) -> @location(0) vec4<f32> {
    let far = cam.inv_view_proj * vec4<f32>(v.ndc, 1.0, 1.0);
    let world = far.xyz / far.w;
    let dir = normalize(world - cam.camera_pos.xyz);
    let up = clamp(dir.y, 0.0, 1.0);
    let horizon_mix = pow(1.0 - up, 3.0);
    var color = mix(cam.sky_top.rgb, cam.sky_horizon.rgb, horizon_mix);
    let below = clamp(-dir.y, 0.0, 1.0);
    color = mix(color, cam.fog_color.rgb * 0.35, clamp(below * 3.0, 0.0, 1.0));
    let sun = normalize(cam.sun_dir.xyz);
    let sun_dot = max(dot(dir, sun), 0.0);
    let glow = pow(sun_dot, 48.0) * 0.6 + pow(sun_dot, 8.0) * 0.12;
    color = color + vec3<f32>(1.0, 0.92, 0.72) * glow * cam.camera_pos.w;
    return vec4<f32>(color, 1.0);
}

// ---------------------------------------------------------------------------
// Chunks
// ---------------------------------------------------------------------------

struct ChunkIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) light: vec2<f32>,   // [sky, block] 0..1
    @location(4) tint: vec3<f32>,    // linear RGB multiplier
    @location(5) ao: f32,            // ambient visibility 0..1
};

struct ChunkOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) light: vec2<f32>,
    @location(2) tint: vec3<f32>,
    @location(3) world_pos: vec3<f32>,
    @location(4) shade: f32,
};

fn face_shade(n: vec3<f32>) -> f32 {
    if (abs(n.y) > 0.5) {
        if (n.y > 0.0) {
            return 1.0;
        }
        return 0.55;
    }
    if (abs(n.x) > 0.5) {
        return 0.68;
    }
    return 0.82;
}

@vertex
fn vs_chunk(v: ChunkIn) -> ChunkOut {
    let world = v.position + chunk_origin.origin.xyz;
    var out: ChunkOut;
    out.clip = cam.view_proj * vec4<f32>(world, 1.0);
    out.uv = v.uv;
    out.light = v.light;
    out.tint = v.tint;
    out.world_pos = world;
    out.shade = face_shade(v.normal) * v.ao;
    return out;
}

fn lit_color(v: ChunkOut) -> vec4<f32> {
    let sampled = textureSample(atlas_tex, atlas_sampler, v.uv);
    let daylight = clamp(cam.camera_pos.w, 0.0, 1.0);
    let sky = clamp(v.light.x, 0.0, 1.0) * daylight;
    let block = clamp(v.light.y, 0.0, 1.0);
    let l = clamp(max(max(sky, block), 0.08), 0.0, 1.0);
    let bright = l * (0.75 + 0.25 * l);
    var color = sampled.rgb * v.tint * v.shade * bright;
    let dist = length(v.world_pos - cam.camera_pos.xyz);
    let denom = max(cam.fog_params.x - cam.fog_color.w, 0.001);
    let fog = clamp((dist - cam.fog_color.w) / denom, 0.0, 1.0);
    color = mix(color, cam.fog_color.rgb, fog);
    return vec4<f32>(color, sampled.a);
}

@fragment
fn fs_opaque(v: ChunkOut) -> @location(0) vec4<f32> {
    let c = lit_color(v);
    if (c.a < 0.05) {
        discard;
    }
    return vec4<f32>(c.rgb, 1.0);
}

@fragment
fn fs_cutout(v: ChunkOut) -> @location(0) vec4<f32> {
    let c = lit_color(v);
    if (c.a < 0.5) {
        discard;
    }
    return vec4<f32>(c.rgb, 1.0);
}

@fragment
fn fs_translucent(v: ChunkOut) -> @location(0) vec4<f32> {
    let c = lit_color(v);
    if (c.a < 0.02) {
        discard;
    }
    return c;
}

// ---------------------------------------------------------------------------
// Lines (selection outline, entity debug boxes)
// ---------------------------------------------------------------------------

struct LineIn {
    @location(0) position: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct LineOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_line(v: LineIn) -> LineOut {
    var out: LineOut;
    out.clip = cam.view_proj * vec4<f32>(v.position, 1.0);
    out.color = v.color;
    return out;
}

@fragment
fn fs_line(v: LineOut) -> @location(0) vec4<f32> {
    return v.color;
}
