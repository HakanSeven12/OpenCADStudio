//! Tessellating a block record into its definition.

use super::*;

pub(super) fn block_object_names(doc: &Document, entity: &EntityType, anno_scale: f32) -> Vec<String> {
    crate::scene::render_graph::entity_render_block_uses(doc, entity, anno_scale)
        .into_iter()
        .filter(|block_use| !block_use.block.is_null())
        .map(|block_use| block_use.insert.block_name)
        .collect()
}

struct BlockRecordLookup<'a> {
    pub(super) doc: &'a Document,
    by_upper: HashMap<String, &'a document::tables::BlockRecord>,
}

impl<'a> BlockRecordLookup<'a> {
    pub(super) fn new(doc: &'a Document) -> Self {
        let mut by_upper =
            HashMap::with_capacity_and_hasher(doc.block_records.len(), Default::default());
        for record in doc.block_records.iter() {
            by_upper
                .entry(record.name.to_ascii_uppercase())
                .or_insert(record);
        }
        Self { doc, by_upper }
    }

    pub(super) fn get(&self, name: &str) -> Option<&'a document::tables::BlockRecord> {
        self.doc
            .block_records
            .get(name)
            .or_else(|| lookup_ascii_upper(&self.by_upper, name).copied())
    }
}

fn push_block_record<'a>(
    record: &'a document::tables::BlockRecord,
    seen: &mut HashSet<&'a str>,
    queue: &mut Vec<&'a document::tables::BlockRecord>,
) {
    if seen.insert(record.name.as_str()) {
        queue.push(record);
    }
}

fn visit_entity_block_refs<'a>(
    lookup: &BlockRecordLookup<'a>,
    doc: &'a Document,
    entity: &EntityType,
    anno_scale: f32,
    seen: &mut HashSet<&'a str>,
    queue: &mut Vec<&'a document::tables::BlockRecord>,
) {
    match entity {
        EntityType::Insert(insert) => {
            if let Some(record) = lookup.get(&insert.block_name) {
                push_block_record(record, seen, queue);
            }
        }
        EntityType::Dimension(dimension) => {
            let name = dimension.base().block_name.trim();
            if let Some(record) = lookup.get(name).filter(|r| !r.entity_handles.is_empty()) {
                push_block_record(record, seen, queue);
            }
        }
        EntityType::Table(_) | EntityType::MultiLeader(_) => {
            for name in block_object_names(doc, entity, anno_scale) {
                if let Some(record) = lookup.get(&name) {
                    push_block_record(record, seen, queue);
                }
            }
        }
        _ => {}
    }
}

/// Collect block definitions needed by rendered representations, and, from the
/// same walk, whether each referenced definition should enable prototype
/// caching (> 1 top-level instance across any case variant of its name).
pub(super) fn collect_referenced_blocks<'a>(
    doc: &'a Document,
    anno_scale: f32,
) -> Vec<(&'a document::tables::BlockRecord, bool)> {
    let lookup = BlockRecordLookup::new(doc);
    let mut seen: HashSet<&'a str> =
        HashSet::with_capacity_and_hasher(doc.block_records.len(), Default::default());
    let mut queue: Vec<&'a document::tables::BlockRecord> = Vec::new();
    let mut raw_insert_counts: HashMap<&'a str, usize> = HashMap::default();

    for entity in doc.entities() {
        // Reference counts are top-level INSERTs only, as before: the nested
        // walk below never reaches this branch. Defer case-folding to unique
        // block names below instead of touching records per entity.
        match entity {
            EntityType::Insert(insert) => {
                *raw_insert_counts
                    .entry(insert.block_name.as_str())
                    .or_default() += 1;
            }
            EntityType::Dimension(dimension) => {
                let name = dimension.base().block_name.trim();
                if let Some(record) = lookup.get(name).filter(|r| !r.entity_handles.is_empty()) {
                    push_block_record(record, &mut seen, &mut queue);
                }
            }
            EntityType::Table(_) | EntityType::MultiLeader(_) => {
                for name in block_object_names(doc, entity, anno_scale) {
                    if let Some(record) = lookup.get(&name) {
                        push_block_record(record, &mut seen, &mut queue);
                    }
                }
            }
            _ => {}
        }
    }

    let mut canonical_counts: HashMap<&'a str, usize> =
        HashMap::with_capacity_and_hasher(raw_insert_counts.len(), Default::default());
    for (raw_name, count) in raw_insert_counts {
        if let Some(record) = lookup.get(raw_name) {
            let canonical = record.name.as_str();
            *canonical_counts.entry(canonical).or_default() += count;
            push_block_record(record, &mut seen, &mut queue);
        }
    }

    let mut out = Vec::with_capacity(seen.len() + queue.len());
    let mut cursor = 0usize;
    while cursor < queue.len() {
        let record = queue[cursor];
        cursor += 1;
        let is_prototype = canonical_counts
            .get(record.name.as_str())
            .copied()
            .unwrap_or(0)
            > 1;
        out.push((record, is_prototype));
        for &eh in &record.entity_handles {
            let Some(entity) = doc.get_entity(eh) else {
                continue;
            };
            visit_entity_block_refs(&lookup, doc, entity, anno_scale, &mut seen, &mut queue);
        }
    }
    out
}

pub(super) fn referenced_block_tree(doc: &Document, root: &str, anno_scale: f32) -> Vec<String> {
    let lookup = BlockRecordLookup::new(doc);
    let Some(root_record) = lookup.get(root) else {
        return vec![root.to_string()];
    };
    let mut seen: HashSet<&str> = HashSet::default();
    let mut queue = Vec::new();
    push_block_record(root_record, &mut seen, &mut queue);
    let mut cursor = 0usize;
    while cursor < queue.len() {
        let record = queue[cursor];
        cursor += 1;
        for &handle in &record.entity_handles {
            let Some(entity) = doc.get_entity(handle) else {
                continue;
            };
            visit_entity_block_refs(&lookup, doc, entity, anno_scale, &mut seen, &mut queue);
        }
    }
    queue
        .into_iter()
        .map(|record| record.name.clone())
        .collect()
}

