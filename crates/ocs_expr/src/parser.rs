//! Recursive-descent parser producing a span-annotated [`Expr`] or [`Statement`].

use std::fmt;
use std::ops::Range;

use crate::ast::{Expr, ExprKind, Statement};
use crate::lexer::{tokenize, LexError, TokKind, Token, LexOptions};
use crate::units;

/// Controls which optional grammar constructs the parser accepts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParseOptions {
    pub lex: LexOptions,
    /// Optional byte-length cap on the input string.
    pub max_input_len: Option<usize>,
    /// Maximum recursive nesting depth (parentheses, brackets, unary chains,
    /// function calls, chained exponents).
    pub max_depth: usize,
    /// Allow `$name = expr` at top level (QuickCalc / CAL).
    pub allow_assignment: bool,
    /// Allow leading `*`, `/`, `^` to implicitly continue `ans` (QuickCalc / CAL).
    pub allow_leading_ans_op: bool,
    /// Treat `ans` (case-insensitive) as `ExprKind::Ans` (QuickCalc / CAL).
    pub allow_ans_keyword: bool,
    /// Recognize `mod` (case-insensitive) as a multiplicative operator (QuickCalc / CAL).
    pub allow_mod_keyword: bool,
    /// Recognize unit suffixes (`3.6m`, `90deg`, `2'9"`, `2'-9"`) (QuickCalc / CAL).
    pub allow_units: bool,
    /// Recognize 2D/3D point literals `[x, y]` / `[x, y, z]` (QuickCalc / CAL).
    pub allow_points: bool,
    /// Recognize `first:last` cell ranges (`A1:B2`) (Table formulas).
    pub allow_ranges: bool,
}

impl ParseOptions {
    pub const STANDARD: Self = Self {
        lex: LexOptions::STANDARD,
        max_input_len: None,
        max_depth: 64,
        allow_assignment: false,
        allow_leading_ans_op: false,
        allow_ans_keyword: false,
        allow_mod_keyword: false,
        allow_units: false,
        allow_points: false,
        allow_ranges: false,
    };

    pub const CALC: Self = Self {
        lex: LexOptions::CALC,
        max_input_len: Some(1024),
        max_depth: 64,
        allow_assignment: true,
        allow_leading_ans_op: true,
        allow_ans_keyword: true,
        allow_mod_keyword: true,
        allow_units: true,
        allow_points: true,
        allow_ranges: false,
    };

    pub const PARAMETERS: Self = Self {
        lex: LexOptions::PARAMETERS,
        ..Self::STANDARD
    };

    pub const DYNAMIC_INPUT: Self = Self {
        lex: LexOptions::DYNAMIC_INPUT,
        max_depth: 41,
        ..Self::STANDARD
    };

    pub const TABLE: Self = Self {
        lex: LexOptions::TABLE,
        allow_ranges: true,
        ..Self::STANDARD
    };
}

