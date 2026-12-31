//! What model space reaches: the block it is, its extents, and the views fitted
//! to them.

use super::*;

/// Mirrors `cache::block_cache::SANE_EXTENT` — wire coords past this magnitude
/// are treated as corruption rather than precision-relevant geometry.
const CLUSTER_SANE_EXTENT: f64 = 1.0e8;

/// MSPACE-membership prep shared by the world-offset centroid scan.
///
/// The filter here MUST agree with `belongs_to_visible_block` (the
/// render-time filter): if rendering treats an entity as MSPACE but we skip
/// it here, our offset misses on-screen geometry and direct WCS-coordinate
/// wires drag f32 precision to its knees. Conversely, including block-defn
/// entities the render path drops would pull the centroid toward block-local
/// origins.
pub(super) struct OffsetPrep {
    /// `Some` when the model BlockRecord enumerates its entities; the offset
    /// scan uses this set directly. `None` falls back to the legacy
    /// permissive owner-based interpretation.
    mspace_set: Option<rustc_hash::FxHashSet<Handle>>,
    any_enumerated: bool,
    owned_by_other_block: rustc_hash::FxHashSet<Handle>,
}

pub(super) fn offset_prep(doc: &document::Document, model_block: Handle) -> OffsetPrep {
    let model_br = doc.block_records.iter().find(|br| br.handle == model_block);
    let mspace_set: Option<rustc_hash::FxHashSet<Handle>> = model_br
        .filter(|br| !br.entity_handles.is_empty())
        .map(|br| br.entity_handles.iter().copied().collect());
    let any_enumerated = doc
        .block_records
        .iter()
        .any(|br| !br.entity_handles.is_empty());
    let owned_by_other_block: rustc_hash::FxHashSet<Handle> = if mspace_set.is_none() {
        doc.block_records
            .iter()
            .filter(|br| br.handle != model_block)
            .flat_map(|br| br.entity_handles.iter().copied())
            .collect()
    } else {
        rustc_hash::FxHashSet::default()
    };
    OffsetPrep {
        mspace_set,
        any_enumerated,
        owned_by_other_block,
    }
}

/// Per-entity centroid for the world-offset scan, or `None` if the entity is
/// not MSPACE geometry / has no usable bbox. Single-outlier-robust because
/// the caller takes the median of these per-entity centroids rather than a
/// global min/max midpoint.
pub(super) fn offset_centroid(e: &EntityType, model_block: Handle, prep: &OffsetPrep) -> Option<[f64; 3]> {
    let c = e.common();
    let h = c.handle;
    let include = if let Some(ref set) = prep.mspace_set {
        set.contains(&h)
    } else if c.owner_handle == model_block {
        true
    } else if !c.owner_handle.is_null() || prep.owned_by_other_block.contains(&h) {
        false
    } else {
        // owner null + h not enumerated by any block: legacy permissive
        // when no block enumerated at all, strict drop otherwise (same
        // as belongs_to_visible_block).
        !prep.any_enumerated
    };
    if !include {
        return None;
    }
    // Skip block-defn sentinels and AttributeDefinition — same as
    // cache::block_cache::build_defn. Their bboxes don't represent drawable
    // MSPACE geometry.
    if matches!(
        e,
        EntityType::Block(_) | EntityType::BlockEnd(_) | EntityType::AttributeDefinition(_)
    ) {
        return None;
    }
    let (bmin, bmax) = match e {
        EntityType::Insert(ins) => (ins.insert_point, ins.insert_point),
        _ => {
            let bb = e.as_entity().bounding_box();
            (bb.min, bb.max)
        }
    };
    // Empty-entity placeholder (Polyline/Hatch/Spline/Mesh with no
    // vertices). Including these would pull the centroid toward origin
    // and destroy precision on UTM-authored content.
    if bmin.x == 0.0
        && bmin.y == 0.0
        && bmin.z == 0.0
        && bmax.x == 0.0
        && bmax.y == 0.0
        && bmax.z == 0.0
    {
        return None;
    }
    let cx = (bmin.x + bmax.x) * 0.5;
    let cy = (bmin.y + bmax.y) * 0.5;
    let cz = (bmin.z + bmax.z) * 0.5;
    if !cx.is_finite() || !cy.is_finite() || !cz.is_finite() {
        return None;
    }
    if cx.abs() > CLUSTER_SANE_EXTENT || cy.abs() > CLUSTER_SANE_EXTENT {
        return None;
    }
    Some([cx, cy, cz])
}

