// HostSession — plugin-facing API implemented inside `app` (private field access).

use std::any::Any;

use document::tables::AppId;
use document::xdata::ExtendedDataRecord;
use ocs_plugin_api::host::{
    Document, EntityType, Handle, HostApi, HostSettingValue, PluginClassParameterRow,
};
use ocs_plugin_api::shm::{DocumentSnapshotStore, DocumentViewData};

use super::OpenCADStudio;
#[cfg(not(target_arch = "wasm32"))]
use crate::plugin::v4_support;

use super::dock::PLUGIN_PALLET_MENU_MAX_ROWS;

/// Session adapter: one active document tab, command line, undo.
pub(crate) struct HostSession<'a> {
    app: &'a mut OpenCADStudio,
    tab: usize,
    doc_store: Option<DocumentSnapshotStore<DocumentViewData>>,
}

/// A plugin request that drives commands: sets `plugin_request_active` (the
/// driven commands join the plugin's open undo scope) and optionally
/// suppresses the command-line echo. Both reset on drop, so a panicking
/// command cannot leave the host quiet or the scope joined.
struct PluginRequest<'s, 'a> {
    session: &'s mut HostSession<'a>,
    was_active: bool,
    quiet: bool,
}

impl<'s, 'a> PluginRequest<'s, 'a> {
    fn new(session: &'s mut HostSession<'a>, quiet: bool) -> Self {
        let was_active = std::mem::replace(&mut session.app.plugins.plugin_request_active, true);
        if quiet {
            session.app.command_line.begin_quiet_replay();
        }
        Self {
            session,
            was_active,
            quiet,
        }
    }
}

impl<'a> std::ops::Deref for PluginRequest<'_, 'a> {
    type Target = HostSession<'a>;
    fn deref(&self) -> &Self::Target {
        self.session
    }
}

impl std::ops::DerefMut for PluginRequest<'_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.session
    }
}

impl Drop for PluginRequest<'_, '_> {
    fn drop(&mut self) {
        if self.quiet {
            self.session.app.command_line.end_quiet_replay();
        }
        self.session.app.plugins.plugin_request_active = self.was_active;
    }
}

mod classes;
mod commands;
mod drafting_base;
mod draw_order;
pub(in crate::app) mod context_menu;
pub(in crate::app) mod double_click;
mod entities;
mod groups_save;
mod host_api;
pub(crate) mod host_tables;
mod interactive;
mod parametric_grips;
mod quad;
mod session;
pub(in crate::app) mod sheet_setup;
mod solids;
mod tables;
pub(in crate::app) mod validation;
mod xrecords;
pub(crate) use self::xrecords::record_root;

pub(in crate::app) use self::classes::{
    PluginClassInstanceBinding, find_design_record_entries, resolve_plugin_class_binding,
    rows_from_entries, rows_from_schema,
};
pub(crate) use self::entities::image_pixels;
pub(crate) use self::interactive::PluginProcessInteractiveAdapter;
pub(crate) use self::interactive::PluginStepStandIn;
pub(in crate::app) use self::interactive::{convert_preview_wires, split_preview_wires};
pub use self::quad::plugin_quad_panels;
use self::validation::resolve_toggle_panel_id;

#[cfg(test)]
pub(in crate::app) mod plugin_host_tests;

impl<'a> HostSession<'a> {
    pub(crate) fn new(app: &'a mut OpenCADStudio, tab: usize) -> Self {
        Self {
            app,
            tab,
            doc_store: None,
        }
    }

    pub fn tab_index(&self) -> usize {
        self.tab
    }

    pub fn tab_id(&self) -> u64 {
        self.app.tabs[self.tab].id
    }

    /// Resolve the legacy panel aliases, then enforce the authenticated
    /// transport owner. Alias lookup must not turn into an ownership bypass:
    /// a title/command that resolves to another plugin's panel is refused.
    fn owned_panel_id(&self, plugin_id: &str, panel_id: &str) -> Option<String> {
        let resolved = resolve_toggle_panel_id(self.app, panel_id)?;
        match self.app.plugin_panels.get(&resolved) {
            Some(panel) if panel.owner_plugin_id.as_deref() == Some(plugin_id) => Some(resolved),
            _ => None,
        }
    }

