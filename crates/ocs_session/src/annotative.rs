//! Shared annotative-object detection + annotation-scale resolution.
//!
//! Both the Properties panel (Annotative row / applied scale name) and the
//! tessellation bake (which scales annotative content by the current annotation
//! scale) must agree on *which* entities are annotative — so that logic lives
//! here, once. An entity is annotative if it carries a per-object annotation
//! context, legacy annotative XDATA, or an entity-level annotative flag, unless
//! an explicit object or block-definition flag disables annotation scaling. Text
//! style state is consulted while creating an object and when an explicit
//! annotation-style update is requested; changing a style alone does not
//! retroactively scale existing text.

use document::entities::{EntityCommon, EntityType};
use document::objects::{
    HatchLoopContext, HatchScaleContext, Layout, MTextContext, ObjectContextData,
    ObjectContextKind, ObjectType,
};
use document::tables::BlockRecord;
use document::types::{Vector2, Vector3};
use document::{Document, Handle};
use std::borrow::Cow;
pub use crate::entities::annotative::{as_dict, mleader_is_annotative, object_is_annotative};
pub use crate::entities::annotative::{
    active_context_in, apply_attribute_context,
    apply_mtext_context, attribute_scales, block_annotation_flag,
    context_ratio_in, explicit_annotation_flag,
    place_attribute_for_annotation_scale,
};
pub use crate::entities::annotative::{
    is_annotative, object_scale_memberships, scale_handle_by_name,
};
pub use crate::entities::annotative::annotation_scales_dict;
pub use crate::entities::annotative::{
    create_annotation_context, ensure_scale_object, root_named_dict_handle,
};
pub use crate::entities::annotative::{annotative_marker, set_annotative_marker};

/// MSLTSCALE: whether model-space linetypes follow the annotation scale. A
/// drawing that doesn't store the variable gets its default, on.
pub fn model_linetypes_follow_annotation(doc: &Document) -> bool {
    doc.drawing_variable("MSLTSCALE")
        .and_then(|value| value.trim().parse::<i32>().ok())
        != Some(0)
}

/// Set the per-object annotative flag on the entity types that carry one
/// (MTEXT, MULTILEADER, ATTRIB and ATTDEF). Turning it off also strips the per-object annotation
/// context and legacy markers via [`clear_annotation_context`] so the object
/// stops resolving annotative; turning it on leaves the base geometry as the
/// single (implicit, current-scale) representation. TEXT uses a context rather
/// than a native flag; other entity types are not toggled here.
pub fn set_entity_annotative(doc: &mut Document, handle: Handle, want: bool) {
    set_annotative_marker(doc, handle, want);
    if let Some(e) = doc.get_entity_mut(handle) {
        match e {
            EntityType::MText(t) => t.is_annotative = want,
            EntityType::MultiLeader(m) => m.enable_annotation_scale = want,
            EntityType::AttributeEntity(attribute) => attribute.flags.annotative = want,
            EntityType::AttributeDefinition(attribute) => attribute.flags.annotative = want,
            _ => {}
        }
    }
    if !want {
        clear_annotation_context(doc, handle);
    }
}

/// Make an INSERT's attribute annotative or not, as the attribute editor's
/// Annotative box does: the flag and the object's own marker. The attribute
/// keeps its height, the paper height at the current scale.
pub fn set_attribute_annotative(
    doc: &mut Document,
    insert: Handle,
    index: usize,
    want: bool,
) {
    if !doc.app_ids.contains("AcadAnnotative") {
        let mut a = document::tables::AppId::new("AcadAnnotative");
        a.handle = doc.allocate_handle();
        let _ = doc.app_ids.add(a);
    }
    let app_handle = doc.app_ids.get("AcadAnnotative").map(|a| a.handle.value());
    if let Some(EntityType::Insert(ins)) = doc.get_entity_mut(insert) {
        if let Some(attribute) = ins.attributes.get_mut(index) {
            attribute.flags.annotative = want;
            // Turned off, the marker stays and says so: `{ 1, 0 }`.
            let mut marker = annotative_marker(true);
            if let Some(values) = marker.as_mut() {
                values[3] = document::xdata::XDataValue::Integer16(i16::from(want));
            }
            crate::entities::dispatch::replace_xdata_record(
                &mut attribute.common,
                "AcadAnnotative",
                app_handle,
                marker,
            );
        }
    }
}

pub fn supports_annotation_context(entity: &EntityType) -> bool {
    match entity {
        EntityType::Insert(_)
        | EntityType::Text(_)
        | EntityType::MText(_)
        | EntityType::MultiLeader(_)
        | EntityType::AttributeEntity(_)
        | EntityType::AttributeDefinition(_)
        | EntityType::Leader(_)
        | EntityType::Tolerance(_)
        | EntityType::Hatch(_) => true,
        EntityType::Dimension(dimension) => {
            !matches!(&**dimension, document::entities::Dimension::Arc(_))
        }
        _ => false,
    }
}

/// True when `common` belongs to an annotative object whose per-object scale
/// contexts are *all* bound to scales other than the current one — an
/// off-scale representation that must stay hidden. A drawing may materialise
/// each annotation scale as its own object (e.g. a block insert per scale on a
/// "0 @ <scale>" layer); only the current scale's representation should draw.
///
/// False for non-annotative objects, including disabled objects with obsolete
/// contexts, and for objects whose contexts include the current scale. Gated
/// on an extension dictionary so most non-annotative entities skip the lookup.
pub fn annotative_offscale_for(
    doc: &Document,
    common: &EntityCommon,
    scale_handle: Option<Handle>,
    all_visible: bool,
) -> bool {
    let has_xdictionary = common.xdictionary_handle.is_some_and(|h| !h.is_null());
    if !has_xdictionary {
        return annotative_reference_without_scale(doc, common);
    }
    if all_visible {
        return false;
    }
    if explicit_annotation_flag(doc, common) == Some(false) {
        return false;
    }
    let scales = object_scale_memberships(doc, common.handle);
    if scales.is_empty() {
        return false;
    }
    // An object drawn directly on a sheet shows at the sheet's own scale,
    // whatever scale the caller draws at. A sheet that stores none keeps every
    // object on it.
    if let Some(record) = paper_space_record(doc, common) {
        return block_sheet_annotation_scale(doc, record)
            .is_some_and(|sheet| !scales.iter().any(|(_, member)| *member == sheet));
    }
    match scale_handle {
        Some(handle) => !scales.iter().any(|(_, member)| *member == handle),
        None => !scales
            .iter()
            .any(|(name, _)| name.eq_ignore_ascii_case(&doc.header.current_annotation_scale)),
    }
}
/// A model-space reference to an annotative block that supports no annotation
/// scale at all (no context chain, as some writers leave it). It has no
/// representation to draw, so it stays hidden even with ANNOALLVISIBLE on and
/// stays out of the extents (#3923). References placed here always get the
/// current scale.
fn annotative_reference_without_scale(doc: &Document, common: &EntityCommon) -> bool {
    if common.owner_handle.is_null() || common.owner_handle != doc.header.model_space_block_handle {
        return false;
    }
    let Some(EntityType::Insert(insert)) = doc.get_entity(common.handle) else {
        return false;
    };
    crate::entities::annotative::annotation_flag(&common.extended_data) != Some(false)
        && block_annotation_flag(doc, &insert.block_name) == Some(true)
}

/// The `*Paper_Space` record `common` is drawn in directly, if it is.
fn paper_space_record<'a>(doc: &'a Document, common: &EntityCommon) -> Option<&'a BlockRecord> {
    doc.block_records
        .iter()
        .find(|record| record.handle == common.owner_handle)
        .filter(|record| record.name.to_ascii_uppercase().starts_with("*PAPER_SPACE"))
}

