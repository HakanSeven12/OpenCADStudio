//! Drawing views worked out off the UI thread.
//!
//! The hidden lines of a body of thousands of faces take seconds to minutes. In interactive
//! use the window no longer waits for them: the solids are copied, a thread draws the views
//! from the copies, and the drawing is changed only once they are ready, as one undo step.
//!
//! A view that a command places is worked out while [`WaitCommand`] is the active command. That
//! command owns the job's [`CancelOnDrop`], so the job is cancelled however the command ends:
//! Esc, another command, UNDO, a closed drawing. The update when a layout opens has no command;
//! the drawing's tab owns its cancel, and a newer update replaces it.
//!
//! A script, automation, a headless run and the web version, which starts no threads, read the
//! views as soon as the command returns, so there they are drawn at once as before.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::Arc;

use super::*;
use crate::app::background_jobs::JobGuard;
use crate::ui::messages::BackgroundMsg;

/// Commands that put the layouts on paper or in a file: they wait for the views that are
/// being brought up to date.
const NEEDS_THE_VIEWS: &[&str] = &[
    "PLOT",
    "PREVIEW",
    "PUBLISH",
    "EXPORT",
    "EXPORTPDF",
    "EXPORTLAYOUT",
    "EXPORTTOAUTOCAD",
];

/// Cancels the job it belongs to when it is dropped.
pub(in crate::app) struct CancelOnDrop(Arc<AtomicBool>);

impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// The update of a drawing's views that runs since a layout opened, kept by its tab.
pub(in crate::app) struct AutoUpdate {
    /// The document generation, edit revision and geometry epoch the solids were copied at.
    seen: (u64, u64, u64),
    _cancel: CancelOnDrop,
}

/// What a job is for.
enum Purpose {
    /// The view `spec` that `request` places.
    Place { request: Request, spec: Box<ViewSpec> },
    /// VIEWUPDATE.
    Update,
    /// The update when a layout opens.
    Auto { seen: (u64, u64, u64) },
}

/// What a job worked out.
enum Outcome {
    View(Box<Drawn>),
    Update(Vec<UpdatedView>),
    /// The thread stopped without a result.
    Failed(String),
}

type Work = Box<dyn FnOnce(&(dyn Fn() -> bool + Sync)) -> Outcome + Send>;

/// A job drawing views on a thread, as the UI thread follows it.
pub(crate) struct ViewJob {
    tab_id: u64,
    generation: u64,
    purpose: Purpose,
    cancel: Arc<AtomicBool>,
    feed: Receiver<Outcome>,
    /// The result, kept while the drawing cannot take it yet.
    ready: Option<Outcome>,
    /// Lists the job in the status bar, and keeps the window waking, until the views are in.
    _listed: JobGuard,
}

#[cfg(test)]
impl ViewJob {
    pub(super) fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }
}

/// The active command while a view is worked out. It takes no input; it ends when the view is
/// ready, and the view is cancelled when it ends before.
struct WaitCommand {
    name: &'static str,
    _cancel: CancelOnDrop,
}

impl CadCommand for WaitCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        crate::tf!(
            "{}  Drawing the view in the background (Esc cancels)",
            self.name
        )
        .into_owned()
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::NeedPoint
    }
}

