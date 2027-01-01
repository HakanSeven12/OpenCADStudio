// WBLOCK — write a block (or selected entities) to an external DWG/DXF file.
//
// Two modes:
//   block name  → copies the named block definition to a new document
//   *           → copies currently selected model-space entities

use crate::t;
use document::{Document, EntityType};
use std::collections::HashMap;

/// Build a standalone `Document` containing the named block's entities
/// extracted into model space, written in `units` insertion units.
///
/// Returns `Err` if the block is not found or has no entities.
pub fn extract_block_to_doc(
    src: &Document,
    block_name: &str,
    units: i16,
) -> Result<Document, String> {
    let mut out = Document::new();
    extract_block_into(src, block_name, &mut out, units)?;
    Ok(out)
}

/// Extract the block's entities into `out` (a fresh document or a loaded
/// template whose tables/styles should survive — Catalog §2.1), written in
/// `units` insertion units.
pub fn extract_block_into(
    src: &Document,
    block_name: &str,
    out: &mut Document,
    units: i16,
) -> Result<(), String> {
    let br = src
        .block_records
        .get(block_name)
        .ok_or_else(|| t!("Block \"%{name}\" not found.", name = block_name).into_owned())?;

    let handles = br.entity_handles.clone();
    if handles.is_empty() {
        return Err(t!("Block \"%{name}\" has no entities.", name = block_name).into_owned());
    }

    let definition = br.handle;
    let copies = copy_with_dependencies(src, &handles, out, None, units);
    // An evaluated copy (`*U`) has no parameters of its own, only the name of
    // the definition it was made from.
    if !block_name.starts_with('*') {
        carry_dynamic_data(src, definition, out, &copies);
    }

    if out.entities().count() == 0 {
        return Err(t!(
            "Block \"%{name}\" produced no exportable entities.",
            name = block_name
        )
        .into_owned());
    }

    out.header.insertion_units = units;
    // The geometry keeps the block's coordinates, so its base point is the
    // file's insertion base.
    out.header.model_space_insertion_base =
        crate::entities::block_ref::block_base_point(src, block_name);
    inherit_source_header(src, out);
    Ok(())
}

/// The parameters, actions and grips of the block `definition`, on the model
/// space of the file written from it (#6508): that is where a drawing that is
/// inserted as a dynamic block keeps them. `copies` maps the source objects and
/// records to the ones in `out`.
fn carry_dynamic_data(
    src: &Document,
    definition: document::Handle,
    out: &mut Document,
    copies: &HashMap<document::Handle, document::Handle>,
) {
    use crate::scene::block_authoring as authoring;
    let model_space = out.header.model_space_block_handle;
    let graph = authoring::carries_data(src, definition)
        .then(|| authoring::export_graph(src, definition))
        .flatten();
    if let Some(graph) = graph {
        // A template's model space may hold data of its own: it stays beside
        // the block's.
        authoring::detach_graph(out, model_space);
        let own = out.extension_dictionary_handle(model_space);
        out.import_block_graph(&graph, model_space, copies);
        authoring::retag_members(out, model_space);
        let carried = out.extension_dictionary_handle(model_space);
        // The copies arrived in the order they are drawn: a table would only
        // take the place of the template's own.
        if let Some(carried) = carried.filter(|carried| Some(*carried) != own) {
            drop_entry(out, carried, document::objects::SortEntitiesTable::DICTIONARY_KEY);
        }
        if let (Some(own), Some(carried)) = (own, carried.filter(|carried| Some(*carried) != own)) {
            merge_dictionaries(out, model_space, carried, own);
        }
        let root = out.extension_dictionary_handle(model_space);
        // What names a definition belongs to a block, not to a file.
        for app in [authoring::TRUE_NAME, authoring::GUID] {
            out.remove_object_xdata_record(model_space, app);
        }
        if let Some(root) = root {
            drop_entry(out, root, authoring::PURGE_PREVENTER);
        }
    }
    if !crate::scene::bricscad_parameters::visibility_parameters(src, definition).is_empty() {
        adopt_visibility(src, out, &[(definition, model_space)]);
    }
}

