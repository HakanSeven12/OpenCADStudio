//! The LISP files of the customization files: read off the UI thread, asked
//! about when they did not come from the user, and listed for the LISP plugin
//! to load in every drawing. Also the LISP page of the Customize window.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use iced::Task;

use crate::app::{ModalKind, OpenCADStudio};
use crate::ui::cui::lisp::{self, LispFile, Listed, Read, Source};
use crate::ui::cui::merge::Revision;
use crate::ui::cui::store;
use crate::ui::message::Message;
use crate::ui::window::cui_editor::lisp::{self as page, LispEdit, View};
use crate::ui::window::cui_editor::{Dialog, Msg, Then};

/// The plugin that runs LISP, and the command that has it look at the list
/// of files again. It says nothing on the command line.
const PLUGIN: &str = "opencad.lisp_and_ide";
const SYNC: &str = "LSPCUISYNC";

/// What the app knows of the LISP files of the customization files.
#[derive(Default)]
pub(crate) struct LispState {
    pub view: View,
    /// The customization in effect and the working copy last looked at.
    seen: Option<(Revision, Option<Revision>)>,
    /// The files on disk may have changed: read them again.
    stale: bool,
    reading: bool,
    /// The files read last, and where they were looked for.
    wanted: Vec<(Source, Option<PathBuf>)>,
    /// Asked about in this session, whatever the answer was: path and print.
    asked: BTreeSet<(String, String)>,
    /// Some file has to be asked about.
    due: bool,
    /// The list for the plugin as written last.
    written: Option<Option<String>>,
    /// As if the plugin is loaded and on.
    #[cfg(test)]
    pub plugin_on: bool,
}

/// The LISP files APPLOAD loads in every drawing, as its list has them.
fn startup_files() -> Vec<String> {
    #[derive(serde::Deserialize)]
    struct Startup {
        #[serde(default)]
        files: Vec<String>,
    }
    #[cfg(not(target_arch = "wasm32"))]
    let config = crate::config::config_dir();
    // The browser has no folders.
    #[cfg(target_arch = "wasm32")]
    let config: Option<PathBuf> = None;
    config
        .map(|dir| {
            dir.join("plugins")
                .join(PLUGIN)
                .join("opencad_lisp_startup.json")
        })
        .and_then(|file| std::fs::read_to_string(file).ok())
        .and_then(|text| serde_json::from_str::<Startup>(&text).ok())
        .map(|startup| startup.files)
        .unwrap_or_default()
}

/// The LISP files `file` names that are only found from `folder`, by the
/// path they have there: for a file whose list moves elsewhere.
pub(in crate::app) fn with_found_paths(files: &mut [LispFile], folder: Option<&Path>) {
    for file in files {
        if lisp::find(&file.path, None).is_none() {
            if let Some(found) = lisp::find(&file.path, folder) {
                file.path = found.display().to_string();
            }
        }
    }
}

impl OpenCADStudio {
    /// Whether the plugin that runs LISP is loaded and on.
    pub(in crate::app) fn lisp_plugin_on(&self) -> bool {
        #[cfg(test)]
        if self.cui_lisp.plugin_on {
            return true;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let loaded = crate::plugin::external::loaded_ids();
            loaded.iter().any(|id| id == PLUGIN) && !self.disabled_plugin_ids().contains(PLUGIN)
        }
        #[cfg(target_arch = "wasm32")]
        false
    }

    /// The files on disk may be others now (a drawing was opened).
    pub(in crate::app) fn check_cui_lisp_again(&mut self) {
        self.cui_lisp.stale = true;
    }

