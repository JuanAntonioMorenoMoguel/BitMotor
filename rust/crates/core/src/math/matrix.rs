//! 4x4 matrix of floats, column-major (the layout GPUs expect): m[column * 4 + row].
//! Transforms are combined right to left, as in math: (translate * rotate) * point rotates first.
//!     let projection = Mat4::ortho(0.0, 1280.0, 720.0, 0.0, -1.0, 1.0); // pixels with +Y down
//!     let world = Mat4::translate(vec3(x, y, 0.0)) * Mat4::rotate_z(angle);
//!
//! 3D: right-handed, +Y up, the camera looks down -Z. Rotations are quaternions (Quat).

use super::{Vec2, Vec3, Vec4};
use std::ops::Mul;

/// A rotation in 3D: a unit quaternion. Combine with *: (a * b) rotates by b, then by a.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Default for Quat {
    #[inline]
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Quat {
    pub const IDENTITY: Quat = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    #[inline]
    pub const fn new(x: f32, y: f32, z: f32, w: f32) -> Self {
        Self { x, y, z, w }
    }
    /// `angle` radians around `axis` (any length but zero), counter-clockwise looking down the axis.
    #[inline]
    pub fn from_axis_angle(axis: Vec3, angle: f32) -> Quat {
        let a = axis.normalize();
        let s = (angle * 0.5).sin();
        Quat::new(a.x * s, a.y * s, a.z * s, (angle * 0.5).cos())
    }
    /// Radians around X (pitch), then Y (yaw), then Z (roll), as euler(pitch, yaw, roll) = Y * X * Z.
    #[inline]
    pub fn from_euler(pitch: f32, yaw: f32, roll: f32) -> Quat {
        Self::from_axis_angle(Vec3::new(0.0, 1.0, 0.0), yaw)
            * Self::from_axis_angle(Vec3::new(1.0, 0.0, 0.0), pitch)
            * Self::from_axis_angle(Vec3::new(0.0, 0.0, 1.0), roll)
    }
    /// The rotation that turns -Z (forward) towards `direction`, keeping `up` as close to up as it can.
    #[inline]
    pub fn look_rotation(direction: Vec3, up: Vec3) -> Quat {
        let back = (-direction).normalize();
        if back.length() < 1e-6 {
            return Quat::IDENTITY;
        }
        let mut right = up.cross(back).normalize();
        if right.length() < 1e-6 {
            right = Vec3::new(0.0, 0.0, 1.0).cross(back).normalize();
        }
        let true_up = back.cross(right);
        let (m00, m11, m22) = (right.x, true_up.y, back.z);
        let trace = m00 + m11 + m22;
        let q = if trace > 0.0 {
            let s = (trace + 1.0).sqrt() * 2.0;
            Quat::new((true_up.z - back.y) / s, (back.x - right.z) / s, (right.y - true_up.x) / s, 0.25 * s)
        } else if m00 > m11 && m00 > m22 {
            let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
            Quat::new(0.25 * s, (true_up.x + right.y) / s, (back.x + right.z) / s, (true_up.z - back.y) / s)
        } else if m11 > m22 {
            let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
            Quat::new((true_up.x + right.y) / s, 0.25 * s, (back.y + true_up.z) / s, (back.x - right.z) / s)
        } else {
            let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
            Quat::new((back.x + right.z) / s, (back.y + true_up.z) / s, 0.25 * s, (right.y - true_up.x) / s)
        };
        q.normalized()
    }
    /// The shortest way from `a` to `b`, at `t` (0..1).
    #[inline]
    pub fn slerp(a: Quat, mut b: Quat, t: f32) -> Quat {
        let mut cosine = a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;
        if cosine < 0.0 {
            b = Quat::new(-b.x, -b.y, -b.z, -b.w);
            cosine = -cosine;
        }
        let (mut wa, mut wb) = (1.0 - t, t);
        if cosine < 0.9995 {
            let angle = cosine.acos();
            let sine = angle.sin();
            wa = ((1.0 - t) * angle).sin() / sine;
            wb = (t * angle).sin() / sine;
        }
        Quat::new(a.x * wa + b.x * wb, a.y * wa + b.y * wb, a.z * wa + b.z * wb, a.w * wa + b.w * wb).normalized()
    }
    /// The inverse of a unit quaternion.
    #[inline]
    pub fn conjugate(self) -> Quat {
        Quat::new(-self.x, -self.y, -self.z, self.w)
    }
    #[inline]
    pub fn normalized(self) -> Quat {
        let length = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if length < 1e-9 {
            return Quat::IDENTITY;
        }
        Quat::new(self.x / length, self.y / length, self.z / length, self.w / length)
    }
}