/// Take the entry `name` out of `dictionary`, with the object it holds.
fn drop_entry(out: &mut Document, dictionary: document::Handle, name: &str) {
    use document::objects::ObjectType;
    let Some(ObjectType::Dictionary(held)) = out.objects.get_mut(&dictionary) else {
        return;
    };
    if let Some(at) = held.entries.iter().position(|(key, _)| key.eq_ignore_ascii_case(name)) {
        let object = held.entries.remove(at).1;
        out.objects.remove(&object);
    }
}

/// The BricsCAD visibility parameters of the definitions `blocks`, pairs of
/// the record in `src` and the one in `out`.
fn adopt_visibility(
    src: &Document,
    out: &mut Document,
    blocks: &[(document::Handle, document::Handle)],
) {
    with_scene(out, |scene| {
        if let Err(error) = scene.adopt_bricscad_blocks(src, blocks) {
            log::warn!("WBLOCK: visibility parameters stay behind: {error}");
        }
    });
}

/// Move the entries of the block's dictionary `from` into `to`, the one the
/// model space of a template had already, and make that the only one.
fn merge_dictionaries(
    out: &mut Document,
    model_space: document::Handle,
    from: document::Handle,
    to: document::Handle,
) {
    use document::objects::ObjectType;
    let Some(ObjectType::Dictionary(block)) = out.objects.remove(&from) else {
        return;
    };
    for (key, handle) in block.entries {
        let Some(ObjectType::Dictionary(own)) = out.objects.get_mut(&to) else {
            return;
        };
        let replaced = own
            .entries
            .iter()
            .position(|(own_key, _)| *own_key == key)
            .map(|at| own.entries.remove(at).1);
        own.add_entry(key, handle);
        if let Some(replaced) = replaced {
            out.objects.remove(&replaced);
        }
        // The kinds of object a block's graph can be exported with.
        let (owner, reactors) = match out.objects.get_mut(&handle) {
            Some(ObjectType::DynamicBlock(object)) => (&mut object.owner, &mut object.reactors),
            Some(ObjectType::Dictionary(object)) => (&mut object.owner, &mut object.reactors),
            Some(ObjectType::XRecord(object)) => (&mut object.owner, &mut object.reactors),
            _ => continue,
        };
        *owner = to;
        for reactor in reactors.iter_mut().filter(|reactor| **reactor == from) {
            *reactor = to;
        }
    }
    out.set_extension_dictionary(model_space, to);
}

/// A WBLOCK output inherits the source drawing's measurement system and save
/// dates, and its extents are those of the geometry it actually holds.
fn inherit_source_header(src: &Document, out: &mut Document) {
    out.header.measurement = src.header.measurement;
    // A source that has been saved carries the drawing's creation stamp;
    // a template base keeps its own when the source has none.
    if src.header.create_date_julian != 0.0 || src.header.universal_create_date_julian != 0.0 {
        out.header.create_date_julian = src.header.create_date_julian;
        out.header.universal_create_date_julian = src.header.universal_create_date_julian;
    }
    // The export is written now: its update stamp is the source's save stamp,
    // which an unsaved source and a template base do not have.
    if src.header.update_date_julian != 0.0 || src.header.universal_update_date_julian != 0.0 {
        out.header.update_date_julian = src.header.update_date_julian;
        out.header.universal_update_date_julian = src.header.universal_update_date_julian;
    }
    recompute_model_space_extents(out);
}

/// Handles of the entities placed in model space; entities that belong to a
/// block definition travel through the references that use them.
pub fn model_space_handles(out: &Document) -> Vec<document::Handle> {
    let model_space = out.header.model_space_block_handle;
    out.entities()
        .filter(|entity| {
            let owner = entity.common().owner_handle;
            owner.is_null() || owner == model_space
        })
        .map(|entity| entity.common().handle)
        .collect()
}

