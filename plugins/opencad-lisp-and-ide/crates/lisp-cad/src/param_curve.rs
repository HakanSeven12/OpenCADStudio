//! Ellipses and splines for `vlax-curve-*`: curves given by a parameter, as the
//! reference gives them. An ellipse's parameter is its eccentric angle (groups
//! 41 and 42); a spline's is its knot value. Lengths, closest points and areas
//! are found numerically.

use crate::bridge::DxfValue;
use std::f64::consts::TAU;

#[derive(Debug, Clone)]
pub enum ParamKind {
    /// `center + cos t * major + sin t * minor`.
    Ellipse { center: [f64; 3], major: [f64; 3], minor: [f64; 3] },
    /// A NURBS curve (weights all 1 when it is not rational).
    Spline { degree: usize, knots: Vec<f64>, ctrl: Vec<[f64; 3]>, weights: Vec<f64> },
    /// A 3D cylindrical/conical helix parameterized by angle `t` in `[0, turns * TAU]`.
    Helix {
        base: [f64; 3],
        u: [f64; 3],
        v: [f64; 3],
        axis: [f64; 3],
        base_radius: f64,
        top_radius: f64,
        height: f64,
    },
}

#[derive(Debug, Clone)]
pub struct ParamCurve {
    pub kind: ParamKind,
    pub t0: f64,
    pub t1: f64,
    pub closed: bool,
    pub periodic: bool,
}

