//! CUIEXPORT and CUIIMPORT: the user's own customizations to a file, and
//! from one. A file of keyboard shortcuts as text (`.txt`) goes both ways
//! too.

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui::import::{coming, Incoming, Item, Mine};
use crate::ui::cui::{self, share};
use crate::ui::message::Message;
use crate::ui::messages::ShortcutsPanelMsg;
use crate::ui::window::cui_editor::import_view::ImportState;
use crate::ui::window::cui_editor::Dialog;

/// The path after the command `name` in `text`, without quotes.
fn path_after(text: &str, name: &str) -> String {
    text.get(name.len()..)
        .unwrap_or_default()
        .trim()
        .trim_matches('"')
        .to_string()
}

/// Whether `path` ends in `.kind`.
fn is_kind(path: &str, kind: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case(kind))
}

/// The group of an exported file: its name.
fn group_of(path: &std::path::Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().trim().to_string())
        .filter(|stem| !stem.is_empty())
        .unwrap_or_else(|| "custom".to_string())
}

/// The file name the save dialog starts with.
const EXPORT_NAME: &str = "my-customizations.cui";

impl OpenCADStudio {
    /// The user's own customizations as the text of a file of group
    /// `group`: with the Customize window open, as it shows them. `None`
    /// (said on the command line) when there are none or they are too much.
    fn exported_customizations(&mut self, group: &str) -> Option<String> {
        self.with_cui_draft(|app| {
            let user = app.cui.user();
            let (pictures, gone) = share::read_pictures(user);
            let shared = share::Shared {
                partials: app.cui.partials().iter().map(|p| p.group.clone()).collect(),
                aliases: app.own_aliases(),
                keys: app.own_setting_keys(),
                pictures,
            };
            if !cui::store::holds_changes(user)
                && shared.aliases.is_empty()
                && shared.keys.is_empty()
            {
                app.command_line
                    .push_info(&crate::tr!("cui", "export-nothing"));
                return None;
            }
            for name in gone {
                app.command_line.push_error(&crate::tr!(
                    "cui",
                    "export-missing-picture",
                    name = name
                ));
            }
            let text = share::pack(user, &shared, group);
            if text.len() > cui::store::MAX_PARTIAL_BYTES {
                app.command_line.push_error(&cui::store::too_large());
                return None;
            }
            Some(text)
        })
    }

    /// Export…: the user's own customizations to a file they pick (the
    /// browser downloads it).
    pub(in crate::app) fn export_customizations(&mut self) -> Task<Message> {
        #[cfg(target_arch = "wasm32")]
        {
            let group = group_of(std::path::Path::new(EXPORT_NAME));
            if let Some(text) = self.exported_customizations(&group) {
                crate::sys::download_bytes(EXPORT_NAME, text.as_bytes());
            }
            Task::none()
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let filter = cui::save_filter();
            Task::perform(
                async move {
                    let handle = crate::sys::file_dialog()
                        .set_file_name(EXPORT_NAME)
                        .add_filter(filter.as_str(), &["cui"])
                        .save_file()
                        .await?;
                    Some(crate::sys::handle_path(&handle).display().to_string())
                },
                |path| match path {
                    Some(path) => Message::Cui(cui::Msg::ExportTo(path)),
                    None => Message::Noop,
                },
            )
        }
    }

    /// Write the user's own customizations to `path` (`.cui` when it has no
    /// ending).
    pub(in crate::app) fn export_customizations_to(&mut self, path: &str) {
        let mut path = std::path::PathBuf::from(path);
        if path.extension().is_none() {
            path.set_extension("cui");
        }
        let Some(text) = self.exported_customizations(&group_of(&path)) else {
            return;
        };
        let shown = path.display().to_string();
        match write_export(&path, &text) {
            Ok(()) => self
                .command_line
                .push_output(&crate::tr!("cui", "exported", path = shown)),
            Err(e) => self.push_export_error(&shown, &e.to_string()),
        }
    }

