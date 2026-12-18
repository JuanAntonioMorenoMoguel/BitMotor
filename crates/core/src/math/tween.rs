use super::{ease, lerp, Lerp};

/// A value that goes from `from` to `to` in `duration` seconds following an easing curve.
/// Works with f32, Vec2, Vec3, Vec4, Color and any type with `Lerp`.
///     let mut slide = Tween::new(vec2(-200.0, 300.0), vec2(100.0, 300.0), 0.5, ease::out_cubic);
///     slide.update(time::delta());
///     panel_position = slide.value();
#[derive(Clone, Copy, Debug)]
pub struct Tween<T: Lerp> {
    pub from: T,
    pub to: T,
    pub duration: f32,
    pub easing: ease::Function,
    pub elapsed: f32,
}

impl<T: Lerp> Tween<T> {
    #[inline]
    pub fn new(from: T, to: T, duration: f32, easing: ease::Function) -> Self {
        Self { from, to, duration, easing, elapsed: 0.0 }
    }
    /// Starts again from the beginning.
    #[inline]
    pub fn start(&mut self) {
        self.elapsed = 0.0;
    }
    /// Starts again towards a new value, from the current one (no jumps).
    #[inline]
    pub fn retarget(&mut self, to: T) {
        self.from = self.value();
        self.to = to;
        self.elapsed = 0.0;
    }
    #[inline]
    pub fn update(&mut self, dt: f32) {
        self.elapsed = (self.elapsed + dt).min(self.duration);
    }
    /// Linear progress in [0, 1]; a zero duration is done at once.
    #[inline]
    pub fn progress(&self) -> f32 {
        if self.duration > 0.0 {
            super::clamp(self.elapsed / self.duration, 0.0, 1.0)
        } else {
            1.0
        }
    }
    #[inline]
    pub fn done(&self) -> bool {
        self.progress() >= 1.0
    }
    #[inline]
    pub fn value(&self) -> T {
        lerp(self.from, self.to, (self.easing)(self.progress()))
    }
}
