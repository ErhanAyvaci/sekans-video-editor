// Bloom and the final picture.

@group(0) @binding(0) var source: texture_2d<f32>;
@group(0) @binding(1) var smooth_sampler: sampler;

struct FullscreenVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
}

@vertex
fn vs_fullscreen(@builtin(vertex_index) vertex: u32) -> FullscreenVertex {
    // One triangle that covers the target.
    let corner = vec2<f32>(f32((vertex << 1u) & 2u), f32(vertex & 2u));
    var out: FullscreenVertex;
    out.position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.uv = corner;
    return out;
}

fn tap(uv: vec2<f32>, texel: vec2<f32>, x: f32, y: f32) -> vec3<f32> {
    return textureSampleLevel(source, smooth_sampler, uv + vec2<f32>(x, y) * texel, 0.0).rgb;
}

// Halves the size. Thirteen overlapping taps keep small moving lights from flickering.
@fragment
fn fs_shrink(in: FullscreenVertex) -> @location(0) vec4<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(source));
    let uv = in.uv;
    var color = tap(uv, texel, 0.0, 0.0) * 0.125;
    color += (tap(uv, texel, -1.0, -1.0) + tap(uv, texel, 1.0, -1.0)
        + tap(uv, texel, -1.0, 1.0) + tap(uv, texel, 1.0, 1.0)) * 0.125;
    color += (tap(uv, texel, -2.0, 0.0) + tap(uv, texel, 2.0, 0.0)
        + tap(uv, texel, 0.0, -2.0) + tap(uv, texel, 0.0, 2.0)) * 0.0625;
    color += (tap(uv, texel, -2.0, -2.0) + tap(uv, texel, 2.0, -2.0)
        + tap(uv, texel, -2.0, 2.0) + tap(uv, texel, 2.0, 2.0)) * 0.03125;
    return vec4<f32>(color, 1.0);
}

// A 3x3 tent; hides the pixels of the smaller image.
fn enlarged(uv: vec2<f32>) -> vec3<f32> {
    let texel = 1.0 / vec2<f32>(textureDimensions(source));
    var color = tap(uv, texel, 0.0, 0.0) * 4.0;
    color += (tap(uv, texel, -1.0, 0.0) + tap(uv, texel, 1.0, 0.0)
        + tap(uv, texel, 0.0, -1.0) + tap(uv, texel, 0.0, 1.0)) * 2.0;
    color += tap(uv, texel, -1.0, -1.0) + tap(uv, texel, 1.0, -1.0)
        + tap(uv, texel, -1.0, 1.0) + tap(uv, texel, 1.0, 1.0);
    return color / 16.0;
}

// Added to the next larger level with a fixed weight.
@fragment
fn fs_enlarge(in: FullscreenVertex) -> @location(0) vec4<f32> {
    return vec4<f32>(enlarged(in.uv), 1.0);
}

struct Finish {
    // Light of the finale flash, already scaled by its strength.
    flash: vec3<f32>,
    bloom_strength: f32,
    flash_center: vec2<f32>,
    shoulder: f32,
    grain: f32,
}

// `source` is the bloom here.
@group(0) @binding(2) var scene: texture_2d<f32>;
@group(0) @binding(3) var<uniform> finish: Finish;
// Texts with premultiplied alpha.
@group(0) @binding(4) var overlay: texture_2d<f32>;

// Leaves everything up to the shoulder unchanged and bends the rest smoothly towards 1.
fn compress(light: vec3<f32>) -> vec3<f32> {
    let room = 1.0 - finish.shoulder;
    if room <= 0.0 {
        return clamp(light, vec3<f32>(0.0), vec3<f32>(1.0));
    }
    let bent = finish.shoulder + room * (1.0 - exp((finish.shoulder - light) / room));
    return select(light, bent, light > vec3<f32>(finish.shoulder));
}

fn encode_srgb(light: vec3<f32>) -> vec3<f32> {
    let curve = 1.055 * pow(light, vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(curve, light * 12.92, light <= vec3<f32>(0.0031308));
}

// Even noise in 0..1 that depends on the pixel only, so equal frames stay equal.
fn noise(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

// Writes encoded sRGB values.
@fragment
fn fs_finish(in: FullscreenVertex) -> @location(0) vec4<f32> {
    let pixel = in.position.xy;
    var light = textureLoad(scene, vec2<i32>(pixel), 0).rgb;
    if finish.bloom_strength > 0.0 {
        light += enlarged(in.uv) * finish.bloom_strength;
    }
    let offset = (pixel - finish.flash_center) / 620.0;
    light += finish.flash * (0.08 + 0.92 * exp(-dot(offset, offset)));

    // After the tone curve, so that neither bloom nor flash changes the colors of the texts.
    let text = textureLoad(overlay, vec2<i32>(pixel), 0);
    light = min(compress(light) * (1.0 - text.a) + text.rgb, vec3<f32>(1.0));

    // Turns bands in dark gradients into fine grain.
    let grain = vec3<f32>(
        noise(pixel),
        noise(pixel + vec2<f32>(47.0, 17.0)),
        noise(pixel + vec2<f32>(113.0, 71.0)),
    ) - 0.5;
    return vec4<f32>(encode_srgb(light) + grain * finish.grain / 255.0, 1.0);
}
