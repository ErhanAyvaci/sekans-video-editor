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
    // 1 if `finishes` holds more about it at the same place.
    has_finish: f32,
    unused: f32,
}

// What light does on a polished, clear or printed material; nothing where the numbers are 0.
struct Finish {
    // Small sharp and large soft patch of light on the side of the lamp: rgb, radius
    glint: vec4<f32>,
    sheen: vec4<f32>,
    // Light that collects on the far side: rgb, depth where it starts
    bounce: vec4<f32>,
    // rgb, width in pixels
    stripe: vec4<f32>,
    // Color at the lower end of the shape: rgb, share
    low: vec4<f32>,
    // Opacity in the middle; the outline is always solid.
    opacity: f32,
    mirror: f32,
    sweep: f32,
    brush: f32,
    steps: f32,
    unused_1: f32,
    unused_2: f32,
    unused_3: f32,
}

// Colors of a metal where most and least light falls on it.
struct Surface {
    light: vec4<f32>,
    dark: vec4<f32>,
}

struct Machine {
    surfaces: array<Surface, SURFACE_COUNT>,
    // Glowing tube along the outline of a body: rgb and, first, half of its width.
    line_core: vec4<f32>,
    line_body: vec4<f32>,
    line_halo: vec4<f32>,
    // Light that a hot face throws on the metal behind it.
    warmth: vec4<f32>,
    bevel: f32,
    brush: f32,
    wear: f32,
    // Opacity of a body between its edges.
    opacity: f32,
    // Stripes around the rods: rgb, width in pixels
    stripe: vec4<f32>,
}

// A bar with round ends or a triangle with round corners, relative to the center of its shape.
struct Piece {
    // First end or corner, and the ways from there to the others.
    start: vec2<f32>,
    way: vec2<f32>,
    third: vec2<f32>,
    half_width: f32,
    is_triangle: f32,
}

struct Frame {
    size: vec2<f32>,
    shake: vec2<f32>,
    arena_center: vec2<f32>,
    background_radius: f32,
    arena_radius: f32,
    background_center: vec4<f32>,
    background_middle: vec4<f32>,
    background_edge: vec4<f32>,
    // rgb, strength
    pattern_ink: vec4<f32>,
    // Kind, and two numbers that depend on it.
    pattern: vec4<f32>,
    materials: array<Material, MATERIAL_COUNT>,
    machine: Machine,
    pieces: array<Piece, MAX_PIECES>,
    finishes: array<Finish, MATERIAL_COUNT>,
}

@group(0) @binding(0) var<uniform> frame: Frame;

// Whether finishes, patterns, stripes and clear bodies are drawn. Looks without any of them use a
// pipeline of their own: it is faster, and nothing added here can change their pictures.
override HAS_FINISHES: bool = false;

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

const PLAIN: u32 = 0u;
// Rays from the middle of the arena: their number.
const RAYS: u32 = 1u;
// Soft round lights of different sizes: size of the cell that each has for itself.
const BUBBLES: u32 = 2u;
// A brushed plate with a seam and rivets above and below: distance of the seams from the middle of
// the arena and from one rivet to the next.
const PLATE: u32 = 3u;
// A floor of tiles that reaches from below the frame to a horizon: number of tiles across, and
// the height of the horizon below the middle of the arena.
const TILES: u32 = 4u;

