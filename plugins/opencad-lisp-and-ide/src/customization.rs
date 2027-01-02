//! LISP files of the application's customization files. The application writes the list
//! of files that may run (`<config>/cui/lisp-load.json`); each drawing loads the ones it
//! does not have yet, when it opens and when the list changes.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use ocs_plugin_api::host::HostApi;
use serde::Deserialize;

use crate::i18n::{tr, tr_args};

/// Has the drawing it is sent to look at the list again. Says nothing.
pub const SYNC_COMMAND: &str = "LSPCUISYNC";

#[derive(Deserialize, Default)]
struct List {
    #[serde(default)]
    files: Vec<Listed>,
}

#[derive(Deserialize, Clone)]
struct Listed {
    path: PathBuf,
    /// What the file held when the user allowed it; `None`: whatever it holds.
    #[serde(default)]
    print: Option<String>,
    /// The partial customization file it is of; `None`: the user's own.
    #[serde(default)]
    group: Option<String>,
}

/// What a drawing has of the list.
#[derive(Default)]
struct Drawing {
    /// The list as last looked at.
    text: String,
    loaded: HashSet<PathBuf>,
}

fn drawings() -> &'static Mutex<HashMap<u64, Drawing>> {
    static DRAWINGS: OnceLock<Mutex<HashMap<u64, Drawing>>> = OnceLock::new();
    DRAWINGS.get_or_init(Default::default)
}

/// The customization files already named on the command line in this session.
fn named() -> &'static Mutex<HashSet<Option<String>>> {
    static NAMED: OnceLock<Mutex<HashSet<Option<String>>>> = OnceLock::new();
    NAMED.get_or_init(Default::default)
}

/// The list the application writes; `OCS_CUI_LISP_FILE` names another one for tests.
pub fn list_file() -> PathBuf {
    match std::env::var("OCS_CUI_LISP_FILE") {
        Ok(path) if !path.trim().is_empty() => PathBuf::from(path.trim()),
        _ => crate::paths::ocs_config_dir().join("cui").join("lisp-load.json"),
    }
}

/// The first 16 bytes of the SHA-256 of `bytes`, as the application writes it.
fn print_of(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().take(16).map(|byte| format!("{byte:02x}")).collect()
}

/// Whether every drawing loads the file already: it is in the scripts folder.
fn in_scripts_folder(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let is_lisp = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lsp") || ext.eq_ignore_ascii_case("lisp"));
    if !is_lisp || name.starts_with(['_', '.']) {
        return false;
    }
    let scripts = crate::rust_lisp::scripts_dir();
    path.parent() == Some(scripts.join("autoload").as_path())
        || (path.parent() == Some(scripts.as_path())
            && crate::rust_lisp::read_lsp_text(path)
                .is_ok_and(|code| code.to_lowercase().contains("defun")))
}

/// What drawing `tab_id` has to load now, each with its text as it was
/// checked, or why a file cannot be.
fn due(tab_id: u64) -> Vec<Result<(Listed, String), String>> {
    let text = std::fs::read_to_string(list_file()).unwrap_or_default();
    let mut drawings = drawings().lock().unwrap_or_else(|e| e.into_inner());
    let drawing = drawings.entry(tab_id).or_default();
    if drawing.text == text {
        return Vec::new();
    }
    let list: List = serde_json::from_str(&text).unwrap_or_default();
    drawing.text = text;
    // The startup list loads its files itself.
    let mut known: Vec<PathBuf> = crate::appload::load_startup_scripts_list()
        .iter()
        .map(|path| crate::appload::resolve_startup_path(path))
        .collect();
    let mut out = Vec::new();
    for file in list.files {
        known.push(file.path.clone());
        let unique = crate::appload::deduplicate_startup_paths(&known);
        let twice = unique.len() < known.len();
        known = unique;
        if twice || drawing.loaded.contains(&file.path) || in_scripts_folder(&file.path) {
            continue;
        }
        let path = file.path.display().to_string();
        let args = [("path", path.as_str().into())];
        let Ok(bytes) = std::fs::read(&file.path) else {
            out.push(Err(tr_args("cui-err-not-found", &args)));
            continue;
        };
        if file.print.as_ref().is_some_and(|print| *print != print_of(&bytes)) {
            out.push(Err(tr_args("cui-err-changed", &args)));
            continue;
        }
        drawing.loaded.insert(file.path.clone());
        out.push(Ok((file, crate::rust_lisp::decode_lsp_bytes(&bytes))));
    }
    out
}

