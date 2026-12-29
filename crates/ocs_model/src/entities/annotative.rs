//! Whether an object is annotative, and where its annotation-scale contexts
//! put it: the queries on the document that need no scene.

use document::Document;
use document::Handle;
use document::EntityType;
use document::Vector3;
use document::entities::EntityCommon;
use document::objects::Dictionary;
use document::objects::MTextContext;
use document::objects::ObjectContextData;
use document::objects::ObjectContextKind;
use document::objects::ObjectType;
use document::entities::Dimension;
use document::Vector2;
use document::objects::DimContext;
use document::objects::DimSubtype;
use document::objects::EmbeddedMTextContext;
use document::objects::HatchLoopContext;
use document::objects::HatchScaleContext;
use document::objects::MTextAttributeContext;

/// Resolve a handle to a `Dictionary` object, if it is one.
pub fn as_dict(doc: &Document, handle: Handle) -> Option<&Dictionary> {
    match doc.objects.get(&handle) {
        Some(ObjectType::Dictionary(d)) => Some(d),
        _ => None,
    }
}

pub fn annotation_scales_in_xdictionary(doc: &Document, xdictionary: Handle) -> Option<Handle> {
    let mgr = as_dict(doc, xdictionary).and_then(|d| d.get("AcDbContextDataManager"))?;
    as_dict(doc, mgr).and_then(|d| d.get("ACDB_ANNOTATIONSCALES"))
}

pub fn active_context_in(
    doc: &Document,
    collection: Handle,
    scale_handle: Option<Handle>,
) -> Option<&ObjectContextData> {
    let coll = as_dict(doc, collection)?;
    let mut default = None;
    let mut first = None;
    for (_, leaf_h) in &coll.entries {
        let Some(ObjectType::ObjectContextData(leaf)) = doc.objects.get(leaf_h) else {
            continue;
        };
        first.get_or_insert(leaf);
        if leaf.is_default {
            default = Some(leaf);
        }
        if let Some(target) = scale_handle {
            if leaf.scale == target {
                return Some(leaf);
            }
        } else if let Some(ObjectType::Scale(scale)) = doc.objects.get(&leaf.scale) {
            if scale
                .name
                .eq_ignore_ascii_case(&doc.header.current_annotation_scale)
            {
                return Some(leaf);
            }
        }
    }
    (default.or(first)).map(|b| &**b)
}

pub fn context_ratio_in(
    doc: &Document,
    collection: Handle,
    scale_handle: Option<Handle>,
) -> Option<f64> {
    let coll = as_dict(doc, collection)?;
    let active = active_context_in(doc, collection, scale_handle)?;
    let native = coll
        .entries
        .iter()
        .find_map(|(_, leaf_h)| match doc.objects.get(leaf_h) {
            Some(ObjectType::ObjectContextData(leaf)) if leaf.is_default => Some(leaf),
            _ => None,
        })?;
    let (Some(ObjectType::Scale(active_scale)), Some(ObjectType::Scale(native_scale))) = (
        doc.objects.get(&active.scale),
        doc.objects.get(&native.scale),
    ) else {
        return None;
    };
    let native_factor = native_scale.inverse_factor();
    if native_factor.abs() <= 1.0e-12 {
        return None;
    }
    let relative = active_scale.inverse_factor() / native_factor;
    (relative.is_finite() && relative > 0.0).then_some(relative)
}

pub fn mtext_attachment(value: i32) -> document::entities::AttachmentPoint {
    use document::entities::AttachmentPoint;
    match value {
        2 => AttachmentPoint::TopCenter,
        3 => AttachmentPoint::TopRight,
        4 => AttachmentPoint::MiddleLeft,
        5 => AttachmentPoint::MiddleCenter,
        6 => AttachmentPoint::MiddleRight,
        7 => AttachmentPoint::BottomLeft,
        8 => AttachmentPoint::BottomCenter,
        9 => AttachmentPoint::BottomRight,
        _ => AttachmentPoint::TopLeft,
    }
}

pub fn apply_mtext_context(entity: &mut document::entities::MText, context: &MTextContext) {
    entity.attachment_point = mtext_attachment(context.attachment);
    entity.insertion_point = context.insertion;
    entity.rectangle_width = context.rect_width;
    entity.rectangle_height = (context.rect_height > 0.0).then_some(context.rect_height);
    entity.extents_width = context.extents_width;
    entity.extents_height = context.extents_height;
    entity.rotation = context.x_axis_dir.y.atan2(context.x_axis_dir.x);
    entity.dwg_x_direction = Some(context.x_axis_dir);
    if let Some(columns) = &context.columns {
        entity.column_data.column_type = context.column_type as i16;
        entity.column_data.column_count = columns.num_heights;
        entity.column_data.width = columns.width;
        entity.column_data.gutter = columns.gutter;
        entity.column_data.auto_height = columns.auto_height;
        entity.column_data.flow_reversed = columns.flow_reversed;
        entity.column_data.heights.clone_from(&columns.heights);
    } else {
        entity.column_data.column_type = context.column_type as i16;
        entity.column_data.column_count = 0;
        entity.column_data.heights.clear();
    }
}

