// Glyph quads from the atlas. One instance per glyph; the quad's
// four corners come from the vertex index (a triangle strip).

struct Uniforms {
    // Maps pixel coordinates to wgpu NDC (see shape.rs).
    ortho: mat4x4<f32>,
    // x: the strength of the theme's text gamma, 0 to 1 (ADR 0089). y: how far text is mixed
    // toward its paper in sRGB while the window is unfocused, 0 to 1 (ADR 0260).
    look: vec4<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
// One byte of coverage per pixel.
@group(0) @binding(1) var coverage_atlas: texture_2d<f32>;
// Premultiplied RGBA (color emoji).
@group(0) @binding(2) var color_atlas: texture_2d<f32>;

struct Instance {
    // Top-left corner on screen, in whole pixels.
    @location(0) position: vec2<f32>,
    @location(1) size: vec2<f32>,
    // Top-left corner in the atlas, in pixels.
    @location(2) uv: vec2<f32>,
    // Linear RGBA, used for coverage glyphs only.
    @location(3) color: vec4<f32>,
    // 0: coverage, 1: color. Above the 8th bit, a colour glyph's dim in a window not in use
    // (ADR 0298), in 255ths; a coverage glyph's colour is dimmed already. Above the
    // 16th, how far a colour glyph is faded (ADR 0299); a coverage glyph's alpha is lowered.
    @location(4) kind: u32,
    // The glyph's face's background in linear RGB, which the correction is against and dimmed
    // text is mixed toward. A fill under the glyph, such as the region, may differ from it a
    // little, and the correction with it.
    @location(5) paper: vec3<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) @interpolate(flat) kind: u32,
    // The ink's and the paper's luminance, and both in sRGB: the same for the whole glyph,
    // so they are worked out once, here.
    @location(3) @interpolate(flat) gamma: vec4<f32>,
    // The paper in sRGB, for a colour glyph's dimming.
    @location(4) @interpolate(flat) paper: vec3<f32>,
    // How far a colour glyph is dimmed: the window's unfocused dim and its own together.
    @location(5) @interpolate(flat) dim: f32,
    // How much of a colour glyph shows, 1 for all.
    @location(6) @interpolate(flat) opacity: f32,
}

// An sRGB value in linear light, and back.
fn decode(v: f32) -> f32 {
    return select(pow((v + 0.055) / 1.055, 2.4), v / 12.92, v <= 0.04045);
}

fn encode(v: f32) -> f32 {
    return select(1.055 * pow(v, 1.0 / 2.4) - 0.055, v * 12.92, v <= 0.0031308);
}

fn encode3(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(encode(v.x), encode(v.y), encode(v.z));
}

fn decode3(v: vec3<f32>) -> vec3<f32> {
    return vec3<f32>(decode(v.x), decode(v.y), decode(v.z));
}

// `ink` mixed `dim` of the way toward `paper` (sRGB), in sRGB, back in linear light. As
// theme.rs's unfocused_ink.
fn unfocused_ink(ink: vec3<f32>, paper: vec3<f32>, dim: f32) -> vec3<f32> {
    return decode3(mix(encode3(ink), paper, dim));
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOutput {
    // 0: (0, 0), 1: (1, 0), 2: (0, 1), 3: (1, 1)
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let offset = corner * instance.size;
    var out: VertexOutput;
    out.clip_position = uniforms.ortho * vec4<f32>(instance.position + offset, 0.0, 1.0);
    out.uv = instance.uv + offset;
    out.color = instance.color;
    out.kind = instance.kind & 0xffu;
    // A uniform: while focused, nothing is dimmed and nothing is encoded.
    let dim = uniforms.look.y;
    if dim > 0.0 {
        out.paper = encode3(instance.paper);
        out.color = vec4<f32>(unfocused_ink(instance.color.rgb, out.paper, dim), instance.color.a);
    }
    // A colour glyph's own dim in a window not in use, which the window's adds to (ADR 0298).
    let own = f32((instance.kind >> 8u) & 0xffu) / 255.0;
    out.opacity = 1.0 - f32((instance.kind >> 16u) & 0xffu) / 255.0;
    out.dim = 1.0 - (1.0 - dim) * (1.0 - own);
    if own > 0.0 {
        out.paper = encode3(instance.paper);
    }
    // WCAG's relative luminance, as theme.rs's luminance.
    let weights = vec3<f32>(0.2126, 0.7152, 0.0722);
    let ink = dot(out.color.rgb, weights);
    let paper = dot(instance.paper, weights);
    out.gamma = vec4<f32>(ink, paper, 0.0, 0.0);
    // Nothing to encode while the correction is off.
    if uniforms.look.x > 0.0 {
        out.gamma.z = encode(ink);
        out.gamma.w = encode(paper);
    }
    return out;
}

// The coverage that, blended in linear light, gives what `coverage` blended in sRGB gives,
// for text on its paper as `gamma` holds them, at `strength`. As theme.rs's
// corrected_coverage.
fn corrected(coverage: f32, gamma: vec4<f32>, strength: f32) -> f32 {
    let ink = gamma.x;
    let paper = gamma.y;
    // A uniform, so every fragment of the draw takes the same branch.
    if strength == 0.0 || abs(ink - paper) < 1e-3 {
        return coverage;
    }
    let native = decode(coverage * gamma.z + (1.0 - coverage) * gamma.w);
    let wanted = clamp((native - paper) / (ink - paper), 0.0, 1.0);
    return mix(coverage, wanted, strength);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Quads sit on whole pixels, so each fragment maps to exactly one texel
    // and no filtering is needed.
    let texel = vec2<i32>(floor(in.uv));
    if in.kind == 1u {
        let color = textureLoad(color_atlas, texel, 0) * in.opacity;
        let dim = in.dim;
        if dim > 0.0 && color.a > 0.0 {
            return vec4<f32>(unfocused_ink(color.rgb / color.a, in.paper, dim) * color.a, color.a);
        }
        return color;
    }
    let sample = textureLoad(coverage_atlas, texel, 0).r;
    let coverage = corrected(sample, in.gamma, uniforms.look.x) * in.color.a;
    // Premultiplied output.
    return vec4<f32>(in.color.rgb * coverage, coverage);
}