/// One line per customization file whose files loaded, once per session.
fn lines(loaded: &[Listed]) -> Vec<String> {
    let mut named = named().lock().unwrap_or_else(|e| e.into_inner());
    let mut out = Vec::new();
    for file in loaded {
        if !named.insert(file.group.clone()) {
            continue;
        }
        let names: Vec<_> = loaded
            .iter()
            .filter(|other| other.group == file.group)
            .filter_map(|other| other.path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        let group = file.group.clone().unwrap_or_else(|| tr("cui-own-file"));
        let names = names.join(", ");
        out.push(tr_args(
            "cui-loaded",
            &[("group", group.as_str().into()), ("files", names.as_str().into())],
        ));
    }
    out
}

/// Loads what the list has and the drawing of `host` has not.
pub fn sync(host: &mut dyn HostApi) {
    let mut loaded = Vec::new();
    for file in due(host.tab_id()) {
        match file {
            // It reports its own errors.
            Ok((file, code)) => {
                if crate::rust_lisp::load_lisp_text(&file.path, code, host) {
                    loaded.push(file);
                }
            }
            Err(error) => host.push_error(&error),
        }
    }
    for line in lines(&loaded) {
        host.push_info(&line);
    }
}

/// As `sync`, for the active drawing and without its `HostApi`.
pub fn sync_headless() {
    let mut loaded = Vec::new();
    for file in due(crate::context::get_active_tab_id()) {
        let failed = match file {
            Ok((file, code)) => match crate::rust_lisp::load_lisp_text_headless(&file.path, code) {
                Ok(()) => {
                    loaded.push(file);
                    continue;
                }
                Err(error) => {
                    let path = file.path.display().to_string();
                    let args = [("path", path.as_str().into()), ("error", error.as_str().into())];
                    tr_args("cui-err-load-failed", &args)
                }
            },
            Err(error) => error,
        };
        crate::appload::report_error(failed);
    }
    for line in lines(&loaded) {
        if let Some(sender) = crate::context::get_global_sender() {
            let _ = sender.request(ocs_plugin_api::ipc::protocol::PluginRequest::PushInfo(line));
        } else {
            let _ = crate::context::with_host(|h| h.push_info(&line));
        }
    }
}

/// The drawing is closed, or loads everything again.
pub fn forget(tab_id: u64) {
    drawings().lock().unwrap_or_else(|e| e.into_inner()).remove(&tab_id);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rust_lisp::eval_lisp_str_headless as eval;

    /// Runs `check` with `list` as the list and `startup` as the startup files.
    fn with_list(dir: &Path, list: serde_json::Value, startup: &[PathBuf], check: impl FnOnce()) {
        let _guard = crate::paths::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let file = dir.join("lisp-load.json");
        std::fs::write(&file, list.to_string()).unwrap();
        let startup_file = dir.join("startup.json");
        crate::appload::save_startup_scripts_to(&startup_file, startup).unwrap();
        let keys = ["OCS_CUI_LISP_FILE", "OCS_STARTUP_SCRIPTS_FILE"];
        let old = keys.map(std::env::var_os);
        std::env::set_var(keys[0], &file);
        std::env::set_var(keys[1], &startup_file);
        forget(crate::context::get_active_tab_id());
        check();
        for (key, value) in keys.iter().zip(old) {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
    }

    fn folder(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ocs_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn listed_files_load_once_and_only_as_allowed() {
        let dir = folder("cui_lisp");
        let count = |name: &str| {
            let path = dir.join(format!("{name}.lsp"));
            let code = format!("(setq {name} (1+ (cond ({name}) (0))))");
            std::fs::write(&path, &code).unwrap();
            (path, print_of(code.as_bytes()))
        };
        let (good, print) = count("cui_probe_good");
        let (own, _) = count("cui_probe_own");
        let (changed, _) = count("cui_probe_changed");
        let (startup, _) = count("cui_probe_startup");
        let list = serde_json::json!({"version": 1, "files": [
            {"path": good, "print": print, "group": "TOOLS"},
            {"path": own, "print": null, "group": null},
            {"path": own, "print": null, "group": "TOOLS"},
            {"path": changed, "print": "00", "group": "TOOLS"},
            {"path": startup, "print": null, "group": null},
            {"path": dir.join("missing.lsp"), "print": null, "group": null},
        ]});
        with_list(&dir, list.clone(), &[startup], || {
            let mut host = crate::context::DebugHost::new(None);
            sync(&mut host);
            sync(&mut host);
            // Another list with the same files loads nothing again.
            let file = list_file();
            let text = std::fs::read_to_string(&file).unwrap();
            std::fs::write(&file, format!("{text}\n")).unwrap();
            sync(&mut host);
        });
        let one = Ok(Some("1".to_string()));
        assert_eq!(eval("cui_probe_good"), one);
        assert_eq!(eval("cui_probe_own"), one);
        for name in ["cui_probe_changed", "cui_probe_startup"] {
            assert_ne!(eval(name), one, "{name}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn autoload_loads_at_the_first_use_only() {
        let dir = folder("autoload");
        let file = dir.join("probe.lsp");
        std::fs::write(
            &file,
            "(setq al_loads (1+ (cond (al_loads) (0)))) (defun c:alprobe () (setq al_runs (1+ (cond (al_runs) (0)))))",
        )
        .unwrap();
        let path = file.display().to_string().replace('\\', "/");
        eval(&format!("(autoload \"{path}\" '(\"ALPROBE\" \"ALMISSING\"))")).unwrap();
        // Nothing is loaded yet, and the commands are there.
        assert_ne!(eval("al_loads"), Ok(Some("1".to_string())));
        eval("(c:alprobe)").unwrap();
        eval("(c:alprobe)").unwrap();
        assert_eq!(eval("al_loads"), Ok(Some("1".to_string())));
        assert_eq!(eval("al_runs"), Ok(Some("2".to_string())));
        // A command the file does not define says so and goes no further.
        let error = eval("(c:almissing)").unwrap_err();
        assert!(error.contains("ALMISSING"), "{error}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