/// EXTMIN / EXTMAX as the geometry in model space actually measures, with
/// references measured through their block definitions.
fn recompute_model_space_extents(out: &mut Document) {
    let handles = model_space_handles(out);
    if let Some(bounds) = crate::scene::bounds::entities_bounds(out, &handles) {
        out.header.model_space_extents_min = bounds.min;
        out.header.model_space_extents_max = bounds.max;
    }
}

/// Build a standalone `Document` from an explicit list of entity handles
/// (the "selected entities" mode, `*`).
pub fn extract_entities_to_doc(
    src: &Document,
    handles: &[document::Handle],
) -> Result<Document, String> {
    let mut out = Document::new();
    extract_entities_into(src, handles, &mut out)?;
    Ok(out)
}

/// Extract the listed entities into `out` (fresh document or template base).
pub fn extract_entities_into(
    src: &Document,
    handles: &[document::Handle],
    out: &mut Document,
) -> Result<(), String> {
    if handles.is_empty() {
        return Err(t!("No entities selected for WBLOCK.").into_owned());
    }

    copy_with_dependencies(src, handles, out, None, src.header.insertion_units);

    if out.entities().count() == 0 {
        return Err(t!("None of the selected entities could be exported.").into_owned());
    }

    out.header.insertion_units = src.header.insertion_units;
    inherit_source_header(src, out);
    Ok(())
}

/// Copy entities into `out` the way a cross-drawing paste does: fresh handles,
/// plus the layers, linetypes, styles, block definitions and baked dimension
/// blocks they use — without those an exported INSERT points at nothing and
/// the file opens empty or needs recovery. (#1111) `units` are the insertion
/// units `out` is written in. Returns the objects and block records of `src`
/// with what they became in `out`.
fn copy_with_dependencies(
    src: &Document,
    handles: &[document::Handle],
    out: &mut Document,
    translate: Option<&crate::command::EntityTransform>,
    units: i16,
) -> HashMap<document::Handle, document::Handle> {
    let handles: Vec<document::Handle> = handles
        .iter()
        .copied()
        .filter(|&handle| {
            !matches!(
                src.get_entity(handle),
                Some(EntityType::Block(_) | EntityType::BlockEnd(_))
            )
        })
        .collect();
    let handles = in_draw_order(src, &handles);
    let (entities, deps) = crate::scene::clipboard::kernel::copy_to_clipboard_kernel(src, &handles);
    // As a paste into another drawing: objects that keep annotation scales by
    // name give the new drawing those scales, and a drawing that owns none
    // gets its standard set first, not a list of just those.
    if deps.keeps_annotation_scales() {
        give_standard_scales(out, units);
    }
    let coming: Vec<_> = deps
        .blocks
        .iter()
        .filter(|def| {
            !out.block_records.contains(&def.name)
                && !crate::scene::bricscad_parameters::visibility_parameters(src, def.source)
                    .is_empty()
        })
        .map(|def| def.source)
        .collect();
    let (copies, by_source) = crate::scene::clipboard::kernel::paste_entities_kernel(
        out,
        &entities,
        &deps,
        translate,
        crate::scene::clipboard::kernel::PasteSpace::Model,
    );
    ocs_session::view_templates::unlink_all(out, copies);
    let mut map = crate::scene::clipboard::kernel::block_record_map(out, &deps.blocks);
    let nested: Vec<_> =
        coming.iter().filter_map(|source| Some((*source, *map.get(source)?))).collect();
    if !nested.is_empty() {
        adopt_visibility(src, out, &nested);
    }
    map.extend(by_source);
    map
}

