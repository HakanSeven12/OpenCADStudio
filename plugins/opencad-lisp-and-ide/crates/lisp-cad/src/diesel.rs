//! DIESEL, the string expression language of `menucmd`: `$(function,argument,...)` inside text.

/// What an expression needs from the drawing and from LISP.
pub trait DieselHost {
    /// The value of a system variable as text.
    fn variable(&mut self, name: &str) -> Option<String>;
    /// `rtos` or `angtos` of `args`.
    fn number_text(&mut self, function: &str, args: &[f64]) -> Option<String>;
}

/// `text` with every `$(...)` in it replaced by its value. An expression that cannot be
/// evaluated leaves a mark: `$?`, `$(name)??` or `$(name,??)`.
pub fn evaluate(text: &str, host: &mut dyn DieselHost) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("$(") {
        out.push_str(&rest[..start]);
        let inner = &rest[start + 2..];
        let Some(end) = closing_paren(inner) else {
            out.push_str("$?");
            return out;
        };
        out.push_str(&call(&inner[..end], host));
        rest = &inner[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Where the `)` is that closes the expression `text` is the inside of.
fn closing_paren(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut quoted = false;
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted && depth == 0 => return Some(i),
            ')' if !quoted => depth -= 1,
            _ => {}
        }
    }
    None
}

/// The arguments between the commas that are in no quotes and no inner expression.
fn split_arguments(text: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let (mut from, mut depth, mut quoted) = (0, 0, false);
    for (i, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted => depth -= 1,
            ',' if !quoted && depth == 0 => {
                parts.push(&text[from..i]);
                from = i + 1;
            }
            _ => {}
        }
    }
    parts.push(&text[from..]);
    parts
}

/// The value of one argument: quoted parts are literal, `""` in them is a quote.
fn argument(text: &str, host: &mut dyn DieselHost) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(open) = find_unnested_quote(rest) {
        out.push_str(&evaluate(&rest[..open], host));
        rest = &rest[open + 1..];
        loop {
            let Some(close) = rest.find('"') else {
                out.push_str(rest);
                return out;
            };
            out.push_str(&rest[..close]);
            rest = &rest[close + 1..];
            match rest.strip_prefix('"') {
                Some(more) => {
                    out.push('"');
                    rest = more;
                }
                None => break,
            }
        }
    }
    out.push_str(&evaluate(rest, host));
    out
}

/// The first quote that is not inside an inner expression.
fn find_unnested_quote(text: &str) -> Option<usize> {
    let mut depth = 0;
    let mut quoted = false;
    for (i, c) in text.char_indices() {
        match c {
            '"' if depth == 0 => return Some(i),
            '"' => quoted = !quoted,
            '(' if !quoted => depth += 1,
            ')' if !quoted && depth > 0 => depth -= 1,
            _ => {}
        }
    }
    None
}

fn call(inner: &str, host: &mut dyn DieselHost) -> String {
    let parts = split_arguments(inner);
    let name = parts[0].trim().to_ascii_lowercase();
    match value_of(&name, &parts[1..], host) {
        Ok(Some(value)) => value,
        Ok(None) => format!("$({name},??)"),
        Err(UnknownFunction) => format!("$({name})??"),
    }
}

struct UnknownFunction;

