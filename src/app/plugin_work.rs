//! When the window serves what plugins ask outside a command.
//!
//! A turn (`PlatformMsg::DrainPluginRequests`) starts as soon as a plugin
//! sends something. The next one starts only when that turn is over and the
//! window had time of its own after it, so a plugin that never stops asking
//! leaves room for input and drawing. What arrives meanwhile, during a turn
//! or a frame, is served in the next turn. While nothing arrives nothing
//! wakes.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use iced::futures::{Stream, StreamExt};
use ocs_plugin_api::process::{
    background_work_count, take_background_work, wait_background_work, wake_background_waiters,
};

/// The window's time after a turn: a frame at least, and as long as the turn
/// took, but never longer than the tick that used to separate two turns.
fn rest_after(turn: Duration) -> Duration {
    turn.clamp(Duration::from_millis(16), Duration::from_millis(100))
}

/// How many turns ended, and how long the last one took.
static ENDED: (Mutex<(u64, Duration)>, Condvar) =
    (Mutex::new((0, Duration::ZERO)), Condvar::new());

/// The window served a turn, in `took`.
pub(super) fn turn_ended(took: Duration) {
    let (ended, changed) = &ENDED;
    let mut ended = ended.lock().unwrap_or_else(|e| e.into_inner());
    *ended = (ended.0 + 1, took);
    changed.notify_all();
}

fn turns_ended() -> u64 {
    ENDED.0.lock().unwrap_or_else(|e| e.into_inner()).0
}

/// Set when the stream is dropped, which also wakes its thread to end it.
struct Closing(Arc<AtomicBool>);

impl Drop for Closing {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
        wake_background_waiters();
        let _ended = ENDED.0.lock().unwrap_or_else(|e| e.into_inner());
        ENDED.1.notify_all();
    }
}

/// An item for every turn the window has to serve.
pub(super) fn turns() -> impl Stream<Item = ()> + Send + 'static {
    let (mut sender, turns) = iced::futures::channel::mpsc::channel(1);
    let closed = Arc::new(AtomicBool::new(false));
    let closing = Closing(Arc::clone(&closed));
    std::thread::spawn(move || {
        let mut seen = 0;
        // The first turn serves what an earlier stream took and was dropped with.
        let mut work = true;
        loop {
            if work {
                let before = turns_ended();
                // A full channel holds a turn that is still to come.
                if sender.try_send(()).is_err_and(|e| e.is_disconnected()) {
                    return;
                }
                let ended = ENDED.0.lock().unwrap_or_else(|e| e.into_inner());
                let ended = ENDED
                    .1
                    .wait_while(ended, |ended| {
                        ended.0 == before && !closed.load(Ordering::SeqCst)
                    })
                    .unwrap_or_else(|e| e.into_inner());
                let took = ended.1;
                drop(ended);
                if closed.load(Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(rest_after(took));
            }
            wait_background_work(seen, Duration::MAX);
            // Counted before both checks: what comes after them ends the next wait.
            seen = background_work_count();
            if closed.load(Ordering::SeqCst) {
                return;
            }
            work = take_background_work();
        }
    });
    turns.map(move |()| {
        let _ = &closing;
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_gets_as_long_as_a_turn_took_and_at_least_a_frame() {
        let ms = Duration::from_millis;
        assert_eq!(rest_after(ms(0)), ms(16));
        assert_eq!(rest_after(ms(40)), ms(40));
        assert_eq!(rest_after(ms(3000)), ms(100));
    }
}
