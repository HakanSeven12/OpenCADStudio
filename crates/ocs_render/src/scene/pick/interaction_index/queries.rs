//! What the index answers: the wires and features near a cursor or an area.

use super::*;

impl InteractionIndex {
    pub fn pick_radius_px(
        &self,
        base_radius_px: f32,
        viewport_height_px: f32,
        include_line_weight: bool,
    ) -> f32 {
        let radius =
            base_radius_px.max(self.max_marker_radius_fraction * viewport_height_px.max(0.0));
        if include_line_weight {
            radius.max(self.max_line_half_width_px)
        } else {
            radius
        }
    }

    fn queried_wire_keys(
        &self,
        indices: impl IntoIterator<Item = u32>,
        include_screen_unbounded: bool,
    ) -> Vec<(u64, u32)> {
        let screen_unbounded: &[u32] = if include_screen_unbounded {
            &self.screen_unbounded_wires
        } else {
            &[]
        };
        self.wire_keys(
            indices.into_iter()
                .chain(self.unbounded_wires.iter().copied())
                .chain(screen_unbounded.iter().copied()),
        )
    }

    fn wire_keys(&self, indices: impl IntoIterator<Item = u32>) -> Vec<(u64, u32)> {
        let mut keys: Vec<(u64, u32)> = indices.into_iter()
            .filter_map(|index| {
                self.wire_handles
                    .get(index as usize)
                    .copied()
                    .flatten()
                    .zip(self.wire_ordinals.get(index as usize).copied().flatten())
            })
            .collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }

    pub fn query_wire_keys_xy(&self, aabb: [f64; 4]) -> Vec<(u64, u32)> {
        self.queried_wire_keys(self.wires.query_xy(aabb), false)
    }

    pub fn query_pick_wire_keys_xy(&self, aabb: [f64; 4]) -> Vec<(u64, u32)> {
        self.queried_wire_keys(self.wires.query_xy_unordered(aabb), true)
    }