    /// Runs after each message: once the customization in effect or the
    /// window's working copy is another one, its LISP files are read, listed
    /// for the plugin and asked about.
    pub(in crate::app) fn follow_cui_lisp(&mut self) -> Task<Message> {
        // The browser runs no LISP; in the middle of an edit the working
        // copy stands in for what is in effect.
        if cfg!(target_arch = "wasm32") || self.cui_drafting() {
            return Task::none();
        }
        let draft = self.cui_editor.as_ref().and_then(|s| s.draft.as_ref());
        let now = (self.cui.revision(), draft.map(|d| d.cui.revision()));
        let mut task = Task::none();
        let lisp = &self.cui_lisp;
        if !lisp.reading && (lisp.stale || lisp.seen.as_ref() != Some(&now)) {
            let mut wanted: Vec<(Source, Option<PathBuf>)> = Vec::new();
            for cui in std::iter::once(&self.cui).chain(draft.map(|d| &d.cui)) {
                for (source, _, folder) in lisp::sources(cui) {
                    if !wanted.iter().any(|(s, _)| *s == source) {
                        wanted.push((source, folder));
                    }
                }
            }
            let lisp = &mut self.cui_lisp;
            if lisp.seen.is_none() {
                lisp.view.trust = store::lisp_trust();
            }
            lisp.seen = Some(now);
            let known = !std::mem::take(&mut lisp.stale)
                && wanted.iter().all(|file| lisp.wanted.contains(file));
            lisp.wanted.clone_from(&wanted);
            if known || wanted.is_empty() {
                self.settle_cui_lisp();
            } else {
                lisp.reading = true;
                task = super::background_task(
                    "CUI",
                    move || {
                        let read = |(source, folder): (Source, Option<PathBuf>)| {
                            let read = lisp::read(&source.listed, folder.as_deref());
                            (source, read)
                        };
                        let files: Vec<(Source, Read)> = wanted.into_iter().map(read).collect();
                        (files, startup_files())
                    },
                    |(files, startup)| Message::Cui(crate::ui::cui::Msg::LispRead(files, startup)),
                );
            }
        }
        self.ask_about_cui_lisp();
        task
    }

    /// The LISP files were read.
    pub(in crate::app) fn take_in_cui_lisp(
        &mut self,
        files: Vec<(Source, Read)>,
        startup: Vec<String>,
    ) {
        let lisp = &mut self.cui_lisp;
        lisp.reading = false;
        lisp.view.read = files.into_iter().collect();
        lisp.view.startup = startup.into_iter().collect();
        self.settle_cui_lisp();
    }

    /// What follows from the files read, the files in effect and what may
    /// run: the list for the plugin, and what the window shows.
    fn settle_cui_lisp(&mut self) {
        let editor = self.cui_editor.as_ref();
        let draft = editor.and_then(|s| s.draft.as_ref()).map(|d| &d.cui);
        let View {
            read,
            trust,
            own,
            gone,
            applied,
            ours,
            boxes,
            ..
        } = &mut self.cui_lisp.view;
        *applied = lisp::sources(&self.cui)
            .into_iter()
            .filter(|(_, load, _)| *load)
            .map(|(source, ..)| source)
            .collect();
        *boxes = page::boxes(draft.unwrap_or(&self.cui), read);
        let known = crate::app::commands::command_names();
        *ours = read
            .values()
            .flat_map(|read| &read.commands)
            .filter(|name| known.contains(&name.as_str()))
            .cloned()
            .collect();
        // What the user added in the window counts once it is applied.
        let taken: Vec<String> = applied
            .iter()
            .filter_map(|source| read.get(source)?.path.clone())
            .filter(|path| own.contains(path))
            .collect();
        for path in &taken {
            trust.always(path);
            own.remove(path);
        }
        // What they took off a list, and no list names now, is asked about
        // when it comes back.
        let listed: BTreeSet<String> = std::iter::once(&self.cui)
            .chain(draft)
            .flat_map(lisp::sources)
            .filter_map(|(source, ..)| read.get(&source)?.path.clone())
            .collect();
        let mut forgotten = false;
        let asked = &mut self.cui_lisp.asked;
        gone.retain(|path| {
            let stays = listed.contains(path);
            if !stays {
                forgotten |= trust.forget(path);
                asked.retain(|(of, _)| of != path);
            }
            stays
        });
        if editor.is_none() {
            own.clear();
            gone.clear();
        }
        let list = lisp::load_list(&self.cui, read, trust);
        self.cui_lisp.due = !self.lisp_to_ask().is_empty();
        if !taken.is_empty() || forgotten {
            self.keep_lisp_trust();
        }
        if self.cui_lisp.written.as_ref() == Some(&list) {
            return;
        }
        match store::save_lisp_load(list.as_deref()) {
            Ok(changed) => {
                self.cui_lisp.written = Some(list);
                if changed {
                    self.sync_lisp_plugin();
                }
            }
            Err(error) => self.command_line.push_error(&error),
        }
    }

