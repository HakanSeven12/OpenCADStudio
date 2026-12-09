//! ELLIPSE in `entget` / `entmake` / `entmod`.
//!
//! Group 10 is the centre, 11 the end of the major axis (from the centre), 40 the
//! ratio of the minor axis to the major one, 41 and 42 the start and end
//! parameters, 210 the normal. As in the reference, `entmake` wants both subclass
//! markers and groups 10, 11 and 40; it refuses a ratio outside (0, 1], a major
//! axis of no length or not square to the normal, and equal parameters. An end
//! parameter below the start one gets a turn added; a sweep of more than a turn
//! becomes a full ellipse.

use super::dxf_to_f64;
use lisp_cad::bridge::DxfValue;
use ocs_plugin_api::host::codec::entities::Ellipse;
use ocs_plugin_api::host::codec::types::Vector3;
use std::f64::consts::TAU;

fn point(elist: &[(i16, DxfValue)], code: i16) -> Option<Vector3> {
    elist.iter().find_map(|(c, v)| match v {
        DxfValue::Point(p) if *c == code => Some(Vector3::new(p[0], p[1], p[2])),
        _ => None,
    })
}

fn real(elist: &[(i16, DxfValue)], code: i16) -> Option<f64> {
    elist.iter().find(|(c, _)| *c == code).and_then(|(_, v)| dxf_to_f64(v))
}

fn has_marker(elist: &[(i16, DxfValue)], name: &str) -> bool {
    elist
        .iter()
        .any(|(c, v)| *c == 100 && matches!(v, DxfValue::Str(s) if s.eq_ignore_ascii_case(name)))
}

pub(super) fn from_elist(elist: &[(i16, DxfValue)]) -> Result<Ellipse, String> {
    if !has_marker(elist, "AcDbEntity") || !has_marker(elist, "AcDbEllipse") {
        return Err("ELLIPSE needs the subclass markers AcDbEntity and AcDbEllipse".into());
    }
    if point(elist, 10).is_none() || point(elist, 11).is_none() || real(elist, 40).is_none() {
        return Err("ELLIPSE needs groups 10, 11 and 40".into());
    }
    let mut e = Ellipse::new();
    e.start_parameter = 0.0;
    e.end_parameter = TAU;
    e.normal = Vector3::new(0.0, 0.0, 1.0);
    update(&mut e, elist)?;
    Ok(e)
}

/// Takes the groups of an `entmod` list into `e`; a list that makes no valid
/// ellipse changes nothing.
pub(super) fn apply(e: &mut Ellipse, elist: &[(i16, DxfValue)]) {
    let mut changed = e.clone();
    if update(&mut changed, elist).is_ok() {
        *e = changed;
    }
}

fn update(e: &mut Ellipse, elist: &[(i16, DxfValue)]) -> Result<(), String> {
    if let Some(p) = point(elist, 10) {
        e.center = p;
    }
    if let Some(p) = point(elist, 11) {
        e.major_axis = p;
    }
    if let Some(p) = point(elist, 210) {
        e.normal = p;
    }
    if let Some(r) = real(elist, 40) {
        e.minor_axis_ratio = r;
    }
    if let Some(t) = real(elist, 41) {
        e.start_parameter = t;
    }
    if let Some(t) = real(elist, 42) {
        e.end_parameter = t;
    }
    for v in [
        e.center.x,
        e.center.y,
        e.center.z,
        e.major_axis.x,
        e.major_axis.y,
        e.major_axis.z,
        e.normal.x,
        e.normal.y,
        e.normal.z,
        e.minor_axis_ratio,
        e.start_parameter,
        e.end_parameter,
    ] {
        if !v.is_finite() {
            return Err("ELLIPSE contains non-finite geometry or parameters".into());
        }
    }
    if !(e.minor_axis_ratio > 0.0 && e.minor_axis_ratio <= 1.0 + 1e-12) {
        return Err(format!("ELLIPSE ratio {} is not in (0, 1]", e.minor_axis_ratio));
    }
    let m = e.major_axis;
    let n = e.normal;
    let (ml, nl) = ((m.x * m.x + m.y * m.y + m.z * m.z).sqrt(), (n.x * n.x + n.y * n.y + n.z * n.z).sqrt());
    if ml < 1e-12 || nl < 1e-12 {
        return Err("ELLIPSE major axis or normal has no length".into());
    }
    if ((m.x * n.x + m.y * n.y + m.z * n.z) / (ml * nl)).abs() > 1e-9 {
        return Err("ELLIPSE major axis is not square to its normal".into());
    }
    let start = e.start_parameter;
    let mut end = e.end_parameter;
    if (end - start).abs() < 1e-12 {
        return Err("ELLIPSE start and end parameters are equal".into());
    }
    if end < start {
        let rem = (end - start).rem_euclid(TAU);
        end = if rem < 1e-12 { start + TAU } else { start + rem };
    }
    if end - start > TAU {
        end = start + TAU;
    }
    if (end - start).abs() < 1e-12 {
        return Err("ELLIPSE start and end parameters are equal".into());
    }
    e.end_parameter = end;
    Ok(())
}

