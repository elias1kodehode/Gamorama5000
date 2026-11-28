struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) color: vec4f,
}

@vertex
fn geometry_vertex(@location(0) position: vec2f, @location(1) color: vec4f) -> VertexOutput {
    return VertexOutput(vec4f(position, 0.0, 1.0), color);
}

@fragment
fn geometry_fragment(input: VertexOutput) -> @location(0) vec4f {
    return input.color;
}
