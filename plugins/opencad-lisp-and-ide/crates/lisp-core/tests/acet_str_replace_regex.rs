//! Comprehensive POSIX-BRE / Emacs-style regex test suite for `acet-str-replace`.
//!
//! Covers CAD Express Tools reference examples, POSIX-BRE conformance edge cases,
//! capture groups, pattern & replacement backreferences, character classes,
//! quantifiers, anchors, word boundaries, zero-width matches, Unicode, and error handling.

use lisp_core::{create_default_env, eval_str, Value};

fn eval_str_ok(code: &str) -> String {
    let mut env = create_default_env();
    match eval_str(code, &mut env) {
        Ok(Value::Str(s)) => s,
        other => panic!("expected Ok(Str) for `{code}`, got {other:?}"),
    }
}

fn eval_is_err(code: &str) {
    let mut env = create_default_env();
    let res = eval_str(code, &mut env);
    assert!(res.is_err(), "expected Err for `{code}`, got {res:?}");
}

#[test]
fn reference_examples_express_tools() {
    // Replace runs of digits with '#'
    assert_eq!(
        eval_str_ok(r##"(acet-str-replace "[0-9]+" "#" "Order 12345 item 67" nil T)"##),
        "Order # item #"
    );

    // Swap "Last, First" -> "First Last" using \(...\) capture groups and \1 / \2
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\([A-Za-z]+\\), *\\([A-Za-z]+\\)" "\\2 \\1" "Smith, John" nil T)"#),
        "John Smith"
    );

    // Remove consecutive duplicate words using pattern backreference \1 + ignore-case
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\b\\([a-z]+\\)[ ]+\\1\\b" "\\1" "The the quick brown fox" T T)"#),
        "The quick brown fox"
    );

    // Reformat 10-digit phone number with 3 groups
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\([0-9]\\{3\\}\\)-\\([0-9]\\{3\\}\\)-\\([0-9]\\{4\\}\\)" "(\\1) \\2-\\3" "Call 555-123-4567 today" nil T)"#),
        "Call (555) 123-4567 today"
    );

    // Wrap matched IDs with backreference
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "ID-\\([0-9]+\\)" "[Code: \\1]" "See ID-42 and ID-99" nil T)"#),
        "See [Code: 42] and [Code: 99]"
    );

    // Strip leading/trailing whitespace with alternation
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "^[ \t]+\\|[ \t]+$" "" "   hello world  " nil T)"#),
        "hello world"
    );

    // Collapse multiple spaces into one
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[ \t]+" " " "a   b\t\tc" nil T)"#),
        "a b c"
    );
}

#[test]
fn posix_bre_syntax_vs_pcre() {
    // Unescaped '(' and ')' are LITERAL characters in POSIX-BRE / Express Tools!
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "(foo)" "bar" "a (foo) b foo c" nil T)"#),
        "a bar b foo c"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "(\\([0-9]+\\))" "[\\1]" "val (123) and 456" nil T)"#),
        "val [123] and 456"
    );

    // Leading '*', '+', '?' at start of pattern or branch are literal in POSIX-BRE
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "*foo" "X" "*foo and foo" nil T)"#),
        "X and foo"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "+foo" "X" "+foo and foo" nil T)"#),
        "X and foo"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "?foo" "X" "?foo and foo" nil T)"#),
        "X and foo"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\(*a\\|+b\\)" "X" "*a +b a b" nil T)"#),
        "X X a b"
    );

    // '^' is literal when not at start of branch; '$' is literal when not at end of branch
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "a^b" "X" "a^b ab" nil T)"#),
        "X ab"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "$100" "USD100" "Price: $100" nil T)"#),
        "Price: USD100"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\^foo\\$" "X" "^foo$ foo" nil T)"#),
        "X foo"
    );

    // '&' is literal in replacement string (not full match; \0 is full match)
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "cat" "& and \\0" "cat" nil T)"#),
        "& and cat"
    );

    // Escaped backslash in replacement produces single literal backslash
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\([a-z]+\\)" "\\\\\\1" "abc" nil T)"#),
        "\\abc"
    );
}

