struct VertexOutput {
    @builtin(position) position: vec4f,
    @location(0) color: vec3f,
}

@vertex
fn triangle_vertex(@builtin(vertex_index) index: u32) -> VertexOutput {
    let positions = array<vec2f, 3>(
        vec2f(0.0, 0.65),
        vec2f(-0.60, -0.55),
        vec2f(0.60, -0.55),
    );
    let colors = array<vec3f, 3>(
        vec3f(1.0, 0.0, 0.0),
        vec3f(0.0, 1.0, 0.0),
        vec3f(0.0, 0.0, 1.0),
    );
    return VertexOutput(vec4f(positions[index], 0.0, 1.0), colors[index]);
}

@fragment
fn triangle_fragment(input: VertexOutput) -> @location(0) vec4f {
    return vec4f(input.color, 1.0);
}
