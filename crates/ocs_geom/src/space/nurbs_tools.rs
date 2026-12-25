//! NURBS tools from Solidcore's NLib layer, on the kernel's own curve and surface.
//!
//! [`NurbsCurve3`] and [`NurbsSurface3`] stay what every caller holds; each
//! tool here converts to the vendored routines (`opencadkernel-nlib`), runs
//! them, and converts back. The routines want clamped knot vectors, so an
//! unclamped (periodic) curve is first cut to its domain, which keeps its
//! shape and its parameters but not its periodicity.
//!
//! - fitting within a tolerance: [`NurbsCurve3::fit_within`],
//!   [`NurbsCurve3::knots_removed_within`]
//! - extension past an end: [`NurbsCurve3::extended`]

use nlib::math::Vec3 as NVec3;
use nlib::nurbs::crv_adv::p1::{Continuity, CurveEnd};
use nlib::nurbs::crv_basic::Curve as NCurve;
use nlib::nurbs::crv_geom::ToleranceKind;
use nlib::nurbs::math::{CPoint, NOW};

use super::spline::Parameterization;
use super::NurbsCurve3;

fn nvec(p: [f64; 3]) -> NVec3 {
    NVec3::new(p[0], p[1], p[2])
}

fn cpoint(p: [f64; 3], weight: f64, rational: bool) -> CPoint {
    if rational {
        CPoint::weighted(nvec(p), weight)
    } else {
        CPoint::from_point(nvec(p))
    }
}

fn euclid(point: CPoint) -> ([f64; 3], f64) {
    let (p, w) = point.to_euclid_and_w();
    ([p.x, p.y, p.z], if w == NOW { 1.0 } else { w })
}

fn clamped(knots: &[f64], degree: usize, (from, to): (f64, f64)) -> bool {
    let n = knots.len();
    n > 2 * degree + 1
        && knots[..=degree].iter().all(|&k| k == from)
        && knots[n - 1 - degree..].iter().all(|&k| k == to)
}

/// The curve as the vendored routines hold it, clamped to its domain.
fn to_nlib_curve(curve: &NurbsCurve3) -> Option<NCurve> {
    let rational = curve.is_rational();
    let points = curve
        .control_points()
        .iter()
        .zip(curve.weights())
        .map(|(&p, &w)| cpoint(p, w, rational))
        .collect();
    let raw = NCurve::new(points, curve.degree(), curve.knots().to_vec()).ok()?;
    let domain = curve.domain();
    if clamped(curve.knots(), curve.degree(), domain) {
        Some(raw)
    } else {
        raw.extract_seg(domain.0, domain.1).ok()
    }
}

fn from_nlib_curve(curve: &NCurve) -> Option<NurbsCurve3> {
    let (points, weights): (Vec<_>, Vec<_>) = curve.cpts().iter().map(|&p| euclid(p)).unzip();
    let knots = curve.knots().get(..=curve.m())?.to_vec();
    NurbsCurve3::new_strict(curve.degree(), points, knots, weights)
}

impl NurbsCurve3 {
    /// A cubic through or near `points`: interpolated, then with every knot
    /// removed whose removal keeps the curve within `tolerance` of the
    /// interpolant, so it passes within `tolerance` of each point. A
    /// tolerance of zero interpolates.
    pub fn fit_within(
        points: &[[f64; 3]],
        start_tangent: Option<[f64; 3]>,
        end_tangent: Option<[f64; 3]>,
        parameterization: Parameterization,
        tolerance: f64,
    ) -> Option<Self> {
        let curve = Self::interpolate_fit(points, start_tangent, end_tangent, parameterization)?;
        if tolerance > 0.0 && tolerance.is_finite() {
            curve.knots_removed_within(tolerance)
        } else {
            Some(curve)
        }
    }

    /// The piece between knot parameters `from` and `to`, clamped at both.
    pub fn segment(&self, from: f64, to: f64) -> Option<Self> {
        let (a, b) = self.domain();
        if !(from < to && from >= a - 1e-12 && to <= b + 1e-12) {
            return None;
        }
        let (from, to) = (from.max(a), to.min(b));
        let curve = to_nlib_curve(self)?;
        if from == a && to == b {
            return from_nlib_curve(&curve);
        }
        from_nlib_curve(&curve.extract_seg(from, to).ok()?)
    }

    /// This curve with every knot removed whose removal keeps every point
    /// within `tolerance` of where it was.
    pub fn knots_removed_within(&self, tolerance: f64) -> Option<Self> {
        if !(tolerance.is_finite() && tolerance >= 0.0) {
            return None;
        }
        from_nlib_curve(&to_nlib_curve(self)?.remove_knots(tolerance).ok()?)
    }

