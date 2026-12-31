//! Native IFC jobs prepare a private document. Only the UI thread edits the tab,
//! the undo history or the session used by non-IFC references.
use super::*;
use crate::io::{
    edit_lock::FileFingerprint,
    xref::{self, ifc_slice, XrefStatus},
    xref_model::RefKind,
};
use crate::ui::window::xref_manager::XrefMsg;
use document::Document;
use rustc_hash::FxHashSet;
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex, PoisonError,
    },
};

pub(crate) struct Work {
    id: u64,
    finish: Box<dyn FnOnce(&mut OpenCADStudio) + Send>,
}

type Selection = Vec<(u64, String, RefKind, bool)>;

fn stamp(paths: &[String], base: &Path) -> Vec<Option<(PathBuf, Option<FileFingerprint>)>> {
    paths
        .iter()
        .map(|raw| {
            let path = xref::resolve_path(raw, base)?;
            let fingerprint = FileFingerprint::capture(&path).ok();
            Some((path, fingerprint))
        })
        .collect()
}

impl OpenCADStudio {
    pub(super) fn ifc_busy(&mut self) -> bool {
        if self.ifc_work.is_none() {
            return false;
        }
        self.command_line.push_info(&crate::tr!("ifc-xref", "busy"));
        true
    }

    pub(super) fn prepare_ifc_work<T: Send + 'static>(
        &mut self,
        label: String,
        paths: Vec<String>,
        prepare: impl FnOnce(&mut Document, &Path) -> Result<T, String> + Send + 'static,
        finish: impl FnOnce(&mut Self, usize, Result<(Document, T), String>) + Send + 'static,
    ) -> Task<Message> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let tab = &self.tabs[self.active_tab];
        let target = (tab.id, tab.document_generation, tab.edit_revision);
        let host = tab.current_path.clone();
        let source_generation = tab.ifccad_session.as_ref().map(|s| s.source_generation());
        let base = host
            .as_deref()
            .and_then(Path::parent)
            .unwrap_or(Path::new("."))
            .to_path_buf();
        let mut before = tab.scene.session.document.clone();
        let slot = Arc::new(Mutex::new(None));
        let result = slot.clone();
        let inputs = paths.clone();
        let dir = base.clone();
        let mut candidate = before.clone();
        let task = crate::app::update::background_task(
            // The status bar appends its own ellipsis to the dialog label.
            label.trim_end_matches('…').to_owned(),
            move || {
                let value = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let original = stamp(&inputs, &dir);
                    let value = prepare(&mut candidate, &dir)?;
                    Ok((candidate, value, original))
                }))
                .unwrap_or_else(|_| Err(crate::tr!("ifc-xref", "job-failed")));
                *result.lock().unwrap_or_else(PoisonError::into_inner) = Some(value);
            },
            move |()| Message::Xref(XrefMsg::IfcWorkReady(id)),
        );
        self.ifc_work = Some(Work {
            id,
            finish: Box::new(move |app| {
                let i = app.active_tab;
                let value = slot
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .take()
                    .unwrap_or_else(|| Err(crate::tr!("ifc-xref", "job-failed")))
                    .and_then(|(mut candidate, value, original)| {
                        let Some(tab) = app.tabs.get(i) else {
                            return Err(crate::tr!("ifc-xref", "job-stale"));
                        };
                        // Model-space pan/zoom is written back to VPORT on a
                        // frame tick, without advancing the edit revision.
                        // Preserve the live table only if the IFC operation
                        // left it untouched and no viewport was added or removed.
                        let live = &tab.scene.session.document;
                        if live.vports != before.vports
                            && candidate.vports == before.vports
                            && live.vports.handle() == before.vports.handle()
                            && live
                                .vports
                                .iter()
                                .map(|v| v.handle)
                                .eq(before.vports.iter().map(|v| v.handle))
                        {
                            before.vports = live.vports.clone();
                            candidate.vports = live.vports.clone();
                        }
                        if (tab.id, tab.document_generation, tab.edit_revision) != target
                            || tab.current_path != host
                            || tab.ifccad_session.as_ref().map(|s| s.source_generation())
                                != source_generation
                            || tab.active_block_edit.is_some()
                            || tab.active_cmd.is_some()
                            || tab.scene.session.document != before
                            || stamp(&paths, &base) != original
                        {
                            return Err(crate::tr!("ifc-xref", "job-stale"));
                        }
                        Ok((candidate, value))
                    });
                finish(app, i, value);
            }),
        });
        task
    }

    pub(crate) fn finish_ifc_work(&mut self, id: u64) -> Task<Message> {
        if let Some(job) = self.ifc_work.take_if(|job| job.id == id) {
            (job.finish)(self);
        }
        Task::none()
    }

    pub(crate) fn start_ifc_menu_reload(&mut self) -> Option<Task<Message>> {
        let picked = self.xref_reload_selection();
        let keys = picked
            .iter()
            .filter(|(_, _, kind, nested)| !nested && *kind == RefKind::DwgXref)
            .map(|r| r.0)
            .collect();
        self.start_ifc_reload(Some(keys), picked)
    }

    /// Notes the file time of the loaded references for which `reloaded` holds.
    fn remember_reference_times(&mut self, i: usize, base: &Path, reloaded: impl Fn(u64) -> bool) {
        let tab = &mut self.tabs[i];
        for e in xref::collect_entries_with_prev(
            &tab.scene.session.document,
            base,
            tab.xref_unloaded.as_set(),
            &tab.xref_stat_cache.0,
        ) {
            if reloaded(e.key)
                && e.status == crate::io::xref_model::RefStatus::Loaded
            {
                if let Some(m) = e.modified {
                    tab.xref_stat_cache.insert(e.key, m);
                }
            }
        }
    }

    pub(crate) fn start_ifc_reload(
        &mut self,
        keys: Option<Vec<u64>>,
        picked: Selection,
    ) -> Option<Task<Message>> {
        self.check_servers_again(self.active_tab);
        let tab = &self.tabs[self.active_tab];
        let base = tab.current_path.as_deref()?.parent()?.to_path_buf();
        let doc = &tab.scene.session.document;
        let mut paths = Vec::new();
        let session = tab.ifccad_session.clone();
        let mut disk_keys = FxHashSet::default();
        let mut ifcs = FxHashSet::default();
        let mut other = FxHashSet::default();
        for b in doc.block_records.iter().filter(|b| {
            (b.flags.is_xref || b.flags.is_xref_overlay)
                && !b.xref_path.is_empty()
                && keys
                    .as_ref()
                    .is_none_or(|keys| keys.contains(&b.handle.value()))
        }) {
            if ifc_slice::is_ifc(Path::new(&b.xref_path)) {
                // A tab can bind bytes independently of a same-named disk file.
                // Only disk-backed sources can use a disk hash to skip reload.
                if session
                    .as_ref()
                    .and_then(|s| s.external_source_bytes(b.handle, &b.xref_path))
                    .is_none()
                {
                    paths.push(b.xref_path.clone());
                    disk_keys.insert(b.handle);
                }
                ifcs.insert(b.handle);
            } else {
                other.insert(b.handle);
            }
        }
        if ifcs.is_empty() {
            return None;
        }
        let mut cache = tab.ifc_reload_cache.clone();
        cache.restrict_to(&disk_keys);
        let unloaded: Vec<_> = ifcs
            .iter()
            .filter(|h| tab.xref_unloaded.contains(&h.value()))
            .copied()
            .collect();
        let targeted = keys.is_some();
        if self.ifc_busy() {
            return Some(Task::none());
        }
        Some(self.prepare_ifc_work(
            crate::tr!("ifc-xref", "reloading"),
            paths,
            move |doc, base| {
                let same = cache.unchanged(doc, base);
                let mut retained = Vec::new();
                for block in doc.block_records.iter() {
                    if same.contains(&block.handle)
                        && !unloaded.contains(&block.handle)
                        && ifcs.remove(&block.handle)
                    {
                        retained.push(block.name.clone());
                    }
                }
                let (infos, upgrades) = if ifcs.is_empty() {
                    Default::default()
                } else {
                    xref::resolve_xrefs_for_keys_with_ifc_upgrades(
                        doc,
                        base,
                        &ifcs,
                        session.as_ref(),
                    )
                };
                Ok((ifcs, infos, upgrades, retained))
            },
            move |app, i, result| {
                let (candidate, (ifcs, mut infos, mut upgrades, retained)) = match result {
                    Ok(value) => value,
                    Err(e) => {
                        app.command_line.push_error(&e);
                        return;
                    }
                };
                for name in retained {
                    app.command_line.push_info(&crate::tr!(
                        "ifc-xref",
                        "source-unchanged",
                        name = name
                    ));
                }
                let loaded = infos
                    .iter()
                    .any(|info| matches!(info.status, XrefStatus::Loaded | XrefStatus::Recovered));
                let extra = picked.iter().any(|r| r.2 != RefKind::DwgXref && !r.3);
                let snapshot = loaded || !other.is_empty() || extra;
                if snapshot {
                    app.push_undo_snapshot(i, "XREF-RELOAD");
                }
                if loaded {
                    ifc_slice::continuity::transaction::commit_candidate(
                        &mut app.tabs[i].scene.session.document,
                        candidate,
                    );
                }
                let extras = app.reload_other_rows(i, &picked);
                if !other.is_empty() {
                    let session = targeted
                        .then(|| app.tabs[i].ifccad_session.clone())
                        .flatten();
                    let (more, pending) = xref::resolve_xrefs_for_keys_with_ifc_upgrades(
                        &mut app.tabs[i].scene.session.document,
                        &base,
                        &other,
                        session.as_ref(),
                    );
                    infos.extend(more);
                    upgrades.extend(pending);
                }
                let keys: Vec<_> = ifcs.iter().chain(&other).map(|h| h.value()).collect();
                app.finish_xref_reload_flags(i, &keys, &upgrades, &infos);
                let changed = extras > 0
                    || infos.iter().any(|info| {
                        matches!(info.status, XrefStatus::Loaded | XrefStatus::Recovered)
                    });
                if snapshot && !changed {
                    app.discard_last_undo_entry(i);
                }
                app.remember_reference_times(i, &base, |key| !targeted || keys.contains(&key));
                for info in &infos {
                    app.report_xref_status(info);
                }
                if changed {
                    app.post_ref_op(i);
                }
                let tab = &mut app.tabs[i];
                tab.ifc_reload_cache
                    .remember(&tab.scene.session.document, &infos);
                app.refresh_xref_manager();
            },
        ))
    }
}

