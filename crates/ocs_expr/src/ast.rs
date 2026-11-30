//! Span-annotated expression AST shared by all Open CAD Studio evaluators.

use std::ops::Range;

use crate::units::Unit;

/// An expression node paired with its byte span in the source text.
#[derive(Debug, Clone, PartialEq)]
pub struct Expr {
    pub kind: ExprKind,
    pub span: Range<usize>,
}

/// The variants of an expression node.
#[derive(Debug, Clone, PartialEq)]
pub enum ExprKind {
    Number(f64),
    /// A number with a unit suffix (`3.6m`, `90deg`, `2'`), converted at evaluation time.
    Quantity(f64, Unit),
    /// A bare identifier reference (`pi`, `hole_dia`, `A1`).
    Ident(String),
    /// A backtick-quoted identifier reference (`` `A``B` ``).
    QuotedIdent(String),
    /// A `$name` variable reference, lowercased.
    Var(String),
    /// `ans` or an implicit leading operator continuation (`*2`).
    Ans,
    Neg(Box<Expr>),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    /// `%`: truncated/Rust remainder.
    Rem(Box<Expr>, Box<Expr>),
    /// `mod`: Euclidean/floored remainder with the sign of the divisor.
    Mod(Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    /// Point literal `[x, y]` or `[x, y, z]`.
    Point(Vec<Expr>),
    /// Spreadsheet-style cell range `first:last` (e.g. `A1:B2`).
    Range(String, String),
}

/// A top-level calculator statement: either a bare expression or `$name = expr`.
#[derive(Debug, Clone, PartialEq)]
pub enum Statement {
    Expr(Expr),
    Assign {
        name: String,
        name_span: Range<usize>,
        value: Expr,
    },
}

impl Expr {
    pub fn new(kind: ExprKind, span: Range<usize>) -> Self {
        Self { kind, span }
    }

    /// Collects every bare or backtick-quoted identifier reference in this
    /// expression, deduplicated in first-seen order.
    pub fn collect_refs(&self, out: &mut Vec<String>) {
        match &self.kind {
            ExprKind::Number(_)
            | ExprKind::Quantity(_, _)
            | ExprKind::Var(_)
            | ExprKind::Ans
            | ExprKind::Range(_, _) => {}
            ExprKind::Ident(name) | ExprKind::QuotedIdent(name) => {
                if !out.contains(name) {
                    out.push(name.clone());
                }
            }
            ExprKind::Neg(a) => a.collect_refs(out),
            ExprKind::Add(a, b)
            | ExprKind::Sub(a, b)
            | ExprKind::Mul(a, b)
            | ExprKind::Div(a, b)
            | ExprKind::Rem(a, b)
            | ExprKind::Mod(a, b)
            | ExprKind::Pow(a, b) => {
                a.collect_refs(out);
                b.collect_refs(out);
            }
            ExprKind::Call(_, args) | ExprKind::Point(args) => {
                for arg in args {
                    arg.collect_refs(out);
                }
            }
        }
    }
}
