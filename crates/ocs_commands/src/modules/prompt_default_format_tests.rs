//! A prompt default (`<...>`) follows the drawing's units through
//! `entities::prompt_values`. A fixed number of places in the template
//! (`<{:.4}>`) shows `<80.0000>` in an architectural drawing, so this test
//! rejects one in any command source file.

use std::path::{Path, PathBuf};

/// The civil point commands keep the civil reference's own number format
/// (three places, an `m` or `(d)` suffix), not the drawing's units.
const KEEPS_OWN_FORMAT: &[&str] = &["civil"];

fn sources(dir: &Path, found: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !KEEPS_OWN_FORMAT.contains(&name) {
                sources(&path, found);
            }
        } else if path.extension().is_some_and(|e| e == "rs") {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if !name.ends_with("_tests.rs") && !name.ends_with("_test.rs") {
                found.push(path);
            }
        }
    }
}

/// True when `line` holds a default placeholder with a fixed precision:
/// `<{:.4}>`, `<{value:.3}>`, `<{:.0}  ...`.
fn has_fixed_precision_default(line: &str) -> bool {
    line.match_indices("<{").any(|(start, _)| {
        let rest = &line[start + 2..];
        rest.find('}').is_some_and(|end| rest[..end].contains(":."))
    })
}

#[test]
fn no_prompt_default_has_a_fixed_number_of_places() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    assert!(
        files.len() > 100,
        "the source scan found {} files",
        files.len()
    );
    let mut offenders = Vec::new();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        for (number, line) in text.lines().enumerate() {
            if has_fixed_precision_default(line) {
                offenders.push(format!("{}:{}", file.display(), number + 1));
            }
        }
    }
    assert!(
        offenders.is_empty(),
        "format these defaults with entities::prompt_values:\n{}",
        offenders.join("\n")
    );
}

#[test]
fn the_check_sees_each_fixed_precision_form() {
    assert!(has_fixed_precision_default(r#"tf!("Height <{:.4}>:", h)"#));
    assert!(has_fixed_precision_default(
        r#"format!("Scale <{scale:.3}>:")"#
    ));
    assert!(has_fixed_precision_default(
        r#""Row spacing <{:.0}>  [{rows}]:""#
    ));
    assert!(!has_fixed_precision_default(r#"tf!("Height <{}>:", h)"#));
    assert!(!has_fixed_precision_default(r#"format!("{:.4}", x)"#));
    assert!(!has_fixed_precision_default(r#""Name <{name}>:""#));
}
