//! The values that a drawing gets in order before it is written, and those that
//! are put right after it is read.

use super::*;

/// Prepare a save copy of a document: stamp the target DXF version, sync the
/// current-style markers into their header handles / dictionary variables, and
/// bake missing dimension geometry blocks. The app-side half of the save
/// pipeline — it must run where the live document lives (the worker crate
/// cannot reach the app's style/dimension modules). It takes the copy by
/// value, so callers that already built one (`document_for_save`) pay no
/// second clone and the live document is never touched. Both
/// [`save_to_bytes`] and the web worker offload call this exactly once per
/// save, so there is one implementation of the preparation for every target.
pub fn prepare_document_for_save(mut doc: Document, version: document::DxfVersion) -> Document {
    let perf = crate::perf::enabled();
    doc.version = writable_version(version);
    for object in doc.objects.values_mut() {
        if let document::objects::ObjectType::Layout(layout) = object {
            if !layout.name.eq_ignore_ascii_case("Model")
                && crate::entities::layout_sheet::place_centred_window_sheet(layout)
            {
                layout.raw_plot_settings_codes = None;
            }
        }
    }
    // A drawing file numbers a layout's viewports in their order, and the
    // first is the sheet's own. A layout can hold viewports onto the model
    // and no sheet yet (a script, a plugin or an automation request added
    // them before the layout was first opened); written like that, the first
    // of them came back as the sheet and was sized to the page. Such a layout
    // gets its sheet in the copy that is saved.
    let without_sheet: Vec<String> = doc
        .objects
        .values()
        .filter_map(|object| match object {
            document::objects::ObjectType::Layout(layout)
                if !layout.name.eq_ignore_ascii_case("Model")
                    && crate::entities::layout_sheet::layout_sheet_viewport_handle(&doc, layout)
                        .is_null()
                    && doc.entities().any(|entity| {
                        matches!(
                            entity,
                            document::EntityType::Viewport(viewport)
                                if viewport.common.owner_handle == layout.block_record
                        )
                    }) =>
            {
                Some(layout.name.clone())
            }
            _ => None,
        })
        .collect();
    for layout in without_sheet {
        crate::entities::layout_sheet::ensure_layout_sheet_viewport(&mut doc, &layout);
    }
    give_paper_space_to_last_layout(&mut doc);
    list_layout_viewports(&mut doc);
    crate::entities::corridor_write::write_drawn(&mut doc);
    let styles_started = perf.then(iced_core::time::Instant::now);
    sync_current_styles_on_save(&mut doc);
    let styles_ms = crate::perf::elapsed_ms(styles_started);
    let dimensions_started = perf.then(iced_core::time::Instant::now);
    crate::entities::dimension::bake_dimension_blocks(&mut doc);
    place_dimension_pictures_in_ocs(&mut doc);
    let dimensions_ms = crate::perf::elapsed_ms(dimensions_started);
    let attributes_started = perf.then(iced_core::time::Instant::now);
    // The "block has attribute definitions" marker a DXF file writes for a
    // definition comes from this record flag alone, so every definition says
    // what its body actually holds before the copy is handed to the writers —
    // whichever route wrote the body: an editor session, a paste, an importer,
    // a programmatic add. An external reference is the exception: its body is
    // not in this drawing (the save copy strips what resolving it merged in,
    // and the writer never emits it), so its marker describes the file it came
    // from and has to be left as that file said it.
    let attributed: Vec<(String, bool)> = doc
        .block_records
        .iter()
        .filter(|record| {
            !(record.is_model_space()
                || record.is_paper_space()
                || record.flags.is_xref
                || record.flags.is_xref_overlay)
        })
        .map(|record| {
            (
                record.name.clone(),
                record.entity_handles.iter().any(|handle| {
                    matches!(
                        doc.get_entity(*handle),
                        Some(document::EntityType::AttributeDefinition(_))
                    )
                }),
            )
        })
        .collect();
    for (name, holds_definitions) in attributed {
        if let Some(record) = doc.block_records.get_mut(&name) {
            record.flags.has_attributes = holds_definitions;
        }
    }
    let attributes_ms = crate::perf::elapsed_ms(attributes_started);
    sync_text_columns(&mut doc);
    fill_justified_insertions(&mut doc);
    if perf {
        crate::perf_record!(
            "[perf] save-prepare styles={:.1} dimensions={:.1} attributes={:.1} entities={} objects={}",
            styles_ms,
            dimensions_ms,
            attributes_ms,
            doc.entities().count(),
            doc.objects.len(),
        );
    }
    doc
}

