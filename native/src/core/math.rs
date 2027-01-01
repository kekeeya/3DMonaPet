//! Vectors, turns and matrices, worked out the way three.js does (the other
//! version of the pet is drawn with it), so that both move just alike.

use std::ops::{Add, AddAssign, Mul, Neg, Sub, SubAssign};

pub const DEG: f64 = std::f64::consts::PI / 180.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V2 {
    pub x: f64,
    pub y: f64,
}

pub const fn v2(x: f64, y: f64) -> V2 {
    V2 { x, y }
}

impl V2 {
    pub fn length(self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    pub fn distance(self, to: V2) -> f64 {
        v2(self.x - to.x, self.y - to.y).length()
    }

    /// No longer than `most`.
    pub fn clamp_length(self, most: f64) -> V2 {
        let length = self.length();
        if length > most { self * (most / length) } else { self }
    }

    pub fn lerp(self, to: V2, k: f64) -> V2 {
        v2(self.x + (to.x - self.x) * k, self.y + (to.y - self.y) * k)
    }
}

impl Add for V2 {
    type Output = V2;
    fn add(self, b: V2) -> V2 {
        v2(self.x + b.x, self.y + b.y)
    }
}

impl Sub for V2 {
    type Output = V2;
    fn sub(self, b: V2) -> V2 {
        v2(self.x - b.x, self.y - b.y)
    }
}

impl Mul<f64> for V2 {
    type Output = V2;
    fn mul(self, k: f64) -> V2 {
        v2(self.x * k, self.y * k)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct V3 {
    pub x: f64,
    pub y: f64,
    pub z: f64,
}

pub const fn v3(x: f64, y: f64, z: f64) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub const ZERO: V3 = v3(0.0, 0.0, 0.0);
    pub const ONE: V3 = v3(1.0, 1.0, 1.0);
    pub const X: V3 = v3(1.0, 0.0, 0.0);
    pub const Y: V3 = v3(0.0, 1.0, 0.0);
    pub const Z: V3 = v3(0.0, 0.0, 1.0);

    pub fn dot(self, b: V3) -> f64 {
        self.x * b.x + self.y * b.y + self.z * b.z
    }

    pub fn cross(self, b: V3) -> V3 {
        v3(self.y * b.z - self.z * b.y, self.z * b.x - self.x * b.z, self.x * b.y - self.y * b.x)
    }

    pub fn length_sq(self) -> f64 {
        self.dot(self)
    }

    pub fn length(self) -> f64 {
        self.length_sq().sqrt()
    }

    pub fn distance(self, to: V3) -> f64 {
        (self - to).length()
    }

    /// One long; nothing at all stays nothing.
    pub fn normalize(self) -> V3 {
        let length = self.length();
        self * (1.0 / if length == 0.0 { 1.0 } else { length })
    }

    pub fn lerp(self, to: V3, k: f64) -> V3 {
        self + (to - self) * k
    }

    pub fn min(self, b: V3) -> V3 {
        v3(self.x.min(b.x), self.y.min(b.y), self.z.min(b.z))
    }

    pub fn max(self, b: V3) -> V3 {
        v3(self.x.max(b.x), self.y.max(b.y), self.z.max(b.z))
    }

    /// What of it lies square to `normal`.
    pub fn project_on_plane(self, normal: V3) -> V3 {
        let long = normal.length_sq();
        if long == 0.0 {
            return self;
        }
        self - normal * (normal.dot(self) / long)
    }

    pub fn turned(self, q: Quat) -> V3 {
        let tx = 2.0 * (q.y * self.z - q.z * self.y);
        let ty = 2.0 * (q.z * self.x - q.x * self.z);
        let tz = 2.0 * (q.x * self.y - q.y * self.x);
        v3(
            self.x + q.w * tx + q.y * tz - q.z * ty,
            self.y + q.w * ty + q.z * tx - q.x * tz,
            self.z + q.w * tz + q.x * ty - q.y * tx,
        )
    }

    /// As a place, moved by `m` (its perspective too).
    pub fn applied(self, m: &Mat4) -> V3 {
        let e = &m.0;
        let w = 1.0 / (e[3] * self.x + e[7] * self.y + e[11] * self.z + e[15]);
        v3(
            (e[0] * self.x + e[4] * self.y + e[8] * self.z + e[12]) * w,
            (e[1] * self.x + e[5] * self.y + e[9] * self.z + e[13]) * w,
            (e[2] * self.x + e[6] * self.y + e[10] * self.z + e[14]) * w,
        )
    }

    /// As a direction, turned by `m`, one long.
    pub fn directed(self, m: &Mat4) -> V3 {
        let e = &m.0;
        v3(
            e[0] * self.x + e[4] * self.y + e[8] * self.z,
            e[1] * self.x + e[5] * self.y + e[9] * self.z,
            e[2] * self.x + e[6] * self.y + e[10] * self.z,
        )
        .normalize()
    }
}

impl Add for V3 {
    type Output = V3;
    fn add(self, b: V3) -> V3 {
        v3(self.x + b.x, self.y + b.y, self.z + b.z)
    }
}

impl AddAssign for V3 {
    fn add_assign(&mut self, b: V3) {
        *self = *self + b;
    }
}

impl Sub for V3 {
    type Output = V3;
    fn sub(self, b: V3) -> V3 {
        v3(self.x - b.x, self.y - b.y, self.z - b.z)
    }
}

impl SubAssign for V3 {
    fn sub_assign(&mut self, b: V3) {
        *self = *self - b;
    }
}

impl Mul<f64> for V3 {
    type Output = V3;
    fn mul(self, k: f64) -> V3 {
        v3(self.x * k, self.y * k, self.z * k)
    }
}

impl Neg for V3 {
    type Output = V3;
    fn neg(self) -> V3 {
        v3(-self.x, -self.y, -self.z)
    }
}

/// A turn, as a quaternion.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f64,
    pub y: f64,
    pub z: f64,
    pub w: f64,
}

impl Default for Quat {
    fn default() -> Quat {
        Quat::IDENTITY
    }
}

impl Mul for Quat {
    type Output = Quat;
    fn mul(self, b: Quat) -> Quat {
        let a = self;
        Quat {
            x: a.x * b.w + a.w * b.x + a.y * b.z - a.z * b.y,
            y: a.y * b.w + a.w * b.y + a.z * b.x - a.x * b.z,
            z: a.z * b.w + a.w * b.z + a.x * b.y - a.y * b.x,
            w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        }
    }
}

impl Quat {
    pub const IDENTITY: Quat = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    pub fn new(x: f64, y: f64, z: f64, w: f64) -> Quat {
        Quat { x, y, z, w }
    }

