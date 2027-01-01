//! Native drawing edit leases and external-change fingerprints.
//!
//! The sidecar lock survives the editor's atomic temp-file replacement, while
//! the drawing lock interoperates with platform `flock` / `LockFileEx` users.
//! Neither mechanism can force every third-party Unix application to cooperate,
//! so saves also compare [`FileFingerprint`] immediately before replacement.

use std::fs::{File, OpenOptions, TryLockError};
use std::hash::{Hash, Hasher};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::code_page_encoding;

const SAMPLE_BYTES: usize = 64 * 1024;

#[derive(Debug, Clone)]
pub struct FileFingerprint {
    len: u64,
    modified_ns: Option<u128>,
    sample_hash: u64,
}

/// Same length, same sampled content and the same modification time. A
/// modification time cut to whole seconds counts as the same time: sync
/// clients write it back that way after uploading an unchanged file, which
/// otherwise stops the next save as "changed outside Open CAD Studio".
impl PartialEq for FileFingerprint {
    fn eq(&self, other: &Self) -> bool {
        self.len == other.len
            && self.sample_hash == other.sample_hash
            && same_modified(self.modified_ns, other.modified_ns)
    }
}

impl Eq for FileFingerprint {}

fn same_modified(a: Option<u128>, b: Option<u128>) -> bool {
    const SECOND_NS: u128 = 1_000_000_000;
    match (a, b) {
        (Some(a), Some(b)) => {
            a == b || ((a % SECOND_NS == 0 || b % SECOND_NS == 0) && a / SECOND_NS == b / SECOND_NS)
        }
        (a, b) => a == b,
    }
}

impl FileFingerprint {
    pub fn capture(path: &Path) -> std::io::Result<Self> {
        Self::capture_from(&mut File::open(path)?)
    }

    /// Fingerprint an already-open drawing handle.
    pub fn capture_from(file: &mut File) -> std::io::Result<Self> {
        let metadata = file.metadata()?;
        let len = metadata.len();
        let modified_ns = metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_nanos());

        let mut offsets = vec![0];
        if len > SAMPLE_BYTES as u64 {
            offsets.push((len / 2).saturating_sub((SAMPLE_BYTES / 2) as u64));
            offsets.push(len.saturating_sub(SAMPLE_BYTES as u64));
        }
        offsets.sort_unstable();
        offsets.dedup();

        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        len.hash(&mut hasher);
        for offset in offsets {
            file.seek(SeekFrom::Start(offset))?;
            let mut remaining = (len.saturating_sub(offset)).min(SAMPLE_BYTES as u64) as usize;
            let mut buffer = vec![0_u8; remaining];
            let mut read = 0;
            while remaining > 0 {
                let count = file.read(&mut buffer[read..])?;
                if count == 0 {
                    break;
                }
                read += count;
                remaining -= count;
            }
            offset.hash(&mut hasher);
            buffer[..read].hash(&mut hasher);
        }

        Ok(Self {
            len,
            modified_ns,
            sample_hash: hasher.finish(),
        })
    }
}

#[cfg(unix)]
pub fn path_matches_file(path: &Path, file: &File) -> std::io::Result<bool> {
    use std::os::unix::fs::MetadataExt;

    let path_metadata = std::fs::metadata(path)?;
    let file_metadata = file.metadata()?;
    Ok(path_metadata.dev() == file_metadata.dev() && path_metadata.ino() == file_metadata.ino())
}

#[cfg(target_os = "windows")]
pub fn path_matches_file(path: &Path, file: &File) -> std::io::Result<bool> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    };

    let path_file = OpenOptions::new()
        .access_mode(0)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .open(path)?;
    Ok(windows_file_identity(&path_file)? == windows_file_identity(file)?)
}

#[cfg(target_os = "windows")]
fn windows_file_identity(file: &File) -> std::io::Result<(u32, u64)> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle belongs to `file`, which outlives the call, and
    // `info` is a live struct of the type the call fills.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle() as _, &mut info) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    let index = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
    Ok((info.dwVolumeSerialNumber, index))
}

