// Instanced circles whose edges are anti-aliased with a signed distance field.
// Positions are in frame pixels: origin at the top left, y pointing down.

override frame_width: f32;
override frame_height: f32;

struct Instance {
    @location(0) center: vec2<f32>,
    @location(1) radius: f32,
    // Half of the outline width; negative for a filled circle.
    @location(2) half_stroke: f32,
    // Linear light, not sRGB.
    @location(3) color: vec4<f32>,
}

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) offset: vec2<f32>,
    @location(1) @interpolate(flat) radius: f32,
    @location(2) @interpolate(flat) half_stroke: f32,
    @location(3) @interpolate(flat) color: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) vertex: u32, instance: Instance) -> VertexOutput {
    // Triangle strip corners: (-1,-1), (1,-1), (-1,1), (1,1).
    let corner = vec2<f32>(f32(vertex & 1u), f32(vertex >> 1u)) * 2.0 - 1.0;
    // One extra pixel leaves room for the soft edge.
    let extent = instance.radius + max(instance.half_stroke, 0.0) + 1.0;
    let offset = corner * extent;
    let pixel = instance.center + offset;

    var out: VertexOutput;
    out.position = vec4<f32>(
        pixel.x / frame_width * 2.0 - 1.0,
        1.0 - pixel.y / frame_height * 2.0,
        0.0,
        1.0,
    );
    out.offset = offset;
    out.radius = instance.radius;
    out.half_stroke = instance.half_stroke;
    out.color = instance.color;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    var distance = length(in.offset) - in.radius;
    if in.half_stroke >= 0.0 {
        distance = abs(distance) - in.half_stroke;
    }
    let coverage = clamp(0.5 - distance, 0.0, 1.0);
    // Premultiplied alpha.
    return in.color * coverage;
}
