//! Recursive-descent parser producing a span-annotated [`Expr`] or [`Statement`].

use std::fmt;
use std::ops::Range;

use crate::ast::{Expr, ExprKind, Statement};
use crate::lexer::{tokenize, LexError, TokKind, Token, LexOptions};
use crate::units::{self, Unit, UnitTable, DEGREE};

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
    /// Read typed-entry number notation: unit names, fractions, mixed
    /// numbers, feet-inch compounds and degrees-minutes-seconds.
    pub entry: Option<EntryNotation>,
}

/// How a typed entry reads number notation (see [`ParseOptions::entry`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EntryNotation {
    /// The units the entry accepts; it also decides what `'` and `"` mean.
    pub table: UnitTable,
    /// Read `9-1/2` (all touching) as the mixed number 9 1/2, not 9 - 1/2.
    pub dash_joins_fraction: bool,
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
        entry: None,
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
        entry: None,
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

    /// A typed number entry: arithmetic plus number notation, where each
    /// notation (`5'-9 1/2"`, `45d30'`, `3/4in`) parses as one
    /// [`ExprKind::Number`] or [`ExprKind::Quantity`] node.
    pub const fn entry(table: UnitTable, dash_joins_fraction: bool) -> Self {
        Self {
            lex: LexOptions {
                dollar_vars: true,
                backtick_idents: false,
                percent_mod: true,
                brackets: false,
                colons: false,
                equals: false,
                feet_inches: true,
                scientific_notation: true,
                degree_sign: true,
                unit_suffix_stops_at_digit: true,
            },
            max_input_len: Some(1024),
            max_depth: 41,
            allow_assignment: false,
            allow_leading_ans_op: false,
            allow_ans_keyword: true,
            allow_mod_keyword: false,
            allow_units: true,
            allow_points: false,
            allow_ranges: false,
            entry: Some(EntryNotation {
                table,
                dash_joins_fraction,
            }),
        }
    }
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
    parse_tokens(&tokens, input.len(), Some(input), opts)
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
    parse_tokens(tokens, input_len, None, opts)
}

