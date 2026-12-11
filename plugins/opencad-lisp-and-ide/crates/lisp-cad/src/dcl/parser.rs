//! Recursive-descent parser for DCL (Dialog Control Language) files.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::lexer::{Token, TokenKind, tokenize};

#[derive(Debug, Clone, PartialEq)]
pub enum DclValue {
    Str(String),
    Int(i64),
    Real(f64),
    Bool(bool),
    Ident(String),
}

impl DclValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Self::Str(s) | Self::Ident(s) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Self::Real(r) => Some(*r),
            Self::Int(i) => Some(*i as f64),
            Self::Str(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
        .filter(|v| v.is_finite())
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            Self::Int(i) => Some(*i != 0),
            Self::Str(s) => match s.trim().to_ascii_lowercase().as_str() {
                "1" | "true" | "t" => Some(true),
                "0" | "false" | "nil" | "" => Some(false),
                _ => None,
            },
            Self::Ident(s) => match s.to_ascii_lowercase().as_str() {
                "true" | "t" => Some(true),
                "false" | "nil" => Some(false),
                _ => None,
            },
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct DclTile {
    /// Name if this is a named definition or named tile reference (e.g. `beam_dlg` or `ok_cancel`).
    pub name: Option<String>,
    /// Base tile or prototype name (e.g. `"dialog"`, `"row"`, `"edit_box"`, `"ok_cancel"`).
    pub base: String,
    /// `attr = value;` assignments on this tile.
    pub attrs: Vec<(String, DclValue)>,
    /// Nested child tiles inside `{ ... }`.
    pub children: Vec<DclTile>,
    /// Source line for diagnostics.
    pub line: usize,
}

#[derive(Debug, Clone, Default)]
pub struct DclFile {
    /// Named top-level definitions (both prototypes and dialogs), in declaration order.
    pub definitions: Vec<DclTile>,
    /// Non-fatal include warnings (e.g. missing external include file).
    pub include_warnings: Vec<String>,
}

/// Deepest tile nesting (and prototype chain) a DCL file may use; deeper
/// input is refused instead of overflowing the stack.
pub(crate) const MAX_DCL_DEPTH: usize = 64;

struct Parser<'a> {
    tokens: &'a [Token],
    pos: usize,
    depth: usize,
}

impl<'a> Parser<'a> {
    fn new(tokens: &'a [Token]) -> Self {
        Self { tokens, pos: 0, depth: 0 }
    }