    fn keep_lisp_trust(&mut self) {
        if let Err(error) = store::save_lisp_trust(&self.cui_lisp.view.trust) {
            self.command_line.push_error(&error);
        }
    }

    /// The open drawings load what the list has and they have not. One that
    /// runs a command does so at its next one.
    fn sync_lisp_plugin(&mut self) {
        if !self.lisp_plugin_on() {
            return;
        }
        for i in 0..self.tabs.len() {
            if !self.tabs[i].is_start && self.tabs[i].active_cmd.is_none() {
                crate::plugin::try_dispatch(self, i, SYNC);
            }
        }
    }

    /// The LISP files of the next customization file with ones that may not
    /// run yet and were not asked about.
    fn lisp_to_ask(&self) -> Vec<page::Asked> {
        let draft = self.cui_editor.as_ref().and_then(|s| s.draft.as_ref());
        let lisp = &self.cui_lisp;
        let mut asking = Vec::new();
        for cui in std::iter::once(&self.cui).chain(draft.map(|d| &d.cui)) {
            for (source, load, _) in lisp::sources(cui) {
                if !load || lisp.view.allows(&source) {
                    continue;
                }
                let Some(file) = lisp.view.asked(&source) else {
                    continue;
                };
                let known = asking.contains(&file)
                    || lisp
                        .asked
                        .contains(&(file.path.clone(), file.print.clone()));
                // One customization file at a time.
                let same = asking
                    .first()
                    .is_none_or(|first: &page::Asked| first.source.group == source.group);
                if !known && same {
                    asking.push(file);
                }
            }
        }
        asking
    }

    /// Opens the question about the next customization file with LISP files
    /// that may not run yet, once no other question is open.
    fn ask_about_cui_lisp(&mut self) {
        let dialog = self.cui_editor.as_ref().map(|state| &state.dialog);
        if !self.cui_lisp.view.asking.is_empty() {
            match dialog {
                Some(Some(Dialog::LispConsent)) => {}
                // Closed without an answer, or by another question.
                Some(_) => self.answer_cui_lisp(false),
                None if self.active_modal.is_none() => {
                    self.active_modal = Some(ModalKind::CuiLisp);
                }
                None => {}
            }
            return;
        }
        if !self.cui_lisp.due || matches!(dialog, Some(Some(_))) {
            return;
        }
        // Without the plugin nothing runs: the question waits for it.
        if !self.lisp_plugin_on() {
            return;
        }
        let here = dialog.is_some();
        if !here && (self.active_modal.is_some() || self.file_jobs.opening.is_some()) {
            return;
        }
        let asking = self.lisp_to_ask();
        if asking.is_empty() {
            self.cui_lisp.due = false;
            return;
        }
        if self.nobody_answers() {
            for file in &asking {
                self.command_line.push_warning(&crate::tr!(
                    "cui",
                    "lisp-refused",
                    path = file.path.clone()
                ));
            }
            self.cui_lisp.view.asking = asking;
            self.answer_cui_lisp(false);
            return;
        }
        self.cui_lisp.view.asking = asking;
        if here {
            self.open_cui_dialog(Dialog::LispConsent);
        } else {
            self.active_modal = Some(ModalKind::CuiLisp);
        }
    }

    /// The answer about the LISP files that were asked about.
    pub(in crate::app) fn answer_cui_lisp(&mut self, load: bool) {
        let asking = std::mem::take(&mut self.cui_lisp.view.asking);
        if let Some(state) = self.cui_editor.as_mut() {
            if state.dialog == Some(Dialog::LispConsent) {
                state.dialog = None;
            }
        }
        if self.active_modal == Some(ModalKind::CuiLisp) {
            self.close_active_modal();
        }
        for file in asking {
            if load {
                self.cui_lisp.view.trust.allow(&file.path, &file.print);
            }
            self.cui_lisp.asked.insert((file.path, file.print));
        }
        if load {
            self.keep_lisp_trust();
            self.settle_cui_lisp();
        } else {
            self.cui_lisp.due = !self.lisp_to_ask().is_empty();
        }
    }