/// A layout lists its viewports, and a viewport missing from that list opens
/// switched off in other programs (#3514). Viewports a copy, a paste or an
/// undo put on a sheet went past the list, so every viewport the layout's
/// block holds is added to it, behind the ones listed. What is listed and no
/// longer there goes: files written before #5991 can hold such entries.
pub(super) fn list_layout_viewports(doc: &mut Document) {
    use document::objects::ObjectType;
    let lost: Vec<document::Handle> = doc
        .objects
        .values()
        .filter_map(|object| match object {
            ObjectType::Layout(layout) => Some(&layout.viewports),
            _ => None,
        })
        .flatten()
        .copied()
        .filter(|handle| doc.get_entity(*handle).is_none())
        .collect();
    ocs_model::entities::layout_sheet::sync_layout_viewports(doc, lost);
    let missing: Vec<(document::Handle, Vec<document::Handle>)> = doc
        .objects
        .iter()
        .filter_map(|(handle, object)| {
            let ObjectType::Layout(layout) = object else {
                return None;
            };
            if layout.name.eq_ignore_ascii_case("Model") {
                return None;
            }
            let unlisted: Vec<document::Handle> = doc
                .entities()
                .filter_map(|entity| match entity {
                    document::EntityType::Viewport(viewport)
                        if viewport.common.owner_handle == layout.block_record
                            && !layout.viewports.contains(&viewport.common.handle) =>
                    {
                        Some(viewport.common.handle)
                    }
                    _ => None,
                })
                .collect();
            (!unlisted.is_empty()).then_some((*handle, unlisted))
        })
        .collect();
    for (handle, unlisted) in missing {
        if let Some(ObjectType::Layout(layout)) = doc.objects.get_mut(&handle) {
            layout.viewports.extend(unlisted);
        }
    }
}

/// The columns of a text changed here are written the way it is drawn. A text
/// in one column, which is how an ordinary one may be stored, is wrapped at
/// that column by other readers: one whose box alone was changed (by a script,
/// say) takes its column along, and so does that of an attribute of several
/// lines. Columns of their own heights are counted by those heights, so that
/// none goes out without one; 0 sets no limit. A text left as a DWG file had it
/// goes out as it came.
pub(super) fn sync_text_columns(doc: &mut Document) {
    use crate::entities::mtext::{drop_stale_columns, is_column_left_behind, take_column_along};
    use crate::entities::text_support::clamp_mtext_column_count;
    let lacks_heights = |t: &document::MText| {
        let columns = &t.column_data;
        columns.column_type == 2 && !columns.auto_height && columns.heights.is_empty()
    };
    // An annotative attribute may have another box in each of its scales.
    let in_an_attribute = |text: &Option<Box<document::MText>>, annotative: bool| {
        !annotative && text.as_deref().is_some_and(is_column_left_behind)
    };
    let stale: Vec<document::Handle> = doc
        .entities()
        .filter(|entity| entity.common().raw_record.is_none())
        .filter(|entity| match entity {
            EntityType::MText(t) => is_column_left_behind(t) || lacks_heights(t),
            EntityType::AttributeDefinition(a) => {
                in_an_attribute(&a.embedded_mtext, a.flags.annotative)
            }
            EntityType::Insert(insert) => insert
                .attributes
                .iter()
                .any(|a| in_an_attribute(&a.embedded_mtext, a.flags.annotative)),
            _ => false,
        })
        .map(|entity| entity.common().handle)
        .collect();
    for handle in stale {
        match doc.get_entity_mut(handle) {
            Some(EntityType::MText(t)) => {
                if is_column_left_behind(t) {
                    take_column_along(t);
                }
                if lacks_heights(t) {
                    let columns = &mut t.column_data;
                    let count = clamp_mtext_column_count(columns.column_count);
                    columns.heights = vec![0.0; count as usize];
                }
            }
            Some(EntityType::AttributeDefinition(a)) => {
                if let Some(text) = &mut a.embedded_mtext {
                    take_column_along(text);
                }
            }
            Some(EntityType::Insert(insert)) => {
                for a in &mut insert.attributes {
                    if in_an_attribute(&a.embedded_mtext, a.flags.annotative) {
                        a.embedded_mtext.iter_mut().for_each(|text| take_column_along(text));
                    }
                }
            }
            _ => {}
        }
    }
    drop_stale_columns(doc);
}

/// The insertion point of every justified TEXT, ATTDEF and ATTRIB that still
/// holds its alignment point is filled in before the file is written. Both
/// save routes run it: the desktop save (`save_owned_as_version_inner`) and
/// the prepared copy of the web save (`prepare_document_for_save`) — the
/// desktop route had gone without it, so a centred text made here opened
/// left-aligned from its centre in other programs (#3845). So did a balloon that
/// an older version drew elsewhere than it stored it.
pub(super) fn fill_justified_insertions(doc: &mut Document) {
    sync_justified_text_insertion(doc);
    sync_justified_attribute_insertion(doc);
    crate::entities::multileader_block::store_places_as_drawn(doc);
}

