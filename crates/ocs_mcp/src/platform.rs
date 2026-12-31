//! OS-facing percent checks: is a process alive, and is a session
//! descriptor file private to this user. Platform code lives here so the
//! discovery logic in `bridge.rs` never sees `#[cfg]` beyond calls.

#[cfg(any(windows, target_os = "macos"))]
use std::collections::HashSet;
use std::path::Path;
#[cfg(any(windows, target_os = "macos"))]
use std::process::Command;
#[cfg(any(windows, target_os = "macos", test))]
use std::time::Duration;
#[cfg(any(windows, target_os = "macos"))]
use std::time::Instant;

/// True when `pid` currently exists. Linux checks /proc (no spawn, no new
/// dependencies); other platforms go through one shared snapshot per
/// [`descriptors`] pass (see below) instead of per-pid spawns.
#[cfg(target_os = "linux")]
pub(crate) fn pid_alive(pid: u64) -> bool {
    // Fail open where /proc is unavailable (containers, chroots): without it
    // every pid would read "dead" and live sessions would be dropped en masse.
    Path::new("/proc").exists() && Path::new(&format!("/proc/{pid}")).exists()
}

/// One snapshot of all live PIDs. `None` on any failure so callers fail open
/// (treat every descriptor as alive) instead of dropping live sessions
/// because enumeration broke.
#[cfg(windows)]
fn live_pids_snapshot() -> Option<HashSet<u64>> {
    use std::os::windows::process::CommandExt;
    // A GUI-subsystem process has no console to lend tasklist; without this
    // flag Windows opens a visible one for it.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let output = Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let mut set = HashSet::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let mut fields = line.split("\",\"");
        fields.next()?;
        if let Some(pid) = fields
            .next()
            .and_then(|field| field.trim_matches('"').parse::<u64>().ok())
        {
            set.insert(pid);
        }
    }
    (!set.is_empty()).then_some(set)
}

/// macOS has no /proc: same one-snapshot approach as Windows via `ps`.
#[cfg(target_os = "macos")]
fn live_pids_snapshot() -> Option<HashSet<u64>> {
    let output = Command::new("ps").args(["-Ao", "pid="]).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let mut set = HashSet::new();
    for token in String::from_utf8_lossy(&output.stdout).split_whitespace() {
        if let Ok(pid) = token.parse::<u64>() {
            set.insert(pid);
        }
    }
    (!set.is_empty()).then_some(set)
}

/// Process snapshots cost a spawn (~100ms), but `ocs_sessions` can run every
/// agent turn — cache each snapshot briefly. Failures cache as `None`, which
/// keeps the fail-open behavior below.
#[cfg(any(windows, target_os = "macos"))]
const PID_SNAPSHOT_TTL: Duration = Duration::from_secs(10);

#[cfg(any(windows, target_os = "macos"))]
std::thread_local! {
    static PID_SNAPSHOT_CACHE: std::cell::RefCell<(Instant, Option<HashSet<u64>>)> =
        std::cell::RefCell::new((Instant::now() - PID_SNAPSHOT_TTL - Duration::from_secs(1), None));
}

#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn live_pids_cached() -> Option<HashSet<u64>> {
    PID_SNAPSHOT_CACHE.with(|cache| {
        {
            let (stamp, cached) = &*cache.borrow();
            if stamp.elapsed() < PID_SNAPSHOT_TTL {
                return cached.clone();
            }
        }
        let fresh = live_pids_snapshot();
        *cache.borrow_mut() = (Instant::now(), fresh.clone());
        fresh
    })
}

