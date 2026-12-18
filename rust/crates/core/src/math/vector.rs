//! 2, 3 and 4 component vectors of floats. Plain data with the usual operators.
//!     let mut position = Vec2::new(0.0, 0.0);
//!     position += velocity * time::delta();
//!     let tint = Vec2::new(1.0, 2.0) * Vec2::new(3.0, 4.0); // component by component: (3, 8)

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::ops::{Add, AddAssign, Div, DivAssign, Mul, MulAssign, Neg, Sub, SubAssign};

macro_rules! vector {
    ($name:ident, $n:literal, $($f:ident),+) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq)]
        #[repr(C)]
        pub struct $name {
            $(pub $f: f32),+
        }

        impl $name {
            pub const ZERO: Self = Self { $($f: 0.0),+ };
            pub const ONE: Self = Self { $($f: 1.0),+ };
            #[inline]
            pub const fn new($($f: f32),+) -> Self { Self { $($f),+ } }
            /// The same value in every component.
            #[inline]
            pub const fn splat(v: f32) -> Self { Self { $($f: v),+ } }
            #[inline]
            pub fn dot(self, o: Self) -> f32 { 0.0 $(+ self.$f * o.$f)+ }
            #[inline]
            pub fn length_squared(self) -> f32 { self.dot(self) }
            #[inline]
            pub fn length(self) -> f32 { self.dot(self).sqrt() }
            #[inline]
            pub fn to_array(self) -> [f32; $n] { [$(self.$f),+] }
            #[inline]
            pub fn from_array(a: [f32; $n]) -> Self {
                let mut i = 0;
                $(let $f = a[i]; i += 1;)+
                let _ = i;
                Self { $($f),+ }
            }
        }

        impl Neg for $name { type Output = Self; #[inline] fn neg(self) -> Self { Self { $($f: -self.$f),+ } } }
        impl Add for $name { type Output = Self; #[inline] fn add(self, o: Self) -> Self { Self { $($f: self.$f + o.$f),+ } } }
        impl Sub for $name { type Output = Self; #[inline] fn sub(self, o: Self) -> Self { Self { $($f: self.$f - o.$f),+ } } }
        impl Mul for $name { type Output = Self; #[inline] fn mul(self, o: Self) -> Self { Self { $($f: self.$f * o.$f),+ } } }
        impl Div for $name { type Output = Self; #[inline] fn div(self, o: Self) -> Self { Self { $($f: self.$f / o.$f),+ } } }
        impl Mul<f32> for $name { type Output = Self; #[inline] fn mul(self, s: f32) -> Self { Self { $($f: self.$f * s),+ } } }
        impl Div<f32> for $name { type Output = Self; #[inline] fn div(self, s: f32) -> Self { Self { $($f: self.$f / s),+ } } }
        impl Mul<$name> for f32 { type Output = $name; #[inline] fn mul(self, v: $name) -> $name { v * self } }
        impl AddAssign for $name { #[inline] fn add_assign(&mut self, o: Self) { *self = *self + o; } }
        impl SubAssign for $name { #[inline] fn sub_assign(&mut self, o: Self) { *self = *self - o; } }
        impl MulAssign for $name { #[inline] fn mul_assign(&mut self, o: Self) { *self = *self * o; } }
        impl DivAssign for $name { #[inline] fn div_assign(&mut self, o: Self) { *self = *self / o; } }
        impl MulAssign<f32> for $name { #[inline] fn mul_assign(&mut self, s: f32) { *self = *self * s; } }
        impl DivAssign<f32> for $name { #[inline] fn div_assign(&mut self, s: f32) { *self = *self / s; } }

        impl crate::math::Lerp for $name {
            #[inline]
            fn lerp(a: Self, b: Self, t: f32) -> Self { a + (b - a) * t }
        }

        // Saved as a JSON list [x, y, ...], like the C++ version.
        impl Serialize for $name {
            #[inline]
            fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> { self.to_array().serialize(s) }
        }
        impl<'de> Deserialize<'de> for $name {
            #[inline]
            fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
                <[f32; $n]>::deserialize(d).map(Self::from_array)
            }
        }
    };
}

vector!(Vec2, 2, x, y);
vector!(Vec3, 3, x, y, z);
vector!(Vec4, 4, x, y, z, w);

/// Shorthand constructors: `vec2(1.0, 2.0)`.
#[inline]
pub const fn vec2(x: f32, y: f32) -> Vec2 {
    Vec2 { x, y }
}
#[inline]
pub const fn vec3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}
#[inline]
pub const fn vec4(x: f32, y: f32, z: f32, w: f32) -> Vec4 {
    Vec4 { x, y, z, w }
}

impl Vec2 {
    /// 2D cross product: the Z of the 3D one. Positive when `o` is clockwise from `self` on screen.
    #[inline]
    pub fn cross(self, o: Vec2) -> f32 {
        self.x * o.y - self.y * o.x
    }
    #[inline]
    pub fn extend(self, z: f32) -> Vec3 {
        Vec3::new(self.x, self.y, z)
    }
    #[inline]
    pub fn distance(self, o: Vec2) -> f32 {
        (o - self).length()
    }
    /// Same direction with length 1. A zero (or almost zero) vector gives (0, 0), never NaN.
    #[inline]
    pub fn normalize(self) -> Vec2 {
        let length = self.length();
        if length > 1e-6 {
            self / length
        } else {
            Vec2::ZERO
        }
    }
    /// Rotated by `angle` radians (clockwise on screen, where +Y points down).
    #[inline]
    pub fn rotate(self, angle: f32) -> Vec2 {
        let (s, c) = angle.sin_cos();
        Vec2::new(self.x * c - self.y * s, self.x * s + self.y * c)
    }
    /// Angle of the vector: 0 points right (+X), PI/2 points down (+Y).
    #[inline]
    pub fn angle(self) -> f32 {
        self.y.atan2(self.x)
    }
    /// A vector of the given length pointing at `angle`.
    #[inline]
    pub fn from_angle(angle: f32, length: f32) -> Vec2 {
        Vec2::new(angle.cos() * length, angle.sin() * length)
    }
}

impl Vec3 {
    #[inline]
    pub fn cross(self, b: Vec3) -> Vec3 {
        Vec3::new(self.y * b.z - self.z * b.y, self.z * b.x - self.x * b.z, self.x * b.y - self.y * b.x)
    }
    #[inline]
    pub fn xy(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
    #[inline]
    pub fn extend(self, w: f32) -> Vec4 {
        Vec4::new(self.x, self.y, self.z, w)
    }
    #[inline]
    pub fn distance(self, o: Vec3) -> f32 {
        (o - self).length()
    }
    #[inline]
    pub fn normalize(self) -> Vec3 {
        let length = self.length();
        if length > 1e-6 {
            self / length
        } else {
            Vec3::ZERO
        }
    }
}

impl Vec4 {
    #[inline]
    pub fn xy(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }
    #[inline]
    pub fn xyz(self) -> Vec3 {
        Vec3::new(self.x, self.y, self.z)
    }
}
