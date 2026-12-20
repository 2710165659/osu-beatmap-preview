struct VertexInput {
    @location(0) position: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) color: vec4<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@group(0) @binding(0) var source_texture: texture_2d<f32>;
@group(0) @binding(1) var source_sampler: sampler;

@vertex
fn scene_vertex(input: VertexInput) -> VertexOutput {
    var output: VertexOutput;
    output.position = vec4<f32>(input.position, 0.0, 1.0);
    output.uv = input.uv;
    output.color = input.color;
    return output;
}

fn premultiply(color: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(color.rgb * color.a, color.a);
}

struct LegacyVertex {
    @builtin(position) position: vec4<f32>,
    @location(0) @interpolate(linear, sample) local: vec2<f32>,
    @location(1) @interpolate(flat) border: vec4<f32>,
    @location(2) @interpolate(flat) body: vec4<f32>,
    @location(3) @interpolate(flat) inner: f32,
};

@vertex
fn legacy_vertex(
    @location(0) position: vec2<f32>,
    @location(1) local: vec2<f32>,
    @location(2) border: vec4<f32>,
    @location(3) body: vec4<f32>,
    @location(4) inner: f32,
) -> LegacyVertex {
    return LegacyVertex(vec4<f32>(position, 0.0, 1.0), local, border, body, inner);
}

fn legacy_distance(local: vec2<f32>) -> f32 {
    let d = length(local);
    if d >= 1.0 {
        discard;
    }
    return d;
}

@fragment
fn legacy_depth(input: LegacyVertex) -> @builtin(frag_depth) f32 {
    return legacy_distance(input.local);
}

struct LegacyFragment {
    @builtin(frag_depth) depth: f32,
    @location(0) color: vec4<f32>,
};

@fragment
fn legacy_color(input: LegacyVertex) -> LegacyFragment {
    let d = legacy_distance(input.local);
    let outer = 59.0 / 64.0;
    let inner = input.inner * outer;
    var color = input.border;
    if d > outer {
        let alpha = 0.25 * input.border.a * (1.0 - d) / (1.0 - outer);
        color = vec4<f32>(0.0, 0.0, 0.0, alpha);
    } else if d < inner {
        let center = min(input.body.rgb * 1.125 + vec3<f32>(0.25), vec3<f32>(1.0));
        let edge = input.body.rgb / 1.1;
        color = vec4<f32>(mix(center, edge, d / inner), input.body.a);
    }
    return LegacyFragment(d, premultiply(color));
}

@fragment
fn solid_fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    return premultiply(input.color);
}

@fragment
fn sprite_fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    return premultiply(textureSample(source_texture, source_sampler, input.uv) * input.color);
}

@fragment
fn glyph_fragment(input: VertexOutput) -> @location(0) vec4<f32> {
    let alpha = textureSample(source_texture, source_sampler, input.uv).a * input.color.a;
    return vec4<f32>(input.color.rgb * alpha, alpha);
}

@vertex
fn resolve_vertex(@builtin(vertex_index) index: u32) -> @builtin(position) vec4<f32> {
    let positions = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    return vec4<f32>(positions[index], 0.0, 1.0);
}

@fragment
fn resolve_fragment(@builtin(position) position: vec4<f32>) -> @location(0) vec4<f32> {
    let size = vec2<f32>(textureDimensions(source_texture));
    let uv = position.xy / size;
    let color = textureSample(source_texture, source_sampler, uv);
    if color.a <= 0.00001 {
        return vec4<f32>(0.0);
    }
    return vec4<f32>(color.rgb / color.a, color.a);
}