/// Pick the model-space precision-preserving offset and the `fit_all`
/// outlier-rejection limit from the collected per-entity `centers`.
///
/// Prefers the entity-centroid median; cross-checks against header
/// `$EXTMIN/$EXTMAX` only as a fallback when the entity scan found nothing.
/// `centers` is gathered by the caller's single entity walk (see
/// [`build_derived_caches`]) so no separate AABB pass is needed.
/// Returns `(center, half_span)` of the dense entity cluster. The center is the
/// median of entity centroids — robust against a second, far cluster (e.g. a
/// small-coordinate legend beside a UTM survey), unlike the raw extents centre
/// which would land in the empty gap between them.
pub(super) fn cluster_extent_from_centers(
    centers: Vec<[f64; 3]>,
    header: &document::document::HeaderVariables,
) -> ([f64; 2], f32) {
    const SANE_EXTENT: f64 = CLUSTER_SANE_EXTENT;
    let entity_ok = !centers.is_empty();

    // 95th-percentile distance from the median × 2 gives the half-span of the
    // dense cluster while leaving room for legitimate outliers (sparse leaders,
    // dimensions, scattered annotations).
    let median = |v: &mut Vec<f64>| -> f64 {
        v.sort_by(|a, b| a.total_cmp(b));
        v[v.len() / 2]
    };
    let percentile = |v: &mut Vec<f64>, frac: f64| -> f64 {
        v.sort_by(|a, b| a.total_cmp(b));
        let i = ((v.len() as f64 - 1.0) * frac).round() as usize;
        v[i]
    };
    let (ecenter, espan_max) = if entity_ok {
        let mut xs: Vec<f64> = centers.iter().map(|c| c[0]).collect();
        let mut ys: Vec<f64> = centers.iter().map(|c| c[1]).collect();
        let mx = median(&mut xs);
        let my = median(&mut ys);
        let mut dx: Vec<f64> = centers.iter().map(|c| (c[0] - mx).abs()).collect();
        let mut dy: Vec<f64> = centers.iter().map(|c| (c[1] - my).abs()).collect();
        let p95 = percentile(&mut dx, 0.95).max(percentile(&mut dy, 0.95));
        ([mx, my], (p95 * 2.0).max(1.0) as f32)
    } else {
        ([0.0, 0.0], 0.0)
    };

    // ── Header extents (fallback only) ───────────────────────────────────
    let hmin = header.model_space_extents_min;
    let hmax = header.model_space_extents_max;
    let header_ok = hmin.x < hmax.x
        && hmin.y < hmax.y
        && hmin.x.abs() < SANE_EXTENT
        && hmax.x.abs() < SANE_EXTENT
        && hmin.y.abs() < SANE_EXTENT
        && hmax.y.abs() < SANE_EXTENT;

    // Geometry reaches the GPU as absolute coordinates (the double-single
    // relative-to-eye path keeps it precise at UTM scale), so only the
    // cluster span — for camera fit and cull — is derived from the content.
    if entity_ok {
        (ecenter, espan_max)
    } else if header_ok {
        let hw = ((hmax.x - hmin.x) * 0.5) as f32;
        let hh = ((hmax.y - hmin.y) * 0.5) as f32;
        let hz = ((hmax.z - hmin.z) * 0.5).max(1.0) as f32;
        let hcenter = [(hmin.x + hmax.x) * 0.5, (hmin.y + hmax.y) * 0.5];
        (hcenter, hw.max(hh).max(hz) * 10.0)
    } else {
        ([0.0, 0.0], 1e9_f32)
    }
}

