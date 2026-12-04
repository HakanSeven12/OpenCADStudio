//! Files are written and read in text mode, as in the reference.

use lisp_core::{create_default_env, eval_str};

#[test]
fn line_feeds_follow_text_mode() {
    let path = std::env::temp_dir().join(format!("lisp-text-mode-{}.txt", std::process::id()));
    let name = path.to_string_lossy().replace('\\', "/");
    let mut env = create_default_env();
    let mut run = |code: String| eval_str(&code, &mut env).map(|v| v.to_string()).unwrap();

    run(format!(
        "(progn (setq f (open \"{name}\" \"w\")) (write-line \"ab\" f) (princ \"c\\nd\" f) (write-char 10 f) (close f))"
    ));
    let eol = if cfg!(windows) { "\r\n" } else { "\n" };
    assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("ab{eol}c{eol}d{eol}"));

    // CR LF reads as one line feed; a lone CR stays.
    std::fs::write(&path, "a\r\nb\r").unwrap();
    let got = run(format!(
        "(progn (setq f (open \"{name}\" \"r\")) (setq l (list (read-char f) (read-char f) (read-char f) (read-char f) (read-char f))) (close f) l)"
    ));
    assert_eq!(got, "(97 10 98 13 nil)");
    let _ = std::fs::remove_file(&path);
}