    pub fn about(axis: V3, angle: f64) -> Quat {
        let (s, c) = ((angle / 2.0).sin(), (angle / 2.0).cos());
        Quat { x: axis.x * s, y: axis.y * s, z: axis.z * s, w: c }
    }

    /// Turns about X, then Y, then Z, each the bone's own (order XYZ).
    pub fn euler(x: f64, y: f64, z: f64) -> Quat {
        let (c1, c2, c3) = ((x / 2.0).cos(), (y / 2.0).cos(), (z / 2.0).cos());
        let (s1, s2, s3) = ((x / 2.0).sin(), (y / 2.0).sin(), (z / 2.0).sin());
        Quat {
            x: s1 * c2 * c3 + c1 * s2 * s3,
            y: c1 * s2 * c3 - s1 * c2 * s3,
            z: c1 * c2 * s3 + s1 * s2 * c3,
            w: c1 * c2 * c3 - s1 * s2 * s3,
        }
    }

    pub fn dot(self, b: Quat) -> f64 {
        self.x * b.x + self.y * b.y + self.z * b.z + self.w * b.w
    }

    pub fn normalize(self) -> Quat {
        let length = self.dot(self).sqrt();
        if length == 0.0 {
            return Quat::IDENTITY;
        }
        let k = 1.0 / length;
        Quat { x: self.x * k, y: self.y * k, z: self.z * k, w: self.w * k }
    }

