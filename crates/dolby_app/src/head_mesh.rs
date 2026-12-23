//! HeadMesh.java 的纯 Rust 复刻（标准椭圆人头 + 双耳 + TWS 耳机 3D 网格）。
//! 所有 Java Math.sin/cos/sqrt/exp 均以 f64 中间计算再 cast f32，其余 Java f32 运算保持 f32。

use crate::java_math::{clamp, java_max_f32, java_sqrt_f32};

pub const MAT_HEAD: i32 = 0;
pub const MAT_EAR: i32 = 1;
pub const MAT_TWS_BODY: i32 = 2;
pub const MAT_TWS_TIP: i32 = 3;
pub const MAT_TWS_ACCENT: i32 = 4;

/// 标准椭圆脸轮廓控制点：{y, zFront(负为前), zBack(正为后), rx}，21 行 × 4 = 84 元素。
pub const PROFILE: [[f32; 4]; 21] = [
    [0.840, 0.020, 0.020, 0.000],   // 0
    [0.822, -0.155, 0.195, 0.165],  // 1
    [0.772, -0.305, 0.345, 0.312],  // 2
    [0.688, -0.432, 0.472, 0.430],  // 3
    [0.568, -0.525, 0.568, 0.512],  // 4
    [0.418, -0.582, 0.625, 0.558],  // 5
    [0.248, -0.606, 0.646, 0.572],  // 6
    [0.068, -0.604, 0.635, 0.564],  // 7
    [-0.105, -0.582, 0.592, 0.538], // 8
    [-0.268, -0.542, 0.522, 0.492], // 9
    [-0.415, -0.482, 0.438, 0.428], // 10
    [-0.535, -0.398, 0.365, 0.352], // 11
    [-0.618, -0.295, 0.326, 0.285], // 12
    [-0.678, -0.228, 0.322, 0.262], // 13
    [-0.768, -0.232, 0.332, 0.272], // 14
    [-0.858, -0.252, 0.348, 0.308], // 15
    [-0.942, -0.285, 0.362, 0.405], // 16
    [-1.005, -0.288, 0.355, 0.468], // 17
    [-1.048, -0.230, 0.290, 0.410], // 18
    [-1.072, -0.110, 0.170, 0.220], // 19
    [-1.080, 0.025, 0.025, 0.000],  // 20
];

#[derive(Debug, Clone, PartialEq)]
pub struct HeadMesh {
    pub pos: Vec<f32>,
    pub norm: Vec<f32>,
    pub mat: Vec<i8>,
    pub tri: Vec<i32>,
    pub vertex_count: i32,
    pub tri_count: i32,
}

pub fn create() -> HeadMesh {
    let mut b = Builder::new();
    let head_end_v = build_oval_head(&mut b);
    build_ear(&mut b, -1.0);
    build_ear(&mut b, 1.0);
    let smooth_end_v = b.vc;
    build_tws_earbud(&mut b, -1.0);
    build_tws_earbud(&mut b, 1.0);
    b.finish(head_end_v, smooth_end_v)
}

fn build_oval_head(b: &mut Builder) -> i32 {
    const RINGS: i32 = 42;
    const SEGS: i32 = 44;
    let start_v = b.vc;

    for r in 0..=RINGS {
        let u = r as f32 / RINGS as f32;
        let prof = sample_profile(u);
        let y = prof[0];
        let z_front = prof[1];
        let z_back = prof[2];
        let rx = prof[3];

        let z_center = 0.5 * (z_front + z_back);
        let rz = 0.5 * (z_back - z_front);

        for s in 0..=SEGS {
            let phi = ((2.0 * std::f64::consts::PI * s as f64) / SEGS as f64) as f32;
            let sin_p = (phi as f64).sin() as f32;
            let cos_p = (phi as f64).cos() as f32;

            let x = rx * sin_p;
            let z = z_center - rz * cos_p;
            b.add_vertex(x, y, z, MAT_HEAD);
        }
    }

    let stride = SEGS + 1;
    for r in 0..RINGS {
        for s in 0..SEGS {
            let i0 = start_v + r * stride + s;
            let i1 = i0 + 1;
            let i2 = i0 + stride;
            let i3 = i2 + 1;
            b.add_tri(i0, i1, i2);
            b.add_tri(i1, i3, i2);
        }
    }
    b.vc
}

