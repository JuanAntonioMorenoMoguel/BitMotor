use super::Vec2;
use serde::{Deserialize, Serialize};

/// Rectangles for hit tests, layouts and culling. Screen convention: +Y points down, so top() is the
/// smallest Y.
///     let button = Rect::new(20.0, 20.0, 120.0, 32.0);
///     if button.contains(input::mouse()) { ... }
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    #[inline]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }
    #[inline]
    pub fn at(position: Vec2, size: Vec2) -> Self {
        Self::new(position.x, position.y, size.x, size.y)
    }
    #[inline]
    pub fn from_center(center: Vec2, size: Vec2) -> Self {
        Self::at(center - size * 0.5, size)
    }
    /// Smallest rectangle that contains both points, in any order.
    #[inline]
    pub fn from_corners(a: Vec2, b: Vec2) -> Self {
        let low = Vec2::new(a.x.min(b.x), a.y.min(b.y));
        let high = Vec2::new(a.x.max(b.x), a.y.max(b.y));
        Self::at(low, high - low)
    }
    #[inline]
    pub fn left(&self) -> f32 { self.x }
    #[inline]
    pub fn right(&self) -> f32 { self.x + self.width }
    #[inline]
    pub fn top(&self) -> f32 { self.y }
    #[inline]
    pub fn bottom(&self) -> f32 { self.y + self.height }
    #[inline]
    pub fn position(&self) -> Vec2 { Vec2::new(self.x, self.y) }
    #[inline]
    pub fn size(&self) -> Vec2 { Vec2::new(self.width, self.height) }
    #[inline]
    pub fn center(&self) -> Vec2 { Vec2::new(self.x + self.width * 0.5, self.y + self.height * 0.5) }
    /// The left and top edges are inside, the right and bottom ones are not: tiles never share a point.
    #[inline]
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.x && p.x < self.right() && p.y >= self.y && p.y < self.bottom()
    }
    #[inline]
    pub fn contains_rect(&self, r: &Rect) -> bool {
        r.x >= self.x && r.y >= self.y && r.right() <= self.right() && r.bottom() <= self.bottom()
    }
    /// Touching edges do not count as overlapping.
    #[inline]
    pub fn overlaps(&self, r: &Rect) -> bool {
        self.x < r.right() && r.x < self.right() && self.y < r.bottom() && r.y < self.bottom()
    }
    /// The shared area; an empty Rect (0 size) if they do not overlap.
    #[inline]
    pub fn intersection(&self, r: &Rect) -> Rect {
        if !self.overlaps(r) {
            return Rect::default();
        }
        Rect::from_corners(
            Vec2::new(self.x.max(r.x), self.y.max(r.y)),
            Vec2::new(self.right().min(r.right()), self.bottom().min(r.bottom())),
        )
    }
    /// Grows `amount` on every side (negative shrinks, never below 0 size).
    #[inline]
    pub fn expand(&self, amount: f32) -> Rect {
        self.expand_xy(Vec2::splat(amount))
    }
    #[inline]
    pub fn expand_xy(&self, amount: Vec2) -> Rect {
        let size = Vec2::new((self.width + amount.x * 2.0).max(0.0), (self.height + amount.y * 2.0).max(0.0));
        Rect::from_center(self.center(), size)
    }
    /// Closest point inside the rectangle (the point itself if it is inside).
    #[inline]
    pub fn clamp(&self, p: Vec2) -> Vec2 {
        Vec2::new(super::clamp(p.x, self.x, self.right()), super::clamp(p.y, self.y, self.bottom()))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Circle {
    pub center: Vec2,
    pub radius: f32,
}

impl Circle {
    #[inline]
    pub fn new(center: Vec2, radius: f32) -> Self {
        Self { center, radius }
    }
    #[inline]
    pub fn contains(&self, p: Vec2) -> bool {
        (p - self.center).length_squared() <= self.radius * self.radius
    }
    #[inline]
    pub fn overlaps(&self, other: &Circle) -> bool {
        let radii = self.radius + other.radius;
        (other.center - self.center).length_squared() < radii * radii
    }
    #[inline]
    pub fn overlaps_rect(&self, rect: &Rect) -> bool {
        if rect.width <= 0.0 || rect.height <= 0.0 {
            return false;
        }
        (rect.clamp(self.center) - self.center).length_squared() < self.radius * self.radius
    }
    #[inline]
    pub fn bounds(&self) -> Rect {
        Rect::from_center(self.center, Vec2::splat(self.radius * 2.0))
    }
}
