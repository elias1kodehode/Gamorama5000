struct Vertex {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
}

@vertex fn vs(@builtin(vertex_index) index: u32) -> Vertex {
    let uv = array(vec2f(0, 0), vec2f(2, 0), vec2f(0, 2))[index];
    return Vertex(vec4f(uv * vec2f(2, -2) + vec2f(-1, 1), 0, 1), uv);
}

@group(0) @binding(0) var world: texture_2d<f32>;
@group(0) @binding(1) var filtering: sampler;

@fragment fn compose(input: Vertex) -> @location(0) vec4f {
    return textureSample(world, filtering, input.uv);
}

// One-physical-pixel bars and a right-angle mark, independent of the world camera.
@fragment fn hud(input: Vertex) -> @location(0) vec4f {
    let p = vec2u(input.position.xy);
    if (p.x >= 12 && p.x < 84 && p.y >= 12 && p.y < 30) {
        if (p.x % 2u == 0u || p.y == 29u) { return vec4f(1, 1, 1, 1); }
        return vec4f(0.01, 0.02, 0.03, 1);
    }
    discard;
}