    /// The messages of the LISP page, on the working copy.
    pub(super) fn update_cui_lisp(&mut self, edit: LispEdit) -> Task<Message> {
        match edit {
            LispEdit::Select(target) => {
                if let Some(state) = self.cui_editor.as_mut() {
                    state.lisp_pick = Some(target);
                    state.tools_pick = None;
                    state.command_pick = None;
                    state.list = None;
                }
            }
            LispEdit::Add(group) => return pick_lisp_files(group),
            LispEdit::Added(group, paths) => {
                let mut added = None;
                let done = self.edit_toolboxes(|files, _| {
                    let list = match &group {
                        Some(group) => &mut files.partial(group)?.lisp_files,
                        None => &mut files.user.lisp_files,
                    };
                    for path in &paths {
                        if !list.iter().any(|file| file.is(path)) {
                            list.push(LispFile::new(path.clone()));
                        }
                        added.get_or_insert_with(|| path.clone());
                    }
                    Ok(())
                });
                if let (Some(()), Some(first)) = (done, added) {
                    self.cui_lisp.view.own.extend(paths);
                    let listed = Listed::File(first);
                    let source = Source { group, listed };
                    let target = crate::ui::window::cui_editor::TreeTarget::LispFile(source);
                    return self.update_cui_lisp(LispEdit::Select(target));
                }
            }
            LispEdit::Load(source, load) => {
                self.edit_lisp_list(&source, |list, path| {
                    if let Some(file) = list.iter_mut().find(|file| file.is(path)) {
                        file.load = load;
                    }
                });
            }
            LispEdit::Remove(source) => {
                let path = self.cui_lisp.view.path(&source).map(str::to_string);
                self.cui_lisp.view.gone.extend(path);
                self.edit_lisp_list(&source, |list, path| list.retain(|file| !file.is(path)));
                if let Some(state) = self.cui_editor.as_mut() {
                    state.lisp_pick = None;
                }
            }
            LispEdit::Move(source, up) => {
                self.edit_lisp_list(&source, |list, path| {
                    let Some(at) = list.iter().position(|file| file.is(path)) else {
                        return;
                    };
                    let to = if up { at.checked_sub(1) } else { Some(at + 1) };
                    if let Some(to) = to.filter(|to| *to < list.len()) {
                        list.swap(at, to);
                    }
                });
            }
            LispEdit::ShowInFolder(source) => {
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(path) = self.cui_lisp.view.path(&source) {
                    if let Err(error) = crate::sys::reveal_in_file_manager(Path::new(path)) {
                        self.command_line.push_error(&error);
                    }
                }
                #[cfg(target_arch = "wasm32")]
                let _ = source;
            }
            LispEdit::Allow(source) => {
                if let Some(file) = self.cui_lisp.view.asked(&source) {
                    self.cui_lisp.view.asking = vec![file];
                    self.open_cui_dialog(Dialog::LispConsent);
                }
            }
        }
        Task::none()
    }

    /// Change the list that names the file of `source`.
    fn edit_lisp_list(&mut self, source: &Source, change: impl FnOnce(&mut Vec<LispFile>, &str)) {
        let Listed::File(path) = &source.listed else {
            return;
        };
        self.edit_toolboxes(|files, _| {
            let list = match &source.group {
                Some(group) => &mut files.partial(group)?.lisp_files,
                None => &mut files.user.lisp_files,
            };
            change(list, path);
            Ok(())
        });
    }

    /// The LISP files of partial file `group` that are not in the folder of
    /// `path`, where that file is saved to.
    pub(in crate::app) fn lisp_to_copy(&self, group: &str, path: &str) -> Vec<Source> {
        let folder = Path::new(path).parent();
        lisp::sources(&self.cui)
            .into_iter()
            .filter(|(source, ..)| {
                let mine = source.group.as_deref();
                mine.is_some_and(|mine| mine.eq_ignore_ascii_case(group))
            })
            .map(|(source, ..)| source)
            .filter(|source| {
                let found = self.cui_lisp.view.path(source);
                found.is_some_and(|found| Path::new(found).parent() != folder)
            })
            .collect()
    }

