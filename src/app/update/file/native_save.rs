//! Saving a drawing to a file on disk: the questions a save asks first, the
//! copy of the drawing it takes, and the worker thread that writes it.

use super::super::util::*;
use super::*;
use crate::app::{NativeSave, PendingNativeThumbnailSave, SaveContinuation, SaveOutcome, SavePurpose};
use crate::ui::messages::SaveMsg;
use crate::ui::messages::ThumbnailCaptureMsg;

/// What a save writes, and how: all of it moves to the worker thread.
struct SaveWork {
    snapshot: document::Document,
    /// `Some` when the preview is taken anew; `true` stores it as a PNG.
    thumbnail: Option<bool>,
    capture_bounds: Option<iced::Rectangle>,
    worker_path: std::path::PathBuf,
    destination_is_current: bool,
    expected_fingerprint: Option<crate::io::edit_lock::FileFingerprint>,
    verify_reader: Option<std::fs::File>,
    /// Where the drawing lies now, for the references a move carries along.
    old_path: Option<std::path::PathBuf>,
    moves: bool,
    backup: bool,
    ifccad_session: Option<ocs_save::IfccadSession>,
}

/// What the worker thread hands back.
struct Written {
    result: Result<(), crate::io::SaveFailure>,
    refreshed_preview: Option<Option<document::Preview>>,
    own_folders: crate::io::own_folders::Carried,
    gradings_as_blocks: usize,
}

impl Written {
    fn failed(error: crate::io::SaveFailure) -> Self {
        Self {
            result: Err(error),
            refreshed_preview: None,
            own_folders: Default::default(),
            gradings_as_blocks: 0,
        }
    }
}

/// A save on its way: what was asked for and the state of the drawing the
/// copy was taken from.
struct SaveJob {
    save: PendingNativeThumbnailSave,
    job_id: u64,
    epoch: u64,
    revision: u64,
    camera_generation: u64,
    previous_autosave: Option<std::path::PathBuf>,
}

impl SaveJob {
    fn outcome(self, physical_path: Option<std::path::PathBuf>, written: Written) -> SaveOutcome {
        SaveOutcome {
            job_id: self.job_id,
            tab_id: self.save.tab_id,
            epoch: self.epoch,
            revision: self.revision,
            camera_generation: self.camera_generation,
            path: self.save.path,
            physical_path,
            version: self.save.version,
            previous_autosave: self.previous_autosave,
            set_current_path: self.save.set_current_path,
            purpose: self.save.purpose,
            continuation: self.save.continuation,
            refreshed_preview: written.refreshed_preview,
            own_folders: written.own_folders,
            gradings_as_blocks: written.gradings_as_blocks,
            result: written.result,
        }
    }

    /// Write the file on a worker thread, with the picture of the window as
    /// the preview when there is one.
    fn run(self, work: SaveWork, screenshot: Option<iced::window::Screenshot>) -> Task<Message> {
        Task::perform(
            async move {
                let physical_path = work.destination_is_current.then(|| work.worker_path.clone());
                let save = self.save.clone();
                let written = native_save_worker(move || work.write(&save, screenshot))
                    .await
                    .unwrap_or_else(Written::failed);
                self.outcome(physical_path, written)
            },
            |v0| Message::Save(SaveMsg::Finished(v0)),
        )
    }
}