// How much of the ink is seen at a place relative to the middle of the arena. Below 0 the color
// moves away from the ink.
fn pattern_at(place: vec2<f32>) -> f32 {
    switch u32(frame.pattern.x) {
        case RAYS: {
            let distance = length(place);
            let turn = atan2(place.y, place.x) / 6.2831853 * frame.pattern.y;
            // Pixels from the nearest edge of a ray.
            let part = (abs(fract(turn) - 0.5) - 0.25) * distance * 6.2831853 / frame.pattern.y;
            return clamp(part + 0.5, 0.0, 1.0);
        }
        case BUBBLES: {
            var light = 0.0;
            // No light reaches further than half a cell from its middle.
            let home = floor(place / frame.pattern.y - 0.5);
            for (var index = 0u; index < 4u; index++) {
                let cell = home + vec2<f32>(f32(index & 1u), f32(index >> 1u));
                let chance = hash(cell + vec2<f32>(71.0, 37.0));
                let spot = vec2<f32>(hash(cell + vec2<f32>(130.0, 210.0)), hash(cell + vec2<f32>(290.0, 170.0)));
                let radius = frame.pattern.y * (0.12 + 0.38 * chance * chance);
                let share = length(place - (cell + spot) * frame.pattern.y) / radius;
                let disc = 1.0 - smoothstep(0.86, 1.0, share);
                light += disc * (0.35 + 0.65 * share * share) * (0.35 + 0.65 * (1.0 - chance));
            }
            return min(light, 1.0);
        }
        case PLATE: {
            let fine = noise(place * vec2<f32>(0.005, 0.42) + vec2<f32>(900.0, 1300.0));
            // The lamp shines across the plate in one broad band.
            let from_band = dot(place, vec2<f32>(0.89, -0.45)) / 330.0 + 0.9;
            let light = 0.25 + 0.17 * fine + 0.75 * exp(-from_band * from_band);
            let above_seam = abs(place.y) - frame.pattern.y;
            let seam = 0.35 * stroke(above_seam * sign(place.y) - 2.5, 1.0) - 1.3 * stroke(above_seam, 1.6);
            let gap = frame.pattern.z;
            let across = place.x - round(place.x / gap) * gap;
            let from_rivet = vec2<f32>(across, (above_seam - 38.0) * sign(place.y));
            let distance = length(from_rivet);
            let rivet = clamp(11.5 - distance, 0.0, 1.0);
            let shade = -0.9 * clamp(1.0 - abs(distance - 12.0) / 3.0, 0.0, 1.0);
            let dome = 0.5 + 1.3 * dot(from_rivet, LIGHT) / 11.0;
            return mix(light + seam + shade, dome, rivet);
        }
        case TILES: {
            let below = place.y - frame.pattern.z;
            if below <= 1.0 {
                // A few square stars in the sky.
                let cell = floor(place / 116.0);
                let spot = (0.1 + 0.8 * vec2<f32>(hash(cell + 330.0), hash(cell + vec2<f32>(510.0, 90.0)))) * 116.0;
                let from_star = abs(place - floor((cell * 116.0 + spot) / 4.0) * 4.0);
                let is_star = max(from_star.x, from_star.y) < 4.0 && hash(cell + 770.0) > 0.45;
                return select(0.0, 0.4 + hash(cell + 40.0), is_star);
            }
            let far = 900.0 / below;
            // Pixels from the nearest line of either direction, thinner far away.
            let across = place.x * far * frame.pattern.y / 1080.0;
            let from_across = abs(fract(across) - 0.5) / (far * frame.pattern.y / 1080.0);
            let from_along = abs(fract(2.2 * far) - 0.5) / (2.2 * far / below);
            let width = clamp(3.4 / far, 0.6, 4.0);
            let lines = max(
                clamp(width + 0.5 - from_across, 0.0, 1.0),
                clamp(width + 0.5 - from_along, 0.0, 1.0),
            );
            return lines * smoothstep(30.0, 420.0, below);
        }
        default: { return 0.0; }
    }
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
    var color = mix(inner, sqrt(frame.background_edge.rgb), smoothstep(0.35, 1.0, distance));
    if HAS_FINISHES && frame.pattern.x > 0.0 {
        let ink = frame.pattern_ink.a * pattern_at(offset);
        color = max(mix(color, sqrt(frame.pattern_ink.rgb), ink), vec3<f32>(0.0));
    }

    var out: Targets;
    out.color = vec4<f32>(color * color, 1.0);
    out.glow = vec4<f32>(0.0, 0.0, 0.0, 1.0);
    return out;
}

const RING: u32 = 0u;
const CAPSULE: u32 = 1u;
// Several pieces in one shape, which joins them without seams.
const UNION: u32 = 2u;
const ELLIPSE: u32 = 3u;
// The kinds from here on are made of metal.
const BODY: u32 = 4u;
const ROD: u32 = 5u;
const BASE: u32 = 6u;

// Direction towards the light, which comes from the upper left.
const LIGHT: vec2<f32> = vec2<f32>(-0.45, -0.89);

struct Shape {
    @location(0) center: vec2<f32>,
    // Radius, length or reach, half of the line width.
    @location(1) size: vec2<f32>,
    // Angle, blur, opacity, glow.
    @location(2) options: vec4<f32>,
    // Heat, and three numbers that depend on the kind.
    @location(3) details: vec4<f32>,
    // First piece, number of pieces.
    @location(4) pieces: vec2<u32>,
    // Kind, material, material when hot.
    @location(5) kinds: vec3<u32>,
}

