use crate::ast::Value;
use crate::env::Env;
use crate::error::LispError;
use crate::ast::Symbol;
use super::numfmt;
use std::cell::RefCell;
use std::rc::Rc;

pub fn register(env: &mut Env) {
    env.def_subr("STRCAT", |args, _| {
        let mut s = String::new();
        for arg in args {
            match arg {
                Value::Str(piece) => s.push_str(piece),
                other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
            }
        }
        Ok(Value::Str(s))
    });

    // The reference adds up the lengths of all the strings it gets, in
    // characters as substr counts them; no string gives 0.
    env.def_subr("STRLEN", |args, _| {
        let mut total = 0i64;
        for arg in args {
            match arg {
                Value::Str(s) => total += s.chars().count() as i64,
                other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
            }
        }
        Ok(Value::Int(total))
    });

    env.def_subr("SUBSTR", |args, _| {
        if args.len() < 2 || args.len() > 3 {
            return Err(LispError::WrongArgCount { expected: "2 or 3", actual: args.len() });
        }
        let s = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        // OpenCAD LISP substr is 1-indexed!
        let start_1based = match &args[1] {
            Value::Int(n) => *n,
            other => return Err(LispError::TypeError { expected: "integer start", actual: other.to_string() }),
        };
        if start_1based < 1 {
            return Err(LispError::Eval(format!("bad argument value: positive {start_1based}")));
        }
        if let Some(Value::Int(n)) = args.get(2) {
            if *n < 0 {
                return Err(LispError::Eval(format!("bad argument value: non-negative: {n}")));
            }
        }
        let start_idx = (start_1based - 1) as usize;
        let char_count = s.chars().count();
        if start_idx >= char_count {
            return Ok(Value::Str(String::new()));
        }

        let len = if args.len() == 3 {
            match &args[2] {
                Value::Int(n) => Some(*n.max(&0) as usize),
                other => return Err(LispError::TypeError { expected: "integer length", actual: other.to_string() }),
            }
        } else {
            None
        };

        let sub: String = s
            .chars()
            .skip(start_idx)
            .take(len.unwrap_or(char_count))
            .collect();

        Ok(Value::Str(sub))
    });

    env.def_subr("STRCASE", |args, _| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2", actual: args.len() });
        }
        let s = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        let to_lower = if args.len() == 2 {
            args[1].is_truthy()
        } else {
            false
        };

        if to_lower {
            Ok(Value::Str(s.to_lowercase()))
        } else {
            Ok(Value::Str(s.to_uppercase()))
        }
    });

    // The upper-case form of a string, which scripts load from the express tools.
    env.def_subr("XSTRCASE", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Str(s) => Ok(Value::Str(s.to_uppercase())),
            other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        }
    });

    env.def_subr("ITOA", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Int(n) => Ok(Value::Str(n.to_string())),
            other => Err(LispError::TypeError { expected: "integer", actual: other.to_string() }),
        }
    });

    env.def_subr("ATOI", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Str(s) => Ok(Value::Int(numfmt::atoi(s))),
            other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        }
    });

    env.def_subr("ATOF", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Str(s) => Ok(Value::Real(numfmt::atof(s))),
            other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        }
    });

    // rtos / angtos / distof / angtof take their default mode and precision,
    // and the zero suppression, from the drawing's unit variables.
    env.def_subr("RTOS", |args, env| {
        if args.is_empty() || args.len() > 3 {
            return Err(LispError::WrongArgCount { expected: "1, 2, or 3", actual: args.len() });
        }
        let val = number_arg(&args[0], "number")?;
        let mode = optional_int(args, 1, "rtos mode")?.unwrap_or_else(|| sysvar_int(env, "LUNITS", 2));
        let prec = optional_int(args, 2, "rtos prec")?.unwrap_or_else(|| sysvar_int(env, "LUPREC", 4));
        if prec < 0 {
            return Err(LispError::Eval(format!("bad argument value: rtos prec: {prec}")));
        }
        let zeros = numfmt::Zeros::from_dimzin(sysvar_int(env, "DIMZIN", 0));
        numfmt::rtos(val, mode, prec as usize, zeros).map(Value::Str).map_err(LispError::Eval)
    });

    env.def_subr("ANGTOS", |args, env| {
        if args.is_empty() || args.len() > 3 {
            return Err(LispError::WrongArgCount { expected: "1, 2, or 3", actual: args.len() });
        }
        let rad = number_arg(&args[0], "angle in radians")?;
        let mode = optional_int(args, 1, "angtos mode")?.unwrap_or_else(|| sysvar_int(env, "AUNITS", 0));
        let prec = optional_int(args, 2, "angtos prec")?.unwrap_or_else(|| sysvar_int(env, "AUPREC", 0));
        if prec < 0 {
            return Err(LispError::Eval(format!("bad argument value: angtos prec: {prec}")));
        }
        let rad = if mode == 4 {
            rad
        } else {
            let base = sysvar_real(env, "ANGBASE", 0.0);
            numfmt::relative_angle(rad, base, sysvar_int(env, "ANGDIR", 0) == 1)
        };
        let zeros = numfmt::Zeros::from_dimzin(sysvar_int(env, "DIMZIN", 0));
        numfmt::angtos(rad, mode, prec as usize, zeros).map(Value::Str).map_err(LispError::Eval)
    });

    env.def_subr("ANGTOF", |args, env| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (string [mode])", actual: args.len() });
        }
        let s = match &args[0] {
            Value::Str(s) => s.clone(),
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        let mode = optional_int(args, 1, "angtof mode")?.unwrap_or_else(|| sysvar_int(env, "AUNITS", 0));
        Ok(match numfmt::angtof(&s, mode) {
            Some((rad, true)) => Value::Real(rad),
            Some((rad, false)) => {
                let base = sysvar_real(env, "ANGBASE", 0.0);
                let rad = if sysvar_int(env, "ANGDIR", 0) == 1 { base - rad } else { base + rad };
                Value::Real(rad.rem_euclid(2.0 * std::f64::consts::PI))
            }
            None => Value::Nil,
        })
    });

    env.def_subr("DISTOF", |args, env| {
        if args.is_empty() || args.len() > 2 {
            return Err(LispError::WrongArgCount { expected: "1 or 2 (string [mode])", actual: args.len() });
        }
        let s = match &args[0] {
            Value::Str(s) => s.clone(),
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        let mode = optional_int(args, 1, "distof mode")?.unwrap_or_else(|| sysvar_int(env, "LUNITS", 2));
        Ok(numfmt::distof(&s, mode).map(Value::Real).unwrap_or(Value::Nil))
    });

    env.def_subr("ASCII", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Str(s) => Ok(Value::Int(s.chars().next().map(|c| c as i64).unwrap_or(0))),
            other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        }
    });

    env.def_subr("CHR", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Int(0) => Ok(Value::Str(String::new())),
            Value::Int(n) => {
                let s = u32::try_from(*n)
                    .ok()
                    .and_then(char::from_u32)
                    .filter(|&c| c != '\0')
                    .map(|c| c.to_string())
                    .unwrap_or_default();
                Ok(Value::Str(s))
            }
            other => Err(LispError::TypeError { expected: "integer ASCII code", actual: other.to_string() }),
        }
    });

    env.def_subr("READ", |args, _| {
        if args.len() != 1 { return Err(LispError::WrongArgCount { expected: "1", actual: args.len() }); }
        match &args[0] {
            Value::Str(s) => {
                if s.trim().is_empty() || crate::lexer::tokenize(s).map_err(read_error)?.is_empty() {
                    return Ok(Value::Nil);
                }
                crate::parser::parse_one(s.trim()).map_err(read_error)
            }
            other => Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        }
    });

    env.def_subr("WCMATCH", |args, _| {
        if args.len() != 2 { return Err(LispError::WrongArgCount { expected: "2", actual: args.len() }); }
        let text = match &args[0] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "string", actual: other.to_string() }),
        };
        let pattern = match &args[1] {
            Value::Str(s) => s,
            other => return Err(LispError::TypeError { expected: "pattern string", actual: other.to_string() }),
        };

        if wcmatch(text, pattern) { Ok(Value::T) } else { Ok(Value::Nil) }
    });
}

