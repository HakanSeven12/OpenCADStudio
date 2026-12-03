//! SPLINE in `entget` / `entmake` / `entmod`.
//!
//! A spline is given by its control points (10) with knots (40), or by its fit
//! points (11). Groups 72, 73 and 74 are counted here, never trusted, and the
//! closed, planar and linear bits of 70 come from the geometry.

use super::{dxf_to_f64, dxf_to_i64};
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::Spline;
use ocs_plugin_api::host::codec::types::Vector3;

const CLOSED: i64 = 1;
const PERIODIC: i64 = 2;
const RATIONAL: i64 = 4;
const PLANAR: i64 = 8;
const LINEAR: i64 = 16;
const FIT_METHOD: i64 = 1024;

const KNOT_TOLERANCE: f64 = 1e-9;
const CONTROL_TOLERANCE: f64 = 1e-10;
const FIT_TOLERANCE: f64 = 2.54e-8;

fn points(elist: &[(i16, DxfValue)], code: i16) -> Vec<Vector3> {
    elist
        .iter()
        .filter_map(|(c, v)| match v {
            DxfValue::Point(p) if *c == code => Some(Vector3::new(p[0], p[1], p[2])),
            _ => None,
        })
        .collect()
}

fn reals(elist: &[(i16, DxfValue)], code: i16) -> Vec<f64> {
    elist
        .iter()
        .filter(|(c, _)| *c == code)
        .filter_map(|(_, v)| dxf_to_f64(v))
        .collect()
}

fn same(a: Vector3, b: Vector3) -> bool {
    (a - b).length_squared() < 1e-16
}

/// Whether every point lies on one line.
fn is_linear(points: &[Vector3]) -> bool {
    let Some(&first) = points.first() else {
        return false;
    };
    let Some(&far) = points.iter().find(|p| !same(**p, first)) else {
        return false;
    };
    let along = far - first;
    points
        .iter()
        .all(|p| along.cross(&(*p - first)).length_squared() <= 1e-16 * along.length_squared())
}

/// Sets the flags that follow from the points.
fn set_geometry_flags(sp: &mut Spline) {
    let points = if sp.control_points.is_empty() {
        &sp.fit_points
    } else {
        &sp.control_points
    };
    let closed = points.len() > 2 && same(points[0], points[points.len() - 1]);
    let linear = is_linear(points);
    sp.flags.closed = closed;
    sp.flags.linear = linear;
    // Without a normal the plane is looked for in the points.
    let normal = std::mem::replace(&mut sp.normal, Vector3::ZERO);
    sp.flags.planar = sp.is_planar();
    sp.normal = normal;
}

/// Builds a spline from an `entmake` list.
pub(super) fn from_elist(elist: &[(i16, DxfValue)]) -> Result<Spline, String> {
    if !elist.iter().any(|(c, _)| *c == 71) {
        return Err("SPLINE needs its degree (group 71)".into());
    }
    let mut sp = Spline::new();
    sp.knot_tolerance = KNOT_TOLERANCE;
    sp.control_tolerance = CONTROL_TOLERANCE;
    sp.fit_tolerance = FIT_TOLERANCE;
    update(&mut sp, elist)?;
    Ok(sp)
}

/// Takes the groups of an `entmod` list into `sp`. Groups the list does not
/// have keep their value; a list that makes no valid spline changes nothing.
pub(super) fn apply(sp: &mut Spline, elist: &[(i16, DxfValue)]) {
    let geometry = [10, 11, 12, 13, 40, 41, 42, 43, 44, 70, 71, 210];
    if !elist.iter().any(|(c, _)| geometry.contains(c)) {
        return;
    }
    let mut changed = sp.clone();
    if update(&mut changed, elist).is_ok() {
        *sp = changed;
    }
}