pub(super) fn nested_instance_transform(nref: &NestedRef, offset: [f64; 3]) -> Transform {
    if offset == [0.0; 3] {
        nref.xform
    } else {
        Transform::from_translation(Vector3::new(offset[0], offset[1], offset[2])).then(&nref.xform)
    }
}

pub(super) fn nested_attachment_transform(nref: &NestedRef, offset: [f64; 3]) -> Transform {
    let base = nref.xform.apply(Vector3::ZERO);
    let instance = nested_instance_transform(nref, offset).apply(Vector3::ZERO);
    Transform::from_translation(instance - base)
}

/// What the definitions of a cache are tessellated for.
#[derive(Clone, Copy)]
pub(super) struct DefnContext<'a> {
    pub(super) doc: &'a Document,
    pub(super) anno_scale: f32,
    pub(super) annotation_scale_handle: Option<Handle>,
    pub(super) all_visible: bool,
    pub(super) bg_color: [f32; 4],
    pub(super) viewport: Option<Handle>,
    pub(super) depth_map: &'a crate::scene::slot_table::DrawDepthMap,
    pub(super) solid_snaps: &'a HashMap<Handle, Vec<(glam::DVec3, SnapHint)>>,
    pub(super) excluded: &'a HashSet<Handle>,
    pub(super) complex_possible: bool,
    pub(super) display_options: DisplayOptions,
}

pub(super) fn build_defn(ctx: &DefnContext<'_>, block_name: &str, is_prototype: bool) -> BlockDefn {
    let Some(br) = crate::scene::render_graph::block_record_by_name(ctx.doc, block_name) else {
        return BlockDefn::default();
    };
    build_defn_from_record(ctx, br, is_prototype)
}

pub(super) fn build_defn_from_record(
    ctx: &DefnContext<'_>,
    br: &document::tables::BlockRecord,
    is_prototype: bool,
) -> BlockDefn {
    use crate::par::prelude::*;

    let DefnContext { doc, annotation_scale_handle, depth_map, .. } = *ctx;
    // An annotative member of a block that is not annotative itself follows
    // the scale on its own, as it would outside the block: a 1:50 dimension's
    // text is 50 times its style height. An annotative block scales as a
    // whole at its insert instead.
    let member_scale = annotation_scale_handle
        .filter(|_| !crate::scene::annotative::block_is_annotative(doc, &br.name))
        .and_then(|handle| match doc.objects.get(&handle) {
            Some(document::objects::ObjectType::Scale(scale)) => {
                Some(scale.inverse_factor() as f32)
            }
            _ => None,
        });

    // XREFOVERRIDE 1: what an xref draws takes the properties of its layer.
    let xref_override = (br.flags.is_xref || br.flags.is_xref_overlay || br.name.contains('|'))
        && doc.drawing_variable("XREFOVERRIDE").is_some_and(|value| value.trim() == "1");

    // The picture of a table: its texts are cells', where a word wider than
    // the cell breaks inside, as it does in a table drawn from its cells.
    let cells = br.name.get(..2).is_some_and(|start| start.eq_ignore_ascii_case("*T"));
    let append = |eh: Handle, subs: &mut Vec<LocalSub>| {
        crate::entities::mtext::laid_out_as_cell_text(cells, || {
            append_defn_entity(ctx, eh, member_scale, xref_override, subs)
        })
    };

    let cap = br.entity_handles.len();
    let mut subs: Vec<LocalSub> = Vec::with_capacity(cap);
    // How many subs each member contributed, in member order.
    let mut produced: Vec<u32> = Vec::with_capacity(cap);
    if cap >= 128 {
        let chunks: Vec<(Vec<LocalSub>, Vec<u32>)> = br
            .entity_handles
            .par_chunks(64)
            .map(|chunk| {
                let mut local = Vec::with_capacity(chunk.len());
                let mut counts = Vec::with_capacity(chunk.len());
                for &eh in chunk {
                    let before = local.len();
                    append(eh, &mut local);
                    counts.push((local.len() - before) as u32);
                }
                (local, counts)
            })
            .collect();
        for (chunk, counts) in chunks {
            subs.extend(chunk);
            produced.extend(counts);
        }
    } else {
        for &eh in &br.entity_handles {
            let before = subs.len();
            append(eh, &mut subs);
            produced.push((subs.len() - before) as u32);
        }
    }
    mark_stroke_runs(&mut subs, &br.entity_handles, &produced, depth_map);

    let mut has_nested = false;
    let mut has_masks = false;
    let mut flat_metrics = BlockMetrics::default();
    let mut flat_cost = Some(0usize);
    for sub in &subs {
        match sub {
            LocalSub::Wire(wire) => {
                has_masks |= wire.canvas_color;
                flat_metrics.aabb_local = aabb_union(flat_metrics.aabb_local, wire.aabb_local);
                flat_metrics.has_point_marker |= wire.point_marker.is_some();
                if let Some(total) = flat_cost {
                    flat_cost = inline_wire_point_cost(wire)
                        .and_then(|cost| total.checked_add(cost))
                        .filter(|&cost| cost <= INLINE_NESTED_POINT_BUDGET);
                }
            }
            LocalSub::Nested(_) => {
                has_nested = true;
                flat_cost = None;
            }
        }
    }

    BlockDefn {
        subs: Arc::new(subs),
        metrics: if has_nested {
            BlockMetrics::default()
        } else {
            flat_metrics
        },
        inline_point_cost: if has_nested { None } else { flat_cost },
        child_count: br.entity_handles.len(),
        has_nested,
        has_masks,
        is_xref: br.flags.is_xref || br.flags.is_xref_overlay,
        is_prototype,
        prototypes: BlockPrototypeCache::default(),
    }
}

/// A stroke and nothing else: no fill, band, text, marker or pattern walk of
/// its own, and not a curve the analytical pipelines draw. Its depth then
/// matters only where something else crosses it.
pub(super) fn is_plain_stroke(wire: &LocalWire) -> bool {
    wire.points.len() >= 2
        && !wire.is_point
        && wire.point_marker.is_none()
        && wire.details().text_verts.is_empty()
        && wire.details().fill_tris.is_empty()
        && wire.details().pick_tris.is_empty()
        && wire
            .tangent_geoms
            .iter()
            .all(|tangent| matches!(tangent, TangentGeom::Line { .. }))
        && wire.world_width == 0.0
        && wire.taper_widths.is_empty()
        && wire.pattern_stations.is_empty()
        && !wire.is_fill_only
        && !wire.snap_only
        && !wire.canvas_color
        && !wire.hide_unselected
        && matches!(wire.complex_walk, ComplexWalk::None)
}