    fn push_export_error(&mut self, path: &str, e: &str) {
        self.command_line
            .push_error(crate::tf!("CUIEXPORT: cannot write \"{path}\": {e}").as_ref());
    }

    /// Write the keyboard shortcuts to `path` as "KEY COMMAND" lines.
    fn export_shortcut_text(&mut self, path: &str) {
        let bindings = &self.shortcut_editor.shortcut_bindings;
        let mut keys: Vec<(&String, &String)> = bindings.iter().collect();
        keys.sort();
        let text: String = keys.iter().map(|(k, v)| format!("{k} {v}\n")).collect();
        let count = keys.len();
        match write_export(std::path::Path::new(path), &text) {
            Ok(()) => self.command_line.push_output(
                crate::tf!("CUIEXPORT: wrote {count} shortcut(s) to \"{path}\".").as_ref(),
            ),
            Err(e) => self.push_export_error(path, &e.to_string()),
        }
    }
}

/// Write an export; a file already there stays whole when it fails.
fn write_export(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    #[cfg(not(target_arch = "wasm32"))]
    return crate::io::write_file_atomic(path, text.as_bytes());
    #[cfg(target_arch = "wasm32")]
    return std::fs::write(path, text);
}

/// CUIEXPORT [path]: the user's own customizations to a file. Without a
/// path it asks for one; a `.txt` gets the keyboard shortcuts as text.
fn start_cuiexport(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let path = path_after(command_text, "CUIEXPORT");
    if path.is_empty() {
        return Some(app.export_customizations());
    }
    if is_kind(&path, "txt") {
        app.export_shortcut_text(&path);
    } else {
        app.export_customizations_to(&path);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["CUIEXPORT"],
    start: start_cuiexport,
    internal: false,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CUIEXPORT ",
    start: start_cuiexport,
});

/// The files Import… opens: customization files, keyboard shortcuts as
/// text, and the panels files of an earlier version.
const IMPORT_TYPES: &[&str] = &["cui", "cuix", "xml", "txt", "csv", "json"];

/// A CUIIMPORT reader of shortcut text: the file's shortcuts (key, command),
/// or why it cannot be read.
type ShortcutsReader = fn(&str) -> Result<Vec<(String, String)>, String>;

/// Whether `path` is read as a customization, not as shortcut text.
fn is_customization(path: &str) -> bool {
    ["cui", "cuix", "xml", "json"]
        .iter()
        .any(|kind| is_kind(path, kind))
}

/// The keyboard shortcuts in a text file's bytes.
fn parse_shortcuts(bytes: Vec<u8>) -> Result<Vec<(String, String)>, String> {
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    Ok(crate::app::shortcuts::parse_shortcut_import(&text).0)
}

fn read_shortcuts_file(path: &str) -> Result<Vec<(String, String)>, String> {
    parse_shortcuts(std::fs::read(path).map_err(|e| e.to_string())?)
}

/// What the customization file `path`, holding `bytes`, has to import.
fn parse_customization(path: &str, bytes: Vec<u8>) -> Result<Box<Incoming>, String> {
    if is_kind(path, "json") {
        let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
        return cui::legacy_panels::incoming_from_str(&text).map(Box::new);
    }
    let mut file = super::toolbar::parse_cui(bytes)?;
    // LISP files beside it are not found from the file they come into.
    let folder = std::path::Path::new(path).parent();
    crate::app::update::with_found_paths(&mut file.lisp_files, folder);
    Ok(Box::new(Incoming::new(file)))
}

/// What the picked or named file at `path` brings, once read.
fn file_read(path: String, bytes: Result<Vec<u8>, String>) -> Message {
    if is_customization(&path) {
        let read = bytes.and_then(|bytes| parse_customization(&path, bytes));
        Message::Cui(cui::Msg::ImportRead(path, read))
    } else {
        let rows = bytes.and_then(parse_shortcuts);
        Message::ShortcutsPanel(ShortcutsPanelMsg::ShortcutsFileRead(path, rows))
    }
}

