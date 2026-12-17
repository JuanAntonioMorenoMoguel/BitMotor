//! Game time.
//!     position += velocity * time::delta();
//!     time::hit_stop(0.08);       // freeze the action a moment on a big hit
//!     time::set_scale(0.3);       // slow motion
//!     let drawn = lerp(previous, current, time::alpha()); // smooth drawing between fixed updates
//!
//! With a tick rate (the default), every update sees the same delta: 1 / tick rate. The scale and hit stop
//! change how many updates run per second, never their delta, so the simulation stays deterministic.

use std::cell::RefCell;

/// A slow machine runs the game slower rather than piling up updates.
pub const MAX_UPDATES_PER_FRAME: i32 = 8;

#[derive(Clone)]
struct State {
    tick_rate: i32,
    step: f64,
    accumulator: f64,
    hit_stop_left: f64,
    scale: f32,
    delta: f32,
    real_delta: f32,
    frame_delta: f32,
    alpha: f32,
    total: f64,
    real_total: f64,
    frame: u64,
    tick: u64,
}

const START: State = State {
    tick_rate: 60,
    step: 1.0 / 60.0,
    accumulator: 0.0,
    hit_stop_left: 0.0,
    scale: 1.0,
    delta: 0.0,
    real_delta: 0.0,
    frame_delta: 0.0,
    alpha: 1.0,
    total: 0.0,
    real_total: 0.0,
    frame: 0,
    tick: 0,
};

thread_local! {
    static NOW: RefCell<State> = const { RefCell::new(START) };
}

fn read<R>(f: impl FnOnce(&State) -> R) -> R {
    NOW.with(|n| f(&n.borrow()))
}

fn write<R>(f: impl FnOnce(&mut State) -> R) -> R {
    NOW.with(|n| f(&mut n.borrow_mut()))
}

/// Starts again with a tick rate (0: a variable step).
pub fn reset(tick_rate: i32) {
    write(|s| {
        *s = START;
        s.tick_rate = tick_rate.max(0);
        s.step = if s.tick_rate > 0 { 1.0 / s.tick_rate as f64 } else { 0.0 };
    });
}

/// Starts a frame that took `real_dt` seconds; returns how many updates it runs.
pub fn begin_frame(real_dt: f64) -> i32 {
    write(|s| {
        let real_dt = real_dt.clamp(0.0, 0.25);
        s.frame += 1;
        s.real_delta = real_dt as f32;
        s.real_total += real_dt;
        let mut running = real_dt;
        if s.hit_stop_left > 0.0 {
            let frozen = s.hit_stop_left.min(real_dt);
            s.hit_stop_left -= frozen;
            running -= frozen;
        }
        let game_dt = running * s.scale as f64;
        s.frame_delta = game_dt as f32;
        if s.tick_rate == 0 {
            s.alpha = 1.0;
            return i32::from(game_dt > 0.0);
        }
        s.accumulator = (s.accumulator + game_dt).min(s.step * MAX_UPDATES_PER_FRAME as f64);
        let updates = (((s.accumulator + 1e-7) / s.step).floor() as i32).min(MAX_UPDATES_PER_FRAME);
        s.accumulator = (s.accumulator - updates as f64 * s.step).max(0.0);
        s.alpha = (s.accumulator / s.step).clamp(0.0, 1.0) as f32;
        updates
    })
}

/// Starts one update (fixed step).
pub fn begin_update() {
    write(|s| {
        s.delta = if s.tick_rate > 0 { s.step as f32 } else { s.frame_delta };
        s.total += if s.tick_rate > 0 { s.step } else { s.frame_delta as f64 };
        s.tick += 1;
    });
}

pub fn begin_draw() {
    write(|s| s.delta = s.frame_delta);
}

/// Seconds of game time this step covers: the fixed step inside update, the scaled frame time inside draw.
/// 0 during a hit stop.
pub fn delta() -> f32 {
    read(|s| s.delta)
}
/// Real seconds since the previous frame, without scale or hit stop (menus, UI animations), at most 0.25.
pub fn real_delta() -> f32 {
    read(|s| s.real_delta)
}
/// Seconds of game time since start (sum of every update's delta).
pub fn total() -> f64 {
    read(|s| s.total)
}
pub fn real_total() -> f64 {
    read(|s| s.real_total)
}
/// Frames drawn since start.
pub fn frame() -> u64 {
    read(|s| s.frame)
}
/// Updates run since start (fixed steps: what replays count).
pub fn tick() -> u64 {
    read(|s| s.tick)
}
pub fn tick_rate() -> i32 {
    read(|s| s.tick_rate)
}
/// Speed of game time: 1 normal, 0.5 half speed, 0 paused. Negative values count as 0.
pub fn set_scale(scale: f32) {
    write(|s| s.scale = if scale > 0.0 && scale.is_finite() { scale } else { 0.0 });
}
pub fn scale() -> f32 {
    read(|s| s.scale)
}
/// Freezes game time for `seconds` of real time (updates stop). Several calls keep the longest one.
pub fn hit_stop(seconds: f32) {
    write(|s| s.hit_stop_left = s.hit_stop_left.max(seconds as f64));
}
pub fn in_hit_stop() -> bool {
    read(|s| s.hit_stop_left > 0.0)
}
/// How far the current frame is between the last update and the next one, from 0 to 1.
pub fn alpha() -> f32 {
    read(|s| s.alpha)
}

/// Countdown for cooldowns, spawns and delays.
///     let mut cooldown = Timer::new(0.5);
///     if cooldown.update() { shoot(); }   // true once, on the update it finishes
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Timer {
    pub duration: f32,
    pub elapsed: f32,
}

impl Timer {
    pub fn new(duration: f32) -> Self {
        Self { duration, elapsed: 0.0 }
    }
    pub fn start(&mut self) {
        self.elapsed = 0.0;
    }
    pub fn restart(&mut self, duration: f32) {
        self.duration = duration;
        self.elapsed = 0.0;
    }
    /// Ends it now (done is true).
    pub fn finish(&mut self) {
        self.elapsed = self.duration;
    }
    /// Advances by time::delta(). Returns true only on the call that finishes it.
    pub fn update(&mut self) -> bool {
        self.update_by(delta())
    }
    pub fn update_by(&mut self, dt: f32) -> bool {
        if self.done() {
            return false;
        }
        self.elapsed += dt;
        self.done()
    }
    pub fn done(&self) -> bool {
        self.elapsed >= self.duration
    }
    pub fn progress(&self) -> f32 {
        if self.duration > 0.0 {
            if self.elapsed < self.duration { self.elapsed / self.duration } else { 1.0 }
        } else {
            1.0
        }
    }
    pub fn remaining(&self) -> f32 {
        if self.elapsed < self.duration { self.duration - self.elapsed } else { 0.0 }
    }
}
