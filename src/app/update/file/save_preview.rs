//! Save As review. Never write a file or change preservation state here.
use super::*;
use crate::app::{SavePreview, SaveReview};
use crate::ui::messages::SaveMsg;

impl crate::app::SaveDialogState {
    pub(in crate::app) fn versions(family: &str) -> impl Iterator<Item = &'static str> + '_ {
        crate::io::SAVE_FORMAT_OPTIONS.iter()
            .filter_map(|entry| entry.split_once(' '))
            .filter(move |(kind, _)| *kind == family)
            .map(|(_, version)| version)
    }
}

impl OpenCADStudio {
    pub(in crate::app) fn preview_owner(&self, i: usize) -> (u64, u64, u64) {
        let tab = &self.tabs[i];
        (tab.id, tab.document_generation, tab.edit_revision)
    }

    pub(in crate::app) fn refresh_save_preview(&mut self, i: usize) -> Task<Message> {
        let format = &self.save_dialog.save_dialog_format;
        let (ext, version) = crate::io::parse_save_format(format);
        if matches!(ext, "dwg" | "dxf") {
            if let Some((_, year)) = format.split_once(' ') {
                self.save_dialog.cad_version = year.into();
            }
        }
        let request = self.save_dialog.preview.request.wrapping_add(1);
        self.save_dialog.preview = SavePreview {
            request,
            owner: Some(self.preview_owner(i)),
            ..Default::default()
        };
        let tab = &self.tabs[i];
        let doc = &tab.scene.session.document;
        if let Some(format) = ocs_save::external_format(ext) {
            // A new IFCCAD file uses the same preserving exporter as the
            // writer. No need to encode JSON just to obtain diagnostics.
            self.save_dialog.preview.pending = true;
            let snapshot = tab.document_for_save();
            let session = tab.ifccad_session.clone().unwrap_or_default();
            let check = move || {
                let prepared = crate::io::prepare_document_for_save(snapshot, version);
                ocs_save::external_losses_for_edit(&prepared, format, Some(&session))
            };
            let task = Task::perform(
                async move {
                    #[cfg(not(target_arch = "wasm32"))]
                    {
                        native_save_worker(check).await.map_err(|e| e.to_string())?
                    }
                    #[cfg(target_arch = "wasm32")]
                    {
                        check()
                    }
                },
                move |result| Message::Save(SaveMsg::DialogPreviewReady(request, result)),
            );
            return task;
        }
        if let Some(session) = &tab.ifccad_session {
            self.save_dialog.preview.error = session.check_destination(doc, ext).err();
        }
        let mut losses = self.conversion_losses_to_confirm(i, ext, version).unwrap_or_default();
        // For a DXF the losses above already name the objects it cannot hold.
        let dropped = if ext == "dxf" { 0 } else { crate::io::dropped_on_save_count(doc, version, false) };
        if dropped > 0 {
            losses.insert(0, crate::tr!("ifccad-ui", "dropped", count = dropped.to_string()));
            if let Some(source) = doc.dwg_source_version {
                let label = crate::io::format_for_version(source, false);
                if crate::io::parse_save_format(&label).1 == source
                    && crate::io::dropped_on_save_count(doc, source, false) < dropped
                {
                    self.save_dialog.preview.source_format = Some(label);
                }
            }
        }
        self.save_dialog.preview.losses = losses;
        Task::none()
    }

    pub(in crate::app) fn finish_save_preview(
        &mut self,
        request: u64,
        result: Result<Vec<String>, String>,
    ) -> Task<Message> {
        let preview = &self.save_dialog.preview;
        if request != preview.request || !preview.pending {
            return Task::none();
        }
        let Some(i) = self.tabs.iter().position(|tab| Some(tab.id) == preview.owner.map(|o| o.0)) else {
            return Task::none();
        };
        if preview.owner != Some(self.preview_owner(i)) {
            return self.refresh_save_preview(i);
        }
        let preview = &mut self.save_dialog.preview;
        preview.pending = false;
        match result {
            Ok(messages) => preview.losses = messages,
            Err(error) => preview.error = Some(error),
        }
        Task::none()
    }

    /// The OS picker may have been cancelled or the focused drawing replaced.
    /// Consume the review once, only for the target it was shown for.
    pub(in crate::app) fn take_save_preview(&mut self, i: usize, ext: &str) -> Option<Vec<String>> {
        let owner = self.preview_owner(i);
        let state = &mut self.save_dialog;
        let preview = &mut state.preview;
        if !std::mem::take(&mut preview.confirmed)
            || preview.owner != Some(owner)
            || crate::io::parse_save_format(&state.save_dialog_format).0 != ext
        {
            return None;
        }
        if ocs_save::is_ifccad_extension(ext) {
            self.prefs.ifccad_notice_accepted = true;
        }
        Some(std::mem::take(&mut preview.losses))
    }

    /// For an ordinary re-save, show only new messages. Keep the entire
    /// current set for the writer and replace the baseline on success.
    pub(in crate::app) fn review_save_losses(
        &mut self,
        i: usize,
        path: &std::path::Path,
        ext: &str,
        version: document::DxfVersion,
        inline: Option<Vec<String>>,
    ) -> Vec<String> {
        let reviewed = inline.is_some();
        // A converter finds its losses by converting, seconds of work on a
        // large drawing. On the desktop that is once, on the writer's thread:
        // it writes nothing on a loss not seen before, and the save asks then.
        let found_by_writer =
            !reviewed && cfg!(not(target_arch = "wasm32")) && ocs_save::external_format(ext).is_some();
        let losses = match inline {
            Some(losses) => losses,
            None if found_by_writer => Vec::new(),
            None => {
                let mut losses = self.conversion_losses_to_confirm(i, ext, version).unwrap_or_default();
                // The Save dialog asks about these itself; SAVEAS typed with a
                // path has only this question (#5852).
                if matches!(ext, "dwg" | "dwt") && !self.save_warnings.aec_drop_acknowledged {
                    let document = &self.tabs[i].scene.session.document;
                    let dropped = crate::io::dropped_on_save(document, version, false);
                    losses.extend(crate::io::dropped_by_type(&dropped));
                }
                if ext == "dxf" {
                    let document = &self.tabs[i].scene.session.document;
                    losses.extend(crate::io::view_templates_lost_in_r12_dxf(document, path));
                }
                losses
            }
        };
        let tab = &mut self.tabs[i];
        let previous = tab.saved_review.as_ref().filter(|r| {
            r.destination == path && r.version == version && tab.current_path.as_deref() == Some(path)
        });
        let losses = match previous {
            Some(previous) if found_by_writer => previous.losses.clone(),
            _ => losses,
        };
        let new = if reviewed {
            Vec::new()
        } else {
            losses.iter().filter(|line| !previous.is_some_and(|r| r.losses.contains(line))).cloned().collect()
        };
        tab.pending_review = Some(SaveReview { destination: path.to_owned(), version, losses });
        new
    }
}
