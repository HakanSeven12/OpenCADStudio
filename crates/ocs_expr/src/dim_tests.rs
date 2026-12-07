use super::*;
use crate::{parse_expr, Expr, ExprKind, ParseOptions, UnitTable};
use std::f64::consts::PI;
use std::ops::Range;

struct TestEnv {
    plain_length_mm: f64,
    inch_mark_mm: f64,
}

// Plain length unit: the metre.
impl Default for TestEnv {
    fn default() -> Self {
        Self {
            plain_length_mm: 1000.0,
            inch_mark_mm: 25.4,
        }
    }
}

impl DimEnv for TestEnv {
    type Error = DimError;
    fn plain_length_mm(&self) -> f64 {
        self.plain_length_mm
    }
    fn inch_mark_mm(&self) -> f64 {
        self.inch_mark_mm
    }
    fn plain_angle_rad(&self) -> f64 {
        PI / 180.0
    }
    fn resolve_ident(&mut self, name: &str, span: Range<usize>) -> Result<Dimensioned, DimError> {
        match name {
            "pi" => Ok(Dimensioned {
                value: PI,
                dim: Dim::Plain,
            }),
            "ang45" => Ok(Dimensioned {
                value: 45f64.to_radians(),
                dim: Dim::Angle,
            }),
            "area6" => Ok(Dimensioned {
                value: 6.0,
                dim: Dim::Length(2),
            }),
            _ => Err(DimError {
                kind: DimErrorKind::Unsupported,
                span,
            }),
        }
    }
    fn resolve_var(&mut self, _: &str, span: Range<usize>) -> Result<Dimensioned, DimError> {
        Err(DimError {
            kind: DimErrorKind::Unsupported,
            span,
        })
    }
    fn resolve_ans(&mut self, span: Range<usize>) -> Result<Dimensioned, DimError> {
        Err(DimError {
            kind: DimErrorKind::Unsupported,
            span,
        })
    }
    fn call(
        &mut self,
        _: &str,
        _: &[Dimensioned],
        span: Range<usize>,
    ) -> Result<Dimensioned, DimError> {
        Err(DimError {
            kind: DimErrorKind::Unsupported,
            span,
        })
    }
}

fn run(
    text: &str,
    table: UnitTable,
    check: bool,
    env: &mut TestEnv,
) -> Result<Dimensioned, DimError> {
    let expr = parse_expr(text, ParseOptions::entry(table, false)).unwrap();
    eval_dimensioned(&expr, env, check)
}

fn ev(text: &str) -> Dimensioned {
    run(text, UnitTable::Length, true, &mut TestEnv::default()).unwrap()
}

fn ev_angle(text: &str) -> Dimensioned {
    run(text, UnitTable::Angle, true, &mut TestEnv::default()).unwrap()
}

fn err(text: &str) -> DimError {
    run(text, UnitTable::Length, true, &mut TestEnv::default()).unwrap_err()
}

fn check(d: Dimensioned, dim: Dim, value: f64) {
    assert_eq!(d.dim, dim);
    assert!(
        (d.value - value).abs() < 1e-9 * value.abs().max(1.0),
        "{} != {}",
        d.value,
        value
    );
}

#[test]
fn mixed_length_units_add() {
    check(ev("2m + 45cm"), Dim::Length(1), 2.45);
}

#[test]
fn plain_in_sum_is_drawing_units() {
    check(ev("1 + 50cm"), Dim::Length(1), 1.5);
}

#[test]
fn precedence_with_units() {
    check(ev("2.5 + 15cm * 2"), Dim::Length(1), 2.8);
}

#[test]
fn parentheses_with_units() {
    check(ev("(3.60 - 0.15)/3"), Dim::Plain, 1.15);
}

#[test]
fn power_and_unary_minus() {
    check(ev("-2^2"), Dim::Plain, -4.0);
}

#[test]
fn scalar_times_length() {
    check(ev("2m * 3"), Dim::Length(1), 6.0);
}

#[test]
fn area_is_length_squared() {
    check(ev("2m * 3m"), Dim::Length(2), 6.0);
}

#[test]
fn ratio_cancels() {
    check(ev("2m / 50cm"), Dim::Plain, 4.0);
}

