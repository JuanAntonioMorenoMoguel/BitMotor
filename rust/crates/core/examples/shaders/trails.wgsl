// 10_CustomRenderer in WGSL: circles from a storage buffer, trails that fade, a composite onto the screen.
struct Globals {
    clock: vec4<f32>,      // time::total, delta, real seconds, frame
    screen: vec4<f32>,     // width, height, 1 / width, 1 / height
    mouse: vec4<f32>,
    values: array<vec4<f32>, 13>,
}
@group(0) @binding(0) var<uniform> globals: Globals;

struct Circle { position: vec2<f32>, radius: f32, unused: f32, tint: vec4<f32> }
@group(2) @binding(0) var<storage, read> circles: array<Circle>;

struct CircleOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) tint: vec4<f32>,
}

@vertex fn circle_vertex(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> CircleOut {
    var corners = array<vec2<f32>, 6>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    let c = circles[i];
    let local = corners[v];
    // Circles are in logical pixels (the game's 640x360); the screen may have more.
    let pixel = (c.position + local * (c.radius + 1.0)) * globals.values[1].x;
    var o: CircleOut;
    o.position = vec4<f32>(pixel.x * globals.screen.z * 2.0 - 1.0, 1.0 - pixel.y * globals.screen.w * 2.0, 0.0, 1.0);
    o.local = local * (c.radius + 1.0) / c.radius;
    o.tint = c.tint;
    return o;
}

@fragment fn circle_fragment(in: CircleOut) -> @location(0) vec4<f32> {
    let d = length(in.local);
    let edge = fwidth(d);
    let shape = 1.0 - smoothstep(1.0 - edge, 1.0, d);
    let core = exp(-d * d * 4.0);
    return vec4<f32>(in.tint.rgb * (0.6 + 1.4 * core), in.tint.a * shape);
}

@group(1) @binding(0) var source: texture_2d<f32>;
@group(1) @binding(1) var source_sampler: sampler;
struct Fade { amount: vec4<f32> }
@group(0) @binding(1) var<uniform> fade: Fade;

@fragment fn fade_fragment(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    return vec4<f32>(textureSample(source, source_sampler, uv).rgb * fade.amount.x, 1.0);
}

@fragment fn composite_fragment(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let hdr = textureSample(source, source_sampler, uv).rgb * globals.values[0].x;
    var color = hdr / (vec3<f32>(1.0) + hdr);
    let centered = uv * 2.0 - 1.0;
    color *= 1.0 - 0.35 * dot(centered, centered);
    return vec4<f32>(color, 1.0);
}