pub fn apply_attribute_context(
    insertion_point: &mut Vector3,
    alignment_point: &mut Vector3,
    rotation: &mut f64,
    horizontal_alignment: &mut document::entities::HorizontalAlignment,
    embedded_mtext: &mut Option<Box<document::entities::MText>>,
    context: &document::objects::MTextAttributeContext,
) {
    insertion_point.x = context.insertion.x;
    insertion_point.y = context.insertion.y;
    alignment_point.x = context.alignment.x;
    alignment_point.y = context.alignment.y;
    *rotation = context.rotation;
    *horizontal_alignment =
        document::entities::HorizontalAlignment::from_value(context.horizontal_mode);
    if context.enable_context {
        if let (Some(embedded), Some(mtext)) = (&context.context, embedded_mtext.as_mut()) {
            apply_mtext_context(mtext, &embedded.mtext);
        }
    }
}

/// The per-scale placements an INSERT's attribute is drawn from, if any.
///
/// The attribute's own marker says whether it is annotative by itself. Inside
/// an annotative reference it is resized with the block all the same (block
/// definitions mark their attributes off), so there "off" does not count.
pub fn attribute_scales(doc: &Document, common: &EntityCommon) -> Option<Handle> {
    let collection = annotation_scales_in_xdictionary(doc, common.xdictionary_handle?)?;
    let off = explicit_annotation_flag(doc, common) == Some(false);
    let with_its_block = || match doc.get_entity(common.owner_handle) {
        Some(EntityType::Insert(insert)) => {
            annotation_flag(&insert.common.extended_data)
                .or_else(|| insert_annotation_flag(doc, insert))
                == Some(true)
        }
        _ => false,
    };
    (!off || with_its_block()).then_some(collection)
}

/// Place an INSERT's attribute for an annotation scale (the displayed one when
/// `None`): the position of that scale's representation, and the stored height
/// at the ratio to the default representation, as annotative text draws. An
/// ATTRIB is part of its INSERT rather than a document entity, so its scale data
/// is found from its own extension dictionary. `false` leaves it untouched: it
/// has no representations.
pub fn place_attribute_for_annotation_scale(
    doc: &Document,
    attribute: &mut document::entities::AttributeEntity,
    scale_handle: Option<Handle>,
) -> bool {
    let Some(collection) = attribute_scales(doc, &attribute.common) else {
        return false;
    };
    let Some(ObjectContextData {
        kind: ObjectContextKind::MTextAttribute(context),
        ..
    }) = active_context_in(doc, collection, scale_handle)
    else {
        return false;
    };
    apply_attribute_context(
        &mut attribute.insertion_point,
        &mut attribute.alignment_point,
        &mut attribute.rotation,
        &mut attribute.horizontal_alignment,
        &mut attribute.embedded_mtext,
        context,
    );
    let ratio = context_ratio_in(doc, collection, scale_handle).unwrap_or(1.0);
    attribute.height *= ratio;
    if let Some(mtext) = attribute.embedded_mtext.as_mut() {
        mtext.height *= ratio;
        if !context.enable_context || context.context.is_none() {
            mtext.rectangle_width *= ratio;
            super::mtext_columns::scale_columns(&mut mtext.column_data, ratio);
        }
    }
    true
}

/// Whether an object carries a per-object annotation context with at least one
/// per-scale representation — its extension dictionary holds an
/// `AcDbContextDataManager` whose `ACDB_ANNOTATIONSCALES` collection is
/// non-empty. This catches objects that are annotative by context even when
/// their style is not.
///
/// The non-empty requirement matters: a context manager with an *empty*
/// `ACDB_ANNOTATIONSCALES` is a single-representation marker with no per-scale
/// reps (common in files where objects were flagged annotative but never given
/// a scale). Such an object has nothing to scale *to*, so it must render at its
/// base geometry — treating it as annotative would (mis)scale it by the
/// annotation factor in annotation-scaled viewports, ballooning the text.
pub fn has_context_manager(doc: &Document, common: &EntityCommon) -> bool {
    let key = |d: &Dictionary, name: &str| {
        d.entries
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, h)| *h)
    };
    let Some(xd) = common.xdictionary_handle.and_then(|h| as_dict(doc, h)) else {
        return false;
    };
    let Some(mgr) = key(xd, "AcDbContextDataManager").and_then(|h| as_dict(doc, h)) else {
        return false;
    };
    key(mgr, "ACDB_ANNOTATIONSCALES")
        .and_then(|h| as_dict(doc, h))
        .map(|coll| !coll.entries.is_empty())
        .unwrap_or(false)
}

/// Whether a MULTILEADER participates in annotation scaling through its
/// per-object context or entity flag. A later style edit is applied only by an
/// explicit style update, so it cannot retroactively change existing objects.
pub fn mleader_is_annotative(doc: &Document, mleader: &document::entities::MultiLeader) -> bool {
    has_context_manager(doc, &mleader.common) || mleader.enable_annotation_scale
}

pub fn annotation_flag(data: &document::xdata::ExtendedData) -> Option<bool> {
    data.get_record("AcadAnnotative")?
        .values
        .iter()
        .filter_map(|value| match value {
            document::xdata::XDataValue::Integer16(value) => Some(*value != 0),
            _ => None,
        })
        .next_back()
}