impl Mul for Quat {
    type Output = Quat;
    #[inline]
    fn mul(self, o: Quat) -> Quat {
        let Quat { x, y, z, w } = self;
        Quat::new(
            w * o.x + x * o.w + y * o.z - z * o.y,
            w * o.y - x * o.z + y * o.w + z * o.x,
            w * o.z + x * o.y - y * o.x + z * o.w,
            w * o.w - x * o.x - y * o.y - z * o.z,
        )
    }
}

impl Mul<Vec3> for Quat {
    type Output = Vec3;
    /// `v` rotated.
    #[inline]
    fn mul(self, v: Vec3) -> Vec3 {
        let u = Vec3::new(self.x, self.y, self.z);
        let t = u.cross(v) * 2.0;
        v + t * self.w + u.cross(t)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(C)]
pub struct Mat4 {
    pub m: [f32; 16],
}

impl Default for Mat4 {
    #[inline]
    fn default() -> Self {
        Self::IDENTITY
    }
}

impl Mat4 {
    pub const IDENTITY: Mat4 = Mat4 { m: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0] };

    #[inline]
    pub fn at(&self, row: usize, column: usize) -> f32 {
        self.m[column * 4 + row]
    }
    #[inline]
    pub fn at_mut(&mut self, row: usize, column: usize) -> &mut f32 {
        &mut self.m[column * 4 + row]
    }
    #[inline]
    pub fn translate(offset: Vec3) -> Mat4 {
        let mut r = Self::IDENTITY;
        r.m[12] = offset.x;
        r.m[13] = offset.y;
        r.m[14] = offset.z;
        r
    }
    #[inline]
    pub fn scale(factor: Vec3) -> Mat4 {
        let mut r = Self::IDENTITY;
        r.m[0] = factor.x;
        r.m[5] = factor.y;
        r.m[10] = factor.z;
        r
    }
    /// Rotation around Z: the only one 2D needs.
    #[inline]
    pub fn rotate_z(angle: f32) -> Mat4 {
        let (s, c) = angle.sin_cos();
        let mut r = Self::IDENTITY;
        r.m[0] = c;
        r.m[1] = s;
        r.m[4] = -s;
        r.m[5] = c;
        r
    }
    #[inline]
    pub fn rotate_x(angle: f32) -> Mat4 {
        let (s, c) = angle.sin_cos();
        let mut r = Self::IDENTITY;
        r.m[5] = c;
        r.m[6] = s;
        r.m[9] = -s;
        r.m[10] = c;
        r
    }
    #[inline]
    pub fn rotate_y(angle: f32) -> Mat4 {
        let (s, c) = angle.sin_cos();
        let mut r = Self::IDENTITY;
        r.m[0] = c;
        r.m[2] = -s;
        r.m[8] = s;
        r.m[10] = c;
        r
    }
    #[inline]
    pub fn rotate(q: Quat) -> Mat4 {
        let Quat { x, y, z, w } = q.normalized();
        let mut r = Self::IDENTITY;
        r.m[0] = 1.0 - 2.0 * (y * y + z * z);
        r.m[1] = 2.0 * (x * y + z * w);
        r.m[2] = 2.0 * (x * z - y * w);
        r.m[4] = 2.0 * (x * y - z * w);
        r.m[5] = 1.0 - 2.0 * (x * x + z * z);
        r.m[6] = 2.0 * (y * z + x * w);
        r.m[8] = 2.0 * (x * z + y * w);
        r.m[9] = 2.0 * (y * z - x * w);
        r.m[10] = 1.0 - 2.0 * (x * x + y * y);
        r
    }
    /// Scale, then rotate, then move: where an object is.
    #[inline]
    pub fn transform(position: Vec3, rotation: Quat, scale: Vec3) -> Mat4 {
        let mut r = Self::rotate(rotation);
        for row in 0..3 {
            *r.at_mut(row, 0) *= scale.x;
            *r.at_mut(row, 1) *= scale.y;
            *r.at_mut(row, 2) *= scale.z;
        }
        r.m[12] = position.x;
        r.m[13] = position.y;
        r.m[14] = position.z;
        r
    }
    /// Perspective projection to clip space with depth in [0, 1], `fov_y` radians from top to bottom.
    #[inline]
    pub fn perspective(fov_y: f32, aspect: f32, near: f32, far: f32) -> Mat4 {
        let f = 1.0 / (fov_y * 0.5).tan();
        let mut r = Self::IDENTITY;
        r.m[0] = f / aspect;
        r.m[5] = f;
        r.m[10] = far / (near - far);
        r.m[11] = -1.0;
        r.m[14] = near * far / (near - far);
        r.m[15] = 0.0;
        r
    }
    /// The view matrix of a camera at `eye` looking at `target`.
    #[inline]
    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Mat4 {
        let forward = (target - eye).normalize();
        let mut right = forward.cross(up).normalize();
        if right.length() < 1e-6 {
            right = forward.cross(Vec3::new(0.0, 0.0, 1.0)).normalize();
        }
        let true_up = right.cross(forward);
        let mut r = Self::IDENTITY;
        *r.at_mut(0, 0) = right.x;
        *r.at_mut(0, 1) = right.y;
        *r.at_mut(0, 2) = right.z;
        *r.at_mut(1, 0) = true_up.x;
        *r.at_mut(1, 1) = true_up.y;
        *r.at_mut(1, 2) = true_up.z;
        *r.at_mut(2, 0) = -forward.x;
        *r.at_mut(2, 1) = -forward.y;
        *r.at_mut(2, 2) = -forward.z;
        *r.at_mut(0, 3) = -right.dot(eye);
        *r.at_mut(1, 3) = -true_up.dot(eye);
        *r.at_mut(2, 3) = forward.dot(eye);
        r
    }
    /// Orthographic projection to clip space with depth in [0, 1].
    /// ortho(0, width, height, 0, -1, 1) gives pixel coordinates with +Y down.
    #[inline]
    pub fn ortho(left: f32, right: f32, bottom: f32, top: f32, near: f32, far: f32) -> Mat4 {
        let mut r = Self::IDENTITY;
        r.m[0] = 2.0 / (right - left);
        r.m[5] = 2.0 / (top - bottom);
        r.m[10] = 1.0 / (far - near);
        r.m[12] = -(right + left) / (right - left);
        r.m[13] = -(top + bottom) / (top - bottom);
        r.m[14] = -near / (far - near);
        r
    }
    /// Transforms a point (w = 1) and divides by w.
    #[inline]
    pub fn transform_point(&self, point: Vec3) -> Vec3 {
        let r = *self * point.extend(1.0);
        if r.w != 0.0 {
            r.xyz() / r.w
        } else {
            r.xyz()
        }
    }
    #[inline]
    pub fn transform_point2(&self, point: Vec2) -> Vec2 {
        self.transform_point(point.extend(0.0)).xy()
    }
    /// Transforms a direction (w = 0): rotation and scale, no movement.
    #[inline]
    pub fn transform_direction(&self, direction: Vec3) -> Vec3 {
        (*self * direction.extend(0.0)).xyz()
    }
    /// Inverse matrix. A matrix that cannot be inverted gives the identity.
    #[inline]
    pub fn inverse(&self) -> Mat4 {
        let m = &self.m;
        let mut inv = [0.0f32; 16];
        inv[0] = m[5] * m[10] * m[15] - m[5] * m[11] * m[14] - m[9] * m[6] * m[15] + m[9] * m[7] * m[14]
            + m[13] * m[6] * m[11] - m[13] * m[7] * m[10];
        inv[4] = -m[4] * m[10] * m[15] + m[4] * m[11] * m[14] + m[8] * m[6] * m[15] - m[8] * m[7] * m[14]
            - m[12] * m[6] * m[11] + m[12] * m[7] * m[10];
        inv[8] = m[4] * m[9] * m[15] - m[4] * m[11] * m[13] - m[8] * m[5] * m[15] + m[8] * m[7] * m[13]
            + m[12] * m[5] * m[11] - m[12] * m[7] * m[9];
        inv[12] = -m[4] * m[9] * m[14] + m[4] * m[10] * m[13] + m[8] * m[5] * m[14] - m[8] * m[6] * m[13]
            - m[12] * m[5] * m[10] + m[12] * m[6] * m[9];
        inv[1] = -m[1] * m[10] * m[15] + m[1] * m[11] * m[14] + m[9] * m[2] * m[15] - m[9] * m[3] * m[14]
            - m[13] * m[2] * m[11] + m[13] * m[3] * m[10];
        inv[5] = m[0] * m[10] * m[15] - m[0] * m[11] * m[14] - m[8] * m[2] * m[15] + m[8] * m[3] * m[14]
            + m[12] * m[2] * m[11] - m[12] * m[3] * m[10];
        inv[9] = -m[0] * m[9] * m[15] + m[0] * m[11] * m[13] + m[8] * m[1] * m[15] - m[8] * m[3] * m[13]
            - m[12] * m[1] * m[11] + m[12] * m[3] * m[9];
        inv[13] = m[0] * m[9] * m[14] - m[0] * m[10] * m[13] - m[8] * m[1] * m[14] + m[8] * m[2] * m[13]
            + m[12] * m[1] * m[10] - m[12] * m[2] * m[9];
        inv[2] = m[1] * m[6] * m[15] - m[1] * m[7] * m[14] - m[5] * m[2] * m[15] + m[5] * m[3] * m[14]
            + m[13] * m[2] * m[7] - m[13] * m[3] * m[6];
        inv[6] = -m[0] * m[6] * m[15] + m[0] * m[7] * m[14] + m[4] * m[2] * m[15] - m[4] * m[3] * m[14]
            - m[12] * m[2] * m[7] + m[12] * m[3] * m[6];
        inv[10] = m[0] * m[5] * m[15] - m[0] * m[7] * m[13] - m[4] * m[1] * m[15] + m[4] * m[3] * m[13]
            + m[12] * m[1] * m[7] - m[12] * m[3] * m[5];
        inv[14] = -m[0] * m[5] * m[14] + m[0] * m[6] * m[13] + m[4] * m[1] * m[14] - m[4] * m[2] * m[13]
            - m[12] * m[1] * m[6] + m[12] * m[2] * m[5];
        inv[3] = -m[1] * m[6] * m[11] + m[1] * m[7] * m[10] + m[5] * m[2] * m[11] - m[5] * m[3] * m[10]
            - m[9] * m[2] * m[7] + m[9] * m[3] * m[6];
        inv[7] = m[0] * m[6] * m[11] - m[0] * m[7] * m[10] - m[4] * m[2] * m[11] + m[4] * m[3] * m[10]
            + m[8] * m[2] * m[7] - m[8] * m[3] * m[6];
        inv[11] = -m[0] * m[5] * m[11] + m[0] * m[7] * m[9] + m[4] * m[1] * m[11] - m[4] * m[3] * m[9]
            - m[8] * m[1] * m[7] + m[8] * m[3] * m[5];
        inv[15] = m[0] * m[5] * m[10] - m[0] * m[6] * m[9] - m[4] * m[1] * m[10] + m[4] * m[2] * m[9]
            + m[8] * m[1] * m[6] - m[8] * m[2] * m[5];
        let determinant = m[0] * inv[0] + m[1] * inv[4] + m[2] * inv[8] + m[3] * inv[12];
        if determinant.abs() < 1e-12 {
            return Self::IDENTITY;
        }
        Mat4 { m: inv.map(|v| v / determinant) }
    }
}

impl Mul for Mat4 {
    type Output = Mat4;
    #[inline]
    fn mul(self, other: Mat4) -> Mat4 {
        let mut result = Mat4 { m: [0.0; 16] };
        for column in 0..4 {
            for row in 0..4 {
                let mut sum = 0.0;
                for k in 0..4 {
                    sum += self.at(row, k) * other.at(k, column);
                }
                result.m[column * 4 + row] = sum;
            }
        }
        result
    }
}

impl Mul<Vec4> for Mat4 {
    type Output = Vec4;
    #[inline]
    fn mul(self, v: Vec4) -> Vec4 {
        let m = &self.m;
        Vec4::new(
            m[0] * v.x + m[4] * v.y + m[8] * v.z + m[12] * v.w,
            m[1] * v.x + m[5] * v.y + m[9] * v.z + m[13] * v.w,
            m[2] * v.x + m[6] * v.y + m[10] * v.z + m[14] * v.w,
            m[3] * v.x + m[7] * v.y + m[11] * v.z + m[15] * v.w,
        )
    }
}