/// What `read` reports for text it cannot read, in the reference's words.
fn read_error(e: LispError) -> LispError {
    let msg = e.to_string();
    let text = if msg.contains("Unexpected ')'") {
        "extra right paren on input"
    } else if msg.contains("Unterminated string") {
        "malformed string on input"
    } else if msg.contains("Missing ')'") || msg.contains("Unexpected EOF") {
        "malformed list on input"
    } else if msg.contains("'.'") || msg.contains("dotted pair") {
        "misplaced dot on input"
    } else {
        return e;
    };
    LispError::Eval(text.to_string())
}

/// `wcmatch`: `pattern` is a comma-separated list; the text matches when it
/// matches any of them. A leading unescaped `~` negates the entire comma list
/// (matching AutoLISP's `wcmatch`). Case-sensitive unless `fold` is true.
pub(crate) fn wcmatch_with_case(text: &str, pattern: &str, fold: bool) -> bool {
    if let Some(rest) = pattern.strip_prefix('~') {
        if !rest.is_empty() {
            return !split_wc_patterns(rest)
                .iter()
                .any(|pat| wc_single(text, pat, fold));
        }
    }
    split_wc_patterns(pattern)
        .iter()
        .any(|pat| match pat.strip_prefix('~') {
            Some(rest) if !rest.is_empty() => !wc_single(text, rest, fold),
            _ => wc_single(text, pat, fold),
        })
}