fn build_ear(b: &mut Builder, side: f32) {
    const RINGS: i32 = 14;
    const SEGS: i32 = 22;
    let start_v = b.vc;

    let base_x = side * 0.492;
    let base_y = -0.015;
    let base_z = 0.045;

    for r in 0..=RINGS {
        let u = r as f32 / RINGS as f32;
        let th = (u as f64 * std::f64::consts::PI) as f32;
        let sin_t = (th as f64).sin() as f32;
        let cos_t = (th as f64).cos() as f32;

        for s in 0..=SEGS {
            let phi = ((2.0 * std::f64::consts::PI * s as f64) / SEGS as f64) as f32;
            let cp = (phi as f64).cos() as f32;
            let sp = (phi as f64).sin() as f32;

            let y_rad = if cp >= 0.0 { 0.172 } else { 0.148 };
            let z_rad = (if sp >= 0.0 { 0.114 } else { 0.072 }) * (0.90 + 0.12 * cp);

            let flare = 0.048 + 0.052 * smoothstep(-0.45, 1.0, sp);
            let helix = 0.016 * gauss(u, 0.48, 0.15) * smoothstep(-0.3, 0.7, sp + 0.35 * cp);
            let concha = -0.016 * smoothstep(0.62, 1.0, u) * (1.0 - 0.35 * java_max_f32(0.0, -cp));

            let local_y = y_rad * sin_t * cp;
            let local_z = z_rad * sin_t * sp;
            let tilt_y = local_y * 0.985 - local_z * 0.17;
            let tilt_z = local_y * 0.17 + local_z * 0.985;

            let mut depth_x = 0.046 * (1.0 - cos_t) * 0.5 + flare * sin_t + helix + concha;
            if u < 0.14 {
                depth_x *= u / 0.14;
            }

            b.add_vertex(
                base_x + side * depth_x,
                base_y + tilt_y,
                base_z + tilt_z,
                MAT_EAR,
            );
        }
    }

    let stride = SEGS + 1;
    for r in 0..RINGS {
        for s in 0..SEGS {
            let i0 = start_v + r * stride + s;
            let i1 = i0 + 1;
            let i2 = i0 + stride;
            let i3 = i2 + 1;
            if side > 0.0 {
                b.add_tri(i0, i1, i2);
                b.add_tri(i1, i3, i2);
            } else {
                b.add_tri(i0, i2, i1);
                b.add_tri(i1, i2, i3);
            }
        }
    }
}

fn build_tws_earbud(b: &mut Builder, side: f32) {
    let hx = side * 0.556;
    let hy = -0.036;
    let hz = 0.022;

    add_ellipsoid(
        b,
        hx - side * 0.048,
        hy + 0.004,
        hz - 0.016,
        0.050,
        0.046,
        0.046,
        10,
        14,
        MAT_TWS_TIP,
    );
    add_ellipsoid(
        b,
        hx + side * 0.008,
        hy + 0.004,
        hz + 0.004,
        0.056,
        0.072,
        0.064,
        14,
        18,
        MAT_TWS_BODY,
    );
    add_ellipsoid(
        b,
        hx + side * 0.052,
        hy + 0.012,
        hz + 0.010,
        0.018,
        0.034,
        0.030,
        8,
        14,
        MAT_TWS_ACCENT,
    );

    const STEM_RINGS: i32 = 16;
    const STEM_SEGS: i32 = 16;
    let start_v = b.vc;

    let mut ax = -side * 0.035;
    let mut ay = -0.992;
    let mut az = -0.120;
    let al = java_sqrt_f32(ax * ax + ay * ay + az * az);
    ax /= al;
    ay /= al;
    az /= al;

    let mut ux = side;
    let mut uy = 0.0;
    let mut uz = 0.0;
    let dot_ua = ux * ax + uy * ay + uz * az;
    ux -= dot_ua * ax;
    uy -= dot_ua * ay;
    uz -= dot_ua * az;
    let ul = java_sqrt_f32(ux * ux + uy * uy + uz * uz);
    ux /= ul;
    uy /= ul;
    uz /= ul;

    let vx = ay * uz - az * uy;
    let vy = az * ux - ax * uz;
    let vz = ax * uy - ay * ux;

    let stem_len = 0.228;
    let sx0 = hx + side * 0.026;
    let sy0 = hy - 0.026;
    let sz0 = hz + 0.008;

    for r in 0..=STEM_RINGS {
        let t = r as f32 / STEM_RINGS as f32;
        let dist = t * stem_len;
        let (rad_u, rad_v) = if t < 0.08 {
            let k = t / 0.08;
            let s = ((k as f64) * std::f64::consts::PI * 0.5).sin() as f32;
            (0.034 * (0.58 + 0.42 * s), 0.040 * (0.58 + 0.42 * s))
        } else if t <= 0.88 {
            let k = (t - 0.08) / 0.80;
            (lerp(0.031, 0.023, k), lerp(0.037, 0.027, k))
        } else {
            let k = (t - 0.88) / 0.12;
            let cap = ((k as f64) * std::f64::consts::PI * 0.5).cos() as f32;
            (0.023 * cap, 0.027 * cap)
        };
        let m = if t >= 0.83 && t <= 0.94 {
            MAT_TWS_ACCENT
        } else {
            MAT_TWS_BODY
        };

        let cx = sx0 + ax * dist;
        let cy = sy0 + ay * dist;
        let cz = sz0 + az * dist;

        for s in 0..=STEM_SEGS {
            let phi = ((2.0 * std::f64::consts::PI * s as f64) / STEM_SEGS as f64) as f32;
            let cp = (phi as f64).cos() as f32;
            let sp = (phi as f64).sin() as f32;
            let px = cx + ux * (rad_u * cp) + vx * (rad_v * sp);
            let py = cy + uy * (rad_u * cp) + vy * (rad_v * sp);
            let pz = cz + uz * (rad_u * cp) + vz * (rad_v * sp);
            b.add_vertex(px, py, pz, m);
        }
    }

    let stride = STEM_SEGS + 1;
    for r in 0..STEM_RINGS {
        for s in 0..STEM_SEGS {
            let i0 = start_v + r * stride + s;
            let i1 = i0 + 1;
            let i2 = i0 + stride;
            let i3 = i2 + 1;
            b.add_tri(i0, i2, i1);
            b.add_tri(i1, i2, i3);
        }
    }
}