fn update(sp: &mut Spline, elist: &[(i16, DxfValue)]) -> Result<(), String> {
    let last = |code: i16| elist.iter().rev().find(|(c, _)| *c == code).map(|(_, v)| v);
    let real = |code: i16| last(code).and_then(dxf_to_f64);

    if let Some(degree) = last(71).and_then(dxf_to_i64) {
        if !(1..=25).contains(&degree) {
            return Err(format!("SPLINE degree {degree} is not possible"));
        }
        sp.degree = degree as i32;
    }
    if let Some(normal) = points(elist, 210)
        .last()
        .filter(|n| n.length_squared() > 0.0)
    {
        sp.normal = *normal;
    }
    if let Some(tolerance) = real(42) {
        sp.knot_tolerance = tolerance;
    }
    if let Some(tolerance) = real(43) {
        sp.control_tolerance = tolerance;
    }
    if let Some(tolerance) = real(44) {
        sp.fit_tolerance = tolerance;
    }

    let fit = points(elist, 11);
    if !fit.is_empty() || !sp.fit_points.is_empty() {
        return update_fit_points(sp, elist, fit);
    }

    let (control, knots, weights) = (points(elist, 10), reals(elist, 40), reals(elist, 41));
    if !control.is_empty() {
        sp.control_points = control;
    }
    if !knots.is_empty() {
        sp.knots = knots;
    }
    let count = sp.control_points.len();
    if count <= sp.degree as usize {
        return Err(format!(
            "SPLINE of degree {} needs more than {count} control points",
            sp.degree
        ));
    }
    let wanted = count + sp.degree as usize + 1;
    if sp.knots.len() != wanted {
        return Err(format!(
            "SPLINE needs {wanted} knots (group 40), not {}",
            sp.knots.len()
        ));
    }
    if sp.knots.windows(2).any(|k| k[1] < k[0]) {
        return Err("SPLINE knots (group 40) must not decrease".into());
    }
    if let Some(flags) = last(70).and_then(dxf_to_i64) {
        sp.flags.rational = flags & RATIONAL != 0;
        sp.flags.periodic = flags & PERIODIC != 0;
    }
    if !sp.flags.rational {
        sp.weights.clear();
    } else if !weights.is_empty() {
        sp.weights = weights;
    }
    if sp.flags.rational && sp.weights.len() != count {
        return Err("a rational SPLINE needs one weight (group 41) for each control point".into());
    }
    set_geometry_flags(sp);
    Ok(())
}

/// The fit points decide over control points in the same list: the curve is
/// computed from them again when they or the end tangents change.
fn update_fit_points(
    sp: &mut Spline,
    elist: &[(i16, DxfValue)],
    fit: Vec<Vector3>,
) -> Result<(), String> {
    let fit = if fit.is_empty() {
        sp.fit_points.clone()
    } else {
        fit
    };
    if fit.len() < 2 {
        return Err("SPLINE needs at least two fit points (group 11)".into());
    }
    let tangent = |code: i16, old: Vector3| points(elist, code).last().copied().unwrap_or(old);
    let (begin, end) = (tangent(12, sp.begin_tangent), tangent(13, sp.end_tangent));
    let unchanged = fit.len() == sp.fit_points.len()
        && fit.iter().zip(&sp.fit_points).all(|(a, b)| same(*a, *b))
        && same(begin, sp.begin_tangent)
        && same(end, sp.end_tangent);
    if unchanged {
        return Ok(());
    }
    sp.fit_points = fit;
    sp.begin_tangent = begin;
    sp.end_tangent = end;
    sp.control_points.clear();
    sp.knots.clear();
    sp.weights.clear();
    sp.flags.rational = false;
    sp.flags.periodic = false;
    set_geometry_flags(sp);
    Ok(())
}

fn flags(sp: &Spline) -> i64 {
    let mut flags = 0;
    for (on, bit) in [
        (sp.flags.closed, CLOSED),
        (sp.flags.periodic, PERIODIC),
        (sp.flags.rational, RATIONAL),
        // A spline read from a DWG has no planar bit, it follows from the points.
        (
            sp.flags.planar || (sp.dwg_scenario.is_some() && sp.is_planar()),
            PLANAR,
        ),
        (sp.flags.linear, LINEAR),
    ] {
        if on {
            flags |= bit;
        }
    }
    let by_fit_points = match sp.dwg_scenario {
        Some(2) => true,
        Some(1) => false,
        _ => sp.dwg_flags1 & 1 != 0 || (!sp.fit_points.is_empty() && sp.control_points.is_empty()),
    };
    if by_fit_points {
        flags |= FIT_METHOD
            | match sp.knot_parameterization {
                1 => 64,
                2 => 128,
                15 => 256,
                _ => 32,
            };
    }
    flags
}

