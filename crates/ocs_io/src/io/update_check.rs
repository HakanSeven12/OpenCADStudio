// Check for a newer published native release.

#[cfg(not(target_arch = "wasm32"))]
use std::sync::atomic::Ordering;
use std::sync::{atomic::AtomicU16, Arc};

#[cfg(not(target_arch = "wasm32"))]
const RELEASES_API: &str =
    "https://api.github.com/repos/HakanSeven12/OpenCADStudio/releases/latest";
/// Where the update notice sends the user: the site's download page, whose
/// links always name the latest release's files.
pub const DOWNLOAD_PAGE: &str = "https://www.opencadstudio.com/download/";

/// Give release assets time to propagate before offering an update.
#[cfg(not(target_arch = "wasm32"))]
const MIN_RELEASE_AGE_SECS: u64 = 2 * 60 * 60;

/// What `check_for_update` reports when a newer release exists.
#[derive(Debug, Clone)]
pub struct UpdateInfo {
    /// `tag_name` with the leading `v` stripped (e.g. `0.3.7`).
    pub version: String,
    /// Release notes / markdown body from the GitHub release. May be empty
    /// when the release was published without notes.
    pub body: String,
    /// The release file this install can put in place of itself, when it
    /// can (an AppImage, the Windows portable program or the installer).
    pub asset_url: Option<String>,
    /// The plugin wire schema the release's host writes, from its
    /// `-plugin-compat.json` asset; none when the release has none.
    pub plugin_wire_schema: Option<String>,
    /// The add-ons installed here that the release will not load as they are.
    pub addons: Vec<AddonUpdate>,
}

/// An installed add-on that a newer release will not load as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddonUpdate {
    pub name: String,
    pub release: AddonRelease,
}

/// Whether the add-on has a release of its own for the newer version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddonRelease {
    /// Yes: it is installed at the first start of the newer version.
    Ready,
    /// Not yet.
    NotYet,
    /// Its releases could not be read.
    Unknown,
}

/// How this install takes a newer release in.
#[cfg(not(target_arch = "wasm32"))]
enum SelfUpdate {
    /// Put the downloaded program over this file (AppImage, portable exe).
    Replace(std::path::PathBuf),
    /// Run the downloaded Windows installer.
    Installer,
}

/// The release file name's ending this install updates from, and how.
/// Packages the system or a store manages (snap, Flatpak, macOS disk
/// images, distribution packages) are left to them.
#[cfg(not(target_arch = "wasm32"))]
fn self_update_target() -> Option<(SelfUpdate, &'static str)> {
    let arm = cfg!(target_arch = "aarch64");
    if cfg!(target_os = "linux") {
        let appimage = std::env::var_os("APPIMAGE")?;
        let suffix = if arm { "-linux-aarch64.AppImage" } else { "-linux-x86_64.AppImage" };
        return Some((SelfUpdate::Replace(appimage.into()), suffix));
    }
    if !cfg!(target_os = "windows") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    // The installer puts the program under Program Files.
    let installed = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .any(|dir| exe.starts_with(dir));
    if installed {
        let suffix = if arm { "-windows-arm64-installer.msi" } else { "-windows-x86_64-installer.msi" };
        Some((SelfUpdate::Installer, suffix))
    } else {
        let suffix = if arm { "-windows-arm64-portable.exe" } else { "-windows-x86_64-portable.exe" };
        Some((SelfUpdate::Replace(exe), suffix))
    }
}

/// Run blocking network work on a thread of its own and await it: joining
/// the thread would hold the executor, which has one thread, and freeze the
/// window until the work ends. `None` when the worker panicked.
#[cfg(not(target_arch = "wasm32"))]
async fn off_executor<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (tx, rx) = iced_runtime::futures::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx.await.ok()
}

/// Download `url` and put it in place: over this program, or as the
/// installer it starts. `Ok(true)` when the installer was started,
/// `Ok(false)` when the new program waits for the next start. `progress`
/// is the percent downloaded so far.
#[cfg(not(target_arch = "wasm32"))]
pub async fn install_update(url: String, progress: Arc<AtomicU16>) -> Result<bool, String> {
    off_executor(move || install_update_blocking(&url, &progress))
        .await
        .unwrap_or_else(|| Err("the download stopped".into()))
}