    /// The LISP files `sources` of the partial file of `group` go along to
    /// `path` as copies beside it, made off the UI thread, or (`copy` off)
    /// by their paths. Then that file is saved there.
    pub(in crate::app) fn save_with_lisp(
        &mut self,
        group: String,
        path: String,
        then: Then,
        sources: &[Source],
        copy: bool,
    ) -> Task<Message> {
        let cui = Path::new(&path);
        let found = sources.iter().filter_map(|source| {
            let from = self.cui_lisp.view.path(source)?.to_string();
            let to = match &source.listed {
                Listed::File(_) => cui.with_file_name(lisp::name_of(&from)),
                // It goes by the name of the customization file.
                Listed::Mnl(_) => cui.with_extension("mnl"),
            };
            Some((source.clone(), from, to))
        });
        let found: Vec<(Source, String, PathBuf)> = found.collect();
        if !copy {
            let left = found.into_iter().map(|(source, from, _)| (source, from));
            self.list_lisp_by_path(&group, &left.collect::<Vec<_>>());
            return self.write_partial_file(&group, &path, then);
        }
        super::background_task(
            "CUI",
            move || {
                let copied = found.into_iter().map(|(source, from, to)| lisp::Copied {
                    print: lisp::copy(&from, &to),
                    source,
                    from,
                    to,
                });
                copied.collect::<Vec<_>>()
            },
            move |copied| Message::Cui(crate::ui::cui::Msg::LispCopied(group, path, then, copied)),
        )
    }

    /// The LISP files of the partial file of `group` were copied beside
    /// `path`: it is saved there. A copy may run when the file it is of may;
    /// one that was not made is named on the command line, and its file
    /// listed by its path.
    pub(in crate::app) fn finish_lisp_copy(
        &mut self,
        group: &str,
        path: &str,
        then: Then,
        copied: Vec<lisp::Copied>,
    ) -> Task<Message> {
        let mut allowed = false;
        let mut left = Vec::new();
        for file in copied {
            let to = file.to.display().to_string();
            match file.print {
                Ok(print) => {
                    let trust = &mut self.cui_lisp.view.trust;
                    if trust.allows(&file.from, &print) {
                        trust.allow(&to, &print);
                        allowed = true;
                    }
                }
                Err(error) => {
                    self.command_line.push_error(&crate::tr!(
                        "cui",
                        "lisp-not-copied",
                        path = to,
                        error = error
                    ));
                    left.push((file.source, file.from));
                }
            }
        }
        if allowed {
            self.keep_lisp_trust();
        }
        self.list_lisp_by_path(group, &left);
        self.check_cui_lisp_again();
        self.write_partial_file(group, path, then)
    }

    /// The LISP files `left` of the partial file of `group`, which did not
    /// go along to its new folder, are listed by their paths.
    fn list_lisp_by_path(&mut self, group: &str, left: &[(Source, String)]) {
        if left.is_empty() || !self.ready_partial(group) {
            return;
        }
        let mut partials = self.cui.partials().to_vec();
        let same = |p: &&mut crate::ui::cui::CuiFile| p.group.eq_ignore_ascii_case(group);
        if let Some(partial) = partials.iter_mut().find(same) {
            lisp::list_by_path(partial, left);
        }
        self.cui.set_edited(self.cui.user().clone(), partials);
        // The window's working copy has them too.
        self.show_applied_cui();
    }
}