#[cfg(not(any(unix, target_os = "windows")))]
pub fn path_matches_file(path: &Path, file: &File) -> std::io::Result<bool> {
    let mut path_file = File::open(path)?;
    let mut leased_file = file.try_clone()?;
    Ok(FileFingerprint::capture_from(&mut path_file)?
        == FileFingerprint::capture_from(&mut leased_file)?)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EditLeaseError {
    Locked(String),
    Unavailable(String),
}

impl std::fmt::Display for EditLeaseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Locked(message) | Self::Unavailable(message) => f.write_str(message),
        }
    }
}

/// Who has a drawing open, from the `.dwl` file beside it: AutoCAD writes one
/// for each drawing it edits, and so does [`EditLease`] (#6439).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DrawingOwner {
    pub user: String,
    pub machine: String,
    /// The long date and the time, as the writer's system writes them.
    pub since: String,
}

impl DrawingOwner {
    /// The owner the files beside drawing `path` name: the `.dwl2`, which is
    /// always UTF-8, else the `.dwl`.
    pub fn of(path: &Path) -> Option<Self> {
        let xml = std::fs::read(path.with_extension("dwl2")).ok();
        if let Some(owner) = xml.and_then(|bytes| Self::from_xml(&String::from_utf8(bytes).ok()?)) {
            return Some(owner);
        }
        let bytes = std::fs::read(path.with_extension("dwl")).ok()?;
        Self::from_lines(&bytes, code_page_encoding(ocs_base::sys::ansi_code_page()))
    }

    /// The `.dwl2`, read tag by tag: the one of AutoCAD opens with a
    /// declaration that lacks its second `?`, which an XML parser refuses.
    fn from_xml(text: &str) -> Option<Self> {
        let tag = |name: &str| {
            let (_, rest) = text.split_once(&format!("<{name}>"))?;
            let (value, _) = rest.split_once(&format!("</{name}>"))?;
            let value = value.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'");
            Some(value.replace("&amp;", "&").trim_matches(['\0', ' ', '\r', '\n']).to_string())
        };
        Some(Self {
            user: tag("username").filter(|user| !user.is_empty())?,
            machine: tag("machinename").unwrap_or_default(),
            since: tag("datetime").unwrap_or_default(),
        })
    }

    /// The lines of a `.dwl`: UTF-8 when they are valid as that, else in
    /// `ansi`, the Windows code page AutoCAD writes them in.
    fn from_lines(bytes: &[u8], ansi: &'static encoding_rs::Encoding) -> Option<Self> {
        let text = match std::str::from_utf8(bytes) {
            Ok(text) => text.into(),
            Err(_) => ansi.decode_without_bom_handling(bytes).0,
        };
        let mut lines = text.lines().map(|line| line.trim_matches(['\0', ' ', '\r']).to_string());
        let owner = Self {
            user: lines.next()?,
            machine: lines.next().unwrap_or_default(),
            since: lines.next().unwrap_or_default(),
        };
        (!owner.user.is_empty()).then_some(owner)
    }

    /// This user, on this computer, now.
    pub fn me() -> Self {
        let env = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty());
        let host = || Some(std::fs::read_to_string("/etc/hostname").ok()?.trim().to_string());
        Self {
            user: env("USERNAME").or_else(|| env("USER")).unwrap_or_default(),
            machine: env("COMPUTERNAME").or_else(|| env("HOSTNAME")).or_else(host).unwrap_or_default(),
            since: ocs_model::entities::field::long_date_time_now(),
        }
    }
}

impl std::fmt::Display for DrawingOwner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} ({}), {}", self.user, self.machine, self.since)
    }
}

/// The text of a `.dwl`: in the system's code page on Windows. Elsewhere
/// there is none, and it stays UTF-8.
fn dwl_bytes(text: &str) -> Vec<u8> {
    if cfg!(target_os = "windows") {
        code_page_encoding(ocs_base::sys::ansi_code_page()).encode(text).0.into_owned()
    } else {
        text.as_bytes().to_vec()
    }
}