#[test]
fn quantifiers_and_backtracking() {
    // *, +, ?
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "ab*c" "X" "ac abc abbbc" nil T)"#),
        "X X X"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "ab+c" "X" "ac abc abbbc" nil T)"#),
        "ac X X"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "colou?r" "hue" "color and colour and colouur" nil T)"#),
        "hue and hue and colouur"
    );

    // Braced quantifiers \{m\}, \{m,\}, \{m,n\}
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "a\\{3\\}" "X" "a aa aaa aaaa aaaaa" nil T)"#),
        "a aa X Xa Xaa"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "a\\{2,\\}" "X" "a aa aaa aaaa" nil T)"#),
        "a X X X"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "a\\{2,3\\}" "X" "a aa aaa aaaa" nil T)"#),
        "a X X Xa"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "a\\{0,1\\}b" "X" "b ab aab" nil T)"#),
        "X X aX"
    );

    // Greedy matching with backtracking
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "a.*b" "X" "a1b2b3c" nil T)"#),
        "X3c"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\(.*\\)\\([0-9]+\\)" "\\1=\\2" "item123" nil T)"#),
        "item12=3"
    );
}

#[test]
fn groups_alternation_and_backreferences() {
    // Alternation inside and outside groups
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "cat\\|dog" "pet" "cat bird dog" nil T)"#),
        "pet bird pet"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "gr\\(a\\|e\\)y" "g\\1" "gray grey groy" nil T)"#),
        "ga ge groy"
    );

    // Nested capture groups: outer is \1, inner is \2
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\(\\([a-z]+\\)-\\([0-9]+\\)\\)" "[\\1|\\2|\\3]" "ab-12" nil T)"#),
        "[ab-12|ab|12]"
    );

    // Unmatched optional capture group expands to "" in replacement
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\(a\\)?b" "[\\1]" "b ab" nil T)"#),
        "[] [a]"
    );

    // Unmatched optional capture group fails to match backreference in pattern
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\(a\\)?b\\1" "X" "b aba" nil T)"#),
        "b X"
    );

    // Backreference with backtracking (palindromic / repeated prefix; "oo" in "foo" matches too)
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\([a-z]+\\)\\1" "[\\1]" "abab xyzxyz foo bar" nil T)"#),
        "[ab] [xyz] f[o] bar"
    );

    // Case-insensitive backreference
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\([a-z]+\\)-\\1" "\\1" "Abc-aBC" T T)"#),
        "Abc"
    );

    // Full match \0
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[0-9]+" "<\\0>" "a12b34" nil T)"#),
        "a<12>b<34>"
    );
}

#[test]
fn character_classes_and_shorthands() {
    // Basic and negated classes
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[aeiou]" "*" "hello world" nil T)"#),
        "h*ll* w*rld"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[^0-9]+" "-" "abc123def456ghi" nil T)"#),
        "-123-456-"
    );

    // POSIX-BRE class edge cases: literal ']' first, literal '-' at start or end
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[]a]" "X" "a]b" nil T)"#),
        "XXb"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[^]a]" "X" "a]b" nil T)"#),
        "a]X"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[-a]" "X" "a-b" nil T)"#),
        "XXb"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[a-]" "X" "a-b" nil T)"#),
        "XXb"
    );

    // Shorthand classes \d, \D, \w, \W, \s, \S
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\d+" "N" "x12y345z" nil T)"#),
        "xNyNz"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\D+" "-" "abc12def34" nil T)"#),
        "-12-34"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\w+" "W" "foo_1, bar-2!" nil T)"#),
        "W, W-W!"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\W+" "_" "a, b; c!" nil T)"#),
        "a_b_c_"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\s+" "_" "a \t\nb" nil T)"#),
        "a_b"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\S+" "X" "a bc def" nil T)"#),
        "X X X"
    );

    // Case-insensitive character class (including mixed-case range [Z-a])
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[a-c]+" "X" "AbC dEf" T T)"#),
        "X dEf"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[Z-a]" "X" "zA_" T T)"#),
        "XXX"
    );
}

#[test]
fn anchors_boundaries_zero_width_and_count() {
    // ^ and $
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "^foo" "BAR" "foo foo" nil T)"#),
        "BAR foo"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "foo$" "BAR" "foo foo" nil T)"#),
        "foo BAR"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "^$" "EMPTY" "" nil T)"#),
        "EMPTY"
    );

    // Zero-width matches must advance without infinite looping
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "^" ">>" "abc" nil T)"#),
        ">>abc"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "$" "<<" "abc" nil T)"#),
        "abc<<"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "a*" "X" "bb" nil T)"#),
        "XbXbX"
    );

    // \b and \B word boundaries
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\bcat\\b" "dog" "cat scatter bobcat cat" nil T)"#),
        "dog scatter bobcat dog"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "\\Bcat\\B" "DOG" "cat scatter bobcat" nil T)"#),
        "cat sDOGter bobcat"
    );

    // Count parameter: 0 or nil = all; positive N = at most N replacements
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[0-9]+" "X" "1 2 3 4" nil T 0)"#),
        "X X X X"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[0-9]+" "X" "1 2 3 4" nil T nil)"#),
        "X X X X"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[0-9]+" "X" "1 2 3 4" nil T 1)"#),
        "X 2 3 4"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "[0-9]+" "X" "1 2 3 4" nil T 2)"#),
        "X X 3 4"
    );

    // Empty pattern returns original string unchanged
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "" "X" "hello" nil T)"#),
        "hello"
    );
}

