//! Finding a file a drawing refers to, wherever the reference was written.

use std::path::Path;

/// Resolve a (possibly foreign / absolute) image path to an existing file:
/// as stored, then relative to the drawing folder, then just the file name
/// next to the drawing, then where the file lies if it moved together with
/// the drawing ([`moved_with_drawing`]). Folders and names may differ from the
/// stored ones in letter case. A path on a server that the user has
/// not allowed is not opened: only its file name is looked for.
pub fn resolve_image_file(raw: &str, base_dir: Option<&Path>) -> Option<String> {
    let allowed = crate::servers::allowed(raw);
    if allowed && Path::new(raw).is_file() {
        return Some(raw.to_string());
    }
    let find = |path: &Path| find_ignoring_case(path).map(|path| path.to_string_lossy().into_owned());
    if let Some(found) = allowed.then(|| find(Path::new(raw))).flatten() {
        return Some(found);
    }
    let base_dir = base_dir?;
    // A relative path written on Windows (`.\images\a.tif`) keeps its
    // backslashes on other systems, where they are not separators.
    let relative = if cfg!(windows) {
        std::borrow::Cow::Borrowed(raw)
    } else {
        std::borrow::Cow::Owned(raw.replace('\\', "/"))
    };
    // On Windows, a network path replaces the folder it is joined to.
    let joined = base_dir.join(&*relative);
    if let Some(found) = allowed.then(|| find(&joined)).flatten() {
        return Some(found);
    }
    let name = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    if let Some(found) = find(&base_dir.join(name)) {
        return Some(found);
    }
    if !allowed {
        return None;
    }
    moved_with_drawing(raw, base_dir)
        .into_iter()
        .find_map(|path| find(&path))
}

/// `path` if it is a file, else the file whose every folder and name match
/// it apart from letter case: a drawing made on Windows names
/// `PEOPLE/Marco` for a folder that is `People/MARCO` on disk (#4709).
pub fn find_ignoring_case(path: &Path) -> Option<std::path::PathBuf> {
    use std::path::Component;
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    if !path.has_root() {
        return None;
    }
    let mut here = std::path::PathBuf::new();
    for c in path.components() {
        let Component::Normal(name) = c else {
            here.push(c);
            continue;
        };
        let exact = here.join(name);
        if exact.exists() {
            here = exact;
            continue;
        }
        let wanted = name.to_string_lossy().to_lowercase();
        let entry = std::fs::read_dir(&here)
            .ok()?
            .flatten()
            .find(|e| e.file_name().to_string_lossy().to_lowercase() == wanted)?;
        here = entry.path();
    }
    here.is_file().then_some(here)
}

/// Where a file stored with a full path lies when its folders were moved or
/// copied together with the drawing's: a project under `D:\Work` on one
/// computer and `/home/me/Work` on another. A folder above the drawing that
/// the stored path also names is taken for the same folder, the nearest one
/// first; last comes the drawing's own folder with the subfolder the file was
/// in. For a relative path only that last one: a drawing recovered from a copy
/// elsewhere still names the way from there.
pub fn moved_with_drawing(raw: &str, base_dir: &Path) -> Vec<std::path::PathBuf> {
    let unified = raw.trim().replace('\\', "/");
    let drive = unified.as_bytes().get(1) == Some(&b':');
    let parts: Vec<&str> = unified
        .split('/')
        .skip(usize::from(drive))
        .filter(|part| !part.is_empty() && *part != ".")
        .collect();
    let below = |folder: &Path, tail: &[&str]| {
        let mut path = folder.to_path_buf();
        path.extend(tail);
        path
    };
    let full = drive || unified.starts_with('/');
    if !full || parts.contains(&"..") {
        return match parts[..] {
            [.., folder, name] if folder != ".." && name != ".." => vec![below(base_dir, &[folder, name])],
            _ => Vec::new(),
        };
    }
    if parts.len() < 2 {
        return Vec::new();
    }
    let folders = &parts[..parts.len() - 1];
    let mut out = Vec::new();
    for folder in base_dir.ancestors() {
        let Some(name) = folder.file_name().map(|name| name.to_string_lossy().to_lowercase())
        else {
            continue;
        };
        if let Some(at) = folders.iter().rposition(|part| part.to_lowercase() == name) {
            out.push(below(folder, &parts[at + 1..]));
        }
    }
    if parts.len() > 2 {
        out.push(below(base_dir, &parts[parts.len() - 2..]));
    }
    out
}

