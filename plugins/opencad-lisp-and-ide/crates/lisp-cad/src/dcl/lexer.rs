//! Lexer for standard CAD DCL (Dialog Control Language) files.

#[derive(Debug, Clone, PartialEq)]
pub enum TokenKind {
    Ident(String),
    Str(String),
    Int(i64),
    Real(f64),
    AtInclude,
    Colon,
    LBrace,
    RBrace,
    Semicolon,
    Equals,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Token {
    pub kind: TokenKind,
    pub line: usize,
    pub col: usize,
}

pub fn tokenize(src: &str) -> Result<Vec<Token>, String> {
    let bytes = src.as_bytes();
    let len = bytes.len();
    let mut i = 0;
    let mut line = 1usize;
    let mut col = 1usize;
    let mut tokens = Vec::new();

    while i < len {
        let ch = src[i..].chars().next().unwrap();

        // Whitespace
        if ch.is_whitespace() {
            if ch == '\n' {
                line += 1;
                col = 1;
            } else {
                col += 1;
            }
            i += ch.len_utf8();
            continue;
        }

        // Line comment: // ...
        if ch == '/' && i + 1 < len && bytes[i + 1] == b'/' {
            i += 2;
            col += 2;
            while i < len && bytes[i] != b'\n' {
                let c = src[i..].chars().next().unwrap();
                i += c.len_utf8();
                col += 1;
            }
            continue;
        }

        // Block comment: /* ... */
        if ch == '/' && i + 1 < len && bytes[i + 1] == b'*' {
            let start_line = line;
            let start_col = col;
            i += 2;
            col += 2;
            let mut closed = false;
            while i + 1 < len {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    col += 2;
                    closed = true;
                    break;
                }
                let c = src[i..].chars().next().unwrap();
                if c == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                i += c.len_utf8();
            }
            if !closed {
                return Err(format!(
                    "Unterminated block comment starting at line {start_line}, col {start_col}"
                ));
            }
            continue;
        }

        let start_line = line;
        let start_col = col;

        // Punctuation
        match ch {
            ':' => {
                tokens.push(Token { kind: TokenKind::Colon, line: start_line, col: start_col });
                i += 1;
                col += 1;
                continue;
            }
            '{' => {
                tokens.push(Token { kind: TokenKind::LBrace, line: start_line, col: start_col });
                i += 1;
                col += 1;
                continue;
            }
            '}' => {
                tokens.push(Token { kind: TokenKind::RBrace, line: start_line, col: start_col });
                i += 1;
                col += 1;
                continue;
            }
            ';' => {
                tokens.push(Token { kind: TokenKind::Semicolon, line: start_line, col: start_col });
                i += 1;
                col += 1;
                continue;
            }
            '=' => {
                tokens.push(Token { kind: TokenKind::Equals, line: start_line, col: start_col });
                i += 1;
                col += 1;
                continue;
            }
            _ => {}
        }

        // @include directive
        if ch == '@' {
            i += 1;
            col += 1;
            let start = i;
            while i < len {
                let c = src[i..].chars().next().unwrap();
                if c.is_ascii_alphanumeric() || c == '_' {
                    i += c.len_utf8();
                    col += 1;
                } else {
                    break;
                }
            }
            let kw = &src[start..i];
            if kw.eq_ignore_ascii_case("include") {
                tokens.push(Token {
                    kind: TokenKind::AtInclude,
                    line: start_line,
                    col: start_col,
                });
                continue;
            }
            return Err(format!(
                "Unknown DCL directive '@{kw}' at line {start_line}, col {start_col}"
            ));
        }

        // Quoted string literal
        if ch == '"' {
            i += 1;
            col += 1;
            let mut s = String::new();
            let mut closed = false;
            while i < len {
                let c = src[i..].chars().next().unwrap();
                if c == '"' {
                    i += 1;
                    col += 1;
                    closed = true;
                    break;
                }
                if c == '\\' && i + 1 < len {
                    i += 1;
                    col += 1;
                    let esc = src[i..].chars().next().unwrap();
                    match esc {
                        'n' => s.push('\n'),
                        't' => s.push('\t'),
                        'r' => s.push('\r'),
                        '"' => s.push('"'),
                        '\\' => s.push('\\'),
                        other => s.push(other),
                    }
                    i += esc.len_utf8();
                    col += 1;
                    continue;
                }
                if c == '\n' {
                    line += 1;
                    col = 1;
                } else {
                    col += 1;
                }
                s.push(c);
                i += c.len_utf8();
            }
            if !closed {
                return Err(format!(
                    "Unterminated string literal at line {start_line}, col {start_col}"
                ));
            }
            tokens.push(Token {
                kind: TokenKind::Str(s),
                line: start_line,
                col: start_col,
            });
            continue;
        }

        // Number literal (optional leading '-' or '+', digits, optional decimal point)
        let is_num_start = ch.is_ascii_digit()
            || (ch == '.' && i + 1 < len && bytes[i + 1].is_ascii_digit())
            || ((ch == '-' || ch == '+')
                && i + 1 < len
                && (bytes[i + 1].is_ascii_digit()
                    || (bytes[i + 1] == b'.' && i + 2 < len && bytes[i + 2].is_ascii_digit())));
        if is_num_start {
            let start = i;
            if ch == '-' || ch == '+' {
                i += 1;
                col += 1;
            }
            let mut has_dot = false;
            while i < len {
                let b = bytes[i];
                if b.is_ascii_digit() {
                    i += 1;
                    col += 1;
                } else if b == b'.' && !has_dot {
                    has_dot = true;
                    i += 1;
                    col += 1;
                } else {
                    break;
                }
            }
            let raw = &src[start..i];
            if has_dot {
                let val: f64 = raw.parse().map_err(|_| {
                    format!("Invalid real literal '{raw}' at line {start_line}, col {start_col}")
                })?;
                tokens.push(Token {
                    kind: TokenKind::Real(val),
                    line: start_line,
                    col: start_col,
                });
            } else {
                let val: i64 = raw.parse().map_err(|_| {
                    format!(
                        "Invalid integer literal '{raw}' at line {start_line}, col {start_col}"
                    )
                })?;
                tokens.push(Token {
                    kind: TokenKind::Int(val),
                    line: start_line,
                    col: start_col,
                });
            }
            continue;
        }

        // Identifier
        if ch.is_ascii_alphabetic() || ch == '_' {
            let start = i;
            while i < len {
                let c = src[i..].chars().next().unwrap();
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    i += c.len_utf8();
                    col += 1;
                } else {
                    break;
                }
            }
            tokens.push(Token {
                kind: TokenKind::Ident(src[start..i].to_string()),
                line: start_line,
                col: start_col,
            });
            continue;
        }

        return Err(format!(
            "Unexpected character '{ch}' at line {start_line}, col {start_col}"
        ));
    }

    Ok(tokens)
}