impl Scene {
    /// `doc(hidden)` public only so `benches/model_space_handle_lookup.rs`
    /// can time the real production lookup.
    #[doc(hidden)]
    pub fn model_space_block_handle(&self) -> Handle {
        let key = (
            self.epochs.geometry_epoch,
            self.epochs.layout_epoch,
            self.session.document.objects.len(),
        );
        if let Some((geometry, layout, objects, handle)) = self.caches.model_space_block_cache.get() {
            if (geometry, layout, objects) == key {
                return handle;
            }
        }
        let handle = self.resolve_model_space_block_handle();
        self.caches.model_space_block_cache
            .set(Some((key.0, key.1, key.2, handle)));
        handle
    }

    fn resolve_model_space_block_handle(&self) -> Handle {
        // Primary: Layout object's block_record (DWG reader sets this).
        if let Some(h) = self.session.document.objects.values().find_map(|obj| {
            if let ObjectType::Layout(l) = obj {
                if l.name == "Model" && !l.block_record.is_null() {
                    Some(l.block_record)
                } else {
                    None
                }
            } else {
                None
            }
        }) {
            return h;
        }
        // Fallback for DXF files: conventional block-record name.
        self.session.document
            .block_records
            .get("*Model_Space")
            .map(|br| br.handle)
            .unwrap_or(Handle::NULL)
    }

    /// Compute the axis-aligned bounding box of all model-space entities.
    /// Result is epoch-cached so repeated ZOOM E / auto-fit calls are O(1).
    pub fn model_space_extents(&self) -> Option<(glam::DVec3, glam::DVec3)> {
        {
            let cached = *self.caches.model_extents_cache.borrow();
            if let Some((epoch, ext)) = cached {
                if epoch == self.epochs.geometry_epoch || self.model_space_unchanged_since(epoch) {
                    if let Some((e, _)) = self.caches.model_extents_cache.borrow_mut().as_mut() {
                        *e = self.epochs.geometry_epoch;
                    }
                    return ext;
                }
            }
        }
        // Measured from a resident set that is already up to date, patched per
        // edited entity: this runs from view() and every viewport camera, and
        // used to tessellate the whole model (or refold every wire) on the UI
        // thread after each edit. Until a set has caught up (the frame that
        // patches it comes after view()), the previous extents serve; they
        // only frame depth and grids.
        let result = match self.compute_model_space_extents(false) {
            Some(result) => result,
            None => {
                if let Some((_, previous)) = *self.caches.model_extents_cache.borrow() {
                    return previous;
                }
                self.compute_model_space_extents(true).flatten()
            }
        };
        *self.caches.model_extents_cache.borrow_mut() = Some((self.epochs.geometry_epoch, result));
        result
    }

    /// The AABB centre of the current selection, in absolute world coordinates
    /// (same space as `Camera::target`) — the point the 3D view orbits around
    /// when something is selected. `None` keeps the current camera target as
    /// the orbit centre. (#229)
    pub fn orbit_pivot(&self) -> Option<glam::DVec3> {
        self.navigation_selection_bounds()
            .map(|(min, max)| (min + max) * 0.5)
    }