fn add_ellipsoid(
    b: &mut Builder,
    cx: f32,
    cy: f32,
    cz: f32,
    rx: f32,
    ry: f32,
    rz: f32,
    rings: i32,
    segs: i32,
    mat: i32,
) {
    let start_v = b.vc;
    for r in 0..=rings {
        let th = std::f64::consts::PI * r as f64 / rings as f64;
        let sin_t = th.sin() as f32;
        let cos_t = th.cos() as f32;
        for s in 0..=segs {
            let phi = 2.0 * std::f64::consts::PI * s as f64 / segs as f64;
            let x = cx + rx * sin_t * (phi.sin() as f32);
            let y = cy + ry * cos_t;
            let z = cz - rz * sin_t * (phi.cos() as f32);
            b.add_vertex(x, y, z, mat);
        }
    }
    let stride = segs + 1;
    for r in 0..rings {
        for s in 0..segs {
            let i0 = start_v + r * stride + s;
            let i1 = i0 + 1;
            let i2 = i0 + stride;
            let i3 = i2 + 1;
            b.add_tri(i0, i1, i2);
            b.add_tri(i1, i3, i2);
        }
    }
}

pub fn sample_profile(u: f32) -> [f32; 4] {
    let n = (PROFILE.len() - 1) as i32;
    let f = clamp(u, 0.0, 1.0) * n as f32;
    let i1 = java_min_i32(f as i32, n - 1);
    let t = f - i1 as f32;
    let i0 = java_max_i32(i1 - 1, 0);
    let i2 = java_min_i32(i1 + 1, n);
    let i3 = java_min_i32(i1 + 2, n);
    let mut out = [0.0f32; 4];
    for k in 0..4 {
        out[k] = catmull_rom(
            PROFILE[i0 as usize][k],
            PROFILE[i1 as usize][k],
            PROFILE[i2 as usize][k],
            PROFILE[i3 as usize][k],
            t,
        );
    }
    if out[3] < 0.0 {
        out[3] = 0.0;
    }
    out
}

fn java_min_i32(a: i32, b: i32) -> i32 {
    if a < b { a } else { b }
}

fn java_max_i32(a: i32, b: i32) -> i32 {
    if a > b { a } else { b }
}

pub fn catmull_rom(p0: f32, p1: f32, p2: f32, p3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * p1)
        + (-p0 + p2) * t
        + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
        + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3)
}

pub fn gauss(x: f32, center: f32, sigma: f32) -> f32 {
    let d = (x - center) / sigma;
    (-0.5 * d as f64 * d as f64).exp() as f32
}