/// The `.dwl` pair of a drawing held for editing: user, machine and date
/// lines in the Windows code page, and the same as XML in UTF-8. It goes with
/// the lease.
#[derive(Debug)]
struct OwnerFiles(PathBuf);

impl OwnerFiles {
    /// `sole` when nobody else can have the drawing open: a file that a
    /// crash left behind is taken over then. Someone else's is left alone.
    fn write(path: &Path, sole: bool) -> Option<Self> {
        if !path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dwg")) {
            return None;
        }
        let me = DrawingOwner::me();
        let foreign = DrawingOwner::of(path)
            .is_some_and(|owner| (&owner.user, &owner.machine) != (&me.user, &me.machine));
        if foreign && !sole {
            return None;
        }
        let DrawingOwner { user, machine, since } = me;
        let escaped = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;");
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<whprops>\n<username>{}</username>\n\
             <machinename>{} </machinename>\n<fullname></fullname>\n<datetime>{since}</datetime>\n</whprops>",
            escaped(&user),
            escaped(&machine)
        );
        let files = Self(path.to_path_buf());
        write_hidden(&path.with_extension("dwl"), &dwl_bytes(&format!("{user}\n{machine} \n{since}"))).ok()?;
        let _ = write_hidden(&path.with_extension("dwl2"), xml.as_bytes());
        Some(files)
    }
}

impl Drop for OwnerFiles {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(self.0.with_extension("dwl"));
        let _ = std::fs::remove_file(self.0.with_extension("dwl2"));
    }
}

/// Write a small file that Windows hides, as it does the edit lock (#2671).
fn write_hidden(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.attributes(windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN);
    }
    options.open(path)?.write_all(bytes)
}

#[derive(Debug)]
pub struct EditLease {
    /// Before the sidecar, so that it goes while the lock is still held.
    _owner: Option<OwnerFiles>,
    _sidecar: File,
    drawing: Option<File>,
    lock_path: PathBuf,
    platform_warning: Option<String>,
}

impl EditLease {
    pub fn acquire(path: &Path) -> Result<Self, EditLeaseError> {
        let canonical = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        Self::take(&canonical).map_err(|error| match (error, DrawingOwner::of(&canonical)) {
            (EditLeaseError::Locked(message), Some(owner)) => {
                EditLeaseError::Locked(crate::tf!("{message} Opened by {owner}").into_owned())
            }
            (error, _) => error,
        })
    }

    fn take(canonical: &Path) -> Result<Self, EditLeaseError> {
        let lock_path = sidecar_path(canonical);
        let mut options = OpenOptions::new();
        options.read(true).write(true).create(true);
        // Its name starts with a dot, which hides it on Linux and macOS;
        // Windows hides it by attribute (#2671).
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::fs::OpenOptionsExt;
            options.attributes(windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_HIDDEN);
        }
        let mut sidecar = options.open(&lock_path).map_err(|error| {
            EditLeaseError::Unavailable(format!(
                "Could not create edit lock {}: {error}",
                lock_path.display()
            ))
        })?;

