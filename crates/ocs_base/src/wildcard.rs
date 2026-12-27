//! Name patterns as the command line and the filters read them: `*` matches
//! any run of characters (including none) and `?` one character, ignoring
//! case.

/// Case-insensitive name match: `*` matches any run (including empty),
/// `?` matches exactly one char.
pub fn wildcard_match(name: &str, pattern: &str) -> bool {
    wildcard_match_inner(name, pattern, false)
}

/// [`wildcard_match`] where `#` also matches one digit (or a literal `#`), as
/// the selection filters read it.
pub fn wildcard_match_with_digits(name: &str, pattern: &str) -> bool {
    wildcard_match_inner(name, pattern, true)
}

fn wildcard_match_inner(name: &str, pattern: &str, digits: bool) -> bool {
    let n: Vec<char> = name.chars().map(fold_case).collect();
    let p: Vec<char> = pattern.chars().map(fold_case).collect();
    let mut si = 0usize;
    let mut pi = 0usize;
    let mut star: Option<usize> = None;
    let mut match_idx = 0usize;
    while si < n.len() {
        // `*` first: a name may hold a literal `*` (anonymous blocks).
        if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            match_idx = si;
            pi += 1;
        } else if pi < p.len()
            && (p[pi] == '?'
                || p[pi] == n[si]
                || (digits && p[pi] == '#' && n[si].is_ascii_digit()))
        {
            si += 1;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            match_idx += 1;
            si = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// The lowercase of `c` as one character. `İ` lowercases to `i` and a
/// combining dot; keeping both would make it two characters for `?`, and `i`
/// would not match it.
fn fold_case(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// `name` as the patterns compare it: two names are equal here when one, read
/// as a pattern without `*` and `?`, matches the other.
pub fn fold_name(name: &str) -> String {
    name.chars().map(fold_case).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dotted_capital_i_is_one_character() {
        assert!(wildcard_match("İÇ DUVAR", "?ç*"));
        assert!(wildcard_match("KAT İ", "kat ?"));
        assert!(!wildcard_match("KAT İ", "kat ??"));
    }

    #[test]
    fn a_dotted_capital_i_matches_a_small_i() {
        assert!(wildcard_match("İÇ DUVAR", "iç*"));
        assert!(wildcard_match("iç duvar", "İÇ*"));
        assert!(wildcard_match_with_digits("İSKELE 1", "iskele #"));
        assert!(!wildcard_match("İÇ DUVAR", "dış*"));
    }
}
