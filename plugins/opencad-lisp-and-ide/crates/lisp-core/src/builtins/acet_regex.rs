//! CAD Express Tools (`acet-str-replace`) regular expression engine.
//!
//! Implements the POSIX-BRE / Emacs-style grammar used by `acet-str-replace`:
//! - `.` any character
//! - `*` (0+), `+` (1+), `?` (0 or 1), `\{m\}`, `\{m,\}`, `\{m,n\}` greedy quantifiers
//! - `^` start of string, `$` end of string
//! - `[chars]`, `[^chars]`, `[a-z]` character classes (literal `]` first, literal `-` at ends)
//! - `\(` ... `\)` capturing groups (1-indexed; unescaped `(` and `)` are literal)
//! - `\|` alternation
//! - `\1`..`\9` backreferences in both pattern and replacement string (`\0` = full match in replacement)
//! - `\b` / `\B` word boundaries, `\w` / `\W`, `\d` / `\D`, `\s` / `\S`
//! - `\\` and `\c` escaped literals

use crate::error::LispError;

const MAX_MATCH_STEPS: usize = 200_000;
const MAX_QUANTIFIER: usize = 10_000;
const MAX_GROUP_DEPTH: usize = 64;
/// Each node matched inside another takes stack: past this many it is an
/// error, not the end of the program.
const MAX_MATCH_DEPTH: usize = 1_000;

#[derive(Clone, Debug)]
enum CharKind {
    Word,
    NonWord,
    Digit,
    NonDigit,
    Space,
    NonSpace,
}

#[derive(Clone, Debug)]
enum Node {
    Alt(Vec<Vec<Node>>),
    Group(usize, Vec<Node>),
    Repeat {
        atom: Box<Node>,
        min: usize,
        max: Option<usize>,
    },
    Dot,
    Literal(char),
    Class {
        negated: bool,
        ranges: Vec<(char, char)>,
    },
    AnchorStart,
    AnchorEnd,
    WordBoundary(bool),
    CharClass(CharKind),
    Backref(usize),
}

struct Parser<'a> {
    chars: Vec<char>,
    pos: usize,
    next_group: usize,
    group_depth: usize,
    _marker: std::marker::PhantomData<&'a str>,
}

impl<'a> Parser<'a> {
    fn new(pattern: &'a str) -> Self {
        Self {
            chars: pattern.chars().collect(),
            pos: 0,
            next_group: 1,
            group_depth: 0,
            _marker: std::marker::PhantomData,
        }
    }

    fn peek(&self) -> Option<char> {
        self.chars.get(self.pos).copied()
    }

    fn peek2(&self) -> Option<(char, char)> {
        Some((*self.chars.get(self.pos)?, *self.chars.get(self.pos + 1)?))
    }

    fn next_char(&mut self) -> Option<char> {
        let c = self.chars.get(self.pos).copied()?;
        self.pos += 1;
        Some(c)
    }

    fn parse(&mut self) -> Result<(Vec<Node>, usize), LispError> {
        let nodes = self.parse_alt(false)?;
        let total_groups = self.next_group - 1;
        validate_backrefs(&nodes, total_groups)?;
        Ok((nodes, total_groups))
    }

    fn parse_alt(&mut self, in_group: bool) -> Result<Vec<Node>, LispError> {
        let mut branches = Vec::new();
        branches.push(self.parse_seq(in_group)?);
        while self.peek2() == Some(('\\', '|')) {
            self.pos += 2;
            branches.push(self.parse_seq(in_group)?);
        }
        if branches.len() == 1 {
            Ok(branches.pop().unwrap())
        } else {
            Ok(vec![Node::Alt(branches)])
        }
    }