struct ShapeVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) offset: vec2<f32>,
    @location(1) @interpolate(flat) size: vec2<f32>,
    @location(2) @interpolate(flat) options: vec4<f32>,
    @location(3) @interpolate(flat) details: vec4<f32>,
    @location(4) @interpolate(flat) pieces: vec2<u32>,
    @location(5) @interpolate(flat) kinds: vec3<u32>,
    @location(6) from_arena_center: vec2<f32>,
}

// `place` along and across a direction.
fn turned(place: vec2<f32>, along: vec2<f32>) -> vec2<f32> {
    return along * place.x + vec2<f32>(-along.y, along.x) * place.y;
}

@vertex
fn vs_shape(@builtin(vertex_index) vertex: u32, shape: Shape) -> ShapeVertex {
    // Triangle strip corners: (-1,-1), (1,-1), (-1,1), (1,1).
    let corner = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u)) * 2.0 - 1.0;
    // One extra pixel leaves room for the soft edge.
    let room = shape.options.y + 1.0;
    var offset = corner * (shape.size.x + shape.size.y + room);
    // Long straight shapes leave most of a square empty.
    let first = frame.pieces[shape.pieces.x];
    if shape.kinds.x == ROD {
        let along = vec2<f32>(cos(shape.options.x), sin(shape.options.x));
        offset = turned(corner * (shape.size + room), along);
    } else if shape.pieces.y == 1u && first.is_triangle == 0.0 {
        let long = length(first.way);
        let along = select(vec2<f32>(1.0, 0.0), first.way / max(long, 0.001), long > 0.001);
        offset = first.start + first.way / 2.0
            + turned(corner * (vec2<f32>(long / 2.0, 0.0) + first.half_width + room), along);
    }
    let clip = (shape.center + frame.shake + offset) / frame.size * 2.0 - 1.0;

    var out: ShapeVertex;
    out.position = vec4<f32>(clip.x, -clip.y, 0.0, 1.0);
    out.offset = offset;
    out.size = shape.size;
    out.options = shape.options;
    out.details = shape.details;
    out.pieces = shape.pieces;
    out.kinds = shape.kinds;
    out.from_arena_center = shape.center + offset - frame.arena_center;
    return out;
}

struct Nearest {
    // From the nearest point of the center line.
    away: vec2<f32>,
    // Length of that, or what comes closest to it.
    distance: f32,
    half_width: f32,
    // Direction of the center line, or 0 for a point.
    along: vec2<f32>,
    // Pixels along the center line and across it.
    place: vec2<f32>,
}

fn cross_of(a: vec2<f32>, b: vec2<f32>) -> f32 {
    return a.x * b.y - a.y * b.x;
}

// Way from the nearest point of a line to `point`.
fn away_from_line(point: vec2<f32>, start: vec2<f32>, way: vec2<f32>) -> vec2<f32> {
    let from_start = point - start;
    let share = clamp(dot(from_start, way) / max(dot(way, way), 0.001), 0.0, 1.0);
    return from_start - way * share;
}

// Outward direction and distance from the outline of a piece, negative inside.
fn outside_of(piece: Piece, point: vec2<f32>) -> vec3<f32> {
    var away = away_from_line(point, piece.start, piece.way);
    if piece.is_triangle > 0.0 {
        let second = piece.start + piece.way;
        let third = piece.start + piece.third;
        for (var side = 0u; side < 2u; side++) {
            let start = select(third, second, side == 0u);
            let other = away_from_line(point, start, select(piece.start, third, side == 0u) - start);
            if dot(other, other) < dot(away, away) {
                away = other;
            }
        }
        let turns = vec3<f32>(
            cross_of(piece.way, point - piece.start),
            cross_of(third - second, point - second),
            cross_of(-piece.third, point - third),
        );
        // Without an area nothing is inside.
        let has_area = abs(cross_of(piece.way, piece.third)) > 0.01;
        if has_area && (all(turns >= vec3<f32>(0.0)) || all(turns <= vec3<f32>(0.0))) {
            let depth = length(away);
            return vec3<f32>(-away / max(depth, 0.001), -depth - piece.half_width);
        }
    }
    let distance = length(away);
    return vec3<f32>(away / max(distance, 0.001), distance - piece.half_width);
}