/// Ask for LISP files to add to the user's file (`None`) or partial file
/// `group`.
fn pick_lisp_files(group: Option<String>) -> Task<Message> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let filter = crate::tr!("cui", "lisp-filter");
        Task::perform(
            async move {
                crate::sys::file_dialog()
                    .add_filter(filter.as_str(), &["lsp", "LSP"])
                    .pick_files()
                    .await
            },
            move |picked| {
                let paths: Vec<String> = picked
                    .unwrap_or_default()
                    .iter()
                    .map(|handle| crate::sys::handle_path(handle).display().to_string())
                    .collect();
                if paths.is_empty() {
                    return Message::Noop;
                }
                Message::Cui(crate::ui::cui::Msg::Editor(Box::new(Msg::Lisp(
                    LispEdit::Added(group, paths),
                ))))
            },
        )
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = group;
        Task::none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::update::customization_file_lock;
    use crate::ui::cui::{self, CuiFile};

    fn send(app: &mut OpenCADStudio, msg: Msg) {
        let task = app.update_cui_editor(msg);
        app.drive_headless_task(task).expect("runs");
        follow(app);
    }

    /// Reads the files again, and asks.
    fn follow(app: &mut OpenCADStudio) {
        app.check_cui_lisp_again();
        for _ in 0..3 {
            let task = app.follow_cui_lisp();
            app.drive_headless_task(task).expect("read");
        }
    }

    /// Whether the question is open, as the window shows it.
    fn asks(app: &OpenCADStudio) -> bool {
        let dialog = &app.cui_editor.as_ref().unwrap().dialog;
        assert_eq!(
            *dialog == Some(Dialog::LispConsent),
            !app.cui_lisp.view.asking.is_empty()
        );
        *dialog == Some(Dialog::LispConsent)
    }

    fn answer(app: &mut OpenCADStudio, load: bool) {
        app.answer_cui_lisp(load);
        follow(app);
    }

    /// Whether the plugin is told to load the file `name`.
    fn listed(app: &OpenCADStudio, name: &str) -> bool {
        let list = app.cui_lisp.written.clone().flatten();
        list.is_some_and(|list| list.contains(name))
    }

    /// A LISP file that came with a customization file runs only with a yes,
    /// and only as it was then; one the user added runs once applied, until
    /// they take it off the list.
    #[test]
    fn a_lisp_file_runs_only_as_the_user_allowed() {
        let _file = customization_file_lock();
        let _ = store::save_user(&CuiFile::default());
        let _ = store::save_partials(&[]);
        let _ = store::save_lisp_trust(&lisp::Trust::default());
        let folder = std::env::temp_dir().join(format!("ocs-lisp-ask-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let write = |name: &str, text: &str| std::fs::write(folder.join(name), text).unwrap();
        write("came.lsp", "(defun c:came () nil)");
        write("added.lsp", "(defun c:added () nil)");
        let file = CuiFile {
            group: "LISPASK".into(),
            lisp_files: vec![LispFile::new("came.lsp")],
            ..CuiFile::default()
        };
        write("ask.cui", &cui::xml::write(&file));

        let mut app = OpenCADStudio::new_for_test();
        app.lifecycle.headless = false;
        app.cui_lisp.plugin_on = true;
        let _ = app.open_customize(None);
        let path = folder.join("ask.cui").display().to_string();
        let read = crate::app::commands::toolbar::read_partial(&path);
        let _ = app.update_cui(cui::Msg::Loaded(path, Box::new(read)));
        send(&mut app, Msg::Apply);
        assert!(asks(&app) && !listed(&app, "came.lsp"));

        // No: it does not run, and is not asked about again.
        answer(&mut app, false);
        assert!(!asks(&app) && !listed(&app, "came.lsp"));
        // Other contents are another question; yes: it runs.
        write("came.lsp", "(defun c:came () 1)");
        follow(&mut app);
        assert!(asks(&app) && !listed(&app, "came.lsp"));
        answer(&mut app, true);
        assert!(!asks(&app) && listed(&app, "came.lsp"));
        // The yes was for what it held.
        write("came.lsp", "(defun c:came () 2)");
        follow(&mut app);
        assert!(asks(&app) && !listed(&app, "came.lsp"));
        answer(&mut app, false);

        // Added in the window: not before Apply, and not after Cancel.
        let added = folder.join("added.lsp").display().to_string();
        let add = || Msg::Lisp(LispEdit::Added(None, vec![added.clone()]));
        send(&mut app, add());
        assert!(!asks(&app) && !listed(&app, "added.lsp"));
        send(&mut app, Msg::Cancel);
        send(&mut app, Msg::CloseAnswer(Some(false)));
        assert!(app.cui_editor.is_none() && !listed(&app, "added.lsp"));
        assert!(!app.cui_lisp.view.trust.knows(&added));
        let _ = app.open_customize(None);
        send(&mut app, add());
        send(&mut app, Msg::Apply);
        assert!(!asks(&app) && listed(&app, "added.lsp"));

        // Taken off the list: with Apply it is no longer allowed.
        let source = Source {
            group: None,
            listed: Listed::File(added.clone()),
        };
        send(&mut app, Msg::Lisp(LispEdit::Remove(source)));
        assert!(app.cui_lisp.view.trust.knows(&added));
        send(&mut app, Msg::Apply);
        assert!(!listed(&app, "added.lsp") && !app.cui_lisp.view.trust.knows(&added));

        let _ = store::save_user(&CuiFile::default());
        let _ = store::save_partials(&[]);
        let _ = store::save_lisp_trust(&lisp::Trust::default());
        let _ = store::save_lisp_load(None);
        let _ = std::fs::remove_dir_all(folder);
    }
}
