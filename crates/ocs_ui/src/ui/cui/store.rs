//! Where the user's customization file and the loaded partial files are
//! kept: `cui/user.cui` and `cui/partials/` in the config folder on the
//! desktop, browser storage on the web. A partial file is kept as a copy,
//! so it stays loaded when the original moves.

use super::merge::Cui;
use super::{main_cui, xml, CuiFile};

/// The largest partial file CUILOAD takes: the files other programs write
/// run to a few MB, and browser storage is small.
#[cfg(not(target_arch = "wasm32"))]
pub const MAX_PARTIAL_BYTES: usize = 8 << 20;
#[cfg(target_arch = "wasm32")]
pub const MAX_PARTIAL_BYTES: usize = 1 << 20;

/// The message for a file over [`MAX_PARTIAL_BYTES`].
pub fn too_large() -> String {
    crate::tr!(
        "cui",
        "too-large",
        size = (MAX_PARTIAL_BYTES >> 20).to_string()
    )
}

/// The user's file.
const USER: &str = "user.cui";

/// Where the loaded partial files came from (see [`super::merge::Origin`]).
const FROM: &str = "partials-from.json";

/// What was read, and what could not be.
pub struct Loaded {
    pub cui: Cui,
    /// One line per file that could not be read; the shipped file stands
    /// in for a broken user file.
    pub problems: Vec<String>,
}

/// Read the user's file and the partial files, on top of the shipped one.
pub fn load() -> Loaded {
    let mut problems = Vec::new();
    let user = match read_text(USER) {
        Ok(None) => CuiFile::default(),
        Err(err) => {
            problems.push(format!("user.cui: {err}"));
            CuiFile::default()
        }
        Ok(Some(text)) => match xml::read(&text) {
            Ok(file) => file,
            Err(err) => {
                // Kept aside before the next edit writes over it (a file of
                // a later version, say).
                keep_unread(USER, text.as_bytes());
                problems.push(format!("user.cui: {err}"));
                CuiFile::default()
            }
        },
    };
    let mut partials = Vec::new();
    // The print of each partial file's text as it was read, by group.
    let mut read = std::collections::HashMap::new();
    for (name, text) in read_partial_texts() {
        let text = match text {
            Ok(text) => text,
            Err(err) => {
                problems.push(format!("{name}: {err}"));
                continue;
            }
        };
        match xml::read(&text) {
            Ok(file) => {
                let print = super::merge::print_of(text.as_bytes());
                read.insert(file.group.to_ascii_lowercase(), print);
                partials.push(file);
            }
            Err(err) => {
                keep_unread(&name, text.as_bytes());
                problems.push(format!("{name}: {err}"));
            }
        }
    }
    let mut cui = Cui::new(main_cui().clone(), partials, user);
    let from = read_text(FROM).ok().flatten();
    if let Some(from) = from.and_then(|text| serde_json::from_str(&text).ok()) {
        cui.take_in_origins(from, &read);
    }
    Loaded { cui, problems }
}

/// The LISP files that may run.
const LISP_TRUST: &str = "lisp-trust.json";
/// The LISP files the LISP plugin loads in every drawing.
const LISP_LOAD: &str = "lisp-load.json";

