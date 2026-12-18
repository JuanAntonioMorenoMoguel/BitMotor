//! Plain shapes in one colour, for interfaces, debug drawing and simple games. They are filled pixel row by
//! pixel row, so their edges are as crisp as the sprites around them, and they go into the same frame as the
//! sprites (in the Hud by default; any other layer follows the camera and, in the World, the depth order).
//!
//!     ui::rect(Rect::new(10.0, 10.0, 80.0, 12.0), colors::NAVY, Layer::Hud, 0.0);
//!     ui::line(a, b, colors::RED, 2.0, Layer::Hud, 0.0);

use crate::text::detail::white_pixel;
use bitmotor_core::colors::Color;
use bitmotor_core::math::{Rect, Vec2};
use bitmotor_core::render::{sprite, Layer, Sprite2D};

/// A rectangle of the white pixel: every shape is made of these.
pub(crate) fn fill_span(left: f32, right: f32, y: f32, height: f32, color: Color, layer: Layer, depth: f32) {
    if right <= left || height <= 0.0 || color.a <= 0.0 {
        return;
    }
    sprite::draw(&Sprite2D {
        region: white_pixel(),
        position: Vec2::new(left, y),
        scale: Vec2::new(right - left, height),
        origin: Some(Vec2::ZERO),
        color,
        layer,
        depth,
        ..Default::default()
    });
}

/// One row of a filled polygon: pixels [left, right) of row y.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub left: f32,
    pub right: f32,
    pub y: f32,
}

/// The rows of a polygon (even-odd), sampled at each pixel's centre.
pub fn scan_polygon(points: &[Vec2]) -> Vec<Span> {
    let mut spans = Vec::new();
    if points.len() < 3 {
        return spans;
    }
    let top = points.iter().map(|p| p.y).fold(f32::INFINITY, f32::min);
    let bottom = points.iter().map(|p| p.y).fold(f32::NEG_INFINITY, f32::max);
    let mut crossings: Vec<f32> = Vec::new();
    let mut row = top.floor();
    while row < bottom {
        let y = row + 0.5;
        crossings.clear();
        for i in 0..points.len() {
            let (a, b) = (points[i], points[(i + 1) % points.len()]);
            if (a.y <= y && b.y > y) || (b.y <= y && a.y > y) {
                crossings.push(a.x + (y - a.y) / (b.y - a.y) * (b.x - a.x));
            }
        }
        crossings.sort_by(f32::total_cmp);
        for pair in crossings.chunks_exact(2) {
            let (left, right) = (pair[0].round(), pair[1].round());
            if right > left {
                spans.push(Span { left, right, y: row });
            }
        }
        row += 1.0;
    }
    spans
}

pub fn rect(area: Rect, color: Color, layer: Layer, depth: f32) {
    fill_span(area.x, area.x + area.width, area.y, area.height, color, layer, depth);
}

/// A border `thickness` pixels wide just inside the area.
pub fn rect_outline(area: Rect, color: Color, thickness: f32, layer: Layer, depth: f32) {
    let t = thickness.min(area.width.min(area.height) * 0.5);
    if t <= 0.0 {
        return;
    }
    fill_span(area.x, area.right(), area.y, t, color, layer, depth);
    fill_span(area.x, area.right(), area.bottom() - t, t, color, layer, depth);
    fill_span(area.x, area.x + t, area.y + t, area.height - 2.0 * t, color, layer, depth);
    fill_span(area.right() - t, area.right(), area.y + t, area.height - 2.0 * t, color, layer, depth);
}

pub fn line(from: Vec2, to: Vec2, color: Color, thickness: f32, layer: Layer, depth: f32) {
    if thickness <= 0.0 || color.a <= 0.0 {
        return;
    }
    let d = to - from;
    // Straight lines are rectangles; slanted ones a rotated rectangle around the segment.
    let half = thickness * 0.5;
    if d.x == 0.0 && d.y == 0.0 {
        fill_span(from.x - half, from.x + half, from.y - half, thickness, color, layer, depth);
    } else if d.y == 0.0 {
        fill_span(from.x.min(to.x), from.x.max(to.x), from.y - half, thickness, color, layer, depth);
    } else if d.x == 0.0 {
        fill_span(from.x - half, from.x + half, from.y.min(to.y), d.y.abs(), color, layer, depth);
    } else {
        sprite::draw(&Sprite2D {
            region: white_pixel(),
            position: from,
            rotation: d.angle(),
            scale: Vec2::new(d.length(), thickness),
            origin: Some(Vec2::new(0.0, 0.5)),
            color,
            layer,
            depth,
            ..Default::default()
        });
    }
}

pub fn circle(center: Vec2, radius: f32, color: Color, layer: Layer, depth: f32) {
    if radius <= 0.0 {
        return;
    }
    let mut row = (center.y - radius).floor();
    while row < center.y + radius {
        let dy = row + 0.5 - center.y;
        if dy.abs() < radius {
            let half = (radius * radius - dy * dy).sqrt();
            fill_span((center.x - half).round(), (center.x + half).round(), row, 1.0, color, layer, depth);
        }
        row += 1.0;
    }
}

/// A ring `thickness` pixels wide just inside the radius.
pub fn circle_outline(center: Vec2, radius: f32, color: Color, thickness: f32, layer: Layer, depth: f32) {
    if radius <= 0.0 || thickness <= 0.0 {
        return;
    }
    let inner = (radius - thickness).max(0.0);
    let mut row = (center.y - radius).floor();
    while row < center.y + radius {
        let dy = row + 0.5 - center.y;
        if dy.abs() < radius {
            let outer = (radius * radius - dy * dy).sqrt();
            let (left, right) = ((center.x - outer).round(), (center.x + outer).round());
            if dy.abs() >= inner {
                fill_span(left, right, row, 1.0, color, layer, depth);
            } else {
                let hole = (inner * inner - dy * dy).sqrt();
                fill_span(left, (center.x - hole).round(), row, 1.0, color, layer, depth);
                fill_span((center.x + hole).round(), right, row, 1.0, color, layer, depth);
            }
        }
        row += 1.0;
    }
}

pub fn triangle(a: Vec2, b: Vec2, c: Vec2, color: Color, layer: Layer, depth: f32) {
    polygon(&[a, b, c], color, layer, depth);
}

/// Any polygon, convex or not, its points in order (either direction). Crossing edges fill even-odd.
pub fn polygon(points: &[Vec2], color: Color, layer: Layer, depth: f32) {
    if color.a <= 0.0 {
        return;
    }
    for s in scan_polygon(points) {
        fill_span(s.left, s.right, s.y, 1.0, color, layer, depth);
    }
}
