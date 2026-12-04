//! List functions at their edges answer as in the reference.

use lisp_core::{create_default_env, eval_str};

fn run_all(cases: &[(&str, &str)]) {
    let mut env = create_default_env();
    for (code, want) in cases {
        let got = match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {}", e.to_string().trim_start_matches("Evaluation error: ")),
        };
        assert_eq!(got, *want, "{code}");
    }
}

#[test]
fn subst_replaces_top_level_elements_only() {
    run_all(&[
        ("(subst 'x 'a '(a (a b) c a))", "(X (A B) C X)"),
        ("(subst '(1) '(a) '((a) b (a)))", "((1) B (1))"),
        ("(subst 1 nil '(nil a nil))", "(1 A 1)"),
        ("(subst 'x '(a) '(a))", "(A)"),
        ("(subst 'x 'a nil)", "nil"),
        ("(subst 'x 'a 'a)", "ERR bad argument type: consp A"),
        ("(subst 'x 'a '(b . a))", "ERR bad argument type: consp A"),
    ]);
}

#[test]
fn sorting_keeps_the_reference_order() {
    run_all(&[
        // vl-sort is stable and drops repeated integers and symbols.
        ("(vl-sort '(3 1 2 1 3) '<)", "(1 2 3)"),
        ("(vl-sort '(b a b) '(lambda (x y) (< (vl-symbol-name x) (vl-symbol-name y))))", "(A B)"),
        ("(vl-sort '(3.0 1.0 2 1.0 3.0) '<)", "(1.0 1.0 2 3.0 3.0)"),
        (r#"(vl-sort '("a" "b" "a") '<)"#, r#"("a" "a" "b")"#),
        ("(vl-sort '((1 a) (0 x) (1 b) (1 c)) '(lambda (p q) (> (car p) (car q))))", "((1 A) (1 B) (1 C) (0 X))"),
        ("(vl-sort '(4 3 2 1) '(lambda (a b) nil))", "(4 3 2 1)"),
        // vl-sort-i gives equal elements last first.
        ("(vl-sort-i '(3 1 2 1 3) '<)", "(3 1 2 4 0)"),
        ("(vl-sort-i '(1 2 1 2) '>)", "(3 1 2 0)"),
        ("(vl-sort-i '(1 2 3) '(lambda (a b) nil))", "(2 1 0)"),
        // acad_strlsort folds case to lower case; equal keys also come last first.
        (r#"(acad_strlsort '("b" "A" "a" "B"))"#, r#"("a" "A" "B" "b")"#),
        (r#"(acad_strlsort '("ab" "Ab" "aB" "AB"))"#, r#"("AB" "aB" "Ab" "ab")"#),
        (r#"(acad_strlsort '("~" "!" "0" "_" "[" "{" "@" "a" "Z" "^"))"#, r#"("!" "0" "@" "[" "^" "_" "a" "Z" "{" "~")"#),
        (r#"(acad_strlsort '("x" 1))"#, "nil"),
    ]);
}

#[test]
fn eq_and_vl_position_on_numbers() {
    run_all(&[
        ("(eq 1 1.0)", "T"),
        ("(eq 0 -0.0)", "T"),
        ("(eq 3 3.0000001)", "nil"),
        ("(vl-position 1.0 '(1 2))", "nil"),
        ("(vl-position 1 '(1.0 1))", "1"),
        ("(vl-position '(1) '((1)))", "0"),
        ("(member 1 '(1.0 2))", "(1.0 2)"),
    ]);
}

#[test]
fn dotted_lists_name_their_tail() {
    run_all(&[
        ("(length '(1 . 2))", "ERR bad list: 2"),
        ("(reverse '(1 . 2))", "ERR bad list: 2"),
        ("(append '(1 . 2) '(3))", "ERR bad list: 2"),
        ("(append '(1) '(2 . 3))", "ERR bad list: 3"),
        ("(mapcar '1+ '(1 2 . 3))", "ERR bad list: 3"),
        ("(mapcar '+ '(1 . 2) '(1 2))", "ERR bad list: 2"),
        ("(vl-remove 1 '(1 2 . 3))", "ERR bad list: 3"),
        ("(apply '+ '(1 2 . 3))", "ERR bad argument list tail: 3"),
        ("(foreach x '(1 . 2) x)", "ERR bad argument type: consp 2"),
        ("(foreach x 5 x)", "ERR bad argument type: consp 5"),
        ("(foreach x nil x)", "nil"),
        ("(foreach x '(1 2) x)", "2"),
    ]);
}

#[test]
fn arx_names_no_loaded_modules() {
    run_all(&[("(arx)", "nil"), ("(vl-position \"some.arx\" (arx))", "nil")]);
}