/// `None`: the arguments do not fit the function.
fn value_of(
    name: &str,
    raw: &[&str],
    host: &mut dyn DieselHost,
) -> Result<Option<String>, UnknownFunction> {
    // Only the branch that is taken is evaluated.
    if name == "if" {
        if !(2..=3).contains(&raw.len()) {
            return Ok(None);
        }
        let Some(test) = number(&argument(raw[0], host)) else {
            return Ok(None);
        };
        let branch = if test != 0.0 { raw.get(1) } else { raw.get(2) };
        return Ok(Some(branch.map(|text| argument(text, host)).unwrap_or_default()));
    }
    let args: Vec<String> = raw.iter().map(|text| argument(text, host)).collect();
    let numbers = || args.iter().map(|arg| number(arg)).collect::<Option<Vec<f64>>>();
    let compare = |test: fn(f64, f64) -> bool| match numbers()?[..] {
        [a, b] => Some(truth(test(a, b))),
        _ => None,
    };
    let fold = |step: fn(f64, f64) -> f64| numbers()?.into_iter().reduce(step).map(number_string);
    let bits = |step: fn(i64, i64) -> i64| {
        let numbers = numbers()?.into_iter().map(|n| n as i64);
        numbers.reduce(step).map(|n| n.to_string())
    };
    let whole = |i: usize| args.get(i).and_then(|arg| number(arg)).filter(|n| *n >= 0.0).map(|n| n as usize);
    Ok(match (name, args.len()) {
        ("+", _) => fold(|a, b| a + b),
        ("-", _) => fold(|a, b| a - b),
        ("*", _) => fold(|a, b| a * b),
        ("/", _) => match numbers() {
            Some(n) if n.iter().skip(1).all(|n| *n != 0.0) => fold(|a, b| a / b),
            _ => None,
        },
        ("=", _) => compare(|a, b| a == b),
        ("!=", _) => compare(|a, b| a != b),
        ("<", _) => compare(|a, b| a < b),
        (">", _) => compare(|a, b| a > b),
        ("<=", _) => compare(|a, b| a <= b),
        (">=", _) => compare(|a, b| a >= b),
        ("and", _) => bits(|a, b| a & b),
        ("or", _) => bits(|a, b| a | b),
        ("xor", _) => bits(|a, b| a ^ b),
        ("eq", 2) => Some(truth(args[0] == args[1])),
        ("eval", 1) => Some(evaluate(&args[0], host)),
        ("fix", 1) => number(&args[0]).map(|n| number_string(n.trunc())),
        ("getenv", 1) => Some(lisp_core::builtins::io::get_env_var(args[0].trim()).unwrap_or_default()),
        ("getvar", 1) => host.variable(args[0].trim()),
        ("index", 2) => whole(0).map(|i| args[1].split(',').nth(i).unwrap_or_default().to_string()),
        ("nth", 2..) => whole(0).and_then(|i| args.get(i.checked_add(1)?).cloned()),
        ("strlen", 1) => Some(args[0].chars().count().to_string()),
        ("upper", 1) => Some(args[0].to_uppercase()),
        ("substr", 2 | 3) => whole(1).filter(|start| *start > 0).and_then(|start| {
            let count = if args.len() == 3 { whole(2)? } else { usize::MAX };
            Some(args[0].chars().skip(start - 1).take(count).collect())
        }),
        ("rtos" | "angtos", 1..=3) => numbers().and_then(|n| host.number_text(name, &n)),
        ("edtime", 2) => number(&args[0]).and_then(|date| {
            let date = if date == 0.0 { number(&host.variable("DATE")?)? } else { date };
            Some(format_date(date, &args[1]))
        }),
        (
            "eq" | "eval" | "fix" | "getenv" | "getvar" | "index" | "nth" | "strlen" | "upper" | "substr"
            | "rtos" | "angtos" | "edtime",
            _,
        ) => None,
        _ => return Err(UnknownFunction),
    })
}

fn number(text: &str) -> Option<f64> {
    text.trim().parse().ok().filter(|n: &f64| n.is_finite())
}

fn truth(value: bool) -> String {
    if value { "1" } else { "0" }.to_string()
}

/// At most 12 significant digits, with no trailing zeros.
fn number_string(value: f64) -> String {
    let rounded = format!("{value:.11e}").parse().unwrap_or(value);
    // not "-0"
    (rounded + 0.0).to_string()
}

/// The day number the DATE variable has for 1970-01-01.
const UNIX_EPOCH_DAY: i64 = 2_440_588;
const MS_PER_DAY: i64 = 86_400_000;

/// The DATE variable's form of a time: the Julian day, and the part of it since midnight.
pub fn date_value(year: i64, month: i64, day: i64, ms_of_day: i64) -> f64 {
    // Days from civil, proleptic Gregorian calendar.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let days = era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468;
    (days + UNIX_EPOCH_DAY) as f64 + ms_of_day as f64 / MS_PER_DAY as f64
}

/// Year, month, day and milliseconds since midnight of a DATE value.
fn civil(date: f64) -> (i64, i64, i64, i64) {
    let total = (date * MS_PER_DAY as f64).round() as i64;
    let z = total.div_euclid(MS_PER_DAY) - UNIX_EPOCH_DAY + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, doy - (153 * mp + 2) / 5 + 1, total.rem_euclid(MS_PER_DAY))
}

