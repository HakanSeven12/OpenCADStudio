//! Expansions of a block kept to be placed again: the first placement is
//! built, the ones after it are copies of it.

use super::*;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(super) struct ProtoNumericKey {
    pub(super) linear: [u64; 9],
    pub(super) ins_color: [u32; 4],
    pub(super) ins_pat_len: u32,
    pub(super) ins_pat: [u32; 8],
    pub(super) ins_lw_px: u32,
    pub(super) layer_color: [u32; 4],
    pub(super) layer_pat_len: u32,
    pub(super) layer_pat: [u32; 8],
    pub(super) layer_lw_px: u32,
    pub(super) pslt_factor: u32,
    pub(super) bg_color: [u32; 4],
    pub(super) anno_scale: u32,
    pub(super) complex_lt_anno: u32,
    /// XDWGFADECTL, LAYLOCKFADECTL and XFADECTL: an expansion's colours
    /// carry the fade, so a new ratio needs a new expansion.
    pub(super) fades: [i32; 3],
    pub(super) ins_aci: u8,
    pub(super) layer_aci: u8,
    pub(super) flags: u8,
}

#[derive(Clone, Copy)]
pub(super) struct ProtoKeyRef<'a> {
    pub(super) numeric: ProtoNumericKey,
    /// Layer-0 attribution is placement metadata, not geometry or style.
    pub(super) inherited_layer: Option<&'a str>,
    pub(super) ins_complex: Option<&'a str>,
    pub(super) l0_complex: Option<&'a str>,
}

#[derive(Clone, Debug)]
pub(super) struct ProtoKeyOwned {
    pub(super) numeric: ProtoNumericKey,
    pub(super) inherited_layer: Option<Arc<str>>,
    pub(super) ins_complex: Option<Arc<str>>,
    pub(super) l0_complex: Option<Arc<str>>,
}

impl PartialEq<ProtoKeyRef<'_>> for ProtoKeyOwned {
    fn eq(&self, other: &ProtoKeyRef<'_>) -> bool {
        self.numeric == other.numeric
            && self.inherited_layer.as_deref() == other.inherited_layer
            && self.ins_complex.as_deref() == other.ins_complex
            && self.l0_complex.as_deref() == other.l0_complex
    }
}

impl<'a> ProtoKeyRef<'a> {
    pub(super) fn hash_u64(self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = rustc_hash::FxHasher::default();
        self.numeric.hash(&mut h);
        self.inherited_layer.hash(&mut h);
        self.ins_complex.hash(&mut h);
        self.l0_complex.hash(&mut h);
        h.finish()
    }

    fn to_owned_key(self) -> ProtoKeyOwned {
        ProtoKeyOwned {
            numeric: self.numeric,
            inherited_layer: self.inherited_layer.map(Arc::from),
            ins_complex: self.ins_complex.map(Arc::from),
            l0_complex: self.l0_complex.map(Arc::from),
        }
    }
}

#[derive(Debug)]
pub(super) enum PrototypeState {
    InFlight(Arc<std::sync::Mutex<Option<Arc<CachedExpansion>>>>),
    Ready(Arc<CachedExpansion>),
}

#[derive(Debug)]
pub(super) struct ProtoEntry {
    pub(super) key: ProtoKeyOwned,
    pub(super) state: PrototypeState,
}

pub(super) enum ProtoAcquire {
    Ready(Arc<CachedExpansion>),
    InFlight(Arc<std::sync::Mutex<Option<Arc<CachedExpansion>>>>),
}

#[derive(Default, Debug)]
pub(super) struct BlockPrototypeCache {
    pub(super) entries: std::sync::RwLock<HashMap<u64, Vec<ProtoEntry>>>,
}

impl Clone for BlockPrototypeCache {
    fn clone(&self) -> Self {
        // Cloning a BlockDefn (e.g. via Arc::make_mut during incremental rebuild)
        // starts with an empty prototype cache rather than sharing stale entries.
        Self::default()
    }
}

impl BlockPrototypeCache {
    pub(super) fn trim_completed(&self) {
        const MAX_VARIANTS: usize = 64;
        const BYTE_BUDGET: usize = 16 * 1024 * 1024;
        let mut entries = self.entries.write().unwrap_or_else(|error| error.into_inner());
        let mut variants = 0;
        let mut bytes = 0;
        entries.retain(|_, bucket| {
            bucket.retain(|entry| {
                let PrototypeState::Ready(expansion) = &entry.state else {
                    return true;
                };
                let size = expansion.estimated_bytes();
                // Keep one ready expansion even when its definition is huge.
                // Wires already emitted by this build own their geometry.
                if variants != 0 && (variants >= MAX_VARIANTS || size > BYTE_BUDGET.saturating_sub(bytes)) {
                    return false;
                }
                variants += 1;
                bytes = bytes.saturating_add(size);
                true
            });
            !bucket.is_empty()
        });
    }