    fn peek(&self) -> Option<&'a Token> {
        self.tokens.get(self.pos)
    }

    fn peek_n(&self, offset: usize) -> Option<&'a Token> {
        self.tokens.get(self.pos + offset)
    }

    fn bump(&mut self) -> Option<&'a Token> {
        let tok = self.tokens.get(self.pos);
        if tok.is_some() {
            self.pos += 1;
        }
        tok
    }

    fn expect(&mut self, expected: &TokenKind) -> Result<&'a Token, String> {
        match self.bump() {
            Some(tok) if &tok.kind == expected => Ok(tok),
            Some(tok) => Err(format!(
                "Expected {expected:?} but found {:?} at line {}, col {}",
                tok.kind, tok.line, tok.col
            )),
            None => Err(format!("Unexpected end of DCL input; expected {expected:?}")),
        }
    }

    fn expect_ident(&mut self) -> Result<(String, usize), String> {
        match self.bump() {
            Some(Token {
                kind: TokenKind::Ident(s),
                line,
                ..
            }) => Ok((s.clone(), *line)),
            Some(tok) => Err(format!(
                "Expected identifier but found {:?} at line {}, col {}",
                tok.kind, tok.line, tok.col
            )),
            None => Err("Unexpected end of DCL input; expected identifier".to_string()),
        }
    }

    fn parse_value(&mut self) -> Result<DclValue, String> {
        match self.bump() {
            Some(Token {
                kind: TokenKind::Str(s),
                ..
            }) => {
                let mut combined = s.clone();
                while let Some(Token {
                    kind: TokenKind::Str(next),
                    ..
                }) = self.peek()
                {
                    combined.push_str(next);
                    self.bump();
                }
                Ok(DclValue::Str(combined))
            }
            Some(Token {
                kind: TokenKind::Int(i),
                ..
            }) => Ok(DclValue::Int(*i)),
            Some(Token {
                kind: TokenKind::Real(r),
                ..
            }) => Ok(DclValue::Real(*r)),
            Some(Token {
                kind: TokenKind::Ident(s),
                ..
            }) => {
                if s.eq_ignore_ascii_case("true") {
                    Ok(DclValue::Bool(true))
                } else if s.eq_ignore_ascii_case("false") {
                    Ok(DclValue::Bool(false))
                } else {
                    Ok(DclValue::Ident(s.clone()))
                }
            }
            Some(tok) => Err(format!(
                "Expected attribute value but found {:?} at line {}, col {}",
                tok.kind, tok.line, tok.col
            )),
            None => Err("Unexpected end of DCL input; expected attribute value".to_string()),
        }
    }

    fn parse_tile_body(
        &mut self,
        attrs: &mut Vec<(String, DclValue)>,
        children: &mut Vec<DclTile>,
    ) -> Result<(), String> {
        if self.depth >= MAX_DCL_DEPTH {
            return Err(format!("DCL tiles are nested deeper than {MAX_DCL_DEPTH} levels"));
        }
        self.depth += 1;
        self.expect(&TokenKind::LBrace)?;
        while let Some(tok) = self.peek() {
            if tok.kind == TokenKind::RBrace {
                self.bump();
                self.depth -= 1;
                return Ok(());
            }
            if tok.kind == TokenKind::Semicolon {
                self.bump();
                continue;
            }

            // Anonymous child tile: `: base_type { ... }` or `: base_type;`
            if tok.kind == TokenKind::Colon {
                let line = tok.line;
                self.bump();
                let (base, _) = self.expect_ident()?;
                let mut child = DclTile {
                    name: None,
                    base,
                    attrs: Vec::new(),
                    children: Vec::new(),
                    line,
                };
                if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::LBrace)) {
                    self.parse_tile_body(&mut child.attrs, &mut child.children)?;
                }
                if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Semicolon)) {
                    self.bump();
                }
                children.push(child);
                continue;
            }

            // Lookahead after identifier:
            //   1) `attr = value;`
            //   2) `child_name : base { ... }` (named inline child)
            //   3) `prototype_ref;` or `prototype_ref { ... }` (e.g. `ok_cancel;`, `errtile;`, `spacer_1;`)
            if let TokenKind::Ident(_) = &tok.kind {
                let next_kind = self.peek_n(1).map(|t| &t.kind);
                match next_kind {
                    Some(TokenKind::Equals) => {
                        let (attr_name, _) = self.expect_ident()?;
                        self.expect(&TokenKind::Equals)?;
                        let val = self.parse_value()?;
                        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Semicolon)) {
                            self.bump();
                        }
                        attrs.push((attr_name, val));
                    }
                    Some(TokenKind::Colon) => {
                        let (child_name, line) = self.expect_ident()?;
                        self.expect(&TokenKind::Colon)?;
                        let (base, _) = self.expect_ident()?;
                        let mut child = DclTile {
                            name: Some(child_name),
                            base,
                            attrs: Vec::new(),
                            children: Vec::new(),
                            line,
                        };
                        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::LBrace)) {
                            self.parse_tile_body(&mut child.attrs, &mut child.children)?;
                        }
                        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Semicolon)) {
                            self.bump();
                        }
                        children.push(child);
                    }
                    Some(TokenKind::LBrace) => {
                        let (proto_ref, line) = self.expect_ident()?;
                        let mut child = DclTile {
                            name: None,
                            base: proto_ref,
                            attrs: Vec::new(),
                            children: Vec::new(),
                            line,
                        };
                        self.parse_tile_body(&mut child.attrs, &mut child.children)?;
                        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Semicolon)) {
                            self.bump();
                        }
                        children.push(child);
                    }
                    Some(TokenKind::Semicolon) | Some(TokenKind::RBrace) => {
                        let (proto_ref, line) = self.expect_ident()?;
                        if matches!(self.peek().map(|t| &t.kind), Some(TokenKind::Semicolon)) {
                            self.bump();
                        }
                        children.push(DclTile {
                            name: None,
                            base: proto_ref,
                            attrs: Vec::new(),
                            children: Vec::new(),
                            line,
                        });
                    }
                    other => {
                        return Err(format!(
                            "Unexpected token {other:?} after identifier at line {}, col {}",
                            tok.line, tok.col
                        ));
                    }
                }
                continue;
            }

            return Err(format!(
                "Unexpected token {:?} inside tile body at line {}, col {}",
                tok.kind, tok.line, tok.col
            ));
        }

        Err("Unexpected end of DCL input while parsing tile body (missing '}')".to_string())
    }
}

