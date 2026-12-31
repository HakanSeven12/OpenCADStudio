// Arcs held tangent to picked objects: the touching points and the solved arc.

use super::*;

#[derive(Clone, Copy, Debug)]
pub struct Ellipse2D {
    pub center: DVec2,
    pub major_dir: DVec2,
    pub minor_dir: DVec2,
    pub a: f64,
    pub b: f64,
}

impl Ellipse2D {
    pub fn new(center: DVec2, major_axis: DVec2, normal_z: f64, minor_ratio: f64) -> Self {
        let a = major_axis.length().max(1e-9);
        let b = (a * minor_ratio).max(1e-9);
        let major_dir = major_axis / a;
        let sign = if normal_z < 0.0 { -1.0 } else { 1.0 };
        let minor_dir = DVec2::new(-major_dir.y, major_dir.x) * sign;
        Self {
            center,
            major_dir,
            minor_dir,
            a,
            b,
        }
    }

    pub fn point_at(&self, t: f64) -> DVec2 {
        self.center + self.major_dir * (self.a * t.cos()) + self.minor_dir * (self.b * t.sin())
    }

    pub fn normal_at(&self, t: f64) -> DVec2 {
        (self.major_dir * (self.b * t.cos()) + self.minor_dir * (self.a * t.sin()))
            .normalize_or_zero()
    }

    pub fn param_at(&self, pt: DVec2) -> f64 {
        let d = pt - self.center;
        let u_proj = d.dot(self.major_dir);
        let v_proj = d.dot(self.minor_dir);
        (v_proj / self.b).atan2(u_proj / self.a)
    }

    pub fn project_point(&self, pt: DVec2) -> DVec2 {
        let t = self.param_at(pt);
        self.point_at(t)
    }