/// A justified TEXT is drawn from its alignment point, but readers that do not
/// lay text out (viewers, DWG consumers) draw it from the insertion point,
/// which must be the left end of the baseline. Text placed here kept the
/// alignment point in both, so it showed left-aligned elsewhere (#3130).
/// Only that stale case is filled in; a computed insertion point is kept, and
/// an edit takes it along (`entities::text_start`).
pub(super) fn sync_justified_text_insertion(doc: &mut Document) {
    use document::entities::{TextHorizontalAlignment as HA, TextVerticalAlignment as VA};
    let stale: Vec<(document::Handle, [f64; 2])> = doc
        .entities()
        .filter_map(|entity| {
            let document::EntityType::Text(t) = entity else {
                return None;
            };
            if matches!(t.horizontal_alignment, HA::Aligned | HA::Fit)
                || matches!(
                    (t.horizontal_alignment, t.vertical_alignment),
                    (HA::Left, VA::Baseline)
                )
            {
                return None;
            }
            let a = t.alignment_point?;
            let same = (a.x - t.insertion_point.x).hypot(a.y - t.insertion_point.y) <= 1e-9;
            // Only a stale text is laid out: a drawing from another program
            // carries computed insertion points, and every save passes here.
            if !same {
                return None;
            }
            let origin = crate::entities::text::text_run_placement_at_scale(t, doc, 1.0).origin;
            let moved = (origin[0] - a.x).hypot(origin[1] - a.y) > 1e-9;
            (moved && origin.iter().all(|v| v.is_finite())).then_some((t.common.handle, origin))
        })
        .collect();
    for &(handle, [x, y]) in &stale {
        if let Some(document::EntityType::Text(t)) = doc.get_entity_mut(handle) {
            t.insertion_point.x = x;
            t.insertion_point.y = y;
        }
    }
    let filled: Vec<_> = stale.into_iter().map(|(handle, _)| handle).collect();
    crate::entities::text_start::start_every_scale(doc, &filled);
}

/// The text styles of `doc` as it resolves them, read from the document
/// itself. The per-thread styles the editor seeds are not there on a loader or
/// save worker thread, where every style would measure with the fallback font.
pub(super) struct ResolvedStyles {
    pub(super) named: rustc_hash::FxHashMap<String, crate::entities::text_support::ResolvedTextStyle>,
    /// What a style that is not there measures as.
    pub(super) missing: crate::entities::text_support::ResolvedTextStyle,
}

impl ResolvedStyles {
    pub(super) fn of(doc: &Document) -> Self {
        Self {
            named: doc
                .text_styles
                .iter()
                .map(|style| {
                    (
                        style.name.to_ascii_lowercase(),
                        crate::entities::text_support::resolve_text_style(&style.name, doc),
                    )
                })
                .collect(),
            missing: Default::default(),
        }
    }

    pub(super) fn get(&self, style: &str) -> &crate::entities::text_support::ResolvedTextStyle {
        let key = match style.trim() {
            "" => "standard".to_string(),
            name => name.to_ascii_lowercase(),
        };
        self.named.get(&key).unwrap_or(&self.missing)
    }
}

/// [`sync_justified_text_insertion`] for attributes: a justified ATTDEF or
/// ATTRIB made here (by a command or a plugin) can keep the alignment point
/// as its insertion point too. A DWG reader draws it from that point, so a
/// centred attribute shows shifted right of its place. Only that stale case
/// is filled in; a computed insertion point is kept.
///
/// The text is measured in its style as `doc` resolves it: the desktop save
/// runs on a worker thread, which never saw the styles the editor seeds for its
/// own thread, and would measure every style with the fallback font.
pub(super) fn sync_justified_attribute_insertion(doc: &mut Document) {
    use crate::entities::attribute::{
        attribute_text_start_in, definition_text_start_in, insertion_is_derived,
    };
    use document::types::Vector3;
    let styles = ResolvedStyles::of(doc);
    let same = |a: Vector3, b: Vector3| (a - b).length() <= 1e-9 * (1.0 + b.length());
    // The text is laid out only when the insertion point is still the
    // alignment point; a drawing from another program skips it.
    let fill = |insertion: Vector3, alignment: Vector3, start: &dyn Fn() -> Vector3| {
        if !same(insertion, alignment) {
            return None;
        }
        let start = start();
        (!same(start, alignment) && start.x.is_finite() && start.y.is_finite()).then_some(start)
    };
    let attribute_start = |a: &document::entities::AttributeEntity| {
        insertion_is_derived(a.horizontal_alignment, a.vertical_alignment, a.is_multiline)
            .then(|| {
                fill(a.insertion_point, a.alignment_point, &|| {
                    attribute_text_start_in(a, styles.get(&a.text_style))
                })
            })
            .flatten()
    };
    let definition_start = |a: &document::entities::AttributeDefinition| {
        insertion_is_derived(a.horizontal_alignment, a.vertical_alignment, a.is_multiline)
            .then(|| {
                fill(a.insertion_point, a.alignment_point, &|| {
                    definition_text_start_in(a, styles.get(&a.text_style))
                })
            })
            .flatten()
    };
    // Worked out on the shared document first; only what changes is then
    // taken mutably. An ATTRIB of an INSERT is found by its place in the list.
    let mut starts: Vec<(document::Handle, Option<usize>, Vector3)> = Vec::new();
    for entity in doc.entities() {
        match entity {
            EntityType::AttributeDefinition(a) => {
                if let Some(start) = definition_start(a) {
                    starts.push((a.common.handle, None, start));
                }
            }
            EntityType::AttributeEntity(a) => {
                if let Some(start) = attribute_start(a) {
                    starts.push((a.common.handle, None, start));
                }
            }
            EntityType::Insert(insert) => {
                for (index, a) in insert.attributes.iter().enumerate() {
                    if let Some(start) = attribute_start(a) {
                        starts.push((insert.common.handle, Some(index), start));
                    }
                }
            }
            _ => {}
        }
    }
    for &(handle, index, start) in &starts {
        match (doc.get_entity_mut(handle), index) {
            (Some(EntityType::AttributeDefinition(a)), None) => a.insertion_point = start,
            (Some(EntityType::AttributeEntity(a)), None) => a.insertion_point = start,
            (Some(EntityType::Insert(insert)), Some(index)) => {
                if let Some(a) = insert.attributes.get_mut(index) {
                    a.insertion_point = start;
                }
            }
            _ => {}
        }
    }
    let mut filled: Vec<_> = starts.into_iter().map(|(handle, ..)| handle).collect();
    filled.dedup();
    crate::entities::text_start::start_every_scale(doc, &filled);
}