pub fn definition_annotation_flag(doc: &Document, br: &document::tables::BlockRecord) -> Option<bool> {
    doc.object_xdata(br.handle)
        .and_then(annotation_flag)
        .or_else(|| {
            doc.get_entity(br.block_entity_handle)
                .and_then(|block| annotation_flag(&block.common().extended_data))
        })
}

pub fn block_annotation_flag(doc: &Document, name: &str) -> Option<bool> {
    let br = doc.block_records.get(name)?;
    definition_annotation_flag(doc, br).or_else(|| {
        // Evaluated anonymous blocks inherit the named definition's flag.
        // Keep "absent" distinct from an explicit off: old contexts alone
        // are still supported when neither definition stores a flag.
        let source = doc
            .object_xdata(br.handle)?
            .get_record("AcDbBlockRepBTag")?
            .values
            .iter()
            .find_map(|value| match value {
                document::xdata::XDataValue::Handle(handle) if !handle.is_null() => Some(*handle),
                _ => None,
            })?;
        doc.block_records
            .iter()
            .find(|record| record.handle == source)
            .and_then(|record| definition_annotation_flag(doc, record))
    })
}

pub fn insert_annotation_flag(doc: &Document, insert: &document::entities::Insert) -> Option<bool> {
    #[cfg(any(test, feature = "test-hooks"))]
    INSERT_FLAG_LOOKUPS.with(|count| count.set(count.get() + 1));
    block_annotation_flag(doc, &insert.block_name).or_else(|| {
        // Some files link the source only through per-reference RepData.
        let source = doc.dynamic_definition_for_insert(insert.common.handle)?;
        // A plain reference's source is its own definition, checked above;
        // only a different one is worth the scan of every block record.
        if doc
            .block_records
            .get(&insert.block_name)
            .is_some_and(|record| record.handle == source)
        {
            return None;
        }
        doc.block_records
            .iter()
            .find(|record| record.handle == source)
            .and_then(|record| definition_annotation_flag(doc, record))
    })
}

/// Explicit flags outrank retained context dictionaries. Attributes without
/// their own flag also stop using obsolete contexts when their INSERT's
/// definition has annotation scaling disabled.
pub fn explicit_annotation_flag(doc: &Document, common: &EntityCommon) -> Option<bool> {
    annotation_flag(&common.extended_data).or_else(|| {
        if let Some(EntityType::Insert(insert)) = doc.get_entity(common.handle) {
            return insert_annotation_flag(doc, insert);
        }
        if let Some(EntityType::Insert(insert)) = doc.get_entity(common.owner_handle) {
            return annotation_flag(&insert.common.extended_data)
                .or_else(|| insert_annotation_flag(doc, insert))
                .filter(|flag| !flag);
        }
        None
    })
}

/// Whether an object participates in annotation scaling. Explicit object and
/// effective block-definition flags outrank contexts; text styles do not count.
pub fn object_is_annotative(doc: &Document, common: &EntityCommon) -> bool {
    let xd = &common.extended_data;
    if let Some(flag) = explicit_annotation_flag(doc, common) {
        return flag;
    }
    // Per-object annotation context (works regardless of style).
    has_context_manager(doc, common)
        || xd.get_record("AcAnnoPO").is_some()
        || xd.get_record("AcAnnotativeData").is_some()
}

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    /// How many times this thread asked for the annotation flag of a block
    /// reference's definition (`insert_annotation_flag`).
    pub static INSERT_FLAG_LOOKUPS: std::cell::Cell<usize> =
        const { std::cell::Cell::new(0) };
}

thread_local! {
    /// Scale handles last found by name. Only a hint: a remembered handle is
    /// used after re-checking that, in the document asked, it is still a
    /// non-temporary scale of that name; otherwise the objects are walked.
    /// Render and update ask every frame, and the walk costs milliseconds on
    /// drawings with hundreds of thousands of objects (#3992).
    static SCALE_BY_NAME: std::cell::RefCell<Vec<(String, Handle)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub fn scale_handle_by_name(doc: &Document, name: &str) -> Option<Handle> {
    let is_scale_named = |object: &ObjectType| {
        matches!(object, ObjectType::Scale(scale)
            if !scale.is_temporary && scale.name.eq_ignore_ascii_case(name))
    };
    let remembered = SCALE_BY_NAME.with(|cache| {
        cache
            .borrow()
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, handle)| *handle)
    });
    if let Some(handle) = remembered {
        if doc.objects.get(&handle).is_some_and(is_scale_named) {
            return Some(handle);
        }
    }
    let found = doc
        .objects
        .iter()
        .find_map(|(handle, object)| is_scale_named(object).then_some(*handle));
    if let Some(handle) = found {
        SCALE_BY_NAME.with(|cache| {
            let mut cache = cache.borrow_mut();
            cache.retain(|(key, _)| !key.eq_ignore_ascii_case(name));
            if cache.len() >= 64 {
                cache.remove(0);
            }
            cache.push((name.to_string(), handle));
        });
    }
    found
}

