//! The last objects moved, turned, scaled, mirrored or copied whole, with the
//! matrix each time (#5967). A plugin that keeps coordinates of its own on an
//! object reads them and moves its coordinates along; the drawing itself needs
//! none of this, so it is neither saved nor undone.

use document::Handle;
use std::collections::VecDeque;

/// Most edits kept, and most handles in all of them.
const MOST_EDITS: usize = 256;
const MOST_HANDLES: usize = 200_000;

#[derive(Clone, Debug, PartialEq)]
pub struct NativeEdit {
    /// The document epoch the edit led to.
    pub epoch: u64,
    /// `move`, `rotate`, `scale`, `mirror`, `transform`, or `history` for an
    /// undo or redo, which puts stored data back together with its objects.
    pub operation: &'static str,
    /// Row by row, for column vectors.
    pub matrix: [[f64; 4]; 4],
    /// Each object and, for a copy, the object made from it.
    pub handles: Vec<(Handle, Option<Handle>)>,
}

#[derive(Clone, Debug, Default)]
pub struct NativeEdits {
    kept: VecDeque<NativeEdit>,
    handles: usize,
    /// What came up to here is not kept.
    forgotten: u64,
}

impl NativeEdits {
    pub fn push(&mut self, edit: NativeEdit) {
        self.handles += edit.handles.len();
        self.kept.push_back(edit);
        while self.kept.len() > MOST_EDITS || self.handles > MOST_HANDLES {
            let Some(oldest) = self.kept.pop_front() else {
                break;
            };
            self.handles -= oldest.handles.len();
            self.forgotten = oldest.epoch;
        }
    }

    /// An undo or redo led to `epoch`.
    pub fn note_history(&mut self, epoch: u64) {
        self.push(NativeEdit {
            epoch,
            operation: "history",
            matrix: document::types::Transform::identity().matrix.m,
            handles: Vec::new(),
        });
    }

    /// Another drawing took the place of the one they were made in.
    pub fn forget(&mut self, epoch: u64) {
        *self = Self { forgotten: epoch, ..Self::default() };
    }

    /// The edits after `epoch`, oldest first, and whether none is missing.
    pub fn since(&self, epoch: u64) -> (bool, impl Iterator<Item = &NativeEdit>) {
        (epoch >= self.forgotten, self.kept.iter().filter(move |edit| edit.epoch > epoch))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_dropped_is_told() {
        let edit = |epoch, count| NativeEdit {
            epoch,
            operation: "move",
            matrix: [[0.0; 4]; 4],
            handles: vec![(Handle::new(1), None); count],
        };
        let mut edits = NativeEdits::default();
        for epoch in 1..=MOST_EDITS as u64 {
            edits.push(edit(epoch, 1));
        }
        assert!(edits.since(0).0);
        edits.push(edit(1000, 1));
        assert!(!edits.since(0).0, "the first is gone");
        assert!(edits.since(1).0);
        assert_eq!(edits.since(255).1.map(|e| e.epoch).collect::<Vec<_>>(), [256, 1000]);
        edits.push(edit(1001, MOST_HANDLES + 1));
        assert!(!edits.since(1000).0, "one too large is not kept");
        assert!(edits.since(1001).0);
        edits.forget(2000);
        assert!(!edits.since(1999).0 && edits.since(2000).0);
    }
}