fn nearest(in: ShapeVertex) -> Nearest {
    let kind = in.kinds.x;
    var found: Nearest;
    found.away = in.offset;
    found.half_width = in.size.y;
    if kind == RING {
        if in.size.x > 0.0 {
            let outward = in.offset / max(length(in.offset), 0.001);
            found.away *= 1.0 - in.size.x / max(length(in.offset), 0.001);
            found.along = vec2<f32>(-outward.y, outward.x);
            found.place = vec2<f32>(atan2(outward.y, outward.x) * in.size.x, dot(found.away, outward));
        }
    } else if kind == CAPSULE {
        let along = vec2<f32>(cos(in.options.x), sin(in.options.x));
        let reach = clamp(dot(in.offset, along), 0.0, max(in.size.x - in.size.y, 0.0));
        found.away -= along * reach;
        found.along = along;
        found.place = vec2<f32>(dot(in.offset, along), dot(found.away, vec2<f32>(-along.y, along.x)));
    } else if kind == ELLIPSE {
        let along = vec2<f32>(cos(in.options.x), sin(in.options.x));
        let place = vec2<f32>(dot(in.offset, along), dot(in.offset, vec2<f32>(-along.y, along.x)));
        // Close to the true distance near the outline, which is all that matters.
        let share = length(place / in.size);
        let slope = length(place / (in.size * in.size));
        let outside = share * (share - 1.0) / max(slope, 0.0001);
        found.half_width = in.size.x;
        found.distance = select(share, 1.0 + outside / in.size.x, share > 0.5) * in.size.x;
        return found;
    } else {
        var least = 1.0e9;
        for (var index = in.pieces.x; index < in.pieces.x + in.pieces.y; index++) {
            let piece = frame.pieces[index];
            let outside = outside_of(piece, in.offset);
            if outside.z < least {
                least = outside.z;
                found.half_width = max(piece.half_width, 0.5);
                found.away = outside.xy * max(outside.z + found.half_width, 0.0);
                let long = length(piece.way);
                found.along = select(vec2<f32>(0.0), piece.way / max(long, 0.001), long > 0.5);
                let from_start = in.offset - piece.start;
                found.place = vec2<f32>(
                    dot(from_start, found.along),
                    dot(from_start, vec2<f32>(-found.along.y, found.along.x)),
                );
            }
        }
    }
    found.distance = length(found.away);
    return found;
}

// The kinds without a surface of metal.
fn shaded(in: ShapeVertex) -> Targets {
    let near = nearest(in);
    let away = near.away;
    let distance = near.distance;
    let half_width = near.half_width;
    let blur = in.options.y;

    var coverage = clamp(0.5 - (distance - half_width) / max(2.0 * blur, 1.0), 0.0, 1.0);
    if blur > 0.5 {
        coverage = smoothstep(0.0, 1.0, coverage);
    }
    coverage *= in.options.z;

    let depth = clamp(distance / half_width, 0.0, 1.0);
    let facing = dot(away / max(length(away), 0.001), LIGHT) * depth;
    if HAS_FINISHES && frame.materials[in.kinds.y].has_finish > 0.0 {
        return finished(in, near, depth, facing, coverage);
    }
    var light = surface_of(frame.materials[in.kinds.y], depth, facing);
    var halo = frame.materials[in.kinds.y].halo.rgb;
    let heat = in.details.x;
    if heat > 0.0 {
        light = mix(light, surface_of(frame.materials[in.kinds.z], depth, facing), heat);
        halo = mix(halo, frame.materials[in.kinds.z].halo.rgb, heat);
    }

    // Premultiplied alpha.
    var out: Targets;
    out.color = vec4<f32>(light, 1.0) * coverage;
    out.glow = vec4<f32>(halo * in.options.w, 1.0) * coverage;
    return out;
}

// Light from the upper left on a rounded surface.
fn surface_of(material: Material, depth: f32, facing: f32) -> vec3<f32> {
    let core = 1.0 - smoothstep(material.core.a, material.body.a, depth);
    let rim = mix(1.0, material.halo.a, smoothstep(material.rim_from, 1.0, depth));
    return mix(material.body.rgb, material.core.rgb, core) * rim * (1.0 + material.relief * facing);
}

// 0 and 1 in turns of this width along `place`, slanted like the stripes of a candy cane.
fn striped(place: vec2<f32>, width: f32) -> f32 {
    let from_edge = (abs(fract((place.x + place.y) / (2.0 * width)) - 0.5) - 0.25) * 2.0 * width;
    return clamp(from_edge * 0.707 + 0.5, 0.0, 1.0);
}