    /// This curve continued past an end by `distance` of arc length,
    /// curvature-continuous at the join: the end span reflected in its end
    /// tangent plane. The original part keeps its shape and parameters; the
    /// length is met to the arc-length stations' accuracy (`1e-10` of the
    /// control polygon's length).
    pub fn extended(&self, at_end: bool, distance: f64) -> Option<Self> {
        use super::ArcLengthCurve3;
        if !(distance.is_finite() && distance > 0.0) {
            return None;
        }
        let curve = to_nlib_curve(self)?;
        let base = ArcLengthCurve3::from_nurbs(self.clone())?.length();
        let target = base + distance;
        let end = if at_end { CurveEnd::End } else { CurveEnd::Start };
        // The routine's length is approximate: extend a little past the
        // target, then cut back to it along the arc.
        let mut over = 1.05;
        for _ in 0..4 {
            let longer = from_nlib_curve(
                &curve
                    .extend_by_dist(distance * over, ToleranceKind::Absolute, end, Continuity::G2)
                    .ok()?,
            )?;
            let stations = ArcLengthCurve3::from_nurbs(longer.clone())?;
            let length = stations.length();
            if length >= target {
                let (a, b) = longer.domain();
                let along = if at_end { target } else { length - target };
                let cut = a + (b - a) * stations.parameter_at_distance(along);
                return if at_end {
                    longer.segment(a, cut)
                } else {
                    longer.segment(cut, b)
                };
            }
            over *= 1.5;
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::super::{ArcLengthCurve3, Vec3};
    use super::*;

    fn wave(count: usize) -> Vec<[f64; 3]> {
        (0..count)
            .map(|i| {
                let x = i as f64 * 0.5;
                [x, x.sin() * 2.0, 0.1 * x * x]
            })
            .collect()
    }

    fn length(curve: &NurbsCurve3) -> f64 {
        let (a, b) = curve.domain();
        let steps = 20_000;
        (1..=steps)
            .map(|i| {
                let s = a + (b - a) * (i - 1) as f64 / steps as f64;
                let t = a + (b - a) * i as f64 / steps as f64;
                Vec3::from(curve.point_at_knot(s)).distance(Vec3::from(curve.point_at_knot(t)))
            })
            .sum()
    }

    /// A tolerance fit keeps every fit point within the tolerance and needs
    /// fewer control points than the interpolant; zero interpolates.
    #[test]
    fn a_tolerance_fit_passes_within_the_tolerance() {
        let points = wave(41);
        let exact =
            NurbsCurve3::fit_within(&points, None, None, Parameterization::Chord, 0.0).unwrap();
        let fitted =
            NurbsCurve3::fit_within(&points, None, None, Parameterization::Chord, 0.01).unwrap();
        assert!(fitted.control_points().len() < exact.control_points().len() / 2, "{}", fitted.control_points().len());
        for point in &points {
            let at = fitted.point_at_knot(fitted.parameter_at(*point));
            let gap = Vec3::from(at).distance(Vec3::from(*point));
            assert!(gap <= 0.01 * (1.0 + 1e-6), "{gap}");
            let at = exact.point_at_knot(exact.parameter_at(*point));
            assert!(Vec3::from(at).distance(Vec3::from(*point)) < 1e-9);
        }
    }

    /// A joined spline, one part a chord length wide in the parameter and the
    /// other one wide, is measured and extended like its parts.
    #[test]
    fn a_joined_spline_is_measured_and_extended() {
        let points = [
            [0.0, 0.0, 0.0],
            [800.0, 600.0, 10.0],
            [1_700.0, 1_350.0, 20.0],
            [3_300.0, 1_350.0, 5.0],
            [4_200.0, 600.0, 0.0],
            [5_000.0, 0.0, 0.0],
            [5_500.0, -300.0, 50.0],
            [5_600.0, -900.0, 80.0],
            [5_000.0, -1_200.0, 0.0],
        ];
        let spline = |points: &[[f64; 3]], knots: &[f64]| {
            NurbsCurve3::new_strict(3, points.to_vec(), knots.to_vec(), vec![1.0; points.len()])
                .unwrap()
        };
        let measured = |curve: &NurbsCurve3| {
            ArcLengthCurve3::from_nurbs(curve.clone()).map(|curve| curve.length())
        };
        let long = [
            0.0, 0.0, 0.0, 0.0, 1_771.0, 3_543.0, 5_314.0, 5_314.0, 5_314.0, 5_314.0,
        ];
        let whole = spline(&points, &[&long[..9], &[5_315.0; 4]].concat());
        let parts = [
            spline(&points[..6], &long),
            spline(&points[5..], &[[0.0; 4], [1.0; 4]].concat()),
        ];
        let expected = parts.iter().map(length).sum::<f64>();

        let before = measured(&whole).expect("a length");
        assert!((before - expected).abs() < 1e-3, "{before} vs {expected}");
        for at_end in [true, false] {
            let longer = whole.extended(at_end, 100.0).expect("a longer spline");
            let grown = measured(&longer).expect("a length") - before;
            assert!((grown - 100.0).abs() < 1e-6, "{at_end} {grown}");
        }
    }

    /// An extension keeps the original part and adds the asked length.
    #[test]
    fn an_extension_adds_the_length_and_keeps_the_curve() {
        let curve = NurbsCurve3::interpolate_fit(&wave(9), None, None, Parameterization::Chord)
            .unwrap();
        let before = length(&curve);
        for at_end in [true, false] {
            let longer = curve.extended(at_end, 1.5).unwrap();
            let grown = length(&longer) - before;
            assert!((grown - 1.5).abs() < 1e-6, "{at_end} {grown}");
            let (a, b) = curve.domain();
            for k in 0..=10 {
                let t = a + (b - a) * k as f64 / 10.0;
                let gap = Vec3::from(curve.point_at_knot(t)).distance(Vec3::from(longer.point_at_knot(t)));
                assert!(gap < 1e-9, "{gap}");
            }
        }
    }
}
