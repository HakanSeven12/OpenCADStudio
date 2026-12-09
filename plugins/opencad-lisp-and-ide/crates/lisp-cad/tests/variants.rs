//! Variants and safearrays answer as in the reference.

use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

fn run_all(cases: &[(&str, &str)]) {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    for (code, want) in cases {
        let got = match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {}", e.to_string().trim_start_matches("Evaluation error: ")),
        };
        assert_eq!(got, *want, "{code}");
    }
}

#[test]
fn a_safearray_keeps_its_type_bounds_and_elements() {
    run_all(&[
        ("(setq sa (vlax-make-safearray vlax-vbDouble '(0 . 2)))", "#<safearray...>"),
        ("(eq (type sa) 'safearray)", "T"),
        ("(vlax-safearray->list sa)", "(0.0 0.0 0.0)"),
        ("(vlax-safearray-fill sa '(1.0 2.0 3.0))", "#<safearray...>"),
        ("(vlax-safearray->list sa)", "(1.0 2.0 3.0)"),
        ("(vlax-safearray-put-element sa 1 7)", "7"),
        ("(vlax-safearray-get-element sa 1)", "7.0"),
        (r#"(vlax-safearray-put-element sa 1 "x")"#, r#"ERR lisp value has no coercion to VARIANT with this type:  "x""#),
        ("(vlax-safearray-put-element sa 5 1.0)", "ERR ActiveX Server returned an error: Invalid index"),
        ("(vlax-safearray-put-element sa 0 1 1.0)", "ERR Illegal count of array indices. "),
        ("(vlax-safearray-get-element sa 0 0)", "ERR safearray-get-element failed. Wrong count of indexes: 2"),
        ("(vlax-safearray-get-element sa 1.0)", "ERR bad argument type: fixnump: 1.0"),
        (
            "(vlax-safearray-fill sa '(1.0 2.0))",
            "ERR vlax-safearray-fill failed.  Invalid initialization list. #<safearray...> (1.0 2.0)",
        ),
        ("(vlax-safearray->list sa)", "(1.0 7.0 3.0)"),
        ("(list (vlax-safearray-get-l-bound sa 1) (vlax-safearray-get-u-bound sa 1))", "(0 2)"),
        ("(vlax-safearray-get-u-bound sa 2)", "ERR ActiveX Server returned an error: Invalid index"),
        ("(list (vlax-safearray-get-dim sa) (vlax-safearray-type sa))", "(1 5)"),
        // Bounds that do not start at 0.
        ("(setq sb (vlax-make-safearray vlax-vbString '(1 . 3)))", "#<safearray...>"),
        ("(vlax-safearray->list sb)", r#"("" "" "")"#),
        ("(vlax-safearray-get-element sb 0)", "ERR ActiveX Server returned an error: Invalid index"),
        (r#"(progn (vlax-safearray-fill sb '("a" "b" "c")) (vlax-safearray-get-element sb 1))"#, r#""a""#),
        // Two dimensions, the first one outermost.
        ("(setq sc (vlax-make-safearray vlax-vbInteger '(0 . 1) '(0 . 2)))", "#<safearray...>"),
        ("(vlax-safearray->list sc)", "((0 0 0) (0 0 0))"),
        ("(vlax-safearray->list (vlax-safearray-fill sc '((1 2 3) (4 5 6))))", "((1 2 3) (4 5 6))"),
        ("(vlax-safearray-get-element sc 1 2)", "6"),
        ("(progn (vlax-safearray-put-element sc 0 0 9) (vlax-safearray->list sc))", "((9 2 3) (4 5 6))"),
        // Element conversions: whole numbers round half to even, booleans.
        ("(vlax-safearray->list (vlax-safearray-fill (vlax-make-safearray vlax-vbLong '(0 . 1)) '(1.6 2.5)))", "(2 2)"),
        ("(equal (vlax-safearray->list (vlax-make-safearray vlax-vbBoolean '(0 . 1))) '(:vlax-false :vlax-false))", "T"),
        ("(equal (vlax-safearray->list (vlax-safearray-fill (vlax-make-safearray vlax-vbBoolean '(0 . 1)) '(1 0))) '(:vlax-true :vlax-false))", "T"),
        (r#"(vlax-safearray->list (vlax-safearray-fill (vlax-make-safearray vlax-vbVariant '(0 . 1)) '(1 "a")))"#, "(#<variant 3 1> #<variant 8 a>)"),
        ("(equal (vlax-make-safearray vlax-vbDouble '(0 . 1)) (vlax-make-safearray vlax-vbDouble '(0 . 1)))", "T"),
        // Bad specifications.
        ("(vlax-make-safearray vlax-vbDouble '(2 . 1))", "ERR Upper bound in SAFEARRAYBOUND occurred to be less than lower."),
        ("(vlax-make-safearray vlax-vbDouble 5)", "ERR Array specification (bounds) is not a dotted pair."),
        ("(vlax-make-safearray vlax-vbDouble '(0.0 . 1))", "ERR bad argument type: fixnump: 0.0"),
        ("(vlax-safearray->list 5)", "ERR bad argument type: safearrayp 5"),
        ("(vlax-safearray-type 5)", "ERR bad argument type: safearrayp 5"),
    ]);
}

#[test]
fn a_variant_keeps_its_type() {
    run_all(&[
        ("(vlax-make-variant 5)", "#<variant 3 5>"),
        ("(vlax-make-variant 2.5)", "#<variant 5 2.5>"),
        (r#"(vlax-make-variant "a b")"#, "#<variant 8 a b>"),
        ("(vlax-make-variant :vlax-true)", "#<variant 11 -1>"),
        ("(vlax-make-variant)", "#<variant 0 >"),
        ("(vlax-make-variant 5 vlax-vbNull)", "#<variant 1 ...>"),
        ("(eq (type (vlax-make-variant 5)) 'variant)", "T"),
        ("(vlax-variant-type (vlax-make-variant T))", "11"),
        ("(vlax-variant-value (vlax-make-variant 5 vlax-vbDouble))", "5.0"),
        ("(vlax-variant-value (vlax-make-variant 5 vlax-vbString))", r#""5""#),
        ("(vlax-make-variant 1e20 vlax-vbString)", "#<variant 8 1E+20>"),
        (r#"(vlax-make-variant " 12 " vlax-vbInteger)"#, "#<variant 2 12>"),
        (r#"(vlax-make-variant "True" vlax-vbBoolean)"#, "#<variant 11 -1>"),
        ("(vlax-make-variant nil vlax-vbDouble)", "#<variant 5 0>"),
        ("(vlax-make-variant 5 vlax-vbVariant)", "#<variant 3 5>"),
        ("(vlax-make-variant (vlax-make-variant 5))", "#<variant 3 5>"),
        ("(vlax-make-variant '(1 2))", "ERR lisp value has no coercion to VARIANT with this type:  (1 2)"),
        ("(vlax-make-variant 'abc)", "ERR lisp value has no coercion to VARIANT with this type:  ABC"),
        (r#"(vlax-make-variant "abc" vlax-vbInteger)"#, r#"ERR lisp value has no coercion to VARIANT with this type:  "abc""#),
        ("(vlax-variant-type (vlax-make-variant (vlax-make-safearray vlax-vbString '(0 . 1))))", "8200"),
        // Plain values pass: ActiveX properties are not variants here.
        ("(vlax-variant-value 5)", "5"),
        ("(vlax-variant-type 5)", "3"),
        ("(vlax-variant-type 'abc)", "ERR bad argument type: variantp ABC"),
        ("(equal (vlax-make-variant 5) (vlax-make-variant 5))", "T"),
        ("(equal (vlax-make-variant 5) (vlax-make-variant 5.0))", "nil"),
        ("(eq (vlax-make-variant 5) (vlax-make-variant 5))", "nil"),
    ]);
}

#[test]
fn variant_change_type_converts_or_gives_nil() {
    run_all(&[
        ("(vlax-variant-value (vlax-variant-change-type (vlax-make-variant 5) vlax-vbString))", r#""5""#),
        ("(vlax-variant-type (vlax-variant-change-type (vlax-make-variant 5) vlax-vbDouble))", "5"),
        (r#"(vlax-variant-value (vlax-variant-change-type (vlax-make-variant "12") vlax-vbInteger))"#, "12"),
        (r#"(vlax-variant-change-type (vlax-make-variant "abc") vlax-vbInteger)"#, "nil"),
        ("(vlax-variant-value (vlax-variant-change-type (vlax-make-variant 2.7) vlax-vbInteger))", "3"),
        ("(vlax-variant-value (vlax-variant-change-type (vlax-make-variant 2.5) vlax-vbLong))", "2"),
        ("(vlax-variant-value (vlax-variant-change-type (vlax-make-variant -2.5) vlax-vbInteger))", "-2"),
        ("(vlax-variant-change-type (vlax-make-variant 40000) vlax-vbInteger)", "nil"),
        ("(eq (vlax-variant-value (vlax-variant-change-type (vlax-make-variant 1) vlax-vbBoolean)) :vlax-true)", "T"),
        ("(vlax-variant-value (vlax-variant-change-type (vlax-make-variant :vlax-true) vlax-vbString))", r#""-1""#),
        ("(vlax-variant-value (vlax-variant-change-type (vlax-make-variant nil) vlax-vbString))", r#""""#),
        ("(vlax-variant-value (vlax-variant-change-type (vlax-make-variant 5) vlax-vbEmpty))", "nil"),
        ("(vlax-variant-change-type (vlax-make-variant 5) vlax-vbVariant)", "nil"),
        ("(vlax-variant-change-type (vlax-make-variant 5) 99)", "nil"),
        ("(vlax-variant-change-type 5 vlax-vbString)", "ERR bad argument type: variantp 5"),
        (r#"(vlax-variant-change-type (vlax-make-variant 5) "x")"#, r#"ERR bad argument type: fixnump: "x""#),
    ]);
}

#[test]
fn activex_calls_take_variants_and_safearrays() {
    run_all(&[
        ("(vlax-3d-point 1 2)", "#<variant 8197 ...>"),
        ("(vlax-safearray->list (vlax-variant-value (vlax-3d-point 1 2)))", "(1.0 2.0 0.0)"),
        (
            "(progn (entmake '((0 . \"LINE\") (10 0.0 0.0 0.0) (11 3.0 4.0 0.0)))              (setq ln (vlax-ename->vla-object (entlast))) (vlax-get ln 'EndPoint))",
            "(3.0 4.0 0.0)",
        ),
        (
            "(progn (vla-put-startpoint ln (vlax-make-variant (vlax-safearray-fill              (vlax-make-safearray vlax-vbDouble '(0 . 2)) '(5.0 6.0 0.0)))) (vlax-get ln 'StartPoint))",
            "(5.0 6.0 0.0)",
        ),
        (
            "(progn (vla-put-startpoint ln (vlax-safearray-fill (vlax-make-safearray vlax-vbDouble '(0 . 2))              '(1 2 0))) (vlax-get ln 'StartPoint))",
            "(1.0 2.0 0.0)",
        ),
        ("(progn (vla-put-startpoint ln (vlax-3d-point 4 4)) (vlax-get ln 'StartPoint))", "(4.0 4.0 0.0)"),
        ("(progn (vla-put-startpoint ln '(2.0 2.0 0.0)) (vlax-get ln 'StartPoint))", "(2.0 2.0 0.0)"),
        // A safearray filled after it was created is the same array everywhere.
        (
            "(progn (setq pt (vlax-make-safearray vlax-vbDouble '(0 . 2))) (vlax-safearray-fill pt '(7 8 0))              (vla-put-endpoint ln pt) (vlax-get ln 'EndPoint))",
            "(7.0 8.0 0.0)",
        ),
    ]);
}

#[test]
fn extreme_safearray_bounds_do_not_overflow_or_panic() {
    run_all(&[
        (
            "(vlax-make-safearray vlax-vbDouble '(-2000000000 . 2000000000))",
            "ERR ActiveX Server returned an error: Out of memory",
        ),
        (
            "(vlax-make-safearray vlax-vbDouble '(0 . 2000000000) '(0 . 2000000000))",
            "ERR ActiveX Server returned an error: Out of memory",
        ),
        (
            "(progn (setq sa (vlax-make-safearray vlax-vbDouble '(0 . 1))) (vlax-safearray-get-l-bound sa -2147483647))",
            "ERR ActiveX Server returned an error: Invalid index",
        ),
    ]);
}

#[test]
fn cyclic_safearray_insertion_is_rejected() {
    run_all(&[
        (
            "(progn (setq a (vlax-make-safearray vlax-vbVariant '(0 . 1))) (vlax-safearray-put-element a 0 a))",
            "ERR ActiveX Server returned an error: Cyclic safearray reference",
        ),
        (
            "(progn (setq a (vlax-make-safearray vlax-vbVariant '(0 . 1))) (vlax-safearray-put-element a 0 (vlax-make-variant a)))",
            "ERR ActiveX Server returned an error: Cyclic safearray reference",
        ),
        (
            "(progn (setq a (vlax-make-safearray vlax-vbVariant '(0 . 0))) (setq b (vlax-make-safearray vlax-vbVariant '(0 . 0))) (vlax-safearray-put-element b 0 a) (vlax-safearray-put-element a 0 b))",
            "ERR ActiveX Server returned an error: Cyclic safearray reference",
        ),
        (
            "(progn (setq a (vlax-make-safearray vlax-vbVariant '(0 . 1))) (vlax-safearray-put-element a 0 42) (vlax-safearray-fill a (list 1 a)))",
            "ERR ActiveX Server returned an error: Cyclic safearray reference",
        ),
        // Original element 42 remains untouched when vlax-safearray-fill rejects the cycle.
        (
            "(vlax-variant-value (vlax-safearray-get-element a 0))",
            "42",
        ),
    ]);
}
