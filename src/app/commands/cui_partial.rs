//! A loaded partial customization file saved to the file it came from, or
//! to another; and the question before its unsaved changes are lost.

use iced::Task;

use super::toolbar::{origin_path, parse_cui, read_bytes, read_partial};
use crate::app::OpenCADStudio;
use crate::ui::cui::partial_move::What;
use crate::ui::cui::{self, share};
use crate::ui::message::Message;
use crate::ui::window::cui_editor::{Dialog, LoadedFile, Msg, Then, TitleFor, TreeTarget};

/// A message to the Customize window.
fn window(msg: Msg) -> Message {
    Message::Cui(cui::Msg::Editor(Box::new(msg)))
}

/// The file name Save as… starts with: the one it came from, as a `.cui`.
fn save_name(path: Option<&str>, group: &str) -> String {
    let stem = path
        .and_then(|path| std::path::Path::new(path).file_stem())
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| {
            group
                .chars()
                .map(|c| {
                    if c.is_alphanumeric() || " -_".contains(c) {
                        c
                    } else {
                        '_'
                    }
                })
                .collect()
        });
    format!("{stem}.cui")
}

/// Whether OCS can write the file at `path` back: a `.cui`, not one packed
/// as a `.cuix`.
fn writable_kind(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("cui"))
}

impl OpenCADStudio {
    /// Save partial file: to the file it came from, asking first when that
    /// changed meanwhile, or to a place that is asked for when it is not
    /// known or cannot be written. `then` follows once it is saved.
    pub(in crate::app) fn save_partial_file(&mut self, group: &str, then: Then) -> Task<Message> {
        if !self.ready_partial(group) {
            return Task::none();
        }
        let origin = self.cui.origins().get(&group.to_ascii_lowercase());
        let known = origin.and_then(|origin| {
            let path = origin.path.clone().filter(|path| writable_kind(path))?;
            Some((path, origin.file.clone()))
        });
        let Some((path, print)) = known else {
            return self.save_partial_as(group, then);
        };
        // Gone from its place, it is written there again.
        let changed = std::fs::read(&path).is_ok_and(|bytes| cui::merge::print_of(&bytes) != print);
        if changed {
            self.ask_in_customize(Dialog::PartialChanged(group.to_string(), path, then));
            return Task::none();
        }
        self.write_partial_file(group, &path, then)
    }

    /// Save partial file as…: to a file they pick (the browser downloads
    /// it).
    pub(in crate::app) fn save_partial_as(&mut self, group: &str, then: Then) -> Task<Message> {
        if !self.ready_partial(group) {
            return Task::none();
        }
        let origin = self.cui.origins().get(&group.to_ascii_lowercase());
        let path = origin.and_then(|origin| origin.path.clone());
        let name = save_name(path.as_deref(), group);
        #[cfg(target_arch = "wasm32")]
        {
            self.write_partial_file(group, &name, then)
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let filter = cui::save_filter();
            let group = group.to_string();
            Task::perform(
                async move {
                    let mut dialog = crate::sys::file_dialog()
                        .set_file_name(name)
                        .add_filter(filter.as_str(), &["cui"]);
                    let folder = path
                        .as_deref()
                        .and_then(|p| std::path::Path::new(p).parent());
                    if let Some(folder) = folder {
                        dialog = dialog.set_directory(folder);
                    }
                    let handle = dialog.save_file().await?;
                    let mut path = crate::sys::handle_path(&handle);
                    if path.extension().is_none() {
                        path.set_extension("cui");
                    }
                    Some(path.display().to_string())
                },
                move |path| match path {
                    Some(path) => window(Msg::SavePartialTo(group, path, then)),
                    None => Message::Noop,
                },
            )
        }
    }

    /// Save partial file as… to `path`: with LISP files elsewhere, it asks
    /// first whether they go along.
    pub(in crate::app) fn save_partial_to(
        &mut self,
        group: &str,
        path: &str,
        then: Then,
    ) -> Task<Message> {
        let files = self.lisp_to_copy(group, path);
        if files.is_empty() || self.cui_editor.is_none() {
            return self.write_partial_file(group, path, then);
        }
        let ask = Dialog::CopyLisp(group.to_string(), path.to_string(), then, files);
        self.ask_in_customize(ask);
        Task::none()
    }