fn add(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn scale(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn norm(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn normalize(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = norm(a);
    if l > 1e-12 && l.is_finite() {
        Some(scale(a, 1.0 / l))
    } else {
        None
    }
}

fn real(v: &DxfValue) -> Option<f64> {
    match v {
        DxfValue::Real(r) => Some(*r),
        DxfValue::Int(i) => Some(*i as f64),
        _ => None,
    }
}

/// Five-point Gauss-Legendre nodes and weights on [-1, 1].
const GAUSS: [(f64, f64); 5] = [
    (0.0, 0.568_888_888_888_888_9),
    (-0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
    (0.538_469_310_105_683_1, 0.478_628_670_499_366_5),
    (-0.906_179_845_938_664_0, 0.236_926_885_056_189_1),
    (0.906_179_845_938_664_0, 0.236_926_885_056_189_1),
];

pub(crate) fn normalize_ellipse_params(t0: f64, t1: f64) -> (f64, f64) {
    if !t0.is_finite() || !t1.is_finite() {
        return (0.0, TAU);
    }
    let mut end = t1;
    if end < t0 {
        let rem = (end - t0).rem_euclid(TAU);
        end = if rem < 1e-12 { t0 + TAU } else { t0 + rem };
    }
    if end - t0 > TAU {
        end = t0 + TAU;
    }
    (t0, end)
}

impl ParamCurve {
    /// The curve of an ELLIPSE or SPLINE entity list; `None` when it has not
    /// what the curve needs (a spline with fit points only, for one).
    pub fn from_records(entity_type: &str, records: &[(i16, DxfValue)]) -> Option<Self> {
        let point = |code: i16| {
            records.iter().find_map(|(c, v)| match v {
                DxfValue::Point(p) if *c == code => Some(*p),
                "HELIX" => {
                // DXF HELIX: 10=axis base, 11=start point, 12=axis vector,
                // 40=radius, 41=turns, 42=turn height, 290=handedness (1=CCW, 0=CW)
                let base = point(10).unwrap_or([0.0, 0.0, 0.0]);
                let axis = normalize(point(12).unwrap_or([0.0, 0.0, 1.0]))
                    .unwrap_or([0.0, 0.0, 1.0]);
                let start_pt = point(11);
                let mut u_raw = start_pt
                    .map(|s| {
                        let d = sub(s, base);
                        sub(d, scale(axis, dot(d, axis)))
                    })
                    .unwrap_or([1.0, 0.0, 0.0]);
                let r_from_start = norm(u_raw);
                let u = normalize(u_raw).unwrap_or_else(|| {
                    u_raw = if axis[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
                    normalize(cross(axis, u_raw)).unwrap_or([1.0, 0.0, 0.0])
                });
                let handed = records
                    .iter()
                    .find(|(c, _)| *c == 290)
                    .and_then(|(_, v)| real(v))
                    .map(|n| n != 0.0)
                    .unwrap_or(true);
                let v_raw = cross(axis, u);
                let v = if handed { v_raw } else { scale(v_raw, -1.0) };
                let base_radius = number(40).filter(|r| *r > 0.0).unwrap_or_else(|| {
                    if r_from_start > 1e-12 { r_from_start } else { 1.0 }
                });
                let top_radius = number(43).filter(|r| *r > 0.0).unwrap_or(base_radius);
                let turns = number(41).filter(|t| *t > 0.0).unwrap_or(1.0);
                let turn_height = number(42).unwrap_or(0.0);
                let height = turns * turn_height;
                let t1 = turns * TAU;
                if !t1.is_finite() || t1 <= 1e-12 {
                    return None;
                }
                Some(Self {
                    kind: ParamKind::Helix {
                        base,
                        u,
                        v,
                        axis,
                        base_radius,
                        top_radius,
                        height,
                    },
                    t0: 0.0,
                    t1,
                    closed: false,
                    periodic: false,
                })
            }
            _ => None,
            })
        };
        let number = |code: i16| records.iter().find(|(c, _)| *c == code).and_then(|(_, v)| real(v));
        match entity_type {
            "ELLIPSE" => {
                let center = point(10)?;
                let major = point(11)?;
                let ratio = number(40)?;
                let normal = point(210).unwrap_or([0.0, 0.0, 1.0]);
                let t0 = number(41).unwrap_or(0.0);
                let t1 = number(42).unwrap_or(TAU);
                if !center.iter().all(|v| v.is_finite())
                    || !major.iter().all(|v| v.is_finite())
                    || !normal.iter().all(|v| v.is_finite())
                    || !ratio.is_finite()
                    || !t0.is_finite()
                    || !t1.is_finite()
                {
                    return None;
                }
                Some(Self::ellipse(center, major, ratio, normal, t0, t1))
            }
            "SPLINE" => {
                let degree = records.iter().find(|(c, _)| *c == 71).and_then(|(_, v)| real(v))? as usize;
                let flags = records.iter().find(|(c, _)| *c == 70).and_then(|(_, v)| real(v)).unwrap_or(0.0) as i64;
                let knots: Vec<f64> = records.iter().filter(|(c, _)| *c == 40).filter_map(|(_, v)| real(v)).collect();
                let mut ctrl = Vec::new();
                let mut weights = Vec::new();
                for (c, v) in records {
                    match (c, v) {
                        (10, DxfValue::Point(p)) => {
                            ctrl.push(*p);
                            weights.push(1.0);
                        }
                        (41, v) if flags & 4 != 0 => {
                            if let (Some(w), Some(last)) = (real(v), weights.last_mut()) {
                                *last = w;
                            }
                        }
                        _ => {}
                    }
                }
                Self::spline(degree, knots, ctrl, weights, flags)
            }
            "HELIX" => {
                // DXF HELIX: 10=axis base, 11=start point, 12=axis vector,
                // 40=radius, 41=turns, 42=turn height, 290=handedness (1=CCW, 0=CW)
                let base = point(10).unwrap_or([0.0, 0.0, 0.0]);
                let axis = normalize(point(12).unwrap_or([0.0, 0.0, 1.0]))
                    .unwrap_or([0.0, 0.0, 1.0]);
                let start_pt = point(11);
                let mut u_raw = start_pt
                    .map(|s| {
                        let d = sub(s, base);
                        sub(d, scale(axis, dot(d, axis)))
                    })
                    .unwrap_or([1.0, 0.0, 0.0]);
                let r_from_start = norm(u_raw);
                let u = normalize(u_raw).unwrap_or_else(|| {
                    u_raw = if axis[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
                    normalize(cross(axis, u_raw)).unwrap_or([1.0, 0.0, 0.0])
                });
                let handed = records
                    .iter()
                    .find(|(c, _)| *c == 290)
                    .and_then(|(_, v)| real(v))
                    .map(|n| n != 0.0)
                    .unwrap_or(true);
                let v_raw = cross(axis, u);
                let v = if handed { v_raw } else { scale(v_raw, -1.0) };
                let base_radius = number(40).filter(|r| *r > 0.0).unwrap_or_else(|| {
                    if r_from_start > 1e-12 { r_from_start } else { 1.0 }
                });
                let top_radius = number(43).filter(|r| *r > 0.0).unwrap_or(base_radius);
                let turns = number(41).filter(|t| *t > 0.0).unwrap_or(1.0);
                let turn_height = number(42).unwrap_or(0.0);
                let height = turns * turn_height;
                let t1 = turns * TAU;
                if !t1.is_finite() || t1 <= 1e-12 {
                    return None;
                }
                Some(Self {
                    kind: ParamKind::Helix {
                        base,
                        u,
                        v,
                        axis,
                        base_radius,
                        top_radius,
                        height,
                    },
                    t0: 0.0,
                    t1,
                    closed: false,
                    periodic: false,
                })
            }
            _ => None,
        }
    }

    pub fn ellipse(center: [f64; 3], major: [f64; 3], ratio: f64, normal: [f64; 3], t0: f64, t1: f64) -> Self {
        let (t0, t1) = normalize_ellipse_params(t0, t1);
        let n = {
            let l = norm(normal);
            if l > 1e-12 { scale(normal, 1.0 / l) } else { [0.0, 0.0, 1.0] }
        };
        let minor = [
            (n[1] * major[2] - n[2] * major[1]) * ratio,
            (n[2] * major[0] - n[0] * major[2]) * ratio,
            (n[0] * major[1] - n[1] * major[0]) * ratio,
        ];
        let full = (t1 - t0 - TAU).abs() < 1e-9;
        Self { kind: ParamKind::Ellipse { center, major, minor }, t0, t1, closed: full, periodic: full }
    }

    pub fn spline(degree: usize, knots: Vec<f64>, ctrl: Vec<[f64; 3]>, weights: Vec<f64>, flags: i64) -> Option<Self> {
        if degree == 0 || ctrl.len() <= degree || knots.len() != ctrl.len() + degree + 1 {
            return None;
        }
        let t0 = knots[degree];
        let t1 = knots[ctrl.len()];
        if t1 - t0 <= 1e-12 {
            return None;
        }
        let mut curve = Self {
            kind: ParamKind::Spline { degree, knots, ctrl, weights },
            t0,
            t1,
            closed: false,
            periodic: flags & 2 != 0,
        };
        curve.closed = flags & 1 != 0 || norm(sub(curve.point(t0), curve.point(t1))) < 1e-10;
        Some(curve)
    }

    pub fn point(&self, t: f64) -> [f64; 3] {
        match &self.kind {
            ParamKind::Ellipse { center, major, minor } => add(*center, add(scale(*major, t.cos()), scale(*minor, t.sin()))),
            ParamKind::Spline { degree, knots, ctrl, weights } => {
                let p = *degree;
                let n = ctrl.len();
                let t = t.clamp(self.t0, self.t1);
                let mut k = p;
                while k < n - 1 && t >= knots[k + 1] {
                    k += 1;
                }
                // de Boor on homogeneous points.
                let mut d: Vec<[f64; 4]> = (0..=p)
                    .map(|j| {
                        let i = j + k - p;
                        let w = weights.get(i).copied().unwrap_or(1.0);
                        [ctrl[i][0] * w, ctrl[i][1] * w, ctrl[i][2] * w, w]
                    })
                    .collect();
                for r in 1..=p {
                    for j in (r..=p).rev() {
                        let i = j + k - p;
                        let denom = knots[i + p + 1 - r] - knots[i];
                        let a = if denom.abs() < 1e-15 { 0.0 } else { (t - knots[i]) / denom };
                        for c in 0..4 {
                            d[j][c] = (1.0 - a) * d[j - 1][c] + a * d[j][c];
                        }
                    }
                }
                let w = if d[p][3].abs() < 1e-300 { 1.0 } else { d[p][3] };
                [d[p][0] / w, d[p][1] / w, d[p][2] / w]
            }
            ParamKind::Helix { base, u, v, axis, base_radius, top_radius, height } => {
                let frac = if self.t1 > 1e-12 { (t / self.t1).clamp(0.0, 1.0) } else { 0.0 };
                let r = base_radius + (top_radius - base_radius) * frac;
                let radial = add(scale(*u, r * t.cos()), scale(*v, r * t.sin()));
                add(add(*base, radial), scale(*axis, height * frac))
            }
        }
    }

    pub fn first_deriv(&self, t: f64) -> [f64; 3] {
        match &self.kind {
            ParamKind::Ellipse { major, minor, .. } => add(scale(*major, -t.sin()), scale(*minor, t.cos())),
            ParamKind::Helix { u, v, axis, base_radius, top_radius, height, .. } => {
                let inv_t1 = if self.t1 > 1e-12 { 1.0 / self.t1 } else { 0.0 };
                let frac = (t * inv_t1).clamp(0.0, 1.0);
                let r = base_radius + (top_radius - base_radius) * frac;
                let dr = (top_radius - base_radius) * inv_t1;
                let du = dr * t.cos() - r * t.sin();
                let dv = dr * t.sin() + r * t.cos();
                add(add(scale(*u, du), scale(*v, dv)), scale(*axis, height * inv_t1))
            }
            ParamKind::Spline { .. } => {
                let h = (self.t1 - self.t0) * 1e-6;
                let f = |s: f64| self.point(s);
                if t - h < self.t0 {
                    let (a, b, c) = (f(t), f(t + h), f(t + 2.0 * h));
                    scale(add(add(scale(a, -3.0), scale(b, 4.0)), scale(c, -1.0)), 0.5 / h)
                } else if t + h > self.t1 {
                    let (a, b, c) = (f(t), f(t - h), f(t - 2.0 * h));
                    scale(add(add(scale(a, 3.0), scale(b, -4.0)), c), 0.5 / h)
                } else {
                    scale(sub(f(t + h), f(t - h)), 0.5 / h)
                }
            }
        }
    }

    pub fn second_deriv(&self, t: f64) -> [f64; 3] {
        match &self.kind {
            ParamKind::Ellipse { major, minor, .. } => add(scale(*major, -t.cos()), scale(*minor, -t.sin())),
            ParamKind::Helix { u, v, base_radius, top_radius, .. } => {
                let inv_t1 = if self.t1 > 1e-12 { 1.0 / self.t1 } else { 0.0 };
                let frac = (t * inv_t1).clamp(0.0, 1.0);
                let r = base_radius + (top_radius - base_radius) * frac;
                let dr = (top_radius - base_radius) * inv_t1;
                let ddu = -2.0 * dr * t.sin() - r * t.cos();
                let ddv = 2.0 * dr * t.cos() - r * t.sin();
                add(scale(*u, ddu), scale(*v, ddv))
            }
            ParamKind::Spline { .. } => {
                let h = (self.t1 - self.t0) * 1e-4;
                let f = |s: f64| self.point(s);
                let one_sided = |dir: f64| {
                    let (a, b, c, d) = (f(t), f(t + dir * h), f(t + dir * 2.0 * h), f(t + dir * 3.0 * h));
                    scale(add(add(scale(a, 2.0), scale(b, -5.0)), add(scale(c, 4.0), scale(d, -1.0))), 1.0 / (h * h))
                };
                if t - h < self.t0 {
                    one_sided(1.0)
                } else if t + h > self.t1 {
                    one_sided(-1.0)
                } else {
                    scale(add(sub(f(t + h), scale(f(t), 2.0)), f(t - h)), 1.0 / (h * h))
                }
            }
        }
    }

    /// The parameter values the integrals split at (knots inside `[a, b]`).
    fn pieces(&self, a: f64, b: f64) -> Vec<f64> {
        let mut cuts = vec![a];
        match &self.kind {
            ParamKind::Ellipse { .. } | ParamKind::Helix { .. } => {
                let span = (b - a).abs();
                let n = if span.is_finite() {
                    (span / TAU * 128.0).ceil().clamp(8.0, 65536.0) as usize
                } else {
                    8
                };
                for i in 1..n {
                    cuts.push(a + (b - a) * i as f64 / n as f64);
                }
            }
            ParamKind::Spline { knots, .. } => {
                let mut spans = vec![a];
                spans.extend(knots.iter().copied().filter(|k| *k > a + 1e-12 && *k < b - 1e-12));
                spans.push(b);
                spans.dedup_by(|x, y| (*x - *y).abs() < 1e-12);
                for w in spans.windows(2) {
                    for i in 1..=32 {
                        cuts.push(w[0] + (w[1] - w[0]) * i as f64 / 32.0);
                    }
                }
                cuts.pop();
            }
        }
        cuts.push(b);
        cuts
    }

    fn integrate(&self, a: f64, b: f64, f: impl Fn(f64) -> f64) -> f64 {
        if b <= a {
            return 0.0;
        }
        self.pieces(a, b)
            .windows(2)
            .map(|w| {
                let (m, r) = ((w[0] + w[1]) / 2.0, (w[1] - w[0]) / 2.0);
                GAUSS.iter().map(|(x, wt)| wt * f(m + r * x)).sum::<f64>() * r
            })
            .sum()
    }

    pub fn length_between(&self, a: f64, b: f64) -> f64 {
        self.integrate(a, b, |t| norm(self.first_deriv(t)))
    }

    pub fn length(&self) -> f64 {
        self.length_between(self.t0, self.t1)
    }

    pub fn param_at_dist(&self, d: f64) -> f64 {
        let total = self.length();
        if d <= 0.0 {
            return self.t0;
        }
        if d >= total {
            return self.t1;
        }
        let (mut lo, mut hi) = (self.t0, self.t1);
        for _ in 0..60 {
            let mid = (lo + hi) / 2.0;
            if self.length_between(self.t0, mid) < d {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (lo + hi) / 2.0
    }

    /// The closest point of the curve and its parameter.
    pub fn closest(&self, pt: [f64; 3]) -> ([f64; 3], f64) {
        let n = 1024;
        let at = |i: usize| self.t0 + (self.t1 - self.t0) * i as f64 / n as f64;
        let d2 = |t: f64| {
            let p = self.point(t);
            let d = sub(p, pt);
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
        };
        let best = (0..=n).min_by(|a, b| d2(at(*a)).total_cmp(&d2(at(*b)))).unwrap_or(0);
        let (mut lo, mut hi) = (at(best.saturating_sub(1)), at((best + 1).min(n)));
        for _ in 0..100 {
            let m1 = lo + (hi - lo) / 3.0;
            let m2 = hi - (hi - lo) / 3.0;
            if d2(m1) <= d2(m2) {
                hi = m2;
            } else {
                lo = m1;
            }
        }
        let t = (lo + hi) / 2.0;
        (self.point(t), t)
    }

    /// Orthonormal plane frame `(origin, u, v, normal)` for planar parametric curves.
    pub fn plane_basis(&self) -> Option<([f64; 3], [f64; 3], [f64; 3], [f64; 3])> {
        match &self.kind {
            ParamKind::Ellipse { center, major, minor } => {
                let u = normalize(*major)?;
                let n = normalize(cross(*major, *minor))?;
                let v = cross(n, u);
                Some((*center, u, v, n))
            }
            ParamKind::Spline { ctrl, .. } => {
                if ctrl.len() < 3 {
                    return None;
                }
                let p0 = ctrl[0];
                let mut u_opt = None;
                for p in &ctrl[1..] {
                    if let Some(u) = normalize(sub(*p, p0)) {
                        u_opt = Some(u);
                        break;
                    }
                }
                let u = u_opt?;
                let mut n_opt = None;
                for p in &ctrl[1..] {
                    if let Some(n) = normalize(cross(u, sub(*p, p0))) {
                        n_opt = Some(n);
                        break;
                    }
                }
                let n = n_opt?;
                let v = cross(n, u);
                Some((p0, u, v, n))
            }
            ParamKind::Helix { .. } => None,
        }
    }

    /// True if all geometry of the curve lies in a single 3D plane within tolerance.
    pub fn is_planar(&self) -> bool {
        match &self.kind {
            ParamKind::Ellipse { .. } => true,
            ParamKind::Helix { height, .. } => height.abs() <= 1e-6,
            ParamKind::Spline { ctrl, .. } => {
                if ctrl.len() <= 3 {
                    return true;
                }
                let Some((origin, _, _, n)) = self.plane_basis() else {
                    return true; // collinear points are planar
                };
                ctrl.iter().all(|p| dot(sub(*p, origin), n).abs() <= 1e-6)
            }
        }
    }

    /// The area between the curve and the chord that closes it, computed in the
    /// curve's own plane when planar (falling back to XY projection otherwise).
    pub fn area(&self) -> f64 {
        let (origin, u, v) = match self.plane_basis() {
            Some((o, u, v, _)) => (o, u, v),
            None => ([0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        };
        let proj = |p: [f64; 3]| -> [f64; 2] {
            let d = sub(p, origin);
            [dot(d, u), dot(d, v)]
        };
        let proj_vec = |d: [f64; 3]| -> [f64; 2] { [dot(d, u), dot(d, v)] };
        let swept = self.integrate(self.t0, self.t1, |t| {
            let p = proj(self.point(t));
            let d = proj_vec(self.first_deriv(t));
            p[0] * d[1] - p[1] * d[0]
        });
        let (s, e) = (proj(self.point(self.t0)), proj(self.point(self.t1)));
        (0.5 * (swept + (e[0] * s[1] - s[0] * e[1]))).abs()
    }

    pub fn start_point(&self) -> [f64; 3] {
        self.point(self.t0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: [f64; 3], b: [f64; 3]) -> bool {
        norm(sub(a, b)) < 1e-4
    }

    fn cubic() -> ParamCurve {
        let ctrl = vec![[0.0, 0.0, 0.0], [1.0, 2.0, 0.0], [3.0, 2.0, 0.0], [4.0, 0.0, 0.0], [6.0, 1.0, 0.0]];
        ParamCurve::spline(3, vec![0.0, 0.0, 0.0, 0.0, 2.0, 4.0, 4.0, 4.0, 4.0], ctrl, vec![1.0; 5], 8).unwrap()
    }

    // The values are the reference's.
    #[test]
    fn cubic_spline_points_and_derivatives() {
        let c = cubic();
        assert_eq!((c.t0, c.t1), (0.0, 4.0));
        assert!(near(c.point(1.0), [1.46875, 1.6875, 0.0]));
        assert!(near(c.point(3.0), [3.90625, 0.6875, 0.0]));
        assert!(near(c.first_deriv(1.0), [1.40625, 0.5625, 0.0]));
        assert!(near(c.second_deriv(1.0), [-0.1875, -1.875, 0.0]));
        assert!((c.length() - 7.2353).abs() < 1e-3);
        assert!((c.area() - 3.3875).abs() < 1e-4);
        let (p, t) = c.closest([2.0, 3.0, 0.0]);
        assert!(near(p, [1.96243, 1.77722, 0.0]), "{p:?} {t}");
        assert!(!c.closed);
    }

    #[test]
    fn rational_quarter_circle() {
        let w = std::f64::consts::FRAC_1_SQRT_2;
        let c = ParamCurve::spline(
            2,
            vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0],
            vec![[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]],
            vec![1.0, w, 1.0],
            12,
        )
        .unwrap();
        assert!(near(c.point(0.5), [w, w, 0.0]));
        assert!(near(c.first_deriv(0.5), [-1.17157, 1.17157, 0.0]));
        assert!((c.length() - std::f64::consts::FRAC_PI_2).abs() < 1e-4);
    }

    #[test]
    fn elliptical_arc() {
        let c = ParamCurve::ellipse([0.0; 3], [0.0, 8.0, 0.0], 0.25, [0.0, 0.0, 1.0], 0.5, 2.0);
        assert!(near(c.point(1.0), [-1.68294, 4.32242, 0.0]));
        assert!(near(c.second_deriv(1.0), [1.68294, -4.32242, 0.0]));
        assert!((c.length_between(0.5, 1.5) - 6.57391).abs() < 1e-4);
        assert!((c.param_at_dist(3.0) - 1.02889).abs() < 1e-4);
        assert!((c.area() - 4.02004).abs() < 1e-4);
        assert!(!c.periodic);
    }

    #[test]
    fn wrapped_ellipse_parameters_and_piece_limit() {
        let c = ParamCurve::ellipse([0.0; 3], [5.0, 0.0, 0.0], 1.0, [0.0, 0.0, 1.0], 5.0, 1.0);
        assert!(c.t1 > c.t0, "expected normalized t1 > t0, got {}..{}", c.t0, c.t1);
        assert!(c.length() > 0.0);
        let mid_t = c.param_at_dist(c.length() * 0.5);
        assert!(mid_t > c.t0 && mid_t < c.t1);

        let extreme = ParamCurve::ellipse([0.0; 3], [5.0, 0.0, 0.0], 1.0, [0.0, 0.0, 1.0], 0.0, 1e12);
        assert!((extreme.t1 - extreme.t0) <= TAU + 1e-12);
        assert!(extreme.pieces(0.0, 1e12).len() <= 65537);
    }
}
