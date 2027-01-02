//! Plugin-side V4 IPC client and `HostApi` proxy.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use document::xdata::ExtendedDataRecord;
use document::{Document, EntityType, Handle};
use interprocess::TryClone;
use interprocess::local_socket::traits::Stream as StreamTrait;
use interprocess::local_socket::{GenericNamespaced, Stream, ToNsName};

use crate::host::{
    DocumentReader, ExecutionResult, HostApi, HostNotification, HostSettingValue,
    InteractiveCommand, PluginNotification, PluginRequestError, PluginRequestSender, ReaderEntity,
};
use crate::ipc::protocol::{
    HostRequest, HostResponse, PluginRequest, PluginResponse, RunnerHandshake,
};
use crate::ipc::snapshot_patch::SnapshotCache;
use crate::ipc::transport::{TransportError, recv, send};
use crate::ipc::v4::protocol::{
    HostToPluginV4, NotificationEnvelope, PluginToHostV4, V4_PROTOCOL_VERSION,
};
use crate::shm::{DocumentViewData, DocumentViewInfo, SharedDocumentReader};

/// Default capacity of the bounded host→plugin notification queue.
const DEFAULT_NOTIFY_QUEUE_SIZE: usize = 1024;

/// Minimum interval between verbose drop logs to avoid spam.
const DROP_LOG_INTERVAL: Duration = Duration::from_secs(1);

/// Bounded queue of host→plugin notifications delivered to the plugin runner
/// loop and/or `HostApi::try_recv_notification`.
///
/// A shared deque instead of an `mpsc::sync_channel` so the reader can give
/// latest-wins priority to selection-change notifications: the firetest
/// diag round (-08..-13, 2026-11-14) showed an op-driven load flood can park
/// a `SelectionChangedV4` message behind hundreds of stale Document/Drawing
/// events for the whole poll window, so the plugin's panel refresh never saw
/// the selection change. The deque lets the reader coalesce and front-place
/// those messages; see the enqueue site in `reader_thread`.
type NotificationQueue = VecDeque<(Option<u64>, HostNotification)>;

/// Maximum number of unanswered pipelined `post` requests before falling back
/// to a synchronous `request` round-trip for natural backpressure.
const MAX_PIPELINED_POSTS: usize = 128;

/// Shared state between the plugin main thread, the reader thread, and any
/// cloned `V4PluginHostApi` proxies.
struct Shared {
    writer: Mutex<Stream>,
    next_id: AtomicU64,
    in_flight: Mutex<HashMap<u64, Option<mpsc::Sender<PluginResponse>>>>,
}

/// A frame the V4 reader thread delivers to the plugin runner loop.
pub enum RunnerFrame {
    Request { id: u64, payload: HostRequest },
}

/// Plugin-side V4 connection to the host.
pub struct V4Client {
    shared: Arc<Shared>,
    notifications: Arc<Mutex<NotificationQueue>>,
    runner_queue: mpsc::Receiver<RunnerFrame>,
}

impl V4Client {
    /// Connect to the host socket, send the V4 handshake, and start the reader
    /// thread. The writer half is kept for synchronous `HostApi` calls; the
    /// reader half is moved into a background thread.
    pub fn connect_handshake(
        name: &str,
        token: &str,
    ) -> Result<Self, crate::ipc::transport::TransportError> {
        let name = name
            .to_ns_name::<GenericNamespaced>()
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidInput, e))?;
        let mut stream = StreamTrait::connect(name)?;

        // Send the V4 handshake on the unsplit stream before spawning the
        // reader thread.
        send(
            &mut stream,
            &RunnerHandshake::TokenV4 {
                token: token.to_string(),
                protocol_version: V4_PROTOCOL_VERSION,
            },
        )?;

        // Split the stream into read/write halves so the reader can block on
        // `recv` without stalling synchronous sends from the main thread.
        let reader = stream.try_clone().map_err(|e| {
            crate::ipc::transport::TransportError::Io(std::io::Error::other(format!(
                "stream try_clone failed: {e}"
            )))
        })?;

        let (runner_tx, runner_rx) = mpsc::channel();

        let shared = Arc::new(Shared {
            writer: Mutex::new(stream),
            next_id: AtomicU64::new(1),
            in_flight: Mutex::new(HashMap::new()),
        });

        let shared_for_reader = Arc::clone(&shared);
        let notifications = Arc::new(Mutex::new(
            VecDeque::<(Option<u64>, HostNotification)>::new(),
        ));
        let notifications_for_loop = Arc::clone(&notifications);
        let limit = notify_queue_size();
        std::thread::spawn(move || {
            reader_thread(reader, shared_for_reader, runner_tx, notifications, limit)
        });

        Ok(Self {
            shared,
            notifications: notifications_for_loop,
            runner_queue: runner_rx,
        })
    }

    /// Block until the next host request arrives for the runner loop.
    pub fn recv_runner_frame(&self) -> Result<RunnerFrame, mpsc::RecvError> {
        self.runner_queue.recv()
    }

    /// Wait up to `timeout` for a host request so the runner can also drain
    /// notifications while otherwise idle.
    pub fn recv_runner_frame_timeout(
        &self,
        timeout: Duration,
    ) -> Result<RunnerFrame, mpsc::RecvTimeoutError> {
        self.runner_queue.recv_timeout(timeout)
    }

    /// Non-blocking poll for host-to-plugin notifications.
    pub fn try_recv_notification(&self) -> Option<(Option<u64>, HostNotification)> {
        let mut queue = self.notifications.lock().unwrap_or_else(|e| e.into_inner());
        queue.pop_front()
    }

    /// Send a plugin response for a host request.
    pub fn send_response(
        &self,
        id: u64,
        resp: HostResponse,
    ) -> Result<(), crate::ipc::transport::TransportError> {
        let mut writer = self.shared.writer.lock().unwrap_or_else(|e| e.into_inner());
        send(&mut writer, &PluginToHostV4::Response { id, payload: resp })
    }

    /// Send a plugin-to-host notification.
    pub fn notify_plugin(&self, command_id: Option<u64>, notification: PluginNotification) {
        let envelope = NotificationEnvelope {
            command_id,
            payload: notification,
        };
        let mut writer = self.shared.writer.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = send(&mut writer, &PluginToHostV4::Notification(envelope)) {
            eprintln!("[plugin] notify_plugin failed: {e}");
        }
    }

    /// Build a callback that sends a delayed `CodeExecutionResult` response for
    /// the given request id. Used by `start_execute_code` implementations that
    /// run REPL code on a background thread.
    pub fn execute_code_responder(&self, id: u64) -> Box<dyn FnOnce(ExecutionResult) + Send> {
        let shared = Arc::clone(&self.shared);
        Box::new(move |result| {
            let mut writer = shared.writer.lock().unwrap_or_else(|e| e.into_inner());
            let _ = send(
                &mut writer,
                &PluginToHostV4::Response {
                    id,
                    payload: HostResponse::CodeExecutionResult(result),
                },
            );
        })
    }

    /// Create a `HostApi` proxy backed by this V4 connection.
    pub fn plugin_host_api(
        &self,
        tab_index: usize,
        interactive: Rc<RefCell<HashMap<u64, Box<dyn InteractiveCommand>>>>,
    ) -> V4PluginHostApi {
        V4PluginHostApi::new(
            Arc::clone(&self.shared),
            Arc::clone(&self.notifications),
            tab_index,
            interactive,
        )
    }

    /// Create a `HostApi` proxy whose requests name the drawing of tab
    /// `tab_id` (API v65): the host serves them there, though another drawing
    /// is in front. `None` names none: the requests are served in the
    /// drawing in front.
    pub fn plugin_host_api_for_tab(
        &self,
        tab_id: Option<u64>,
        interactive: Rc<RefCell<HashMap<u64, Box<dyn InteractiveCommand>>>>,
    ) -> V4PluginHostApi {
        let proxy = self.plugin_host_api(0, interactive);
        proxy.tab_id_cache.set(tab_id);
        proxy
    }
}