/// Import…: a file picked and read.
pub(in crate::app) fn pick_import() -> Task<Message> {
    let types: Vec<String> = IMPORT_TYPES
        .iter()
        .filter(|kind| **kind != "xml")
        .map(|kind| format!("*.{kind}"))
        .collect();
    let filter = crate::tr!("cui", "file-filter", types = types.join(", "));
    Task::perform(
        async move {
            let handle = crate::sys::file_dialog()
                .add_filter(filter.as_str(), IMPORT_TYPES)
                .pick_file()
                .await?;
            let path = crate::sys::handle_path(&handle).display().to_string();
            #[cfg(target_arch = "wasm32")]
            let bytes = Ok(handle.read().await);
            #[cfg(not(target_arch = "wasm32"))]
            let bytes = super::toolbar::read_bytes(&path);
            Some(file_read(path, bytes))
        },
        |read| read.unwrap_or(Message::Noop),
    )
}

impl OpenCADStudio {
    /// CUIIMPORT <path>: the file is read and parsed off the UI thread; what
    /// it holds is taken in when the read ends.
    fn import_file(&mut self, path: &str) -> Task<Message> {
        if !is_customization(path) {
            return self.import_shortcuts_file_with(path, read_shortcuts_file);
        }
        self.command_line.push_info(&format!("Reading {path}…"));
        let path = path.to_string();
        let worker_path = path.clone();
        crate::app::update::background_task(
            "CUIIMPORT",
            move || {
                super::toolbar::read_bytes(&worker_path)
                    .and_then(|bytes| parse_customization(&worker_path, bytes))
            },
            move |read| Message::Cui(cui::Msg::ImportRead(path, read)),
        )
    }

    /// Read a file of shortcuts as text with the reader given, so a test can
    /// give one that panics.
    fn import_shortcuts_file_with(&mut self, path: &str, reader: ShortcutsReader) -> Task<Message> {
        let path = path.to_string();
        let worker_path = path.clone();
        self.command_line.push_info(&format!("Reading {path}…"));
        crate::app::update::background_task(
            "CUIIMPORT",
            move || reader(&worker_path),
            move |rows| Message::ShortcutsPanel(ShortcutsPanelMsg::ShortcutsFileRead(path, rows)),
        )
    }

    /// Loads the shortcuts of a finished CUIIMPORT read. Shortcuts belong to
    /// the app, not to a drawing.
    pub(in crate::app) fn finish_shortcuts_import(
        &mut self,
        path: &str,
        rows: Result<Vec<(String, String)>, String>,
    ) {
        match rows {
            Ok(rows) => {
                let n = rows.len();
                let rows: std::collections::BTreeMap<String, String> = rows.into_iter().collect();
                // What the Customize window has not applied yet stays, but
                // for the keys loaded now.
                let (mut keys, aliases) = self.cui_page_edits();
                for key in rows.keys() {
                    keys.remove(&crate::ui::window::shortcuts::normalize_key(key));
                }
                self.take_in_keys(&rows);
                self.reload_cui_keys_and_aliases();
                self.show_page_edits(&keys, &aliases);
                self.command_line.push_output(
                    crate::tf!("CUIIMPORT: loaded {n} shortcut(s) from \"{path}\".").as_ref(),
                );
            }
            Err(e) => self.push_import_error(path, &e),
        }
    }

    fn push_import_error(&mut self, path: &str, e: &str) {
        self.command_line
            .push_error(crate::tf!("CUIIMPORT: cannot read \"{path}\": {e}").as_ref());
    }

