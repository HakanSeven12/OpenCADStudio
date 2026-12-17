//! Asks before a drawing uses the servers that its references are on (#4852).
//!
//! The drawing opens without those references. When it is open and no other
//! window waits for an answer, one question lists the servers. Each drawing
//! asks once for a server, whatever the answer is.
//!
//! A sheet set and a sheet list ask in the same way, but before they are used.

use super::*;
use crate::ui::window::server_prompt::ServerMsg;

/// What a question is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) enum Subject {
    /// An open drawing, by its tab id.
    Drawing(u64),
    /// A sheet set file that opens after Allow.
    SheetSet(PathBuf),
    /// A sheet list (`.dsd`) that is published after the answer.
    #[cfg(not(target_arch = "wasm32"))]
    Publish(PathBuf),
}

#[derive(Default)]
pub(crate) struct ServerPrompt {
    /// What to look at when no window is open.
    waiting: Vec<Subject>,
    /// The servers of the question that waits for an answer.
    asked: Option<(Subject, Vec<String>)>,
    /// A server was allowed while a drawing was being opened: parts of that
    /// drawing can have been refused before.
    changed_while_opening: bool,
}

impl ServerPrompt {
    pub(in crate::app) fn asked(&self) -> Option<(&Subject, &[String])> {
        self.asked
            .as_ref()
            .map(|(subject, servers)| (subject, servers.as_slice()))
    }
}

impl OpenCADStudio {
    /// The references of document `i` are new or changed.
    pub(in crate::app) fn check_servers(&mut self, i: usize) {
        self.check_servers_of(Subject::Drawing(self.tabs[i].id));
    }

    pub(in crate::app) fn check_servers_of(&mut self, subject: Subject) {
        if !self.server_prompt.waiting.contains(&subject) {
            self.server_prompt.waiting.push(subject);
        }
    }

    /// The name in the question. `None` when its drawing is closed.
    pub(in crate::app) fn server_subject_name(&self, subject: &Subject) -> Option<String> {
        let file_name = |path: &PathBuf| Some(path.file_name()?.to_string_lossy().into_owned());
        match subject {
            Subject::Drawing(id) => self.tab_by_id(*id).map(|i| self.tabs[i].tab_title.clone()),
            Subject::SheetSet(path) => file_name(path),
            #[cfg(not(target_arch = "wasm32"))]
            Subject::Publish(path) => file_name(path),
        }
    }

    /// Whether nobody can answer a window: a run without one, or a script.
    pub(in crate::app) fn nobody_answers(&self) -> bool {
        self.lifecycle.headless
            || self.lifecycle.read_only
            || self.script_answers()
            || (self.control.enabled && self.control.automation_seen)
            || crate::app::control::controlled_open_pending(self)
    }

    /// The user asked to load references again: a refused server is asked
    /// about again.
    pub(in crate::app) fn check_servers_again(&mut self, i: usize) {
        self.tabs[i].servers_asked.clear();
        self.check_servers(i);
    }

    /// A drawing has just opened in tab `i`.
    pub(in crate::app) fn check_servers_of_opened(&mut self, i: usize) {
        if std::mem::take(&mut self.server_prompt.changed_while_opening) {
            self.load_server_references(i);
        }
        self.check_servers(i);
    }

    /// Runs after each message: opens the question when one is due, and runs
    /// the node graph that waited for an answer.
    pub(in crate::app) fn ask_about_servers(&mut self) -> Task<Message> {
        // A node can send messages while its graph runs: a question that it
        // opened here would get the Escape that ends the node's command.
        if self.graph_undo_open {
            return Task::none();
        }
        let question = self.ask_next_question();
        // A graph makes its objects in the active drawing, so that of another
        // drawing waits until the user goes there.
        let i = self.active_tab;
        if self.active_modal.is_none() && self.tabs[i].graph_files.take_run() {
            return Task::batch([question, self.graph_run(i)]);
        }
        question
    }

    fn ask_next_question(&mut self) -> Task<Message> {
        if let Some((subject, _)) = &self.server_prompt.asked {
            let open = self.active_modal == Some(ModalKind::ServerPrompt);
            if self.server_subject_name(subject).is_none() {
                // The drawing closed before the answer.
                self.server_prompt.asked = None;
                if open {
                    self.close_active_modal();
                }
            } else if self.active_modal.is_none() {
                // Another window took the place of the question.
                self.active_modal = Some(ModalKind::ServerPrompt);
            }
            return Task::none();
        }
        if self.server_prompt.waiting.is_empty()
            || self.active_modal.is_some()
            || self.file_jobs.opening.is_some()
        {
            return Task::none();
        }
        let subject = self.server_prompt.waiting.remove(0);
        let servers = match &subject {
            Subject::Drawing(id) => {
                let Some(i) = self.tab_by_id(*id) else {
                    return Task::none();
                };
                if self.nobody_answers() {
                    self.report_refused_servers(i);
                    return Task::none();
                }
                self.servers_to_ask(i)
            }
            Subject::SheetSet(path) => super::commands::sheet_set::servers_of_set_file(path),
            #[cfg(not(target_arch = "wasm32"))]
            Subject::Publish(path) => super::sheet_publish::servers_of_list_file(path),
        };
        if servers.is_empty() {
            return self.use_allowed_file(subject);
        }
        if self.nobody_answers() {
            self.say_refused(&servers);
            return self.use_refused_file(subject);
        }
        self.server_prompt.asked = Some((subject, servers));
        self.active_modal = Some(ModalKind::ServerPrompt);
        Task::none()
    }

