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
    /// can (an AppImage, a Windows portable program or the installer).
    pub asset: Option<UpdateAsset>,
    /// The plugin wire schema the release's host writes, from its
    /// `-plugin-compat.json` asset; none when the release has none.
    pub plugin_wire_schema: Option<String>,
    /// The add-ons installed here that the release will not load as they are.
    pub addons: Vec<AddonUpdate>,
}

/// A release file to update from. One the release lists no checksum for is
/// never made into this, so nothing unchecked can be installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateAsset {
    pub url: String,
    /// The `sha256` hex digest the release lists for the file, in lower case.
    pub sha256: String,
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
    /// Unpack the downloaded portable ZIP over this program and the
    /// `plugins` folder beside it.
    Portable(std::path::PathBuf),
    /// Run the downloaded Windows installer, for the folder the program was
    /// installed in when that is known.
    Installer(Option<std::path::PathBuf>),
    /// Copy the application out of the downloaded macOS disk image over this
    /// `.app` bundle (#5582).
    Bundle(std::path::PathBuf),
}

/// The release file name's ending this install updates from, and how.
/// Packages the system or a store manages (snap, Flatpak, distribution
/// packages, Homebrew) are left to them.
#[cfg(not(target_arch = "wasm32"))]
fn self_update_target() -> Option<(SelfUpdate, &'static str)> {
    let arm = cfg!(target_arch = "aarch64");
    if cfg!(target_os = "macos") {
        // The application dragged out of the disk image: the bundle the
        // program runs from, where its folder lets it be replaced.
        let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
        let bundle = exe
            .ancestors()
            .find(|dir| dir.extension().is_some_and(|ext| ext == "app"))?
            .to_path_buf();
        let folder = bundle.parent()?;
        let homebrew = bundle.components().any(|part| part.as_os_str() == "Caskroom");
        let writable = std::fs::metadata(folder).is_ok_and(|m| !m.permissions().readonly());
        if homebrew || !writable {
            return None;
        }
        let suffix = if arm { "-macos-arm64.dmg" } else { "-macos-x86_64.dmg" };
        return Some((SelfUpdate::Bundle(bundle), suffix));
    }
    if cfg!(target_os = "linux") {
        let appimage = own_appimage(
            &std::env::current_exe().ok()?,
            std::env::var_os("APPDIR")?.as_ref(),
            std::env::var_os("APPIMAGE")?.into(),
        )?;
        let suffix = if arm { "-linux-aarch64.AppImage" } else { "-linux-x86_64.AppImage" };
        return Some((SelfUpdate::Replace(appimage), suffix));
    }
    if !cfg!(target_os = "windows") {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    let program_files: Vec<std::path::PathBuf> = ["ProgramFiles", "ProgramW6432", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .map(Into::into)
        .collect();
    let how = windows_update(exe, installer_program().as_deref(), &program_files);
    let suffix = match (&how, arm) {
        (SelfUpdate::Installer(_), false) => "-windows-x86_64-installer.msi",
        (SelfUpdate::Installer(_), true) => "-windows-arm64-installer.msi",
        (SelfUpdate::Portable(_), false) => "-windows-x86_64-portable-lisp.zip",
        (SelfUpdate::Portable(_), true) => "-windows-arm64-portable-lisp.zip",
        (_, false) => "-windows-x86_64-portable.exe",
        (_, true) => "-windows-arm64-portable.exe",
    };
    Some((how, suffix))
}

/// The AppImage file this program runs from. `APPIMAGE` and `APPDIR` are
/// inherited: started from another AppImage (an editor's terminal, say) they
/// name that one, which must not be written over. The program is its own only
/// when it runs from inside `appdir`, where the AppImage is mounted.
#[cfg(not(target_arch = "wasm32"))]
fn own_appimage(
    exe: &std::path::Path,
    appdir: &std::path::Path,
    appimage: std::path::PathBuf,
) -> Option<std::path::PathBuf> {
    let exe = exe.canonicalize().ok()?;
    let appdir = appdir.canonicalize().ok()?;
    (exe.starts_with(appdir) && appimage.is_file()).then_some(appimage)
}

/// How the Windows program `exe` is updated. `installed` is the program the
/// installer registered, in whichever folder the user chose for it.
#[cfg(not(target_arch = "wasm32"))]
fn windows_update(
    exe: std::path::PathBuf,
    installed: Option<&std::path::Path>,
    program_files: &[std::path::PathBuf],
) -> SelfUpdate {
    if installed.is_some_and(|installed| same_file(installed, &exe)) {
        return SelfUpdate::Installer(exe.parent().map(Into::into));
    }
    if program_files.iter().any(|dir| exe.starts_with(dir)) {
        return SelfUpdate::Installer(None);
    }
    // The portable ZIP: its plugin is built with the program and has to
    // change along with it.
    let bundled = exe
        .with_file_name("plugins")
        .join("opencad.lisp_and_ide")
        .join("plugin.toml");
    if bundled.is_file() {
        SelfUpdate::Portable(exe)
    } else {
        SelfUpdate::Replace(exe)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// The program in an "open" command: `"D:\Apps\OpenCADStudio.exe" "%1"`.
#[cfg(any(windows, test))]
fn program_of_command(command: &str) -> Option<std::path::PathBuf> {
    let program = command.trim_start().strip_prefix('"')?.split('"').next()?;
    (!program.is_empty()).then(|| program.into())
}

/// The program the Windows installer registered for all users
/// (`packaging/windows/main.wxs`). The portable program registers itself for
/// the current user only, so it is never found here.
#[cfg(windows)]
fn installer_program() -> Option<std::path::PathBuf> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let key: Vec<u16> = r"SOFTWARE\Classes\Applications\OpenCADStudio.exe\shell\open\command"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let mut buffer = vec![0u16; 4096];
    let mut bytes = (buffer.len() * 2) as u32;
    // SAFETY: the key is NUL-terminated, a null name asks for its default
    // value, and `buffer` / `bytes` describe the writable buffer exactly.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            key.as_ptr(),
            std::ptr::null(),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 {
        return None;
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    program_of_command(&String::from_utf16_lossy(&buffer[..len]))
}

#[cfg(all(not(windows), not(target_arch = "wasm32")))]
fn installer_program() -> Option<std::path::PathBuf> {
    None
}

/// Whether an update this install takes in is put in place while the program
/// runs, to start with the next launch, rather than by an installer that
/// takes over: the kind an automatic update may run without asking.
#[cfg(not(target_arch = "wasm32"))]
pub fn installs_in_place() -> bool {
    matches!(
        self_update_target(),
        Some((SelfUpdate::Replace(_) | SelfUpdate::Portable(_) | SelfUpdate::Bundle(_), _))
    )
}

#[cfg(target_arch = "wasm32")]
pub fn installs_in_place() -> bool {
    false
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

/// Download `asset` and put it in place: over this program, or as the
/// installer it starts. `Ok(true)` when the installer was started,
/// `Ok(false)` when the new program waits for the next start. `progress`
/// is the percent downloaded so far.
#[cfg(not(target_arch = "wasm32"))]
pub async fn install_update(asset: UpdateAsset, progress: Arc<AtomicU16>) -> Result<bool, String> {
    off_executor(move || install_update_blocking(&asset, &progress))
        .await
        .unwrap_or_else(|| Err("the download stopped".into()))
}

#[cfg(target_arch = "wasm32")]
#[allow(dead_code)]
pub async fn install_update(_asset: UpdateAsset, _progress: Arc<AtomicU16>) -> Result<bool, String> {
    Err("the web app always runs the latest release".into())
}

#[cfg(not(target_arch = "wasm32"))]
fn install_update_blocking(asset: &UpdateAsset, progress: &AtomicU16) -> Result<bool, String> {
    let (how, suffix) = self_update_target().ok_or("this install is updated by its package")?;
    // What is on disk may have changed since the check: never put one kind of
    // file in place of another.
    if !asset.url.ends_with(suffix) {
        return Err("this install needs another file of the release; check for updates again".into());
    }
    let download = match &how {
        // Next to the program, so the final rename stays on one disk.
        SelfUpdate::Replace(target) => target.with_extension("download"),
        SelfUpdate::Portable(target) => target.with_extension("download"),
        SelfUpdate::Installer(_) => std::env::temp_dir().join("OpenCADStudio-update.msi"),
        SelfUpdate::Bundle(_) => std::env::temp_dir().join("OpenCADStudio-update.dmg"),
    };
    let agent = crate::network::agent(std::time::Duration::from_secs(30 * 60));
    let mut response = agent
        .get(&asset.url)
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
    if sha256_hex(&download).as_deref() != Some(asset.sha256.as_str()) {
        let _ = std::fs::remove_file(&download);
        return Err("the download does not match the release's checksum".into());
    }
    match how {
        SelfUpdate::Bundle(bundle) => {
            let placed = replace_bundle(&download, &bundle);
            let _ = std::fs::remove_file(&download);
            placed.map(|()| false)
        }
        SelfUpdate::Portable(target) => {
            let placed = replace_portable(&download, &target);
            let _ = std::fs::remove_file(&download);
            placed.map(|()| false)
        }
        SelfUpdate::Installer(folder) => {
            let mut installer = std::process::Command::new(msiexec());
            installer.arg("/i").arg(&download);
            // The installer does not remember the folder chosen for the
            // version it replaces; without this it goes to Program Files.
            #[cfg(windows)]
            if let Some(folder) = folder {
                use std::os::windows::process::CommandExt;
                installer.raw_arg(installer_folder(&folder));
            }
            #[cfg(not(windows))]
            let _ = folder;
            installer.spawn().map_err(|e| e.to_string())?;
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

/// The `msiexec` property for the install folder. Its value is quoted rather
/// than the whole argument, which is how Windows Installer reads spaces.
#[cfg(any(windows, test))]
fn installer_folder(folder: &std::path::Path) -> String {
    let mut folder = folder.display().to_string();
    // A last backslash (a drive's root) would stand before the closing quote
    // and could be read as escaping it. Doubled, it names the same folder
    // however it is read.
    if folder.ends_with('\\') {
        folder.push('\\');
    }
    format!("APPLICATIONROOTDIRECTORY=\"{folder}\"")
}

/// Windows Installer by its full path. A bare name is looked for beside this
/// program first, and an installed program's folder can be one that any user
/// may write to.
#[cfg(not(target_arch = "wasm32"))]
fn msiexec() -> std::path::PathBuf {
    std::env::var_os("SystemRoot")
        .map(|root| std::path::PathBuf::from(root).join("System32").join("msiexec.exe"))
        .filter(|path| path.is_file())
        .unwrap_or_else(|| "msiexec".into())
}

/// The file of `release` (GitHub's JSON) whose name ends with `suffix`, when
/// the release lists a checksum for it.
#[cfg(not(target_arch = "wasm32"))]
fn release_asset(release: &serde_json::Value, suffix: &str) -> Option<UpdateAsset> {
    let asset = release
        .get("assets")?
        .as_array()?
        .iter()
        .find(|asset| {
            asset
                .get("name")
                .and_then(|name| name.as_str())
                .is_some_and(|name| name.ends_with(suffix))
        })?;
    let sha256 = asset.get("digest")?.as_str()?.strip_prefix("sha256:")?;
    Some(UpdateAsset {
        url: asset.get("browser_download_url")?.as_str()?.to_string(),
        sha256: sha256.to_ascii_lowercase(),
    })
}

/// Put the program and the plugins of the portable ZIP `archive` in place of
/// `exe` and the `plugins` folder beside it. Other plugins there stay. All
/// files change or, when one cannot, none does.
#[cfg(not(target_arch = "wasm32"))]
fn replace_portable(archive: &std::path::Path, exe: &std::path::Path) -> Result<(), String> {
    let folder = exe.parent().ok_or("the program has no folder")?;
    // Unpacked beside the program, so the renames stay on one disk.
    let staged = folder.join(".OpenCADStudio-update");
    let _ = std::fs::remove_dir_all(&staged);
    let placed = unpack_portable(archive, &staged).and_then(|files| {
        // The user may have renamed the program.
        let files = files.into_iter().map(|file| {
            let target = if file.as_os_str() == PORTABLE_PROGRAM {
                exe.to_path_buf()
            } else {
                folder.join(&file)
            };
            (staged.join(file), target)
        });
        swap_files(files.collect())
    });
    let _ = std::fs::remove_dir_all(&staged);
    placed
}

/// The program's name in the portable ZIP.
#[cfg(not(target_arch = "wasm32"))]
const PORTABLE_PROGRAM: &str = "OpenCADStudio.exe";

/// Unpack `archive` into `staged`: the files it held, by their path in it.
#[cfg(not(target_arch = "wasm32"))]
fn unpack_portable(
    archive: &std::path::Path,
    staged: &std::path::Path,
) -> Result<Vec<std::path::PathBuf>, String> {
    let file = std::fs::File::open(archive).map_err(|e| e.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|e| e.to_string())?;
        let path = entry
            .enclosed_name()
            .ok_or("the download holds a file outside its folder")?;
        if entry.is_dir() {
            continue;
        }
        let target = staged.join(&path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&target).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
        files.push(path);
    }
    if !files.iter().any(|file| file.as_os_str() == PORTABLE_PROGRAM) {
        return Err("the download holds no program".into());
    }
    Ok(files)
}

/// Move each new file over its target. Windows lets a file in use (the running
/// program, a loaded plugin) be renamed but not overwritten, so the old one
/// steps aside as `<name>.old` first; one still in use goes at the next update.
/// When a file cannot be moved, those before it are put back.
#[cfg(not(target_arch = "wasm32"))]
fn swap_files(files: Vec<(std::path::PathBuf, std::path::PathBuf)>) -> Result<(), String> {
    /// `Ok(true)` when `target` was there before and now waits as `old`.
    fn swap(new: &std::path::Path, target: &std::path::Path, old: &std::path::Path) -> std::io::Result<bool> {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let _ = std::fs::remove_file(old);
        let had_old = target.exists();
        if had_old {
            std::fs::rename(target, old)?;
        }
        if let Err(e) = std::fs::rename(new, target) {
            if had_old {
                let _ = std::fs::rename(old, target);
            }
            return Err(e);
        }
        Ok(had_old)
    }
    // Each file in place, with the one it took the place of.
    let mut done: Vec<(std::path::PathBuf, Option<std::path::PathBuf>)> = Vec::new();
    for (new, target) in files {
        let mut old = target.clone().into_os_string();
        old.push(".old");
        let old = std::path::PathBuf::from(old);
        match swap(&new, &target, &old) {
            Ok(had_old) => done.push((target, had_old.then_some(old))),
            Err(e) => {
                for (target, old) in done.iter().rev() {
                    let _ = std::fs::remove_file(target);
                    if let Some(old) = old {
                        let _ = std::fs::rename(old, target);
                    }
                }
                return Err(format!("{}: {e}", target.display()));
            }
        }
    }
    for old in done.into_iter().filter_map(|(_, old)| old) {
        let _ = std::fs::remove_file(old);
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
fn sha256_hex(path: &std::path::Path) -> Option<String> {
    use sha2::Digest;
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => hasher.update(&buffer[..read]),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return None,
        }
    }
    Some(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Copy the application out of the disk image `dmg` over `bundle`. The
/// running program keeps its files; the new one starts with the next
/// launch. The old bundle is kept hidden beside it until the next update,
/// and put back when the new one cannot be put in place.
#[cfg(not(target_arch = "wasm32"))]
fn replace_bundle(dmg: &std::path::Path, bundle: &std::path::Path) -> Result<(), String> {
    let run = |program: &str, args: &[&std::ffi::OsStr]| -> Result<(), String> {
        let status = std::process::Command::new(program)
            .args(args)
            .status()
            .map_err(|e| format!("{program}: {e}"))?;
        status.success().then_some(()).ok_or_else(|| format!("{program} failed ({status})"))
    };
    let mount = std::env::temp_dir().join("OpenCADStudio-update.mount");
    let _ = std::fs::create_dir_all(&mount);
    run(
        "hdiutil",
        &[
            "attach".as_ref(),
            "-nobrowse".as_ref(),
            "-readonly".as_ref(),
            "-noautoopen".as_ref(),
            "-mountpoint".as_ref(),
            mount.as_os_str(),
            dmg.as_os_str(),
        ],
    )?;
    let placed = (|| {
        let app = std::fs::read_dir(&mount)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| path.extension().is_some_and(|ext| ext == "app"))
            .ok_or("the disk image holds no application")?;
        let name = bundle
            .file_name()
            .ok_or("the application has no name")?
            .to_string_lossy()
            .into_owned();
        let staged = bundle.with_file_name(format!(".{name}.download"));
        let old = bundle.with_file_name(format!(".{name}.old"));
        let _ = std::fs::remove_dir_all(&staged);
        run("ditto", &[app.as_os_str(), staged.as_os_str()])?;
        let _ = std::fs::remove_dir_all(&old);
        std::fs::rename(bundle, &old).map_err(|e| e.to_string())?;
        if let Err(e) = std::fs::rename(&staged, bundle) {
            let _ = std::fs::rename(&old, bundle);
            let _ = std::fs::remove_dir_all(&staged);
            return Err(e.to_string());
        }
        Ok(())
    })();
    let _ = run(
        "hdiutil",
        &["detach".as_ref(), mount.as_os_str(), "-quiet".as_ref()],
    );
    placed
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
    let asset = self_update_target().and_then(|(_, own)| release_asset(&metadata, own));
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
        asset,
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

    fn write(path: &std::path::Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(path: &std::path::Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    /// The portable ZIP as the release makes it.
    fn portable_zip(path: &std::path::Path, files: &[(&str, &str)]) {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
        for (name, text) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn only_the_appimage_the_program_runs_from_is_its_own() {
        let dir = tempfile::tempdir().unwrap();
        let mounted = dir.path().join("mount/usr/bin/OpenCADStudio");
        let built = dir.path().join("target/release/OpenCADStudio");
        let image = dir.path().join("Some.AppImage");
        for file in [&mounted, &built, &image] {
            write(file, "");
        }
        let appdir = dir.path().join("mount");
        assert_eq!(own_appimage(&mounted, &appdir, image.clone()), Some(image.clone()));
        // Started from another AppImage's terminal, whose variables it got.
        assert_eq!(own_appimage(&built, &appdir, image), None);
        assert_eq!(own_appimage(&mounted, &appdir, dir.path().join("gone.AppImage")), None);
    }

    #[test]
    fn a_windows_install_is_told_from_a_portable_program_in_any_folder() {
        let dir = tempfile::tempdir().unwrap();
        let exe = |folder: &str| {
            let exe = dir.path().join(folder).join("OpenCADStudio.exe");
            write(&exe, "");
            exe
        };
        let program_files = [dir.path().join("Program Files")];
        let chosen = exe("Apps/Open CAD Studio");
        let usual = exe("Program Files/Open CAD Studio");
        let single = exe("usb");
        let with_lisp = exe("tools");
        write(&dir.path().join("tools/plugins/opencad.lisp_and_ide/plugin.toml"), "");

        let kind = |exe: &std::path::PathBuf, installed: Option<&std::path::Path>| {
            windows_update(exe.clone(), installed, &program_files)
        };
        // Installed in a folder of the user's choice: that folder is kept.
        assert!(matches!(kind(&chosen, Some(&chosen)),
            SelfUpdate::Installer(Some(folder)) if folder == chosen.parent().unwrap()));
        assert!(matches!(kind(&usual, None), SelfUpdate::Installer(None)));
        // Portable, also with another copy installed.
        assert!(matches!(kind(&single, Some(&usual)), SelfUpdate::Replace(exe) if exe == single));
        assert!(matches!(kind(&with_lisp, Some(&usual)), SelfUpdate::Portable(exe) if exe == with_lisp));
    }

    #[test]
    fn the_installer_is_given_its_folder_with_the_value_quoted() {
        let program = program_of_command(r#""D:\My Apps\OpenCADStudio.exe" "%1""#).unwrap();
        assert_eq!(program.to_string_lossy(), r"D:\My Apps\OpenCADStudio.exe");
        assert_eq!(program_of_command(""), None);
        assert_eq!(
            installer_folder(r"D:\My Apps".as_ref()),
            r#"APPLICATIONROOTDIRECTORY="D:\My Apps""#
        );
        assert_eq!(installer_folder(r"D:\".as_ref()), r#"APPLICATIONROOTDIRECTORY="D:\\""#);
    }

    #[test]
    fn a_release_file_without_a_checksum_is_not_offered() {
        let release = serde_json::json!({ "assets": [
            { "name": "x-a.msi", "browser_download_url": "https://e/x-a.msi", "digest": "sha256:AB12" },
            { "name": "x-b.msi", "browser_download_url": "https://e/x-b.msi", "digest": null },
            { "name": "x-c.msi", "browser_download_url": "https://e/x-c.msi" },
        ]});
        let found = release_asset(&release, "-a.msi").unwrap();
        assert_eq!((found.url.as_str(), found.sha256.as_str()), ("https://e/x-a.msi", "ab12"));
        for suffix in ["-b.msi", "-c.msi", "-d.msi"] {
            assert_eq!(release_asset(&release, suffix), None, "{suffix}");
        }
    }

    #[test]
    fn a_portable_update_takes_its_plugin_along_and_leaves_others() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("app");
        let exe = root.join("My CAD.exe");
        let lisp = root.join("plugins/opencad.lisp_and_ide/opencad.lisp_and_ide.dll");
        let other = root.join("plugins/mine/mine.dll");
        for file in [&exe, &lisp, &other] {
            write(file, "old");
        }
        let archive = dir.path().join("update.zip");
        portable_zip(&archive, &[
            ("OpenCADStudio.exe", "new"),
            ("plugins/opencad.lisp_and_ide/opencad.lisp_and_ide.dll", "new"),
            ("plugins/opencad.lisp_and_ide/tutorials/more.html", "new"),
        ]);
        replace_portable(&archive, &exe).unwrap();
        assert_eq!((read(&exe), read(&lisp), read(&other)), ("new".into(), "new".into(), "old".into()));
        assert!(root.join("plugins/opencad.lisp_and_ide/tutorials/more.html").is_file());
        let mut left: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["My CAD.exe", "plugins"]);
    }

    #[test]
    fn a_portable_update_that_fails_puts_everything_back() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("app");
        let exe = root.join("OpenCADStudio.exe");
        write(&exe, "old");
        // A file where the archive needs a folder: the second move fails.
        write(&root.join("plugins"), "in the way");
        let archive = dir.path().join("update.zip");
        portable_zip(&archive, &[
            ("OpenCADStudio.exe", "new"),
            ("readme.txt", "new"),
            ("plugins/a/a.dll", "new"),
        ]);
        assert!(replace_portable(&archive, &exe).is_err());
        assert_eq!((read(&exe), read(&root.join("plugins"))), ("old".into(), "in the way".into()));
        // A file the program did not have before is taken out again.
        let mut left: Vec<_> = std::fs::read_dir(&root).unwrap().map(|e| e.unwrap().file_name()).collect();
        left.sort();
        assert_eq!(left, ["OpenCADStudio.exe", "plugins"]);

        portable_zip(&archive, &[("plugins/a/a.dll", "new")]);
        assert!(replace_portable(&archive, &exe).is_err());
        portable_zip(&archive, &[("OpenCADStudio.exe", "new"), ("../outside.dll", "new")]);
        assert!(replace_portable(&archive, &exe).is_err());
        assert_eq!(read(&exe), "old");
        assert!(!dir.path().join("outside.dll").exists());
    }
}