// Room as a polished surface shows it: bright sky, a sharp dark horizon and a dim ground.
// `outside` is the part of the normal in the plane of the picture.
fn mirrored(outside: vec2<f32>) -> f32 {
    let aside = dot(outside, vec2<f32>(-LIGHT.y, LIGHT.x));
    // The horizon bends around a ball.
    let height = dot(outside, LIGHT) - 0.5 * aside * aside + 0.22;
    let sky = mix(1.5, 0.72, clamp(1.25 * height, 0.0, 1.0));
    let ground = mix(0.18, 1.05, clamp(-1.5 * height, 0.0, 1.0));
    return mix(ground, sky, smoothstep(-0.2, 0.1, height));
}

// Premultiplied color of a material with a finish.
fn finish_of(index: u32, in: ShapeVertex, near: Nearest, depth: f32, facing: f32) -> vec4<f32> {
    var material = frame.materials[index];
    let finish = frame.finishes[index];
    let low = finish.low.a * clamp(0.5 + 0.5 * in.offset.y / (in.size.x + in.size.y), 0.0, 1.0);
    var paint = vec4<f32>(finish.low.rgb, low);
    if finish.stripe.a > 0.0 {
        var width = finish.stripe.a;
        if in.kinds.x == RING && in.size.x > 0.0 {
            // A whole number of stripes, so that they meet.
            let half_turn = 3.14159265 * in.size.x;
            width = half_turn / max(round(half_turn / width), 1.0);
        }
        paint = mix(paint, vec4<f32>(finish.stripe.rgb, 1.0), striped(near.place, width));
    }
    material.core = vec4<f32>(mix(material.core.rgb, paint.rgb, paint.a), material.core.a);
    material.body = vec4<f32>(mix(material.body.rgb, paint.rgb, paint.a), material.body.a);

    let stepped = mix(facing, clamp(round(1.4 * facing), -1.0, 1.0), finish.steps);
    var light = surface_of(material, depth, stepped);
    // Part of the normal in the plane of the picture.
    let outside = near.away / max(length(near.away), 0.001) * depth;
    light *= mix(1.0, mirrored(outside), finish.mirror);
    if finish.brush > 0.0 {
        light *= 1.0 + finish.brush * noise(near.place * vec2<f32>(0.03, 0.8) + vec2<f32>(400.0, 600.0));
    }
    if finish.sweep > 0.0 {
        // Turned metal shines in wedges.
        let outward = in.offset / max(length(in.offset), 0.001);
        let main = abs(dot(outward, LIGHT));
        let other = abs(dot(outward, vec2<f32>(0.95, -0.31)));
        light *= 1.0 + finish.sweep * (pow(main, 10.0) + 0.45 * pow(other, 14.0) - 0.25);
    }

    // A long shape shows the lamp along its whole length.
    let lamp = LIGHT - near.along * dot(LIGHT, near.along);
    let glint = 1.0 - smoothstep(0.55 * finish.glint.a, finish.glint.a + 0.001, length(outside - 0.5 * lamp));
    let sheen = 1.0 - smoothstep(0.2 * finish.sheen.a, finish.sheen.a + 0.001, length(outside - 0.42 * lamp));
    let away_from_lamp = max(-facing / max(depth, 0.001), 0.0);
    let bounce = away_from_lamp * smoothstep(finish.bounce.a, 1.0, depth);
    let shine = finish.glint.rgb * glint + finish.sheen.rgb * sheen + finish.bounce.rgb * bounce;
    let opacity = mix(finish.opacity, 1.0, smoothstep(material.rim_from, 1.0, depth));
    return vec4<f32>(light * opacity + shine, opacity);
}

fn finished(in: ShapeVertex, near: Nearest, depth: f32, facing: f32, coverage: f32) -> Targets {
    var color = finish_of(in.kinds.y, in, near, depth, facing);
    var halo = frame.materials[in.kinds.y].halo.rgb;
    let heat = in.details.x;
    if heat > 0.0 {
        color = mix(color, finish_of(in.kinds.z, in, near, depth, facing), heat);
        halo = mix(halo, frame.materials[in.kinds.z].halo.rgb, heat);
    }
    return Targets(color * coverage, vec4<f32>(halo * in.options.w, 1.0) * coverage);
}

fn hash(cell: vec2<f32>) -> f32 {
    let mixed = fract(cell * vec2<f32>(0.1031, 0.1130));
    let more = mixed + dot(mixed, mixed.yx + 33.33);
    return fract((more.x + more.y) * more.x * 7.31);
}

// Smooth random values in -1..1.
fn noise(place: vec2<f32>) -> f32 {
    let cell = floor(place);
    let part = place - cell;
    let blend = part * part * (3.0 - 2.0 * part);
    let upper = mix(hash(cell), hash(cell + vec2<f32>(1.0, 0.0)), blend.x);
    let lower = mix(hash(cell + vec2<f32>(0.0, 1.0)), hash(cell + vec2<f32>(1.0, 1.0)), blend.x);
    return mix(upper, lower, blend.y) * 2.0 - 1.0;
}

