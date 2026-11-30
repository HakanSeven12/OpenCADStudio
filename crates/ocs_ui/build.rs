//! Build script: pairs the 32 px icons with their 16 px drawings for the
//! UI (`icon_pairs.rs` in `OUT_DIR`).

use std::path::{Path, PathBuf};

fn main() {
    write_icon_pairs();
}

/// Pair every icon drawn for 32 px (`assets/icons/32/<p>`) with its 16 px
/// drawing (`assets/icons/<p>`) in `$OUT_DIR/icon_pairs.rs`, so the UI can
/// find the large art from the small art's bytes.
fn write_icon_pairs() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let icons = manifest.join("../../assets").join("icons");
    // A missing watched path makes Cargo rerun the script on every build.
    if icons.is_dir() {
        println!("cargo:rerun-if-changed=../../assets/icons");
    }
    let large_root = icons.join("32");
    if large_root.is_dir() {
        println!("cargo:rerun-if-changed=../../assets/icons/32");
    }
    let mut relative = Vec::new();
    let mut dirs = Vec::new();
    collect_svgs(&large_root, &large_root, &mut relative, &mut dirs);
    dirs.sort();
    for dir in &dirs {
        let large_dir = Path::new("../../assets").join("icons").join("32").join(dir);
        println!("cargo:rerun-if-changed={}", large_dir.display());
        if icons.join(dir).is_dir() {
            let small_dir = Path::new("../../assets").join("icons").join(dir);
            println!("cargo:rerun-if-changed={}", small_dir.display());
        }
    }
    relative.sort();

    let mut source = String::from("pub static ICON_PAIRS: &[(&[u8], &[u8])] = &[\n");
    for path in &relative {
        let large_rel = Path::new("../../assets").join("icons").join("32").join(path);
        println!("cargo:rerun-if-changed={}", large_rel.display());
        let small = icons.join(path);
        if !small.is_file() {
            println!(
                "cargo:warning=assets/icons/32/{} has no 16 px partner",
                path.display()
            );
            continue;
        }
        let small_rel = Path::new("../../assets").join("icons").join(path);
        println!("cargo:rerun-if-changed={}", small_rel.display());
        let large = large_root.join(path);
        source.push_str(&format!(
            "    (include_bytes!({:?}), include_bytes!({:?})),\n",
            small.display().to_string(),
            large.display().to_string()
        ));
    }
    source.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("icon_pairs.rs");
    std::fs::write(out, source).expect("write icon_pairs.rs");
}

/// Every `.svg` and subdirectory below `dir`, as paths relative to `root`.
fn collect_svgs(root: &Path, dir: &Path, files: &mut Vec<PathBuf>, dirs: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Ok(rel) = path.strip_prefix(root) {
                dirs.push(rel.to_path_buf());
            }
            collect_svgs(root, &path, files, dirs);
        } else if path.extension().is_some_and(|ext| ext == "svg") {
            if let Ok(rel) = path.strip_prefix(root) {
                files.push(rel.to_path_buf());
            }
        }
    }
}
