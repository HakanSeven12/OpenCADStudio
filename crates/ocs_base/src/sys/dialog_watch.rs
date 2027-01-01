//! Notices a file dialog that could not be shown. On Linux the dialog comes
//! from the desktop portal, or from zenity where there is no portal. With
//! neither of them the picker answers as if it was cancelled, and only the log
//! tells why (discussion #6517).

use std::sync::atomic::{AtomicBool, Ordering};

/// A failure that was not told yet.
static UNTOLD: AtomicBool = AtomicBool::new(false);
/// Whether the last dialog asked for could not be shown.
static LAST: AtomicBool = AtomicBool::new(false);

/// Whether a file dialog could not be shown since the last call.
pub fn take_failed() -> bool {
    UNTOLD.swap(false, Ordering::Relaxed)
}

/// Whether the last file dialog asked for could not be shown.
pub fn last_failed() -> bool {
    LAST.load(Ordering::Relaxed)
}

/// A dialog is asked for now.
pub(super) fn begin() {
    LAST.store(false, Ordering::Relaxed);
}

struct Watch(Option<Box<dyn log::Log>>);

impl log::Log for Watch {
    fn enabled(&self, meta: &log::Metadata) -> bool {
        meta.target().starts_with("rfd") || self.0.as_ref().is_some_and(|log| log.enabled(meta))
    }

    fn log(&self, record: &log::Record) {
        // zenity is the last one tried.
        if record.level() == log::Level::Error
            && record.target().starts_with("rfd")
            && record.args().to_string().contains("with zenity")
        {
            UNTOLD.store(true, Ordering::Relaxed);
            LAST.store(true, Ordering::Relaxed);
        }
        if let Some(log) = self.0.as_ref().filter(|log| log.enabled(record.metadata())) {
            log.log(record);
        }
    }

    fn flush(&self) {
        if let Some(log) = &self.0 {
            log.flush();
        }
    }
}

/// Installs the program's logger: `log` shows the records up to its level.
pub fn install(log: Option<(Box<dyn log::Log>, log::LevelFilter)>) {
    let (log, level) = log.map_or((None, log::LevelFilter::Off), |(log, level)| (Some(log), level));
    if log::set_boxed_logger(Box::new(Watch(log))).is_ok() {
        log::set_max_level(level.max(log::LevelFilter::Error));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use log::Log;

    #[test]
    fn only_a_dialog_that_zenity_could_not_show_either_counts() {
        let tell = |target: &str, text: &str| {
            let mut record = log::Record::builder();
            record.level(log::Level::Error).target(target);
            Watch(None).log(&record.args(format_args!("{text}")).build());
            take_failed()
        };
        let target = "rfd::backend::xdg_desktop_portal";
        assert!(!tell(target, "OpenFile failed: no such interface"));
        assert!(!tell("wgpu_core", "Failed to pick file with zenity: x"));
        assert!(tell(target, "Failed to pick file with zenity: No such file or directory (os error 2)"));
        assert!(!take_failed());
        assert!(last_failed());
        begin();
        assert!(!last_failed());
    }
}
