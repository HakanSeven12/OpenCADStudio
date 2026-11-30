//! Built-in functions. Scalar math/trig delegates to `ocs_expr::math`;
//! point geometry functions (`dist`, `ang`, `mid`, `xof`, `yof`, `zof`) live here.

use std::f64::consts::TAU;
use std::ops::Range;

use glam::DVec3;
use ocs_expr::math::{eval_math, is_math_function, MathError};
use ocs_expr::Expr;

use super::eval::{finite, number};
use super::value::{CalcContext, Value};
use super::CalcError;

/// Every built-in function name; the tests call each one.
#[cfg(test)]
pub(super) const FUNCTIONS: &[&str] = &[
    "sin", "cos", "tan", "asin", "acos", "atan", "atan2", "sec", "csc", "cot", "asec", "acsc",
    "acot", "sinh", "cosh", "tanh", "asinh", "acosh", "atanh", "sqrt", "cbrt", "root", "abs",
    "round", "floor", "ceil", "fact", "ln", "log", "logb", "exp", "pow", "min", "max", "d2r",
    "r2d", "dist", "ang", "mid", "xof", "yof", "zof", "getvar",
];

pub(super) fn call(
    name: &str,
    values: &[Value],
    args: &[Expr],
    span: Range<usize>,
    ctx: &CalcContext,
) -> Result<Value, CalcError> {
    let lower = name.to_ascii_lowercase();
    let mode = ctx.angle_mode;
    let arity = |range: std::ops::RangeInclusive<usize>, shown: &str| {
        if range.contains(&values.len()) {
            Ok(())
        } else {
            Err(CalcError::new(
                span.clone(),
                crate::tf!(
                    "{}() expects {} argument(s), found {}",
                    lower,
                    shown,
                    values.len()
                ),
            ))
        }
    };
    let point = |i: usize| match values[i] {
        Value::Point(p) => Ok(p),
        Value::Number(_) => Err(CalcError::new(
            args[i].span.clone(),
            crate::t!("expected a point, found a number"),
        )),
    };

    let value = match lower.as_str() {
        "dist" => {
            arity(2..=2, "2")?;
            Value::Number(point(0)?.distance(point(1)?))
        }
        "ang" => {
            // ang(v): direction of a vector; ang(p1,p2): from p1 towards p2.
            // Measured in the XY plane, counter-clockwise from +X.
            arity(1..=2, "1-2")?;
            let v: DVec3 = if values.len() == 1 {
                point(0)?
            } else {
                point(1)? - point(0)?
            };
            Value::Number(mode.radians_to_mode(v.y.atan2(v.x).rem_euclid(TAU)))
        }
        "mid" => {
            arity(2..=2, "2")?;
            Value::Point(point(0)?.midpoint(point(1)?))
        }
        "xof" | "yof" | "zof" => {
            arity(1..=1, "1")?;
            let p = point(0)?;
            Value::Number(match lower.as_str() {
                "xof" => p.x,
                "yof" => p.y,
                _ => p.z,
            })
        }
        _ if is_math_function(&lower) => {
            let nums: Vec<f64> = values
                .iter()
                .enumerate()
                .map(|(i, v)| number(*v, args[i].span.clone()))
                .collect::<Result<_, _>>()?;
            let n = eval_math(&lower, &nums, mode).map_err(|err| match err {
                MathError::WrongArgCount { expected, found } => CalcError::new(
                    span.clone(),
                    crate::tf!(
                        "{}() expects {} argument(s), found {}",
                        lower,
                        expected,
                        found
                    ),
                ),
                MathError::UnknownFunction => {
                    CalcError::new(span.clone(), crate::tf!("unknown function '{}'", name))
                }
            })?;
            Value::Number(n)
        }
        _ => {
            return Err(CalcError::new(
                span,
                crate::tf!("unknown function '{}'", name),
            ))
        }
    };
    finite(value, span)
}
