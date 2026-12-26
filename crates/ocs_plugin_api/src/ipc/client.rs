//! Plugin-side IPC client and `HostApi` proxy.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use document::xdata::ExtendedDataRecord;
use document::{Document, EntityType, Handle};
use interprocess::local_socket::traits::Stream as StreamTrait;
use interprocess::local_socket::{GenericNamespaced, Stream, ToNsName};

use crate::host::{DocumentReader, HostApi, HostSettingValue, InteractiveCommand, ReaderEntity};
use crate::ipc::protocol::{
    HostResponse, HostToPlugin, PluginRequest, PluginResponse, PluginToHost, RunnerHandshake,
};
use crate::ipc::snapshot_patch::SnapshotCache;
use crate::ipc::transport::{recv, send};
use crate::scene::{PanelScene, PanelSurface, SceneRevision, SurfaceReject, SurfaceRejectCode};
use crate::shm::{DocumentViewData, DocumentViewInfo, SharedDocumentReader};
use crate::widget::{WidgetReject, WidgetRejectCode, WidgetRevision, WidgetSurface};

/// Shared registry of active interactive commands, keyed by host-assigned id.
pub type InteractiveRegistry = Rc<RefCell<HashMap<u64, Box<dyn InteractiveCommand>>>>;

/// Plugin-side connection to the host.
#[derive(Clone)]
pub struct IpcClient {
    stream: Rc<RefCell<Stream>>,
}

impl IpcClient {
    pub fn connect(name: &str) -> std::io::Result<Self> {
        let name = name
            .to_ns_name::<GenericNamespaced>()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
        let stream = StreamTrait::connect(name)?;
        Ok(Self::from_stream(stream))
    }

    pub(crate) fn from_stream(stream: Stream) -> Self {
        Self {
            stream: Rc::new(RefCell::new(stream)),
        }
    }

    pub fn stream_ref(&self) -> std::cell::RefMut<'_, Stream> {
        self.stream.borrow_mut()
    }

    /// Send the initial runner handshake presenting the pre-shared token.
    pub fn send_handshake(&self, token: &str) -> Result<(), crate::ipc::transport::TransportError> {
        send(
            &mut self.stream.borrow_mut(),
            &RunnerHandshake::Token(token.to_string()),
        )
    }

    /// Send a plugin request and wait for the matching response. Any nested
    /// host requests that arrive while we are waiting are treated as errors.
    pub fn request(
        &self,
        req: PluginRequest,
    ) -> Result<PluginResponse, crate::ipc::transport::TransportError> {
        crate::ipc::codec_free::check_request(&req)?;
        send(
            &mut self.stream.borrow_mut(),
            &PluginToHost::Request(Box::new(req)),
        )?;
        loop {
            match recv::<HostToPlugin>(&mut self.stream.borrow_mut())? {
                HostToPlugin::Response(resp) => return Ok(*resp),
                HostToPlugin::Request(host_req) => {
                    let resp = HostResponse::Error(format!(
                        "unexpected nested host request: {host_req:?}"
                    ));
                    send(&mut self.stream.borrow_mut(), &PluginToHost::Response(resp))?;
                }
            }
        }
    }
}

/// `HostApi` implementation used inside the plugin process. Every host-mutating
/// method is an RPC; `document()` / `document_mut()` return a local cached copy.
pub struct PluginHostApi {
    client: IpcClient,
    tab_index: usize,
    document_cache: SnapshotCache,
    interactive: InteractiveRegistry,
    next_command_id: Cell<u64>,
    /// Cache XDATA records so repeated reads for the same (handle, app) return
    /// stable references without leaking on every call. Each distinct record is
    /// leaked once per plugin dispatch/interactive session.
    record_cache: RefCell<HashMap<(Handle, String), &'static ExtendedDataRecord>>,
    /// Shared-memory document view information, lazily fetched on first
    /// `document_reader()` access.
    doc_view: RefCell<Option<DocumentViewInfo>>,
    /// A failed document fetch left the cache degraded (P2-7): document
    /// access keeps retrying instead of pinning an empty drawing.
    document_fetch_failed: Cell<bool>,
}

impl PluginHostApi {
    pub fn new(client: IpcClient, tab_index: usize, interactive: InteractiveRegistry) -> Self {
        Self {
            client,
            tab_index,
            document_cache: SnapshotCache::new(),
            interactive,
            next_command_id: Cell::new(1),
            record_cache: RefCell::new(HashMap::new()),
            doc_view: RefCell::new(None),
            document_fetch_failed: Cell::new(false),
        }
    }

    /// Fetch the host document snapshot. `Err` NO LONGER caches an empty
    /// document: a transport failure would have pinned an empty cached
    /// drawing for the plugin's whole session (P2-7) — the honest answer is
    /// the retry-friendly degraded default below.
    fn fetch_document(&self) -> Result<Document, String> {
        match self.client.request(PluginRequest::DocumentSnapshot) {
            Ok(PluginResponse::Document(doc)) => Ok(*doc),
            Ok(other) => {
                let error = format!("unexpected DocumentSnapshot response: {other:?}");
                eprintln!("[plugin] {error}");
                Err(error)
            }
            Err(e) => {
                let error = format!("failed to fetch document snapshot: {e}");
                eprintln!("[plugin] {error}");
                Err(error)
            }
        }
    }

    /// Fetch (never cache) the CURRENT document view info from the host.
    fn fetch_document_view(&self) -> Option<DocumentViewInfo> {
        match self.client.request(PluginRequest::OpenDocumentView) {
            Ok(PluginResponse::DocumentView { path, version }) => {
                Some(DocumentViewInfo { path, version })
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected OpenDocumentView response: {other:?}");
                None
            }
            Err(e) => {
                eprintln!("[plugin] OpenDocumentView request failed: {e}");
                None
            }
        }
    }
}

impl PluginHostApi {
    fn fetch_entities_batch(&self, handles: &[Handle]) -> Option<Vec<Option<EntityType>>> {
        match self.client.request(PluginRequest::GetEntitiesBatch {
            handles: handles.to_vec(),
        }) {
            Ok(PluginResponse::GetEntitiesBatchResult(Ok(list))) => Some(list),
            _ => None,
        }
    }

    fn flush_dirty_cache(&self) {
        if self.document_fetch_failed.get() {
            return;
        }
        self.document_cache
            .flush_dirty_with(|handles| self.fetch_entities_batch(handles));
    }

    /// Keep the cached snapshot up to date after this plugin's own edit
    /// (see [`snapshot_patch`](crate::ipc::snapshot_patch)): drop `removed`
    /// handles immediately in-place and defer `refreshed` handles until the
    /// next snapshot read so burst writes coalesce into one `GetEntitiesBatch`.
    fn patch_cache(&mut self, refreshed: &[Handle], removed: &[Handle]) {
        if self.document_fetch_failed.get() {
            self.document_cache.clear();
            return;
        }
        self.document_cache.apply_removed(removed);
        self.document_cache.queue_refresh(refreshed);
    }

    /// Mirror a successful record write/removal in the cached snapshot.
    fn patch_cached_record(
        &mut self,
        handle: Handle,
        app_name: &str,
        record: Option<ExtendedDataRecord>,
    ) {
        if self.document_fetch_failed.get() {
            self.document_cache.clear();
            return;
        }
        self.document_cache.mirror_record(handle, app_name, record);
    }
}

impl HostApi for PluginHostApi {
    fn tab_index(&self) -> usize {
        self.tab_index
    }

    fn document(&self) -> &Document {
        self.flush_dirty_cache();
        if let (false, Some(doc)) = (
            self.document_fetch_failed.get(),
            self.document_cache.ready_get(),
        ) {
            return doc;
        }
        // Cache empty, or degraded: attempt one re-fetch; upgrade on success
        // so a transient transport failure cannot strand the plugin on an
        // empty drawing (P2-7).
        match self.fetch_document() {
            Ok(doc) => {
                // Soundness: `document()` runs through `&self`, so an OCCUPIED
                // cache (the degraded default) cannot be replaced here —
                // `set` would silently no-op (review finding 2). Keep the
                // degraded flag SET and keep retrying; the upgrade happens
                // through `document_mut()` (or any mutating HostApi call,
                // which resets the cell) as soon as the plugin mutates.
                if self.document_cache.set_ready(doc).is_ok() {
                    self.document_fetch_failed.set(false);
                } else {
                    eprintln!(
                        "[plugin] host document fetch succeeded but the degraded cached \
                         snapshot is pinned; it upgrades on the next document_mut()/mutation"
                    );
                }
                self.document_cache.ready_get().expect("just initialized")
            }
            Err(e) => {
                eprintln!(
                    "[plugin] serving the previous document snapshot (degraded); the next \
                     document() call retries: {e}"
                );
                if let Some(doc) = self.document_cache.ready_get() {
                    return doc;
                }
                static DEGRADED: std::sync::OnceLock<Document> = std::sync::OnceLock::new();
                DEGRADED.get_or_init(Document::default)
            }
        }
    }

