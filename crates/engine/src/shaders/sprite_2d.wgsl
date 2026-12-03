struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) tint: vec4f,
}

@group(0) @binding(0) var image: texture_2d<f32>;
@group(0) @binding(1) var image_sampler: sampler;

@vertex
fn sprite_vertex(@location(0) position: vec2f, @location(1) uv: vec2f, @location(2) tint: vec4f) -> VertexOutput {
    return VertexOutput(vec4f(position, 0.0, 1.0), uv, tint);
}

@fragment
fn sprite_fragment(input: VertexOutput) -> @location(0) vec4f {
    return textureSample(image, image_sampler, input.uv) * input.tint;
}

@fragment
fn text_fragment(input: VertexOutput) -> @location(0) vec4f {
    let coverage = textureSample(image, image_sampler, input.uv).r;
    return vec4f(input.tint.rgb, input.tint.a * coverage);
}
