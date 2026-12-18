//! Everyday math for games. Angles are in radians; in screen space +Y points down, so a positive angle
//! turns clockwise on screen.
//!     speed = approach(speed, max_speed, acceleration * time::delta());
//!     camera = damp(camera, player, 8.0, time::delta()); // smooth follow, same feel at any frame rate
//!     let aim = (mouse - position).normalize();

pub mod ease;
mod matrix;
mod random;
mod shapes;
mod tween;
mod vector;

pub use matrix::{Mat4, Quat};
pub use random::Random;
pub use shapes::{Circle, Rect};
pub use tween::Tween;
pub use vector::{vec2, vec3, vec4, Vec2, Vec3, Vec4};

pub const PI: f32 = std::f32::consts::PI;
pub const TAU: f32 = std::f32::consts::TAU;

/// Values that can be mixed: a when t = 0, b when t = 1 (t is not clamped). Floats, vectors, colours.
pub trait Lerp: Copy {
    fn lerp(a: Self, b: Self, t: f32) -> Self;
}

impl Lerp for f32 {
    #[inline]
    fn lerp(a: f32, b: f32, t: f32) -> f32 {
        a + (b - a) * t
    }
}

#[inline]
pub fn lerp<T: Lerp>(a: T, b: T, t: f32) -> T {
    T::lerp(a, b, t)
}

/// Where `value` falls between a and b: 0 at a, 1 at b. 0 when a == b.
#[inline]
pub fn inverse_lerp(a: f32, b: f32, value: f32) -> f32 {
    if a == b {
        0.0
    } else {
        (value - a) / (b - a)
    }
}

/// Maps `value` from [in_low, in_high] to [out_low, out_high] (not clamped).
#[inline]
pub fn remap(value: f32, in_low: f32, in_high: f32, out_low: f32, out_high: f32) -> f32 {
    lerp(out_low, out_high, inverse_lerp(in_low, in_high, value))
}

/// Smooth 0..1 curve (Hermite) for t in [0, 1]; clamps t.
#[inline]
pub fn smooth_step(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// -1, 0 or 1.
#[inline]
pub fn sign(value: f32) -> f32 {
    if value > 0.0 {
        1.0
    } else if value < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// Clamp that never panics (f32::clamp panics when low > high): low wins, like the C++ version.
#[inline]
pub fn clamp(value: f32, low: f32, high: f32) -> f32 {
    if value < low {
        low
    } else if high < value {
        high
    } else {
        value
    }
}

/// Moves `current` towards `target` by at most `step`, without overshooting.
#[inline]
pub fn approach(current: f32, target: f32, step: f32) -> f32 {
    if current < target {
        (current + step).min(target)
    } else {
        (current - step).max(target)
    }
}

#[inline]
pub fn approach_vec2(current: Vec2, target: Vec2, step: f32) -> Vec2 {
    let delta = target - current;
    let length = delta.length();
    if length <= step || length < 1e-6 {
        target
    } else {
        current + delta / length * step
    }
}

/// Exponential smoothing independent of the frame rate: higher speed reaches the target sooner.
#[inline]
pub fn damp<T: Lerp>(current: T, target: T, speed: f32, dt: f32) -> T {
    lerp(target, current, (-speed * dt).exp())
}

/// Wraps `value` into [low, high): wrap(370, 0, 360) == 10, wrap(-1, 0, 5) == 4.
#[inline]
pub fn wrap(value: f32, low: f32, high: f32) -> f32 {
    let range = high - low;
    if range <= 0.0 {
        return low;
    }
    let mut wrapped = (value - low) % range;
    if wrapped < 0.0 {
        wrapped += range;
    }
    // A tiny negative number plus range can round up to exactly `range`.
    if wrapped >= range {
        wrapped = 0.0;
    }
    low + wrapped
}

#[inline]
pub fn wrap_i32(value: i32, low: i32, high: i32) -> i32 {
    let range = high.wrapping_sub(low);
    if range <= 0 {
        return low;
    }
    low + value.wrapping_sub(low).rem_euclid(range)
}

/// Wraps an angle into [-PI, PI).
#[inline]
pub fn wrap_angle(angle: f32) -> f32 {
    wrap(angle, -PI, PI)
}

/// Shortest signed turn that goes from angle `from` to angle `to`, in [-PI, PI).
#[inline]
pub fn angle_difference(from: f32, to: f32) -> f32 {
    wrap_angle(to - from)
}

/// Closest distance from `point` to the segment a-b.
#[inline]
pub fn segment_distance(point: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = clamp((point - a).dot(ab) / ab.dot(ab).max(1e-12), 0.0, 1.0);
    point.distance(a + ab * t)
}

#[inline]
pub fn to_radians(degrees: f32) -> f32 {
    degrees * (PI / 180.0)
}

/// Smooth 1D value noise in [-1, 1]: nearby x give nearby values. Good for camera shake, flicker and wind.
///     let shake_x = noise_1d(time::total() * 20.0, 1) * trauma;
#[inline]
pub fn noise_1d(x: f32, seed: u32) -> f32 {
    #[inline]
    fn hash(i: i32, seed: u32) -> f32 {
        let mut h = (i as u32).wrapping_mul(374761393).wrapping_add(seed.wrapping_mul(668265263));
        h = (h ^ (h >> 13)).wrapping_mul(1274126177);
        h ^= h >> 16;
        (h & 0xFFFFFF) as f32 / 0xFFFFFF as f32 * 2.0 - 1.0
    }
    let cell = x.floor();
    let i = cell as i32;
    let f = x - cell;
    let u = f * f * (3.0 - 2.0 * f);
    hash(i, seed) * (1.0 - u) + hash(i.wrapping_add(1), seed) * u
}
