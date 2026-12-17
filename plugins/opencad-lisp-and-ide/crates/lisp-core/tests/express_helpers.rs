//! Helpers that older programs call: `gc` and `acet-str-format`.

use lisp_core::{create_default_env, eval_str};

#[test]
fn acet_str_format_fills_numbered_places() {
    for (code, want) in [
        (r#"(acet-str-format "%1 found. " "12")"#, r#""12 found. ""#),
        (r#"(acet-str-format "%2 of %1, 100%" 3 "two")"#, r#""two of 3, 100%""#),
        (r#"(acet-str-format "%3 stays")"#, r#""%3 stays""#),
        ("(gc)", "nil"),
    ] {
        let mut env = create_default_env();
        let got = eval_str(code, &mut env).map(|v| v.to_string()).unwrap_or_else(|e| format!("ERR {e}"));
        assert_eq!(got, want, "{code}");
    }
}
