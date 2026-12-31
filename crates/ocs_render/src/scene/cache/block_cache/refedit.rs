//! A rotated INSERT under unequal X/Y scales generally has non-orthogonal
//! world axes. DWG has no shear field on INSERT. Keep both placements for
//! drawing, as in the original xref, while the actual entity stays editable.
use super::{build_nested_ref, BlockCache, BlockDefn, DefnContext, DisplayOptions, HashMap, LocalSub};
use document::entities::Insert;
use document::types::{Matrix3, Transform};
use document::{Document, EntityType, Handle};
use std::sync::Arc;

#[derive(Debug)]
struct Placement {
    source: Arc<EntityType>,
    initial: Arc<EntityType>,
}

#[derive(Debug)]
pub(crate) struct EditFrame {
    parent: Transform,
    inverse: Transform,
    entries: HashMap<Handle, Placement>,
}

pub(crate) type Placements = Option<Arc<EditFrame>>;

impl crate::scene::Scene {
    /// Register only the working handles, never other uses of the same block.
    pub fn set_refedit_placements(
        &mut self,
        parent: Transform,
        inverse: Transform,
        copies: impl Iterator<Item = (Handle, Handle, Arc<EntityType>)>,
    ) {
        let doc = &self.session.document;
        let mut entries = HashMap::default();
        for (handle, original, initial) in copies {
            if !matches!(initial.as_ref(), EntityType::Insert(_)) && !has_arcs(&initial) {
                continue;
            }
            let Some(source) = doc.get_entity_arc(original) else {
                continue;
            };
            if matches!(source.as_ref(), EntityType::Insert(_)) || has_arcs(&source) {
                entries.insert(handle, Placement { source, initial });
            }
        }
        if !entries.is_empty() {
            self.caches.refedit_placements = Some(Arc::new(EditFrame {
                parent,
                inverse,
                entries,
            }));
            self.caches.block_defn_cache.get_mut().clear();
        }
    }

    pub fn clear_refedit_placements(&mut self) {
        if self.caches.refedit_placements.take().is_some() {
            self.caches.block_defn_cache.get_mut().clear();
        }
    }
}

fn placement<'a>(
    placements: &'a Placements,
    handle: Handle,
    ins: &Insert,
) -> Option<(&'a EditFrame, &'a Insert, &'a Insert)> {
    let frame = placements.as_ref()?;
    let entry = frame.entries.get(&handle)?;
    let EntityType::Insert(initial) = entry.initial.as_ref() else {
        return None;
    };
    let EntityType::Insert(source) = entry.source.as_ref() else {
        return None;
    };
    if ins.block_name != initial.block_name
        || ins.normal != initial.normal
        || ins.rotation != initial.rotation
        || ins.x_scale() != initial.x_scale()
        || ins.y_scale() != initial.y_scale()
        || ins.z_scale() != initial.z_scale()
        || ins.column_count != initial.column_count
        || ins.row_count != initial.row_count
        || ins.column_spacing != initial.column_spacing
        || ins.row_spacing != initial.row_spacing
    {
        return None;
    }
    Some((frame, initial, source))
}

// An independent change of attribute pose or typography must stay visible.
fn same_layout(initial: &Insert, ins: &Insert) -> bool {
    let delta = Matrix3::arbitrary_axis(ins.normal) * (ins.insert_point - initial.insert_point);
    ins.attributes.len() == initial.attributes.len()
        && ins
            .attributes
            .iter()
            .zip(&initial.attributes)
            .all(|(a, b)| {
                a.tag == b.tag
                    && a.normal == b.normal
                    && a.text_style == b.text_style
                    && a.text_generation_flags == b.text_generation_flags
                    && a.horizontal_alignment == b.horizontal_alignment
                    && a.vertical_alignment == b.vertical_alignment
                    && (a.rotation - b.rotation).cos() > 1.0 - 1e-12
                    && (a.height - b.height).abs() < 1e-10
                    && (a.width_factor - b.width_factor).abs() < 1e-10
                    && (a.oblique_angle - b.oblique_angle).abs() < 1e-10
                    && (a.insertion_point - b.insertion_point - delta).length() < 1e-7
                    && (!a.is_multiline || a.value == b.value)
            })
}