    /// How far it is from this turn to another, in radians.
    pub fn angle_to(self, to: Quat) -> f64 {
        2.0 * (self.x * to.x + self.y * to.y + self.z * to.z + self.w * to.w).abs().min(1.0).acos()
    }

    /// The turn back.
    pub fn invert(self) -> Quat {
        Quat { x: -self.x, y: -self.y, z: -self.z, w: self.w }
    }

    pub fn slerp(self, to: Quat, k: f64) -> Quat {
        let mut dot = self.dot(to);
        let mut b = to;
        if dot < 0.0 {
            b = Quat { x: -b.x, y: -b.y, z: -b.z, w: -b.w };
            dot = -dot;
        }
        let mix = |s: f64, t: f64| Quat {
            x: self.x * s + b.x * t,
            y: self.y * s + b.y * t,
            z: self.z * s + b.z * t,
            w: self.w * s + b.w * t,
        };
        if dot < 0.9995 {
            let theta = dot.acos();
            let sin = theta.sin();
            mix(((1.0 - k) * theta).sin() / sin, (k * theta).sin() / sin)
        } else {
            mix(1.0 - k, k).normalize()
        }
    }

    /// The shortest turn from one direction to another, both one long.
    pub fn between(from: V3, to: V3) -> Quat {
        let r = from.dot(to) + 1.0;
        if r < 1e-8 {
            if from.x.abs() > from.z.abs() {
                Quat { x: -from.y, y: from.x, z: 0.0, w: 0.0 }
            } else {
                Quat { x: 0.0, y: -from.z, z: from.y, w: 0.0 }
            }
        } else {
            let c = from.cross(to);
            Quat { x: c.x, y: c.y, z: c.z, w: r }
        }
        .normalize()
    }

    /// The turn of a matrix that only turns.
    pub fn of(m: &Mat4) -> Quat {
        let e = &m.0;
        let (m11, m12, m13) = (e[0], e[4], e[8]);
        let (m21, m22, m23) = (e[1], e[5], e[9]);
        let (m31, m32, m33) = (e[2], e[6], e[10]);
        let trace = m11 + m22 + m33;
        if trace > 0.0 {
            let s = 0.5 / (trace + 1.0).sqrt();
            Quat { w: 0.25 / s, x: (m32 - m23) * s, y: (m13 - m31) * s, z: (m21 - m12) * s }
        } else if m11 > m22 && m11 > m33 {
            let s = 2.0 * (1.0 + m11 - m22 - m33).sqrt();
            Quat { w: (m32 - m23) / s, x: 0.25 * s, y: (m12 + m21) / s, z: (m13 + m31) / s }
        } else if m22 > m33 {
            let s = 2.0 * (1.0 + m22 - m11 - m33).sqrt();
            Quat { w: (m13 - m31) / s, x: (m12 + m21) / s, y: 0.25 * s, z: (m23 + m32) / s }
        } else {
            let s = 2.0 * (1.0 + m33 - m11 - m22).sqrt();
            Quat { w: (m21 - m12) / s, x: (m13 + m31) / s, y: (m23 + m32) / s, z: 0.25 * s }
        }
    }
}

/// Four by four, column after column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mat4(pub [f64; 16]);

impl Mul for &Mat4 {
    type Output = Mat4;
    fn mul(self, b: &Mat4) -> Mat4 {
        let (a, b) = (&self.0, &b.0);
        let mut out = [0.0; 16];
        for column in 0..4 {
            for row in 0..4 {
                out[column * 4 + row] = a[row] * b[column * 4] + a[row + 4] * b[column * 4 + 1] + a[row + 8] * b[column * 4 + 2] + a[row + 12] * b[column * 4 + 3];
            }
        }
        Mat4(out)
    }
}

impl Mat4 {
    pub const IDENTITY: Mat4 = Mat4([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]);

