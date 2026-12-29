//! Title blocks that plugins offer for plan sheets (API v108).

use std::sync::Arc;
use std::time::Duration;

use glam::DVec2;
use iced::Task;
use ocs_plugin_api::process::{read_setups, PluginProcess};

#[cfg(test)]
use super::plugin_host_tests::sheet_setup::{TEST_SHEETS_MADE, TEST_SHEET_PLUGINS};
use super::*;
use crate::app::Message;
use crate::ui::messages::PluginMsg;
use crate::ui::window::plan_sheets::Choice;

/// How long the window waits for the plugins. A plugin that needs longer goes
/// on, for a call that is broken off ends the plugin.
const PATIENCE: Duration = Duration::from_secs(2);

/// The plugins that work on their answer.
#[derive(Default)]
pub(in crate::app) struct Questions {
    running: Vec<Question>,
    /// The number of the last question.
    asked: u64,
}

/// One plugin that was asked for its title blocks.
struct Question {
    plugin: String,
    /// The drawing of the window.
    tab: u64,
    paper: DVec2,
    /// What to ask when it has answered: a plugin takes one call at a time.
    next: Option<(u64, DVec2)>,
    /// None for the stand-in of a test.
    process: Option<Arc<PluginProcess>>,
}

#[cfg(test)]
impl Questions {
    pub(in crate::app) fn asked_last(&self) -> u64 {
        self.asked
    }
}

impl OpenCADStudio {
    /// The plugins that offer title blocks, as (id, name).
    pub(in crate::app) fn sheet_setup_plugins(&self) -> Vec<(String, String)> {
        #[cfg(test)]
        if let Some(plugins) = TEST_SHEET_PLUGINS.with(|own| own.borrow().plugins.clone()) {
            return plugins;
        }
        // Without a window nothing serves the answers.
        if self.windows.main_window.is_none() {
            return Vec::new();
        }
        let disabled = self.disabled_plugin_ids();
        crate::plugin::external::with_manager(|manager| {
            manager
                .alive_ids()
                .into_iter()
                .filter(|id| !disabled.contains(id))
                .filter_map(|id| manager.process(&id))
                .filter(|process| process.offers_sheet_setups())
                .map(|process| (process.id().to_owned(), process.manifest().name.clone()))
                .collect()
        })
    }

    /// Asks the plugins what they have for `paper`, for the Plan Sheets window
    /// of drawing `tab`. The answers come with [`Self::on_sheet_setups_wake`].
    pub(in crate::app) fn ask_sheet_setups(&mut self, tab: u64, paper: DVec2) -> Task<Message> {
        self.plugins.sheet_questions.asked += 1;
        let asked = self.plugins.sheet_questions.asked;
        let mut tasks = Vec::new();
        for (plugin, _) in self.sheet_setup_plugins() {
            let running = &mut self.plugins.sheet_questions.running;
            if let Some(question) = running.iter_mut().find(|own| own.plugin == plugin) {
                question.next = Some((tab, paper));
            } else if let Some(task) = self.start_sheet_question(&plugin, tab, paper) {
                tasks.push(task);
            } else {
                // Busy with a command: it offers nothing this time.
                continue;
            }
            if let Some(dialog) = self.dialogs.plan_sheets.as_mut() {
                dialog.state.waits_for(&plugin);
            }
        }
        if self.sheet_setups_asked() && self.windows.main_window.is_some() {
            tasks.push(Task::perform(patience(), move |()| {
                Message::Plugin(PluginMsg::SheetSetupsLate(asked))
            }));
        }
        Task::batch(tasks)
    }

    /// Whether a plugin works on an answer.
    pub(in crate::app) fn sheet_setups_asked(&self) -> bool {
        !self.plugins.sheet_questions.running.is_empty()
    }

    fn start_sheet_question(
        &mut self,
        plugin: &str,
        tab: u64,
        paper: DVec2,
    ) -> Option<Task<Message>> {
        let (process, task) = begin(self, plugin, tab, paper)?;
        self.plugins.sheet_questions.running.push(Question {
            plugin: plugin.to_owned(),
            tab,
            paper,
            next: None,
            process,
        });
        Some(task)
    }

    /// A plugin sent something, or the check interval passed: serves what it
    /// reads, and hands its answer to the window.
    pub(in crate::app) fn on_sheet_setups_wake(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for question in std::mem::take(&mut self.plugins.sheet_questions.running) {
            let Some(answer) = self.poll_sheet_question(&question) else {
                self.plugins.sheet_questions.running.push(question);
                continue;
            };
            if let Some((tab, paper)) = question.next {
                // The window asked about another paper meanwhile.
                match self.start_sheet_question(&question.plugin, tab, paper) {
                    Some(task) => tasks.push(task),
                    None => self.show_title_blocks(&question.plugin, tab, paper, None),
                }
                continue;
            }
            let found = match answer {
                Ok(answer) => {
                    let setups = read_setups(&answer, question.paper.into()).into_iter();
                    let choices = setups.map(|own| Choice {
                        id: own.id,
                        label: own.label,
                        margins: own.margins,
                    });
                    Some(choices.collect())
                }
                Err(error) => {
                    self.push_plugin_error(&format!(
                        "Plugin '{}' sheet setup error: {error}",
                        question.plugin
                    ));
                    None
                }
            };
            self.show_title_blocks(&question.plugin, question.tab, question.paper, found);
        }
        Task::batch(tasks)
    }