    pub fn query_wire_keys_screen(
        &self,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> Vec<(u64, u32)> {
        self.queried_wire_keys(
            self.wires.query_screen(screen_rect, view_rot, eye, bounds),
            true,
        )
    }

    pub fn snap_candidate_parts_xy(
        &self,
        aabb: [f64; 4],
        category: SnapQueryCategory,
    ) -> SnapCandidateParts {
        let mut wire_indices = if category.includes_general_wires() {
            self.wires.query_xy(aabb)
        } else {
            // The live preview consumes only the discrete feature indexes
            // below. Querying the general wire BVH here also returns thousands
            // of broad-phase wires that have no snap feature in the aperture.
            self.stub_wires.query_xy(aabb)
        };
        if category.includes_general_wires() {
            wire_indices.extend_from_slice(&self.unbounded_wires);
        } else {
            wire_indices.extend_from_slice(&self.unbounded_stubs);
        }
        let segments = if category.includes_continuous_segments() {
            self.segments.query_xy(aabb)
        } else {
            Vec::new()
        };
        let snap_points = self.snap_points.query_xy(aabb);
        let key_vertices = self.key_vertices.query_xy(aabb);
        let key_segments = self.key_segments.query_xy(aabb);
        wire_indices.extend(segments.iter().map(|reference| reference.wire));
        wire_indices.extend(snap_points.iter().map(|reference| reference.wire));
        wire_indices.extend(key_vertices.iter().map(|reference| reference.wire));
        wire_indices.extend(key_segments.iter().map(|reference| reference.wire));
        wire_indices.sort_unstable();
        wire_indices.dedup();
        SnapCandidateParts {
            wire_indices,
            segments,
            snap_points,
            key_vertices,
            key_segments,
        }
    }

    pub fn snap_candidate_parts_screen(
        &self,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        category: SnapQueryCategory,
    ) -> SnapCandidateParts {
        let mut wire_indices = if category.includes_general_wires() {
            self.wires.query_screen(screen_rect, view_rot, eye, bounds)
        } else {
            self.stub_wires.query_screen(screen_rect, view_rot, eye, bounds)
        };
        // Screen-sized point markers are needed by entity picking, but adding
        // every such marker to an OSNAP query turns a local cursor query into
        // a scan of thousands of unrelated POINT entities. Their actual snap
        // features are queried independently below.
        if category.includes_general_wires() {
            wire_indices.extend_from_slice(&self.unbounded_wires);
        } else {
            wire_indices.extend_from_slice(&self.unbounded_stubs);
        }
        let segments = if category.includes_continuous_segments() {
            self.segments
                .query_screen(screen_rect, view_rot, eye, bounds)
        } else {
            Vec::new()
        };
        let snap_points = self
            .snap_points
            .query_screen(screen_rect, view_rot, eye, bounds);
        let key_vertices = self
            .key_vertices
            .query_screen(screen_rect, view_rot, eye, bounds);
        let key_segments = self
            .key_segments
            .query_screen(screen_rect, view_rot, eye, bounds);
        wire_indices.extend(segments.iter().map(|reference| reference.wire));
        wire_indices.extend(snap_points.iter().map(|reference| reference.wire));
        wire_indices.extend(key_vertices.iter().map(|reference| reference.wire));
        wire_indices.extend(key_segments.iter().map(|reference| reference.wire));
        wire_indices.sort_unstable();
        wire_indices.dedup();
        SnapCandidateParts {
            wire_indices,
            segments,
            snap_points,
            key_vertices,
            key_segments,
        }
    }

    pub fn snap_candidate_keys(&self, parts: &SnapCandidateParts) -> Vec<(u64, u32)> {
        // Snap parts already contain the appropriate unbounded extension for
        // their category. Reintroducing every unbounded wire here defeats the
        // discrete preview's local feature query on an edited drawing.
        self.wire_keys(parts.wire_indices.iter().copied())
    }

    fn snap_candidates_from_parts(
        wires: CandidateWires,
        parts: SnapCandidateParts,
        query_aabb: Option<[f64; 4]>,
        screen: Option<([f32; 4], Mat4, DVec3, Rectangle)>,
    ) -> InteractionCandidates {
        InteractionCandidates {
            wires,
            wire_indices: Some(parts.wire_indices),
            segments: Some(parts.segments),
            snap_points: Some(parts.snap_points),
            key_vertices: Some(parts.key_vertices),
            key_segments: Some(parts.key_segments),
            fill_triangles: None,
            pick_triangles: None,
            glyphs: None,
            query_aabb,
            screen_rect: screen.map(|value| value.0),
            screen_view: screen.map(|(_, view, eye, bounds)| (view, eye, bounds)),
            whole: false,
        }
    }

    pub fn query_snap_xy_with_category(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        category: SnapQueryCategory,
    ) -> InteractionCandidates {
        Self::snap_candidates_from_parts(
            CandidateWires::Snapshot(wires),
            self.snap_candidate_parts_xy(aabb, category),
            Some(aabb),
            None,
        )
    }

    pub fn query_remapped_snap_xy_from_parts_with_category(
        &self,
        wires: Arc<SharedWireRuns>,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
        parts: SnapCandidateParts,
        aabb: [f64; 4],
        category: SnapQueryCategory,
    ) -> InteractionCandidates {
        let mut cache = self.slot_remap_cache(slots);
        let parts = SnapCandidateParts {
            wire_indices: self.remap_wire_indices(
                parts.wire_indices,
                &mut cache,
                category.includes_general_wires(),
                false,
            ),
            segments: Self::remap_refs(
                parts.segments,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            snap_points: Self::remap_refs(
                parts.snap_points,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            key_vertices: Self::remap_refs(
                parts.key_vertices,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            key_segments: Self::remap_refs(
                parts.key_segments,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
        };
        Self::snap_candidates_from_parts(CandidateWires::Shared(wires), parts, Some(aabb), None)
    }

    pub fn query_snap_screen_with_category(
        &self,
        wires: Arc<Vec<WireModel>>,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        category: SnapQueryCategory,
    ) -> InteractionCandidates {
        Self::snap_candidates_from_parts(
            CandidateWires::Snapshot(wires),
            self.snap_candidate_parts_screen(screen_rect, view_rot, eye, bounds, category),
            None,
            Some((screen_rect, view_rot, eye, bounds)),
        )
    }

    pub fn query_remapped_snap_screen_from_parts_with_category(
        &self,
        wires: Arc<SharedWireRuns>,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
        parts: SnapCandidateParts,
        screen_rect: [f32; 4],
        view: PaneView,
        category: SnapQueryCategory,
    ) -> InteractionCandidates {
        let PaneView { bounds, view_rot, eye } = view;
        let mut cache = self.slot_remap_cache(slots);
        let parts = SnapCandidateParts {
            wire_indices: self.remap_wire_indices(
                parts.wire_indices,
                &mut cache,
                category.includes_general_wires(),
                category.includes_general_wires(),
            ),
            segments: Self::remap_refs(
                parts.segments,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            snap_points: Self::remap_refs(
                parts.snap_points,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            key_vertices: Self::remap_refs(
                parts.key_vertices,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
            key_segments: Self::remap_refs(
                parts.key_segments,
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            ),
        };
        Self::snap_candidates_from_parts(
            CandidateWires::Shared(wires),
            parts,
            None,
            Some((screen_rect, view_rot, eye, bounds)),
        )
    }

    fn slot_remap_cache<'a>(
        &'a self,
        slots: &'a rustc_hash::FxHashMap<(u64, u32), u32>,
    ) -> SlotRemapCache<'a> {
        SlotRemapCache::new(self, slots)
    }

    pub(super) fn remap_wire_index(
        &self,
        index: u32,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
    ) -> Option<u32> {
        let handle = self.wire_handles.get(index as usize).copied().flatten()?;
        let ordinal = self.wire_ordinals.get(index as usize).copied().flatten()?;
        slots.get(&(handle, ordinal)).copied()
    }

    fn remap_wire_indices(
        &self,
        mut indices: Vec<u32>,
        cache: &mut SlotRemapCache<'_>,
        include_unbounded: bool,
        include_screen_unbounded: bool,
    ) -> Vec<u32> {
        if include_unbounded {
            indices.extend_from_slice(&self.unbounded_wires);
        }
        if include_screen_unbounded {
            indices.extend_from_slice(&self.screen_unbounded_wires);
        }
        let mut write = 0usize;
        for read in 0..indices.len() {
            if let Some(mapped) = cache.resolve(indices[read]) {
                indices[write] = mapped;
                write += 1;
            }
        }
        indices.truncate(write);
        indices.sort_unstable();
        indices.dedup();
        indices
    }

    fn remap_refs<T>(
        mut values: Vec<T>,
        cache: &mut SlotRemapCache<'_>,
        wire_of: impl Fn(&T) -> u32,
        set_wire: impl Fn(&mut T, u32),
    ) -> Vec<T> {
        values.retain_mut(|value| {
            let Some(wire) = cache.resolve(wire_of(value)) else {
                return false;
            };
            set_wire(value, wire);
            true
        });
        values
    }

    pub fn query_remapped_xy_area(
        &self,
        wires: Arc<SharedWireRuns>,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
        aabb: [f64; 4],
        include_point_markers: bool,
    ) -> InteractionCandidates {
        let mut cache = self.slot_remap_cache(slots);
        InteractionCandidates {
            wires: CandidateWires::Shared(wires),
            wire_indices: Some(self.remap_wire_indices(
                self.wires.query_xy_unordered(aabb),
                &mut cache,
                true,
                include_point_markers,
            )),
            segments: Some(Self::remap_refs(
                self.segments.query_xy_selection(aabb, include_point_markers),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: Some(Self::remap_refs(
                self.fill_triangles.query_xy_selection(aabb, include_point_markers),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            pick_triangles: Some(Self::remap_refs(
                self.pick_triangles.query_xy_selection(aabb, include_point_markers),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            glyphs: Some(Self::remap_refs(
                self.glyphs.query_xy_selection(aabb, include_point_markers),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            query_aabb: Some(aabb),
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn query_remapped_xy(
        &self,
        wires: Arc<SharedWireRuns>,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
        aabb: [f64; 4],
    ) -> InteractionCandidates {
        let mut cache = self.slot_remap_cache(slots);
        InteractionCandidates {
            wires: CandidateWires::Shared(wires),
            wire_indices: Some(self.remap_wire_indices(
                self.wires.query_xy(aabb),
                &mut cache,
                true,
                false,
            )),
            segments: Some(Self::remap_refs(
                self.segments.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            snap_points: Some(Self::remap_refs(
                self.snap_points.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            key_vertices: Some(Self::remap_refs(
                self.key_vertices.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            key_segments: Some(Self::remap_refs(
                self.key_segments.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            fill_triangles: Some(Self::remap_refs(
                self.fill_triangles.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            pick_triangles: Some(Self::remap_refs(
                self.pick_triangles.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            glyphs: Some(Self::remap_refs(
                self.glyphs.query_xy(aabb),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            query_aabb: Some(aabb),
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn query_remapped_screen(
        &self,
        wires: Arc<SharedWireRuns>,
        slots: &rustc_hash::FxHashMap<(u64, u32), u32>,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> InteractionCandidates {
        let mut cache = self.slot_remap_cache(slots);
        InteractionCandidates {
            wires: CandidateWires::Shared(wires),
            wire_indices: Some(self.remap_wire_indices(
                self.wires.query_screen(screen_rect, view_rot, eye, bounds),
                &mut cache,
                true,
                true,
            )),
            segments: Some(Self::remap_refs(
                self.segments
                    .query_screen(screen_rect, view_rot, eye, bounds),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: Some(Self::remap_refs(
                self.fill_triangles
                    .query_screen(screen_rect, view_rot, eye, bounds),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            pick_triangles: Some(Self::remap_refs(
                self.pick_triangles
                    .query_screen(screen_rect, view_rot, eye, bounds),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            glyphs: Some(Self::remap_refs(
                self.glyphs.query_screen(screen_rect, view_rot, eye, bounds),
                &mut cache,
                |value| value.wire,
                |value, wire| value.wire = wire,
            )),
            query_aabb: None,
            screen_rect: Some(screen_rect),
            screen_view: Some((view_rot, eye, bounds)),
            whole: false,
        }
    }

    pub fn query_xy_area(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
    ) -> InteractionCandidates {
        self.query_xy_selection(wires, aabb, false)
    }

    /// Variant of [`Self::query_xy_area`] / [`Self::query_xy_selection`] for
    /// callers that immediately call `materialize_stubs`: if any queried wire
    /// is a stub, `materialize_stubs` discards all primitive reference lists,
    /// so we skip building them.
    pub fn query_xy_selection_for_materialize(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        include_point_markers: bool,
    ) -> InteractionCandidates {
        self.query_xy_selection_inner(wires, aabb, include_point_markers, true)
    }

    /// A box tests whole entity wires, so it does not need a materialized list
    /// of every segment inside the box.
    pub fn query_xy_box_wires(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
    ) -> InteractionCandidates {
        let mut wire_indices = self.box_anonymous_wires.query_xy_unordered(aabb);
        for handle in self.box_entities.query_xy_unordered(aabb) {
            if let Some(range) = self.box_entity_ranges.get(&handle) {
                wire_indices.extend_from_slice(&self.box_wire_indices[range.clone()]);
            }
        }
        wire_indices.extend_from_slice(&self.unbounded_wires);
        for &wire in &self.unbounded_wires {
            if let Some(handle) = self.wire_handles[wire as usize] {
                if let Some(range) = self.box_entity_ranges.get(&handle) {
                    wire_indices.extend_from_slice(&self.box_wire_indices[range.clone()]);
                }
            }
        }
        wire_indices.sort_unstable();
        wire_indices.dedup();
        InteractionCandidates {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: Some(wire_indices),
            segments: None,
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: None,
            pick_triangles: None,
            glyphs: None,
            query_aabb: Some(aabb),
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn query_xy_selection(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        include_point_markers: bool,
    ) -> InteractionCandidates {
        self.query_xy_selection_inner(wires, aabb, include_point_markers, false)
    }

    fn query_xy_selection_inner(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        include_point_markers: bool,
        skip_refs_if_stubbed: bool,
    ) -> InteractionCandidates {
        let mut wire_indices = self.wires.query_xy_unordered(aabb);
        wire_indices.extend_from_slice(&self.unbounded_wires);
        if include_point_markers {
            wire_indices.extend_from_slice(&self.screen_unbounded_wires);
        }
        wire_indices.sort_unstable();
        wire_indices.dedup();
        if skip_refs_if_stubbed
            && wire_indices
                .iter()
                .any(|&idx| wires.get(idx as usize).is_some_and(|w| w.stub().is_some()))
        {
            return InteractionCandidates {
                wires: CandidateWires::Snapshot(wires),
                wire_indices: Some(wire_indices),
                segments: None,
                snap_points: None,
                key_vertices: None,
                key_segments: None,
                fill_triangles: None,
                pick_triangles: None,
                glyphs: None,
                query_aabb: Some(aabb),
                screen_rect: None,
                screen_view: None,
                whole: false,
            };
        }
        let (segments, ((fill_triangles, pick_triangles), glyphs)) = crate::par::join(
            || self.segments.query_xy_selection(aabb, include_point_markers),
            || {
                crate::par::join(
                    || {
                        crate::par::join(
                            || {
                                self.fill_triangles
                                    .query_xy_selection(aabb, include_point_markers)
                            },
                            || {
                                self.pick_triangles
                                    .query_xy_selection(aabb, include_point_markers)
                            },
                        )
                    },
                    || self.glyphs.query_xy_selection(aabb, include_point_markers),
                )
            },
        );
        InteractionCandidates {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: Some(wire_indices),
            segments: Some(segments),
            snap_points: None,
            key_vertices: None,
            key_segments: None,
            fill_triangles: Some(fill_triangles),
            pick_triangles: Some(pick_triangles),
            glyphs: Some(glyphs),
            query_aabb: Some(aabb),
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn query_xy(&self, wires: Arc<Vec<WireModel>>, aabb: [f64; 4]) -> InteractionCandidates {
        self.query_xy_inner(wires, aabb, false)
    }

    /// Variant of [`Self::query_xy`] for callers that immediately call
    /// `materialize_stubs`: skips building primitive reference lists whenever
    /// any queried wire slot carries a stub, since stub expansion drops them.
    pub fn query_xy_for_materialize(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
    ) -> InteractionCandidates {
        self.query_xy_inner(wires, aabb, true)
    }

    fn query_xy_inner(
        &self,
        wires: Arc<Vec<WireModel>>,
        aabb: [f64; 4],
        skip_refs_if_stubbed: bool,
    ) -> InteractionCandidates {
        let mut wire_indices = self.wires.query_xy(aabb);
        wire_indices.extend_from_slice(&self.unbounded_wires);
        wire_indices.sort_unstable();
        wire_indices.dedup();
        if skip_refs_if_stubbed
            && wire_indices
                .iter()
                .any(|&idx| wires.get(idx as usize).is_some_and(|w| w.stub().is_some()))
        {
            return InteractionCandidates {
                wires: CandidateWires::Snapshot(wires),
                wire_indices: Some(wire_indices),
                segments: None,
                snap_points: None,
                key_vertices: None,
                key_segments: None,
                fill_triangles: None,
                pick_triangles: None,
                glyphs: None,
                query_aabb: Some(aabb),
                screen_rect: None,
                screen_view: None,
                whole: false,
            };
        }
        InteractionCandidates {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: Some(wire_indices),
            segments: Some(self.segments.query_xy(aabb)),
            snap_points: Some(self.snap_points.query_xy(aabb)),
            key_vertices: Some(self.key_vertices.query_xy(aabb)),
            key_segments: Some(self.key_segments.query_xy(aabb)),
            fill_triangles: Some(self.fill_triangles.query_xy(aabb)),
            pick_triangles: Some(self.pick_triangles.query_xy(aabb)),
            glyphs: Some(self.glyphs.query_xy(aabb)),
            query_aabb: Some(aabb),
            screen_rect: None,
            screen_view: None,
            whole: false,
        }
    }

    pub fn query_screen(
        &self,
        wires: Arc<Vec<WireModel>>,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> InteractionCandidates {
        self.query_screen_with_features(wires, screen_rect, view_rot, eye, bounds, true)
    }

    pub(in crate::scene) fn query_pick_screen(
        &self,
        wires: Arc<Vec<WireModel>>,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
    ) -> InteractionCandidates {
        self.query_screen_with_features(wires, screen_rect, view_rot, eye, bounds, false)
    }

    fn query_screen_with_features(
        &self,
        wires: Arc<Vec<WireModel>>,
        screen_rect: [f32; 4],
        view_rot: Mat4,
        eye: DVec3,
        bounds: Rectangle,
        include_snap: bool,
    ) -> InteractionCandidates {
        let perf = crate::perf::enabled();
        let t_total = perf.then(iced::time::Instant::now);
        let mut stages = String::new();
        let mut timed = |name: &str, started: Option<iced::time::Instant>, found: usize| {
            if let Some(started) = started {
                use std::fmt::Write;
                let _ = write!(stages, " {name}={:.1}/{found}", started.elapsed().as_secs_f64() * 1000.0);
            }
        };
        let t = perf.then(iced::time::Instant::now);
        let mut wire_indices = self.wires.query_screen(screen_rect, view_rot, eye, bounds);
        wire_indices.extend_from_slice(&self.unbounded_wires);
        wire_indices.extend_from_slice(&self.screen_unbounded_wires);
        wire_indices.sort_unstable();
        wire_indices.dedup();
        timed("wires", t, wire_indices.len());
        let t = perf.then(iced::time::Instant::now);
        let segments = self.segments.query_screen(screen_rect, view_rot, eye, bounds);
        timed("segments", t, segments.len());
        let t = perf.then(iced::time::Instant::now);
        let snap_points = include_snap.then(|| self.snap_points.query_screen(screen_rect, view_rot, eye, bounds));
        timed("snaps", t, snap_points.as_ref().map_or(0, Vec::len));
        let t = perf.then(iced::time::Instant::now);
        let key_vertices = include_snap.then(|| self.key_vertices.query_screen(screen_rect, view_rot, eye, bounds));
        timed("keyv", t, key_vertices.as_ref().map_or(0, Vec::len));
        let t = perf.then(iced::time::Instant::now);
        let key_segments = include_snap.then(|| self.key_segments.query_screen(screen_rect, view_rot, eye, bounds));
        timed("keys", t, key_segments.as_ref().map_or(0, Vec::len));
        let t = perf.then(iced::time::Instant::now);
        let fill_triangles = self.fill_triangles.query_screen(screen_rect, view_rot, eye, bounds);
        timed("fills", t, fill_triangles.len());
        let t = perf.then(iced::time::Instant::now);
        let pick_triangles = self.pick_triangles.query_screen(screen_rect, view_rot, eye, bounds);
        timed("picks", t, pick_triangles.len());
        let t = perf.then(iced::time::Instant::now);
        let glyphs = self.glyphs.query_screen(screen_rect, view_rot, eye, bounds);
        timed("glyphs", t, glyphs.len());
        if crate::perf::elapsed_ms(t_total) >= 10.0 {
            crate::perf_record!("[perf] index-query-screen{stages}");
        }
        InteractionCandidates {
            wires: CandidateWires::Snapshot(wires),
            wire_indices: Some(wire_indices),
            segments: Some(segments),
            snap_points,
            key_vertices,
            key_segments,
            fill_triangles: Some(fill_triangles),
            pick_triangles: Some(pick_triangles),
            glyphs: Some(glyphs),
            query_aabb: None,
            screen_rect: Some(screen_rect),
            screen_view: Some((view_rot, eye, bounds)),
            whole: false,
        }
    }
}