/// The groups of a spline after its layer and colour. A spline made from fit
/// points has no knots and control points to list until the drawing stores them.
pub(super) fn push_groups(sp: &Spline, list: &mut Vec<(i16, DxfValue)>) {
    let point = |p: &Vector3| DxfValue::Point([p.x, p.y, p.z]);
    list.push((210, point(&sp.normal)));
    list.push((70, DxfValue::Int(flags(sp))));
    list.push((71, DxfValue::Int(sp.degree as i64)));
    list.push((72, DxfValue::Int(sp.knots.len() as i64)));
    list.push((73, DxfValue::Int(sp.control_points.len() as i64)));
    list.push((74, DxfValue::Int(sp.fit_points.len() as i64)));
    list.push((42, DxfValue::Real(sp.knot_tolerance)));
    list.push((43, DxfValue::Real(sp.control_tolerance)));
    if !sp.fit_points.is_empty() {
        list.push((44, DxfValue::Real(sp.fit_tolerance)));
        for (code, tangent) in [(12, &sp.begin_tangent), (13, &sp.end_tangent)] {
            if tangent.length_squared() > 0.0 {
                list.push((code, point(tangent)));
            }
        }
    }
    list.extend(sp.knots.iter().map(|k| (40, DxfValue::Real(*k))));
    for (i, p) in sp.control_points.iter().enumerate() {
        list.push((10, point(p)));
        if let Some(weight) = sp.weights.get(i).filter(|_| sp.flags.rational) {
            list.push((41, DxfValue::Real(*weight)));
        }
    }
    list.extend(sp.fit_points.iter().map(|p| (11, point(p))));
}

