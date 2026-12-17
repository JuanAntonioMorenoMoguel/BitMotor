// The full-screen passes: one triangle that covers the target. Port of Fullscreen.vert, Fill.frag,
// Light.frag, BloomExtract.frag, BloomBlur.frag, Composite.frag, plus the blit into the window.
struct Params {
    a: vec4f,
    b: vec4f,
    c: vec4f,
    d: vec4f,
};
struct Light {
    position_radius: vec4f, // x, y, height, radius (screen pixels)
    color: vec4f,           // rgb * intensity
};
@group(0) @binding(0) var<storage, read> lights: array<Light>;
@group(0) @binding(1) var<uniform> params: Params;
@group(1) @binding(0) var first: texture_2d<f32>;
@group(1) @binding(1) var first_sampler: sampler;
@group(1) @binding(2) var second: texture_2d<f32>;
@group(1) @binding(3) var second_sampler: sampler;

struct Out {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
};

@vertex
fn vs(@builtin(vertex_index) vertex: u32) -> Out {
    let corner = vec2f(f32((vertex << 1u) & 2u), f32(vertex & 2u));
    var out: Out;
    out.position = vec4f(corner * 2.0 - 1.0, 0.0, 1.0);
    out.uv = vec2f(corner.x, 1.0 - corner.y);
    return out;
}

// A flat colour (straight alpha), blended by the pipeline. a: the colour.
@fragment
fn fill(in: Out) -> @location(0) vec4f {
    return params.a;
}

// The window: a part of the screen target (a: uv x, y, w, h) into the viewport.
@fragment
fn blit(in: Out) -> @location(0) vec4f {
    return textureSample(first, first_sampler, params.a.xy + in.uv * params.a.zw);
}

fn bayer4(p: vec2f) -> f32 {
    let m = array<i32, 16>(0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5);
    let i = vec2i(p - 4.0 * floor(p / 4.0));
    return f32(m[i.y * 4 + i.x]) / 16.0;
}

// 2D lighting from the G-buffer (first: albedo, second: normals + emission).
// a: ambient rgb, light count. b: lighting on, stepped, linear colour, -.
@fragment
fn light(in: Out) -> @location(0) vec4f {
    let pixel = vec2i(in.position.xy);
    let g = textureLoad(first, pixel, 0);
    if g.a < 0.004 { discard; }
    let albedo = g.rgb / g.a;
    if params.b.x < 0.5 {
        return vec4f(albedo * g.a, g.a);
    }
    let packed = textureLoad(second, pixel, 0) / g.a;
    let nxy = packed.xy * 2.0 - 1.0;
    let n = vec3f(nxy, sqrt(max(0.0, 1.0 - dot(nxy, nxy))));
    let emission = packed.b;
    var lit = params.a.rgb * (0.72 + 0.28 * max(dot(n, normalize(vec3f(-0.4, -0.6, 0.7))), 0.0));
    let count = i32(params.a.a);
    for (var i = 0; i < count; i++) {
        let l = lights[i];
        let d = vec3f(l.position_radius.xy - in.position.xy, l.position_radius.z);
        var fade = clamp(1.0 - length(d.xy) / max(l.position_radius.w, 0.001), 0.0, 1.0);
        if fade <= 0.0 { continue; }
        fade *= fade;
        lit += l.color.rgb * fade * (0.3 + 0.7 * max(dot(n, normalize(d)), 0.0));
    }
    if params.b.y > 0.5 {
        let level = max(max(lit.r, lit.g), lit.b);
        let perceived = select(level, pow(level, 1.0 / 2.2), params.b.z > 0.5);
        var banded = floor(perceived * 7.0 + bayer4(floor(in.position.xy)) * 0.9) / 7.0;
        if params.b.z > 0.5 { banded = pow(banded, 2.2); }
        lit *= banded / max(level, 1e-4);
    }
    return vec4f((albedo * lit + albedo * emission * 1.5) * g.a, g.a);
}

// The bright part of the scene, at half resolution. a.x: threshold.
@fragment
fn bloom_extract(in: Out) -> @location(0) vec4f {
    let c = textureSample(first, first_sampler, in.uv).rgb;
    let level = max(max(c.r, c.g), c.b);
    return vec4f(c * smoothstep(params.a.x, params.a.x + 0.25, level), 1.0);
}

// One direction of a 9-tap gaussian blur. a.xy: one texel in the blur direction.
@fragment
fn bloom_blur(in: Out) -> @location(0) vec4f {
    let weights = array<f32, 5>(0.227027, 0.1945946, 0.1216216, 0.054054, 0.016216);
    var sum = textureSample(first, first_sampler, in.uv).rgb * weights[0];
    for (var i = 1; i < 5; i++) {
        sum += textureSample(first, first_sampler, in.uv + params.a.xy * f32(i)).rgb * weights[i];
        sum += textureSample(first, first_sampler, in.uv - params.a.xy * f32(i)).rgb * weights[i];
    }
    return vec4f(sum, 1.0);
}

fn hash(p: vec2f) -> f32 {
    var p3 = fract(vec3f(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}
fn tone_curve(c: vec3f) -> vec3f {
    let over = max(c - 0.8, vec3f(0.0));
    return min(c, vec3f(0.8)) + 0.2 * (1.0 - exp(-over / 0.2));
}
fn filmic(x: vec3f) -> vec3f {
    let c = x * 0.6;
    return clamp((c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
}

// The lit scene (first) + bloom (second) with the screen effects.
// a: bloom strength, tone curve on, time, linear colour. b: vignette, grain, aberration, saturation.
// c: flash rgb, amount. d: screen size xy, exposure, filmic.
@fragment
fn composite(in: Out) -> @location(0) vec4f {
    var color: vec3f;
    let centre = textureSample(first, first_sampler, in.uv);
    if params.b.z > 0.0 {
        let shift = (in.uv - 0.5) * params.b.z / params.d.xy;
        color = vec3f(textureSample(first, first_sampler, in.uv + shift).r, centre.g,
                      textureSample(first, first_sampler, in.uv - shift).b);
    } else {
        color = centre.rgb;
    }
    let bloom = textureSample(second, second_sampler, in.uv).rgb;
    if params.a.x > 0.0 { color += bloom * params.a.x; }
    color *= params.d.z;
    if params.d.w > 0.5 {
        color = filmic(color);
    } else if params.a.y > 0.5 {
        color = tone_curve(color);
    }
    let luma = dot(color, vec3f(0.299, 0.587, 0.114));
    color = mix(vec3f(luma), color, params.b.w);
    if params.b.x > 0.0 {
        let q = in.uv - 0.5;
        color *= 1.0 - params.b.x * smoothstep(0.25, 0.75, length(q * vec2f(1.0, 0.85)) * 1.15);
    }
    if params.b.y > 0.0 {
        let grain = (hash(in.position.xy + fract(params.a.z * 7.13) * 311.0) - 0.5) * params.b.y;
        if params.a.w > 0.5 {
            color = pow(max(pow(max(color, vec3f(0.0)), vec3f(1.0 / 2.2)) + grain, vec3f(0.0)), vec3f(2.2));
        } else {
            color += grain;
        }
    }
    color = mix(color, params.c.rgb, params.c.a);
    return vec4f(clamp(color, vec3f(0.0), vec3f(1.0)), 1.0);
}
