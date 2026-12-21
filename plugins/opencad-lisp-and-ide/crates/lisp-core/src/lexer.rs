use crate::error::LispError;

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    LParen,
    RParen,
    Quote,
    Quasiquote,
    Unquote,
    UnquoteSplicing,
    Dot,
    Str(String),
    Int(i64),
    Real(f64),
    Sym(String),
}

/// 1-based source line and column location.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub line: usize,
    pub col: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpannedToken {
    pub token: Token,
    pub span: Span,
}

struct SpanTracker<'a> {
    bytes: &'a [u8],
    cursor: usize,
    line: usize,
    col: usize,
}

impl<'a> SpanTracker<'a> {
    fn new(source: &'a str) -> Self {
        Self {
            bytes: source.as_bytes(),
            cursor: 0,
            line: 1,
            col: 1,
        }
    }

    #[inline]
    fn span_at(&mut self, offset: usize) -> Span {
        let target = offset.min(self.bytes.len());
        while self.cursor < target {
            let b = self.bytes[self.cursor];
            if b == b'\n' {
                self.line += 1;
                self.col = 1;
            } else if b != b'\r' {
                self.col += 1;
            }
            self.cursor += 1;
        }
        Span {
            line: self.line,
            col: self.col,
        }
    }
}

pub fn tokenize(source: &str) -> Result<Vec<Token>, LispError> {
    Ok(tokenize_spanned(source)?
        .into_iter()
        .map(|st| st.token)
        .collect())
}

