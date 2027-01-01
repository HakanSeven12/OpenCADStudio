//! Export Selected Layouts to Model: each layout is written to a drawing of
//! its own, all in one folder.
//!
//! A large drawing takes seconds to minutes for each layout. They are written
//! one after another on a worker, from a copy of the drawing as it was at the
//! start, so the window stays usable.

use super::export_layout::{export_layout, is_open_drawing, write_drawing};
use super::*;
use crate::app::tool_form::ToolForm;
use crate::scene::LayoutSetup;
use crate::ui::messages::LayoutMsg;
use ocs_plugin_api::dialog::{DialogControl, DialogDef};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The worker's name in the status bar and in the report of a fault.
pub(in crate::app) const EXPORT_LAYOUTS_TASK: &str = "EXPORTLAYOUT";

#[derive(Default)]
pub(in crate::app) struct ExportState {
    /// What waits for the answer whether files are replaced.
    asked: Option<(u64, Vec<Job>)>,
    run: Option<Run>,
}

struct Job {
    layout: String,
    path: PathBuf,
    /// The file is there, and the user agreed to replace it.
    replace: bool,
}

/// The notes of a layout that was written, or why it was not.
type Written = Result<Vec<String>, String>;
type Slot = Arc<Mutex<Option<Written>>>;

struct Run {
    source: Arc<(document::Document, LayoutSetup)>,
    waiting: VecDeque<Job>,
    /// The layout the worker has, and where it puts the result.
    current: Option<(Job, Slot)>,
    total: usize,
    done: usize,
    written: usize,
}

/// `source` after the layout has opened, which gives a layout that was never
/// opened its page setup and its first viewport.
fn opened(source: &document::Document, setup: &LayoutSetup, layout: &str) -> document::Document {
    let mut scene = crate::scene::Scene::new();
    scene.session.document = source.clone();
    scene.sync_annotation_scale_from_header();
    scene.layout_setup = setup.clone();
    scene.set_current_layout(layout.to_string());
    scene.restore_saved_camera();
    scene.session.document
}

impl OpenCADStudio {
    /// Asks for the folder. The web version has none: each file is a download.
    pub(in crate::app) fn export_layouts(&mut self, layouts: Vec<String>) -> Task<Message> {
        if !self.can_export_layouts() {
            return Task::none();
        }
        let tab = &self.tabs[self.active_tab];
        let id = tab.id;
        let to = move |folder| {
            Message::Layout(LayoutMsg::ExportTo {
                tab: id,
                layouts,
                folder,
            })
        };
        #[cfg(target_arch = "wasm32")]
        return Task::done(to(PathBuf::new()));
        #[cfg(not(target_arch = "wasm32"))]
        {
            let beside = tab.current_path.as_ref().and_then(|path| path.parent());
            let beside = beside.map(std::path::Path::to_path_buf);
            Task::perform(
                async move {
                    let mut dialog = crate::sys::file_dialog()
                        .set_title(crate::t!("Select Output Folder").as_ref());
                    if let Some(folder) = beside {
                        dialog = dialog.set_directory(folder);
                    }
                    let picked = dialog.pick_folder().await;
                    picked.map(|folder| crate::sys::handle_path(&folder))
                },
                |picked| picked.map_or(Message::Noop, to),
            )
        }
    }

    fn can_export_layouts(&mut self) -> bool {
        if self.lifecycle.read_only {
            self.command_line.push_error(
                crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
            );
            return false;
        }
        if self.dialogs.layout_export.run.is_some() {
            self.command_line
                .push_error(crate::t!("EXPORTLAYOUT is still running.").as_ref());
            return false;
        }
        true
    }