/// `handles` in the order the source draws them: by its draw-order table
/// for their block (when SORTENTS orders drawing), then as their block
/// lists them. The copy has no table of its own and draws in the order its
/// entities arrive, so a wipeout sent to the back stays at the back (#4891).
fn in_draw_order(src: &Document, handles: &[document::Handle]) -> Vec<document::Handle> {
    use document::objects::ObjectType;
    let sorted = src.header.sort_entities & (4 | 16) != 0;
    let mut positions: HashMap<document::Handle, HashMap<document::Handle, usize>> = HashMap::new();
    let mut keyed: Vec<(u64, usize, document::Handle)> = handles
        .iter()
        .map(|&handle| {
            let Some(owner) = src.get_entity(handle).map(|e| e.common().owner_handle) else {
                return (u64::MAX, usize::MAX, handle);
            };
            let table = sorted
                .then(|| {
                    src.objects.values().find_map(|object| match object {
                        ObjectType::SortEntitiesTable(t) if t.block_owner_handle == owner => Some(t),
                        _ => None,
                    })
                })
                .flatten();
            let key = table.map_or(0, |t| t.effective_sort_handle(handle).value());
            let index = positions
                .entry(owner)
                .or_insert_with(|| {
                    src.block_records
                        .iter()
                        .find(|record| record.handle == owner)
                        .map(|record| record.entity_handles.iter().enumerate().map(|(i, h)| (*h, i)).collect())
                        .unwrap_or_default()
                })
                .get(&handle)
                .copied()
                .unwrap_or(usize::MAX);
            (key, index, handle)
        })
        .collect();
    keyed.sort_by_key(|a| (a.0, a.1));
    keyed.into_iter().map(|(_, _, handle)| handle).collect()
}

/// The standard scale set of a drawing in `units`, given to `out` when it
/// owns no scales of its own.
fn give_standard_scales(out: &mut Document, units: i16) {
    with_scene(out, |scene| {
        let kept = scene.session.document.header.insertion_units;
        scene.session.document.header.insertion_units = units;
        scene.ensure_real_scale_list();
        scene.session.document.header.insertion_units = kept;
    });
}

/// Run `edit` on a scene that holds `out`.
fn with_scene(out: &mut Document, edit: impl FnOnce(&mut crate::scene::Scene)) {
    let mut scene = crate::scene::Scene::new();
    scene.session.document = std::mem::replace(out, Document::new());
    edit(&mut scene);
    *out = std::mem::replace(&mut scene.session.document, Document::new());
}

/// Translate every entity of `out` so the overall bounds minimum lands on
/// the origin — SPM.ACAD's clone flow normalizes the new drawing to 0,0,0
/// after the copy (Catalog §2.1/CF-01.2). Opt-in per request; the
/// interactive WBLOCK export keeps the source coordinates.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub fn normalize_to_origin(out: &mut Document) {
    let model_space = out.header.model_space_block_handle;
    let handles = model_space_handles(out);
    let Some(bounds) = crate::scene::bounds::entities_bounds(out, &handles) else {
        return;
    };
    let min = bounds.min;
    if !(min.x.is_finite() && min.y.is_finite() && min.z.is_finite()) {
        return;
    }
    let to_origin = document::types::Transform::from_translation(
        document::types::Vector3::new(-min.x, -min.y, -min.z),
    );
    let shift = crate::command::EntityTransform::Affine(to_origin);
    // Only what sits in model space moves; a definition's own entities keep
    // their coordinates and the reference carries them.
    for entity in out.entities_mut() {
        let owner = entity.common().owner_handle;
        if !owner.is_null() && owner != model_space {
            continue;
        }
        crate::scene::view::dispatch::apply_transform(entity, &shift);
    }
    // A dynamic block's parameters go with its geometry.
    crate::scene::block_basepoint::reframe(out, model_space, &to_origin);
    // That also moves the origin of a block, which model space has not.
    crate::scene::block_basepoint::set_block_origin(
        out,
        model_space,
        document::types::Vector3::ZERO,
    );
    crate::scene::modify::reframe_parameters(out, model_space, &to_origin);
    out.header.model_space_insertion_base =
        crate::entities::insert::block_base_point_parameter(out, model_space)
            .map_or(document::types::Vector3::ZERO, |(_, parameter)| parameter.point);
    recompute_model_space_extents(out);
}

/// One-shot point picker for the Write Block dialog's "Pick point" button.
pub struct WblockPickBasePointCommand;