#[test]
fn unicode_and_error_cases() {
    // Multi-byte UTF-8 characters with '.', '[...]', and ignore-case
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "caf." "tea" "café café" nil T)"#),
        "tea tea"
    );
    assert_eq!(
        eval_str_ok(r#"(acet-str-replace "über" "super" "ÜBER über" T T)"#),
        "super super"
    );

    // Malformed patterns return clear errors instead of panicking or silently failing
    eval_is_err(r#"(acet-str-replace "\\(abc" "X" "abc" nil T)"#); // unclosed \(
    eval_is_err(r#"(acet-str-replace "abc\\)" "X" "abc" nil T)"#); // unmatched \)
    eval_is_err(r#"(acet-str-replace "[abc" "X" "abc" nil T)"#); // unclosed [
    eval_is_err(r#"(acet-str-replace "[z-a]" "X" "abc" nil T)"#); // reversed range
    eval_is_err(r#"(acet-str-replace "abc\\" "X" "abc" nil T)"#); // trailing backslash
    eval_is_err(r#"(acet-str-replace "\\(a\\)\\2" "X" "aa" nil T)"#); // invalid backref
    eval_is_err(r#"(acet-str-replace "a\\{3,1\\}" "X" "aaa" nil T)"#); // max < min
    eval_is_err(r#"(acet-str-replace "\\{2\\}" "X" "aa" nil T)"#); // nothing to repeat
    eval_is_err(r#"(acet-str-replace "^\\{2\\}" "X" "aa" nil T)"#); // cannot repeat anchor
    eval_is_err(r#"(acet-str-replace "a\\{2" "X" "aa" nil T)"#); // unclosed \{
    eval_is_err(r#"(acet-str-replace "a" "X" "aa" nil T -1)"#); // negative count still rejected

    // Catastrophic backtracking hits step budget cleanly without hanging
    eval_is_err(
        r#"(acet-str-replace "\\(a+\\)+b" "X" "aaaaaaaaaaaaaaaaaaaaaaaaac" nil T)"#,
    );
}

/// A long text must not use up the stack: that would end the whole program.
#[test]
fn a_long_text_is_replaced_or_refused() {
    let long = "a".repeat(50_000);
    assert_eq!(eval_str_ok(&format!(r#"(acet-str-replace ".*b?$" "X" "{long}" nil T 1)"#)), "X");
    assert_eq!(eval_str_ok(&format!(r#"(acet-str-replace "\\(.+\\)" "X" "{long}" nil T)"#)), "X");
    assert_eq!(eval_str_ok(r#"(acet-str-replace "\\(ab\\)*c" "X" "abababc" nil T)"#), "X");
    eval_is_err(&format!(r#"(acet-str-replace "\\(a\\)*b" "X" "{long}" nil T)"#));
}

/// Cross-check against published AT&T / Glenn Fowler POSIX `testregex` (`basic.dat`)
/// conformance vectors (translated to POSIX-BRE `\(...\)`, `\|`, `\{m,n\}` syntax).
#[test]
fn att_posix_basic_dat_conformance() {
    fn escape_lisp(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for c in s.chars() {
            match c {
                '\\' => out.push_str("\\\\"),
                '"' => out.push_str("\\\""),
                '\n' => out.push_str("\\n"),
                _ => out.push(c),
            }
        }
        out
    }

    // Helper: runs `(acet-str-replace pattern "<\\0>" text ignore_case T 1)` and asserts
    // that the first match span equals `(start, end)`.
    let check_span = |pat: &str, text: &str, ignore_case: bool, start: usize, end: usize| {
        let ic = if ignore_case { "T" } else { "nil" };
        let code = format!(
            r#"(acet-str-replace "{}" "<\\0>" "{}" {} T 1)"#,
            escape_lisp(pat),
            escape_lisp(text),
            ic
        );
        let actual = eval_str_ok(&code);
        let expected = format!("{}<{}>{}", &text[..start], &text[start..end], &text[end..]);
        assert_eq!(actual, expected, "basic.dat mismatch for pattern `{pat}` on `{text}`");
    };

    // Helper: runs with replacement template checking full match + capture groups.
    let check_caps = |pat: &str, repl: &str, text: &str, ignore_case: bool, expected: &str| {
        let ic = if ignore_case { "T" } else { "nil" };
        let code = format!(
            r#"(acet-str-replace "{}" "{}" "{}" {} T 1)"#,
            escape_lisp(pat),
            escape_lisp(repl),
            escape_lisp(text),
            ic
        );
        let actual = eval_str_ok(&code);
        assert_eq!(actual, expected, "basic.dat capture mismatch for `{pat}` on `{text}`");
    };

    // Core `basic.dat` BRE / BE vectors
    check_span("abracadabra$", "abracadabracadabra", false, 7, 18);
    check_span("a...b", "abababbb", false, 2, 7);
    check_span("XXXXXX", "..XXXXXX", false, 2, 8);
    check_span("a]", "a]a", false, 0, 2);
    check_span("}", "}", false, 0, 1);
    check_span("\\]", "]", false, 0, 1);
    check_span("]", "]", false, 0, 1);
    check_span("{", "{", false, 0, 1);
    check_span("^a", "ax", false, 0, 1);
    check_span("\\^a", "a^a", false, 1, 3);
    check_span("a\\^", "a^", false, 0, 2);
    check_span("a$", "aa", false, 1, 2);
    check_span("a\\$", "a$", false, 0, 2);
    check_span("^$", "", false, 0, 0);
    check_span("a\\{0\\}b", "ab", false, 1, 2);
    check_span("[^-]", "--a", false, 2, 3);
    check_span("[a-]*", "--a", false, 0, 3);
    check_span("[a-m-]*", "--amoma--", false, 0, 4);
    check_span("\n", "\n", false, 0, 1);
    check_span("[^a]", "\n", false, 0, 1);
    check_span("\na", "\na", false, 0, 2);
    check_span("a*a*a*a*a*b", "aaaaaaaaab", false, 0, 10);
    check_span("^a$", "a", false, 0, 1);
    check_span("abc", "xabcy", false, 1, 4);
    check_span("abc", "ababc", false, 2, 5);
    check_span("ab*bc", "abbbbc", false, 0, 6);
    check_span("ab+bc", "abbbbc", false, 0, 6);
    check_span("ab?bc", "abc", false, 0, 3);
    check_span("a[b-d]e", "ace", false, 0, 3);
    check_span("a[b-d]", "aac", false, 1, 3);
    check_span("a[-b]", "a-", false, 0, 2);
    check_span("a[b-]", "a-", false, 0, 2);
    check_span("a[]]b", "a]b", false, 0, 3);
    check_span("a[^bc]d", "aed", false, 0, 3);
    check_span("a[^-b]c", "adc", false, 0, 3);
    check_span("a[^]b]c", "adc", false, 0, 3);
    check_span("[^ab]*", "cde", false, 0, 3);
    check_span("abcd*efg", "abcdefg", false, 0, 7);
    check_span("ab*", "xabyabbbz", false, 1, 3);
    check_span("ab*", "xayabbbz", false, 1, 2);
    check_span("[abhgefdc]ij", "hij", false, 0, 3);
    check_span("a[bcd]*dcdcde", "adcdcde", false, 0, 7);
    check_span("[A-Za-z_][A-Za-z0-9_]*", "alpha", false, 0, 5);
    check_span("multiple words", "multiple words yeah", false, 0, 14);
    check_span("a[ - ]?c", "a c", false, 0, 3);
    check_span("\\\\XXX", "\\XXX", false, 0, 4);
    check_span("\\\\000", "\\000", false, 0, 4);

    // `basic.dat` group, alternation, repetition, and case-insensitive vectors
    check_caps("\\(a*\\)\\(b?\\)\\(b+\\)b\\{3\\}", "[\\0|\\1|\\2|\\3]", "aaabbbbbbb", false, "[aaabbbbbbb|aaa|b|bbb]");
    check_caps("\\(a*\\)\\(b\\{0,1\\}\\)\\(b\\{1,\\}\\)b\\{3\\}", "[\\0|\\1|\\2|\\3]", "aaabbbbbbb", false, "[aaabbbbbbb|aaa|b|bbb]");
    check_caps("a\\(b\\)\\|c\\(d\\)\\|a\\(e\\)f", "[\\0|\\1|\\2|\\3]", "aef", false, "[aef|||e]");
    check_caps("\\(a\\|b\\)c\\|a\\(b\\|c\\)", "[\\0|\\1|\\2]", "ac", false, "[ac|a|]");
    check_caps("\\(a\\|b\\)c\\|a\\(b\\|c\\)", "[\\0|\\1|\\2]", "ab", false, "[ab||b]");
    check_caps("\\(Ab\\|cD\\)*", "[\\0|\\1]", "aBcD", true, "[aBcD|cD]");
    check_caps("\\(a\\)\\(b\\)\\(c\\)", "[\\0|\\1|\\2|\\3]", "abc", false, "[abc|a|b|c]");
    check_caps("\\(a*\\)*", "[\\0|\\1]", "-", false, "[|]-");
    check_caps("\\(\\(a*\\|b\\)\\)*", "[\\0|\\1|\\2]", "-", false, "[||]-");
    check_caps("\\([abc]\\)*d", "[\\0|\\1]", "abbbcd", false, "[abbbcd|c]");
    check_caps("\\([abc]\\)*bcd", "[\\0|\\1]", "abcd", false, "[abcd|a]");
    check_caps("a\\([bc]*\\)\\(c*d\\)", "[\\0|\\1|\\2]", "abcd", false, "[abcd|bc|d]");
    check_caps("a\\([bc]*\\)\\(c+d\\)", "[\\0|\\1|\\2]", "abcd", false, "[abcd|b|cd]");
    check_caps("\\(\\(a\\)\\(b\\)c\\)\\(d\\)", "[\\0|\\1|\\2|\\3|\\4]", "abcd", false, "[abcd|abc|a|b|d]");
    check_caps("\\(.*\\)c\\(.*\\)", "[\\0|\\1|\\2]", "abcde", false, "[abcde|ab|de]");
    check_caps("^\\([^!.]+\\).att.com!\\(.+\\)$", "[\\1|\\2]", "gryphon.att.com!eby", false, "[gryphon|eby]");
    check_caps("^\\([^!]+!\\)?\\([^!]+\\)$", "[\\1|\\2]", "bas", false, "[|bas]");
    check_caps("^\\([^!]+!\\)?\\([^!]+\\)$", "[\\1|\\2]", "bar!bas", false, "[bar!|bas]");
    check_caps("^.+!\\([^!]+!\\)\\([^!]+\\)$", "[\\1|\\2]", "foo!bar!bas", false, "[bar!|bas]");
    check_caps("\\(\\(foo\\)\\|\\(bar\\)\\)!bas", "[\\1|\\2|\\3]", "bar!bas", false, "[bar||bar]");
    check_caps("\\(\\(foo\\)\\|\\(bar\\)\\)!bas", "[\\1|\\2|\\3]", "foo!bar!bas", false, "foo![bar||bar]");
    check_caps("^\\(\\([^!]+!\\)?\\([^!]+\\)\\|.+!\\([^!]+!\\)\\([^!]+\\)\\)$", "[\\1|\\2|\\3|\\4|\\5]", "foo!bar!bas", false, "[foo!bar!bas|||bar!|bas]");

    // Deeply nested groups (30 levels from `basic.dat` line 73)
    let deep_pat = format!("{}x{}", "\\(".repeat(30), "\\)".repeat(30));
    check_span(&deep_pat, "x", false, 0, 1);

    // Classic 17-variant spelling stress test from `basic.dat` lines 165-181
    let name_pat = "M[ou]'?am+[ae]r .*\\([AEae]l[- ]\\)?[GKQ]h?[aeu]+\\([dtz][dhz]?\\)+af[iy]";
    for sample in [
        "Muammar Qaddafi",
        "Mo'ammar Gadhafi",
        "Muammar Kaddafi",
        "Muammar Qadhafi",
        "Muammar Gadafi",
        "Mu'ammar Qadafi",
        "Moamar Gaddafi",
        "Mu'ammar Qadhdhafi",
        "Muammar Khaddafi",
        "Muammar Ghaddafy",
        "Muammar Ghadafi",
        "Muammar Ghaddafi",
        "Muamar Kaddafi",
        "Muammar Quathafi",
        "Muammar Gheddafi",
        "Moammar Khadafy",
        "Moammar Qudhafi",
    ] {
        check_span(name_pat, sample, false, 0, sample.len());
    }

    // `basic.dat` line 31: absurdly large quantifier rejected as error (BADBR)
    eval_is_err(r#"(acet-str-replace "a\\{9876543210\\}" "X" "" nil T)"#);
}