/// Drop the cached PID snapshot so the next discovery pass enumerates
/// fresh. Called after spawning a GUI: without this, the pre-spawn snapshot
/// does not contain the newborn pid, and the corpse cleanup below would
/// delete its just-written descriptor as "dead on arrival".
#[cfg(any(windows, target_os = "macos"))]
pub(crate) fn live_pids_invalidate() {
    PID_SNAPSHOT_CACHE.with(|cache| {
        *cache.borrow_mut() = (
            Instant::now() - PID_SNAPSHOT_TTL - Duration::from_secs(1),
            None,
        );
    });
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(crate) fn live_pids_invalidate() {}

/// Descriptors younger than this are never deleted, even when their pid is
/// missing from the snapshot: the snapshot may predate the spawn, and slow
/// starters write late. Deletion stays for genuinely old corpses.
#[cfg(any(windows, target_os = "macos", test))]
const DESCRIPTOR_GRACE: Duration = Duration::from_secs(120);

/// Whether a pid missing from the snapshot authorizes deletion. Pure
/// predicate so the staleness rule is unit-testable: only old files go.
#[cfg(any(windows, target_os = "macos", test))]
pub(crate) fn stale_snapshot_may_delete(missing_from_snapshot: bool, file_age: Duration) -> bool {
    missing_from_snapshot && file_age >= DESCRIPTOR_GRACE
}


#[cfg(unix)]
pub(crate) fn private_descriptor(path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt;
    let Ok(file) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if file.file_type().is_symlink() || !file.file_type().is_file() {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let Ok(directory) = std::fs::symlink_metadata(parent) else {
        return false;
    };
    if directory.file_type().is_symlink() || !directory.file_type().is_dir() {
        return false;
    }
    // SAFETY: geteuid() takes no arguments or pointers and returns the effective UID.
    let my_uid = unsafe { libc::geteuid() };
    file.uid() == my_uid
        && directory.uid() == my_uid
        && (file.mode() & 0o077) == 0
        && (directory.mode() & 0o077) == 0
}

#[cfg(windows)]
pub(crate) fn private_descriptor(path: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::Security::{
        EqualSid, GetFileSecurityW, GetSecurityDescriptorOwner, GetTokenInformation,
        OWNER_SECURITY_INFORMATION, PSID, TOKEN_OWNER, TOKEN_QUERY, TOKEN_USER, TokenOwner,
        TokenUser,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

    let Ok(file_meta) = std::fs::symlink_metadata(path) else {
        return false;
    };
    if file_meta.file_type().is_symlink() || !file_meta.file_type().is_file() {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let Ok(dir_meta) = std::fs::symlink_metadata(parent) else {
        return false;
    };
    if dir_meta.file_type().is_symlink() || !dir_meta.file_type().is_dir() {
        return false;
    }

    struct TokenHandle(HANDLE);
    impl Drop for TokenHandle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: self.0 is an open handle from OpenProcessToken.
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    let mut raw_token: HANDLE = std::ptr::null_mut();
    // SAFETY: GetCurrentProcess returns a pseudo-handle; raw_token receives the opened token.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw_token) } == 0
        || raw_token.is_null()
    {
        return false;
    }
    let token = TokenHandle(raw_token);

    let mut token_len: u32 = 0;
    // SAFETY: Querying required buffer length with null output buffer.
    unsafe {
        GetTokenInformation(token.0, TokenUser, std::ptr::null_mut(), 0, &mut token_len);
    }
    let min_token_len = std::mem::size_of::<TOKEN_USER>() as u32;
    if token_len < min_token_len || token_len > 65_536 {
        return false;
    }
    let mut token_buf = vec![0u64; (token_len as usize).div_ceil(8)];
    // SAFETY: token_buf is 8-byte aligned and has at least token_len bytes.
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            token_buf.as_mut_ptr().cast(),
            token_len,
            &mut token_len,
        )
    } == 0
    {
        return false;
    }
    // SAFETY: GetTokenInformation populated a valid TOKEN_USER header at token_buf start.
    let user_sid: PSID = unsafe { (*token_buf.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    if user_sid.is_null() {
        return false;
    }

    // Elevated GUI processes own files via TokenOwner (e.g. BUILTIN\Administrators).
    let mut owner_tok_len: u32 = 0;
    // SAFETY: Querying required buffer length for TokenOwner with null output buffer.
    unsafe {
        GetTokenInformation(token.0, TokenOwner, std::ptr::null_mut(), 0, &mut owner_tok_len);
    }
    let mut owner_tok_buf = Vec::<u64>::new();
    let token_owner_sid: PSID = if owner_tok_len >= std::mem::size_of::<TOKEN_OWNER>() as u32
        && owner_tok_len <= 65_536
    {
        owner_tok_buf.resize((owner_tok_len as usize).div_ceil(8), 0);
        // SAFETY: owner_tok_buf is 8-byte aligned and sized to owner_tok_len bytes.
        if unsafe {
            GetTokenInformation(
                token.0,
                TokenOwner,
                owner_tok_buf.as_mut_ptr().cast(),
                owner_tok_len,
                &mut owner_tok_len,
            )
        } != 0
        {
            // SAFETY: GetTokenInformation populated a valid TOKEN_OWNER header.
            unsafe { (*owner_tok_buf.as_ptr().cast::<TOKEN_OWNER>()).Owner }
        } else {
            std::ptr::null_mut()
        }
    } else {
        std::ptr::null_mut()
    };

    let owner_matches = |target: &Path| -> bool {
        let wide: Vec<u16> = target
            .as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut needed: u32 = 0;
        // SAFETY: Querying required security descriptor buffer size for a null-terminated path.
        unsafe {
            GetFileSecurityW(
                wide.as_ptr(),
                OWNER_SECURITY_INFORMATION,
                std::ptr::null_mut(),
                0,
                &mut needed,
            );
        }
        if needed == 0 || needed > 65_536 {
            return false;
        }
        let mut sd_buf = vec![0u64; (needed as usize).div_ceil(8)];
        // SAFETY: sd_buf is 8-byte aligned and sized to `needed` bytes.
        if unsafe {
            GetFileSecurityW(
                wide.as_ptr(),
                OWNER_SECURITY_INFORMATION,
                sd_buf.as_mut_ptr().cast(),
                needed,
                &mut needed,
            )
        } == 0
        {
            return false;
        }
        let mut owner: PSID = std::ptr::null_mut();
        let mut defaulted: i32 = 0;
        // SAFETY: sd_buf holds a valid self-relative security descriptor from GetFileSecurityW.
        if unsafe {
            GetSecurityDescriptorOwner(sd_buf.as_mut_ptr().cast(), &mut owner, &mut defaulted)
        } == 0
            || owner.is_null()
        {
            return false;
        }
        // SAFETY: owner, user_sid, and non-null token_owner_sid point to valid SIDs in live buffers.
        unsafe {
            EqualSid(owner, user_sid) != 0
                || (!token_owner_sid.is_null() && EqualSid(owner, token_owner_sid) != 0)
        }
    };

    owner_matches(path) && owner_matches(parent)
}

#[cfg(not(any(unix, windows)))]
pub(crate) fn private_descriptor(_: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::random_id;
    #[cfg(unix)]
    #[test]
    fn private_descriptor_rejects_symlinks_and_group_readable_modes() {
        use std::os::unix::fs::PermissionsExt;
        let root = std::env::temp_dir().join(format!(
            "ocs-priv-desc-{}-{}",
            std::process::id(),
            random_id().unwrap()
        ));
        let dir = root.join("0700");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).unwrap();

        let good = dir.join("good.json");
        std::fs::write(&good, b"{}").unwrap();
        std::fs::set_permissions(&good, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(private_descriptor(&good));

        let leaky = dir.join("leaky.json");
        std::fs::write(&leaky, b"{}").unwrap();
        std::fs::set_permissions(&leaky, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert!(!private_descriptor(&leaky));

        let sym = dir.join("sym.json");
        std::os::unix::fs::symlink(&good, &sym).unwrap();
        assert!(!private_descriptor(&sym));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stale_snapshots_never_delete_fresh_descriptors() {
        // Regression: a cached PID snapshot predates a GUI spawn, so the
        // newborn pid is "missing" from it. Deletion must still wait until
        // the file is older than the grace period (slow starters write
        // late); unknown snapshot state never deletes either.
        assert!(!stale_snapshot_may_delete(true, Duration::from_secs(0)));
        assert!(!stale_snapshot_may_delete(true, Duration::from_secs(59)));
        assert!(stale_snapshot_may_delete(true, Duration::from_secs(120)));
        assert!(stale_snapshot_may_delete(true, Duration::from_secs(3600)));
        assert!(!stale_snapshot_may_delete(false, Duration::from_secs(3600)));
    }
}