    /// Starts the export, or first asks about the files that are there.
    pub(in crate::app) fn export_layouts_to(
        &mut self,
        tab: u64,
        layouts: Vec<String>,
        folder: PathBuf,
    ) -> Task<Message> {
        // Another drawing may have come to the front while the folder was picked.
        let Some(i) = self.tabs.iter().position(|open| open.id == tab) else {
            return Task::none();
        };
        if !self.can_export_layouts() {
            return Task::none();
        }
        let path = self.tabs[i].current_path.as_ref();
        let drawing = path.and_then(|path| path.file_stem()).map_or_else(
            || "Drawing".into(),
            |name| name.to_string_lossy().into_owned(),
        );
        let labels: Vec<String> = layouts
            .iter()
            .map(|layout| format!("{drawing}_{layout}"))
            .collect();
        let files = ocs_commands::output::multiplot::unique_file_names(&labels, "dwg");
        let jobs: Vec<Job> = layouts
            .into_iter()
            .zip(files)
            .map(|(layout, file)| {
                let path = folder.join(file);
                // A drawing that is open is refused later, whatever the answer.
                let replace = path.exists() && !is_open_drawing(self, &path);
                Job {
                    layout,
                    path,
                    replace,
                }
            })
            .collect();
        let there: Vec<String> = jobs
            .iter()
            .filter(|job| job.replace)
            .filter_map(|job| job.path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        if there.is_empty() {
            return self.start_layout_export(i, jobs);
        }
        let mut def = DialogDef::new(crate::t!("Export Layouts to Model"))
            .with_control(DialogControl::InfoText {
                text: crate::t!("These files are there already. Replace them?").into_owned(),
                align_h: None,
            })
            .with_control(DialogControl::ListBox {
                id: "files".into(),
                label: String::new(),
                options: there,
                default_selected: Vec::new(),
                multi_select: false,
                height: Some(140.0),
            });
        def.submit_label = crate::t!("Replace").into_owned();
        def.cancel_label = crate::t!("Cancel").into_owned();
        self.dialogs.layout_export.asked = Some((tab, jobs));
        self.open_tool_form(
            def,
            ToolForm {
                event: |_, _| Task::none(),
                accept: |app, _| app.replace_exported_layouts(),
            },
        );
        Task::none()
    }

    fn replace_exported_layouts(&mut self) -> Task<Message> {
        let Some((tab, jobs)) = self.dialogs.layout_export.asked.take() else {
            return Task::none();
        };
        // Another drawing may be in front by now.
        match self.tabs.iter().position(|open| open.id == tab) {
            Some(i) if self.can_export_layouts() => self.start_layout_export(i, jobs),
            _ => Task::none(),
        }
    }

    /// `i`: the drawing of the layouts.
    fn start_layout_export(&mut self, i: usize, jobs: Vec<Job>) -> Task<Message> {
        // As before the command for one layout: it reads every solid and view.
        let in_front = std::mem::replace(&mut self.active_tab, i);
        self.finish_all_pending_history();
        #[cfg(not(target_arch = "wasm32"))]
        self.finish_deferred_meshes_before(EXPORT_LAYOUTS_TASK);
        self.finish_drawing_views_before(EXPORT_LAYOUTS_TASK);
        self.active_tab = in_front;
        let scene = &self.tabs[i].scene;
        self.dialogs.layout_export.run = Some(Run {
            source: Arc::new((scene.session.document.clone(), scene.layout_setup.clone())),
            total: jobs.len(),
            waiting: jobs.into(),
            current: None,
            done: 0,
            written: 0,
        });
        self.export_next_layout()
    }

    /// Takes the finished file and starts the next.
    pub(in crate::app) fn export_next_layout(&mut self) -> Task<Message> {
        let Some(mut run) = self.dialogs.layout_export.run.take() else {
            return Task::none();
        };
        if let Some((job, slot)) = run.current.take() {
            let written = slot.lock().ok().and_then(|mut slot| slot.take());
            self.report_exported(&mut run, &job, written.unwrap_or(Err(String::new())));
        }
        while let Some(job) = run.waiting.pop_front() {
            // Looked at again: minutes may have passed since the question.
            let refused = if is_open_drawing(self, &job.path) {
                Some(crate::t!("that drawing is open"))
            } else if job.path.exists() && !job.replace {
                Some(crate::tf!("{} already exists.", job.path.display()))
            } else {
                None
            };
            if let Some(why) = refused {
                self.report_exported(&mut run, &job, Err(why.into_owned()));
                continue;
            }
            let slot = Slot::default();
            let (source, result) = (Arc::clone(&run.source), Arc::clone(&slot));
            let (layout, path) = (job.layout.clone(), job.path.clone());
            run.current = Some((job, slot));
            self.dialogs.layout_export.run = Some(run);
            let work = move || {
                let (document, setup) = &*source;
                let written = export_layout(&opened(document, setup, &layout), &layout)
                    .and_then(|(made, notes)| write_drawing(made, &path).map(|()| notes));
                if let Ok(mut result) = result.lock() {
                    *result = Some(written);
                }
            };
            return crate::app::update::background_task(EXPORT_LAYOUTS_TASK, work, |()| {
                Message::Layout(LayoutMsg::ExportStep)
            });
        }
        let (written, total) = (run.written, run.total);
        self.command_line
            .push_output(crate::tf!("EXPORTLAYOUT: {written} of {total} layouts written").as_ref());
        Task::none()
    }

    /// The worker stopped with a fault, so no [`LayoutMsg::ExportStep`] comes.
    pub(in crate::app) fn layout_export_broke_off(&mut self, detail: String) -> Task<Message> {
        if let Some((_, slot)) = self
            .dialogs
            .layout_export
            .run
            .as_ref()
            .and_then(|run| run.current.as_ref())
        {
            if let Ok(mut slot) = slot.lock() {
                *slot = Some(Err(detail));
            }
        }
        self.export_next_layout()
    }

    fn report_exported(&mut self, run: &mut Run, job: &Job, written: Written) {
        run.done += 1;
        let place = format!("{}/{}", run.done, run.total);
        let (layout, name) = (&job.layout, job.path.display());
        match written {
            Ok(notes) => {
                run.written += 1;
                let text = crate::tf!("EXPORTLAYOUT: layout {layout} written to {name}");
                self.command_line.push_output(&format!("{place}  {text}"));
                for note in notes {
                    self.command_line.push_warning(&format!("    {note}"));
                }
            }
            Err(error) => {
                let text = crate::tf!("EXPORTLAYOUT: {name} was not written: {error}");
                self.command_line.push_error(&format!("{place}  {text}"));
            }
        }
    }
}