// Fine lines along the first axis.
fn brushed(place: vec2<f32>) -> f32 {
    let fine = noise(place * vec2<f32>(0.011, 0.47) + vec2<f32>(200.0, 300.0));
    let wide = noise(place * vec2<f32>(0.004, 0.13) + vec2<f32>(500.0, 700.0));
    return 1.0 + frame.machine.brush * (0.6 * fine + 0.4 * wide);
}

// 1 on a line of this half width around 0, with soft edges.
fn stroke(distance: f32, half_width: f32) -> f32 {
    return clamp(half_width + 0.5 - abs(distance), 0.0, 1.0);
}

// A bolt with a socket in a countersunk hole. `place` is from its middle.
fn bolted(color: vec3<f32>, surface: Surface, place: vec2<f32>, radius: f32) -> vec3<f32> {
    let distance = length(place);
    let hole = clamp(1.35 * radius + 0.5 - distance, 0.0, 1.0);
    let head = clamp(radius + 0.5 - distance, 0.0, 1.0);
    let socket = clamp(0.45 * radius + 0.5 - distance, 0.0, 1.0);
    let facing = dot(place / radius, LIGHT);
    var bolt = mix(surface.dark.rgb * 0.45, mix(surface.dark.rgb, surface.light.rgb * 1.1, 0.5 + 0.5 * facing), head);
    bolt = mix(bolt, surface.dark.rgb * 0.4, socket);
    return mix(color, bolt, hole);
}

// Light and dark side of a groove. `distance` is across it, towards the light when negative.
fn grooved(color: vec3<f32>, distance: f32) -> vec3<f32> {
    return color * (1.0 - 0.55 * stroke(distance, 0.9)) * (1.0 + 0.22 * stroke(distance - 2.2, 0.8));
}

fn nothing() -> Targets {
    return Targets(vec4<f32>(0.0), vec4<f32>(0.0));
}

fn rod(in: ShapeVertex) -> Targets {
    let along = vec2<f32>(cos(in.options.x), sin(in.options.x));
    let across = vec2<f32>(-along.y, along.x);
    let place = vec2<f32>(dot(in.offset, along), dot(in.offset, across));
    let beyond = abs(place) - in.size;
    // Ends at the circle.
    let outside = max(max(beyond.x, beyond.y), length(in.from_arena_center) - frame.arena_radius);
    let blur = in.options.y;
    var coverage = clamp(0.5 - outside / max(2.0 * blur, 1.0), 0.0, 1.0);
    if coverage <= 0.0 {
        return nothing();
    }
    if blur > 0.5 {
        // A shadow.
        coverage = smoothstep(0.0, 1.0, coverage) * in.options.z;
        var shadow: Targets;
        shadow.color = vec4<f32>(frame.materials[in.kinds.y].body.rgb, 1.0) * coverage;
        shadow.glow = vec4<f32>(0.0, 0.0, 0.0, 1.0) * coverage;
        return shadow;
    }

    let surface = frame.machine.surfaces[in.kinds.y];
    // Reflection of the light along the side that faces it.
    let share = clamp(place.y / in.size.y, -1.0, 1.0) * select(-1.0, 1.0, dot(across, LIGHT) >= 0.0);
    let bright = 0.8 * exp(-pow((share - 0.36) * 3.6, 2.0)) + 0.2 * exp(-pow((share + 0.55) * 5.0, 2.0));
    var color = mix(surface.dark.rgb, surface.light.rgb, bright + 0.16 + 0.1 * share);
    if HAS_FINISHES && frame.machine.stripe.a > 0.0 {
        let stripe = frame.machine.stripe.rgb * (0.55 + 0.6 * bright);
        color = mix(color, stripe, striped(place, frame.machine.stripe.a));
    }
    color *= 1.0 + 1.2 * in.details.y;
    // A dark contour keeps it apart from the floor.
    color *= 1.0 - 0.6 * smoothstep(-2.6, -0.8, beyond.y);
    // Edge of a ring.
    if in.details.y > 0.0 {
        color *= 1.0 - 0.45 * stroke(beyond.x + 0.5, 1.0);
    }
    let line = frame.machine.line_body.rgb * smoothstep(-2.4, -0.6, max(beyond.x, beyond.y)) * 0.3;
    color += line * step(0.001, frame.machine.line_core.a);

    coverage *= in.options.z;
    var out: Targets;
    out.color = vec4<f32>(color, 1.0) * coverage;
    out.glow = vec4<f32>(0.0, 0.0, 0.0, 1.0) * coverage;
    return out;
}