    /// Write the partial file of `group` to `path`; it is where Save goes
    /// from now on. Not written, a place is asked for when it was the file's
    /// own.
    pub(in crate::app) fn write_partial_file(
        &mut self,
        group: &str,
        path: &str,
        then: Then,
    ) -> Task<Message> {
        // Edits made while the place was asked for go along too.
        if !self.ready_partial(group) {
            return Task::none();
        }
        let Some(text) = self.partial_text(group) else {
            return Task::none();
        };
        #[cfg(target_arch = "wasm32")]
        let written: Result<(), String> = {
            crate::sys::download_bytes(path, text.as_bytes());
            Ok(())
        };
        #[cfg(not(target_arch = "wasm32"))]
        let written = crate::io::write_file_atomic(std::path::Path::new(path), text.as_bytes())
            .map_err(|e| e.to_string());
        if let Err(error) = written {
            self.partial_unwritten(group, path, error);
            let origin = self.cui.origins().get(&group.to_ascii_lowercase());
            let own = origin.is_some_and(|origin| origin.path.as_deref() == Some(path));
            return if own {
                self.save_partial_as(group, then)
            } else {
                Task::none()
            };
        }
        let print = cui::merge::print_of(text.as_bytes());
        self.cui.set_origin(group, origin_path(path), print);
        self.check_cui_lisp_again();
        self.save_cui_partials();
        self.show_applied_cui();
        self.command_line.push_output(&crate::tr!(
            "cui",
            "partial-saved",
            group = group.to_string(),
            path = path.to_string()
        ));
        self.after_partial(group, then)
    }

    /// The partial file of `group` was not written to `path`: said on the
    /// command line and in the Customize window.
    pub(in crate::app) fn partial_unwritten(&mut self, group: &str, path: &str, error: String) {
        let line = crate::tr!(
            "cui",
            "partial-save-failed",
            group = group.to_string(),
            path = path.to_string(),
            error = error
        );
        self.command_line.push_error(&line);
        if let Some(state) = self.cui_editor.as_mut() {
            state.error = Some(line);
        }
    }

    /// Revert to saved file: read the file the partial file of `group` came
    /// from again (see [`Self::finish_partial_revert`]).
    pub(in crate::app) fn revert_partial_file(&mut self, group: &str) -> Task<Message> {
        let draft = self.cui_editor.as_ref().and_then(|s| s.draft.as_ref());
        let origin = draft.and_then(|d| d.cui.origins().get(&group.to_ascii_lowercase()));
        let Some(path) = origin.and_then(|origin| origin.path.clone()) else {
            return Task::none();
        };
        let group = group.to_string();
        let from = path.clone();
        crate::app::update::background_task(
            "CUI",
            move || {
                read_partial(&from).map(|(file, print)| {
                    let path = from;
                    Box::new(LoadedFile { path, file, print })
                })
            },
            move |read| window(Msg::PartialReread(group, path, read)),
        )
    }

    /// The file of `group` as it was `read` from `path`, in place of the
    /// window's working copy of it: Apply puts it in effect, Cancel takes
    /// it back. Not when it cannot be read or holds another group by now
    /// (the window says why).
    pub(in crate::app) fn finish_partial_revert(
        &mut self,
        group: &str,
        path: &str,
        read: Result<Box<LoadedFile>, String>,
    ) {
        let draft = self.cui_editor.as_ref().and_then(|s| s.draft.as_ref());
        // Unloaded while it was read.
        if draft.is_none_or(|draft| draft.cui.partial(group).is_none()) {
            return;
        }
        let error = match read {
            Ok(read) if read.file.group.eq_ignore_ascii_case(group) => {
                self.load_in_window(*read);
                return;
            }
            Ok(read) => format!("{} ≠ {group}", read.file.group),
            Err(error) => error,
        };
        let line = crate::tr!(
            "cui",
            "partial-revert-failed",
            group = group.to_string(),
            path = path.to_string(),
            error = error
        );
        self.command_line.push_error(&line);
        if let Some(state) = self.cui_editor.as_mut() {
            state.error = Some(line);
        }
    }