    pub fn navigation_selection_bounds(&self) -> Option<(glam::DVec3, glam::DVec3)> {
        if self.session.selection_set.selected.is_empty() {
            return None;
        }
        let model_view = self.session.current_layout == "Model" || self.session.active_viewport.is_some();
        let block = if self.session.active_viewport.is_some() {
            self.model_space_block_handle()
        } else {
            self.current_layout_block_handle()
        };
        let scale = if model_view {
            crate::scene::annotative::scale_handle_by_name(
                &self.session.document,
                &self.session.document.header.current_annotation_scale,
            )
        } else {
            self.session.paper_annotation_scale_handle()
        };
        let wires = self.wires_for_block_culled(
            block,
            None,
            None,
            None,
            None,
            scale,
            self.annotation_all_visible(),
            None,
            Some(&self.session.selection_set.selected),
        );
        let mut min = glam::DVec3::splat(f64::INFINITY);
        let mut max = glam::DVec3::splat(f64::NEG_INFINITY);
        let mut any = false;
        let mut include = |point: glam::DVec3| {
            if point.is_finite() {
                min = min.min(point);
                max = max.max(point);
                any = true;
            }
        };
        for wire in &wires {
            let Some(h) = Self::handle_from_wire_name(&wire.name) else {
                continue;
            };
            if !self.session.selection_set.selected.contains(&h) {
                continue;
            }
            for (index, &[x, y, z]) in wire.points.iter().enumerate() {
                let [lx, ly, lz] = wire.points_low.get(index).unwrap_or([0.0; 3]);
                include(glam::DVec3::new(
                    x as f64 + lx as f64,
                    y as f64 + ly as f64,
                    z as f64 + lz as f64,
                ));
            }
        }
        for set in self.interaction_meshes_arc().iter() {
            let Some(handle) = set.entity_handle() else {
                continue;
            };
            if !self.session.selection_set.selected.contains(&handle) {
                continue;
            }
            if let Some(aabb) = mesh_interaction_aabb(set) {
                include(glam::DVec3::new(aabb[0], aabb[1], aabb[2]));
                include(glam::DVec3::new(aabb[3], aabb[4], aabb[5]));
            }
        }
        if any {
            Some((min, max))
        } else {
            None
        }
    }

    /// [`Scene::model_space_extents`] as of this very epoch, tessellating
    /// what has not been yet: for framing (ZOOM EXTENTS, fitting a viewport)
    /// right after an edit, before the frame that catches the sets up.
    pub fn model_space_extents_exact(&self) -> Option<(glam::DVec3, glam::DVec3)> {
        let cached = *self.caches.model_extents_cache.borrow();
        if let Some((epoch, extents)) = cached {
            if epoch == self.epochs.geometry_epoch || self.model_space_unchanged_since(epoch) {
                if let Some((e, _)) = self.caches.model_extents_cache.borrow_mut().as_mut() {
                    *e = self.epochs.geometry_epoch;
                }
                return extents;
            }
        }
        let result = self.compute_model_space_extents(true).flatten();
        *self.caches.model_extents_cache.borrow_mut() = Some((self.epochs.geometry_epoch, result));
        result
    }

    /// Whether every edit since `epoch` touched only objects outside model
    /// space (a viewport added to a sheet, paper annotation): the model's
    /// extents then stand. A new viewport fits itself to the model, and
    /// measuring it again tessellated a model set of its own (450 ms).
    fn model_space_unchanged_since(&self, epoch: u64) -> bool {
        let model = self.model_space_block_handle();
        let document = &self.session.document;
        let Some(changes) = self.replay_since(epoch) else {
            return false;
        };
        // On a sheet: a block member is no such object, its references draw
        // it in model space.
        let sheets = self.session.layout_block_handles();
        changes.iter().all(|(handle, kind)| {
            !matches!(kind, ChangeKind::Removed)
                && document.get_entity(*handle).is_some_and(|entity| {
                    let owner = entity.common().owner_handle;
                    owner != model && sheets.contains(&owner)
                })
        })
    }