fn body(in: ShapeVertex) -> Targets {
    let machine = frame.machine;
    let surface = machine.surfaces[in.kinds.y];
    var least = vec3<f32>(0.0, 0.0, 1.0e9);
    for (var index = in.pieces.x; index < in.pieces.x + in.pieces.y; index++) {
        let outside = outside_of(frame.pieces[index], in.offset);
        if outside.z < least.z {
            least = outside;
        }
    }
    let depth = -least.z;
    let coverage = clamp(0.5 + depth, 0.0, 1.0) * in.options.z;
    if coverage <= 0.0 {
        return nothing();
    }

    let along = vec2<f32>(cos(in.options.x), sin(in.options.x));
    let across = vec2<f32>(-along.y, along.x);
    // Along the plate and away from its face.
    let place = vec2<f32>(dot(in.offset, along), dot(in.offset, across));
    let half_plate = in.size.y;
    let half_length = in.details.y;

    // Brighter towards the light.
    let height = dot(in.offset, LIGHT) / (in.size.x + in.size.y);
    var color = mix(surface.dark.rgb, surface.light.rgb, clamp(0.6 + 0.55 * height, 0.0, 1.0));
    color *= brushed(place);

    var from_face = 1.0e4;
    if half_length > 0.0 {
        let above = place.y - half_plate;
        if above > 0.0 {
            // What stands on the plate lies deeper and is stiffened by upright ribs.
            color *= 0.8;
            let gap = 0.36 * half_length;
            let from_rib = abs(place.x) - round(abs(place.x) / gap) * gap;
            let side = from_rib * sign(place.x) * select(-1.0, 1.0, dot(along, LIGHT) >= 0.0);
            let half_rib = clamp(0.045 * half_length, 1.0, 5.0);
            let rib = clamp(half_rib + 0.5 - abs(from_rib), 0.0, 1.0);
            let shade = 0.3 * exp(-max(-side - half_rib, 0.0) / 5.0) * step(side, 0.0);
            color *= mix(1.0 - shade, 1.28 + 0.2 * side / half_rib, rib);
        }
        // The socket of the piston, a round column that stands on the plate.
        let from_socket = (place.x - in.details.z) / max(in.details.w, 0.001);
        if above > 0.0 && in.details.w > 1.0 && depth > 1.0 {
            let share = clamp(from_socket, -1.0, 1.0) * select(-1.0, 1.0, dot(along, LIGHT) >= 0.0);
            let bright = exp(-pow((share - 0.35) * 2.0, 2.0));
            let column = mix(surface.dark.rgb * 0.95, surface.light.rgb * 1.1, bright) * brushed(place.yx);
            color = mix(color, column, clamp((1.0 - abs(from_socket)) * in.details.w + 0.5, 0.0, 1.0));
            // Its shadow on the body.
            color *= 1.0 - 0.4 * exp(-max(abs(from_socket) - 1.0, 0.0) * in.details.w / 5.0)
                * step(1.0, abs(from_socket));
        }
        // Foot of the socket.
        if above > 0.0 && in.details.w > 1.0 {
            let foot = min(0.5 * in.details.w, 9.0);
            let from_foot = vec2<f32>(abs(place.x - in.details.z) - 1.55 * in.details.w, above - foot);
            let inside = clamp(0.5 - max(from_foot.x, from_foot.y), 0.0, 1.0);
            let flange = mix(surface.dark.rgb, surface.light.rgb, 0.85 + 0.25 * above / foot);
            color = mix(color, flange, inside);
            color *= 1.0 - 0.4 * stroke(max(from_foot.x, from_foot.y), 0.8);
        }
        // The seam between the plate and what stands on it.
        let towards_light = select(-1.0, 1.0, dot(across, LIGHT) < 0.0);
        if depth > 2.0 {
            color = grooved(color, above * towards_light);
        }

        let bolt = min(0.27 * half_plate, 8.0);
        if bolt > 1.6 {
            let gaps = max(floor(2.0 * half_length / 92.0 + 0.5), select(1.0, 0.0, half_length < 2.0 * bolt));
            let gap = 2.0 * half_length / max(gaps, 1.0);
            let nearest = select(0.0, clamp(round((place.x + half_length) / gap), 0.0, gaps) * gap - half_length, gaps > 0.0);
            let from_bolt = in.offset - along * nearest;
            color = bolted(color, surface, from_bolt, bolt);
        }

        // Scratches next to the face.
        let warm = min(13.0, 0.6 * half_plate);
        from_face = max(place.y + half_plate, 0.0);
        let scratch = smoothstep(0.35, 0.75, noise(place * vec2<f32>(0.31, 0.045) + vec2<f32>(90.0, 40.0)));
        color *= 1.0 - machine.wear * scratch * exp(-from_face / (0.45 * half_plate));
        from_face += max(abs(place.x) - half_length, 0.0);
        color += machine.warmth.rgb * in.details.x * exp(-from_face / warm);
    }

    // Slanted edge.
    let bevel = min(7.0, 0.3 * half_plate);
    let slant = clamp(bevel + 0.5 - depth, 0.0, 1.0);
    color *= 1.0 + machine.bevel * dot(least.xy, LIGHT) * slant - 0.25 * stroke(depth - bevel, 0.6);

    var glow = vec3<f32>(0.0);
    let line_width = min(machine.line_core.a, 0.32 * half_plate);
    if line_width > 0.0 {
        let share = clamp(abs(depth - line_width) / line_width, 0.0, 1.0);
        let line = mix(machine.line_body.rgb, machine.line_core.rgb, 1.0 - smoothstep(0.0, 0.62, share));
        let strength = 1.0 - smoothstep(0.7, 1.0, share);
        // Blue and orange light would add up to pink, so the tube turns orange with the face.
        let hot = in.details.x * exp(-pow(from_face / min(12.0, 0.55 * half_plate), 2.0));
        color = mix(color, mix(line, machine.warmth.rgb, hot), strength);
        glow = mix(machine.line_halo.rgb, machine.warmth.rgb, hot) * strength;
    }

    var out: Targets;
    out.color = vec4<f32>(color, 1.0) * coverage;
    out.glow = vec4<f32>(glow, 1.0) * coverage;
    if HAS_FINISHES && machine.opacity < 1.0 {
        out.color *= mix(machine.opacity, 1.0, 1.0 - smoothstep(0.4 * bevel, bevel + 1.0, depth));
    }
    return out;
}

