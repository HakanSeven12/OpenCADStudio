//! Writes the settings file on a thread of its own. A safe write waits until
//! the disk has the data, which can take long on a busy or slow disk, and a
//! window that waits with it stands still.

use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard};

/// One write runs at a time, so the file never goes back to older settings.
/// Settings that come in while one runs wait for it, and only the newest of
/// those are written.
pub(crate) struct BackgroundSave {
    state: Mutex<State>,
    idle: Condvar,
    write: fn(&Path, &str),
}

struct State {
    next: Option<(PathBuf, String)>,
    writing: bool,
}

impl BackgroundSave {
    pub(crate) const fn new(write: fn(&Path, &str)) -> Self {
        Self {
            state: Mutex::new(State {
                next: None,
                writing: false,
            }),
            idle: Condvar::new(),
            write,
        }
    }

    pub(crate) fn save(&'static self, path: PathBuf, contents: String) {
        let mut state = self.lock();
        state.next = Some((path, contents));
        if state.writing {
            return;
        }
        state.writing = true;
        drop(state);
        let thread = std::thread::Builder::new()
            .name("ocs-settings-save".into())
            .spawn(|| self.write_all());
        if thread.is_err() {
            self.write_all();
        }
    }

    /// Wait until everything handed to `save` is on disk.
    pub(crate) fn finish(&self) {
        let state = self.lock();
        drop(
            self.idle
                .wait_while(state, |state| state.writing)
                .unwrap_or_else(|poisoned| poisoned.into_inner()),
        );
    }

    fn write_all(&self) {
        let mut state = self.lock();
        while let Some((path, contents)) = state.next.take() {
            drop(state);
            // After a panic `finish` would wait for ever.
            let write = std::panic::AssertUnwindSafe(|| (self.write)(&path, &contents));
            let _ = std::panic::catch_unwind(write);
            state = self.lock();
        }
        state.writing = false;
        self.idle.notify_all();
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{channel, Receiver, Sender};

    /// A writer whose first write waits for the test, as on a slow disk.
    fn slow_disk() -> (&'static BackgroundSave, Sender<()>, Receiver<String>) {
        static GATE: Mutex<Option<Receiver<()>>> = Mutex::new(None);
        static WRITTEN: Mutex<Option<Sender<String>>> = Mutex::new(None);
        static SAVER: BackgroundSave = BackgroundSave::new(|_, contents| {
            if let Some(gate) = GATE.lock().unwrap().take() {
                gate.recv().unwrap();
            }
            let written = WRITTEN.lock().unwrap();
            written.as_ref().unwrap().send(contents.into()).unwrap();
        });
        let (open, gate) = channel();
        let (sender, written) = channel();
        *GATE.lock().unwrap() = Some(gate);
        *WRITTEN.lock().unwrap() = Some(sender);
        (&SAVER, open, written)
    }

    #[test]
    fn a_save_returns_before_the_disk_is_done_and_the_newest_is_written_last() {
        let (saver, open, written) = slow_disk();
        for limit in 1..=5 {
            saver.save("settings.json".into(), limit.to_string());
        }
        assert!(written.try_recv().is_err(), "the disk is still busy");

        let finish = std::thread::spawn(|| saver.finish());
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!finish.is_finished(), "the end waits for the disk");

        open.send(()).unwrap();
        finish.join().unwrap();
        let written: Vec<String> = written.try_iter().collect();
        assert_eq!(written.last().unwrap(), "5");
        assert!(written.is_sorted(), "never back to older settings: {written:?}");
    }

    #[test]
    fn a_write_that_panics_does_not_keep_the_program_open() {
        static WRITES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        static SAVER: BackgroundSave = BackgroundSave::new(|_, _| {
            WRITES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            panic!("nobody reads the error output");
        });
        for expected in 1..=2 {
            SAVER.save("settings.json".into(), String::new());
            SAVER.finish();
            assert_eq!(WRITES.load(std::sync::atomic::Ordering::SeqCst), expected);
        }
    }

    #[test]
    fn the_last_settings_are_in_the_file_once_the_save_is_finished() {
        static SAVER: BackgroundSave = BackgroundSave::new(crate::config::write_settings);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        for limit in 0..50 {
            SAVER.save(path.clone(), limit.to_string());
            if limit % 10 == 9 {
                SAVER.finish();
                let saved = std::fs::read_to_string(&path).unwrap();
                assert_eq!(saved, limit.to_string());
            }
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
