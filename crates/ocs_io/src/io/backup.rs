use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::RwLock,
};

/// Where `.bak` files go (AutoCAD's MOVEBAK); `None` keeps them beside the
/// drawing.
static BACKUP_FOLDER: RwLock<Option<PathBuf>> = RwLock::new(None);

/// The folder `.bak` files are written to, if one is set.
pub fn backup_folder() -> Option<PathBuf> {
    BACKUP_FOLDER.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Send `.bak` files to `folder` (AutoCAD's MOVEBAK), or beside the drawing
/// with `None`.
pub fn set_backup_folder(folder: Option<PathBuf>) {
    *BACKUP_FOLDER.write().unwrap_or_else(|e| e.into_inner()) = folder;
}

/// Before overwriting `path`, copy the existing file to `<name>.bak` so a
/// faulty or accidental save can be recovered: in the backup folder when one
/// is set, otherwise beside the drawing. A failed backup never blocks the
/// save and never truncates the previous backup. A copy and not a rename: the
/// drawing keeps its place until the new one replaces it, and the folder may be
/// on another disk.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn write_backup(path: &Path) {
    write_backup_in(path, backup_folder().as_deref());
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn write_backup_in(path: &Path, folder: Option<&Path>) {
    if !path.exists() {
        return;
    }
    // A folder that cannot be created or written falls back to the sibling
    // backup, so the drawing is never saved without one.
    if let (Some(folder), Some(name)) = (folder, path.file_name()) {
        let backup = folder.join(name).with_extension("bak");
        if fs::create_dir_all(folder).is_ok()
            && copy_backup_to(path, &backup, copy_drawing).is_ok()
        {
            return;
        }
    }
    let _ = copy_backup(path, copy_drawing);
}

/// `fs::copy` closes the new file itself and drops the error a disk or network
/// drive gives only then.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn copy_drawing(path: &Path, backup: &mut fs::File) -> io::Result<()> {
    let mut drawing = fs::File::open(path)?;
    io::copy(&mut drawing, backup)?;
    let old = drawing.metadata()?;
    // As `fs::copy` does there.
    #[cfg(windows)]
    backup.set_modified(old.modified()?)?;
    backup.set_permissions(old.permissions())
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn copy_backup(
    path: &Path,
    copy: impl FnOnce(&Path, &mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    copy_backup_to(path, &path.with_extension("bak"), copy)
}

#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
fn copy_backup_to(
    path: &Path,
    backup: &Path,
    copy: impl FnOnce(&Path, &mut fs::File) -> io::Result<()>,
) -> io::Result<()> {
    use std::sync::atomic::{AtomicU64, Ordering};

    static SERIAL: AtomicU64 = AtomicU64::new(0);
    if path == backup {
        return Ok(());
    }

    // Reserve a sibling so concurrent saves cannot share a partial copy.
    let (temporary, mut file) = loop {
        let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
        let candidate =
            backup.with_file_name(format!(".ocs-backup-{}-{serial}.tmp", std::process::id()));
        match fs::File::create_new(&candidate) {
            Ok(file) => break (candidate, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let copied = copy(path, &mut file);
    let finished = super::finish_file(file, &temporary);
    let result = copied.and(finished).and_then(|()| fs::rename(&temporary, backup));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn partial_copy_preserves_previous_backup() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("ocs-backup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir)?;
        let drawing = dir.join("drawing.dwg");
        let backup = drawing.with_extension("bak");
        fs::write(&drawing, b"current drawing")?;
        fs::write(&backup, b"previous backup")?;

        let result = copy_backup(&drawing, |_, destination| {
            destination.write_all(b"partial")?;
            Err(io::Error::other("injected copy failure"))
        });
        let after_failure = fs::read(&backup)?;
        let files_after_failure = fs::read_dir(&dir)?.count();
        write_backup(&drawing);
        let after_success = fs::read(&backup)?;
        fs::remove_dir_all(dir)?;

        assert_eq!(result.unwrap_err().to_string(), "injected copy failure");
        assert_eq!(after_failure, b"previous backup");
        assert_eq!(files_after_failure, 2);
        assert_eq!(after_success, b"current drawing");
        Ok(())
    }

    #[test]
    fn backup_goes_to_the_chosen_folder() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("ocs-movebak-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir)?;
        let drawing = dir.join("drawing.dwg");
        let folder = dir.join("backups");
        fs::write(&drawing, b"current drawing")?;

        write_backup_in(&drawing, Some(&folder));
        let moved = fs::read(folder.join("drawing.bak"))?;
        let sibling_written = drawing.with_extension("bak").exists();

        // A folder that cannot be created (a file is in the way) falls back
        // to the sibling backup.
        let blocked = dir.join("blocked");
        fs::write(&blocked, b"")?;
        write_backup_in(&drawing, Some(&blocked.join("sub")));
        let fallback = fs::read(drawing.with_extension("bak"))?;
        fs::remove_dir_all(dir)?;

        assert_eq!(moved, b"current drawing");
        assert!(!sibling_written);
        assert_eq!(fallback, b"current drawing");
        Ok(())
    }
}
