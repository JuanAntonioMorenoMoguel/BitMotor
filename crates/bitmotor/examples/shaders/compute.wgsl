// 11_Compute: the particles live in a storage buffer that only the GPU touches after the start.
struct Globals {
    clock: vec4<f32>,      // time::total, delta, real seconds, frame
    screen: vec4<f32>,     // width, height, 1 / width, 1 / height (the game's pixels)
    mouse: vec4<f32>,
    values: array<vec4<f32>, 13>,
}
@group(0) @binding(0) var<uniform> globals: Globals;

// As `Particle` in 11_compute.rs (32 bytes).
struct Particle { position: vec2<f32>, velocity: vec2<f32>, tint: vec4<f32> }

// ---- simulate: one thread per particle, 64 per group. Pulled towards the mouse while it is held, slowed by
// drag, bouncing off the edges.
struct Settings { pull: vec4<f32> } // x, y: where; z: strength (0 when the mouse is up); w: how many particles
@group(0) @binding(1) var<uniform> settings: Settings;
@group(3) @binding(0) var<storage, read_write> moving: array<Particle>;

@compute @workgroup_size(64) fn simulate(@builtin(global_invocation_id) id: vec3<u32>) {
    let index = id.x;
    let pull = settings.pull;
    if (index >= u32(pull.w)) { return; }
    var p = moving[index];
    let dt = globals.clock.y;
    let to_mouse = pull.xy - p.position;
    let distance = max(length(to_mouse), 8.0);
    p.velocity += to_mouse / distance * pull.z * dt * (200.0 / (distance + 50.0)) * 30.0;
    // A slow swirl so they never stop.
    let centre = globals.screen.xy * 0.5;
    let away = p.position - centre;
    p.velocity += vec2<f32>(-away.y, away.x) * 0.15 * dt;
    p.velocity *= exp(-0.6 * dt);
    p.position += p.velocity * dt;
    if (p.position.x < 0.0 || p.position.x > globals.screen.x) {
        p.velocity.x = -p.velocity.x;
        p.position.x = clamp(p.position.x, 0.0, globals.screen.x);
    }
    if (p.position.y < 0.0 || p.position.y > globals.screen.y) {
        p.velocity.y = -p.velocity.y;
        p.position.y = clamp(p.position.y, 0.0, globals.screen.y);
    }
    moving[index] = p;
}

// ---- background: writes the scene's pixels straight into the target, slow colour waves. 8x8 per group.
@group(3) @binding(0) var scene_out: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8) fn background(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(scene_out);
    if (id.x >= size.x || id.y >= size.y) { return; }
    let uv = vec2<f32>(id.xy) / vec2<f32>(size);
    let t = globals.clock.x * 0.25;
    let color = 0.5 + 0.5 * cos(t + vec3<f32>(uv.x * 3.0, uv.y * 2.0 + 2.0, uv.x * 2.0 + uv.y + 4.0));
    textureStore(scene_out, vec2<i32>(id.xy), vec4<f32>(color * 0.06, 1.0));
}

// ---- particles: a small quad per particle (6 vertices, no vertex buffer), read from the same buffer.
@group(2) @binding(0) var<storage, read> particles: array<Particle>;

struct DotOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) tint: vec4<f32>,
}

@vertex fn particle_vertex(@builtin(vertex_index) v: u32, @builtin(instance_index) i: u32) -> DotOut {
    var corners = array<vec2<f32>, 6>(vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, -1.0), vec2(1.0, 1.0), vec2(-1.0, 1.0));
    let p = particles[i];
    let local = corners[v];
    let speed = length(p.velocity);
    let pixel = p.position + local * 1.5;
    var o: DotOut;
    o.position = vec4<f32>(pixel.x * globals.screen.z * 2.0 - 1.0, 1.0 - pixel.y * globals.screen.w * 2.0, 0.0, 1.0);
    o.local = local;
    o.tint = vec4<f32>(p.tint.rgb * (0.4 + min(speed / 120.0, 2.0)), p.tint.a);
    return o;
}

// A soft dot, added to the scene.
@fragment fn particle_fragment(in: DotOut) -> @location(0) vec4<f32> {
    let d = dot(in.local, in.local);
    return vec4<f32>(in.tint.rgb, in.tint.a * exp(-d * 3.0));
}

// ---- composite: the HDR scene onto the screen with a soft tone curve.
@group(1) @binding(0) var scene: texture_2d<f32>;
@group(1) @binding(1) var scene_sampler: sampler;

@fragment fn composite_fragment(@location(0) uv: vec2<f32>) -> @location(0) vec4<f32> {
    let hdr = textureSample(scene, scene_sampler, uv).rgb;
    return vec4<f32>(hdr / (vec3<f32>(1.0) + hdr), 1.0);
}