    fn document_mut(&mut self) -> &mut Document {
        self.flush_dirty_cache();
        if self.document_cache.ready_get().is_some() && !self.document_fetch_failed.get() {
            return self
                .document_cache
                .ready_get_mut()
                .expect("document initialized");
        }
        // First fetch, or a retry after a degraded one. The &mut answer shape
        // demands a document; a failed fetch caches the default and keeps the
        // degraded flag so retries continue.
        match self.fetch_document() {
            Ok(doc) => {
                // `self` is mutable here: a take-then-set actually REPLACES
                // the degraded cached snapshot (the upgrade document() cannot
                // perform). Locally made edits to the degraded doc are
                // dropped and the replacement is loud.
                let replaced = self.document_cache.replace_ready(doc);
                self.document_fetch_failed.set(false);
                if replaced {
                    eprintln!(
                        "[plugin] document snapshot upgraded after a degraded fetch (local \
                         edits to the degraded snapshot were discarded)"
                    );
                }
            }
            Err(e) => {
                eprintln!(
                    "[plugin] document_mut on an unreachable host serves the degraded cached \
                     default; the next document()/document_mut() call retries: {e}"
                );
                self.document_fetch_failed.set(true);
                self.document_cache.get_or_init_ready(Document::default);
            }
        }
        self.document_cache
            .ready_get_mut()
            .expect("document initialized")
    }

    fn add_entity(&mut self, entity: EntityType) -> Handle {
        let full_refresh = crate::ipc::snapshot_patch::edit_needs_full_refresh(&entity);
        match self.client.request(PluginRequest::AddEntity(entity)) {
            Ok(PluginResponse::Handle(h)) => {
                // Patch the cached snapshot with the host's post-edit copy.
                if h.is_null() || full_refresh {
                    self.document_cache.clear();
                } else {
                    self.patch_cache(&[h], &[]);
                }
                h
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected AddEntity response: {other:?}");
                Handle::default()
            }
            Err(e) => {
                eprintln!("[plugin] AddEntity failed: {e}");
                Handle::default()
            }
        }
    }

    fn add_entities(&mut self, entities: Vec<EntityType>) -> Vec<Handle> {
        let full_refresh = entities
            .iter()
            .any(crate::ipc::snapshot_patch::edit_needs_full_refresh);
        match self.client.request(PluginRequest::AddEntities(entities)) {
            Ok(PluginResponse::Handles(handles)) => {
                // Patch the cached snapshot with the host's post-edit copies.
                if full_refresh {
                    self.document_cache.clear();
                } else {
                    let added: Vec<Handle> =
                        handles.iter().copied().filter(|h| !h.is_null()).collect();
                    self.patch_cache(&added, &[]);
                }
                handles
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected AddEntities response: {other:?}");
                Vec::new()
            }
            Err(e) => {
                eprintln!("[plugin] AddEntities failed: {e}");
                Vec::new()
            }
        }
    }