    fn parse_seq(&mut self, in_group: bool) -> Result<Vec<Node>, LispError> {
        let mut seq: Vec<Node> = Vec::new();
        while let Some(c) = self.peek() {
            if c == '\\' {
                match self.peek2() {
                    Some(('\\', ')')) => {
                        if in_group {
                            return Ok(seq);
                        }
                        return Err(LispError::Eval(
                            "acet-str-replace: unmatched '\\)' in regular expression".into(),
                        ));
                    }
                    Some(('\\', '|')) => return Ok(seq),
                    Some(('\\', '{')) => {
                        if seq.last().is_none_or(|n| {
                            matches!(n, Node::AnchorStart | Node::AnchorEnd | Node::WordBoundary(_))
                        }) {
                            return Err(LispError::Eval(
                                "acet-str-replace: nothing to repeat before '\\{'".into(),
                            ));
                        }
                        let atom = seq.pop().unwrap();
                        let (min, max) = self.parse_braced_quantifier()?;
                        seq.push(Node::Repeat {
                            atom: Box::new(atom),
                            min,
                            max,
                        });
                        continue;
                    }
                    _ => {}
                }
            }

            // Postfix quantifiers apply to the preceding atom (POSIX BRE treats a
            // leading `*`/`+`/`?` at the start of a branch as a literal char).
            if matches!(c, '*' | '+' | '?') && !seq.is_empty() {
                if let Some(last) = seq.last() {
                    if !matches!(last, Node::AnchorStart | Node::AnchorEnd | Node::WordBoundary(_)) {
                        self.pos += 1;
                        let atom = seq.pop().unwrap();
                        let (min, max) = match c {
                            '*' => (0, None),
                            '+' => (1, None),
                            '?' => (0, Some(1)),
                            _ => unreachable!(),
                        };
                        seq.push(Node::Repeat {
                            atom: Box::new(atom),
                            min,
                            max,
                        });
                        continue;
                    }
                }
            }

            let at_branch_start = seq.is_empty();
            let atom = self.parse_atom(at_branch_start)?;
            seq.push(atom);
        }
        if in_group {
            return Err(LispError::Eval(
                "acet-str-replace: unclosed '\\(' in regular expression".into(),
            ));
        }
        Ok(seq)
    }

    fn parse_atom(&mut self, at_branch_start: bool) -> Result<Node, LispError> {
        let c = self.next_char().ok_or_else(|| {
            LispError::Eval("acet-str-replace: unexpected end of regular expression".into())
        })?;
        match c {
            '.' => Ok(Node::Dot),
            '^' => {
                if at_branch_start {
                    Ok(Node::AnchorStart)
                } else {
                    Ok(Node::Literal('^'))
                }
            }
            '$' => {
                let at_branch_end = self.peek().is_none()
                    || matches!(self.peek2(), Some(('\\', ')') | ('\\', '|')));
                if at_branch_end {
                    Ok(Node::AnchorEnd)
                } else {
                    Ok(Node::Literal('$'))
                }
            }
            '[' => self.parse_class(),
            '\\' => {
                let esc = self.next_char().ok_or_else(|| {
                    LispError::Eval(
                        "acet-str-replace: trailing '\\' in regular expression".into(),
                    )
                })?;
                match esc {
                    '(' => {
                        if self.group_depth >= MAX_GROUP_DEPTH {
                            return Err(LispError::Eval(
                                "acet-str-replace: regular expression group nesting too deep".into(),
                            ));
                        }
                        let id = self.next_group;
                        self.next_group += 1;
                        self.group_depth += 1;
                        let inner = self.parse_alt(true)?;
                        self.group_depth -= 1;
                        if self.peek2() != Some(('\\', ')')) {
                            return Err(LispError::Eval(
                                "acet-str-replace: unclosed '\\(' in regular expression".into(),
                            ));
                        }
                        self.pos += 2;
                        Ok(Node::Group(id, inner))
                    }
                    '1'..='9' => Ok(Node::Backref((esc as u8 - b'0') as usize)),
                    'b' => Ok(Node::WordBoundary(true)),
                    'B' => Ok(Node::WordBoundary(false)),
                    'w' => Ok(Node::CharClass(CharKind::Word)),
                    'W' => Ok(Node::CharClass(CharKind::NonWord)),
                    'd' => Ok(Node::CharClass(CharKind::Digit)),
                    'D' => Ok(Node::CharClass(CharKind::NonDigit)),
                    's' => Ok(Node::CharClass(CharKind::Space)),
                    'S' => Ok(Node::CharClass(CharKind::NonSpace)),
                    other => Ok(Node::Literal(other)),
                }
            }
            other => Ok(Node::Literal(other)),
        }
    }