/// `src` is the text the tokens came from, when known: entry notation reads
/// it to tell `2` from `2.0`.
fn parse_tokens(
    tokens: &[Token],
    input_len: usize,
    src: Option<&str>,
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
        src,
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
    src: Option<&'a str>,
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
                if let Some(entry) = self.opts.entry {
                    return self.entry_number(entry);
                }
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

    /// Typed-entry number notation at a number token: a number, fraction
    /// or mixed number with an optional unit, a feet-inch compound
    /// (`5'-9 1/2"`) or degrees-minutes-seconds (`45d30'15"`). Each becomes
    /// one `Number` or `Quantity` node, never an `Add`, so a later check can
    /// tell notation from arithmetic.
    fn entry_number(&mut self, entry: EntryNotation) -> Result<Expr, ParseError> {
        let first = self.pos;
        let (value, span, bare_fraction) = self.entry_value(entry);
        let Some((unit, mark)) = self.entry_unit(entry.table, span.end)? else {
            if bare_fraction {
                // `1/2` with no unit stays a division (same value): give
                // back all but the numerator and let `product` read the `/`.
                self.pos = first + 1;
                let numerator = &self.tokens[first];
                return Ok(Expr::new(
                    ExprKind::Number(self.number_at(first)),
                    numerator.span.clone(),
                ));
            }
            return Ok(Expr::new(ExprKind::Number(value), span));
        };
        let start = span.start;
        let end = mark.span.end;
        match (entry.table, &mark.kind) {
            (UnitTable::Length, TokKind::Feet) => {
                if let Some((inches, end)) = self.inches_after_feet(entry, end) {
                    let total = value * 12.0 + inches;
                    return Ok(Expr::new(
                        ExprKind::Quantity(total, Unit::InchMark(1.0)),
                        start..end,
                    ));
                }
            }
            // `d`, `deg` or `°`, then optional minutes and seconds.
            (UnitTable::Angle, _) if unit == DEGREE => {
                let (mut total, mut end) = (value, end);
                if let Some((minutes, e)) = self.marked_number(TokKind::Feet) {
                    total += minutes / 60.0;
                    end = e;
                }
                if let Some((seconds, e)) = self.marked_number(TokKind::Inches) {
                    total += seconds / 3600.0;
                    end = e;
                }
                return Ok(Expr::new(ExprKind::Quantity(total, DEGREE), start..end));
            }
            // `30'15"`: minutes and seconds with no degrees.
            (UnitTable::Angle, TokKind::Feet) => {
                if let Some((seconds, end)) = self.marked_number(TokKind::Inches) {
                    let total = value / 60.0 + seconds / 3600.0;
                    return Ok(Expr::new(ExprKind::Quantity(total, DEGREE), start..end));
                }
            }
            _ => {}
        }
        Ok(Expr::new(ExprKind::Quantity(value, unit), start..end))
    }

    /// A number, a fraction (`1/2`) or a mixed number (`9 1/2`, or `9-1/2`
    /// with `dash_joins_fraction`) at a number token; consumes it. The flag
    /// marks a bare fraction, which is one number only before a unit or
    /// inside a compound.
    fn entry_value(&mut self, entry: EntryNotation) -> (f64, Range<usize>, bool) {
        let i = self.pos;
        let t = &self.tokens[i];
        let value = self.number_at(i);
        let next = self.tokens.get(i + 1);
        // A number right after a touching `/` is a denominator (`3/4/5in`),
        // so it starts no fraction of its own.
        let after_slash =
            i > 0 && self.tokens[i - 1].kind == TokKind::Slash && touching(&self.tokens[i - 1], t);
        if self.is_integer(i) && !after_slash {
            // `9 1/2`: the space is what tells it from `91/2`.
            if next.is_some_and(|n| n.span.start > t.span.end) {
                if let Some((fraction, end)) = self.fraction_at(i + 1) {
                    self.pos = i + 4;
                    return (value + fraction, t.span.start..end, false);
                }
            }
            if entry.dash_joins_fraction
                && next.is_some_and(|n| n.kind == TokKind::Minus && touching(t, n))
                && self
                    .tokens
                    .get(i + 2)
                    .is_some_and(|n| touching(&self.tokens[i + 1], n))
            {
                if let Some((fraction, end)) = self.fraction_at(i + 2) {
                    self.pos = i + 5;
                    return (value + fraction, t.span.start..end, false);
                }
            }
            if let Some((fraction, end)) = self.fraction_at(i) {
                self.pos = i + 3;
                return (fraction, t.span.start..end, true);
            }
        }
        self.pos = i + 1;
        (value, t.span.clone(), false)
    }

    /// `INT/INT` at token `i`, all three tokens touching: its value and end.
    fn fraction_at(&self, i: usize) -> Option<(f64, usize)> {
        let [num, slash, den] = self.tokens.get(i..i + 3)? else {
            return None;
        };
        let fraction = slash.kind == TokKind::Slash
            && touching(num, slash)
            && touching(slash, den)
            && self.is_integer(i)
            && self.is_integer(i + 2)
            // `1/2/3` is a division chain, not a fraction.
            && !self
                .tokens
                .get(i + 3)
                .is_some_and(|t| t.kind == TokKind::Slash && touching(den, t))
            // `1/0"` stays a division, so evaluation reports division by zero.
            && self.number_at(i + 2) != 0.0;
        fraction.then(|| (self.number_at(i) / self.number_at(i + 2), den.span.end))
    }

    /// The unit after a value ending at `value_end`, if any; consumes it.
    fn entry_unit(
        &mut self,
        table: UnitTable,
        value_end: usize,
    ) -> Result<Option<(Unit, &'a Token)>, ParseError> {
        let Some(t) = self.peek_token() else {
            return Ok(None);
        };
        let name = match &t.kind {
            TokKind::Feet => "'",
            TokKind::Inches => "\"",
            TokKind::Degree => "°",
            TokKind::Ident(name) => name.as_str(),
            _ => return Ok(None),
        };
        match units::lookup_entry_unit(name, table) {
            Some(unit) => {
                self.pos += 1;
                Ok(Some((unit, t)))
            }
            // `2x` reads as a typo'd unit; `2 x` as a stray name.
            None if t.span.start == value_end => Err(ParseError {
                kind: ParseErrorKind::UnknownUnit(name.to_string()),
                span: t.span.clone(),
            }),
            None => Ok(None),
        }
    }

    /// The inch part of a feet-inch compound, after the feet mark ending at
    /// `mark_end`: its inches and end. Consumes it; consumes nothing if
    /// there is none.
    fn inches_after_feet(&mut self, entry: EntryNotation, mark_end: usize) -> Option<(f64, usize)> {
        let save = self.pos;
        let mut i = self.pos;
        if let Some(dash) = self.tokens.get(i).filter(|t| t.kind == TokKind::Minus) {
            // The dash is a separator only when it touches the mark and the
            // number (`5'-9"`); `5' - 9"` subtracts.
            match self.tokens.get(i + 1) {
                Some(n)
                    if dash.span.start == mark_end
                        && touching(dash, n)
                        && matches!(n.kind, TokKind::Number(_)) =>
                {
                    i += 1;
                }
                _ => return None,
            }
        }
        if !matches!(
            self.tokens.get(i).map(|t| &t.kind),
            Some(TokKind::Number(_))
        ) {
            return None;
        }
        self.pos = i;
        let (inches, span, _) = self.entry_value(entry);
        match self.peek() {
            Some(TokKind::Inches) => {
                let end = self.tokens[self.pos].span.end;
                self.pos += 1;
                Some((inches, end))
            }
            // `5'-2'` is two feet values and `5'9mm` mixes units: no compound.
            Some(TokKind::Feet | TokKind::Degree | TokKind::Ident(_)) => {
                self.pos = save;
                None
            }
            _ => Some((inches, span.end)),
        }
    }

    /// A number followed by `mark` (`30'`), with spaces allowed; consumes
    /// both. Gives the number and the mark's end.
    fn marked_number(&mut self, mark: TokKind) -> Option<(f64, usize)> {
        let [n, m] = self.tokens.get(self.pos..self.pos + 2)? else {
            return None;
        };
        let TokKind::Number(value) = n.kind else {
            return None;
        };
        if m.kind != mark {
            return None;
        }
        self.pos += 2;
        Some((value, m.span.end))
    }

    fn number_at(&self, i: usize) -> f64 {
        match self.tokens[i].kind {
            TokKind::Number(n) => n,
            _ => unreachable!("token {i} is a number"),
        }
    }

    /// The number at token `i` is written without a decimal point or an
    /// exponent. With no source text, a whole value counts.
    fn is_integer(&self, i: usize) -> bool {
        let t = &self.tokens[i];
        let TokKind::Number(n) = t.kind else {
            return false;
        };
        match self.src.and_then(|src| src.get(t.span.clone())) {
            Some(text) => text.bytes().all(|b| b.is_ascii_digit()),
            None => n.is_finite() && n.fract() == 0.0,
        }
    }
}

/// The span of `a` ends where the span of `b` begins.
fn touching(a: &Token, b: &Token) -> bool {
    a.span.end == b.span.start
}

fn is_mod(name: &str) -> bool {
    name.eq_ignore_ascii_case("mod")
}

#[cfg(test)]
#[path = "notation_tests.rs"]
mod notation_tests;
