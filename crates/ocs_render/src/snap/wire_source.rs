//! Wires as snapping and picking read them: the reference types into a
//! wire's sub-primitives, the shared runs an indexed gather resolves to, and
//! the `WireSource` abstraction over a collection of wires.

use std::sync::Arc;

use crate::display::wire_model::WireModel;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SegmentRef {
    pub wire: u32,
    pub start: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct SnapPointRef {
    pub wire: u32,
    pub index: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct KeyVertexRef {
    pub wire: u32,
    pub index: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct KeySegmentRef {
    pub wire: u32,
    pub start: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TriangleRef {
    pub wire: u32,
    pub start: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct GlyphRef {
    pub wire: u32,
    pub start: u32,
}

#[derive(Default)]
pub struct SharedWireRuns {
    runs: Vec<Arc<Vec<WireModel>>>,
    /// How many leading slots are the wires of the first run in their own
    /// order. They have no entry in `slots`, which holds the slots after
    /// them: a whole set with a few wires added is not listed wire by wire.
    head: u32,
    slots: Vec<(u32, u32)>,
    run_lookup: rustc_hash::FxHashMap<usize, u32>,
}

impl SharedWireRuns {
    const LINEAR_LIMIT: usize = 8;

    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            runs: Vec::new(),
            head: 0,
            slots: Vec::with_capacity(capacity),
            run_lookup: Default::default(),
        }
    }

    pub fn from_parts(runs: Vec<Arc<Vec<WireModel>>>, slots: Vec<(u32, u32)>) -> Self {
        Self {
            runs,
            head: 0,
            slots,
            run_lookup: Default::default(),
        }
    }

    /// Every wire of `head` at its own index, then every wire of `tail`.
    pub fn joined(head: Arc<Vec<WireModel>>, tail: Arc<Vec<WireModel>>) -> Self {
        Self {
            head: head.len() as u32,
            slots: (0..tail.len() as u32).map(|index| (1, index)).collect(),
            runs: vec![head, tail],
            run_lookup: Default::default(),
        }
    }

    /// These slots, then every wire of `tail`.
    pub fn followed_by(&self, tail: Arc<Vec<WireModel>>) -> Self {
        let mut runs = self.runs.clone();
        let run = runs.len() as u32;
        let mut slots = Vec::with_capacity(self.slots.len() + tail.len());
        slots.extend_from_slice(&self.slots);
        slots.extend((0..tail.len() as u32).map(|index| (run, index)));
        runs.push(tail);
        Self {
            runs,
            head: self.head,
            slots,
            run_lookup: Default::default(),
        }
    }

    fn intern_run(&mut self, run: &Arc<Vec<WireModel>>) -> u32 {
        if let Some(last) = self.runs.last() {
            if Arc::ptr_eq(last, run) {
                return (self.runs.len() - 1) as u32;
            }
        }
        if self.run_lookup.is_empty() && self.runs.len() < Self::LINEAR_LIMIT {
            if let Some(pos) = self.runs.iter().position(|existing| Arc::ptr_eq(existing, run)) {
                return pos as u32;
            }
            let id = self.runs.len() as u32;
            self.runs.push(Arc::clone(run));
            return id;
        }
        if self.run_lookup.is_empty() {
            self.run_lookup.reserve(self.runs.len() * 2);
            for (idx, existing) in self.runs.iter().enumerate() {
                self.run_lookup.insert(Arc::as_ptr(existing) as usize, idx as u32);
            }
        }
        let ptr = Arc::as_ptr(run) as usize;
        if let Some(&id) = self.run_lookup.get(&ptr) {
            return id;
        }
        let id = self.runs.len() as u32;
        self.runs.push(Arc::clone(run));
        self.run_lookup.insert(ptr, id);
        id
    }

    pub fn push(&mut self, run: &Arc<Vec<WireModel>>, index: u32) {
        let run_id = self.intern_run(run);
        self.slots.push((run_id, index));
    }

    pub fn len(&self) -> usize {
        self.head as usize + self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn slot_ref(&self, slot: u32) -> Option<(u32, u32)> {
        match slot.checked_sub(self.head) {
            None => Some((0, slot)),
            Some(slot) => self.slots.get(slot as usize).copied(),
        }
    }

    pub fn runs(&self) -> &[Arc<Vec<WireModel>>] {
        &self.runs
    }

    pub fn has_any_stub(&self) -> bool {
        (0..self.len() as u32).any(|slot| self.get(slot).is_some_and(|wire| wire.stub().is_some()))
    }

    pub fn get(&self, slot: u32) -> Option<&WireModel> {
        let (run_id, index) = self.slot_ref(slot)?;
        self.runs.get(run_id as usize)?.get(index as usize)
    }
}

pub trait WireSource {
    fn iter(&self) -> WireIter<'_>;
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    fn get(&self, index: usize) -> Option<&WireModel>;
    fn box_wires_only(&self) -> bool {
        false
    }
    fn segments(&self) -> Option<&[SegmentRef]> {
        None
    }
    fn snap_points(&self) -> Option<&[SnapPointRef]> {
        None
    }
    fn key_vertices(&self) -> Option<&[KeyVertexRef]> {
        None
    }
    fn key_segments(&self) -> Option<&[KeySegmentRef]> {
        None
    }
    fn fill_triangles(&self) -> Option<&[TriangleRef]> {
        None
    }
    fn pick_triangles(&self) -> Option<&[TriangleRef]> {
        None
    }
    fn glyphs(&self) -> Option<&[GlyphRef]> {
        None
    }
    fn source_wire(&self, index: u32) -> Option<&WireModel>;
}

impl WireSource for [WireModel] {
    fn iter(&self) -> WireIter<'_> {
        WireIter::All(<[WireModel]>::iter(self))
    }

    fn len(&self) -> usize {
        <[WireModel]>::len(self)
    }

    fn get(&self, index: usize) -> Option<&WireModel> {
        <[WireModel]>::get(self, index)
    }

    fn source_wire(&self, index: u32) -> Option<&WireModel> {
        self.get(index as usize)
    }
}

impl WireSource for Vec<WireModel> {
    fn iter(&self) -> WireIter<'_> {
        WireIter::All(self.as_slice().iter())
    }

    fn len(&self) -> usize {
        Vec::len(self)
    }

    fn get(&self, index: usize) -> Option<&WireModel> {
        self.as_slice().get(index)
    }

    fn source_wire(&self, index: u32) -> Option<&WireModel> {
        self.get(index as usize)
    }
}

impl<const N: usize> WireSource for [WireModel; N] {
    fn iter(&self) -> WireIter<'_> {
        WireIter::All(self.as_slice().iter())
    }

    fn len(&self) -> usize {
        N
    }

    fn get(&self, index: usize) -> Option<&WireModel> {
        self.as_slice().get(index)
    }

    fn source_wire(&self, index: u32) -> Option<&WireModel> {
        self.get(index as usize)
    }
}

/// Two wire sources read back to back without copying either one's wires:
/// `head` first (in its own index order), then `tail`. Produces the same wire
/// sequence a `Vec` built by `extend` would have, so consumers that only walk
/// `iter()` see identical geometry while the caller pays zero clones.
///
/// The optional indexed views (`segments`, `snap_points`, …) stay `None`:
/// the tail has no parallel index, so an index-only walk over the head would
/// silently drop the tail's wires. Consumers fall back to full iteration,
/// exactly like a plain `Vec<WireModel>` source.
pub struct ChainedWireSource<'a, H: WireSource + ?Sized, T: WireSource + ?Sized> {
    head: &'a H,
    tail: &'a T,
}

