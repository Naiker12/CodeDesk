struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
};
@group(0) @binding(0) var screen: texture_2d<f32>;
@group(0) @binding(1) var screen_sampler: sampler;
@group(0) @binding(2) var chroma_u: texture_2d<f32>;
@group(0) @binding(3) var chroma_v: texture_2d<f32>;
@vertex
fn vertex_main(@builtin(vertex_index) index: u32) -> VertexOutput {
    let positions = array<vec2<f32>, 3>(vec2(-1.0, -1.0), vec2(3.0, -1.0), vec2(-1.0, 3.0));
    let position = positions[index];
    var output: VertexOutput;
    output.position = vec4(position, 0.0, 1.0);
    output.uv = vec2((position.x + 1.0) * 0.5, (1.0 - position.y) * 0.5);
    return output;
}
@fragment
fn fragment_main(input: VertexOutput) -> @location(0) vec4<f32> {
    return vec4(textureSample(screen, screen_sampler, input.uv).rgb, 1.0);
}
@fragment
fn fragment_i420(input: VertexOutput) -> @location(0) vec4<f32> {
    let y = (textureSample(screen, screen_sampler, input.uv).r * 255.0 - 16.0) / 219.0;
    let u = (textureSample(chroma_u, screen_sampler, input.uv).r * 255.0 - 128.0) / 224.0;
    let v = (textureSample(chroma_v, screen_sampler, input.uv).r * 255.0 - 128.0) / 224.0;
    let rgb = clamp(vec3(y + 1.402 * v, y - 0.344136 * u - 0.714136 * v, y + 1.772 * u), vec3(0.0), vec3(1.0));
    // sRGB surface expects linear values; undo transfer before attachment encoding.
    let linear = select(rgb / 12.92, pow((rgb + vec3(0.055)) / 1.055, vec3(2.4)), rgb > vec3(0.04045));
    return vec4(linear, 1.0);
}