/// Mark the strokes that may take the depth of the stroke before them.
///
/// Every member of a block keeps its own draw rank, so that a line orders
/// correctly against the fills and masks of its block. Two strokes of the same
/// look next to each other in that order need no rank between them: nothing
/// can be drawn over one and under the other. Giving them one depth lets them
/// share a batch, which is what keeps a block of thousands of lines from
/// becoming thousands of wires.
///
/// `produced` holds how many subs each of `members` contributed. A stroke
/// qualifies when it and the sub before it are plain strokes, each the only
/// sub of its member, and their two ranks are neighbours among every rank a
/// member of the block holds, with no other member level with either.
fn mark_stroke_runs(
    subs: &mut [LocalSub],
    members: &[Handle],
    produced: &[u32],
    depth_map: &crate::scene::slot_table::DrawDepthMap,
) {
    // `+ 0.0` folds a negative zero into the positive one.
    let rank_of = |member: &Handle| depth_map.get(&member.value()).map_or(0.0, |d| d[0]) + 0.0;
    // Every rank something of this block may be drawn at. A member without a
    // rank of its own is drawn at 0; an insert's attributes are drawn at their
    // own rank, over every member.
    let mut taken: Vec<f32> = members
        .iter()
        .map(rank_of)
        .chain([crate::scene::INSERT_ATTRIBUTE_RANK])
        .collect();
    taken.sort_unstable_by(f32::total_cmp);
    // Where a rank sits among the taken ones, when one member alone holds it.
    let alone = |rank: f32| -> Option<usize> {
        let rank = rank + 0.0;
        let at = taken.partition_point(|other| other.total_cmp(&rank).is_lt());
        let held = |index: usize| taken.get(index).is_some_and(|other| *other == rank);
        (held(at) && !held(at + 1)).then_some(at)
    };
    let mut first = 0usize;
    // Rank of the member before, when the plain stroke just before is all it drew.
    let mut before: Option<f32> = None;
    for &count in produced.iter().take(members.len()) {
        let count = count as usize;
        if count == 0 {
            // Draws nothing here; its rank still counts as taken.
            continue;
        }
        let stroke = match subs.get_mut(first) {
            Some(LocalSub::Wire(wire)) if count == 1 && is_plain_stroke(wire) => Some(wire),
            _ => None,
        };
        before = match stroke {
            Some(wire) => {
                let neighbours = before
                    .and_then(alone)
                    .zip(alone(wire.local_rank))
                    .is_some_and(|(a, b)| a.abs_diff(b) == 1);
                wire.follows_previous_stroke = neighbours;
                Some(wire.local_rank)
            }
            None => None,
        };
        first += count;
    }
}

fn append_defn_entity(
    ctx: &DefnContext<'_>,
    eh: Handle,
    member_scale: Option<f32>,
    xref_override: bool,
    subs: &mut Vec<LocalSub>,
) {
    let DefnContext { doc, anno_scale, annotation_scale_handle, all_visible, excluded, .. } = *ctx;
    if !excluded.is_empty() && excluded.contains(&eh) {
        return;
    }
    let Some(source_entity) = doc.get_entity(eh) else {
        return;
    };
    let contextual = crate::scene::annotative::entity_for_annotation_context(
        doc,
        source_entity,
        annotation_scale_handle,
    );
    let entity = contextual.as_ref();
    let by_layer;
    let entity = if xref_override {
        let mut copy = entity.clone();
        crate::entities::common::set_by_layer(copy.common_mut(), 1 | 2 | 4 | 16 | 128, true);
        by_layer = copy;
        &by_layer
    } else {
        entity
    };
    // Skip entities flagged invisible. Dynamic blocks (e.g. a visibility-
    // state parametric block) keep the geometry for every state in one
    // anonymous block and mark all but the active state's entities
    // invisible — honouring the flag is what shows a single profile
    // instead of every variant stacked on top of each other.
    if entity.common().invisible
        || crate::scene::block_construction::is_construction(entity.common())
    {
        return;
    }
    // A sub-entity on a layer that is off or frozen must not render, same
    // as a top-level entity on that layer — except that layer 0 being off
    // or frozen leaves its members to the insert's layer. The defn cache is rebuilt on
    // every layer off/freeze toggle (bump_geometry bumps block_epoch), so
    // baking the visibility here stays in sync.
    // The defn cache is space-shared: a session LAYWALK never enters
    // here (`None`), so one walked space cannot bake its hides into the
    // block definitions every other space draws. Graph walks apply the
    // walk per instance instead.
    if crate::scene::render_graph::block_member_layer_hidden(doc, entity, None) {
        return;
    }
    // Annotative scale representation: bake only the current scale's copy
    // into the defn so off-scale representations don't stack (e.g. a 1×
    // copy under a 10×). See `annotative::annotative_offscale`.
    if crate::scene::annotative::annotative_offscale_for(
        doc,
        entity.common(),
        annotation_scale_handle,
        all_visible,
    ) {
        return;
    }
    if matches!(
        entity,
        EntityType::Insert(_)
            | EntityType::Dimension(_)
            | EntityType::Table(_)
            | EntityType::MultiLeader(_)
            | EntityType::Extended(_)
    ) {
        let mut replaces_host = false;
        for block_use in
            crate::scene::render_graph::entity_render_block_uses(doc, entity, anno_scale)
        {
            if !block_use.active {
                continue;
            }
            replaces_host |= block_use.replaces_host_wire;
            let mut nested = build_nested_ref(&block_use.insert, block_use.scale_policy, ctx);
            nested.suppress_root_points = block_use.suppress_root_points;
            subs.push(LocalSub::Nested(Box::new(nested)));
        }
        if replaces_host {
            return;
        }
    }
    append_member_wires(ctx, entity, member_scale, subs);
}

