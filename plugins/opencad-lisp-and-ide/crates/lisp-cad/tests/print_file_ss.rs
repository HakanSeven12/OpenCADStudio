//! print / prin1 to a file, vl-mkdir on an existing folder, ssmemb and ssdel results, as in the reference.

use std::sync::{Arc, Mutex};

use lisp_cad::{create_cad_env, MockCadBridge};
use lisp_core::eval_str;

fn run_all(cases: &[(&str, &str)]) {
    let mut env = create_cad_env(Arc::new(Mutex::new(MockCadBridge::new())));
    for (code, want) in cases {
        let got = match eval_str(code, &mut env) {
            Ok(v) => v.to_string(),
            Err(e) => format!("ERR {e}"),
        };
        assert_eq!(got, *want, "{code}");
    }
}

#[test]
fn print_and_prin1_write_to_the_file() {
    run_all(&[
        (
            r#"(progn (setq f (vl-filename-mktemp "pf.txt") h (open f "w")) (print "x" h) (prin1 'a h) (princ 1.5 h) (prin1 "q\"" h) (write-char 65 h) (close h) nil)"#,
            "nil",
        ),
        (
            r#"(progn (setq h (open f "r")) (list (read-line h) (read-line h) (read-line h) (close h)))"#,
            r#"("" "\"x\" A1.5\"q\\\"\"A" nil nil)"#,
        ),
        ("(vl-file-delete f)", "T"),
    ]);
}

#[test]
fn vl_mkdir_on_an_existing_folder_is_t() {
    run_all(&[
        (r#"(progn (setq d (vl-filename-mktemp "pfdir")) (vl-mkdir d))"#, "T"),
        ("(vl-mkdir d)", "T"),
        ("(vl-file-directory-p d)", "T"),
    ]);
}

#[test]
fn ssmemb_gives_the_entity_and_ssdel_of_a_stranger_is_nil() {
    run_all(&[
        (
            r#"(progn (setq e1 (entmakex '((0 . "POINT") (10 0.0 0.0 0.0))) e2 (entmakex '((0 . "POINT") (10 1.0 0.0 0.0))) ss (ssadd e1)) (sslength ss))"#,
            "1",
        ),
        ("(eq (ssmemb e1 ss) e1)", "T"),
        ("(ssmemb e2 ss)", "nil"),
        ("(ssdel e2 ss)", "nil"),
        ("(eq (ssdel e1 ss) ss)", "T"),
        ("(sslength ss)", "0"),
    ]);
}
