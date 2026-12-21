// A Gaussian glow around a rounded rectangle, evaluated per pixel.
// iced sets the viewport to the primitive bounds, so one quad spanning clip
// space covers them; the fragment position is in physical framebuffer pixels.

struct Instance {
    // Glowing shape in physical pixels: left, top, right, bottom
    @location(0) shape: vec4<f32>,
    // Corner radius and Gaussian standard deviation, in physical pixels
    @location(1) params: vec4<f32>,
    // Premultiplied colour
    @location(2) color: vec4<f32>,
}

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) shape: vec4<f32>,
    @location(1) params: vec4<f32>,
    @location(2) color: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> Varyings {
    let corner = vec2<f32>(f32(index & 1u), f32((index >> 1u) & 1u));
    var out: Varyings;
    out.position = vec4<f32>(corner.x * 2.0 - 1.0, 1.0 - corner.y * 2.0, 0.0, 1.0);
    out.shape = instance.shape;
    out.params = instance.params;
    out.color = instance.color;
    return out;
}

fn rounded_rect_distance(point: vec2<f32>, shape: vec4<f32>, radius: f32) -> f32 {
    let center = (shape.xy + shape.zw) * 0.5;
    let half = max((shape.zw - shape.xy) * 0.5, vec2<f32>(0.0));
    let r = min(radius, min(half.x, half.y));
    let q = abs(point - center) - half + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Abramowitz and Stegun 7.1.27, absolute error below 5e-4
fn erf(x: f32) -> f32 {
    let a = abs(x);
    let t = 1.0 + (0.278393 + (0.230389 + 0.000972 * a + 0.078108 * a * a) * a) * a;
    let t2 = t * t;
    return sign(x) * (1.0 - 1.0 / (t2 * t2));
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let distance = rounded_rect_distance(in.position.xy, in.shape, in.params.x);
    let sigma = max(in.params.y, 0.001);
    let coverage = 0.5 * (1.0 - erf(distance / (sigma * 1.41421356)));
    return in.color * coverage;
}