/// The wires a member draws itself, not through a block of its own.
fn append_member_wires(
    ctx: &DefnContext<'_>,
    entity: &EntityType,
    member_scale: Option<f32>,
    subs: &mut Vec<LocalSub>,
) {
    let DefnContext { doc, anno_scale, solid_snaps, .. } = *ctx;
    match entity {
        EntityType::Block(_) | EntityType::BlockEnd(_) => {}
        // A non-constant ATTDEF is only a template — the insert supplies an
        // ATTRIB with the real value (tessellated separately). A CONSTANT
        // attribute has no ATTRIB; its value lives in the block itself, so
        // it must render as part of the block content (unless flagged
        // invisible). With an empty value there is nothing to draw: the
        // ATTDEF tessellator would fall back to its tag-placeholder
        // preview, which belongs to a standalone definition, not to
        // placed block content.
        EntityType::AttributeDefinition(ad)
            if !ad.flags.constant || ad.flags.invisible || ad.default_value.is_empty() => {}
        _ => {
            // A standalone definition draws its tag; as block content a
            // constant one draws its value, over several lines if it has them,
            // like the attribute of a placed one.
            let shown;
            let entity = match entity {
                EntityType::AttributeDefinition(ad) => {
                    let mut value = document::entities::AttributeEntity::from_definition(ad, None);
                    value.common = ad.common.clone();
                    shown = EntityType::AttributeEntity(Box::new(value));
                    &shown
                }
                other => other,
            };
            // A wide polyline inside a block carries its `world_width` on
            // the LocalWire; `emit_wire` scales it by the insert transform
            // so the shader band matches the scaled geometry (same band the
            // top-level path draws — depth-tested + linetype-dashed).
            let solid = if solid_snaps.is_empty() {
                None
            } else {
                solid_snaps.get(&entity.common().handle)
            };
            let sub_scale = member_scale
                .filter(|_| crate::scene::annotative::is_annotative(doc, entity))
                .unwrap_or(anno_scale);
            let member = DefnContext { anno_scale: sub_scale, ..*ctx };
            for mut lw in tessellate_sub_local(&member, entity) {
                // A solid's shell wire carries its corner snaps, as at
                // the top level; its box grows to hold them.
                if let Some(points) = solid.filter(|_| lw.points.is_empty()) {
                    lw.snap_pts.extend(points.iter().copied());
                    lw.aabb_local = aabb_from_points_iter(
                        lw.snap_pts.iter().map(|(p, _)| p.as_vec3().to_array()),
                    );
                }
                subs.push(LocalSub::Wire(lw));
            }
        }
    }
}

pub(super) fn inline_wire_point_cost(wire: &LocalWire) -> Option<usize> {
    let line_tangents_only = wire
        .tangent_geoms
        .iter()
        .all(|tangent| matches!(tangent, TangentGeom::Line { .. }));
    (line_tangents_only
        && !wire.is_point
        && wire.point_marker.is_none()
        && wire.details().text_verts.is_empty()
        && wire.details().fill_tris.is_empty()
        && wire.details().pick_tris.is_empty()
        && wire.pattern_stations.is_empty()
        && wire.world_width == 0.0
        && matches!(wire.complex_walk, ComplexWalk::None))
    .then_some(wire.points.len())
}

pub(super) fn build_nested_ref(
    nested_ins: &document::entities::Insert,
    scale_policy: crate::scene::BlockScalePolicy,
    ctx: &DefnContext<'_>,
) -> NestedRef {
    let DefnContext { doc, anno_scale, annotation_scale_handle, viewport, depth_map, complex_possible, .. } = *ctx;
    // Bake the XCLIP boundary (parent-defn-local) so the nested insert keeps
    // its clip when the parent block is expanded — the spatial filter object
    // isn't reachable at expand time.
    let xform = crate::scene::render_graph::insert_transform_with_policy(
        doc,
        nested_ins,
        anno_scale,
        scale_policy,
    );
    let clip = crate::scene::pick::xclip::Clip::of_reference(doc, nested_ins, &xform);
    let plot_l0 = crate::scene::view::render::is_effective_layer_zero(&nested_ins.common.layer);
    let layer_rec = doc.layers.get(&nested_ins.common.layer);
    let plot_visible = layer_rec.map(|layer| layer.is_plottable).unwrap_or(true);
    let layer_locked = layer_rec.is_some_and(|layer| layer.is_locked());
    let attachments = if nested_ins.attributes.is_empty() {
        Vec::new()
    } else {
        let member = DefnContext {
            anno_scale: 1.0,
            annotation_scale_handle: None,
            complex_possible: false,
            ..*ctx
        };
        crate::entities::insert::insert_attribute_entities(
            doc,
            nested_ins,
            anno_scale,
            annotation_scale_handle,
            scale_policy,
        )
        .into_iter()
        .flat_map(|attribute| tessellate_sub_local(&member, &attribute))
        .map(|mut wire| {
            // Over every member of the nested block, its masks included, as
            // a top-level insert's attributes are (`insert_tess`).
            wire.local_rank = crate::scene::INSERT_ATTRIBUTE_RANK;
            wire
        })
        .collect()
    };

    NestedRef {
        block_name: nested_ins.block_name.clone(),
        xform,
        style: crate::scene::render_graph::InsertStyleSpec::new(doc, nested_ins, viewport),
        complex_style: NestedComplexStyle::new(doc, nested_ins, viewport, complex_possible),
        attachments,
        instance_offsets: crate::scene::render_graph::array_offsets(nested_ins),
        plot_visible,
        plot_l0,
        source_layer: Arc::from(nested_ins.common.layer.as_str()),
        layer_locked,
        clip,
        local_rank: depth_map
            .get(&nested_ins.common.handle.value())
            .map_or(0.0, |d| d[0]),
        suppress_root_points: false,
    }
}

/// An MLEADER whose content is text. One with block content draws that block
/// as a nested reference instead.
fn text_leader(entity: &EntityType) -> Option<&document::entities::MultiLeader> {
    match entity {
        EntityType::MultiLeader(leader)
            if leader.content_type == document::entities::LeaderContentType::MText =>
        {
            Some(leader)
        }
        _ => None,
    }
}

