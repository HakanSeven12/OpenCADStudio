//! Text matching shared by Find and Replace and the text editor's Find and
//! Replace window: case, whole words, wildcards, diacritics and half/full
//! width forms.

/// How a search text is compared.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MatchOptions {
    pub match_case: bool,
    pub whole_words: bool,
    pub wildcards: bool,
    /// On: an accented letter only matches itself. Off: it matches its base
    /// letter.
    pub diacritics: bool,
    /// On: the full-width and half-width forms of a character match each
    /// other. Off: each matches only itself.
    pub half_full: bool,
}

/// A character as the options compare it.
fn folded(c: char, o: &MatchOptions) -> char {
    let mut c = c;
    if o.half_full {
        if ('\u{FF01}'..='\u{FF5E}').contains(&c) {
            c = char::from_u32(c as u32 - 0xFEE0).unwrap_or(c);
        } else if c == '\u{3000}' {
            c = ' ';
        }
    }
    if !o.diacritics {
        c = base_letter(c);
    }
    if !o.match_case {
        c = c.to_lowercase().next().unwrap_or(c);
    }
    c
}

/// The letter without its diacritic, for the Latin letters text uses most.
fn base_letter(c: char) -> char {
    const FROM: &str = "ÀÁÂÃÄÅàáâãäåÇçĆćČčÈÉÊËèéêëĞğÌÍÎÏìíîïİıÑñŃńÒÓÔÕÖØòóôõöøŞşŠšŚśÙÚÛÜùúûüÝýÿŽžŹźŻż";
    const TO: &str = "AAAAAAaaaaaaCcCcCcEEEEeeeeGgIIIIiiiiIiNnNnOOOOOOooooooSsSsSsUUUUuuuuYyyZzZzZz";
    FROM.chars()
        .position(|f| f == c)
        .and_then(|n| TO.chars().nth(n))
        .unwrap_or(c)
}

fn is_word(c: Option<char>) -> bool {
    c.is_some_and(|c| c.is_alphanumeric() || c == '_')
}

/// One wildcard token.
enum Tok {
    Lit(char),
    Any,
    Run,
    Digit,
    Alpha,
    NonAlnum,
    /// `[...]` / `[~...]`: ranges and single characters, negated.
    Class(Vec<(char, char)>, bool),
    /// `*` at either end of the pattern: the rest of the word it touches.
    Word,
    /// Where a word starts / ends: the other end of a pattern with `*` at one
    /// end, so `*25` finds 125 and not 258.
    Start,
    End,
}

/// A character `*` takes at an end of the pattern.
fn in_word(c: Option<char>) -> bool {
    c.is_some_and(|c| !c.is_whitespace())
}

fn only_punctuation<'a>(cells: impl Iterator<Item = &'a Option<char>>) -> bool {
    cells.take_while(|c| in_word(**c)).all(|c| !is_word(*c))
}

fn tokens(pattern: &str, wildcards: bool) -> Vec<Tok> {
    if !wildcards {
        return pattern.chars().map(Tok::Lit).collect();
    }
    let chars: Vec<char> = pattern.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        i += 1;
        out.push(match c {
            '`' if i < chars.len() => {
                i += 1;
                Tok::Lit(chars[i - 1])
            }
            '*' => Tok::Run,
            '?' => Tok::Any,
            '#' => Tok::Digit,
            '@' => Tok::Alpha,
            '.' => Tok::NonAlnum,
            '[' => {
                let negate = chars.get(i) == Some(&'~');
                if negate {
                    i += 1;
                }
                let mut ranges = Vec::new();
                while i < chars.len() && chars[i] != ']' {
                    let lo = chars[i];
                    if chars.get(i + 1) == Some(&'-') && chars.get(i + 2).is_some_and(|c| *c != ']')
                    {
                        ranges.push((lo, chars[i + 2]));
                        i += 3;
                    } else {
                        ranges.push((lo, lo));
                        i += 1;
                    }
                }
                i += 1;
                Tok::Class(ranges, negate)
            }
            other => Tok::Lit(other),
        });
    }
    let starts = matches!(out.first(), Some(Tok::Run));
    let ends = matches!(out.last(), Some(Tok::Run));
    if starts {
        out[0] = Tok::Word;
    }
    if let (true, Some(last)) = (ends, out.last_mut()) {
        *last = Tok::Word;
    }
    match (starts, ends) {
        (true, false) => out.push(Tok::End),
        (false, true) => out.insert(0, Tok::Start),
        _ => {}
    }
    out
}

fn token_matches(t: &Tok, c: char, o: &MatchOptions) -> bool {
    match t {
        Tok::Lit(l) => folded(c, o) == folded(*l, o),
        Tok::Any => c != '\n',
        Tok::Digit => c.is_ascii_digit(),
        Tok::Alpha => c.is_alphabetic(),
        Tok::NonAlnum => !c.is_alphanumeric(),
        Tok::Class(ranges, negate) => {
            let f = folded(c, o);
            let hit = ranges.iter().any(|(lo, hi)| {
                let (lo, hi) = (folded(*lo, o), folded(*hi, o));
                (lo..=hi).contains(&f)
            });
            hit != *negate
        }
        Tok::Run | Tok::Word | Tok::Start | Tok::End => true,
    }
}