// ── Post-load fixups ──────────────────────────────────────────────────────

/// Civil records kept as proxies become the records they stand for: a DXF has
/// no other form for them, and a program without the civil classes saves a
/// DWG so. As proxies they could not be read or added to (#6068).
pub fn take_back_civil_proxies(doc: &mut Document) {
    if let Err(error) = document::classes::aec::civil::adopt_proxies(doc) {
        log::warn!("civil proxies stay as they are: {error}");
    }
}

// Resolve the current text / dimension / multiline style from the handle the
// DWG header stores into the *name* the app reads. DXF stores these as names
// directly ($TEXTSTYLE / $DIMSTYLE / $CMLSTYLE), but DWG only stores handles,
// so without this the current-style markers (and any code keyed on the name)
// fall back to "Standard". Only overrides when the handle resolves, leaving the
// DXF-provided names intact.
pub fn fix_current_style_names(doc: &mut Document) {
    use document::objects::ObjectType;

    {
        // The style tables and the header are separate fields of the acadrust
        // document; borrow them through it, not through the whole Document.
        let doc: &mut document::CadDocument = &mut *doc;
        let h = doc.header.current_text_style_handle;
        if h.is_valid() {
            if let Some(name) = doc
                .text_styles
                .iter()
                .find(|s| s.handle == h)
                .map(|s| s.name.clone())
            {
                doc.header.current_text_style_name = name;
            }
        }
        let h = doc.header.current_dimstyle_handle;
        if h.is_valid() {
            if let Some(name) = doc
                .dim_styles
                .iter()
                .find(|s| s.handle == h)
                .map(|s| s.name.clone())
            {
                doc.header.current_dimstyle_name = name;
            }
        }
        let h = doc.header.current_multiline_style_handle;
        if h.is_valid() {
            if let Some(name) = doc.objects.values().find_map(|o| match o {
                ObjectType::MLineStyle(s) if s.handle == h => Some(s.name.clone()),
                _ => None,
            }) {
                doc.header.multiline_style = name;
            }
        }
    }

    // Current table / multileader style. DXF carries these as $CTABLESTYLE /
    // $CMLEADERSTYLE header vars (already read). DWG has no header field for
    // them — they live in the variable dictionary as DICTIONARYVAR entries
    // keyed "CTABLESTYLE" / "CMLEADERSTYLE". Resolve from there when present;
    // a missing entry simply leaves the existing value untouched.
    if let Some(v) = drawing_variable(doc, "CTABLESTYLE") {
        if !v.is_empty() {
            doc.header.current_table_style_name = v;
        }
    }
    if let Some(v) = drawing_variable(doc, "CMLEADERSTYLE") {
        if !v.is_empty() {
            doc.header.current_mleader_style_name = v;
        }
    }
    // The variables may carry the name in another case ("STANDARD"); the
    // current style is the record of that name, spelled as the record is.
    let record_name = |doc: &Document, table: bool, name: &str| {
        doc.objects.values().find_map(|o| match o {
            ObjectType::TableStyle(s) if table && s.name.eq_ignore_ascii_case(name) => {
                Some(s.name.clone())
            }
            ObjectType::MultiLeaderStyle(s) if !table && s.name.eq_ignore_ascii_case(name) => {
                Some(s.name.clone())
            }
            _ => None,
        })
    };
    if let Some(name) = record_name(doc, true, &doc.header.current_table_style_name) {
        doc.header.current_table_style_name = name;
    }
    if let Some(name) = record_name(doc, false, &doc.header.current_mleader_style_name) {
        doc.header.current_mleader_style_name = name;
    }
    reflect_current_annotation_scale(doc);
    reflect_sketch_settings(doc);
}

