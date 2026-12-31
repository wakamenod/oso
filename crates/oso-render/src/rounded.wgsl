// Rounded boxes with an outline and a soft shadow, one instanced quad each (ADR 0075).
// The corners and the outline come from the box's signed distance, and the shadow from a
// closed-form approximation of a Gaussian blur of a rounded box (Evan Wallace's), so there
// is no blur pass. Output is premultiplied.

struct Uniforms {
    // Maps pixel coordinates to wgpu NDC (see shape.rs).
    ortho: mat4x4<f32>,
}

@group(0) @binding(0) var<uniform> uniforms: Uniforms;

struct Instance {
    // The box: x, y, width, height, in pixels.
    @location(0) rect: vec4<f32>,
    // Corner radii: top left, top right, bottom right, bottom left.
    @location(1) radii: vec4<f32>,
    // Linear RGBA, straight alpha.
    @location(2) fill: vec4<f32>,
    // The outline's color, drawn outside the box.
    @location(3) outline: vec4<f32>,
    @location(4) shadow: vec4<f32>,
    // The outline's width, the shadow's offset down and its sigma, and how far the whole box
    // is faded (ADR 0299). A sigma below 0 is a light on the outline, which has no shadow: how far
    // round its head is, and in the offset's place how long its tail, in lengths of the outline.
    // The outline's color is then the light's front's, and the shadow's, of alpha 0, its tail's.
    @location(5) params: vec4<f32>,
    // The quad, cut to its pane on the CPU: x0, y0, x1, y1.
    @location(6) bounds: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) point: vec2<f32>,
    @location(1) @interpolate(flat) rect: vec4<f32>,
    @location(2) @interpolate(flat) radii: vec4<f32>,
    @location(3) @interpolate(flat) fill: vec4<f32>,
    @location(4) @interpolate(flat) outline: vec4<f32>,
    @location(5) @interpolate(flat) shadow: vec4<f32>,
    @location(6) @interpolate(flat) params: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> VertexOutput {
    // 0: (0, 0), 1: (1, 0), 2: (0, 1), 3: (1, 1)
    let corner = vec2<f32>(f32(index & 1u), f32(index >> 1u));
    let point = mix(instance.bounds.xy, instance.bounds.zw, corner);
    var out: VertexOutput;
    out.clip_position = uniforms.ortho * vec4<f32>(point, 0.0, 1.0);
    out.point = point;
    out.rect = instance.rect;
    out.radii = instance.radii;
    out.fill = instance.fill;
    out.outline = instance.outline;
    out.shadow = instance.shadow;
    out.params = instance.params;
    return out;
}

// The signed distance from `p`, relative to the box's center, to a box of `half` its size
// with the corner radii `r`. Y goes down.
fn rounded_box(p: vec2<f32>, half: vec2<f32>, r: vec4<f32>) -> f32 {
    let top = select(r.x, r.y, p.x > 0.0);
    let bottom = select(r.w, r.z, p.x > 0.0);
    // No corner is wider than half the box, so a narrow box stays a box.
    let radius = min(select(bottom, top, p.y < 0.0), min(half.x, half.y));
    let q = abs(p) - half + vec2<f32>(radius);
    return min(max(q.x, q.y), 0.0) + length(max(q, vec2<f32>(0.0))) - radius;
}

fn gaussian(x: f32, sigma: f32) -> f32 {
    return exp(-(x * x) / (2.0 * sigma * sigma)) / (2.5066283 * sigma);
}

// An approximation of erf, good to about 5e-4.
fn erf2(x: vec2<f32>) -> vec2<f32> {
    let s = sign(x);
    let a = abs(x);
    var r = 1.0 + (0.278393 + (0.230389 + 0.078108 * (a * a)) * a) * a;
    r = r * r;
    return s - s / (r * r);
}

// The blurred box's coverage along x at height `y`, for a box of `half` its size with
// corners of `corner`.
fn shadow_x(x: f32, y: f32, sigma: f32, corner: f32, half: vec2<f32>) -> f32 {
    let delta = min(half.y - corner - abs(y), 0.0);
    let curved = half.x - corner + sqrt(max(0.0, corner * corner - delta * delta));
    let integral = 0.5 + 0.5 * erf2((vec2<f32>(x) + vec2<f32>(-curved, curved)) * (0.70710678 / sigma));
    return integral.y - integral.x;
}

