//! Asks before a drawing uses the servers that its references are on (#4852).
//!
//! The drawing opens without those references. When it is open and no other
//! window waits for an answer, one question lists the servers. Each drawing
//! asks once for a server, whatever the answer is.

use super::*;
use crate::ui::window::server_prompt::ServerMsg;

#[derive(Default)]
pub(crate) struct ServerPrompt {
    /// Drawings (tab ids) to look at when no window is open.
    waiting: Vec<u64>,
    /// The drawing and the servers of the question that waits for an answer.
    asked: Option<(u64, Vec<String>)>,
    /// A server was allowed while a drawing was being opened: parts of that
    /// drawing can have been refused before.
    changed_while_opening: bool,
}

impl ServerPrompt {
    pub(in crate::app) fn asked(&self) -> Option<(u64, &[String])> {
        self.asked
            .as_ref()
            .map(|(id, servers)| (*id, servers.as_slice()))
    }
}

impl OpenCADStudio {
    /// The references of document `i` are new or changed.
    pub(in crate::app) fn check_servers(&mut self, i: usize) {
        let id = self.tabs[i].id;
        if !self.server_prompt.waiting.contains(&id) {
            self.server_prompt.waiting.push(id);
        }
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

    /// Runs after each message: opens the question when one is due.
    pub(in crate::app) fn ask_about_servers(&mut self) {
        if let Some((id, _)) = &self.server_prompt.asked {
            let open = self.active_modal == Some(ModalKind::ServerPrompt);
            if self.tab_by_id(*id).is_none() {
                // The drawing closed before the answer.
                self.server_prompt.asked = None;
                if open {
                    self.close_active_modal();
                }
            } else if self.active_modal.is_none() {
                // Another window took the place of the question.
                self.active_modal = Some(ModalKind::ServerPrompt);
            }
            return;
        }
        if self.server_prompt.waiting.is_empty()
            || self.active_modal.is_some()
            || self.file_jobs.opening.is_some()
        {
            return;
        }
        let id = self.server_prompt.waiting.remove(0);
        let Some(i) = self.tab_by_id(id) else {
            return;
        };
        // Nobody can answer a window here.
        let silent = self.lifecycle.headless
            || self.lifecycle.read_only
            || self.script_answers()
            || (self.control.enabled && self.control.automation_seen)
            || crate::app::control::controlled_open_pending(self);
        if silent {
            self.report_refused_servers(i);
            return;
        }
        let servers = self.servers_to_ask(i);
        if !servers.is_empty() {
            self.server_prompt.asked = Some((id, servers));
            self.active_modal = Some(ModalKind::ServerPrompt);
        }
    }

    /// The servers that document `i` needs and that are not allowed.
    fn refused_servers(&self, i: usize) -> Vec<String> {
        let doc = &self.tabs[i].scene.session.document;
        let mut servers = crate::io::drawing_servers::refused_servers(doc);
        for server in self.sheet_set_servers(i) {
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
        if servers.is_empty() {
            return;
        }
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
        let Some((id, servers)) = asked else {
            return Task::none();
        };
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
            }
        }
        // The web build has no fonts folder.
        #[cfg(target_arch = "wasm32")]
        let _ = id;
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(i) = self.tab_by_id(id) {
            self.offer_missing_fonts(i);
        }
        Task::none()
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