    /// Show what the file at `path` holds in the Customize window, to pick
    /// from.
    pub(in crate::app) fn show_cui_import(
        &mut self,
        path: String,
        read: Result<Box<Incoming>, String>,
    ) {
        let incoming = match read {
            Ok(incoming) => *incoming,
            Err(error) => return self.push_import_error(&path, &error),
        };
        self.open_cui();
        let (aliases, keys) = (self.own_aliases(), self.own_setting_keys());
        let import = self.with_cui_draft(|app| {
            let mine = Mine {
                user: app.cui.user(),
                resolved: app.cui.resolved(),
                aliases: &aliases,
                keys: &keys,
            };
            ImportState::new(path, incoming, &mine, app.cui.partials())
        });
        if let Some(state) = self.cui_editor.as_mut() {
            state.dialog = Some(if import.entries.is_empty() {
                Dialog::Notice(
                    crate::tr!("cui", "import-title"),
                    crate::tr!("cui", "import-none"),
                )
            } else {
                Dialog::Import(Box::new(import))
            });
        }
    }

    /// Copy what is ticked in `import` into the Customize window's working
    /// copy: Apply puts it in effect, Cancel drops it.
    pub(in crate::app) fn run_cui_import(&mut self, import: &ImportState) {
        let file = &import.incoming;
        let (aliases, keys) = (self.own_aliases(), self.own_setting_keys());
        let summary = self.with_cui_draft(|app| {
            app.edit_cui(|user, resolved| {
                Ok(file.apply(user, resolved, &import.ticked, import.clash))
            })
        });
        let Some(state) = self.cui_editor.as_mut() else {
            return;
        };
        if import.ticked.contains(&Item::Shortcuts) {
            state
                .import_keys
                .extend(coming(&file.shared.keys, &keys, import.clash));
        }
        if import.ticked.contains(&Item::Aliases) {
            state
                .import_aliases
                .extend(coming(&file.shared.aliases, &aliases, import.clash));
        }
        let summary = summary.unwrap_or_default();
        if summary.lost_pictures > 0 {
            self.command_line.push_error(&crate::tr!(
                "cui",
                "import-lost-pictures",
                count = summary.lost_pictures
            ));
        }
        if summary.unknown_properties > 0 {
            self.command_line.push_output(&crate::tr!(
                "cui",
                "import-unknown-properties",
                count = summary.unknown_properties
            ));
        }
        self.command_line.push_output(&crate::tr!(
            "cui",
            "import-done",
            path = import.path.clone()
        ));
    }
}

