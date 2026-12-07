//! Span-preserving tokenizer shared across all expression surfaces.

use std::fmt;
use std::ops::Range;

/// Controls which optional syntax tokens the lexer recognizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LexOptions {
    /// Recognize `$name` variables (QuickCalc / CAL).
    pub dollar_vars: bool,
    /// Recognize backtick-quoted identifiers `` `name` `` (Parameters Manager).
    pub backtick_idents: bool,
    /// Recognize `%` remainder operator (Dynamic Input).
    pub percent_mod: bool,
    /// Recognize `[` and `]` point delimiters (QuickCalc / CAL).
    pub brackets: bool,
    /// Recognize `:` range separator (Table formulas).
    pub colons: bool,
    /// Recognize `=` assignment operator (QuickCalc / CAL).
    pub equals: bool,
    /// Recognize `'` (feet) and `"` (inches) suffixes (QuickCalc / CAL).
    pub feet_inches: bool,
    /// Recognize scientific notation (`1e-3`, `2.5E10`) on number literals.
    pub scientific_notation: bool,
    /// Recognize `°` (degrees) (typed entry).
    pub degree_sign: bool,
    /// End an identifier that directly follows a number at its first digit,
    /// so `45d30'` lexes as `45`, `d`, `30`, `'` (typed entry; unit names
    /// hold no digits).
    pub unit_suffix_stops_at_digit: bool,
}

impl LexOptions {
    pub const STANDARD: Self = Self {
        dollar_vars: false,
        backtick_idents: false,
        percent_mod: false,
        brackets: false,
        colons: false,
        equals: false,
        feet_inches: false,
        scientific_notation: true,
        degree_sign: false,
        unit_suffix_stops_at_digit: false,
    };

    pub const CALC: Self = Self {
        dollar_vars: true,
        backtick_idents: false,
        percent_mod: false,
        brackets: true,
        colons: false,
        equals: true,
        feet_inches: true,
        scientific_notation: true,
        degree_sign: false,
        unit_suffix_stops_at_digit: false,
    };

    pub const PARAMETERS: Self = Self {
        backtick_idents: true,
        ..Self::STANDARD
    };

    pub const DYNAMIC_INPUT: Self = Self {
        percent_mod: true,
        scientific_notation: false,
        ..Self::STANDARD
    };

    pub const TABLE: Self = Self {
        colons: true,
        scientific_notation: false,
        ..Self::STANDARD
    };
}