// A rounded box blurred by `sigma`, sampled at `p` relative to its center, from four steps
// of the integral along y.
fn shadow_at(p: vec2<f32>, half: vec2<f32>, sigma: f32, corner: f32) -> f32 {
    let low = p.y - half.y;
    let high = p.y + half.y;
    let start = clamp(-3.0 * sigma, low, high);
    let end = clamp(3.0 * sigma, low, high);
    let step = (end - start) / 4.0;
    var y = start + step * 0.5;
    var value = 0.0;
    for (var i = 0; i < 4; i++) {
        value += shadow_x(p.x, p.y - y, sigma, corner, half) * gaussian(y, sigma) * step;
        y += step;
    }
    return value;
}

// How far along a box's edge `p`, relative to its center, is: clockwise from the end of its top
// left corner, from 0 to 1. All its corners have the radius `r`.
fn along_edge(p: vec2<f32>, half: vec2<f32>, r: f32) -> f32 {
    let c = half - vec2<f32>(r);
    let w = 2.0 * c.x;
    let h = 2.0 * c.y;
    let arc = 1.5707963 * r;
    let right = p.x > 0.0;
    let low = p.y > 0.0;
    var s = 0.0;
    if abs(p.x) <= c.x && (abs(p.y) > c.y || half.y - abs(p.y) < half.x - abs(p.x)) {
        s = select(p.x + c.x, w + 2.0 * arc + h + c.x - p.x, low);
    } else if abs(p.y) <= c.y {
        s = select(2.0 * w + 3.0 * arc + h + c.y - p.y, w + arc + p.y + c.y, right);
    } else {
        // How far round its corner, clockwise.
        let q = abs(p) - c;
        let turned = select(atan2(q.y, q.x), atan2(q.x, q.y), right != low);
        let before = select(
            select(2.0 * w + 3.0 * arc + 2.0 * h, w, right),
            select(2.0 * w + 2.0 * arc + h, w + arc + h, right),
            low,
        );
        s = before + r * turned;
    }
    return s / (2.0 * (w + h) + 4.0 * arc);
}

// How much of a light's color is its tail's, `behind` its head: its front keeps a color of its own.
fn tail_at(behind: f32) -> f32 {
    return smoothstep(0.012, 0.05, behind);
}

// How bright a light is `behind` its head, whose tail is `tail` long.
fn light_at(behind: f32, tail: f32) -> f32 {
    let left = 1.0 - behind / tail;
    return select(0.0, pow(max(left, 0.0), 1.4), behind >= 0.0);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let half = in.rect.zw * 0.5;
    let center = in.rect.xy + half;
    let d = rounded_box(in.point - center, half, in.radii);
    let width = in.params.x;
    // Coverage with a pixel of antialiasing.
    let inside = clamp(0.5 - d, 0.0, 1.0);
    let ring = clamp(0.5 - (d - width), 0.0, 1.0) - inside;
    let fill = in.fill.a * inside;
    var edge = in.outline.rgb;
    var line = in.outline.a * select(0.0, ring, width > 0.0);
    if in.params.z < 0.0 && line > 0.0 {
        let corner = min(in.radii.z, min(half.x, half.y));
        let place = along_edge(in.point - center, half, corner);
        let behind = -in.params.z - place;
        line *= light_at(behind, in.params.y);
        edge = mix(edge, in.shadow.rgb, tail_at(behind));
    }
    let front = vec4<f32>(in.fill.rgb * fill + edge * line, fill + line);
    var back = 0.0;
    let sigma = in.params.z;
    // Nothing of the shadow shows under an opaque front, which is most of a panel.
    if in.shadow.a > 0.0 && sigma > 0.0 && front.a < 1.0 {
        let offset = vec2<f32>(0.0, in.params.y);
        let widest = max(max(in.radii.x, in.radii.y), max(in.radii.z, in.radii.w));
        let corner = min(widest, min(half.x, half.y));
        back = in.shadow.a * shadow_at(in.point - center - offset, half, sigma, corner);
    }
    let under = vec4<f32>(in.shadow.rgb * back, back) * (1.0 - front.a);
    return (front + under) * (1.0 - in.params.w);
}
