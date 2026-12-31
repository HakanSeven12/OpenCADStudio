//! Opening a file inside one folder without a check-then-open race.
//!
//! A path checked and then opened can be redirected in between: the name that
//! was checked is not the file that ends up open. These helpers open first and
//! judge the handle: the path the opened file really has must lie inside the
//! work folder, and the handle must be the inode's only link. Because the
//! caller keeps the handle, a swap after the check cannot redirect the read or
//! write that follows.
//!
//! Managed mode (see `ocs_mcp`) names the same folder in `OPENAEC_MAP`; this
//! is the part of the guard that the process doing the opening can enforce.

use std::fs::{File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

/// The work folder a managed deployment names in its environment, if any.
///
/// `None`: not managed, every path is allowed. `Some(Err)`: managed but the
/// folder is unusable, so every file is refused (the same fail-closed rule as
/// the MCP adapter).
pub fn work_folder() -> Option<Result<PathBuf, String>> {
    (std::env::var("OPENAEC_BEHEERD").as_deref() == Ok("1")).then(|| {
        std::env::var_os("OPENAEC_MAP")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| {
                "managed mode without a work folder: OPENAEC_MAP is not an absolute path"
                    .to_string()
            })
    })
}

/// Open `path` for reading, refusing anything that resolves outside `root`.
pub fn open(root: &Path, path: &Path) -> io::Result<File> {
    let file = OpenOptions::new().read(true).open(path)?;
    verify(root, &file)?;
    Ok(file)
}

/// Open `path` for writing, refusing anything that resolves outside `root`.
///
/// The file is created if needed and judged by its handle *before* it is
/// emptied, so a refused target keeps its content. A file this call created
/// outside the folder is removed again.
pub fn create(root: &Path, path: &Path) -> io::Result<File> {
    let (file, created) = match OpenOptions::new().write(true).create_new(true).open(path) {
        Ok(file) => (file, true),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            (OpenOptions::new().write(true).open(path)?, false)
        }
        Err(error) => return Err(error),
    };
    if let Err(error) = verify(root, &file) {
        drop(file);
        if created {
            let _ = std::fs::remove_file(path);
        }
        return Err(error);
    }
    file.set_len(0)?;
    Ok(file)
}

/// The opened file's real path must be inside `root`, and it must be the only
/// name of its inode, so a hard link planted in the folder cannot reach an
/// outside file.
fn verify(root: &Path, file: &File) -> io::Result<()> {
    let root = plain_path(&root.canonicalize()?);
    let real = final_path(file)?;
    if !inside(&root, &real) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "{} resolves outside the work folder {}",
                real.display(),
                root.display()
            ),
        ));
    }
    if links(file) > 1 {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} has more than one link", real.display()),
        ));
    }
    Ok(())
}

/// Whether `path` is `root` or lies below it. Windows compares without case,
/// as its filesystem does; elsewhere whole path components must match, so
/// `/work` never accepts `/workshop`.
fn inside(root: &Path, path: &Path) -> bool {
    #[cfg(windows)]
    {
        let root = root.to_string_lossy().to_lowercase();
        let root = root.trim_end_matches('\\');
        let path = path.to_string_lossy().to_lowercase();
        path == root || path.starts_with(&format!("{root}\\"))
    }
    #[cfg(not(windows))]
    {
        path.starts_with(root)
    }
}

/// The path of the file the handle really holds.
#[cfg(windows)]
fn final_path(file: &File) -> io::Result<PathBuf> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFinalPathNameByHandleW, FILE_NAME_NORMALIZED, VOLUME_NAME_DOS,
    };
    let handle = file.as_raw_handle() as HANDLE;
    let mut buffer = vec![0u16; 512];
    loop {
        // SAFETY: the handle belongs to `file`, which outlives the call, and
        // the length given is the length of the live buffer.
        let len = unsafe {
            GetFinalPathNameByHandleW(
                handle,
                buffer.as_mut_ptr(),
                buffer.len() as u32,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        };
        if len == 0 {
            return Err(io::Error::last_os_error());
        }
        let len = len as usize;
        if len < buffer.len() {
            let text = String::from_utf16_lossy(&buffer[..len]);
            return Ok(PathBuf::from(plain(&text)));
        }
        buffer.resize(len + 1, 0);
    }
}

/// A canonical Windows path without the `\\?\` prefix the API returns, so it
/// compares with an ordinary configured path.
#[cfg(windows)]
fn plain(text: &str) -> String {
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        text.to_string()
    }
}

/// `path` in the ordinary form on this platform (see [`plain`]).
fn plain_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        PathBuf::from(plain(&path.to_string_lossy()))
    }
    #[cfg(not(windows))]
    {
        path.to_path_buf()
    }
}

