//! The answer of a query: the wires and features an exact test looks at.

use super::*;

/// The wires expanded from one chunk of the query, and their slots.
type ExpandedChunk = (Vec<WireModel>, Vec<(u32, u32)>);

/// How an [`InteractionCandidates`] resolves its wire slots: a private
/// snapshot copy, or a zero-copy overlay gather over shared runs.
pub(super) enum CandidateWires {
    Snapshot(Arc<Vec<WireModel>>),
    Shared(Arc<SharedWireRuns>),
}

impl CandidateWires {
    fn same_source(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Snapshot(a), Self::Snapshot(b)) => Arc::ptr_eq(a, b),
            (Self::Shared(a), Self::Shared(b)) => Arc::ptr_eq(a, b),
            (Self::Snapshot(_), Self::Shared(_)) | (Self::Shared(_), Self::Snapshot(_)) => false,
        }
    }

    fn slot_count(&self) -> usize {
        match self {
            Self::Snapshot(wires) => wires.len(),
            Self::Shared(runs) => runs.len(),
        }
    }

    fn slot(&self, index: u32) -> Option<&WireModel> {
        match self {
            Self::Snapshot(wires) => wires.get(index as usize),
            Self::Shared(runs) => runs.get(index),
        }
    }

    fn clone_arc(&self) -> Self {
        match self {
            Self::Snapshot(wires) => Self::Snapshot(Arc::clone(wires)),
            Self::Shared(runs) => Self::Shared(Arc::clone(runs)),
        }
    }
}

pub struct InteractionCandidates {
    pub(super) wires: CandidateWires,
    pub(super) wire_indices: Option<Vec<u32>>,
    /// `wire_indices` is the whole set less what [`Self::exclude_wires`] left
    /// out, not the answer of an index.
    pub(super) whole: bool,
    pub(super) segments: Option<Vec<SegmentRef>>,
    pub(super) snap_points: Option<Vec<SnapPointRef>>,
    pub(super) key_vertices: Option<Vec<KeyVertexRef>>,
    pub(super) key_segments: Option<Vec<KeySegmentRef>>,
    pub(super) fill_triangles: Option<Vec<TriangleRef>>,
    pub(super) pick_triangles: Option<Vec<TriangleRef>>,
    pub(super) glyphs: Option<Vec<GlyphRef>>,
    pub(super) query_aabb: Option<[f64; 4]>,
    pub(super) screen_rect: Option<[f32; 4]>,
    pub(super) screen_view: Option<(Mat4, DVec3, Rectangle)>,
}


impl InteractionCandidates {
    /// Restrict a whole-wire box query to affected entities. Preserve whether
    /// the source was indexed, since that controls the box pick's AABB
    /// fallback; materialized block stubs are shared without geometry clones.
    pub fn retain_box_handles(
        &mut self,
        handles: &rustc_hash::FxHashSet<document::Handle>,
    ) -> bool {
        if self.segments.is_some() {
            return false;
        }
        let wires = &self.wires;
        if let Some(indices) = &mut self.wire_indices {
            indices.retain(|&index| {
                wires.slot(index)
                    .and_then(|wire| crate::scene::Scene::handle_from_wire_name(&wire.name))
                    .is_some_and(|handle| handles.contains(&handle))
            });
        } else {
            let keep = |wire: &WireModel| {
                crate::scene::Scene::handle_from_wire_name(&wire.name)
                    .is_some_and(|handle| handles.contains(&handle))
            };
            let filtered = match wires {
                CandidateWires::Snapshot(snapshot) => {
                    let mut filtered = SharedWireRuns::with_capacity(snapshot.len());
                    for (index, wire) in snapshot.iter().enumerate() {
                        if keep(wire) {
                            filtered.push(snapshot, index as u32);
                        }
                    }
                    filtered
                }
                CandidateWires::Shared(runs) => {
                    let slots = (0..runs.len() as u32)
                        .filter(|&slot| runs.get(slot).is_some_and(keep))
                        .filter_map(|slot| runs.slot_ref(slot))
                        .collect();
                    SharedWireRuns::from_parts(runs.runs().to_vec(), slots)
                }
            };
            self.wires = CandidateWires::Shared(Arc::new(filtered));
        }
        true
    }