/// The annotation scales an object currently carries a per-object context for,
/// as `(scale name, scale handle)` pairs (one per representation), the default
/// one first: a copy is given them in this order. Empty when
/// the object has no per-object context chain.
pub fn object_scale_memberships(doc: &Document, entity: Handle) -> Vec<(String, Handle)> {
    let mut out = Vec::new();
    let Some(coll_h) = annotation_scales_dict(doc, entity) else {
        return out;
    };
    if let Some(coll) = as_dict(doc, coll_h) {
        for (_, lh) in &coll.entries {
            if let Some(ObjectType::ObjectContextData(leaf)) = doc.objects.get(lh) {
                if let Some(ObjectType::Scale(s)) = doc.objects.get(&leaf.scale) {
                    let at = if leaf.is_default { 0 } else { out.len() };
                    out.insert(at, (s.name.clone(), leaf.scale));
                }
            }
        }
    }
    out
}

/// Resolve an entity's `ACDB_ANNOTATIONSCALES` collection dictionary handle, if
/// its context chain exists.
pub fn annotation_scales_dict(doc: &Document, entity: Handle) -> Option<Handle> {
    let xd = doc
        .get_entity(entity)
        .and_then(|e| e.common().xdictionary_handle)?;
    annotation_scales_in_xdictionary(doc, xd)
}

/// Whether an entity participates in annotation scaling.
pub fn is_annotative(doc: &Document, entity: &EntityType) -> bool {
    if object_is_annotative(doc, entity.common()) {
        return true;
    }
    // Annotative via the entity's own flag.
    // Text styles can be made annotative without converting existing text;
    // those objects must keep their stored height until explicitly updated.
    match entity {
        EntityType::Text(_) => false,
        EntityType::MText(t) => t.is_annotative,
        EntityType::AttributeEntity(attribute) => attribute.flags.annotative,
        EntityType::AttributeDefinition(attribute) => attribute.flags.annotative,
        EntityType::MultiLeader(ml) => mleader_is_annotative(doc, ml),
        // A reference not yet in the drawing (one being placed) cannot be
        // found by its handle, which is how `explicit_annotation_flag` reaches
        // its block: read the block's flag from the reference itself.
        EntityType::Insert(insert) if doc.get_entity(insert.common.handle).is_none() => {
            annotation_flag(&insert.common.extended_data)
                .or_else(|| insert_annotation_flag(doc, insert))
                .unwrap_or(false)
        }
        _ => false,
    }
}

/// Resolve style metrics used by saved dimension geometry.
/// The size multiplier of an annotative dimension's picture: the model units
/// per paper unit of the scale it is drawn at: the current annotation scale
/// when the dimension has it or has no scales, else the first of its scales. The saved picture
/// is what a reader shows for that scale, so it can't be drawn at 1:1.
pub fn annotative_picture_scale(dim: &Dimension, doc: &Document) -> f64 {
    annotative_object_scale(dim.base().common.handle, doc)
}

/// [`annotative_picture_scale`] for any annotative object.
pub fn annotative_object_scale(object: Handle, doc: &Document) -> f64 {
    let memberships = crate::entities::annotative::object_scale_memberships(doc, object);
    let current = &doc.header.current_annotation_scale;
    let chosen = memberships
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(current))
        .or_else(|| memberships.first());
    let factor = |handle: &Handle| match doc.objects.get(handle) {
        // The scale's own ratio, whatever the drawing units: annotation
        // sizes are in drawing units (#2354).
        Some(document::objects::ObjectType::Scale(scale)) => Some(scale.inverse_factor()),
        _ => None,
    };
    // Without scales of its own, a dimension annotative by its style draws at
    // the current one.
    let handle = chosen
        .map(|(_, handle)| *handle)
        .or_else(|| crate::entities::annotative::scale_handle_by_name(doc, current));
    handle
        .and_then(|handle| factor(&handle))
        .filter(|f| f.is_finite() && *f > 0.0)
        .unwrap_or(1.0)
}

/// Resolve the drawing's root named-objects dictionary, creating one if the
/// file has none reachable.
///
/// The canonical pointer is `header.named_objects_dict_handle`, but DWGs
/// written by some programs leave it dangling — pointing at a handle that never
/// loaded, or at a non-dictionary — while the real named-object sub-dictionaries
/// (`ACAD_LAYOUT`, `ACAD_SCALELIST`, …) are instead owned by an unrelated handle
/// that is not a dictionary. When the pointer can't be resolved we adopt any
/// top-level (`owner == NULL`) dictionary as the root; failing that we synthesise
/// a fresh, empty root so that *registering* a new named-object entry (a page
/// setup, an annotation scale, the `CTAB` variable) actually persists instead of
/// silently no-opping against a missing dictionary.
///
/// Idempotent: the resolved or created handle is written back to the header, so
/// later calls return the same dictionary rather than minting another root. On a
/// well-formed drawing this returns the existing root untouched.
pub fn root_named_dict_handle(doc: &mut Document) -> Handle {
    let h = doc.header.named_objects_dict_handle;
    if matches!(doc.objects.get(&h), Some(ObjectType::Dictionary(_))) {
        return h;
    }
    // A top-level dictionary is already present (the standard root shape) — adopt
    // the richest one (matching the DWG writer's own root heuristic) and repair
    // the stale header pointer.
    if let Some(root) = doc
        .objects
        .iter()
        .filter_map(|(k, o)| match o {
            ObjectType::Dictionary(d) if d.owner.is_null() => Some((*k, d.entries.len())),
            _ => None,
        })
        .max_by_key(|&(_, n)| n)
        .map(|(k, _)| k)
    {
        doc.header.named_objects_dict_handle = root;
        return root;
    }
    // Nothing reachable — build a fresh, empty root named-objects dictionary.
    let nh = doc.allocate_handle();
    let mut d = Dictionary::new();
    d.handle = nh;
    d.owner = Handle::NULL;
    doc.objects.insert(nh, ObjectType::Dictionary(d));
    doc.header.named_objects_dict_handle = nh;
    nh
}