fn block_sheet_annotation_scale(doc: &Document, record: &BlockRecord) -> Option<Handle> {
    match doc.objects.get(&record.layout) {
        Some(ObjectType::Layout(layout)) if layout.block_record == record.handle => {
            sheet_annotation_scale(doc, layout)
        }
        _ => None,
    }
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// How many times this thread read the scale a layout's sheet stores
    /// (`sheet_annotation_scale`).
    pub static SHEET_SCALE_LOOKUPS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

/// The annotation scale a layout's sheet stores: the one its overall viewport
/// keeps in `ASDK_XREC_ANNOTATION_SCALE_INFO`. `None` for Model and for a
/// sheet that stores none. Read through the layout's own list and block of
/// viewports and the viewport's own extension dictionary, never by walking
/// the whole drawing: the filter asks for it for every annotative object on a
/// sheet.
pub fn sheet_annotation_scale(doc: &Document, layout: &Layout) -> Option<Handle> {
    #[cfg(any(test, feature = "test-hooks"))]
    SHEET_SCALE_LOOKUPS.with(|count| count.set(count.get() + 1));
    if layout.block_record.is_null() || layout.block_record == doc.header.model_space_block_handle {
        return None;
    }
    // The sheet is the one every other caller finds, by the layout's stored
    // order. That search stays within the layout's list when the list holds
    // a viewport numbered 1 or less, and reads the layout's block otherwise,
    // as for a sheet numbered 2. A layout with no viewport in its list or its
    // block has no sheet: the search would then look through the whole
    // drawing.
    let owns = |handle: &Handle| {
        matches!(doc.get_entity(*handle), Some(EntityType::Viewport(viewport))
            if viewport.common.owner_handle == layout.block_record)
    };
    let has_viewports = layout.viewports.iter().any(owns)
        || doc
            .block_records
            .iter()
            .find(|record| record.handle == layout.block_record)
            .is_some_and(|record| record.entity_handles.iter().any(owns));
    if !has_viewports {
        return None;
    }
    let sheet = crate::entities::layout_sheet::layout_sheet_viewport_handle(doc, layout);
    let dictionary = doc
        .get_entity(sheet)?
        .common()
        .xdictionary_handle
        .filter(|handle| !handle.is_null())?;
    let ObjectType::Dictionary(dictionary) = doc.objects.get(&dictionary)? else {
        return None;
    };
    let record = dictionary.get("ASDK_XREC_ANNOTATION_SCALE_INFO")?;
    let ObjectType::XRecord(record) = doc.objects.get(&record)? else {
        return None;
    };
    let scale = record.annotation_scale_handle()?;
    matches!(doc.objects.get(&scale), Some(ObjectType::Scale(_))).then_some(scale)
}

/// The drawing's 1:1 annotation scale other than `except`: the one named
/// "1:1", else the first other scale of that ratio by handle, so the answer
/// does not depend on the order the objects are kept in.
pub fn unit_annotation_scale(doc: &Document, except: Option<Handle>) -> Option<Handle> {
    scale_handle_by_name(doc, "1:1")
        .filter(|handle| Some(*handle) != except)
        .or_else(|| {
            doc.objects
                .iter()
                .filter_map(|(handle, object)| match object {
                    ObjectType::Scale(scale)
                        if Some(*handle) != except
                            && !scale.is_temporary
                            && (scale.factor() - 1.0).abs() <= 1.0e-9 =>
                    {
                        Some(*handle)
                    }
                    _ => None,
                })
                .min()
        })
}

pub fn annotation_scale_handles_for_entity(
    doc: &Document,
    entity_handle: Handle,
) -> Vec<Handle> {
    object_scale_memberships(doc, entity_handle)
        .into_iter()
        .map(|(_, scale_handle)| scale_handle)
        .collect()
}

/// Remove the per-object context representation that applies to `scale_handle`,
/// keeping the object's other representations. When that was the object's last
/// representation the whole context chain (and the annotative markers) are torn
/// down via [`clear_annotation_context`] so the object becomes non-annotative.
/// Returns `true` if a representation was removed.
pub fn remove_annotation_context_for_scale(
    doc: &mut Document,
    entity: Handle,
    scale_handle: Handle,
) -> bool {
    let Some(coll_h) = annotation_scales_dict(doc, entity) else {
        return false;
    };
    // Find the leaf that applies to this scale.
    let leaf = as_dict(doc, coll_h).and_then(|c| {
        c.entries.iter().find_map(|(_, lh)| {
            matches!(
                doc.objects.get(lh),
                Some(ObjectType::ObjectContextData(o)) if o.scale == scale_handle
            )
            .then_some(*lh)
        })
    });
    let Some(leaf_h) = leaf else {
        return false;
    };
    // If this is the object's only representation, fully de-annotate it (drop the
    // whole chain AND the native flag, like the Yes→No toggle) so it stops
    // resolving annotative; otherwise drop just this leaf.
    let last = as_dict(doc, coll_h)
        .map(|c| c.entries.len() <= 1)
        .unwrap_or(true);
    if last {
        set_entity_annotative(doc, entity, false);
        return true;
    }
    remove_attribute_contexts_for_scale(doc, entity, scale_handle);
    let removed_default = match doc.objects.get(&leaf_h) {
        Some(ObjectType::ObjectContextData(leaf)) if leaf.is_default => Some(leaf.scale),
        _ => None,
    };
    doc.objects.remove(&leaf_h);
    if let Some(ObjectType::Dictionary(coll)) = doc.objects.get_mut(&coll_h) {
        coll.entries.retain(|(_, h)| *h != leaf_h);
    }
    // The object's own data is its default representation's. When that one
    // goes, the first remaining representation becomes the default and the
    // object takes its placement and size.
    if let Some(old_scale) = removed_default {
        promote_default_context(doc, entity, coll_h, old_scale);
    }
    true
}

/// The attributes of a reference lose their placements for a scale with it.
/// When that was the default one, they store the next, as the reference does.
fn remove_attribute_contexts_for_scale(doc: &mut Document, insert: Handle, scale: Handle) {
    let Some(EntityType::Insert(reference)) = doc.get_entity(insert).cloned() else {
        return;
    };
    for (index, mut attribute) in reference.attributes.into_iter().enumerate() {
        let leaves = insert_attribute_context_handles(doc, &attribute);
        let leaf_scale = |doc: &Document, leaf: &Handle| match doc.objects.get(leaf) {
            Some(ObjectType::ObjectContextData(leaf)) => Some((leaf.scale, leaf.is_default)),
            _ => None,
        };
        let Some((gone, was_default)) = leaves.iter().find_map(|leaf| {
            leaf_scale(doc, leaf).filter(|(s, _)| *s == scale).map(|(_, default)| (*leaf, default))
        }) else {
            continue;
        };
        let next = leaves.iter().find(|leaf| **leaf != gone).copied();
        if let (true, Some(next)) = (was_default, next) {
            let next_scale = leaf_scale(doc, &next).map(|(scale, _)| scale);
            if place_attribute_for_annotation_scale(doc, &mut attribute, next_scale) {
                if let Some(EntityType::Insert(reference)) = doc.get_entity_mut(insert) {
                    reference.attributes[index] = attribute.clone();
                }
            }
            if let Some(ObjectType::ObjectContextData(leaf)) = doc.objects.get_mut(&next) {
                leaf.is_default = true;
            }
        }
        if let Some(ObjectType::Dictionary(collection)) =
            attribute_scales(doc, &attribute.common).and_then(|h| doc.objects.get_mut(&h))
        {
            collection.entries.retain(|(_, leaf)| *leaf != gone);
        }
        doc.objects.remove(&gone);
    }
}

fn promote_default_context(doc: &mut Document, entity: Handle, coll_h: Handle, old_scale: Handle) {
    let Some(next) = as_dict(doc, coll_h).and_then(|c| c.entries.first().map(|(_, h)| *h)) else {
        return;
    };
    let next_leaf = match doc.objects.get_mut(&next) {
        Some(ObjectType::ObjectContextData(leaf)) => {
            let cloned = leaf.clone();
            leaf.is_default = true;
            cloned
        }
        _ => return,
    };
    let new_scale = next_leaf.scale;
    let inverse = |doc: &Document, scale: Handle| match doc.objects.get(&scale) {
        Some(ObjectType::Scale(scale)) => Some(scale.inverse_factor()),
        _ => None,
    };
    let ratio = match (inverse(doc, new_scale), inverse(doc, old_scale)) {
        (Some(new), Some(old))
            if old.abs() > 1e-12 && (new / old).is_finite() && new / old > 0.0 =>
        {
            new / old
        }
        _ => 1.0,
    };
    let Some(current) = doc.get_entity(entity) else {
        return;
    };
    let mut placed = current.clone();
    apply_object_context(doc, &mut placed, &next_leaf);
    match &mut placed {
        EntityType::Text(text) => text.height *= ratio,
        EntityType::MText(mtext) => {
            mtext.height *= ratio;
            mtext.rectangle_width *= ratio;
            crate::entities::mtext_columns::scale_columns(&mut mtext.column_data, ratio);
        }
        EntityType::AttributeDefinition(attribute) => attribute.height *= ratio,
        _ => {}
    }
    if let Some(slot) = doc.get_entity_mut(entity) {
        *slot = placed;
    }
}

/// Resolve the representation leaf used by the drawing's current annotation
/// scale. Broken scale handles are ignored. When the current named scale is
/// absent, the leaf explicitly marked as the native/default representation is
/// preferred, followed by the first valid leaf.
pub fn active_object_context_for_scale(
    doc: &Document,
    entity: Handle,
    scale_handle: Option<Handle>,
) -> Option<&ObjectContextData> {
    // An entity with no scale representations has no context, whatever its
    // flag says. Ask for them first: the flag of a block reference needs a
    // search for its definition, and this runs for each entity of a pass.
    let collection = annotation_scales_dict(doc, entity)?;
    if doc
        .get_entity(entity)
        .is_some_and(|entity| explicit_annotation_flag(doc, entity.common()) == Some(false))
    {
        return None;
    }
    active_context_in(doc, collection, scale_handle)
}

/// Reset every alternate annotation-scale representation to the placement of
/// the representation displayed at `scale_handle`. The leaf identity, scale
/// handle and default marker stay intact; only the context payload is copied.
pub fn reset_annotation_context_positions(
    doc: &mut Document,
    entity: Handle,
    scale_handle: Option<Handle>,
) -> bool {
    let Some(source) = active_object_context_for_scale(doc, entity, scale_handle) else {
        return false;
    };
    let source_handle = source.handle;
    let sync_default = source.is_default && !matches!(source.kind, ObjectContextKind::Dim(_));
    if sync_default {
        sync_annotation_context_from_entity(doc, entity, scale_handle);
    }
    let Some(ObjectType::ObjectContextData(source)) = doc.objects.get(&source_handle) else {
        return false;
    };
    let source_kind = source.kind.clone();
    let targets: Vec<Handle> = annotation_scales_dict(doc, entity)
        .and_then(|collection| as_dict(doc, collection))
        .map(|collection| {
            collection
                .entries
                .iter()
                .map(|(_, handle)| *handle)
                .filter(|handle| *handle != source_handle)
                .collect()
        })
        .unwrap_or_default();

    let mut changed = false;
    for handle in &targets {
        let Some(ObjectType::ObjectContextData(context)) = doc.objects.get_mut(handle) else {
            continue;
        };
        if context.kind != source_kind {
            context.kind = source_kind.clone();
            changed = true;
        }
    }
    crate::entities::text_start::start_copies(doc, entity, Some(source_handle), &targets);
    changed
}

pub fn effective_annotation_scale_for(
    doc: &Document,
    entity: &EntityType,
    fallback: f32,
    scale_handle: Option<Handle>,
) -> f32 {
    let context_annotative = is_annotative(doc, entity);
    let style_annotative = annotation_style_is_annotative(doc, entity);
    // An annotative object is scaled at the scales it has a representation
    // for. Text is the case where the style alone proves nothing: a text style
    // can be turned annotative long after text was drawn in it, and that text
    // keeps its stored height until it is explicitly converted — which is what
    // `is_annotative` already says by ignoring the style for TEXT. Scaling on
    // the style regardless contradicted it, and a drawing whose text sits on a
    // style someone flagged annotative, with no object contexts anywhere, came
    // out at the whole annotation scale too large.
    //
    // A dimension, leader, tolerance or table is different: there the style is
    // the standard signal and still counts on its own.
    let text_like = matches!(
        entity,
        EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::AttributeEntity(_)
            | EntityType::AttributeDefinition(_)
    );
    if !context_annotative && (text_like || !style_annotative) {
        return 1.0;
    }
    // Annotative TEXT/MTEXT store the model height of their default (native)
    // scale representation; another scale draws it at the ratio of the two.
    // A scale the object has no representation for shows the stored one.
    if matches!(entity, EntityType::Text(_) | EntityType::MText(_)) {
        return text_context_ratio(doc, entity.common().handle, scale_handle)
            .map_or(1.0, |ratio| ratio as f32);
    }
    // The other annotations are drawn at the displayed scale itself, a
    // MULTILEADER by its ratio to the scale its context is stored at. They too
    // show their own representation when they have none for that scale.
    if matches!(
        entity,
        EntityType::Dimension(_)
            | EntityType::Leader(_)
            | EntityType::Tolerance(_)
            | EntityType::Table(_)
            | EntityType::MultiLeader(_)
    ) {
        return other_representation_scale(doc, entity, scale_handle)
            .map_or(fallback, |scale| scale as f32);
    }

    text_context_ratio(doc, entity.common().handle, scale_handle)
        .map_or(fallback, |ratio| ratio as f32)
}

/// The scale of the representation an object shows in place of the one it has
/// not got for the scale `scale_handle` (the displayed one when `None`).
pub fn other_representation_scale(
    doc: &Document,
    entity: &EntityType,
    scale_handle: Option<Handle>,
) -> Option<f64> {
    let shown = active_object_context_for_scale(doc, entity.common().handle, scale_handle)?;
    let Some(ObjectType::Scale(scale)) = doc.objects.get(&shown.scale) else {
        return None;
    };
    let is_displayed = scale_handle.map_or_else(
        || {
            let displayed = &doc.header.current_annotation_scale;
            scale.name.eq_ignore_ascii_case(displayed)
        },
        |displayed| shown.scale == displayed,
    );
    let factor = match entity {
        EntityType::MultiLeader(ml) => ml.context.scale_factor,
        _ => scale.inverse_factor(),
    };
    (!is_displayed && factor.is_finite() && factor > 0.0).then_some(factor)
}

/// How much larger the representation at `scale_handle` (the displayed scale
/// when `None`) draws than the object's default representation: the ratio of
/// their model-per-paper factors. `None` when either is missing.
pub fn text_context_ratio(
    doc: &Document,
    handle: Handle,
    scale_handle: Option<Handle>,
) -> Option<f64> {
    context_ratio_in(doc, annotation_scales_dict(doc, handle)?, scale_handle)
}

fn text_horizontal(value: i16) -> document::entities::TextHorizontalAlignment {
    use document::entities::TextHorizontalAlignment;
    match value {
        1 => TextHorizontalAlignment::Center,
        2 => TextHorizontalAlignment::Right,
        3 => TextHorizontalAlignment::Aligned,
        4 => TextHorizontalAlignment::Middle,
        5 => TextHorizontalAlignment::Fit,
        _ => TextHorizontalAlignment::Left,
    }
}

fn apply_dimension_context(
    dimension: &mut document::entities::Dimension,
    context: &document::objects::DimContext,
    doc: &Document,
) {
    use document::entities::Dimension;
    use document::objects::DimSubtype;

    {
        let base = dimension.base_mut();
        base.text_middle_point.x = context.def_pt.x;
        base.text_middle_point.y = context.def_pt.y;
        base.text_rotation = context.text_rotation;
        base.text_user_positioned = context.is_def_textloc;
        base.flip_arrow1 = context.flip_arrow1;
        base.flip_arrow2 = context.flip_arrow2;
        if let Some(record) = doc.block_records.iter().find(|r| r.handle == context.block) {
            base.block_name.clone_from(&record.name);
        }
    }

    // A context also keeps the fit settings its scale was drawn with, and
    // `override_code` flags which of them it overrides, one bit each in the
    // order stored: DIMTOFL, DIMSOXD, DIMATFIT, DIMTIX, DIMTMOVE. Without them
    // a 1:50 context drawn with a leader (DIMTMOVE 1) under a style without
    // one lost its leader. An override on the dimension itself still wins.
    // DIMATFIT stays with the style: its field is one bit, the variable has
    // four values.
    {
        use crate::entities::dim_override as ov;
        let common = &mut dimension.base_mut().common;
        for (bit, code, value) in [
            (1, ov::DIMTOFL, context.dimtofl),
            (2, ov::DIMSOXD, context.dimosxd),
            (8, ov::DIMTIX, context.dimtix),
            (16, ov::DIMTMOVE, context.dimtmove),
        ] {
            if context.override_code & bit != 0 && ov::int(&common.extended_data, code).is_none() {
                ov::set_on_common(
                    common,
                    code,
                    Some(document::xdata::XDataValue::Integer16(value as i16)),
                );
            }
        }
    }

    match (&context.subtype, dimension) {
        (DimSubtype::Aligned { dimline_pt }, Dimension::Aligned(dim)) => {
            dim.definition_point = *dimline_pt;
            dim.base.definition_point = *dimline_pt;
        }
        (DimSubtype::Aligned { dimline_pt }, Dimension::Linear(dim)) => {
            dim.definition_point = *dimline_pt;
            dim.base.definition_point = *dimline_pt;
        }
        (DimSubtype::Angular { arc_pt }, Dimension::Angular2Ln(dim)) => {
            dim.dimension_arc = *arc_pt;
            dim.base.definition_point = *arc_pt;
        }
        (DimSubtype::Angular { arc_pt }, Dimension::Angular3Pt(dim)) => {
            dim.definition_point = *arc_pt;
            dim.base.definition_point = *arc_pt;
        }
        (
            DimSubtype::Diametric {
                first_arc_pt,
                def_pt,
            },
            Dimension::Diameter(dim),
        ) => {
            dim.angle_vertex = *first_arc_pt;
            dim.definition_point = *def_pt;
            dim.base.definition_point = *def_pt;
        }
        (DimSubtype::Radial { first_arc_pt }, Dimension::Radius(dim)) => {
            dim.definition_point = *first_arc_pt;
            dim.base.definition_point = *first_arc_pt;
        }
        (
            DimSubtype::RadialLarge {
                first_arc_pt,
                ovr_center,
                jog_point,
            },
            Dimension::LargeRadial(dim),
        ) => {
            dim.chord_point = *first_arc_pt;
            dim.override_center = *ovr_center;
            dim.jog_point = *jog_point;
        }
        (
            DimSubtype::Ordinate {
                feature_location_pt,
                leader_endpt,
            },
            Dimension::Ordinate(dim),
        ) => {
            dim.feature_location = *feature_location_pt;
            dim.leader_endpoint = *leader_endpt;
        }
        _ => {}
    }
}

/// Move the stored representations of an INSERT-owned ATTRIB with its grip.
/// The ATTRIB is not a top-level document entity, so the normal entity
/// context synchronization cannot reach these leaves.
pub fn translate_insert_attribute_contexts(
    doc: &mut Document,
    attribute: &document::entities::AttributeEntity,
    delta: glam::DVec3,
) -> bool {
    let mut changed = false;
    for handle in insert_attribute_context_handles(doc, attribute) {
        let Some(ObjectType::ObjectContextData(leaf)) = doc.objects.get_mut(&handle) else {
            continue;
        };
        let ObjectContextKind::MTextAttribute(context) = &mut leaf.kind else {
            continue;
        };
        context.insertion.x += delta.x;
        context.insertion.y += delta.y;
        context.alignment.x += delta.x;
        context.alignment.y += delta.y;
        if let Some(embedded) = context.context.as_mut() {
            embedded.mtext.insertion.x += delta.x;
            embedded.mtext.insertion.y += delta.y;
            embedded.mtext.insertion.z += delta.z;
        }
        changed = true;
    }
    changed
}

/// Carry every annotation-scale representation of each INSERT-owned ATTRIB
/// through the same MOVE/ROTATE/SCALE/MIRROR transform as the reference.
/// These attributes are inline on the INSERT, so the top-level entity context
/// walker cannot see their individual dictionaries.
pub fn transform_insert_attribute_contexts(
    doc: &mut Document,
    attributes_before: &[document::entities::AttributeEntity],
    transform: &crate::entities::transform::EntityTransform,
) -> bool {
    let mut changed = false;
    for attribute in attributes_before {
        for handle in insert_attribute_context_handles(doc, attribute) {
            let scale = match doc.objects.get(&handle) {
                Some(ObjectType::ObjectContextData(leaf)) => leaf.scale,
                _ => continue,
            };
            let mut placed = attribute.clone();
            if !place_attribute_for_annotation_scale(doc, &mut placed, Some(scale)) {
                continue;
            }
            let mut entity = EntityType::AttributeEntity(Box::new(placed));
            crate::entities::dispatch::apply_transform(&mut entity, transform);
            let EntityType::AttributeEntity(transformed) = entity else {
                continue;
            };
            let Some(ObjectType::ObjectContextData(leaf)) = doc.objects.get_mut(&handle) else {
                continue;
            };
            let ObjectContextKind::MTextAttribute(context) = &mut leaf.kind else {
                continue;
            };
            context.horizontal_mode = transformed.horizontal_alignment.to_value();
            context.rotation = transformed.rotation;
            context.insertion =
                Vector2::new(transformed.insertion_point.x, transformed.insertion_point.y);
            context.alignment =
                Vector2::new(transformed.alignment_point.x, transformed.alignment_point.y);
            if let (Some(embedded), Some(mtext)) =
                (&mut context.context, &transformed.embedded_mtext)
            {
                sync_mtext_context(&mut embedded.mtext, mtext);
            }
            changed = true;
        }
    }
    changed
}

fn insert_attribute_context_handles(
    doc: &Document,
    attribute: &document::entities::AttributeEntity,
) -> Vec<Handle> {
    attribute_scales(doc, &attribute.common)
        .and_then(|collection| as_dict(doc, collection))
        .map(|collection| {
            collection
                .entries
                .iter()
                .map(|(_, handle)| *handle)
                .collect()
        })
        .unwrap_or_default()
}

/// Capture the context leaves changed by a transform or grip edit. INSERT
/// attributes have their own dictionaries in addition to the INSERT's tree.
pub fn annotation_context_objects_for_entity(
    doc: &Document,
    entity: &EntityType,
) -> Vec<(Handle, ObjectType)> {
    let mut seen = std::collections::HashSet::new();
    let entity_handles: Vec<Handle> = annotation_scales_dict(doc, entity.common().handle)
        .and_then(|collection| as_dict(doc, collection))
        .map(|collection| {
            collection
                .entries
                .iter()
                .map(|(_, handle)| *handle)
                .collect()
        })
        .unwrap_or_default();
    let attribute_handles: Vec<Handle> = match entity {
        EntityType::Insert(insert) => insert
            .attributes
            .iter()
            .flat_map(|attribute| insert_attribute_context_handles(doc, attribute))
            .collect(),
        _ => Vec::new(),
    };
    attribute_handles
        .into_iter()
        .chain(entity_handles)
        .filter(|handle| seen.insert(*handle))
        .filter_map(|handle| {
            doc.objects
                .get(&handle)
                .cloned()
                .map(|object| (handle, object))
        })
        .collect()
}

/// Give each annotative hatch the pattern scale of its default scale
/// representation. The hatch's own pattern lines are that representation's,
/// but files can store another scale beside them (an AR-CONC at 1:100 kept
/// 0.01 where its 1:100 record says 100): Properties then showed 0.0001 on
/// paper instead of 1, and an edit scaled the lines from the wrong base
/// (#5408). Every edit, and each scale added later, starts from this value.
pub fn sync_hatch_scales_to_default_context(doc: &mut Document) {
    let mut fixes = Vec::new();
    for entity in doc.entities() {
        let EntityType::Hatch(hatch) = entity else {
            continue;
        };
        if hatch.common.xdictionary_handle.is_none() {
            continue;
        }
        let default_scale = annotation_context_objects_for_entity(doc, entity)
            .into_iter()
            .find_map(|(_, object)| match object {
                ObjectType::ObjectContextData(context) if context.is_default => {
                    match context.kind {
                        ObjectContextKind::HatchScale(value) => Some(value.pattern_scale),
                        ObjectContextKind::HatchView(value) => Some(value.hatch.pattern_scale),
                        _ => None,
                    }
                }
                _ => None,
            });
        if let Some(scale) = default_scale.filter(|scale| {
            scale.is_finite()
                && *scale > 1.0e-12
                && (scale - hatch.pattern_scale).abs() > 1.0e-9 * scale.max(1.0)
        }) {
            fixes.push((hatch.common.handle, scale));
        }
    }
    for (handle, scale) in fixes {
        if let Some(EntityType::Hatch(hatch)) = doc.get_entity_mut(handle) {
            hatch.pattern_scale = scale;
        }
    }
}

fn apply_hatch_context(hatch: &mut document::entities::Hatch, context: &HatchScaleContext) {
    hatch.pattern.lines.clone_from(&context.pattern_lines);
    hatch.pattern_scale = context.pattern_scale;
    for line in &mut hatch.pattern.lines {
        line.base_point.x += context.pattern_base.x;
        line.base_point.y += context.pattern_base.y;
    }
    let base_paths = std::mem::take(&mut hatch.paths);
    hatch.paths = context
        .loops
        .iter()
        .enumerate()
        .map(|(index, loop_data)| {
            let flags =
                document::entities::BoundaryPathFlags::from_bits(loop_data.loop_type as u32);
            let mut path = if loop_data.supports_context {
                base_paths.get(index).cloned()
            } else {
                loop_data.boundary.clone()
            }
            .unwrap_or_else(|| document::entities::BoundaryPath::with_flags(flags));
            path.flags = flags;
            path
        })
        .collect();
}

/// Give every scale representation of a hatch the boundary the hatch has now:
/// each stores a boundary of its own.
pub fn sync_hatch_boundary_to_contexts(doc: &mut Document, handle: Handle) {
    let Some(entity) = doc.get_entity(handle) else {
        return;
    };
    let EntityType::Hatch(hatch) = entity else {
        return;
    };
    let paths = hatch.paths.clone();
    for (object, _) in annotation_context_objects_for_entity(doc, entity) {
        let Some(ObjectType::ObjectContextData(data)) = doc.objects.get_mut(&object) else {
            continue;
        };
        match &mut data.kind {
            ObjectContextKind::HatchScale(value) => sync_hatch_loops(&mut value.loops, &paths),
            ObjectContextKind::HatchView(value) => sync_hatch_loops(&mut value.hatch.loops, &paths),
            _ => {}
        }
    }
}

fn sync_hatch_loops(loops: &mut Vec<HatchLoopContext>, paths: &[document::entities::BoundaryPath]) {
    let previous = std::mem::take(loops);
    *loops = paths
        .iter()
        .enumerate()
        .map(|(index, path)| {
            let supports_context = previous
                .get(index)
                .map(|loop_data| loop_data.supports_context)
                .unwrap_or(true);
            HatchLoopContext {
                loop_type: path.flags.bits() as i32,
                supports_context,
                boundary: (!supports_context).then(|| path.clone()),
            }
        })
        .collect();
}

pub fn entity_for_annotation_context<'a>(
    doc: &'a Document,
    entity: &'a EntityType,
    scale_handle: Option<Handle>,
) -> Cow<'a, EntityType> {
    let Some(context) = active_object_context_for_scale(doc, entity.common().handle, scale_handle)
    else {
        return Cow::Borrowed(entity);
    };
    // For the default scale representation (`is_default`), the entity's own
    // geometry is authoritative — matching AutoCAD when third-party tools move
    // or explode an entity without updating its default context leaf.
    // Dimensions still apply their context because `DimContext` carries
    // per-scale fit overrides (e.g. DIMTMOVE) not stored on the base entity.
    if context.is_default && !matches!(context.kind, ObjectContextKind::Dim(_)) {
        return Cow::Borrowed(entity);
    }
    let mut placed = entity.clone();
    apply_object_context(doc, &mut placed, context);
    Cow::Owned(placed)
}