/// Wires, hatches, wipeouts and picking must share the same two matrices.
pub(crate) fn resolve(
    placements: &Placements,
    handle: Handle,
    ins: &Insert,
) -> Option<(Transform, Insert)> {
    let (frame, initial, source) = placement(placements, handle, ins)?;
    let delta = Matrix3::arbitrary_axis(ins.normal) * (ins.insert_point - initial.insert_point);
    let parent = frame.parent.then(&Transform::from_translation(delta));
    // Build one virtual nesting level. It never becomes a block record
    // or a selectable entity. ATTRIBs live in the parent's coordinates.
    let mut local = source.clone();
    local.block_name.clone_from(&ins.block_name);
    local.common.clone_from(&ins.common);
    if same_layout(initial, ins) {
        for (original, current) in local.attributes.iter_mut().zip(&ins.attributes) {
            original.value.clone_from(&current.value);
            original.flags = current.flags;
            original.common.clone_from(&current.common);
        }
    } else {
        local.attributes.clear();
    }
    Some((parent, local))
}

impl BlockCache {
    pub(crate) fn nested_attributes(&self, handle: Handle, ins: &Insert) -> bool {
        placement(&self.refedit_placements, handle, ins)
            .is_some_and(|(_, initial, _)| same_layout(initial, ins))
    }

    pub(super) fn refedit_parent(
        &self,
        doc: &Document,
        handle: Handle,
        ins: &Insert,
        bg: [f32; 4],
        options: DisplayOptions,
    ) -> Option<(Transform, BlockDefn)> {
        let (parent, local) = resolve(&self.refedit_placements, handle, ins)?;
        let ctx = DefnContext {
            doc,
            anno_scale: 1.0,
            annotation_scale_handle: self.scale_handle,
            all_visible: true,
            bg_color: bg,
            viewport: self.viewport,
            depth_map: &Default::default(),
            solid_snaps: &HashMap::default(),
            excluded: &Default::default(),
            complex_possible: self.complex_possible,
            display_options: options,
        };
        let nested = build_nested_ref(&local, crate::scene::BlockScalePolicy::FromInsert, &ctx);
        let root = BlockDefn {
            subs: Arc::new(vec![LocalSub::Nested(Box::new(nested))]),
            child_count: 1,
            has_nested: true,
            ..Default::default()
        };
        Some((parent, root))
    }
}

/// A bulge describes a circular arc in the polyline's own coordinates.
/// Drawing it between the scaled endpoints would make it circular again
/// instead of showing the elliptical segment visible in the reference.
fn has_arcs(entity: &EntityType) -> bool {
    match entity {
        EntityType::LwPolyline(p) => p.vertices.iter().any(|v| v.bulge != 0.0),
        EntityType::Polyline2D(p) => p.vertices.iter().any(|v| v.bulge != 0.0),
        _ => false,
    }
}

impl EditFrame {
    /// Resolve the current vertices once in definition coordinates. The wire
    /// and its associated fill must use exactly the same circular arcs here.
    fn local_polyline(&self, entity: &EntityType) -> Option<EntityType> {
        let entry = self.entries.get(&entity.common().handle)?;
        if !matches!(
            entity,
            EntityType::LwPolyline(_) | EntityType::Polyline2D(_)
        ) {
            return None;
        }
        let local = if entry.initial.as_ref() == entity {
            let mut original = entry.source.as_ref().clone();
            original.common_mut().clone_from(entity.common());
            original
        } else {
            let mut edited = entity.clone();
            edited.as_entity_mut().apply_transform(&self.inverse);
            edited
        };
        Some(local)
    }
}