    /// The open changes of the Customize window in effect, and what an
    /// earlier version kept of `group` in the user's file in the partial
    /// file: as it is to be saved. Not when the changes cannot be applied
    /// (the window says why).
    pub(in crate::app) fn ready_partial(&mut self, group: &str) -> bool {
        if !self.apply_open_customize() {
            return false;
        }
        let mut user = self.cui.user().clone();
        let mut partials = self.cui.partials().to_vec();
        cui::partial::settle_older(
            self.cui.main(),
            self.cui.resolved(),
            &mut user,
            &mut partials,
            group,
        );
        if &user != self.cui.user() {
            self.cui.set_edited(user, partials);
            self.cui_changed();
            self.save_cui_user();
            self.save_cui_partials();
            self.show_applied_cui();
        }
        true
    }

    /// The text of the partial file of `group`: with the pictures its
    /// buttons show, and what the file it came from held of OCS's beside the
    /// customization. `None` (said on the command line) when it is too much.
    fn partial_text(&mut self, group: &str) -> Option<String> {
        let partial = self.cui.partial(group)?;
        let (pictures, gone) = share::read_pictures(partial);
        let origin = self.cui.origins().get(&group.to_ascii_lowercase());
        let before = origin
            .and_then(|origin| origin.path.as_deref())
            .filter(|path| writable_kind(path))
            .and_then(|path| parse_cui(read_bytes(path).ok()?).ok())
            .and_then(|mut file| share::unpack(&mut file));
        let shared = share::Shared {
            pictures,
            ..before.unwrap_or_default()
        };
        let text = if shared == share::Shared::default() {
            cui::xml::write(partial)
        } else {
            share::pack(partial, &shared, &partial.group)
        };
        for name in gone {
            self.command_line
                .push_error(&crate::tr!("cui", "export-missing-picture", name = name));
        }
        if text.len() > cui::store::MAX_PARTIAL_BYTES {
            self.command_line.push_error(&cui::store::too_large());
            return None;
        }
        Some(text)
    }

    /// The answer to the question about a partial file in the Customize
    /// window (see [`Msg::PartialAnswer`]).
    pub(in crate::app) fn answer_partial(&mut self, answer: Option<bool>) -> Task<Message> {
        let state = self.cui_editor.as_mut();
        let dialog = state.and_then(|state| state.dialog.take());
        match (dialog, answer) {
            (Some(Dialog::PartialChanged(group, path, then)), Some(true)) => {
                self.write_partial_file(&group, &path, then)
            }
            (Some(Dialog::PartialChanged(group, _, then)), Some(false)) => {
                self.save_partial_as(&group, then)
            }
            (Some(Dialog::UnsavedPartial(group, then)), Some(true)) => {
                self.save_partial_file(&group, then)
            }
            (Some(Dialog::UnsavedPartial(group, then)), Some(false)) => {
                self.after_partial(&group, then)
            }
            (Some(Dialog::CopyLisp(group, path, then, files)), Some(copy)) => {
                self.save_with_lisp(group, path, then, &files, copy)
            }
            _ => Task::none(),
        }
    }

    /// What was to follow a partial file's save, or its changes given up.
    fn after_partial(&mut self, group: &str, then: Then) -> Task<Message> {
        match then {
            Then::Stay => {}
            Then::Unload(rest) => {
                self.unload_from_window(group);
                self.unload_partials(rest);
            }
            Then::Load(file) => self.load_in_window(*file),
        }
        Task::none()
    }

    /// Unload the partial files of `groups` in the Customize window's
    /// working copy, one by one: at one with unsaved changes it asks, and
    /// the rest follow the answer.
    pub(in crate::app) fn unload_partials(&mut self, groups: Vec<String>) {
        let mut groups = groups.into_iter();
        while let Some(group) = groups.next() {
            if self.unsaved_in_window(&group) {
                let rest = Then::Unload(groups.collect());
                self.ask_in_customize(Dialog::UnsavedPartial(group, rest));
                return;
            }
            self.unload_from_window(&group);
        }
    }

    /// Whether the Customize window's working copy has changes of `group`
    /// that are not in its file.
    fn unsaved_in_window(&self, group: &str) -> bool {
        self.cui_editor
            .as_ref()
            .and_then(|state| state.draft.as_ref())
            .is_some_and(|draft| draft.cui.unsaved(group))
    }

