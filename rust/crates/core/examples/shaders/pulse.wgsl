// A compute pass: makes every circle's radius pulse, writing the same buffer the draw reads.
struct Circle { position: vec2<f32>, radius: f32, base: f32, tint: vec4<f32> }
struct Globals { clock: vec4<f32>, screen: vec4<f32>, mouse: vec4<f32>, values: array<vec4<f32>, 13> }
@group(0) @binding(0) var<uniform> globals: Globals;
@group(3) @binding(0) var<storage, read_write> circles: array<Circle>;

@compute @workgroup_size(64) fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= arrayLength(&circles)) { return; }
    let c = circles[id.x];
    circles[id.x].radius = c.base * (1.0 + 0.4 * sin(globals.clock.x * 3.0 + f32(id.x)));
}