/// How a member of a block looks, and what of it follows the INSERT.
#[derive(Clone, Copy)]
struct MemberStyle {
    color: [f32; 4],
    pat_len: f32,
    pat: [f32; 8],
    lw_px: f32,
    aci: u8,
    layer_locked: bool,
    layer_plottable: bool,
    /// On layer 0, whose ByLayer properties come from the INSERT's layer.
    on_l0: bool,
    color_is_byblock: bool,
    color_l0: bool,
    transparency_is_byblock: bool,
    transparency_l0: bool,
    lt_is_byblock: bool,
    lt_l0: bool,
    lw_is_byblock: bool,
    lw_l0: bool,
}

impl MemberStyle {
    fn of(doc: &Document, sub: &EntityType, viewport: Option<Handle>) -> Self {
        // Store the RAW colour. `Batches::finalize` applies `adapt_to_bg`
        // with the per-render bg, so the cache no longer has to rebuild on
        // BACKGROUND / layout-switch — the dynamic adaptation tracks the
        // live bg at render time.
        let (sub_color, pat_len, pat, lw_px, aci) =
            crate::scene::view::render::render_style_for_viewport(doc, sub, viewport);

        let has_book_color = crate::scene::view::render::has_resolved_book_color(doc, sub);
        let sub_layer = doc.layers.get(&sub.common().layer);
        let layer_locked = sub_layer.is_some_and(|layer| layer.is_locked());
        let color_is_byblock = !has_book_color && sub.common().color == AcadColor::ByBlock;
        let lt_is_byblock = sub.common().linetype.eq_ignore_ascii_case("byblock");
        let has_lineweight = !crate::scene::view::render::has_no_lineweight(sub);
        let lw_is_byblock =
            has_lineweight && matches!(sub.common().line_weight, LineWeight::ByBlock);

        // Layer-0 rule: a child on layer "0" with ByLayer properties inherits the
        // INSERT's layer at expand time. Flag each ByLayer property so emit_wire
        // can override the cached (layer-0-resolved) value with the insert layer's.
        let on_l0 = crate::scene::view::render::is_effective_layer_zero(&sub.common().layer);
        let layer_plottable = sub_layer.map(|layer| layer.is_plottable).unwrap_or(true);
        let color_l0 = !has_book_color && on_l0 && sub.common().color == AcadColor::ByLayer;
        let transparency_is_byblock = sub.common().transparency.is_by_block();
        let transparency_l0 = on_l0 && sub.common().transparency.is_by_layer();
        let lt_l0 = on_l0 && {
            let lt = &sub.common().linetype;
            lt.is_empty() || lt.eq_ignore_ascii_case("bylayer")
        };
        let lw_l0 =
            has_lineweight && on_l0 && matches!(sub.common().line_weight, LineWeight::ByLayer);
        Self {
            color: sub_color,
            pat_len,
            pat,
            lw_px,
            aci,
            layer_locked,
            layer_plottable,
            on_l0,
            color_is_byblock,
            color_l0,
            transparency_is_byblock,
            transparency_l0,
            lt_is_byblock,
            lt_l0,
            lw_is_byblock,
            lw_l0,
        }
    }
}

/// What a member draws, and whether it is the preview a proxy carries.
fn member_wires(ctx: &DefnContext<'_>, sub: &EntityType, style: &MemberStyle) -> (Vec<WireModel>, bool) {
    let DefnContext {
        doc, anno_scale, annotation_scale_handle, bg_color, viewport, display_options, ..
    } = *ctx;
    let MemberStyle { color: sub_color, pat_len, pat, lw_px, aci, .. } = *style;
    let h = sub.common().handle;

    // Pass `local_offset` as the f64 world-offset so tessellate subtracts it
    // before casting to f32 — same precision-preservation trick used for
    // top-level entities, applied per-defn.
    //
    // An application object draws the preview it carries, as at the top level;
    // its colours stay raw here, like `sub_color`.
    let proxy_wires = crate::scene::convert::tess::proxy_wires(
        doc,
        sub,
        crate::scene::convert::tess::ProxyInherit {
            color: sub_color,
            aci,
            pattern_length: pat_len,
            pattern: pat,
            line_weight_px: lw_px,
        },
        viewport,
        false,
        display_options.off_plan,
        &|color| color,
    );
    let is_proxy = proxy_wires.is_some();
    let wires_out = if let Some(wires) = proxy_wires {
        wires
    } else if let EntityType::Dimension(dimension) = sub {
        use crate::scene::convert::dimension_tess::DimensionTess;
        // Block-definition members never carry the reference-only
        // designation (it targets top-level geometry — see the API v9
        // known-limit note), so the block cache tessellates with an empty set.
        dimension.tessellate(
            doc,
            h,
            false,
            sub_color,
            lw_px,
            anno_scale,
            &HashSet::default(),
            None,
            bg_color,
            None,
            None,
            &HashSet::default(),
            display_options,
        )
    } else if let Some(leader) = text_leader(sub) {
        // As at the top level: the leader's text in its text colour and its
        // inline colours, as glyphs, not strokes in the entity colour.
        use crate::scene::convert::multileader_tess::MultiLeaderTess;
        leader.tessellate(
            doc,
            h,
            crate::scene::convert::tessellate::WireDraw {
                line_weight_px: lw_px,
                anno_scale,
                annotation_scale_handle,
                display_options,
                ..crate::scene::convert::tessellate::WireDraw::new(sub_color, bg_color)
            },
            crate::scene::convert::multileader_tess::LeaderSite {
                active_viewport: viewport,
                ..Default::default()
            },
        )
    } else {
        tessellate::tessellate(
            doc,
            h,
            sub,
            tessellate::WireDraw {
                selected: false,
                color: sub_color,
                pattern_length: pat_len,
                pattern: pat,
                line_weight_px: lw_px,
                anno_scale,
                annotation_scale_handle,
                world_per_pixel: None,
                bg_color,
                force_text_strokes: false,
                display_options,
            },
        )
    };
    (wires_out, is_proxy)
}

