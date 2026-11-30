//! Build script: the command line's one-line summaries of commands and
//! system variables, generated from the wiki's source pages.

use std::path::{Path, PathBuf};

fn main() {
    write_command_summaries();
}

/// One-line summaries of commands and system variables, taken from the
/// `summary:` front matter of the wiki source pages, as a sorted
/// `(NAME, summary)` table for the command line's suggestion list.
fn write_command_summaries() {
    let mut entries: Vec<(String, String)> = Vec::new();
    for dir in ["../../docs/wiki/commands", "../../docs/wiki/sysvars"] {
        let Ok(files) = std::fs::read_dir(dir) else {
            continue;
        };
        println!("cargo:rerun-if-changed={dir}");
        let mut md_paths: Vec<PathBuf> = files
            .flatten()
            .map(|file| file.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "md"))
            .collect();
        md_paths.sort();
        for path in md_paths {
            println!("cargo:rerun-if-changed={}", path.display());
            let Some(name) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            let summary = text
                .lines()
                .skip(1)
                .take_while(|line| *line != "---")
                .find_map(|line| line.strip_prefix("summary:"))
                .map(|s| s.trim().replace('`', ""));
            if let Some(summary) = summary.filter(|s| !s.is_empty()) {
                entries.push((name.to_ascii_uppercase(), summary));
            }
        }
    }
    entries.sort();
    entries.dedup_by(|a, b| a.0 == b.0);
    let mut out = String::from("&[\n");
    for (name, summary) in &entries {
        out.push_str(&format!("    ({name:?}, {summary:?}),\n"));
    }
    out.push_str("]\n");
    let path = Path::new(&std::env::var("OUT_DIR").expect("OUT_DIR")).join("command_summaries.rs");
    std::fs::write(path, out).expect("write command summaries");
}