impl SaveWork {
    fn write(
        mut self,
        save: &PendingNativeThumbnailSave,
        screenshot: Option<iced::window::Screenshot>,
    ) -> Written {
        let mut refreshed_preview = None;
        if let Some(png) = self.thumbnail {
            let started = iced::time::Instant::now();
            if let Some(preview) = screenshot.as_ref().and_then(|screenshot| {
                self.capture_bounds.and_then(|bounds| {
                    crate::io::thumbnail::from_screenshot(screenshot, bounds, png)
                })
            }) {
                self.snapshot.preview = Some(preview);
                refreshed_preview = Some(self.snapshot.preview.clone());
            }
            if crate::perf::enabled() {
                crate::perf_record!(
                    "[perf] save-thumbnail {:.1}ms",
                    started.elapsed().as_secs_f64() * 1000.0,
                );
            }
        }
        let mut own_folders = crate::io::own_folders::Carried::default();
        if self.moves {
            let old_folder = self.old_path.as_deref().and_then(std::path::Path::parent);
            own_folders =
                crate::io::own_folders::carry(&mut self.snapshot, old_folder, &save.path);
        }
        if save.purpose != SavePurpose::Autosave {
            crate::io::own_folders::name_beside(&mut self.snapshot, &save.path);
        }
        let logical_path = self.destination_is_current.then_some(save.path.as_path());
        let (result, gradings_as_blocks) = crate::scene::grading::count_left_as_blocks(|| {
            crate::io::save_owned_as_version_atomic(
                self.snapshot,
                &self.worker_path,
                crate::io::SaveRequest {
                    version: save.version,
                    backup: self.backup,
                    allow_loss: save.allow_conversion_loss,
                    require_new_destination: save.purpose == SavePurpose::SaveAsNew,
                    ifccad_session: self.ifccad_session.as_ref(),
                },
                self.expected_fingerprint,
                self.verify_reader,
                logical_path,
            )
        });
        if result.is_err() {
            std::mem::take(&mut own_folders).take_back();
        }
        Written { result, refreshed_preview, own_folders, gradings_as_blocks }
    }
}

/// Run a save once the picture of the window is there. The screenshot may
/// never come back (a window the compositor does not draw), so it races a
/// short timeout: whichever answers first runs the save, with or without the
/// picture. A minimized window is not read back at all: the save keeps the
/// old preview.
fn run_with_screenshot(window: iced::window::Id, job: SaveJob, work: SaveWork) -> Task<Message> {
    type Slot = std::sync::Mutex<Option<(SaveJob, SaveWork)>>;
    fn finish(slot: &Slot, screenshot: Option<iced::window::Screenshot>) -> Task<Message> {
        match slot.lock().ok().and_then(|mut run| run.take()) {
            Some((job, work)) => Task::batch([
                Task::done(Message::ThumbnailCapture(ThumbnailCaptureMsg::Finished)),
                job.run(work, screenshot),
            ]),
            None => Task::none(),
        }
    }
    let slot = std::sync::Arc::new(Slot::new(Some((job, work))));
    let (shot_slot, timeout_slot) = (slot.clone(), slot);
    let (tx, rx) = iced::futures::channel::oneshot::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        let _ = tx.send(());
    });
    Task::batch([
        crate::app::screenshot_if_drawn(window)
            .then(move |screenshot| finish(&shot_slot, screenshot)),
        Task::perform(rx, |_| ()).then(move |_| finish(&timeout_slot, None)),
    ])
}

impl OpenCADStudio {
    pub(in crate::app) fn queue_native_save(
        &mut self,
        i: usize,
        save: NativeSave,
    ) -> Task<Message> {
        let NativeSave {
            path,
            version,
            purpose,
            continuation,
            set_current_path,
            check_external_change,
        } = save;
        if self.refuse_block_test_save(i) {
            return Task::none();
        }
        // Every native write funnels here, including the close / quit
        // prompts' Save; a read-only session (possibly opened without the
        // DWG's round-trip data) must not rewrite any file.
        if self.lifecycle.read_only {
            self.command_line.push_error(
                crate::t!("Read-only session (--read-only): saving is disabled.").as_ref(),
            );
            return Task::none();
        }
        if purpose != SavePurpose::Autosave {
            self.settle_plugins(i, super::plugins_settle::Waits::Save);
        }
        let mut save = PendingNativeThumbnailSave {
            tab_id: self.tabs[i].id,
            path,
            version,
            purpose,
            continuation,
            set_current_path,
            check_external_change,
            allow_conversion_loss: std::mem::take(&mut self.save_warnings.conversion_loss_allowed),
        };
        if purpose != SavePurpose::Autosave {
            if let Some(question) = self.ask_before_save(i, &mut save) {
                return question;
            }
        }
        let capture_ready =
            self.thumbnail_capture_clean && self.pending.pending_native_thumbnail_save.is_none();
        if self.save_already_running(&save, capture_ready) {
            return Task::none();
        }
        let destination_is_current = self.tabs[i]
            .current_path
            .as_deref()
            .is_some_and(|current| native_paths_match(current, &save.path));
        if purpose != SavePurpose::Autosave && destination_is_current {
            if let Some(refused) = self.refuse_save_over_current(i, &save, capture_ready) {
                return refused;
            }
        }
        if self.wait_for_clean_capture(i, &save) {
            return Task::none();
        }
        if set_current_path
            && !destination_is_current
            && !self.lease_save_destination(i, &save, capture_ready)
        {
            return Task::none();
        }
        self.start_native_save(i, save, destination_is_current, capture_ready)
    }

