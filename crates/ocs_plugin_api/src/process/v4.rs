//! Private V4 connection owned by [`PluginProcess`](crate::process::PluginProcess).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, TryLockError};
use std::thread::ThreadId;
use std::time::{Duration, Instant};

use interprocess::local_socket::Stream;
use interprocess::TryClone;

use crate::host::{CommandSource, ExecutionResult, HostApi, HostNotification, PluginNotification};
use crate::ipc::protocol::{
    HostRequest, HostResponse, InteractiveEvent, PluginRequest, PluginResponse,
};
use crate::ipc::server::handle_plugin_request;
use crate::ipc::transport::send;
use crate::ipc::v4::protocol::{HostToPluginV4, NotificationEnvelope};
use crate::ipc::v4::server::{
    default_notify_rate_limit, run_host_reader_thread, DispatchWaker, HostIncoming,
    PreparedRequest, RateLimiter, V4HostShared,
};
use crate::process::{request_kind, request_timeout, PluginError};

type DeferredRequest = (u64, Option<u64>, PreparedRequest);

/// Incoming-frame queue depth between the reader thread and the consumers
/// (review finding 4): the reader BLOCKS on a full queue — a flood of
/// plugin→host requests applies socket backpressure instead of growing host
/// memory without bound while a call holds `call_lock`.
const MAX_INCOMING_FRAMES: usize = 4096;

/// Push `item` onto a bounded park queue with a drop-oldest policy (review
/// finding 14): the overflow policy, cap and log live in exactly one place
/// for every queue kind.
fn park_bounded<T>(queue: &Mutex<VecDeque<T>>, cap: usize, what: &str, item: T) {
    let mut queue = queue.lock().unwrap_or_else(|e| e.into_inner());
    if queue.len() >= cap {
        queue.pop_front();
        eprintln!("[plugin] dropped the oldest parked V4 {what}: the queue exceeded {cap}");
    }
    queue.push_back(item);
}

/// Maximum deferred (wrong-tab) plugin requests kept between drain ticks.
/// Beyond the cap the OLDEST is dropped: the runner waiting for it times out
/// and the connection dies honestly instead of growing without bound.
const MAX_DEFERRED_REQUESTS: usize = 256;

/// Whether a plugin request stamped with `tab_id` is served while the host
/// is on `current_tab_id`. `GetTabId` names no drawing, so any tab serves it
/// (#4511: a keepalive parked as foreign deadlocked the next dispatch).
fn serves_on_tab(tab_id: Option<u64>, payload: &PluginRequest, current_tab_id: u64) -> bool {
    matches!(payload, PluginRequest::GetTabId)
        || tab_id.is_none_or(|request_tab| request_tab == current_tab_id)
}

/// Whether a request that comes while the host waits on a call is served
/// inline. A call with no drawing behind it (tab 0, [`NullHost`]) serves only
/// what needs none: an answer from it to a request naming a drawing looked
/// carried out while nothing was (#5421), so that request is refused.
///
/// [`NullHost`]: crate::process::NullHost
fn serves_inline(tab_id: Option<u64>, payload: &PluginRequest, current_tab_id: u64) -> bool {
    serves_on_tab(tab_id, payload, current_tab_id)
        || (current_tab_id == 0
            && matches!(
                payload,
                PluginRequest::PushInfo(_)
                    | PluginRequest::PushOutput(_)
                    | PluginRequest::PushError(_)
            ))
}

/// The error a request for `requested_tab` gets while the host serves
/// `current_tab_id`; the plugin sends it again once that call returns.
fn foreign_tab_error(requested_tab: u64, current_tab_id: u64) -> PluginResponse {
    PluginResponse::Error(if current_tab_id == 0 {
        format!(
            "nested plugin request for tab {requested_tab} cannot be served inline \
             while the host waits on a call with no drawing behind it; send it \
             again after that call returns"
        )
    } else {
        format!(
            "nested plugin request for tab {requested_tab} cannot be served inline \
             while the host dispatches to tab {current_tab_id}; send it again \
             after that dispatch returns"
        )
    })
}

/// Whether a step of an interactive command carries `payload` out: it reads
/// the drawing, changes its symbol tables and holds messages. The rest waits
/// for the step's result ([`StepHost`]) and is refused, for an answer would
/// look carried out while nothing was.
///
/// [`StepHost`]: crate::process::StepHost
fn a_step_carries_out(payload: &PluginRequest) -> bool {
    use PluginRequest::*;
    matches!(
        payload,
        PushInfo(_)
            | PushOutput(_)
            | PushError(_)
            | GetTabId
            | DocumentPath { .. }
            | DocumentSnapshot
            | OpenDocumentView
            | OpenDocumentViewV4 { .. }
            | CloseDocumentViewV4 { .. }
            | GetSystemVariable { .. }
            | QueryEntities { .. }
            | GetEntitiesBatch { .. }
            | EntityBounds { .. }
            | ReadRecord { .. }
            | ReadXRecord { .. }
            | ReadXRecords { .. }
            | ListXRecords { .. }
            | ListXRecordsWithEntries { .. }
            | Xrefs
            | PlotMediaNames { .. }
            | TableOperation { .. }
            | AddLayer(_)
            | ModifyLayer(_)
    )
}

/// Whether a question ([`V4Connection::begin_question`]) carries `payload`
/// out: it reads the drawing and sends messages.
fn a_question_reads(payload: &PluginRequest) -> bool {
    use PluginRequest::*;
    a_step_carries_out(payload)
        && !matches!(
            payload,
            TableOperation { .. } | AddLayer(_) | ModifyLayer(_)
        )
}

/// The error for a request that is not served while the host waits on a
/// call, `None` for one that is.
fn refusal(
    in_step: bool,
    tab_id: Option<u64>,
    payload: &PluginRequest,
    current_tab_id: u64,
) -> Option<PluginResponse> {
    if !serves_inline(tab_id, payload, current_tab_id) {
        let requested_tab = tab_id.expect("an unserviceable foreign-tab request has a tab id");
        return Some(foreign_tab_error(requested_tab, current_tab_id));
    }
    (in_step && !a_step_carries_out(payload)).then(|| {
        PluginResponse::Error(
            "this request cannot be served inline while the host waits on a step of an \
             interactive command; send it again after that step returns"
                .to_string(),
        )
    })
}

/// Maximum plugin requests served per `drain_requests` tick: bounds one
/// host frame's plugin work; the rest stay queued for the next tick.
const MAX_REQUESTS_PER_DRAIN: usize = 256;

/// Maximum parked "late" responses (answered grip moves / stray frames).
const MAX_DEFERRED_RESPONSES: usize = 256;

/// Absolute per-call wall-time budget, capping deadline renewal (P1-1). The
/// default is 10× the per-kind timeout so every per-kind floor and override
/// still applies under it. `OCS_PLUGIN_CALL_MAX_SECONDS` overrides the budget;
/// `0` disables the cap (keepalives may then renew forever).
fn call_hard_budget(timeout: Duration) -> Option<Instant> {
    let budget = match std::env::var("OCS_PLUGIN_CALL_MAX_SECONDS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
    {
        Some(0) => return None,
        Some(secs) => Duration::from_secs(secs),
        None => timeout * 10,
    };
    Instant::now().checked_add(budget)
}

/// After serving a request the host was not waiting for (a detached dispatch
/// or a plugin's own thread), how long to wait for the next one: a plugin's
/// requests come in bursts, and each would otherwise wait for the window's
/// next turn.
const REQUEST_LINGER: Duration = Duration::from_millis(3);

/// The most one serving turn waits for such requests, so the window keeps
/// drawing.
const REQUEST_TURN: Duration = Duration::from_millis(12);

/// A dispatch the host does not wait for (#3650): its request id and the
/// deadlines a waiting [`V4Connection::call`] would have.
#[derive(Clone, Copy)]
struct Detached {
    id: u64,
    kind: &'static str,
    timeout: Duration,
    deadline: Instant,
    hard_deadline: Option<Instant>,
    /// Only what reads is served meanwhile ([`a_question_reads`]).
    reads_only: bool,
}

/// Holds [`V4Connection::call_lock`] and says which thread does.
struct CallGuard<'a> {
    holder: &'a Mutex<Option<ThreadId>>,
    _lock: MutexGuard<'a, ()>,
}

impl<'a> CallGuard<'a> {
    fn new(lock: MutexGuard<'a, ()>, holder: &'a Mutex<Option<ThreadId>>) -> Self {
        *holder.lock().unwrap_or_else(|e| e.into_inner()) = Some(std::thread::current().id());
        Self {
            holder,
            _lock: lock,
        }
    }
}