fn base(in: ShapeVertex) -> Targets {
    let machine = frame.machine;
    let surface = machine.surfaces[in.kinds.y];
    let top = in.details.y;
    let depth = in.offset.y - top;
    let outside = max(length(in.offset) - in.size.y, -depth);
    let coverage = clamp(0.5 - outside, 0.0, 1.0) * in.options.z;
    if coverage <= 0.0 {
        return nothing();
    }

    let height = max(in.size.y - top, 1.0);
    let slab = min(32.0, 0.35 * height);
    let x = in.offset.x;
    // A bright slab on a darker foot with ribs.
    var color = mix(surface.light.rgb, surface.dark.rgb, 0.15 + 0.3 * depth / slab) * brushed(in.offset);
    if depth > slab {
        let below = (depth - slab) / (height - slab);
        color = mix(surface.dark.rgb, surface.light.rgb, 0.3 * (1.0 - below)) * brushed(in.offset.yx);
        let gap = 66.0;
        let from_rib = x - round(x / gap) * gap;
        let rib = clamp(9.0 - abs(from_rib) + 0.5, 0.0, 1.0);
        color *= mix(0.72, 1.12 - 0.035 * from_rib, rib);
        // Shadow of the slab.
        color *= 1.0 - 0.5 * exp(-(depth - slab) / 7.0);
    } else {
        let gap = 92.0;
        let from_bolt = vec2<f32>(x - (floor(x / gap) + 0.5) * gap, depth - 0.58 * slab);
        color = bolted(color, surface, from_bolt, min(0.17 * slab, 6.0));
    }
    color = grooved(color, depth - slab);
    let beside = max(max(in.details.z - x, x - in.details.w), 0.0);
    color += machine.warmth.rgb * in.details.x * exp(-(max(depth, 0.0) + beside) / 13.0);

    var out: Targets;
    out.color = vec4<f32>(color, 1.0) * coverage;
    out.glow = vec4<f32>(0.0, 0.0, 0.0, 1.0) * coverage;
    return out;
}

@fragment
fn fs_shape(in: ShapeVertex) -> Targets {
    switch in.kinds.x {
        case BODY: { return body(in); }
        case ROD: { return rod(in); }
        case BASE: { return base(in); }
        default: { return shaded(in); }
    }
}