/// The end of the shortest match of `p` starting at `i`.
fn match_at(chars: &[Option<char>], i: usize, p: &[Tok], o: &MatchOptions) -> Option<usize> {
    let Some((first, rest)) = p.split_first() else {
        return Some(i);
    };
    if let Tok::Run = first {
        return (i..=chars.len()).find_map(|j| match_at(chars, j, rest, o));
    }
    if let Tok::Word = first {
        let len = chars[i..].iter().take_while(|c| in_word(**c)).count();
        return if rest.is_empty() {
            Some(i + len)
        } else {
            (i..=i + len).find_map(|j| match_at(chars, j, rest, o))
        };
    }
    // Only punctuation may lie between the match and the edge of its word.
    let at_edge = match first {
        Tok::Start => Some(only_punctuation(chars[..i].iter().rev())),
        Tok::End => Some(only_punctuation(chars[i..].iter())),
        _ => None,
    };
    if let Some(at_edge) = at_edge {
        return if at_edge { match_at(chars, i, rest, o) } else { None };
    }
    let c = chars.get(i).copied().flatten()?;
    if token_matches(first, c, o) {
        match_at(chars, i + 1, rest, o)
    } else {
        None
    }
}

/// Every match of `pattern` in `chars` as (start, end), left to right and not
/// overlapping. `None` cells (a stacked fraction) never match.
pub fn find_ranges(
    chars: &[Option<char>],
    pattern: &str,
    o: &MatchOptions,
) -> Vec<(usize, usize)> {
    let toks = tokens(pattern, o.wildcards);
    if toks.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        match match_at(chars, at, &toks, o) {
            Some(end)
                if end > at
                    && (!o.whole_words
                        || (!is_word(at.checked_sub(1).and_then(|p| chars[p]))
                            && !is_word(chars.get(end).copied().flatten()))) =>
            {
                out.push((at, end));
                at = end;
            }
            _ => at += 1,
        }
    }
    out
}

/// The matches in a string, as byte ranges.
pub fn str_ranges(text: &str, pattern: &str, o: &MatchOptions) -> Vec<(usize, usize)> {
    let cells = text.char_indices().map(|(at, c)| (Some(c), at, at + c.len_utf8()));
    cell_ranges(&cells.collect::<Vec<_>>(), pattern, o)
}

/// The matches in a multiline text as stored, as byte ranges. Its formatting
/// codes never match, so a replacement leaves them alone.
pub fn formatted_ranges(raw: &str, pattern: &str, o: &MatchOptions) -> Vec<(usize, usize)> {
    cell_ranges(&formatted_cells(raw), pattern, o)
}

/// A character (`None` in a formatting code) and the bytes it is stored in.
type Cell = (Option<char>, usize, usize);

fn cell_ranges(cells: &[Cell], pattern: &str, o: &MatchOptions) -> Vec<(usize, usize)> {
    let chars: Vec<Option<char>> = cells.iter().map(|c| c.0).collect();
    find_ranges(&chars, pattern, o)
        .into_iter()
        .map(|(s, e)| (cells[s].1, cells[e - 1].2))
        .collect()
}

fn formatted_cells(raw: &str) -> Vec<Cell> {
    let mut out: Vec<Cell> = Vec::new();
    // The `;` that ends an open stack.
    let mut stack_end = None;
    let mut at = 0;
    while let Some(c) = raw[at..].chars().next() {
        let rest = &raw[at..];
        let to_semicolon = rest.find(';').map_or(rest.len(), |n| n + 1);
        let mut after = rest[c.len_utf8()..].chars();
        let (shown, len) = match (c, after.next()) {
            ('{' | '}', _) => (None, 1),
            (';', _) if stack_end == Some(at) => (None, 1),
            // An escaped character reads as itself.
            ('\\', Some(e @ ('\\' | '{' | '}'))) => (Some(e), 2),
            // A stack's own characters can be searched.
            ('\\', Some('S')) => {
                stack_end = Some(at + to_semicolon - 1);
                (None, 2)
            }
            ('\\', Some('U')) if after.next() == Some('+') => (None, 7),
            ('\\', Some('M')) if after.next() == Some('+') => (None, 8),
            ('\\', Some('A' | 'C' | 'c' | 'F' | 'f' | 'H' | 'Q' | 'T' | 'W' | 'p')) => {
                (None, to_semicolon)
            }
            ('\\', Some(e)) => (None, 1 + e.len_utf8()),
            _ => (Some(c), c.len_utf8()),
        };
        let mut end = (at + len).min(raw.len());
        while !raw.is_char_boundary(end) {
            end += 1;
        }
        out.push((shown, at, end));
        at = end;
    }
    out
}