impl OpenCADStudio {
    /// Whether the views may be worked out while the window goes on: someone is at the window,
    /// and nothing that follows on the same line or in a script waits for them.
    fn draws_views_in_background(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let tab = &self.tabs[self.active_tab];
            self.solids_mesh_in_background()
                && self.fed_lines == 0
                && tab.pending_pause_tokens.is_none()
                && tab.after_pause.is_none()
        }
        #[cfg(target_arch = "wasm32")]
        {
            false
        }
    }

    /// What the view `spec` that `request` places shows: `drawn` when that is this very view.
    /// Otherwise it is drawn now, or in the background; then the error is the task to return,
    /// and the request comes back with the view once it is ready.
    pub(super) fn drawn_or_waiting(
        &mut self,
        i: usize,
        name: &'static str,
        spec: &ViewSpec,
        drawn: Option<Drawn>,
        request: impl FnOnce() -> Request,
    ) -> Result<Contents, Task<Message>> {
        if let Some(drawn) = drawn.filter(|drawn| drawn.spec == *spec) {
            return Ok(drawn.contents);
        }
        let model = self.view_model(i, spec);
        if !self.draws_views_in_background() {
            return Ok(draw_view(&model, spec, &|| false));
        }
        let (wanted, purpose) = (
            spec.clone(),
            Purpose::Place {
                request: request(),
                spec: Box::new(spec.clone()),
            },
        );
        let work: Work = Box::new(move |cancel| {
            let contents = draw_view(&model, &wanted, cancel);
            Outcome::View(Box::new(Drawn {
                spec: wanted,
                contents,
            }))
        });
        Err(self.wait_for_views(i, name, purpose, work))
    }

    /// VIEWUPDATE in the background, with its command waiting; `None` where the views are to
    /// be drawn at once.
    pub(super) fn start_views_update(&mut self, i: usize) -> Option<Task<Message>> {
        if !self.draws_views_in_background() || self.placed_views(i).is_empty() {
            return None;
        }
        // It draws every view, so an update running since a layout opened is not needed.
        self.tabs[i].drawing_views_update = None;
        let update = self.views_update(i, true);
        let work: Work = Box::new(move |cancel| Outcome::Update(update.run(cancel)));
        Some(self.wait_for_views(i, "VIEWUPDATE", Purpose::Update, work))
    }

    /// The update when a layout opens, in the background; whether it runs there.
    pub(super) fn start_auto_update(&mut self, i: usize) -> Option<Task<Message>> {
        if !self.draws_views_in_background() {
            return None;
        }
        let tab = &self.tabs[i];
        let seen = (
            tab.document_generation,
            tab.edit_revision,
            tab.scene.epochs.geometry_epoch,
        );
        if let Some(running) = &tab.drawing_views_update {
            if running.seen.0 == seen.0 && !self.model_changed_since(i, running.seen.2) {
                return Some(Task::none());
            }
        }
        let update = self.views_update(i, false);
        let work: Work = Box::new(move |cancel| Outcome::Update(update.run(cancel)));
        let (cancel, task) = self.start_view_job(i, Purpose::Auto { seen }, work);
        // The one it replaces is dropped here, which cancels it.
        self.tabs[i].drawing_views_update = Some(AutoUpdate {
            seen,
            _cancel: cancel,
        });
        Some(task)
    }

    fn wait_for_views(
        &mut self,
        i: usize,
        name: &'static str,
        purpose: Purpose,
        work: Work,
    ) -> Task<Message> {
        let (cancel, task) = self.start_view_job(i, purpose, work);
        let command = WaitCommand {
            name,
            _cancel: cancel,
        };
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        Task::batch([task, self.finish_dispatch(name)])
    }

    /// Run `work` on a thread of its own. The task wakes the window as soon as it ends.
    fn start_view_job(
        &mut self,
        i: usize,
        purpose: Purpose,
        work: Work,
    ) -> (CancelOnDrop, Task<Message>) {
        let cancel = Arc::new(AtomicBool::new(false));
        let (sender, feed) = std::sync::mpsc::channel();
        let (wake, woken) = iced::futures::channel::oneshot::channel::<()>();
        let cancelled = Arc::clone(&cancel);
        let spawned = std::thread::Builder::new()
            .name("drawing-views".into())
            .spawn(move || {
                let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    crate::par::background(|| work(&|| cancelled.load(Ordering::Relaxed)))
                }))
                .unwrap_or_else(|_| {
                    Outcome::Failed(crate::t!("the view could not be worked out").into_owned())
                });
                let _ = sender.send(outcome);
                let _ = wake.send(());
            });
        if let Err(error) = spawned {
            // The feed is closed: the job ends as failed.
            log::warn!("drawing views: no thread ({error})");
        }
        self.file_jobs.drawing_views.push(ViewJob {
            tab_id: self.tabs[i].id,
            generation: self.tabs[i].document_generation,
            purpose,
            cancel: Arc::clone(&cancel),
            feed,
            ready: None,
            _listed: crate::app::background_jobs::register(
                crate::t!("Drawing Views").into_owned(),
                None,
            ),
        });
        let task = Task::perform(woken, |_| Message::Background(BackgroundMsg::JobsPulse));
        (CancelOnDrop(cancel), task)
    }

    /// Put the views the jobs have finished into their drawings.
    pub(in crate::app) fn pump_drawing_views(&mut self) -> Task<Message> {
        if self.file_jobs.drawing_views.is_empty() {
            return Task::none();
        }
        let mut tasks = Vec::new();
        for mut job in std::mem::take(&mut self.file_jobs.drawing_views) {
            let tab = self
                .tabs
                .iter()
                .position(|t| t.id == job.tab_id && t.document_generation == job.generation);
            let Some(i) = tab else {
                // Its drawing was closed or replaced.
                job.cancel.store(true, Ordering::Relaxed);
                continue;
            };
            if job.cancel.load(Ordering::Relaxed) {
                continue;
            }
            if matches!(job.purpose, Purpose::Auto { .. }) && self.placed_views(i).is_empty() {
                // The views were erased or undone since: nothing is left to update.
                self.tabs[i].drawing_views_update = None;
                continue;
            }
            if job.ready.is_none() {
                job.ready = match job.feed.try_recv() {
                    Ok(outcome) => Some(outcome),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => Some(Outcome::Failed(
                        crate::t!("the view could not be worked out").into_owned(),
                    )),
                };
            }
            match job.ready.take() {
                Some(outcome) if self.takes_views(i, &job.purpose) => {
                    tasks.push(self.finish_view_job(i, job.purpose, outcome));
                }
                ready => {
                    job.ready = ready;
                    self.file_jobs.drawing_views.push(job);
                }
            }
        }
        Task::batch(tasks)
    }

    /// Whether drawing `i` can take finished views now. It must be the current one; a command
    /// parked by a transparent zoom gets its view when it is back; and the update of a layout
    /// that opened does not change the drawing under a command, a grip or a text editor.
    fn takes_views(&self, i: usize, purpose: &Purpose) -> bool {
        let tab = &self.tabs[i];
        i == self.active_tab
            && tab.suspended_cmd.is_none()
            && (!matches!(purpose, Purpose::Auto { .. })
                || (tab.active_cmd.is_none()
                    && tab.active_grip.is_none()
                    && self.text_inline.is_none()
                    && self.mtext_editor.is_none()))
    }

    fn finish_view_job(&mut self, i: usize, purpose: Purpose, outcome: Outcome) -> Task<Message> {
        match purpose {
            Purpose::Place { request, spec } => {
                let drawn = match outcome {
                    Outcome::View(drawn) => *drawn,
                    Outcome::Failed(error) => Drawn {
                        spec: *spec,
                        contents: Err(error),
                    },
                    Outcome::Update(_) => return Task::none(),
                };
                self.apply_cmd_result(hand_over_drawn(request, Some(drawn)))
            }
            Purpose::Update => {
                let views = match outcome {
                    Outcome::Update(views) => Ok(views),
                    Outcome::Failed(error) => Err(error),
                    Outcome::View(_) => return Task::none(),
                };
                self.apply_cmd_result(hand_over(Request::Update { views }))
            }
            Purpose::Auto { seen } => {
                self.tabs[i].drawing_views_update = None;
                let model_as_copied = !self.model_changed_since(i, seen.2);
                let result = match outcome {
                    Outcome::Update(views) => self.apply_views_update(i, views, false),
                    Outcome::Failed(error) => Err(error),
                    Outcome::View(_) => return Task::none(),
                };
                self.report_auto_update(result);
                if model_as_copied {
                    // The views' own blocks are no reason to compare them again.
                    self.remember_views_seen(i);
                } else {
                    // As of the copy: the edit made since is found when a layout opens next.
                    self.tabs[i].drawing_views_seen = Some(seen);
                }
                Task::none()
            }
        }
    }

    /// Before a command that reads the layouts: bring the views up to date now where that is
    /// still running in the background.
    pub(in crate::app) fn finish_drawing_views_before(&mut self, cmd: &str) {
        let i = self.active_tab;
        if self
            .tabs
            .get(i)
            .is_none_or(|tab| tab.drawing_views_update.is_none())
            || !NEEDS_THE_VIEWS.contains(&crate::app::commands::command_word(cmd).as_str())
        {
            return;
        }
        self.tabs[i].drawing_views_update = None;
        let result = self.update_drawing_views(i, false);
        self.report_auto_update(result);
        self.remember_views_seen(i);
    }
}