    fn parse_class(&mut self) -> Result<Node, LispError> {
        let negated = if self.peek() == Some('^') {
            self.pos += 1;
            true
        } else {
            false
        };
        let mut ranges = Vec::new();
        let mut first = true;
        while let Some(c) = self.next_char() {
            if c == ']' && !first {
                return Ok(Node::Class { negated, ranges });
            }
            first = false;
            let start = if c == '\\' {
                self.next_char().ok_or_else(|| {
                    LispError::Eval(
                        "acet-str-replace: unclosed character class '[' in regular expression"
                            .into(),
                    )
                })?
            } else {
                c
            };
            if self.peek() == Some('-')
                && self.chars.get(self.pos + 1).is_some_and(|&nc| nc != ']')
            {
                self.pos += 1; // consume '-'
                let end_raw = self.next_char().ok_or_else(|| {
                    LispError::Eval(
                        "acet-str-replace: unclosed character class '[' in regular expression"
                            .into(),
                    )
                })?;
                let end = if end_raw == '\\' {
                    self.next_char().ok_or_else(|| {
                        LispError::Eval(
                            "acet-str-replace: unclosed character class '[' in regular expression"
                                .into(),
                        )
                    })?
                } else {
                    end_raw
                };
                if start > end {
                    return Err(LispError::Eval(format!(
                        "acet-str-replace: invalid character range '{start}-{end}'"
                    )));
                }
                ranges.push((start, end));
            } else {
                ranges.push((start, start));
            }
        }
        Err(LispError::Eval(
            "acet-str-replace: unclosed character class '[' in regular expression".into(),
        ))
    }

    fn parse_braced_quantifier(&mut self) -> Result<(usize, Option<usize>), LispError> {
        self.pos += 2; // consume '\{'
        let mut buf = String::new();
        loop {
            if self.peek2() == Some(('\\', '}')) {
                self.pos += 2;
                break;
            }
            match self.next_char() {
                Some(c) => buf.push(c),
                None => {
                    return Err(LispError::Eval(
                        "acet-str-replace: unclosed '\\{' quantifier in regular expression".into(),
                    ))
                }
            }
        }
        if let Some((lo_s, hi_s)) = buf.split_once(',') {
            let min: usize = lo_s.parse().map_err(|_| {
                LispError::Eval(format!(
                    "acet-str-replace: invalid quantifier '\\{{{buf}\\}}'"
                ))
            })?;
            if min > MAX_QUANTIFIER {
                return Err(LispError::Eval(format!(
                    "acet-str-replace: quantifier '\\{{{buf}\\}}' exceeds limit"
                )));
            }
            let max = if hi_s.is_empty() {
                None
            } else {
                let m: usize = hi_s.parse().map_err(|_| {
                    LispError::Eval(format!(
                        "acet-str-replace: invalid quantifier '\\{{{buf}\\}}'"
                    ))
                })?;
                if m < min || m > MAX_QUANTIFIER {
                    return Err(LispError::Eval(format!(
                        "acet-str-replace: invalid quantifier '\\{{{buf}\\}}'"
                    )));
                }
                Some(m)
            };
            Ok((min, max))
        } else {
            let exact: usize = buf.parse().map_err(|_| {
                LispError::Eval(format!(
                    "acet-str-replace: invalid quantifier '\\{{{buf}\\}}'"
                ))
            })?;
            if exact > MAX_QUANTIFIER {
                return Err(LispError::Eval(format!(
                    "acet-str-replace: quantifier '\\{{{buf}\\}}' exceeds limit"
                )));
            }
            Ok((exact, Some(exact)))
        }
    }
}