    fn update_entity(&mut self, entity: EntityType) -> bool {
        let handle = entity.common().handle;
        let full_refresh = crate::ipc::snapshot_patch::edit_needs_full_refresh(&entity);
        match self.client.request(PluginRequest::UpdateEntity(entity)) {
            Ok(PluginResponse::Bool(b)) => {
                if b {
                    // Patch the cached snapshot with the host's post-edit copy.
                    if full_refresh {
                        self.document_cache.clear();
                    } else {
                        self.patch_cache(&[handle], &[]);
                    }
                }
                b
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected UpdateEntity response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] UpdateEntity failed: {e}");
                false
            }
        }
    }

    fn remove_entity(&mut self, handle: Handle) -> bool {
        match self.client.request(PluginRequest::RemoveEntity { handle }) {
            Ok(PluginResponse::Bool(b)) => {
                // A nested attribute is not in the cached entity store: the
                // host removed it from its block reference.
                let nested =
                    self.document_cache.is_populated() && !self.document_cache.has_entity(handle);
                if b && nested {
                    self.document_cache.clear();
                } else if b {
                    self.patch_cache(&[], &[handle]);
                }
                b
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected RemoveEntity response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] RemoveEntity failed: {e}");
                false
            }
        }
    }

    fn bump_geometry(&mut self) {
        let _ = self.client.request(PluginRequest::BumpGeometry);
    }

    fn read_record(&self, handle: Handle, app_name: &str) -> Option<&ExtendedDataRecord> {
        // The host answers `ReadRecord` from the entity's own XDATA, which the
        // cached snapshot carries (kept current after this plugin's edits):
        // answer from it when the entity is there. A scan over a large drawing
        // otherwise costs one round trip per entity.
        if !self.document_fetch_failed.get() {
            self.flush_dirty_cache();
            if let Some(entity) = self
                .document_cache
                .ready_get()
                .and_then(|doc| doc.get_entity(handle))
            {
                return entity.common().extended_data.get_record(app_name);
            }
        }
        let key = (handle, app_name.to_string());
        {
            let cache = self.record_cache.borrow();
            if let Some(&r) = cache.get(&key) {
                return Some(r);
            }
        }
        match self.client.request(PluginRequest::ReadRecord {
            handle,
            app_name: app_name.to_string(),
        }) {
            Ok(PluginResponse::Record(rec)) => rec.map(|r| {
                // Leak once per distinct (handle, app_name) and reuse the
                // reference for the lifetime of this PluginHostApi.
                let leaked: &'static ExtendedDataRecord = Box::leak(Box::new(r));
                self.record_cache.borrow_mut().insert(key, leaked);
                leaked
            }),
            Ok(other) => {
                eprintln!("[plugin] unexpected ReadRecord response: {other:?}");
                None
            }
            Err(e) => {
                eprintln!("[plugin] ReadRecord failed: {e}");
                None
            }
        }
    }

    fn write_record(&mut self, handle: Handle, record: ExtendedDataRecord) -> bool {
        let app = record.application_name.clone();
        let mirrored = record.clone();
        match self
            .client
            .request(PluginRequest::WriteRecord { handle, record })
        {
            Ok(PluginResponse::Bool(b)) => {
                if b {
                    self.record_cache
                        .borrow_mut()
                        .remove(&(handle, app.clone()));
                    self.patch_cached_record(handle, &app, Some(mirrored));
                }
                b
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected WriteRecord response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] WriteRecord failed: {e}");
                false
            }
        }
    }

    fn remove_record(&mut self, handle: Handle, app_name: &str) -> bool {
        match self.client.request(PluginRequest::RemoveRecord {
            handle,
            app_name: app_name.to_string(),
        }) {
            Ok(PluginResponse::Bool(b)) => {
                if b {
                    self.record_cache
                        .borrow_mut()
                        .remove(&(handle, app_name.to_string()));
                    self.patch_cached_record(handle, app_name, None);
                }
                b
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected RemoveRecord response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] RemoveRecord failed: {e}");
                false
            }
        }
    }

    fn push_undo(&mut self, label: &str) {
        if let Err(e) = self.client.request(PluginRequest::PushUndo {
            label: label.to_string(),
        }) {
            eprintln!("[plugin] push_undo failed: {e}");
        }
    }

    fn begin_undo_group(&mut self, label: &str) {
        let reply = self.client.request(PluginRequest::BeginUndoGroup {
            label: label.to_string(),
        });
        crate::ipc::report_group_reply("begin_undo_group", reply);
    }

    fn end_undo_group(&mut self) {
        let reply = self.client.request(PluginRequest::EndUndoGroup);
        crate::ipc::report_group_reply("end_undo_group", reply);
    }

    fn begin_undo_group_joining(&mut self, label: &str, tab_id: u64, version: u64) {
        let reply = self.client.request(PluginRequest::BeginUndoGroupJoining {
            label: label.to_string(),
            tab_id,
            version,
        });
        crate::ipc::report_group_reply("begin_undo_group_joining", reply);
    }

    fn query_entities(&mut self, query: &str) -> Result<crate::host::EntityPage, String> {
        match self.client.request(PluginRequest::QueryEntities {
            query: query.to_string(),
        }) {
            Ok(PluginResponse::EntityPage(page)) => page,
            Ok(other) => Err(format!("unexpected QueryEntities response: {other:?}")),
            Err(e) => Err(format!("QueryEntities failed: {e}")),
        }
    }

    fn set_dirty(&mut self) {
        if let Err(e) = self.client.request(PluginRequest::SetDirty) {
            eprintln!("[plugin] set_dirty failed: {e}");
        }
    }

    fn push_info(&mut self, msg: &str) {
        if let Err(e) = self
            .client
            .request(PluginRequest::PushInfo(msg.to_string()))
        {
            eprintln!("[plugin] push_info failed: {e}");
        }
    }

    fn push_output(&mut self, msg: &str) {
        if let Err(e) = self
            .client
            .request(PluginRequest::PushOutput(msg.to_string()))
        {
            eprintln!("[plugin] push_output failed: {e}");
        }
    }

    fn push_error(&mut self, msg: &str) {
        if let Err(e) = self
            .client
            .request(PluginRequest::PushError(msg.to_string()))
        {
            eprintln!("[plugin] push_error failed: {e}");
        }
    }

    fn register_command_name(&mut self, name: &str) {
        if let Err(e) = self
            .client
            .request(PluginRequest::RegisterCommandName(name.to_string()))
        {
            eprintln!("[plugin] register_command_name failed: {e}");
        }
    }

    fn unregister_command_name(&mut self, name: &str) {
        if let Err(e) = self
            .client
            .request(PluginRequest::UnregisterCommandName(name.to_string()))
        {
            eprintln!("[plugin] unregister_command_name failed: {e}");
        }
    }

    fn start_interactive(&mut self, command: Box<dyn InteractiveCommand>) {
        let id = self.next_command_id.get();
        self.next_command_id.set(id + 1);
        self.interactive.borrow_mut().insert(id, command);
        if let Err(e) = self
            .client
            .request(PluginRequest::StartInteractive { command_id: id })
        {
            eprintln!("[plugin] start_interactive failed: {e}");
        }
    }

    fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn Any + Send + Sync)> {
        // Per-tab plugin state stored in the host cannot cross the process
        // boundary because `dyn Any` is not serializable. Plugins should keep
        // their own state inside the plugin process.
        None
    }

    fn plugin_state_any_mut(&mut self, _plugin_id: &str) -> Option<&mut (dyn Any + Send + Sync)> {
        None
    }

    fn ensure_plugin_state_any(
        &mut self,
        _plugin_id: &'static str,
        _init: &mut dyn FnMut() -> Box<dyn Any + Send + Sync>,
    ) -> Option<&mut (dyn Any + Send + Sync)> {
        // Same limitation as `plugin_state_any`. This would need a serializable
        // state contract to work across processes. Degrade to `None` so plugins
        // keep running with state unavailable instead of crashing the runner.
        None
    }

    fn document_reader(&self) -> Box<dyn DocumentReader + '_> {
        {
            let mut view = self.doc_view.borrow_mut();
            if view.is_none() {
                *view = self.fetch_document_view();
            }
        }
        // Two attempts: a resize moved the snapshot to a NEW path, so the
        // cached view info goes stale; re-ask the host once before serving
        // the empty reader. Every failure stays logged (P2-7): the caller
        // still receives the contract answer shape.
        for attempt in 0..2 {
            let info = self.doc_view.borrow().clone();
            let Some(info) = info else {
                return Box::new(EmptyDocumentReader);
            };
            match SharedDocumentReader::<DocumentViewData>::open(Path::new(&info.path)) {
                Ok(reader) => return Box::new(reader),
                Err(e) => {
                    eprintln!(
                        "[plugin] failed to open document view at {}: {e}",
                        info.path
                    );
                    if attempt == 0 {
                        let refreshed = self.fetch_document_view();
                        eprintln!(
                            "[plugin] retrying the document view with refreshed view info: {}",
                            refreshed
                                .as_ref()
                                .map(|v| v.path.clone())
                                .unwrap_or_else(|| "none".to_string())
                        );
                        *self.doc_view.borrow_mut() = refreshed;
                    }
                }
            }
        }
        Box::new(EmptyDocumentReader)
    }

    fn document_path(&self, tab_id: u64) -> Option<std::path::PathBuf> {
        match self.client.request(PluginRequest::DocumentPath { tab_id }) {
            Ok(PluginResponse::DocumentPath(Some(path))) => Some(std::path::PathBuf::from(path)),
            Ok(PluginResponse::DocumentPath(None)) => None,
            Ok(other) => {
                eprintln!("[plugin] unexpected DocumentPath response: {other:?}");
                None
            }
            Err(e) => {
                eprintln!("[plugin] DocumentPath request failed: {e}");
                None
            }
        }
    }

    fn system_variable(&self, name: &str) -> Option<HostSettingValue> {
        match self.client.request(PluginRequest::GetSystemVariable {
            name: name.to_owned(),
        }) {
            Ok(PluginResponse::SystemVariable(value)) => value,
            _ => None,
        }
    }

    fn set_system_variable(
        &mut self,
        name: &str,
        value: HostSettingValue,
    ) -> Result<HostSettingValue, String> {
        match self.client.request(PluginRequest::SetSystemVariable {
            name: name.to_owned(),
            value,
        }) {
            Ok(PluginResponse::SystemVariableResult(result)) => {
                if result.is_ok() {
                    self.document_cache.clear();
                }
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected system variable response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn update_entities_transaction(
        &mut self,
        label: &str,
        entities: Vec<EntityType>,
    ) -> Result<(), String> {
        let handles: Vec<Handle> = entities.iter().map(|e| e.common().handle).collect();
        let full_refresh = entities
            .iter()
            .any(crate::ipc::snapshot_patch::edit_needs_full_refresh);
        match self
            .client
            .request(PluginRequest::UpdateEntitiesTransaction {
                label: label.to_owned(),
                entities,
            }) {
            Ok(PluginResponse::EntityTransactionResult(result)) => {
                if result.is_ok() {
                    if full_refresh {
                        self.document_cache.clear();
                    } else {
                        self.patch_cache(&handles, &[]);
                    }
                }
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected entity transaction response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn selection(&self) -> Vec<Handle> {
        match self.client.request(PluginRequest::GetSelection) {
            Ok(PluginResponse::Selection(handles)) => handles,
            _ => Vec::new(),
        }
    }

    fn solid_operation(
        &mut self,
        operation: crate::host::SolidOperation,
    ) -> Result<Handle, String> {
        match self
            .client
            .request(PluginRequest::SolidOperation { operation })
        {
            Ok(PluginResponse::SolidResult(result)) => {
                if result.is_ok() {
                    self.document_cache.clear();
                }
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected solid operation response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn run_command(
        &mut self,
        request: crate::host::CommandRequest,
    ) -> Result<crate::host::CommandOutcome, String> {
        match self.client.request(PluginRequest::RunCommand { request }) {
            Ok(PluginResponse::CommandResult(result)) => {
                self.document_cache.clear();
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected command response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn table_operation(
        &mut self,
        operation: crate::host::TableOperation,
    ) -> Result<Handle, String> {
        match self
            .client
            .request(PluginRequest::TableOperation { operation })
        {
            Ok(PluginResponse::TableResult(result)) => {
                if result.is_ok() {
                    self.document_cache.clear();
                }
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected table operation response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_selection(&mut self, handles: &[Handle]) -> Result<(), String> {
        match self.client.request(PluginRequest::SetSelection {
            handles: handles.to_vec(),
        }) {
            Ok(PluginResponse::SelectionResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected selection response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn add_layer(&mut self, config: crate::host::LayerConfig) -> Option<Handle> {
        match self.client.request(PluginRequest::AddLayer(config)) {
            Ok(PluginResponse::OptHandle(h)) => {
                if h.is_some() {
                    self.document_cache.clear();
                }
                h
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected AddLayer response: {other:?}");
                None
            }
            Err(e) => {
                eprintln!("[plugin] AddLayer request failed: {e}");
                None
            }
        }
    }

    fn modify_layer(&mut self, config: crate::host::LayerConfig) -> bool {
        match self.client.request(PluginRequest::ModifyLayer(config)) {
            Ok(PluginResponse::Bool(b)) => {
                if b {
                    self.document_cache.clear();
                }
                b
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected ModifyLayer response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] ModifyLayer request failed: {e}");
                false
            }
        }
    }

    fn execute_command(&mut self, cmd: &str) -> bool {
        match self
            .client
            .request(PluginRequest::ExecuteCommand(cmd.to_string()))
        {
            Ok(PluginResponse::Bool(b)) => {
                self.document_cache.clear();
                b
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected ExecuteCommand response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] ExecuteCommand request failed: {e}");
                false
            }
        }
    }

    fn create_xrecord(
        &mut self,
        dictionary_path: &[&str],
        name: &str,
        entries: Vec<crate::host::XRecordEntry>,
    ) -> Result<Handle, String> {
        match self.client.request(PluginRequest::CreateXRecord {
            dictionary_path: dictionary_path.iter().map(|s| s.to_string()).collect(),
            name: name.to_string(),
            entries,
        }) {
            Ok(PluginResponse::XRecordCreateResult(result)) => {
                if result.is_ok() {
                    self.document_cache.clear();
                }
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected XRecord create response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn read_xrecord(
        &self,
        dictionary_path: &[&str],
        name: &str,
    ) -> Result<Vec<crate::host::XRecordEntry>, String> {
        match self.client.request(PluginRequest::ReadXRecord {
            dictionary_path: dictionary_path.iter().map(|s| s.to_string()).collect(),
            name: name.to_string(),
        }) {
            Ok(PluginResponse::XRecordEntries(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected XRecord read response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn update_xrecord(
        &mut self,
        dictionary_path: &[&str],
        name: &str,
        entries: Vec<crate::host::XRecordEntry>,
    ) -> Result<Handle, String> {
        match self.client.request(PluginRequest::UpdateXRecord {
            dictionary_path: dictionary_path.iter().map(|s| s.to_string()).collect(),
            name: name.to_string(),
            entries,
        }) {
            Ok(PluginResponse::XRecordUpdateResult(result)) => {
                if result.is_ok() {
                    self.document_cache.clear();
                }
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected XRecord update response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn delete_xrecord(
        &mut self,
        dictionary_path: &[&str],
        name: &str,
    ) -> Result<crate::host::XRecord, String> {
        match self.client.request(PluginRequest::DeleteXRecord {
            dictionary_path: dictionary_path.iter().map(|s| s.to_string()).collect(),
            name: name.to_string(),
        }) {
            Ok(PluginResponse::XRecordDeleteResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected XRecord delete response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn list_xrecords(&self, dictionary_path: &[&str]) -> Result<Vec<String>, String> {
        match self.client.request(PluginRequest::ListXRecords {
            dictionary_path: dictionary_path.iter().map(|s| s.to_string()).collect(),
        }) {
            Ok(PluginResponse::XRecordNames(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected XRecord list response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_reference_only(&mut self, handle: Handle, reference_only: bool) -> Result<(), String> {
        match self.client.request(PluginRequest::SetReferenceOnly {
            handle,
            reference_only,
        }) {
            Ok(PluginResponse::SetReferenceOnlyResult(result)) => {
                if result.is_ok() {
                    self.document_cache.clear();
                }
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected reference-only response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn stage_parametric_chain(
        &mut self,
        reference_name: &str,
        chain: &crate::host::ParametricChain,
        tolerance: f64,
    ) -> Result<Vec<Handle>, String> {
        // API v14: declared chain in, reference-only display handles out.
        // A staged write mutates the document: the cached snapshot invalidates
        // like every write path.
        match self.client.request(PluginRequest::StageParametricChain {
            reference_name: reference_name.to_string(),
            chain: chain.clone(),
            tolerance,
        }) {
            Ok(PluginResponse::StageParametricChainResult(result)) => {
                if result.is_ok() {
                    self.document_cache.clear();
                }
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected parametric staging response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn sample_parametric(
        &self,
        chain: &crate::host::ParametricChain,
        s: f64,
    ) -> Result<Option<crate::host::ParametricSample>, String> {
        // API v14: pure evaluation, no write, no cache effect.
        match self.client.request(PluginRequest::SampleParametric {
            chain: chain.clone(),
            s,
        }) {
            Ok(PluginResponse::SampleParametricResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected parametric sample response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn register_plugin_class(
        &mut self,
        _plugin_id: &str,
        class: &crate::host::PluginClassDeclaration,
    ) -> Result<(), String> {
        // API v14: declared class in; session registry state (no document
        // mutation, no cache effect).
        match self.client.request(PluginRequest::RegisterPluginClass {
            class: class.clone(),
        }) {
            Ok(PluginResponse::RegisterPluginClassResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected class registration response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn stage_plugin_class_instance(
        &mut self,
        _plugin_id: &str,
        instance: &crate::host::PluginClassInstance,
    ) -> Result<Vec<Handle>, String> {
        // API v14: identity + design descriptor in, reference-only display
        // handles out. A staged write mutates the document: the cached
        // snapshot invalidates like every write path.
        match self
            .client
            .request(PluginRequest::StagePluginClassInstance {
                instance: instance.clone(),
            }) {
            Ok(PluginResponse::StagePluginClassInstanceResult(result)) => {
                if result.is_ok() {
                    self.document_cache.clear();
                }
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected instance staging response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn plugin_class_instance_properties(
        &self,
        handle: Handle,
    ) -> Result<Vec<crate::host::PluginClassParameterRow>, String> {
        // API v14: a pure read (the record row stays the values' truth):
        // no document mutation, no cache effect.
        match self
            .client
            .request(PluginRequest::PluginClassInstanceProperties { handle })
        {
            Ok(PluginResponse::PluginClassInstancePropertiesResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!(
                "unexpected class instance properties response: {other:?}"
            )),
            Err(error) => Err(error.to_string()),
        }
    }

    fn show_dialog(&mut self, dialog: crate::dialog::DialogDef) -> crate::dialog::DialogResponse {
        match self.client.request(PluginRequest::ShowDialog(dialog)) {
            Ok(PluginResponse::DialogResult(res)) => res,
            Ok(other) => {
                eprintln!("[plugin] unexpected ShowDialog response: {other:?}");
                crate::dialog::DialogResponse::Cancelled
            }
            Err(e) => {
                eprintln!("[plugin] ShowDialog request failed: {e}");
                crate::dialog::DialogResponse::Cancelled
            }
        }
    }

    fn register_panel(&mut self, panel: crate::dialog::PanelDef) -> bool {
        match self.client.request(PluginRequest::RegisterPanel(panel)) {
            Ok(PluginResponse::PanelRegistered(b)) => b,
            Ok(other) => {
                eprintln!("[plugin] unexpected RegisterPanel response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] RegisterPanel request failed: {e}");
                false
            }
        }
    }

    fn update_panel(
        &mut self,
        panel_id: &str,
        values: std::collections::HashMap<String, crate::dialog::DialogValue>,
    ) -> bool {
        match self.client.request(PluginRequest::UpdatePanel {
            panel_id: panel_id.to_string(),
            values,
        }) {
            Ok(PluginResponse::PanelUpdated(b)) => b,
            Ok(other) => {
                eprintln!("[plugin] unexpected UpdatePanel response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] UpdatePanel request failed: {e}");
                false
            }
        }
    }

    fn update_panel_values_extended(
        &mut self,
        panel_id: &str,
        values: crate::dialog::UpdatePanelValues,
    ) -> bool {
        match self.client.request(PluginRequest::UpdatePanelValues {
            panel_id: panel_id.to_string(),
            values,
        }) {
            Ok(PluginResponse::PanelUpdated(b)) => b,
            Ok(other) => {
                eprintln!("[plugin] unexpected UpdatePanelValues response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] UpdatePanelValues request failed: {e}");
                false
            }
        }
    }

    fn refresh_table(&mut self, panel_id: &str) -> bool {
        match self.client.request(PluginRequest::RefreshPanelTable {
            panel_id: panel_id.to_string(),
        }) {
            Ok(PluginResponse::Bool(done)) => done,
            Ok(other) => {
                eprintln!("[plugin] unexpected RefreshPanelTable response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] RefreshPanelTable request failed: {e}");
                false
            }
        }
    }

    fn toggle_panel(&mut self, panel_id: &str, show: Option<bool>) -> bool {
        match self.client.request(PluginRequest::TogglePanel {
            panel_id: panel_id.to_string(),
            show,
        }) {
            Ok(PluginResponse::PanelToggled(b)) => b,
            Ok(other) => {
                eprintln!("[plugin] unexpected TogglePanel response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] TogglePanel request failed: {e}");
                false
            }
        }
    }

    fn set_geo_location(
        &mut self,
        location: &crate::host::GeoLocation,
    ) -> Result<crate::host::Handle, String> {
        match self.client.request(PluginRequest::SetGeoLocation {
            location: location.clone(),
        }) {
            Ok(PluginResponse::GeoLocationSet(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected SetGeoLocation response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_ribbon_enabled(&mut self, tool_id: &str, enabled: bool) -> bool {
        matches!(
            self.client.request(PluginRequest::SetRibbonEnabled {
                tool_id: tool_id.to_owned(),
                enabled,
            }),
            Ok(PluginResponse::RibbonEnabledSet(true))
        )
    }

    fn set_status_text(&mut self, slot: &str, text: Option<&str>) -> bool {
        matches!(
            self.client.request(PluginRequest::SetStatusText {
                slot: slot.to_owned(),
                text: text.map(str::to_owned),
            }),
            Ok(PluginResponse::StatusTextSet(true))
        )
    }

    fn set_draw_order(
        &mut self,
        handles: &[document::Handle],
        placement: crate::host::DrawOrderPlacement,
    ) -> Result<(), String> {
        match self.client.request(PluginRequest::SetDrawOrder {
            handles: handles.to_vec(),
            placement,
        }) {
            Ok(PluginResponse::SetDrawOrderResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected SetDrawOrder response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_selection_properties(
        &mut self,
        tab_id: u64,
        revision: u64,
        sections: Vec<crate::host::PropertySection>,
    ) -> bool {
        match self.client.request(PluginRequest::SetSelectionProperties {
            tab_id,
            revision,
            sections,
        }) {
            Ok(PluginResponse::Bool(shown)) => shown,
            Ok(other) => {
                eprintln!("[plugin] unexpected SetSelectionProperties response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] SetSelectionProperties request failed: {e}");
                false
            }
        }
    }

    fn set_editable_selection_properties(
        &mut self,
        tab_id: u64,
        revision: u64,
        sections: Vec<crate::host::EditablePropertySection>,
    ) -> bool {
        match self.client.request(PluginRequest::SetEditableSelectionProperties {
            tab_id,
            revision,
            sections,
        }) {
            Ok(PluginResponse::Bool(shown)) => shown,
            Ok(other) => {
                eprintln!("[plugin] unexpected SetEditableSelectionProperties response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] SetEditableSelectionProperties request failed: {e}");
                false
            }
        }
    }

    fn set_map_sources(&mut self, tab_id: u64, sources: Vec<crate::live_map::MapSource>) -> bool {
        matches!(
            self.client.request(PluginRequest::SetMapSources { tab_id, sources }),
            Ok(PluginResponse::Bool(true))
        )
    }

    fn add_map_tiles(
        &mut self,
        source: &str,
        tiles: Vec<crate::live_map::MapTile>,
        trouble: Option<String>,
    ) -> bool {
        matches!(
            self.client.request(PluginRequest::AddMapTiles { source: source.to_owned(), tiles, trouble }),
            Ok(PluginResponse::Bool(true))
        )
    }

    fn plot_media_names(&mut self, device: &str) -> Result<Vec<String>, String> {
        match self.client.request(PluginRequest::PlotMediaNames { device: device.to_owned() }) {
            Ok(PluginResponse::PlotMediaNames(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected PlotMediaNames response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn xrefs(&mut self) -> Result<Vec<crate::host::XrefInfo>, String> {
        match self.client.request(PluginRequest::Xrefs) {
            Ok(PluginResponse::Xrefs(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected Xrefs response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn remove_geo_location(&mut self) -> Result<bool, String> {
        match self.client.request(PluginRequest::RemoveGeoLocation) {
            Ok(PluginResponse::GeoLocationRemoved(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected RemoveGeoLocation response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn panel_surface_publish(
        &mut self,
        panel_id: &str,
        scene: PanelScene,
    ) -> Result<SceneRevision, SurfaceReject> {
        match self.client.request(PluginRequest::PanelSurfacePublish {
            panel_id: panel_id.to_string(),
            surface: PanelSurface::Scene(scene),
        }) {
            Ok(PluginResponse::PanelSurfacePublished(result)) => result,
            Ok(other) => {
                eprintln!("[plugin] unexpected PanelSurfacePublish response: {other:?}");
                Err(SurfaceReject {
                    code: SurfaceRejectCode::Unattached,
                    current_revision: None,
                })
            }
            Err(e) => {
                eprintln!("[plugin] PanelSurfacePublish request failed: {e}");
                Err(SurfaceReject {
                    code: SurfaceRejectCode::Unattached,
                    current_revision: None,
                })
            }
        }
    }

    fn panel_widget_publish(
        &mut self,
        panel_id: &str,
        surface: WidgetSurface,
    ) -> Result<WidgetRevision, WidgetReject> {
        match self.client.request(PluginRequest::PanelSurfacePublish {
            panel_id: panel_id.to_string(),
            surface: PanelSurface::Widgets(surface),
        }) {
            Ok(PluginResponse::PanelWidgetPublished(result)) => result,
            Ok(other) => {
                eprintln!("[plugin] unexpected widget publish response: {other:?}");
                Err(WidgetReject {
                    code: WidgetRejectCode::Unattached,
                    current_revision: None,
                })
            }
            Err(e) => {
                eprintln!("[plugin] widget publish request failed: {e}");
                Err(WidgetReject {
                    code: WidgetRejectCode::Unattached,
                    current_revision: None,
                })
            }
        }
    }

    fn panel_surface_patch(
        &mut self,
        panel_id: &str,
        patch: crate::scene::ScenePatch,
    ) -> Result<SceneRevision, SurfaceReject> {
        match self.client.request(PluginRequest::PanelSurfacePatch {
            panel_id: panel_id.to_string(),
            patch,
        }) {
            Ok(PluginResponse::PanelSurfacePatchResult(result)) => result,
            Ok(other) => {
                eprintln!("[plugin] unexpected PanelSurfacePatch response: {other:?}");
                Err(SurfaceReject {
                    code: SurfaceRejectCode::Unattached,
                    current_revision: None,
                })
            }
            Err(e) => {
                eprintln!("[plugin] PanelSurfacePatch request failed: {e}");
                Err(SurfaceReject {
                    code: SurfaceRejectCode::Unattached,
                    current_revision: None,
                })
            }
        }
    }

    fn panel_surface_page(
        &mut self,
        panel_id: &str,
        page: crate::widget::WidgetPage,
    ) -> Result<crate::widget::WidgetRevision, WidgetReject> {
        match self.client.request(PluginRequest::PanelSurfacePage {
            panel_id: panel_id.to_string(),
            page,
        }) {
            Ok(PluginResponse::PanelSurfacePageResult(result)) => result,
            Ok(other) => {
                eprintln!("[plugin] unexpected PanelSurfacePage response: {other:?}");
                Err(WidgetReject {
                    code: WidgetRejectCode::Unattached,
                    current_revision: None,
                })
            }
            Err(e) => {
                eprintln!("[plugin] PanelSurfacePage request failed: {e}");
                Err(WidgetReject {
                    code: WidgetRejectCode::Unattached,
                    current_revision: None,
                })
            }
        }
    }

    fn panel_table_publish(
        &mut self,
        panel_id: &str,
        surface: crate::tables::TableSurface,
    ) -> Result<crate::tables::TableRevision, crate::tables::TableReject> {
        match self.client.request(PluginRequest::PanelSurfacePublish {
            panel_id: panel_id.to_string(),
            surface: PanelSurface::Tables(surface),
        }) {
            Ok(PluginResponse::PanelTablePublished(result)) => result,
            Ok(other) => {
                eprintln!("[plugin] unexpected table publish response: {other:?}");
                Err(crate::tables::TableReject {
                    code: crate::tables::TableRejectCode::Unattached,
                    current_revision: None,
                })
            }
            Err(e) => {
                eprintln!("[plugin] table publish request failed: {e}");
                Err(crate::tables::TableReject {
                    code: crate::tables::TableRejectCode::Unattached,
                    current_revision: None,
                })
            }
        }
    }

    fn panel_surface_table_patch(
        &mut self,
        panel_id: &str,
        patch: crate::tables::TablePatch,
    ) -> Result<crate::tables::TableRevision, crate::tables::TableReject> {
        match self.client.request(PluginRequest::PanelSurfaceTablePatch {
            panel_id: panel_id.to_string(),
            patch,
        }) {
            Ok(PluginResponse::PanelTablePatchResult(result)) => result,
            Ok(other) => {
                eprintln!("[plugin] unexpected table patch response: {other:?}");
                Err(crate::tables::TableReject {
                    code: crate::tables::TableRejectCode::Unattached,
                    current_revision: None,
                })
            }
            Err(e) => {
                eprintln!("[plugin] table patch request failed: {e}");
                Err(crate::tables::TableReject {
                    code: crate::tables::TableRejectCode::Unattached,
                    current_revision: None,
                })
            }
        }
    }

    fn panel_snapshot(&self, panel_id: &str) -> Result<crate::dialog::PanelSnapshot, String> {
        match self.client.request(PluginRequest::PanelSnapshot {
            panel_id: panel_id.to_string(),
        }) {
            Ok(PluginResponse::PanelSnapshot(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected PanelSnapshot response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn validate_parametric_chain(
        &self,
        chain: &crate::host::ParametricChain,
        tolerance: f64,
    ) -> Result<(), String> {
        // Pure validation: no document snapshot invalidation.
        match self.client.request(PluginRequest::ValidateParametricChain {
            chain: chain.clone(),
            tolerance,
        }) {
            Ok(PluginResponse::ValidateParametricChainResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!(
                "unexpected parametric validation response: {other:?}"
            )),
            Err(error) => Err(error.to_string()),
        }
    }

    fn update_entities(&mut self, entities: Vec<EntityType>) -> Vec<bool> {
        if entities.is_empty() {
            return Vec::new();
        }
        let len = entities.len();
        let meta: Vec<(Handle, bool)> = entities
            .iter()
            .map(|e| {
                (
                    e.common().handle,
                    crate::ipc::snapshot_patch::edit_needs_full_refresh(e),
                )
            })
            .collect();
        match self.client.request(PluginRequest::UpdateEntities(entities)) {
            Ok(PluginResponse::Bools(results)) => {
                match crate::ipc::snapshot_patch::plan_batch_patch(&meta, &results) {
                    None => self.document_cache.clear(),
                    Some(updated) if !updated.is_empty() => self.patch_cache(&updated, &[]),
                    Some(_) => {}
                }
                results
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected UpdateEntities response: {other:?}");
                vec![false; len]
            }
            Err(e) => {
                eprintln!("[plugin] UpdateEntities failed: {e}");
                vec![false; len]
            }
        }
    }

    fn remove_entities(&mut self, handles: Vec<Handle>) -> Vec<bool> {
        if handles.is_empty() {
            return Vec::new();
        }
        let len = handles.len();
        let meta: Vec<(Handle, bool)> = handles
            .iter()
            .map(|&h| {
                let nested =
                    self.document_cache.is_populated() && !self.document_cache.has_entity(h);
                (h, nested)
            })
            .collect();
        match self
            .client
            .request(PluginRequest::RemoveEntities { handles })
        {
            Ok(PluginResponse::Bools(results)) => {
                match crate::ipc::snapshot_patch::plan_batch_patch(&meta, &results) {
                    None => self.document_cache.clear(),
                    Some(removed) if !removed.is_empty() => self.patch_cache(&[], &removed),
                    Some(_) => {}
                }
                results
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected RemoveEntities response: {other:?}");
                vec![false; len]
            }
            Err(e) => {
                eprintln!("[plugin] RemoveEntities failed: {e}");
                vec![false; len]
            }
        }
    }
    fn op_invoke(
        &mut self,
        request: &crate::ops::OpRequest,
    ) -> Result<crate::ops::OpResponse, String> {
        crate::ops::encode_op_request(request).map_err(|e| e.to_string())?;
        match self.client.request(PluginRequest::OpInvoke {
            request: Box::new(request.clone()),
        }) {
            Ok(PluginResponse::OpResult(response)) => Ok(*response),
            Ok(other) => Err(format!("unexpected OpInvoke response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }
}

/// Sentinel reader used when the shared-memory view could not be initialized.
struct EmptyDocumentReader;

impl DocumentReader for EmptyDocumentReader {
    fn entity_count(&self) -> usize {
        0
    }
    fn for_each_entity(&self, _f: &mut dyn FnMut(ReaderEntity<'_>)) {}
    fn layer_name(&self, _handle: Handle) -> Option<&str> {
        None
    }
    fn app_id_name(&self, _handle: Handle) -> Option<&str> {
        None
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    use document::entities::Point;
    use document::{EntityType, Handle};
    use interprocess::local_socket::{
        GenericNamespaced, ListenerOptions, Stream, ToNsName,
        traits::{Listener, Stream as StreamTrait},
    };

    use crate::host::HostApi;
    use crate::ipc::client::{IpcClient, PluginHostApi};
    use crate::ipc::protocol::{HostToPlugin, PluginRequest, PluginResponse, PluginToHost};
    use crate::ipc::transport::{recv, send};

    fn unique_socket_name() -> String {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        format!("ocs_plugin_client_test_{}_{}", std::process::id(), n)
    }

    fn make_client() -> (PluginHostApi, Stream) {
        let name = unique_socket_name();
        let name_ref = name
            .clone()
            .to_ns_name::<GenericNamespaced>()
            .expect("valid name");
        let listener = ListenerOptions::new()
            .name(name_ref)
            .create_sync()
            .expect("listener");
        let client_name = name.clone();
        let client_thread = thread::spawn(move || {
            StreamTrait::connect(client_name.to_ns_name::<GenericNamespaced>().unwrap())
                .expect("connect")
        });
        let server = listener.accept().expect("accept");
        let client_stream = client_thread.join().expect("client thread");
        let client = IpcClient::from_stream(server);
        let api = PluginHostApi::new(
            client,
            0,
            std::rc::Rc::new(std::cell::RefCell::new(std::collections::HashMap::new())),
        );
        (api, client_stream)
    }

    #[test]
    fn ensure_plugin_state_does_not_panic_for_out_of_process_hosts() {
        let (mut api, _peer) = make_client();
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _ = api.ensure_plugin_state_any("opencad.demo", &mut || Box::new(7u32));
        }));
        assert!(
            outcome.is_ok(),
            "out-of-process ensure_plugin_state must degrade, not panic: {:?}",
            outcome.err()
        );
        assert!(
            api.ensure_plugin_state_any("opencad.demo", &mut || Box::new(7u32))
                .is_none()
        );
    }

    #[test]
    fn push_info_emits_request() {
        let (mut api, mut peer) = make_client();
        let peer_handle = thread::spawn(move || {
            let msg = recv::<PluginToHost>(&mut peer).unwrap();
            match msg {
                PluginToHost::Request(req) => match *req {
                    PluginRequest::PushInfo(s) => assert_eq!(s, "hello host"),
                    other => panic!("unexpected: {other:?}"),
                },
                other => panic!("unexpected: {other:?}"),
            }
            send(
                &mut peer,
                &HostToPlugin::Response(Box::new(PluginResponse::Ok)),
            )
            .unwrap();
        });
        api.push_info("hello host");
        peer_handle.join().unwrap();
    }

    #[test]
    fn validate_parametric_chain_awaits_typed_responses() {
        let (api, mut peer) = make_client();
        let chain = crate::host::ParametricChain {
            plane: crate::host::ParametricPlane::Plan,
            segments: Vec::new(),
            layer: String::new(),
        };
        let peer_handle = thread::spawn(move || {
            for result in [Ok(()), Err("hard-corner seam".to_owned())] {
                match recv::<PluginToHost>(&mut peer).unwrap() {
                    PluginToHost::Request(req) => match *req {
                        PluginRequest::ValidateParametricChain {
                            chain: decoded,
                            tolerance,
                        } => {
                            assert!(decoded.segments.is_empty());
                            assert_eq!(tolerance, 1e-3);
                        }
                        other => panic!("unexpected: {other:?}"),
                    },
                    other => panic!("unexpected: {other:?}"),
                }
                send(
                    &mut peer,
                    &HostToPlugin::Response(Box::new(
                        PluginResponse::ValidateParametricChainResult(result),
                    )),
                )
                .unwrap();
            }
        });
        assert_eq!(api.validate_parametric_chain(&chain, 1e-3), Ok(()));
        assert_eq!(
            api.validate_parametric_chain(&chain, 1e-3),
            Err("hard-corner seam".to_owned())
        );
        peer_handle.join().unwrap();
    }

    /// A scripted host: answers each request with `answer` and returns the
    /// request names in order once `count` requests were served.
    fn serve(
        mut peer: Stream,
        count: usize,
        answer: impl Fn(&PluginRequest) -> PluginResponse + Send + 'static,
    ) -> thread::JoinHandle<Vec<String>> {
        thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..count {
                let PluginToHost::Request(req) = recv::<PluginToHost>(&mut peer).unwrap() else {
                    panic!("expected a request");
                };
                let name = format!("{req:?}");
                seen.push(name.split([' ', '(', '{']).next().unwrap_or("").to_string());
                send(&mut peer, &HostToPlugin::Response(Box::new(answer(&req)))).unwrap();
            }
            seen
        })
    }

    fn snapshot_with_point() -> (document::Document, Handle) {
        let mut doc = document::Document::new();
        let _ = doc.app_ids.add(document::tables::AppId::new("CACHE_TEST"));
        let handle = doc
            .add_entity(EntityType::Point(Point::from_coords(1.0, 2.0, 3.0)))
            .unwrap();
        (doc, handle)
    }

    #[test]
    fn an_update_patches_the_cached_snapshot_instead_of_refetching_it() {
        let (api_doc, handle) = snapshot_with_point();
        let mut moved = api_doc.get_entity(handle).unwrap().clone();
        if let EntityType::Point(point) = &mut moved {
            point.location.x = 9.0;
        }
        let host_copy = moved.clone();
        let (mut api, peer) = make_client();
        let peer = serve(peer, 3, move |req| match req {
            PluginRequest::DocumentSnapshot => PluginResponse::Document(Box::new(api_doc.clone())),
            PluginRequest::UpdateEntity(_) => PluginResponse::Bool(true),
            PluginRequest::GetEntitiesBatch { handles } => {
                assert_eq!(handles, &vec![handle]);
                PluginResponse::GetEntitiesBatchResult(Ok(vec![Some(host_copy.clone())]))
            }
            other => panic!("unexpected: {other:?}"),
        });
        assert!(api.document().get_entity(handle).is_some());
        assert!(api.update_entity(moved));
        // Served from the patched snapshot: no second DocumentSnapshot.
        let EntityType::Point(point) = api.document().get_entity(handle).unwrap().clone() else {
            panic!("point");
        };
        assert_eq!(point.location.x, 9.0);
        assert_eq!(
            peer.join().unwrap(),
            ["DocumentSnapshot", "UpdateEntity", "GetEntitiesBatch"]
        );
    }

    #[test]
    fn records_are_read_from_and_mirrored_into_the_cached_snapshot() {
        let (api_doc, handle) = snapshot_with_point();
        let (mut api, peer) = make_client();
        let peer = serve(peer, 2, move |req| match req {
            PluginRequest::DocumentSnapshot => PluginResponse::Document(Box::new(api_doc.clone())),
            PluginRequest::WriteRecord { .. } => PluginResponse::Bool(true),
            other => panic!("unexpected: {other:?}"),
        });
        let _ = api.document();
        // No record yet: answered from the snapshot, no ReadRecord round trip.
        assert!(api.read_record(handle, "CACHE_TEST").is_none());
        let mut record = document::xdata::ExtendedDataRecord::new("CACHE_TEST");
        record.add_value(document::xdata::XDataValue::String("stamp".into()));
        assert!(api.write_record(handle, record.clone()));
        assert_eq!(api.read_record(handle, "CACHE_TEST"), Some(&record));
        assert_eq!(peer.join().unwrap(), ["DocumentSnapshot", "WriteRecord"]);
    }

    #[test]
    fn a_record_of_a_new_application_refetches_the_snapshot() {
        // The host registers an unknown application id, so the cached APPID
        // table would be stale: the cache is dropped instead of patched.
        let (api_doc, handle) = snapshot_with_point();
        let (mut api, peer) = make_client();
        let peer = serve(peer, 3, move |req| match req {
            PluginRequest::DocumentSnapshot => PluginResponse::Document(Box::new(api_doc.clone())),
            PluginRequest::WriteRecord { .. } => PluginResponse::Bool(true),
            other => panic!("unexpected: {other:?}"),
        });
        let _ = api.document();
        assert!(api.write_record(
            handle,
            document::xdata::ExtendedDataRecord::new("OTHER_APP")
        ));
        let _ = api.document();
        assert_eq!(
            peer.join().unwrap(),
            ["DocumentSnapshot", "WriteRecord", "DocumentSnapshot"]
        );
    }

    #[test]
    fn a_failed_batch_read_refetches_the_snapshot() {
        let (api_doc, handle) = snapshot_with_point();
        let entity = api_doc.get_entity(handle).unwrap().clone();
        let (mut api, peer) = make_client();
        let peer = serve(peer, 4, move |req| match req {
            PluginRequest::DocumentSnapshot => PluginResponse::Document(Box::new(api_doc.clone())),
            PluginRequest::UpdateEntity(_) => PluginResponse::Bool(true),
            PluginRequest::GetEntitiesBatch { .. } => {
                PluginResponse::GetEntitiesBatchResult(Err("busy".to_string()))
            }
            other => panic!("unexpected: {other:?}"),
        });
        let _ = api.document();
        assert!(api.update_entity(entity));
        let _ = api.document();
        assert_eq!(
            peer.join().unwrap(),
            [
                "DocumentSnapshot",
                "UpdateEntity",
                "GetEntitiesBatch",
                "DocumentSnapshot"
            ]
        );
    }

    #[test]
    fn burst_writes_coalesce_into_a_single_lazy_batch_patch() {
        let (api_doc, existing_h) = snapshot_with_point();
        let added_h1 = Handle::new(existing_h.value() + 10);
        let added_h2 = Handle::new(existing_h.value() + 11);
        let mut p1 = Point::from_coords(10.0, 0.0, 0.0);
        p1.common.handle = added_h1;
        let mut p2 = Point::from_coords(20.0, 0.0, 0.0);
        p2.common.handle = added_h2;
        let mut moved = api_doc.get_entity(existing_h).unwrap().clone();
        if let EntityType::Point(pt) = &mut moved {
            pt.location.y = 5.0;
        }
        let host_p1 = EntityType::Point(p1);
        let host_p2 = EntityType::Point(p2);
        let host_moved = moved.clone();
        let add_seq = std::sync::atomic::AtomicU64::new(0);
        let (mut api, peer) = make_client();
        let peer = serve(peer, 6, move |req| match req {
            PluginRequest::DocumentSnapshot => PluginResponse::Document(Box::new(api_doc.clone())),
            PluginRequest::AddEntity(_) => {
                let n = add_seq.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                PluginResponse::Handle(if n == 0 { added_h1 } else { added_h2 })
            }
            PluginRequest::UpdateEntity(_) => PluginResponse::Bool(true),
            PluginRequest::GetEntitiesBatch { handles } => {
                assert_eq!(handles, &vec![added_h1, added_h2, existing_h]);
                PluginResponse::GetEntitiesBatchResult(Ok(vec![
                    Some(host_p1.clone()),
                    Some(host_p2.clone()),
                    Some(host_moved.clone()),
                ]))
            }
            other => panic!("unexpected: {other:?}"),
        });

        let _ = api.document();
        assert_eq!(api.add_entity(EntityType::Point(Point::new())), added_h1);
        assert_eq!(api.add_entity(EntityType::Point(Point::new())), added_h2);
        // Updating the same handle twice deduplicates into one handle in GetEntitiesBatch.
        assert!(api.update_entity(moved.clone()));
        assert!(api.update_entity(moved));

        let doc = api.document();
        assert!(doc.get_entity(added_h1).is_some());
        assert!(doc.get_entity(added_h2).is_some());
        let EntityType::Point(pt) = doc.get_entity(existing_h).unwrap() else {
            panic!("point");
        };
        assert_eq!(pt.location.y, 5.0);
        assert_eq!(
            peer.join().unwrap(),
            [
                "DocumentSnapshot",
                "AddEntity",
                "AddEntity",
                "UpdateEntity",
                "UpdateEntity",
                "GetEntitiesBatch"
            ]
        );
    }

    #[test]
    fn add_then_remove_cancels_lazy_patch_without_invalidating_cache() {
        let (api_doc, existing_h) = snapshot_with_point();
        let temp_h = Handle::new(existing_h.value() + 20);
        let (mut api, peer) = make_client();
        let peer = serve(peer, 3, move |req| match req {
            PluginRequest::DocumentSnapshot => PluginResponse::Document(Box::new(api_doc.clone())),
            PluginRequest::AddEntity(_) => PluginResponse::Handle(temp_h),
            PluginRequest::RemoveEntity { handle } => {
                assert_eq!(*handle, temp_h);
                PluginResponse::Bool(true)
            }
            other => panic!("unexpected: {other:?}"),
        });

        let _ = api.document();
        assert_eq!(api.add_entity(EntityType::Point(Point::new())), temp_h);
        assert!(api.remove_entity(temp_h));
        // Neither GetEntitiesBatch nor a second DocumentSnapshot is needed.
        assert!(api.document().get_entity(temp_h).is_none());
        assert!(api.document().get_entity(existing_h).is_some());
        assert_eq!(
            peer.join().unwrap(),
            ["DocumentSnapshot", "AddEntity", "RemoveEntity"]
        );
    }

    #[test]
    fn invalidation_drops_pending_lazy_patches_without_batch_read() {
        let (api_doc, existing_h) = snapshot_with_point();
        let added_h = Handle::new(existing_h.value() + 30);
        let (mut api, peer) = make_client();
        let peer = serve(peer, 4, move |req| match req {
            PluginRequest::DocumentSnapshot => PluginResponse::Document(Box::new(api_doc.clone())),
            PluginRequest::AddEntity(_) => PluginResponse::Handle(added_h),
            PluginRequest::SetSystemVariable { .. } => {
                PluginResponse::SystemVariableResult(Ok(crate::host::HostSettingValue::Text(
                    "0".into(),
                )))
            }
            other => panic!("unexpected: {other:?}"),
        });

        let _ = api.document();
        assert_eq!(api.add_entity(EntityType::Point(Point::new())), added_h);
        assert!(
            api.set_system_variable("CLAYER", crate::host::HostSettingValue::Text("0".into()))
                .is_ok()
        );
        let _ = api.document();
        assert_eq!(
            peer.join().unwrap(),
            [
                "DocumentSnapshot",
                "AddEntity",
                "SetSystemVariable",
                "DocumentSnapshot"
            ]
        );
    }

    #[test]
    fn read_record_flushes_dirty_handle_and_returns_written_xdata() {
        let (api_doc, existing_h) = snapshot_with_point();
        let added_h = Handle::new(existing_h.value() + 40);
        let mut record = document::xdata::ExtendedDataRecord::new("CACHE_TEST");
        record.add_value(document::xdata::XDataValue::String("hello".into()));
        let mut host_pt = Point::from_coords(4.0, 5.0, 6.0);
        host_pt.common.handle = added_h;
        host_pt.common.extended_data.add_record(record.clone());
        let host_ent = EntityType::Point(host_pt);
        let (mut api, peer) = make_client();
        let peer = serve(peer, 4, move |req| match req {
            PluginRequest::DocumentSnapshot => PluginResponse::Document(Box::new(api_doc.clone())),
            PluginRequest::AddEntity(_) => PluginResponse::Handle(added_h),
            PluginRequest::WriteRecord { .. } => PluginResponse::Bool(true),
            PluginRequest::GetEntitiesBatch { handles } => {
                assert_eq!(handles, &vec![added_h]);
                PluginResponse::GetEntitiesBatchResult(Ok(vec![Some(host_ent.clone())]))
            }
            other => panic!("unexpected: {other:?}"),
        });

        let _ = api.document();
        assert_eq!(api.add_entity(EntityType::Point(Point::new())), added_h);
        assert!(api.write_record(added_h, record.clone()));
        assert_eq!(api.read_record(added_h, "CACHE_TEST"), Some(&record));
        assert_eq!(
            peer.join().unwrap(),
            [
                "DocumentSnapshot",
                "AddEntity",
                "WriteRecord",
                "GetEntitiesBatch"
            ]
        );
    }

    #[test]
    fn add_entity_awaits_handle_response() {
        let (mut api, mut peer) = make_client();
        let peer_handle = thread::spawn(move || {
            let msg = recv::<PluginToHost>(&mut peer).unwrap();
            match msg {
                PluginToHost::Request(req) => match *req {
                    PluginRequest::AddEntity(_) => {}
                    other => panic!("unexpected: {other:?}"),
                },
                other => panic!("unexpected: {other:?}"),
            }
            send(
                &mut peer,
                &HostToPlugin::Response(Box::new(PluginResponse::Handle(Handle::new(42)))),
            )
            .unwrap();
        });
        let handle = api.add_entity(EntityType::Point(Point::new()));
        peer_handle.join().unwrap();
        assert_eq!(handle, Handle::new(42));
    }

    #[test]
    fn add_entities_awaits_handles_response() {
        let (mut api, mut peer) = make_client();
        let peer_handle = thread::spawn(move || {
            let msg = recv::<PluginToHost>(&mut peer).unwrap();
            match msg {
                PluginToHost::Request(req) => match *req {
                    PluginRequest::AddEntities(v) => assert_eq!(v.len(), 3),
                    other => panic!("unexpected: {other:?}"),
                },
                other => panic!("unexpected: {other:?}"),
            }
            send(
                &mut peer,
                &HostToPlugin::Response(Box::new(PluginResponse::Handles(vec![
                    Handle::new(10),
                    Handle::new(11),
                    Handle::new(12),
                ]))),
            )
            .unwrap();
        });
        let handles = api.add_entities(vec![
            EntityType::Point(Point::new()),
            EntityType::Point(Point::new()),
            EntityType::Point(Point::new()),
        ]);
        peer_handle.join().unwrap();
        assert_eq!(
            handles,
            vec![Handle::new(10), Handle::new(11), Handle::new(12)]
        );
    }

    #[test]
    fn update_entity_awaits_bool_response() {
        let (mut api, mut peer) = make_client();
        let peer_handle = thread::spawn(move || {
            let msg = recv::<PluginToHost>(&mut peer).unwrap();
            match msg {
                PluginToHost::Request(req) => match *req {
                    PluginRequest::UpdateEntity(_) => {}
                    other => panic!("unexpected: {other:?}"),
                },
                other => panic!("unexpected: {other:?}"),
            }
            send(
                &mut peer,
                &HostToPlugin::Response(Box::new(PluginResponse::Bool(true))),
            )
            .unwrap();
        });
        assert!(api.update_entity(EntityType::Point(Point::new())));
        peer_handle.join().unwrap();
    }

    #[test]
    fn remove_entity_awaits_bool_response() {
        let (mut api, mut peer) = make_client();
        let peer_handle = thread::spawn(move || {
            let msg = recv::<PluginToHost>(&mut peer).unwrap();
            match msg {
                PluginToHost::Request(req) => match *req {
                    PluginRequest::RemoveEntity { handle } => {
                        assert_eq!(handle, Handle::new(7));
                    }
                    other => panic!("unexpected: {other:?}"),
                },
                other => panic!("unexpected: {other:?}"),
            }
            send(
                &mut peer,
                &HostToPlugin::Response(Box::new(PluginResponse::Bool(true))),
            )
            .unwrap();
        });
        assert!(api.remove_entity(Handle::new(7)));
        peer_handle.join().unwrap();
    }

    #[test]
    fn xrecord_requests_await_their_typed_responses() {
        let (mut api, mut peer) = make_client();
        let peer_handle = thread::spawn(move || {
            let msg = recv::<PluginToHost>(&mut peer).unwrap();
            match msg {
                PluginToHost::Request(req) => match *req {
                    PluginRequest::CreateXRecord {
                        dictionary_path,
                        name,
                        entries,
                    } => {
                        assert_eq!(dictionary_path, vec!["CVIFC".to_owned()]);
                        assert_eq!(name, "alpha");
                        assert_eq!(
                            entries,
                            vec![crate::host::XRecordEntry::string(1, "{\"k\":\"road\"}")]
                        );
                    }
                    other => panic!("unexpected: {other:?}"),
                },
                other => panic!("unexpected: {other:?}"),
            }
            send(
                &mut peer,
                &HostToPlugin::Response(Box::new(PluginResponse::XRecordCreateResult(Ok(
                    Handle::new(21),
                )))),
            )
            .unwrap();
            let msg = recv::<PluginToHost>(&mut peer).unwrap();
            match msg {
                PluginToHost::Request(req) => match *req {
                    PluginRequest::ListXRecords { dictionary_path } => {
                        assert_eq!(dictionary_path, vec!["CVIFC".to_owned()]);
                    }
                    other => panic!("unexpected: {other:?}"),
                },
                other => panic!("unexpected: {other:?}"),
            }
            send(
                &mut peer,
                &HostToPlugin::Response(Box::new(PluginResponse::XRecordNames(Ok(vec![
                    "alpha".to_owned(),
                ])))),
            )
            .unwrap();
        });
        assert_eq!(
            api.create_xrecord(
                &["CVIFC"],
                "alpha",
                vec![crate::host::XRecordEntry::string(1, "{\"k\":\"road\"}")]
            )
            .unwrap(),
            Handle::new(21)
        );
        assert_eq!(
            api.list_xrecords(&["CVIFC"]).unwrap(),
            vec!["alpha".to_owned()]
        );
        peer_handle.join().unwrap();
    }
}
