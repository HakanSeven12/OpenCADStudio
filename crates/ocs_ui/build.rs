//! Build script: pairs the 32 px icons with their 16 px drawings for the
//! UI (`icon_pairs.rs` in `OUT_DIR`), and names every 16 px icon for the
//! customization file (`icon_names.rs`, with `ICON_LEAVES` for the file
//! names no other icon has).

use std::path::{Path, PathBuf};

fn main() {
    write_icon_pairs();
    write_icon_names();
}

/// Name every 16 px icon (`assets/icons/<name>.svg`, outside `32/`) in
/// `$OUT_DIR/icon_names.rs`, sorted, so a customization file can refer to
/// a built-in picture as `draw/line`.
fn write_icon_names() {
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let icons = manifest.join("../../assets").join("icons");
    let mut relative = Vec::new();
    let mut dirs = Vec::new();
    collect_svgs(&icons, &icons, &mut relative, &mut dirs);
    for dir in &dirs {
        if !dir.starts_with("32") {
            let watched = Path::new("../../assets").join("icons").join(dir);
            println!("cargo:rerun-if-changed={}", watched.display());
        }
    }
    let mut named: Vec<(String, PathBuf)> = relative
        .into_iter()
        .filter(|path| !path.starts_with("32"))
        .map(|path| {
            let name = path
                .with_extension("")
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("/");
            (name, path)
        })
        .collect();
    named.sort();
    let mut source = String::from("pub static ICON_NAMES: &[(&str, &[u8])] = &[\n");
    for (name, path) in &named {
        source.push_str(&format!(
            "    ({:?}, include_bytes!({:?})),\n",
            name,
            icons.join(path).display().to_string()
        ));
    }
    source.push_str("];\n");
    // The file names without their folder that only one icon has, sorted:
    // `gc_horizontal` finds `constrain/gc_horizontal` whatever its folder.
    let mut leaves: Vec<(String, String)> = named
        .iter()
        .map(|(name, _)| {
            let leaf = name.rsplit('/').next().unwrap_or(name).to_string();
            (leaf, name.clone())
        })
        .collect();
    leaves.sort();
    let unique: Vec<&(String, String)> = leaves
        .iter()
        .enumerate()
        .filter(|(i, (leaf, _))| {
            let before = i.checked_sub(1).and_then(|j| leaves.get(j));
            let after = leaves.get(i + 1);
            before.is_none_or(|(other, _)| other != leaf)
                && after.is_none_or(|(other, _)| other != leaf)
        })
        .map(|(_, pair)| pair)
        .collect();
    source.push_str("pub static ICON_LEAVES: &[(&str, &str)] = &[\n");
    for (leaf, name) in unique {
        source.push_str(&format!("    ({leaf:?}, {name:?}),\n"));
    }
    source.push_str("];\n");
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("icon_names.rs");
    std::fs::write(out, source).expect("write icon_names.rs");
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
        let large_rel = Path::new("../../assets")
            .join("icons")
            .join("32")
            .join(path);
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