impl crate::scene::Scene {
    /// A loop supplied by one closed working polyline has an exact definition.
    /// Keep its bulges for REFCLOSE and place the loop for the live hatch.
    /// Reconstructing circles from stretched endpoints gives a different arc.
    pub fn refedit_polyline_boundary(
        &self,
        sources: &[Handle],
        normal: document::types::Vector3,
        elevation: f64,
    ) -> Option<(
        Option<document::entities::PolylineEdge>,
        Vec<document::entities::BoundaryEdge>,
    )> {
        use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
        use document::types::Vector3;
        let [source] = sources else { return None };
        // Equal scales keep a circular polyline circular. Take its exact
        // working vertices rather than solving a polygon from display samples.
        let working = self.session.visibility.refedit_keep.as_ref()?;
        if !working.contains(source) {
            return None;
        }
        let current = self.session.document.get_entity(*source)?;
        let frame = self.caches.refedit_placements.as_ref();
        let recovered = match frame {
            Some(frame) => Some(frame.local_polyline(current)?),
            None if has_arcs(current) => None,
            None => return None,
        };
        let local = recovered.as_ref().unwrap_or(current);
        let (axis, height) = match local {
            EntityType::LwPolyline(p) => (p.normal, p.elevation),
            EntityType::Polyline2D(p) => (p.normal, p.elevation),
            _ => return None,
        };
        let curve = crate::entities::curve::entity_curve(local)?;
        let ocs_geom::geom2d::Curve::Polyline(poly) = curve.curve else {
            return None;
        };
        if !poly.closed {
            return None;
        }
        let outline = PolylineEdge {
            is_closed: true,
            vertices: poly
                .vertices
                .into_iter()
                .map(|v| Vector3::new(v.position[0], v.position[1], v.bulge))
                .collect(),
        };
        let Some(frame) = frame else {
            return ((axis - normal).length() <= 1e-8 && (height - elevation).abs() <= 1e-6)
                .then(|| (None, vec![BoundaryEdge::Polyline(outline)]));
        };
        let mut path = BoundaryPath::external();
        path.flags.set_polyline(true);
        path.add_edge(BoundaryEdge::Polyline(outline.clone()));
        let mut placed = Hatch::new();
        placed.normal = axis;
        placed.elevation = height;
        placed.paths.push(path);
        crate::entities::hatch::place_hatch(&mut placed, &frame.parent);
        if (placed.normal - normal).length() > 1e-8 || (placed.elevation - elevation).abs() > 1e-6 {
            return None;
        }
        let edges = placed.paths.pop()?.edges;
        (!edges.is_empty()).then_some((Some(outline), edges))
    }

    pub(in crate::scene) fn tessellation_needs_cache(&self, entity: &EntityType) -> bool {
        crate::scene::entity_uses_block_cache(entity)
            || self
                .caches
                .refedit_placements
                .as_ref()
                .is_some_and(|frame| frame.entries.contains_key(&entity.common().handle))
    }
}

impl BlockCache {
    /// Keep a single editable DWG polyline. Reuse the reference's local
    /// stroke builder and affine mapper, including analytic tangents, band
    /// widths, snap points and the segment closing the last vertex.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn refedit_polyline(
        &self,
        doc: &Document,
        entity: &EntityType,
        selected: bool,
        bg: [f32; 4],
        anno: f32,
        complex_lt_anno: f32,
        options: DisplayOptions,
    ) -> Option<Vec<crate::scene::WireModel>> {
        let frame = self.refedit_placements.as_ref()?;
        let handle = entity.common().handle;
        if !has_arcs(entity) {
            return None;
        }
        let local = frame.local_polyline(entity)?;
        let member = DefnContext {
            doc,
            anno_scale: anno,
            annotation_scale_handle: self.scale_handle,
            all_visible: true,
            bg_color: bg,
            viewport: self.viewport,
            depth_map: &Default::default(),
            solid_snaps: &HashMap::default(),
            excluded: &Default::default(),
            complex_possible: self.complex_possible,
            display_options: options,
        };
        let wires = super::tessellate_sub_local(&member, &local);
        let (ins_color, ins_pat_len, ins_pat, ins_lw_px, ins_aci) =
            crate::scene::view::render::render_style_for_viewport(doc, entity, self.viewport);
        let ctx = super::ExpandCtx {
            cache: self,
            ins_color,
            ins_aci,
            ins_pat_len,
            ins_pat,
            ins_lw_px,
            l0: crate::scene::view::render::layer_render_style_viewport(
                doc,
                &entity.common().layer,
                self.viewport,
            ),
            l0_aci: ins_aci,
            l0_plottable: true,
            inherited_layer: None,
            container_layers: None,
            plot_visible: true,
            selected,
            pslt_factor: 1.0,
            view_aabb: None,
            world_per_pixel: None,
            is_xref: false,
            bg_color: bg,
            display_options: options,
            insert_layer_locked: false,
            ins_complex: None,
            l0_complex: None,
            complex_lt_anno,
            walks_only: false,
        };
        let mut batches = super::Batches::default();
        let mut previous = None;
        for wire in &wires {
            let preceding = if wire.follows_previous_stroke {
                previous
            } else {
                None
            };
            super::emit_wire(
                wire,
                &frame.parent,
                &ctx,
                &mut batches,
                (0.0, 1.0),
                preceding,
            );
            previous = Some(wire);
        }
        let name = crate::display::wire_model::WireName::from_handle(handle);
        let mut result = batches.finalize(&name, selected, bg);
        for wire in &mut result {
            // Keep the working entity's own draw order and selection.
            wire.set_block_member(None);
            wire.set_depth_override(None);
        }
        Some(result)
    }
}