/// The object's own annotative flag, which other programs read before its
/// annotation contexts: `AnnotativeData { 1, on }`.
pub fn set_annotative_marker(doc: &mut Document, handle: Handle, on: bool) {
    crate::entities::dispatch::set_entity_xdata(
        doc,
        handle,
        "AcadAnnotative",
        annotative_marker(on),
    );
}

pub fn annotative_marker(on: bool) -> Option<Vec<document::xdata::XDataValue>> {
    use document::xdata::XDataValue;
    on.then(|| {
        vec![
            XDataValue::String("AnnotativeData".into()),
            XDataValue::ControlString("{".into()),
            XDataValue::Integer16(1),
            XDataValue::Integer16(1),
            XDataValue::ControlString("}".into()),
        ]
    })
}

/// Derive the per-scale context payload for an entity from its current
/// placement. Returns the concrete class name and the context kind, or `None`
/// for entity types that do not carry a per-object annotation context.
pub fn dimension_context_for(
    doc: &Document,
    dimension: &document::entities::Dimension,
) -> Option<DimContext> {
    use document::entities::Dimension;

    let subtype = match dimension {
        Dimension::Aligned(dim) => DimSubtype::Aligned {
            dimline_pt: dim.definition_point,
        },
        Dimension::Linear(dim) => DimSubtype::Aligned {
            dimline_pt: dim.definition_point,
        },
        Dimension::Angular2Ln(dim) => DimSubtype::Angular {
            arc_pt: dim.dimension_arc,
        },
        Dimension::Angular3Pt(dim) => DimSubtype::Angular {
            arc_pt: dim.definition_point,
        },
        Dimension::Diameter(dim) => DimSubtype::Diametric {
            first_arc_pt: dim.angle_vertex,
            def_pt: dim.definition_point,
        },
        Dimension::Radius(dim) => DimSubtype::Radial {
            first_arc_pt: dim.definition_point,
        },
        Dimension::LargeRadial(dim) => DimSubtype::RadialLarge {
            first_arc_pt: dim.chord_point,
            ovr_center: dim.override_center,
            jog_point: dim.jog_point,
        },
        Dimension::Ordinate(dim) => DimSubtype::Ordinate {
            feature_location_pt: dim.feature_location,
            leader_endpt: dim.leader_endpoint,
        },
        Dimension::Arc(_) => return None,
    };
    let base = dimension.base();
    let block = doc
        .block_records
        .iter()
        .find(|record| record.name.eq_ignore_ascii_case(&base.block_name))
        .map(|record| record.handle)
        .unwrap_or(Handle::NULL);
    Some(DimContext {
        def_pt: Vector2::new(base.text_middle_point.x, base.text_middle_point.y),
        is_def_textloc: base.text_user_positioned,
        text_rotation: base.text_rotation,
        block,
        b293: false,
        dimtofl: false,
        dimosxd: false,
        dimatfit: false,
        dimtix: false,
        dimtmove: false,
        override_code: 0,
        has_arrow2: false,
        flip_arrow2: base.flip_arrow2,
        flip_arrow1: base.flip_arrow1,
        subtype,
    })
}

pub fn mtext_context_for(m: &document::entities::MText) -> MTextContext {
    MTextContext {
        attachment: m.attachment_point as i32,
        x_axis_dir: m
            .dwg_x_direction
            .unwrap_or_else(|| Vector3::new(m.rotation.cos(), m.rotation.sin(), 0.0)),
        insertion: m.insertion_point,
        rect_width: m.rectangle_width,
        rect_height: m.rectangle_height.unwrap_or(0.0),
        extents_width: m.extents_width,
        extents_height: m.extents_height,
        column_type: m.column_data.column_type as i32,
        columns: (m.column_data.column_type != 0).then(|| document::objects::MTextColumns {
            num_heights: m.column_data.column_count,
            width: m.column_data.width,
            gutter: m.column_data.gutter,
            auto_height: m.column_data.auto_height,
            flow_reversed: m.column_data.flow_reversed,
            heights: m.column_data.heights.clone(),
        }),
    }
}