fn validate_backrefs(nodes: &[Node], total_groups: usize) -> Result<(), LispError> {
    for node in nodes {
        match node {
            Node::Backref(n) if *n > total_groups => {
                return Err(LispError::Eval(format!(
                    "acet-str-replace: invalid backreference '\\{n}' (only {total_groups} group(s))"
                )));
            }
            Node::Group(_, inner) => validate_backrefs(inner, total_groups)?,
            Node::Alt(branches) => {
                for b in branches {
                    validate_backrefs(b, total_groups)?;
                }
            }
            Node::Repeat { atom, .. } => validate_backrefs(std::slice::from_ref(atom), total_groups)?,
            _ => {}
        }
    }
    Ok(())
}

#[inline]
fn fold_char(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[inline]
fn chars_eq(a: char, b: char, ignore_case: bool) -> bool {
    if ignore_case {
        fold_char(a) == fold_char(b)
    } else {
        a == b
    }
}

#[inline]
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn char_in_class(c: char, negated: bool, ranges: &[(char, char)], ignore_case: bool) -> bool {
    let matched = ranges.iter().any(|&(lo, hi)| {
        if !ignore_case {
            c >= lo && c <= hi
        } else {
            let cl = fold_char(c);
            let cu = c.to_uppercase().next().unwrap_or(c);
            (c >= lo && c <= hi) || (cl >= lo && cl <= hi) || (cu >= lo && cu <= hi)
        }
    });
    if negated { !matched } else { matched }
}

fn char_matches_kind(c: char, kind: &CharKind) -> bool {
    match kind {
        CharKind::Word => is_word_char(c),
        CharKind::NonWord => !is_word_char(c),
        CharKind::Digit => c.is_ascii_digit(),
        CharKind::NonDigit => !c.is_ascii_digit(),
        CharKind::Space => c.is_whitespace(),
        CharKind::NonSpace => !c.is_whitespace(),
    }
}

type Captures = Vec<Option<(usize, usize)>>;

struct Matcher<'a> {
    text: &'a [char],
    ignore_case: bool,
    steps: usize,
    depth: usize,
}

impl<'a> Matcher<'a> {
    fn tick(&mut self) -> Result<(), LispError> {
        self.steps += 1;
        if self.steps > MAX_MATCH_STEPS {
            Err(LispError::Eval(
                "acet-str-replace: regular expression exceeded complexity limit".into(),
            ))
        } else {
            Ok(())
        }
    }

    /// Whether the character at `pos` is one `node` matches; `None` for a node
    /// that is not a single character.
    fn matches_char(&self, node: &Node, pos: usize) -> Option<bool> {
        let c = self.text.get(pos).copied();
        Some(match node {
            Node::Dot => c.is_some(),
            Node::Literal(ch) => c.is_some_and(|c| chars_eq(c, *ch, self.ignore_case)),
            Node::Class { negated, ranges } => {
                c.is_some_and(|c| char_in_class(c, *negated, ranges, self.ignore_case))
            }
            Node::CharClass(kind) => c.is_some_and(|c| char_matches_kind(c, kind)),
            _ => return None,
        })
    }

    /// Matches `seq` at `pos` and then invokes `cont` with the resulting `(end_pos, captures)`.
    fn match_seq(
        &mut self,
        seq: &[Node],
        pos: usize,
        caps: &mut Captures,
        cont: &mut dyn FnMut(&mut Self, usize, &mut Captures) -> Result<Option<(usize, Captures)>, LispError>,
    ) -> Result<Option<(usize, Captures)>, LispError> {
        self.tick()?;
        let Some((first, rest)) = seq.split_first() else {
            return cont(self, pos, caps);
        };
        let mut next_cont =
            |m: &mut Self, next_pos: usize, c: &mut Captures| m.match_seq(rest, next_pos, c, cont);
        if self.depth >= MAX_MATCH_DEPTH {
            return Err(LispError::Eval(
                "acet-str-replace: regular expression exceeded complexity limit".into(),
            ));
        }
        self.depth += 1;
        let found = self.match_node(first, pos, caps, &mut next_cont);
        self.depth -= 1;
        found
    }