pub(super) fn tessellate_sub_local(ctx: &DefnContext<'_>, sub: &EntityType) -> Vec<LocalWire> {
    // Sanity guard: skip sub-entities whose primary dimension is so large
    // that adaptive tessellation will explode into hundreds of millions
    // of points. These are typically corrupt-radius primitives that slipped
    // past the codec's unusable-geometry audit (finite but absurd values).
    if is_unreasonable_extent(sub) {
        return vec![];
    }

    let style = MemberStyle::of(ctx.doc, sub, ctx.viewport);
    let (wires_out, is_proxy) = member_wires(ctx, sub, &style);
    if wires_out.is_empty() {
        return vec![];
    }
    let (member, mut polyline_path) = Member::new(ctx, sub, style, is_proxy, &wires_out);
    let mut result = Vec::with_capacity(wires_out.len());
    for wire in wires_out {
        // Per-wire point-count cap: a single wire that exceeds this is skipped
        // rather than aborting the whole sub-entity — with per-wire separation,
        // other colour segments from the same entity still render.
        if wire.points.len() > 100_000 {
            continue;
        }
        result.push(member.local_wire(wire, &mut polyline_path));
    }
    result
}

/// The whole path of a polyline its linetype walks: one wire of it takes it.
type WalkedPath = Option<(Vec<[f64; 3]>, DashClosure, Option<Vec<f32>>)>;

/// A wire's own colour, pattern and lineweight, before the member's.
struct OwnStyle {
    color: [f32; 4],
    aci: u8,
    pattern: (f32, [f32; 8]),
    line_weight_px: f32,
}

/// The colour and pattern a wire is cached with, and what of its colour
/// follows the INSERT.
struct WireLook {
    color: [f32; 4],
    aci: u8,
    pattern_length: f32,
    pattern: [f32; 8],
    color_is_byblock: bool,
    color_l0: bool,
}

/// One member of a block, made ready to cache its wires.
struct Member<'a> {
    ctx: &'a DefnContext<'a>,
    sub: &'a EntityType,
    style: MemberStyle,
    is_proxy: bool,
    frame_mode: Option<i16>,
    frame_plots: bool,
    own_complex: Option<Arc<NamedComplexLinetype>>,
    walks_complex: bool,
    walks_whole_path: bool,
    source_layer: Arc<str>,
}

impl<'a> Member<'a> {
    fn new(
        ctx: &'a DefnContext<'a>,
        sub: &'a EntityType,
        style: MemberStyle,
        is_proxy: bool,
        wires_out: &[WireModel],
    ) -> (Self, WalkedPath) {
        let DefnContext { doc, viewport, complex_possible, display_options, .. } = *ctx;
        let MemberStyle { lt_is_byblock, lt_l0, .. } = style;

        let frame_mode =
            crate::scene::frame::entity_kind(sub)
                .map(|kind| crate::scene::frame::mode(doc, kind, display_options.image_frame));
        // OLEFRAME 2 shows an OLE object's frame without plotting it, in a block
        // as outside one. It is no `frame_mode`: at 0 the object has no frame to
        // hide, and its picture still selects it.
        let frame_plots = !matches!(sub, EntityType::Ole2Frame(_))
            || crate::entities::ole2frame::frame_mode(doc) == 1;

        // A complex linetype follows the same entities it follows at the top level.
        // A child walks when it has one of its own, or when it can inherit one.
        let linetype_follows_path = linetype_follows_path(sub);
        let own_complex = linetype_follows_path
            .then(|| {
                named_complex_linetype(
                    doc,
                    crate::scene::view::render::linetype_name_for_viewport(doc, sub, viewport),
                )
            })
            .flatten();
        let inherits = lt_is_byblock || lt_l0;
        let walks_complex =
            linetype_follows_path && (own_complex.is_some() || (complex_possible && inherits));
        let inherits_over_split_wires = inherits
            && wires_out.iter().any(|wire| {
                wire.tangent_geoms
                    .iter()
                    .any(|t| matches!(t, TangentGeom::Arc { .. }))
            });
        let polyline_path = (walks_complex || inherits_over_split_wires)
            .then(|| crate::scene::convert::tess::polyline_lt_path(doc, sub))
            .flatten();
        let member = Self {
            ctx,
            sub,
            style,
            is_proxy,
            frame_mode,
            frame_plots,
            own_complex,
            walks_complex,
            walks_whole_path: polyline_path.is_some(),
            source_layer: Arc::from(sub.common().layer.as_str()),
        };
        (member, polyline_path)
    }

    fn look(&self, geom: &crate::display::wire_model::WireGeom, own: &OwnStyle) -> WireLook {
        let Self { ctx, sub, is_proxy, .. } = *self;
        let DefnContext { doc, viewport, .. } = *ctx;
        let MemberStyle { color: sub_color, pat_len, pat, aci, on_l0, color_is_byblock, color_l0, .. } = self.style;
        // A wire whose colour differs from the entity's resolved base colour
        // carries an explicit per-segment override (e.g. an MTEXT `\C1;` inline
        // colour). ByBlock / layer-0 inheritance applies only to wires still on
        // the base colour — folding an explicit segment into the inherited
        // colour would collapse colour-split geometry to one colour. (PR #301,
        // Kevin Griffin — extended to SDF text per-vertex in emit_wire.)
        let wire_on_base_color = own.color == sub_color && geom.element_color.is_none();
        // An MLINE element is the line it explodes to, resolved in this
        // viewport: its colour (like its linetype) inherits from the INSERT when
        // ByBlock, and from the INSERT's layer when ByLayer on layer 0.
        let element = match (sub, geom.element_color, geom.element_linetype.as_deref()) {
            (EntityType::MLine(mline), Some(color), Some(linetype)) => Some((
                color,
                crate::scene::mline_style::element_style(doc, mline, color, linetype, viewport),
            )),
            _ => None,
        };
        let (wire_color, wire_aci, wire_pattern_length, wire_pattern) = match element {
            Some((_, (color, pattern_length, pattern, aci))) => {
                (color, aci, pattern_length, pattern)
            }
            None if is_proxy => (own.color, own.aci, own.pattern.0, own.pattern.1),
            // A member of an arrow block in a colour of its own.
            None => {
                let own_aci = geom.element_color.map(|own| tessellate::own_colour_index(&own));
                (own.color, own_aci.unwrap_or(aci), pat_len, pat)
            }
        };
        // The strokes of a `\C256;` run are in the member's layer colour,
        // which on layer 0 inherits like a ByLayer colour.
        let strokes_by_layer = geom.strokes_by_layer;
        let (wire_color_is_byblock, wire_color_l0) = match element {
            Some((color, _)) => (
                color == AcadColor::ByBlock,
                on_l0 && color == AcadColor::ByLayer,
            ),
            None if strokes_by_layer => (false, on_l0),
            None => (
                color_is_byblock && wire_on_base_color,
                color_l0 && wire_on_base_color,
            ),
        };
        WireLook {
            color: wire_color,
            aci: wire_aci,
            pattern_length: wire_pattern_length,
            pattern: wire_pattern,
            color_is_byblock: wire_color_is_byblock,
            color_l0: wire_color_l0,
        }
    }