/// Read once when a connection starts, not for every notification.
fn notify_queue_size() -> usize {
    std::env::var("OCS_PLUGIN_NOTIFY_QUEUE_SIZE")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_NOTIFY_QUEUE_SIZE)
        .max(1)
}

/// Background reader thread: deserialize frames and route them to the
/// appropriate sink. Panics are caught so one bad frame does not escape the
/// thread; the error is logged and the thread exits, which closes the shared
/// channels and signals process death to waiters.
fn reader_thread(
    mut reader: Stream,
    shared: Arc<Shared>,
    runner_tx: mpsc::Sender<RunnerFrame>,
    notifications: Arc<Mutex<NotificationQueue>>,
    limit: usize,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut last_drop_log: Option<Instant> = None;
        loop {
            match recv::<HostToPluginV4>(&mut reader) {
                Ok(HostToPluginV4::Response { id, payload }) => {
                    let slot = shared
                        .in_flight
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&id);
                    match slot {
                        Some(Some(tx)) => {
                            let _ = tx.send(payload);
                        }
                        Some(None) => {}
                        None => {
                            eprintln!("[plugin] V4 reader: unexpected response id={id}");
                        }
                    }
                }
                Ok(HostToPluginV4::Notification(envelope)) => {
                    let is_sel4 = matches!(
                        &envelope.payload,
                        HostNotification::SelectionChangedV4 { .. }
                    );
                    let mut queue = notifications.lock().unwrap_or_else(|e| e.into_inner());
                    if is_sel4 {
                        // Latest-wins, head-priority: a selection change is
                        // superseded by any newer one, and a refresh only needs
                        // the current selection (the handler re-reads it from
                        // the host). Without this, an op-driven load flood can
                        // park the message behind hundreds of stale
                        // Document/Drawing events and the panel refresh misses
                        // the poll window (2026-11-14 firetest diag).
                        queue.retain(|(_, n)| {
                            !matches!(n, HostNotification::SelectionChangedV4 { .. })
                        });
                        queue.push_front((envelope.command_id, envelope.payload));
                    } else if queue.len() >= limit {
                        // Full: drop the newest (this one), as a bounded
                        // channel's `try_send` does; the queued items, a
                        // fronted selection change among them, stay.
                        let now = Instant::now();
                        let should_log = last_drop_log
                            .map(|t| now.duration_since(t) >= DROP_LOG_INTERVAL)
                            .unwrap_or(true);
                        if should_log && crate::process::verbose() {
                            eprintln!("[plugin] V4 notification queue full; dropping newest");
                            last_drop_log = Some(now);
                        }
                    } else {
                        queue.push_back((envelope.command_id, envelope.payload));
                    }
                }
                Ok(HostToPluginV4::Request { id, payload }) => {
                    if runner_tx
                        .send(RunnerFrame::Request { id, payload })
                        .is_err()
                    {
                        // Runner loop has exited; stop reading.
                        break;
                    }
                }
                Err(TransportError::Disconnected) => {
                    // Host closed the connection; normal during shutdown.
                    break;
                }
                Err(e) => {
                    eprintln!("[plugin] V4 reader error: {e}");
                    break;
                }
            }
        }
    }));
    shared
        .in_flight
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clear();
}

/// `HostApi` implementation used inside the plugin process over the V4
/// multiplexed socket.
pub struct V4PluginHostApi {
    shared: Arc<Shared>,
    notifications: Arc<Mutex<NotificationQueue>>,
    tab_index: usize,
    document_cache: SnapshotCache,
    interactive: Rc<RefCell<HashMap<u64, Box<dyn InteractiveCommand>>>>,
    next_command_id: Cell<u64>,
    record_cache: RefCell<HashMap<(Handle, String), &'static ExtendedDataRecord>>,
    doc_view: RefCell<Option<DocumentViewInfo>>,
    doc_view_v4: RefCell<Option<(u64, DocumentViewInfo)>>,
    tab_id_cache: Cell<Option<u64>>,
}

impl V4PluginHostApi {
    fn new(
        shared: Arc<Shared>,
        notifications: Arc<Mutex<NotificationQueue>>,
        tab_index: usize,
        interactive: Rc<RefCell<HashMap<u64, Box<dyn InteractiveCommand>>>>,
    ) -> Self {
        Self {
            shared,
            notifications,
            tab_index,
            document_cache: SnapshotCache::new(),
            interactive,
            next_command_id: Cell::new(1),
            record_cache: RefCell::new(HashMap::new()),
            doc_view: RefCell::new(None),
            doc_view_v4: RefCell::new(None),
            tab_id_cache: Cell::new(None),
        }
    }

    fn request(
        &self,
        req: PluginRequest,
    ) -> Result<PluginResponse, crate::ipc::transport::TransportError> {
        send_plugin_request(&self.shared, self.tab_id_cache.get(), req)
    }

    fn fetch_entities_batch(&self, handles: &[Handle]) -> Option<Vec<Option<EntityType>>> {
        match self.request(PluginRequest::GetEntitiesBatch {
            handles: handles.to_vec(),
        }) {
            Ok(PluginResponse::GetEntitiesBatchResult(Ok(list))) => Some(list),
            _ => None,
        }
    }

    fn flush_dirty_cache(&self) {
        self.document_cache
            .flush_dirty_with(|handles| self.fetch_entities_batch(handles));
    }

    /// Keep the cached snapshot up to date after this plugin's own edit
    /// (see [`snapshot_patch`](crate::ipc::snapshot_patch)): drop `removed`
    /// handles immediately in-place and defer `refreshed` handles until the
    /// next snapshot read so burst writes coalesce into one `GetEntitiesBatch`.
    fn patch_cache(&mut self, refreshed: &[Handle], removed: &[Handle]) {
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
        self.document_cache.mirror_record(handle, app_name, record);
    }

    /// Ask the host for the drawing. The cache does not keep a failure.
    fn fetch_document(&self) -> Result<Document, String> {
        match self.request(PluginRequest::DocumentSnapshot) {
            Ok(PluginResponse::Document(doc)) => Ok(*doc),
            Ok(other) => Err(format!("unexpected DocumentSnapshot response: {other:?}")),
            Err(e) => Err(format!("failed to fetch document snapshot: {e}")),
        }
    }
}

/// Send a single plugin-to-host request using the shared V4 connection state.
/// This is the inner logic shared by [`V4PluginHostApi::request`] and the
/// thread-safe [`V4PluginRequestSender`].
fn send_plugin_request(
    shared: &Arc<Shared>,
    tab_id: Option<u64>,
    req: PluginRequest,
) -> Result<PluginResponse, crate::ipc::transport::TransportError> {
    crate::ipc::codec_free::check_request(&req)?;
    let id = shared.next_id.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = mpsc::channel();
    shared
        .in_flight
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(id, Some(tx));
    let send_result = {
        let mut writer = shared.writer.lock().unwrap_or_else(|e| e.into_inner());
        send(
            &mut writer,
            &PluginToHostV4::Request {
                id,
                tab_id,
                payload: req,
            },
        )
    };
    if let Err(error) = send_result {
        shared
            .in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        return Err(error);
    }
    match rx.recv() {
        Ok(resp) => Ok(resp),
        Err(_) => Err(crate::ipc::transport::TransportError::Io(
            std::io::Error::new(
                std::io::ErrorKind::NotConnected,
                "V4 reader thread disconnected",
            ),
        )),
    }
}

