//! How far a run has got, and whether the user has asked it to stop.
//!
//! The same as the watch of POINTCLOUDCLASSIFY, which sits in a layer above
//! this crate. A run on millions of points takes minutes, so it reports its
//! progress and looks at the Cancel flag inside its long loops, not only
//! between steps.

use std::sync::atomic::{AtomicBool, AtomicU16, Ordering};

/// The progress (in tenths of a per cent) and the Cancel flag of one run,
/// with the part of the whole run the current step stands for.
#[derive(Clone, Copy)]
pub struct Watch<'a> {
    stop: &'a AtomicBool,
    permille: &'a AtomicU16,
    from: f64,
    span: f64,
}

impl<'a> Watch<'a> {
    /// A watch over the whole run.
    pub fn new(stop: &'a AtomicBool, permille: &'a AtomicU16) -> Self {
        Self {
            stop,
            permille,
            from: 0.0,
            span: 1000.0,
        }
    }

    /// A watch that is never stopped and that nobody reads: for the calls
    /// that run without a window.
    pub fn never() -> Watch<'static> {
        static STOP: AtomicBool = AtomicBool::new(false);
        static DONE: AtomicU16 = AtomicU16::new(0);
        Watch::new(&STOP, &DONE)
    }

    /// True once the user has asked the run to stop.
    pub fn stopped(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }

    /// The part of this step from `from` to `to` (shares of 0 to 1).
    pub fn part(&self, from: f64, to: f64) -> Watch<'a> {
        Watch {
            stop: self.stop,
            permille: self.permille,
            from: self.from + self.span * from,
            span: self.span * (to - from),
        }
    }

    /// This step is `share` (0 to 1) done.
    pub fn at(&self, share: f64) {
        let value = (self.from + self.span * share.clamp(0.0, 1.0)).round();
        self.permille
            .store(value.clamp(0.0, 1000.0) as u16, Ordering::Relaxed);
    }
}