        match sidecar.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                let owner = std::fs::read_to_string(&lock_path)
                    .ok()
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty())
                    .unwrap_or_else(|| "another Open CAD Studio session".to_string());
                return Err(EditLeaseError::Locked(format!(
                    "Drawing edit lock is held by {owner}."
                )));
            }
            Err(TryLockError::Error(error)) => {
                // A folder without file locks (a Flatpak document portal
                // answers ENOSYS) keeps no lock: leave no lock file behind.
                drop(sidecar);
                let _ = std::fs::remove_file(&lock_path);
                return Err(EditLeaseError::Unavailable(format!(
                    "Could not acquire edit lock {}: {error}",
                    lock_path.display()
                )));
            }
        }

        let _ = sidecar.set_len(0);
        let _ = sidecar.seek(SeekFrom::Start(0));
        let _ = writeln!(
            sidecar,
            "Open CAD Studio pid={} path={}",
            std::process::id(),
            canonical.display()
        );
        let _ = sidecar.flush();

        let (drawing, platform_warning) = match acquire_drawing_lock(canonical) {
            Ok(lock) => lock,
            Err(error) => {
                let _ = std::fs::remove_file(&lock_path);
                return Err(error);
            }
        };
        // Without the platform's lock another program may hold the drawing.
        let sole = drawing.is_some() && cfg!(target_os = "windows");
        Ok(Self {
            _owner: OwnerFiles::write(canonical, sole),
            _sidecar: sidecar,
            drawing,
            lock_path,
            platform_warning,
        })
    }

    pub fn platform_warning(&self) -> Option<&str> {
        self.platform_warning.as_deref()
    }

    /// Fingerprint through the lease's drawing handle.
    pub fn fingerprint(&mut self) -> std::io::Result<Option<FileFingerprint>> {
        self.drawing
            .as_mut()
            .map(FileFingerprint::capture_from)
            .transpose()
    }

    /// Clone the leased drawing handle for a worker.
    pub fn reader(&self) -> std::io::Result<Option<File>> {
        self.drawing.as_ref().map(File::try_clone).transpose()
    }

    /// Hand the drawing handle itself to a save. A network share refuses to
    /// replace a file that still has an open handle (os error 5, #3636), so
    /// the save verifies through it and drops it before the replace;
    /// [`Self::refresh_drawing_lock`] locks the drawing again afterwards.
    pub fn take_reader(&mut self) -> Option<File> {
        self.drawing.take()
    }

    pub fn holds_drawing(&self) -> bool {
        self.drawing.is_some()
    }

    /// Atomic save replaces the path with a new file object. Move the platform
    /// lock to that new object; the sidecar remains locked throughout.
    pub fn refresh_drawing_lock(&mut self, path: &Path) -> Result<(), EditLeaseError> {
        let (drawing, warning) = acquire_drawing_lock(path)?;
        self.drawing = drawing;
        self.platform_warning = warning;
        Ok(())
    }

    #[allow(dead_code)]
    pub fn lock_path(&self) -> &Path {
        &self.lock_path
    }
}

impl Drop for EditLease {
    fn drop(&mut self) {
        // Remove the path while the exclusive sidecar lock is still held so
        // another editor cannot acquire it during cleanup.
        let _ = std::fs::remove_file(&self.lock_path);
    }
}

/// Open the drawing so other applications may still read it but not write it.
///
/// Windows: our handle only reads, and its share mode admits other readers
/// (and the atomic save's replace) while refusing any write open; the shared
/// byte lock below refuses writes through handles opened before ours. An
/// exclusive lock would also refuse reads, so another CAD program could not
/// even open the drawing read-only while it is being edited here.
#[cfg(target_os = "windows")]
fn open_drawing_for_lease(path: &Path) -> std::io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_DELETE, FILE_SHARE_READ};
    OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_DELETE)
        .open(path)
}

#[cfg(not(target_os = "windows"))]
fn open_drawing_for_lease(path: &Path) -> std::io::Result<File> {
    OpenOptions::new().read(true).write(true).open(path)
}

/// Windows takes the shared lock (writes refused, reads allowed); elsewhere the
/// lock is advisory and never stops a reader, so it stays exclusive.
#[cfg(target_os = "windows")]
fn lock_drawing(drawing: &File) -> Result<(), TryLockError> {
    drawing.try_lock_shared()
}

#[cfg(not(target_os = "windows"))]
fn lock_drawing(drawing: &File) -> Result<(), TryLockError> {
    drawing.try_lock()
}

fn acquire_drawing_lock(path: &Path) -> Result<(Option<File>, Option<String>), EditLeaseError> {
    let drawing = match open_drawing_for_lease(path) {
        Ok(file) => file,
        Err(error) if error_is_lock_conflict(&error) => {
            return Err(EditLeaseError::Locked(format!(
                "Drawing is open for writing in another application: {error}"
            )));
        }
        Err(error) => {
            return Ok((
                None,
                Some(format!("Platform drawing lock unavailable: {error}")),
            ));
        }
    };

    match lock_drawing(&drawing) {
        Ok(()) => Ok((Some(drawing), None)),
        Err(TryLockError::WouldBlock) => Err(EditLeaseError::Locked(
            "Drawing is locked by another application.".to_string(),
        )),
        Err(TryLockError::Error(error)) => Ok((
            None,
            Some(format!("Platform drawing lock unavailable: {error}")),
        )),
    }
}

