//! Point functions keep 2D points 2D and meet 3D lines in space, as in the reference.

use lisp_core::{create_default_env, eval_str};

fn run_all(cases: &[(&str, &str)]) {
    let mut env = create_default_env();
    for (code, want) in cases {
        let got = match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        assert_eq!(got, *want, "{code}");
    }
}

#[test]
fn distance_and_polar_follow_the_point_dimension() {
    run_all(&[
        ("(distance '(0 0) '(3 4 5))", "5.0"),
        ("(distance '(0 0 1) '(3 4))", "5.0"),
        ("(distance '(0 0 0) '(3 4 12))", "13.0"),
        ("(polar '(1 1) 0.0 1.0)", "(2.0 1.0)"),
        ("(polar '(1 1 5) 0.0 1.0)", "(2.0 1.0 5.0)"),
    ]);
}

#[test]
fn inters_is_2d_unless_all_four_points_are_3d() {
    run_all(&[
        ("(inters '(0 0) '(10 10) '(0 10) '(10 0))", "(5.0 5.0)"),
        ("(inters '(0 0 0) '(10 10 0) '(0 10) '(10 0))", "(5.0 5.0)"),
        ("(inters '(0 0 5) '(10 0 5) '(5 -5) '(5 5))", "(5.0 0.0)"),
        ("(inters '(0 0) '(1 1) '(0 5) '(1 4) nil)", "(2.5 2.5)"),
        ("(inters '(0 0) '(1 1) '(0 5) '(1 4))", "nil"),
        ("(inters '(0 0 0) '(10 10 0) '(0 10 0) '(10 0 0))", "(5.0 5.0 0.0)"),
        // Skew lines do not meet.
        ("(inters '(0 0 0) '(10 10 0) '(0 10 5) '(10 0 5))", "nil"),
        ("(inters '(0 0 0) '(10 10 10) '(0 10 0) '(10 0 10))", "(5.0 5.0 5.0)"),
        ("(inters '(0 0 0) '(1 1 1) '(0 5 0) '(1 4 0) nil)", "nil"),
        ("(inters '(0 0 0) '(1 0 0) '(5 1 2) '(5 2 4) nil)", "(5.0 0.0 0.0)"),
        ("(inters '(0 0 0) '(1 0 0) '(5 1 2) '(5 2 4))", "nil"),
        ("(inters '(0 0 0) '(1 1 0) '(0 1 0) '(1 2 0) nil)", "nil"),
    ]);
}