pub fn tokenize_spanned(source: &str) -> Result<Vec<SpannedToken>, LispError> {
    let bytes = source.as_bytes();
    let len = bytes.len();
    let mut tokens = Vec::with_capacity(len / 4);
    let mut tracker = SpanTracker::new(source);
    let mut i = 0;

    while i < len {
        let b = bytes[i];

        // Whitespace (and optional UTF-8 BOM)
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if source[i..].starts_with('\u{FEFF}') {
            i += '\u{FEFF}'.len_utf8();
            continue;
        }

        // Line comment: ';' to end of line
        if b == b';' && (i + 1 >= len || bytes[i + 1] != b'|') {
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }

        // Block comment: ';|' to '|;' (supports nesting)
        if b == b';' && i + 1 < len && bytes[i + 1] == b'|' {
            let comment_start = i;
            let mut depth = 1usize;
            i += 2;
            while i < len && depth > 0 {
                if i + 1 < len && bytes[i] == b';' && bytes[i + 1] == b'|' {
                    depth += 1;
                    i += 2;
                } else if i + 1 < len && bytes[i] == b'|' && bytes[i + 1] == b';' {
                    depth -= 1;
                    i += 2;
                } else {
                    i += 1;
                }
            }
            if depth > 0 {
                let sp = tracker.span_at(comment_start);
                return Err(LispError::Syntax(format!(
                    "Unterminated block comment ;| ... |; (started at line {}, column {})",
                    sp.line, sp.col
                )));
            }
            continue;
        }

        let token_start = i;

        // Parentheses
        if b == b'(' {
            tokens.push(SpannedToken {
                token: Token::LParen,
                span: tracker.span_at(token_start),
            });
            i += 1;
            continue;
        }
        if b == b')' {
            tokens.push(SpannedToken {
                token: Token::RParen,
                span: tracker.span_at(token_start),
            });
            i += 1;
            continue;
        }

        // Quote & Quasiquote
        if b == b'\'' {
            tokens.push(SpannedToken {
                token: Token::Quote,
                span: tracker.span_at(token_start),
            });
            i += 1;
            continue;
        }
        if b == b'`' {
            tokens.push(SpannedToken {
                token: Token::Quasiquote,
                span: tracker.span_at(token_start),
            });
            i += 1;
            continue;
        }

        // Unquote / Unquote-splicing
        if b == b',' {
            if i + 1 < len && bytes[i + 1] == b'@' {
                tokens.push(SpannedToken {
                    token: Token::UnquoteSplicing,
                    span: tracker.span_at(token_start),
                });
                i += 2;
            } else {
                tokens.push(SpannedToken {
                    token: Token::Unquote,
                    span: tracker.span_at(token_start),
                });
                i += 1;
            }
            continue;
        }

        // String literal
        if b == b'"' {
            let span = tracker.span_at(token_start);
            i += 1;
            let mut s = String::new();
            let mut terminated = false;

            while i < len {
                let ch = source[i..].chars().next().unwrap();
                if ch == '\\' && i + 1 < len {
                    i += 1;
                    let esc = source[i..].chars().next().unwrap();
                    // \ddd: up to three octal digits give that character code (a 0 code is dropped).
                    let mut oct_code = 0u32;
                    let mut oct_len = 0usize;
                    while oct_len < 3 && i + oct_len < len {
                        let ob = bytes[i + oct_len];
                        if (b'0'..=b'7').contains(&ob) {
                            oct_code = oct_code * 8 + (ob - b'0') as u32;
                            oct_len += 1;
                        } else {
                            break;
                        }
                    }
                    if oct_len > 0 {
                        if let Some(c) = char::from_u32(oct_code).filter(|&c| c != '\0') {
                            s.push(c);
                        }
                        i += oct_len;
                        continue;
                    }
                    // \U+XXXX: four hex digits give that Unicode character.
                    if matches!(esc, 'U' | 'u') {
                        let hex = source.get(i + 2..i + 6).filter(|_| source[i + 1..].starts_with('+'));
                        if let Some(c) = hex
                            .filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit()))
                            .and_then(|h| u32::from_str_radix(h, 16).ok())
                            .and_then(char::from_u32)
                        {
                            s.push(c);
                            i += 6;
                            continue;
                        }
                    }
                    match esc {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        'e' => s.push('\u{1b}'),
                        '"' => s.push('"'),
                        '\\' => s.push('\\'),
                        other => s.push(other),
                    }
                    i += esc.len_utf8();
                } else if ch == '"' {
                    i += 1;
                    terminated = true;
                    break;
                } else {
                    s.push(ch);
                    i += ch.len_utf8();
                }
            }

            if !terminated {
                return Err(LispError::Syntax(format!(
                    "Unterminated string literal (started at line {}, column {})",
                    span.line, span.col
                )));
            }
            tokens.push(SpannedToken {
                token: Token::Str(s),
                span,
            });
            continue;
        }

        // Atom: symbol, number, or dot
        let start = i;
        while i < len
            && !bytes[i].is_ascii_whitespace()
            && !matches!(bytes[i], b'(' | b')' | b'"' | b';' | b'\'' | b'`')
        {
            i += 1;
        }

        let atom_str = &source[start..i];
        let span = tracker.span_at(start);

        let tok = if atom_str == "." {
            Token::Dot
        } else if let Ok(val) = atom_str.parse::<i64>() {
            if (-(i32::MAX as i64)..=i32::MAX as i64).contains(&val) {
                Token::Int(val)
            } else {
                Token::Real(val as f64)
            }
        } else if let Some(val) = atom_str
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() || atom_str.bytes().any(|b| b.is_ascii_digit()))
        {
            Token::Real(val)
        } else {
            Token::Sym(atom_str.to_string())
        };
        tokens.push(SpannedToken { token: tok, span });
    }

    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_tokenize_basic() {
        let code = "(setq a 10 b 25.5 msg \"hello \\\"world\\\"\") ; line comment";
        let tokens = tokenize(code).unwrap();
        assert_eq!(
            tokens,
            vec![
                Token::LParen,
                Token::Sym("setq".into()),
                Token::Sym("a".into()),
                Token::Int(10),
                Token::Sym("b".into()),
                Token::Real(25.5),
                Token::Sym("msg".into()),
                Token::Str("hello \"world\"".into()),
                Token::RParen,
            ]
        );
    }

    #[test]
    fn test_tokenize_block_comment() {
        let code = "(setq a ;| nested ;| block |; comment |; 42)";
        let tokens = tokenize(code).unwrap();
        assert_eq!(
            tokens,
            vec![
                Token::LParen,
                Token::Sym("setq".into()),
                Token::Sym("a".into()),
                Token::Int(42),
                Token::RParen,
            ]
        );
    }

    #[test]
    fn test_tokenize_quote_and_dotted() {
        let code = "'(0 . \"LINE\")";
        let tokens = tokenize(code).unwrap();
        assert_eq!(
            tokens,
            vec![
                Token::Quote,
                Token::LParen,
                Token::Int(0),
                Token::Dot,
                Token::Str("LINE".into()),
                Token::RParen,
            ]
        );
    }
}
