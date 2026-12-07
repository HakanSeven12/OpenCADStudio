//! Shared expression engine for Open CAD Studio.
//!
//! Provides a single pure-Rust, span-preserving infix lexer, recursive-descent
//! parser, AST, unit suffix table, and math/trig function library shared by:
//! - QuickCalc / CAL (`ocs_model::calc`)
//! - Parameters Manager (`ocs_session::named_parameters`)
//! - Dynamic Input / command-line arithmetic (`ocs_model::entities::expr_eval`)
//! - Table cell formulas (`ocs_model::entities::table`)

pub mod ast;
pub mod dim;
pub mod eval;
pub mod lexer;
pub mod math;
pub mod parser;
pub mod units;

pub use ast::{Expr, ExprKind, Statement};
pub use dim::{eval_dimensioned, Dim, DimEnv, DimError, DimErrorKind, Dimensioned};
pub use eval::{eval_scalar, ScalarEnv};
pub use lexer::{tokenize, LexError, LexErrorKind, LexOptions, TokKind, Token};
pub use math::{eval_math, MathError};
pub use parser::EntryNotation;
pub use parser::{parse_expr, parse_statement, parse_tokens_statement, ParseError, ParseErrorKind, ParseOptions};
pub use units::{apply_unit, lookup_entry_unit, lookup_unit, AngleMode, Unit, UnitTable};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn precedence_and_associativity() {
        let mut env = TestEnv;
        let eval = |s: &str, env: &mut TestEnv| {
            let expr = parse_expr(s, ParseOptions::STANDARD).unwrap();
            eval_scalar(&expr, env).unwrap()
        };
        assert_eq!(eval("2 + 3 * 4", &mut env), 14.0);
        assert_eq!(eval("(2 + 3) * 4", &mut env), 20.0);
        assert_eq!(eval("10 / 4", &mut env), 2.5);
        assert_eq!(eval("2 ^ 3 ^ 2", &mut env), 512.0);
        assert_eq!(eval("-2 ^ 2", &mut env), -4.0);
        assert_eq!(eval("2 ^ -2", &mut env), 0.25);
    }

    #[test]
    fn collect_refs_deduplicates_in_order() {
        let expr = parse_expr("a + b * a + `c d` + sqrt(b)", ParseOptions::PARAMETERS).unwrap();
        let mut refs = Vec::new();
        expr.collect_refs(&mut refs);
        assert_eq!(refs, vec!["a", "b", "c d"]);
    }

    struct TestEnv;
    impl ScalarEnv for TestEnv {
        type Error = ();
        fn resolve_ident(&mut self, name: &str, _: std::ops::Range<usize>) -> Result<f64, ()> {
            match name {
                "pi" => Ok(std::f64::consts::PI),
                _ => Err(()),
            }
        }
        fn eval_call(
            &mut self,
            name: &str,
            args: &[Expr],
            _: std::ops::Range<usize>,
        ) -> Result<f64, ()> {
            let vals: Vec<f64> = args
                .iter()
                .map(|a| eval_scalar(a, self))
                .collect::<Result<_, _>>()?;
            eval_math(name, &vals, AngleMode::Radians).map_err(|_| ())
        }
        fn unsupported(&mut self, _: &Expr) {}
    }
}
