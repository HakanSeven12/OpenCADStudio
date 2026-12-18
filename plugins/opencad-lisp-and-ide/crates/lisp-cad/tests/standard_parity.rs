use std::sync::{Arc, Mutex};

use lisp_cad::bridge::{CadBridge, DxfValue};
use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

#[test]
fn ssget_box_single_point_outline_and_ssadd_nil() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());

    // 1. BOX right-to-left acts as Crossing; left-to-right acts as Window.
    run(r#"(setq e1 (entmakex '((0 . "LINE") (10 100.0 100.0 0.0) (11 120.0 100.0 0.0))))"#).unwrap();
    assert_eq!(
        run(r#"(sslength (ssget "BOX" '(105.0 105.0 0.0) '(95.0 95.0 0.0)))"#).unwrap(),
        "1"
    );
    assert_eq!(
        run(r#"(ssget "BOX" '(95.0 95.0 0.0) '(105.0 105.0 0.0))"#).unwrap(),
        "nil"
    );

    // 2. Single-point pick uses outline distance, not loose bbox corner.
    run(r#"(setq e2 (entmakex '((0 . "LINE") (10 200.0 200.0 0.0) (11 220.0 220.0 0.0))))"#).unwrap();
    assert_eq!(run(r#"(ssget '(200.0 220.0 0.0))"#).unwrap(), "nil");
    assert_eq!(run(r#"(sslength (ssget '(210.0 210.0 0.0)))"#).unwrap(), "1");

    // 3. Colon-prefixed mode ":S" accepts point pick without dropping point argument.
    assert_eq!(run(r#"(sslength (ssget ":S" '(210.0 210.0 0.0)))"#).unwrap(), "1");

    // 4. (ssadd nil ss) and (ssadd ename nil) raise type errors.
    assert!(run(r#"(ssadd nil (ssadd))"#).is_err());
    assert!(run(r#"(ssadd e1 nil)"#).is_err());
    assert_eq!(run(r#"(sslength (ssadd e1 (ssadd)))"#).unwrap(), "1");
}

#[test]
fn vlax_invoke_unwraps_getboundingbox_out_symbols() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());

    run(r#"(setq ln (vlax-ename->vla-object (entmakex '((0 . "LINE") (10 10.0 20.0 0.0) (11 30.0 40.0 0.0)))))"#)
        .unwrap();
    run(r#"(vlax-invoke ln 'GetBoundingBox 'pmin 'pmax)"#).unwrap();

    assert_eq!(run("(listp pmin)").unwrap(), "T");
    assert_eq!(run("(listp pmax)").unwrap(), "T");
    assert_eq!(run("(car pmin)").unwrap(), "10.0");
    assert_eq!(run("(cadr pmax)").unwrap(), "40.0");
}

#[test]
fn vlax_curve_ocs_210_tilted_ellipse_area_isplanar_and_helix() {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());

    // 1. Tilted CIRCLE with normal (0 1 0) moves along Z at param pi/2.
    run(r#"(setq c (entmakex '((0 . "CIRCLE") (10 50.0 50.0 0.0) (40 . 10.0) (210 0.0 1.0 0.0))))"#).unwrap();
    run(r#"(setq p0 (vlax-curve-getPointAtParam c 0.0) p90 (vlax-curve-getPointAtParam c (/ pi 2.0)))"#).unwrap();
    assert_eq!(run("(< (abs (- (abs (- (caddr p90) (caddr p0))) 10.0)) 1e-3)").unwrap(), "T");

    // 2. Tilted 3D ELLIPSE in XZ plane has true planar area pi * 10 * 5 = ~157.08.
    run(r#"(setq el (entmakex '((0 . "ELLIPSE") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0) (210 0.0 1.0 0.0) (40 . 0.5) (41 . 0.0) (42 . 6.283185307179586))))"#)
        .unwrap();
    assert_eq!(run("(< (abs (- (vlax-curve-getArea el) (* pi 50.0))) 1.0)").unwrap(), "T");

    // 3. Non-planar 3D POLYLINE returns nil from vlax-curve-isPlanar.
    run(r#"(setq pl (entmakex '((0 . "POLYLINE") (10 0.0 0.0 0.0) (10 10.0 0.0 0.0) (10 10.0 10.0 0.0) (10 0.0 10.0 10.0))))"#)
        .unwrap();
    assert_eq!(run("(vlax-curve-isPlanar pl)").unwrap(), "nil");

    // 4. HELIX curve extraction returns non-zero length and non-planar status.
    run(r#"(setq hx (entmakex '((0 . "HELIX") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0) (12 0.0 0.0 1.0) (40 . 5.0) (41 . 2.0) (42 . 10.0) (290 . 1))))"#)
        .unwrap();
    assert_eq!(run("(vlax-curve-isPlanar hx)").unwrap(), "nil");
    assert_eq!(run("(> (vlax-curve-getDistAtParam hx (vlax-curve-getEndParam hx)) 60.0)").unwrap(), "T");
}

#[test]
fn trans_dcs_respects_viewdir_target_and_viewtwist() {
    let bridge = Arc::new(Mutex::new(MockCadBridge::new()));
    {
        let mut b = bridge.lock().unwrap();
        b.set_var("TARGET", DxfValue::Point([10.0, 20.0, 0.0])).unwrap();
        b.set_var("VIEWDIR", DxfValue::Point([0.0, 0.0, 1.0])).unwrap();
        b.set_var("VIEWTWIST", DxfValue::Real(std::f64::consts::FRAC_PI_2)).unwrap();
    }
    let mut env = create_cad_env(bridge);
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());

    // WCS (10, 30, 0) is +10 along WCS Y from TARGET (10, 20, 0).
    // With VIEWTWIST = +pi/2, DCS X aligns with WCS Y, so DCS coords are (10, 0, 0).
    run("(setq d (trans '(10.0 30.0 0.0) 0 2))").unwrap();
    assert_eq!(run("(< (abs (- (car d) 10.0)) 1e-6)").unwrap(), "T");
    assert_eq!(run("(< (abs (cadr d)) 1e-6)").unwrap(), "T");
}

#[test]
fn osnap_non_curves_line_circle_int_and_aperture() {
    let bridge = Arc::new(Mutex::new(MockCadBridge::new()));
    let mut env = create_cad_env(bridge.clone());
    let mut run = |code: &str| eval_str(code, &mut env).map(|v| v.to_string());

    // 1. NON returns query point unchanged.
    assert_eq!(run(r#"(osnap '(12.0 34.0 0.0) "NON")"#).unwrap(), "(12.0 34.0 0.0)");

    // 2. ELLIPSE CEN and RAY END.
    run(r#"(entmakex '((0 . "ELLIPSE") (10 100.0 100.0 0.0) (11 5.0 0.0 0.0) (40 . 0.5) (41 . 0.0) (42 . 6.283185307179586)))"#)
        .unwrap();
    run(r#"(entmakex '((0 . "RAY") (10 200.0 200.0 0.0) (11 1.0 0.0 0.0)))"#).unwrap();
    assert_eq!(run(r#"(osnap '(100.2 100.2 0.0) "CEN")"#).unwrap(), "(100.0 100.0 0.0)");
    assert_eq!(run(r#"(osnap '(200.2 200.2 0.0) "END")"#).unwrap(), "(200.0 200.0 0.0)");

    // 3. LINE-CIRCLE INT.
    run(r#"(entmakex '((0 . "CIRCLE") (10 300.0 300.0 0.0) (40 . 5.0)))"#).unwrap();
    run(r#"(entmakex '((0 . "LINE") (10 290.0 300.0 0.0) (11 310.0 300.0 0.0)))"#).unwrap();
    assert_eq!(run(r#"(osnap '(305.2 300.2 0.0) "INT")"#).unwrap(), "(305.0 300.0 0.0)");

    // 4. APERTURE cutoff when VIEWSIZE & SCREENSIZE are set.
    {
        let mut b = bridge.lock().unwrap();
        b.set_var("APERTURE", DxfValue::Int(10)).unwrap();
        b.set_var("VIEWSIZE", DxfValue::Real(100.0)).unwrap();
        b.set_var("SCREENSIZE", DxfValue::Point([1000.0, 1000.0, 0.0])).unwrap();
        // max_dist = 10 * (100 / 1000) = 1.0 world units
    }
    assert_eq!(run(r#"(osnap '(205.0 205.0 0.0) "END")"#).unwrap(), "nil");
    assert_eq!(run(r#"(osnap '(200.2 200.2 0.0) "END")"#).unwrap(), "(200.0 200.0 0.0)");
}