    fn unload_from_window(&mut self, group: &str) {
        let draft = self
            .cui_editor
            .as_mut()
            .and_then(|state| state.draft.as_mut());
        if draft.is_some_and(|draft| draft.cui.unload_partial(group)) {
            self.command_line.push_output(&crate::tr!(
                "cui",
                "unloaded",
                group = group.to_string()
            ));
        }
    }

    /// A partial file read while the Customize window is open: in its
    /// working copy (Apply puts it in effect), asking first when it takes
    /// the place of one with unsaved changes. Whether it is in.
    pub(in crate::app) fn take_in_partial(&mut self, file: LoadedFile) -> bool {
        if self.unsaved_in_window(&file.file.group) {
            let group = file.file.group.clone();
            let then = Then::Load(Box::new(file));
            self.ask_in_customize(Dialog::UnsavedPartial(group, then));
            return false;
        }
        self.load_in_window(file);
        true
    }

    /// Move or copy to partial file, picked: a workspace asks for the name
    /// of its copy first, and says what goes along.
    pub(in crate::app) fn start_partial_move(&mut self, what: &What, group: &str) {
        let What::Workspace { name, title } = what else {
            self.put_in_partial(what, group);
            return;
        };
        if !title.is_empty() {
            self.put_in_partial(what, group);
            return;
        }
        // Tried on copies of the files: what would go along.
        let resolved = self.cui.resolved();
        let mut user = self.cui.user().clone();
        let mut partials = self.cui.partials().to_vec();
        let title = cui::edit::unique(&format!("{name} {group}"), |title| {
            resolved.workspace(title).is_some()
        });
        let copy = What::Workspace {
            name: name.clone(),
            title: title.clone(),
        };
        let files = cui::edit_toolbox::Files {
            user: &mut user,
            partials: &mut partials,
        };
        let along = cui::partial_move::take(files, cui::main_cui(), resolved, &copy, group)
            .map(|taken| taken.along)
            .unwrap_or_default();
        if let Some(state) = self.cui_editor.as_mut() {
            let kind = TitleFor::WorkspaceCopy {
                from: name.clone(),
                group: group.to_string(),
                along,
            };
            state.dialog = Some(Dialog::Title(kind, title));
        }
    }

