// The frame of the editor: a cropped picture with a layer of texts on top.
//
// Pictures hold encoded sRGB values. They are resized in linear light with a Catmull-Rom filter,
// first all rows and then all columns. Where neither size nor text changes a pixel, its value is
// passed on as it is.

struct Crop {
    // Upper left corner of the visible part in picture pixels.
    corner: vec2<f32>,
    // Picture pixels per frame pixel.
    scale: f32,
    // 1: `scale` is 1 and `corner` a whole pixel.
    exact: u32,
}

@group(0) @binding(0) var<uniform> crop: Crop;
@group(0) @binding(1) var picture: texture_2d<f32>;
// The picture in its final width but with all its rows, in linear light.
@group(0) @binding(2) var narrowed: texture_2d<f32>;
// Texts with premultiplied alpha, in linear light.
@group(0) @binding(3) var texts: texture_2d<f32>;

@vertex
fn vs_fullscreen(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the target.
    let corner = vec2<f32>(f32((vertex << 1u) & 2u), f32(vertex & 2u));
    return vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
}

fn decode_srgb(value: vec3<f32>) -> vec3<f32> {
    let curve = pow((value + 0.055) / 1.055, vec3<f32>(2.4));
    return select(curve, value / 12.92, value <= vec3<f32>(0.04045));
}

fn encode_srgb(light: vec3<f32>) -> vec3<f32> {
    let curve = 1.055 * pow(light, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(curve, light * 12.92, light <= vec3<f32>(0.0031308));
}

fn catmull_rom(offset: f32) -> f32 {
    let x = abs(offset);
    if x >= 2.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0;
    }
    return (1.5 * x - 2.5) * x * x + 1.0;
}

// Pixels that count for one pixel of the frame. When the picture shrinks, the filter grows with
// it, so that no pixel is skipped.
struct Taps {
    middle: f32,
    reach: f32,
    first: i32,
    last: i32,
}

fn taps(corner: f32, position: f32) -> Taps {
    var out: Taps;
    out.middle = corner + position * crop.scale - 0.5;
    out.reach = max(crop.scale, 1.0);
    out.first = i32(ceil(out.middle - 2.0 * out.reach));
    out.last = i32(floor(out.middle + 2.0 * out.reach));
    return out;
}

@fragment
fn fs_narrow(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let row = i32(position.y);
    let end = i32(textureDimensions(picture).x) - 1;
    let taps = taps(crop.corner.x, position.x);
    var sum = vec4<f32>(0.0);
    for (var tap = taps.first; tap <= taps.last; tap++) {
        let color = textureLoad(picture, vec2<i32>(clamp(tap, 0, end), row), 0).rgb;
        let weight = catmull_rom((f32(tap) - taps.middle) / taps.reach);
        sum += vec4<f32>(decode_srgb(color), 1.0) * weight;
    }
    return vec4<f32>(sum.rgb / sum.w, 1.0);
}

fn resized(position: vec2<f32>) -> vec3<f32> {
    let column = i32(position.x);
    let end = i32(textureDimensions(narrowed).y) - 1;
    let taps = taps(crop.corner.y, position.y);
    var sum = vec4<f32>(0.0);
    for (var tap = taps.first; tap <= taps.last; tap++) {
        let light = textureLoad(narrowed, vec2<i32>(column, clamp(tap, 0, end)), 0).rgb;
        sum += vec4<f32>(light, 1.0) * catmull_rom((f32(tap) - taps.middle) / taps.reach);
    }
    return clamp(sum.rgb / sum.w, vec3<f32>(0.0), vec3<f32>(1.0));
}

// Even noise in 0..1 that depends on the pixel only, so equal frames stay equal.
fn noise(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

// Writes encoded sRGB values.
@fragment
fn fs_compose(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let pixel = vec2<i32>(position.xy);
    let text = textureLoad(texts, pixel, 0);
    let untouched = all(text == vec4<f32>(0.0));
    var light: vec3<f32>;
    if crop.exact == 1u {
        let value = textureLoad(picture, pixel + vec2<i32>(crop.corner), 0).rgb;
        if untouched {
            return vec4<f32>(value, 1.0);
        }
        light = decode_srgb(value);
    } else {
        light = resized(position.xy);
        if untouched {
            return vec4<f32>(encode_srgb(light), 1.0);
        }
    }
    light = min(light * (1.0 - text.a) + text.rgb, vec3<f32>(1.0));
    // Turns bands in soft light and shadow into fine grain.
    let grain = vec3<f32>(
        noise(position.xy),
        noise(position.xy + vec2<f32>(47.0, 17.0)),
        noise(position.xy + vec2<f32>(113.0, 71.0)),
    ) - 0.5;
    return vec4<f32>(encode_srgb(light) + grain / 255.0, 1.0);
}

// A text in motion: a part of one layer, drawn enlarged and faded into another one.
struct Move {
    // Both in frame pixels.
    corner: vec2<f32>,
    size: vec2<f32>,
    // Middle of the text in the layer it comes from, and where that point goes.
    pivot: vec2<f32>,
    target_pivot: vec2<f32>,
    scale: f32,
    opacity: f32,
    // Size of both layers.
    frame: vec2<f32>,
}

@group(0) @binding(0) var<uniform> motion: Move;
@group(0) @binding(1) var layer: texture_2d<f32>;
@group(0) @binding(2) var smooth_sampler: sampler;

struct MovedVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_move(@builtin(vertex_index) vertex: u32) -> MovedVertex {
    let corner = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u));
    let place = motion.corner + corner * motion.size;
    let clip = (motion.target_pivot + (place - motion.pivot) * motion.scale) / motion.frame * 2.0 - 1.0;
    var out: MovedVertex;
    out.position = vec4<f32>(clip.x, -clip.y, 0.0, 1.0);
    out.uv = place / motion.frame;
    return out;
}

@fragment
fn fs_move(in: MovedVertex) -> @location(0) vec4<f32> {
    return textureSampleLevel(layer, smooth_sampler, in.uv, 0.0) * motion.opacity;
}