/// Pipeline a fire-and-forget request onto the V4 stream without blocking for
/// its response while keeping strict socket write order, falling back to a
/// synchronous round-trip once `MAX_PIPELINED_POSTS` are already in flight.
fn send_plugin_request_pipelined(
    shared: &Arc<Shared>,
    tab_id: Option<u64>,
    req: PluginRequest,
) -> Result<(), crate::ipc::transport::TransportError> {
    crate::ipc::codec_free::check_request(&req)?;
    let id = shared.next_id.fetch_add(1, Ordering::Relaxed);
    let can_pipeline = {
        let mut guard = shared.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        if guard.len() >= MAX_PIPELINED_POSTS {
            false
        } else {
            guard.insert(id, None);
            true
        }
    };
    if !can_pipeline {
        return send_plugin_request(shared, tab_id, req).map(|_| ());
    }
    let send_result = {
        let mut writer = shared.writer.lock().unwrap_or_else(|e| e.into_inner());
        send(
            &mut writer,
            &PluginToHostV4::Request {
                id,
                tab_id,
                payload: req,
            },
        )
    };
    if let Err(error) = send_result {
        shared
            .in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
        return Err(error);
    }
    Ok(())
}

/// Thread-safe wrapper around the V4 connection so worker threads can issue
/// host requests for the originating document tab — or, once this sender
/// opened or switched to a drawing (`TableOperation::DrawingOpen`), for that
/// drawing, as the plugin's own session does.
struct V4PluginRequestSender {
    shared: Arc<Shared>,
    tab_id: AtomicU64,
}

impl PluginRequestSender for V4PluginRequestSender {
    fn request(&self, req: PluginRequest) -> Result<PluginResponse, PluginRequestError> {
        let opens = matches!(
            &req,
            PluginRequest::TableOperation {
                operation: crate::host::TableOperation::DrawingOpen { .. }
            }
        );
        // GetTabId names no drawing: unstamped, a host parking foreign-tab
        // requests never parks it (#4511).
        let tab_id = (!matches!(req, PluginRequest::GetTabId))
            .then(|| self.tab_id.load(Ordering::Relaxed));
        let response = send_plugin_request(&self.shared, tab_id, req)
            .map_err(|e| PluginRequestError(e.to_string()))?;
        if opens && matches!(response, PluginResponse::TableResult(Ok(_))) {
            // The opened drawing is the active tab: an unstamped request is
            // served there.
            if let Ok(PluginResponse::TabId(id)) =
                send_plugin_request(&self.shared, None, PluginRequest::GetTabId)
            {
                self.tab_id.store(id, Ordering::Relaxed);
            }
        }
        Ok(response)
    }

    fn post(&self, req: PluginRequest) -> Result<(), PluginRequestError> {
        send_plugin_request_pipelined(
            &self.shared,
            Some(self.tab_id.load(Ordering::Relaxed)),
            req,
        )
        .map_err(|e| PluginRequestError(e.to_string()))
    }
}

impl HostApi for V4PluginHostApi {
    fn tab_index(&self) -> usize {
        self.tab_index
    }

    fn document(&self) -> &Document {
        self.flush_dirty_cache();
        self.document_cache.read(|| self.fetch_document())
    }

    fn document_mut(&mut self) -> &mut Document {
        self.flush_dirty_cache();
        if self.document_cache.ready_get().is_none() {
            let fetched = self.fetch_document();
            self.document_cache.store(fetched);
        }
        self.document_cache
            .ready_get_mut()
            .expect("document initialized")
    }