/// Create a uniquely named sibling temporary file with `create_new(true)` so
/// atomic writes never follow or collide with a predictable temp path.
#[cfg(not(target_arch = "wasm32"))]
pub fn create_atomic_temp(path: &Path) -> std::io::Result<(std::path::PathBuf, std::fs::File)> {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    use std::sync::atomic::{AtomicU64, Ordering};

    static SERIAL: AtomicU64 = AtomicU64::new(1);
    let dir = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let base = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty() && name != "." && name != "..")
        .unwrap_or_else(|| "file".to_string());
    for _ in 0..32 {
        let seq = SERIAL.fetch_add(1, Ordering::Relaxed);
        let mut hasher = RandomState::new().build_hasher();
        hasher.write_u64(seq);
        let rand_val = hasher.finish();
        let candidate = dir.join(format!(
            ".{base}.ocs-tmp-{}-{seq:x}-{rand_val:016x}",
            std::process::id()
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "could not allocate unique temporary file",
    ))
}

/// Write `bytes` atomically to `path` via a unique sibling temp file + `sync_all`.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_file_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write as _;
    let (temp_path, mut file) = create_atomic_temp(path)?;
    let write_res = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&temp_path);
        return Err(err);
    }
    let rename_res = std::fs::rename(&temp_path, path);
    if rename_res.is_err() {
        let _ = std::fs::remove_file(&temp_path);
    }
    rename_res
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    /// A project folder copied from another computer: the pictures it holds
    /// are found although the drawing names them by their old full path.
    #[test]
    fn a_file_moved_with_its_drawing_is_found() {
        let root = std::env::temp_dir().join(format!("ocs-moved-{}", std::process::id()));
        let drawings = root.join("Site/dwg");
        for folder in ["Site/dwg/Maps", "Site/photos", "Other"] {
            std::fs::create_dir_all(root.join(folder)).unwrap();
        }
        let file = |path: &str| {
            std::fs::write(root.join(path), b"x").unwrap();
            root.join(path).to_string_lossy().replace('\\', "/")
        };
        let map = file("Site/dwg/Maps/map.png");
        let roof = file("Site/photos/roof.jpg");
        file("Other/far.png");
        let find = |raw: &str| {
            resolve_image_file(raw, Some(&drawings)).map(|path| path.replace('\\', "/"))
        };
        // Below the drawing's folder, and beside it.
        assert_eq!(find(r"Q:\Work\Site\dwg\Maps\map.png"), Some(map.clone()));
        assert_eq!(find(r"Q:\Work\SITE\photos\roof.jpg"), Some(roof));
        assert_eq!(find("/no/such/Site/dwg/Maps/map.png"), Some(map.clone()));
        // The drawing's folder got another name.
        assert_eq!(find(r"Q:\Work\Old name\Maps\map.png"), Some(map.clone()));
        // Saved from a recovery copy that lay in a folder of its own.
        assert_eq!(find("../../app/autosave/Maps/map.png"), Some(map.clone()));
        assert_eq!(find("Site/dwg/Maps/map.png"), Some(map));
        // Nothing in common: not found, and not guessed from the name alone.
        assert_eq!(find(r"Q:\Work\Elsewhere\far.png"), None);
        assert_eq!(find(r"..\Q\Site\photos\roof.jpg"), None);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Drawings made on Windows name their pictures in any letter case; on
    /// Linux the names on disk differ.
    #[test]
    fn a_file_named_in_another_letter_case_is_found() {
        let root = std::env::temp_dir().join(format!("ocs-case-{}", std::process::id()));
        std::fs::create_dir_all(root.join("Site/Maps")).unwrap();
        for path in ["Site/logo.PNG", "Site/Maps/plan.jpg"] {
            std::fs::write(root.join(path), b"x").unwrap();
        }
        let site = root.join("Site");
        let same = |raw: &str, path: &str| {
            let found = resolve_image_file(raw, Some(&site)).expect(raw);
            assert_eq!(
                std::fs::canonicalize(found).unwrap(),
                std::fs::canonicalize(root.join(path)).unwrap(),
                "{raw}"
            );
        };
        same("Logo.png", "Site/logo.PNG");
        same(r".\maps\PLAN.JPG", "Site/Maps/plan.jpg");
        same(r"Q:\Elsewhere\LOGO.png", "Site/logo.PNG");
        same(r"Q:\Work\SITE\MAPS\plan.jpg", "Site/Maps/plan.jpg");
        same(&root.join("site/maps/Plan.jpg").to_string_lossy(), "Site/Maps/plan.jpg");
        assert_eq!(resolve_image_file("other.png", Some(&site)), None);
        std::fs::remove_dir_all(root).unwrap();
    }
}