    /// Ask about what the file cannot hold, or about the trial format, before
    /// a save goes on. `None` when there is nothing to ask.
    fn ask_before_save(
        &mut self,
        i: usize,
        save: &mut PendingNativeThumbnailSave,
    ) -> Option<Task<Message>> {
        if !save.allow_conversion_loss {
            let ext = save
                .path
                .extension()
                .map(|ext| ext.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            let inline = if matches!(save.purpose, SavePurpose::SaveAs | SavePurpose::SaveAsIfccad(_)) {
                self.take_save_preview(i, &ext)
            } else {
                None
            };
            let losses = self.review_save_losses(i, &save.path, &ext, save.version, inline);
            if !losses.is_empty() {
                let pending = crate::app::PendingConversionSave::Native(save.clone());
                return Some(self.ask_conversion_loss(losses, pending));
            }
            save.allow_conversion_loss = self.tabs[i].pending_review.as_ref().is_some_and(|r| !r.losses.is_empty());
        }
        if self.needs_ifccad_alpha_consent(
            i,
            save.path.extension().and_then(|e| e.to_str()).unwrap_or(""),
        ) {
            self.pending.pending_ifccad_alpha_save = Some(crate::app::PendingConversionSave::Native(save.clone()));
            self.active_modal = Some(crate::app::ModalKind::IfccadAlphaWarning);
            return Some(Task::none());
        }
        None
    }

    /// Whether the drawing is being saved already. A save asked for while an
    /// autosave runs is kept and follows it.
    fn save_already_running(
        &mut self,
        save: &PendingNativeThumbnailSave,
        capture_ready: bool,
    ) -> bool {
        let tab_id = save.tab_id;
        if self
            .pending.pending_native_thumbnail_save
            .as_ref()
            .is_some_and(|pending| pending.tab_id == tab_id)
        {
            if save.purpose != SavePurpose::Autosave {
                self.command_line
                    .push_info(crate::t!("Save already running for this drawing.").as_ref());
            }
            return true;
        }
        if !self.file_jobs.active_save_jobs.contains_key(&tab_id) {
            return false;
        }
        if save.purpose != SavePurpose::Autosave && self.autosave_is_running(tab_id) {
            // The autosave writes only the recovery copy.
            self.file_jobs.saves_after_autosave.insert(tab_id, save.clone());
        } else if save.purpose != SavePurpose::Autosave {
            self.command_line
                .push_info(crate::t!("Save already running for this drawing.").as_ref());
        }
        if capture_ready {
            self.thumbnail_capture_clean = false;
        }
        true
    }

    /// Why the drawing's own file must not be written over: it was opened by
    /// recovery and asks for a new file, or another editor holds its lock.
    fn refuse_save_over_current(
        &mut self,
        i: usize,
        save: &PendingNativeThumbnailSave,
        capture_ready: bool,
    ) -> Option<Task<Message>> {
        if self.tabs[i].recovery_save_as_required {
            self.command_line
                .push_error_once(crate::tr!("recovery", "save-new-file-required").as_ref());
            self.restore_failed_save_continuation(save.continuation, i);
            self.active_tab = i;
            self.save_dialog.save_dialog_for_unsaved = save.continuation != SaveContinuation::None;
            if capture_ready {
                self.thumbnail_capture_clean = false;
            }
            return Some(self.open_save_dialog_window(i));
        }
        // Whoever had the drawing open may have closed it since; what they
        // saved is found by the check for outside changes.
        if self.tabs[i].edit_lock_conflict {
            if let Err(error) = self.retry_native_edit_guard(i, &save.path) {
                self.refuse_locked_save(i, save, error, capture_ready);
                return Some(Task::none());
            }
        }
        None
    }

    /// Say that the file is held by another editor, and offer to try again.
    fn refuse_locked_save(
        &mut self,
        i: usize,
        save: &PendingNativeThumbnailSave,
        error: String,
        capture_ready: bool,
    ) {
        self.command_line.push_error_once(
            crate::tf!(
                "Unable to save \"{}\": {error}",
                save.path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| save.path.display().to_string())
            )
            .as_ref(),
        );
        self.pending.pending_save_failure = Some(crate::app::PendingSaveFailure {
            tab_id: save.tab_id,
            path: save.path.clone(),
            version: save.version,
            purpose: save.purpose,
            continuation: save.continuation,
            set_current_path: save.set_current_path,
            error,
            in_use: true,
        });
        self.restore_failed_save_continuation(save.continuation, i);
        self.active_modal = Some(crate::app::ModalKind::FileInUse);
        if capture_ready {
            self.thumbnail_capture_clean = false;
        }
    }

