// Texts and the progress bar, drawn in linear light with premultiplied alpha. Everything lies on
// whole pixels, so glyph images are copied without any filtering.

@group(0) @binding(0) var glyphs: texture_2d<f32>;
@group(0) @binding(1) var<uniform> frame_size: vec4<f32>;

const FILL: u32 = 0u;
const OUTLINE: u32 = 1u;
const HALO: u32 = 2u;
// Rounded boxes: a sharp one, and the light around one.
const BOX: u32 = 3u;

struct Quad {
    @location(0) origin: vec2<f32>,
    @location(1) size: vec2<f32>,
    // Origin in the glyph texture for glyphs. Boxes: margin around the box, corner radius.
    @location(2) detail: vec2<f32>,
    @location(3) kind: u32,
    @location(4) color: vec4<f32>,
    // Color at the lower end of `span`, the heights between which it changes.
    @location(5) low: vec4<f32>,
    @location(6) span: vec2<f32>,
}

struct QuadVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(flat) origin: vec2<f32>,
    @location(1) @interpolate(flat) size: vec2<f32>,
    @location(2) @interpolate(flat) detail: vec2<f32>,
    @location(3) @interpolate(flat) kind: u32,
    @location(4) @interpolate(flat) color: vec4<f32>,
    @location(5) @interpolate(flat) low: vec4<f32>,
    @location(6) @interpolate(flat) span: vec2<f32>,
}

@vertex
fn vs_quad(@builtin(vertex_index) vertex: u32, quad: Quad) -> QuadVertex {
    // Triangle strip corners: (0,0), (1,0), (0,1), (1,1).
    let corner = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u));
    let clip = (quad.origin + corner * quad.size) / frame_size.xy * 2.0 - 1.0;
    var out: QuadVertex;
    out.position = vec4<f32>(clip.x, -clip.y, 0.0, 1.0);
    out.origin = quad.origin;
    out.size = quad.size;
    out.detail = quad.detail;
    out.kind = quad.kind;
    out.color = quad.color;
    out.low = quad.low;
    out.span = quad.span;
    return out;
}

fn box_coverage(in: QuadVertex) -> f32 {
    let margin = in.detail.x;
    let radius = in.detail.y;
    let half_size = in.size / 2.0 - margin;
    let from_center = abs(in.position.xy - in.origin - in.size / 2.0);
    let corner = from_center - half_size + radius;
    let distance = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0) - radius;
    if in.kind == BOX {
        return clamp(0.5 - distance, 0.0, 1.0);
    }
    let faded = clamp(1.0 - max(distance, 0.0) / margin, 0.0, 1.0);
    return faded * faded * faded;
}

@fragment
fn fs_quad(in: QuadVertex) -> @location(0) vec4<f32> {
    let share = clamp((in.position.y - in.span.x) / (in.span.y - in.span.x), 0.0, 1.0);
    let color = in.color + (in.low - in.color) * share;
    if in.kind >= BOX {
        return color * box_coverage(in);
    }
    let pixel = in.detail + floor(in.position.xy - in.origin);
    let image = textureLoad(glyphs, vec2<i32>(pixel), 0);
    var coverage = image.r;
    if in.kind == OUTLINE {
        coverage = image.g;
    } else if in.kind == HALO {
        coverage = image.b * image.b;
    }
    return color * coverage;
}