pub fn attribute_context_for(
    insertion: Vector3,
    alignment: Vector3,
    rotation: f64,
    horizontal_mode: i16,
    embedded: Option<&document::entities::MText>,
    scale: Handle,
) -> MTextAttributeContext {
    MTextAttributeContext {
        horizontal_mode,
        rotation,
        insertion: Vector2::new(insertion.x, insertion.y),
        alignment: Vector2::new(alignment.x, alignment.y),
        enable_context: embedded.is_some(),
        context: embedded.map(|mtext| EmbeddedMTextContext {
            owner_handle: Handle::NULL,
            reactors: Vec::new(),
            xdictionary_handle: None,
            has_binary_data: false,
            class_version: 3,
            has_file_to_extension_dictionary: true,
            is_default: false,
            scale,
            mtext: mtext_context_for(mtext),
        }),
    }
}

pub fn context_kind_for(
    doc: &Document,
    entity: &EntityType,
    scale: Handle,
) -> Option<(&'static str, ObjectContextKind)> {
    match entity {
        EntityType::Insert(ins) => Some((
            "ACDB_BLKREFOBJECTCONTEXTDATA_CLASS",
            ObjectContextKind::BlkRef {
                rotation: ins.rotation,
                insertion: ins.insert_point,
                scale_factor: Vector3::new(ins.x_scale(), ins.y_scale(), ins.z_scale()),
            },
        )),
        EntityType::Text(t) => Some((
            "ACDB_TEXTOBJECTCONTEXTDATA_CLASS",
            ObjectContextKind::Text {
                horizontal_mode: t.horizontal_alignment as i16,
                rotation: t.rotation,
                insertion: Vector2::new(t.insertion_point.x, t.insertion_point.y),
                alignment: t
                    .alignment_point
                    .map(|p| Vector2::new(p.x, p.y))
                    .unwrap_or(Vector2::new(0.0, 0.0)),
            },
        )),
        EntityType::MText(m) => Some((
            "ACDB_MTEXTOBJECTCONTEXTDATA_CLASS",
            ObjectContextKind::MText(mtext_context_for(m)),
        )),
        EntityType::Dimension(dimension) => {
            let context = dimension_context_for(doc, dimension)?;
            Some((
                context.subtype.class_name(),
                ObjectContextKind::Dim(context),
            ))
        }
        EntityType::MultiLeader(mleader) => Some((
            "ACDB_MLEADEROBJECTCONTEXTDATA_CLASS",
            ObjectContextKind::MLeader(mleader.context.clone()),
        )),
        EntityType::AttributeEntity(attribute) => Some((
            "ACDB_MTEXTATTRIBUTEOBJECTCONTEXTDATA_CLASS",
            ObjectContextKind::MTextAttribute(attribute_context_for(
                attribute.insertion_point,
                attribute.alignment_point,
                attribute.rotation,
                attribute.horizontal_alignment.to_value(),
                attribute.embedded_mtext.as_deref(),
                scale,
            )),
        )),
        EntityType::AttributeDefinition(attribute) => Some((
            "ACDB_MTEXTATTRIBUTEOBJECTCONTEXTDATA_CLASS",
            ObjectContextKind::MTextAttribute(attribute_context_for(
                attribute.insertion_point,
                attribute.alignment_point,
                attribute.rotation,
                attribute.horizontal_alignment.to_value(),
                attribute.embedded_mtext.as_deref(),
                scale,
            )),
        )),
        EntityType::Leader(leader) => Some((
            "ACDB_LEADEROBJECTCONTEXTDATA_CLASS",
            ObjectContextKind::Leader(document::objects::LeaderContext {
                points: leader.vertices.clone(),
                x_direction: leader.horizontal_direction,
                annotation_enabled: !leader.annotation_handle.is_null(),
                insertion_offset: Vector3::ZERO,
                endpoint_projection: leader.annotation_offset,
            }),
        )),
        EntityType::Tolerance(tolerance) => Some((
            "ACDB_FCFOBJECTCONTEXTDATA_CLASS",
            ObjectContextKind::Fcf {
                location: tolerance.insertion_point,
                horizontal_direction: tolerance.direction,
            },
        )),
        EntityType::Hatch(hatch) => Some((
            "ACDB_HATCHSCALECONTEXTDATA_CLASS",
            ObjectContextKind::HatchScale(HatchScaleContext {
                pattern_lines: hatch.pattern.lines.clone(),
                pattern_scale: hatch.pattern_scale,
                pattern_base: Vector3::ZERO,
                loops: hatch
                    .paths
                    .iter()
                    .map(|path| HatchLoopContext {
                        loop_type: path.flags.bits() as i32,
                        supports_context: true,
                        boundary: None,
                    })
                    .collect(),
            }),
        )),
        _ => None,
    }
}

