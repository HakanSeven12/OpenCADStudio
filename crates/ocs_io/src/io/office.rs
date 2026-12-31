//! LibreOffice document conversion and its temporary working directories.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
#[cfg(not(target_arch = "wasm32"))]
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// A private working directory removed when the conversion finishes.
#[cfg(not(target_arch = "wasm32"))]
pub(super) struct TempRenderDir(PathBuf);

#[cfg(not(target_arch = "wasm32"))]
impl Drop for TempRenderDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl TempRenderDir {
    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn create_render_dir(prefix: &str) -> Result<TempRenderDir, String> {
    let base = std::env::temp_dir();
    for _ in 0..32 {
        let mut rand_bytes = [0u8; 8];
        getrandom::fill(&mut rand_bytes).map_err(|e| e.to_string())?;
        let hex: String = rand_bytes.iter().map(|b| format!("{b:02x}")).collect();
        let dir = base.join(format!("{prefix}-{}-{hex}", std::process::id()));
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&dir) {
            Ok(()) => return Ok(TempRenderDir(dir)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("could not allocate temporary render directory".to_string())
}

/// LibreOffice's program, on the search path or where its installer puts it.
pub fn soffice() -> Option<&'static Path> {
    static EXECUTABLE: OnceLock<Option<PathBuf>> = OnceLock::new();
    EXECUTABLE
        .get_or_init(|| {
            let names: &[&str] = if cfg!(windows) {
                &["soffice.com", "soffice.exe"]
            } else {
                &["soffice"]
            };
            let from_path = std::env::var_os("PATH")
                .into_iter()
                .flat_map(|path| std::env::split_paths(&path).collect::<Vec<_>>())
                .flat_map(|dir| names.iter().map(move |name| dir.join(name)));
            #[cfg(target_os = "macos")]
            let installed = {
                let mut installed =
                    vec![PathBuf::from("/Applications/LibreOffice.app/Contents/MacOS/soffice")];
                if let Some(home) = std::env::var_os("HOME") {
                    installed.push(
                        PathBuf::from(home)
                            .join("Applications/LibreOffice.app/Contents/MacOS/soffice"),
                    );
                }
                installed
            };
            #[cfg(target_os = "windows")]
            let installed = {
                let mut installed = Vec::new();
                for root in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
                    if let Some(dir) = std::env::var_os(root) {
                        installed.extend(names.iter().map(|name| {
                            PathBuf::from(&dir)
                                .join("LibreOffice")
                                .join("program")
                                .join(name)
                        }));
                    }
                }
                installed
            };
            #[cfg(not(any(target_os = "macos", target_os = "windows")))]
            let installed = [PathBuf::from("/usr/bin/soffice")];
            from_path.chain(installed).find(|path| path.is_file())
        })
        .as_deref()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn convert_docx_to_pdf(executable: &Path, path: &Path) -> Result<Vec<u8>, String> {
    let source = std::path::absolute(path).map_err(|err| err.to_string())?;
    if !source.is_file() {
        return Err("Select a DOCX file.".into());
    }
    let temp = create_render_dir("ocs-docx-import")?;
    let bytes = convert_to(executable, &source, "pdf", &temp)?;
    if !bytes.starts_with(b"%PDF-") {
        return Err("LibreOffice did not produce a valid PDF.".into());
    }
    Ok(bytes)
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn convert_to(
    executable: &Path,
    source: &Path,
    extension: &str,
    temp: &TempRenderDir,
) -> Result<Vec<u8>, String> {
    let profile = url::Url::from_directory_path(temp.path().join("profile"))
        .map_err(|_| "Cannot create the temporary LibreOffice profile.")?;
    let mut child = Command::new(executable)
        .arg(format!("-env:UserInstallation={profile}"))
        .args(["--headless", "--convert-to", extension, "--outdir"])
        .arg(temp.path())
        .arg(source)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|err| err.to_string())?;
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => break,
            Ok(Some(status)) => return Err(format!("LibreOffice exited with {status}.")),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            result => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(match result {
                    Err(err) => err.to_string(),
                    _ => "LibreOffice conversion timed out.".into(),
                });
            }
        }
    }
    let name = source.file_name().ok_or("The document has no file name.")?;
    let mut output = temp.path().join(name);
    output.set_extension(extension);
    std::fs::read(output).map_err(|err| {
        let format = extension.to_ascii_uppercase();
        format!("LibreOffice did not produce a readable {format} ({err}).")
    })
}
