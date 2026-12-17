//! The jobs running off the UI thread, for the status bar.
//!
//! `background_task` registers every job when it starts and the returned
//! [`JobGuard`] unregisters it when the job ends, whichever way it ends
//! (result, panic, lost worker, or the task being dropped). The registry is
//! process-wide because `background_task` is a free function that has no
//! access to the application state; the view reads a snapshot of it.

use iced::time::{Duration, Instant};
use std::sync::atomic::{AtomicU16, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

/// A job must have run this long before the status bar mentions it, so jobs
/// that finish at once never flicker a pill on and off.
pub(crate) const SHOW_AFTER: Duration = Duration::from_millis(400);

/// How often the window wakes while a job runs, so a pill appears (and a
/// progress figure moves) even when nothing else redraws.
pub(crate) const PULSE_EVERY: Duration = Duration::from_millis(200);

/// Whether a job that has run for `elapsed` is shown.
pub(crate) fn is_visible(elapsed: Duration) -> bool {
    elapsed >= SHOW_AFTER
}

struct Job {
    id: u64,
    label: String,
    started: Instant,
    /// Percent done (0 to 100), written by the job itself.
    progress: Option<Arc<AtomicU16>>,
}

/// What the status bar shows: every running job's label, and the percent of
/// a lone job that reports one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct JobsView {
    pub labels: Vec<String>,
    pub percent: Option<u8>,
}

#[derive(Default)]
pub(crate) struct JobRegistry {
    jobs: Mutex<Vec<Job>>,
    next_id: AtomicU64,
}

/// Unregisters its job when dropped.
pub(crate) struct JobGuard {
    registry: Arc<JobRegistry>,
    id: u64,
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        self.registry.remove(self.id);
    }
}

impl JobRegistry {
    fn jobs(&self) -> std::sync::MutexGuard<'_, Vec<Job>> {
        // A panic never happens while the lock is held, but a poisoned lock
        // must not take the status bar down with it.
        self.jobs
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Record a job that started at `started`.
    pub(crate) fn register_at(
        self: &Arc<Self>,
        label: String,
        progress: Option<Arc<AtomicU16>>,
        started: Instant,
    ) -> JobGuard {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        self.jobs().push(Job {
            id,
            label,
            started,
            progress,
        });
        JobGuard {
            registry: Arc::clone(self),
            id,
        }
    }

    fn remove(&self, id: u64) {
        self.jobs().retain(|job| job.id != id);
    }

    /// Whether any job runs, shown yet or not: the window keeps waking
    /// until none does.
    pub(crate) fn any_running(&self) -> bool {
        !self.jobs().is_empty()
    }

    /// The jobs to show at `now`: `None` until one has run for
    /// [`SHOW_AFTER`]; then all of them, so the count is true.
    pub(crate) fn view_at(&self, now: Instant) -> Option<JobsView> {
        view_of(self.jobs().iter(), now)
    }

    /// [`Self::view_at`] as if the jobs called `label` ran alone. A test of
    /// `background_task` shares the process-wide registry with the jobs of
    /// the tests running beside it, and one of those shown shows every job.
    #[cfg(test)]
    pub(crate) fn view_at_of(&self, label: &str, now: Instant) -> Option<JobsView> {
        view_of(self.jobs().iter().filter(|job| job.label == label), now)
    }
}

/// What the status bar shows of `jobs` at `now` ([`JobRegistry::view_at`]).
fn view_of<'a>(jobs: impl Iterator<Item = &'a Job> + Clone, now: Instant) -> Option<JobsView> {
    if !jobs
        .clone()
        .any(|job| is_visible(now.saturating_duration_since(job.started)))
    {
        return None;
    }
    let mut first_two = jobs.clone();
    let percent = match (first_two.next(), first_two.next()) {
        (Some(job), None) => job
            .progress
            .as_ref()
            .map(|p| p.load(Ordering::Relaxed).min(100) as u8),
        _ => None,
    };
    Some(JobsView {
        labels: jobs.map(|job| job.label.clone()).collect(),
        percent,
    })
}

/// The registry `background_task` reports to.
pub(crate) fn global() -> &'static Arc<JobRegistry> {
    static GLOBAL: OnceLock<Arc<JobRegistry>> = OnceLock::new();
    GLOBAL.get_or_init(Default::default)
}

/// Record a job that starts now in the global registry.
pub(crate) fn register(label: impl Into<String>, progress: Option<Arc<AtomicU16>>) -> JobGuard {
    global().register_at(label.into(), progress, Instant::now())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn a_job_is_shown_only_after_the_threshold() {
        assert!(!is_visible(secs(0)));
        assert!(!is_visible(secs(399)));
        assert!(is_visible(secs(400)));
        assert!(is_visible(secs(5_000)));
    }

    #[test]
    fn register_and_unregister() {
        let registry = Arc::new(JobRegistry::default());
        assert!(!registry.any_running());
        let start = Instant::now();
        let guard = registry.register_at("Export".into(), None, start);
        assert!(registry.any_running());
        drop(guard);
        assert!(!registry.any_running());
    }

    #[test]
    fn a_quick_job_has_no_view_and_a_slow_one_does() {
        let registry = Arc::new(JobRegistry::default());
        let start = Instant::now();
        let _guard = registry.register_at("Export".into(), None, start);
        assert_eq!(registry.view_at(start + secs(100)), None);
        let view = registry.view_at(start + secs(450)).expect("shown");
        assert_eq!(view.labels, vec!["Export".to_string()]);
        assert_eq!(view.percent, None);
    }

    #[test]
    fn a_quick_job_joins_the_view_once_a_slow_one_is_shown() {
        let registry = Arc::new(JobRegistry::default());
        let start = Instant::now();
        let _slow = registry.register_at("Slow".into(), None, start);
        let _quick = registry.register_at("Quick".into(), None, start + secs(440));
        let view = registry.view_at(start + secs(450)).expect("shown");
        assert_eq!(view.labels, vec!["Slow".to_string(), "Quick".to_string()]);
        assert_eq!(view.percent, None, "several jobs show no single percent");
    }

    #[test]
    fn a_lone_job_reports_its_progress_clamped() {
        let registry = Arc::new(JobRegistry::default());
        let start = Instant::now();
        let progress = Arc::new(AtomicU16::new(37));
        let _guard = registry.register_at("Load".into(), Some(Arc::clone(&progress)), start);
        assert_eq!(
            registry.view_at(start + secs(500)).unwrap().percent,
            Some(37)
        );
        progress.store(900, Ordering::Relaxed);
        assert_eq!(
            registry.view_at(start + secs(500)).unwrap().percent,
            Some(100)
        );
    }

    #[test]
    fn a_panicking_job_still_unregisters() {
        let registry = Arc::new(JobRegistry::default());
        let guard = registry.register_at("Boom".into(), None, Instant::now());
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _guard = guard;
            panic!("job exploded");
        }));
        assert!(outcome.is_err());
        assert!(!registry.any_running(), "unwinding drops the guard");
    }
}