pub fn register_context_class(doc: &mut Document, dxf_name: &str) {
    doc.register_object_context_class(dxf_name);
    if doc.classes.get_by_name(dxf_name).is_some() {
        return;
    }
    let cpp_name = match dxf_name {
        "ACDB_MLEADEROBJECTCONTEXTDATA_CLASS" => "AcDbMLeaderObjectContextData",
        "ACDB_MTEXTATTRIBUTEOBJECTCONTEXTDATA_CLASS" => "AcDbMTextAttributeObjectContextData",
        "ACDB_LEADEROBJECTCONTEXTDATA_CLASS" => "AcDbLeaderObjectContextData",
        "ACDB_FCFOBJECTCONTEXTDATA_CLASS" => "AcDbFcfObjectContextData",
        _ => return,
    };
    use document::classes::{DxfClass, ProxyFlags};
    let proxy_flags = ProxyFlags(
        ProxyFlags::ERASE_ALLOWED.0
            | ProxyFlags::CLONING_ALLOWED.0
            | ProxyFlags::DISABLES_PROXY_WARNING_DIALOG.0,
    );
    doc.classes.add_or_update(DxfClass {
        dxf_name: dxf_name.to_string(),
        cpp_class_name: cpp_name.to_string(),
        application_name: "ObjectDBX Classes".to_string(),
        proxy_flags,
        instance_count: 0,
        was_zombie: false,
        is_an_entity: false,
        class_number: 0,
        item_class_id: 0x1F3,
        dwg_version: 0,
        maintenance_version: 0,
        unknown1: 0,
        unknown2: 0,
    });
}

/// Give an entity a per-object annotation context for `scale_handle`,
/// synthesizing the extension-dictionary chain it hangs from when absent:
///
/// ```text
/// entity xdict → "AcDbContextDataManager" → "ACDB_ANNOTATIONSCALES" → "*An" → leaf
/// ```
///
/// The leaf is an [`ObjectContextData`] whose placement is copied from the
/// entity's current geometry and whose `340` handle references `scale_handle`
/// (an `AcDbScale` in `ACAD_SCALELIST`). Idempotent: a leaf for that scale is
/// not duplicated. Exactly one leaf per object is marked `is_default` (the
/// first one created — the native representation). Returns `false` for entity
/// kinds that carry no per-object context (their annotative-ness is style-driven).
pub fn create_annotation_context(
    doc: &mut Document,
    entity_handle: Handle,
    scale_handle: Handle,
) -> bool {
    let Some((class_name, mut kind)) = doc
        .get_entity(entity_handle)
        .and_then(|entity| context_kind_for(doc, entity, scale_handle))
    else {
        return false;
    };
    // The writer emits a 500+ class number only for registered classes.
    register_context_class(doc, class_name);

    // Extension dictionary: create it if the entity has none, and point the
    // entity at it.
    let xdict_h = match doc
        .get_entity(entity_handle)
        .and_then(|e| e.common().xdictionary_handle)
    {
        Some(h) if as_dict(doc, h).is_some() => h,
        _ => {
            let h = new_extension_dictionary(doc, entity_handle);
            if let Some(e) = doc.get_entity_mut(entity_handle) {
                e.common_mut().xdictionary_handle = Some(h);
            }
            h
        }
    };
    set_annotative_marker(doc, entity_handle, true);
    create_attribute_contexts(doc, entity_handle, xdict_h, scale_handle);
    // A block is resized with the scale: its reference stores the size of its
    // default representation.
    if let ObjectContextKind::BlkRef { scale_factor, .. } = &mut kind {
        *scale_factor = *scale_factor * ratio_to_default(doc, xdict_h, scale_handle);
    }
    // Idempotent: a leaf that already applies to this scale is kept.
    let Some(leaf_h) = add_scale_leaf(doc, xdict_h, scale_handle, kind) else {
        return true;
    };
    crate::entities::text_start::start_copies(doc, entity_handle, None, &[leaf_h]);
    true
}

/// A new extension dictionary for `owner` (it hard-owns its entries; 280 = 1).
fn new_extension_dictionary(doc: &mut Document, owner: Handle) -> Handle {
    let h = doc.allocate_handle();
    let mut d = Dictionary::new();
    d.handle = h;
    d.owner = owner;
    d.hard_owner = true;
    doc.objects.insert(h, ObjectType::Dictionary(d));
    h
}

/// The scale of the default representation under an extension dictionary.
fn default_scale_in(doc: &Document, xdict_h: Handle) -> Option<Handle> {
    let collection = as_dict(doc, annotation_scales_in_xdictionary(doc, xdict_h)?)?;
    collection.entries.iter().find_map(|(_, leaf)| match doc.objects.get(leaf) {
        Some(ObjectType::ObjectContextData(leaf)) if leaf.is_default => Some(leaf.scale),
        _ => None,
    })
}

/// The size of a representation at `scale` relative to the default one; 1 when
/// there is none yet.
fn ratio_to_default(doc: &Document, xdict_h: Handle, scale: Handle) -> f64 {
    let size = |handle: Handle| match doc.objects.get(&handle) {
        Some(ObjectType::Scale(scale)) => Some(scale.inverse_factor()),
        _ => None,
    };
    default_scale_in(doc, xdict_h)
        .and_then(|default| Some(size(scale)? / size(default)?))
        .filter(|ratio| ratio.is_finite() && *ratio > 0.0)
        .unwrap_or(1.0)
}