    fn match_node(
        &mut self,
        node: &Node,
        pos: usize,
        caps: &mut Captures,
        cont: &mut dyn FnMut(&mut Self, usize, &mut Captures) -> Result<Option<(usize, Captures)>, LispError>,
    ) -> Result<Option<(usize, Captures)>, LispError> {
        self.tick()?;
        if let Some(matched) = self.matches_char(node, pos) {
            return if matched { cont(self, pos + 1, caps) } else { Ok(None) };
        }
        self.match_node_at(node, pos, caps, cont)
    }

    fn match_node_at(
        &mut self,
        node: &Node,
        pos: usize,
        caps: &mut Captures,
        cont: &mut dyn FnMut(&mut Self, usize, &mut Captures) -> Result<Option<(usize, Captures)>, LispError>,
    ) -> Result<Option<(usize, Captures)>, LispError> {
        match node {
            Node::AnchorStart => {
                if pos == 0 {
                    cont(self, pos, caps)
                } else {
                    Ok(None)
                }
            }
            Node::AnchorEnd => {
                if pos == self.text.len() {
                    cont(self, pos, caps)
                } else {
                    Ok(None)
                }
            }
            Node::WordBoundary(is_boundary) => {
                let left = pos > 0 && is_word_char(self.text[pos - 1]);
                let right = pos < self.text.len() && is_word_char(self.text[pos]);
                if (left != right) == *is_boundary {
                    cont(self, pos, caps)
                } else {
                    Ok(None)
                }
            }
            Node::Backref(idx) => {
                let Some(Some((gs, ge))) = caps.get(*idx).copied() else {
                    return Ok(None);
                };
                let glen = ge - gs;
                if pos + glen > self.text.len() {
                    return Ok(None);
                }
                for i in 0..glen {
                    if !chars_eq(self.text[pos + i], self.text[gs + i], self.ignore_case) {
                        return Ok(None);
                    }
                }
                cont(self, pos + glen, caps)
            }
            Node::Group(id, inner) => {
                let saved = caps.clone();
                let mut finish = |m: &mut Self, end_pos: usize, c: &mut Captures| {
                    let prev_slot = c[*id];
                    c[*id] = Some((pos, end_pos));
                    let res = cont(m, end_pos, c)?;
                    if res.is_some() {
                        return Ok(res);
                    }
                    c[*id] = prev_slot;
                    Ok(None)
                };
                let res = self.match_seq(inner, pos, caps, &mut finish)?;
                if res.is_none() {
                    *caps = saved;
                }
                Ok(res)
            }
            Node::Alt(branches) => {
                let saved = caps.clone();
                for branch in branches {
                    let res = self.match_seq(branch, pos, caps, cont)?;
                    if res.is_some() {
                        return Ok(res);
                    }
                    *caps = saved.clone();
                }
                Ok(None)
            }
            Node::Repeat { atom, min, max } => {
                if self.matches_char(atom, pos).is_some() {
                    self.match_char_run(atom, *min, *max, pos, caps, cont)
                } else {
                    self.match_repeat(atom, *min, *max, 0, pos, caps, cont)
                }
            }
            // `match_node` has matched these.
            Node::Dot | Node::Literal(_) | Node::Class { .. } | Node::CharClass(_) => Ok(None),
        }
    }