/// The current annotation scale lives in the variable dictionary as the name of
/// a scale record. The DWG reader brings it to the header; a DXF has no header
/// variable for it. A name the scale list does not hold is no scale to draw or
/// save at: the header goes back to 1:1.
pub(super) fn reflect_current_annotation_scale(doc: &mut Document) {
    use document::objects::ObjectType;

    let Some(name) = drawing_variable(doc, "CANNOSCALE") else {
        return;
    };
    let scale = crate::entities::annotative::scale_handle_by_name(doc, name.trim())
        .and_then(|handle| doc.objects.get(&handle));
    let (name, value) = match scale {
        Some(ObjectType::Scale(scale)) => (scale.name.clone(), scale.factor()),
        _ => ("1:1".to_string(), 1.0),
    };
    doc.header.current_annotation_scale = name;
    doc.header.annotation_scale_value = value;
}

pub(super) fn reflect_sketch_settings(doc: &mut Document) {
    let sketch_type = drawing_variable(doc, "SKPOLY")
        .and_then(|value| value.parse::<i16>().ok())
        .unwrap_or(doc.header.sketch_type)
        .clamp(0, 2);
    let increment = drawing_variable(doc, "SKETCHINC")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(doc.header.sketch_increment);
    let tolerance = drawing_variable(doc, "SKTOLERANCE")
        .and_then(|value| value.parse::<f64>().ok())
        .filter(|value| value.is_finite() && (0.0..=1.0).contains(value))
        .unwrap_or(doc.header.sketch_tolerance);
    doc.header.sketch_type = sketch_type;
    doc.header.sketch_increment = if increment.is_finite() && increment > 0.0 {
        increment
    } else {
        0.1
    };
    doc.header.sketch_tolerance = if tolerance.is_finite() {
        tolerance.clamp(0.0, 1.0)
    } else {
        0.5
    };
}

pub fn set_sketch_settings(
    doc: &mut Document,
    sketch_type: i16,
    increment: f64,
    tolerance: f64,
) {
    let sketch_type = sketch_type.clamp(0, 2);
    let increment = if increment.is_finite() && increment > 0.0 {
        increment
    } else {
        0.1
    };
    let tolerance = if tolerance.is_finite() {
        tolerance.clamp(0.0, 1.0)
    } else {
        0.5
    };
    doc.header.sketch_type = sketch_type;
    doc.header.sketch_increment = increment;
    doc.header.sketch_tolerance = tolerance;
    set_drawing_variable(doc, "SKPOLY", &sketch_type.to_string());
    set_drawing_variable(doc, "SKETCHINC", &increment.to_string());
    set_drawing_variable(doc, "SKTOLERANCE", &tolerance.to_string());
}

/// Materialise the current-style choices into their format-specific storage
/// before saving, treating the current-style *names* as the single source of
/// truth:
///
/// * text / dim / multiline live in the DWG header as **handles** — the writer
///   keeps a stored handle if it's still valid and otherwise falls back to
///   "Standard", so a Set Current change (which only updates the name) would be
///   lost. Re-resolve the handle from the name here so the change persists.
/// * table / multileader live in the **variable dictionary** (DICTIONARYVAR).
///
/// DXF additionally writes its own header vars from the names, so this keeps
/// every representation consistent.
pub(super) fn sync_current_styles_on_save(doc: &mut Document) {
    use document::objects::ObjectType;

    // The renderer uses a closed filled arrow when a referenced block is
    // missing. Persist that same default instead of a dangling hard pointer:
    // Rhino otherwise drops every dimension using the affected DIMSTYLE.
    let block_handles: rustc_hash::FxHashSet<_> = doc
        .block_records
        .iter()
        .map(|record| record.handle)
        .collect();
    for style in doc.dim_styles.iter_mut() {
        for handle in [
            &mut style.dimblk,
            &mut style.dimblk1,
            &mut style.dimblk2,
            &mut style.dimldrblk,
        ] {
            if !handle.is_null() && !block_handles.contains(handle) {
                *handle = document::Handle::NULL;
            }
        }
    }

    let th = doc
        .text_styles
        .get(&doc.header.current_text_style_name)
        .map(|s| s.handle);
    if let Some(h) = th {
        doc.header.current_text_style_handle = h;
    }
    let dh = doc
        .dim_styles
        .get(&doc.header.current_dimstyle_name)
        .map(|s| s.handle);
    if let Some(h) = dh {
        doc.header.current_dimstyle_handle = h;
    }
    let mname = doc.header.multiline_style.clone();
    let mh = doc.objects.values().find_map(|o| match o {
        ObjectType::MLineStyle(s) if s.name.eq_ignore_ascii_case(&mname) => Some(s.handle),
        _ => None,
    });
    if let Some(h) = mh {
        doc.header.current_multiline_style_handle = h;
    }

    let table = doc.header.current_table_style_name.clone();
    let mleader = doc.header.current_mleader_style_name.clone();
    set_drawing_variable(doc, "CTABLESTYLE", &table);
    set_drawing_variable(doc, "CMLEADERSTYLE", &mleader);
    let annotation = doc.header.current_annotation_scale.clone();
    set_drawing_variable(doc, "CANNOSCALE", &annotation);
    let sketch_type = doc.header.sketch_type;
    let increment = doc.header.sketch_increment;
    let tolerance = doc.header.sketch_tolerance;
    set_sketch_settings(doc, sketch_type, increment, tolerance);
    drop_loaded_text_style_font_xdata(doc);
}

