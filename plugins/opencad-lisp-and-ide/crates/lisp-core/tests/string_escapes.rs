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