    pub fn translation(v: V3) -> Mat4 {
        let mut m = Mat4::IDENTITY;
        (m.0[12], m.0[13], m.0[14]) = (v.x, v.y, v.z);
        m
    }

    pub fn basis(x: V3, y: V3, z: V3) -> Mat4 {
        Mat4([x.x, x.y, x.z, 0.0, y.x, y.y, y.z, 0.0, z.x, z.y, z.z, 0.0, 0.0, 0.0, 0.0, 1.0])
    }

    pub fn compose(at: V3, q: Quat, scale: V3) -> Mat4 {
        let (x2, y2, z2) = (q.x + q.x, q.y + q.y, q.z + q.z);
        let (xx, xy, xz) = (q.x * x2, q.x * y2, q.x * z2);
        let (yy, yz, zz) = (q.y * y2, q.y * z2, q.z * z2);
        let (wx, wy, wz) = (q.w * x2, q.w * y2, q.w * z2);
        Mat4([
            (1.0 - (yy + zz)) * scale.x,
            (xy + wz) * scale.x,
            (xz - wy) * scale.x,
            0.0,
            (xy - wz) * scale.y,
            (1.0 - (xx + zz)) * scale.y,
            (yz + wx) * scale.y,
            0.0,
            (xz + wy) * scale.z,
            (yz - wx) * scale.z,
            (1.0 - (xx + yy)) * scale.z,
            0.0,
            at.x,
            at.y,
            at.z,
            1.0,
        ])
    }

    pub fn position(&self) -> V3 {
        v3(self.0[12], self.0[13], self.0[14])
    }

    /// Where it moves to, how it turns and how it scales.
    pub fn decompose(&self) -> (V3, Quat, V3) {
        let e = &self.0;
        let (a, b, c) = (v3(e[0], e[1], e[2]), v3(e[4], e[5], e[6]), v3(e[8], e[9], e[10]));
        let det = a.dot(b.cross(c));
        if det == 0.0 {
            return (self.position(), Quat::IDENTITY, V3::ONE);
        }
        let sx = if det < 0.0 { -a.length() } else { a.length() };
        let (sy, sz) = (b.length(), c.length());
        let turn = Mat4::basis(a * (1.0 / sx), b * (1.0 / sy), c * (1.0 / sz));
        (self.position(), Quat::of(&turn), v3(sx, sy, sz))
    }

    pub fn turn(&self) -> Quat {
        self.decompose().1
    }

    pub fn transpose(&self) -> Mat4 {
        let mut out = [0.0; 16];
        for i in 0..4 {
            for j in 0..4 {
                out[i * 4 + j] = self.0[j * 4 + i];
            }
        }
        Mat4(out)
    }

    pub fn invert(&self) -> Mat4 {
        let e = &self.0;
        let [n11, n21, n31, n41, n12, n22, n32, n42, n13, n23, n33, n43, n14, n24, n34, n44] = *e;
        let t1 = n11 * n22 - n21 * n12;
        let t2 = n11 * n32 - n31 * n12;
        let t3 = n11 * n42 - n41 * n12;
        let t4 = n21 * n32 - n31 * n22;
        let t5 = n21 * n42 - n41 * n22;
        let t6 = n31 * n42 - n41 * n32;
        let t7 = n13 * n24 - n23 * n14;
        let t8 = n13 * n34 - n33 * n14;
        let t9 = n13 * n44 - n43 * n14;
        let t10 = n23 * n34 - n33 * n24;
        let t11 = n23 * n44 - n43 * n24;
        let t12 = n33 * n44 - n43 * n34;
        let det = t1 * t12 - t2 * t11 + t3 * t10 + t4 * t9 - t5 * t8 + t6 * t7;
        if det == 0.0 {
            return Mat4([0.0; 16]);
        }
        let k = 1.0 / det;
        Mat4([
            (n22 * t12 - n32 * t11 + n42 * t10) * k,
            (n31 * t11 - n21 * t12 - n41 * t10) * k,
            (n24 * t6 - n34 * t5 + n44 * t4) * k,
            (n33 * t5 - n23 * t6 - n43 * t4) * k,
            (n32 * t9 - n12 * t12 - n42 * t8) * k,
            (n11 * t12 - n31 * t9 + n41 * t8) * k,
            (n34 * t3 - n14 * t6 - n44 * t2) * k,
            (n13 * t6 - n33 * t3 + n43 * t2) * k,
            (n12 * t11 - n22 * t9 + n42 * t7) * k,
            (n21 * t9 - n11 * t11 - n41 * t7) * k,
            (n14 * t5 - n24 * t3 + n44 * t1) * k,
            (n23 * t3 - n13 * t5 - n43 * t1) * k,
            (n22 * t8 - n12 * t10 - n32 * t7) * k,
            (n11 * t10 - n21 * t8 + n31 * t7) * k,
            (n24 * t2 - n14 * t4 - n34 * t1) * k,
            (n13 * t4 - n23 * t2 + n33 * t1) * k,
        ])
    }