/// The path of the file the handle really holds.
#[cfg(target_os = "linux")]
fn final_path(file: &File) -> io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    // /proc is the only portable way to ask a Linux handle for its path; a
    // system without it refuses the file rather than guessing.
    std::fs::read_link(format!("/proc/self/fd/{}", file.as_raw_fd()))
}

/// The path of the file the handle really holds.
#[cfg(target_os = "macos")]
fn final_path(file: &File) -> io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    let mut buffer = [0u8; libc::PATH_MAX as usize];
    let fd = file.as_raw_fd();
    // SAFETY: `fd` belongs to `file`, which outlives the call. F_GETPATH writes
    // at most PATH_MAX bytes, the size of the buffer.
    if unsafe { libc::fcntl(fd, libc::F_GETPATH, buffer.as_mut_ptr()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    let end = buffer.iter().position(|&byte| byte == 0).unwrap_or(buffer.len());
    Ok(PathBuf::from(String::from_utf8_lossy(&buffer[..end]).into_owned()))
}

/// The path of the file the handle really holds; platforms without a way to
/// ask refuse it.
#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn final_path(_: &File) -> io::Result<PathBuf> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "this platform cannot report the path of an open file",
    ))
}

/// How many names the opened inode has.
#[cfg(unix)]
fn links(file: &File) -> u64 {
    use std::os::unix::fs::MetadataExt;
    file.metadata().map(|meta| meta.nlink()).unwrap_or(1)
}

#[cfg(windows)]
fn links(file: &File) -> u32 {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let handle = file.as_raw_handle() as HANDLE;
    // SAFETY: a plain C struct of integers, for which all zeroes is a value.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle belongs to `file`, which outlives the call, and
    // `info` is a live struct of the type the call fills.
    if unsafe { GetFileInformationByHandle(handle, &mut info) } == 0 {
        return 1;
    }
    info.nNumberOfLinks
}

#[cfg(not(any(unix, windows)))]
fn links(_: &File) -> u32 {
    1
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    /// A work folder and its outside neighbour, in one temp directory.
    fn folders() -> (tempfile::TempDir, PathBuf, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("work");
        let outside = temp.path().join("outside");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        (temp, root, outside)
    }

    #[test]
    fn a_file_inside_opens_and_one_outside_is_refused() {
        let (_temp, root, outside) = folders();
        let inside = root.join("in.txt");
        std::fs::write(&inside, "hello").unwrap();
        let outside_file = outside.join("out.txt");
        std::fs::write(&outside_file, "secret").unwrap();

        let mut file = open(&root, &inside).unwrap();
        let mut text = String::new();
        file.read_to_string(&mut text).unwrap();
        assert_eq!(text, "hello");

        let refused = open(&root, &outside_file);
        assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn a_sibling_whose_name_shares_a_prefix_is_outside() {
        let (temp, root, _) = folders();
        let sibling = temp.path().join("work-elsewhere");
        std::fs::create_dir_all(&sibling).unwrap();
        let file = sibling.join("out.txt");
        std::fs::write(&file, "secret").unwrap();
        assert!(open(&root, &file).is_err());
    }

    #[test]
    fn a_hard_link_to_an_outside_file_is_refused() {
        let (_temp, root, outside) = folders();
        let outside_file = outside.join("out.txt");
        std::fs::write(&outside_file, "secret").unwrap();
        let planted = root.join("planted.txt");
        if std::fs::hard_link(&outside_file, &planted).is_err() {
            return; // the filesystem does not support hard links
        }
        let refused = open(&root, &planted);
        assert_eq!(refused.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn a_refused_write_target_keeps_its_content() {
        let (_temp, root, outside) = folders();
        let target = outside.join("keep.txt");
        std::fs::write(&target, "keep").unwrap();
        assert!(create(&root, &target).is_err());
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "keep");
    }

    #[test]
    fn a_write_inside_creates_and_then_empties() {
        let (_temp, root, _) = folders();
        let target = root.join("new.txt");
        std::fs::write(&target, "old").unwrap();
        let mut file = create(&root, &target).unwrap();
        file.write_all(b"new").unwrap();
        drop(file);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "new");

        let fresh = root.join("fresh.txt");
        let mut file = create(&root, &fresh).unwrap();
        file.write_all(b"made").unwrap();
        drop(file);
        assert_eq!(std::fs::read_to_string(&fresh).unwrap(), "made");
    }

    #[cfg(windows)]
    #[test]
    fn a_directory_junction_that_leads_outside_is_refused() {
        let (temp, root, outside) = folders();
        let file = outside.join("out.txt");
        std::fs::write(&file, "secret").unwrap();
        let junction = root.join("gate");
        let status = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&junction)
            .arg(&outside)
            .status();
        if !matches!(status, Ok(status) if status.success()) {
            return; // junction creation is not available here
        }
        assert!(open(&root, &junction.join("out.txt")).is_err());
        drop(temp);
    }
}