pub(crate) fn wcmatch(text: &str, pattern: &str) -> bool {
    wcmatch_with_case(text, pattern, false)
}

/// Split a wildcard list at commas that are not escaped with a backquote and not inside `[...]`.
pub fn split_wc_patterns(pattern: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let p: Vec<char> = pattern.chars().collect();
    let mut i = 0;
    let mut in_class = false;
    let mut class_body_start = 0;
    while i < p.len() {
        let c = p[i];
        match c {
            '`' => {
                out.last_mut().unwrap().push(c);
                i += 1;
                if i < p.len() {
                    out.last_mut().unwrap().push(p[i]);
                    i += 1;
                }
            }
            '[' if !in_class => {
                out.last_mut().unwrap().push(c);
                in_class = true;
                i += 1;
                if i < p.len() && p[i] == '~' {
                    out.last_mut().unwrap().push('~');
                    i += 1;
                }
                class_body_start = i;
            }
            ']' if in_class && i > class_body_start => {
                out.last_mut().unwrap().push(c);
                in_class = false;
                i += 1;
            }
            ',' if !in_class => {
                out.push(String::new());
                i += 1;
            }
            _ => {
                out.last_mut().unwrap().push(c);
                i += 1;
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
enum WcToken {
    Lit(char),
    Any,
    Star,
    Digit,
    Alpha,
    NonAlnum,
    Class { negated: bool, items: Vec<(char, char)> },
}

fn wc_tokens(pattern: &str, fold: bool) -> Vec<WcToken> {
    let f = |c: char| if fold { c.to_uppercase().next().unwrap_or(c) } else { c };
    let p: Vec<char> = pattern.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < p.len() {
        let c = p[i];
        i += 1;
        out.push(match c {
            '`' if i < p.len() => {
                i += 1;
                WcToken::Lit(f(p[i - 1]))
            }
            '*' => WcToken::Star,
            '?' => WcToken::Any,
            '#' => WcToken::Digit,
            '@' => WcToken::Alpha,
            '.' => WcToken::NonAlnum,
            '[' => {
                // A class runs to the next `]`; a `]` right after `[` or `[~` is literal.
                let mut j = i;
                let negated = p.get(j) == Some(&'~');
                if negated {
                    j += 1;
                }
                let body_start = j;
                while j < p.len() {
                    if p[j] == '`' && j + 1 < p.len() {
                        j += 2;
                        continue;
                    }
                    if p[j] == ']' && j > body_start {
                        break;
                    }
                    j += 1;
                }
                if j >= p.len() {
                    WcToken::Lit('[')
                } else {
                    let body = &p[body_start..j];
                    let mut items = Vec::new();
                    let mut k = 0;
                    while k < body.len() {
                        let mut lo = body[k];
                        if lo == '`' && k + 1 < body.len() {
                            k += 1;
                            lo = body[k];
                        }
                        if k + 2 < body.len() && body[k + 1] == '-' {
                            let hi = if body[k + 2] == '`' && k + 3 < body.len() {
                                let ch = body[k + 3];
                                k += 4;
                                ch
                            } else {
                                let ch = body[k + 2];
                                k += 3;
                                ch
                            };
                            items.push((f(lo), f(hi)));
                        } else {
                            items.push((f(lo), f(lo)));
                            k += 1;
                        }
                    }
                    i = j + 1;
                    WcToken::Class { negated, items }
                }
            }
            other => WcToken::Lit(f(other)),
        });
    }
    out
}

fn wc_token_matches(token: &WcToken, c: char) -> bool {
    match token {
        WcToken::Lit(l) => *l == c,
        WcToken::Any => true,
        WcToken::Star => true,
        WcToken::Digit => c.is_ascii_digit(),
        WcToken::Alpha => c.is_alphabetic(),
        WcToken::NonAlnum => !c.is_alphanumeric(),
        WcToken::Class { negated, items } => {
            items.iter().any(|(lo, hi)| (*lo..=*hi).contains(&c)) != *negated
        }
    }
}

/// One wildcard pattern (no comma list, no leading `~`): `*` any run, `?` one
/// character, `#` a digit, `@` a letter, `.` a character that is neither,
/// `[...]` / `[~...]` a class with `a-z` ranges, and a backquote takes the next
/// character literally. `fold` ignores case.
pub fn wc_single(text: &str, pattern: &str, fold: bool) -> bool {
    let tokens = wc_tokens(pattern, fold);
    let t: Vec<char> = if fold {
        text.chars().map(|c| c.to_uppercase().next().unwrap_or(c)).collect()
    } else {
        text.chars().collect()
    };
    let (mut ti, mut pi) = (0, 0);
    let (mut star_pi, mut star_ti) = (None, 0);
    while ti < t.len() {
        if pi < tokens.len() && matches!(tokens[pi], WcToken::Star) {
            star_pi = Some(pi);
            star_ti = ti;
            pi += 1;
        } else if pi < tokens.len() && wc_token_matches(&tokens[pi], t[ti]) {
            ti += 1;
            pi += 1;
        } else if let Some(sp) = star_pi {
            pi = sp + 1;
            star_ti += 1;
            ti = star_ti;
        } else {
            return false;
        }
    }
    while pi < tokens.len() && matches!(tokens[pi], WcToken::Star) {
        pi += 1;
    }
    pi == tokens.len()
}

#[cfg(test)]
mod wcmatch_tests {
    use super::wcmatch;

    #[test]
    fn wcmatch_reads_every_wildcard() {
        assert!(wcmatch("Run - R07", "Run - R##"));
        assert!(!wcmatch("Run - RAB", "Run - R##"));
        assert!(wcmatch("A5", "@#"));
        assert!(wcmatch("A-5", "@.#"));
        assert!(!wcmatch("AB5", "@.#"));
        assert!(wcmatch("B", "[A-Z]"));
        assert!(!wcmatch("b", "[A-Z]"), "case-sensitive");
        assert!(wcmatch("7", "[~A-Z]"));
        assert!(wcmatch("PV12", "PV[0-9]#"));
        assert!(wcmatch("a*b", "a`*b"));
        assert!(!wcmatch("axb", "a`*b"));
        assert!(wcmatch("a,b", "a`,b"));
        assert!(wcmatch("x", "a*,x"));
        assert!(!wcmatch("abc", "~a*"));
        assert!(wcmatch("xbc", "~a*"));
        assert!(wcmatch("test.dwg", "*.dwg"), "`.` matches the dot");
        assert!(wcmatch("LINE123", "LINE*"));
        assert!(wcmatch("", "*"));
    }
}

fn number_arg(v: &Value, expected: &'static str) -> Result<f64, LispError> {
    match v {
        Value::Int(n) => Ok(*n as f64),
        Value::Real(r) => Ok(*r),
        other => Err(LispError::TypeError { expected, actual: other.to_string() }),
    }
}

/// An optional integer argument; nil or a missing argument means "use the default".
fn optional_int(args: &[Value], index: usize, what: &'static str) -> Result<Option<i64>, LispError> {
    match args.get(index) {
        None | Some(Value::Nil) => Ok(None),
        Some(Value::Int(n)) => Ok(Some(*n)),
        Some(other) => Err(LispError::TypeError { expected: what, actual: other.to_string() }),
    }
}

/// A system variable through the host's GETVAR, when one is bound.
fn sysvar(env: &mut Rc<RefCell<Env>>, name: &str) -> Option<Value> {
    let getvar = env.borrow().get(&Symbol::new("GETVAR"))?;
    crate::eval::apply(&getvar, &[Value::Str(name.into())], env).ok()
}

fn sysvar_int(env: &mut Rc<RefCell<Env>>, name: &str, default: i64) -> i64 {
    match sysvar(env, name) {
        Some(Value::Int(n)) => n,
        _ => default,
    }
}

fn sysvar_real(env: &mut Rc<RefCell<Env>>, name: &str, default: f64) -> f64 {
    match sysvar(env, name) {
        Some(Value::Real(r)) => r,
        Some(Value::Int(n)) => n as f64,
        _ => default,
    }
}