#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
pub async fn install_update(_url: String, _progress: Arc<AtomicU16>) -> Result<bool, String> {
    Err("the web app always runs the latest release".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn install_update_blocking(url: &str, progress: &AtomicU16) -> Result<bool, String> {
    let (how, _) = self_update_target().ok_or("this install is updated by its package")?;
    let download = match &how {
        // Next to the program, so the final rename stays on one disk.
        SelfUpdate::Replace(target) => target.with_extension("download"),
        SelfUpdate::Installer => std::env::temp_dir().join("OpenCADStudio-update.msi"),
    };
    let agent = crate::network::agent(std::time::Duration::from_secs(30 * 60));
    let mut response = agent
        .get(url)
        .header("User-Agent", crate::network::USER_AGENT)
        .call()
        .map_err(|e| e.to_string())?;
    let mut file = std::fs::File::create(&download).map_err(|e| e.to_string())?;
    let total = response.body().content_length();
    let copied = copy_with_progress(&mut response.body_mut().as_reader(), &mut file, total, progress);
    drop(file);
    if let Err(e) = copied {
        let _ = std::fs::remove_file(&download);
        return Err(e.to_string());
    }
    match how {
        SelfUpdate::Installer => {
            std::process::Command::new("msiexec")
                .arg("/i")
                .arg(&download)
                .spawn()
                .map_err(|e| e.to_string())?;
            Ok(true)
        }
        SelfUpdate::Replace(target) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&download, std::fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
            }
            // Windows keeps the running program's file open but lets it be
            // renamed; the old copy goes at the next update.
            if cfg!(windows) {
                let old = target.with_extension("old");
                let _ = std::fs::remove_file(&old);
                std::fs::rename(&target, &old).map_err(|e| e.to_string())?;
            }
            if let Err(e) = std::fs::rename(&download, &target) {
                if cfg!(windows) {
                    let _ = std::fs::rename(target.with_extension("old"), &target);
                }
                return Err(e.to_string());
            }
            Ok(false)
        }
    }
}