pub(super) fn push_groups(e: &Ellipse, list: &mut Vec<(i16, DxfValue)>) {
    let point = |p: &Vector3| DxfValue::Point([p.x, p.y, p.z]);
    list.push((10, point(&e.center)));
    list.push((11, point(&e.major_axis)));
    list.push((210, point(&e.normal)));
    list.push((40, DxfValue::Real(e.minor_axis_ratio)));
    list.push((41, DxfValue::Real(e.start_parameter)));
    list.push((42, DxfValue::Real(e.end_parameter)));
}

#[cfg(test)]
mod tests {
    const HELPERS: &str = r#"
      (defun show (k v) (princ (strcat k "=" (vl-prin1-to-string v))) (terpri))
      (defun body (e) (cdr (member '(100 . "AcDbEllipse") (entget e))))
      (defun try-make (l / r) (setq r (vl-catch-all-apply 'entmake (list l))) (if (and r (not (vl-catch-all-error-p r))) "made" "refused"))
      (defun make (l) (try-make (append '((0 . "ELLIPSE") (100 . "AcDbEntity") (100 . "AcDbEllipse")) l)))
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
    fn made_read_back_and_measured() {
        let out = run(r#"
          (show "MADE" (make '((10 10.0 20.0 0.0) (11 10.0 0.0 0.0) (40 . 0.5))))
          (setq el (entlast))
          (show "BODY" (body el))
          (show "AREA" (rtos (vlax-curve-getArea el) 2 4))
          (show "LEN" (rtos (vlax-curve-getDistAtParam el (vlax-curve-getEndParam el)) 2 4))
          (show "PERIODIC" (vlax-curve-isPeriodic el))
          (show "WRAP" (mapcar '(lambda (x) (rtos x 2 3)) (vlax-curve-getPointAtParam el 7.0)))
          (make '((10 0.0 0.0 0.0) (11 0.0 8.0 0.0) (40 . 0.25) (41 . 0.5) (42 . 2.0)))
          (setq ea (entlast))
          (show "START" (mapcar '(lambda (x) (rtos x 2 4)) (vlax-curve-getStartPoint ea)))
          (show "D1" (mapcar '(lambda (x) (rtos x 2 4)) (vlax-curve-getFirstDeriv ea 1.0)))
          (show "DIST" (rtos (vlax-curve-getDistAtParam ea 1.5) 2 4))
          (show "PAD" (rtos (vlax-curve-getParamAtDist ea 3.0) 2 4))
          (show "SEG" (rtos (vlax-curve-getArea ea) 2 4))
          (show "CLOSED" (vlax-curve-isClosed ea))
        "#);
        check(
            &out,
            &[
                "MADE=\"made\"",
                "BODY=((10 10.0 20.0 0.0) (11 10.0 0.0 0.0) (210 0.0 0.0 1.0) (40 . 0.5) (41 . 0.0) (42 . 6.28319))",
                "AREA=\"157.0796\"",
                "LEN=\"48.4422\"",
                "PERIODIC=T",
                "WRAP=(\"17.539\" \"23.285\" \"0\")",
                "START=(\"-0.9589\" \"7.0207\" \"0\")",
                "D1=(\"-1.0806\" \"-6.7318\" \"0\")",
                "DIST=\"6.5739\"",
                "PAD=\"1.0289\"",
                "SEG=\"4.02\"",
                "CLOSED=nil",
            ],
        );
    }

    #[test]
    fn lists_the_reference_refuses() {
        let out = run(r#"
          (show "RATIO" (list (make '((10 0.0 0.0 0.0) (11 10.0 0.0 0.0) (40 . 1.5))) (make '((10 0.0 0.0 0.0) (11 10.0 0.0 0.0) (40 . 0.0))) (make '((10 0.0 0.0 0.0) (11 10.0 0.0 0.0) (40 . 1.0)))))
          (show "MISSING" (list (make '((10 0.0 0.0 0.0) (11 10.0 0.0 0.0))) (make '((10 0.0 0.0 0.0) (40 . 0.5))) (make '((11 10.0 0.0 0.0) (40 . 0.5)))))
          (show "AXIS" (list (make '((10 0.0 0.0 0.0) (11 0.0 0.0 0.0) (40 . 0.5))) (make '((10 0.0 0.0 0.0) (11 10.0 0.0 5.0) (40 . 0.5)))))
          (show "SAME" (make '((10 0.0 0.0 0.0) (11 10.0 0.0 0.0) (40 . 0.5) (41 . 1.0) (42 . 1.0))))
          (show "NOMARK" (try-make '((0 . "ELLIPSE") (100 . "AcDbEllipse") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0) (40 . 0.5))))
          (make '((10 3.0 0.0 0.0) (11 10.0 0.0 0.0) (40 . 0.5) (41 . 5.0) (42 . 1.0)))
          (show "TURN" (mapcar '(lambda (c) (rtos (cdr (assoc c (entget (entlast)))) 2 5)) '(41 42)))
          (make '((10 4.0 0.0 0.0) (11 10.0 0.0 0.0) (40 . 0.5) (41 . -1.0) (42 . 8.0)))
          (show "FULL" (mapcar '(lambda (c) (rtos (cdr (assoc c (entget (entlast)))) 2 5)) '(41 42)))
          (setq e (entlast))
          (entmod (subst '(40 . 2.0) (assoc 40 (entget e)) (entget e)))
          (show "BADMOD" (cdr (assoc 40 (entget e))))
          (entmod (subst '(11 3.0 4.0 0.0) (assoc 11 (entget e)) (entget e)))
          (show "MOD" (cdr (assoc 11 (entget e))))
          (show "TYPE" (sslength (ssget "_X" '((100 . "AcDbEllipse")))))
        "#);
        check(
            &out,
            &[
                "RATIO=(\"refused\" \"refused\" \"made\")",
                "MISSING=(\"refused\" \"refused\" \"refused\")",
                "AXIS=(\"refused\" \"refused\")",
                "SAME=\"refused\"",
                "NOMARK=\"refused\"",
                "TURN=(\"5\" \"7.28319\")",
                "FULL=(\"-1\" \"5.28319\")",
                "BADMOD=0.5",
                "MOD=(3.0 4.0 0.0)",
                "TYPE=3",
            ],
        );
    }

    #[test]
    fn extreme_wrap_and_nan_parameters_do_not_hang() {
        use super::{DxfValue, Ellipse};
        let out = run(r#"
          (show "WRAP_HUGE" (make '((10 0.0 0.0 0.0) (11 10.0 0.0 0.0) (40 . 0.5) (41 . 1e18) (42 . 0.0))))
        "#);
        check(&out, &["WRAP_HUGE=\"refused\""]);

        let mut e = Ellipse::new();
        let base = [
            (10, DxfValue::Point([0.0, 0.0, 0.0])),
            (11, DxfValue::Point([10.0, 0.0, 0.0])),
            (210, DxfValue::Point([0.0, 0.0, 1.0])),
            (40, DxfValue::Real(0.5)),
            (41, DxfValue::Real(0.0)),
            (42, DxfValue::Real(1.0)),
        ];
        assert!(super::update(&mut e, &base).is_ok());

        for bad in [
            (41, DxfValue::Real(f64::NAN)),
            (42, DxfValue::Real(f64::INFINITY)),
            (40, DxfValue::Real(f64::NAN)),
            (10, DxfValue::Point([f64::NAN, 0.0, 0.0])),
            (11, DxfValue::Point([10.0, f64::INFINITY, 0.0])),
        ] {
            let mut copy = Ellipse::new();
            let mut list = base.to_vec();
            for pair in &mut list {
                if pair.0 == bad.0 {
                    *pair = bad.clone();
                }
            }
            assert!(super::update(&mut copy, &list).is_err(), "expected err for {bad:?}");
        }
    }
}
