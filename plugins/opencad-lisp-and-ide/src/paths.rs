//! Centralized path resolution for OpenCAD LISP & IDE plugin data files.
//!
//! All plugin-owned state and configuration files live inside the plugin's own
//! directory (`<config_dir>/OpenCADStudio/plugins/opencad.lisp_and_ide/`):
//! - `ocide_settings.json`
//! - `opencad_lisp_startup.json`
//! - `opencad_lisp_notice.json`
//! - `ocide_port.txt`
//! - `interactive_trace.log`
//!
//! User-authored scripts (`<config_dir>/OpenCADStudio/scripts/`) intentionally
//! remain outside the plugin folder so uninstalling the plugin never deletes a
//! user's `.lsp` files.

use std::path::{Path, PathBuf};

pub const PLUGIN_ID: &str = "opencad.lisp_and_ide";

/// Serialises the tests that touch process-wide state: environment variables such as `HOME`
/// and the plugin's global sender.
#[cfg(test)]
pub(crate) static TEST_ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Returns the OpenCAD Studio configuration directory (matching `plugin::external::plugins_dir`):
/// - Windows: `%APPDATA%\OpenCADStudio`
/// - macOS: `~/Library/Application Support/OpenCADStudio`
/// - Linux: `$XDG_CONFIG_HOME/OpenCADStudio` or `~/.config/OpenCADStudio`
pub fn ocs_config_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("OpenCADStudio");
        }
        return PathBuf::from(".");
    }

    #[cfg(not(target_os = "macos"))]
    {
        if let Some(appdata) = std::env::var_os("APPDATA") {
            PathBuf::from(appdata).join("OpenCADStudio")
        } else if let Some(d) = std::env::var_os("XDG_CONFIG_HOME") {
            PathBuf::from(d).join("OpenCADStudio")
        } else if let Some(home) = std::env::var_os("HOME") {
            PathBuf::from(home).join(".config").join("OpenCADStudio")
        } else {
            PathBuf::from(".")
        }
    }
}

/// The user's home folder: `USERPROFILE` first on Windows, `HOME` first elsewhere.
pub fn home_dir() -> Option<PathBuf> {
    let (first, second) = if cfg!(windows) {
        ("USERPROFILE", "HOME")
    } else {
        ("HOME", "USERPROFILE")
    };
    [first, second]
        .into_iter()
        .filter_map(std::env::var_os)
        .find(|h| !h.is_empty())
        .map(PathBuf::from)
}

/// `expand_home` against a given home folder: a leading `~` or `~/` (`~\\` too) becomes `home`.
/// Anything else, including `~name`, is returned unchanged.
pub fn expand_home_with(path: &str, home: Option<&Path>) -> PathBuf {
    let Some(home) = home else {
        return PathBuf::from(path);
    };
    if path == "~" {
        return home.to_path_buf();
    }
    match path.strip_prefix("~/").or_else(|| path.strip_prefix("~\\")) {
        Some(rest) => home.join(rest),
        None => PathBuf::from(path),
    }
}

/// Expands a leading `~` or `~/` to the user's home folder, as a shell does.
pub fn expand_home(path: &str) -> PathBuf {
    expand_home_with(path, home_dir().as_deref())
}

/// Returns the plugin's own data directory (`<config_dir>/OpenCADStudio/plugins/opencad.lisp_and_ide`).
/// Can be overridden via `OCS_LISP_PLUGIN_DIR` for isolated testing.
pub fn plugin_data_dir() -> PathBuf {
    if let Ok(custom) = std::env::var("OCS_LISP_PLUGIN_DIR") {
        let trimmed = custom.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    ocs_config_dir().join("plugins").join(PLUGIN_ID)
}

/// Returns `<plugin_data_dir>/<filename>`.
pub fn plugin_data_file(filename: &str) -> PathBuf {
    plugin_data_dir().join(filename)
}

/// Returns the legacy v0.5.0-and-earlier location `<ocs_config_dir>/<filename>`.
pub fn legacy_config_file(filename: &str) -> PathBuf {
    ocs_config_dir().join(filename)
}

/// If `new_path` does not yet exist but `legacy_path` does, migrate `legacy_path`
/// into `new_path` (moving it so the legacy OpenCADStudio root stays tidy).
///
/// Returns the path that should be read (`new_path` on success or when neither
/// exists, or `legacy_path` if migration failed so user data is never lost).
pub fn migrate_legacy_file_if_needed(new_path: &Path, legacy_path: &Path) -> PathBuf {
    if new_path.exists() || new_path == legacy_path || !legacy_path.exists() {
        return new_path.to_path_buf();
    }

    if let Some(parent) = new_path.parent() {
        if !parent.as_os_str().is_empty() && !parent.exists() {
            if std::fs::create_dir_all(parent).is_err() {
                return legacy_path.to_path_buf();
            }
        }
    }

    if std::fs::rename(legacy_path, new_path).is_ok() {
        return new_path.to_path_buf();
    }

    if std::fs::copy(legacy_path, new_path).is_ok() {
        let _ = std::fs::remove_file(legacy_path);
        return new_path.to_path_buf();
    }

    legacy_path.to_path_buf()
}

/// Best-effort removal of a stale legacy file once the plugin has written to `new_path`.
pub fn cleanup_stale_legacy_file(new_path: &Path, legacy_path: &Path) {
    if new_path != legacy_path && legacy_path.exists() {
        let _ = std::fs::remove_file(legacy_path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_migrate_legacy_file_moves_and_cleans_up() {
        let base = std::env::temp_dir().join(format!(
            "ocs_paths_migrate_test_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let legacy = base.join("ocide_settings.json");
        let new_path = base.join("plugins").join(PLUGIN_ID).join("ocide_settings.json");

        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(&legacy, r#"{"font_size": 16}"#).unwrap();

        let resolved = migrate_legacy_file_if_needed(&new_path, &legacy);
        assert_eq!(resolved, new_path);
        assert!(new_path.exists(), "migrated file should exist at new path");
        assert!(!legacy.exists(), "legacy file should be moved away");
        assert_eq!(
            std::fs::read_to_string(&new_path).unwrap(),
            r#"{"font_size": 16}"#
        );

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn test_migrate_does_not_overwrite_existing_new_file() {
        let base = std::env::temp_dir().join(format!(
            "ocs_paths_no_overwrite_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let legacy = base.join("ocide_settings.json");
        let new_path = base.join("plugins").join(PLUGIN_ID).join("ocide_settings.json");

        std::fs::create_dir_all(new_path.parent().unwrap()).unwrap();
        std::fs::write(&legacy, r#"{"font_size": 11}"#).unwrap();
        std::fs::write(&new_path, r#"{"font_size": 18}"#).unwrap();

        let resolved = migrate_legacy_file_if_needed(&new_path, &legacy);
        assert_eq!(resolved, new_path);
        assert_eq!(
            std::fs::read_to_string(&new_path).unwrap(),
            r#"{"font_size": 18}"#
        );

        let _ = std::fs::remove_dir_all(&base);
    }

}
