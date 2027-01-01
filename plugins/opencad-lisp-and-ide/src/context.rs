use std::cell::RefCell;
use std::sync::Arc;
use ocs_plugin_api::host::{Document as CadDocument, HostApi, InteractiveCommand};
use crate::interactive::LispInteractiveBridge;

pub type HostTask = Box<dyn FnMut(&mut dyn HostApi) + Send + 'static>;

pub enum WorkerMsg {
    HostCall(HostTask),
    InteractiveStarted(Box<dyn InteractiveCommand>),
    Finished(Result<(), String>),
    /// The routine waits for the user to answer a pause; `LSPRESUME <ticket>`
    /// drives it on (#5218).
    Suspended(u64),
}

thread_local! {
    static ACTIVE_HOST: std::cell::Cell<Option<*mut (dyn HostApi + 'static)>> = const { std::cell::Cell::new(None) };
    static IN_DIRECT_WITH_HOST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static IN_HOST_CALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ACTIVE_INTERACTIVE: RefCell<Option<Arc<LispInteractiveBridge>>> = const { RefCell::new(None) };
    static WORKER_TX: RefCell<Option<std::sync::mpsc::Sender<WorkerMsg>>> = const { RefCell::new(None) };
    static SENDER: RefCell<Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>>> = const { RefCell::new(None) };
    static DEBUG_ACTIVE: RefCell<bool> = const { RefCell::new(false) };
    static THREAD_TAB_ID: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
    /// The way to the drawing a notification names, while this thread works on it.
    static TASK_SENDER: RefCell<Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>>> = const { RefCell::new(None) };
    /// The host of that drawing between two calls, with the copy of the drawing it fetched.
    static TASK_HOST: RefCell<Option<DebugHost>> = const { RefCell::new(None) };
    /// Whether a request went past `TASK_HOST`, so that its copy may be old.
    static TASK_COPY_IS_OLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Sends the host calls of this thread to the drawing of `sender` until it drops; with
/// `None` they go where the last dispatch went. LISP that a notification starts works on
/// the drawing it names, whichever one LISP last ran in (#5807).
pub struct TaskSenderGuard(Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>>);

impl TaskSenderGuard {
    pub fn enter(sender: Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>>) -> Self {
        TASK_HOST.with(|cell| cell.take());
        TaskSenderGuard(TASK_SENDER.with(|cell| cell.replace(sender)))
    }
}

impl Drop for TaskSenderGuard {
    fn drop(&mut self) {
        TASK_HOST.with(|cell| cell.take());
        TASK_SENDER.with(|cell| cell.replace(self.0.take()));
    }
}

/// The sender [`TaskSenderGuard`] set on this thread.
pub fn task_sender() -> Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>> {
    TASK_SENDER.with(|cell| cell.borrow().clone())
}

static GLOBAL_SENDER: std::sync::Mutex<Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>>> =
    std::sync::Mutex::new(None);

static ACTIVE_TAB_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// RAII guard marking that the current thread is executing a synchronous host callback
/// forwarded from the LISP worker (`WorkerMsg::HostCall`).
pub struct HostCallGuard(bool);

impl HostCallGuard {
    pub fn enter() -> Self {
        let prev = IN_HOST_CALL.with(|c| c.replace(true));
        HostCallGuard(prev)
    }
}

impl Drop for HostCallGuard {
    fn drop(&mut self) {
        IN_HOST_CALL.with(|c| c.set(self.0));
    }
}

pub fn is_in_host_call() -> bool {
    IN_HOST_CALL.with(|c| c.get())
}

type AsyncOutputItem = (
    Arc<dyn ocs_plugin_api::host::PluginRequestSender>,
    ocs_plugin_api::ipc::protocol::PluginRequest,
);

pub(crate) fn send_debug_host_async(
    sender: Arc<dyn ocs_plugin_api::host::PluginRequestSender>,
    req: ocs_plugin_api::ipc::protocol::PluginRequest,
) {
    static OUTPUT_TX: std::sync::OnceLock<std::sync::mpsc::Sender<AsyncOutputItem>> =
        std::sync::OnceLock::new();
    let tx = OUTPUT_TX.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<AsyncOutputItem>();
        std::thread::Builder::new()
            .name("opencad-lisp-output".to_string())
            .spawn(move || {
                while let Ok((s, r)) = rx.recv() {
                    let _ = s.post(r);
                }
            })
            .expect("spawn opencad-lisp-output thread");
        tx
    });
    let _ = tx.send((sender, req));
}

pub fn set_thread_tab_id(tab_id: Option<u64>) {
    THREAD_TAB_ID.with(|cell| cell.set(tab_id));
}

pub fn set_active_tab_id(tab_id: u64) {
    THREAD_TAB_ID.with(|cell| cell.set(Some(tab_id)));
    ACTIVE_TAB_ID.store(tab_id, std::sync::atomic::Ordering::SeqCst);
}

pub fn get_active_tab_id() -> u64 {
    if let Some(tid) = THREAD_TAB_ID.with(|cell| cell.get()) {
        return tid;
    }
    ACTIVE_TAB_ID.load(std::sync::atomic::Ordering::SeqCst)
}