    pub(super) fn get_ready(&self, hash: u64, key: ProtoKeyRef<'_>) -> Option<Arc<CachedExpansion>> {
        let store = self
            .entries
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let bucket = store.get(&hash)?;
        for entry in bucket {
            if entry.key == key {
                return match &entry.state {
                    PrototypeState::Ready(cached) => Some(Arc::clone(cached)),
                    PrototypeState::InFlight(_) => None,
                };
            }
        }
        None
    }

    pub(super) fn acquire_or_get(&self, hash: u64, key: ProtoKeyRef<'_>) -> ProtoAcquire {
        let mut store = self
            .entries
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let bucket = store.entry(hash).or_default();
        for entry in bucket.iter() {
            if entry.key == key {
                return match &entry.state {
                    PrototypeState::Ready(cached) => ProtoAcquire::Ready(Arc::clone(cached)),
                    PrototypeState::InFlight(slot) => ProtoAcquire::InFlight(Arc::clone(slot)),
                };
            }
        }
        let slot = Arc::new(std::sync::Mutex::new(None));
        bucket.push(ProtoEntry {
            key: key.to_owned_key(),
            state: PrototypeState::InFlight(Arc::clone(&slot)),
        });
        ProtoAcquire::InFlight(slot)
    }

    pub(super) fn mark_ready(&self, hash: u64, key: ProtoKeyRef<'_>, cached: Arc<CachedExpansion>) {
        let mut store = self
            .entries
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(bucket) = store.get_mut(&hash) {
            for entry in bucket {
                if entry.key == key {
                    entry.state = PrototypeState::Ready(cached);
                    return;
                }
            }
        }
    }
}

#[derive(Debug)]
pub(super) struct CachedExpansion {
    pub(super) translation: [f64; 3],
    pub(super) runs: Vec<PrototypeRun>,
}

#[derive(Debug)]
pub(super) enum PrototypeRun {
    Shared(Arc<Vec<WireModel>>, [f32; 4]),
    Individual(Vec<WireModel>),
}

impl CachedExpansion {
    pub(super) fn estimated_bytes(&self) -> usize {
        self.runs.capacity() * std::mem::size_of::<PrototypeRun>()
            + self.runs.iter().map(|run| {
                let wires = match run {
                    PrototypeRun::Shared(wires, _) => wires.as_slice(),
                    PrototypeRun::Individual(wires) => wires.as_slice(),
                };
                wires.iter().map(WireModel::estimated_resident_bytes).sum::<usize>()
            }).sum::<usize>()
    }

    pub(super) fn new(translation: [f64; 3], wires: &[WireModel]) -> Self {
        use crate::display::instance_model::prototype_aabb;

        // Preserve the position of individual surfaces, text and curves
        // in the submission order when replaying a cached cell.
        let runs = wires
            .chunk_by(|a, b| stubbable(a) == stubbable(b))
            .map(|run| {
                if stubbable(&run[0]) {
                    PrototypeRun::Shared(Arc::new(run.to_vec()), prototype_aabb(run))
                } else {
                    PrototypeRun::Individual(run.to_vec())
                }
            })
            .collect();
        Self { translation, runs }
    }

    pub(super) fn append_instance(
        &self,
        translation: [f64; 3],
        name: &str,
        selected: bool,
        wires: &mut Vec<WireModel>,
    ) {
        let delta = std::array::from_fn(|i| translation[i] - self.translation[i]);
        for run in &self.runs {
            match run {
                PrototypeRun::Shared(prototype, bounds) => {
                    let mut stub = crate::display::instance_model::stub_wire(
                        Arc::clone(prototype),
                        *bounds,
                        delta,
                        0.0,
                    );
                    stub.name = name.to_owned().into();
                    stub.selected = selected;
                    wires.push(stub);
                }
                PrototypeRun::Individual(run) => wires.extend(
                    run.iter()
                        .map(|wire| translated_prototype_wire(wire, name, delta)),
                ),
            }
        }
    }
}