/// The LISP files the user allowed (none when that cannot be read).
pub fn lisp_trust() -> super::lisp::Trust {
    let text = read_text(LISP_TRUST).ok().flatten();
    text.and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

pub fn save_lisp_trust(trust: &super::lisp::Trust) -> Result<(), String> {
    let text = serde_json::to_string_pretty(trust).map_err(|e| e.to_string())?;
    write_text(LISP_TRUST, Some(&text))
}

/// Write the list for the LISP plugin (see [`super::lisp::load_list`]);
/// whether it is another than before.
pub fn save_lisp_load(list: Option<&str>) -> Result<bool, String> {
    if read_text(LISP_LOAD).ok().flatten().as_deref() == list {
        return Ok(false);
    }
    write_text(LISP_LOAD, list).map(|()| true)
}

/// Where the user's file is kept, as shown: its path on the desktop.
#[cfg(not(target_arch = "wasm32"))]
pub fn user_file() -> Option<std::path::PathBuf> {
    disk::folder().map(|folder| folder.join(USER))
}

/// Where the user's file is kept: the browser's storage.
#[cfg(target_arch = "wasm32")]
pub fn user_file() -> Option<std::path::PathBuf> {
    None
}

/// Save the user's file. An empty file is removed instead.
pub fn save_user(user: &CuiFile) -> Result<(), String> {
    write_text(
        USER,
        holds_changes(user).then(|| xml::write(user)).as_deref(),
    )
}

/// Whether the user's file `user` holds anything to keep.
pub fn holds_changes(user: &CuiFile) -> bool {
    !(user.commands.is_empty()
        && user.toolboxes.is_empty()
        && user.toolbars.is_empty()
        && user.menus.is_empty()
        && user.shortcut_menus.is_empty()
        && user.qat.is_none()
        && user.workspaces.is_empty()
        && user.workspace_list.is_none()
        && user.ribbon_panels.is_empty()
        && user.ribbon_tabs.is_empty()
        && user.tab_rules.is_empty()
        && user.accelerators.is_empty()
        && user.double_clicks.is_empty()
        && user.mouse_buttons.is_empty()
        && user.object_props.is_empty()
        && user.lisp_files.is_empty()
        && user.extra.is_empty())
}

/// Where the copy of the partial file of group `group` is kept, as shown:
/// its path on the desktop.
#[cfg(not(target_arch = "wasm32"))]
pub fn partial_file(group: &str) -> Option<std::path::PathBuf> {
    disk::folder().map(|folder| {
        folder
            .join("partials")
            .join(format!("{}.cui", file_stem(group)))
    })
}

/// Where the copy of a partial file is kept: the browser's storage.
#[cfg(target_arch = "wasm32")]
pub fn partial_file(_group: &str) -> Option<std::path::PathBuf> {
    None
}

/// Save the partial files loaded in `cui`, and where they came from.
pub fn save_loaded(cui: &Cui) -> Result<(), String> {
    save_partials(cui.partials())?;
    let from = (!cui.partials().is_empty()).then(|| cui.origins());
    let text = from.map(serde_json::to_string_pretty).transpose();
    write_text(FROM, text.map_err(|e| e.to_string())?.as_deref())
}

/// Save the loaded partial files, in load order.
pub fn save_partials(partials: &[CuiFile]) -> Result<(), String> {
    let texts: Vec<(String, String)> = partials
        .iter()
        .map(|partial| (partial.group.clone(), xml::write(partial)))
        .collect();
    write_partial_texts(&texts)
}

/// A group name as a file name: letters, digits, `-` and `_` kept.
fn file_stem(group: &str) -> String {
    let stem: String = group
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if stem.is_empty() {
        "partial".to_string()
    } else {
        stem
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use std::path::PathBuf;

    pub fn folder() -> Option<PathBuf> {
        crate::config::config_dir().map(|dir| dir.join("cui"))
    }

    /// The load order of the partial files, one file name per line.
    pub const ORDER: &str = "partials.txt";
}

/// A copy of the file `name` that could not be read, as `<name>.bak` beside
/// the user's file: what the next save writes does not take its place.
#[cfg(not(target_arch = "wasm32"))]
fn keep_unread(name: &str, bytes: &[u8]) {
    if let Some(folder) = disk::folder() {
        let _ = std::fs::write(folder.join(format!("{name}.bak")), bytes);
    }
}

/// A copy of the partial file `partial` as `<group>.cui.bak` beside the
/// user's file, before it goes with changes that are not in its own file:
/// where it is.
#[cfg(not(target_arch = "wasm32"))]
pub fn keep_partial(partial: &CuiFile) -> Option<String> {
    let path = disk::folder()?.join(format!("{}.cui.bak", file_stem(&partial.group)));
    crate::io::write_file_atomic(&path, xml::write(partial).as_bytes()).ok()?;
    Some(path.display().to_string())
}

/// The browser has no folder to look in: the copy is downloaded.
#[cfg(target_arch = "wasm32")]
pub fn keep_partial(partial: &CuiFile) -> Option<String> {
    let name = format!("{}.cui", file_stem(&partial.group));
    crate::sys::download_bytes(&name, xml::write(partial).as_bytes());
    Some(name)
}

/// The text of the file at `path`, `None` when there is none. One that is
/// there but holds no text is an error, and goes to `keep` first: what is
/// saved next takes its place.
#[cfg(not(target_arch = "wasm32"))]
fn text_at(path: &std::path::Path, keep: impl FnOnce(&[u8])) -> Result<Option<String>, String> {
    match std::fs::read(path) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|err| {
            keep(err.as_bytes());
            err.to_string()
        }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_text(file: &str) -> Result<Option<String>, String> {
    let Some(folder) = disk::folder() else {
        return Ok(None);
    };
    text_at(&folder.join(file), |bytes| keep_unread(file, bytes))
}

/// Write `file`, or remove it (`None`).
#[cfg(not(target_arch = "wasm32"))]
fn write_text(file: &str, text: Option<&str>) -> Result<(), String> {
    let folder = disk::folder().ok_or("no config folder")?;
    let path = folder.join(file);
    match text {
        Some(text) => {
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            crate::io::write_file_atomic(&path, text.as_bytes()).map_err(|e| e.to_string())
        }
        None => match std::fs::remove_file(&path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        },
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn read_partial_texts() -> Vec<(String, Result<String, String>)> {
    let Some(folder) = disk::folder() else {
        return Vec::new();
    };
    let partials = folder.join("partials");
    let Ok(order) = std::fs::read_to_string(folder.join(disk::ORDER)) else {
        return Vec::new();
    };
    order
        .lines()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .filter_map(|name| {
            let text = text_at(&partials.join(name), |bytes| keep_unread(name, bytes));
            Some((name.to_string(), text.transpose()?))
        })
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn write_partial_texts(texts: &[(String, String)]) -> Result<(), String> {
    let folder = disk::folder().ok_or("no config folder")?;
    let partials = folder.join("partials");
    std::fs::create_dir_all(&partials).map_err(|e| e.to_string())?;
    let mut names: Vec<String> = Vec::new();
    for (group, text) in texts {
        // Two groups whose names differ only in the characters a file name
        // cannot hold get files of their own.
        let stem = super::edit::unique(&file_stem(group), |taken| {
            names
                .iter()
                .any(|n| n.eq_ignore_ascii_case(&format!("{taken}.cui")))
        });
        let name = format!("{stem}.cui");
        crate::io::write_file_atomic(&partials.join(&name), text.as_bytes())
            .map_err(|e| e.to_string())?;
        names.push(name);
    }
    // Copies of groups no longer loaded go.
    if let Ok(entries) = std::fs::read_dir(&partials) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.ends_with(".cui") && !names.contains(&name) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }
    let mut order = names.join("\n");
    order.push('\n');
    crate::io::write_file_atomic(&folder.join(disk::ORDER), order.as_bytes())
        .map_err(|e| e.to_string())
}

#[cfg(target_arch = "wasm32")]
mod web {
    pub const PARTIALS_KEY: &str = "opencadstudio.cui.partials";

    /// The key `file` (`user.cui`) is kept under: `opencadstudio.cui.user`.
    pub fn key(file: &str) -> String {
        format!("opencadstudio.cui.{}", file.trim_end_matches(".cui"))
    }

    pub fn storage() -> Option<web_sys::Storage> {
        web_sys::window().and_then(|window| window.local_storage().ok().flatten())
    }
}

/// A copy of the file `name` that could not be read, kept in the browser's
/// storage beside it.
#[cfg(target_arch = "wasm32")]
fn keep_unread(name: &str, bytes: &[u8]) {
    if let (Some(storage), Ok(text)) = (web::storage(), std::str::from_utf8(bytes)) {
        let _ = storage.set_item(&format!("opencadstudio.cui.{name}.bak"), text);
    }
}

#[cfg(target_arch = "wasm32")]
fn read_text(file: &str) -> Result<Option<String>, String> {
    Ok(web::storage().and_then(|storage| storage.get_item(&web::key(file)).ok().flatten()))
}

#[cfg(target_arch = "wasm32")]
fn write_text(file: &str, text: Option<&str>) -> Result<(), String> {
    let storage = web::storage().ok_or("no browser storage")?;
    let done = match text {
        Some(text) => storage.set_item(&web::key(file), text),
        None => storage.remove_item(&web::key(file)),
    };
    done.map_err(|_| "the browser storage is full".to_string())
}

#[cfg(target_arch = "wasm32")]
fn read_partial_texts() -> Vec<(String, Result<String, String>)> {
    web::storage()
        .and_then(|storage| storage.get_item(web::PARTIALS_KEY).ok().flatten())
        .and_then(|json| serde_json::from_str::<Vec<(String, String)>>(&json).ok())
        .unwrap_or_default()
        .into_iter()
        .map(|(name, text)| (name, Ok(text)))
        .collect()
}

#[cfg(target_arch = "wasm32")]
fn write_partial_texts(texts: &[(String, String)]) -> Result<(), String> {
    let storage = web::storage().ok_or("no browser storage")?;
    let json = serde_json::to_string(texts).map_err(|e| e.to_string())?;
    storage
        .set_item(web::PARTIALS_KEY, &json)
        .map_err(|_| "the browser storage is full".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn group_names_become_safe_file_names() {
        assert_eq!(file_stem("ET Tools/1"), "ET_Tools_1");
        assert_eq!(file_stem(""), "partial");
    }

    /// A file that is there but is no text is kept aside and said, not
    /// taken for a missing one the next save writes over.
    #[test]
    fn a_file_that_is_no_text_is_kept_aside() {
        let path = std::env::temp_dir().join(format!("ocs-cui-text-{}.cui", std::process::id()));
        let read = |kept: &mut Vec<u8>| text_at(&path, |bytes| kept.extend_from_slice(bytes));
        let mut kept = Vec::new();
        assert_eq!(read(&mut kept), Ok(None));
        std::fs::write(&path, b"<CustSection>\xe9").expect("written");
        assert!(read(&mut kept).is_err());
        assert_eq!(kept, b"<CustSection>\xe9");
        let _ = std::fs::remove_file(&path);
    }

    /// A tab shown while something happens is a change to keep, also when
    /// it is the only one: the file was removed instead of written.
    #[test]
    fn a_tab_rule_alone_is_kept() {
        use crate::ui::cui::ribbon::{ContextRule, TabRule};
        assert!(!holds_changes(&CuiFile::default()));
        let user = CuiFile {
            tab_rules: vec![TabRule {
                rule: ContextRule::TextEdit,
                tabs: vec!["rtMine".to_string()],
            }],
            ..CuiFile::default()
        };
        assert!(holds_changes(&user));
        let back = xml::read(&xml::write(&user)).expect("the file");
        assert_eq!(back.tab_rules, user.tab_rules);
    }
}