/// A text style's TrueType family and flags live in its `ACAD` xdata record,
/// which the writer builds from the style itself. A DXF read also keeps the
/// record it loaded, so writing that copy too would save a stale second
/// family, and after a switch to a stroke font, a family the style no longer
/// has. Drop the loaded copy when it holds only the font (family + flags).
pub(super) fn drop_loaded_text_style_font_xdata(doc: &mut Document) {
    use document::xdata::XDataValue;
    let handles: Vec<_> = doc.text_styles.iter().map(|style| style.handle).collect();
    for handle in handles {
        let Some(xdata) = doc.object_xdata.get_mut(&handle) else {
            continue;
        };
        let font_only = xdata.get_record("ACAD").is_some_and(|record| {
            matches!(
                record.values.as_slice(),
                [XDataValue::String(_)] | [XDataValue::String(_), XDataValue::Integer32(_)]
            )
        });
        if font_only {
            xdata.remove_record("ACAD");
            if xdata.is_empty() {
                doc.object_xdata.remove(&handle);
            }
        }
    }
}

/// Recovery runs the codec's repair and reports what it did, and what it
/// left, through the drawing's notifications.
pub fn repair_drawing(doc: &mut Document) {
    let repair = doc.repair();
    for action in &repair.actions {
        doc.notifications.notify(
            document::notification::NotificationType::Warning,
            format!("Recovery repair: {action:?}"),
        );
    }
    for issue in &repair.unresolved {
        doc.notifications.notify(
            document::notification::NotificationType::Warning,
            format!("Recovery left unresolved: {}", issue.message),
        );
    }
}

/// The picture block of a dimension whose normal is not +Z is stored in the
/// dimension's OCS and drawn through that plane (with the dimension's
/// insertion point, rotation and scale). Pictures are kept in world
/// coordinates with no placement once open, so each such picture gets its
/// placement folded into its members. A picture several dimensions share is
/// moved once.
pub fn place_dimension_pictures_in_world(doc: &mut Document) {
    move_tilted_dimension_pictures(doc, |base| {
        let mut insert = crate::entities::block_ref::dimension_picture_insert(base, String::new());
        insert.insert_point = base.insertion_point;
        insert.normal = base.normal;
        insert.get_transform()
    });
}

/// The inverse of [`place_dimension_pictures_in_world`] for a save copy: the
/// picture of a dimension whose normal is not +Z goes back into the
/// dimension's OCS, as the file formats keep it.
pub fn place_dimension_pictures_in_ocs(doc: &mut Document) {
    move_tilted_dimension_pictures(doc, |base| {
        let ((xx, xy, xz), (yx, yy, yz)) =
            crate::entities::transform::ocs_axes((base.normal.x, base.normal.y, base.normal.z));
        let plane = crate::entities::transform::WorkingPlane::new(
            glam::DVec3::ZERO,
            glam::DVec3::new(xx, xy, xz),
            glam::DVec3::new(yx, yy, yz),
        );
        crate::entities::block_ref::dimension_picture_insert(base, String::new())
            .get_transform()
            .then(&plane.to_local_transform())
    });
}