/// `std::io::copy` that keeps `progress` at the percent of `total` written.
#[cfg(not(target_arch = "wasm32"))]
fn copy_with_progress(
    from: &mut impl std::io::Read,
    to: &mut impl std::io::Write,
    total: Option<u64>,
    progress: &AtomicU16,
) -> std::io::Result<()> {
    let mut buffer = vec![0; 64 * 1024];
    let mut written = 0u64;
    loop {
        let read = match from.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(read) => read,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        };
        to.write_all(&buffer[..read])?;
        written += read as u64;
        if let Some(total) = total.filter(|total| *total > 0) {
            progress.store((written * 100 / total).min(100) as u16, Ordering::Relaxed);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub async fn check_for_update() -> Option<UpdateInfo> {
    off_executor(fetch_latest_if_outdated).await.flatten()
}

/// On wasm there is no background thread or blocking HTTP client; the web build
/// skips the self-update check (the page is always served fresh).
#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
pub async fn check_for_update() -> Option<UpdateInfo> {
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn fetch_latest_if_outdated() -> Option<UpdateInfo> {
    let agent = crate::network::agent(std::time::Duration::from_secs(5));
    let body = agent
        .get(RELEASES_API)
        .header("User-Agent", crate::network::USER_AGENT)
        .header("Accept", "application/vnd.github+json")
        .call()
        .ok()?
        .body_mut()
        .read_to_string()
        .ok()?;
    let metadata: serde_json::Value = serde_json::from_str(&body).ok()?;
    // This build's own platform and processor.
    let arm = cfg!(target_arch = "aarch64");
    let suffix = match (cfg!(target_os = "windows"), cfg!(target_os = "macos"), arm) {
        (true, _, false) => "-windows-x86_64-portable.exe",
        (true, _, true) => "-windows-arm64-portable.exe",
        (_, true, true) => "-macos-arm64.dmg",
        (_, true, false) => "-macos-x86_64.dmg",
        (_, _, false) => "-linux-x86_64.AppImage",
        (_, _, true) => "-linux-aarch64.AppImage",
    };
    if !metadata.get("assets")?.as_array()?.iter().any(|asset| {
        asset
            .get("name")
            .and_then(|name| name.as_str())
            .is_some_and(|name| name.ends_with(suffix))
            && asset
                .get("size")
                .and_then(|size| size.as_u64())
                .unwrap_or(0)
                > 0
    }) {
        return None;
    }
    let latest = metadata
        .get("tag_name")?
        .as_str()?
        .trim_start_matches('v')
        .to_string();
    if !is_newer(&latest, ocs_base::APP_VERSION) {
        return None;
    }
    // Suppress the notification until the release is old enough for the
    // Actions build to have published binaries.
    if let Some(published) = metadata
        .get("published_at")
        .and_then(|value| value.as_str())
        .and_then(parse_iso8601_utc)
    {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs();
        if now.saturating_sub(published) < MIN_RELEASE_AGE_SECS {
            return None;
        }
    }
    // Release notes are optional; treat missing as empty.
    let notes = metadata
        .get("body")
        .and_then(|value| value.as_str())
        .unwrap_or_default()
        .to_string();
    let asset_url = self_update_target().and_then(|(_, own)| {
        metadata.get("assets")?.as_array()?.iter().find_map(|asset| {
            asset.get("name")?.as_str()?.ends_with(own).then(|| {
                asset.get("browser_download_url")?.as_str().map(str::to_string)
            })?
        })
    });
    // The plugin compatibility asset says which wire schema the new host
    // writes, so the notice can name the add-ons it will not load (#3898).
    let plugin_wire_schema = metadata
        .get("assets")
        .and_then(|assets| assets.as_array())
        .and_then(|assets| {
            assets.iter().find_map(|asset| {
                asset.get("name")?.as_str()?.ends_with("-plugin-compat.json").then(|| {
                    asset.get("browser_download_url")?.as_str().map(str::to_string)
                })?
            })
        })
        .and_then(|url| {
            let text = agent
                .get(&url)
                .header("User-Agent", crate::network::USER_AGENT)
                .call()
                .ok()?
                .body_mut()
                .read_to_string()
                .ok()?;
            let info: serde_json::Value = serde_json::from_str(&text).ok()?;
            info.get("wire_schema")?.as_str().map(str::to_string)
        });
    Some(UpdateInfo {
        version: latest,
        body: notes,
        asset_url,
        plugin_wire_schema,
        addons: Vec::new(),
    })
}

/// Parse a GitHub timestamp like `2026-05-29T12:34:56Z` into UNIX seconds.
/// Only handles the fixed `YYYY-MM-DDTHH:MM:SSZ` format the GitHub API
/// emits; returns `None` for anything else.
#[cfg(not(target_arch = "wasm32"))]
fn parse_iso8601_utc(s: &str) -> Option<u64> {
    let b = s.as_bytes();
    if b.len() != 20
        || b[4] != b'-'
        || b[7] != b'-'
        || b[10] != b'T'
        || b[13] != b':'
        || b[16] != b':'
        || b[19] != b'Z'
    {
        return None;
    }
    let year: i32 = s.get(0..4)?.parse().ok()?;
    let month: u32 = s.get(5..7)?.parse().ok()?;
    let day: u32 = s.get(8..10)?.parse().ok()?;
    let hour: u32 = s.get(11..13)?.parse().ok()?;
    let minute: u32 = s.get(14..16)?.parse().ok()?;
    let second: u32 = s.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour >= 24
        || minute >= 60
        || second >= 60
    {
        return None;
    }
    // Howard Hinnant's days_from_civil — converts a proleptic-Gregorian
    // (Y, M, D) to a count of days since 1970-01-01.
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = (y - era * 400) as u32;
    let m = month as i32;
    let d = day as i32;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy as u32;
    let days_since_epoch = era as i64 * 146097 + doe as i64 - 719468;
    if days_since_epoch < 0 {
        return None;
    }
    Some(
        days_since_epoch as u64 * 86_400 + hour as u64 * 3_600 + minute as u64 * 60 + second as u64,
    )
}

#[cfg(not(target_arch = "wasm32"))]
fn is_newer(latest: &str, installed: &str) -> bool {
    let parse = |version: &str| {
        let version = version.trim_start_matches('v');
        // `2026.40` and its fix release `2026.40.1`; the week may be zero-padded.
        let parts: Vec<&str> = version.split('.').collect();
        if (2..=3).contains(&parts.len()) && parts[0].len() == 4 && parts[0].starts_with("20") {
            let patch = parts.get(2).map_or(Some(0), |patch| patch.parse().ok())?;
            return Some(semver::Version::new(
                parts[0].parse().ok()?,
                parts[1].parse().ok()?,
                patch,
            ));
        }
        semver::Version::parse(version).ok()
    };
    matches!((parse(latest), parse(installed)), (Some(latest), Some(installed)) if latest > installed)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;

    #[test]
    fn calendar_releases_compare_numerically() {
        assert!(is_newer("2026.35", "0.9.8"));
        assert!(is_newer("2026.10", "2026.09"));
        assert!(is_newer("2027.01", "2026.53"));
        assert!(!is_newer("2026.35", "2026.35"));
        assert!(is_newer("2026.40.1", "2026.40"));
        assert!(is_newer("2026.05.2", "2026.05.1"));
        assert!(is_newer("2026.41", "2026.40.1"));
        assert!(!is_newer("0.9.8", "2026.35"));
        assert!(!is_newer("invalid", "2026.35"));
    }
}
