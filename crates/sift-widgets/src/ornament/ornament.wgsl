// Atlas-textured ornament quads. The atlas stores highlight-ink coverage in
// red and base-ink coverage in green; each instance tints them.

@group(0) @binding(0) var atlas: texture_2d<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;

struct Instance {
    // Clip-space rectangle: left, top, right, bottom
    @location(0) rect: vec4<f32>,
    // Atlas UV origin and its step across the quad's width
    @location(1) uv_s: vec4<f32>,
    // UV step across the quad's height, then opacity at the left and right
    @location(2) uv_t_alpha: vec4<f32>,
    // Premultiplied highlight and base colours
    @location(3) highlight: vec4<f32>,
    @location(4) base: vec4<f32>,
}

struct Varyings {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) alpha: f32,
    @location(2) highlight: vec4<f32>,
    @location(3) base: vec4<f32>,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32, instance: Instance) -> Varyings {
    // Triangle strip corners: (0, 0), (1, 0), (0, 1), (1, 1)
    let s = f32(index & 1u);
    let t = f32((index >> 1u) & 1u);
    var out: Varyings;
    out.position = vec4<f32>(
        mix(instance.rect.x, instance.rect.z, s),
        mix(instance.rect.y, instance.rect.w, t),
        0.0,
        1.0,
    );
    out.uv = instance.uv_s.xy + s * instance.uv_s.zw + t * instance.uv_t_alpha.xy;
    out.alpha = mix(instance.uv_t_alpha.z, instance.uv_t_alpha.w, s);
    out.highlight = instance.highlight;
    out.base = instance.base;
    return out;
}

@fragment
fn fs_main(in: Varyings) -> @location(0) vec4<f32> {
    let mask = textureSample(atlas, atlas_sampler, in.uv);
    let color = in.highlight * mask.r + in.base * mask.g * (1.0 - mask.r);
    return color * in.alpha;
}