#[cfg(target_os = "windows")]
fn error_is_lock_conflict(error: &std::io::Error) -> bool {
    matches!(error.raw_os_error(), Some(32 | 33))
}

#[cfg(not(target_os = "windows"))]
fn error_is_lock_conflict(_error: &std::io::Error) -> bool {
    false
}

fn sidecar_path(path: &Path) -> PathBuf {
    let name = path
        .file_name()
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| "drawing".to_string());
    path.parent()
        .unwrap_or_else(|| Path::new("."))
        .join(format!(".{name}.ocs.lock"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "ocs_edit_lock_{}_{}_{}",
            std::process::id(),
            name,
            std::time::SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[test]
    fn edit_lease_blocks_second_ocs_session() {
        let path = unique_path("lease.dwg");
        std::fs::write(&path, b"dwg").unwrap();
        let first = EditLease::acquire(&path).unwrap();
        assert!(matches!(
            EditLease::acquire(&path),
            Err(EditLeaseError::Locked(_))
        ));
        drop(first);
        assert!(EditLease::acquire(&path).is_ok());
        let _ = std::fs::remove_file(sidecar_path(&path));
        let _ = std::fs::remove_file(path);
    }

    /// The `.dwl` pair names who has the drawing open and goes with the
    /// lease; someone else's stays.
    #[test]
    fn a_lease_says_who_has_the_drawing_open() {
        let path = unique_path("owned").with_extension("dwg");
        std::fs::write(&path, b"dwg").unwrap();
        let lease = EditLease::acquire(&path).unwrap();
        let owner = DrawingOwner::of(&path).expect("the pair is written");
        assert_eq!(owner.user, DrawingOwner::me().user);
        assert!(path.with_extension("dwl2").exists());
        let Err(EditLeaseError::Locked(message)) = EditLease::acquire(&path) else {
            panic!("the second session is refused");
        };
        assert!(message.contains(&owner.to_string()), "{message}");
        drop(lease);
        assert_eq!(DrawingOwner::of(&path), None);
        assert!(!path.with_extension("dwl2").exists());

        std::fs::write(path.with_extension("dwl"), "anna\r\nPC-7 \r\nMonday  09:00:00").unwrap();
        #[cfg(not(target_os = "windows"))]
        {
            drop(EditLease::acquire(&path).unwrap());
            let owner = DrawingOwner::of(&path).unwrap();
            assert_eq!((owner.user.as_str(), owner.machine.as_str()), ("anna", "PC-7"));
        }
        let _ = std::fs::remove_file(path.with_extension("dwl"));
        let _ = std::fs::remove_file(path);
    }

    /// AutoCAD's pair on a Turkish system: `.dwl` in Windows-1254, `.dwl2` in
    /// UTF-8 with its own form of the declaration (#6439).
    #[test]
    fn owner_names_outside_ascii_are_read() {
        let since = "31 Aralık 2026 Perşembe  09:12:40";
        let expected = DrawingOwner { user: "Şule".into(), machine: "PC-7".into(), since: since.into() };
        let lines = format!("Şule\r\nPC-7 \r\n{since}");
        let turkish = code_page_encoding(1254);
        let bytes = turkish.encode(&lines).0.into_owned();
        assert!(std::str::from_utf8(&bytes).is_err());
        assert_eq!(DrawingOwner::from_lines(&bytes, turkish), Some(expected.clone()));
        assert_eq!(DrawingOwner::from_lines(lines.as_bytes(), turkish), Some(expected.clone()));

        let path = unique_path("names").with_extension("dwg");
        std::fs::write(path.with_extension("dwl"), &bytes).unwrap();
        let xml = format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\">\r\n<whprops>\r\n<username>Şule</username>\r\n\
             <machinename>PC-7 </machinename>\r\n<fullname></fullname>\r\n<datetime>{since}</datetime>\r\n</whprops>"
        );
        std::fs::write(path.with_extension("dwl2"), xml).unwrap();
        assert_eq!(DrawingOwner::of(&path), Some(expected));
        let _ = std::fs::remove_file(path.with_extension("dwl"));
        let _ = std::fs::remove_file(path.with_extension("dwl2"));
    }

    #[test]
    fn a_lease_fingerprints_the_drawing_it_has_locked() {
        let path = unique_path("leased.dwg");
        std::fs::write(&path, b"drawing bytes").unwrap();
        let unlocked = FileFingerprint::capture(&path).unwrap();

        let mut lease = EditLease::acquire(&path).unwrap();
        let leased = lease
            .fingerprint()
            .expect("the lease handle is readable")
            .expect("the lease holds a drawing handle");
        assert_eq!(unlocked, leased);

        drop(lease);
        let _ = std::fs::remove_file(sidecar_path(&path));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_lease_lends_a_reader_for_the_drawing_it_has_locked() {
        let path = unique_path("leased_reader.dwg");
        std::fs::write(&path, b"drawing bytes").unwrap();

        let lease = EditLease::acquire(&path).unwrap();
        let mut reader = lease
            .reader()
            .expect("the lease handle is cloneable")
            .expect("the lease holds a drawing handle");
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).unwrap();
        assert_eq!(b"drawing bytes".as_slice(), bytes.as_slice());

        drop(reader);
        drop(lease);
        let _ = std::fs::remove_file(sidecar_path(&path));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_replaced_path_no_longer_matches_the_lease() {
        let path = unique_path("identity.dwg");
        let replacement = unique_path("replacement.dwg");
        std::fs::write(&path, b"old").unwrap();
        std::fs::write(&replacement, b"new").unwrap();

        let lease = EditLease::acquire(&path).unwrap();
        let reader = lease
            .reader()
            .unwrap()
            .expect("the lease holds a drawing handle");
        std::fs::remove_file(&path).unwrap();
        std::fs::rename(&replacement, &path).unwrap();
        assert!(!path_matches_file(&path, &reader).unwrap());

        drop(reader);
        drop(lease);
        let _ = std::fs::remove_file(sidecar_path(&path));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn fingerprint_accepts_modification_time_cut_to_whole_seconds() {
        use std::time::Duration;
        let path = unique_path("fingerprint-seconds.dwg");
        std::fs::write(&path, b"abcd").unwrap();
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        let stamp = UNIX_EPOCH + Duration::new(1_795_727_405, 123_456_789);
        file.set_modified(stamp).unwrap();
        let saved = FileFingerprint::capture(&path).unwrap();
        // What a sync client writes back after uploading the unchanged file.
        file.set_modified(UNIX_EPOCH + Duration::from_secs(1_795_727_405))
            .unwrap();
        assert_eq!(saved, FileFingerprint::capture(&path).unwrap());
        // Another second, or another sub-second time, is a change (500 ns:
        // NTFS keeps file times in 100 ns steps).
        file.set_modified(UNIX_EPOCH + Duration::from_secs(1_795_727_406))
            .unwrap();
        assert_ne!(saved, FileFingerprint::capture(&path).unwrap());
        file.set_modified(UNIX_EPOCH + Duration::new(1_795_727_405, 500))
            .unwrap();
        assert_ne!(saved, FileFingerprint::capture(&path).unwrap());
        drop(file);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn fingerprint_detects_same_size_content_change() {
        let path = unique_path("fingerprint.dwg");
        std::fs::write(&path, b"abcd").unwrap();
        let before = FileFingerprint::capture(&path).unwrap();
        std::fs::write(&path, b"abce").unwrap();
        let after = FileFingerprint::capture(&path).unwrap();
        assert_ne!(before, after);
        let _ = std::fs::remove_file(path);
    }
}