impl Default for ParseOptions {
    fn default() -> Self {
        Self::STANDARD
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParseErrorKind {
    InputTooLong,
    Empty,
    TooDeeplyNested,
    Lex(crate::lexer::LexErrorKind),
    UnexpectedToken(TokKind),
    UnexpectedEnd,
    MissingCloseParen,
    MissingCloseBracket,
    InvalidPointArity,
    UnknownUnit(String),
    AssignRequiresDollar(String),
    ExpectedRangeEnd,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ParseError {
    pub kind: ParseErrorKind,
    pub span: Range<usize>,
}

impl From<LexError> for ParseError {
    fn from(err: LexError) -> Self {
        Self {
            kind: ParseErrorKind::Lex(err.kind),
            span: err.span,
        }
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            ParseErrorKind::InputTooLong => f.write_str("expression is too long"),
            ParseErrorKind::Empty => f.write_str("empty expression"),
            ParseErrorKind::TooDeeplyNested => f.write_str("expression is too deeply nested"),
            ParseErrorKind::Lex(kind) => fmt::Display::fmt(
                &LexError {
                    kind: kind.clone(),
                    span: self.span.clone(),
                },
                f,
            ),
            ParseErrorKind::UnexpectedToken(tok) => {
                write!(f, "unexpected '{}'", tok.describe())
            }
            ParseErrorKind::UnexpectedEnd => f.write_str("unexpected end of expression"),
            ParseErrorKind::MissingCloseParen => f.write_str("missing ')'"),
            ParseErrorKind::MissingCloseBracket => f.write_str("missing ']'"),
            ParseErrorKind::InvalidPointArity => f.write_str("a point needs 2 or 3 coordinates"),
            ParseErrorKind::UnknownUnit(u) => write!(f, "unknown unit '{u}'"),
            ParseErrorKind::AssignRequiresDollar(name) => write!(
                f,
                "Variable names start with $: ${} = …",
                name.to_ascii_lowercase()
            ),
            ParseErrorKind::ExpectedRangeEnd => f.write_str("expected cell reference after ':'"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Parses `input` into a [`Statement`] (expression or `$name = expr`).
pub fn parse_statement(input: &str, opts: ParseOptions) -> Result<Statement, ParseError> {
    if let Some(limit) = opts.max_input_len {
        if input.len() > limit {
            return Err(ParseError {
                kind: ParseErrorKind::InputTooLong,
                span: 0..input.len(),
            });
        }
    }
    let tokens = tokenize(input, opts.lex)?;
    parse_tokens_statement(&tokens, input.len(), opts)
}

/// Parses `input` into an [`Expr`] (disallowing assignments).
pub fn parse_expr(input: &str, opts: ParseOptions) -> Result<Expr, ParseError> {
    let mut expr_opts = opts;
    expr_opts.allow_assignment = false;
    match parse_statement(input, expr_opts)? {
        Statement::Expr(expr) => Ok(expr),
        Statement::Assign { .. } => unreachable!("allow_assignment is false"),
    }
}

/// Parses an already-tokenized slice into a [`Statement`].
pub fn parse_tokens_statement(
    tokens: &[Token],
    input_len: usize,
    opts: ParseOptions,
) -> Result<Statement, ParseError> {
    if tokens.is_empty() {
        return Err(ParseError {
            kind: ParseErrorKind::Empty,
            span: 0..input_len,
        });
    }
    let mut p = Parser {
        tokens,
        pos: 0,
        input_len,
        opts,
    };
    let statement = if opts.allow_assignment {
        match (tokens.first(), tokens.get(1)) {
            (
                Some(Token {
                    kind: TokKind::Var(name),
                    span,
                }),
                Some(Token {
                    kind: TokKind::Eq, ..
                }),
            ) => {
                p.pos = 2;
                Statement::Assign {
                    name: name.clone(),
                    name_span: span.clone(),
                    value: p.expr(0)?,
                }
            }
            (
                Some(Token {
                    kind: TokKind::Ident(name),
                    span,
                }),
                Some(Token {
                    kind: TokKind::Eq, ..
                }),
            ) => {
                return Err(ParseError {
                    kind: ParseErrorKind::AssignRequiresDollar(name.clone()),
                    span: span.clone(),
                });
            }
            _ => Statement::Expr(p.expr(0)?),
        }
    } else {
        Statement::Expr(p.expr(0)?)
    };

    if let Some(t) = tokens.get(p.pos) {
        return Err(p.unexpected(t));
    }
    Ok(statement)
}

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    input_len: usize,
    opts: ParseOptions,
}

fn binary(op: fn(Box<Expr>, Box<Expr>) -> ExprKind, lhs: Expr, rhs: Expr) -> Expr {
    let span = lhs.span.start.min(rhs.span.start)..rhs.span.end;
    Expr::new(op(Box::new(lhs), Box::new(rhs)), span)
}

impl<'a> Parser<'a> {
    fn peek(&self) -> Option<&'a TokKind> {
        self.tokens.get(self.pos).map(|t| &t.kind)
    }

    fn peek_token(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn end_span(&self) -> Range<usize> {
        self.input_len..self.input_len
    }

    fn unexpected(&self, t: &Token) -> ParseError {
        ParseError {
            kind: ParseErrorKind::UnexpectedToken(t.kind.clone()),
            span: t.span.clone(),
        }
    }

    fn deeper(&self, depth: usize) -> Result<usize, ParseError> {
        let next = depth + 1;
        if next > self.opts.max_depth {
            let span = self
                .peek_token()
                .map_or_else(|| self.end_span(), |t| t.span.clone());
            return Err(ParseError {
                kind: ParseErrorKind::TooDeeplyNested,
                span,
            });
        }
        Ok(next)
    }

    fn expect_close(&mut self, close: TokKind, open: Range<usize>) -> Result<usize, ParseError> {
        match self.peek_token() {
            Some(t) if t.kind == close => {
                self.pos += 1;
                Ok(t.span.end)
            }
            found => {
                let kind = if close == TokKind::RParen {
                    ParseErrorKind::MissingCloseParen
                } else {
                    ParseErrorKind::MissingCloseBracket
                };
                let end = found.map_or(self.input_len, |t| t.span.start);
                Err(ParseError {
                    kind,
                    span: open.start..end.max(open.end),
                })
            }
        }
    }

    // sum -> product (('+' | '-') product)*
    fn expr(&mut self, depth: usize) -> Result<Expr, ParseError> {
        let mut lhs = self.product(depth)?;
        loop {
            let op: fn(_, _) -> _ = match self.peek() {
                Some(TokKind::Plus) => ExprKind::Add,
                Some(TokKind::Minus) => ExprKind::Sub,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.product(depth)?;
            lhs = binary(op, lhs, rhs);
        }
        Ok(lhs)
    }

    // product -> unary (('*' | '/' | '%' | 'mod') unary)*
    fn product(&mut self, depth: usize) -> Result<Expr, ParseError> {
        let mut lhs = self.unary(depth)?;
        loop {
            let op: fn(_, _) -> _ = match self.peek() {
                Some(TokKind::Star) => ExprKind::Mul,
                Some(TokKind::Slash) => ExprKind::Div,
                Some(TokKind::Percent) => ExprKind::Rem,
                Some(TokKind::Ident(name)) if self.opts.allow_mod_keyword && is_mod(name) => {
                    ExprKind::Mod
                }
                _ => break,
            };
            self.pos += 1;
            let rhs = self.unary(depth)?;
            lhs = binary(op, lhs, rhs);
        }
        Ok(lhs)
    }

    // unary -> ('-' | '+') unary | power
    fn unary(&mut self, depth: usize) -> Result<Expr, ParseError> {
        match self.peek_token() {
            Some(t) if t.kind == TokKind::Minus => {
                let next_depth = self.deeper(depth)?;
                let start = t.span.start;
                self.pos += 1;
                let inner = self.unary(next_depth)?;
                let span = start..inner.span.end;
                Ok(Expr::new(ExprKind::Neg(Box::new(inner)), span))
            }
            Some(t) if t.kind == TokKind::Plus => {
                let next_depth = self.deeper(depth)?;
                self.pos += 1;
                self.unary(next_depth)
            }
            _ => self.power(depth),
        }
    }

    // power -> primary ('^' unary)?  — right-associative, and `-2^2 == -4`.
    fn power(&mut self, depth: usize) -> Result<Expr, ParseError> {
        let base = self.primary(depth)?;
        if self.peek() == Some(&TokKind::Caret) {
            let next_depth = self.deeper(depth)?;
            self.pos += 1;
            let exponent = self.unary(next_depth)?;
            return Ok(binary(ExprKind::Pow, base, exponent));
        }
        Ok(base)
    }

    fn primary(&mut self, depth: usize) -> Result<Expr, ParseError> {
        let Some(t) = self.peek_token().cloned() else {
            return Err(ParseError {
                kind: ParseErrorKind::UnexpectedEnd,
                span: self.end_span(),
            });
        };
        match &t.kind {
            // A leading `* / ^` continues the previous result: `*2` is `ans*2`.
            TokKind::Star | TokKind::Slash | TokKind::Caret
                if self.opts.allow_leading_ans_op && self.pos == 0 =>
            {
                Ok(Expr::new(ExprKind::Ans, t.span.clone()))
            }
            TokKind::Number(n) => {
                self.pos += 1;
                if self.opts.allow_units {
                    self.quantity(*n, t.span.clone())
                } else {
                    Ok(Expr::new(ExprKind::Number(*n), t.span.clone()))
                }
            }
            TokKind::QuotedIdent(name) => {
                self.pos += 1;
                Ok(Expr::new(
                    ExprKind::QuotedIdent(name.clone()),
                    t.span.clone(),
                ))
            }
            TokKind::Ident(name) => {
                self.pos += 1;
                if self.peek() == Some(&TokKind::LParen) {
                    let next_depth = self.deeper(depth)?;
                    let open = self.tokens[self.pos].span.clone();
                    self.pos += 1;
                    let args = self.list(TokKind::RParen, next_depth)?;
                    let end = self.expect_close(TokKind::RParen, open)?;
                    return Ok(Expr::new(
                        ExprKind::Call(name.clone(), args),
                        t.span.start..end,
                    ));
                }
                if self.opts.allow_ranges && self.peek() == Some(&TokKind::Colon) {
                    self.pos += 1;
                    if let Some(Token {
                        kind: TokKind::Ident(last),
                        span: last_span,
                    }) = self.peek_token().cloned()
                    {
                        self.pos += 1;
                        return Ok(Expr::new(
                            ExprKind::Range(name.clone(), last),
                            t.span.start..last_span.end,
                        ));
                    }
                    let span = self
                        .peek_token()
                        .map_or_else(|| self.end_span(), |tok| tok.span.clone());
                    return Err(ParseError {
                        kind: ParseErrorKind::ExpectedRangeEnd,
                        span,
                    });
                }
                let kind = if self.opts.allow_ans_keyword && name.eq_ignore_ascii_case("ans") {
                    ExprKind::Ans
                } else {
                    ExprKind::Ident(name.clone())
                };
                Ok(Expr::new(kind, t.span.clone()))
            }
            TokKind::Var(name) => {
                self.pos += 1;
                Ok(Expr::new(ExprKind::Var(name.clone()), t.span.clone()))
            }
            TokKind::LParen => {
                let next_depth = self.deeper(depth)?;
                self.pos += 1;
                let inner = self.expr(next_depth)?;
                let end = self.expect_close(TokKind::RParen, t.span.clone())?;
                Ok(Expr::new(inner.kind, t.span.start..end))
            }
            TokKind::LBracket if self.opts.allow_points => {
                let next_depth = self.deeper(depth)?;
                self.pos += 1;
                let coords = self.list(TokKind::RBracket, next_depth)?;
                let end = self.expect_close(TokKind::RBracket, t.span.clone())?;
                let span = t.span.start..end;
                if !(2..=3).contains(&coords.len()) {
                    return Err(ParseError {
                        kind: ParseErrorKind::InvalidPointArity,
                        span,
                    });
                }
                Ok(Expr::new(ExprKind::Point(coords), span))
            }
            _ => Err(self.unexpected(&t)),
        }
    }

    /// Comma-separated expressions up to (not including) `close`.
    fn list(&mut self, close: TokKind, depth: usize) -> Result<Vec<Expr>, ParseError> {
        let mut items = Vec::new();
        if self.peek() == Some(&close) {
            return Ok(items);
        }
        loop {
            items.push(self.expr(depth)?);
            if self.peek() == Some(&TokKind::Comma) {
                self.pos += 1;
            } else {
                return Ok(items);
            }
        }
    }

    /// A number and the unit suffix after it, if any: `3.6m`, `90 deg`,
    /// `2'`, `9"`, and feet-inch pairs like `2'9"` (2 ft + 9 in).
    fn quantity(&mut self, value: f64, span: Range<usize>) -> Result<Expr, ParseError> {
        let Some(t) = self.peek_token().cloned() else {
            return Ok(Expr::new(ExprKind::Number(value), span));
        };
        let unit = match &t.kind {
            TokKind::Feet => units::lookup_unit("'"),
            TokKind::Inches => units::lookup_unit("\""),
            // `5 mod 3`: the operator, not a unit.
            TokKind::Ident(name) if self.opts.allow_mod_keyword && is_mod(name) => None,
            TokKind::Ident(name) => match units::lookup_unit(name) {
                Some(unit) => Some(unit),
                // `2x` reads as a typo'd unit; `2 x` as a stray name.
                None if t.span.start == span.end => {
                    return Err(ParseError {
                        kind: ParseErrorKind::UnknownUnit(name.clone()),
                        span: t.span.clone(),
                    });
                }
                None => None,
            },
            _ => None,
        };
        let Some(unit) = unit else {
            return Ok(Expr::new(ExprKind::Number(value), span));
        };
        self.pos += 1;
        let feet = Expr::new(ExprKind::Quantity(value, unit), span.start..t.span.end);
        if t.kind != TokKind::Feet {
            return Ok(feet);
        }
        // `2'9"` or `2'-9"`: a number with an inch mark after the feet, the
        // dash between them a separator, not a subtraction.
        let dash = usize::from(matches!(
            self.tokens.get(self.pos),
            Some(Token {
                kind: TokKind::Minus,
                ..
            })
        ));
        if let (
            Some(Token {
                kind: TokKind::Number(inches),
                span: n_span,
            }),
            Some(Token {
                kind: TokKind::Inches,
                span: i_span,
            }),
        ) = (
            self.tokens.get(self.pos + dash),
            self.tokens.get(self.pos + dash + 1),
        ) {
            let inch = Expr::new(
                ExprKind::Quantity(*inches, units::lookup_unit("\"").expect("inch unit")),
                n_span.start..i_span.end,
            );
            self.pos += dash + 2;
            return Ok(binary(ExprKind::Add, feet, inch));
        }
        Ok(feet)
    }
}

fn is_mod(name: &str) -> bool {
    name.eq_ignore_ascii_case("mod")
}