    /// A repeated single character, longest run first. Counted in a loop: `.*`
    /// over a long text would otherwise take stack for each character.
    fn match_char_run(
        &mut self,
        atom: &Node,
        min: usize,
        max: Option<usize>,
        pos: usize,
        caps: &mut Captures,
        cont: &mut dyn FnMut(&mut Self, usize, &mut Captures) -> Result<Option<(usize, Captures)>, LispError>,
    ) -> Result<Option<(usize, Captures)>, LispError> {
        let mut count = 0;
        while max.is_none_or(|m| count < m) && self.matches_char(atom, pos + count) == Some(true) {
            self.tick()?;
            count += 1;
        }
        loop {
            if count < min {
                return Ok(None);
            }
            if let Some(found) = cont(self, pos + count, caps)? {
                return Ok(Some(found));
            }
            if count == 0 {
                return Ok(None);
            }
            count -= 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn match_repeat(
        &mut self,
        atom: &Node,
        min: usize,
        max: Option<usize>,
        count: usize,
        pos: usize,
        caps: &mut Captures,
        cont: &mut dyn FnMut(&mut Self, usize, &mut Captures) -> Result<Option<(usize, Captures)>, LispError>,
    ) -> Result<Option<(usize, Captures)>, LispError> {
        self.tick()?;
        let can_more = max.map_or(true, |m| count < m);
        if can_more {
            let saved = caps.clone();
            let mut after_one = |m: &mut Self, next_pos: usize, c: &mut Captures| {
                // Guard against infinite loops on zero-width repeated atoms.
                if next_pos == pos && count >= min {
                    return cont(m, next_pos, c);
                }
                m.match_repeat(atom, min, max, count + 1, next_pos, c, cont)
            };
            if let Some(found) = self.match_node(atom, pos, caps, &mut after_one)? {
                return Ok(Some(found));
            }
            *caps = saved;
        }
        if count >= min {
            cont(self, pos, caps)
        } else {
            Ok(None)
        }
    }
}

fn expand_replacement(repl: &str, text: &[char], m_start: usize, m_end: usize, caps: &Captures) -> String {
    let mut out = String::with_capacity(repl.len());
    let mut chars = repl.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.peek().copied() {
                Some('\\') => {
                    chars.next();
                    out.push('\\');
                }
                Some('0') => {
                    chars.next();
                    out.extend(&text[m_start..m_end]);
                }
                Some(d @ '1'..='9') => {
                    chars.next();
                    let idx = (d as u8 - b'0') as usize;
                    if let Some(Some((s, e))) = caps.get(idx).copied() {
                        out.extend(&text[s..e]);
                    }
                }
                _ => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Runs CAD Express Tools regex search-and-replace (`acet-str-replace` with `reg-exp` non-nil).
pub(crate) fn replace_regex(
    pattern: &str,
    repl: &str,
    text: &str,
    ignore_case: bool,
    max_count: Option<usize>,
) -> Result<String, LispError> {
    if pattern.is_empty() {
        return Ok(text.to_string());
    }
    let (nodes, num_groups) = Parser::new(pattern).parse()?;
    let text_chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut pos = 0usize;
    let mut replaced = 0usize;

    while pos <= text_chars.len() {
        if max_count.is_some_and(|lim| replaced >= lim) {
            out.extend(&text_chars[pos..]);
            break;
        }
        let mut caps: Captures = vec![None; num_groups + 1];
        let mut matcher = Matcher {
            text: &text_chars,
            ignore_case,
            steps: 0,
            depth: 0,
        };
        let mut done = |_m: &mut Matcher, end_pos: usize, c: &mut Captures| {
            Ok(Some((end_pos, c.clone())))
        };
        if let Some((end_pos, final_caps)) = matcher.match_seq(&nodes, pos, &mut caps, &mut done)? {
            out.push_str(&expand_replacement(repl, &text_chars, pos, end_pos, &final_caps));
            replaced += 1;
            if end_pos > pos {
                pos = end_pos;
            } else if pos < text_chars.len() {
                // Zero-width match: emit current char and advance so we never loop forever.
                out.push(text_chars[pos]);
                pos += 1;
            } else {
                break;
            }
        } else if pos < text_chars.len() {
            out.push(text_chars[pos]);
            pos += 1;
        } else {
            break;
        }
    }
    Ok(out)
}