fn apply_object_context(doc: &Document, placed: &mut EntityType, context: &ObjectContextData) {
    match (&context.kind, placed) {
        (
            ObjectContextKind::BlkRef {
                rotation,
                insertion,
                scale_factor,
            },
            EntityType::Insert(insert),
        ) => {
            insert.rotation = *rotation;
            insert.insert_point = *insertion;
            insert.set_x_scale(scale_factor.x);
            insert.set_y_scale(scale_factor.y);
            insert.set_z_scale(scale_factor.z);
        }
        (
            ObjectContextKind::Text {
                horizontal_mode,
                rotation,
                insertion,
                alignment,
            },
            EntityType::Text(text),
        ) => {
            text.horizontal_alignment = text_horizontal(*horizontal_mode);
            text.rotation = *rotation;
            text.insertion_point.x = insertion.x;
            text.insertion_point.y = insertion.y;
            let point = text.alignment_point.get_or_insert(Vector3::ZERO);
            point.x = alignment.x;
            point.y = alignment.y;
        }
        (ObjectContextKind::MText(value), EntityType::MText(mtext)) => {
            apply_mtext_context(mtext, value);
        }
        (ObjectContextKind::Dim(value), EntityType::Dimension(dimension)) => {
            apply_dimension_context(dimension, value, doc);
        }
        (ObjectContextKind::MLeader(value), EntityType::MultiLeader(mleader)) => {
            mleader.context.clone_from(value);
        }
        (ObjectContextKind::MTextAttribute(value), EntityType::AttributeEntity(attribute)) => {
            apply_attribute_context(
                &mut attribute.insertion_point,
                &mut attribute.alignment_point,
                &mut attribute.rotation,
                &mut attribute.horizontal_alignment,
                &mut attribute.embedded_mtext,
                value,
            );
        }
        (ObjectContextKind::MTextAttribute(value), EntityType::AttributeDefinition(attribute)) => {
            apply_attribute_context(
                &mut attribute.insertion_point,
                &mut attribute.alignment_point,
                &mut attribute.rotation,
                &mut attribute.horizontal_alignment,
                &mut attribute.embedded_mtext,
                value,
            );
        }
        (ObjectContextKind::Leader(value), EntityType::Leader(leader)) => {
            leader.vertices = value
                .points
                .iter()
                .map(|point| *point + value.insertion_offset)
                .collect();
            leader.horizontal_direction = value.x_direction;
            leader.annotation_offset = value.endpoint_projection;
        }
        (
            ObjectContextKind::Fcf {
                location,
                horizontal_direction,
            },
            EntityType::Tolerance(tolerance),
        ) => {
            tolerance.insertion_point = *location;
            tolerance.direction = *horizontal_direction;
        }
        (ObjectContextKind::HatchScale(value), EntityType::Hatch(hatch)) => {
            apply_hatch_context(hatch, value);
        }
        (ObjectContextKind::HatchView(value), EntityType::Hatch(hatch)) => {
            apply_hatch_context(hatch, &value.hatch);
            hatch.normal = value.view_normal;
            hatch.pattern_angle += value.view_rotation;
        }
        _ => {}
    }
}