/// Moves the members of each picture block of a dimension whose normal is
/// not +Z by `placement(dimension)`, and clears those dimensions' picture
/// placements.
pub(super) fn move_tilted_dimension_pictures(
    doc: &mut Document,
    placement: impl Fn(&document::entities::dimension::DimensionBase) -> document::types::Transform,
) {
    let mut dimensions = Vec::new();
    let mut pictures: Vec<(String, document::types::Transform)> = Vec::new();
    for entity in doc.entities() {
        let EntityType::Dimension(dimension) = entity else {
            continue;
        };
        let base = dimension.base();
        let normal = base.normal;
        let name = base.block_name.trim();
        if name.is_empty() || (normal.x.abs() < 1e-12 && normal.y.abs() < 1e-12 && normal.z > 0.0) {
            continue;
        }
        dimensions.push(base.common.handle);
        if !pictures.iter().any(|(seen, _)| seen.eq_ignore_ascii_case(name)) {
            pictures.push((name.to_string(), placement(base)));
        }
    }
    for (name, transform) in pictures {
        let Some(record) = doc.block_records.get(&name) else {
            continue;
        };
        let members = record.entity_handles.clone();
        let transform = crate::entities::transform::EntityTransform::Affine(transform);
        for handle in members {
            if let Some(member) = doc.get_entity_mut(handle) {
                crate::entities::dispatch::apply_transform(member, &transform);
            }
        }
    }
    for handle in dimensions {
        if let Some(entity) = doc.get_entity_mut(handle) {
            crate::entities::dimension::clear_dim_picture_placement(entity);
        }
    }
}