    /// Goes on with a sheet set or a sheet list after Allow.
    fn use_allowed_file(&mut self, subject: Subject) -> Task<Message> {
        match subject {
            Subject::Drawing(_) => Task::none(),
            Subject::SheetSet(path) => {
                if let Err(e) = self.use_allowed_sheet_set(&path) {
                    self.command_line
                        .push_error(&format!("{}: {e}", path.display()));
                }
                Task::none()
            }
            #[cfg(not(target_arch = "wasm32"))]
            Subject::Publish(path) => self.publish_sheet_list(&path),
        }
    }

    /// After Don't allow, a sheet list still publishes its other sheets. A
    /// sheet set stays closed, or as it was before its file changed.
    fn use_refused_file(&mut self, subject: Subject) -> Task<Message> {
        match subject {
            #[cfg(not(target_arch = "wasm32"))]
            Subject::Publish(path) => self.publish_sheet_list(&path),
            Subject::Drawing(_) | Subject::SheetSet(_) => Task::none(),
        }
    }

    /// The servers that document `i` needs and that are not allowed.
    fn refused_servers(&self, i: usize) -> Vec<String> {
        let doc = &self.tabs[i].scene.session.document;
        let mut servers = crate::io::drawing_servers::refused_servers(doc);
        let graph = self.tabs[i].graph_files.refused_servers();
        for server in self.sheet_set_servers(i).into_iter().chain(graph) {
            if !servers.contains(&server) {
                servers.push(server);
            }
        }
        servers
    }

    /// The refused servers of document `i` that it has not asked about yet.
    fn servers_to_ask(&mut self, i: usize) -> Vec<String> {
        let mut servers = self.refused_servers(i);
        let asked = &mut self.tabs[i].servers_asked;
        servers.retain(|server| asked.insert(server.clone()));
        servers
    }

    /// Names the refused servers on the command line, where no window can ask.
    pub(in crate::app) fn report_refused_servers(&mut self, i: usize) {
        let servers = self.servers_to_ask(i);
        if !servers.is_empty() {
            self.say_refused(&servers);
        }
    }

    fn say_refused(&mut self, servers: &[String]) {
        let names = servers.join(", ");
        self.command_line.push_warning(
            crate::tf!("Files on {names} were not loaded: the server is not allowed.").as_ref(),
        );
    }

    /// The servers in the settings changed: they count at once.
    pub(in crate::app) fn trusted_servers_changed(&mut self) {
        crate::servers::set_saved(
            self.prefs.trusted_servers.iter().cloned(),
            self.prefs.allow_all_servers,
        );
        self.persist_settings_if_changed();
    }

    pub(in crate::app) fn tab_by_id(&self, id: u64) -> Option<usize> {
        self.tabs.iter().position(|tab| tab.id == id)
    }

    pub(in crate::app) fn update_server_prompt(&mut self, answer: ServerMsg) -> Task<Message> {
        let asked = self.server_prompt.asked.take();
        self.close_active_modal();
        let Some((subject, servers)) = asked else {
            return Task::none();
        };
        if answer == ServerMsg::Refuse && !matches!(subject, Subject::Drawing(_)) {
            self.say_refused(&servers);
        }
        if answer != ServerMsg::Refuse {
            // Other open drawings can need the same server. Look before the
            // answer counts: after it, no server is refused.
            let waiting: Vec<usize> = (0..self.tabs.len())
                .filter(|&i| !self.tabs[i].is_start)
                .filter(|&i| {
                    self.refused_servers(i)
                        .iter()
                        .any(|server| servers.contains(server))
                })
                .collect();
            if answer == ServerMsg::AllowAlways {
                for server in &servers {
                    if !self.prefs.trusted_servers.contains(server) {
                        self.prefs.trusted_servers.push(server.clone());
                    }
                }
                self.trusted_servers_changed();
            }
            crate::servers::allow(servers);
            self.server_prompt.changed_while_opening = self.file_jobs.opening.is_some();
            for i in waiting {
                self.load_server_references(i);
                self.locate_sheet_set(i);
                self.tabs[i].graph_files.run_after_allow();
            }
        }
        // The web build has no fonts folder.
        #[cfg(not(target_arch = "wasm32"))]
        if let Subject::Drawing(id) = subject {
            if let Some(i) = self.tab_by_id(id) {
                self.offer_missing_fonts(i);
            }
        }
        if answer == ServerMsg::Refuse {
            self.use_refused_file(subject)
        } else {
            self.use_allowed_file(subject)
        }
    }

    /// Loads the references that the answer has just allowed. As on opening,
    /// this does not count as an edit of the drawing.
    fn load_server_references(&mut self, i: usize) {
        crate::scene::model::image_model::clear_image_cache();
        #[cfg(not(target_arch = "wasm32"))]
        {
            crate::io::font_repo::forget_font_paths();
            let base = self.tabs[i]
                .current_path
                .as_deref()
                .and_then(std::path::Path::parent)
                .map_or_else(
                    || std::path::PathBuf::from("."),
                    std::path::Path::to_path_buf,
                );
            let dirty = self.tabs[i].dirty;
            let history = &self.tabs[i].history;
            if !history.undo_stack.is_empty() || !history.redo_stack.is_empty() {
                self.push_undo_snapshot(i, "XREF-RELOAD");
            }
            let tab = &mut self.tabs[i];
            let infos = crate::io::drawing_servers::load_references(
                &mut tab.scene.session.document,
                &base,
                tab.ifccad_session.as_ref(),
            );
            for info in &infos {
                self.report_xref_status(info);
            }
            crate::scene::text::ttf_glyph::clear_fallback_cache();
            self.post_ref_op(i);
            self.tabs[i].dirty = dirty;
        }
        #[cfg(target_arch = "wasm32")]
        self.tabs[i].scene.populate_images_from_document();
        self.tabs[i].scene.bump_geometry();
    }
}