    /// Whether the save waits for a frame without windows over the drawing,
    /// so that its preview shows the drawing alone.
    fn wait_for_clean_capture(&mut self, i: usize, save: &PendingNativeThumbnailSave) -> bool {
        let waits = save.purpose != SavePurpose::Autosave
            && i == self.active_tab
            && !self.thumbnail_capture_clean
            && self.windows.main_window.is_some()
            && crate::ui::wrap_bar::dropdown_bounds(crate::app::view::VIEWPORT_CAPTURE_BOUNDS_ID)
                .is_some();
        if waits {
            self.pending.pending_native_thumbnail_save = Some(save.clone());
            self.thumbnail_capture_clean = true;
        }
        waits
    }

    /// Take the edit lock of a new destination. `false` when another editor
    /// holds it and the save stops here.
    fn lease_save_destination(
        &mut self,
        i: usize,
        save: &PendingNativeThumbnailSave,
        capture_ready: bool,
    ) -> bool {
        match crate::io::edit_lock::EditLease::acquire(&save.path) {
            Ok(lease) => {
                self.pending.pending_save_leases.insert(save.tab_id, lease);
            }
            Err(crate::io::edit_lock::EditLeaseError::Locked(error)) => {
                self.refuse_locked_save(i, save, error, capture_ready);
                return false;
            }
            Err(crate::io::edit_lock::EditLeaseError::Unavailable(error)) => {
                self.command_line.push_info(
                    crate::tf!("{error}. External-change checks remain active.").as_ref(),
                );
            }
        }
        true
    }

    /// Take a copy of the drawing and hand it to the worker thread.
    fn start_native_save(
        &mut self,
        i: usize,
        save: PendingNativeThumbnailSave,
        destination_is_current: bool,
        capture_ready: bool,
    ) -> Task<Message> {
        let autosave = save.purpose == SavePurpose::Autosave;
        let epoch = self.tabs[i].scene.drawing_epoch();
        let revision = self.tabs[i].edit_revision;
        let camera_generation = self.tabs[i].scene.epochs.camera_generation;
        // A DXF's THUMBNAILIMAGE is a bitmap; a DWG from 2013 on stores a PNG.
        let dxf = save.path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dxf"));
        let thumbnail = (!autosave && i == self.active_tab)
            .then_some(save.version >= document::DxfVersion::AC1027 && !dxf);
        let capture_bounds = thumbnail.and_then(|_| {
            crate::ui::wrap_bar::dropdown_bounds(crate::app::view::VIEWPORT_CAPTURE_BOUNDS_ID)
        });
        let old_path = self.tabs[i].current_path.clone();
        // Inside the snapshot only: the open drawing follows once it is saved.
        // A recovery copy lies in another folder and is opened from there. One
        // of a drawing that has no folder yet keeps its full paths.
        let moves = if autosave { old_path.is_some() } else { !destination_is_current };
        let snapshot = self.save_snapshot(i, &save, moves);

        self.save_dialog.save_job_serial = self.save_dialog.save_job_serial.wrapping_add(1);
        let job_id = self.save_dialog.save_job_serial;
        self.file_jobs.active_save_jobs.insert(save.tab_id, job_id);
        if autosave {
            self.file_jobs.autosave_jobs.insert(job_id);
        }
        let previous_autosave = (!autosave).then(|| self.autosave_target(i));
        let backup = !autosave && self.prefs.backup_on_save;
        let verification = if save.check_external_change && !autosave {
            self.verify_save_destination(i, &save, destination_is_current)
        } else {
            Ok((None, None))
        };
        let job = SaveJob { save, job_id, epoch, revision, camera_generation, previous_autosave };
        let (expected_fingerprint, verify_reader) = match verification {
            Ok(verification) => verification,
            Err(error) => {
                if capture_ready {
                    self.thumbnail_capture_clean = false;
                }
                return Task::perform(
                    async move { job.outcome(None, Written::failed(error)) },
                    |v0| Message::Save(SaveMsg::Finished(v0)),
                );
            }
        };
        // Resolve only the writer's path. The logical path below remains the
        // reference base and the path installed on successful completion.
        let worker_path = if destination_is_current {
            std::fs::canonicalize(&job.save.path).unwrap_or_else(|_| job.save.path.clone())
        } else {
            job.save.path.clone()
        };
        let work = SaveWork {
            snapshot,
            thumbnail,
            capture_bounds,
            worker_path,
            destination_is_current,
            expected_fingerprint,
            verify_reader,
            old_path,
            moves,
            backup,
            ifccad_session: self.ifccad_session_for(i, &job.save),
        };
        let capture_window = thumbnail.and(capture_bounds).and(self.windows.main_window);
        match capture_window {
            Some(window) => run_with_screenshot(window, job, work),
            None => {
                self.thumbnail_capture_clean = false;
                job.run(work, None)
            }
        }
    }