    /// Whether a wire's linetype is ByBlock or comes from the INSERT's layer,
    /// its own complex one, and what that walks.
    fn linetype(
        &self,
        geom: &crate::display::wire_model::WireGeom,
        own_lt: bool,
        complex_walk: ComplexWalk,
    ) -> (bool, bool, Option<Arc<NamedComplexLinetype>>, ComplexWalk) {
        let DefnContext { doc, viewport, complex_possible, .. } = *self.ctx;
        let MemberStyle { on_l0, lt_is_byblock, lt_l0, .. } = self.style;
        // An MLINE's linetypes are its elements': ByBlock and a layer-0 ByLayer
        // inherit from the INSERT, anything else is the element's own.
        match geom.element_linetype.as_deref() {
            Some(element) => {
                let byblock = element.eq_ignore_ascii_case("byblock");
                let bylayer = element.is_empty() || element.eq_ignore_ascii_case("bylayer");
                let own = if byblock {
                    None
                } else {
                    named_complex_linetype(
                        doc,
                        crate::entities::mline::element_linetype_name(
                            doc,
                            &self.sub.common().layer,
                            element,
                            viewport,
                        ),
                    )
                };
                let inherited_l0 = bylayer && on_l0;
                let walks = geom.points.len() >= 2
                    && (own.is_some() || (complex_possible && (byblock || inherited_l0)));
                (
                    byblock,
                    inherited_l0,
                    own,
                    if walks {
                        ComplexWalk::Points
                    } else {
                        ComplexWalk::None
                    },
                )
            }
            None => (
                lt_is_byblock && !own_lt,
                lt_l0 && !own_lt,
                self.own_complex.clone(),
                complex_walk,
            ),
        }
    }

    /// What a wire's complex linetype walks: the member's whole path, once, the
    /// wire's own points, or nothing.
    fn path_walk(
        &self,
        geom: &crate::display::wire_model::WireGeom,
        world_width: f32,
        polyline_path: &mut WalkedPath,
    ) -> ComplexWalk {
        let Self { walks_complex, walks_whole_path, .. } = *self;
        // Only a polyline walks a band, with the widths of its whole path.
        if !(walks_complex || walks_whole_path)
            || geom.points.len() < 2
            || (!walks_whole_path && (world_width != 0.0 || !geom.taper_widths.is_empty()))
            || !geom.fill_tris.is_empty()
        {
            ComplexWalk::None
        } else if let Some((path, closure, band)) = polyline_path.take() {
            ComplexWalk::Path(Arc::new(path), closure, band.map(Arc::new))
        } else if walks_whole_path {
            ComplexWalk::Covered
        } else {
            ComplexWalk::Points
        }
    }