pub fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = clamp((x - a) / (b - a), 0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

struct Builder {
    pos: Vec<f32>,
    mat: Vec<i8>,
    tri: Vec<i32>,
    vc: i32,
    tc: i32,
}

impl Builder {
    fn new() -> Self {
        Self {
            pos: vec![0.0; 5120 * 3],
            mat: vec![0; 5120],
            tri: vec![0; 12288 * 3],
            vc: 0,
            tc: 0,
        }
    }

    fn add_vertex(&mut self, x: f32, y: f32, z: f32, m: i32) {
        if (self.vc as usize) >= self.mat.len() {
            let n = self.mat.len() * 2;
            self.pos.resize(n * 3, 0.0);
            self.mat.resize(n, 0);
        }
        let k = (self.vc as usize) * 3;
        self.pos[k] = x;
        self.pos[k + 1] = y;
        self.pos[k + 2] = z;
        self.mat[self.vc as usize] = m as i8;
        self.vc += 1;
    }

    fn add_tri(&mut self, a: i32, b: i32, c: i32) {
        if (self.tc as usize) * 3 + 3 > self.tri.len() {
            let n = self.tri.len() * 2;
            self.tri.resize(n, 0);
        }
        let k = (self.tc as usize) * 3;
        self.tri[k] = a;
        self.tri[k + 1] = b;
        self.tri[k + 2] = c;
        self.tc += 1;
    }

    fn finish(self, head_end_v: i32, smooth_end_v: i32) -> HeadMesh {
        let vc = self.vc as usize;
        let tc = self.tc as usize;
        let mut p = self.pos[..vc * 3].to_vec();
        let m = self.mat[..vc].to_vec();
        let t = self.tri[..tc * 3].to_vec();

        taubin_smooth(&mut p, &t, smooth_end_v, tc, head_end_v, 0.32, -0.33, 2);

        let mut n = vec![0.0f32; vc * 3];
        for i in 0..tc {
            let ia = (t[i * 3] as usize) * 3;
            let ib = (t[i * 3 + 1] as usize) * 3;
            let ic = (t[i * 3 + 2] as usize) * 3;
            let e1x = p[ib] - p[ia];
            let e1y = p[ib + 1] - p[ia + 1];
            let e1z = p[ib + 2] - p[ia + 2];
            let e2x = p[ic] - p[ia];
            let e2y = p[ic + 1] - p[ia + 1];
            let e2z = p[ic + 2] - p[ia + 2];
            let nx = e1y * e2z - e1z * e2y;
            let ny = e1z * e2x - e1x * e2z;
            let nz = e1x * e2y - e1y * e2x;
            n[ia] += nx;
            n[ia + 1] += ny;
            n[ia + 2] += nz;
            n[ib] += nx;
            n[ib + 1] += ny;
            n[ib + 2] += nz;
            n[ic] += nx;
            n[ic + 1] += ny;
            n[ic + 2] += nz;
        }
        weld_seam_normals(&mut p, &mut n, head_end_v);
        for i in 0..vc {
            let k = i * 3;
            let len = java_sqrt_f32(n[k] * n[k] + n[k + 1] * n[k + 1] + n[k + 2] * n[k + 2]);
            if len > 1e-6 {
                let inv = 1.0 / len;
                n[k] *= inv;
                n[k + 1] *= inv;
                n[k + 2] *= inv;
            } else {
                n[k + 1] = 1.0;
            }
        }
        HeadMesh {
            pos: p,
            norm: n,
            mat: m,
            tri: t,
            vertex_count: self.vc,
            tri_count: self.tc,
        }
    }
}

fn weld_seam_normals(p: &mut [f32], n: &mut [f32], head_end_v: i32) {
    const STRIDE: usize = 45;
    let rings = (head_end_v as usize) / STRIDE;
    for r in 0..rings {
        let i0 = (r * STRIDE) * 3;
        let i1 = (r * STRIDE + 44) * 3;
        let nx = n[i0] + n[i1];
        let ny = n[i0 + 1] + n[i1 + 1];
        let nz = n[i0 + 2] + n[i1 + 2];
        n[i0] = nx;
        n[i1] = nx;
        n[i0 + 1] = ny;
        n[i1 + 1] = ny;
        n[i0 + 2] = nz;
        n[i1 + 2] = nz;
        let px = 0.5 * (p[i0] + p[i1]);
        let py = 0.5 * (p[i0 + 1] + p[i1 + 1]);
        let pz = 0.5 * (p[i0 + 2] + p[i1 + 2]);
        p[i0] = px;
        p[i1] = px;
        p[i0 + 1] = py;
        p[i1 + 1] = py;
        p[i0 + 2] = pz;
        p[i1 + 2] = pz;
    }
}

fn taubin_smooth(
    p: &mut [f32],
    t: &[i32],
    smooth_end_v: i32,
    tc: usize,
    head_end_v: i32,
    lambda: f32,
    mu: f32,
    iters: i32,
) {
    let mut sum = vec![0.0f32; smooth_end_v as usize * 3];
    let mut deg = vec![0i32; smooth_end_v as usize];
    for _ in 0..iters {
        laplacian_step(
            p,
            t,
            smooth_end_v,
            tc,
            head_end_v,
            &mut sum,
            &mut deg,
            lambda,
        );
        laplacian_step(p, t, smooth_end_v, tc, head_end_v, &mut sum, &mut deg, mu);
    }
}

fn laplacian_step(
    p: &mut [f32],
    t: &[i32],
    smooth_end_v: i32,
    tc: usize,
    head_end_v: i32,
    sum: &mut [f32],
    deg: &mut [i32],
    factor: f32,
) {
    sum.fill(0.0);
    deg.fill(0);
    for i in 0..tc {
        let a = t[i * 3];
        let b = t[i * 3 + 1];
        let c = t[i * 3 + 2];
        if a >= smooth_end_v || b >= smooth_end_v || c >= smooth_end_v {
            continue;
        }
        accum_edge(p, sum, deg, a, b);
        accum_edge(p, sum, deg, b, c);
        accum_edge(p, sum, deg, c, a);
    }
    for i in 0..smooth_end_v as usize {
        if deg[i] == 0 {
            continue;
        }
        let k = i * 3;
        let inv = 1.0 / deg[i] as f32;
        p[k] += factor * (sum[k] * inv - p[k]);
        p[k + 1] += factor * (sum[k + 1] * inv - p[k + 1]);
        p[k + 2] += factor * (sum[k + 2] * inv - p[k + 2]);
    }
    const STRIDE: usize = 45;
    let rings = (head_end_v as usize) / STRIDE;
    for r in 0..rings {
        let i0 = (r * STRIDE) * 3;
        let i1 = (r * STRIDE + 44) * 3;
        for c in 0..3 {
            let avg = 0.5 * (p[i0 + c] + p[i1 + c]);
            p[i0 + c] = avg;
            p[i1 + c] = avg;
        }
    }
}

fn accum_edge(p: &[f32], sum: &mut [f32], deg: &mut [i32], a: i32, b: i32) {
    let ka = a as usize * 3;
    let kb = b as usize * 3;
    sum[ka] += p[kb];
    sum[ka + 1] += p[kb + 1];
    sum[ka + 2] += p[kb + 2];
    deg[a as usize] += 1;
    sum[kb] += p[ka];
    sum[kb + 1] += p[ka + 1];
    sum[kb + 2] += p[ka + 2];
    deg[b as usize] += 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_table_size_and_endpoints() {
        assert_eq!(PROFILE.len(), 21);
        assert_eq!(PROFILE[0], [0.840, 0.020, 0.020, 0.000]);
        assert_eq!(PROFILE[6], [0.248, -0.606, 0.646, 0.572]);
        assert_eq!(PROFILE[20], [-1.080, 0.025, 0.025, 0.000]);
    }

    #[test]
    fn sample_profile_clamps_and_nan() {
        let a = sample_profile(-1.0);
        let b = sample_profile(0.0);
        assert_eq!(a, b);
        assert_eq!(sample_profile(2.0), sample_profile(1.0));
        let nan = sample_profile(f32::NAN);
        for k in 0..4 {
            // Java 黄金 fixture：sampleProfile(NaN) -> 7fc00000|7fc00000|7fc00000|7fc00000
            assert!(nan[k].is_nan());
        }
    }

    #[test]
    fn constants_match_java() {
        assert_eq!(
            (MAT_HEAD, MAT_EAR, MAT_TWS_BODY, MAT_TWS_TIP, MAT_TWS_ACCENT),
            (0, 1, 2, 3, 4)
        );
    }

    #[test]
    fn create_mesh_counts_and_finite() {
        let m = create();
        assert_eq!(m.vertex_count, 4373);
        assert_eq!(m.tri_count, 7968);
        assert_eq!(m.pos.len(), 4373 * 3);
        assert_eq!(m.norm.len(), 4373 * 3);
        assert_eq!(m.mat.len(), 4373);
        assert_eq!(m.tri.len(), 7968 * 3);
        assert!(m.pos.iter().all(|v| v.is_finite()));
        assert!(m.norm.iter().all(|v| v.is_finite()));
    }
}