/// Dimensions an older build rotated kept the rotation twice: in their
/// picture block's geometry and again as the picture's insertion rotation
/// (DXF 54), so the picture drew turned about the origin, away from the
/// dimension. A picture that lies at the definition point as stored, and
/// far from it once placed, drops its placement.
pub fn fix_double_placed_dimension_pictures(doc: &mut Document) {
    let mut doubled = Vec::new();
    for entity in doc.entities() {
        let EntityType::Dimension(dimension) = entity else {
            continue;
        };
        let base = dimension.base();
        let Some(placement) = crate::entities::dimension::dimension_picture_placement(base) else {
            continue;
        };
        let Some(record) = doc.block_records.get(&base.block_name) else {
            continue;
        };
        let target = base.definition_point;
        // The picture's lines (a point as a zero-length one).
        let segments: Vec<[document::types::Vector3; 2]> = record
            .entity_handles
            .iter()
            .filter_map(|handle| match doc.get_entity(*handle) {
                Some(EntityType::Line(line)) => Some([line.start, line.end]),
                Some(EntityType::Point(point)) => Some([point.location, point.location]),
                _ => None,
            })
            .collect();
        // The picture's nearest approach to the definition point.
        let gap = |placed: bool| {
            segments
                .iter()
                .map(|[a, b]| {
                    let (a, b) = if placed {
                        (placement.apply(*a), placement.apply(*b))
                    } else {
                        (*a, *b)
                    };
                    let along = b - a;
                    let length = along.dot(&along);
                    let t = if length > 0.0 {
                        ((target - a).dot(&along) / length).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    (a + along * t).distance(&target)
                })
                .fold(f64::INFINITY, f64::min)
        };
        let (stored, placed) = (gap(false), gap(true));
        if stored.is_finite() && stored * 10.0 < placed {
            doubled.push(base.common.handle);
        }
    }
    for handle in doubled {
        if let Some(entity) = doc.get_entity_mut(handle) {
            crate::entities::dimension::clear_dim_picture_placement(entity);
        }
    }
}

/// document's ViewportStatusFlags::from_bits() maps bit 0 → is_on and bit 15 → locked,
/// but the real DXF/DWG spec uses bit 15 (0x8000) → viewport on and bit 14 (0x4000) → locked.
/// Files from AutoCAD and other tools always set bit 15 for active viewports, leaving bit 0
/// clear, so document reads every such viewport as off.  Correct that here after loading.
pub fn fix_viewport_status_flags(doc: &mut Document) {
    // If bit 0 is not set but bit 15 is, this is an external-format viewport:
    // treat bit 15 as "on" and bit 14 as "locked". Only those viewports are
    // borrowed mutably, which keeps every other entity's verbatim record.
    let fix: Vec<_> = doc
        .entities()
        .filter_map(|e| match e {
            EntityType::Viewport(vp) => Some((vp.common.handle, vp.status.to_bits())),
            _ => None,
        })
        .filter(|(_, bits)| (bits & 0x0001) == 0 && (bits & 0x8000) != 0)
        .collect();
    for (handle, bits) in fix {
        if let Some(EntityType::Viewport(vp)) = doc.get_entity_mut(handle) {
            vp.turn_on();
            vp.status.locked = (bits & 0x4000) != 0;
        }
    }
}

/// A DWG of release 2000 or older stores no list of a layout's viewports, so
/// its layouts open with none listed, and the first viewport added to one
/// (as `MVIEW` adds one) would head the list and be taken for its sheet.
/// List the viewports each such layout's block holds, in the block's order,
/// as reading a DXF does.
pub fn fix_empty_layout_viewport_lists(doc: &mut Document) {
    use document::objects::ObjectType;
    let lists: Vec<(document::Handle, Vec<document::Handle>)> = doc
        .objects
        .iter()
        .filter_map(|(handle, object)| {
            let ObjectType::Layout(layout) = object else {
                return None;
            };
            if !layout.viewports.is_empty() || layout.name.eq_ignore_ascii_case("Model") {
                return None;
            }
            let block = doc
                .block_records
                .iter()
                .find(|block| block.handle == layout.block_record)?;
            let viewports: Vec<document::Handle> = block
                .entity_handles
                .iter()
                .copied()
                .filter(|entity| matches!(doc.get_entity(*entity), Some(EntityType::Viewport(_))))
                .collect();
            (!viewports.is_empty()).then_some((*handle, viewports))
        })
        .collect();
    for (handle, viewports) in lists {
        if let Some(ObjectType::Layout(layout)) = doc.objects.get_mut(&handle) {
            layout.viewports = viewports;
        }
    }
}

/// Recover integer-valued AcDbPlotSettings fields that document can leave at
/// their defaults when a DXF writer right-aligns the value with leading spaces.
/// The raw pairs are preserved on Layout, so trim and parse those authoritative
/// values after loading. In particular, losing code 73 turns a 90°/270° sheet
/// back to 0° and makes a landscape layout render as portrait (#505).
/// A justified ATTDEF or ATTRIB keeps its text at its alignment point (DXF
/// group 11); the insertion point (group 10) is derived from it and the
/// text's size. A DXF may carry a stale group 10, which readers of DXF
/// ignore but readers of DWG draw from, so it is recomputed on reading a
/// DXF and a DWG written from it places the attribute where the DXF did
/// (#2728).
pub fn fix_dxf_attribute_insertion(doc: &mut Document) {
    use crate::entities::attribute::{
        attribute_text_start_in, definition_text_start_in, insertion_is_derived,
    };
    // Measured with the fonts the drawing's styles name: the loader runs on
    // a thread the editor never seeded, and the fallback font moved every
    // justified attribute of a drawing (#5267).
    let styles = ResolvedStyles::of(doc);
    // A point within a thousandth of the text height is the same point,
    // measured in another program's arithmetic: it stays as stored.
    let stale = |stored: document::types::Vector3,
                 derived: document::types::Vector3,
                 height: f64| {
        (stored - derived).length() > 1e-3 * height.abs() + 1e-9 * (1.0 + derived.length())
    };
    let attribute_start = |a: &document::entities::AttributeEntity| {
        insertion_is_derived(a.horizontal_alignment, a.vertical_alignment, a.is_multiline)
            .then(|| attribute_text_start_in(a, styles.get(&a.text_style)))
            .filter(|start| stale(a.insertion_point, *start, a.height))
    };
    let definition_text_start = |a: &document::entities::AttributeDefinition| {
        definition_text_start_in(a, styles.get(&a.text_style))
    };
    // Only what changes is written back: an entity taken mutably loses the
    // record it was read from.
    let handles: Vec<document::Handle> = doc
        .entities()
        .filter(|e| match e {
            EntityType::AttributeDefinition(a) => {
                insertion_is_derived(a.horizontal_alignment, a.vertical_alignment, a.is_multiline)
                    && stale(a.insertion_point, definition_text_start(a), a.height)
            }
            EntityType::AttributeEntity(a) => attribute_start(a).is_some(),
            EntityType::Insert(insert) => insert
                .attributes
                .iter()
                .any(|a| attribute_start(a).is_some()),
            _ => false,
        })
        .map(|e| e.common().handle)
        .collect();
    for handle in handles {
        match doc.get_entity_mut(handle) {
            Some(EntityType::AttributeDefinition(a)) => {
                a.insertion_point = definition_text_start(a)
            }
            Some(EntityType::AttributeEntity(a)) => {
                if let Some(start) = attribute_start(a) {
                    a.insertion_point = start;
                }
            }
            Some(EntityType::Insert(insert)) => {
                for a in &mut insert.attributes {
                    if let Some(start) = attribute_start(a) {
                        a.insertion_point = start;
                    }
                }
            }
            _ => {}
        }
    }
}

pub fn fix_dxf_layout_plot_settings(doc: &mut Document) {
    use document::objects::{ObjectType, PlotFlags};

    for object in doc.objects.values_mut() {
        let ObjectType::Layout(layout) = object else {
            continue;
        };
        let Some(codes) = layout.raw_plot_settings_codes.as_ref() else {
            continue;
        };

        for (code, value) in codes {
            match *code {
                70 => {
                    if let Ok(value) = value.trim().parse::<i32>() {
                        layout.plot_flags = PlotFlags::from_bits(value);
                    }
                }
                72 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.plot_paper_units = value;
                    }
                }
                73 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.plot_rotation = value;
                    }
                }
                74 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.plot_type = value;
                    }
                }
                75 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.plot_scale_type = value;
                    }
                }
                76 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.shade_plot_mode = value;
                    }
                }
                77 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.shade_plot_resolution = value;
                    }
                }
                78 => {
                    if let Ok(value) = value.trim().parse::<i16>() {
                        layout.shade_plot_dpi = value;
                    }
                }
                _ => {}
            }
        }
    }
}