/// `date` (a DATE value) in the words of an `edtime` picture such as `DD.MO.YYYY HH:MM`.
pub fn format_date(date: f64, picture: &str) -> String {
    const MONTHS: [&str; 12] = [
        "January", "February", "March", "April", "May", "June", "July", "August", "September", "October",
        "November", "December",
    ];
    const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
    const CODES: [&str; 18] = [
        "yyyy", "yy", "month", "mon", "mo", "msec", "mm", "m", "dddd", "ddd", "dd", "d", "hh", "h", "ss",
        "am/pm", "a/p", "",
    ];

    let (year, month, day, ms) = civil(date);
    let weekday = DAYS[((date * MS_PER_DAY as f64).round() as i64).div_euclid(MS_PER_DAY).rem_euclid(7) as usize];
    let month_name = MONTHS[(month - 1) as usize];
    let hour24 = ms / 3_600_000;
    let lower = picture.to_ascii_lowercase();
    let hour = if lower.contains("am/pm") || lower.contains("a/p") { (hour24 + 11) % 12 + 1 } else { hour24 };

    let mut out = String::new();
    let mut i = 0;
    while i < picture.len() {
        let rest = &lower[i..];
        let code = CODES.into_iter().find(|code| rest.starts_with(code)).unwrap_or_default();
        // One letter is a code only where no word goes on.
        let in_word = code.len() == 1 && rest[1..].starts_with(|c: char| c.is_ascii_alphabetic());
        let half = |am: &str, pm: &str| {
            let text = if hour24 < 12 { am } else { pm };
            if picture[i..].starts_with('A') { text.to_ascii_uppercase() } else { text.to_string() }
        };
        let text = match code {
            _ if in_word => String::new(),
            "yyyy" => format!("{year:04}"),
            "yy" => format!("{:02}", year.rem_euclid(100)),
            "month" => month_name.to_string(),
            "mon" => month_name[..3].to_string(),
            "mo" => format!("{month:02}"),
            "m" => month.to_string(),
            "dddd" => weekday.to_string(),
            "ddd" => weekday[..3].to_string(),
            "dd" => format!("{day:02}"),
            "d" => day.to_string(),
            "hh" => format!("{hour:02}"),
            "h" => hour.to_string(),
            "mm" => format!("{:02}", ms / 60_000 % 60),
            "ss" => format!("{:02}", ms / 1000 % 60),
            "msec" => format!("{:03}", ms % 1000),
            "am/pm" => half("am", "pm"),
            "a/p" => half("a", "p"),
            _ => String::new(),
        };
        if text.is_empty() {
            let c = picture[i..].chars().next().unwrap_or_default();
            out.push(c);
            i += c.len_utf8();
        } else {
            out.push_str(&text);
            i += code.len();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Host;

    impl DieselHost for Host {
        fn variable(&mut self, name: &str) -> Option<String> {
            match name.to_ascii_uppercase().as_str() {
                "DATE" => Some(date_value(2026, 12, 2, 23 * 3_600_000 + 5 * 60_000 + 9_000).to_string()),
                "CLAYER" => Some("WALLS".to_string()),
                _ => None,
            }
        }

        fn number_text(&mut self, _: &str, args: &[f64]) -> Option<String> {
            Some(format!("{:.*}", args.get(2).map_or(4, |n| *n as usize), args[0]))
        }
    }

    #[test]
    fn expressions_are_evaluated() {
        for (text, value) in [
            ("plain, text", "plain, text"),
            ("Layer: $(getvar,clayer)!", "Layer: WALLS!"),
            ("$(+,1,2,3.5) $(-,5,2) $(*,2,3) $(/,10,4)", "6.5 3 6 2.5"),
            ("$(+,0.1,0.2)", "0.3"),
            ("$(if,$(=,1,1),yes,no) $(if,0,yes,no)|$(if,0,yes)", "yes no|"),
            // the branch that is not taken is not evaluated
            ("$(if,1,ok,$(nosuch,1))", "ok"),
            ("$(eq,a,a) $(eq,a,b) $(and,6,3) $(or,6,3) $(xor,6,3)", "1 0 2 7 5"),
            ("$(fix,3.9) $(strlen,abcd) $(upper,abc)", "3 4 ABC"),
            ("$(substr,abcdef,2,3) $(substr,abcdef,4)", "bcd def"),
            ("$(nth,1,a,b,c) $(index,2,\"x,y,z\")", "b z"),
            ("$(strlen,\"a,b)\") $(upper,\"say \"\"hi\"\"\")", "4 SAY \"HI\""),
            ("$(rtos,3.14159,2,2)", "3.14"),
            ("$(eval,\"$(+,1,2)\")", "3"),
            ("$(nosuch,1)", "$(nosuch)??"),
            ("$(/,1,0) $(strlen)", "$(/,??) $(strlen,??)"),
            ("a $(+,1,2", "a $?"),
        ] {
            assert_eq!(evaluate(text, &mut Host), value, "{text}");
        }
    }

    #[test]
    fn dates_are_formatted() {
        for (text, value) in [
            ("$(edtime,0,yyyy-mo-dd)", "2026-12-02"),
            ("$(edtime,$(getvar,date),DD.MO.YYYY HH:MM:SS)", "02.12.2026 23:05:09"),
            ("$(edtime,0,\"dddd, d month yyyy\")", "Wednesday, 2 December 2026"),
            ("$(edtime,0,DDD MON D YY h:mmam/pm)", "Wed Dec 2 26 11:05pm"),
            ("$(edtime,2451544.91568287,DDD YYYY-M-D HH:MM:SS)", "Fri 1999-12-31 21:58:35"),
        ] {
            assert_eq!(evaluate(text, &mut Host), value, "{text}");
        }
        assert_eq!(format_date(date_value(2024, 2, 29, 250), "DD MON YYYY H:MM A/P MSEC"), "29 Feb 2024 12:00 A 250");
        assert_eq!(date_value(1970, 1, 1, MS_PER_DAY / 2), 2_440_588.5);
    }
}
