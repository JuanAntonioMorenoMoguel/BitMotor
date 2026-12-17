// One sprite = one instance of 6 vertices (two triangles), read from the storage buffer.
// Port of Sprite.vert, Sprite.frag and SpriteWorld.frag.
struct Sprite {
    a: vec4f, // position x, y (screen pixels, the pivot), size x (negative = flipped), size y
    b: vec4f, // area in the texture: x, y, w, h (texture pixels)
    c: vec4f, // colour (straight alpha)
    d: vec4f, // rotation (radians), flash, pivot x, pivot y (fractions of the size)
};
struct Pass {
    screen: vec4f, // logical size xy, linear colour (1) or not (0), -
};
@group(0) @binding(0) var<storage, read> sprites: array<Sprite>;
@group(0) @binding(1) var<uniform> pass_: Pass;
@group(1) @binding(0) var image: texture_2d<f32>;
@group(1) @binding(1) var image_sampler: sampler;
@group(1) @binding(2) var normal_map: texture_2d<f32>; // xy: normal, a: emission
@group(1) @binding(3) var normal_sampler: sampler;

struct Out {
    @builtin(position) position: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) flash: f32,
    @location(3) turn: vec2f, // rotation, flipped (1) or not (0): for the normal maps
    @location(4) @interpolate(flat) linear: f32,
};

fn srgb_to_linear(c: vec3f) -> vec3f {
    return select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
}

const CORNERS = array<vec2f, 6>(vec2f(0, 0), vec2f(1, 0), vec2f(1, 1), vec2f(0, 0), vec2f(1, 1), vec2f(0, 1));

@vertex
fn vs(@builtin(vertex_index) vertex: u32, @builtin(instance_index) instance: u32) -> Out {
    let s = sprites[instance];
    let corner = CORNERS[vertex];
    var size = s.a.zw;
    let flipped = size.x < 0.0;
    size.x = abs(size.x);
    var pivot = s.d.zw;
    if flipped { pivot.x = 1.0 - pivot.x; }
    var position: vec2f;
    if s.d.x == 0.0 {
        // Unrotated sprites snap their corner to the pixel grid: crisp pixels between two positions.
        position = floor(s.a.xy - pivot * size + 0.5) + corner * size;
    } else {
        let local = (corner - pivot) * size;
        let c = cos(s.d.x);
        let n = sin(s.d.x);
        position = s.a.xy + vec2f(local.x * c - local.y * n, local.x * n + local.y * c);
    }
    let clip = position / pass_.screen.xy * 2.0 - 1.0;
    var out: Out;
    out.position = vec4f(clip.x, -clip.y, 0.0, 1.0);
    let uv_corner = vec2f(select(corner.x, 1.0 - corner.x, flipped), corner.y);
    out.uv = (s.b.xy + uv_corner * s.b.zw) / vec2f(textureDimensions(image));
    out.color = select(s.c, vec4f(srgb_to_linear(s.c.rgb), s.c.a), pass_.screen.z > 0.5);
    out.linear = pass_.screen.z;
    out.flash = s.d.y;
    out.turn = vec2f(s.d.x, select(0.0, 1.0, flipped));
    return out;
}

// The texture times the sprite's colour, flashed towards white.
@fragment
fn fs(in: Out) -> @location(0) vec4f {
    var texel = textureSample(image, image_sampler, in.uv);
    if in.linear > 0.5 { texel = vec4f(srgb_to_linear(texel.rgb), texel.a); }
    let alpha = texel.a * in.color.a;
    if alpha < 0.004 { discard; }
    return vec4f(mix(texel.rgb * in.color.rgb, vec3f(1.0), in.flash), alpha);
}

struct GBuffer {
    @location(0) albedo: vec4f,
    @location(1) normal: vec4f,
};

// World layer, into the G-buffer: colour and normal + emission, both premultiplied by alpha.
@fragment
fn fs_world(in: Out) -> GBuffer {
    var texel = textureSample(image, image_sampler, in.uv);
    let packed = textureSample(normal_map, normal_sampler, in.uv);
    if in.linear > 0.5 { texel = vec4f(srgb_to_linear(texel.rgb), texel.a); }
    let alpha = texel.a * in.color.a;
    if alpha < 0.004 { discard; }
    let color = mix(texel.rgb * in.color.rgb, vec3f(1.0), in.flash);
    var n = packed.xy * 2.0 - 1.0;
    if in.turn.y > 0.5 { n.x = -n.x; }
    let c = cos(in.turn.x);
    let s = sin(in.turn.x);
    n = vec2f(n.x * c - n.y * s, n.x * s + n.y * c);
    let emission = max(packed.a, in.flash);
    var out: GBuffer;
    out.albedo = vec4f(color * alpha, alpha);
    out.normal = vec4f(vec3f(n * 0.5 + 0.5, emission) * alpha, alpha);
    return out;
}