    fn local_wire(&self, wire: WireModel, polyline_path: &mut WalkedPath) -> LocalWire {
        let Self { ctx, sub, is_proxy, frame_mode, frame_plots, .. } = *self;
        let DefnContext { doc, bg_color, depth_map, .. } = *ctx;
        let MemberStyle {
            pat_len, pat, lw_px, layer_locked, layer_plottable, on_l0, transparency_is_byblock,
            transparency_l0, lw_is_byblock, lw_l0, ..
        } = self.style;
        let implicit_node = wire.implicit_node_snap();
        let implicit_tangent = wire.implicit_line_tangent();
        let own_rank = wire.depth_override().unwrap_or(0.0);
        let own = OwnStyle {
            color: wire.color,
            aci: wire.aci,
            pattern: (wire.pattern_length(), wire.pattern()),
            line_weight_px: wire.line_weight_px,
        };
        let geom = std::sync::Arc::unwrap_or_clone(wire.geom);

        // Geometry is stored absolute; the double-single (high/low) render path
        // keeps it precise at UTM scale, so no per-defn offset is subtracted.
        // SDF text wires have no points/fills — fold in the glyph-quad positions
        // so the view-frustum cull uses the text's real box, not a degenerate
        // point at the block origin (which would drop the text entirely).
        // `pick_tris` is in here for the same reason `fill_tris` is: hit-testing
        // rejects on this box before it looks at the triangles, so a box drawn
        // only around `points` would make a block child's thickness wall or wide
        // polyline band unpickable — `points` merely bounds those.
        let aabb_local = aabb_from_points_iter(
            geom.points
                .iter()
                .copied()
                .chain(geom.fill_tris.iter().copied())
                .chain(geom.pick_tris.iter().copied())
                .chain(geom.text_verts.iter().map(|v| v.pos)),
        );
        let is_fill_only = geom.points.is_empty() && !geom.fill_tris.is_empty();
        // A mask the tessellator flagged itself (a leader's or a
        // dimension's background fill) covers with the canvas too.
        let own_mask = wire.bg_adapt.as_deref().is_some_and(|adapt| adapt.canvas_color);
        let WireMask { preserve_color, canvas_color, contrast_bg } =
            wire_mask(sub, &geom, is_fill_only, own_mask);
        // Hidden reference geometry is never drawn, so it has no linetype to
        // walk.
        let complex_walk = if wire.snap_only {
            ComplexWalk::None
        } else {
            self.path_walk(&geom, wire.world_width, polyline_path)
        };

        let look = self.look(&geom, &own);
        // A preview primitive with a linetype or lineweight of its own keeps
        // it; only one drawn in the object's own inherits from the INSERT.
        let own_lt = is_proxy && own.pattern != (pat_len, pat);
        let own_lw = is_proxy && own.line_weight_px != lw_px;
        let (lt_is_byblock, lt_l0, own_complex, complex_walk) =
            self.linetype(&geom, own_lt, complex_walk);
        let mut extras = geom.extras.map(|extras| *extras).unwrap_or_default();
        add_implicit_snaps(&mut extras, implicit_node, implicit_tangent);
        // The tessellator turned colour 7's white and black for the sheet; the
        // set is resolved for its background later (`finalize`). A glyph in
        // the member's own colour goes back to it here, or it reads as an
        // inline colour below and no longer follows the INSERT.
        let turned =
            crate::scene::view::render::adapt_to_bg(wire.color, contrast_bg.unwrap_or(bg_color));
        for vertex in &mut extras.text_verts {
            if vertex.color[..3] == turned[..3] {
                vertex.color[..3].copy_from_slice(&wire.color[..3]);
            }
        }
        let details = LocalWireDetails {
            text_verts: extras.text_verts,
            text_by_layer: if on_l0 { extras.text_by_layer } else { Vec::new() },
            searchable_text: extras.searchable_text,
            fill_tris: extras.fill_tris,
            fill_tris_low: extras.fill_tris_low,
            pick_tris: extras.pick_tris,
            pick_tris_low: extras.pick_tris_low,
        }
        .into_optional();
        LocalWire {
            plot_member: (!doc.header.plotstyle_mode).then_some(sub.common().handle),
            points: geom.points.into_vec(),
            points_low: geom.points_low.into_dense(),
            is_point: matches!(sub, EntityType::Point(_)),
            point_marker: wire.point_marker,
            details,
            key_vertices: geom.key_vertices,
            snap_pts: extras.snap_pts,
            tangent_geoms: extras.tangent_geoms,
            fill_is_3d: wire.fill_is_3d,
            fill_is_2d_solid: wire.fill_is_2d_solid,
            solid_normal: extras.solid_normal,
            color: look.color,
            layer_locked,
            contrast_bg,
            preserve_color,
            canvas_color,
            aci: look.aci,
            pattern_length: look.pattern_length,
            pattern: look.pattern,
            line_weight_px: if is_proxy { wire.line_weight_px } else { lw_px },
            pattern_stations: extras.pattern_stations,
            world_width: wire.world_width,
            taper_widths: extras.taper_widths,
            plinegen: wire.plinegen,
            snap_only: wire.snap_only,
            region_boundary_click: wire.region_boundary_click,
            plot_visible: wire.plot_visible
                && !wire.snap_only
                && frame_mode.is_none_or(|mode| mode == 1)
                && frame_plots
                && (on_l0 || layer_plottable),
            plot_l0: on_l0,
            source_layer: Arc::clone(&self.source_layer),
            hide_unselected: frame_mode == Some(0),
            is_fill_only,
            color_is_byblock: look.color_is_byblock,
            transparency_is_byblock,
            lt_is_byblock,
            entity_lt_scale: sub.common().linetype_scale as f32,
            complex_walk,
            own_complex,
            complex_lt_scale: (doc.header.linetype_scale * sub.common().linetype_scale) as f32,
            dash_closure: wire.dash_closure,
            lw_is_byblock: lw_is_byblock && !own_lw,
            color_l0: look.color_l0,
            transparency_l0,
            lt_l0,
            lw_l0: lw_l0 && !own_lw,
            aabb_local,
            // A wipeout's frame sits half a rank above its own mask, as at
            // the top level (convert/tess.rs). At the mask's rank the later
            // mask pass ties the depth test and erases part of the
            // anti-aliased frame, and the frame's fringe then hides a
            // coincident outline drawn after it in a bead pattern.
            local_rank: depth_map.get(&sub.common().handle.value()).map_or(0.0, |d| {
                if matches!(sub, EntityType::Wipeout(_)) {
                    d[0] + 0.5 * d[1]
                } else if is_proxy {
                    // Its fills stay under its lines, within its own slot.
                    d[0] + own_rank * d[1]
                } else {
                    d[0]
                }
            }),
            follows_previous_stroke: false,
            follows_scale: false,
        }
    }
}

/// How a wire's colour meets the canvas: as it is, as the canvas itself, or
/// against a background of its own.
struct WireMask {
    preserve_color: bool,
    canvas_color: bool,
    contrast_bg: Option<[f32; 4]>,
}

fn wire_mask(
    sub: &EntityType,
    geom: &crate::display::wire_model::WireGeom,
    is_fill_only: bool,
    own_mask: bool,
) -> WireMask {
    let mtext_has_background = matches!(
        sub,
        EntityType::MText(text) if text.background_fill_flags & 0x01 != 0
    );
    let preserve_color = (mtext_has_background && is_fill_only) || own_mask;
    let canvas_color = own_mask
        || is_fill_only
            && matches!(
                sub,
                EntityType::MText(text) if text.background_fill_flags & 0x02 != 0
            );
    let contrast_bg =
        if !preserve_color && (!geom.text_verts.is_empty() || !geom.points.is_empty()) {
            tessellate::explicit_mtext_background(sub)
        } else {
            None
        };
    WireMask { preserve_color, canvas_color, contrast_bg }
}

/// The node and the line tangent a wire leaves unsaid.
fn add_implicit_snaps(
    extras: &mut crate::display::wire_model::WireExtras,
    node: Option<glam::DVec3>,
    tangent: Option<TangentGeom>,
) {
    if extras.snap_pts.is_empty() {
        if let Some(node) = node {
            extras.snap_pts.push((node, SnapHint::Node));
        }
    }
    if extras.tangent_geoms.is_empty() {
        if let Some(tangent) = tangent {
            extras.tangent_geoms.push(tangent);
        }
    }
}

/// Coordinate cap for invalid or impractical extents.
const SANE_EXTENT: f64 = 1.0e8;

fn is_unreasonable_extent(e: &EntityType) -> bool {
    // Drop degenerate primitives and impractical coordinate ranges.
    match e {
        EntityType::Circle(c) => c.radius.abs() < 1.0e-9 || c.radius.abs() > SANE_EXTENT,
        EntityType::Arc(a) => a.radius.abs() < 1.0e-9 || a.radius.abs() > SANE_EXTENT,
        EntityType::Ellipse(el) => {
            let mx = el.major_axis.x.abs() + el.major_axis.y.abs() + el.major_axis.z.abs();
            mx < 1.0e-9
                || el.major_axis.x.abs() > SANE_EXTENT
                || el.major_axis.y.abs() > SANE_EXTENT
                || el.major_axis.z.abs() > SANE_EXTENT
        }
        _ => false,
    }
}