impl<'a, H: WireSource + ?Sized, T: WireSource + ?Sized> ChainedWireSource<'a, H, T> {
    pub fn new(head: &'a H, tail: &'a T) -> Self {
        Self { head, tail }
    }
}

impl<H: WireSource + ?Sized, T: WireSource + ?Sized> WireSource for ChainedWireSource<'_, H, T> {
    fn iter(&self) -> WireIter<'_> {
        WireIter::Chain(Box::new(self.head.iter()), Box::new(self.tail.iter()))
    }

    fn len(&self) -> usize {
        self.head.len() + self.tail.len()
    }

    fn get(&self, index: usize) -> Option<&WireModel> {
        self.head.get(index).or_else(|| {
            index
                .checked_sub(self.head.len())
                .and_then(|tail_index| self.tail.get(tail_index))
        })
    }

    fn source_wire(&self, index: u32) -> Option<&WireModel> {
        self.head
            .source_wire(index)
            .or_else(|| self.tail.source_wire(index))
    }
}

#[derive(Clone)]
pub enum WireIter<'a> {
    All(std::slice::Iter<'a, WireModel>),
    Indexed {
        wires: &'a [WireModel],
        indices: std::slice::Iter<'a, u32>,
    },
    /// Zero-copy walk over a shared overlay gather: slots resolve through
    /// the runs without any wire being cloned. With no explicit indices the
    /// full slot range is walked in order, mirroring `All`.
    Shared {
        runs: &'a SharedWireRuns,
        indices: Option<std::slice::Iter<'a, u32>>,
        next: u32,
    },
    Chain(Box<WireIter<'a>>, Box<WireIter<'a>>),
}

impl<'a> Iterator for WireIter<'a> {
    type Item = &'a WireModel;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::All(iter) => iter.next(),
            Self::Indexed { wires, indices } => {
                indices.next().and_then(|&idx| wires.get(idx as usize))
            }
            Self::Shared {
                runs,
                indices,
                next,
            } => {
                let slot = match indices {
                    Some(indices) => *indices.next()?,
                    None => {
                        let slot = *next;
                        if slot as usize >= runs.len() {
                            return None;
                        }
                        *next += 1;
                        slot
                    }
                };
                runs.get(slot)
            }
            Self::Chain(head, tail) => match head.next() {
                Some(wire) => Some(wire),
                None => tail.next(),
            },
        }
    }
}