impl OpenCADStudio {
    pub(super) fn start_ifc_attachment(
        &mut self,
        ticket: crate::ui::window::import_dialogs::ReadTicket,
        model: Arc<crate::ifc_plan::PlanModel>,
        path: PathBuf,
        view: ifc_slice::View,
        preview: Option<Arc<crate::ifc_plan::preview::Full>>,
    ) -> Task<Message> {
        use crate::app::ModalKind::IfcPlan;
        use crate::modules::insert::xattach::{self, XrefAttachRequest};
        let host = self.tabs[self.active_tab].current_path.clone();
        let raw = path.to_string_lossy().into_owned();
        self.prepare_ifc_work(
            crate::tr!("ifc-xref", "attaching"),
            vec![raw.clone()],
            move |doc, _| {
                let stamp = FileFingerprint::capture(&path).ok();
                if crate::io::stable_sha256_file(&path, stamp.as_ref()).as_deref()
                    != Some(model.source_revision())
                {
                    return Err(crate::tr!("ifc-xref", "job-stale"));
                }
                let ready = match preview {
                    Some(full) => ifc_slice::prepare_preview_attachment(&model, &path, &view, full)?,
                    None => ifc_slice::prepare_attachment(&model, &path, &view)?,
                };
                let stem = xattach::path_to_block_name(&raw);
                let request = XrefAttachRequest {
                    path: raw,
                    overlay: false,
                    path_type: crate::io::xref_model::Pathtype::Relative,
                    ignore_units: false,
                };
                ifc_slice::ensure_app(doc);
                let name = xattach::prepare_new_xref_definition(
                    doc,
                    &request,
                    host.as_deref(),
                    &stem,
                    Some(ready.read),
                );
                let handle = doc
                    .block_records
                    .get(&name)
                    .ok_or_else(|| crate::tr!("ifc-xref", "job-failed"))?
                    .handle;
                let snapshot = ifc_slice::continuity::storage::verify_installation(doc, handle)?;
                Ok((name, view, snapshot))
            },
            move |app, i, result| {
                if !app.window_read_current(ticket, IfcPlan) {
                    return;
                }
                let Some(state) = app.dialogs.import_dialogs.ifc_plan.as_mut() else {
                    return;
                };
                if app.active_modal != Some(IfcPlan) && state.picked.is_none() {
                    return;
                }
                state.pending = false;
                let (candidate, (name, view, snapshot)) = match result {
                    Ok(value) => value,
                    Err(error) => {
                        state.error = Some(error);
                        app.report_ifc_pick_error();
                        return;
                    }
                };
                let (Some([x, y]), Some(degrees)) =
                    (state.position(), state.options.rotation_degrees())
                else {
                    return;
                };
                app.dialogs.import_dialogs.previous_ifc_plan = state.previous();
                app.finish_ifc_dialog();
                app.push_undo_snapshot(i, "XATTACH");
                ifc_slice::continuity::transaction::commit_candidate(
                    &mut app.tabs[i].scene.session.document,
                    candidate,
                );
                if app.tabs[i].current_path.is_none() {
                    app.tabs[i].xref_relative_on_save.insert(name.clone());
                }
                let mut insert =
                    document::entities::Insert::new(&name, document::types::Vector3::new(x, y, 0.));
                insert.rotation = degrees.to_radians();
                view.set_on_insert(&mut insert);
                app.refresh_layer_panel();
                let _ =
                    app.commit_entity_handle_with_units(document::EntityType::Insert(Box::new(insert)), true);
                let tab = &mut app.tabs[i];
                if let Some(base) = tab.current_path.as_deref().and_then(Path::parent) {
                    tab.ifc_reload_cache.remember_attached(
                        &tab.scene.session.document,
                        base,
                        snapshot,
                    );
                }
                tab.dirty = true;
                tab.scene.clear_preview_wire();
                tab.active_cmd = None;
                tab.snap_result = None;
                app.restore_pre_cmd_tangent();
                app.refresh_xref_manager();
                app.refresh_xref_report(i);
                app.post_ref_op(i);
            },
        )
    }
}