impl crate::command::CadCommand for WblockPickBasePointCommand {
    fn name(&self) -> &'static str {
        "WBLOCK"
    }

    fn prompt(&self) -> String {
        crate::t!("WBLOCK  Specify insertion base point:").into_owned()
    }

    fn on_point(&mut self, pt: glam::DVec3) -> crate::command::CmdResult {
        crate::command::CmdResult::Dispatch(format!(
            "WBLOCK_POINT_PICKED {} {} {}",
            pt.x, pt.y, pt.z
        ))
    }

    fn on_enter(&mut self) -> crate::command::CmdResult {
        crate::command::CmdResult::Dispatch("WBLOCK_POINT_CANCELLED".to_string())
    }

    fn on_escape(&mut self) -> crate::command::CmdResult {
        crate::command::CmdResult::Dispatch("WBLOCK_POINT_CANCELLED".to_string())
    }
}

/// Build a standalone `Document` from an explicit list of entity handles,
/// with `base_point` (WCS) as its insertion base and `unit` insertion units.
/// The current `ucs` becomes the new drawing's WCS.
pub fn extract_entities_to_doc_with_base(
    src: &Document,
    handles: &[document::Handle],
    base_point: glam::DVec3,
    unit: i16,
    ucs: &crate::entities::ucs_xform::UcsXform,
) -> Result<Document, String> {
    let mut out = Document::new();
    out.header.insertion_units = unit;
    if handles.is_empty() {
        return Err(t!("No entities selected for WBLOCK.").into_owned());
    }
    // The objects keep their coordinates in the current UCS: its origin and
    // axes become the new drawing's, and the base point becomes the new
    // drawing's insertion base (INSBASE). (#4415)
    let (origin, x, y, z) = ucs.axes();
    let to_ucs = if ucs.is_identity() {
        None
    } else if (x, y, z) == (glam::DVec3::X, glam::DVec3::Y, glam::DVec3::Z) {
        Some(crate::command::EntityTransform::Translate(-origin))
    } else {
        Some(crate::command::EntityTransform::Affine(ucs.to_ucs_transform()))
    };
    copy_with_dependencies(src, handles, &mut out, to_ucs.as_ref(), unit);
    let base_point = ucs.to_ucs(base_point);
    out.header.model_space_insertion_base =
        document::types::Vector3::new(base_point.x, base_point.y, base_point.z);
    if out.entities().count() == 0 {
        return Err(t!("None of the selected entities could be exported.").into_owned());
    }
    inherit_source_header(src, &mut out);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::Line;
    use document::types::Vector3;

    #[test]
    fn extract_entities_with_base_point_and_units() {
        let mut doc = Document::new();
        let mut line = Line::new();
        line.start = Vector3::new(10.0, 20.0, 0.0);
        line.end = Vector3::new(30.0, 40.0, 0.0);
        let h = doc.add_entity(EntityType::Line(line)).unwrap();

        let out = extract_entities_to_doc_with_base(
            &doc,
            &[h],
            glam::DVec3::new(10.0, 20.0, 0.0),
            4, // Millimeters
            &crate::entities::ucs_xform::UcsXform::identity(),
        )
        .expect("extract should succeed");

        assert_eq!(out.header.insertion_units, 4);
        assert_eq!(out.entities().count(), 1);
        assert_eq!(
            out.header.model_space_insertion_base,
            Vector3::new(10.0, 20.0, 0.0)
        );
        let e = out.entities().next().unwrap();
        if let EntityType::Line(l) = e {
            assert!((l.start.x - 10.0).abs() < 1e-6);
            assert!((l.start.y - 20.0).abs() < 1e-6);
            assert!((l.end.x - 30.0).abs() < 1e-6);
            assert!((l.end.y - 40.0).abs() < 1e-6);
        } else {
            panic!("Expected Line entity");
        }
    }

    #[test]
    fn wblock_keeps_a_wipeout_sent_behind_a_line() {
        use document::objects::{ObjectType, SortEntitiesTable};
        let mut doc = Document::new();
        let mut block = document::tables::BlockRecord::new("MASK");
        block.handle = doc.allocate_handle();
        let owner = block.handle;
        doc.block_records.add(block).unwrap();
        let mut line = Line::new();
        line.common.owner_handle = owner;
        let line = doc.add_entity(EntityType::Line(line)).unwrap();
        let mut mask = document::entities::Wipeout::new();
        mask.common.owner_handle = owner;
        let mask = doc.add_entity(EntityType::Wipeout(Box::new(mask))).unwrap();
        doc.header.sort_entities |= 4 | 16;
        let mut order = SortEntitiesTable::for_block(owner);
        order.handle = doc.allocate_handle();
        order.add_entry(mask, line);
        order.add_entry(line, mask);
        doc.objects.insert(order.handle, ObjectType::SortEntitiesTable(order));

        let out = extract_block_to_doc(&doc, "MASK", doc.header.insertion_units).unwrap();
        let mut entities = out.entities();
        let mask = entities.find(|e| matches!(e, EntityType::Wipeout(_))).unwrap();
        let line = out.entities().find(|e| matches!(e, EntityType::Line(_))).unwrap();
        assert!(mask.common().handle < line.common().handle);
    }

    #[test]
    fn test_extract_block_to_doc() {
        let mut doc = Document::new();
        let mut line = Line::new();
        line.start = Vector3::new(1.0, 2.0, 0.0);
        line.end = Vector3::new(3.0, 4.0, 0.0);
        let h = doc.add_entity(EntityType::Line(line)).unwrap();

        let mut block_record = document::tables::BlockRecord::new("MY_BLOCK".to_string());
        block_record.entity_handles.push(h);
        let _ = doc.block_records.add(block_record);

        let out = extract_block_to_doc(&doc, "MY_BLOCK", doc.header.insertion_units)
            .expect("block extract should succeed");
        assert_eq!(out.entities().count(), 1);

        assert!(extract_block_to_doc(&doc, "NON_EXISTENT", doc.header.insertion_units).is_err());
    }

    #[test]
    fn an_extracted_insert_is_measured_through_its_block_definition() {
        let mut doc = Document::new();
        let mut line = Line::new();
        line.start = Vector3::new(10.0, 20.0, 0.0);
        line.end = Vector3::new(30.0, 40.0, 0.0);
        let inner_line = doc.add_entity(EntityType::Line(line)).unwrap();
        let mut inner = document::tables::BlockRecord::new("INNER");
        inner.entity_handles.push(inner_line);
        doc.block_records.add(inner).unwrap();

        let insert = document::entities::Insert::new("INNER", Vector3::new(100.0, 200.0, 0.0));
        let insert_handle = doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();
        let mut outer = document::tables::BlockRecord::new("OUTER");
        outer.entity_handles.push(insert_handle);
        doc.block_records.add(outer).unwrap();

        let out = extract_block_to_doc(&doc, "OUTER", doc.header.insertion_units)
            .expect("block extract should succeed");

        assert_eq!(
            out.header.model_space_extents_min,
            Vector3::new(110.0, 220.0, 0.0)
        );
        assert_eq!(
            out.header.model_space_extents_max,
            Vector3::new(130.0, 240.0, 0.0)
        );
    }

    #[test]
    fn normalizing_shifts_the_model_and_not_the_definitions() {
        let mut doc = Document::new();
        let mut line = Line::new();
        line.start = Vector3::new(5.0, 5.0, 0.0);
        line.end = Vector3::new(15.0, 15.0, 0.0);
        let inner_line = doc.add_entity(EntityType::Line(line)).unwrap();
        let mut part = document::tables::BlockRecord::new("PART");
        part.entity_handles.push(inner_line);
        doc.block_records.add(part).unwrap();

        let insert = document::entities::Insert::new("PART", Vector3::new(100.0, 100.0, 0.0));
        let insert_handle = doc.add_entity(EntityType::Insert(Box::new(insert))).unwrap();

        let mut out = extract_entities_to_doc(&doc, &[insert_handle]).expect("selection extract");
        normalize_to_origin(&mut out);

        assert_eq!(
            out.header.model_space_extents_min,
            Vector3::new(0.0, 0.0, 0.0)
        );
        assert_eq!(
            out.header.model_space_extents_max,
            Vector3::new(10.0, 10.0, 0.0)
        );
        let placed = out
            .entities()
            .find_map(|entity| match entity {
                EntityType::Insert(insert) => Some(insert.insert_point),
                _ => None,
            })
            .expect("the insert survives the export");
        assert_eq!(placed, Vector3::new(-5.0, -5.0, 0.0));
    }

    #[test]
    fn an_extracted_drawing_keeps_the_source_unit() {
        let mut doc = Document::new();
        doc.header.insertion_units = 6;
        let mut line = Line::new();
        line.start = Vector3::new(0.0, 0.0, 0.0);
        line.end = Vector3::new(1.0, 1.0, 0.0);
        let h = doc.add_entity(EntityType::Line(line)).unwrap();
        let mut record = document::tables::BlockRecord::new("PART");
        record.entity_handles.push(h);
        doc.block_records.add(record).unwrap();

        let block = extract_block_to_doc(&doc, "PART", doc.header.insertion_units)
            .expect("block extract should succeed");
        assert_eq!(block.header.insertion_units, 6);

        let selection = extract_entities_to_doc(&doc, &[h]).expect("selection extract");
        assert_eq!(selection.header.insertion_units, 6);
    }

    #[test]
    fn a_template_base_keeps_its_dates_when_the_source_never_saved() {
        let mut doc = Document::new();
        doc.header.measurement = 1;
        let mut line = Line::new();
        line.start = Vector3::new(0.0, 0.0, 0.0);
        line.end = Vector3::new(1.0, 1.0, 0.0);
        let h = doc.add_entity(EntityType::Line(line)).unwrap();
        let mut record = document::tables::BlockRecord::new("PART");
        record.entity_handles.push(h);
        doc.block_records.add(record).unwrap();

        let mut template = Document::new();
        template.header.create_date_julian = 2_400_000.0;
        template.header.update_date_julian = 2_400_001.0;
        extract_block_into(&doc, "PART", &mut template, doc.header.insertion_units)
            .expect("template extract should succeed");

        assert_eq!(template.header.create_date_julian, 2_400_000.0);
        assert_eq!(template.header.update_date_julian, 2_400_001.0);
        assert_eq!(template.header.measurement, 1);
    }

    #[test]
    fn an_extracted_block_carries_the_source_header_and_its_own_extents() {
        let mut doc = Document::new();
        doc.header.measurement = 1;
        doc.header.create_date_julian = 2_460_000.5;
        doc.header.universal_create_date_julian = 2_460_000.0;
        doc.header.update_date_julian = 2_460_001.5;
        doc.header.universal_update_date_julian = 2_460_001.0;
        let mut line = Line::new();
        line.start = Vector3::new(20.0, 0.0, 0.0);
        line.end = Vector3::new(212.0, 206.0, 0.0);
        let h = doc.add_entity(EntityType::Line(line)).unwrap();
        let mut record = document::tables::BlockRecord::new("PART");
        record.entity_handles.push(h);
        doc.block_records.add(record).unwrap();

        let out = extract_block_to_doc(&doc, "PART", doc.header.insertion_units)
            .expect("block extract should succeed");

        assert_eq!(out.header.measurement, 1);
        assert_eq!(out.header.create_date_julian, 2_460_000.5);
        assert_eq!(out.header.universal_create_date_julian, 2_460_000.0);
        assert_eq!(out.header.update_date_julian, 2_460_001.5);
        assert_eq!(
            out.header.model_space_extents_min,
            Vector3::new(20.0, 0.0, 0.0)
        );
        assert_eq!(
            out.header.model_space_extents_max,
            Vector3::new(212.0, 206.0, 0.0)
        );
    }

    #[test]
    fn an_extracted_selection_carries_the_source_header_and_its_own_extents() {
        let mut doc = Document::new();
        doc.header.measurement = 1;
        doc.header.create_date_julian = 2_460_000.5;
        doc.header.universal_create_date_julian = 2_460_000.0;
        let mut line = Line::new();
        line.start = Vector3::new(10.0, 20.0, 0.0);
        line.end = Vector3::new(30.0, 40.0, 0.0);
        let h = doc.add_entity(EntityType::Line(line)).unwrap();

        let out = extract_entities_to_doc(&doc, &[h]).expect("selection extract should succeed");

        assert_eq!(out.header.measurement, 1);
        assert_eq!(out.header.create_date_julian, 2_460_000.5);
        assert_eq!(out.header.universal_create_date_julian, 2_460_000.0);
        assert_eq!(
            out.header.model_space_extents_min,
            Vector3::new(10.0, 20.0, 0.0)
        );
        assert_eq!(
            out.header.model_space_extents_max,
            Vector3::new(30.0, 40.0, 0.0)
        );
    }

    /// Objects written out that keep an annotation scale by name, here a
    /// viewport at 1:50, give the new drawing that scale and the standard
    /// set, not that scale alone.
    #[test]
    fn written_objects_keep_their_scale_and_the_standard_scales() {
        use document::objects::{ObjectType, Scale};
        let mut doc = Document::new();
        doc.add_layout("Sheet").expect("unique layout");
        let at_50 =
            crate::scene::annotative::ensure_scale_object(&mut doc, &Scale::new("1:50", 1.0, 50.0));
        let mut viewport = document::entities::Viewport::new();
        viewport.id = 2;
        viewport.width = 100.0;
        viewport.height = 100.0;
        viewport.view_height = 5000.0;
        let viewport = doc
            .add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), "Sheet")
            .unwrap();
        doc.set_viewport_annotation_scale(viewport, at_50);

        let out = extract_entities_to_doc(&doc, &[viewport]).expect("selection extract should succeed");

        let names: Vec<&str> = out
            .objects
            .values()
            .filter_map(|object| match object {
                ObjectType::Scale(scale) => Some(scale.name.as_str()),
                _ => None,
            })
            .collect();
        assert!(names.contains(&"1:50"), "the viewport's 1:50 is written: {names:?}");
        assert!(names.contains(&"1:100"), "the standard scales are written too: {names:?}");
    }

    /// A block written in other units than its drawing's gets the standard
    /// scales of the units it is written in, as objects written the same way
    /// do.
    #[test]
    fn a_block_written_in_other_units_gets_their_standard_scales() {
        use crate::entities::ucs_xform::UcsXform;
        use document::objects::{ObjectType, Scale};

        let mut doc = Document::new();
        doc.header.insertion_units = 1;
        let at_50 =
            crate::scene::annotative::ensure_scale_object(&mut doc, &Scale::new("1:50", 1.0, 50.0));
        let mut note = document::entities::Text::new();
        note.value = "NOTE".to_string();
        let note = doc.add_entity(EntityType::Text(Box::new(note))).unwrap();
        assert!(crate::scene::annotative::create_annotation_context(&mut doc, note, at_50));
        let mut detail = document::tables::BlockRecord::new("DETAIL".to_string());
        detail.entity_handles.push(note);
        let _ = doc.block_records.add(detail);

        let scales = |out: &Document| -> Vec<(String, f64, f64)> {
            let mut scales: Vec<_> = out
                .objects
                .values()
                .filter_map(|object| match object {
                    ObjectType::Scale(scale) => {
                        Some((scale.name.clone(), scale.paper_units, scale.drawing_units))
                    }
                    _ => None,
                })
                .collect();
            scales.sort_by(|a, b| a.0.cmp(&b.0));
            scales
        };
        // Written in millimetres from a drawing in inches.
        let block = extract_block_to_doc(&doc, "DETAIL", 4).expect("block extract should succeed");
        let objects =
            extract_entities_to_doc_with_base(&doc, &[note], glam::DVec3::ZERO, 4, &UcsXform::identity())
                .expect("selection extract should succeed");

        assert_eq!(block.header.insertion_units, 4);
        assert!(
            scales(&block).iter().any(|(name, _, _)| name == "1:100"),
            "the block gets the scales of a drawing in millimetres: {:?}",
            scales(&block)
        );
        assert_eq!(
            scales(&block),
            scales(&objects),
            "the block gets the same scales as the objects written in millimetres"
        );
    }
}