#[test]
fn angles_mix() {
    check(
        ev_angle("45d + 0.1rad"),
        Dim::Angle,
        45f64.to_radians() + 0.1,
    );
}

#[test]
fn plain_in_angle_sum_uses_aunits() {
    check(ev_angle("45 + 30'"), Dim::Angle, 45.5f64.to_radians());
}

#[test]
fn length_plus_angle_is_error() {
    assert_eq!(err("2m + ang45").kind, DimErrorKind::Mismatch("+"));
}

#[test]
fn area_plus_plain_is_error() {
    assert_eq!(err("2m*3m + 1").kind, DimErrorKind::Mismatch("+"));
}

#[test]
fn division_by_zero() {
    let e = err("2m / 0");
    assert_eq!(e.kind, DimErrorKind::DivisionByZero);
    assert_eq!(e.span, 5..6);
}

#[test]
fn length_power() {
    check(ev("(2m)^2"), Dim::Length(2), 4.0);
    assert_eq!(err("(2m)^0.5").kind, DimErrorKind::LengthPowerNotWhole);
    assert_eq!(err("(2m)^5").kind, DimErrorKind::PowerTooLarge);
}

#[test]
fn inch_mark_uses_env_size() {
    let mut env = TestEnv {
        inch_mark_mm: 1.0,
        ..TestEnv::default()
    };
    let d = run("5'", UnitTable::Length, true, &mut env).unwrap();
    check(d, Dim::Length(1), 0.06);
}

#[test]
fn inch_entries_are_exact() {
    let mut env = TestEnv {
        plain_length_mm: 25.4,
        inch_mark_mm: 25.4,
    };
    for (text, inches) in [
        ("3\"", 3.0),
        ("12\"", 12.0),
        ("1'", 12.0),
        ("1ft", 12.0),
        ("1yd", 36.0),
        ("0.75in", 0.75),
        ("5'-9 1/2\"", 69.5),
    ] {
        let d = run(text, UnitTable::Length, true, &mut env).unwrap();
        assert_eq!((d.value, d.dim), (inches, Dim::Length(1)), "{text}");
    }
}

#[test]
fn angle_rules() {
    assert_eq!(err("ang45 * 2m").kind, DimErrorKind::Mismatch("*"));
    assert_eq!(err("ang45 ^ 2").kind, DimErrorKind::Mismatch("^"));
    check(ev("ang45 / ang45"), Dim::Plain, 1.0);
    assert_eq!(err("1 / ang45").kind, DimErrorKind::Mismatch("/"));
}

#[test]
fn plain_over_length() {
    check(ev("1 / 2m"), Dim::Length(-1), 0.5);
}

#[test]
fn check_off_is_plain_arithmetic() {
    let d = run("2m * 3m", UnitTable::Length, false, &mut TestEnv::default()).unwrap();
    check(d, Dim::Plain, 6.0);
}

#[test]
fn check_off_keeps_angles() {
    let d = run("ang45", UnitTable::Length, false, &mut TestEnv::default()).unwrap();
    check(d, Dim::Angle, 45f64.to_radians());
    let d = run(
        "45d + 30'",
        UnitTable::Angle,
        false,
        &mut TestEnv::default(),
    )
    .unwrap();
    check(d, Dim::Angle, 45.5f64.to_radians());
}

#[test]
fn check_off_flattens_env_area() {
    let d = run("area6", UnitTable::Length, false, &mut TestEnv::default()).unwrap();
    check(d, Dim::Plain, 6.0);
}

fn num(v: f64, at: usize) -> Box<Expr> {
    Box::new(Expr::new(ExprKind::Number(v), at..at + 1))
}

fn run_ast(kind: ExprKind) -> Result<Dimensioned, DimError> {
    eval_dimensioned(&Expr::new(kind, 0..9), &mut TestEnv::default(), true)
}

// The entry parser does not produce `mod`, so these build the AST directly.
#[test]
fn rem_truncates_and_mod_floors() {
    check(ev("-7 % 3"), Dim::Plain, -1.0);
    let m = run_ast(ExprKind::Mod(
        Box::new(Expr::new(ExprKind::Number(-7.0), 0..2)),
        num(3.0, 5),
    ))
    .unwrap();
    check(m, Dim::Plain, 2.0);
    assert_eq!(err("7 % 0").kind, DimErrorKind::DivisionByZero);
    let z = run_ast(ExprKind::Mod(num(7.0, 0), num(0.0, 4))).unwrap_err();
    assert_eq!((z.kind, z.span), (DimErrorKind::DivisionByZero, 4..5));
}