/// Add a representation for `scale` under an extension dictionary. The first
/// one is the default (native) one. `None` when the scale has one already.
fn add_scale_leaf(
    doc: &mut Document,
    xdict_h: Handle,
    scale: Handle,
    kind: ObjectContextKind,
) -> Option<Handle> {
    let mgr_h = get_or_create_child_dict(doc, xdict_h, "AcDbContextDataManager");
    let coll_h = get_or_create_child_dict(doc, mgr_h, "ACDB_ANNOTATIONSCALES");
    let entries = as_dict(doc, coll_h).map(|d| d.entries.clone()).unwrap_or_default();
    let exists = entries.iter().any(|(_, leaf)| {
        matches!(doc.objects.get(leaf), Some(ObjectType::ObjectContextData(c)) if c.scale == scale)
    });
    if exists {
        return None;
    }
    let leaf_h = doc.allocate_handle();
    let leaf = ObjectContextData {
        handle: leaf_h,
        owner_handle: coll_h,
        reactors: vec![coll_h],
        xdictionary_handle: None,
        class_version: 3,
        has_file_to_extension_dictionary: true,
        uses_legacy_mleader_context_base: false,
        is_default: entries.is_empty(),
        scale,
        kind,
    };
    doc.objects.insert(leaf_h, ObjectType::ObjectContextData(Box::new(leaf)));
    if let Some(ObjectType::Dictionary(coll)) = doc.objects.get_mut(&coll_h) {
        // The next free name: a removed representation leaves a gap.
        let mut n = entries.len() + 1;
        while entries.iter().any(|(key, _)| *key == format!("*A{n}")) {
            n += 1;
        }
        coll.add_entry(format!("*A{n}"), leaf_h);
    }
    Some(leaf_h)
}

/// The attributes of an annotative reference get a placement of their own for
/// `scale`, resized about its insertion point as the block is. While the
/// reference has a single scale, what the attributes store is all there is.
fn create_attribute_contexts(doc: &mut Document, insert: Handle, xdict_h: Handle, scale: Handle) {
    let Some(default) = default_scale_in(doc, xdict_h).filter(|default| *default != scale) else {
        return;
    };
    let Some(EntityType::Insert(reference)) = doc.get_entity(insert).cloned() else {
        return;
    };
    for (index, attribute) in reference.attributes.iter().enumerate() {
        if attribute.flags.constant {
            continue;
        }
        let own = attribute.common.xdictionary_handle.filter(|h| as_dict(doc, *h).is_some());
        let own = own.unwrap_or_else(|| {
            let h = new_extension_dictionary(doc, attribute.common.handle);
            if let Some(EntityType::Insert(reference)) = doc.get_entity_mut(insert) {
                reference.attributes[index].common.xdictionary_handle = Some(h);
            }
            h
        });
        let first = default_scale_in(doc, own).unwrap_or(default);
        for scale in [first, scale] {
            let ratio = ratio_to_default(doc, own, scale);
            let mut placed = attribute.clone();
            crate::entities::insert::scale_attribute_for_insert(&reference, &mut placed, ratio);
            let placed = EntityType::AttributeEntity(Box::new(placed));
            if let Some((class_name, kind)) = context_kind_for(doc, &placed, scale) {
                register_context_class(doc, class_name);
                add_scale_leaf(doc, own, scale, kind);
            }
        }
    }
}

pub fn ensure_scale_object(doc: &mut Document, source: &document::objects::Scale) -> Handle {
    if let Some(handle) = scale_handle_by_name(doc, &source.name) {
        return handle;
    }
    let root = root_named_dict_handle(doc);
    let scale_dictionary = as_dict(doc, root)
        .and_then(|dictionary| dictionary.get("ACAD_SCALELIST"))
        .filter(|handle| matches!(doc.objects.get(handle), Some(ObjectType::Dictionary(_))))
        .unwrap_or_else(|| {
            let handle = doc.allocate_handle();
            let mut dictionary = Dictionary::new();
            dictionary.handle = handle;
            dictionary.owner = root;
            doc.objects
                .insert(handle, ObjectType::Dictionary(dictionary));
            if let Some(ObjectType::Dictionary(root_dictionary)) = doc.objects.get_mut(&root) {
                root_dictionary.add_entry("ACAD_SCALELIST", handle);
            }
            handle
        });
    let handle = doc.allocate_handle();
    let mut scale = source.clone();
    scale.handle = handle;
    scale.owner_handle = scale_dictionary;
    scale.is_temporary = false;
    doc.objects.insert(handle, ObjectType::Scale(scale));
    if let Some(ObjectType::Dictionary(dictionary)) = doc.objects.get_mut(&scale_dictionary) {
        dictionary.add_entry(source.name.clone(), handle);
    }
    handle
}

/// Get the child dictionary stored under `key` in `parent_h`, creating an empty
/// one (owned by `parent_h`) and registering the entry when absent.
pub fn get_or_create_child_dict(doc: &mut Document, parent_h: Handle, key: &str) -> Handle {
    if let Some(h) = as_dict(doc, parent_h).and_then(|d| d.get(key)) {
        return h;
    }
    let h = doc.allocate_handle();
    let mut d = Dictionary::new();
    d.handle = h;
    d.owner = parent_h;
    doc.objects.insert(h, ObjectType::Dictionary(d));
    if let Some(ObjectType::Dictionary(p)) = doc.objects.get_mut(&parent_h) {
        p.add_entry(key, h);
    }
    h
}
