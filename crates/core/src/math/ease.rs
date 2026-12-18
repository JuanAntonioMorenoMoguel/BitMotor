//! Easing curves (easings.net), with t clamped to [0, 1] so every curve starts at 0 and ends at 1 exactly.
//!     let y = lerp(start, end, ease::out_back(t));

use super::{PI, TAU};

/// An easing curve: any `fn(f32) -> f32`.
pub type Function = fn(f32) -> f32;

const BACK: f32 = 1.70158;
const BACK_IN_OUT: f32 = BACK * 1.525;

#[inline]
fn c(t: f32) -> f32 {
    super::clamp(t, 0.0, 1.0)
}

#[inline]
pub fn linear(t: f32) -> f32 { c(t) }
#[inline]
pub fn in_sine(t: f32) -> f32 { 1.0 - (c(t) * PI / 2.0).cos() }
#[inline]
pub fn out_sine(t: f32) -> f32 { (c(t) * PI / 2.0).sin() }
#[inline]
pub fn in_out_sine(t: f32) -> f32 { -((PI * c(t)).cos() - 1.0) / 2.0 }
#[inline]
pub fn in_quad(t: f32) -> f32 { let t = c(t); t * t }
#[inline]
pub fn out_quad(t: f32) -> f32 { let t = 1.0 - c(t); 1.0 - t * t }
#[inline]
pub fn in_out_quad(t: f32) -> f32 {
    let t = c(t);
    if t < 0.5 { 2.0 * t * t } else { 1.0 - (-2.0 * t + 2.0).powf(2.0) / 2.0 }
}
#[inline]
pub fn in_cubic(t: f32) -> f32 { let t = c(t); t * t * t }
#[inline]
pub fn out_cubic(t: f32) -> f32 { let t = 1.0 - c(t); 1.0 - t * t * t }
#[inline]
pub fn in_out_cubic(t: f32) -> f32 {
    let t = c(t);
    if t < 0.5 { 4.0 * t * t * t } else { 1.0 - (-2.0 * t + 2.0).powf(3.0) / 2.0 }
}
#[inline]
pub fn in_expo(t: f32) -> f32 { let t = c(t); if t <= 0.0 { 0.0 } else { 2f32.powf(10.0 * t - 10.0) } }
#[inline]
pub fn out_expo(t: f32) -> f32 { let t = c(t); if t >= 1.0 { 1.0 } else { 1.0 - 2f32.powf(-10.0 * t) } }
#[inline]
pub fn in_out_expo(t: f32) -> f32 {
    let t = c(t);
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    if t < 0.5 { 2f32.powf(20.0 * t - 10.0) / 2.0 } else { (2.0 - 2f32.powf(-20.0 * t + 10.0)) / 2.0 }
}
#[inline]
pub fn in_back(t: f32) -> f32 { let t = c(t); (BACK + 1.0) * t * t * t - BACK * t * t }
#[inline]
pub fn out_back(t: f32) -> f32 { let t = c(t) - 1.0; 1.0 + (BACK + 1.0) * t * t * t + BACK * t * t }
#[inline]
pub fn in_out_back(t: f32) -> f32 {
    let t = c(t);
    if t < 0.5 {
        return ((2.0 * t).powf(2.0) * ((BACK_IN_OUT + 1.0) * 2.0 * t - BACK_IN_OUT)) / 2.0;
    }
    ((2.0 * t - 2.0).powf(2.0) * ((BACK_IN_OUT + 1.0) * (t * 2.0 - 2.0) + BACK_IN_OUT) + 2.0) / 2.0
}
#[inline]
pub fn in_elastic(t: f32) -> f32 {
    let t = c(t);
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    -(2f32.powf(10.0 * t - 10.0)) * ((t * 10.0 - 10.75) * (TAU / 3.0)).sin()
}
#[inline]
pub fn out_elastic(t: f32) -> f32 {
    let t = c(t);
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    2f32.powf(-10.0 * t) * ((t * 10.0 - 0.75) * (TAU / 3.0)).sin() + 1.0
}
#[inline]
pub fn in_out_elastic(t: f32) -> f32 {
    let t = c(t);
    if t <= 0.0 || t >= 1.0 {
        return t;
    }
    let k = TAU / 4.5;
    if t < 0.5 {
        return -(2f32.powf(20.0 * t - 10.0) * ((20.0 * t - 11.125) * k).sin()) / 2.0;
    }
    (2f32.powf(-20.0 * t + 10.0) * ((20.0 * t - 11.125) * k).sin()) / 2.0 + 1.0
}
#[inline]
pub fn out_bounce(t: f32) -> f32 {
    let mut t = c(t);
    const N: f32 = 7.5625;
    const D: f32 = 2.75;
    if t < 1.0 / D {
        return N * t * t;
    }
    if t < 2.0 / D {
        t -= 1.5 / D;
        return N * t * t + 0.75;
    }
    if t < 2.5 / D {
        t -= 2.25 / D;
        return N * t * t + 0.9375;
    }
    t -= 2.625 / D;
    N * t * t + 0.984375
}
#[inline]
pub fn in_bounce(t: f32) -> f32 { 1.0 - out_bounce(1.0 - c(t)) }
#[inline]
pub fn in_out_bounce(t: f32) -> f32 {
    let t = c(t);
    if t < 0.5 { (1.0 - out_bounce(1.0 - 2.0 * t)) / 2.0 } else { (1.0 + out_bounce(2.0 * t - 1.0)) / 2.0 }
}