    /// Returns all points on the ellipse whose normal lines pass through `center`.
    /// For any such point P, (P - center) is collinear with the ellipse normal at P.
    pub fn normal_points_for_center(&self, center: DVec2) -> Vec<DVec2> {
        let d = center - self.center;
        let uc = d.dot(self.major_dir);
        let vc = d.dot(self.minor_dir);
        let a = self.a;
        let b = self.b;
        let a2_b2 = a * a - b * b;

        // Normal equation: g(t) = (a^2 - b^2) * sin(t)*cos(t) - a*uc*sin(t) + b*vc*cos(t) = 0
        let g =
            |t: f64| -> f64 { 0.5 * a2_b2 * (2.0 * t).sin() - a * uc * t.sin() + b * vc * t.cos() };
        let g_prime =
            |t: f64| -> f64 { a2_b2 * (2.0 * t).cos() - a * uc * t.cos() - b * vc * t.sin() };

        let n_slices = 16;
        let dt = std::f64::consts::TAU / (n_slices as f64);
        let mut roots = Vec::with_capacity(4);

        for i in 0..n_slices {
            let t0 = i as f64 * dt;
            let t1 = (i + 1) as f64 * dt;
            let g0 = g(t0);
            let g1 = g(t1);

            if g0.abs() < 1e-12 {
                let norm = t0.rem_euclid(std::f64::consts::TAU);
                if !roots.iter().any(|&r: &f64| (r - norm).abs() < 1e-4) {
                    roots.push(norm);
                }
                continue;
            }

            if g0.signum() != g1.signum() {
                let mut lo = t0;
                let mut hi = t1;
                for _ in 0..8 {
                    let mid = 0.5 * (lo + hi);
                    let gm = g(mid);
                    if gm.signum() == g0.signum() {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                let mut root = 0.5 * (lo + hi);
                for _ in 0..6 {
                    let val = g(root);
                    let der = g_prime(root);
                    if der.abs() > 1e-12 {
                        let step = val / der;
                        root -= step;
                        if step.abs() < 1e-12 {
                            break;
                        }
                    }
                }
                let norm = root.rem_euclid(std::f64::consts::TAU);
                if !roots.iter().any(|&r: &f64| (r - norm).abs() < 1e-4) {
                    roots.push(norm);
                }
            }
        }

        // Also check Newton iteration starting from radial guess
        let t_guess = (vc / b).atan2(uc / a);
        let mut root_guess = t_guess;
        for _ in 0..6 {
            let val = g(root_guess);
            let der = g_prime(root_guess);
            if der.abs() > 1e-12 {
                let step = val / der;
                root_guess -= step;
                if step.abs() < 1e-12 {
                    break;
                }
            }
        }
        if g(root_guess).abs() < 1e-6 {
            let norm = root_guess.rem_euclid(std::f64::consts::TAU);
            if !roots.iter().any(|&r: &f64| (r - norm).abs() < 1e-4) {
                roots.push(norm);
            }
        }

        roots.into_iter().map(|t| self.point_at(t)).collect()
    }
}

fn target_to_ellipse2d(target: TangentObject, plane: WorkingPlane) -> Option<Ellipse2D> {
    match target {
        TangentObject::Ellipse {
            center,
            major_axis,
            normal,
            minor_axis_ratio,
        }
        | TangentObject::EllipseArc {
            center,
            major_axis,
            normal,
            minor_axis_ratio,
            ..
        } => {
            let loc_center = plane.to_local(center);
            let loc_major = plane.vector_to_local(major_axis);
            let loc_normal = plane.vector_to_local(normal);
            Some(Ellipse2D::new(
                DVec2::new(loc_center.x, loc_center.y),
                DVec2::new(loc_major.x, loc_major.y),
                loc_normal.z,
                minor_axis_ratio,
            ))
        }
        _ => None,
    }
}

fn target_to_circle2d_pure(target: TangentObject, plane: WorkingPlane) -> Option<Circle2D> {
    match target {
        TangentObject::Circle { center, radius }
        | TangentObject::Arc { center, radius, .. } => {
            let loc = plane.to_local(center);
            Some(Circle2D {
                center: DVec2::new(loc.x, loc.y),
                radius,
            })
        }
        _ => None,
    }
}

fn point_on_segment_2d(pt: DVec2, p1: DVec2, p2: DVec2) -> bool {
    let d = p2 - p1;
    let len_sq = d.length_squared();
    if len_sq < 1e-18 {
        return false;
    }
    let len = len_sq.sqrt();
    let tol = 1e-4 / len.max(1.0);
    let t = (pt - p1).dot(d) / len_sq;
    t >= -tol && t <= 1.0 + tol
}

fn target_to_line2d(target: TangentObject, plane: WorkingPlane) -> Option<(DVec2, DVec2)> {
    match target {
        TangentObject::Line { p1, p2 } => {
            let loc1 = plane.to_local(p1);
            let loc2 = plane.to_local(p2);
            Some((DVec2::new(loc1.x, loc1.y), DVec2::new(loc2.x, loc2.y)))
        }
        _ => None,
    }
}

/// Solves PPC (Point, Point, Curve) where Curve is an infinite 2D Line passing through `l_p1` and `l_p2`.
/// Closed-form quadratic solution along the perpendicular bisector of `p1` and `p2`.
pub fn solve_line_ppc(
    l_p1: DVec2,
    l_p2: DVec2,
    p1: DVec2,
    p2: DVec2,
    hint: DVec2,
) -> Option<DVec2> {
    let line_vec = l_p2 - l_p1;
    let line_len = line_vec.length();
    if line_len < 1e-9 {
        return None;
    }
    let v_line = line_vec / line_len;
    let n_line = DVec2::new(-v_line.y, v_line.x);

    let d_vec = p2 - p1;
    let d_len = d_vec.length();
    if d_len < 1e-9 {
        return None;
    }
    let u_seg = d_vec / d_len;
    let w_bisector = DVec2::new(-u_seg.y, u_seg.x);
    let m = (p1 + p2) * 0.5;
    let r0 = d_len * 0.5;
    let r0_sq = r0 * r0;

    let h0 = (m - l_p1).dot(n_line);
    let k = w_bisector.dot(n_line);

    let a = k * k - 1.0;
    let b = 2.0 * h0 * k;
    let c = h0 * h0 - r0_sq;

    let mut s_candidates = Vec::with_capacity(2);
    if a.abs() < 1e-9 {
        if b.abs() > 1e-9 {
            s_candidates.push(-c / b);
        }
    } else {
        let disc = 4.0 * (h0 * h0 - r0_sq * (1.0 - k * k));
        if disc >= -1e-9 {
            let sqrt_disc = disc.max(0.0).sqrt();
            s_candidates.push((-b + sqrt_disc) / (2.0 * a));
            s_candidates.push((-b - sqrt_disc) / (2.0 * a));
        }
    }

    let mut candidates = Vec::new();
    for s in s_candidates {
        let center = m + w_bisector * s;
        let r = (r0_sq + s * s).sqrt();
        if r < 1e-4 || r > 1e8 {
            continue;
        }
        let t_pt = center - n_line * ((center - l_p1).dot(n_line));
        if !point_on_segment_2d(t_pt, l_p1, l_p2) {
            continue;
        }
        // Ensure t_pt, p1, p2 are non-collinear
        let cross = (p2.x - p1.x) * (t_pt.y - p1.y) - (p2.y - p1.y) * (t_pt.x - p1.x);
        let norm_cross = cross.abs() / (d_len * (t_pt - p1).length().max(1.0));
        if norm_cross < 1e-6 {
            continue;
        }
        candidates.push((t_pt, r));
    }

    candidates
        .into_iter()
        .min_by(|(pt_a, r_a), (pt_b, r_b)| {
            let dist_a = (*pt_a - hint).length_squared() + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*pt_b - hint).length_squared() + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt, _)| pt)
}

/// Solves CCP (Curve, Curve, Point) where both curves are Lines.
pub fn solve_line_line_ccp(
    l1_p1: DVec2,
    l1_p2: DVec2,
    l2_p1: DVec2,
    l2_p2: DVec2,
    p: DVec2,
    hint1: DVec2,
    hint2: DVec2,
) -> Option<(DVec2, DVec2)> {
    let d1 = l1_p2 - l1_p1;
    let d2 = l2_p2 - l2_p1;
    let l1_len = d1.length();
    let l2_len = d2.length();
    if l1_len < 1e-9 || l2_len < 1e-9 {
        return None;
    }
    let v1 = d1 / l1_len;
    let v2 = d2 / l2_len;
    let n1 = DVec2::new(-v1.y, v1.x);
    let n2 = DVec2::new(-v2.y, v2.x);

    let mut candidates = Vec::new();
    let cross12 = v1.x * v2.y - v1.y * v2.x;

    if cross12.abs() < 1e-6 {
        // Parallel lines
        let dist_lines = (l2_p1 - l1_p1).dot(n1).abs();
        let r = dist_lines * 0.5;
        if r > 1e-4 {
            let mid_line_p = l1_p1 + n1 * ((l2_p1 - l1_p1).dot(n1) * 0.5);
            let w = mid_line_p - p;
            let a = 1.0;
            let b = 2.0 * w.dot(v1);
            let c = w.length_squared() - r * r;
            let disc = b * b - 4.0 * a * c;
            if disc >= 0.0 {
                let sqrt_d = disc.sqrt();
                for t in [(-b + sqrt_d) / (2.0 * a), (-b - sqrt_d) / (2.0 * a)] {
                    let center = mid_line_p + v1 * t;
                    let t1 = center - n1 * ((center - l1_p1).dot(n1));
                    let t2 = center - n2 * ((center - l2_p1).dot(n2));
                    candidates.push((t1, t2, r));
                }
            }
        }
    } else {
        // Intersecting lines: find intersection point V
        let delta = l2_p1 - l1_p1;
        let t_intersect = (delta.x * v2.y - delta.y * v2.x) / cross12;
        let v_intersect = l1_p1 + v1 * t_intersect;

        let b1 = (v1 + v2).normalize_or_zero();
        let b2 = (v1 - v2).normalize_or_zero();

        for bisector in [b1, b2] {
            if bisector.length_squared() < 0.5 {
                continue;
            }
            let sigma = (bisector.x * v1.y - bisector.y * v1.x).abs();
            if sigma < 1e-6 || (1.0 - sigma * sigma).abs() < 1e-6 {
                continue;
            }
            let cos2 = 1.0 - sigma * sigma;
            let w = v_intersect - p;
            let a = cos2;
            let b = 2.0 * w.dot(bisector);
            let c = w.length_squared();
            let disc = b * b - 4.0 * a * c;
            if disc >= 0.0 {
                let sqrt_d = disc.sqrt();
                for t in [(-b + sqrt_d) / (2.0 * a), (-b - sqrt_d) / (2.0 * a)] {
                    let center = v_intersect + bisector * t;
                    let r = t.abs() * sigma;
                    if r < 1e-4 || r > 1e8 {
                        continue;
                    }
                    let t1 = center - n1 * ((center - l1_p1).dot(n1));
                    let t2 = center - n2 * ((center - l2_p1).dot(n2));
                    candidates.push((t1, t2, r));
                }
            }
        }
    }

    candidates
        .into_iter()
        .filter(|(t1, t2, _)| {
            point_on_segment_2d(*t1, l1_p1, l1_p2) && point_on_segment_2d(*t2, l2_p1, l2_p2)
        })
        .min_by(|(t1_a, t2_a, r_a), (t1_b, t2_b, r_b)| {
            let dist_a = (*t1_a - hint1).length_squared()
                + (*t2_a - hint2).length_squared()
                + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*t1_b - hint1).length_squared()
                + (*t2_b - hint2).length_squared()
                + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(t1, t2, _)| (t1, t2))
}

/// Solves CCP (Curve, Curve, Point) where Curve 1 is a Circle and Curve 2 is a Line.
pub fn solve_circle_line_ccp(
    c1: Circle2D,
    l_p1: DVec2,
    l_p2: DVec2,
    p: DVec2,
    hint_c: DVec2,
    hint_l: DVec2,
) -> Option<(DVec2, DVec2)> {
    solve_circle_line_ccp_bounded(c1, l_p1, l_p2, p, hint_c, hint_l, |_| true)
}

fn solve_circle_line_ccp_bounded(
    c1: Circle2D,
    l_p1: DVec2,
    l_p2: DVec2,
    p: DVec2,
    hint_c: DVec2,
    hint_l: DVec2,
    accept_c: impl Fn(DVec2) -> bool,
) -> Option<(DVec2, DVec2)> {
    let line_vec = l_p2 - l_p1;
    let line_len = line_vec.length();
    if line_len < 1e-9 {
        return None;
    }
    let v_line = line_vec / line_len;
    let n_line = DVec2::new(-v_line.y, v_line.x);

    let n_steps = 144;
    let dt = TAU / (n_steps as f64);
    let mut candidates = Vec::new();

    let eval_t = |theta: f64| -> Option<(f64, DVec2, f64, DVec2)> {
        let n_hat = DVec2::new(theta.cos(), theta.sin());
        let pt = c1.center + n_hat * c1.radius;
        let w = pt - p;
        let w_dot_n = w.dot(n_hat);
        if w_dot_n.abs() < 1e-6 {
            return None;
        }
        let lambda = -w.length_squared() / (2.0 * w_dot_n);
        let r = lambda.abs();
        if r < 1e-4 || r > 1e8 {
            return None;
        }
        let center = pt + n_hat * lambda;
        let d_line = (center - l_p1).dot(n_line).abs();
        let res = d_line - r;
        Some((res, pt, r, center))
    };

    for i in 0..n_steps {
        let t_a = i as f64 * dt;
        let t_b = (i + 1) as f64 * dt;

        let Some((res_a, _, _, _)) = eval_t(t_a) else {
            continue;
        };
        let Some((res_b, _, _, _)) = eval_t(t_b) else {
            continue;
        };

        if res_a.signum() != res_b.signum() {
            let mut lo = t_a;
            let mut hi = t_b;
            let mut best_t = (lo + hi) * 0.5;
            for _ in 0..16 {
                let mid = (lo + hi) * 0.5;
                let Some((res_m, _, _, _)) = eval_t(mid) else {
                    break;
                };
                best_t = mid;
                if res_m.abs() < 1e-8 {
                    break;
                }
                if res_m.signum() == res_a.signum() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            if let Some((res, pt_c, r, center)) = eval_t(best_t) {
                if res.abs() < 1e-3 {
                    let pt_l = center - n_line * ((center - l_p1).dot(n_line));
                    candidates.push((pt_c, pt_l, r));
                }
            }
        }
    }

    candidates
        .into_iter()
        .filter(|(pt_c, pt_l, _)| accept_c(*pt_c) && point_on_segment_2d(*pt_l, l_p1, l_p2))
        .min_by(|(c_a, l_a, r_a), (c_b, l_b, r_b)| {
            let dist_a = (*c_a - hint_c).length_squared()
                + (*l_a - hint_l).length_squared()
                + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*c_b - hint_c).length_squared()
                + (*l_b - hint_l).length_squared()
                + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt_c, pt_l, _)| (pt_c, pt_l))
}

/// Solves CCP (Curve, Curve, Point) where Curve 1 is an Ellipse and Curve 2 is a Line.
pub fn solve_ellipse_line_ccp(
    ell: &Ellipse2D,
    l_p1: DVec2,
    l_p2: DVec2,
    p: DVec2,
    hint_e: DVec2,
    hint_l: DVec2,
) -> Option<(DVec2, DVec2)> {
    solve_ellipse_line_ccp_bounded(ell, l_p1, l_p2, p, hint_e, hint_l, |_| true)
}

fn solve_ellipse_line_ccp_bounded(
    ell: &Ellipse2D,
    l_p1: DVec2,
    l_p2: DVec2,
    p: DVec2,
    hint_e: DVec2,
    hint_l: DVec2,
    accept_e: impl Fn(DVec2) -> bool,
) -> Option<(DVec2, DVec2)> {
    let line_vec = l_p2 - l_p1;
    let line_len = line_vec.length();
    if line_len < 1e-9 {
        return None;
    }
    let v_line = line_vec / line_len;
    let n_line = DVec2::new(-v_line.y, v_line.x);

    let n_steps = 144;
    let dt = TAU / (n_steps as f64);
    let mut candidates = Vec::new();

    let eval_t = |t: f64| -> Option<(f64, DVec2, f64, DVec2)> {
        let pt = ell.point_at(t);
        let n_hat = ell.normal_at(t);
        let w = pt - p;
        let w_dot_n = w.dot(n_hat);
        if w_dot_n.abs() < 1e-6 {
            return None;
        }
        let lambda = -w.length_squared() / (2.0 * w_dot_n);
        let r = lambda.abs();
        if r < 1e-4 || r > 1e8 {
            return None;
        }
        let center = pt + n_hat * lambda;
        let d_line = (center - l_p1).dot(n_line).abs();
        let res = d_line - r;
        Some((res, pt, r, center))
    };

    for i in 0..n_steps {
        let t_a = i as f64 * dt;
        let t_b = (i + 1) as f64 * dt;

        let Some((res_a, _, _, _)) = eval_t(t_a) else {
            continue;
        };
        let Some((res_b, _, _, _)) = eval_t(t_b) else {
            continue;
        };

        if res_a.signum() != res_b.signum() {
            let mut lo = t_a;
            let mut hi = t_b;
            let mut best_t = (lo + hi) * 0.5;
            for _ in 0..16 {
                let mid = (lo + hi) * 0.5;
                let Some((res_m, _, _, _)) = eval_t(mid) else {
                    break;
                };
                best_t = mid;
                if res_m.abs() < 1e-8 {
                    break;
                }
                if res_m.signum() == res_a.signum() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            if let Some((res, pt_e, r, center)) = eval_t(best_t) {
                if res.abs() < 1e-3 {
                    let pt_l = center - n_line * ((center - l_p1).dot(n_line));
                    candidates.push((pt_e, pt_l, r));
                }
            }
        }
    }

    candidates
        .into_iter()
        .filter(|(pt_e, pt_l, _)| accept_e(*pt_e) && point_on_segment_2d(*pt_l, l_p1, l_p2))
        .min_by(|(e_a, l_a, r_a), (e_b, l_b, r_b)| {
            let dist_a = (*e_a - hint_e).length_squared()
                + (*l_a - hint_l).length_squared()
                + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*e_b - hint_e).length_squared()
                + (*l_b - hint_l).length_squared()
                + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt_e, pt_l, _)| (pt_e, pt_l))
}

/// Solves PPC (Point, Point, Curve) where Curve is an Ellipse.
/// Scans the full perimeter t ∈ [0, 2π) to find all valid tangent circles passing through p1 and p2,
/// and selects the one closest to `hint`.
pub fn solve_ellipse_ppc(ell: &Ellipse2D, p1: DVec2, p2: DVec2, hint: DVec2) -> Option<DVec2> {
    solve_ellipse_ppc_bounded(ell, p1, p2, hint, |_| true)
}

fn solve_ellipse_ppc_bounded(
    ell: &Ellipse2D,
    p1: DVec2,
    p2: DVec2,
    hint: DVec2,
    accept_pt: impl Fn(DVec2) -> bool,
) -> Option<DVec2> {
    if (p2 - p1).length_squared() < 1e-18 {
        return None;
    }

    // A circle tangent to the ellipse at `pt` with normal `n_hat` has center
    // `C = pt + lambda * n_hat`. Requiring `|C - p_i|^2 = lambda^2` gives
    // `lambda = -|pt - p_i|^2 / (2 * (pt - p_i) · n_hat)`. Equating the two
    // lambdas and clearing denominators yields a smooth, pole-free residual
    // with no singularity when `n_hat` is parallel to the perpendicular
    // bisector of `(p1, p2)`.
    let eval_res = |t: f64| -> f64 {
        let pt = ell.point_at(t);
        let n_hat = ell.normal_at(t);
        let w1 = pt - p1;
        let w2 = pt - p2;
        w1.length_squared() * w2.dot(n_hat) - w2.length_squared() * w1.dot(n_hat)
    };

    let build_candidate = |t: f64| -> Option<(DVec2, f64, DVec2)> {
        let pt = ell.point_at(t);
        let n_hat = ell.normal_at(t);
        let w1 = pt - p1;
        let w2 = pt - p2;
        let d1 = w1.dot(n_hat);
        let d2 = w2.dot(n_hat);
        let lambda = if d1.abs() >= d2.abs() {
            if d1.abs() < 1e-9 {
                return None;
            }
            -w1.length_squared() / (2.0 * d1)
        } else {
            if d2.abs() < 1e-9 {
                return None;
            }
            -w2.length_squared() / (2.0 * d2)
        };
        let r = lambda.abs();
        if !r.is_finite() || r <= 1e-4 || r >= 1e8 {
            return None;
        }
        let center = pt + n_hat * lambda;
        let err1 = ((center - p1).length() - r).abs();
        let err2 = ((center - p2).length() - r).abs();
        if err1 < 1e-3 && err2 < 1e-3 {
            Some((pt, r, center))
        } else {
            None
        }
    };

    let n_steps = 144;
    let dt = std::f64::consts::TAU / (n_steps as f64);
    let mut candidates: Vec<(DVec2, f64, DVec2)> = Vec::new();
    let mut push_unique = |cand: (DVec2, f64, DVec2)| {
        if !candidates
            .iter()
            .any(|(pt, _, _)| (*pt - cand.0).length_squared() < 1e-8)
        {
            candidates.push(cand);
        }
    };

    for i in 0..n_steps {
        let t_a = i as f64 * dt;
        let t_b = (i + 1) as f64 * dt;
        let res_a = eval_res(t_a);
        let res_b = eval_res(t_b);

        if res_a.abs() < 1e-12 {
            if let Some(cand) = build_candidate(t_a) {
                push_unique(cand);
            }
            continue;
        }

        if res_a.signum() != res_b.signum() {
            let mut lo = t_a;
            let mut hi = t_b;
            let mut best_t = (lo + hi) * 0.5;
            for _ in 0..24 {
                let mid = (lo + hi) * 0.5;
                let res_m = eval_res(mid);
                best_t = mid;
                if res_m.abs() < 1e-12 {
                    break;
                }
                if res_m.signum() == res_a.signum() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            if let Some(cand) = build_candidate(best_t) {
                push_unique(cand);
            }
        }
    }

    candidates
        .into_iter()
        .filter(|(pt, _, _)| accept_pt(*pt))
        .min_by(|(pt_a, r_a, _), (pt_b, r_b, _)| {
            let dist_a = (*pt_a - hint).length_squared() + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*pt_b - hint).length_squared() + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt, _, _)| pt)
}

/// Solves CCP (Curve, Curve, Point) where Curve 1 is an Ellipse and Curve 2 is a Circle.
pub fn solve_ellipse_circle_ccp(
    ell: &Ellipse2D,
    c2: Circle2D,
    p: DVec2,
    hint_ell: DVec2,
    hint_c2: DVec2,
) -> Option<(DVec2, DVec2)> {
    solve_ellipse_circle_ccp_bounded(ell, c2, p, hint_ell, hint_c2, |_| true, |_| true)
}

fn solve_ellipse_circle_ccp_bounded(
    ell: &Ellipse2D,
    c2: Circle2D,
    p: DVec2,
    hint_ell: DVec2,
    hint_c2: DVec2,
    accept_ell: impl Fn(DVec2) -> bool,
    accept_c2: impl Fn(DVec2) -> bool,
) -> Option<(DVec2, DVec2)> {
    let n_steps = 144;
    let dt = std::f64::consts::TAU / (n_steps as f64);
    let mut candidates = Vec::new();

    let eval_t = |t: f64| -> Option<(DVec2, DVec2, f64, f64, f64)> {
        let pt = ell.point_at(t);
        let n_hat = ell.normal_at(t);
        let w = pt - p;
        let w_dot_n = w.dot(n_hat);
        if w_dot_n.abs() < 1e-6 {
            return None;
        }
        let lambda = -w.length_squared() / (2.0 * w_dot_n);
        let r = lambda.abs();
        if r < 1e-4 || r > 1e7 {
            return None;
        }
        let center = pt + n_hat * lambda;
        let d2 = (center - c2.center).length();
        let res_ext = d2 - (r + c2.radius);
        let res_int = d2 - (r - c2.radius).abs();
        Some((pt, center, r, res_ext, res_int))
    };

    let mut check_mode = |is_ext: bool| {
        for i in 0..n_steps {
            let t_a = i as f64 * dt;
            let t_b = (i + 1) as f64 * dt;

            let Some((_, _, _, res_ext_a, res_int_a)) = eval_t(t_a) else {
                continue;
            };
            let Some((_, _, _, res_ext_b, res_int_b)) = eval_t(t_b) else {
                continue;
            };

            let pt_a = ell.point_at(t_a);
            let n_hat_a = ell.normal_at(t_a);
            let w_a = pt_a - p;
            let pt_b = ell.point_at(t_b);
            let n_hat_b = ell.normal_at(t_b);
            let w_b = pt_b - p;
            if (w_a.dot(n_hat_a)).signum() != (w_b.dot(n_hat_b)).signum() {
                continue;
            }

            let (ra, rb) = if is_ext {
                (res_ext_a, res_ext_b)
            } else {
                (res_int_a, res_int_b)
            };
            if ra.signum() != rb.signum() {
                let mut lo = t_a;
                let mut hi = t_b;
                let mut best_t = (lo + hi) * 0.5;
                for _ in 0..16 {
                    let mid = (lo + hi) * 0.5;
                    let Some((_, _, _, res_ext_m, res_int_m)) = eval_t(mid) else {
                        break;
                    };
                    let rm = if is_ext { res_ext_m } else { res_int_m };
                    best_t = mid;
                    if rm.abs() < 1e-8 {
                        break;
                    }
                    if rm.signum() == ra.signum() {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                if let Some((pt1, center, r, res_ext_final, res_int_final)) = eval_t(best_t) {
                    let res_final = if is_ext { res_ext_final } else { res_int_final };
                    if res_final.abs() < 1e-3 {
                        let d2_vec = center - c2.center;
                        let d2_len = d2_vec.length();
                        if d2_len > 1e-9 {
                            let dir = d2_vec / d2_len;
                            let pt2 = if is_ext {
                                c2.center + dir * c2.radius
                            } else if r > c2.radius {
                                c2.center - dir * c2.radius
                            } else {
                                c2.center + dir * c2.radius
                            };
                            candidates.push((pt1, pt2, r));
                        }
                    }
                }
            }
        }
    };

    check_mode(true);
    check_mode(false);

    candidates
        .into_iter()
        .filter(|(pt1, pt2, _)| accept_ell(*pt1) && accept_c2(*pt2))
        .min_by(|(pt1_a, pt2_a, r_a), (pt1_b, pt2_b, r_b)| {
            let dist_a = (*pt1_a - hint_ell).length_squared()
                + (*pt2_a - hint_c2).length_squared()
                + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*pt1_b - hint_ell).length_squared()
                + (*pt2_b - hint_c2).length_squared()
                + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt1, pt2, _)| (pt1, pt2))
}

/// Solves CCP (Curve, Curve, Point) where both Curves are Ellipses.
pub fn solve_ellipse_ellipse_ccp(
    ell1: &Ellipse2D,
    ell2: &Ellipse2D,
    p: DVec2,
    hint1: DVec2,
    hint2: DVec2,
) -> Option<(DVec2, DVec2)> {
    solve_ellipse_ellipse_ccp_bounded(ell1, ell2, p, hint1, hint2, |_| true, |_| true)
}

fn solve_ellipse_ellipse_ccp_bounded(
    ell1: &Ellipse2D,
    ell2: &Ellipse2D,
    p: DVec2,
    hint1: DVec2,
    hint2: DVec2,
    accept_1: impl Fn(DVec2) -> bool,
    accept_2: impl Fn(DVec2) -> bool,
) -> Option<(DVec2, DVec2)> {
    let n_steps = 144;
    let dt = std::f64::consts::TAU / (n_steps as f64);
    let mut candidates = Vec::new();

    let eval_t = |t: f64| -> Option<(DVec2, DVec2, f64, f64)> {
        let pt1 = ell1.point_at(t);
        let n_hat = ell1.normal_at(t);
        let w = pt1 - p;
        let w_dot_n = w.dot(n_hat);
        if w_dot_n.abs() < 1e-6 {
            return None;
        }
        let lambda = -w.length_squared() / (2.0 * w_dot_n);
        let r = lambda.abs();
        if r < 1e-4 || r > 1e7 {
            return None;
        }
        let center = pt1 + n_hat * lambda;
        let normal_pts = ell2.normal_points_for_center(center);
        let pt2 = normal_pts.into_iter().min_by(|a, b| {
            (*a - hint2)
                .length_squared()
                .total_cmp(&(*b - hint2).length_squared())
        })?;
        let d2 = (center - pt2).length();
        let res = d2 - r;
        Some((pt1, pt2, r, res))
    };

    for i in 0..n_steps {
        let t_a = i as f64 * dt;
        let t_b = (i + 1) as f64 * dt;

        let Some((_, _, _, res_a)) = eval_t(t_a) else {
            continue;
        };
        let Some((_, _, _, res_b)) = eval_t(t_b) else {
            continue;
        };

        let pt_a = ell1.point_at(t_a);
        let n_hat_a = ell1.normal_at(t_a);
        let w_a = pt_a - p;
        let pt_b = ell1.point_at(t_b);
        let n_hat_b = ell1.normal_at(t_b);
        let w_b = pt_b - p;
        if (w_a.dot(n_hat_a)).signum() != (w_b.dot(n_hat_b)).signum() {
            continue;
        }

        if res_a.signum() != res_b.signum() {
            let mut lo = t_a;
            let mut hi = t_b;
            let mut best_t = (lo + hi) * 0.5;
            for _ in 0..16 {
                let mid = (lo + hi) * 0.5;
                let Some((_, _, _, res_m)) = eval_t(mid) else {
                    break;
                };
                best_t = mid;
                if res_m.abs() < 1e-8 {
                    break;
                }
                if res_m.signum() == res_a.signum() {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            if let Some((pt1, pt2, r, res_final)) = eval_t(best_t) {
                if res_final.abs() < 1e-3 {
                    candidates.push((pt1, pt2, r));
                }
            }
        }
    }

    candidates
        .into_iter()
        .filter(|(pt1, pt2, _)| accept_1(*pt1) && accept_2(*pt2))
        .min_by(|(pt1_a, pt2_a, r_a), (pt1_b, pt2_b, r_b)| {
            let dist_a = (*pt1_a - hint1).length_squared()
                + (*pt2_a - hint2).length_squared()
                + if *r_a > 50000.0 { 1e8 } else { 0.0 };
            let dist_b = (*pt1_b - hint1).length_squared()
                + (*pt2_b - hint2).length_squared()
                + if *r_b > 50000.0 { 1e8 } else { 0.0 };
            dist_a.total_cmp(&dist_b)
        })
        .map(|(pt1, pt2, _)| (pt1, pt2))
}

fn solve_tangent_ccp(
    t1: TangentObject,
    h1: DVec3,
    t2: TangentObject,
    h2: DVec3,
    mid: DVec3,
    plane: WorkingPlane,
) -> Option<(DVec3, DVec3)> {
    let z = plane.to_local(mid).z;
    let p = DVec2::new(plane.to_local(mid).x, plane.to_local(mid).y);
    let hint1 = DVec2::new(plane.to_local(h1).x, plane.to_local(h1).y);
    let hint2 = DVec2::new(plane.to_local(h2).x, plane.to_local(h2).y);

    let l1 = target_to_line2d(t1, plane);
    let l2 = target_to_line2d(t2, plane);
    let ell1 = target_to_ellipse2d(t1, plane);
    let ell2 = target_to_ellipse2d(t2, plane);
    let c1 = target_to_circle2d_pure(t1, plane);
    let c2 = target_to_circle2d_pure(t2, plane);

    let on_t1 = |q: DVec2| t1.contains_point(plane.to_world(DVec3::new(q.x, q.y, z)));
    let on_t2 = |q: DVec2| t2.contains_point(plane.to_world(DVec3::new(q.x, q.y, z)));

    // Line + Line
    if let (Some((l1_a, l1_b)), Some((l2_a, l2_b))) = (l1, l2) {
        let (w1, w2) = solve_line_line_ccp(l1_a, l1_b, l2_a, l2_b, p, hint1, hint2)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    // Line + Circle / Circle + Line
    if let (Some((l1_a, l1_b)), Some(c2)) = (l1, c2) {
        let (w2, w1) = solve_circle_line_ccp_bounded(c2, l1_a, l1_b, p, hint2, hint1, on_t2)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }
    if let (Some(c1), Some((l2_a, l2_b))) = (c1, l2) {
        let (w1, w2) = solve_circle_line_ccp_bounded(c1, l2_a, l2_b, p, hint1, hint2, on_t1)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    // Line + Ellipse / Ellipse + Line
    if let (Some((l1_a, l1_b)), Some(ell2)) = (l1, ell2) {
        let (w2, w1) = solve_ellipse_line_ccp_bounded(&ell2, l1_a, l1_b, p, hint2, hint1, on_t2)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }
    if let (Some(ell1), Some((l2_a, l2_b))) = (ell1, l2) {
        let (w1, w2) = solve_ellipse_line_ccp_bounded(&ell1, l2_a, l2_b, p, hint1, hint2, on_t1)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    // Ellipse + Circle / Circle + Ellipse
    if let (Some(ell1), Some(c2)) = (ell1, c2) {
        let (w1, w2) =
            solve_ellipse_circle_ccp_bounded(&ell1, c2, p, hint1, hint2, on_t1, on_t2)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    if let (Some(c1), Some(ell2)) = (c1, ell2) {
        let (w2, w1) =
            solve_ellipse_circle_ccp_bounded(&ell2, c1, p, hint2, hint1, on_t2, on_t1)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    // Ellipse + Ellipse
    if let (Some(ell1), Some(ell2)) = (ell1, ell2) {
        let (w1, w2) =
            solve_ellipse_ellipse_ccp_bounded(&ell1, &ell2, p, hint1, hint2, on_t1, on_t2)?;
        return Some((
            plane.to_world(DVec3::new(w1.x, w1.y, z)),
            plane.to_world(DVec3::new(w2.x, w2.y, z)),
        ));
    }

    // Circle + Circle
    if let (Some(c1), Some(c2)) = (c1, c2) {
        let sols: Vec<_> = apollonius::solve_ccp(c1, c2, p)
            .into_iter()
            .filter(|sol| {
                on_t1(sol.tangent1) && on_t2(sol.tangent2.unwrap_or(sol.tangent1))
            })
            .collect();
        if let Some(best) = apollonius::best_ccp(&sols, hint1, hint2) {
            let w1 = plane.to_world(DVec3::new(best.tangent1.x, best.tangent1.y, z));
            let tan2 = best.tangent2.unwrap_or(best.tangent1);
            let w2 = plane.to_world(DVec3::new(tan2.x, tan2.y, z));
            return Some((w1, w2));
        }
    }

    None
}

fn solve_tangent_ppc(
    t1: TangentObject,
    h1: DVec3,
    p1: DVec3,
    p2: DVec3,
    plane: WorkingPlane,
) -> Option<DVec3> {
    let z = plane.to_local(p1).z;
    let pt1 = DVec2::new(plane.to_local(p1).x, plane.to_local(p1).y);
    let pt2 = DVec2::new(plane.to_local(p2).x, plane.to_local(p2).y);
    let hint1 = DVec2::new(plane.to_local(h1).x, plane.to_local(h1).y);
    let on_t1 = |q: DVec2| t1.contains_point(plane.to_world(DVec3::new(q.x, q.y, z)));

    if let Some((l1, l2)) = target_to_line2d(t1, plane) {
        if let Some(w1_2d) = solve_line_ppc(l1, l2, pt1, pt2, hint1) {
            return Some(plane.to_world(DVec3::new(w1_2d.x, w1_2d.y, z)));
        }
        return None;
    }

    if let Some(ell) = target_to_ellipse2d(t1, plane) {
        if let Some(w1_2d) = solve_ellipse_ppc_bounded(&ell, pt1, pt2, hint1, on_t1) {
            return Some(plane.to_world(DVec3::new(w1_2d.x, w1_2d.y, z)));
        }
        return None;
    }

    if let Some(c1) = target_to_circle2d_pure(t1, plane) {
        let sols: Vec<_> = apollonius::solve_ppc(c1, pt1, pt2)
            .into_iter()
            .filter(|sol| on_t1(sol.tangent1))
            .collect();
        if let Some(best) = apollonius::best_ppc(&sols, hint1) {
            return Some(plane.to_world(DVec3::new(best.tangent1.x, best.tangent1.y, z)));
        }
    }

    None
}

/// Solves an arc from 3 inputs, solving fluid tangencies (Apollonius CCP / PPC)
/// when one or more inputs are Tangent constraints.
pub fn solve_arc_3_inputs(
    p1: ArcPick,
    p2: ArcPick,
    p3: ArcPick,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64, f64)> {
    solve_arc_3_inputs_with_end(p1, p2, p3, plane).map(|(arc, _)| arc)
}

/// An arc (centre, radius, start and end angle) and the contact point at its end.
type ArcWithEnd = ((DVec3, f64, f64, f64), Option<DVec3>);

/// Like [`solve_arc_3_inputs`], also returning the solved tangent contact point
/// for `p3` when `p3` is a tangent constraint.
pub(super) fn solve_arc_3_inputs_with_end(
    p1: ArcPick,
    p2: ArcPick,
    p3: ArcPick,
    plane: WorkingPlane,
) -> Option<ArcWithEnd> {
    match (p1, p2, p3) {
        // Case 1: Two tangents and one point (Apollonius CCP)
        // (Tangent, Point, Tangent) -> bridging arc through middle point!
        (
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
            ArcPick::Point(mid),
            ArcPick::Tangent {
                target: t2,
                hit: h2,
            },
        ) => {
            if let Some((w1, w2)) = solve_tangent_ccp(t1, h1, t2, h2, mid, plane) {
                return arc_through_points(w1, mid, w2, plane).map(|arc| (arc, Some(w2)));
            }
        }
        // (Tangent, Tangent, Point)
        (
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
            ArcPick::Tangent {
                target: t2,
                hit: h2,
            },
            ArcPick::Point(end),
        ) => {
            if let Some((w1, w2)) = solve_tangent_ccp(t1, h1, t2, h2, end, plane) {
                return arc_through_points(w1, end, w2, plane).map(|arc| (arc, None));
            }
        }
        // (Point, Tangent, Tangent)
        (
            ArcPick::Point(start),
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
            ArcPick::Tangent {
                target: t2,
                hit: h2,
            },
        ) => {
            if let Some((w1, w2)) = solve_tangent_ccp(t1, h1, t2, h2, start, plane) {
                return arc_through_points(w1, start, w2, plane).map(|arc| (arc, Some(w2)));
            }
        }

        // Case 2: One tangent and two points (Apollonius PPC)
        // (Tangent, Point, Point)
        (
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
            ArcPick::Point(mid),
            ArcPick::Point(end),
        ) => {
            if let Some(w1) = solve_tangent_ppc(t1, h1, mid, end, plane) {
                return arc_through_points(w1, mid, end, plane).map(|arc| (arc, None));
            }
        }
        // (Point, Point, Tangent)
        (
            ArcPick::Point(start),
            ArcPick::Point(mid),
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
        ) => {
            if let Some(w1) = solve_tangent_ppc(t1, h1, start, mid, plane) {
                return arc_through_points(start, mid, w1, plane).map(|arc| (arc, Some(w1)));
            }
        }
        // (Point, Tangent, Point)
        (
            ArcPick::Point(start),
            ArcPick::Tangent {
                target: t1,
                hit: h1,
            },
            ArcPick::Point(end),
        ) => {
            if let Some(w1) = solve_tangent_ppc(t1, h1, start, end, plane) {
                return arc_through_points(start, w1, end, plane).map(|arc| (arc, None));
            }
        }

        _ => {}
    }

    let has_tangent = matches!(p1, ArcPick::Tangent { .. })
        || matches!(p2, ArcPick::Tangent { .. })
        || matches!(p3, ArcPick::Tangent { .. });
    if has_tangent {
        None
    } else {
        arc_through_points(p1.point(), p2.point(), p3.point(), plane).map(|arc| (arc, None))
    }
}

/// The points where an arc that leaves `s2` with the normal `n2` touches the
/// circle of centre `c2` and radius `r2`.
fn tangent_points_on_circle(s2: DVec2, n2: DVec2, c2: DVec2, r2: f64) -> Vec<DVec2> {
    let d = s2 - c2;
    let d_len_sq = d.length_squared();
    let d_dot_n = d.dot(n2);

    let mut candidates = Vec::new();
    for sigma in [1.0, -1.0] {
        let denom = 2.0 * (d_dot_n - sigma * r2);
        if denom.abs() > 1e-9 {
            let r = (r2 * r2 - d_len_sq) / denom;
            if r.abs() > 1e-4 && r.abs() < 1e8 {
                let center2 = s2 + n2 * r;
                let v = center2 - c2;
                let dist = v.length();
                if dist > 1e-9 {
                    let u = v / dist;
                    let p1 = c2 + u * r2;
                    let p2 = c2 - u * r2;
                    let (best_p, err) = if ((p1 - center2).length() - r.abs()).abs()
                        <= ((p2 - center2).length() - r.abs())
                    {
                        (p1, ((p1 - center2).length() - r.abs()).abs())
                    } else {
                        (p2, ((p2 - center2).length() - r.abs()).abs())
                    };
                    if err < 1e-3 {
                        candidates.push(best_p);
                    }
                }
            }
        }
    }
    candidates
}

/// The points where an arc that leaves `s2` with the normal `n2` touches the
/// line through `p1_2` along the unit vector `v_line`.
fn tangent_points_on_line(s2: DVec2, n2: DVec2, p1_2: DVec2, v_line: DVec2) -> Vec<DVec2> {
    let n_line = DVec2::new(-v_line.y, v_line.x);
    let d0 = (s2 - p1_2).dot(n_line);
    let k = n2.dot(n_line);

    let mut r_candidates = Vec::new();
    if (1.0 - k).abs() > 1e-9 {
        r_candidates.push(d0 / (1.0 - k));
    }
    if (1.0 + k).abs() > 1e-9 {
        r_candidates.push(-d0 / (1.0 + k));
    }
    if (1.0 - k * k).abs() <= 1e-9 && k.abs() > 1e-9 {
        r_candidates.push(-d0 / (2.0 * k));
    }

    let mut candidates = Vec::new();
    for r in r_candidates {
        if r.abs() > 1e-4 && r.abs() < 1e8 {
            let center2 = s2 + n2 * r;
            let p_tgt2 = center2 - n_line * ((center2 - p1_2).dot(n_line));
            let err = ((p_tgt2 - center2).length() - r.abs()).abs();
            if err < 1e-3 {
                candidates.push(p_tgt2);
            }
        }
    }
    candidates
}

/// The points where an arc that leaves `s2` with the normal `n2` touches the
/// ellipse.
fn tangent_points_on_ellipse(s2: DVec2, n2: DVec2, ell: &Ellipse2D) -> Vec<DVec2> {
    // Center lies on both `s2 + r * n2` and `pt + sign * r * n_hat`
    // (for `sign ∈ {+1, -1}`), i.e. `r * (n2 - sign * n_hat) = pt - s2`.
    // Solving `(n2 - sign * n_hat) × (pt - s2) = 0` is smooth and free
    // of the `n2 × n_hat == 0` singularity when the ellipse normal is
    // parallel to `n2`.
    let n_steps = 144;
    let dt = std::f64::consts::TAU / (n_steps as f64);
    let mut candidates: Vec<DVec2> = Vec::new();
    let mut push_unique = |pt: DVec2| {
        if !candidates
            .iter()
            .any(|p| (*p - pt).length_squared() < 1e-8)
        {
            candidates.push(pt);
        }
    };

    for sign in [1.0_f64, -1.0_f64] {
        let eval_g = |t: f64| -> f64 {
            let pt = ell.point_at(t);
            let n_hat = ell.normal_at(t);
            let v = n2 - n_hat * sign;
            let delta = pt - s2;
            v.x * delta.y - v.y * delta.x
        };
        let try_root = |t: f64| -> Option<DVec2> {
            let pt = ell.point_at(t);
            let n_hat = ell.normal_at(t);
            let v = n2 - n_hat * sign;
            let v_len_sq = v.length_squared();
            if v_len_sq <= 1e-12 {
                return None;
            }
            let delta = pt - s2;
            let r = delta.dot(v) / v_len_sq;
            if !r.is_finite() || r.abs() <= 1e-4 || r.abs() >= 1e8 {
                return None;
            }
            let center = s2 + n2 * r;
            let err = ((center - pt).length() - r.abs()).abs();
            (err < 1e-3).then_some(pt)
        };

        for i in 0..n_steps {
            let t_a = i as f64 * dt;
            let t_b = (i + 1) as f64 * dt;
            let g_a = eval_g(t_a);
            let g_b = eval_g(t_b);

            if g_a.abs() < 1e-12 {
                if let Some(pt) = try_root(t_a) {
                    push_unique(pt);
                }
                continue;
            }

            if g_a.signum() != g_b.signum() {
                let mut lo = t_a;
                let mut hi = t_b;
                let mut best_t = (lo + hi) * 0.5;
                for _ in 0..24 {
                    let mid = (lo + hi) * 0.5;
                    let g_m = eval_g(mid);
                    best_t = mid;
                    if g_m.abs() < 1e-12 {
                        break;
                    }
                    if g_m.signum() == g_a.signum() {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                if let Some(pt) = try_root(best_t) {
                    push_unique(pt);
                }
            }
        }
    }
    candidates
}

/// Solves an arc continuing from start point `s` with initial tangent `tangent`
/// that touches `target` tangentially.
///
/// Returns `(center, radius, start_angle, end_angle, tangent_pt_on_target)`.
pub fn solve_tangent_continue(
    s: DVec3,
    tangent: DVec3,
    target: TangentObject,
    hit: DVec3,
    flip: bool,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64, f64, DVec3)> {
    let s_loc = plane.to_local(s);
    let t_loc = plane.vector_to_local(tangent);
    let hit_loc = plane.to_local(hit);

    let s2 = DVec2::new(s_loc.x, s_loc.y);
    let t2 = DVec2::new(t_loc.x, t_loc.y).normalize_or_zero();
    let hit2 = DVec2::new(hit_loc.x, hit_loc.y);

    if t2.length_squared() < 1e-12 {
        return None;
    }
    let n2 = DVec2::new(-t2.y, t2.x);

    match target {
        TangentObject::Circle { center, radius }
        | TangentObject::Arc { center, radius, .. } => {
            let c_loc = plane.to_local(center);
            let c2 = DVec2::new(c_loc.x, c_loc.y);
            let r2 = radius.abs();
            if r2 < 1e-6 {
                return None;
            }
            tangent_points_on_circle(s2, n2, c2, r2)
                .into_iter()
                .filter_map(|best_p| {
                    let tgt_world = plane.to_world(DVec3::new(best_p.x, best_p.y, s_loc.z));
                    if !target.contains_point(tgt_world) {
                        return None;
                    }
                    let res = arc_continue(s, tangent, tgt_world, flip, plane)?;
                    let score = (best_p - hit2).length_squared();
                    Some((score, res, tgt_world))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, (c, r, sa, ea), tgt_world)| (c, r, sa, ea, tgt_world))
        }

        TangentObject::Line { p1, p2 } => {
            let p1_loc = plane.to_local(p1);
            let p2_loc = plane.to_local(p2);
            let p1_2 = DVec2::new(p1_loc.x, p1_loc.y);
            let p2_2 = DVec2::new(p2_loc.x, p2_loc.y);
            let line_vec = p2_2 - p1_2;
            let line_len = line_vec.length();
            if line_len < 1e-9 {
                return None;
            }
            tangent_points_on_line(s2, n2, p1_2, line_vec / line_len)
                .into_iter()
                .filter_map(|best_p| {
                    if !point_on_segment_2d(best_p, p1_2, p2_2) {
                        return None;
                    }
                    let tgt_world = plane.to_world(DVec3::new(best_p.x, best_p.y, s_loc.z));
                    let res = arc_continue(s, tangent, tgt_world, flip, plane)?;
                    let score = (best_p - hit2).length_squared();
                    Some((score, res, tgt_world))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, (c, r, sa, ea), tgt_world)| (c, r, sa, ea, tgt_world))
        }

        TangentObject::Ellipse { .. } | TangentObject::EllipseArc { .. } => {
            let ell = target_to_ellipse2d(target, plane)?;
            tangent_points_on_ellipse(s2, n2, &ell)
                .into_iter()
                .filter_map(|best_p| {
                    let tgt_world = plane.to_world(DVec3::new(best_p.x, best_p.y, s_loc.z));
                    if !target.contains_point(tgt_world) {
                        return None;
                    }
                    let res = arc_continue(s, tangent, tgt_world, flip, plane)?;
                    let score = (best_p - hit2).length_squared();
                    Some((score, res, tgt_world))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, (c, r, sa, ea), tgt_world)| (c, r, sa, ea, tgt_world))
        }
    }
}