#[cfg(test)]
mod tests {
    const HELPERS: &str = r#"
      (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
      (defun all (c e) (mapcar 'cdr (vl-remove-if-not '(lambda (p) (= (car p) c)) (entget e))))
      (defun one (c e) (cdr (assoc c (entget e))))
      (defun make (l) (if (vl-catch-all-error-p (vl-catch-all-apply 'entmake (list l))) "refused" "made"))
      (setq knots '((40 . 0.0) (40 . 0.0) (40 . 0.0) (40 . 0.0) (40 . 1.0) (40 . 1.0) (40 . 1.0) (40 . 1.0))
            pts '((10 0.0 0.0 0.0) (10 1.0 2.0 0.0) (10 3.0 2.0 0.0) (10 4.0 0.0 0.0))
            head '((0 . "SPLINE") (100 . "AcDbEntity") (8 . "Curves") (100 . "AcDbSpline") (70 . 8) (71 . 3)))
    "#;

    fn run(code: &str) -> String {
        let mut host = crate::context::DebugHost::new(None);
        let code = format!("{HELPERS}{code}");
        let ok = super::super::eval_lisp_expr(&code, &mut host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        out
    }

    fn check(out: &str, wants: &[&str]) {
        for want in wants {
            assert!(out.contains(want), "missing {want}: {out}");
        }
    }

    #[test]
    fn made_from_control_points_and_read_back() {
        let out = run(r#"
          (show "MAKE" (make (append head '((72 . 8) (73 . 4)) knots pts)))
          (setq e (entlast))
          (show "CODES" (mapcar 'car (vl-remove-if '(lambda (p) (member (car p) '(-1 5 330 62))) (entget e))))
          (show "HEAD" (mapcar '(lambda (c) (one c e)) '(0 8 70 71 72 73 74)))
          (show "PTS" (all 10 e))
          (entmod (subst '(10 1.0 5.0 0.0) '(10 1.0 2.0 0.0) (entget e)))
          (show "MOVED" (all 10 e))
          (entmod (append (vl-remove '(40 . 1.0) (entget e)) '((40 . 1.0))))
          (show "BADKNOTS" (length (all 40 e)))
          (entmod (list (cons -1 e) '(8 . "Other")))
          (show "LAYER" (list (one 8 e) (length (all 10 e))))
        "#);
        check(
            &out,
            &[
                "MAKE=\"made\"",
                "CODES=(0 100 67 410 8 100 210 70 71 72 73 74 42 43 40 40 40 40 40 40 40 40 10 10 10 10)",
                "HEAD=(\"SPLINE\" \"Curves\" 8 3 8 4 0)",
                "PTS=((0.0 0.0 0.0) (1.0 2.0 0.0) (3.0 2.0 0.0) (4.0 0.0 0.0))",
                "MOVED=((0.0 0.0 0.0) (1.0 5.0 0.0) (3.0 2.0 0.0) (4.0 0.0 0.0))",
                "BADKNOTS=8",
                "LAYER=(\"Other\" 4)",
            ],
        );
    }

    /// 70 says what the points are, not what the list claims.
    #[test]
    fn flags_follow_the_points() {
        let out = run(r#"
          (setq bare '((0 . "SPLINE") (71 . 3)))
          (defun flag (l) (make l) (one 70 (entlast)))
          (show "CLAIMED" (flag (append bare '((70 . 1)) knots pts)))
          (show "CLOSED" (flag (append bare knots '((10 0.0 0.0) (10 1.0 2.0) (10 3.0 2.0) (10 0.0 0.0)))))
          (show "STRAIGHT" (flag (append bare knots '((10 0.0 0.0) (10 1.0 1.0) (10 2.0 2.0) (10 4.0 4.0)))))
          (show "SPACE" (flag (append bare '((70 . 8)) knots '((10 0.0 0.0 0.0) (10 1.0 2.0 1.0) (10 3.0 2.0 -4.0) (10 4.0 0.0 0.0)))))
          (setq w '((10 0.0 0.0) (41 . 1.0) (10 1.0 2.0) (41 . 2.0) (10 3.0 2.0) (41 . 2.0) (10 4.0 0.0) (41 . 1.0)))
          (show "RATIONAL" (list (flag (append bare '((70 . 4)) knots w)) (all 41 (entlast))))
          (show "NOBIT" (list (flag (append bare knots w)) (all 41 (entlast))))
        "#);
        check(
            &out,
            &[
                "CLAIMED=8",
                "CLOSED=9",
                "STRAIGHT=24",
                "SPACE=0",
                "RATIONAL=(12 (1.0 2.0 2.0 1.0))",
                "NOBIT=(8 nil)",
            ],
        );
    }

    #[test]
    fn made_from_fit_points() {
        let out = run(r#"
          (show "MAKE" (make (append head '((74 . 3) (12 1.0 0.0 0.0) (11 0.0 0.0 0.0) (11 2.0 3.0 0.0) (11 5.0 0.0 0.0)))))
          (setq e (entlast))
          (show "FIT" (list (one 70 e) (one 74 e) (equal (one 44 e) 2.54e-8 1e-12) (one 12 e) (one 13 e) (all 11 e)))
          (entmod (subst '(11 2.0 9.0 0.0) '(11 2.0 3.0 0.0) (entget e)))
          (show "MOVED" (all 11 e))
        "#);
        check(
            &out,
            &[
                "MAKE=\"made\"",
                "FIT=(1064 3 T (1.0 0.0 0.0) nil ((0.0 0.0 0.0) (2.0 3.0 0.0) (5.0 0.0 0.0)))",
                "MOVED=((0.0 0.0 0.0) (2.0 9.0 0.0) (5.0 0.0 0.0))",
            ],
        );
    }

    #[test]
    fn lists_that_are_no_spline_are_refused() {
        let out = run(r#"
          (show "NONE" (make head))
          (show "NOKNOTS" (make (append head pts)))
          (show "FEWKNOTS" (make (append head (cdr knots) pts)))
          (show "NODEGREE" (make (append '((0 . "SPLINE")) knots pts)))
          (show "NOWEIGHTS" (make (append '((0 . "SPLINE") (70 . 4) (71 . 3)) knots pts)))
          (show "ONEFIT" (make (append head '((11 0.0 0.0 0.0)))))
        "#);
        for key in [
            "NONE",
            "NOKNOTS",
            "FEWKNOTS",
            "NODEGREE",
            "NOWEIGHTS",
            "ONEFIT",
        ] {
            check(&out, &[&format!("{key}=\"refused\"")]);
        }
    }

    /// The end tangents are directions: they turn, but they do not move.
    #[test]
    fn activex_moves_the_points_and_not_the_tangents() {
        let out = run(r#"
          (make (append head '((12 1.0 0.0 0.0) (11 0.0 0.0 0.0) (11 2.0 3.0 0.0) (11 5.0 0.0 0.0))))
          (setq e (entlast) obj (vlax-ename->vla-object e))
          (vla-move obj (vlax-3d-point '(0.0 0.0 0.0)) (vlax-3d-point '(10.0 20.0 0.0)))
          (show "MOVED" (list (vla-get-objectname obj) (one 12 e) (all 11 e)))
        "#);
        check(&out, &["MOVED=(\"AcDbSpline\" (1.0 0.0 0.0) ((10.0 20.0 0.0) (12.0 23.0 0.0) (15.0 20.0 0.0)))"]);
    }
}