    /// Shared attachment/ownership resolution for the surface tier: an
    /// unregistered alias is `Unattached`, a foreign-registered panel is
    /// `OwnedByOther`. Lives on the session (not the trait) — callers map
    /// the code into their own tier's rejection type.
    fn resolve_surface_panel(
        &self,
        plugin_id: &str,
        panel_id: &str,
    ) -> Result<String, ocs_plugin_api::scene::SurfaceRejectCode> {
        if plugin_id.is_empty() || panel_id.trim().is_empty() {
            return Err(ocs_plugin_api::scene::SurfaceRejectCode::Unattached);
        }
        let Some(resolved) = resolve_toggle_panel_id(self.app, panel_id) else {
            return Err(ocs_plugin_api::scene::SurfaceRejectCode::Unattached);
        };
        let Some(registered) = self.app.plugin_panels.get(&resolved) else {
            return Err(ocs_plugin_api::scene::SurfaceRejectCode::Unattached);
        };
        if registered.owner_plugin_id.as_deref() != Some(plugin_id) {
            return Err(ocs_plugin_api::scene::SurfaceRejectCode::OwnedByOther);
        }
        Ok(resolved)
    }

    pub fn document_path(&self, tab_id: u64) -> Option<std::path::PathBuf> {
        self.app
            .tabs
            .iter()
            .find(|t| t.id == tab_id)
            .and_then(|t| t.current_path.clone())
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn document_view_v4(
        &mut self,
        tab_id: u64,
    ) -> Option<ocs_plugin_api::shm::DocumentViewInfo> {
        if tab_id != self.tab_id() {
            return None;
        }
        // A failed open is honest: the error lands in the plugin error queue
        // surface (stderr log) and the caller sees None instead of a path
        // that cannot be served.
        v4_support::open_document_view_v4(tab_id, self.document()).ok()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn close_document_view_v4(&mut self, tab_id: u64) {
        if tab_id == self.tab_id() {
            v4_support::close_document_view_v4(tab_id);
        }
    }

    pub fn document(&self) -> &Document {
        &self.app.tabs[self.tab].scene.session.document
    }

    pub fn document_mut(&mut self) -> &mut Document {
        &mut self.app.tabs[self.tab].scene.session.document
    }

    fn nested_attribute(&self, handle: Handle) -> Option<EntityType> {
        self.document().entities().find_map(|entity| {
            let EntityType::Insert(insert) = entity else {
                return None;
            };
            insert
                .attributes
                .iter()
                .find(|attribute| attribute.common.handle == handle)
                .cloned()
                .map(|v| EntityType::AttributeEntity(Box::new(v)))
        })
    }

    fn host_model_entity(&self, handle: Handle) -> Option<EntityType> {
        self.document()
            .get_entity(handle)
            .cloned()
            .or_else(|| self.nested_attribute(handle))
    }

    fn replace_nested_attribute(&mut self, attribute: document::entities::AttributeEntity) -> bool {
        let owner = attribute.common.owner_handle;
        let handle = attribute.common.handle;
        let Some(EntityType::Insert(mut insert)) = self.document().get_entity(owner).cloned()
        else {
            return false;
        };
        let Some(slot) = insert
            .attributes
            .iter_mut()
            .find(|candidate| candidate.common.handle == handle)
        else {
            return false;
        };
        let was = EntityType::AttributeEntity(Box::new(slot.clone()));
        let mut now = EntityType::AttributeEntity(Box::new(attribute));
        ocs_plugin_api::entity_coverage::restore_storage_fields(&was, &mut now);
        if let EntityType::AttributeEntity(now) = now {
            *slot = *now;
        }
        self.app.tabs[self.tab]
            .scene
            .update_entity_plugin(EntityType::Insert(insert))
    }

    pub fn document_view(&mut self) -> Option<ocs_plugin_api::shm::DocumentViewInfo> {
        if self.doc_store.is_none() {
            let mut store =
                DocumentSnapshotStore::<DocumentViewData>::new(self.tab as u64, 8 * 1024 * 1024)
                    .ok()?;
            store.publish(&self.document().into()).ok()?;
            self.doc_store = Some(store);
        }
        let store = self.doc_store.as_ref()?;
        Some(ocs_plugin_api::shm::DocumentViewInfo {
            path: store.path().to_string_lossy().to_string(),
            version: store.version(),
        })
    }

    fn publish_document_view(&mut self) {
        let doc = &self.app.tabs[self.tab].scene.session.document;
        // Only publish views that have been opened by a consumer. V3 is lazily
        // created by document_view(); V4 is tracked per-tab by the V4 manager.
        if let Some(store) = self.doc_store.as_mut() {
            if let Err(e) = store.publish(&doc.into()) {
                eprintln!(
                    "[host] failed to publish document view for tab {}: {e}",
                    self.tab
                );
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let key = (self.tab_id(), self.document_epoch());
            let key_changed = self.app.plugin_ui.last_plugin_document != Some(key);
            if key_changed {
                v4_support::publish_drawing_changed(key.0, key.1);
                // The plain `DocumentChanged` follows the same immediate
                // publish contract (API v9): a plugin-initiated write settles
                // here, so native plugins' `on_notification` sees it now —
                // the message boundary's fingerprint guard then dedupes.
                v4_support::publish_document_changed(key.1);
            }
            // API v13/P1-18: the snapshot publication is fallible. A failed
            // publication must NOT broadcast dirty regions or record the key
            // as settled — that would claim a boundary the plugins cannot
            // observe. The failure is logged; the next publish retries (the
            // dirty anchors are not consumed on failure, so the retry stays
            // complete).
            match v4_support::publish_document_view_v4(self.tab_id(), doc) {
                Ok(snapshot) => {
                    if key_changed {
                        // API v13 dirty regions + API v27 exact delta: the
                        // plugin-write boundary carries the touched identity
                        // set (legacy) and the categorized delta (v27+),
                        // routed per endpoint — the snapshot correlation
                        // covers exactly the publication this boundary just
                        // made.
                        self.publish_plugin_dirty_regions(snapshot);
                    }
                    self.app.plugin_ui.last_plugin_document =
                        Some((self.tab_id(), self.document_epoch()));
                }
                Err(e) => {
                    eprintln!(
                        "[host] document boundary for tab {} withheld: {e}",
                        self.tab
                    );
                }
            }
        }
    }

    /// Take this tab's accumulated dirty state and broadcast ONE boundary
    /// notification per endpoint: the drained region set as
    /// `DocumentChangedRegions` (API v13, byte-identical stream for pre-27
    /// plugins) and the journal-derived exact delta as
    /// `DocumentChangedDelta` (API v27+). The plugin-write path's twin of
    /// the message-boundary publisher in `update::mod`.
    #[cfg(not(target_arch = "wasm32"))]
    fn publish_plugin_dirty_regions(
        &mut self,
        snapshot: Option<ocs_plugin_api::host::DocumentDeltaSnapshot>,
    ) {
        let tab = &mut self.app.tabs[self.tab];
        // The snapshot publication succeeded above (the caller is in the
        // `Ok` arm), so no snapshot failure can force the flag here.
        let snapshot_failed = false;
        let fresh = tab.take_document_boundary(snapshot, snapshot_failed);
        v4_support::publish_document_delta(tab.id, tab.scene.epochs.document_epoch(), fresh);
    }

    fn document_epoch(&self) -> u64 {
        self.app.tabs[self.tab].scene.epochs.document_epoch()
    }

    /// Plugin-driven edits refresh the app-side selection caches exactly
    /// like built-in edit paths: a selected entity's grip markers are cached
    /// and would otherwise rest at their pre-edit positions (found by the
    /// civil plugin's manual QA, 2026-10-12).
    fn refresh_grips_of_active_tab(&mut self) {
        // The grip cache mirrors the active tab's scene; a session may target
        // a background tab, whose edits must not disturb it.
        if self.tab == self.app.active_tab {
            self.app.refresh_selected_grips();
        }
    }
}

/// Default worker reader for `SolidOperation::EmbedPicture`.
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn read_plugin_embed_picture(
    path: &str,
) -> Result<crate::io::ole_embed::EmbeddedImage, String> {
    if !crate::servers::allowed(path) {
        return Err(self::entities::server_refusal(path));
    }
    crate::io::ole_embed::EmbeddedImage::from_file(std::path::Path::new(path))
}

#[cfg(not(target_arch = "wasm32"))]
impl OpenCADStudio {
    /// Drain queued `SolidOperation::EmbedPicture` reads and spawn each on a
    /// background worker thread.
    pub(in crate::app) fn take_plugin_embed_picture_tasks(
        &mut self,
    ) -> iced::Task<crate::app::Message> {
        if self.plugins.pending_embed_pictures.is_empty() {
            return iced::Task::none();
        }
        let reader = self.plugins.embed_picture_reader;
        let pending = std::mem::take(&mut self.plugins.pending_embed_pictures);
        let tasks = pending.into_iter().map(|item| {
            let path = item.path.clone();
            crate::app::update::background_task(
                "Embed picture",
                move || reader(&path),
                move |result| {
                    crate::app::Message::Background(
                        crate::ui::messages::BackgroundMsg::PluginEmbedPictureRead(Box::new(
                            crate::ui::messages::PluginEmbedPictureRead {
                                tab_id: item.tab_id,
                                generation: item.generation,
                                handle: item.handle,
                                path: item.path,
                                origin: item.origin,
                                width: item.width,
                                placeholder_upper_left: item.placeholder_upper_left,
                                placeholder_lower_right: item.placeholder_lower_right,
                                result,
                            },
                        )),
                    )
                },
            )
        });
        iced::Task::batch(tasks)
    }

    /// Complete a background `SolidOperation::EmbedPicture` read on the UI
    /// thread: fill the placeholder frame if its drawing and entity still
    /// exist, or report the read error on the command line leaving the empty
    /// frame in place.
    pub(in crate::app) fn finish_plugin_embed_picture(
        &mut self,
        read: crate::ui::messages::PluginEmbedPictureRead,
    ) {
        let Some(i) = self
            .tabs
            .iter()
            .position(|tab| tab.id == read.tab_id && tab.document_generation == read.generation)
        else {
            return;
        };
        let Some(existing) = self.tabs[i]
            .scene
            .session
            .document
            .get_entity(read.handle)
            .and_then(|entity| match entity {
                EntityType::Ole2Frame(frame) => Some(frame.clone()),
                _ => None,
            })
        else {
            return;
        };
        let image = match read.result {
            Ok(image) => image,
            Err(error) => {
                self.command_line
                    .push_error(&format!("cannot read the picture {:?}: {error}", read.path));
                return;
            }
        };

        let mut updated = existing;
        let corners_unchanged = updated.upper_left_corner == read.placeholder_upper_left
            && updated.lower_right_corner == read.placeholder_lower_right;
        let (upper_left, lower_right) = if corners_unchanged {
            crate::io::ole_embed::corners_from_placement(
                document::types::Vector3::new(read.origin[0], read.origin[1], read.origin[2]),
                read.width,
                image.aspect(),
            )
        } else {
            (updated.upper_left_corner, updated.lower_right_corner)
        };
        let built = crate::io::ole_embed::build_embedded_ole(&image, upper_left, lower_right);
        updated.upper_left_corner = built.upper_left_corner;
        updated.lower_right_corner = built.lower_right_corner;
        updated.envelope = built.envelope;
        updated.storage = built.storage;
        updated.lock_aspect = built.lock_aspect;
        updated.ole_object_type = built.ole_object_type;

        let held_undo = self.tabs[i]
            .history
            .pending
            .as_ref()
            .is_some_and(|pending| pending.held);
        if held_undo {
            if let Some(slot) = self.tabs[i]
                .scene
                .session
                .document
                .get_entity_mut(read.handle)
            {
                *slot = EntityType::Ole2Frame(updated);
            }
        } else {
            self.finish_pending_history(i);
            if self.top_undo_created_entity(i, read.handle) {
                if let Some(slot) = self.tabs[i]
                    .scene
                    .session
                    .document
                    .get_entity_mut(read.handle)
                {
                    *slot = EntityType::Ole2Frame(updated);
                }
                self.finish_live_entity_history(i, read.handle);
            } else {
                let pending = self.begin_undo(i, "Embed picture", 1, true);
                let before = self.tabs[i].scene.session.document.get_entity_arc(read.handle);
                self.tabs[i].scene.record_undo_before(read.handle, before);
                if let Some(slot) = self.tabs[i]
                    .scene
                    .session
                    .document
                    .get_entity_mut(read.handle)
                {
                    *slot = EntityType::Ole2Frame(updated);
                }
                if let Some(pending) = pending {
                    self.commit_undo_delta(i, pending);
                }
            }
        }

        let prev_epoch = self.tabs[i].scene.epochs.document_epoch();
        self.tabs[i].scene.reseed_derived_caches(read.handle);
        self.tabs[i]
            .scene
            .bump_entities(&[(read.handle, crate::scene::ChangeKind::Modified)]);
        self.tabs[i].dirty = true;
        self.tabs[i].mark_plugin_entity_dirty(read.handle, prev_epoch);
        if i == self.active_tab {
            self.refresh_selected_grips();
        }
        self.queue_properties_refresh(i);
    }
}