    fn add_entity(&mut self, entity: EntityType) -> Handle {
        let full_refresh = crate::ipc::snapshot_patch::edit_needs_full_refresh(&entity);
        match self.request(PluginRequest::AddEntity(entity)) {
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
        match self.request(PluginRequest::AddEntities(entities)) {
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
        match self.request(PluginRequest::UpdateEntity(entity)) {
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
        match self.request(PluginRequest::RemoveEntity { handle }) {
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
        let _ = self.request(PluginRequest::BumpGeometry);
    }

    fn read_record(&self, handle: Handle, app_name: &str) -> Option<&ExtendedDataRecord> {
        // The host answers `ReadRecord` from the entity's own XDATA, which the
        // cached snapshot carries (kept current after this plugin's edits):
        // answer from it when the entity is there. A scan over a large drawing
        // otherwise costs one round trip per entity.
        self.flush_dirty_cache();
        if let Some(entity) = self
            .document_cache
            .ready_get()
            .and_then(|doc| doc.get_entity(handle))
        {
            return entity.common().extended_data.get_record(app_name);
        }
        let key = (handle, app_name.to_string());
        {
            let cache = self.record_cache.borrow();
            if let Some(&r) = cache.get(&key) {
                return Some(r);
            }
        }
        match self.request(PluginRequest::ReadRecord {
            handle,
            app_name: app_name.to_string(),
        }) {
            Ok(PluginResponse::Record(rec)) => rec.map(|r| {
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
        match self.request(PluginRequest::WriteRecord { handle, record }) {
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
        match self.request(PluginRequest::RemoveRecord {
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
        if let Err(e) = self.request(PluginRequest::PushUndo {
            label: label.to_string(),
        }) {
            eprintln!("[plugin] push_undo failed: {e}");
        }
    }

    fn begin_undo_group(&mut self, label: &str) {
        let reply = self.request(PluginRequest::BeginUndoGroup {
            label: label.to_string(),
        });
        crate::ipc::report_group_reply("begin_undo_group", reply);
    }

    fn end_undo_group(&mut self) {
        let reply = self.request(PluginRequest::EndUndoGroup);
        crate::ipc::report_group_reply("end_undo_group", reply);
    }

    fn begin_undo_group_joining(&mut self, label: &str, tab_id: u64, version: u64) {
        let reply = self.request(PluginRequest::BeginUndoGroupJoining {
            label: label.to_string(),
            tab_id,
            version,
        });
        crate::ipc::report_group_reply("begin_undo_group_joining", reply);
    }

    fn query_entities(&mut self, query: &str) -> Result<crate::host::EntityPage, String> {
        match self.request(PluginRequest::QueryEntities {
            query: query.to_string(),
        }) {
            Ok(PluginResponse::EntityPage(page)) => page,
            Ok(other) => Err(format!("unexpected QueryEntities response: {other:?}")),
            Err(e) => Err(format!("QueryEntities failed: {e}")),
        }
    }

    fn set_dirty(&mut self) {
        if let Err(e) = self.request(PluginRequest::SetDirty) {
            eprintln!("[plugin] set_dirty failed: {e}");
        }
    }

    fn push_info(&mut self, msg: &str) {
        if let Err(e) = self.request(PluginRequest::PushInfo(msg.to_string())) {
            eprintln!("[plugin] push_info failed: {e}");
        }
    }

    fn push_output(&mut self, msg: &str) {
        if let Err(e) = self.request(PluginRequest::PushOutput(msg.to_string())) {
            eprintln!("[plugin] push_output failed: {e}");
        }
    }

    fn push_error(&mut self, msg: &str) {
        if let Err(e) = self.request(PluginRequest::PushError(msg.to_string())) {
            eprintln!("[plugin] push_error failed: {e}");
        }
    }

    fn register_command_name(&mut self, name: &str) {
        if let Err(e) = self.request(PluginRequest::RegisterCommandName(name.to_string())) {
            eprintln!("[plugin] register_command_name failed: {e}");
        }
    }

    fn unregister_command_name(&mut self, name: &str) {
        if let Err(e) = self.request(PluginRequest::UnregisterCommandName(name.to_string())) {
            eprintln!("[plugin] unregister_command_name failed: {e}");
        }
    }

    fn start_interactive(&mut self, command: Box<dyn InteractiveCommand>) {
        let id = self.next_command_id.get();
        self.next_command_id.set(id + 1);
        self.interactive.borrow_mut().insert(id, command);
        if let Err(e) = self.request(PluginRequest::StartInteractive { command_id: id }) {
            eprintln!("[plugin] start_interactive failed: {e}");
        }
    }

    fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn Any + Send + Sync)> {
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
        // Same limitation as `plugin_state_any`; degrade to `None` so the
        // plugin keeps running instead of dying on its own helper call.
        None
    }

    fn document_reader(&self) -> Box<dyn DocumentReader + '_> {
        {
            let mut view = self.doc_view.borrow_mut();
            if view.is_none() {
                match self.request(PluginRequest::OpenDocumentView) {
                    Ok(PluginResponse::DocumentView { path, version }) => {
                        *view = Some(DocumentViewInfo { path, version });
                    }
                    Ok(other) => {
                        eprintln!("[plugin] unexpected OpenDocumentView response: {other:?}");
                    }
                    Err(e) => {
                        eprintln!("[plugin] OpenDocumentView request failed: {e}");
                    }
                }
            }
        }
        match self.doc_view.borrow().as_ref() {
            Some(info) => {
                match SharedDocumentReader::<DocumentViewData>::open(Path::new(&info.path)) {
                    Ok(reader) => Box::new(reader),
                    Err(e) => {
                        eprintln!(
                            "[plugin] failed to open document view at {}: {e}",
                            info.path
                        );
                        Box::new(EmptyDocumentReader)
                    }
                }
            }
            None => Box::new(EmptyDocumentReader),
        }
    }

    fn notify_plugin(&mut self, command_id: Option<u64>, notification: PluginNotification) {
        let envelope = NotificationEnvelope {
            command_id,
            payload: notification,
        };
        let mut writer = self.shared.writer.lock().unwrap_or_else(|e| e.into_inner());
        if let Err(e) = send(&mut writer, &PluginToHostV4::Notification(envelope)) {
            eprintln!("[plugin] notify_plugin failed: {e}");
        }
    }

    fn try_recv_notification(&mut self) -> Option<(Option<u64>, HostNotification)> {
        let mut queue = self.notifications.lock().unwrap_or_else(|e| e.into_inner());
        queue.pop_front()
    }

    fn plugin_request_sender(&self) -> Option<Box<dyn PluginRequestSender>> {
        Some(Box::new(V4PluginRequestSender {
            shared: Arc::clone(&self.shared),
            tab_id: AtomicU64::new(self.tab_id()),
        }))
    }

    fn tab_id(&self) -> u64 {
        if let Some(id) = self.tab_id_cache.get() {
            return id;
        }
        match self.request(PluginRequest::GetTabId) {
            Ok(PluginResponse::TabId(id)) => {
                self.tab_id_cache.set(Some(id));
                id
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected GetTabId response: {other:?}");
                self.tab_index as u64
            }
            Err(e) => {
                eprintln!("[plugin] GetTabId failed: {e}");
                self.tab_index as u64
            }
        }
    }

    fn document_view_v4(&mut self, tab_id: u64) -> Option<DocumentViewInfo> {
        {
            let mut view = self.doc_view_v4.borrow_mut();
            // A drawing that outgrew its mapping moved to a new file.
            let current = view.as_ref().is_some_and(|(cached_id, info)| {
                *cached_id == tab_id && Path::new(&info.path).exists()
            });
            if !current {
                match self.request(PluginRequest::OpenDocumentViewV4 { tab_id }) {
                    Ok(PluginResponse::DocumentViewV4 { path, version }) => {
                        *view = Some((tab_id, DocumentViewInfo { path, version }));
                    }
                    Ok(other) => {
                        eprintln!("[plugin] unexpected OpenDocumentViewV4 response: {other:?}");
                    }
                    Err(e) => {
                        eprintln!("[plugin] OpenDocumentViewV4 request failed: {e}");
                    }
                }
            }
        }
        self.doc_view_v4
            .borrow()
            .as_ref()
            .map(|(_, info)| info.clone())
    }

    fn close_document_view_v4(&mut self, tab_id: u64) {
        let _ = self.request(PluginRequest::CloseDocumentViewV4 { tab_id });
        let mut view = self.doc_view_v4.borrow_mut();
        if view.as_ref().map(|(cached_id, _)| *cached_id) == Some(tab_id) {
            view.take();
        }
    }

    fn document_path(&self, tab_id: u64) -> Option<std::path::PathBuf> {
        match self.request(PluginRequest::DocumentPath { tab_id }) {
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
        match self.request(PluginRequest::GetSystemVariable {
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
        match self.request(PluginRequest::SetSystemVariable {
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
        match self.request(PluginRequest::UpdateEntitiesTransaction {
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
        match self.request(PluginRequest::GetSelection) {
            Ok(PluginResponse::Selection(handles)) => handles,
            _ => {
                // P2-7 honesty: the frozen legacy answer shape keeps the
                // empty selection, but the failure is never silent.
                eprintln!(
                    "[plugin] GetSelection failed or was unexpected; serving an empty selection"
                );
                Vec::new()
            }
        }
    }

    fn solid_operation(
        &mut self,
        operation: crate::host::SolidOperation,
    ) -> Result<Handle, String> {
        match self.request(PluginRequest::SolidOperation { operation }) {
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
        match self.request(PluginRequest::RunCommand { request }) {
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
        let opens = matches!(operation, crate::host::TableOperation::DrawingOpen { .. });
        match self.request(PluginRequest::TableOperation { operation }) {
            Ok(PluginResponse::TableResult(result)) => {
                if result.is_ok() {
                    self.document_cache.clear();
                    // The session now acts on the opened drawing: later
                    // requests carry its tab, not the one cached before.
                    if opens {
                        self.tab_id_cache.set(None);
                    }
                }
                result
            }
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected table operation response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_selection(&mut self, handles: &[Handle]) -> Result<(), String> {
        match self.request(PluginRequest::SetSelection {
            handles: handles.to_vec(),
        }) {
            Ok(PluginResponse::SelectionResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected selection response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn add_layer(&mut self, config: crate::host::LayerConfig) -> Option<Handle> {
        match self.request(PluginRequest::AddLayer(config)) {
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
        match self.request(PluginRequest::ModifyLayer(config)) {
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
        match self.request(PluginRequest::ExecuteCommand(cmd.to_string())) {
            Ok(PluginResponse::Bool(b)) => {
                self.document_cache.clear();
                b
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected ExecuteCommand response: {other:?}");
                false
            }
            Err(e) => {
                eprintln!("[plugin] ExecuteCommand failed: {e}");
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
        match self.request(PluginRequest::CreateXRecord {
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
        match self.request(PluginRequest::ReadXRecord {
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
        match self.request(PluginRequest::UpdateXRecord {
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
        match self.request(PluginRequest::DeleteXRecord {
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
        match self.request(PluginRequest::ListXRecords {
            dictionary_path: dictionary_path.iter().map(|s| s.to_string()).collect(),
        }) {
            Ok(PluginResponse::XRecordNames(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected XRecord list response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_reference_only(&mut self, handle: Handle, reference_only: bool) -> Result<(), String> {
        match self.request(PluginRequest::SetReferenceOnly {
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

    fn entity_grips(&self, handle: Handle) -> Result<Vec<crate::host::GripInfo>, String> {
        match self.request(PluginRequest::EntityGrips { handle }) {
            Ok(PluginResponse::EntityGripsResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected entity-grips response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn grip_drag(&mut self, handle: Handle, grip_id: usize, to: [f64; 3]) -> Result<(), String> {
        match self.request(PluginRequest::GripDrag {
            handle,
            grip_id,
            to,
        }) {
            Ok(PluginResponse::GripDragResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected grip-drag response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_plugin_grips(
        &mut self,
        _plugin_id: &str,
        grips: Vec<crate::host::PluginGrip>,
    ) -> Result<(), String> {
        // The plugin id never crosses the wire: the host attaches the serving
        // process's own manifest id, so a plugin cannot declare grips in
        // another plugin's name.
        match self.request(PluginRequest::SetPluginGrips { grips }) {
            Ok(PluginResponse::SetPluginGripsResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected plugin-grips response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_plugin_grips_ref(
        &mut self,
        _plugin_id: &str,
        grips: Vec<crate::host::PluginGripDecl>,
    ) -> Result<(), String> {
        // The same law as above: the plugin id rides the transport, never
        // the frame. The tail twin carries the reference anchors beside the
        // untouched v11 grip payloads.
        match self.request(PluginRequest::SetPluginGripsRef { grips }) {
            Ok(PluginResponse::SetPluginGripsResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected plugin-grips response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn set_plugin_grips_based(
        &mut self,
        _plugin_id: &str,
        grips: Vec<crate::host::PluginGripBased>,
    ) -> Result<(), String> {
        // The plugin id rides the transport, never the frame, as for the v11
        // and v52 batches.
        match self.request(PluginRequest::SetPluginGripsBased { grips }) {
            Ok(PluginResponse::SetPluginGripsResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected plugin-grips response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn entities_batch(
        &self,
        handles: &[document::Handle],
    ) -> Result<Vec<Option<document::EntityType>>, String> {
        // API v12: per-entity reads — refresh passes never need to re-clone
        // the invalidated document snapshot after writes.
        match self.request(PluginRequest::GetEntitiesBatch {
            handles: handles.to_vec(),
        }) {
            Ok(PluginResponse::GetEntitiesBatchResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected entities-batch response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn constraint_create(
        &mut self,
        constraint: crate::host::PluginConstraint,
    ) -> Result<(), String> {
        // API v13: the interactive constraint machinery, no command line.
        match self.request(PluginRequest::CreateConstraint { constraint }) {
            Ok(PluginResponse::CreateConstraintResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected constraint response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn read_xrecords(
        &self,
        reads: &[crate::host::XRecordRead],
    ) -> Result<Vec<Result<Vec<crate::host::XRecordEntry>, String>>, String> {
        // API v13: one frame answers the whole store walk.
        match self.request(PluginRequest::ReadXRecords {
            reads: reads.to_vec(),
        }) {
            Ok(PluginResponse::ReadXRecordsResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected xrecords-batch response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn update_xrecords(
        &mut self,
        updates: &[crate::host::XRecordUpdate],
    ) -> Result<Vec<Result<document::Handle, String>>, String> {
        // API v13: one frame (one undo composition) replaces the whole
        // per-record write loop.
        match self.request(PluginRequest::UpdateXRecords {
            updates: updates.to_vec(),
        }) {
            Ok(PluginResponse::UpdateXRecordsResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected xrecords-update response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn list_xrecords_with_entries(
        &self,
        dictionary_path: &[&str],
    ) -> Result<Vec<(String, Vec<crate::host::XRecordEntry>)>, String> {
        // API v13: discovery and content in one answer.
        match self.request(PluginRequest::ListXRecordsWithEntries {
            dictionary_path: dictionary_path.iter().map(|s| s.to_string()).collect(),
        }) {
            Ok(PluginResponse::ListXRecordsWithEntriesResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected xrecords-list response: {other:?}")),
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
        match self.request(PluginRequest::StageParametricChain {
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
        match self.request(PluginRequest::SampleParametric {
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
        match self.request(PluginRequest::RegisterPluginClass {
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
        match self.request(PluginRequest::StagePluginClassInstance {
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
        match self.request(PluginRequest::PluginClassInstanceProperties { handle }) {
            Ok(PluginResponse::PluginClassInstancePropertiesResult(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!(
                "unexpected class instance properties response: {other:?}"
            )),
            Err(error) => Err(error.to_string()),
        }
    }

    fn show_dialog(&mut self, dialog: crate::dialog::DialogDef) -> crate::dialog::DialogResponse {
        match self.request(PluginRequest::ShowDialog(dialog)) {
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
        match self.request(PluginRequest::RegisterPanel(panel)) {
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

    fn panel_surface_publish(
        &mut self,
        panel_id: &str,
        scene: crate::scene::PanelScene,
    ) -> Result<crate::scene::SceneRevision, crate::scene::SurfaceReject> {
        match self.request(PluginRequest::PanelSurfacePublish {
            panel_id: panel_id.to_string(),
            surface: crate::scene::PanelSurface::Scene(scene),
        }) {
            Ok(PluginResponse::PanelSurfacePublished(result)) => result,
            Ok(other) => {
                eprintln!("[plugin] unexpected PanelSurfacePublish response: {other:?}");
                Err(crate::scene::SurfaceReject {
                    code: crate::scene::SurfaceRejectCode::Unattached,
                    current_revision: None,
                })
            }
            Err(e) => {
                eprintln!("[plugin] PanelSurfacePublish request failed: {e}");
                Err(crate::scene::SurfaceReject {
                    code: crate::scene::SurfaceRejectCode::Unattached,
                    current_revision: None,
                })
            }
        }
    }

    fn panel_widget_publish(
        &mut self,
        panel_id: &str,
        surface: crate::widget::WidgetSurface,
    ) -> Result<crate::widget::WidgetRevision, crate::widget::WidgetReject> {
        match self.request(PluginRequest::PanelSurfacePublish {
            panel_id: panel_id.to_string(),
            surface: crate::scene::PanelSurface::Widgets(surface),
        }) {
            Ok(PluginResponse::PanelWidgetPublished(result)) => result,
            Ok(other) => {
                eprintln!("[plugin] unexpected PanelWidgetPublish response: {other:?}");
                Err(crate::widget::WidgetReject {
                    code: crate::widget::WidgetRejectCode::Unattached,
                    current_revision: None,
                })
            }
            Err(e) => {
                eprintln!("[plugin] PanelWidgetPublish request failed: {e}");
                Err(crate::widget::WidgetReject {
                    code: crate::widget::WidgetRejectCode::Unattached,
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
        match self.request(PluginRequest::PanelSurfacePublish {
            panel_id: panel_id.to_string(),
            surface: crate::scene::PanelSurface::Tables(surface),
        }) {
            Ok(PluginResponse::PanelTablePublished(result)) => result,
            Ok(other) => {
                eprintln!("[plugin] unexpected PanelTablePublish response: {other:?}");
                Err(crate::tables::TableReject {
                    code: crate::tables::TableRejectCode::Unattached,
                    current_revision: None,
                })
            }
            Err(e) => {
                eprintln!("[plugin] PanelTablePublish request failed: {e}");
                Err(crate::tables::TableReject {
                    code: crate::tables::TableRejectCode::Unattached,
                    current_revision: None,
                })
            }
        }
    }

    fn update_panel(
        &mut self,
        panel_id: &str,
        values: std::collections::HashMap<String, crate::dialog::DialogValue>,
    ) -> bool {
        match self.request(PluginRequest::UpdatePanel {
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
        match self.request(PluginRequest::UpdatePanelValues {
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
        match self.request(PluginRequest::RefreshPanelTable {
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
        match self.request(PluginRequest::TogglePanel {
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
        match self.request(PluginRequest::SetGeoLocation {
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
            self.request(PluginRequest::SetRibbonEnabled {
                tool_id: tool_id.to_owned(),
                enabled,
            }),
            Ok(PluginResponse::RibbonEnabledSet(true))
        )
    }

    fn set_status_text(&mut self, slot: &str, text: Option<&str>) -> bool {
        matches!(
            self.request(PluginRequest::SetStatusText {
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
        match self.request(PluginRequest::SetDrawOrder {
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
        match self.request(PluginRequest::SetSelectionProperties {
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
        match self.request(PluginRequest::SetEditableSelectionProperties {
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
            self.request(PluginRequest::SetMapSources { tab_id, sources }),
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
            self.request(PluginRequest::AddMapTiles { source: source.to_owned(), tiles, trouble }),
            Ok(PluginResponse::Bool(true))
        )
    }

    fn set_selection_properties_layout(
        &mut self,
        tab_id: u64,
        revision: u64,
        layout: crate::host::SelectionPropertiesLayout,
    ) -> bool {
        matches!(
            self.request(PluginRequest::SetSelectionPropertiesLayout { tab_id, revision, layout }),
            Ok(PluginResponse::Bool(true))
        )
    }

    fn entity_bounds(&self, entity: &EntityType) -> Result<Option<([f64; 3], [f64; 3])>, String> {
        match self.request(PluginRequest::EntityBounds {
            entity: Box::new(entity.clone()),
        }) {
            Ok(PluginResponse::EntityBounds(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected EntityBounds response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn plot_media_names(&mut self, device: &str) -> Result<Vec<String>, String> {
        match self.request(PluginRequest::PlotMediaNames { device: device.to_owned() }) {
            Ok(PluginResponse::PlotMediaNames(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected PlotMediaNames response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn xrefs(&mut self) -> Result<Vec<crate::host::XrefInfo>, String> {
        match self.request(PluginRequest::Xrefs) {
            Ok(PluginResponse::Xrefs(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected Xrefs response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn remove_geo_location(&mut self) -> Result<bool, String> {
        match self.request(PluginRequest::RemoveGeoLocation) {
            Ok(PluginResponse::GeoLocationRemoved(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected RemoveGeoLocation response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn panel_snapshot(&self, panel_id: &str) -> Result<crate::dialog::PanelSnapshot, String> {
        match self.request(PluginRequest::PanelSnapshot {
            panel_id: panel_id.to_string(),
        }) {
            Ok(PluginResponse::PanelSnapshot(result)) => result,
            Ok(PluginResponse::Error(error)) => Err(error),
            Ok(other) => Err(format!("unexpected PanelSnapshot response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }

    fn register_quad_panels(
        &mut self,
        _plugin_id: &str,
        panels: &[crate::dialog::QuadPanelDef],
    ) -> Vec<bool> {
        // API v15: the host stores the panels under the caller's transport
        // identity (the plugin_id param is nominal, the RegisterPluginClass
        // precedent), so quad panels are always registered in the plugin's
        // own name.
        match self.request(PluginRequest::RegisterQuadPanels {
            panels: panels.to_vec(),
        }) {
            Ok(PluginResponse::QuadPanelsRegistered { ok, errors }) => {
                // Surface the short per-reject reasons like push errors do.
                for error in errors.iter().filter(|reason| !reason.is_empty()) {
                    eprintln!("[plugin] quad panel registration refused: {error}");
                }
                ok
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected RegisterQuadPanels response: {other:?}");
                vec![false; panels.len()]
            }
            Err(e) => {
                eprintln!("[plugin] RegisterQuadPanels request failed: {e}");
                vec![false; panels.len()]
            }
        }
    }

    fn unregister_quad_panels(&mut self, _plugin_id: &str, panel_ids: &[&str]) -> Vec<bool> {
        // API v15: the host scopes the removal by the caller's transport
        // identity (the plugin_id param is nominal, the register_quad_panels
        // precedent), so a plugin only ever removes its own panels.
        match self.request(PluginRequest::UnregisterQuadPanels {
            panel_ids: panel_ids.iter().map(|id| id.to_string()).collect(),
        }) {
            Ok(PluginResponse::QuadPanelsRegistered { ok, errors }) => {
                for error in errors.iter().filter(|reason| !reason.is_empty()) {
                    eprintln!("[plugin] quad panel removal refused: {error}");
                }
                ok
            }
            Ok(other) => {
                eprintln!("[plugin] unexpected UnregisterQuadPanels response: {other:?}");
                vec![false; panel_ids.len()]
            }
            Err(e) => {
                eprintln!("[plugin] UnregisterQuadPanels request failed: {e}");
                vec![false; panel_ids.len()]
            }
        }
    }

    fn validate_parametric_chain(
        &self,
        chain: &crate::host::ParametricChain,
        tolerance: f64,
    ) -> Result<(), String> {
        // Pure validation: no document snapshot invalidation.
        match self.request(PluginRequest::ValidateParametricChain {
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
        match self.request(PluginRequest::UpdateEntities(entities)) {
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
        match self.request(PluginRequest::RemoveEntities { handles }) {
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
        match self.request(PluginRequest::OpInvoke {
            request: Box::new(request.clone()),
        }) {
            Ok(PluginResponse::OpResult(response)) => Ok(*response),
            Ok(other) => Err(format!("unexpected OpInvoke response: {other:?}")),
            Err(error) => Err(error.to_string()),
        }
    }
}

#[cfg(test)]
impl V4Client {
    /// Test-only constructor that splits `stream` into a reader/writer pair
    /// and starts the reader thread without performing a handshake.
    pub(crate) fn from_stream_for_test(stream: Stream) -> Self {
        Self::from_stream_with_limit(stream, DEFAULT_NOTIFY_QUEUE_SIZE)
    }

    /// `limit` is handed over, not set in the environment: that is shared by
    /// all tests running at the same time.
    fn from_stream_with_limit(stream: Stream, limit: usize) -> Self {
        let reader = stream.try_clone().expect("try_clone");
        let (runner_tx, runner_rx) = mpsc::channel();
        let shared = Arc::new(Shared {
            writer: Mutex::new(stream),
            next_id: AtomicU64::new(1),
            in_flight: Mutex::new(HashMap::new()),
        });
        let shared_for_reader = Arc::clone(&shared);
        let notifications = Arc::new(Mutex::new(
            VecDeque::<(Option<u64>, HostNotification)>::new(),
        ));
        let notifications_for_loop = Arc::clone(&notifications);
        std::thread::spawn(move || {
            reader_thread(reader, shared_for_reader, runner_tx, notifications, limit)
        });
        Self {
            shared,
            notifications: notifications_for_loop,
            runner_queue: runner_rx,
        }
    }
}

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

    use interprocess::local_socket::{
        GenericNamespaced, ListenerOptions, Stream, ToNsName,
        traits::{Listener, Stream as StreamTrait},
    };

    use super::*;
    use crate::ipc::transport::recv;
    use crate::ipc::v4::protocol::{HostToPluginV4, PluginToHostV4};
    use crate::test_lock::ENV_LOCK;
    use document::entities::Point;

    fn unique_socket_name() -> String {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        format!("ocs_plugin_v4_client_test_{}_{}", std::process::id(), n)
    }

    fn connect_pair() -> (Stream, Stream) {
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
        let client = client_thread.join().expect("client thread");
        (server, client)
    }

    #[test]
    fn v4_client_request_response_matching() {
        let (host_stream, mut runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(host_stream);

        let runner = thread::spawn(move || {
            let req = recv::<PluginToHostV4>(&mut runner_stream).unwrap();
            match req {
                PluginToHostV4::Request {
                    id,
                    tab_id: _,
                    payload: PluginRequest::PushInfo(s),
                } => {
                    assert_eq!(s, "hello host");
                    send(
                        &mut runner_stream,
                        &HostToPluginV4::Response {
                            id,
                            payload: PluginResponse::Ok,
                        },
                    )
                    .unwrap();
                }
                other => panic!("unexpected: {other:?}"),
            }
        });

        let mut api = client.plugin_host_api(0, Rc::new(RefCell::new(HashMap::new())));
        api.push_info("hello host");
        runner.join().unwrap();
    }

    #[test]
    fn v4_client_validate_parametric_chain_roundtrip() {
        let (host_stream, mut runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(host_stream);
        let chain = crate::host::ParametricChain {
            plane: crate::host::ParametricPlane::Plan,
            segments: Vec::new(),
            layer: String::new(),
        };

        let runner = thread::spawn(move || {
            for result in [Ok(()), Err("hard-corner seam".to_owned())] {
                match recv::<PluginToHostV4>(&mut runner_stream).unwrap() {
                    PluginToHostV4::Request {
                        id,
                        payload:
                            PluginRequest::ValidateParametricChain {
                                chain: decoded,
                                tolerance,
                            },
                        ..
                    } => {
                        assert!(decoded.segments.is_empty());
                        assert_eq!(tolerance, 1e-3);
                        send(
                            &mut runner_stream,
                            &HostToPluginV4::Response {
                                id,
                                payload: PluginResponse::ValidateParametricChainResult(result),
                            },
                        )
                        .unwrap();
                    }
                    other => panic!("unexpected: {other:?}"),
                }
            }
        });

        let api = client.plugin_host_api(0, Rc::new(RefCell::new(HashMap::new())));
        assert_eq!(api.validate_parametric_chain(&chain, 1e-3), Ok(()));
        assert_eq!(
            api.validate_parametric_chain(&chain, 1e-3),
            Err("hard-corner seam".to_owned())
        );
        runner.join().unwrap();
    }

    #[test]
    fn v4_client_add_entities_request_response_matching() {
        let (host_stream, mut runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(host_stream);

        let runner = thread::spawn(move || {
            let req = recv::<PluginToHostV4>(&mut runner_stream).unwrap();
            match req {
                PluginToHostV4::Request {
                    id,
                    tab_id: _,
                    payload: PluginRequest::AddEntities(v),
                } => {
                    assert_eq!(v.len(), 2);
                    send(
                        &mut runner_stream,
                        &HostToPluginV4::Response {
                            id,
                            payload: PluginResponse::Handles(vec![Handle::new(1), Handle::new(2)]),
                        },
                    )
                    .unwrap();
                }
                other => panic!("unexpected: {other:?}"),
            }
        });

        let mut api = client.plugin_host_api(0, Rc::new(RefCell::new(HashMap::new())));
        let handles = api.add_entities(vec![
            EntityType::Point(Point::new()),
            EntityType::Point(Point::new()),
        ]);
        assert_eq!(handles, vec![Handle::new(1), Handle::new(2)]);
        runner.join().unwrap();
    }

    #[test]
    fn concurrent_requests_match_out_of_order_responses() {
        let (host_stream, mut runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(host_stream);
        let sender = Arc::new(V4PluginRequestSender {
            shared: Arc::clone(&client.shared),
            tab_id: AtomicU64::new(42),
        });

        let runner = thread::spawn(move || {
            let mut requests = Vec::new();
            for _ in 0..2 {
                match recv::<PluginToHostV4>(&mut runner_stream).unwrap() {
                    PluginToHostV4::Request {
                        id,
                        tab_id: Some(42),
                        payload: PluginRequest::PushInfo(message),
                    } => requests.push((id, message)),
                    other => panic!("unexpected: {other:?}"),
                }
            }
            for (id, message) in requests.into_iter().rev() {
                send(
                    &mut runner_stream,
                    &HostToPluginV4::Response {
                        id,
                        payload: PluginResponse::Bool(message == "first"),
                    },
                )
                .unwrap();
            }
        });

        let first_sender = Arc::clone(&sender);
        let first = thread::spawn(move || {
            first_sender
                .request(PluginRequest::PushInfo("first".to_string()))
                .unwrap()
        });
        let second = thread::spawn(move || {
            sender
                .request(PluginRequest::PushInfo("second".to_string()))
                .unwrap()
        });

        assert!(matches!(first.join().unwrap(), PluginResponse::Bool(true)));
        assert!(matches!(
            second.join().unwrap(),
            PluginResponse::Bool(false)
        ));
        runner.join().unwrap();
    }

    #[test]
    fn v4_client_notification_queue_size_env_is_honored() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev = std::env::var("OCS_PLUGIN_NOTIFY_QUEUE_SIZE").ok();
        std::env::set_var("OCS_PLUGIN_NOTIFY_QUEUE_SIZE", "7");
        assert_eq!(notify_queue_size(), 7);
        match prev {
            Some(v) => std::env::set_var("OCS_PLUGIN_NOTIFY_QUEUE_SIZE", v),
            None => std::env::remove_var("OCS_PLUGIN_NOTIFY_QUEUE_SIZE"),
        }
    }

    #[test]
    fn v4_client_notification_queue_drops_newest_on_overflow() {
        let (host_stream, mut runner_stream) = connect_pair();
        let client = V4Client::from_stream_with_limit(host_stream, 1);

        // Send two notifications; the bounded queue has capacity 1, so the
        // second one should be dropped.
        send(
            &mut runner_stream,
            &HostToPluginV4::Notification(NotificationEnvelope {
                command_id: Some(1),
                payload: HostNotification::Cancel,
            }),
        )
        .unwrap();
        send(
            &mut runner_stream,
            &HostToPluginV4::Notification(NotificationEnvelope {
                command_id: Some(2),
                payload: HostNotification::Cancel,
            }),
        )
        .unwrap();

        std::thread::sleep(Duration::from_millis(100));
        let first = client.try_recv_notification();
        let second = client.try_recv_notification();
        assert_eq!(first.map(|(id, _)| id), Some(Some(1)));
        assert_eq!(second, None);
    }

    #[test]
    fn execute_code_responder_emits_expected_frame() {
        let (host_stream, mut runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(host_stream);

        let result = ExecutionResult {
            success: true,
            output: Some("42".to_string()),
            error: None,
            error_type: None,
            traceback: None,
            line_number: None,
            column_number: None,
            duration_ms: 1.0,
        };

        let responder = client.execute_code_responder(7);
        responder(result);

        let got = recv::<PluginToHostV4>(&mut runner_stream).unwrap();
        match got {
            PluginToHostV4::Response {
                id: 7,
                payload: HostResponse::CodeExecutionResult(r),
            } => {
                assert!(r.success);
                assert_eq!(r.output, Some("42".to_string()));
            }
            other => panic!("unexpected frame: {other:?}"),
        }
    }

    #[test]
    fn v4_client_v45_entity_batch_roundtrip() {
        let (host_stream, mut runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(host_stream);

        let runner = thread::spawn(move || {
            // 1. UpdateEntities
            match recv::<PluginToHostV4>(&mut runner_stream).unwrap() {
                PluginToHostV4::Request {
                    id,
                    tab_id: _,
                    payload: PluginRequest::UpdateEntities(ents),
                } => {
                    assert_eq!(ents.len(), 2);
                    send(
                        &mut runner_stream,
                        &HostToPluginV4::Response {
                            id,
                            payload: PluginResponse::Bools(vec![true, false]),
                        },
                    )
                    .unwrap();
                }
                other => panic!("unexpected update request: {other:?}"),
            }
            // 2. RemoveEntities
            match recv::<PluginToHostV4>(&mut runner_stream).unwrap() {
                PluginToHostV4::Request {
                    id,
                    tab_id: _,
                    payload: PluginRequest::RemoveEntities { handles },
                } => {
                    assert_eq!(handles, vec![Handle::new(101), Handle::new(102)]);
                    send(
                        &mut runner_stream,
                        &HostToPluginV4::Response {
                            id,
                            payload: PluginResponse::Bools(vec![true, true]),
                        },
                    )
                    .unwrap();
                }
                other => panic!("unexpected remove request: {other:?}"),
            }
        });

        let mut api = client.plugin_host_api(0, Rc::new(RefCell::new(HashMap::new())));

        let mut p1 = Point::at(document::types::Vector3::new(1.0, 2.0, 0.0));
        p1.common.handle = Handle::new(101);
        let mut p2 = Point::at(document::types::Vector3::new(3.0, 4.0, 0.0));
        p2.common.handle = Handle::new(999);
        assert_eq!(
            api.update_entities(vec![EntityType::Point(p1), EntityType::Point(p2)]),
            vec![true, false]
        );
        assert_eq!(
            api.remove_entities(vec![Handle::new(101), Handle::new(102)]),
            vec![true, true]
        );
        // Empty batches short-circuit without sending IPC frames.
        assert!(api.update_entities(Vec::new()).is_empty());
        assert!(api.remove_entities(Vec::new()).is_empty());
        runner.join().unwrap();
    }

    /// One request the host cannot answer left the plugin with an empty
    /// drawing for the rest of its command.
    #[test]
    fn a_drawing_the_host_did_not_send_is_asked_for_again() {
        let mut drawing = Document::new();
        let handle = drawing
            .add_entity(EntityType::Point(Point::from_coords(1.0, 2.0, 3.0)))
            .unwrap();
        for change in [false, true] {
            let (host_stream, mut runner_stream) = connect_pair();
            let client = V4Client::from_stream_for_test(host_stream);
            let drawing = drawing.clone();
            let runner = thread::spawn(move || {
                let mut answers = vec![
                    PluginResponse::Document(Box::new(drawing)),
                    PluginResponse::Error("busy".into()),
                ];
                // The connection ends when the client is dropped below.
                while let Ok(PluginToHostV4::Request { id, payload, .. }) =
                    recv::<PluginToHostV4>(&mut runner_stream)
                {
                    assert!(matches!(payload, PluginRequest::DocumentSnapshot));
                    let payload = answers.pop().expect("a third request");
                    send(&mut runner_stream, &HostToPluginV4::Response { id, payload }).unwrap();
                    if answers.is_empty() {
                        break;
                    }
                }
                answers.len()
            });

            let mut api = client.plugin_host_api(0, Rc::new(RefCell::new(HashMap::new())));
            let mut has_point = || {
                let doc = if change { &*api.document_mut() } else { api.document() };
                doc.get_entity(handle).is_some()
            };
            assert!(!has_point());
            assert!(has_point(), "change: {change}");
            // Answered from the cache from here on.
            assert!(has_point());
            assert_eq!(runner.join().unwrap(), 0);
        }
    }

    #[test]
    fn v4_client_lazy_patch_coalesces_warm_cache_adds() {
        let (host_stream, mut runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(host_stream);

        let mut base_doc = Document::new();
        let existing_h = base_doc
            .add_entity(EntityType::Point(Point::from_coords(0.0, 0.0, 0.0)))
            .unwrap();
        let h1 = Handle::new(existing_h.value() + 10);
        let h2 = Handle::new(existing_h.value() + 11);
        let mut p1 = Point::from_coords(1.0, 0.0, 0.0);
        p1.common.handle = h1;
        let mut p2 = Point::from_coords(2.0, 0.0, 0.0);
        p2.common.handle = h2;
        let e1 = EntityType::Point(p1);
        let e2 = EntityType::Point(p2);

        let runner = thread::spawn(move || {
            let mut seen = Vec::new();
            for _ in 0..4 {
                let PluginToHostV4::Request { id, payload, .. } =
                    recv::<PluginToHostV4>(&mut runner_stream).unwrap()
                else {
                    panic!("expected request");
                };
                let resp = match payload {
                    PluginRequest::DocumentSnapshot => {
                        seen.push("DocumentSnapshot");
                        PluginResponse::Document(Box::new(base_doc.clone()))
                    }
                    PluginRequest::AddEntity(_) => {
                        let next_h = if seen.iter().filter(|&&s| s == "AddEntity").count() == 0 {
                            h1
                        } else {
                            h2
                        };
                        seen.push("AddEntity");
                        PluginResponse::Handle(next_h)
                    }
                    PluginRequest::GetEntitiesBatch { handles } => {
                        seen.push("GetEntitiesBatch");
                        assert_eq!(handles, vec![h1, h2]);
                        PluginResponse::GetEntitiesBatchResult(Ok(vec![
                            Some(e1.clone()),
                            Some(e2.clone()),
                        ]))
                    }
                    other => panic!("unexpected request: {other:?}"),
                };
                send(&mut runner_stream, &HostToPluginV4::Response { id, payload: resp })
                    .unwrap();
            }
            seen
        });

        let mut api = client.plugin_host_api(0, Rc::new(RefCell::new(HashMap::new())));
        assert!(api.document().get_entity(existing_h).is_some());
        assert_eq!(api.add_entity(EntityType::Point(Point::new())), h1);
        assert_eq!(api.add_entity(EntityType::Point(Point::new())), h2);
        let doc = api.document();
        assert!(doc.get_entity(h1).is_some());
        assert!(doc.get_entity(h2).is_some());
        assert_eq!(
            runner.join().unwrap(),
            ["DocumentSnapshot", "AddEntity", "AddEntity", "GetEntitiesBatch"]
        );
    }

    #[test]
    fn v4_request_sender_post_pipelines_in_fifo_order() {
        let (client_stream, mut host_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(client_stream);
        let sender = V4PluginRequestSender {
            shared: Arc::clone(&client.shared),
            tab_id: AtomicU64::new(7),
        };

        // Host reader drains incoming requests without sending any replies until
        // all 50 requests have arrived, proving `post` pipelines without waiting
        // for per-line responses while preserving strict FIFO order.
        let host = thread::spawn(move || {
            let mut received = Vec::new();
            for _ in 0..50 {
                let PluginToHostV4::Request { id, payload, .. } =
                    recv::<PluginToHostV4>(&mut host_stream).expect("request frame")
                else {
                    panic!("expected request");
                };
                let PluginRequest::PushOutput(line) = payload else {
                    panic!("expected PushOutput");
                };
                received.push((id, line));
            }
            for (id, _) in &received {
                send(
                    &mut host_stream,
                    &HostToPluginV4::Response {
                        id: *id,
                        payload: PluginResponse::Ok,
                    },
                )
                .expect("reply");
            }
            received.into_iter().map(|(_, line)| line).collect::<Vec<_>>()
        });

        for i in 0..50 {
            sender
                .post(PluginRequest::PushOutput(format!("line-{i}")))
                .expect("post succeeds");
        }

        let seen = host.join().expect("host thread");
        let expected: Vec<String> = (0..50).map(|i| format!("line-{i}")).collect();
        assert_eq!(seen, expected);
    }
}
