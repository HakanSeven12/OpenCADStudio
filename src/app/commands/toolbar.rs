//! Customization commands: CUILOAD and CUIUNLOAD load and unload partial
//! customization files.

use iced::Task;

use crate::app::OpenCADStudio;
use crate::ui::cui;
use crate::ui::message::Message;

/// The bytes of a customization file on disk, one too large refused unread.
pub(in crate::app) fn read_bytes(path: &str) -> Result<Vec<u8>, String> {
    let size = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if size > cui::store::MAX_PARTIAL_BYTES as u64 {
        return Err(cui::store::too_large());
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

/// A CUILOAD reader: the file's customization and the print of its bytes,
/// or why it cannot be read.
pub(in crate::app) fn read_partial(path: &str) -> Result<(cui::CuiFile, String), String> {
    parse_partial(read_bytes(path)?)
}

/// A customization file from its bytes: a file read from disk, or one
/// picked in the browser.
pub(in crate::app) fn parse_cui(bytes: Vec<u8>) -> Result<cui::CuiFile, String> {
    if bytes.len() > cui::store::MAX_PARTIAL_BYTES {
        return Err(cui::store::too_large());
    }
    if cui::cuix::is_cuix(&bytes) {
        return cui::cuix::read(&bytes).map_err(|e| e.to_string());
    }
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    cui::xml::read(&text).map_err(|e| e.to_string())
}

/// A partial customization file from its bytes: a file read from disk, or
/// one picked in the browser. It names its group.
fn parse_partial(bytes: Vec<u8>) -> Result<(cui::CuiFile, String), String> {
    let print = cui::merge::print_of(&bytes);
    let mut file = parse_cui(bytes)?;
    // An exported file brings the pictures its buttons show.
    if let Some(shared) = cui::share::unpack(&mut file) {
        cui::share::store_pictures(&mut file, &shared.pictures);
    }
    if file.group.trim().is_empty() {
        return Err(crate::tr!("cui", "no-group"));
    }
    Ok((file, print))
}

/// Where a partial file picked or typed as `path` is, to write it again:
/// the whole path. The browser gives none.
pub(in crate::app) fn origin_path(path: &str) -> Option<String> {
    if cfg!(target_arch = "wasm32") {
        return None;
    }
    let whole = std::path::absolute(path).ok()?;
    Some(whole.display().to_string())
}

impl OpenCADStudio {
    /// List the loaded partial groups on the command line.
    fn list_partial_groups(&mut self) {
        let groups: Vec<String> = self
            .cui
            .partials()
            .iter()
            .map(|partial| partial.group.clone())
            .collect();
        if groups.is_empty() {
            self.command_line
                .push_output(&crate::tr!("cui", "no-groups"));
        } else {
            self.command_line
                .push_output(&crate::tr!("cui", "groups", groups = groups.join(", ")));
        }
    }

    /// Say which workspaces a loaded file brought: those of `now` that it
    /// did not have before (`had`).
    pub(in crate::app) fn tell_added_workspaces(&mut self, mut now: Vec<String>, had: &[String]) {
        now.retain(|name| !had.contains(name));
        if !now.is_empty() {
            self.command_line.push_output(&crate::tr!(
                "cui",
                "loaded-workspaces",
                names = now.join(", ")
            ));
        }
    }

    /// Load a partial file read by CUILOAD, keep a copy, and say so.
    pub(in crate::app) fn finish_partial_load(
        &mut self,
        path: &str,
        file: Result<(cui::CuiFile, String), String>,
    ) {
        match file {
            Ok((file, print)) => {
                let group = file.group.clone();
                self.keep_unsaved_partial(&group);
                let had = self.cui.workspaces_of(&group);
                self.cui.load_partial(file);
                self.cui.set_origin(&group, origin_path(path), print);
                self.cui_changed();
                self.save_cui_partials();
                self.command_line.push_output(&crate::tr!(
                    "cui",
                    "loaded",
                    group = group.clone(),
                    path = path.to_string()
                ));
                let added = self.cui.workspaces_of(&group);
                self.tell_added_workspaces(added, &had);
            }
            Err(error) => self.command_line.push_error(&crate::tr!(
                "cui",
                "load-failed",
                path = path.to_string(),
                error = error
            )),
        }
    }
}

/// CUILOAD [path]: load a partial customization file. Without a path it
/// lists the loaded groups and asks for a file.
fn start_cuiload(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let path = command_text
        .get("CUILOAD".len()..)
        .unwrap_or_default()
        .trim()
        .trim_matches('"')
        .to_string();
    if path.is_empty() {
        app.list_partial_groups();
        // Desktop reads the picked path; the browser has only the file's
        // bytes.
        let filter = crate::ui::cui::open_filter();
        return Some(Task::perform(
            async move {
                let handle = crate::sys::file_dialog()
                    .add_filter(filter.as_str(), crate::ui::cui::READ_TYPES)
                    .pick_file()
                    .await?;
                let path = crate::sys::handle_path(&handle).display().to_string();
                #[cfg(target_arch = "wasm32")]
                let file = parse_partial(handle.read().await);
                #[cfg(not(target_arch = "wasm32"))]
                let file = read_partial(&path);
                Some((path, file))
            },
            |picked| match picked {
                Some((path, file)) => Message::Cui(cui::Msg::Loaded(path, Box::new(file))),
                None => Message::Noop,
            },
        ));
    }
    let worker_path = path.clone();
    Some(crate::app::update::background_task(
        "CUILOAD",
        move || read_partial(&worker_path),
        move |file| Message::Cui(cui::Msg::Loaded(path, Box::new(file))),
    ))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["CUILOAD"],
    start: start_cuiload,
    internal: false,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CUILOAD ",
    start: start_cuiload,
});

/// CUIUNLOAD <group>: unload a partial customization file. Without a group
/// it lists the loaded ones.
fn start_cuiunload(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let group = command_text
        .get("CUIUNLOAD".len()..)
        .unwrap_or_default()
        .trim()
        .trim_matches('"')
        .to_string();
    if group.is_empty() {
        app.list_partial_groups();
        app.command_line
            .push_info(&crate::tr!("cui", "unload-usage"));
        return Some(Task::none());
    }
    app.keep_unsaved_partial(&group);
    if app.cui.unload_partial(&group) {
        app.cui_changed();
        app.save_cui_partials();
        app.command_line
            .push_output(&crate::tr!("cui", "unloaded", group = group));
    } else {
        app.command_line
            .push_error(&crate::tr!("cui", "not-loaded", group = group));
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["CUIUNLOAD"],
    start: start_cuiunload,
    internal: false,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "CUIUNLOAD ",
    start: start_cuiunload,
});

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;

    fn partial_file(group: &str) -> std::path::PathBuf {
        let path =
            std::env::temp_dir().join(format!("ocs-cuiload-{group}-{}.cui", std::process::id()));
        std::fs::write(
            &path,
            format!(
                "<CustSection><MenuGroup Name=\"{group}\"><MenuRoot><ToolbarRoot>\
                 <Toolbar UID=\"Blocks\"><Alias>Blocks</Alias><Name>Blocks</Name>\
                 <ToolbarButton><MenuItem><MacroRef MenuMacroID=\"line\"/></MenuItem></ToolbarButton>\
                 </Toolbar></ToolbarRoot></MenuRoot></MenuGroup></CustSection>"
            ),
        )
        .expect("write the partial file");
        path
    }

    /// CUILOAD reads off the UI thread, adds the group's toolbars and keeps
    /// it; CUIUNLOAD takes it away again.
    #[test]
    fn cuiload_and_cuiunload_add_and_remove_a_group() {
        let _file = crate::app::update::customization_file_lock();
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let path = partial_file("ETEST");
        let shown = path.display().to_string();
        let task = app.dispatch_command(&format!("CUILOAD {shown}"));
        assert!(app.cui.resolved().toolbar("ETEST:Blocks").is_none());
        app.drive_headless_task(task).expect("the read task");
        assert!(
            app.cui.resolved().toolbar("ETEST:Blocks").is_some(),
            "{}",
            app.command_line.history_plain_text()
        );
        assert!(crate::ui::cui::store::load()
            .cui
            .partials()
            .iter()
            .any(|p| p.group == "ETEST"));
        // Where it came from is kept with it.
        let kept = crate::ui::cui::store::load().cui;
        assert_eq!(kept.origins()["etest"].path.as_deref(), Some(&*shown));
        assert!(!kept.unsaved("ETEST"));

        let _ = app.dispatch_command("CUIUNLOAD ETEST");
        assert!(app.cui.resolved().toolbar("ETEST:Blocks").is_none());
        let _ = app.dispatch_command("CUIUNLOAD ETEST");
        assert!(app.command_line.history_plain_text().contains("ETEST"));
        let _ = std::fs::remove_file(path);
    }

    /// CUILOAD takes a `.cuix` too. Its keys that are free work; the ones
    /// OCS has, in its customization file (Ctrl+C) or built in (Ctrl+R),
    /// keep doing what they did.
    #[test]
    fn cuiload_reads_a_cuix_and_leaves_keys_in_use_alone() {
        use std::io::Write as _;
        let _file = crate::app::update::customization_file_lock();
        let key = |key: &str, id: &str| {
            format!(
                "<MenuAccelerator><Accelerator><KeyCombo accKeys=\"CTRL\" AccelChar=\"{key}\"/>\
                 <MenuItem><MacroRef MenuMacroID=\"{id}\"/></MenuItem></Accelerator></MenuAccelerator>"
            )
        };
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for (name, text) in [
            (
                "MenuGroup.cui",
                "<MenuGroup Name=\"XTEST\"><MacroGroup Name=\"Go\"><MenuMacro UID=\"go\"><Macro>\
                 <Name>Go</Name><Command>^C^C_circle</Command></Macro></MenuMacro>\
                 <MenuMacro UID=\"seek\"><Macro><Name>Seek</Name><Command>^C^C_find</Command></Macro>\
                 </MenuMacro></MacroGroup></MenuGroup>"
                    .to_string(),
            ),
            (
                "AcceleratorRoot.cui",
                format!(
                    "<AcceleratorRoot>{}{}{}{}</AcceleratorRoot>",
                    key("C", "go"),
                    key("R", "go"),
                    key("J", "go"),
                    key("F", "seek")
                ),
            ),
        ] {
            zip.start_file(name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(text.as_bytes()).unwrap();
        }
        let path = std::env::temp_dir().join(format!("ocs-cuiload-{}.cuix", std::process::id()));
        std::fs::write(&path, zip.finish().unwrap().into_inner()).unwrap();

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        // Built in with Cmd on macOS: there the settings have them.
        for (key, action) in [("CTRL+R", "NEXTVIEWPORT"), ("CTRL+F", "FIND")] {
            app.shortcut_editor.shortcut_bindings.insert(key.into(), action.into());
        }
        app.cui_changed();
        let bound = |app: &OpenCADStudio, key: &str| {
            app.shortcut_editor.shortcut_bindings.get(key).cloned()
        };
        let before = [bound(&app, "CTRL+C"), bound(&app, "CTRL+R")];
        assert!(before.iter().all(Option::is_some), "{before:?}");
        assert_eq!(bound(&app, "CTRL+J"), None);
        let task = app.dispatch_command(&format!("CUILOAD {}", path.display()));
        app.drive_headless_task(task).expect("the read task");
        assert!(app.cui.partials().iter().any(|p| p.group == "XTEST"));
        assert_eq!([bound(&app, "CTRL+C"), bound(&app, "CTRL+R")], before);
        assert_eq!(bound(&app, "CTRL+J").as_deref(), Some("CIRCLE"));
        // A key the file gives the command it already ran (Ctrl+F) stays
        // the settings' own: it is there after the file goes.
        let _ = app.dispatch_command("CUIUNLOAD XTEST");
        assert_eq!(bound(&app, "CTRL+J"), None);
        assert_eq!(bound(&app, "CTRL+F").as_deref(), Some("FIND"));
        assert!(app.current_config().shortcuts.bindings.contains_key("CTRL+F"));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn a_broken_partial_file_is_reported() {
        let _file = crate::app::update::customization_file_lock();
        let path = std::env::temp_dir().join(format!("ocs-cuiload-bad-{}.cui", std::process::id()));
        std::fs::write(&path, "<CustSection>\n<MenuGroup Name=\"X\">").unwrap();
        let err = super::read_partial(&path.display().to_string()).expect_err("broken");
        assert!(err.contains("line"), "{err}");
        let _ = std::fs::remove_file(path);
    }
}

/// What TOOLBAR does with the toolbars it names.
#[derive(Clone, Copy, Debug, PartialEq)]
enum ToolbarAction {
    Show,
    Hide,
    Dock(crate::ui::toolbars::Side),
    Float,
    /// A bare name: show it when hidden, hide it when shown.
    Toggle,
}

/// `<name|All> [Show|Hide|Left|Right|Top|Bottom|Float]`: the name and what
/// to do. A name may have spaces, and may be quoted.
fn parse_toolbar_args(rest: &str) -> (String, ToolbarAction) {
    use crate::ui::toolbars::Side;
    let words: Vec<&str> = rest.split_whitespace().collect();
    let action = words.last().and_then(|word| {
        let word = word.to_ascii_uppercase();
        let action = match word.as_str() {
            "SHOW" | "S" => ToolbarAction::Show,
            "HIDE" | "H" => ToolbarAction::Hide,
            "LEFT" | "L" => ToolbarAction::Dock(Side::Left),
            "RIGHT" | "R" => ToolbarAction::Dock(Side::Right),
            "TOP" | "T" => ToolbarAction::Dock(Side::Top),
            "BOTTOM" | "B" => ToolbarAction::Dock(Side::Bottom),
            "FLOAT" | "F" => ToolbarAction::Float,
            _ => return None,
        };
        (words.len() > 1).then_some(action)
    });
    let name_words = if action.is_some() {
        &words[..words.len() - 1]
    } else {
        &words[..]
    };
    let name = name_words.join(" ").trim_matches('"').to_string();
    (name, action.unwrap_or(ToolbarAction::Toggle))
}

impl OpenCADStudio {
    /// The aliases TOOLBAR's `name` stands for: every listed toolbar for
    /// `All`, else the one whose alias or title (as shown or as shipped)
    /// matches.
    fn toolbars_named(&self, name: &str) -> Vec<String> {
        let cui = self.cui.resolved();
        if name.eq_ignore_ascii_case("all") {
            return cui
                .toolbars
                .iter()
                .map(|toolbar| toolbar.alias.clone())
                .collect();
        }
        cui.toolbars
            .iter()
            .find(|toolbar| {
                toolbar.alias.eq_ignore_ascii_case(name)
                    || toolbar.title.eq_ignore_ascii_case(name)
                    || crate::ui::toolbars::button::title(&toolbar.title).eq_ignore_ascii_case(name)
            })
            .map(|toolbar| vec![toolbar.alias.clone()])
            .unwrap_or_default()
    }

    /// TOOLBAR alone: every toolbar, a dot before the shown ones.
    fn list_toolbars(&mut self) {
        let layout = self.toolbar_layout();
        let lines: Vec<String> = self
            .cui
            .resolved()
            .toolbars
            .iter()
            .map(|toolbar| {
                format!(
                    "{}{}",
                    if layout.is_shown(&toolbar.alias) {
                        "● "
                    } else {
                        ""
                    },
                    crate::ui::toolbars::button::title(&toolbar.title)
                )
            })
            .collect();
        self.command_line
            .push_output(&crate::tr!("toolbar", "list"));
        // One entry: the history keeps fewer than there are toolbars.
        self.command_line.push_output(&lines.join(", "));
    }
}

/// TOOLBAR / -TOOLBAR: list the toolbars, or show, hide, dock or float one
/// (or All).
fn start_toolbar(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let rest = command_text
        .trim_start_matches('-')
        .get("TOOLBAR".len()..)
        .unwrap_or_default()
        .trim();
    if rest.is_empty() {
        app.list_toolbars();
        return Some(Task::none());
    }
    let (name, action) = parse_toolbar_args(rest);
    let aliases = app.toolbars_named(&name);
    if aliases.is_empty() {
        app.command_line
            .push_error(&crate::tr!("toolbar", "not-found", name = name.clone()));
        if name.contains('/') {
            app.command_line
                .push_info(&crate::tr!("toolbar", "panel-hint"));
        }
        return Some(Task::none());
    }
    for alias in aliases {
        match action {
            ToolbarAction::Show => app.show_toolbar(&alias, None),
            ToolbarAction::Hide => {
                app.hide_toolbar(&alias);
            }
            ToolbarAction::Dock(side) => {
                let placement = app.dock_at_end(side);
                app.show_toolbar(&alias, Some(placement));
            }
            ToolbarAction::Float => {
                let placement = match app.toolbar_layout().placement(&alias) {
                    Some(placement @ crate::ui::toolbars::Placement::Floating { .. }) => placement,
                    _ => {
                        let (x, y) = app
                            .cui
                            .resolved()
                            .toolbar(&alias)
                            .map_or((0.0, 0.0), |toolbar| (toolbar.x, toolbar.y));
                        crate::app::update::float_at(x, y)
                    }
                };
                app.show_toolbar(&alias, Some(placement));
            }
            ToolbarAction::Toggle => {
                if !app.hide_toolbar(&alias) {
                    app.show_toolbar(&alias, None);
                }
            }
        }
    }
    app.save_config();
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["TOOLBAR", "-TOOLBAR"],
    start: start_toolbar,
    internal: false,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "TOOLBAR ",
    start: start_toolbar,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-TOOLBAR ",
    start: start_toolbar,
});

#[cfg(test)]
mod toolbar_tests {
    use super::{parse_toolbar_args, ToolbarAction};
    use crate::app::OpenCADStudio;
    use crate::ui::toolbars::{Placement, Side};

    #[test]
    fn toolbar_arguments_parse() {
        let cases = [
            ("Draw", "Draw", ToolbarAction::Toggle),
            (
                "Draw Order Bottom",
                "Draw Order",
                ToolbarAction::Dock(Side::Bottom),
            ),
            ("\"Object Snap\" float", "Object Snap", ToolbarAction::Float),
            ("All Hide", "All", ToolbarAction::Hide),
            ("Dimension s", "Dimension", ToolbarAction::Show),
            ("Left", "Left", ToolbarAction::Toggle),
            ("zoom T", "zoom", ToolbarAction::Dock(Side::Top)),
            ("ucs r", "ucs", ToolbarAction::Dock(Side::Right)),
            ("UCS L", "UCS", ToolbarAction::Dock(Side::Left)),
        ];
        for (text, name, action) in cases {
            assert_eq!(
                parse_toolbar_args(text),
                (name.to_string(), action),
                "{text}"
            );
        }
    }

    #[test]
    fn toolbar_docks_shows_hides_and_lists() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.dispatch_command("TOOLBAR Dimension Bottom");
        assert!(matches!(
            app.toolbar_layout().placement("TB_Dimension"),
            Some(Placement::Docked {
                side: Side::Bottom,
                ..
            })
        ));
        let _ = app.dispatch_command("-TOOLBAR dimension float");
        assert!(matches!(
            app.toolbar_layout().placement("TB_Dimension"),
            Some(Placement::Floating { .. })
        ));
        let _ = app.dispatch_command("TOOLBAR Dimension");
        assert!(!app.toolbar_layout().is_shown("TB_Dimension"));
        let _ = app.dispatch_command("TOOLBAR All Show");
        let layout = app.toolbar_layout();
        assert!(layout.is_shown("TB_Modeling") && layout.is_shown("TB_Draw"));
        assert!(
            layout.is_shown("TB_FlyCircle"),
            "a flyout's toolbar is a toolbar like any other"
        );
        let _ = app.dispatch_command("-TOOLBAR All Hide");
        assert!(app.toolbar_layout().shown.is_empty());
        let _ = app.dispatch_command("TOOLBAR");
        let _ = app.dispatch_command("TOOLBAR draw/Modify");
        let history = app.command_line.history_plain_text();
        assert!(history.contains("Object Snap"), "{history}");
        assert!(history.contains("draw/Modify"), "{history}");
    }
}