pub fn set_global_sender(sender: Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>>) {
    *GLOBAL_SENDER.lock().unwrap_or_else(|e| e.into_inner()) = sender;
}

pub fn get_global_sender() -> Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>> {
    if let Some(sender) = task_sender() {
        // What the caller asks may change the drawing.
        TASK_COPY_IS_OLD.with(|old| old.set(true));
        TASK_HOST.with(|cell| cell.take());
        return Some(sender);
    }
    GLOBAL_SENDER.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

pub fn set_worker_tx(tx: Option<std::sync::mpsc::Sender<WorkerMsg>>) {
    WORKER_TX.with(|cell| {
        *cell.borrow_mut() = tx;
    });
}

pub fn get_worker_tx() -> Option<std::sync::mpsc::Sender<WorkerMsg>> {
    WORKER_TX.with(|cell| cell.borrow().clone())
}

pub fn set_debug_session_context(sender: Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>>) {
    SENDER.with(|cell| {
        *cell.borrow_mut() = sender;
    });
    DEBUG_ACTIVE.with(|cell| {
        *cell.borrow_mut() = true;
    });
}

pub fn clear_debug_session_context() {
    SENDER.with(|cell| {
        *cell.borrow_mut() = None;
    });
    DEBUG_ACTIVE.with(|cell| {
        *cell.borrow_mut() = false;
    });
}

pub fn set_active_interactive(bridge: Option<Arc<LispInteractiveBridge>>) {
    ACTIVE_INTERACTIVE.with(|cell| {
        *cell.borrow_mut() = bridge;
    });
}

/// RAII guard that sets the active `HostApi` for the duration of a command dispatch
/// and restores any outer guard's host pointer and tab ID on drop.
pub struct HostGuard {
    prev_host: Option<*mut (dyn HostApi + 'static)>,
    prev_tab_id: Option<u64>,
}

impl HostGuard {
    pub fn new(host: &mut dyn HostApi) -> Self {
        let tid = host.tab_id();
        let prev_tab_id = THREAD_TAB_ID.with(|cell| cell.replace(Some(tid)));
        if tid != 0 {
            ACTIVE_TAB_ID.store(tid, std::sync::atomic::Ordering::SeqCst);
        }
        // SAFETY: `HostGuard` restores `prev_host` on `Drop`, so the erased pointer
        // never outlives the caller's `&mut dyn HostApi` borrow.
        let erased: *mut (dyn HostApi + 'static) =
            unsafe { std::mem::transmute(host as *mut dyn HostApi) };
        let prev_host = ACTIVE_HOST.with(|cell| cell.replace(Some(erased)));
        HostGuard {
            prev_host,
            prev_tab_id,
        }
    }
}

impl Drop for HostGuard {
    fn drop(&mut self) {
        set_thread_tab_id(self.prev_tab_id);
        ACTIVE_HOST.with(|cell| cell.set(self.prev_host));
        if self.prev_host.is_none() {
            ACTIVE_INTERACTIVE.with(|cell| {
                *cell.borrow_mut() = None;
            });
        }
    }
}

/// Thread-safe host adapter used on background debugger threads.
pub struct DebugHost {
    pub sender: Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>>,
    pub doc: std::cell::UnsafeCell<Option<CadDocument>>,
    pub captured_output: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
}

impl DebugHost {
    pub fn new(sender: Option<Arc<dyn ocs_plugin_api::host::PluginRequestSender>>) -> Self {
        Self {
            sender,
            doc: std::cell::UnsafeCell::new(None),
            captured_output: std::sync::Arc::new(std::sync::Mutex::new(Vec::new())),
        }
    }

    fn ensure_doc(&mut self) -> &mut CadDocument {
        let doc_ptr = self.doc.get();
        // SAFETY: `DebugHost` is `!Sync` and `&mut self` guarantees exclusive access to `self.doc`.
        unsafe {
            if (*doc_ptr).is_none() {
                let mut d_out = CadDocument::new();
                // Zeros as a new drawing suppresses them (its ISO-25 style).
                d_out.header.dim_zero_suppression = 8;
                if let Some(bridge) = active_interactive() {
                    if let Ok(guard) = bridge.doc_snapshot.lock() {
                        if let Some(ref d) = *guard {
                            d_out = d.clone();
                        }
                    }
                    if let Ok(list) = bridge.coordinator.pending_entities.lock() {
                        for ent in list.iter() {
                            let _ = d_out.add_entity(ent.clone());
                        }
                    }
                } else if let Some(s) = &self.sender {
                    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
                    if let Ok(PluginResponse::Document(d)) = s.request(PluginRequest::DocumentSnapshot) {
                        d_out = *d;
                    }
                }
                *doc_ptr = Some(d_out);
            }
            (*doc_ptr).as_mut().unwrap()
        }
    }
}

impl HostApi for DebugHost {
    fn tab_index(&self) -> usize { 0 }
    fn document(&self) -> &CadDocument {
        let doc_ptr = self.doc.get();
        // SAFETY: `DebugHost` is single-threaded (`!Sync`) and lazily initializes `self.doc`
        // once before returning a shared reference for the lifetime of `&self`.
        unsafe {
            if (*doc_ptr).is_none() {
                let mut d_out = CadDocument::new();
                // Zeros as a new drawing suppresses them (its ISO-25 style).
                d_out.header.dim_zero_suppression = 8;
                if let Some(bridge) = active_interactive() {
                    if let Ok(guard) = bridge.doc_snapshot.lock() {
                        if let Some(ref d) = *guard {
                            d_out = d.clone();
                        }
                    }
                    if let Ok(list) = bridge.coordinator.pending_entities.lock() {
                        for ent in list.iter() {
                            let _ = d_out.add_entity(ent.clone());
                        }
                    }
                } else if let Some(s) = &self.sender {
                    use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
                    if let Ok(PluginResponse::Document(d)) = s.request(PluginRequest::DocumentSnapshot) {
                        d_out = *d;
                    }
                }
                *doc_ptr = Some(d_out);
            }
            (*doc_ptr).as_ref().unwrap()
        }
    }
    fn document_mut(&mut self) -> &mut CadDocument {
        self.ensure_doc()
    }
    fn document_reader(&self) -> Box<dyn ocs_plugin_api::host::DocumentReader + '_> {
        Box::new(ocs_plugin_api::host::CadDocumentReader(self.document()))
    }
    fn add_entity(&mut self, entity: ocs_plugin_api::host::EntityType) -> ocs_plugin_api::host::Handle {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::Handle(h)) = s.request(PluginRequest::AddEntity(entity.clone())) {
                let _ = s.request(PluginRequest::SetDirty);
                let _ = s.request(PluginRequest::BumpGeometry);
                // SAFETY: `&mut self` guarantees exclusive access to invalidate the cached doc.
                unsafe { *self.doc.get() = None; }
                return h;
            }
            return ocs_plugin_api::host::Handle::NULL;
        }
        let doc = self.ensure_doc();
        doc.add_entity(entity).unwrap_or_default()
    }
    fn add_entities(&mut self, entities: Vec<ocs_plugin_api::host::EntityType>) -> Vec<ocs_plugin_api::host::Handle> {
        if entities.is_empty() {
            return Vec::new();
        }
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            let len = entities.len();
            if let Ok(PluginResponse::Handles(hs)) = s.request(PluginRequest::AddEntities(entities)) {
                let _ = s.request(PluginRequest::SetDirty);
                let _ = s.request(PluginRequest::BumpGeometry);
                unsafe { *self.doc.get() = None; }
                return hs;
            }
            return vec![ocs_plugin_api::host::Handle::NULL; len];
        }
        let doc = self.ensure_doc();
        entities.into_iter().map(|e| doc.add_entity(e).unwrap_or_default()).collect()
    }
    fn update_entity(&mut self, entity: ocs_plugin_api::host::EntityType) -> bool {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::Bool(b)) = s.request(PluginRequest::UpdateEntity(entity)) {
                let _ = s.request(PluginRequest::SetDirty);
                let _ = s.request(PluginRequest::BumpGeometry);
                unsafe { *self.doc.get() = None; }
                return b;
            }
            return false;
        }
        // No host connection (standalone / offline): replace in the local document.
        let handle = entity.common().handle;
        if let Some(slot) = self.ensure_doc().get_entity_mut(handle) {
            *slot = entity;
            return true;
        }
        false
    }
    fn update_entities(&mut self, entities: Vec<ocs_plugin_api::host::EntityType>) -> Vec<bool> {
        if entities.is_empty() {
            return Vec::new();
        }
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            let len = entities.len();
            if let Ok(PluginResponse::Bools(results)) =
                s.request(PluginRequest::UpdateEntities(entities))
            {
                let _ = s.request(PluginRequest::SetDirty);
                let _ = s.request(PluginRequest::BumpGeometry);
                unsafe { *self.doc.get() = None; }
                return results;
            }
            return vec![false; len];
        }
        let doc = self.ensure_doc();
        entities
            .into_iter()
            .map(|entity| {
                let handle = entity.common().handle;
                if let Some(slot) = doc.get_entity_mut(handle) {
                    *slot = entity;
                    true
                } else {
                    false
                }
            })
            .collect()
    }
    fn remove_entity(&mut self, handle: ocs_plugin_api::host::Handle) -> bool {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            match s.request(PluginRequest::RemoveEntity { handle }) {
                Ok(PluginResponse::Bool(b)) => {
                    let _ = s.request(PluginRequest::SetDirty);
                    let _ = s.request(PluginRequest::BumpGeometry);
                    unsafe { *self.doc.get() = None; }
                    return b;
                }
                _ => {}
            }
            return false;
        }
        self.ensure_doc().remove_entity(handle).is_some()
    }
    fn remove_entities(&mut self, handles: Vec<ocs_plugin_api::host::Handle>) -> Vec<bool> {
        if handles.is_empty() {
            return Vec::new();
        }
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            let len = handles.len();
            if let Ok(PluginResponse::Bools(results)) =
                s.request(PluginRequest::RemoveEntities { handles })
            {
                let _ = s.request(PluginRequest::SetDirty);
                let _ = s.request(PluginRequest::BumpGeometry);
                unsafe { *self.doc.get() = None; }
                return results;
            }
            return vec![false; len];
        }
        let doc = self.ensure_doc();
        handles
            .into_iter()
            .map(|h| doc.remove_entity(h).is_some())
            .collect()
    }
    fn bump_geometry(&mut self) {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::PluginRequest;
            let _ = s.request(PluginRequest::BumpGeometry);
        }
    }
    fn read_record(&self, handle: ocs_plugin_api::host::Handle, app_name: &str) -> Option<&ocs_plugin_api::host::codec::xdata::ExtendedDataRecord> {
        if self.sender.is_some() {
            return None;
        }
        self.document().get_entity(handle)?.common().extended_data.get_record(app_name)
    }
    fn write_record(&mut self, handle: ocs_plugin_api::host::Handle, record: ocs_plugin_api::host::codec::xdata::ExtendedDataRecord) -> bool {
        use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
        match &self.sender {
            Some(s) => {
                let written = matches!(
                    s.request(PluginRequest::WriteRecord { handle, record }),
                    Ok(PluginResponse::Bool(true))
                );
                *self.doc.get_mut() = None;
                written
            }
            // No host: keep the record in the local drawing, and the application name
            // in its table, as the host does.
            None => {
                let doc = self.ensure_doc();
                if !doc.app_ids.contains(&record.application_name) {
                    let mut app = ocs_plugin_api::host::codec::tables::AppId::new(&record.application_name);
                    app.handle = doc.allocate_handle();
                    let _ = doc.app_ids.add(app);
                }
                match doc.get_entity_mut(handle) {
                    Some(entity) => {
                        entity.common_mut().extended_data.upsert_record(record);
                        true
                    }
                    None => false,
                }
            }
        }
    }
    fn remove_record(&mut self, handle: ocs_plugin_api::host::Handle, app_name: &str) -> bool {
        use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
        match &self.sender {
            Some(s) => {
                let removed = matches!(
                    s.request(PluginRequest::RemoveRecord { handle, app_name: app_name.to_string() }),
                    Ok(PluginResponse::Bool(true))
                );
                *self.doc.get_mut() = None;
                removed
            }
            None => true,
        }
    }
    fn push_undo(&mut self, label: &str) {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::PluginRequest;
            let _ = s.request(PluginRequest::PushUndo {
                label: label.to_string(),
            });
        }
    }
    fn begin_undo_group(&mut self, label: &str) {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::PluginRequest;
            let _ = s.request(PluginRequest::BeginUndoGroup {
                label: label.to_string(),
            });
        }
    }
    fn end_undo_group(&mut self) {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::PluginRequest;
            let _ = s.request(PluginRequest::EndUndoGroup);
        }
    }
    fn set_dirty(&mut self) {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::PluginRequest;
            let _ = s.request(PluginRequest::SetDirty);
        }
    }
    fn push_info(&mut self, msg: &str) {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::PluginRequest;
            send_debug_host_async(s.clone(), PluginRequest::PushInfo(msg.to_string()));
        } else {
            println!("[INFO] {}", msg);
        }
    }
    fn push_output(&mut self, msg: &str) {
        self.captured_output
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(msg.to_string());
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::PluginRequest;
            send_debug_host_async(s.clone(), PluginRequest::PushOutput(msg.to_string()));
        } else {
            println!("[OUTPUT] {}", msg);
        }
    }
    fn push_error(&mut self, msg: &str) {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::PluginRequest;
            send_debug_host_async(s.clone(), PluginRequest::PushError(msg.to_string()));
        } else {
            println!("[ERROR] {}", msg);
        }
    }
    fn start_interactive(&mut self, _command: Box<dyn InteractiveCommand>) {}
    fn execute_command(&mut self, cmd: &str) -> bool {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            match s.request(PluginRequest::ExecuteCommand(cmd.to_string())) {
                Ok(PluginResponse::Bool(b)) => {
                    // SAFETY: `&mut self` guarantees exclusive access to invalidate the cached doc.
                    unsafe { *self.doc.get() = None; }
                    return b;
                }
                _ => {}
            }
        }
        // No host: no pause waits for an answer.
        !cmd.starts_with("_AFTERPAUSE ")
    }
    fn add_layer(&mut self, config: ocs_plugin_api::host::LayerConfig) -> Option<ocs_plugin_api::host::Handle> {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::OptHandle(h)) = s.request(PluginRequest::AddLayer(config)) {
                if h.is_some() {
                    // SAFETY: `&mut self` guarantees exclusive access to invalidate the cached doc.
                    unsafe { *self.doc.get() = None; }
                }
                return h;
            }
        }
        None
    }
    fn modify_layer(&mut self, config: ocs_plugin_api::host::LayerConfig) -> bool {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::Bool(b)) = s.request(PluginRequest::ModifyLayer(config)) {
                if b {
                    // SAFETY: `&mut self` guarantees exclusive access to invalidate the cached doc.
                    unsafe { *self.doc.get() = None; }
                }
                return b;
            }
        }
        false
    }
    fn solid_operation(&mut self, operation: ocs_plugin_api::host::SolidOperation) -> Result<ocs_plugin_api::host::Handle, String> {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::SolidResult(res)) = s.request(PluginRequest::SolidOperation { operation }) {
                *self.doc.get_mut() = None;
                return res;
            }
        }
        Ok(ocs_plugin_api::host::Handle::new(1001))
    }
    fn entity_bounds(
        &self,
        entity: &ocs_plugin_api::host::EntityType,
    ) -> Result<Option<([f64; 3], [f64; 3])>, String> {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            return match s.request(PluginRequest::EntityBounds {
                entity: Box::new(entity.clone()),
            }) {
                Ok(PluginResponse::EntityBounds(res)) => res,
                Ok(PluginResponse::Error(err)) => Err(err),
                Ok(other) => Err(format!("unexpected EntityBounds response: {other:?}")),
                Err(err) => Err(err.to_string()),
            };
        }
        Err("entity_bounds requires a connected host".to_string())
    }
    fn table_operation(&mut self, operation: ocs_plugin_api::host::TableOperation) -> Result<ocs_plugin_api::host::Handle, String> {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::TableResult(res)) = s.request(PluginRequest::TableOperation { operation: operation.clone() }) {
                // SAFETY: `&mut self` guarantees exclusive access to invalidate the cached doc.
                unsafe { *self.doc.get() = None; }
                return res;
            }
        }
        match operation {
            ocs_plugin_api::host::TableOperation::LayerCreate { config } => {
                if let Some(h) = self.add_layer(config) {
                    Ok(h)
                } else {
                    Err("Failed to create layer".to_string())
                }
            }
            ocs_plugin_api::host::TableOperation::LayerModify { config } => {
                if self.modify_layer(config) {
                    Ok(ocs_plugin_api::host::Handle::new(1))
                } else {
                    Err("Failed to modify layer".to_string())
                }
            }
            ocs_plugin_api::host::TableOperation::CustomPropertiesSet { properties } => {
                let list = &mut self.ensure_doc().summary_info.custom_properties;
                for (name, value) in properties {
                    let key = name.trim().to_lowercase();
                    match list.iter_mut().find(|(n, _)| n.trim().to_lowercase() == key) {
                        Some(entry) => entry.1 = value,
                        None => list.push((name.trim().to_owned(), value)),
                    }
                }
                Ok(ocs_plugin_api::host::Handle::NULL)
            }
            ocs_plugin_api::host::TableOperation::DrawingPropertiesSet {
                title, subject, author, keywords, comments, revision_number, hyperlink_base, custom,
            } => {
                let info = &mut self.ensure_doc().summary_info;
                for (field, value) in [
                    (&mut info.title, title),
                    (&mut info.subject, subject),
                    (&mut info.author, author),
                    (&mut info.keywords, keywords),
                    (&mut info.comments, comments),
                    (&mut info.revision_number, revision_number),
                    (&mut info.hyperlink_base, hyperlink_base),
                ] {
                    if let Some(value) = value {
                        *field = value;
                    }
                }
                if let Some(list) = custom {
                    info.custom_properties = list;
                }
                Ok(ocs_plugin_api::host::Handle::NULL)
            }
            ocs_plugin_api::host::TableOperation::BlockUnitsSet { name, units } => {
                let record = self.ensure_doc().block_records.get_mut(&name).ok_or("no such block")?;
                record.units = units;
                Ok(record.handle)
            }
            ocs_plugin_api::host::TableOperation::BlockModify { name, description, explodable, scale_uniformly } => {
                let record = self.ensure_doc().block_records.get_mut(&name).ok_or("no such block")?;
                if let Some(text) = description {
                    record.description = text;
                }
                if let Some(value) = explodable {
                    record.explodable = value;
                }
                if let Some(value) = scale_uniformly {
                    record.scale_uniformly = value;
                }
                Ok(record.handle)
            }
            ocs_plugin_api::host::TableOperation::BlockCreate { name, entities, base_point, erase_originals, description } => {
                use ocs_plugin_api::host::codec::entities::{Block, BlockEnd};
                use ocs_plugin_api::host::EntityType;
                let doc = self.ensure_doc();
                if name.trim().is_empty() {
                    return Err("a block name cannot be empty".into());
                }
                if name.starts_with('*') {
                    return Err("a block name cannot start with '*'".into());
                }
                if doc.block_records.get(&name).is_some() {
                    return Err(format!("block {name:?} already exists"));
                }
                let copies: Vec<EntityType> = entities.iter().filter_map(|h| doc.get_entity(*h).cloned()).collect();
                if copies.is_empty() {
                    return Err("a block needs at least one entity".into());
                }
                let mut record = ocs_plugin_api::host::codec::tables::BlockRecord::new(name.clone());
                record.handle = doc.allocate_handle();
                record.block_entity_handle = doc.allocate_handle();
                record.block_end_handle = doc.allocate_handle();
                record.description = description.unwrap_or_default();
                record.base_point = ocs_plugin_api::host::codec::types::Vector3::new(base_point[0], base_point[1], base_point[2]);
                let base = record.base_point;
                let (owner, begin, end) = (record.handle, record.block_entity_handle, record.block_end_handle);
                let _ = doc.block_records.add(record);
                let mut members = vec![(EntityType::Block(Box::new(Block::new(name, base))), begin)];
                members.extend(copies.into_iter().map(|e| (e, ocs_plugin_api::host::Handle::NULL)));
                members.push((EntityType::BlockEnd(BlockEnd::new()), end));
                for (mut entity, handle) in members {
                    entity.common_mut().handle = handle;
                    entity.common_mut().owner_handle = owner;
                    let _ = doc.add_entity(entity);
                }
                if erase_originals {
                    for handle in entities {
                        doc.remove_entity(handle);
                    }
                }
                Ok(owner)
            }
            ocs_plugin_api::host::TableOperation::BlockEntityAdd { block, mut entity } => {
                let doc = self.ensure_doc();
                let owner = doc.block_records.get(&block).ok_or("no such block")?.handle;
                entity.common_mut().handle = ocs_plugin_api::host::Handle::NULL;
                entity.common_mut().owner_handle = owner;
                doc.add_entity(entity).map_err(|e| e.to_string())
            }
            ocs_plugin_api::host::TableOperation::BlockDelete { name } => {
                let doc = self.ensure_doc();
                let record = doc.block_records.remove(&name).ok_or("no such block")?;
                for handle in &record.entity_handles {
                    doc.remove_entity(*handle);
                }
                Ok(record.handle)
            }
            #[cfg(test)]
            ocs_plugin_api::host::TableOperation::BlockVisibilitySet { insert, state } => {
                crate::rust_lisp::dynamic_blocks::tests::host_sets_state(
                    self.ensure_doc(),
                    insert,
                    &state,
                )
            }
            _ => Ok(ocs_plugin_api::host::Handle::new(1)),
        }
    }
    fn system_variable(&self, name: &str) -> Option<ocs_plugin_api::host::HostSettingValue> {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::SystemVariable(res)) = s.request(PluginRequest::GetSystemVariable { name: name.to_string() }) {
                return res;
            }
        }
        None
    }
    fn set_system_variable(&mut self, name: &str, value: ocs_plugin_api::host::HostSettingValue) -> Result<ocs_plugin_api::host::HostSettingValue, String> {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::SystemVariableResult(res)) = s.request(PluginRequest::SetSystemVariable { name: name.to_string(), value: value.clone() }) {
                // SAFETY: `&mut self` guarantees exclusive access to invalidate the cached doc.
                unsafe { *self.doc.get() = None; }
                return res;
            }
        }
        Ok(value)
    }
    fn selection(&self) -> Vec<ocs_plugin_api::host::Handle> {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::Selection(res)) = s.request(PluginRequest::GetSelection) {
                return res;
            }
        }
        Vec::new()
    }
    fn set_selection(&mut self, handles: &[ocs_plugin_api::host::Handle]) -> Result<(), String> {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::SelectionResult(res)) = s.request(PluginRequest::SetSelection { handles: handles.to_vec() }) {
                return res;
            }
        }
        Ok(())
    }
    fn show_dialog(&mut self, dialog: ocs_plugin_api::dialog::DialogDef) -> ocs_plugin_api::dialog::DialogResponse {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::DialogResult(res)) = s.request(PluginRequest::ShowDialog(dialog)) {
                return res;
            }
        }
        ocs_plugin_api::dialog::DialogResponse::Cancelled
    }
    fn register_panel(&mut self, panel: ocs_plugin_api::dialog::PanelDef) -> bool {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::PanelRegistered(res)) = s.request(PluginRequest::RegisterPanel(panel)) {
                return res;
            }
        }
        false
    }
    fn update_panel(
        &mut self,
        panel_id: &str,
        values: std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>,
    ) -> bool {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::PanelUpdated(res)) = s.request(PluginRequest::UpdatePanel {
                panel_id: panel_id.to_string(),
                values,
            }) {
                return res;
            }
        }
        false
    }
    fn toggle_panel(&mut self, panel_id: &str, show: Option<bool>) -> bool {
        if let Some(s) = &self.sender {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            if let Ok(PluginResponse::PanelToggled(res)) = s.request(PluginRequest::TogglePanel {
                panel_id: panel_id.to_string(),
                show,
            }) {
                return res;
            }
        }
        false
    }
    fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn std::any::Any + Send + Sync)> { None }
    fn plugin_state_any_mut(&mut self, _plugin_id: &str) -> Option<&mut (dyn std::any::Any + Send + Sync)> { None }
    fn ensure_plugin_state_any(&mut self, _plugin_id: &'static str, _init: &mut dyn FnMut() -> Box<dyn std::any::Any + Send + Sync>) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
        None
    }
}