impl Default for LexOptions {
    fn default() -> Self {
        Self::STANDARD
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum TokKind {
    Number(f64),
    Ident(String),
    QuotedIdent(String),
    /// `$name`, lowercased.
    Var(String),
    Plus,
    Minus,
    Star,
    Slash,
    Percent,
    Caret,
    LParen,
    RParen,
    LBracket,
    RBracket,
    Comma,
    Colon,
    Eq,
    /// `'` — feet.
    Feet,
    /// `"` — inches.
    Inches,
    /// `°` — degrees.
    Degree,
}

impl TokKind {
    /// Human-readable description of a token, suitable for error messages.
    pub fn describe(&self) -> String {
        match self {
            TokKind::Number(n) => n.to_string(),
            TokKind::Ident(name) | TokKind::QuotedIdent(name) => name.clone(),
            TokKind::Var(name) => format!("${name}"),
            TokKind::Plus => "+".into(),
            TokKind::Minus => "-".into(),
            TokKind::Star => "*".into(),
            TokKind::Slash => "/".into(),
            TokKind::Percent => "%".into(),
            TokKind::Caret => "^".into(),
            TokKind::LParen => "(".into(),
            TokKind::RParen => ")".into(),
            TokKind::LBracket => "[".into(),
            TokKind::RBracket => "]".into(),
            TokKind::Comma => ",".into(),
            TokKind::Colon => ":".into(),
            TokKind::Eq => "=".into(),
            TokKind::Feet => "'".into(),
            TokKind::Inches => "\"".into(),
            TokKind::Degree => "°".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokKind,
    pub span: Range<usize>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum LexErrorKind {
    MissingVarName,
    InvalidQuotedIdent,
    InvalidNumber(String),
    UnexpectedChar(char),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LexError {
    pub kind: LexErrorKind,
    pub span: Range<usize>,
}

impl fmt::Display for LexError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.kind {
            LexErrorKind::MissingVarName => f.write_str("Type a variable name after $"),
            LexErrorKind::InvalidQuotedIdent => f.write_str("invalid quoted parameter name"),
            LexErrorKind::InvalidNumber(text) => write!(f, "invalid number '{text}'"),
            LexErrorKind::UnexpectedChar(c) => write!(f, "unexpected character '{c}'"),
        }
    }
}

impl std::error::Error for LexError {}

/// Tokenizes `input` according to `opts`, preserving exact byte spans.
pub fn tokenize(input: &str, opts: LexOptions) -> Result<Vec<Token>, LexError> {
    let bytes = input.as_bytes();
    let mut tokens = Vec::new();
    let mut chars = input.char_indices().peekable();

    while let Some((start, c)) = chars.next() {
        if c.is_whitespace() {
            continue;
        }

        if c == '$' && opts.dollar_vars {
            let starts = |b: u8| b.is_ascii_alphabetic() || b == b'_';
            if !bytes.get(start + 1).copied().is_some_and(starts) {
                return Err(LexError {
                    kind: LexErrorKind::MissingVarName,
                    span: start..start + 1,
                });
            }
            let mut end = start + 1;
            while bytes
                .get(end)
                .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
            {
                end += 1;
            }
            while chars.peek().is_some_and(|&(i, _)| i < end) {
                chars.next();
            }
            tokens.push(Token {
                kind: TokKind::Var(input[start + 1..end].to_ascii_lowercase()),
                span: start..end,
            });
            continue;
        }

        if c == '`' && opts.backtick_idents {
            let mut name = String::new();
            let mut closed = false;
            let mut end = start + 1;
            while let Some((idx, ch)) = chars.next() {
                end = idx + ch.len_utf8();
                if ch == '`' {
                    if let Some(&(next_idx, '`')) = chars.peek() {
                        name.push('`');
                        end = next_idx + 1;
                        chars.next();
                    } else {
                        closed = true;
                        break;
                    }
                } else {
                    name.push(ch);
                }
            }
            if !closed || name.is_empty() || name.chars().any(char::is_control) {
                return Err(LexError {
                    kind: LexErrorKind::InvalidQuotedIdent,
                    span: start..end,
                });
            }
            tokens.push(Token {
                kind: TokKind::QuotedIdent(name),
                span: start..end,
            });
            continue;
        }

        let single = match c {
            '+' => Some(TokKind::Plus),
            '-' => Some(TokKind::Minus),
            '*' => Some(TokKind::Star),
            '/' => Some(TokKind::Slash),
            '%' if opts.percent_mod => Some(TokKind::Percent),
            '^' => Some(TokKind::Caret),
            '(' => Some(TokKind::LParen),
            ')' => Some(TokKind::RParen),
            '[' if opts.brackets => Some(TokKind::LBracket),
            ']' if opts.brackets => Some(TokKind::RBracket),
            ',' => Some(TokKind::Comma),
            ':' if opts.colons => Some(TokKind::Colon),
            '=' if opts.equals => Some(TokKind::Eq),
            '\'' if opts.feet_inches => Some(TokKind::Feet),
            '"' if opts.feet_inches => Some(TokKind::Inches),
            '°' if opts.degree_sign => Some(TokKind::Degree),
            _ => None,
        };
        if let Some(kind) = single {
            tokens.push(Token {
                kind,
                // `°` takes two bytes in UTF-8.
                span: start..start + c.len_utf8(),
            });
            continue;
        }

        if c.is_ascii_digit() || c == '.' {
            let mut end = start + 1;
            while end < bytes.len() && (bytes[end].is_ascii_digit() || bytes[end] == b'.') {
                end += 1;
            }
            // Scientific notation (`1e-3`, `2.5E10`), only when a digit
            // follows, so `2em` stays a number with a suffix and `2 * ecc`
            // doesn't swallow an identifier.
            if opts.scientific_notation && end < bytes.len() && (bytes[end] | 0x20) == b'e' {
                let mut j = end + 1;
                if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
                    j += 1;
                }
                if j < bytes.len() && bytes[j].is_ascii_digit() {
                    while j < bytes.len() && bytes[j].is_ascii_digit() {
                        j += 1;
                    }
                    end = j;
                }
            }
            while chars.peek().is_some_and(|&(i, _)| i < end) {
                chars.next();
            }
            let text = &input[start..end];
            let value = text.parse::<f64>().map_err(|_| LexError {
                kind: LexErrorKind::InvalidNumber(text.to_string()),
                span: start..end,
            })?;
            tokens.push(Token {
                kind: TokKind::Number(value),
                span: start..end,
            });
            continue;
        }

        if c.is_alphabetic() || c == '_' {
            let mut end = start + c.len_utf8();
            let after_number = matches!(
                tokens.last(),
                Some(Token { kind: TokKind::Number(_), span }) if span.end == start
            );
            let stop_at_digit = opts.unit_suffix_stops_at_digit && after_number;
            while let Some(&(i, d)) = chars.peek() {
                if stop_at_digit && d.is_ascii_digit() {
                    break;
                }
                if d.is_alphanumeric() || d == '_' {
                    end = i + d.len_utf8();
                    chars.next();
                } else {
                    break;
                }
            }
            tokens.push(Token {
                kind: TokKind::Ident(input[start..end].to_string()),
                span: start..end,
            });
            continue;
        }

        return Err(LexError {
            kind: LexErrorKind::UnexpectedChar(c),
            span: start..start + c.len_utf8(),
        });
    }

    Ok(tokens)
}