    /// Put `what` in the partial file of `group` (an edit of the Customize
    /// window): shown and picked there. A toolbar that moved stays where it
    /// is on the screen.
    pub(in crate::app) fn put_in_partial(&mut self, what: &What, group: &str) -> bool {
        let main = cui::main_cui();
        let taken = self.edit_toolboxes(|files, resolved| {
            cui::partial_move::take(files, main, resolved, what, group)
        });
        let Some(taken) = taken else {
            return false;
        };
        for layout in self.prefs.toolbar_layouts.values_mut() {
            let shown = layout.shown.iter_mut().map(|(alias, _)| alias);
            for alias in shown.chain(&mut layout.z) {
                let new = taken
                    .toolbars
                    .iter()
                    .find(|(old, _)| old.eq_ignore_ascii_case(alias));
                if let Some((_, new)) = new {
                    alias.clone_from(new);
                }
            }
        }
        // From the right column's list: picked there, the page stays.
        if let (
            What::Toolbar(from) | What::Menu(from) | What::Tab(from) | What::Panel(from),
            Some(state),
        ) = (what, self.cui_editor.as_mut())
        {
            let listed = state.item_pick.as_ref();
            if listed.is_some_and(|id| id.eq_ignore_ascii_case(from)) {
                state.item_pick = Some(taken.alias);
                return true;
            }
        }
        let row = match what {
            What::Command(_) | What::Toolbox(_) => {
                self.show_in_command_list(what, taken.alias);
                return true;
            }
            What::Toolbar(_) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.open.insert(taken.alias.clone());
                }
                TreeTarget::Toolbar(taken.alias)
            }
            What::Menu(_) | What::ShortcutMenu(_) => TreeTarget::Menu((taken.alias, Vec::new())),
            What::Tab(_) => TreeTarget::RibbonTab(taken.alias),
            What::Panel(_) => TreeTarget::RibbonPanel(taken.alias),
            What::DoubleClick(_) => TreeTarget::DoubleClick(taken.alias),
            What::MouseButton(_, button) => TreeTarget::MouseButton(taken.alias, *button),
            What::Workspace { .. } => {
                let list = self.cui.resolved().switch_list();
                let at = list.iter().position(|entry| entry.name == taken.alias);
                if let Some(state) = self.cui_editor.as_mut() {
                    state.ws_pick = at.map(TreeTarget::WsEntry).or(state.ws_pick.take());
                }
                return true;
            }
        };
        let _ = self.cui_reveal(row);
        true
    }

    /// Command or toolbox `name`, just put in a partial file, picked in the
    /// Command List with what it is in unfolded.
    fn show_in_command_list(&mut self, what: &What, name: String) {
        use crate::ui::window::cui_editor::tools;
        let command = self.cui.resolved().command(&name);
        let toolbox = match what {
            What::Command(_) => command.map(|c| c.group.clone()).unwrap_or_default(),
            _ => name.clone(),
        };
        let groups = self.cui.partials().iter().map(|p| p.group.clone());
        let mut groups = groups.collect::<Vec<_>>().into_iter();
        let group = groups.find(|g| cui::merge::without_group(g, &name).is_some());
        if let Some(state) = self.cui_editor.as_mut() {
            state.folded.remove(&tools::group_key(group.as_deref()));
            state.open_toolboxes.insert(tools::box_key(&toolbox));
            if matches!(what, What::Command(_)) {
                state.command_pick = Some(name);
                state.tools_pick = None;
            } else {
                state.command_pick = None;
                state.tools_pick = Some(TreeTarget::Toolbox(name));
            }
        }
    }

    fn load_in_window(&mut self, read: LoadedFile) {
        let draft = self
            .cui_editor
            .as_mut()
            .and_then(|state| state.draft.as_mut());
        let Some(draft) = draft else {
            return;
        };
        let LoadedFile { path, file, print } = read;
        let group = file.group.clone();
        let had = draft.cui.workspaces_of(&group);
        draft.cui.load_partial(file);
        draft.cui.set_origin(&group, origin_path(&path), print);
        let added = draft.cui.workspaces_of(&group);
        self.command_line
            .push_output(&crate::tr!("cui", "loaded", group = group, path = path));
        self.tell_added_workspaces(added, &had);
    }

    /// Before a command unloads the partial file of `group` or puts another
    /// in its place: with changes that are not in its file, OCS's copy is
    /// kept, and where is said. A command does not ask.
    pub(in crate::app) fn keep_unsaved_partial(&mut self, group: &str) {
        if !self.cui.unsaved(group) {
            return;
        }
        let Some(partial) = self.cui.partial(group) else {
            return;
        };
        let group = partial.group.clone();
        if let Some(path) = cui::store::keep_partial(partial) {
            self.command_line.push_info(&crate::tr!(
                "cui",
                "copy-kept",
                group = group,
                path = path
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::update::customization_file_lock;
    use crate::ui::cui::{store, CuiFile, Toolbar};

    fn send(app: &mut OpenCADStudio, msg: Msg) {
        let task = app.update_cui_editor(msg);
        app.drive_headless_task(task).expect("runs");
    }

    /// Load `path` with the Customize window open, and apply it.
    fn load(app: &mut OpenCADStudio, path: &str) {
        let read = super::super::toolbar::read_partial(path);
        let _ = app.update_cui(cui::Msg::Loaded(path.to_string(), Box::new(read)));
        send(app, Msg::Apply);
    }

    fn rename(app: &mut OpenCADStudio, title: &str) {
        send(app, Msg::SelectToolbar("PSAVE:TB_One".into()));
        send(app, Msg::Title(title.into()));
    }

    /// Save writes the file, not over somebody else's change; unloading
    /// asks while there are unsaved changes, and CUIUNLOAD keeps a copy.
    #[test]
    fn a_partial_file_is_saved_and_asked_about() {
        let _file = customization_file_lock();
        let _ = store::save_user(&CuiFile::default());
        let _ = store::save_partials(&[]);
        let folder = std::env::temp_dir().join(format!("ocs-psave-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("psave.cui").display().to_string();
        let file = CuiFile {
            group: "PSAVE".into(),
            toolbars: vec![Toolbar {
                alias: "TB_One".into(),
                title: "One".into(),
                ..Toolbar::default()
            }],
            ..CuiFile::default()
        };
        std::fs::write(&path, cui::xml::write(&file)).unwrap();
        let on_disk = || std::fs::read_to_string(&path).unwrap();
        let dialog = |app: &OpenCADStudio| app.cui_editor.as_ref().unwrap().dialog.clone();
        let loaded = |app: &OpenCADStudio| app.cui.partial("PSAVE").is_some();

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(None);
        load(&mut app, &path);
        assert!(!app.cui.unsaved("PSAVE"));

        // Saved with a change that was not applied yet.
        rename(&mut app, "Two");
        send(&mut app, Msg::SavePartial("PSAVE".into()));
        assert!(on_disk().contains("Two"));
        assert!(!app.cui.unsaved("PSAVE") && !app.cui_draft_changed());

        // Somebody else changed the file: nothing is written without a yes.
        let theirs = on_disk().replace("Two", "Theirs");
        std::fs::write(&path, &theirs).unwrap();
        rename(&mut app, "Three");
        send(&mut app, Msg::SavePartial("PSAVE".into()));
        assert!(matches!(dialog(&app), Some(Dialog::PartialChanged(..))));
        let _ = app.view_main();
        send(&mut app, Msg::PartialAnswer(None));
        assert_eq!(on_disk(), theirs);
        send(&mut app, Msg::SavePartial("PSAVE".into()));
        send(&mut app, Msg::PartialAnswer(Some(true)));
        assert!(on_disk().contains("Three"));

        // Unloading asks; Cancel keeps it, Save saves it first.
        rename(&mut app, "Four");
        send(&mut app, Msg::UnloadPartial("PSAVE".into()));
        assert!(matches!(dialog(&app), Some(Dialog::UnsavedPartial(..))));
        let _ = app.view_main();
        send(&mut app, Msg::PartialAnswer(None));
        send(&mut app, Msg::Apply);
        assert!(loaded(&app) && !on_disk().contains("Four"));
        send(&mut app, Msg::UnloadPartial("PSAVE".into()));
        send(&mut app, Msg::PartialAnswer(Some(true)));
        assert!(on_disk().contains("Four"));
        send(&mut app, Msg::Ok);
        assert!(!loaded(&app));

        // The command does not ask: it keeps a copy.
        let _ = app.open_customize(None);
        load(&mut app, &path);
        rename(&mut app, "Five");
        send(&mut app, Msg::Ok);
        let _ = app.dispatch_command("CUIUNLOAD PSAVE");
        assert!(!loaded(&app) && !on_disk().contains("Five"));
        let copy = crate::config::config_dir()
            .unwrap()
            .join("cui/PSAVE.cui.bak");
        assert!(std::fs::read_to_string(&copy).unwrap().contains("Five"));

        let _ = std::fs::remove_file(copy);

        // Saved elsewhere, its LISP files go along when asked to, and not
        // over another file of that name.
        let other = folder.join("other");
        std::fs::create_dir_all(&other).unwrap();
        for name in ["one.lsp", "two.lsp"] {
            std::fs::write(folder.join(name), "(defun c:psave () nil)").unwrap();
        }
        std::fs::write(other.join("two.lsp"), "theirs").unwrap();
        let names = ["one.lsp", "two.lsp"].map(cui::lisp::LispFile::new);
        let file = CuiFile {
            lisp_files: names.to_vec(),
            ..file
        };
        std::fs::write(&path, cui::xml::write(&file)).unwrap();
        let _ = app.open_customize(None);
        load(&mut app, &path);
        // Read, and not asked about: no plugin is there to run them.
        for _ in 0..3 {
            let task = app.follow_cui_lisp();
            app.drive_headless_task(task).expect("read");
        }
        assert_eq!(dialog(&app), None);
        let sources = app.lisp_to_copy("PSAVE", &other.join("p.cui").display().to_string());
        assert_eq!(sources.len(), 2);
        assert!(sources.iter().all(|s| !app.cui_lisp.view.allows(s)));
        let to = other.join("p.cui").display().to_string();
        let _ = app.update_cui_editor(Msg::SavePartialTo("PSAVE".into(), to.clone(), Then::Stay));
        assert!(matches!(dialog(&app), Some(Dialog::CopyLisp(..))));
        let _ = app.view_main();
        let task = app.update_cui_editor(Msg::PartialAnswer(Some(true)));
        app.drive_headless_task(task).expect("copied");
        assert!(std::path::Path::new(&to).exists());
        let there = |name: &str| std::fs::read_to_string(other.join(name)).unwrap();
        assert_eq!(there("one.lsp"), "(defun c:psave () nil)");
        assert_eq!(there("two.lsp"), "theirs");
        // The one that stayed behind is listed by its path, not by a name
        // that finds the other file.
        let listed = |app: &OpenCADStudio| {
            let files = &app.cui.partial("PSAVE").unwrap().lisp_files;
            files.iter().map(|f| f.path.clone()).collect::<Vec<_>>()
        };
        let two = folder.join("two.lsp").display().to_string();
        assert_eq!(listed(&app), ["one.lsp", two.as_str()]);
        assert!(std::fs::read_to_string(&to).unwrap().contains(&two));
        let _ = store::save_partials(&[]);
        let _ = std::fs::remove_dir_all(folder);
    }

    /// A toolbar that moves into a partial file stays on the screen.
    #[test]
    fn a_moved_toolbar_stays_where_it_is() {
        let _file = customization_file_lock();
        let _ = store::save_user(&CuiFile::default());
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.open_customize(None);
        app.cui_editor.as_mut().unwrap().toolbar_draft = "Movable".into();
        send(&mut app, Msg::AppendToolbar);
        let old = app.cui_editor.as_ref().unwrap().toolbar.clone().unwrap();
        app.cui.load_partial(CuiFile {
            group: "PMOVE".into(),
            ..CuiFile::default()
        });
        app.with_cui_draft(|app| {
            app.cui.load_partial(CuiFile {
                group: "PMOVE".into(),
                ..CuiFile::default()
            })
        });
        send(&mut app, Msg::Apply);
        let place = app.toolbar_layout().placement(&old);
        assert!(place.is_some());
        send(
            &mut app,
            Msg::TreeMenu(crate::ui::window::cui_editor::TreeTarget::Toolbar(
                old.clone(),
            )),
        );
        send(&mut app, Msg::PartialMenu);
        let _ = app.view_main();
        send(
            &mut app,
            Msg::ToPartial(What::Toolbar(old.clone()), "PMOVE".into()),
        );
        send(&mut app, Msg::Apply);
        let new = format!("PMOVE:{old}");
        assert_eq!(app.toolbar_layout().placement(&new), place);
        assert!(app.cui.user().toolbar(&old).is_none());

        // A menu stays in the menu bar.
        send(
            &mut app,
            Msg::Node(crate::ui::window::cui_editor::Node::Menus),
        );
        app.cui_editor.as_mut().unwrap().menu_draft = "Mine".into();
        send(&mut app, Msg::AppendMenu);
        let (menu, _) = app.cui_editor.as_ref().unwrap().menu.clone().unwrap();
        send(&mut app, Msg::Apply);
        let row = TreeTarget::Menu((menu.clone(), Vec::new()));
        send(&mut app, Msg::TreeMenu(row));
        let _ = app.view_main();
        send(
            &mut app,
            Msg::ToPartial(What::Menu(menu.clone()), "PMOVE".into()),
        );
        send(&mut app, Msg::Apply);
        let menu = format!("PMOVE:{menu}");
        let workspace = app.cui.resolved().workspace("Classic").unwrap();
        assert!(workspace.shown_menus().unwrap().contains(&menu.as_str()));

        // A workspace asks for the name of its copy, with what goes along.
        let what = What::Workspace {
            name: "Classic".into(),
            title: String::new(),
        };
        send(&mut app, Msg::ToPartial(what, "PMOVE".into()));
        let asked = app.cui_editor.as_ref().unwrap().dialog.clone();
        assert!(matches!(
            asked,
            Some(Dialog::Title(TitleFor::WorkspaceCopy { .. }, _))
        ));
        let _ = app.view_main();
        send(&mut app, Msg::DialogTitle("Office".into()));
        send(&mut app, Msg::DialogOk);
        send(&mut app, Msg::Apply);
        let file = app.cui.partial("PMOVE").unwrap();
        assert!(file.workspace("Office").is_some() && file.toolbars.len() == 1);
        send(&mut app, Msg::Close);
        let _ = store::save_partials(&[]);
        let _ = store::save_user(&CuiFile::default());
    }
}
