// A model's vertices into the world and onto the screen, and its pixels: texture x colour, lit by the
// ambient, the sun and up to 8 point lights, optionally in bands with ordered dithering like the 2D lighting.
// Into the HDR scene.
// Physically based materials (surface.z on): metal/roughness with GGX highlights, a normal map whose tangents
// come from the screen derivatives of the position and the UVs, baked occlusion and an emission map. Off, it
// is the plain diffuse light (Lambert, wrapped for the point lights).

struct Object {
    view_projection: mat4x4<f32>,
    world: mat4x4<f32>,
    normal_matrix: mat4x4<f32>, // the inverse transpose of world (its 3x3 part)
    tint: vec4<f32>,            // the material's colour times the model's
    options: vec4<f32>,         // linear colour, -, -, -
}

struct Light {
    sun: vec4<f32>,       // direction the light travels (xyz), -
    sun_color: vec4<f32>, // rgb x intensity, -
    ambient: vec4<f32>,   // rgb, stepped
    options: vec4<f32>,   // emission, unlit, linear colour, light count
    position: array<vec4<f32>, 8>, // xyz, radius
    color: array<vec4<f32>, 8>,    // rgb x intensity, -
    eye: vec4<f32>,       // camera position xyz, alpha cutoff
    surface: vec4<f32>,   // metallic, roughness, physical on, -
    maps: vec4<f32>,      // normal scale (0: no map), metal-rough map on, occlusion strength (0: no map), emission map on
}

@group(0) @binding(0) var<uniform> object: Object;
@group(0) @binding(1) var<uniform> light: Light;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;
@group(1) @binding(2) var normal_map: texture_2d<f32>;
@group(1) @binding(3) var normal_sampler: sampler;
@group(1) @binding(4) var metal_rough_map: texture_2d<f32>;
@group(1) @binding(5) var metal_rough_sampler: sampler;
@group(1) @binding(6) var occlusion_map: texture_2d<f32>;
@group(1) @binding(7) var occlusion_sampler: sampler;
@group(1) @binding(8) var emission_map: texture_2d<f32>;
@group(1) @binding(9) var emission_sampler: sampler;

struct Varyings {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
}

const PI: f32 = 3.14159265;

fn srgb_to_linear(c: vec3<f32>) -> vec3<f32> {
    return mix(c / 12.92, pow((c + 0.055) / 1.055, vec3<f32>(2.4)), step(vec3<f32>(0.04045), c));
}

@vertex
fn vs(@location(0) position: vec3<f32>, @location(1) normal: vec3<f32>, @location(2) uv: vec2<f32>, @location(3) color: vec4<f32>) -> Varyings {
    var out: Varyings;
    let world = object.world * vec4<f32>(position, 1.0);
    out.clip = object.view_projection * world;
    out.world = world.xyz;
    let n = object.normal_matrix;
    out.normal = mat3x3<f32>(n[0].xyz, n[1].xyz, n[2].xyz) * normal;
    out.uv = uv;
    let c = color * object.tint;
    out.color = select(c, vec4<f32>(srgb_to_linear(c.rgb), c.a), object.options.x > 0.5);
    return out;
}

fn bayer4(p: vec2<f32>) -> f32 {
    var m = array<i32, 16>(0, 8, 2, 10, 12, 4, 14, 6, 3, 11, 1, 9, 15, 7, 13, 5);
    let i = vec2<i32>(p % 4.0);
    return f32(m[i.y * 4 + i.x]) / 16.0;
}

// GGX / Trowbridge-Reitz distribution, Smith-Schlick visibility and Schlick's Fresnel.
fn highlight(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, f0: vec3<f32>, roughness: f32) -> vec3<f32> {
    var h = v + l;
    h = select(n, normalize(h), dot(h, h) > 1e-12);
    // Clamped to [0, 1]: a dot product a hair above 1 would make pow() a NaN, which bloom spreads in squares.
    let nl = clamp(dot(n, l), 0.0, 1.0);
    let nv = clamp(dot(n, v), 1e-4, 1.0);
    let nh = clamp(dot(n, h), 0.0, 1.0);
    let vh = clamp(dot(v, h), 0.0, 1.0);
    let a = roughness * roughness;
    let a2 = a * a;
    let q = nh * nh * (a2 - 1.0) + 1.0;
    let d = a2 / (PI * q * q);
    let k = (roughness + 1.0) * (roughness + 1.0) / 8.0;
    let g = 1.0 / ((nl * (1.0 - k) + k) * (nv * (1.0 - k) + k));
    let f = f0 + (1.0 - f0) * pow(1.0 - vh, 5.0);
    // x PI: the lights here are in the "diffuse = colour x light" convention (Lambert without the 1/PI).
    return f * (d * g * 0.25 * PI);
}

// How much of the ambient light a surface reflects (Karis' fit of the split-sum lookup).
fn ambient_highlight(f0: vec3<f32>, roughness: f32, nv: f32) -> vec3<f32> {
    let c0 = vec4<f32>(-1.0, -0.0275, -0.572, 0.022);
    let c1 = vec4<f32>(1.0, 0.0425, 1.04, -0.04);
    let r = roughness * c0 + c1;
    let a004 = min(r.x * r.x, exp2(-9.28 * nv)) * r.x + r.y;
    let ab = vec2<f32>(-1.04, 1.04) * a004 + r.zw;
    return f0 * ab.x + ab.y;
}