/// `text` with the given byte ranges (left to right) replaced.
pub fn replace_ranges(text: &str, ranges: &[(usize, usize)], with: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut cursor = 0;
    for (s, e) in ranges {
        out.push_str(&text[cursor..*s]);
        out.push_str(with);
        cursor = *e;
    }
    out.push_str(&text[cursor..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(text: &str, pattern: &str, o: MatchOptions) -> usize {
        str_ranges(text, pattern, &o).len()
    }

    #[test]
    fn options_fold_as_the_find_window_describes() {
        let plain = MatchOptions {
            diacritics: true,
            ..Default::default()
        };
        assert_eq!(n("Alpha alphabet", "alpha", plain), 2);
        assert_eq!(n("Älpha", "alpha", plain), 0);
        let loose = MatchOptions { diacritics: false, ..plain };
        assert_eq!(n("Älpha", "alpha", loose), 1);
        assert_eq!(n("\u{FF21}\u{FF4C}\u{FF50}\u{FF48}\u{FF41}", "alpha", plain), 0);
        let width = MatchOptions { half_full: true, ..plain };
        assert_eq!(n("\u{FF21}\u{FF4C}\u{FF50}\u{FF48}\u{FF41}", "alpha", width), 1);
        let wild = MatchOptions { wildcards: true, ..plain };
        assert_eq!(n("beta Alphabet", "Alph*", wild), 1);
        assert_eq!(n("beta Alphabet", "Alph?", wild), 1);
        assert_eq!(n("beta Alphabet", "[a-b]eta", wild), 1);
        let whole = MatchOptions { whole_words: true, ..plain };
        assert_eq!(n("beta Alphabet alpha", "alpha", whole), 1);
    }

    /// What each match of a wildcard search covers.
    fn found<'a>(text: &'a str, pattern: &str) -> Vec<&'a str> {
        let o = MatchOptions { wildcards: true, ..Default::default() };
        str_ranges(text, pattern, &o).into_iter().map(|(s, e)| &text[s..e]).collect()
    }

    #[test]
    fn a_star_at_an_end_takes_the_rest_of_the_word() {
        assert_eq!(found("old doors open", "door*"), ["doors"]);
        assert_eq!(found("old trapdoor open", "*door"), ["trapdoor"]);
        assert_eq!(found("old trapdoors open", "*door*"), ["trapdoors"]);
        assert_eq!(found("INV-1.2 / INV", "inv*"), ["INV-1.2", "INV"]);
        assert_eq!(found("old doors", "*"), ["old", "doors"]);
        // Between two parts it takes whatever lies there.
        assert_eq!(found("door 12 open", "door*open"), ["door 12 open"]);
    }

    #[test]
    fn a_star_at_one_end_holds_the_other_end_at_the_edge_of_a_word() {
        let numbers = "25 125 258 1258 25x25 25.5 (25), 25";
        assert_eq!(found(numbers, "*25"), ["25", "125", "25x25", "(25", "25"]);
        assert_eq!(found(numbers, "25*"), ["25", "258", "25x25", "25.5", "25),", "25"]);
        assert_eq!(found("25 125 258 1258", "*25*"), ["25", "125", "258", "1258"]);
        // Without a star at an end it is found anywhere.
        assert_eq!(found("125 258", "2#"), ["25", "25"]);
    }

    #[test]
    fn a_replacement_leaves_formatting_codes_alone() {
        let swap = |raw: &str, pattern: &str| {
            let o = MatchOptions { wildcards: true, ..Default::default() };
            replace_ranges(raw, &formatted_ranges(raw, pattern, &o), "X")
        };
        assert_eq!(swap(r"{\C1;doors\Pnext line}", "*oor*"), r"{\C1;X\Pnext line}");
        assert_eq!(swap(r"{\C1;doors\Pnext line}", "*ext"), r"{\C1;doors\PX line}");
        assert_eq!(swap(r"{\fArial|b0;area}\H2x; a", "a"), r"{\fArial|b0;XreX}\H2x; X");
        assert_eq!(swap(r"a\\b \{c\} \U+00B2", "*"), r"X X \U+00B2");
        assert_eq!(swap(r"\S1/2; door", "2"), r"\S1/X; door");
        assert_eq!(swap(r"door\", "door*"), r"X");
    }

    #[test]
    fn every_wildcard_finds_what_the_help_says() {
        assert_eq!(found("D1 D22 DX", "d?"), ["D1", "D2", "DX"]);
        assert_eq!(found("D1 D22 DX", "d#"), ["D1", "D2"]);
        assert_eq!(found("D1 D22 DX", "d@"), ["DX"]);
        assert_eq!(found("D-1 D1", "d.1"), ["D-1"]);
        assert_eq!(found("D1 D2 D3", "d[12]"), ["D1", "D2"]);
        assert_eq!(found("D1 D2 D3", "d[~12]"), ["D3"]);
        assert_eq!(found("2*3 213", "2`*3"), ["2*3"]);
    }
}