    /// Serves what the plugin of `question` reads. Its answer once it is there.
    /// Without its drawing the plugin reads nothing, but it still has to end: it
    /// takes no other call before.
    fn poll_sheet_question(
        &mut self,
        question: &Question,
    ) -> Option<Result<serde_json::Value, String>> {
        match self.tabs.iter().position(|tab| tab.id == question.tab) {
            Some(index) => poll(question, Some(&mut HostSession::new(self, index))),
            None => poll(question, None),
        }
    }

    /// Waits until `plugin` has answered its question, for it takes one call at
    /// a time. The question has a time limit of its own.
    fn end_sheet_question(&mut self, plugin: &str) {
        let running = &mut self.plugins.sheet_questions.running;
        let Some(at) = running.iter().position(|own| own.plugin == plugin) else {
            return;
        };
        let question = running.remove(at);
        while self.poll_sheet_question(&question).is_none() && question.process.is_some() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn show_title_blocks(
        &mut self,
        plugin: &str,
        tab: u64,
        paper: DVec2,
        found: Option<Vec<Choice>>,
    ) {
        if let Some(dialog) = self.dialogs.plan_sheets.as_mut() {
            if dialog.tab == tab {
                dialog.state.title_blocks_of(plugin, paper, found);
            }
        }
    }

    /// The question `asked` has waited long enough: the window goes on without
    /// the answers that are missing.
    pub(in crate::app) fn on_sheet_setups_late(&mut self, asked: u64) {
        if self.plugins.sheet_questions.asked != asked {
            return;
        }
        if let Some(dialog) = self.dialogs.plan_sheets.as_mut() {
            dialog.state.stop_waiting();
        }
    }

    /// Tells `plugin` of the sheets of `request` that were just made in
    /// drawing `i`, and waits until it has drawn on them. The step that made
    /// the sheets is still open: what the plugin draws is a part of it, also
    /// when the plugin fails.
    pub(in crate::app) fn plugin_sheets_made(
        &mut self,
        i: usize,
        plugin: &str,
        request: &serde_json::Value,
    ) -> Result<(), String> {
        self.end_sheet_question(plugin);
        let tab = self.tabs[i].id;
        let mut host = HostSession::new(self, i);
        let lent = host.lend_step(plugin);
        let before = host.app.tabs[i].scene.session.current_layout.clone();
        let answer = call_sheets_made(&mut host, plugin, request);
        // What the plugin did can move the drawing to another place.
        let Some(i) = self.tabs.iter().position(|own| own.id == tab) else {
            return answer;
        };
        let mut host = HostSession::new(self, i);
        // The plugin goes to the sheets to draw on them.
        if host.app.tabs[i].scene.session.current_layout != before {
            use ocs_plugin_api::host::TableOperation::LayoutSetCurrent;
            let _ = host.table_operation(LayoutSetCurrent { name: before });
        }
        if lent {
            host.take_back_step();
        }
        self.refresh_properties();
        answer
    }
}

fn call_sheets_made(
    host: &mut HostSession<'_>,
    plugin: &str,
    request: &serde_json::Value,
) -> Result<(), String> {
    #[cfg(test)]
    if let Some(act) = TEST_SHEETS_MADE.with(|act| act.borrow_mut().take()) {
        return act(host, plugin, request);
    }
    let disabled = host.app.disabled_plugin_ids();
    let process = crate::plugin::external::with_manager(|manager| manager.process(plugin))
        .filter(|process| process.is_alive() && !disabled.contains(process.id()))
        .ok_or_else(|| crate::tf!("plugin \"{}\" is not loaded", plugin).into_owned())?;
    let answer = process.sheets_made(host, request);
    if !process.is_alive() {
        host.close_plugin_undo_groups(process.id());
    }
    answer.unwrap_or_else(|error| Err(error.to_string()))
}

/// Sends the question. None when the plugin cannot take it now.
fn begin(
    app: &OpenCADStudio,
    plugin: &str,
    tab: u64,
    paper: DVec2,
) -> Option<(Option<Arc<PluginProcess>>, Task<Message>)> {
    #[cfg(test)]
    if let Some(begun) = TEST_SHEET_PLUGINS.with(|own| own.borrow_mut().begin(plugin, paper)) {
        return begun.then(|| (None, Task::none()));
    }
    let process = crate::plugin::external::with_manager(|manager| manager.process(plugin))?;
    let index = app.tabs.iter().position(|own| own.id == tab)?;
    let request = serde_json::json!({ "paper": { "width": paper.x, "height": paper.y } });
    let (sender, wakes) = iced::futures::channel::mpsc::unbounded::<()>();
    let waker: ocs_plugin_api::process::DispatchWaker = Arc::new(move || {
        let _ = sender.unbounded_send(());
    });
    process.begin_sheet_setups(index, &request, waker).ok()?;
    let task = Task::run(wakes, |()| Message::Plugin(PluginMsg::SheetSetupsWake));
    Some((Some(process), task))
}

fn poll(
    question: &Question,
    host: Option<&mut dyn ocs_plugin_api::host::HostApi>,
) -> Option<Result<serde_json::Value, String>> {
    let Some(process) = &question.process else {
        #[cfg(test)]
        return TEST_SHEET_PLUGINS.with(|own| own.borrow_mut().answers.remove(&question.plugin));
        #[cfg(not(test))]
        return Some(Err("no process".to_owned()));
    };
    match process.poll_sheet_setups(host) {
        Ok(answer) => answer,
        Err(error) => Some(Err(error.to_string())),
    }
}

/// Ends after [`PATIENCE`].
fn patience() -> impl std::future::Future<Output = ()> {
    let (sender, waited) = iced::futures::channel::oneshot::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(PATIENCE);
        let _ = sender.send(());
    });
    async move {
        let _ = waited.await;
    }
}
