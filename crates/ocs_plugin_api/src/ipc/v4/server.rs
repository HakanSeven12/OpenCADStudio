//! Host-side V4 IPC reader and dispatcher helpers.

use std::any::Any;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use interprocess::local_socket::Stream;

use crate::host::PluginNotification;
use crate::ipc::protocol::PluginRequest;
use crate::ipc::transport::{recv, TransportError};
use crate::ipc::v4::protocol::PluginToHostV4;

/// Default plugin→host notification rate limit (notifications per second).
const DEFAULT_NOTIFY_RATE_LIMIT: f64 = 1000.0;

/// Minimum interval between verbose drop logs to avoid spam.
const DROP_LOG_INTERVAL: Duration = Duration::from_secs(1);

/// A frame delivered from the V4 reader thread to the host main thread.
#[allow(clippy::large_enum_variant)] // reason: public plugin interface
pub enum HostIncoming {
    Response {
        id: u64,
        payload: crate::ipc::protocol::HostResponse,
    },
    Request {
        id: u64,
        tab_id: Option<u64>,
        payload: PreparedRequest,
    },
}

/// A request with what [`set_request_preparer`](crate::process::set_request_preparer)
/// made ready for it, which lives until the request is served.
pub struct PreparedRequest {
    pub request: Box<PluginRequest>,
    _ready: Option<Box<dyn Any + Send>>,
}

impl PreparedRequest {
    /// Runs the preparer on this thread. A preparer that panics prepared
    /// nothing: the host then does that work as it serves the request.
    fn new(request: PluginRequest) -> Self {
        let ready = crate::process::request_preparer().and_then(|prepare| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| prepare(&request)))
                .unwrap_or_default()
        });
        Self {
            request: Box::new(request),
            _ready: ready,
        }
    }
}

impl std::ops::Deref for PreparedRequest {
    type Target = PluginRequest;

    fn deref(&self) -> &PluginRequest {
        &self.request
    }
}

/// Token-bucket rate limiter.
pub struct RateLimiter {
    rate: f64,
    tokens: f64,
    last: Instant,
}

impl RateLimiter {
    pub fn new(rate_per_second: f64) -> Self {
        Self {
            rate: rate_per_second.max(0.0),
            tokens: rate_per_second,
            last: Instant::now(),
        }
    }

    pub fn allow(&mut self) -> bool {
        if self.rate <= 0.0 {
            return false;
        }
        let now = Instant::now();
        let elapsed = now.duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * self.rate).min(self.rate);
        self.last = now;
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

pub fn default_notify_rate_limit() -> f64 {
    std::env::var("OCS_PLUGIN_NOTIFY_RATE_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .map(|n: f64| n.max(0.0))
        .unwrap_or(DEFAULT_NOTIFY_RATE_LIMIT)
}

/// Called by the reader thread while a dispatch runs without the host
/// waiting for it (#3650): the host then serves what arrived.
pub type DispatchWaker = Arc<dyn Fn() + Send + Sync>;

/// State shared between the host main thread and the V4 reader thread.
pub struct V4HostShared {
    pub writer: Mutex<Option<Stream>>,
    pub alive: AtomicBool,
    /// Set while a dispatch runs without the host waiting for it: woken after
    /// every frame from the plugin and when the connection ends.
    pub waker: Mutex<Option<DispatchWaker>>,
    /// Set while the reader thread makes a request ready: the plugin is not
    /// silent, so a call that waits for it does not run out of time.
    pub preparing: AtomicBool,
}

impl V4HostShared {
    pub fn new(writer: Stream) -> Self {
        Self {
            writer: Mutex::new(Some(writer)),
            alive: AtomicBool::new(true),
            waker: Mutex::new(None),
            preparing: AtomicBool::new(false),
        }
    }

    /// Mark background work and wake a waiting detached dispatch, if any.
    pub fn wake(&self) {
        crate::process::note_background_work();
        let waker = self.waker.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(waker) = waker {
            waker();
        }
    }
}

/// Run the host-side V4 reader thread until the socket closes or a fatal error
/// occurs. Responses and requests are forwarded to `incoming`; notifications
/// are dispatched immediately to `handler` subject to `rate_limiter`.
pub fn run_host_reader_thread(
    mut reader: Stream,
    shared: Arc<V4HostShared>,
    incoming: mpsc::SyncSender<HostIncoming>,
    handler: Arc<dyn Fn(Option<u64>, PluginNotification) + Send + Sync>,
    mut rate_limiter: RateLimiter,
) {
    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut last_drop_log: Option<Instant> = None;
        loop {
            match recv::<PluginToHostV4>(&mut reader) {
                Ok(PluginToHostV4::Response { id, payload }) => {
                    if incoming
                        .send(HostIncoming::Response { id, payload })
                        .is_err()
                    {
                        break;
                    }
                    shared.wake();
                }
                Ok(PluginToHostV4::Notification(envelope)) => {
                    if rate_limiter.allow() {
                        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                            (handler)(envelope.command_id, envelope.payload)
                        }));
                        shared.wake();
                    } else {
                        let now = Instant::now();
                        let should_log = last_drop_log
                            .map(|t| now.duration_since(t) >= DROP_LOG_INTERVAL)
                            .unwrap_or(true);
                        if should_log && crate::process::verbose() {
                            eprintln!(
                                "[plugin] plugin→host notification rate limit exceeded; dropping"
                            );
                            last_drop_log = Some(now);
                        }
                    }
                }
                Ok(PluginToHostV4::Request {
                    id,
                    tab_id,
                    payload,
                }) => {
                    shared.preparing.store(true, Ordering::SeqCst);
                    let payload = PreparedRequest::new(payload);
                    let sent = incoming.send(HostIncoming::Request {
                        id,
                        tab_id,
                        payload,
                    });
                    shared.preparing.store(false, Ordering::SeqCst);
                    if sent.is_err() {
                        break;
                    }
                    shared.wake();
                }
                Err(TransportError::Disconnected) => {
                    // Peer closed the connection; this is the normal shutdown
                    // path, so don't log it as an error.
                    break;
                }
                Err(e) => {
                    // Always logged: the break marks the connection dead
                    // while the runner may still run, and this line is the
                    // only record of why.
                    eprintln!("[plugin] V4 host reader error: {e}");
                    break;
                }
            }
        }
    }));
    shared.alive.store(false, Ordering::SeqCst);
    shared.wake();
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    #[test]
    fn rate_limiter_allows_burst_then_throttles() {
        let mut limiter = RateLimiter::new(10.0);
        for _ in 0..10 {
            assert!(limiter.allow());
        }
        // Immediately after the burst we should be out of tokens.
        assert!(!limiter.allow());
    }

    #[test]
    fn rate_limiter_refills_over_time() {
        let mut limiter = RateLimiter::new(100.0);
        assert!(limiter.allow());
        std::thread::sleep(Duration::from_millis(20));
        assert!(limiter.allow());
    }
}
