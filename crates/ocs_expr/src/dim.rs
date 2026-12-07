//! Dimension-aware evaluation of entry-mode expressions: lengths in the
//! entry's plain length unit, angles in radians, plain numbers as typed.

use std::ops::Range;

use crate::ast::{Expr, ExprKind};
use crate::units::Unit;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Dim {
    Plain,
    /// A length raised to this power (1 = length, 2 = area).
    Length(i8),
    Angle,
}

/// A value and its dimension. For `Dim::Length(n)` the value is in the
/// entry's plain length unit to the power `n` (so an inch drawing holds
/// `3"` as exactly 3); angles are in radians; plain numbers are as typed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Dimensioned {
    pub value: f64,
    pub dim: Dim,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DimErrorKind {
    Mismatch(&'static str),
    DivisionByZero,
    LengthPowerNotWhole,
    PowerTooLarge,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DimError {
    pub kind: DimErrorKind,
    pub span: Range<usize>,
}

/// What the evaluator needs from its caller. Values that `resolve_*` and
/// `call` give back, and the arguments `call` gets, follow the
/// `Dimensioned` convention: lengths in plain length units, angles in
/// radians.
pub trait DimEnv {
    type Error: From<DimError>;
    /// Millimetres per plain length unit (the entry's length base).
    fn plain_length_mm(&self) -> f64;
    /// Millimetres per inch mark (25.4, or `plain_length_mm()` when the marks follow the display).
    fn inch_mark_mm(&self) -> f64;
    /// Radians per plain angle unit (from AUNITS).
    fn plain_angle_rad(&self) -> f64;
    fn resolve_ident(&mut self, name: &str, span: Range<usize>)
        -> Result<Dimensioned, Self::Error>;
    fn resolve_var(&mut self, name: &str, span: Range<usize>) -> Result<Dimensioned, Self::Error>;
    fn resolve_ans(&mut self, span: Range<usize>) -> Result<Dimensioned, Self::Error>;
    fn call(
        &mut self,
        name: &str,
        args: &[Dimensioned],
        span: Range<usize>,
    ) -> Result<Dimensioned, Self::Error>;
}

fn plain(value: f64) -> Dimensioned {
    Dimensioned {
        value,
        dim: Dim::Plain,
    }
}

/// Builds a length with power `n`; power 0 is a plain number.
fn length(value: f64, n: i8) -> Dimensioned {
    let dim = if n == 0 { Dim::Plain } else { Dim::Length(n) };
    Dimensioned { value, dim }
}

/// Evaluates `expr`. With `check_units` off, every length becomes a plain
/// number in plain length units at once, so length operations are plain
/// arithmetic; angles keep `Dim::Angle` and the angle rules still apply.
pub fn eval_dimensioned<E: DimEnv>(
    expr: &Expr,
    env: &mut E,
    check_units: bool,
) -> Result<Dimensioned, E::Error> {
    eval(expr, env, check_units)
}

/// Makes an environment length a plain number when checking is off. The
/// value is already in plain length units, so only the label changes.
fn flatten(d: Dimensioned, check_units: bool) -> Dimensioned {
    match d.dim {
        Dim::Length(_) if !check_units => plain(d.value),
        _ => d,
    }
}

/// Plain length units per one unit of `size_mm` millimetres.
fn unit_ratio(size_mm: f64, plain_mm: f64) -> f64 {
    // Unit sizes are whole tenths of a micrometre; dividing those exact
    // integers gives a correctly rounded ratio, so 304.8 / 25.4 is exactly 12.
    let (a, b) = (size_mm * 1e4, plain_mm * 1e4);
    let whole = |x: f64| (x - x.round()).abs() < 1e-6;
    if whole(a) && whole(b) {
        a.round() / b.round()
    } else {
        size_mm / plain_mm
    }
}

fn eval<E: DimEnv>(expr: &Expr, env: &mut E, chk: bool) -> Result<Dimensioned, E::Error> {
    let span = expr.span.clone();
    let mismatch = |op: &'static str| -> E::Error {
        DimError {
            kind: DimErrorKind::Mismatch(op),
            span: span.clone(),
        }
        .into()
    };
    Ok(match &expr.kind {
        ExprKind::Number(v) => plain(*v),
        ExprKind::Quantity(v, unit) => {
            let plain_mm = env.plain_length_mm();
            let value = match *unit {
                Unit::Length(mm) => v * unit_ratio(mm, plain_mm),
                Unit::InchMark(k) => v * k * unit_ratio(env.inch_mark_mm(), plain_mm),
                Unit::Angle(rad) => {
                    return Ok(Dimensioned {
                        value: v * rad,
                        dim: Dim::Angle,
                    })
                }
            };
            flatten(length(value, 1), chk)
        }
        ExprKind::Ident(n) | ExprKind::QuotedIdent(n) => flatten(env.resolve_ident(n, span)?, chk),
        ExprKind::Var(n) => flatten(env.resolve_var(n, span)?, chk),
        ExprKind::Ans => flatten(env.resolve_ans(span)?, chk),
        ExprKind::Call(name, args) => {
            let vals = args
                .iter()
                .map(|a| eval(a, env, chk))
                .collect::<Result<Vec<_>, _>>()?;
            flatten(env.call(name, &vals, span)?, chk)
        }
        ExprKind::Neg(a) => {
            let mut d = eval(a, env, chk)?;
            d.value = -d.value;
            d
        }
        ExprKind::Add(a, b) | ExprKind::Sub(a, b) | ExprKind::Rem(a, b) | ExprKind::Mod(a, b) => {
            let op = match &expr.kind {
                ExprKind::Add(..) => "+",
                ExprKind::Sub(..) => "-",
                ExprKind::Rem(..) => "%",
                _ => "mod",
            };
            let x = eval(a, env, chk)?;
            let y = eval(b, env, chk)?;
            let (x, y) = promote(x, y, env);
            if x.dim != y.dim {
                return Err(mismatch(op));
            }
            let value = match &expr.kind {
                ExprKind::Add(..) => x.value + y.value,
                ExprKind::Sub(..) => x.value - y.value,
                ExprKind::Rem(..) | ExprKind::Mod(..) => {
                    if y.value == 0.0 {
                        return Err(DimError {
                            kind: DimErrorKind::DivisionByZero,
                            span: b.span.clone(),
                        }
                        .into());
                    }
                    if matches!(expr.kind, ExprKind::Rem(..)) {
                        x.value % y.value
                    } else {
                        // Floored, as `mod` in CALC: the sign follows the divisor.
                        x.value - y.value * (x.value / y.value).floor()
                    }
                }
                _ => unreachable!(),
            };
            Dimensioned { value, dim: x.dim }
        }
        ExprKind::Mul(a, b) => {
            let x = eval(a, env, chk)?;
            let y = eval(b, env, chk)?;
            let value = x.value * y.value;
            match (x.dim, y.dim) {
                (Dim::Plain, d) | (d, Dim::Plain) => Dimensioned { value, dim: d },
                (Dim::Length(p), Dim::Length(q)) => {
                    let n = p.checked_add(q).ok_or_else(|| too_large::<E>(&span))?;
                    length(value, n)
                }
                _ => return Err(mismatch("*")),
            }
        }
        ExprKind::Div(a, b) => {
            let x = eval(a, env, chk)?;
            let y = eval(b, env, chk)?;
            if y.value == 0.0 {
                return Err(DimError {
                    kind: DimErrorKind::DivisionByZero,
                    span: b.span.clone(),
                }
                .into());
            }
            let value = x.value / y.value;
            match (x.dim, y.dim) {
                (d, Dim::Plain) => Dimensioned { value, dim: d },
                (Dim::Length(p), Dim::Length(q)) => {
                    let n = p.checked_sub(q).ok_or_else(|| too_large::<E>(&span))?;
                    length(value, n)
                }
                (Dim::Angle, Dim::Angle) => plain(value),
                (Dim::Plain, Dim::Length(q)) => {
                    let n = q.checked_neg().ok_or_else(|| too_large::<E>(&span))?;
                    length(value, n)
                }
                _ => return Err(mismatch("/")),
            }
        }
        ExprKind::Pow(a, b) => {
            let x = eval(a, env, chk)?;
            let k = eval(b, env, chk)?;
            if k.dim != Dim::Plain {
                return Err(mismatch("^"));
            }
            let value = x.value.powf(k.value);
            match x.dim {
                Dim::Plain => plain(value),
                Dim::Angle => return Err(mismatch("^")),
                Dim::Length(n) => {
                    if k.value.fract() != 0.0 {
                        return Err(DimError {
                            kind: DimErrorKind::LengthPowerNotWhole,
                            span: b.span.clone(),
                        }
                        .into());
                    }
                    let total = f64::from(n) * k.value;
                    if total.abs() > 4.0 {
                        return Err(too_large::<E>(&span));
                    }
                    length(value, total as i8)
                }
            }
        }
        ExprKind::Point(_) | ExprKind::Range(..) => {
            return Err(DimError {
                kind: DimErrorKind::Unsupported,
                span,
            }
            .into())
        }
    })
}

fn too_large<E: DimEnv>(span: &Range<usize>) -> E::Error {
    DimError {
        kind: DimErrorKind::PowerTooLarge,
        span: span.clone(),
    }
    .into()
}

/// A plain operand next to a length (power 1) or an angle takes that
/// dimension. A plain number is already in plain length units, so a length
/// only relabels it; an angle scales it by the plain angle unit.
fn promote<E: DimEnv>(x: Dimensioned, y: Dimensioned, env: &E) -> (Dimensioned, Dimensioned) {
    let lift = |p: Dimensioned, other: Dim| match other {
        Dim::Length(1) => Dimensioned {
            value: p.value,
            dim: Dim::Length(1),
        },
        Dim::Angle => Dimensioned {
            value: p.value * env.plain_angle_rad(),
            dim: Dim::Angle,
        },
        _ => p,
    };
    match (x.dim, y.dim) {
        (Dim::Plain, o) if o != Dim::Plain => (lift(x, o), y),
        (o, Dim::Plain) if o != Dim::Plain => (x, lift(y, o)),
        _ => (x, y),
    }
}

#[cfg(test)]
#[path = "dim_tests.rs"]
mod dim_tests;
