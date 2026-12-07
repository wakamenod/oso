// Pictures a pane shows (ADR 0206, B3c): one instanced quad each, sampled from its own
// texture, sRGB, premultiplied, so the sample is linear. Each corner of the quad names its own
// point of the picture, so a quad shows a picture turned a quarter at a time or flipped
// (ADR 0231). A dimmed one is drawn half way to the
// colour given, as what shows only where it no longer is. A mark over a picture, such as a PDF
// search's match (ADR 0231, step 6b), takes two colours: its ink the one and its paper the
// other, by each point's lightness, as isearch's faces colour a match's text and box.

struct Uniforms {
    // Maps pixel coordinates to wgpu NDC (see shape.rs).
    ortho: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var picture_sampler: sampler;

struct Instance {
    // Where it goes: x, y, width, height, in pixels.
    @location(0) rect: vec4<f32>,
    // The points of the picture at the quad's top left and top right: u, v, u, v.
    @location(1) uv_top: vec4<f32>,
    // And at its bottom left and bottom right.
    @location(2) uv_bottom: vec4<f32>,
    // The colour it is dimmed towards, linear, with how far in its alpha; a mark's paper.
    @location(3) dim: vec4<f32>,
    // A mark's ink, linear, with an alpha over 0; none for a picture.
    @location(4) ink: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) dim: vec4<f32>,
    @location(2) @interpolate(flat) ink: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOutput {
    // 0: (0, 0), 1: (1, 0), 2: (0, 1), 3: (1, 1)
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let point = instance.rect.xy + corner * instance.rect.zw;
    var out: VertexOutput;
    out.clip_position = uniforms.ortho * vec4<f32>(point, 0.0, 1.0);
    let top = mix(instance.uv_top.xy, instance.uv_top.zw, corner.x);
    let bottom = mix(instance.uv_bottom.xy, instance.uv_bottom.zw, corner.x);
    out.uv = mix(top, bottom, corner.y);
    out.dim = instance.dim;
    out.ink = instance.ink;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let color = textureSample(picture, picture_sampler, in.uv);
    if (in.ink.a > 0.0) {
        // Lightness near the eye's, from the straight colour's luminance in linear light.
        let straight = color.rgb / max(color.a, 0.0001);
        let luminance = dot(straight, vec3<f32>(0.2126, 0.7152, 0.0722));
        let light = pow(clamp(luminance, 0.0, 1.0), 1.0 / 2.2);
        return vec4<f32>(mix(in.ink.rgb, in.dim.rgb, light) * color.a, color.a);
    }
    return vec4<f32>(mix(color.rgb, in.dim.rgb * color.a, in.dim.a), color.a);
}
