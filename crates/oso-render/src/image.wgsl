// Pictures a pane shows (ADR 0206, B3c): one instanced quad each, sampled from its own
// texture, sRGB, premultiplied, so the sample is linear. Each corner of the quad names its own
// point of the picture, so a quad shows a picture turned a quarter at a time or flipped
// (ADR 0231). A dimmed one is drawn half way to the
// colour given, as what shows only where it no longer is. A mark over a picture, such as a PDF
// search's match (ADR 0231, step 6b), takes two colours: its ink the one and its paper the
// other, by each point's lightness, as isearch's faces colour a match's text and box. A PDF's
// page may be coloured again as pdf-tools' minor modes colour it (ADR 0231, step 5e-2), before
// it is dimmed: themed mode puts each point on the line from the foreground to the background
// by its lightness, and midnight mode turns its OKLab lightness round between the two colours,
// keeping its hue.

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
    // A recolour's foreground, linear, with its mode in the alpha: 0 none, 1 themed, 2 midnight.
    @location(5) fore: vec4<f32>,
    // A recolour's background, linear, and how far the picture is faded in its alpha (ADR 0299).
    @location(6) back: vec4<f32>,
    // The radius of its corners, in pixels, as a device's screen has them (ADR 0357).
    @location(7) radius: f32,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) dim: vec4<f32>,
    @location(2) @interpolate(flat) ink: vec4<f32>,
    @location(3) @interpolate(flat) fore: vec4<f32>,
    @location(4) @interpolate(flat) back: vec4<f32>,
    // The point from the quad's middle, how far that is from its edges, and its corners' radius.
    @location(5) from_middle: vec2<f32>,
    @location(6) @interpolate(flat) middle: vec2<f32>,
    @location(7) @interpolate(flat) radius: f32,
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
    out.fore = instance.fore;
    out.back = instance.back;
    out.middle = instance.rect.zw * 0.5;
    out.from_middle = (corner - vec2<f32>(0.5)) * instance.rect.zw;
    out.radius = min(instance.radius, min(out.middle.x, out.middle.y));
    return out;
}

// A linear value in sRGB, and back.
fn encode(value: vec3<f32>) -> vec3<f32> {
    let low = value * 12.92;
    let high = 1.055 * pow(max(value, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(high, low, value <= vec3<f32>(0.0031308));
}

fn decode(value: vec3<f32>) -> vec3<f32> {
    let low = value / 12.92;
    let high = pow(max((value + 0.055) / 1.055, vec3<f32>(0.0)), vec3<f32>(2.4));
    return select(high, low, value <= vec3<f32>(0.04045));
}

// OKLAB BEGIN: the matrices of Björn Ottosson's OKLab, as `scene/recolour.rs` has them.
fn to_oklab(rgb: vec3<f32>) -> vec3<f32> {
    let lms = vec3<f32>(
        0.4122214708 * rgb.r + 0.5363325363 * rgb.g + 0.0514459929 * rgb.b,
        0.2119034982 * rgb.r + 0.6806995451 * rgb.g + 0.1073969566 * rgb.b,
        0.0883024619 * rgb.r + 0.2817188376 * rgb.g + 0.6299787005 * rgb.b,
    );
    let c = sign(lms) * pow(abs(lms), vec3<f32>(1.0 / 3.0));
    return vec3<f32>(
        0.2104542553 * c.x + 0.7936177850 * c.y - 0.0040720468 * c.z,
        1.9779984951 * c.x - 2.4285922050 * c.y + 0.4505937099 * c.z,
        0.0259040371 * c.x + 0.7827717662 * c.y - 0.8086757660 * c.z,
    );
}

fn from_oklab(lab: vec3<f32>) -> vec3<f32> {
    let c = vec3<f32>(
        lab.x + 0.3963377774 * lab.y + 0.2158037573 * lab.z,
        lab.x - 0.1055613458 * lab.y - 0.0638541728 * lab.z,
        lab.x - 0.0894841775 * lab.y - 1.2914855480 * lab.z,
    );
    let lms = c * c * c;
    return vec3<f32>(
        4.0767416621 * lms.x - 3.3077115913 * lms.y + 0.2309699292 * lms.z,
        -1.2684380046 * lms.x + 2.6097574011 * lms.y - 0.3413193965 * lms.z,
        -0.0041960863 * lms.x - 0.7034186147 * lms.y + 1.7076147010 * lms.z,
    );
}
// OKLAB END

// `straight`, a linear colour, coloured again as `fore`'s mode says.
fn recolour(straight: vec3<f32>, fore: vec4<f32>, back: vec3<f32>) -> vec3<f32> {
    if (fore.a > 1.5) {
        let lab = to_oklab(straight);
        let ink = to_oklab(fore.rgb);
        let paper = to_oklab(back);
        let light = lab.x;
        let turned = vec3<f32>(
            paper.x * light + ink.x * (1.0 - light),
            lab.y + paper.y * light + ink.y * (1.0 - light),
            lab.z + paper.z * light + ink.z * (1.0 - light),
        );
        return clamp(from_oklab(turned), vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let shown = encode(straight);
    let light = dot(shown, vec3<f32>(0.30, 0.59, 0.11));
    let ink = encode(fore.rgb);
    return decode(ink + (encode(back) - ink) * light);
}

// How much of a point the rounded quad covers, with a pixel of antialiasing at its corners;
// all of it with no radius.
fn rounded(in: VertexOutput) -> f32 {
    let q = abs(in.from_middle) - in.middle + vec2<f32>(in.radius);
    let outside = length(max(q, vec2<f32>(0.0))) - in.radius;
    return select(1.0, clamp(0.5 - outside, 0.0, 1.0), in.radius > 0.0 && min(q.x, q.y) > 0.0);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    // Premultiplied, so a faded picture is its colour and its alpha alike lowered.
    let shown = (1.0 - in.back.a) * rounded(in);
    let color = textureSample(picture, picture_sampler, in.uv) * shown;
    if (in.ink.a > 0.0) {
        // Lightness near the eye's, from the straight colour's luminance in linear light.
        let straight = color.rgb / max(color.a, 0.0001);
        let luminance = dot(straight, vec3<f32>(0.2126, 0.7152, 0.0722));
        let light = pow(clamp(luminance, 0.0, 1.0), 1.0 / 2.2);
        return vec4<f32>(mix(in.ink.rgb, in.dim.rgb, light) * color.a, color.a);
    }
    var rgb = color.rgb;
    if (in.fore.a > 0.5) {
        rgb = recolour(color.rgb / max(color.a, 0.0001), in.fore, in.back.rgb) * color.a;
    }
    return vec4<f32>(mix(rgb, in.dim.rgb * color.a, in.dim.a), color.a);
}