fn sync_mtext_context(context: &mut MTextContext, entity: &document::entities::MText) {
    context.attachment = entity.attachment_point as i32;
    context.x_axis_dir = entity
        .dwg_x_direction
        .unwrap_or_else(|| Vector3::new(entity.rotation.cos(), entity.rotation.sin(), 0.0));
    context.insertion = entity.insertion_point;
    context.rect_width = entity.rectangle_width;
    context.rect_height = entity.rectangle_height.unwrap_or(0.0);
    context.extents_width = entity.extents_width;
    context.extents_height = entity.extents_height;
    context.column_type = entity.column_data.column_type as i32;
    if context.column_type == 0 {
        context.columns = None;
    } else {
        let columns = context
            .columns
            .get_or_insert_with(|| document::objects::MTextColumns {
                num_heights: 0,
                width: 0.0,
                gutter: 0.0,
                auto_height: false,
                flow_reversed: false,
                heights: Vec::new(),
            });
        columns.num_heights = entity.column_data.column_count;
        columns.width = entity.column_data.width;
        columns.gutter = entity.column_data.gutter;
        columns.auto_height = entity.column_data.auto_height;
        columns.flow_reversed = entity.column_data.flow_reversed;
        columns.heights.clone_from(&entity.column_data.heights);
    }
}

