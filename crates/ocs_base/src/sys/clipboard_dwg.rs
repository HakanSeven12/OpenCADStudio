//! The selection as a drawing on the system clipboard, in the format other
//! CAD programs paste objects from (#5387): `AutoCAD.r22`, the full path of a
//! temporary DWG as a NUL-terminated UTF-16 string. Rhino reads it and
//! writes it when it copies; the file has to stay on disk while it is on the
//! clipboard, since the program that pastes opens it then. Only Windows has
//! registered clipboard formats.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// The clipboard format the drawing's path goes under.
pub const FORMAT: &str = "AutoCAD.r22";

/// The last clipboard drawing written here or taken in from another
/// program, with its modification time: a paste finds it again and does
/// not read it a second time.
static KNOWN: Mutex<Option<(PathBuf, Option<std::time::SystemTime>)>> = Mutex::new(None);

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// `path` as the format holds it: UTF-16 (little-endian) ending in a NUL.
pub fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy()
        .encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// The path in the format's bytes: the UTF-16 text up to its first NUL.
pub fn path_from_bytes(bytes: &[u8]) -> Option<PathBuf> {
    let wide: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .take_while(|&unit| unit != 0)
        .collect();
    let text = String::from_utf16(&wide).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| PathBuf::from(text))
}

/// A new file name for a clipboard drawing. The earlier ones in the folder
/// are removed: the clipboard holds one copy at a time.
pub fn next_path() -> Option<PathBuf> {
    let folder = std::env::temp_dir().join("OpenCADStudio").join("clipboard");
    std::fs::create_dir_all(&folder).ok()?;
    if let Ok(entries) = std::fs::read_dir(&folder) {
        for entry in entries.flatten() {
            let _ = std::fs::remove_file(entry.path());
        }
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    Some(folder.join(format!("clip-{}-{stamp}.dwg", std::process::id())))
}

/// Remember `path` as this program's own clipboard drawing (or one already
/// taken in), so a paste does not read it back.
pub fn remember(path: &Path) {
    if let Ok(mut known) = KNOWN.lock() {
        *known = Some((path.to_path_buf(), modified(path)));
    }
}

/// The drawing another program put on the clipboard since the last copy or
/// paste here: `None` when there is none, it is the one written or taken in
/// last, or the file is gone.
pub fn foreign() -> Option<PathBuf> {
    let path = read()?;
    if !path.is_file() {
        return None;
    }
    let stamp = modified(&path);
    let known = KNOWN.lock().ok()?;
    (known.as_ref() != Some(&(path.clone(), stamp))).then_some(path)
}

fn read() -> Option<PathBuf> {
    #[cfg(all(target_os = "windows", not(any(test, feature = "test-isolation"))))]
    {
        let clipboard = super::clipboard_link::windows::Clipboard::open()?;
        path_from_bytes(&clipboard.bytes(FORMAT)?)
    }
    #[cfg(not(all(target_os = "windows", not(any(test, feature = "test-isolation")))))]
    {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_goes_on_as_nul_terminated_utf16_and_reads_back() {
        let path = Path::new(r"C:\Temp\ş clip.dwg");
        let bytes = path_bytes(path);
        assert_eq!(&bytes[bytes.len() - 2..], &[0, 0]);
        assert_eq!(&bytes[..2], &[b'C', 0]);
        // A writer may put more after the NUL: the path ends at it.
        let mut longer = bytes.clone();
        longer.extend_from_slice(&[b'x', 0, 0, 0]);
        assert_eq!(path_from_bytes(&longer).as_deref(), Some(path));
        assert_eq!(path_from_bytes(&[0, 0]), None);
    }
}