/// CUIIMPORT [path]: what another file holds, to pick from in the Customize
/// window; a file of shortcuts as text is loaded at once. Without a path it
/// asks for a file.
fn start_cuiimport(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let path = path_after(command_text, "CUIIMPORT");
    Some(if path.is_empty() {
        pick_import()
    } else {
        app.import_file(&path)
    })
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["CUIIMPORT"],
    start: start_cuiimport,
    internal: false,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CUIIMPORT ",
    start: start_cuiimport,
});

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh OCS has nothing of the user's own to export; an alias added
    /// and a key taken out are, and they are all the file lists.
    #[test]
    fn only_the_users_own_customizations_are_exported() {
        let mut app = OpenCADStudio::new_for_test();
        app.cui.set_user(cui::CuiFile::default());
        assert_eq!(app.exported_customizations("mine"), None);

        app.command_aliases.insert("QQ".into(), "LINE".into());
        let key = app.shortcut_editor.shortcut_bindings.keys().min().cloned();
        let key = key.expect("OCS has shortcuts");
        app.shortcut_editor.shortcut_bindings.remove(&key);
        let text = app.exported_customizations("mine").expect("an export");
        let mut file = cui::xml::read(&text).expect("it reads");
        assert_eq!(file.group, "mine");
        let shared = share::unpack(&mut file).expect("an exported file");
        let only = |name: &str, command: &str| {
            std::collections::BTreeMap::from([(name.to_string(), command.to_string())])
        };
        assert_eq!(shared.aliases, only("QQ", "LINE"));
        assert_eq!(shared.keys, only(&key, ""));
    }

    fn new_app() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app
    }

    /// CUIIMPORT loads the shortcuts only when the read ends.
    #[test]
    fn the_shortcuts_load_when_the_read_ends() {
        let mut app = new_app();
        let path = std::env::temp_dir().join(format!("ocs-cuiimport-{}.txt", std::process::id()));
        std::fs::write(&path, "# shortcuts\nCTRL+ALT+K LINE\n").expect("write the shortcuts");
        let shown = path.display().to_string();
        let before = app.shortcut_editor.shortcut_bindings.len();
        let task = app.dispatch_command(&format!("CUIIMPORT {shown}"));
        assert_eq!(
            app.shortcut_editor.shortcut_bindings.len(),
            before,
            "nothing during the read"
        );
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(app.shortcut_editor.shortcut_bindings.len(), before + 1);
        assert!(app.command_line.history_plain_text().contains(&format!(
            "CUIIMPORT: loaded 1 shortcut(s) from \"{shown}\"."
        )));
        let _ = std::fs::remove_file(path);
    }

    /// A missing file gives the same error as before.
    #[test]
    fn a_missing_file_is_an_error() {
        let mut app = new_app();
        let task = app.dispatch_command("CUIIMPORT /no/such/shortcuts.txt");
        app.drive_headless_task(task).expect("the read task");
        assert!(app
            .command_line
            .last_error
            .as_deref()
            .is_some_and(|e| e.starts_with("CUIIMPORT: cannot read \"/no/such/shortcuts.txt\"")));
    }

    /// A reader that panics gives an error, and no shortcut changes.
    #[test]
    fn a_reader_panic_is_an_error() {
        let mut app = new_app();
        let before = app.shortcut_editor.shortcut_bindings.clone();
        let task = app.import_shortcuts_file_with("panics.txt", |_| panic!("a reader bug"));
        app.drive_headless_task(task).expect("the read task");
        assert_eq!(
            app.command_line.last_error.as_deref(),
            Some("CUIIMPORT failed: a reader bug")
        );
        assert_eq!(app.shortcut_editor.shortcut_bindings, before);
    }

    /// An import waits in the Customize window: Cancel leaves customization,
    /// keys and aliases as they were, Apply puts all three in effect.
    #[test]
    fn an_import_waits_for_apply() {
        use crate::ui::window::cui_editor::Msg;
        let _file = crate::app::update::customization_file_lock();
        let mut file = cui::CuiFile::default();
        file.toolbars.push(cui::Toolbar {
            alias: "TB_Theirs".into(),
            title: "Theirs".into(),
            ..cui::Toolbar::default()
        });
        let table = |name: &str| {
            std::collections::BTreeMap::from([(name.to_string(), "PLINE".to_string())])
        };
        let shared = share::Shared {
            aliases: table("QQP"),
            keys: table("CTRL+ALT+SHIFT+F11"),
            ..share::Shared::default()
        };
        let text = share::pack(&file, &shared, "theirs");
        let read = || parse_customization("theirs.cui", text.clone().into_bytes());
        let has = |app: &OpenCADStudio| {
            let keys = &app.shortcut_editor.shortcut_bindings;
            [
                app.cui.resolved().toolbar("TB_Theirs").is_some(),
                app.command_aliases.contains_key("QQP"),
                keys.contains_key("CTRL+ALT+SHIFT+F11"),
            ]
        };
        let mut app = new_app();
        for (last, there) in [(Msg::CloseAnswer(Some(false)), false), (Msg::Apply, true)] {
            app.show_cui_import("theirs.cui".into(), read());
            // The pages of the keys and aliases, read before the import.
            app.show_cui_keys();
            app.show_cui_aliases();
            let _ = app.update_cui_editor(Msg::DialogOk);
            assert!(app.cui_editor.as_ref().is_some_and(|s| s.dialog.is_none()));
            assert_eq!(has(&app), [false; 3], "it waits");
            assert!(app.cui_draft_changed());
            let _ = app.update_cui_editor(last);
            assert_eq!(has(&app), [there; 3]);
        }
        // OK keeps what the pages show: the imported ones too.
        let _ = app.update_cui_editor(Msg::Ok);
        assert_eq!(has(&app), [true; 3]);
        let _ = cui::store::save_user(&Default::default());
    }
}