fn sync_dimension_context(
    context: &mut document::objects::DimContext,
    dimension: &document::entities::Dimension,
    block_handle: Option<Handle>,
) {
    use document::entities::Dimension;
    use document::objects::DimSubtype;

    let base = dimension.base();
    context.def_pt = Vector2::new(base.text_middle_point.x, base.text_middle_point.y);
    context.is_def_textloc = base.text_user_positioned;
    context.text_rotation = base.text_rotation;
    context.flip_arrow1 = base.flip_arrow1;
    context.flip_arrow2 = base.flip_arrow2;
    if let Some(handle) = block_handle {
        context.block = handle;
    }
    match (&mut context.subtype, dimension) {
        (DimSubtype::Aligned { dimline_pt }, Dimension::Aligned(dim)) => {
            *dimline_pt = dim.definition_point;
        }
        (DimSubtype::Aligned { dimline_pt }, Dimension::Linear(dim)) => {
            *dimline_pt = dim.definition_point;
        }
        (DimSubtype::Angular { arc_pt }, Dimension::Angular2Ln(dim)) => {
            *arc_pt = dim.dimension_arc;
        }
        (DimSubtype::Angular { arc_pt }, Dimension::Angular3Pt(dim)) => {
            *arc_pt = dim.definition_point;
        }
        (
            DimSubtype::Diametric {
                first_arc_pt,
                def_pt,
            },
            Dimension::Diameter(dim),
        ) => {
            *first_arc_pt = dim.angle_vertex;
            *def_pt = dim.definition_point;
        }
        (DimSubtype::Radial { first_arc_pt }, Dimension::Radius(dim)) => {
            *first_arc_pt = dim.definition_point;
        }
        (
            DimSubtype::RadialLarge {
                first_arc_pt,
                ovr_center,
                jog_point,
            },
            Dimension::LargeRadial(dim),
        ) => {
            *first_arc_pt = dim.chord_point;
            *ovr_center = dim.override_center;
            *jog_point = dim.jog_point;
        }
        (
            DimSubtype::Ordinate {
                feature_location_pt,
                leader_endpt,
            },
            Dimension::Ordinate(dim),
        ) => {
            *feature_location_pt = dim.feature_location;
            *leader_endpt = dim.leader_endpoint;
        }
        _ => {}
    }
}

/// Copy what an edit changed of an annotative dimension into the representation
/// at `scale_handle`. `before` is the object as it was: the parts the edit left
/// alone keep the place that scale has for them (#5796).
pub fn sync_dimension_edit(
    doc: &mut Document,
    handle: Handle,
    scale_handle: Option<Handle>,
    before: &document::entities::Dimension,
) -> bool {
    let Some((leaf, kept)) =
        active_object_context_for_scale(doc, handle, scale_handle).and_then(|leaf| match &leaf.kind {
            ObjectContextKind::Dim(context) => Some((leaf.handle, context.clone())),
            _ => None,
        })
    else {
        return false;
    };
    let mut old = kept.clone();
    sync_dimension_context(&mut old, before, None);
    if !sync_annotation_context_from_entity(doc, handle, scale_handle) {
        return false;
    }
    let Some(ObjectType::ObjectContextData(leaf)) = doc.objects.get_mut(&leaf) else {
        return false;
    };
    if let ObjectContextKind::Dim(new) = &mut leaf.kind {
        macro_rules! keep_unedited {
            ($($field:ident),*) => {$(
                if new.$field == old.$field {
                    new.$field = kept.$field.clone();
                }
            )*};
        }
        keep_unedited!(def_pt, is_def_textloc, text_rotation, flip_arrow1, flip_arrow2, subtype);
    }
    true
}

/// Copy an edited entity's placement back into one per-scale leaf so geometry
/// edits remain attached to the representation displayed by the caller.
pub fn sync_annotation_context_from_entity(
    doc: &mut Document,
    entity_handle: Handle,
    scale_handle: Option<Handle>,
) -> bool {
    let Some(leaf_handle) =
        active_object_context_for_scale(doc, entity_handle, scale_handle).map(|leaf| leaf.handle)
    else {
        return false;
    };
    let Some(entity) = doc.get_entity(entity_handle).cloned() else {
        return false;
    };
    let dim_block_handle = match &entity {
        EntityType::Dimension(dimension) => doc
            .block_records
            .iter()
            .find(|record| {
                record
                    .name
                    .eq_ignore_ascii_case(&dimension.base().block_name)
            })
            .map(|record| record.handle),
        _ => None,
    };
    let Some(ObjectType::ObjectContextData(leaf)) = doc.objects.get_mut(&leaf_handle) else {
        return false;
    };
    match (&entity, &mut leaf.kind) {
        (
            EntityType::Insert(insert),
            ObjectContextKind::BlkRef {
                rotation,
                insertion,
                scale_factor,
            },
        ) => {
            *rotation = insert.rotation;
            *insertion = insert.insert_point;
            *scale_factor = Vector3::new(insert.x_scale(), insert.y_scale(), insert.z_scale());
        }
        (
            EntityType::Text(text),
            ObjectContextKind::Text {
                horizontal_mode,
                rotation,
                insertion,
                alignment,
            },
        ) => {
            *horizontal_mode = match text.horizontal_alignment {
                document::entities::TextHorizontalAlignment::Left => 0,
                document::entities::TextHorizontalAlignment::Center => 1,
                document::entities::TextHorizontalAlignment::Right => 2,
                document::entities::TextHorizontalAlignment::Aligned => 3,
                document::entities::TextHorizontalAlignment::Middle => 4,
                document::entities::TextHorizontalAlignment::Fit => 5,
            };
            *rotation = text.rotation;
            *insertion = Vector2::new(text.insertion_point.x, text.insertion_point.y);
            let point = text.alignment_point.unwrap_or(Vector3::ZERO);
            *alignment = Vector2::new(point.x, point.y);
        }
        (EntityType::MText(mtext), ObjectContextKind::MText(context)) => {
            sync_mtext_context(context, mtext);
        }
        (EntityType::Dimension(dimension), ObjectContextKind::Dim(context)) => {
            sync_dimension_context(context, dimension, dim_block_handle);
        }
        (EntityType::MultiLeader(mleader), ObjectContextKind::MLeader(context)) => {
            context.clone_from(&mleader.context);
        }
        (EntityType::AttributeEntity(attribute), ObjectContextKind::MTextAttribute(context)) => {
            context.horizontal_mode = attribute.horizontal_alignment.to_value();
            context.rotation = attribute.rotation;
            context.insertion =
                Vector2::new(attribute.insertion_point.x, attribute.insertion_point.y);
            context.alignment =
                Vector2::new(attribute.alignment_point.x, attribute.alignment_point.y);
            if let (Some(embedded), Some(mtext)) = (&mut context.context, &attribute.embedded_mtext)
            {
                sync_mtext_context(&mut embedded.mtext, mtext);
            }
        }
        (
            EntityType::AttributeDefinition(attribute),
            ObjectContextKind::MTextAttribute(context),
        ) => {
            context.horizontal_mode = attribute.horizontal_alignment.to_value();
            context.rotation = attribute.rotation;
            context.insertion =
                Vector2::new(attribute.insertion_point.x, attribute.insertion_point.y);
            context.alignment =
                Vector2::new(attribute.alignment_point.x, attribute.alignment_point.y);
            if let (Some(embedded), Some(mtext)) = (&mut context.context, &attribute.embedded_mtext)
            {
                sync_mtext_context(&mut embedded.mtext, mtext);
            }
        }
        (EntityType::Leader(leader), ObjectContextKind::Leader(context)) => {
            context.points = leader
                .vertices
                .iter()
                .map(|point| *point - context.insertion_offset)
                .collect();
            context.x_direction = leader.horizontal_direction;
            context.endpoint_projection = leader.annotation_offset;
        }
        (
            EntityType::Tolerance(tolerance),
            ObjectContextKind::Fcf {
                location,
                horizontal_direction,
            },
        ) => {
            *location = tolerance.insertion_point;
            *horizontal_direction = tolerance.direction;
        }
        (EntityType::Hatch(hatch), ObjectContextKind::HatchScale(context)) => {
            context.pattern_lines.clone_from(&hatch.pattern.lines);
            for line in &mut context.pattern_lines {
                line.base_point.x -= context.pattern_base.x;
                line.base_point.y -= context.pattern_base.y;
            }
            context.pattern_scale = hatch.pattern_scale;
            sync_hatch_loops(&mut context.loops, &hatch.paths);
        }
        (EntityType::Hatch(hatch), ObjectContextKind::HatchView(context)) => {
            context.hatch.pattern_lines.clone_from(&hatch.pattern.lines);
            for line in &mut context.hatch.pattern_lines {
                line.base_point.x -= context.hatch.pattern_base.x;
                line.base_point.y -= context.hatch.pattern_base.y;
            }
            context.hatch.pattern_scale = hatch.pattern_scale;
            sync_hatch_loops(&mut context.hatch.loops, &hatch.paths);
            context.view_normal = hatch.normal;
        }
        _ => {}
    }
    true
}