impl Drop for CallGuard<'_> {
    fn drop(&mut self) {
        *self.holder.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

/// Whether `req` tells the plugin that an interactive command of its ended.
/// Nothing depends on the answer, and a plugin that never hears it waits for
/// good, so the connection sends it later if it cannot now.
fn ends_a_command(req: &HostRequest) -> bool {
    matches!(
        req,
        HostRequest::DropInteractive { .. }
            | HostRequest::InteractiveEvent {
                event: InteractiveEvent::Cancel,
                ..
            }
    )
}

pub(crate) struct V4Connection {
    shared: Arc<V4HostShared>,
    incoming: Mutex<mpsc::Receiver<HostIncoming>>,
    deferred: Mutex<VecDeque<DeferredRequest>>,
    call_lock: Mutex<()>,
    /// The thread that holds `call_lock`. What the host does for a request of
    /// the plugin can call the plugin again (`CommandRequest::Cancel` ends the
    /// plugin's own command): on this thread that call would wait for good.
    call_holder: Mutex<Option<ThreadId>>,
    /// The ends of commands ([`ends_a_command`]) that could not be sent yet,
    /// for [`Self::next_owed`].
    owed: Mutex<VecDeque<HostRequest>>,
    next_id: AtomicU64,
    reader_handle: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// Identity of the plugin process on this connection. Served requests
    /// attach it (custom-grip declarations key on it); empty until the
    /// manifest is read, where no grip traffic can exist.
    plugin_id: Mutex<String>,
    /// Ids of custom-grip move requests issued without waiting (the coalescing
    /// path, API v11): at most one per drag is ever in this set.
    grip_moves_in_flight: std::sync::Mutex<std::collections::HashSet<u64>>,
    /// Responses that arrived for requests nobody is waiting on (a grip move
    /// answered between polls, or a late frame while another call runs).
    /// Consumed first by the next [`V4Connection::call`], so no frame is lost.
    deferred_responses: Mutex<VecDeque<(u64, HostResponse)>>,
    /// The runner child cell: killed (tree) whenever this connection is marked
    /// dead, so a hung runner cannot linger half-alive holding handles.
    terminator: Option<crate::process::SharedRunnerChild>,
    /// The dispatch running without the host waiting for it, if any. While
    /// it runs, [`Self::poll_dispatch`] is the only consumer of incoming
    /// frames: [`Self::call`] refuses and [`Self::drain_requests`] waits.
    detached: Mutex<Option<Detached>>,
}

impl V4Connection {
    /// Wrap a freshly accepted V4 stream. The stream is cloned so the reader
    /// thread owns one half and the writer half stays on the calling thread.
    /// `terminator` is the runner child: when a call times out, the connection
    /// is not just marked dead — the runner's whole process tree is killed
    /// immediately, so a hung plugin cannot linger half-alive.
    #[allow(clippy::result_large_err)]
    pub fn new(
        stream: Stream,
        handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync>,
        terminator: Option<crate::process::SharedRunnerChild>,
    ) -> Result<Self, PluginError> {
        let reader = stream.try_clone().map_err(|e| {
            PluginError::Io(std::io::Error::other(format!(
                "V4 stream try_clone failed: {e}"
            )))
        })?;

        let shared = Arc::new(V4HostShared::new(stream));

        let (incoming_tx, incoming_rx) = mpsc::sync_channel(MAX_INCOMING_FRAMES);

        let rate_limiter = RateLimiter::new(default_notify_rate_limit());

        let shared_for_thread = Arc::clone(&shared);
        let handle = std::thread::spawn(move || {
            run_host_reader_thread(
                reader,
                shared_for_thread,
                incoming_tx,
                handler,
                rate_limiter,
            )
        });

        Ok(Self {
            shared,
            incoming: Mutex::new(incoming_rx),
            deferred: Mutex::new(VecDeque::new()),
            call_lock: Mutex::new(()),
            call_holder: Mutex::new(None),
            owed: Mutex::new(VecDeque::new()),
            next_id: AtomicU64::new(1),
            reader_handle: Mutex::new(Some(handle)),
            plugin_id: Mutex::new(String::new()),
            grip_moves_in_flight: std::sync::Mutex::new(std::collections::HashSet::new()),
            deferred_responses: Mutex::new(VecDeque::new()),
            terminator,
            detached: Mutex::new(None),
        })
    }

    /// Kill the runner's whole process tree (no-op without a terminator, e.g.
    /// in unit tests using socket pairs). Called when the connection is marked
    /// dead so the plugin process does not outlive its useful connection.
    fn terminate_runner(&self) {
        if let Some(child) = &self.terminator {
            crate::process::reap_runner_cell(child);
        }
    }

    pub fn is_alive(&self) -> bool {
        self.shared.alive.load(Ordering::SeqCst)
    }

    /// Whether a request of the plugin has come and is being made ready.
    fn preparing(&self) -> bool {
        self.shared.preparing.load(Ordering::SeqCst)
    }

    /// Fix this connection's plugin identity once the manifest is read.
    pub fn attach_plugin_id(&self, id: &str) {
        *self.plugin_id.lock().unwrap_or_else(|e| e.into_inner()) = id.to_string();
    }

    /// Send a host-to-plugin notification.
    #[allow(clippy::result_large_err)]
    pub fn notify_plugin(
        &self,
        command_id: Option<u64>,
        notification: HostNotification,
    ) -> Result<(), PluginError> {
        if !self.is_alive() {
            return Err(PluginError::Runner("V4 connection is dead".into()));
        }
        let envelope = NotificationEnvelope {
            command_id,
            payload: notification,
        };
        let mut writer = self.shared.writer.lock().unwrap_or_else(|e| e.into_inner());
        let stream = writer.as_mut().ok_or_else(|| {
            PluginError::Io(std::io::Error::new(
                std::io::ErrorKind::NotConnected,
                "V4 connection is shut down",
            ))
        })?;
        send(stream, &HostToPluginV4::Notification(envelope))?;
        Ok(())
    }

    /// Send a V4 request and block on the matching response, handling any
    /// nested plugin requests inline using `host`.
    #[allow(clippy::result_large_err)]
    pub fn call(
        &self,
        host: &mut dyn HostApi,
        req: HostRequest,
        on_start_interactive: &mut dyn FnMut(u64),
    ) -> Result<HostResponse, PluginError> {
        self.call_serving(host, req, on_start_interactive, false)
    }

    /// [`Self::call`] for a step of an interactive command: `host` drops what
    /// the step does not carry out, so such a request is refused.
    #[allow(clippy::result_large_err)]
    pub fn call_step(
        &self,
        host: &mut dyn HostApi,
        req: HostRequest,
    ) -> Result<HostResponse, PluginError> {
        self.call_serving(host, req, &mut |_| {}, true)
    }

    /// Take the connection for a call; an error if this thread has it.
    #[allow(clippy::result_large_err)]
    fn hold(&self) -> Result<CallGuard<'_>, PluginError> {
        if self.held_here() {
            return Err(PluginError::Runner(
                "the host is still answering a request of this plugin; try again after it".into(),
            ));
        }
        let lock = self.call_lock.lock().unwrap_or_else(|e| e.into_inner());
        Ok(CallGuard::new(lock, &self.call_holder))
    }

    fn held_here(&self) -> bool {
        *self.call_holder.lock().unwrap_or_else(|e| e.into_inner())
            == Some(std::thread::current().id())
    }

    /// The next request that had to wait ([`ends_a_command`]), once the plugin
    /// can be called again.
    pub fn next_owed(&self) -> Option<HostRequest> {
        if self.dispatch_running() || self.held_here() {
            return None;
        }
        self.owed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front()
    }

    #[allow(clippy::result_large_err)]
    fn call_serving(
        &self,
        host: &mut dyn HostApi,
        req: HostRequest,
        on_start_interactive: &mut dyn FnMut(u64),
        in_step: bool,
    ) -> Result<HostResponse, PluginError> {
        if ends_a_command(&req) && (self.dispatch_running() || self.held_here()) {
            self.owed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(req);
            crate::process::note_background_work();
            return Err(PluginError::Runner(
                "the plugin is told that its command ended once it can be called".into(),
            ));
        }
        if self.dispatch_running() {
            // Its frames belong to `poll_dispatch`; waiting here would take
            // them (and the serving thread may be this one).
            return Err(PluginError::Runner(
                "a command of this plugin is still running; try again when it ends".into(),
            ));
        }
        let _call_guard = self.hold()?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let kind = request_kind(&req);
        let timeout = request_timeout(kind);
        let mut deadline = Instant::now() + timeout;
        // Nested plugin traffic (including keep-alive heartbeats) renews the
        // per-call deadline — that keeps debugger-paused plugins responsive,
        // but it also lets a plugin renew the deadline forever. The absolute
        // budget below caps a single call's wall time regardless of renewal.
        let hard_deadline = call_hard_budget(timeout);

        // A coalesced grip move (API v11) may have been answered between
        // polls; its response waits in `deferred_responses`. Consume ours
        // there first so no frame is ever lost or misattributed.
        {
            let mut deferred_responses = self
                .deferred_responses
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(position) = deferred_responses.iter().position(|(rid, _)| *rid == id) {
                let (_, payload) = deferred_responses.remove(position).unwrap();
                return Ok(payload);
            }
        }

        self.answer_parked(host, on_start_interactive, in_step)?;

        {
            let mut writer = self.shared.writer.lock().unwrap_or_else(|e| e.into_inner());
            let stream = writer.as_mut().ok_or_else(|| {
                PluginError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotConnected,
                    "V4 connection is shut down",
                ))
            })?;
            send(stream, &HostToPluginV4::Request { id, payload: req })?;
        }

        let incoming = self.incoming.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if self.preparing() {
                deadline = deadline.max(Instant::now() + timeout);
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let hard_remaining =
                hard_deadline.and_then(|end| end.checked_duration_since(Instant::now()));
            if hard_remaining.map(|r| r.is_zero()).unwrap_or(false) {
                // Always logged: the process may still run after the
                // connection is marked dead, and this is the only record.
                eprintln!(
                    "[plugin] V4 absolute call budget exhausted: request={kind} \
                     (nested traffic kept renewing the per-call deadline; marking the \
                     connection dead and terminating the runner)"
                );
                self.shared.alive.store(false, Ordering::SeqCst);
                self.terminate_runner();
                return Err(PluginError::CallTimeout {
                    request: kind,
                    duration: timeout,
                });
            }
            if remaining.is_zero() {
                // Always logged: the process may still run after the
                // connection is marked dead, and this is the only record.
                eprintln!(
                    "[plugin] V4 call deadline expired: request={kind} timeout={timeout:?} \
                     (marking the connection dead and terminating the runner)"
                );
                self.shared.alive.store(false, Ordering::SeqCst);
                self.terminate_runner();
                return Err(PluginError::CallTimeout {
                    request: kind,
                    duration: timeout,
                });
            }
            match incoming.recv_timeout(remaining) {
                Ok(HostIncoming::Response { id: rid, payload }) if rid == id => return Ok(payload),
                Ok(HostIncoming::Response { id: rid, payload }) => {
                    if self
                        .grip_moves_in_flight
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .contains(&rid)
                    {
                        // The answer to an outstanding coalesced move: park it
                        // for the poll instead of failing this call.
                        park_bounded(
                            &self.deferred_responses,
                            MAX_DEFERRED_RESPONSES,
                            "response",
                            (rid, payload),
                        );
                        continue;
                    }
                    return Err(PluginError::UnexpectedResponse(Box::new(payload)));
                }
                Ok(HostIncoming::Request {
                    id: rid,
                    tab_id,
                    payload,
                }) => {
                    // Refresh the call deadline whenever the plugin actively
                    // communicates (including periodic keep-alive heartbeats
                    // while paused in an interactive debugger).
                    deadline = Instant::now() + timeout;
                    if let Some(error) = refusal(in_step, tab_id, &payload, host.tab_id()) {
                        // Deferring here causes a cycle: the runner waits for this
                        // nested response before answering Dispatch, while this call
                        // holds call_lock and blocks drain_requests from servicing
                        // the deferred queue. Wrong-tab execution is forbidden, so
                        // refuse the nested request and let the runner proceed.
                        self.refuse(rid, error)?;
                    } else {
                        self.respond_to_plugin_request(host, rid, payload, on_start_interactive)?;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) if self.preparing() => {}
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    eprintln!(
                        "[plugin] V4 call recv timed out: request={kind} timeout={timeout:?} \
                         (marking the connection dead and terminating the runner)"
                    );
                    self.shared.alive.store(false, Ordering::SeqCst);
                    self.terminate_runner();
                    return Err(PluginError::CallTimeout {
                        request: kind,
                        duration: timeout,
                    });
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    eprintln!(
                        "[plugin] V4 reader thread disconnected: request={kind} \
                         (marking the connection dead)"
                    );
                    self.shared.alive.store(false, Ordering::SeqCst);
                    return Err(PluginError::Runner("V4 reader thread disconnected".into()));
                }
            }
        }
    }

    /// Answer the requests `drain_requests` parked for another tab before
    /// the host waits on this connection (#4511): the runner may block on one
    /// before it reads the new request, and nothing serves the parked queue
    /// while the host waits. Each is answered as a nested request is.
    #[allow(clippy::result_large_err)]
    fn answer_parked(
        &self,
        host: &mut dyn HostApi,
        on_start_interactive: &mut dyn FnMut(u64),
        in_step: bool,
    ) -> Result<(), PluginError> {
        let parked: Vec<_> = self
            .deferred
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain(..)
            .collect();
        for (rid, tab_id, payload) in parked {
            if let Some(error) = refusal(in_step, tab_id, &payload, host.tab_id()) {
                self.refuse(rid, error)?;
            } else {
                self.respond_to_plugin_request(host, rid, payload, on_start_interactive)?;
            }
        }
        Ok(())
    }

    /// Answer the parked requests for a drawing that is no longer open. No
    /// tab will ever serve them, and the plugin thread behind each one waits.
    #[allow(clippy::result_large_err)]
    pub fn refuse_closed_tabs(&self, is_open: &dyn Fn(u64) -> bool) -> Result<(), PluginError> {
        let orphaned = {
            let mut deferred = self.deferred.lock().unwrap_or_else(|e| e.into_inner());
            let (waiting, orphaned): (VecDeque<_>, VecDeque<_>) = std::mem::take(&mut *deferred)
                .into_iter()
                .partition(|(_, tab_id, _)| tab_id.is_none_or(is_open));
            *deferred = waiting;
            orphaned
        };
        for (rid, tab_id, _) in orphaned {
            let tab_id = tab_id.expect("only a request with a tab id is orphaned");
            let message = format!("the drawing of tab {tab_id} is closed");
            self.refuse(rid, PluginResponse::Error(message))?;
        }
        Ok(())
    }

    /// Answer a request that is not served now with an error, so the runner
    /// goes on instead of waiting.
    #[allow(clippy::result_large_err)]
    fn refuse(&self, rid: u64, response: PluginResponse) -> Result<(), PluginError> {
        let mut writer = self.shared.writer.lock().unwrap_or_else(|e| e.into_inner());
        let stream = writer.as_mut().ok_or_else(|| {
            PluginError::Io(std::io::Error::new(
                std::io::ErrorKind::NotConnected,
                "V4 connection is shut down",
            ))
        })?;
        send(
            stream,
            &HostToPluginV4::Response {
                id: rid,
                payload: response,
            },
        )?;
        Ok(())
    }

    /// Whether a dispatch runs without the host waiting for it.
    pub fn dispatch_running(&self) -> bool {
        self.detached
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_some()
    }

    /// Send a `Dispatch` without waiting for its answer (#3650): the host
    /// keeps drawing, `waker` is called whenever the plugin sends something
    /// (a request, the answer, a notification) or the connection ends, and
    /// [`Self::poll_dispatch`] then serves the requests and collects the
    /// answer. The deadlines are those of a waiting dispatch. Returns the
    /// request id. One such dispatch per connection at a time.
    #[allow(clippy::result_large_err)]
    pub fn begin_dispatch(&self, cmd: &str, waker: DispatchWaker) -> Result<u64, PluginError> {
        let req = HostRequest::Dispatch {
            cmd: cmd.to_string(),
        };
        self.begin_detached(req, waker, false)
    }

    /// Send `req` as [`Self::begin_dispatch`] sends a command. The plugin only
    /// reads the drawing until it answers: every other request is refused, for
    /// the user goes on working and asked for no change.
    #[allow(clippy::result_large_err)]
    pub fn begin_question(
        &self,
        req: HostRequest,
        waker: DispatchWaker,
    ) -> Result<u64, PluginError> {
        self.begin_detached(req, waker, true)
    }

    #[allow(clippy::result_large_err)]
    fn begin_detached(
        &self,
        req: HostRequest,
        waker: DispatchWaker,
        reads_only: bool,
    ) -> Result<u64, PluginError> {
        if !self.is_alive() {
            return Err(PluginError::Runner("V4 connection is dead".into()));
        }
        let _call_guard = self.hold()?;
        let mut detached = self.detached.lock().unwrap_or_else(|e| e.into_inner());
        if detached.is_some() {
            return Err(PluginError::Runner(
                "a command of this plugin is still running".into(),
            ));
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let kind = request_kind(&req);
        let timeout = request_timeout(kind);
        // Woken from the first frame on, even one that races this send.
        *self.shared.waker.lock().unwrap_or_else(|e| e.into_inner()) = Some(waker);
        let sent = {
            let mut writer = self.shared.writer.lock().unwrap_or_else(|e| e.into_inner());
            match writer.as_mut() {
                Some(stream) => send(stream, &HostToPluginV4::Request { id, payload: req })
                    .map_err(PluginError::from),
                None => Err(PluginError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotConnected,
                    "V4 connection is shut down",
                ))),
            }
        };
        if let Err(e) = sent {
            *self.shared.waker.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return Err(e);
        }
        *detached = Some(Detached {
            id,
            kind,
            timeout,
            deadline: Instant::now() + timeout,
            hard_deadline: call_hard_budget(timeout),
            reads_only,
        });
        drop(detached);
        // A request that came before the waker was set woke nobody, and its
        // sender may wait for the answer before it reads this one (#6140).
        self.shared.wake();
        Ok(id)
    }

    /// End the dispatch running without the host waiting: no more wakes.
    fn end_detached(&self) {
        *self.detached.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *self.shared.waker.lock().unwrap_or_else(|e| e.into_inner()) = None;
        // The periodic drain may have skipped this runner while the detached
        // dispatch owned the queue. Give any remaining work its next turn.
        crate::process::note_background_work();
    }

    /// Serve what the plugin sent for the dispatch started with
    /// [`Self::begin_dispatch`], without waiting for more: nested requests
    /// are answered with `host` (the same way a waiting dispatch answers
    /// them), and its answer, once there, is returned and ends it. `Ok(None)`:
    /// still running. A plugin silent past the dispatch deadline is handled
    /// as a waiting dispatch would handle it (connection dead, runner
    /// killed), so the host calls this now and then even without a wake.
    #[allow(clippy::result_large_err)]
    pub fn poll_dispatch(
        &self,
        host: &mut dyn HostApi,
        on_start_interactive: &mut dyn FnMut(u64),
    ) -> Result<Option<HostResponse>, PluginError> {
        let _call_guard = self.hold()?;
        let Some(mut state) = *self.detached.lock().unwrap_or_else(|e| e.into_inner()) else {
            return Err(PluginError::Runner(
                "no command of this plugin is running".into(),
            ));
        };
        // Its answer may have been parked by a grip poll.
        {
            let mut deferred_responses = self
                .deferred_responses
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(position) = deferred_responses
                .iter()
                .position(|(rid, _)| *rid == state.id)
            {
                let (_, payload) = deferred_responses.remove(position).unwrap();
                drop(deferred_responses);
                self.end_detached();
                return Ok(Some(payload));
            }
        }
        if let Err(e) = self.answer_parked(host, on_start_interactive, false) {
            self.end_detached();
            return Err(e);
        }
        let incoming = self.incoming.lock().unwrap_or_else(|e| e.into_inner());
        let mut served = 0usize;
        let turn = Instant::now();
        loop {
            if served >= MAX_REQUESTS_PER_DRAIN || (served > 0 && turn.elapsed() >= REQUEST_TURN) {
                // The rest at the next message: this one draws a frame first.
                self.shared.wake();
                break;
            }
            // What is there, and after a served request what follows within
            // the linger.
            let next = if served == 0 {
                incoming.try_recv().map_err(|e| match e {
                    mpsc::TryRecvError::Empty => mpsc::RecvTimeoutError::Timeout,
                    mpsc::TryRecvError::Disconnected => mpsc::RecvTimeoutError::Disconnected,
                })
            } else {
                incoming
                    .recv_timeout(REQUEST_LINGER.min(REQUEST_TURN.saturating_sub(turn.elapsed())))
            };
            match next {
                Ok(HostIncoming::Response { id, payload }) if id == state.id => {
                    drop(incoming);
                    self.end_detached();
                    return Ok(Some(payload));
                }
                Ok(HostIncoming::Response { id, payload }) => {
                    // Not ours (a grip move answered meanwhile): park it.
                    park_bounded(
                        &self.deferred_responses,
                        MAX_DEFERRED_RESPONSES,
                        "response",
                        (id, payload),
                    );
                }
                Ok(HostIncoming::Request {
                    id: rid,
                    tab_id,
                    payload,
                }) => {
                    served += 1;
                    state.deadline = Instant::now() + state.timeout;
                    let current_tab_id = host.tab_id();
                    if state.reads_only && !a_question_reads(&payload) {
                        let error = PluginResponse::Error(
                            "a question of the host only reads the drawing; send this \
                             request again after its answer"
                                .to_string(),
                        );
                        if let Err(e) = self.refuse(rid, error) {
                            drop(incoming);
                            self.end_detached();
                            return Err(e);
                        }
                    } else if serves_inline(tab_id, &payload, current_tab_id) {
                        if let Err(e) =
                            self.respond_to_plugin_request(host, rid, payload, on_start_interactive)
                        {
                            drop(incoming);
                            self.end_detached();
                            return Err(e);
                        }
                    } else {
                        // As a waiting dispatch does: refuse it, the runner
                        // goes on.
                        let requested_tab =
                            tab_id.expect("an unserviceable foreign-tab request has a tab id");
                        let response = foreign_tab_error(requested_tab, current_tab_id);
                        let mut writer =
                            self.shared.writer.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(stream) = writer.as_mut() {
                            let _ = send(
                                stream,
                                &HostToPluginV4::Response {
                                    id: rid,
                                    payload: response,
                                },
                            );
                        }
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => break,
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    eprintln!(
                        "[plugin] V4 reader thread disconnected: request={} \
                         (marking the connection dead)",
                        state.kind
                    );
                    self.shared.alive.store(false, Ordering::SeqCst);
                    drop(incoming);
                    self.end_detached();
                    return Err(PluginError::Runner("V4 reader thread disconnected".into()));
                }
            }
        }
        drop(incoming);
        let now = Instant::now();
        if self.preparing() {
            state.deadline = state.deadline.max(now + state.timeout);
        }
        let hard = state.hard_deadline.is_some_and(|end| now >= end);
        if hard || now >= state.deadline || !self.is_alive() {
            // Always logged: the process may still run after the connection
            // is marked dead, and this is the only record.
            eprintln!(
                "[plugin] V4 {} without an answer past its deadline: request={} timeout={:?} \
                 (marking the connection dead and terminating the runner)",
                if hard {
                    "dispatch budget exhausted"
                } else {
                    "dispatch"
                },
                state.kind,
                state.timeout
            );
            self.shared.alive.store(false, Ordering::SeqCst);
            self.terminate_runner();
            self.end_detached();
            return Err(PluginError::CallTimeout {
                request: state.kind,
                duration: state.timeout,
            });
        }
        if let Some(running) = self
            .detached
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            running.deadline = state.deadline;
        }
        Ok(None)
    }

    /// Drain any plugin→host requests that have arrived since the last call and
    /// apply them using `host`. This lets long-lived plugin sessions (e.g. a
    /// Python REPL) mutate the host document while the host is not otherwise in
    /// a plugin call. A plugin that waits for each answer has nothing queued
    /// right after one, so the drain lingers for its next request.
    #[allow(clippy::result_large_err)]
    pub fn drain_requests(
        &self,
        host: &mut dyn HostApi,
        on_start_interactive: &mut dyn FnMut(u64),
    ) -> Result<(), PluginError> {
        if self.dispatch_running() {
            // `poll_dispatch` serves the requests until the command ends.
            return Ok(());
        }
        let _call_guard = match self.call_lock.try_lock() {
            Ok(lock) => CallGuard::new(lock, &self.call_holder),
            Err(TryLockError::Poisoned(error)) => {
                CallGuard::new(error.into_inner(), &self.call_holder)
            }
            Err(TryLockError::WouldBlock) => {
                crate::process::note_background_work();
                return Ok(());
            }
        };
        let current_tab_id = host.tab_id();
        let mut ready = VecDeque::new();
        {
            let mut deferred = self.deferred.lock().unwrap_or_else(|e| e.into_inner());
            let mut waiting = VecDeque::new();
            while let Some((id, tab_id, payload)) = deferred.pop_front() {
                if serves_on_tab(tab_id, &payload, current_tab_id) {
                    ready.push_back((id, payload));
                } else {
                    waiting.push_back((id, tab_id, payload));
                }
            }
            *deferred = waiting;
        }
        while let Some((id, payload)) = ready.pop_front() {
            self.respond_to_plugin_request(host, id, payload, on_start_interactive)?;
        }

        let incoming = self.incoming.lock().unwrap_or_else(|e| e.into_inner());
        let mut served = 0usize;
        let mut answered = false;
        let turn = Instant::now();
        loop {
            if served >= MAX_REQUESTS_PER_DRAIN {
                // Leave the rest for the next tick instead of letting one
                // flood turn a single host frame into unbounded work.
                crate::process::note_background_work();
                return Ok(());
            }
            let next = match incoming.try_recv() {
                Err(mpsc::TryRecvError::Empty) if answered => incoming
                    .recv_timeout(REQUEST_LINGER.min(REQUEST_TURN.saturating_sub(turn.elapsed()))),
                Err(mpsc::TryRecvError::Empty) => return Ok(()),
                Err(mpsc::TryRecvError::Disconnected) => Err(mpsc::RecvTimeoutError::Disconnected),
                Ok(message) => Ok(message),
            };
            match next {
                Ok(HostIncoming::Request {
                    id,
                    tab_id,
                    payload,
                }) => {
                    served += 1;
                    if serves_on_tab(tab_id, &payload, current_tab_id) {
                        self.respond_to_plugin_request(host, id, payload, on_start_interactive)?;
                        answered = true;
                    } else {
                        park_bounded(
                            &self.deferred,
                            MAX_DEFERRED_REQUESTS,
                            "deferred foreign-tab request",
                            (id, tab_id, payload),
                        );
                        // The requested tab may already have had its turn in
                        // this pass. Let it see the parked request next time.
                        crate::process::note_background_work();
                    }
                }
                Ok(HostIncoming::Response { id, payload }) => {
                    // The answer to an outstanding coalesced grip move waits
                    // for its poll (API v11); anything else without a matching
                    // active call should not happen — drop it to avoid
                    // blocking the queue.
                    if self
                        .grip_moves_in_flight
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .contains(&id)
                    {
                        park_bounded(
                            &self.deferred_responses,
                            MAX_DEFERRED_RESPONSES,
                            "response",
                            (id, payload),
                        );
                    }
                    continue;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => return Ok(()),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.shared.alive.store(false, Ordering::SeqCst);
                    return Err(PluginError::Runner("V4 reader thread disconnected".into()));
                }
            }
        }
    }

    /// Issue a custom-grip drag event WITHOUT waiting for the response (API
    /// v11/v12; move, begin, settle and cancel alike). The app parks move
    /// points and sends at most one move while another is unanswered, so a
    /// slow plugin can never build a laggy queue — and the delivery can
    /// never block the app loop; [`Self::poll_grip`] collects answers
    /// (serving any nested plugin requests on the way) at pump ticks, with
    /// the watchdog ([`Self::abandon`]) for plugins that never answer.
    #[allow(clippy::result_large_err)]
    pub fn send_grip_event(
        &self,
        tab_index: usize,
        event: crate::host::CustomGripEvent,
    ) -> Result<u64, PluginError> {
        if !self.is_alive() {
            return Err(PluginError::Runner("V4 connection is dead".into()));
        }
        let _call_guard = self.hold()?;
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        {
            let mut writer = self.shared.writer.lock().unwrap_or_else(|e| e.into_inner());
            let stream = writer.as_mut().ok_or_else(|| {
                PluginError::Io(std::io::Error::new(
                    std::io::ErrorKind::NotConnected,
                    "V4 connection is shut down",
                ))
            })?;
            send(
                stream,
                &HostToPluginV4::Request {
                    id,
                    payload: HostRequest::CustomGripEvent { tab_index, event },
                },
            )?;
        }
        self.grip_moves_in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(id);
        Ok(id)
    }

    /// Tear an untrusted plugin's connection down (API v12 watchdog): a
    /// grip-event delivery that outlives its deadline must be abandoned —
    /// the UI loop recovers, the drag ends as a cancel, an error line names
    /// the plugin. The runner reaps the dead connection; no further frames
    /// are read or written.
    pub fn abandon(&self, reason: &str) {
        self.shared.alive.store(false, Ordering::SeqCst);
        // Dropping the writer half stops NEW frames; `alive=false` marks the
        // connection semantically dead for every is-alive gate (dispatch,
        // grip routing, reaping). The runner is reaped with the process; the
        // reason travels via the host's error queue — the plugin process is
        // not trusted to log anything.
        match self.shared.writer.try_lock() {
            Ok(mut writer) => {
                *writer = None;
            }
            Err(TryLockError::Poisoned(error)) => {
                *error.into_inner() = None;
            }
            Err(TryLockError::WouldBlock) => {
                // A write is wedged inside `send` holding the writer lock —
                // exactly the stall this watchdog exists for. The runner's
                // tree dies now; its socket peer closes and unblocks that
                // write, and a detached janitor clears the writer half so no
                // state lingers.
                self.terminate_runner();
                let shared = Arc::clone(&self.shared);
                std::thread::spawn(move || {
                    if let Ok(mut writer) = shared.writer.lock() {
                        *writer = None;
                    }
                });
            }
        }
        let _ = reason;
    }

    /// Poll for the next outstanding custom-grip answer, serving any nested
    /// plugin requests with `host` on the way (request-in-request over the
    /// same multiplexed link). Nested COMMAND frames are REFUSED in this
    /// context: a grip-event delivery must never inline-serve
    /// `run_command`/`execute_command` — their execution needs the host
    /// message loop the blocked delivery cannot pump (the UI-freeze wedge,
    /// v11.1); the plugin gets an honest `Err` and proceeds data-plane or
    /// replays commands at its own boundary. `Ok(None)` means "not answered
    /// yet"; the poll never marks the connection dead and never blocks the
    /// app for longer than `wait`.
    #[allow(clippy::result_large_err)]
    pub fn poll_grip(
        &self,
        host: &mut dyn HostApi,
        wait: Duration,
    ) -> Result<Option<(u64, HostResponse)>, PluginError> {
        let _call_guard = self.hold()?;
        let deadline = Instant::now() + wait;
        // Deferred first: the answer may have arrived during a drain tick.
        {
            let in_flight: Vec<u64> = self
                .grip_moves_in_flight
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .iter()
                .copied()
                .collect();
            let mut deferred_responses = self
                .deferred_responses
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(position) = deferred_responses
                .iter()
                .position(|(rid, _)| in_flight.contains(rid))
            {
                let Some((id, payload)) = deferred_responses.remove(position) else {
                    unreachable!("position came from the same queue");
                };
                return Ok(Some((id, payload)));
            }
        }
        let incoming = self.incoming.lock().unwrap_or_else(|e| e.into_inner());
        // A zero `wait` still takes what has already arrived (a poll from
        // the UI thread must not block it); a run of frames that keeps
        // coming is cut off once the wait is spent.
        let mut served = 0usize;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() && served >= 64 {
                return Ok(None);
            }
            served += 1;
            match incoming.recv_timeout(remaining) {
                Ok(HostIncoming::Response { id: rid, payload }) => {
                    let mine = self
                        .grip_moves_in_flight
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(&rid);
                    if mine {
                        return Ok(Some((rid, payload)));
                    }
                    // Not ours (a late frame for a future call): park it.
                    park_bounded(
                        &self.deferred_responses,
                        MAX_DEFERRED_RESPONSES,
                        "response",
                        (rid, payload),
                    );
                }
                Ok(HostIncoming::Request {
                    id: rid,
                    tab_id,
                    payload,
                }) => {
                    if tab_id.is_none_or(|request_tab| request_tab == host.tab_id()) {
                        self.respond_to_plugin_request_in_context(
                            host,
                            rid,
                            payload,
                            &mut |_| {},
                            true,
                        )?;
                    } else {
                        // Same bounded park as the drain path (review
                        // finding 7): a foreign-tab request flood during a
                        // grip poll cannot grow the deferred queue forever.
                        park_bounded(
                            &self.deferred,
                            MAX_DEFERRED_REQUESTS,
                            "deferred foreign-tab request",
                            (rid, tab_id, payload),
                        );
                        crate::process::note_background_work();
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => return Ok(None),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    self.shared.alive.store(false, Ordering::SeqCst);
                    return Err(PluginError::Runner("V4 reader thread disconnected".into()));
                }
            }
        }
    }

    /// Whether a custom-grip delivery is still unanswered (used by the app to
    /// keep the settle waiting for the last preview to land, and by the
    /// watchdog to know what to abandon).
    pub fn has_grip_move_in_flight(&self) -> bool {
        !self
            .grip_moves_in_flight
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_empty()
    }

    fn respond_to_plugin_request(
        &self,
        host: &mut dyn HostApi,
        id: u64,
        payload: PreparedRequest,
        on_start_interactive: &mut dyn FnMut(u64),
    ) -> Result<(), PluginError> {
        // Standard context: nested commands are allowed (the caller's own
        // serve loop runs on a thread whose message loop keeps pumping —
        // the dispatch path, drain ticks, and normal calls).
        self.respond_to_plugin_request_in_context(host, id, payload, on_start_interactive, false)
    }

    /// Serve one nested plugin request, optionally in a GRIP-EVENT context
    /// (API v12): command frames are refused there — their nested execution
    /// needs the iced message loop, which a UI-thread grip delivery cannot
    /// pump (the v11.1 UI-freeze wedge). The plugin gets an honest `Err`,
    /// so its settle can proceed data-plane or report the boundary.
    fn respond_to_plugin_request_in_context(
        &self,
        host: &mut dyn HostApi,
        id: u64,
        payload: PreparedRequest,
        on_start_interactive: &mut dyn FnMut(u64),
        grip_event: bool,
    ) -> Result<(), PluginError> {
        let plugin_id = self
            .plugin_id
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let response = handle_plugin_request(
            host,
            &plugin_id,
            *payload.request,
            on_start_interactive,
            !grip_event,
        );
        let mut writer = self.shared.writer.lock().unwrap_or_else(|e| e.into_inner());
        let stream = writer.as_mut().ok_or_else(|| {
            PluginError::Io(std::io::Error::new(
                std::io::ErrorKind::NotConnected,
                "V4 connection is shut down",
            ))
        })?;
        send(
            stream,
            &HostToPluginV4::Response {
                id,
                payload: response,
            },
        )?;
        Ok(())
    }

    /// Send an `ExecuteCode` request and block until the plugin returns the
    /// result. The active document tab index is included so the REPL session is
    /// tied to the tab that issued it.
    #[allow(clippy::result_large_err)]
    pub fn execute_code(
        &self,
        host: &mut dyn HostApi,
        command_id: u64,
        source: CommandSource,
        code: &str,
    ) -> Result<ExecutionResult, PluginError> {
        let req = HostRequest::ExecuteCode {
            command_id,
            source,
            code: code.to_string(),
            tab_index: host.tab_index(),
        };
        match self.call(host, req, &mut |_| {})? {
            HostResponse::CodeExecutionResult(result) => Ok(result),
            other => Err(PluginError::UnexpectedResponse(Box::new(other))),
        }
    }

    /// Shut down the V4 connection. The writer half is dropped, which causes
    /// the reader thread to exit, then the thread handle is joined. If a
    /// wedged write holds the writer lock, the runner's tree is killed first:
    /// its socket peer closes, unblocking the write, and a janitor clears the
    /// writer half — shutdown never blocks on a stuck plugin.
    pub fn shutdown(&self) {
        match self.shared.writer.try_lock() {
            Ok(mut writer) => {
                // Ask the runner to shut down gracefully so the plugin has a chance
                // to clean up spawned child processes (e.g. the Python REPL). The
                // runner will send an Ack, then observe EOF on the next loop
                // iteration and exit.
                if let Some(stream) = writer.as_mut() {
                    let id = self.next_id.fetch_add(1, Ordering::Relaxed);
                    let _ = send(
                        stream,
                        &HostToPluginV4::Request {
                            id,
                            payload: HostRequest::Shutdown,
                        },
                    );
                }
                let _ = writer.take();
            }
            Err(TryLockError::Poisoned(error)) => {
                let _ = error.into_inner().take();
            }
            Err(TryLockError::WouldBlock) => {
                self.terminate_runner();
                let shared = Arc::clone(&self.shared);
                std::thread::spawn(move || {
                    if let Ok(mut writer) = shared.writer.lock() {
                        let _ = writer.take();
                    }
                });
            }
        }
        // Dropping the writer closes the socket. The reader thread will then
        // exit and clear `alive`. Joining can deadlock if a plugin child
        // inherited the socket handle, so we only poll briefly. The host process
        // will kill the runner afterwards, so a long wait only delays shutdown
        // without improving cleanup.
        let deadline = Instant::now() + Duration::from_millis(100);
        while self.shared.alive.load(Ordering::SeqCst) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(10));
        }
        // A reader thread that is slow to notice must not leave a stopped
        // plugin listed as running.
        self.shared.alive.store(false, Ordering::SeqCst);
        let _ = self
            .reader_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread;

    use crate::host::{CommandSource, DocumentReader, ExecutionResult, ReaderEntity};
    use crate::ipc::protocol::{HostResponse, PluginRequest, PluginResponse};
    use crate::ipc::transport::recv;
    use crate::ipc::v4::protocol::{HostToPluginV4, PluginToHostV4};
    use document::{Document, Handle};
    use interprocess::local_socket::{
        traits::{Listener, Stream as StreamTrait},
        GenericNamespaced, ListenerOptions, ToNsName,
    };

    fn unique_socket_name() -> String {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        format!("ocs_plugin_v4_proc_test_{}_{}", std::process::id(), n)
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

    struct EmptyReader;
    impl DocumentReader for EmptyReader {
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

    struct DummyHost {
        tab_id: u64,
        push_info_messages: StdMutex<Vec<String>>,
        transactions: StdMutex<Vec<(String, Vec<document::EntityType>)>>,
    }
    impl DummyHost {
        fn new() -> Self {
            Self::with_tab_id(0)
        }
        fn with_tab_id(tab_id: u64) -> Self {
            Self {
                tab_id,
                push_info_messages: StdMutex::new(Vec::new()),
                transactions: StdMutex::new(Vec::new()),
            }
        }
        fn take_push_info(&self) -> Vec<String> {
            std::mem::take(&mut *self.push_info_messages.lock().unwrap())
        }
        fn take_transactions(&self) -> Vec<(String, Vec<document::EntityType>)> {
            std::mem::take(&mut *self.transactions.lock().unwrap())
        }
    }
    impl HostApi for DummyHost {
        fn tab_index(&self) -> usize {
            0
        }
        fn tab_id(&self) -> u64 {
            self.tab_id
        }
        fn document(&self) -> &Document {
            panic!("not used")
        }
        fn document_mut(&mut self) -> &mut Document {
            panic!("not used")
        }
        fn document_reader(&self) -> Box<dyn DocumentReader + '_> {
            Box::new(EmptyReader)
        }
        fn add_entity(&mut self, _entity: document::EntityType) -> Handle {
            panic!("not used")
        }
        fn bump_geometry(&mut self) {}
        fn read_record(
            &self,
            _handle: Handle,
            _app_name: &str,
        ) -> Option<&document::xdata::ExtendedDataRecord> {
            None
        }
        fn write_record(
            &mut self,
            _handle: Handle,
            _record: document::xdata::ExtendedDataRecord,
        ) -> bool {
            false
        }
        fn remove_record(&mut self, _handle: Handle, _app_name: &str) -> bool {
            false
        }
        fn push_undo(&mut self, _label: &str) {}
        fn update_entities_transaction(
            &mut self,
            label: &str,
            entities: Vec<document::EntityType>,
        ) -> Result<(), String> {
            self.transactions
                .lock()
                .unwrap()
                .push((label.to_owned(), entities));
            Ok(())
        }
        fn set_dirty(&mut self) {}
        fn push_info(&mut self, msg: &str) {
            self.push_info_messages
                .lock()
                .unwrap()
                .push(msg.to_string());
        }
        fn push_output(&mut self, _msg: &str) {}
        fn push_error(&mut self, _msg: &str) {}
        fn start_interactive(&mut self, _command: Box<dyn crate::host::InteractiveCommand>) {}
        fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn std::any::Any + Send + Sync)> {
            None
        }
        fn plugin_state_any_mut(
            &mut self,
            _plugin_id: &str,
        ) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
            None
        }
        fn ensure_plugin_state_any(
            &mut self,
            _plugin_id: &'static str,
            _init: &mut dyn FnMut() -> Box<dyn std::any::Any + Send + Sync>,
        ) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
            None
        }
    }

    use std::sync::Mutex as StdMutex;

    use crate::test_lock::ENV_LOCK;

    fn set_test_env() {
        std::env::set_var("OCS_PLUGIN_CALL_TIMEOUT_SECS", "2");
        std::env::set_var("OCS_PLUGIN_TEST_FLOOR_SECS", "0");
    }

    fn restore_test_env() {
        std::env::remove_var("OCS_PLUGIN_CALL_TIMEOUT_SECS");
        std::env::remove_var("OCS_PLUGIN_TEST_FLOOR_SECS");
    }

    #[test]
    fn execute_code_timeout_floor_is_at_least_60s_and_env_override() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let prev_call_timeout = std::env::var("OCS_PLUGIN_CALL_TIMEOUT_SECS").ok();
        let prev_test_floor = std::env::var("OCS_PLUGIN_TEST_FLOOR_SECS").ok();
        let prev_execute_timeout = std::env::var("OCS_PLUGIN_EXECUTE_TIMEOUT_SECS").ok();
        // Remove the test floor bypass and the call-timeout override so the
        // ExecuteCode-specific floor (60 s) is actually exercised.
        std::env::remove_var("OCS_PLUGIN_CALL_TIMEOUT_SECS");
        std::env::remove_var("OCS_PLUGIN_TEST_FLOOR_SECS");
        std::env::remove_var("OCS_PLUGIN_EXECUTE_TIMEOUT_SECS");
        assert!(
            request_timeout("ExecuteCode") >= Duration::from_secs(60),
            "ExecuteCode floor should be at least 60 s"
        );

        std::env::set_var("OCS_PLUGIN_EXECUTE_TIMEOUT_SECS", "120");
        assert_eq!(
            request_timeout("ExecuteCode"),
            Duration::from_secs(120),
            "env override should be respected"
        );

        match prev_call_timeout {
            Some(v) => std::env::set_var("OCS_PLUGIN_CALL_TIMEOUT_SECS", v),
            None => std::env::remove_var("OCS_PLUGIN_CALL_TIMEOUT_SECS"),
        }
        match prev_test_floor {
            Some(v) => std::env::set_var("OCS_PLUGIN_TEST_FLOOR_SECS", v),
            None => std::env::remove_var("OCS_PLUGIN_TEST_FLOOR_SECS"),
        }
        match prev_execute_timeout {
            Some(v) => std::env::set_var("OCS_PLUGIN_EXECUTE_TIMEOUT_SECS", v),
            None => std::env::remove_var("OCS_PLUGIN_EXECUTE_TIMEOUT_SECS"),
        }
    }

    const SLOW: &str = "takes longer to make ready than a call waits";
    const PANICS: &str = "panics while it is made ready";

    /// Stands in for the host's preparer, which every connection of this test
    /// process shares: only the two messages above mean anything to it.
    fn prepare(request: &PluginRequest) -> Option<Box<dyn std::any::Any + Send>> {
        match request {
            PluginRequest::PushInfo(text) if text == SLOW => {
                thread::sleep(Duration::from_secs(3));
                Some(Box::new(()))
            }
            PluginRequest::PushInfo(text) if text == PANICS => panic!("{PANICS}"),
            _ => None,
        }
    }

    /// The host waits on a command while a request of that command is made
    /// ready on the reader thread: that is not a silent plugin, and a preparer
    /// that panics costs the plugin neither its request nor its connection.
    #[test]
    fn a_request_made_ready_for_long_or_in_vain_is_still_served() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        crate::process::set_request_preparer(prepare);
        let (host_stream, mut runner_stream) = connect_pair();
        let conn = V4Connection::new(host_stream, Arc::new(|_, _| {}), None).unwrap();
        let runner = thread::spawn(move || {
            let HostToPluginV4::Request { id, .. } =
                recv::<HostToPluginV4>(&mut runner_stream).unwrap()
            else {
                panic!("expected the command")
            };
            for (request, text) in [(1, SLOW), (2, PANICS)] {
                let payload = PluginRequest::PushInfo(text.to_string());
                let message = PluginToHostV4::Request {
                    id: request,
                    tab_id: None,
                    payload,
                };
                send(&mut runner_stream, &message).unwrap();
                let answer = recv::<HostToPluginV4>(&mut runner_stream).unwrap();
                assert!(matches!(answer, HostToPluginV4::Response { id, .. } if id == request));
            }
            let payload = HostResponse::Bool(true);
            send(&mut runner_stream, &PluginToHostV4::Response { id, payload }).unwrap();
        });
        let mut host = DummyHost::new();
        let command = HostRequest::Dispatch {
            cmd: "PHOTO".to_string(),
        };
        let answer = conn.call(&mut host, command, &mut |_| {}).unwrap();
        assert!(matches!(answer, HostResponse::Bool(true)));
        assert_eq!(host.take_push_info(), [SLOW, PANICS]);
        runner.join().unwrap();
        restore_test_env();
    }

    #[test]
    fn v4_connection_request_response() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();

        let runner = thread::spawn(move || {
            // Read the host's V4 request and respond.
            let req = recv::<HostToPluginV4>(&mut runner_stream).unwrap();
            match req {
                HostToPluginV4::Request {
                    id,
                    payload: HostRequest::Dispatch { cmd },
                } => {
                    assert_eq!(cmd, "HELLO");
                    send(
                        &mut runner_stream,
                        &PluginToHostV4::Response {
                            id,
                            payload: HostResponse::Bool(true),
                        },
                    )
                    .unwrap();
                }
                other => panic!("unexpected: {other:?}"),
            }
        });

        let mut host = DummyHost::new();
        let resp = conn
            .call(
                &mut host,
                HostRequest::Dispatch {
                    cmd: "HELLO".to_string(),
                },
                &mut |_| {},
            )
            .unwrap();
        assert!(matches!(resp, HostResponse::Bool(true)));
        runner.join().unwrap();
        restore_test_env();
    }

    #[test]
    fn v4_connection_handles_nested_plugin_request() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();

        let runner = thread::spawn(move || {
            let req = recv::<HostToPluginV4>(&mut runner_stream).unwrap();
            match req {
                HostToPluginV4::Request {
                    id,
                    payload: HostRequest::Dispatch { .. },
                } => {
                    // Send a nested plugin request.
                    send(
                        &mut runner_stream,
                        &PluginToHostV4::Request {
                            id: 99,
                            tab_id: None,
                            payload: PluginRequest::PushInfo("nested".to_string()),
                        },
                    )
                    .unwrap();
                    // Read the response to the nested request.
                    let resp = recv::<HostToPluginV4>(&mut runner_stream).unwrap();
                    match resp {
                        HostToPluginV4::Response {
                            id: 99,
                            payload: PluginResponse::Ok,
                        } => {}
                        other => panic!("unexpected nested response: {other:?}"),
                    }
                    // Now respond to the original dispatch.
                    send(
                        &mut runner_stream,
                        &PluginToHostV4::Response {
                            id,
                            payload: HostResponse::Bool(true),
                        },
                    )
                    .unwrap();
                }
                other => panic!("unexpected: {other:?}"),
            }
        });

        let mut host = DummyHost::new();
        let resp = conn
            .call(
                &mut host,
                HostRequest::Dispatch {
                    cmd: "NESTED".to_string(),
                },
                &mut |_| {},
            )
            .unwrap();
        assert!(matches!(resp, HostResponse::Bool(true)));
        let infos = host.take_push_info();
        assert_eq!(
            infos,
            vec!["nested".to_string()],
            "push_info should be delivered to host"
        );
        runner.join().unwrap();
        restore_test_env();
    }

    /// Wait until `poll` gives an answer, as the host does on each wake.
    fn poll_until(
        conn: &V4Connection,
        host: &mut DummyHost,
        wakes: &mpsc::Receiver<()>,
    ) -> Result<HostResponse, PluginError> {
        loop {
            if let Some(answer) = conn.poll_dispatch(host, &mut |_| {})? {
                return Ok(answer);
            }
            let _ = wakes.recv_timeout(Duration::from_millis(200));
        }
    }

    fn waker() -> (DispatchWaker, mpsc::Receiver<()>) {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let waker: DispatchWaker = Arc::new(move || {
            let _ = tx.lock().unwrap_or_else(|e| e.into_inner()).send(());
        });
        (waker, rx)
    }

    /// A plugin that works on a notification may wait for a request of its own
    /// when a dispatch starts. It sends nothing more until that is answered.
    #[test]
    fn a_request_that_came_before_the_dispatch_wakes_the_host() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        let runner = thread::spawn(move || {
            let payload = PluginRequest::PushInfo("from a notification".to_string());
            let asked = PluginToHostV4::Request { id: 7, tab_id: None, payload };
            send(&mut runner_stream, &asked).unwrap();
            let mut dispatched = None;
            let mut answered = false;
            while !answered || dispatched.is_none() {
                match recv::<HostToPluginV4>(&mut runner_stream).unwrap() {
                    HostToPluginV4::Response { id: 7, .. } => answered = true,
                    HostToPluginV4::Request { id, .. } => dispatched = Some(id),
                    other => panic!("unexpected: {other:?}"),
                }
            }
            let done = PluginToHostV4::Response {
                id: dispatched.unwrap(),
                payload: HostResponse::Bool(true),
            };
            send(&mut runner_stream, &done).unwrap();
        });
        // The request is in the host's queue, and nothing served it yet.
        thread::sleep(Duration::from_millis(200));
        let (waker, wakes) = waker();
        conn.begin_dispatch("NEXT", waker).unwrap();
        let mut host = DummyHost::new();
        // The drain leaves it to `poll_dispatch`, which runs on a wake.
        conn.drain_requests(&mut host, &mut |_| {}).unwrap();
        assert!(host.take_push_info().is_empty());
        let woken = wakes.recv_timeout(Duration::from_millis(300)).is_ok();
        poll_until(&conn, &mut host, &wakes).unwrap();
        runner.join().unwrap();
        restore_test_env();
        assert!(woken, "the waiting request woke nobody");
    }

    #[test]
    fn a_dispatch_runs_without_waiting_and_its_requests_are_served_on_poll() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        let (go_tx, go_rx) = mpsc::channel::<()>();

        let runner = thread::spawn(move || {
            let (id, cmd) = match recv::<HostToPluginV4>(&mut runner_stream).unwrap() {
                HostToPluginV4::Request {
                    id,
                    payload: HostRequest::Dispatch { cmd },
                } => (id, cmd),
                other => panic!("unexpected: {other:?}"),
            };
            assert_eq!(cmd, "LONG");
            // The host is not waiting: hold the answer until the test says so.
            go_rx.recv().unwrap();
            send(
                &mut runner_stream,
                &PluginToHostV4::Request {
                    id: 7,
                    tab_id: None,
                    payload: PluginRequest::PushInfo("working".to_string()),
                },
            )
            .unwrap();
            match recv::<HostToPluginV4>(&mut runner_stream).unwrap() {
                HostToPluginV4::Response {
                    id: 7,
                    payload: PluginResponse::Ok,
                } => {}
                other => panic!("unexpected nested response: {other:?}"),
            }
            send(
                &mut runner_stream,
                &PluginToHostV4::Response {
                    id,
                    payload: HostResponse::Bool(true),
                },
            )
            .unwrap();
        });

        let (waker, wakes) = waker();
        conn.begin_dispatch("LONG", waker).unwrap();
        assert!(conn.dispatch_running());
        let mut host = DummyHost::new();
        // Nothing arrived yet: the poll returns at once.
        assert!(conn
            .poll_dispatch(&mut host, &mut |_| {})
            .unwrap()
            .is_none());
        // Another call is refused while it runs instead of taking its frames.
        assert!(conn
            .call(
                &mut host,
                HostRequest::Dispatch { cmd: "X".into() },
                &mut |_| {}
            )
            .is_err());
        go_tx.send(()).unwrap();
        let answer = poll_until(&conn, &mut host, &wakes).unwrap();
        assert!(matches!(answer, HostResponse::Bool(true)));
        assert_eq!(host.take_push_info(), vec!["working".to_string()]);
        assert!(!conn.dispatch_running(), "the answer ends it");
        assert!(conn.poll_dispatch(&mut host, &mut |_| {}).is_err());
        runner.join().unwrap();
        restore_test_env();
    }

    /// What the host answers to each of `asked`, which the plugin sends while
    /// the host waits for nothing: during a question, or during a dispatch.
    fn answers_while_detached(question: bool, asked: Vec<PluginRequest>) -> Vec<PluginResponse> {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        let runner = thread::spawn(move || {
            let HostToPluginV4::Request { id, .. } =
                recv::<HostToPluginV4>(&mut runner_stream).unwrap()
            else {
                panic!("expected the call");
            };
            let mut answers = Vec::new();
            for (n, payload) in asked.into_iter().enumerate() {
                let request = PluginToHostV4::Request {
                    id: 100 + n as u64,
                    tab_id: Some(4),
                    payload,
                };
                send(&mut runner_stream, &request).unwrap();
                match recv::<HostToPluginV4>(&mut runner_stream).unwrap() {
                    HostToPluginV4::Response { payload, .. } => answers.push(payload),
                    other => panic!("unexpected: {other:?}"),
                }
            }
            let done = PluginToHostV4::Response {
                id,
                payload: HostResponse::ToolResult(Ok("[]".into())),
            };
            send(&mut runner_stream, &done).unwrap();
            answers
        });
        let (waker, wakes) = waker();
        if question {
            let ask = HostRequest::SheetSetups {
                tab_index: 0,
                request: "{}".into(),
            };
            conn.begin_question(ask, waker).unwrap();
        } else {
            conn.begin_dispatch("LONG", waker).unwrap();
        }
        assert!(conn.dispatch_running());
        let mut host = DummyHost::with_tab_id(4);
        let answer = poll_until(&conn, &mut host, &wakes).unwrap();
        assert!(matches!(answer, HostResponse::ToolResult(Ok(text)) if text == "[]"));
        assert!(!conn.dispatch_running(), "the answer ends it");
        let answers = runner.join().unwrap();
        restore_test_env();
        answers
    }

    #[test]
    fn a_question_reads_the_drawing_and_does_not_wait() {
        let answers = answers_while_detached(
            true,
            vec![
                PluginRequest::GetSystemVariable {
                    name: "LTSCALE".into(),
                },
                PluginRequest::PushInfo("note".into()),
                PluginRequest::GetTabId,
            ],
        );
        assert!(
            !answers
                .iter()
                .any(|answer| matches!(answer, PluginResponse::Error(_))),
            "{answers:?}"
        );
    }

    /// Requests that change the drawing or the program.
    fn changes() -> Vec<PluginRequest> {
        vec![
            PluginRequest::BeginUndoGroup { label: "x".into() },
            PluginRequest::EndUndoGroup,
            PluginRequest::PushUndo { label: "x".into() },
            PluginRequest::SetDirty,
            PluginRequest::BumpGeometry,
        ]
    }

    #[test]
    fn a_question_changes_nothing() {
        let mut asked = changes();
        // The test host panics when these reach it.
        asked.extend([
            PluginRequest::AddEntity(document::EntityType::Point(document::entities::Point::new())),
            PluginRequest::RemoveEntity {
                handle: Handle::new(0x2A),
            },
            PluginRequest::TableOperation {
                operation: crate::host::TableOperation::LayoutCreate { name: "A".into() },
            },
            PluginRequest::RunCommand {
                request: crate::host::CommandRequest::Run { line: "U".into() },
            },
        ]);
        for (n, answer) in answers_while_detached(true, asked).iter().enumerate() {
            assert!(
                matches!(answer, PluginResponse::Error(text) if text.contains("only reads")),
                "request {n}: {answer:?}"
            );
        }
    }

    #[test]
    fn a_dispatch_still_carries_out_everything() {
        for (n, answer) in answers_while_detached(false, changes()).iter().enumerate() {
            assert!(
                matches!(answer, PluginResponse::Ok),
                "request {n}: {answer:?}"
            );
        }
    }

    #[test]
    fn a_drain_serves_requests_that_each_wait_for_the_last_answer() {
        const REQUESTS: u64 = 40;
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        let runner = thread::spawn(move || {
            for id in 0..REQUESTS {
                send(
                    &mut runner_stream,
                    &PluginToHostV4::Request {
                        id,
                        tab_id: None,
                        payload: PluginRequest::PushInfo(id.to_string()),
                    },
                )
                .unwrap();
                match recv::<HostToPluginV4>(&mut runner_stream).unwrap() {
                    HostToPluginV4::Response {
                        id: answered,
                        payload: PluginResponse::Ok,
                    } if answered == id => {}
                    other => panic!("unexpected answer: {other:?}"),
                }
            }
            runner_stream
        });

        let mut host = DummyHost::new();
        let mut served = Vec::new();
        let mut turns = 0u64;
        let stop = Instant::now() + Duration::from_secs(20);
        while (served.len() as u64) < REQUESTS {
            assert!(Instant::now() < stop, "served {served:?}");
            conn.drain_requests(&mut host, &mut |_| {}).unwrap();
            let messages = host.take_push_info();
            if messages.is_empty() {
                thread::sleep(Duration::from_millis(1));
            } else {
                turns += 1;
                served.extend(messages);
            }
        }
        let _runner_stream = runner.join().unwrap();
        let expected: Vec<String> = (0..REQUESTS).map(|id| id.to_string()).collect();
        assert_eq!(served, expected);
        assert!(
            turns <= REQUESTS / 4,
            "{turns} turns for {REQUESTS} requests"
        );
        restore_test_env();
    }

    #[test]
    fn a_silent_dispatch_past_its_deadline_ends_like_a_waiting_one() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        std::env::set_var("OCS_PLUGIN_CALL_TIMEOUT_SECS", "1");
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        let runner = thread::spawn(move || {
            // Read the dispatch and never answer.
            let _ = recv::<HostToPluginV4>(&mut runner_stream);
            thread::sleep(Duration::from_millis(1600));
        });
        let (waker, _wakes) = waker();
        conn.begin_dispatch("HANG", waker).unwrap();
        let mut host = DummyHost::new();
        assert!(conn
            .poll_dispatch(&mut host, &mut |_| {})
            .unwrap()
            .is_none());
        thread::sleep(Duration::from_millis(1200));
        assert!(matches!(
            conn.poll_dispatch(&mut host, &mut |_| {}),
            Err(PluginError::CallTimeout { .. })
        ));
        assert!(!conn.is_alive() && !conn.dispatch_running());
        runner.join().unwrap();
        restore_test_env();
    }

    #[test]
    fn v4_connection_rejects_foreign_tab_nested_request_during_call() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        // The old deferral deadlocks until this bounded call timeout fails the
        // test; the fixed path answers the nested request immediately.
        std::env::set_var("OCS_PLUGIN_CALL_TIMEOUT_SECS", "1");
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        let (done_tx, done_rx) = mpsc::channel::<()>();

        let runner = thread::spawn(move || {
            let req = recv::<HostToPluginV4>(&mut runner_stream).unwrap();
            match req {
                HostToPluginV4::Request {
                    id,
                    payload: HostRequest::Dispatch { .. },
                } => {
                    send(
                        &mut runner_stream,
                        &PluginToHostV4::Request {
                            id: 99,
                            tab_id: Some(1),
                            payload: PluginRequest::PushInfo("wrong tab".to_string()),
                        },
                    )
                    .unwrap();
                    // The runner cannot answer Dispatch until its nested call
                    // completes, reproducing the active-call dependency cycle.
                    let resp = recv::<HostToPluginV4>(&mut runner_stream).unwrap();
                    match resp {
                        HostToPluginV4::Response {
                            id: 99,
                            payload: PluginResponse::Error(message),
                        } => {
                            assert!(
                                message.contains("tab 1"),
                                "missing requested tab: {message}"
                            );
                            assert!(
                                message.contains("while the host dispatches to tab 2"),
                                "missing current tab: {message}"
                            );
                            assert!(
                                message.contains("cannot be served inline"),
                                "missing inline-dispatch refusal: {message}"
                            );
                        }
                        other => panic!("unexpected nested response: {other:?}"),
                    }
                    send(
                        &mut runner_stream,
                        &PluginToHostV4::Response {
                            id,
                            payload: HostResponse::Bool(true),
                        },
                    )
                    .unwrap();
                    // Keep the socket open while the host checks liveness.
                    let _ = done_rx.recv_timeout(Duration::from_secs(10));
                }
                other => panic!("unexpected: {other:?}"),
            }
        });

        let mut host = DummyHost::with_tab_id(2);
        let resp = conn
            .call(
                &mut host,
                HostRequest::Dispatch {
                    cmd: "FOREIGN_TAB_NESTED".to_string(),
                },
                &mut |_| {},
            )
            .expect("foreign-tab refusal should unblock Dispatch");
        assert!(matches!(resp, HostResponse::Bool(true)));
        assert!(
            host.take_push_info().is_empty(),
            "foreign-tab PushInfo must not execute on the current tab"
        );
        assert!(
            conn.is_alive(),
            "the refusal must keep the connection alive"
        );
        assert!(
            conn.deferred
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .is_empty(),
            "the refused request must not be retained in the deferred queue"
        );
        done_tx.send(()).unwrap();
        runner.join().unwrap();
        restore_test_env();
    }

    #[test]
    fn a_request_for_a_closed_drawing_is_answered() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        for (id, tab) in [(1, 7), (2, 3)] {
            send(
                &mut runner_stream,
                &PluginToHostV4::Request {
                    id,
                    tab_id: Some(tab),
                    payload: PluginRequest::PushInfo(format!("for tab {tab}")),
                },
            )
            .unwrap();
        }
        let mut in_front = DummyHost::with_tab_id(2);
        let until = std::time::Instant::now() + Duration::from_secs(5);
        while conn.deferred.lock().unwrap().len() < 2 && std::time::Instant::now() < until {
            conn.drain_requests(&mut in_front, &mut |_| {}).unwrap();
        }
        conn.refuse_closed_tabs(&|tab| tab == 2 || tab == 3).unwrap();
        match recv::<HostToPluginV4>(&mut runner_stream).unwrap() {
            HostToPluginV4::Response {
                id: 1,
                payload: PluginResponse::Error(message),
            } => assert!(message.contains("tab 7 is closed"), "{message}"),
            other => panic!("unexpected: {other:?}"),
        }
        let mut behind = DummyHost::with_tab_id(3);
        conn.drain_requests(&mut behind, &mut |_| {}).unwrap();
        assert_eq!(behind.take_push_info(), ["for tab 3"]);
        restore_test_env();
    }

    #[test]
    fn v4_connection_routes_entity_transaction_over_nested_ipc() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        let mut point = document::entities::Point::new();
        point.common.handle = Handle::new(42);
        point.location.x = 7.0;
        let expected = document::EntityType::Point(point);
        let sent = expected.clone();

        let runner = thread::spawn(move || {
            let req = recv::<HostToPluginV4>(&mut runner_stream).unwrap();
            let HostToPluginV4::Request {
                id,
                payload: HostRequest::Dispatch { .. },
            } = req
            else {
                panic!("unexpected host request: {req:?}");
            };
            send(
                &mut runner_stream,
                &PluginToHostV4::Request {
                    id: 99,
                    tab_id: Some(0),
                    payload: PluginRequest::UpdateEntitiesTransaction {
                        label: "Move point".into(),
                        entities: vec![sent],
                    },
                },
            )
            .unwrap();
            assert!(matches!(
                recv::<HostToPluginV4>(&mut runner_stream).unwrap(),
                HostToPluginV4::Response {
                    id: 99,
                    payload: PluginResponse::EntityTransactionResult(Ok(()))
                }
            ));
            send(
                &mut runner_stream,
                &PluginToHostV4::Response {
                    id,
                    payload: HostResponse::Bool(true),
                },
            )
            .unwrap();
        });

        let mut host = DummyHost::new();
        assert!(matches!(
            conn.call(
                &mut host,
                HostRequest::Dispatch { cmd: "MOVE".into() },
                &mut |_| {}
            )
            .unwrap(),
            HostResponse::Bool(true)
        ));
        assert_eq!(
            host.take_transactions(),
            vec![("Move point".into(), vec![expected])]
        );
        runner.join().unwrap();
        restore_test_env();
    }

    /// Waits for what another thread is about to do; a fixed sleep is too
    /// short on a busy machine. The caller's own check reports a miss.
    fn wait_until(done: impl Fn() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !done() && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[test]
    fn v4_connection_notification_invokes_handler() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        use crate::host::LogLevel;

        let (host_stream, mut runner_stream) = connect_pair();
        let received = Arc::new(Mutex::new(Vec::new()));
        let received2 = Arc::clone(&received);
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(move |cmd_id, notif| {
                received2.lock().unwrap().push((cmd_id, notif));
            });
        let conn = V4Connection::new(host_stream, handler, None).unwrap();

        let runner = thread::spawn(move || {
            send(
                &mut runner_stream,
                &PluginToHostV4::Notification(NotificationEnvelope {
                    command_id: Some(42),
                    payload: PluginNotification::Log {
                        level: LogLevel::Info,
                        text: "hello".to_string(),
                    },
                }),
            )
            .unwrap();
        });

        wait_until(|| !received.lock().unwrap().is_empty());
        let got = received.lock().unwrap().clone();
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, Some(42));
        runner.join().unwrap();
        drop(conn);
        restore_test_env();
    }

    #[test]
    fn v4_connection_handler_panic_is_isolated() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        use crate::host::LogLevel;

        let (host_stream, mut runner_stream) = connect_pair();
        let received = Arc::new(Mutex::new(Vec::new()));
        let received2 = Arc::clone(&received);
        let panic_next = AtomicBool::new(true);
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(move |cmd_id, notif| {
                if panic_next.swap(false, Ordering::SeqCst) {
                    panic!("deliberate handler panic");
                }
                received2.lock().unwrap().push((cmd_id, notif));
            });
        let conn = V4Connection::new(host_stream, handler, None).unwrap();

        let runner = thread::spawn(move || {
            for i in 0..2 {
                send(
                    &mut runner_stream,
                    &PluginToHostV4::Notification(NotificationEnvelope {
                        command_id: Some(i),
                        payload: PluginNotification::Log {
                            level: LogLevel::Info,
                            text: "hi".to_string(),
                        },
                    }),
                )
                .unwrap();
            }
        });

        wait_until(|| !received.lock().unwrap().is_empty());
        let got = received.lock().unwrap().clone();
        assert_eq!(
            got.len(),
            1,
            "second notification should survive handler panic"
        );
        assert_eq!(got[0].0, Some(1));
        runner.join().unwrap();
        drop(conn);
        restore_test_env();
    }

    #[test]
    fn v4_connection_notification_rate_limiter_drops_excess() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        std::env::set_var("OCS_PLUGIN_NOTIFY_RATE_LIMIT", "2");
        use crate::host::LogLevel;

        let (host_stream, mut runner_stream) = connect_pair();
        let received = Arc::new(Mutex::new(0u32));
        let received2 = Arc::clone(&received);
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(move |_, _| {
                *received2.lock().unwrap() += 1;
            });
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        let (checked_tx, checked_rx) = mpsc::channel::<()>();

        let runner = thread::spawn(move || {
            for _ in 0..10 {
                send(
                    &mut runner_stream,
                    &PluginToHostV4::Notification(NotificationEnvelope {
                        command_id: None,
                        payload: PluginNotification::Log {
                            level: LogLevel::Info,
                            text: "flood".to_string(),
                        },
                    }),
                )
                .unwrap();
            }
            // Keep the stream open until the host has checked the reader
            // thread survived the flood; a fixed sleep raced on slow runners.
            let _ = checked_rx.recv_timeout(Duration::from_secs(30));
        });

        std::thread::sleep(Duration::from_millis(200));
        let count = *received.lock().unwrap();
        assert!(
            count <= 3,
            "rate limiter should drop most notifications, got {count}"
        );
        assert!(
            conn.is_alive(),
            "connection should survive rate-limited flood"
        );
        checked_tx.send(()).unwrap();
        runner.join().unwrap();
        drop(conn);
        std::env::remove_var("OCS_PLUGIN_NOTIFY_RATE_LIMIT");
        restore_test_env();
    }

    #[test]
    fn execute_code_returns_delayed_result_with_tab_index() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();

        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();

        let runner = thread::spawn(move || {
            let req = recv::<HostToPluginV4>(&mut runner_stream).unwrap();
            match req {
                HostToPluginV4::Request {
                    id,
                    payload:
                        HostRequest::ExecuteCode {
                            command_id,
                            source,
                            code,
                            tab_index,
                        },
                } => {
                    assert_eq!(command_id, 1);
                    assert_eq!(source, CommandSource::Editor);
                    assert_eq!(code, "1+1");
                    assert_eq!(
                        tab_index, 0,
                        "ExecuteCode should be tied to the host's tab index"
                    );
                    thread::sleep(Duration::from_millis(100));
                    send(
                        &mut runner_stream,
                        &PluginToHostV4::Response {
                            id,
                            payload: HostResponse::CodeExecutionResult(ExecutionResult {
                                success: true,
                                output: Some("42".to_string()),
                                error: None,
                                error_type: None,
                                traceback: None,
                                line_number: None,
                                column_number: None,
                                duration_ms: 100.0,
                            }),
                        },
                    )
                    .unwrap();
                }
                other => panic!("unexpected: {other:?}"),
            }
        });

        let mut host = DummyHost::new();
        let result = conn
            .execute_code(&mut host, 1, CommandSource::Editor, "1+1")
            .expect("execute_code should succeed");
        assert!(result.success);
        assert_eq!(result.output, Some("42".to_string()));
        runner.join().unwrap();
        restore_test_env();
    }

    /// Records the calls of a fake host so assertions can check the ORDER
    /// of a settle's nested writes.
    #[derive(Default)]
    struct RecordingHost {
        calls: StdMutex<Vec<&'static str>>,
    }
    impl HostApi for RecordingHost {
        fn tab_index(&self) -> usize {
            0
        }
        fn document(&self) -> &Document {
            panic!("not used")
        }
        fn document_mut(&mut self) -> &mut Document {
            panic!("not used")
        }
        fn document_reader(&self) -> Box<dyn DocumentReader + '_> {
            Box::new(EmptyReader)
        }
        fn add_entity(&mut self, _entity: document::EntityType) -> Handle {
            self.calls.lock().unwrap().push("add_entity");
            Handle::from(1u64)
        }
        fn bump_geometry(&mut self) {}
        fn read_record(
            &self,
            _handle: Handle,
            _app_name: &str,
        ) -> Option<&document::xdata::ExtendedDataRecord> {
            None
        }
        fn write_record(
            &mut self,
            _handle: Handle,
            _record: document::xdata::ExtendedDataRecord,
        ) -> bool {
            false
        }
        fn remove_record(&mut self, _handle: Handle, _app_name: &str) -> bool {
            false
        }
        fn push_undo(&mut self, _label: &str) {
            self.calls.lock().unwrap().push("push_undo");
        }
        fn set_dirty(&mut self) {}
        fn push_info(&mut self, _msg: &str) {}
        fn push_output(&mut self, _msg: &str) {}
        fn push_error(&mut self, _msg: &str) {}
        fn start_interactive(&mut self, _command: Box<dyn crate::host::InteractiveCommand>) {}
        fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn std::any::Any + Send + Sync)> {
            None
        }
        fn plugin_state_any_mut(
            &mut self,
            _plugin_id: &str,
        ) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
            None
        }
        fn ensure_plugin_state_any(
            &mut self,
            _plugin_id: &'static str,
            _init: &mut dyn FnMut() -> Box<dyn std::any::Any + Send + Sync>,
        ) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
            None
        }
    }

    #[test]
    fn custom_grip_settle_writes_through_nested_requests() {
        // The out-of-process runner path (API v11/v12): the settle event is
        // issued WITHOUT waiting (the v11.1 hardening — the UI loop never
        // blocks); the plugin's write requests are served INLINE by the
        // bounded poll on UI ticks (request-in-request over the multiplexed
        // link), and the settle's answer concludes the exchange in order.
        let (runner_end, host_end) = connect_pair();
        let runner = thread::spawn(move || {
            let mut stream = runner_end;
            let frame = recv::<HostToPluginV4>(&mut stream).expect("settle frame");
            let HostToPluginV4::Request {
                id,
                payload: HostRequest::CustomGripEvent { tab_index, event },
            } = frame
            else {
                panic!("expected a CustomGripEvent request, got {frame:?}")
            };
            assert_eq!(tab_index, 0);
            assert_eq!(event.phase, crate::host::CustomGripPhase::Settle);
            // The plugin opens its one undo scope, then writes — exactly the
            // consumer's settle shape — and each nested request is answered
            // by the waiting host before the settle resolves.
            for nested in [
                PluginRequest::PushUndo {
                    label: "CVI: PI radius".to_string(),
                },
                PluginRequest::AddEntity(document::EntityType::Line(
                    document::entities::Line::from_points(
                        document::types::Vector3::new(0.0, 0.0, 0.0),
                        document::types::Vector3::new(3.0, 0.0, 0.0),
                    ),
                )),
            ] {
                send(
                    &mut stream,
                    &PluginToHostV4::Request {
                        id: 5000 + id,
                        tab_id: Some(0),
                        payload: nested,
                    },
                )
                .expect("nested send");
                match recv::<HostToPluginV4>(&mut stream).expect("nested answer") {
                    HostToPluginV4::Response { .. } => {}
                    other => panic!("nested request answered inline, got {other:?}"),
                }
            }
            // A nested COMMAND frame is refused in this context (the v11.1
            // wedge): the plugin gets the honest Error, not a hang.
            send(
                &mut stream,
                &PluginToHostV4::Request {
                    id: 6000 + id,
                    tab_id: Some(0),
                    payload: PluginRequest::ExecuteCommand("PLUGIN_REPLAY".to_string()),
                },
            )
            .expect("nested command send");
            match recv::<HostToPluginV4>(&mut stream).expect("command answer") {
                HostToPluginV4::Response {
                    id: _,
                    payload: PluginResponse::Error(message),
                } => {
                    assert!(
                        message.contains("refused during a custom-grip drag"),
                        "the refusal must name the constraint, got: {message}"
                    );
                }
                other => panic!("nested command must refuse, got {other:?}"),
            }
            send(
                &mut stream,
                &PluginToHostV4::Response {
                    id,
                    payload: HostResponse::CustomGrip(crate::host::CustomGripResponse {
                        preview: Vec::new(),
                        live_entities: Vec::new(),
                        descriptor: None,
                        descriptor_tolerance: None,
                    }),
                },
            )
            .expect("settle answer");
        });
        let conn = V4Connection::new(host_end, Arc::new(|_, _| {}), None).expect("connection");
        conn.attach_plugin_id("test.grip-points");
        let mut host = RecordingHost::default();
        let settle_id = conn
            .send_grip_event(
                0,
                crate::host::CustomGripEvent {
                    grip_id: 42,
                    phase: crate::host::CustomGripPhase::Settle,
                    point: [1.0, 2.0, 3.0],
                    anchor: None,
                },
            )
            .expect("the settle is issued without waiting");
        // Bounded polls until the settle lands — the UI-shape loop.
        let landed = loop {
            match conn.poll_grip(&mut host, Duration::from_millis(200)) {
                Ok(Some((id, response))) => break (id, response),
                Ok(None) => continue,
                Err(error) => panic!("poll failed: {error}"),
            }
        };
        assert_eq!(landed.0, settle_id);
        runner.join().expect("runner thread finished");
        match landed.1 {
            HostResponse::CustomGrip(resp) => {
                assert!(resp.preview.is_empty());
                assert!(resp.live_entities.is_empty());
            }
            other => panic!("unexpected settle answer: {other:?}"),
        }
        let calls = host.calls.lock().unwrap().clone();
        assert_eq!(
            calls,
            vec!["push_undo", "add_entity"],
            "the settle's nested writes are served inline in call order; nested \
             commands are refused, not executed"
        );
    }

    #[test]
    fn custom_grip_abandon_never_freezes_the_host() {
        // The v11.1 watchdog shape: a plugin that never answers its settle
        // costs the host nothing — the polls are bounded, the delivery is
        // abandoned, the connection is torn down (is_alive false), and a
        // follow-up call fails fast instead of hanging.
        let (runner_end, host_end) = connect_pair();
        // The runner receives the settle and answers NOTHING: it just holds
        // the stream (a wedged or hostile plugin).
        let runner = thread::spawn(move || {
            let mut stream = runner_end;
            let frame = recv::<HostToPluginV4>(&mut stream).expect("settle frame");
            let HostToPluginV4::Request { id, .. } = frame else {
                panic!("unexpected frame: {frame:?}")
            };
            // Block with the id held: keep the stream open, never respond.
            std::thread::sleep(Duration::from_secs(1));
            let _ = id;
        });
        let conn = V4Connection::new(host_end, Arc::new(|_, _| {}), None).expect("connection");
        conn.attach_plugin_id("test.grip-points");
        let mut host = RecordingHost::default();
        let start = Instant::now();
        conn.send_grip_event(
            0,
            crate::host::CustomGripEvent {
                grip_id: 1,
                phase: crate::host::CustomGripPhase::Settle,
                point: [0.0; 3],
                anchor: None,
            },
        )
        .expect("issued without waiting");
        // A few bounded polls: each returns None quickly, never a block.
        for _ in 0..3 {
            let poll_start = Instant::now();
            let landed = conn
                .poll_grip(&mut host, Duration::from_millis(50))
                .expect("poll never errors on silence");
            assert!(landed.is_none());
            // Well under the runner's one-second hold: a slow CI machine
            // may overshoot 50 ms, a blocking poll would not return at all.
            assert!(
                poll_start.elapsed() < Duration::from_millis(900),
                "the bounded poll stays bounded"
            );
        }
        // The watchdog: abandon the delivery and tear the connection down.
        conn.abandon("settle deadline exceeded");
        assert!(!conn.is_alive(), "the connection is torn down");
        // Follow-up deliveries fail fast (no writer, no hang).
        let failed = conn.send_grip_event(
            0,
            crate::host::CustomGripEvent {
                grip_id: 1,
                phase: crate::host::CustomGripPhase::Cancel,
                point: [0.0; 3],
                anchor: None,
            },
        );
        assert!(failed.is_err());
        assert!(
            start.elapsed() < Duration::from_secs(5),
            "the whole exchange stays cheap — the wall-clock timeout never runs"
        );
        runner.join().expect("runner thread finished");
    }

    #[test]
    fn plugin_requests_refresh_call_deadline_during_debug_pause() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        std::env::set_var("OCS_PLUGIN_CALL_TIMEOUT_SECS", "1");

        let (runner_end, host_end) = connect_pair();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let runner = thread::spawn(move || {
            let mut stream = runner_end;
            let frame = recv::<HostToPluginV4>(&mut stream).expect("dispatch frame");
            let HostToPluginV4::Request { id, .. } = frame else {
                panic!("unexpected frame: {frame:?}")
            };
            // Simulate a plugin paused in a debugger for longer than the 1s
            // call timeout window by sending periodic keep-alive GetTabId
            // requests every 350ms (total ~1.75s > 1s).
            for req_idx in 0..5u64 {
                thread::sleep(Duration::from_millis(350));
                send(
                    &mut stream,
                    &PluginToHostV4::Request {
                        id: 9000 + req_idx,
                        tab_id: Some(0),
                        payload: PluginRequest::GetTabId,
                    },
                )
                .expect("keepalive send");
                match recv::<HostToPluginV4>(&mut stream).expect("keepalive reply") {
                    HostToPluginV4::Response {
                        payload: PluginResponse::TabId(_),
                        ..
                    } => {}
                    other => panic!("unexpected keepalive reply: {other:?}"),
                }
            }
            send(
                &mut stream,
                &PluginToHostV4::Response {
                    id,
                    payload: HostResponse::Bool(true),
                },
            )
            .expect("dispatch response");
            // Hold the stream open until the host thread has verified the
            // connection survived the debug pause.
            let _ = done_rx.recv_timeout(Duration::from_secs(10));
        });

        let conn = V4Connection::new(host_end, Arc::new(|_, _| {}), None).expect("connection");
        let mut host = RecordingHost::default();
        let resp = conn
            .call(
                &mut host,
                HostRequest::Dispatch {
                    cmd: "DEBUG_CMD".to_string(),
                },
                &mut |_| {},
            )
            .expect("periodic plugin requests should refresh deadline and prevent timeout");
        assert!(matches!(resp, HostResponse::Bool(true)));
        assert!(conn.is_alive());
        let _ = done_tx.send(());
        runner.join().expect("runner thread finished");
        std::env::remove_var("OCS_PLUGIN_CALL_TIMEOUT_SECS");
        restore_test_env();
    }

    /// API v52 (stage S09): the reference-anchored grip declaration sits at
    /// the HostApi tail, so an older plugin's vtable — a prefix of the
    /// current one — never reads past its last slot; the tail default
    /// refuses with a reason instead.
    #[test]
    fn set_plugin_grips_ref_tail_default_refuses_with_a_reason() {
        let mut host = DummyHost::new();
        let error = host
            .set_plugin_grips_ref("test.plugin", Vec::new())
            .expect_err("the tail default refuses");
        assert!(error.contains("not supported"), "{error}");
    }

    /// A notification handler's requests for drawing 1, sent while the host
    /// waits on a call with no drawing behind it, are refused, not answered
    /// as if carried out; a command-line message is still served (#5421).
    #[test]
    fn a_request_for_a_drawing_is_not_answered_without_one() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let runner = thread::spawn(move || {
            let HostToPluginV4::Request { id, .. } =
                recv::<HostToPluginV4>(&mut runner_stream).unwrap()
            else {
                panic!("expected GetPrompt")
            };
            let mut answers = Vec::new();
            for (n, payload) in [
                PluginRequest::QueryEntities { query: "{}".into() },
                PluginRequest::BeginUndoGroup { label: "x".into() },
                PluginRequest::RemoveEntities {
                    handles: vec![Handle::new(0x2A)],
                },
                PluginRequest::EndUndoGroup,
                PluginRequest::PushInfo("note".into()),
            ]
            .into_iter()
            .enumerate()
            {
                let rid = 90 + n as u64;
                send(
                    &mut runner_stream,
                    &PluginToHostV4::Request {
                        id: rid,
                        tab_id: Some(1),
                        payload,
                    },
                )
                .unwrap();
                match recv::<HostToPluginV4>(&mut runner_stream).unwrap() {
                    HostToPluginV4::Response { payload, .. } => answers.push(payload),
                    other => panic!("unexpected: {other:?}"),
                }
            }
            send(
                &mut runner_stream,
                &PluginToHostV4::Response {
                    id,
                    payload: HostResponse::Bool(true),
                },
            )
            .unwrap();
            let _ = done_rx.recv_timeout(Duration::from_secs(10));
            answers
        });
        let mut host = crate::process::NullHost::default();
        conn.call(&mut host, HostRequest::GetPrompt { command_id: 1 }, &mut |_| {})
            .unwrap();
        done_tx.send(()).unwrap();
        let answers = runner.join().unwrap();
        restore_test_env();
        let (drawing, message) = answers.split_at(4);
        assert!(
            drawing.iter().all(|a| matches!(a, PluginResponse::Error(_))),
            "a request for drawing 1 was answered as if served: {drawing:?}"
        );
        assert!(
            !matches!(message[0], PluginResponse::Error(_)),
            "{message:?}"
        );
    }

    /// What another thread of the plugin asks of drawing 1 while the host
    /// waits on a step of a command: a change the step host drops is
    /// refused, not answered as if carried out; a read is still served.
    #[test]
    fn a_change_a_step_does_not_carry_out_is_refused() {
        let _guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        set_test_env();
        let (host_stream, mut runner_stream) = connect_pair();
        let handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync> =
            Arc::new(|_, _| {});
        let conn = V4Connection::new(host_stream, handler, None).unwrap();
        let (done_tx, done_rx) = mpsc::channel::<()>();
        let runner = thread::spawn(move || {
            let HostToPluginV4::Request { id, .. } =
                recv::<HostToPluginV4>(&mut runner_stream).unwrap()
            else {
                panic!("expected InteractiveEvent")
            };
            let mut answers = Vec::new();
            for (n, payload) in [
                PluginRequest::BeginUndoGroup { label: "x".into() },
                PluginRequest::AddEntity(document::EntityType::Point(
                    document::entities::Point::new(),
                )),
                PluginRequest::RemoveEntities {
                    handles: vec![Handle::new(0x2A)],
                },
                PluginRequest::EndUndoGroup,
                PluginRequest::GetSystemVariable {
                    name: "LTSCALE".into(),
                },
                PluginRequest::PushInfo("note".into()),
            ]
            .into_iter()
            .enumerate()
            {
                send(
                    &mut runner_stream,
                    &PluginToHostV4::Request {
                        id: 90 + n as u64,
                        tab_id: Some(1),
                        payload,
                    },
                )
                .unwrap();
                match recv::<HostToPluginV4>(&mut runner_stream).unwrap() {
                    HostToPluginV4::Response { payload, .. } => answers.push(payload),
                    other => panic!("unexpected: {other:?}"),
                }
            }
            send(
                &mut runner_stream,
                &PluginToHostV4::Response {
                    id,
                    payload: HostResponse::Bool(true),
                },
            )
            .unwrap();
            let _ = done_rx.recv_timeout(Duration::from_secs(10));
            answers
        });
        let mut drawing_host = DummyHost::with_tab_id(1);
        let mut host = crate::process::StepHost {
            host: &mut drawing_host,
            null: crate::process::NullHost::default(),
        };
        conn.call_step(
            &mut host,
            HostRequest::InteractiveEvent {
                command_id: 1,
                event: crate::ipc::protocol::InteractiveEvent::Cancel,
            },
        )
        .unwrap();
        done_tx.send(()).unwrap();
        let answers = runner.join().unwrap();
        restore_test_env();
        let (changes, served) = answers.split_at(4);
        assert!(
            changes.iter().all(|a| matches!(a, PluginResponse::Error(_))),
            "a change the step dropped was answered as if carried out: {changes:?}"
        );
        assert!(
            served.iter().all(|a| !matches!(a, PluginResponse::Error(_))),
            "{served:?}"
        );
    }

    #[test]
    fn entity_bounds_is_served_during_interactive_steps_and_questions() {
        let req = PluginRequest::EntityBounds {
            entity: Box::new(document::EntityType::Text(Box::new(
                document::entities::Text::with_value("HI", document::types::Vector3::ZERO),
            ))),
        };
        assert!(a_step_carries_out(&req));
        assert!(a_question_reads(&req));
    }
}
