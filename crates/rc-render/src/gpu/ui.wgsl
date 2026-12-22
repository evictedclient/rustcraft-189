// 2D UI shader for menus, HUD, chat and debug text.
//
// Bind group 0:
//   binding 0: UI uniform (screen size and virtual canvas size in pixels)
//   binding 1: atlas texture (sRGB, sampled as linear)
//   binding 2: nearest-neighbour sampler
//
// Vertex positions are virtual pixels with the origin at the top-left.

struct UiUniform {
    screen_size: vec2<f32>,
    virtual_size: vec2<f32>,
};

@group(0) @binding(0) var<uniform> ui: UiUniform;
@group(0) @binding(1) var atlas_tex: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct UiIn {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct UiOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@vertex
fn vs_ui(v: UiIn) -> UiOut {
    var out: UiOut;
    let ndc = vec2<f32>(
        (v.position.x / ui.virtual_size.x) * 2.0 - 1.0,
        1.0 - (v.position.y / ui.virtual_size.y) * 2.0,
    );
    out.clip = vec4<f32>(ndc, 0.0, 1.0);
    out.uv = v.uv;
    out.color = v.color;
    return out;
}

@fragment
fn fs_ui(v: UiOut) -> @location(0) vec4<f32> {
    let tex = textureSample(atlas_tex, atlas_sampler, v.uv);
    return vec4<f32>(tex.rgb * v.color.rgb, tex.a * v.color.a);
}