    /// The copy of the drawing a save writes, its references pointing to
    /// their files from the new folder when the drawing `moves`.
    fn save_snapshot(
        &self,
        i: usize,
        save: &PendingNativeThumbnailSave,
        moves: bool,
    ) -> document::Document {
        let purpose = save.purpose;
        let clone_started = iced::time::Instant::now();
        let mut snapshot = self.tabs[i].document_for_save();
        if moves {
            crate::io::xref::move_references(
                &mut snapshot,
                &self.tabs[i].xref_relative_on_save,
                self.tabs[i].current_path.as_deref(),
                &save.path,
            );
        }
        let clone_ms = clone_started.elapsed().as_secs_f64() * 1000.0;
        if crate::perf::enabled() {
            crate::perf_record!(
                "[perf] save-snapshot {:.1}ms entities={} objects={} purpose={purpose:?}",
                clone_ms,
                snapshot.entities().count(),
                snapshot.objects.len(),
            );
        }
        snapshot
    }

    /// Check that nobody changed the destination since it was read.
    fn verify_save_destination(
        &mut self,
        i: usize,
        save: &PendingNativeThumbnailSave,
        destination_is_current: bool,
    ) -> Result<
        (
            Option<crate::io::edit_lock::FileFingerprint>,
            Option<std::fs::File>,
        ),
        crate::io::SaveFailure,
    > {
        let expected = if destination_is_current {
            self.tabs[i].disk_fingerprint.clone()
        } else {
            None
        };
        let lease = match self.pending.pending_save_leases.get_mut(&save.tab_id) {
            Some(lease) => Some(lease),
            None if destination_is_current => self.tabs[i].edit_lease.as_mut(),
            None => None,
        };
        Self::native_save_verification(&save.path, lease, expected)
    }

    /// The drawing's IFC/CAD session with the storage and the losses the user
    /// agreed to for this save.
    fn ifccad_session_for(
        &self,
        i: usize,
        save: &PendingNativeThumbnailSave,
    ) -> Option<ocs_save::IfccadSession> {
        let mut ifccad_session = self.tabs[i].ifccad_session.clone();
        if let SavePurpose::SaveAsIfccad(storage) = save.purpose {
            ifccad_session.get_or_insert_with(Default::default).set_storage(storage);
        }
        if save.allow_conversion_loss {
            if let (Some(session), Some(review)) = (&mut ifccad_session, &self.tabs[i].pending_review) {
                if review.destination == save.path && review.version == save.version {
                    session.set_reviewed_losses(review.losses.clone());
                }
            }
        }
        ifccad_session
    }
}
