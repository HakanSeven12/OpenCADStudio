//! String escapes read and print as in the reference.

use lisp_core::{create_default_env, eval_str};

fn run_all(cases: &[(&str, &str)]) {
    let mut env = create_default_env();
    for (code, want) in cases {
        let got = match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        assert_eq!(got, *want, "{code}");
    }
}

#[test]
fn octal_and_unicode_escapes_read() {
    run_all(&[
        (r#"(ascii "\033")"#, "27"),
        (r#"(ascii "\101")"#, "65"),
        (r#"(strlen "\007")"#, "1"),
        (r#"(strlen "\0101")"#, "2"),
        (r#"(strlen "\12345")"#, "3"),
        (r#"(ascii "\1a")"#, "1"),
        (r#"(ascii "\377")"#, "255"),
        (r#"(ascii "\8")"#, "56"),
        (r#"(vl-string->list "\r\t\n\e")"#, "(13 9 10 27)"),
        (r#"(ascii "\E")"#, "69"),
        (r#"(vl-string->list "\U+0041")"#, "(65)"),
        (r#"(= "\u+00e9" (chr 233))"#, "T"),
        (r#"(= "\U+20AC" (chr 8364))"#, "T"),
    ]);
}

#[test]
fn control_characters_print_escaped() {
    run_all(&[
        ("(vl-prin1-to-string (chr 1))", r#""\"\\001\"""#),
        ("(vl-prin1-to-string (chr 31))", r#""\"\\037\"""#),
        ("(vl-prin1-to-string (chr 127))", r#""\"\\177\"""#),
        ("(vl-prin1-to-string (chr 27))", r#""\"\\e\"""#),
        ("(vl-prin1-to-string (chr 9))", r#""\"\\t\"""#),
        ("(vl-prin1-to-string (list (chr 1)))", r#""(\"\\001\")""#),
        // A printed string reads back as the same string.
        (
            r#"(= (read (vl-prin1-to-string (strcat (chr 1) (chr 127) (chr 128) "x"))) (strcat (chr 1) (chr 127) (chr 128) "x"))"#,
            "T",
        ),
    ]);
}

#[test]
fn string_lists_use_character_codes() {
    // vl-string->list and vl-list->string use the codes ascii, chr and
    // vl-string-elt use: one code per character, not per UTF-8 byte.
    run_all(&[
        (r#"(vl-string->list "\U+00E9")"#, "(233)"),
        (r#"(vl-string->list "Kat-ş")"#, "(75 97 116 45 351)"),
        (
            r#"(equal (vl-string->list "ş€") (list (ascii "ş") (ascii "€")))"#,
            "T",
        ),
        (r#"(vl-string->list "")"#, "nil"),
        ("(= (vl-list->string '(233)) (chr 233))", "T"),
        ("(vl-list->string '(75 97 116 45 351))", r#""Kat-ş""#),
        ("(vl-list->string (list (ascii \"€\") 0 65))", r#""€A""#),
        (
            r#"(vl-list->string (reverse (vl-string->list "şé")))"#,
            r#""éş""#,
        ),
        (
            r#"(vl-list->string (vl-string->list "Kat-ş.dwg"))"#,
            r#""Kat-ş.dwg""#,
        ),
    ]);
}