#[test]
fn unsupported_nodes() {
    assert_eq!(
        run_ast(ExprKind::Point(vec![])).unwrap_err().kind,
        DimErrorKind::Unsupported
    );
    assert_eq!(
        run_ast(ExprKind::Range("A1".into(), "B2".into()))
            .unwrap_err()
            .kind,
        DimErrorKind::Unsupported
    );
}

#[test]
fn sub_and_rem_with_units() {
    check(ev("2m - 45cm"), Dim::Length(1), 1.55);
    check(ev("5m % 2m"), Dim::Length(1), 1.0);
}

#[test]
fn sub_and_rem_mismatch_name_the_operator() {
    assert_eq!(err("1m - 1m*1m").kind, DimErrorKind::Mismatch("-"));
    assert_eq!(err("1m % (1m*1m)").kind, DimErrorKind::Mismatch("%"));
    assert_eq!(err("1m + 1m*1m").kind, DimErrorKind::Mismatch("+"));
}

#[test]
fn length_power_limit_is_four() {
    check(ev("(2m)^4"), Dim::Length(4), 16.0);
    assert_eq!(err("(2m)^5").kind, DimErrorKind::PowerTooLarge);
    check(ev("(2m)^-4"), Dim::Length(-4), 1.0 / 16.0);
    assert_eq!(err("(2m)^-5").kind, DimErrorKind::PowerTooLarge);
}

#[test]
fn promote_only_next_to_length_one_or_angle() {
    // A plain number on the left or right of an area is a mismatch.
    assert_eq!(err("1 + 2m*3m").kind, DimErrorKind::Mismatch("+"));
    assert_eq!(err("2m*3m + 1").kind, DimErrorKind::Mismatch("+"));
    // Plain next to a length promotes, on either side.
    check(ev("2m + 1"), Dim::Length(1), 3.0);
    check(ev("1 + 2m"), Dim::Length(1), 3.0);
}

#[test]
fn angle_plus_plain_promotes_on_both_sides() {
    // The plain number is in AUNITS (degrees in the test env).
    check(ev_angle("90d + 90"), Dim::Angle, PI);
    check(ev_angle("90 + 90d"), Dim::Angle, PI);
    check(ev_angle("180d - 90"), Dim::Angle, PI / 2.0);
}

#[test]
fn unit_ratio_whole_tenths_is_exact() {
    assert_eq!(unit_ratio(304.8, 25.4), 12.0);
    assert_eq!(unit_ratio(25.4, 25.4), 1.0);
}

#[test]
fn unit_ratio_falls_back_for_odd_sizes() {
    let close = |a: f64, b: f64| assert!((a / b - 1.0).abs() < 1e-14, "{a} != {b}");
    // US survey foot, 1200/3937 m: not a whole number of tenths of a micrometre.
    let ft = 304.8006096;
    close(unit_ratio(ft, 25.4), ft / 25.4);
    close(unit_ratio(ft, ft), 1.0);
    // Only the size is whole.
    close(unit_ratio(25.4, ft), 25.4 / ft);
    // Only the plain size is whole.
    close(unit_ratio(ft, 1000.0), ft / 1000.0);
}

#[test]
fn survey_foot_plain_unit() {
    let ft = 304.8006096;
    let mut env = TestEnv {
        plain_length_mm: ft,
        inch_mark_mm: 25.4,
    };
    let d = run("1ft", UnitTable::Length, true, &mut env).unwrap();
    check(d, Dim::Length(1), 304.8 / ft);
    let d = run("12\"", UnitTable::Length, true, &mut env).unwrap();
    check(d, Dim::Length(1), 304.8 / ft);
    // A mark size that is not whole tenths of a micrometre.
    let mut env = TestEnv {
        plain_length_mm: 1000.0,
        inch_mark_mm: 25.4000508,
    };
    let d = run("1\"", UnitTable::Length, true, &mut env).unwrap();
    check(d, Dim::Length(1), 0.0254000508);
}