@fragment
fn fs(in: Varyings, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    // Every texture and derivative first, in uniform control flow.
    var texel = textureSample(image, image_sampler, in.uv);
    let mapped = textureSample(normal_map, normal_sampler, in.uv).xyz * 2.0 - 1.0;
    let mr = textureSample(metal_rough_map, metal_rough_sampler, in.uv);
    let occlusion_texel = textureSample(occlusion_map, occlusion_sampler, in.uv).r;
    let emission_texel = textureSample(emission_map, emission_sampler, in.uv).rgb;
    let dp1 = dpdx(in.world);
    let dp2 = dpdy(in.world);
    let duv1 = dpdx(in.uv);
    let duv2 = dpdy(in.uv);

    let linear = light.options.z > 0.5;
    if linear {
        texel = vec4<f32>(srgb_to_linear(texel.rgb), texel.a);
    }
    var albedo = texel * in.color;
    if light.eye.w > 0.0 {
        if albedo.a < light.eye.w {
            discard;
        }
        albedo.a = 1.0;
    }
    if albedo.a < 0.004 {
        discard;
    }
    var glow = albedo.rgb * light.options.x * 1.5;
    if light.maps.w > 0.5 {
        glow = select(emission_texel, srgb_to_linear(emission_texel), linear) * light.options.x * 1.5;
    }
    if light.options.y > 0.5 {
        return vec4<f32>(albedo.rgb + glow, albedo.a);
    }
    var n = normalize(in.normal);
    if !front {
        n = -n;
    }
    let count = i32(light.options.w);
    var color: vec3<f32>;
    if light.surface.z < 0.5 {
        var lit = light.ambient.rgb + light.sun_color.rgb * max(dot(n, -light.sun.xyz), 0.0);
        for (var i = 0; i < count; i++) {
            let d = light.position[i].xyz - in.world;
            let distance = length(d);
            var fade = clamp(1.0 - distance / max(light.position[i].w, 0.001), 0.0, 1.0);
            if fade <= 0.0 {
                continue;
            }
            fade *= fade;
            lit += light.color[i].rgb * fade * (0.25 + 0.75 * max(dot(n, d / max(distance, 1e-4)), 0.0));
        }
        if light.ambient.w > 0.5 {
            let level = max(max(lit.r, lit.g), lit.b);
            let perceived = select(level, pow(level, 1.0 / 2.2), linear);
            var banded = floor(perceived * 7.0 + bayer4(floor(in.clip.xy)) * 0.9) / 7.0;
            if linear {
                banded = pow(banded, 2.2);
            }
            lit *= banded / max(level, 1e-4);
        }
        color = albedo.rgb * lit;
    } else {
        if light.maps.x != 0.0 {
            // The normal map's normal in the world, with a tangent frame built from the derivatives.
            let dp2perp = cross(dp2, n);
            let dp1perp = cross(n, dp1);
            let t = dp2perp * duv1.x + dp1perp * duv2.x;
            let b = dp2perp * duv1.y + dp1perp * duv2.y;
            let scale = max(dot(t, t), dot(b, b));
            if scale >= 1e-20 {
                // UV (0, 0) is the top left here, so V grows downwards: the map's green (up) is -b.
                let inverse = inverseSqrt(scale);
                let m = vec3<f32>(mapped.xy * light.maps.x, mapped.z);
                n = normalize(t * inverse * m.x - b * inverse * m.y + n * m.z);
            }
        }
        var metallic = light.surface.x;
        var roughness = light.surface.y;
        if light.maps.y > 0.5 {
            roughness *= mr.g;
            metallic *= mr.b;
        }
        roughness = clamp(roughness, 0.045, 1.0);
        let occlusion = select(1.0, mix(1.0, occlusion_texel, light.maps.z), light.maps.z > 0.0);
        let v = normalize(light.eye.xyz - in.world);
        let nv = clamp(dot(n, v), 1e-4, 1.0);
        let f0 = mix(vec3<f32>(0.04), albedo.rgb, metallic);
        let diffuse = albedo.rgb * (1.0 - metallic);

        let l = -light.sun.xyz;
        let nl = max(dot(n, l), 0.0);
        color = (diffuse + highlight(n, v, l, f0, roughness)) * light.sun_color.rgb * nl;
        for (var i = 0; i < count; i++) {
            let d = light.position[i].xyz - in.world;
            let distance = length(d);
            var fade = clamp(1.0 - distance / max(light.position[i].w, 0.001), 0.0, 1.0);
            if fade <= 0.0 {
                continue;
            }
            fade *= fade;
            let pl = d / max(distance, 1e-4);
            color += (diffuse + highlight(n, v, pl, f0, roughness)) * light.color[i].rgb * fade * max(dot(n, pl), 0.0);
        }
        color += (diffuse + ambient_highlight(f0, roughness, nv)) * light.ambient.rgb * occlusion;
    }
    return vec4<f32>(color + glow, albedo.a);
}