    /// `None` when `allow_build` is false and no up-to-date resident set of
    /// model space exists to measure.
    fn compute_model_space_extents(
        &self,
        allow_build: bool,
    ) -> Option<Option<(glam::DVec3, glam::DVec3)>> {
        let model_block = self.model_space_block_handle();
        // Shared with ZOOM EXTENTS so the two never disagree about what the
        // drawing covers. The previous walk here read only `key_vertices`,
        // which is empty for every tessellated curve (see `WireModel`) — so
        // circles, arcs, ellipses and splines contributed nothing, and
        // neither did hatches or images. Everything that reads drawing
        // extents (plot Extents, sheet-set framing, viewport auto-fit,
        // SpaceMouse model bounds) inherited that blind spot.
        if let Some((min, max)) = self.visible_block_bounds_with(model_block, allow_build)? {
            return Some(Some((min, max)));
        }
        // Last resort: saved EXTMIN/EXTMAX before the wire cache is built.
        const SANE_EXTENT: f64 = 1.0e16;
        let h = &self.session.document.header;
        let hmin = h.model_space_extents_min;
        let hmax = h.model_space_extents_max;
        if hmin.x < hmax.x
            && hmin.y < hmax.y
            && hmin.x.abs() < SANE_EXTENT
            && hmax.x.abs() < SANE_EXTENT
            && hmin.y.abs() < SANE_EXTENT
            && hmax.y.abs() < SANE_EXTENT
        {
            return Some(Some((
                glam::DVec3::new(hmin.x, hmin.y, hmin.z),
                glam::DVec3::new(hmax.x, hmax.y, hmax.z),
            )));
        }
        Some(None)
    }

    /// Set a newly created viewport's `view_target` and `view_height` so that
    /// all model-space content is visible at a reasonable scale.
    pub fn auto_fit_viewport(&mut self, vp_handle: Handle) {
        self.fit_viewport_to_model(vp_handle, 1.1);
    }

    /// Fit a viewport's view to the model-space content, with `margin` (1 is
    /// tight) around it.
    pub fn fit_viewport_to_model(&mut self, vp_handle: Handle, margin: f64) {
        let extents = self.model_space_extents_exact();
        let (min, max) = match extents {
            Some(e) => e,
            None => return,
        };
        let center = (min + max) * 0.5;

        let vp = match self.session.document.get_entity_mut(vp_handle) {
            Some(document::EntityType::Viewport(vp)) => vp,
            _ => return,
        };
        let direction = glam::DVec3::new(
            vp.view_direction.x,
            vp.view_direction.y,
            vp.view_direction.z,
        )
        .normalize_or(glam::DVec3::Z);
        // The extents box as seen along the view direction: its span across
        // the view's right and up axes. Looking down Z that is its X/Y size.
        let right = glam::DVec3::Z.cross(direction).normalize_or(glam::DVec3::X);
        let up = direction.cross(right);
        let (mut span_right, mut span_up) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
        for corner in 0..8 {
            let point = glam::DVec3::new(
                if corner & 1 == 0 { min.x } else { max.x },
                if corner & 2 == 0 { min.y } else { max.y },
                if corner & 4 == 0 { min.z } else { max.z },
            );
            let (along_right, along_up) = (point.dot(right), point.dot(up));
            span_right = (span_right.0.min(along_right), span_right.1.max(along_right));
            span_up = (span_up.0.min(along_up), span_up.1.max(along_up));
        }
        let content_w = (span_right.1 - span_right.0).max(1e-3);
        let content_h = (span_up.1 - span_up.0).max(1e-3);

        // Aim at the model's centre; a plan view keeps it on the XY plane.
        vp.view_target.x = center.x;
        vp.view_target.y = center.y;
        vp.view_target.z = if direction == glam::DVec3::Z {
            0.0
        } else {
            center.z
        };

        // Choose the scale that fits both dimensions with the margin.
        let scale_w = vp.width / (content_w * margin);
        let scale_h = vp.height / (content_h * margin);
        let fit_scale = scale_w.min(scale_h);
        let fit_scale = if fit_scale.is_nan() { 1000.0 } else { fit_scale.clamp(1e-6, 1000.0) };

        vp.custom_scale = fit_scale;
        vp.view_height = vp.height / fit_scale;
    }
}
