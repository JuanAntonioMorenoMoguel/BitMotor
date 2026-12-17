//! What part of the world the screen shows. The game keeps its cameras and says which one to use each frame.
//!     let mut camera = Camera2D::default();     // position is the world point at the centre of the screen
//!     camera.position = damp(camera.position, player, 8.0, time::delta());
//!     camera.add_shake(0.5);                    // an explosion
//!     camera.update();                          // in update: the shake fades out
//!     set_camera(&camera);                      // in draw, before drawing the world

use crate::math::{clamp, noise_1d, Vec2};
use std::cell::RefCell;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera2D {
    /// World point at the centre of the screen.
    pub position: Vec2,
    /// 2 shows everything twice as big.
    pub zoom: f32,
    /// Radians: turns the view (the world appears turned the other way).
    pub rotation: f32,
    /// Shake: trauma (0..1) grows with add_shake and fades by shake_decay per second in update. The shake is
    /// trauma squared, scaled by Settings::screen_shake.
    pub trauma: f32,
    pub shake_decay: f32,
    /// Strongest shake, at trauma 1: pixels and radians.
    pub max_shake: f32,
    pub max_shake_angle: f32,
    /// How fast it trembles (noise steps per second).
    pub shake_speed: f32,
    /// Internal: shake time, moved by update.
    pub shake_time: f32,
}

impl Default for Camera2D {
    fn default() -> Self {
        Self {
            position: Vec2::ZERO,
            zoom: 1.0,
            rotation: 0.0,
            trauma: 0.0,
            shake_decay: 1.5,
            max_shake: 8.0,
            max_shake_angle: 0.05,
            shake_speed: 25.0,
            shake_time: 0.0,
        }
    }
}

fn shake_amount(camera: &Camera2D) -> f32 {
    let trauma = clamp(camera.trauma, 0.0, 1.0);
    trauma * trauma * crate::settings::get().screen_shake.max(0.0)
}

impl Camera2D {
    /// A camera centred on `position`.
    pub fn at(position: Vec2) -> Self {
        Self { position, ..Default::default() }
    }
    pub fn add_shake(&mut self, amount: f32) {
        self.trauma = clamp(self.trauma + amount, 0.0, 1.0);
    }
    /// Call once per update: fades the trauma and moves the shake along.
    pub fn update(&mut self) {
        let dt = crate::time::delta();
        self.trauma = (self.trauma - self.shake_decay * dt).max(0.0);
        self.shake_time += self.shake_speed * dt;
        if self.trauma <= 0.0 {
            self.shake_time = 0.0;
        }
    }
    /// The current shake, already scaled by the player's setting.
    pub fn shake_offset(&self) -> Vec2 {
        let amount = shake_amount(self);
        if amount <= 0.0 {
            return Vec2::ZERO;
        }
        Vec2::new(noise_1d(self.shake_time, 1), noise_1d(self.shake_time, 2)) * (self.max_shake * amount)
    }
    pub fn shake_angle(&self) -> f32 {
        let amount = shake_amount(self);
        if amount <= 0.0 { 0.0 } else { noise_1d(self.shake_time, 3) * self.max_shake_angle * amount }
    }
    /// World pixels -> screen pixels (logical), with this camera (shake included).
    pub fn to_screen(&self, world: Vec2) -> Vec2 {
        let relative = (world - self.position).rotate(-(self.rotation + self.shake_angle())) * self.zoom;
        relative + super::sprite::view_center() + self.shake_offset()
    }
    /// Screen pixels (logical) -> world pixels.
    pub fn to_world(&self, screen: Vec2) -> Vec2 {
        let relative = screen - super::sprite::view_center() - self.shake_offset();
        let zoom = if self.zoom != 0.0 { self.zoom } else { 1.0 };
        (relative * (1.0 / zoom)).rotate(self.rotation + self.shake_angle()) + self.position
    }
}

thread_local! {
    pub(crate) static ACTIVE: RefCell<Camera2D> = RefCell::new(Camera2D::default());
}

/// The camera for the rest of this frame's drawing. Each frame starts with a camera at the centre of the
/// screen (world pixels = screen pixels).
pub fn set_camera(camera: &Camera2D) {
    ACTIVE.with(|a| *a.borrow_mut() = *camera);
}

/// The camera in use now.
pub fn current_camera() -> Camera2D {
    ACTIVE.with(|a| *a.borrow())
}

pub(crate) fn default_camera() -> Camera2D {
    Camera2D::at(super::sprite::view_center())
}
