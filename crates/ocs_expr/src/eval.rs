//! Shared scalar AST evaluator.

use std::ops::Range;

use crate::ast::{Expr, ExprKind};

/// Environment hooks for [`eval_scalar`].
pub trait ScalarEnv {
    type Error;

    /// Resolve a bare or backtick-quoted identifier to a number.
    fn resolve_ident(&mut self, name: &str, span: Range<usize>) -> Result<f64, Self::Error>;

    /// Evaluate a function call. Receives raw AST argument nodes so callers
    /// that support special argument syntax (like table cell ranges `A1:B2`)
    /// can inspect them before or instead of evaluating them as numbers.
    fn eval_call(
        &mut self,
        name: &str,
        args: &[Expr],
        span: Range<usize>,
    ) -> Result<f64, Self::Error>;

    /// Handle division by zero. Defaults to IEEE-754 float division (`±inf`/`NaN`).
    fn div_by_zero(&mut self, lhs: f64, _span: Range<usize>) -> Result<f64, Self::Error> {
        Ok(lhs / 0.0)
    }

    /// Fallback for AST variants not applicable to this scalar evaluator
    /// (e.g. `Point`, `Var`, `Ans`, `Quantity`, `Range`).
    fn unsupported(&mut self, expr: &Expr) -> Self::Error;
}

/// Evaluates `expr` as an `f64` using `env` for identifiers and function calls.
pub fn eval_scalar<E: ScalarEnv>(expr: &Expr, env: &mut E) -> Result<f64, E::Error> {
    match &expr.kind {
        ExprKind::Number(n) => Ok(*n),
        ExprKind::Ident(name) | ExprKind::QuotedIdent(name) => {
            env.resolve_ident(name, expr.span.clone())
        }
        ExprKind::Neg(a) => Ok(-eval_scalar(a, env)?),
        ExprKind::Add(a, b) => Ok(eval_scalar(a, env)? + eval_scalar(b, env)?),
        ExprKind::Sub(a, b) => Ok(eval_scalar(a, env)? - eval_scalar(b, env)?),
        ExprKind::Mul(a, b) => Ok(eval_scalar(a, env)? * eval_scalar(b, env)?),
        ExprKind::Div(a, b) => {
            let lhs = eval_scalar(a, env)?;
            let rhs = eval_scalar(b, env)?;
            if rhs == 0.0 {
                env.div_by_zero(lhs, b.span.clone())
            } else {
                Ok(lhs / rhs)
            }
        }
        ExprKind::Rem(a, b) => Ok(eval_scalar(a, env)? % eval_scalar(b, env)?),
        ExprKind::Mod(a, b) => {
            let x = eval_scalar(a, env)?;
            let m = eval_scalar(b, env)?;
            if m == 0.0 {
                env.div_by_zero(x, b.span.clone())
            } else {
                Ok(x - m * (x / m).floor())
            }
        }
        ExprKind::Pow(a, b) => Ok(eval_scalar(a, env)?.powf(eval_scalar(b, env)?)),
        ExprKind::Call(name, args) => env.eval_call(name, args, expr.span.clone()),
        _ => Err(env.unsupported(expr)),
    }
}