    /// Seen from a point, `fov` degrees high, depths from 0 to 1.
    pub fn perspective(fov: f64, aspect: f64, near: f64, far: f64) -> Mat4 {
        let top = near * (DEG * 0.5 * fov).tan();
        let height = 2.0 * top;
        let width = aspect * height;
        let mut m = [0.0; 16];
        m[0] = 2.0 * near / width;
        m[5] = 2.0 * near / height;
        m[10] = -far / (far - near);
        m[11] = -1.0;
        m[14] = -far * near / (far - near);
        Mat4(m)
    }
}

/// A box round points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Box3 {
    pub min: V3,
    pub max: V3,
}

impl Box3 {
    pub const EMPTY: Box3 = Box3 {
        min: v3(f64::INFINITY, f64::INFINITY, f64::INFINITY),
        max: v3(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
    };

    pub fn is_empty(&self) -> bool {
        self.max.x < self.min.x || self.max.y < self.min.y || self.max.z < self.min.z
    }

    pub fn add(&mut self, p: V3) {
        (self.min, self.max) = (self.min.min(p), self.max.max(p));
    }

    pub fn union(&mut self, b: &Box3) {
        (self.min, self.max) = (self.min.min(b.min), self.max.max(b.max));
    }

    pub fn size(&self) -> V3 {
        self.max - self.min
    }

    pub fn center(&self) -> V3 {
        (self.min + self.max) * 0.5
    }

    pub fn grown(&self, by: f64) -> Box3 {
        let by = v3(by, by, by);
        Box3 { min: self.min - by, max: self.max + by }
    }

    pub fn meets(&self, b: &Box3) -> bool {
        b.max.x >= self.min.x && b.min.x <= self.max.x && b.max.y >= self.min.y && b.min.y <= self.max.y && b.max.z >= self.min.z && b.min.z <= self.max.z
    }

    /// Round its corners as `m` moves them.
    pub fn applied(&self, m: &Mat4) -> Box3 {
        let mut out = Box3::EMPTY;
        for i in 0..8 {
            let pick = |bit: usize, a: f64, b: f64| if i & bit == 0 { a } else { b };
            out.add(v3(pick(4, self.min.x, self.max.x), pick(2, self.min.y, self.max.y), pick(1, self.min.z, self.max.z)).applied(m));
        }
        out
    }
}

pub fn smoothstep(x: f64, from: f64, to: f64) -> f64 {
    if x <= from {
        return 0.0;
    }
    if x >= to {
        return 1.0;
    }
    let k = (x - from) / (to - from);
    k * k * (3.0 - 2.0 * k)
}

/// What is left of `a` by `n`, from 0 up.
pub fn modulo(a: f64, n: f64) -> f64 {
    ((a % n) + n) % n
}

/// -1, 0 or 1, as JavaScript has it.
pub fn sign(x: f64) -> f64 {
    if x > 0.0 {
        1.0
    } else if x < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// How much of the way there is gone in `delta` seconds, easing with a time
/// constant of `lag` seconds.
pub fn eased(delta: f64, lag: f64) -> f64 {
    1.0 - (-delta / lag).exp()
}
