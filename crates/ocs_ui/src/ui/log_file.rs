//! LOGFILEMODE, LOGFILEON / LOGFILEOFF and LOGFILEPATH: everything the
//! command line shows is also written to a text file, so a session can be
//! sent along with a report without the drawing it was about (#2606). The
//! mode and the folder are profile settings.

use std::io::Write;
use std::path::PathBuf;

struct State {
    mode: bool,
    /// The folder chosen with LOGFILEPATH; empty is the default one.
    folder: String,
    /// This session's file, opened by its first line.
    file: Option<(PathBuf, std::fs::File, std::time::Instant)>,
}

const START: State = State {
    mode: false,
    folder: String::new(),
    file: None,
};

#[cfg(not(any(test, feature = "test-hooks")))]
static STATE: std::sync::Mutex<State> = std::sync::Mutex::new(START);

// Tests run side by side and every app they make applies the profile
// settings, which reset the log file; each test thread keeps its own.
#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static STATE: std::cell::RefCell<State> = const { std::cell::RefCell::new(START) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    #[cfg(not(any(test, feature = "test-hooks")))]
    {
        f(&mut STATE.lock().unwrap_or_else(|e| e.into_inner()))
    }
    #[cfg(any(test, feature = "test-hooks"))]
    {
        STATE.with(|state| f(&mut state.borrow_mut()))
    }
}

pub fn log_file_mode() -> bool {
    with_state(|state| state.mode)
}

pub fn set_log_file_mode(on: bool) {
    with_state(|state| {
        state.mode = on;
        if !on {
            state.file = None;
        }
    });
}

/// The folder as set; empty when it is the default.
pub fn log_file_folder_setting() -> String {
    with_state(|state| state.folder.clone())
}

pub fn set_log_file_folder(folder: &str) {
    with_state(|state| {
        state.folder = folder.trim().to_string();
        // The next line starts a file in the new folder.
        state.file = None;
    });
}

/// Where log files go: the folder set with LOGFILEPATH, else `logs` in the
/// settings folder.
pub fn log_file_folder() -> Option<PathBuf> {
    let set = log_file_folder_setting();
    if !set.is_empty() {
        return Some(PathBuf::from(set));
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::config::config_dir().map(|dir| dir.join("logs"))
    }
    #[cfg(target_arch = "wasm32")]
    {
        None
    }
}

/// This session's log file, once something was written to it.
pub fn log_file_path() -> Option<PathBuf> {
    with_state(|state| state.file.as_ref().map(|(path, _, _)| path.clone()))
}

/// Append one command-line line, stamped with the seconds since the file
/// was started. Failing to write is never an error of the command.
pub fn write_line(text: &str) {
    if cfg!(target_arch = "wasm32") || !log_file_mode() {
        return;
    }
    let folder = log_file_folder();
    with_state(|state| {
        if state.file.is_none() {
            let Some(folder) = folder else {
                return;
            };
            if std::fs::create_dir_all(&folder).is_err() {
                return;
            }
            let stamp = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let path = folder.join(format!("opencadstudio-{stamp}-{}.log", std::process::id()));
            let Ok(mut opened) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
            else {
                return;
            };
            let _ = writeln!(
                opened,
                "Open CAD Studio {} ({} {}), started at Unix time {stamp}",
                env!("CARGO_PKG_VERSION"),
                std::env::consts::OS,
                std::env::consts::ARCH,
            );
            state.file = Some((path, opened, std::time::Instant::now()));
        }
        if let Some((_, out, started)) = state.file.as_mut() {
            let _ = writeln!(out, "[{:>9.2}s] {text}", started.elapsed().as_secs_f32());
        }
    });
}
