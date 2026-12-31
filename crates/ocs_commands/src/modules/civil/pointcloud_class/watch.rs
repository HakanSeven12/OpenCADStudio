//! How far a run has got, and whether the user has asked it to stop.
//!
//! A run on millions of points takes minutes, so it reports its progress and
//! looks at the Cancel flag inside its long loops, not only between steps.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

/// The progress (in tenths of a per cent) and the Cancel flag of one run,
/// with the part of the whole run the current step stands for.
#[derive(Clone, Copy)]
pub struct Watch<'a> {
    /// None for a run that nobody watches.
    flags: Option<(&'a AtomicBool, &'a AtomicU16)>,
    from: f64,
    span: f64,
}

impl<'a> Watch<'a> {
    /// A watch over the whole run.
    pub fn new(stop: &'a AtomicBool, permille: &'a AtomicU16) -> Self {
        Self {
            flags: Some((stop, permille)),
            from: 0.0,
            span: 1000.0,
        }
    }

    /// A watch that is never stopped and that nobody reads: for the calls
    /// that run without a window.
    pub fn never() -> Watch<'static> {
        Watch {
            flags: None,
            from: 0.0,
            span: 1000.0,
        }
    }

    /// True once the user has asked the run to stop.
    pub fn stopped(&self) -> bool {
        self.flags.is_some_and(|(stop, _)| stop.load(Ordering::Relaxed))
    }

    /// The part of this step from `from` to `to` (shares of 0 to 1).
    pub fn part(&self, from: f64, to: f64) -> Watch<'a> {
        Watch {
            flags: self.flags,
            from: self.from + self.span * from,
            span: self.span * (to - from),
        }
    }

    /// This step is `share` (0 to 1) done.
    pub fn at(&self, share: f64) {
        let value = (self.from + self.span * share.clamp(0.0, 1.0)).round();
        if let Some((_, permille)) = self.flags {
            permille.store(value.clamp(0.0, 1000.0) as u16, Ordering::Relaxed);
        }
    }
}

/// How many points are worked between two looks at the Cancel flag. A
/// block of this size takes well under a second; the number is a step of
/// the work, not a value of a job.
const BLOCK: usize = 1 << 16;

/// `work` for every point `0..count`, the points of a block in parallel, in
/// the order of the points. Each thread keeps its own scratch (`init`).
/// None when the user stopped the run.
pub fn per_point<T, S>(
    count: usize,
    watch: &Watch,
    init: impl Fn() -> S + Sync + Send,
    work: impl Fn(&mut S, usize) -> T + Sync + Send,
) -> Option<Vec<T>>
where
    T: Send,
{
    use rayon::prelude::*;
    let mut out = Vec::with_capacity(count);
    let mut start = 0;
    while start < count {
        if watch.stopped() {
            return None;
        }
        let end = (start + BLOCK).min(count);
        let block: Vec<T> = (start..end)
            .into_par_iter()
            .map_init(&init, |scratch, i| work(scratch, i))
            .collect();
        out.extend(block);
        start = end;
        watch.at(start as f64 / count as f64);
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_reports_inside_its_own_share() {
        let stop = AtomicBool::new(false);
        let done = AtomicU16::new(0);
        let watch = Watch::new(&stop, &done);
        let second_half = watch.part(0.5, 1.0);
        second_half.at(0.5);
        assert_eq!(done.load(Ordering::Relaxed), 750);
        second_half.part(0.0, 0.5).at(1.0);
        assert_eq!(done.load(Ordering::Relaxed), 750);
        assert!(!watch.stopped());
        stop.store(true, Ordering::Relaxed);
        assert!(second_half.stopped());
    }

    #[test]
    fn every_point_is_worked_in_order_and_a_stop_ends_it() {
        let stop = AtomicBool::new(false);
        let done = AtomicU16::new(0);
        let watch = Watch::new(&stop, &done);
        let count = 3 * BLOCK + 7;
        let out = per_point(count, &watch, || 0usize, |_, i| i * 2).unwrap();
        assert_eq!(out.len(), count);
        assert!(out.iter().enumerate().all(|(i, v)| *v == i * 2));
        assert_eq!(done.load(Ordering::Relaxed), 1000);
        stop.store(true, Ordering::Relaxed);
        assert!(per_point(count, &watch, || 0usize, |_, i| i).is_none());
    }
}
