// Background and shapes, drawn in linear light. Outlines are smoothed with signed distances.
// Positions are in frame pixels: origin at the top left, y pointing down.

struct Material {
    // rgb, depth at which the core starts to fade
    core: vec4<f32>,
    // rgb, depth at which the core is gone
    body: vec4<f32>,
    // rgb, brightness of the rim
    halo: vec4<f32>,
    rim_from: f32,
    relief: f32,
    unused: vec2<f32>,
}

// A bar with round ends, relative to the center of its shape.
struct Arm {
    // Middle of the first round end, and the way from there to the second one.
    start: vec2<f32>,
    way: vec2<f32>,
    half_width: f32,
    unused: f32,
    unused_too: vec2<f32>,
}

struct Frame {
    size: vec2<f32>,
    shake: vec2<f32>,
    arena_center: vec2<f32>,
    background_radius: f32,
    arm_count: u32,
    background_center: vec4<f32>,
    background_middle: vec4<f32>,
    background_edge: vec4<f32>,
    materials: array<Material, MATERIAL_COUNT>,
    arms: array<Arm, MAX_ARMS>,
}

@group(0) @binding(0) var<uniform> frame: Frame;

// The visible picture and the light that feeds the bloom.
struct Targets {
    @location(0) color: vec4<f32>,
    @location(1) glow: vec4<f32>,
}

@vertex
fn vs_background(@builtin(vertex_index) vertex: u32) -> @builtin(position) vec4<f32> {
    // One triangle that covers the frame.
    let corner = vec2<f32>(f32((vertex << 1u) & 2u), f32(vertex & 2u));
    return vec4<f32>(corner * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_background(@builtin(position) position: vec4<f32>) -> Targets {
    let offset = position.xy - frame.arena_center - frame.shake;
    let distance = clamp(length(offset) / frame.background_radius, 0.0, 1.0);
    // Mixing square roots is close to what the eye sees as even steps.
    let inner = mix(
        sqrt(frame.background_center.rgb),
        sqrt(frame.background_middle.rgb),
        smoothstep(0.0, 0.55, distance),
    );
    let color = mix(inner, sqrt(frame.background_edge.rgb), smoothstep(0.35, 1.0, distance));

    var out: Targets;
    out.color = vec4<f32>(color * color, 1.0);
    out.glow = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    return out;
}

const RING: u32 = 0u;
const CAPSULE: u32 = 1u;
// All arms of the frame in one shape, which joins them without seams.
const ARMS: u32 = 2u;

struct Shape {
    @location(0) center: vec2<f32>,
    // Radius, length or reach, half of the line width.
    @location(1) size: vec2<f32>,
    // Angle, blur, opacity, glow.
    @location(2) options: vec4<f32>,
    @location(3) kind: u32,
    @location(4) material: u32,
}

struct ShapeVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) offset: vec2<f32>,
    @location(1) @interpolate(flat) size: vec2<f32>,
    @location(2) @interpolate(flat) options: vec4<f32>,
    @location(3) @interpolate(flat) kind: u32,
    @location(4) @interpolate(flat) material: u32,
}

@vertex
fn vs_shape(@builtin(vertex_index) vertex: u32, shape: Shape) -> ShapeVertex {
    // Triangle strip corners: (-1,-1), (1,-1), (-1,1), (1,1).
    let corner = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u)) * 2.0 - 1.0;
    // One extra pixel leaves room for the soft edge.
    let extent = shape.size.x + shape.size.y + shape.options.y + 1.0;
    let offset = corner * extent;
    let clip = (shape.center + frame.shake + offset) / frame.size * 2.0 - 1.0;

    var out: ShapeVertex;
    out.position = vec4<f32>(clip.x, -clip.y, 0.0, 1.0);
    out.offset = offset;
    out.size = shape.size;
    out.options = shape.options;
    out.kind = shape.kind;
    out.material = shape.material;
    return out;
}

struct Nearest {
    // From the nearest point of the center line.
    away: vec2<f32>,
    half_width: f32,
}

fn nearest(in: ShapeVertex) -> Nearest {
    var found: Nearest;
    found.away = in.offset;
    found.half_width = in.size.y;
    if in.kind == RING {
        if in.size.x > 0.0 {
            found.away *= 1.0 - in.size.x / max(length(in.offset), 0.001);
        }
    } else if in.kind == CAPSULE {
        let along = vec2<f32>(cos(in.options.x), sin(in.options.x));
        let reach = clamp(dot(in.offset, along), 0.0, max(in.size.x - in.size.y, 0.0));
        found.away -= along * reach;
    } else {
        var least = 1.0e9;
        for (var index = 0u; index < frame.arm_count; index++) {
            let arm = frame.arms[index];
            let from_start = in.offset - arm.start;
            let share = clamp(dot(from_start, arm.way) / max(dot(arm.way, arm.way), 0.001), 0.0, 1.0);
            let away = from_start - arm.way * share;
            let outside = length(away) - arm.half_width;
            if outside < least {
                least = outside;
                found.away = away;
                found.half_width = arm.half_width;
            }
        }
    }
    return found;
}

@fragment
fn fs_shape(in: ShapeVertex) -> Targets {
    let near = nearest(in);
    let away = near.away;
    let distance = length(away);
    let half_width = near.half_width;
    let blur = in.options.y;

    var coverage = clamp(0.5 - (distance - half_width) / max(2.0 * blur, 1.0), 0.0, 1.0);
    if blur > 0.5 {
        coverage = smoothstep(0.0, 1.0, coverage);
    }
    coverage *= in.options.z;

    let material = frame.materials[in.material];
    let depth = clamp(distance / half_width, 0.0, 1.0);
    let core = 1.0 - smoothstep(material.core.a, material.body.a, depth);
    let rim = mix(1.0, material.halo.a, smoothstep(material.rim_from, 1.0, depth));
    // Light from the upper left on a rounded surface.
    let facing = dot(away / max(distance, 0.001), vec2<f32>(-0.45, -0.89)) * depth;
    let color = mix(material.body.rgb, material.core.rgb, core) * rim
        * (1.0 + material.relief * facing);

    // Premultiplied alpha.
    var out: Targets;
    out.color = vec4<f32>(color, 1.0) * coverage;
    out.glow = vec4<f32>(material.halo.rgb * in.options.w, 1.0) * coverage;
    return out;
}