/// Move every stored scale representation with a pasted entity. The base
/// entity has already moved when this runs; each context leaf still contains
/// its source placement, so it is materialized, translated, and written back
/// without disturbing the transformed base representation.
pub fn translate_annotation_contexts(
    doc: &mut Document,
    entity_handle: Handle,
    delta: glam::DVec3,
) -> bool {
    transform_annotation_contexts(
        doc,
        entity_handle,
        &crate::entities::transform::EntityTransform::Translate(delta),
    )
}

/// Carry every annotation-scale representation of an entity through `t`, not
/// only the displayed one — otherwise MOVE/ROTATE/SCALE leave the other scales
/// where they were and they reappear there on a scale switch. (#700)
pub fn transform_annotation_contexts(
    doc: &mut Document,
    entity_handle: Handle,
    t: &crate::entities::transform::EntityTransform,
) -> bool {
    let Some(base_entity) = doc.get_entity(entity_handle).cloned() else {
        return false;
    };
    let leaves: Vec<_> = annotation_scales_dict(doc, entity_handle)
        .and_then(|collection| as_dict(doc, collection))
        .map(|collection| {
            collection
                .entries
                .iter()
                .filter_map(|(_, leaf_handle)| match doc.objects.get(leaf_handle) {
                    Some(ObjectType::ObjectContextData(leaf)) => Some((
                        leaf.handle,
                        leaf.scale,
                        leaf.is_default,
                        matches!(leaf.kind, ObjectContextKind::Dim(_)),
                    )),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    if leaves.is_empty() {
        return false;
    }

    let mut changed = false;
    for (leaf_handle, scale, is_default, is_dim) in leaves {
        if is_default && !is_dim {
            // `base_entity` already carries the transformed default
            // representation, so synchronize the default leaf directly without
            // applying `t` a second time.
            changed |= sync_annotation_context_from_entity(doc, entity_handle, Some(scale));
            continue;
        }
        let mut placed = base_entity.clone();
        if let Some(ObjectType::ObjectContextData(leaf)) = doc.objects.get(&leaf_handle) {
            apply_object_context(doc, &mut placed, leaf);
        }
        crate::entities::multileader_text::transform_in(&mut placed, t, doc);

        // The entity translator keeps the compatibility break list in sync,
        // while the complete per-segment list is a separate persisted field.
        if let (
            EntityType::MultiLeader(mleader),
            crate::entities::transform::EntityTransform::Translate(delta),
        ) = (&mut placed, t)
        {
            let offset = Vector3::new(delta.x, delta.y, delta.z);
            for root in &mut mleader.context.leader_roots {
                for line in &mut root.lines {
                    for info in &mut line.break_infos {
                        for pair in &mut info.break_points {
                            pair.start_point = pair.start_point + offset;
                            pair.end_point = pair.end_point + offset;
                        }
                    }
                }
            }
        }

        // A pasted dimension owns a newly generated graphics block. A source
        // context can still carry the old block handle, so retain the block
        // selected for the transformed base entity before synchronizing it.
        if let (EntityType::Dimension(placed), EntityType::Dimension(base)) =
            (&mut placed, &base_entity)
        {
            placed
                .base_mut()
                .block_name
                .clone_from(&base.base().block_name);
        }

        if let Some(entity) = doc.get_entity_mut(entity_handle) {
            *entity = placed;
        }
        changed |= sync_annotation_context_from_entity(doc, entity_handle, Some(scale));
        if let Some(entity) = doc.get_entity_mut(entity_handle) {
            *entity = base_entity.clone();
        }
    }
    changed
}

/// Remove the per-scale placements an extension dictionary holds — its
/// `AcDbContextDataManager` → `ACDB_ANNOTATIONSCALES` → per-scale leaf subtree.
/// Its other entries stay, and so do the document's shared `SCALE` objects.
pub fn remove_scale_placements(doc: &mut Document, xdict_h: Handle) {
    // Collect the manager subtree (manager dict, its scales dict, the leaves)
    // before mutating, then drop them.
    let mut remove = Vec::new();
    if let Some(mgr_h) = as_dict(doc, xdict_h).and_then(|d| d.get("AcDbContextDataManager")) {
        remove.push(mgr_h);
        if let Some(scales_h) = as_dict(doc, mgr_h).and_then(|d| d.get("ACDB_ANNOTATIONSCALES")) {
            remove.push(scales_h);
            if let Some(scales) = as_dict(doc, scales_h) {
                for (_, leaf) in &scales.entries {
                    remove.push(*leaf);
                }
            }
        }
    }
    if let Some(ObjectType::Dictionary(xd)) = doc.objects.get_mut(&xdict_h) {
        xd.entries.retain(|(k, _)| k != "AcDbContextDataManager");
    }
    for h in remove {
        doc.objects.remove(&h);
    }
}

/// Remove an entity's per-object annotation context (see
/// [`remove_scale_placements`]) and the legacy annotative XDATA markers, so
/// [`is_annotative`] no longer fires on it.
pub fn clear_annotation_context(doc: &mut Document, handle: Handle) {
    // A reference's attributes have their own.
    let mut dictionaries: Vec<Handle> = Vec::new();
    if let Some(entity) = doc.get_entity(handle) {
        dictionaries.extend(entity.common().xdictionary_handle);
        if let EntityType::Insert(insert) = entity {
            dictionaries.extend(insert.attributes.iter().filter_map(|a| a.common.xdictionary_handle));
        }
    }
    for xdict_h in dictionaries {
        remove_scale_placements(doc, xdict_h);
    }
    // A leader's DIMSCALE of 0 only means "sized by the annotation scale":
    // without one, its style's scale applies again.
    if let Some(EntityType::Leader(leader)) = doc.get_entity_mut(handle) {
        use crate::entities::dim_override as dov;
        if dov::real(&leader.common.extended_data, dov::DIMSCALE) == Some(0.0) {
            dov::set_on_common(&mut leader.common, dov::DIMSCALE, None);
        }
    }
    // Strip the legacy annotative XDATA markers the detection also honours.
    crate::entities::dispatch::set_entity_xdata(doc, handle, "AcadAnnotative", None);
    crate::entities::dispatch::set_entity_xdata(doc, handle, "AcAnnoPO", None);
    crate::entities::dispatch::set_entity_xdata(doc, handle, "AcAnnotativeData", None);
}

/// Does a style name resolve to `name` (or to "Standard" when `name` is blank)?
fn name_matches(style_name: &str, name: &str) -> bool {
    style_name.eq_ignore_ascii_case(name)
        || (name.trim().is_empty() && style_name.eq_ignore_ascii_case("Standard"))
}

/// Whether `name` currently names an annotative text style.
///
/// Creation paths use this to stamp a new TEXT/MTEXT with its own annotation
/// context. Render-time detection deliberately does not use it: an existing
/// non-annotative object may still reference a style later made annotative.
pub fn text_style_is_annotative(doc: &Document, name: &str) -> bool {
    doc.text_styles
        .iter()
        .find(|s| name_matches(&s.name, name))
        .is_some_and(|s| s.annotative)
}

/// Whether the text style with this handle matches its text orientation to
/// the layout: its `AcadAnnoPO` flag.
pub fn text_style_orientation(doc: &Document, handle: Handle) -> bool {
    doc.object_xdata(handle)
        .and_then(|data| data.get_record("AcadAnnoPO"))
        .is_some_and(|record| {
            record.values.iter().any(|value| {
                matches!(value, document::xdata::XDataValue::Integer16(n) if *n != 0)
            })
        })
}

/// Set or clear the text style's `AcadAnnoPO` flag.
pub fn set_text_style_orientation(doc: &mut Document, handle: Handle, on: bool) {
    if on == text_style_orientation(doc, handle) {
        return;
    }
    if on {
        crate::block_metadata::ensure_application(doc, "AcadAnnoPO");
        let mut record = document::xdata::ExtendedDataRecord::new("AcadAnnoPO");
        record.values = vec![document::xdata::XDataValue::Integer16(1)];
        doc.set_object_xdata_record(handle, record);
    } else {
        doc.remove_object_xdata_record(handle, "AcadAnnoPO");
    }
}

/// A new text of the annotative style `name` that matches its orientation to
/// the layout takes the same `AcadAnnoPO` flag.
pub fn apply_style_orientation(doc: &mut Document, handle: Handle, style: &str) {
    let Some(style) = doc
        .text_styles
        .iter()
        .find(|s| name_matches(&s.name, style))
        .filter(|s| s.annotative)
        .map(|s| s.handle)
    else {
        return;
    };
    if text_style_orientation(doc, style) {
        crate::block_metadata::ensure_application(doc, "AcadAnnoPO");
        crate::entities::dispatch::set_entity_xdata(
            doc,
            handle,
            "AcadAnnoPO",
            Some(vec![document::xdata::XDataValue::Integer16(1)]),
        );
    }
}

pub fn dim_style_is_annotative(doc: &Document, name: &str) -> bool {
    doc.dim_styles
        .iter()
        .find(|s| name_matches(&s.name, name))
        .is_some_and(|s| s.annotative)
}

fn mleader_style_annotative(doc: &Document, handle: Option<Handle>) -> bool {
    let Some(h) = handle else {
        return false;
    };
    matches!(doc.objects.get(&h), Some(ObjectType::MultiLeaderStyle(s)) if s.is_annotative)
}

fn table_style_annotative(doc: &Document, handle: Option<Handle>) -> bool {
    let Some(handle) = handle else {
        return false;
    };
    matches!(doc.objects.get(&handle), Some(ObjectType::TableStyle(style)) if style.annotative)
}

pub fn annotation_style_is_annotative(doc: &Document, entity: &EntityType) -> bool {
    match entity {
        EntityType::Text(text) => text_style_is_annotative(doc, &text.style),
        EntityType::MText(text) => text_style_is_annotative(doc, &text.style),
        EntityType::AttributeEntity(attribute) => {
            text_style_is_annotative(doc, &attribute.text_style)
        }
        EntityType::AttributeDefinition(attribute) => {
            text_style_is_annotative(doc, &attribute.text_style)
        }
        EntityType::Dimension(dimension) => {
            dim_style_is_annotative(doc, &dimension.base().style_name)
        }
        EntityType::Leader(leader) => dim_style_is_annotative(doc, &leader.dimension_style),
        EntityType::Tolerance(tolerance) => {
            dim_style_is_annotative(doc, &tolerance.dimension_style_name)
        }
        EntityType::MultiLeader(leader) => mleader_style_annotative(doc, leader.style_handle),
        EntityType::Table(table) => table_style_annotative(doc, table.table_style_handle),
        _ => false,
    }
}

pub fn apply_mleader_style(
    entity: &mut document::entities::MultiLeader,
    style: &document::objects::MultiLeaderStyle,
) {
    crate::entities::multileader_plane::change_content(entity, |entity| {
        take_mleader_style(entity, style);
    });
}

fn take_mleader_style(
    entity: &mut document::entities::MultiLeader,
    style: &document::objects::MultiLeaderStyle,
) {
    use document::entities::MultiLeaderPropertyOverrideFlags as F;

    let flags = entity.property_override_flags;
    let block_before = crate::entities::multileader::drawn_block_scale(entity);
    let overall_before = entity.context.scale_factor.max(1.0e-12);
    entity.style_handle = Some(style.handle);
    if !flags.contains(F::CONTENT_TYPE) {
        entity.content_type = (style.content_type as i16).into();
    }
    if !flags.contains(F::PATH_TYPE) {
        entity.path_type = (style.path_type as i16).into();
    }
    if !flags.contains(F::LINE_COLOR) {
        entity.line_color = style.line_color;
    }
    if !flags.contains(F::LEADER_LINE_TYPE) {
        entity.line_type_handle = style.line_type_handle;
    }
    if !flags.contains(F::LEADER_LINE_WEIGHT) {
        entity.line_weight = style.line_weight;
    }
    if !flags.contains(F::ENABLE_LANDING) {
        entity.enable_landing = style.enable_landing;
    }
    if !flags.contains(F::ENABLE_DOGLEG) {
        entity.enable_dogleg = style.enable_dogleg;
    }
    if !flags.contains(F::LANDING_DISTANCE) {
        entity.dogleg_length = style.landing_distance;
    }
    if !flags.contains(F::LANDING_GAP) {
        entity.context.landing_gap = style.landing_gap;
    }
    if !flags.contains(F::ARROWHEAD) {
        entity.arrowhead_handle = style.arrowhead_handle;
    }
    if !flags.contains(F::ARROWHEAD_SIZE) {
        entity.arrowhead_size = style.arrowhead_size;
        entity.context.arrowhead_size = style.arrowhead_size;
    }
    if !flags.contains(F::TEXT_STYLE) {
        entity.text_style_handle = style.text_style_handle;
    }
    if !flags.contains(F::TEXT_COLOR) {
        entity.text_color = style.text_color;
    }
    if !flags.contains(F::TEXT_FRAME) {
        entity.text_frame = style.text_frame;
    }
    if !flags.contains(F::TEXT_HEIGHT) {
        entity.text_height = style.text_height;
        entity.context.text_height = style.text_height;
    }
    if !flags.contains(F::TEXT_LEFT_ATTACHMENT) {
        entity.text_left_attachment = (style.text_left_attachment as i16).into();
    }
    if !flags.contains(F::TEXT_RIGHT_ATTACHMENT) {
        entity.text_right_attachment = (style.text_right_attachment as i16).into();
    }
    if !flags.contains(F::TEXT_TOP_ATTACHMENT) {
        entity.text_top_attachment = (style.text_top_attachment as i16).into();
    }
    if !flags.contains(F::TEXT_BOTTOM_ATTACHMENT) {
        entity.text_bottom_attachment = (style.text_bottom_attachment as i16).into();
    }
    if !flags.contains(F::TEXT_ATTACHMENT_DIRECTION) {
        entity.text_attachment_direction = (style.text_attachment_direction as i16).into();
    }
    if !flags.contains(F::TEXT_ALIGNMENT) {
        entity.text_alignment = (style.text_alignment as i16).into();
    }
    if !flags.contains(F::TEXT_ANGLE) {
        entity.text_angle_type = (style.text_angle_type as i16).into();
    }
    entity.context.text_left_attachment = entity.text_left_attachment;
    entity.context.text_right_attachment = entity.text_right_attachment;
    entity.context.text_top_attachment = entity.text_top_attachment;
    entity.context.text_bottom_attachment = entity.text_bottom_attachment;
    entity.context.text_alignment = entity.text_alignment;
    entity.context.text_style_handle = entity.text_style_handle;
    entity.context.text_color = entity.text_color;
    if !flags.contains(F::BLOCK_CONTENT) {
        entity.block_content_handle = style.block_content_handle;
    }
    if !flags.contains(F::BLOCK_CONTENT_COLOR) {
        entity.block_content_color = style.block_content_color;
    }
    if !flags.contains(F::BLOCK_CONTENT_CONNECTION) {
        entity.block_connection_type = (style.block_content_connection as i16).into();
    }
    if !flags.contains(F::BLOCK_CONTENT_ROTATION) {
        entity.block_rotation = style.block_content_rotation;
    }
    if !flags.contains(F::BLOCK_CONTENT_SCALE) {
        entity.block_scale = Vector3::new(
            style.block_content_scale_x,
            style.block_content_scale_y,
            style.block_content_scale_z,
        );
    }
    if !flags.contains(F::SCALE_FACTOR) {
        entity.scale_factor = style.scale_factor;
        entity.context.scale_factor = style.scale_factor;
    }
    entity.context.block_content_handle = entity.block_content_handle;
    entity.context.block_content_color = entity.block_content_color;
    entity.context.block_connection_type = entity.block_connection_type;
    // A scale or a turn of its own stays as it is drawn, at the new overall scale.
    if flags.contains(F::BLOCK_CONTENT_SCALE) {
        let ratio = entity.context.scale_factor.max(1.0e-12) / overall_before;
        entity.context.block_content_scale = block_before * ratio;
    } else {
        entity.context.block_content_scale = crate::entities::multileader::scaled_block(entity);
    }
    if !flags.contains(F::BLOCK_CONTENT_ROTATION) {
        entity.context.block_rotation = entity.block_rotation;
    }
    entity.enable_annotation_scale = style.is_annotative;
    match entity.content_type {
        document::entities::LeaderContentType::MText => {
            entity.context.has_text_contents = true;
            entity.context.has_block_contents = false;
        }
        document::entities::LeaderContentType::Block => {
            // The block takes the place of a text; one that was there keeps its own.
            if !entity.context.has_block_contents {
                entity.context.block_content_location = entity.context.content_base_point;
            }
            entity.context.has_text_contents = false;
            entity.context.has_block_contents = entity.block_content_handle.is_some();
        }
        _ => {
            entity.context.has_text_contents = false;
            entity.context.has_block_contents = false;
        }
    }
    take_style_on_leader_lines(entity);
}

/// Carry what the style set on `entity` to its leaders and their lines, except
/// where a leader line has a value of its own.
fn take_style_on_leader_lines(entity: &mut document::entities::MultiLeader) {
    use document::entities::MultiLeaderPropertyOverrideFlags as F;

    let flags = entity.property_override_flags;
    for root in &mut entity.context.leader_roots {
        if !flags.contains(F::LANDING_DISTANCE) {
            root.landing_distance = entity.dogleg_length;
        }
        root.text_attachment_direction = entity.text_attachment_direction;
        for line in &mut root.lines {
            use document::entities::LeaderLinePropertyOverrideFlags as F;
            if !line.override_flags.contains(F::PATH_TYPE) {
                line.path_type = entity.path_type;
            }
            if !line.override_flags.contains(F::LINE_COLOR) {
                line.line_color = entity.line_color;
            }
            if !line.override_flags.contains(F::LINE_TYPE) {
                line.line_type_handle = entity.line_type_handle;
            }
            if !line.override_flags.contains(F::LINE_WEIGHT) {
                line.line_weight = entity.line_weight;
            }
            if !line.override_flags.contains(F::ARROWHEAD) {
                line.arrowhead_handle = entity.arrowhead_handle;
            }
            if !line.override_flags.contains(F::ARROWHEAD_SIZE) {
                line.arrowhead_size = entity.arrowhead_size;
            }
        }
    }
}

fn apply_mleader_style_at_display_scale(
    entity: &mut document::entities::MultiLeader,
    style: &document::objects::MultiLeaderStyle,
    display_scale: f64,
) {
    use document::entities::MultiLeaderPropertyOverrideFlags as F;

    let old_scale = entity.context.scale_factor.max(1.0e-12);
    let landing_gap = entity.context.landing_gap / old_scale;
    let landing_distances = entity
        .context
        .leader_roots
        .iter()
        .map(|root| root.landing_distance / old_scale)
        .collect::<Vec<_>>();
    apply_mleader_style(entity, style);

    let scale = if display_scale.is_finite() && display_scale > 1.0e-12 {
        display_scale
    } else {
        1.0
    };

    // Context sizes are stored at their display scale.
    let ratio = scale / entity.context.scale_factor.max(1.0e-12);
    entity.context.block_content_scale = entity.context.block_content_scale * ratio;
    entity.context.scale_factor = scale;

    entity.context.text_height = entity.text_height * scale;
    entity.context.arrowhead_size = entity.arrowhead_size * scale;
    entity.context.landing_gap = if entity.property_override_flags.contains(F::LANDING_GAP) {
        landing_gap * scale
    } else {
        style.landing_gap * scale
    };

    for (index, root) in entity.context.leader_roots.iter_mut().enumerate() {
        root.landing_distance = if entity.property_override_flags.contains(F::LANDING_DISTANCE) {
            landing_distances
                .get(index)
                .copied()
                .unwrap_or(entity.dogleg_length)
                * scale
        } else {
            entity.dogleg_length * scale
        };

        root.text_attachment_direction = entity.text_attachment_direction;
    }
}

pub fn apply_mleader_style_to_object(
    doc: &mut Document,
    handle: Handle,
    style: &document::objects::MultiLeaderStyle,
) -> bool {
    let Some(EntityType::MultiLeader(original)) = doc.get_entity(handle).cloned() else {
        return false;
    };

    let base_display_scale = if style.is_annotative {
        let scale = original.context.scale_factor;

        if scale.is_finite() && scale > 1.0e-12 {
            scale
        } else {
            1.0
        }
    } else {
        let scale = style.scale_factor;

        if scale.is_finite() && scale > 1.0e-12 {
            scale
        } else {
            1.0
        }
    };

    let mut styled = original.clone();

    apply_mleader_style_at_display_scale(&mut styled, style, base_display_scale);

    crate::entities::multileader_text::settle(&mut styled, doc);
    if let Some(EntityType::MultiLeader(entity)) = doc.get_entity_mut(handle) {
        *entity = styled;
    }

    crate::entities::multileader_block::change_the_contexts(doc, &original, |per_scale, doc| {
        let scale = per_scale.context.scale_factor;
        let context_scale = if scale.is_finite() && scale > 1.0e-12 {
            scale
        } else {
            base_display_scale
        };
        apply_mleader_style_at_display_scale(per_scale, style, context_scale);
        crate::entities::multileader_text::settle(per_scale, doc);
    });

    true
}

pub fn update_entity_from_annotation_style(
    doc: &mut Document,
    handle: Handle,
    current_scale: Option<Handle>,
    paper_to_model: f64,
) -> bool {
    enum StyleUpdate {
        Text { annotative: bool, height: f64 },
        Dimension { annotative: bool },
        MultiLeader(Box<document::objects::MultiLeaderStyle>),
        ContextOnly,
    }

    let Some(entity) = doc.get_entity(handle) else {
        return false;
    };
    let update = match entity {
        EntityType::Text(text) => doc
            .text_styles
            .get(&text.style)
            .map(|style| StyleUpdate::Text {
                annotative: style.annotative,
                height: style.height,
            }),
        EntityType::MText(text) => {
            doc.text_styles
                .get(&text.style)
                .map(|style| StyleUpdate::Text {
                    annotative: style.annotative,
                    height: style.height,
                })
        }
        EntityType::AttributeEntity(attribute) => {
            doc.text_styles
                .get(&attribute.text_style)
                .map(|style| StyleUpdate::Text {
                    annotative: style.annotative,
                    height: style.height,
                })
        }
        EntityType::AttributeDefinition(attribute) => doc
            .text_styles
            .get(&attribute.text_style)
            .map(|style| StyleUpdate::Text {
                annotative: style.annotative,
                height: style.height,
            }),
        EntityType::Dimension(dimension) => {
            doc.dim_styles
                .get(&dimension.base().style_name)
                .map(|style| StyleUpdate::Dimension {
                    annotative: style.annotative,
                })
        }
        EntityType::Leader(leader) => {
            doc.dim_styles
                .get(&leader.dimension_style)
                .map(|style| StyleUpdate::Dimension {
                    annotative: style.annotative,
                })
        }
        EntityType::Tolerance(tolerance) => doc
            .dim_styles
            .get(&tolerance.dimension_style_name)
            .map(|style| StyleUpdate::Dimension {
                annotative: style.annotative,
            }),
        EntityType::MultiLeader(leader) => {
            leader
                .style_handle
                .and_then(|style_handle| match doc.objects.get(&style_handle) {
                    Some(ObjectType::MultiLeaderStyle(style)) => {
                        Some(StyleUpdate::MultiLeader(style.clone()))
                    }
                    _ => None,
                })
        }
        _ if is_annotative(doc, entity) => Some(StyleUpdate::ContextOnly),
        _ => None,
    };
    let Some(update) = update else {
        return false;
    };

    let mut style_height = None;
    let annotative = match update {
        StyleUpdate::Text { annotative, height } => {
            style_height = (height > 0.0).then_some(height);
            annotative
        }
        StyleUpdate::Dimension { annotative } => annotative,
        StyleUpdate::MultiLeader(style) => {
            apply_mleader_style_to_object(doc, handle, &style);
            style.is_annotative
        }
        StyleUpdate::ContextOnly => return true,
    };

    set_entity_annotative(doc, handle, annotative);
    if annotative {
        if let Some(scale) = current_scale {
            create_annotation_context(doc, handle, scale);
        }
    }
    if let Some(mut height) = style_height {
        // An annotative style's height is on paper; the entity stores the
        // model height of its default representation.
        let text = matches!(
            doc.get_entity(handle),
            Some(EntityType::Text(_) | EntityType::MText(_))
        );
        if annotative && text {
            let ratio = text_context_ratio(doc, handle, current_scale).unwrap_or(1.0);
            height *= paper_to_model / ratio;
        }
        if let Some(entity) = doc.get_entity_mut(handle) {
            match entity {
                EntityType::Text(text) => text.height = height,
                EntityType::MText(text) => text.height = height,
                EntityType::AttributeEntity(attribute) => attribute.height = height,
                EntityType::AttributeDefinition(attribute) => attribute.height = height,
                _ => {}
            }
        }
    }
    true
}

/// Whether the block definition is annotative, including the named source of
/// an evaluated dynamic representation and legacy flags on its BLOCK marker.
pub fn block_is_annotative(doc: &Document, name: &str) -> bool {
    block_annotation_flag(doc, name).unwrap_or(false)
}

#[cfg(any(test, feature = "test-hooks"))]
pub use crate::entities::annotative::INSERT_FLAG_LOOKUPS;


#[cfg(test)]
mod attribute_scale_tests {
    use document::entities::{AttributeEntity, Insert};
    use document::objects::Scale;

    use super::*;
    use crate::entities::annotative::{annotative_marker, ensure_scale_object};
    use crate::entities::dispatch::set_entity_xdata;
    use crate::entities::insert::{insert_attribute_entities, BlockScalePolicy};

    /// A tag at (100, 50) placed at 1:100, its attribute 2 beside it and 3 under
    /// it on paper and 2.5 high. The block is annotative and its attribute is
    /// marked as not annotative by itself, as block definitions mark theirs.
    fn tag() -> (Document, Handle, Handle, Handle) {
        let mut doc = Document::new();
        let at_100 = ensure_scale_object(&mut doc, &Scale::new("1:100", 1.0, 100.0));
        let at_50 = ensure_scale_object(&mut doc, &Scale::new("1:50", 1.0, 50.0));
        let mut record = document::tables::BlockRecord::new("TAG");
        record.handle = doc.allocate_handle();
        let block = document::entities::Block::new("TAG", Vector3::ZERO);
        record.block_entity_handle = doc.add_entity(EntityType::Block(Box::new(block))).unwrap();
        let begin = record.block_entity_handle;
        doc.block_records.add(record).unwrap();
        set_entity_xdata(&mut doc, begin, "AcadAnnotative", annotative_marker(true));

        let mut attribute = AttributeEntity::new("NO".into(), "F-01".into());
        attribute.insertion_point = Vector3::new(300.0, -250.0, 0.0);
        attribute.alignment_point = attribute.insertion_point;
        attribute.height = 250.0;
        attribute.common.handle = doc.allocate_handle();
        let mut insert = Insert::new("TAG", Vector3::new(100.0, 50.0, 0.0));
        insert.set_x_scale(100.0);
        insert.set_y_scale(100.0);
        insert.set_z_scale(100.0);
        insert.attributes.push(attribute);
        let insert = doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        if let Some(EntityType::Insert(reference)) = doc.get_entity_mut(insert) {
            reference.attributes[0].common.owner_handle = insert;
        }
        set_attribute_annotative(&mut doc, insert, 0, false);
        assert!(create_annotation_context(&mut doc, insert, at_100));
        (doc, insert, at_100, at_50)
    }

    /// The size of the block, and the place and height of its attribute.
    fn seen(doc: &Document, insert: Handle, scale: Handle) -> (f64, [f64; 2], f64) {
        let shown = entity_for_annotation_context(doc, doc.get_entity(insert).unwrap(), Some(scale));
        let EntityType::Insert(reference) = &*shown else {
            panic!("a reference");
        };
        let attributes =
            insert_attribute_entities(doc, reference, 1.0, Some(scale), BlockScalePolicy::FromInsert);
        let [EntityType::AttributeEntity(attribute)] = &attributes[..] else {
            panic!("one attribute, got {attributes:?}");
        };
        let at = attribute.insertion_point;
        (reference.x_scale(), [at.x, at.y], attribute.height)
    }

    /// #4367: the text of a tag stayed as it was when its frame changed size.
    #[test]
    fn a_tag_and_its_attribute_are_resized_together() {
        let (mut doc, insert, at_100, at_50) = tag();
        assert!(create_annotation_context(&mut doc, insert, at_50));
        assert_eq!(seen(&doc, insert, at_100), (100.0, [300.0, -250.0], 250.0));
        assert_eq!(seen(&doc, insert, at_50), (50.0, [200.0, -100.0], 125.0));

        // Without the scale it was placed at, the other one is what it stores.
        assert!(remove_annotation_context_for_scale(&mut doc, insert, at_100));
        assert_eq!(seen(&doc, insert, at_50), (50.0, [200.0, -100.0], 125.0));
        let Some(EntityType::Insert(reference)) = doc.get_entity(insert) else {
            panic!("a reference");
        };
        assert_eq!((reference.x_scale(), reference.attributes[0].height), (50.0, 125.0));

        // A scale it is given again is measured from there.
        assert!(create_annotation_context(&mut doc, insert, at_100));
        assert_eq!(seen(&doc, insert, at_100), (100.0, [300.0, -250.0], 250.0));
    }

    #[test]
    fn a_tag_that_is_no_longer_annotative_leaves_no_placements_behind() {
        let (mut doc, insert, _, at_50) = tag();
        assert!(create_annotation_context(&mut doc, insert, at_50));
        set_entity_annotative(&mut doc, insert, false);
        let left = doc.objects.values().any(|o| matches!(o, ObjectType::ObjectContextData(_)));
        assert!(!left, "every per-scale placement goes with it");
    }
}