    pub fn all(wires: Arc<Vec<WireModel>>) -> Self {
        Self {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: None,
            segments: None,
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: None,
            pick_triangles: None,
            glyphs: None,
            query_aabb: None,
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    /// Wrap an already-queried overlay [`SharedWireRuns`] so every slot is
    /// passed to `materialize_stubs` without building or remapping primitive
    /// reference vectors that stub expansion discards.
    pub fn shared_indexed_all(
        wires: Arc<SharedWireRuns>,
        query_aabb: Option<[f64; 4]>,
    ) -> Self {
        let indices = (0..wires.len() as u32).collect();
        Self {
            wires: CandidateWires::Shared(wires),
            wire_indices: Some(indices),
            segments: None,
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: None,
            pick_triangles: None,
            glyphs: None,
            query_aabb,
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    /// These candidates and `points`, the wires of plain points near the
    /// query, after them. Block copies must be expanded already: the points
    /// need not go through that.
    pub fn with_points(mut self, points: Vec<WireModel>) -> Self {
        if points.is_empty() {
            return self;
        }
        let first = self.wires.slot_count() as u32;
        if let Some(indices) = &mut self.wire_indices {
            indices.extend(first..first + points.len() as u32);
        }
        for (slot, wire) in (first..).zip(&points) {
            // A glyph of a relative size is tested whole, by its marker.
            if let Some(segments) = self.segments.as_mut().filter(|_| wire.point_marker.is_none()) {
                let drawn = |index: usize| wire.points[index][0].is_finite();
                segments.extend(
                    (1..wire.points.len())
                        .filter(|&end| drawn(end - 1) && drawn(end))
                        .map(|end| SegmentRef { wire: slot, start: end as u32 - 1 }),
                );
            }
            if let Some(snap_points) = &mut self.snap_points {
                snap_points.extend(
                    (0..wire.snap_point_count() as u32)
                        .map(|index| SnapPointRef { wire: slot, index }),
                );
            }
        }
        let points = Arc::new(points);
        self.wires = CandidateWires::Shared(Arc::new(match &self.wires {
            CandidateWires::Snapshot(wires) => SharedWireRuns::joined(Arc::clone(wires), points),
            CandidateWires::Shared(runs) => runs.followed_by(points),
        }));
        self
    }

    /// Like [`Self::all`], but records the region the caller is about to
    /// hit-test so the stub expansion can skip leaves outside it.
    ///
    /// The unindexed fallback used to drop the query region, and a pick on a
    /// large un-indexed set then expanded every stub in the drawing — 47 352
    /// wires into 202 830, ~190 ms — to hit-test an aperture a few pixels
    /// wide. Every indexed path already carries `query_aabb`, so this makes
    /// the fallback answer the same question they do instead of a larger one:
    /// a leaf the filter drops cannot intersect the aperture, so it could not
    /// have been hit.
    pub fn all_near(wires: Arc<Vec<WireModel>>, query_aabb: [f64; 4]) -> Self {
        Self {
            query_aabb: Some(query_aabb),
            ..Self::all(wires)
        }
    }

    /// Use the resident slot directory before opening individual wire
    /// payloads. The tail carries synthesized scene markers with no run.
    pub(in crate::scene) fn near_with_slot_bounds(
        wires: Arc<Vec<WireModel>>,
        area: [f64; 4],
        bounds: &[[f32; 4]],
    ) -> Self {
        if bounds.is_empty() || bounds.len() > wires.len() {
            return Self::all_near(wires, area);
        }
        let [x0, y0, x1, y1] = area.map(|x| x as f32);
        let mut slots = Vec::new();
        let mut add = |index: usize| {
            let w = &wires[index];
            if w.stub().is_some() || (!holds_nothing(w) && !misses_query(w, area)) {
                slots.push(index as u32);
            }
        };
        for (index, b) in bounds.iter().enumerate() {
            if !(b[2] < x0 || b[0] > x1 || b[3] < y0 || b[1] > y1) {
                add(index);
            }
        }
        for index in bounds.len()..wires.len() {
            add(index);
        }
        Self {
            wire_indices: Some(slots),
            ..Self::all_near(wires, area)
        }
    }

    /// Empty but explicitly indexed candidate set. Used while a large source
    /// is still being prepared off-thread so UI input never falls back to a
    /// full-scene scan.
    pub fn pending(wires: Arc<Vec<WireModel>>) -> Self {
        Self {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: Some(Vec::new()),
            segments: Some(Vec::new()),
            snap_points: Some(Vec::new()),
            key_vertices: Some(Vec::new()),
            key_segments: Some(Vec::new()),
            fill_triangles: Some(Vec::new()),
            pick_triangles: Some(Vec::new()),
            glyphs: Some(Vec::new()),
            query_aabb: None,
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn is_indexed(&self) -> bool {
        self.wire_indices.is_some() && !self.whole
    }

    /// Whether these stand in for an index that is still being built. Every
    /// answered query names its region; points found near the cursor may be
    /// here already.
    pub fn is_pending(&self) -> bool {
        self.is_indexed() && self.query_aabb().is_none() && self.screen_query().is_none()
    }

    pub fn iter(&self) -> WireIter<'_> {
        match (&self.wires, &self.wire_indices) {
            (CandidateWires::Snapshot(wires), Some(indices)) => WireIter::Indexed {
                wires,
                indices: indices.iter(),
            },
            (CandidateWires::Snapshot(wires), None) => WireIter::All(wires.as_slice().iter()),
            (CandidateWires::Shared(runs), indices) => WireIter::Shared {
                runs,
                indices: indices.as_ref().map(|indices| indices.iter()),
                next: 0,
            },
        }
    }

    pub fn len(&self) -> usize {
        self.wire_indices
            .as_ref()
            .map_or(self.wires.slot_count(), Vec::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn get(&self, index: usize) -> Option<&WireModel> {
        match &self.wire_indices {
            Some(indices) => indices
                .get(index)
                .copied()
                .and_then(|wire| self.wires.slot(wire)),
            None => self.wires.slot(index as u32),
        }
    }

    pub fn segments(&self) -> Option<&[SegmentRef]> {
        self.segments.as_deref()
    }

    pub fn snap_points(&self) -> Option<&[SnapPointRef]> {
        self.snap_points.as_deref()
    }

    pub fn key_vertices(&self) -> Option<&[KeyVertexRef]> {
        self.key_vertices.as_deref()
    }

    pub fn key_segments(&self) -> Option<&[KeySegmentRef]> {
        self.key_segments.as_deref()
    }

    pub fn fill_triangles(&self) -> Option<&[TriangleRef]> {
        self.fill_triangles.as_deref()
    }

    pub fn pick_triangles(&self) -> Option<&[TriangleRef]> {
        self.pick_triangles.as_deref()
    }

    pub fn glyphs(&self) -> Option<&[GlyphRef]> {
        self.glyphs.as_deref()
    }

    pub fn source_wire(&self, index: u32) -> Option<&WireModel> {
        self.wires.slot(index)
    }

    pub fn query_aabb(&self) -> Option<[f64; 4]> {
        self.query_aabb
    }

    pub fn screen_query(&self) -> Option<([f32; 4], Mat4, DVec3, Rectangle)> {
        self.screen_rect
            .zip(self.screen_view)
            .map(|(rect, (view, eye, bounds))| (rect, view, eye, bounds))
    }

    /// The wire set behind these candidates, when it is a plain snapshot, so
    /// a caller can key a cache on its identity. `None` for a shared-run
    /// source.
    pub fn snapshot_arc(&self) -> Option<Arc<Vec<WireModel>>> {
        match &self.wires {
            CandidateWires::Snapshot(wires) => Some(Arc::clone(wires)),
            CandidateWires::Shared(_) => None,
        }
    }

    /// Whether this is an unrestricted expansion — no XY query to clip the
    /// block copies against, so the result depends only on the source wires.
    pub fn expansion_is_unrestricted(&self) -> bool {
        self.query_aabb.is_none() && self.wire_indices.is_none()
    }

    /// True when there is a stub to expand at all; `materialize_stubs`
    /// returns `self` untouched otherwise.
    pub fn has_stubs(&self) -> bool {
        self.iter().any(|wire| wire.stub().is_some())
    }

    /// Adopt an already-expanded wire set as this query's candidates, as
    /// `materialize_stubs` would have produced it. Paired with
    /// `snapshot_source_id` + `expansion_is_unrestricted` so a caller can
    /// reuse one expansion across repeated identical queries.
    pub fn with_materialized(self, wires: Arc<Vec<WireModel>>) -> Self {
        Self {
            query_aabb: self.query_aabb,
            screen_rect: self.screen_rect,
            screen_view: self.screen_view,
            whole: self.whole,
            ..Self::all(wires)
        }
    }

    /// Take the block-copy stubs whose whole box projects inside `frustum`
    /// out of an indexed query, before `materialize_stubs` expands them, and
    /// return their owners' names. A crossing box catches such a copy
    /// without testing its wires, so expanding it is wasted work: a window
    /// over 50 000 block references spent ~230 ms there (#1872).
    pub fn take_contained_stubs(&mut self, frustum: &ScreenRectFrustum) -> Vec<String> {
        let Some(indices) = self.wire_indices.as_mut() else {
            return Vec::new();
        };
        let wires = &self.wires;
        let mut prototypes: rustc_hash::FxHashMap<*const Vec<WireModel>, Option<(f64, f64)>> =
            rustc_hash::FxHashMap::default();
        let mut owners = Vec::new();
        indices.retain(|&index| {
            let Some(wire) = wires.slot(index) else {
                return true;
            };
            let Some(stub) = wire.stub() else {
                return true;
            };
            if wire.snap_only || wire.reference_only {
                return true;
            }
            let [x0, y0, x1, y1] = wire.aabb.map(f64::from);
            if ![x0, y0, x1, y1].iter().all(|v| v.is_finite()) {
                return true;
            }
            let Some((z0, z1)) = *prototypes
                .entry(Arc::as_ptr(&stub.prototype))
                .or_insert_with(|| prototype_pickable_z(&stub.prototype))
            else {
                return true;
            };
            // The stored box is f32: grow it by its rounding, so the test
            // stays on the safe side.
            let pad = [x0, y0, x1, y1].iter().fold(0.0f64, |m, v| m.max(v.abs()))
                * f64::from(f32::EPSILON)
                * 2.0;
            let contained = frustum.aabb_contained(
                [x0 - pad, y0 - pad, z0 + stub.delta[2]],
                [x1 + pad, y1 + pad, z1 + stub.delta[2]],
            );
            if contained {
                owners.push(wire.name.to_string());
            }
            !contained
        });
        owners
    }

    /// The candidates with every block-copy stub among them expanded into
    /// the wires it stands for, so snapping and picking see each copy. With
    /// an XY query, only the wires near it are kept, the copies' and the
    /// plain ones alike, and no blank slot.
    pub fn materialize_stubs(self) -> Self {
        self.materialize_stubs_impl(None)
    }

    /// A cursor-local projected snap can discard prototype children that cannot
    /// project into the aperture. Area/window selection still expands whole copies.
    pub fn materialize_screen_snap_stubs(self) -> Self {
        let query = self.screen_query();
        self.materialize_stubs_impl(query)
    }

    fn materialize_stubs_impl(self, screen: Option<([f32; 4], Mat4, DVec3, Rectangle)>) -> Self {
        const STUB_PAR_THRESHOLD: usize = 512;
        const STUB_CHUNK_SIZE: usize = 512;

        if !self.has_stubs() {
            return self;
        }
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let source_candidates = self.len();
        if let Some(indices) = &self.wire_indices {
            // Keep plain wire slots zero-copy via a shared run table so
            // materialized candidates pay at most one run `Arc` per parallel
            // chunk instead of cloning/dropping an `Arc` and `Vec` per wire.
            let mut base_runs = match &self.wires {
                CandidateWires::Snapshot(wires) => vec![Arc::clone(wires)],
                CandidateWires::Shared(src_runs) => src_runs.runs().to_vec(),
            };
            let base_expanded_run = base_runs.len() as u32;

            let runs = if indices.len() < STUB_PAR_THRESHOLD {
                let (expanded, slots) = materialize_index_chunk(
                    indices,
                    self.query_aabb,
                    screen,
                    &self.wires,
                    base_expanded_run,
                );
                if !expanded.is_empty() {
                    base_runs.push(Arc::new(expanded));
                }
                SharedWireRuns::from_parts(base_runs, slots)
            } else {
                use crate::par::prelude::*;

                let chunk_count = indices.len().div_ceil(STUB_CHUNK_SIZE);
                let chunks: Vec<ExpandedChunk> = (0..chunk_count)
                    .into_par_iter()
                    .map(|chunk_idx| {
                        let start = chunk_idx * STUB_CHUNK_SIZE;
                        let end = (start + STUB_CHUNK_SIZE).min(indices.len());
                        materialize_index_chunk(
                            &indices[start..end],
                            self.query_aabb,
                            screen,
                            &self.wires,
                            base_expanded_run + chunk_idx as u32,
                        )
                    })
                    .collect();

                let total_slots: usize = chunks.iter().map(|(_, slots)| slots.len()).sum();
                let mut all_slots = Vec::with_capacity(total_slots);
                let empty_run = Arc::new(Vec::new());
                base_runs.reserve(chunks.len());
                for (expanded, slots) in chunks {
                    base_runs.push(if expanded.is_empty() {
                        Arc::clone(&empty_run)
                    } else {
                        Arc::new(expanded)
                    });
                    all_slots.extend_from_slice(&slots);
                }
                SharedWireRuns::from_parts(base_runs, all_slots)
            };

            let elapsed_ms = crate::perf::elapsed_ms(started);
            if elapsed_ms >= 3.0 {
                crate::perf_record!(
                    "[perf] stub-materialize {:.2}ms candidates={} expanded={} shared=true projected={}",
                    elapsed_ms,
                    source_candidates,
                    runs.len(),
                    screen.is_some(),
                );
            }
            return Self {
                wires: CandidateWires::Shared(Arc::new(runs)),
                query_aabb: self.query_aabb,
                screen_rect: self.screen_rect,
                screen_view: self.screen_view,
                whole: self.whole,
                ..Self::all(Arc::new(Vec::new()))
            };
        }

        let slot_count = self.wires.slot_count();
        let wires = if slot_count < STUB_PAR_THRESHOLD {
            materialize_unindexed_range(&self.wires, 0..slot_count, self.query_aabb)
        } else {
            use crate::par::prelude::*;

            let chunk_count = slot_count.div_ceil(STUB_CHUNK_SIZE);
            let chunks: Vec<Vec<WireModel>> = (0..chunk_count)
                .into_par_iter()
                .map(|chunk_idx| {
                    let start = chunk_idx * STUB_CHUNK_SIZE;
                    let end = (start + STUB_CHUNK_SIZE).min(slot_count);
                    materialize_unindexed_range(&self.wires, start..end, self.query_aabb)
                })
                .collect();
            let total: usize = chunks.iter().map(Vec::len).sum();
            let mut merged = Vec::with_capacity(total);
            for chunk in chunks {
                merged.extend(chunk);
            }
            merged
        };

        let elapsed_ms = crate::perf::elapsed_ms(started);
        if elapsed_ms >= 3.0 {
            crate::perf_record!(
                "[perf] stub-materialize {:.2}ms candidates={} expanded={} local_query={}",
                elapsed_ms,
                source_candidates,
                wires.len(),
                self.query_aabb.is_some(),
            );
        }
        Self {
            query_aabb: self.query_aabb,
            screen_rect: self.screen_rect,
            screen_view: self.screen_view,
            whole: self.whole,
            ..Self::all(Arc::new(wires))
        }
    }

    /// A drag can reuse the larger neighbourhood only if every nearby leaf
    /// fits. Stop inside nested INSERTs and discard the partial result.
    pub(in crate::scene) fn try_grip_neighbourhood(
        &self,
        mut count: usize,
        mut bytes: usize,
    ) -> Option<Arc<Vec<WireModel>>> {
        let mut expanded = Vec::new();
        let mut accept = |wire: &WireModel| {
            if count == 0 {
                return false;
            }
            count -= 1;
            let Some(left) = bytes.checked_sub(wire.estimated_resident_bytes()) else {
                return false;
            };
            bytes = left;
            true
        };
        for wire in self.iter() {
            if wire.stub().is_none()
                && self.query_aabb.is_some_and(|q| holds_nothing(wire) || misses_query(wire, q))
            {
                continue;
            }
            if !crate::scene::model::instance_model::try_expand_stub_selected_into(
                wire,
                self.query_aabb,
                &|_, _| None,
                &mut expanded,
                &mut accept,
            ) {
                return None;
            }
        }
        Some(Arc::new(expanded))
    }

    /// Reapply the ordinary unindexed aperture to a locally expanded
    /// drawing. Retain the same snap budgets as a fresh stub expansion.
    pub(in crate::scene) fn from_grip_neighbourhood(
        wires: Arc<Vec<WireModel>>,
        query: [f64; 4],
    ) -> Self {
        let mut candidates = Self::all_near(wires, query);
        candidates.exclude_wires(|w| holds_nothing(w) || misses_query(w, query));
        candidates
    }

    /// Leave out every wire `drop` matches, with the segments, points and
    /// triangles that belong to it.
    pub fn exclude_wires(&mut self, drop: impl Fn(&WireModel) -> bool) {
        let backing = self.wires.clone_arc();
        let dropped = |wire: u32| backing.slot(wire).is_some_and(&drop);
        match self.wire_indices.as_mut() {
            Some(indices) => indices.retain(|&wire| !dropped(wire)),
            None => {
                self.whole = true;
                self.wire_indices = Some(
                    (0..backing.slot_count() as u32)
                        .filter(|&wire| !dropped(wire))
                        .collect(),
                );
            }
        }
        fn keep<T>(
            refs: &mut Option<Vec<T>>,
            wire: impl Fn(&T) -> u32,
            dropped: impl Fn(u32) -> bool,
        ) {
            if let Some(refs) = refs.as_mut() {
                refs.retain(|item| !dropped(wire(item)));
            }
        }
        keep(&mut self.segments, |r| r.wire, dropped);
        keep(&mut self.snap_points, |r| r.wire, dropped);
        keep(&mut self.key_vertices, |r| r.wire, dropped);
        keep(&mut self.key_segments, |r| r.wire, dropped);
        keep(&mut self.fill_triangles, |r| r.wire, dropped);
        keep(&mut self.pick_triangles, |r| r.wire, dropped);
        keep(&mut self.glyphs, |r| r.wire, dropped);
    }

    pub fn extend_indexed_area(&mut self, other: Self) {
        debug_assert!(self.wires.same_source(&other.wires));

        fn append<T>(target: &mut Option<Vec<T>>, incoming: Option<Vec<T>>) {
            let (Some(target), Some(incoming)) = (target.as_mut(), incoming) else {
                return;
            };
            target.extend(incoming);
        }

        if let (Some(target), Some(incoming)) = (self.wire_indices.as_mut(), other.wire_indices) {
            target.extend(incoming);
            target.sort_unstable();
            target.dedup();
        }
        append(&mut self.segments, other.segments);
        append(&mut self.fill_triangles, other.fill_triangles);
        append(&mut self.pick_triangles, other.pick_triangles);
        append(&mut self.glyphs, other.glyphs);
    }

    pub fn extend_indexed(&mut self, other: Self) {
        debug_assert!(self.wires.same_source(&other.wires));

        fn extend<T: Ord>(target: &mut Option<Vec<T>>, incoming: Option<Vec<T>>) {
            let (Some(target), Some(incoming)) = (target.as_mut(), incoming) else {
                return;
            };
            target.extend(incoming);
            target.sort_unstable();
            target.dedup();
        }

        extend(&mut self.wire_indices, other.wire_indices);
        extend(&mut self.segments, other.segments);
        extend(&mut self.snap_points, other.snap_points);
        extend(&mut self.key_vertices, other.key_vertices);
        extend(&mut self.key_segments, other.key_segments);
        extend(&mut self.fill_triangles, other.fill_triangles);
        extend(&mut self.pick_triangles, other.pick_triangles);
        extend(&mut self.glyphs, other.glyphs);
    }
}

impl WireSource for InteractionCandidates {
    fn box_wires_only(&self) -> bool {
        self.wire_indices.is_some() && self.segments.is_none()
    }
    fn iter(&self) -> WireIter<'_> {
        self.iter()
    }

    fn len(&self) -> usize {
        self.len()
    }

    fn get(&self, index: usize) -> Option<&WireModel> {
        self.get(index)
    }

    fn segments(&self) -> Option<&[SegmentRef]> {
        self.segments()
    }

    fn snap_points(&self) -> Option<&[SnapPointRef]> {
        self.snap_points()
    }

    fn key_vertices(&self) -> Option<&[KeyVertexRef]> {
        self.key_vertices()
    }

    fn key_segments(&self) -> Option<&[KeySegmentRef]> {
        self.key_segments()
    }

    fn fill_triangles(&self) -> Option<&[TriangleRef]> {
        self.fill_triangles()
    }

    fn pick_triangles(&self) -> Option<&[TriangleRef]> {
        self.pick_triangles()
    }

    fn glyphs(&self) -> Option<&[GlyphRef]> {
        self.glyphs()
    }

    fn source_wire(&self, index: u32) -> Option<&WireModel> {
        self.source_wire(index)
    }
}



/// Expand stubs within one chunk of indexed candidate slots while keeping plain
/// slots referencing their source run directly.
fn materialize_index_chunk(
    chunk_indices: &[u32],
    query_aabb: Option<[f64; 4]>,
    screen: Option<([f32; 4], Mat4, DVec3, Rectangle)>,
    wires: &CandidateWires,
    expanded_run_id: u32,
) -> (Vec<WireModel>, Vec<(u32, u32)>) {
    let mut expanded = Vec::new();
    let mut slots = Vec::with_capacity(chunk_indices.len());
    for &slot in chunk_indices {
        let resolved = match wires {
            CandidateWires::Snapshot(src) => src.get(slot as usize).map(|wire| (wire, (0, slot))),
            CandidateWires::Shared(src_runs) => src_runs.slot_ref(slot).and_then(|(run_id, idx)| {
                src_runs
                    .runs()
                    .get(run_id as usize)
                    .and_then(|run| run.get(idx as usize))
                    .map(|wire| (wire, (run_id, idx)))
            }),
        };
        let Some((wire, plain_slot)) = resolved else {
            continue;
        };
        if wire.stub().is_some() {
            let start = expanded.len() as u32;
            crate::scene::model::instance_model::expand_stub_selected_into(
                wire,
                query_aabb,
                &|prototype, offset| {
                    let query = screen?;
                    if let Some(index) = prototype_screen_index(prototype) {
                        return Some(index.query(query, offset));
                    }
                    let (rect, view, eye, bounds) = query;
                    let frustum = ScreenRectFrustum::new(rect, view, eye - DVec3::from_array(offset), bounds);
                    let mut nested = rustc_hash::FxHashMap::default();
                    Some(prototype.iter().enumerate().filter_map(|(index, wire)| {
                        let inside = prototype_wire_bounds(wire, &mut nested).is_none_or(|aabb| {
                            frustum.aabb_intersects([aabb[0], aabb[1], aabb[2]], [aabb[3], aabb[4], aabb[5]])
                        });
                        inside.then_some(index)
                    }).collect())
                },
                &mut expanded,
            );
            for idx in start..expanded.len() as u32 {
                slots.push((expanded_run_id, idx));
            }
        } else {
            slots.push(plain_slot);
        }
    }
    (expanded, slots)
}

/// Expand stubs across an unindexed slot range, dropping blank or off-query
/// plain wires that the caller's XY aperture cannot hit.
fn materialize_unindexed_range(
    wires: &CandidateWires,
    range: std::ops::Range<usize>,
    query_aabb: Option<[f64; 4]>,
) -> Vec<WireModel> {
    let mut out = Vec::with_capacity(range.len());
    for slot in range {
        let Some(wire) = wires.slot(slot as u32) else {
            continue;
        };
        if wire.stub().is_none()
            && query_aabb.is_some_and(|query| holds_nothing(wire) || misses_query(wire, query))
        {
            continue;
        }
        crate::scene::model::instance_model::expand_stub_near_into(wire, query_aabb, &mut out);
    }
    out
}