/// Execute a closure with mutable access to the active `HostApi`.
pub fn with_host<F, R: Send>(f: F) -> Result<R, &'static str>
where
    F: FnOnce(&mut dyn HostApi) -> R + Send,
{
    // 1. Direct host access (if running directly on main thread): take/restore the
    // pointer so re-entrant `with_host` calls cannot alias `&mut dyn HostApi`.
    if let Some(ptr) = ACTIVE_HOST.with(|cell| cell.take()) {
        struct RestoreHost {
            ptr: *mut (dyn HostApi + 'static),
            prev_in_direct: bool,
        }
        impl Drop for RestoreHost {
            fn drop(&mut self) {
                IN_DIRECT_WITH_HOST.with(|c| c.set(self.prev_in_direct));
                ACTIVE_HOST.with(|cell| cell.set(Some(self.ptr)));
            }
        }
        let prev_in_direct = IN_DIRECT_WITH_HOST.with(|c| c.replace(true));
        let _restore = RestoreHost {
            ptr,
            prev_in_direct,
        };
        // SAFETY: `ptr` is valid for the lifetime of the enclosing `HostGuard` on this thread,
        // and taking it from `ACTIVE_HOST` guarantees exclusive mutable access during `f`.
        let host = unsafe { &mut *ptr };
        return Ok(f(host));
    }
    if IN_DIRECT_WITH_HOST.with(|c| c.get()) {
        return Err("Re-entrant with_host call while direct HostApi is already borrowed");
    }

    // 2. Debug worker thread fallback (using sender or standalone host)
    let is_debug = DEBUG_ACTIVE.with(|cell| *cell.borrow());
    if is_debug {
        let sender = SENDER.with(|cell| cell.borrow().clone());
        let mut host = DebugHost::new(sender);
        return Ok(f(&mut host));
    }

    // 3. If an interactive session is active, the dispatch loop on the main thread
    // has already yielded control to OpenCADStudio's interactive coordinator.
    // WorkerMsg::HostCall cannot be handled by the main thread while it's in wait_for_step.
    if active_interactive().is_some() {
        if let Some(sender) = get_global_sender() {
            let mut host = DebugHost::new(Some(sender));
            return Ok(f(&mut host));
        }
        return Err("Host API is deferred during interactive command execution");
    }

    // 4. Worker thread forwarding to main thread
    let tx_opt = WORKER_TX.with(|cell| cell.borrow().clone());
    if let Some(tx) = tx_opt {
        struct TaskBox<F, R> {
            // `f` MUST be declared before `resp_tx` so on drop `f` drops before `resp_tx`.
            f: Arc<std::sync::Mutex<Option<F>>>,
            resp_tx: std::sync::mpsc::Sender<R>,
        }
        let (resp_tx, resp_rx) = std::sync::mpsc::channel();
        let f_cell = Arc::new(std::sync::Mutex::new(Some(f)));
        let task_box = TaskBox {
            f: Arc::clone(&f_cell),
            resp_tx,
        };
        let task: Box<dyn FnMut(&mut dyn HostApi) + Send> = Box::new(move |host: &mut dyn HostApi| {
            let maybe_func = task_box.f.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(func) = maybe_func {
                let res = func(host);
                let _ = task_box.resp_tx.send(res);
            }
        });

        // Erase lifetime for channel transport.
        // SAFETY: We synchronously block on resp_rx.recv() below, ensuring task has finished
        // and any captured references have been dropped before with_host returns.
        let erased_task: HostTask = unsafe { std::mem::transmute(task) };

        if tx.send(WorkerMsg::HostCall(erased_task)).is_ok() {
            if let Ok(res) = resp_rx.recv() {
                return Ok(res);
            }
        }
        // Channel closed (e.g. main thread finished dispatch loop after start_interactive).
        // Clear WORKER_TX so subsequent calls fall through to step 4.
        WORKER_TX.with(|cell| *cell.borrow_mut() = None);
        if let Some(func) = f_cell.lock().unwrap_or_else(|e| e.into_inner()).take() {
            if let Some(sender) = get_global_sender() {
                let mut host = DebugHost::new(Some(sender));
                return Ok(func(&mut host));
            }
        }
        return Err("No active OpenCAD Studio host session");
    }

    // 4. LISP a notification started: one host for all its calls, so that the drawing is not
    // copied anew for each `tblnext`.
    if let Some(sender) = task_sender() {
        let mut host = TASK_HOST.with(|cell| cell.take()).unwrap_or_else(|| DebugHost::new(Some(sender)));
        TASK_COPY_IS_OLD.with(|old| old.set(false));
        let res = f(&mut host);
        if !TASK_COPY_IS_OLD.with(|old| old.get()) {
            TASK_HOST.with(|cell| cell.replace(Some(host)));
        }
        return Ok(res);
    }

    // 5. Background thread fallback via global sender (e.g. IDE RunScript, DebugScript, or REPL)
    if let Some(sender) = get_global_sender() {
        let mut host = DebugHost::new(Some(sender));
        return Ok(f(&mut host));
    }

    Err("No active OpenCAD Studio host session")
}

/// Obtain a clone of the active interactive bridge, if any.
pub fn active_interactive() -> Option<Arc<LispInteractiveBridge>> {
    ACTIVE_INTERACTIVE.with(|cell| cell.borrow().clone())
}

fn start_interactive_bridge(
    initial_prompt: &str,
    mode: crate::interactive::InteractionMode,
    dialog: Option<ocs_plugin_api::dialog::DialogDef>,
) -> Result<Arc<LispInteractiveBridge>, String> {
    crate::rust_lisp::flush_global_host_writes();
    crate::rust_lisp::flush_lisp_output();
    if let Some(bridge) = active_interactive() {
        return Ok(bridge);
    }

    let tx_opt = WORKER_TX.with(|cell| cell.borrow().clone());
    let has_direct_host = ACTIVE_HOST.with(|cell| cell.get().is_some());
    if tx_opt.is_none() && !has_direct_host {
        return Err("Interactive input is unavailable in headless/background context".to_string());
    }

    let (base_handle, doc_snapshot) = with_host(|h| {
        let next = h.document().next_handle();
        let snapshot = h.document().clone();
        (next, Some(snapshot))
    }).unwrap_or_else(|_| (1, None));
    let (bridge, cmd) = if let Some(def) = dialog {
        LispInteractiveBridge::new_with_dialog(initial_prompt.to_string(), base_handle, doc_snapshot, def)
    } else {
        LispInteractiveBridge::new(initial_prompt.to_string(), mode, base_handle, doc_snapshot)
    };
    let bridge_clone = Arc::clone(&bridge);

    if let Some(tx) = tx_opt {
        tx.send(WorkerMsg::InteractiveStarted(cmd))
            .map_err(|e| e.to_string())?;
    } else {
        with_host(|h| {
            h.start_interactive(cmd);
        }).map_err(|e| e.to_string())?;
    }

    ACTIVE_INTERACTIVE.with(|cell| {
        *cell.borrow_mut() = Some(bridge_clone);
    });

    Ok(bridge)
}

/// Ensure an interactive bridge is active with an explicit interaction mode.
pub fn ensure_interactive_with_mode(
    initial_prompt: &str,
    mode: crate::interactive::InteractionMode,
) -> Result<Arc<LispInteractiveBridge>, String> {
    start_interactive_bridge(initial_prompt, mode, None)
}

/// Ensure an interactive bridge is active, creating and starting one on the host if not already running.
pub fn ensure_interactive(initial_prompt: &str, is_entity_pick: bool) -> Result<Arc<LispInteractiveBridge>, String> {
    let mode = if is_entity_pick {
        crate::interactive::InteractionMode::EntityPick
    } else {
        crate::interactive::InteractionMode::Point
    };
    start_interactive_bridge(initial_prompt, mode, None)
}

/// Ensure an interactive bridge with an initial modal dialog is active.
pub fn ensure_interactive_dialog(initial_prompt: &str, dialog: ocs_plugin_api::dialog::DialogDef) -> Result<Arc<LispInteractiveBridge>, String> {
    start_interactive_bridge(initial_prompt, crate::interactive::InteractionMode::Point, Some(dialog))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reentrant_with_host_does_not_alias_and_nested_guard_restores_outer() {
        let mut outer = DebugHost::new(None);
        let mut inner = DebugHost::new(None);

        {
            let _outer_guard = HostGuard::new(&mut outer);
            with_host(|h| {
                h.push_output("step1-outer");
                // While `with_host` holds the outer pointer, re-entrant `with_host` must not alias it.
                assert!(with_host(|_| ()).is_err());

                let _inner_guard = HostGuard::new(&mut inner);
                with_host(|ih| ih.push_output("step2-inner")).unwrap();
            })
            .unwrap();

            // Nested HostGuard without an active `with_host` borrow must also restore `outer`.
            {
                let _inner_guard = HostGuard::new(&mut inner);
                with_host(|ih| ih.push_output("step3-inner")).unwrap();
            }
            with_host(|h| h.push_output("step4-outer")).unwrap();
        }

        assert_eq!(
            outer.captured_output.lock().unwrap().as_slice(),
            &["step1-outer", "step4-outer"]
        );
        assert_eq!(
            inner.captured_output.lock().unwrap().as_slice(),
            &["step2-inner", "step3-inner"]
        );
    }

    #[test]
    fn debug_host_output_preserves_fifo_order_without_spawning_threads_per_call() {
        use ocs_plugin_api::host::{PluginRequestError, PluginRequestSender};
        use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
        use std::sync::Mutex;

        struct OrderSender {
            seen: Arc<Mutex<Vec<String>>>,
        }
        impl PluginRequestSender for OrderSender {
            fn request(&self, req: PluginRequest) -> Result<PluginResponse, PluginRequestError> {
                if let PluginRequest::PushOutput(s) = req {
                    self.seen.lock().unwrap().push(s);
                }
                Ok(PluginResponse::Ok)
            }
        }

        let seen = Arc::new(Mutex::new(Vec::new()));
        let sender: Arc<dyn PluginRequestSender> = Arc::new(OrderSender {
            seen: Arc::clone(&seen),
        });
        let mut host = DebugHost::new(Some(sender));
        for i in 0..100 {
            host.push_output(&format!("line-{i}"));
        }

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while seen.lock().unwrap().len() < 100 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let got = seen.lock().unwrap().clone();
        let expected: Vec<String> = (0..100).map(|i| format!("line-{i}")).collect();
        assert_eq!(got, expected);
    }
}
