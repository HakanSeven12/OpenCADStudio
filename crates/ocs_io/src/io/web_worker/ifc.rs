//! An IFC worker survives view changes. The dialog owns the lease, never the
//! future waiting for a reply. Dropping the last lease also unblocks receivers.
use super::{
    js_error, Array, Cell, Closure, ErrorEvent, JsCast, MessageEvent, Object, Rc, RefCell, Reflect,
    Uint8Array, Worker, WorkerOptions, WorkerType,
};
use iced_runtime::futures::futures::channel::oneshot;
use ocs_ifc::preview::web::{Reply, Request};
use std::collections::{hash_map::Entry, HashMap};
use std::sync::Arc;

type ResultBytes = Result<Vec<u8>, String>;
type Pending = Rc<RefCell<HashMap<u32, oneshot::Sender<ResultBytes>>>>;

thread_local! {
    static NEXT: Cell<u64> = const { Cell::new(1) };
    static CLIENTS: RefCell<HashMap<u64, Client>> = RefCell::new(HashMap::new());
}

struct Client {
    worker: Worker,
    next: u32,
    pending: Pending,
    failed: Rc<Cell<bool>>,
    _message: Closure<dyn FnMut(MessageEvent)>,
    _error: Closure<dyn FnMut(ErrorEvent)>,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.worker.set_onmessage(None);
        self.worker.set_onerror(None);
        self.worker.terminate();
        self.pending.borrow_mut().clear();
    }
}

impl Client {
    fn new() -> Result<Self, String> {
        let options = WorkerOptions::new();
        options.set_type(WorkerType::Module);
        let worker =
            Worker::new_with_options("ocs-ifc-worker.js?v=1", &options).map_err(js_error)?;
        let pending: Pending = Default::default();
        let failed = Rc::new(Cell::new(false));
        let messages = pending.clone();
        let message = Closure::<dyn FnMut(MessageEvent)>::new(move |event: MessageEvent| {
            let data = event.data();
            let get = |key: &str| Reflect::get(&data, &key.into()).unwrap_or_default();
            let Some(id) = get("id").as_f64() else { return };
            let Some(tx) = messages.borrow_mut().remove(&(id as u32)) else {
                return;
            };
            let result = if let Some(error) = get("error").as_string() {
                Err(error)
            } else {
                get("result")
                    .dyn_into::<Uint8Array>()
                    .map(|a| a.to_vec())
                    .map_err(|_| "Invalid IFC worker response".to_owned())
            };
            let _ = tx.send(result);
        });
        let errors = pending.clone();
        let dead = failed.clone();
        let error = Closure::<dyn FnMut(ErrorEvent)>::new(move |event: ErrorEvent| {
            dead.set(true);
            for (_, tx) in errors.borrow_mut().drain() {
                let _ = tx.send(Err(format!("IFC worker: {}", event.message())));
            }
        });
        worker.set_onmessage(Some(message.as_ref().unchecked_ref()));
        worker.set_onerror(Some(error.as_ref().unchecked_ref()));
        Ok(Self {
            worker,
            pending,
            failed,
            next: 0,
            _message: message,
            _error: error,
        })
    }

    fn send(
        &mut self,
        request: Request,
        bytes: &[u8],
    ) -> Result<oneshot::Receiver<ResultBytes>, String> {
        if self.failed.get() {
            return Err("IFC worker stopped. Reopen the IFC file.".into());
        }
        self.next = self.next.checked_add(1).ok_or("IFC request limit")?;
        let msg = Object::new();
        let request = Uint8Array::from(
            bincode::serialize(&request)
                .map_err(|e| e.to_string())?
                .as_slice(),
        );
        let source = Uint8Array::from(bytes);
        Reflect::set(&msg, &"id".into(), &self.next.into()).map_err(js_error)?;
        Reflect::set(&msg, &"request".into(), &request).map_err(js_error)?;
        Reflect::set(&msg, &"source".into(), &source).map_err(js_error)?;
        let transfer = Array::new();
        transfer.push(&request.buffer());
        transfer.push(&source.buffer());
        self.worker
            .post_message_with_transfer(&msg, &transfer)
            .map_err(js_error)?;
        let (tx, rx) = oneshot::channel();
        self.pending.borrow_mut().insert(self.next, tx);
        Ok(rx)
    }
}

/// Keeps non-Send DOM objects on the browser thread.
pub struct Session(u64);

impl Drop for Session {
    fn drop(&mut self) {
        CLIENTS.with(|clients| clients.borrow_mut().remove(&self.0));
    }
}

impl Session {
    pub fn new() -> Arc<Self> {
        NEXT.with(|next| {
            let id = next.get();
            next.set(id + 1);
            Arc::new(Self(id))
        })
    }

    pub fn request(
        &self,
        request: Request,
        bytes: &[u8],
    ) -> impl std::future::Future<Output = Result<Reply, String>> + 'static {
        let rx = CLIENTS.with(|clients| {
            let mut clients = clients.borrow_mut();
            let client = match clients.entry(self.0) {
                Entry::Occupied(slot) => slot.into_mut(),
                Entry::Vacant(slot) => slot.insert(Client::new()?),
            };
            client.send(request, bytes)
        });
        async move {
            let data = rx?.await.map_err(|_| "IFC preparation cancelled")??;
            bincode::deserialize(&data).map_err(|e| format!("IFC worker response: {e}"))
        }
    }
}