pub fn parse_dcl_str(
    src: &str,
    base_dir: Option<&Path>,
    include_dirs: &[PathBuf],
) -> Result<DclFile, String> {
    let mut visited = HashSet::new();
    let mut out = DclFile::default();
    parse_into(src, base_dir, include_dirs, &mut visited, &mut out)?;
    Ok(out)
}

fn parse_into(
    src: &str,
    base_dir: Option<&Path>,
    include_dirs: &[PathBuf],
    visited: &mut HashSet<PathBuf>,
    out: &mut DclFile,
) -> Result<(), String> {
    let tokens = tokenize(src)?;
    let mut p = Parser::new(&tokens);

    while let Some(tok) = p.peek() {
        match &tok.kind {
            TokenKind::Semicolon => {
                p.bump();
            }
            TokenKind::AtInclude => {
                p.bump();
                let inc_path = match p.bump() {
                    Some(Token {
                        kind: TokenKind::Str(s),
                        ..
                    }) => s.clone(),
                    Some(other) => {
                        return Err(format!(
                            "Expected filename string after @include at line {}",
                            other.line
                        ));
                    }
                    None => return Err("Unexpected end of DCL input after @include".to_string()),
                };
                if matches!(p.peek().map(|t| &t.kind), Some(TokenKind::Semicolon)) {
                    p.bump();
                }

                // Built-in stdlib already provides base.dcl / acad.dcl prototypes.
                let lower = inc_path.to_ascii_lowercase();
                if lower.ends_with("base.dcl") || lower.ends_with("acad.dcl") {
                    continue;
                }

                let resolved = resolve_include(&inc_path, base_dir, include_dirs);
                match resolved {
                    Some(path) => {
                        let canonical = path.canonicalize().unwrap_or_else(|_| path.clone());
                        if visited.insert(canonical.clone()) {
                            let inc_src = std::fs::read_to_string(&path).map_err(|e| {
                                format!("Failed to read @include '{}': {e}", path.display())
                            })?;
                            parse_into(
                                &inc_src,
                                path.parent(),
                                include_dirs,
                                visited,
                                out,
                            )?;
                        }
                    }
                    None => {
                        out.include_warnings.push(format!(
                            "Included DCL file '{inc_path}' was not found; relying on built-in prototypes if applicable"
                        ));
                    }
                }
            }
            TokenKind::Ident(ident) => {
                // Top-level `dcl_settings { ... }` block
                if ident.eq_ignore_ascii_case("dcl_settings")
                    && matches!(p.peek_n(1).map(|t| &t.kind), Some(TokenKind::LBrace))
                {
                    p.bump();
                    let mut ignored_attrs = Vec::new();
                    let mut ignored_children = Vec::new();
                    p.parse_tile_body(&mut ignored_attrs, &mut ignored_children)?;
                    if matches!(p.peek().map(|t| &t.kind), Some(TokenKind::Semicolon)) {
                        p.bump();
                    }
                    continue;
                }

                let (name, line) = p.expect_ident()?;
                p.expect(&TokenKind::Colon)?;
                let (base, _) = p.expect_ident()?;
                let mut tile = DclTile {
                    name: Some(name),
                    base,
                    attrs: Vec::new(),
                    children: Vec::new(),
                    line,
                };
                if matches!(p.peek().map(|t| &t.kind), Some(TokenKind::LBrace)) {
                    p.parse_tile_body(&mut tile.attrs, &mut tile.children)?;
                }
                if matches!(p.peek().map(|t| &t.kind), Some(TokenKind::Semicolon)) {
                    p.bump();
                }
                out.definitions.push(tile);
            }
            other => {
                return Err(format!(
                    "Unexpected top-level token {other:?} at line {}, col {}",
                    tok.line, tok.col
                ));
            }
        }
    }

    Ok(())
}

fn resolve_include(
    inc_path: &str,
    base_dir: Option<&Path>,
    include_dirs: &[PathBuf],
) -> Option<PathBuf> {
    // The including file's folder first, then the search folders; the path
    // as written (relative to the working folder) last.
    base_dir
        .into_iter()
        .chain(include_dirs.iter().map(PathBuf::as_path))
        .map(|dir| dir.join(inc_path))
        .chain(std::iter::once(PathBuf::from(inc_path)))
        .find(|candidate| candidate.is_file())
}
