//! Dynamic blocks for scripts: the objects behind a definition (`entget`, `dictsearch`) and
//! the values chosen for one insert.

use super::block_objects::{edit_snapshot, host_document, pass_uncommitted_handles};
use crate::context::{active_interactive, with_host};
use lisp_cad::bridge::{DxfValue, DynamicProperty};
use ocs_plugin_api::host::codec::entities::{CellValue, Insert};
use ocs_plugin_api::host::codec::objects::{
    BlockEvalValue, BlockEvaluationGraph, BlockVisibilityParameter, Dictionary, DictionaryVariable,
    DynamicBlockData, Field, FieldList, Group, ImageDefinition, Layout, MLineStyle,
    MultiLeaderStyle, ObjectType, Scale, TableStyle, UnderlayDefinition,
};
use ocs_plugin_api::host::codec::tables::BlockRecord;
use ocs_plugin_api::host::codec::types::Color;
use ocs_plugin_api::host::{Document as CadDocument, EntityType, Handle, TableOperation};

type Groups = Vec<(i16, DxfValue)>;

fn text(code: i16, value: &str) -> (i16, DxfValue) {
    (code, DxfValue::Str(value.to_string()))
}

fn int(code: i16, value: impl Into<i64>) -> (i16, DxfValue) {
    (code, DxfValue::Int(value.into()))
}

fn link(code: i16, handle: Handle) -> (i16, DxfValue) {
    (code, DxfValue::Handle(handle.value()))
}

fn count(code: i16, len: usize) -> (i16, DxfValue) {
    (code, DxfValue::Int(len as i64))
}

/// A `{NAME` ... `}` group; nothing when it has no members.
fn group(list: &mut Groups, name: &str, code: i16, handles: &[Handle]) {
    if !handles.is_empty() {
        list.push(text(102, name));
        list.extend(handles.iter().map(|h| link(code, *h)));
        list.push(text(102, "}"));
    }
}

fn start(kind: &str, handle: Handle, owner: Handle, reactors: &[Handle]) -> Groups {
    let mut list = vec![link(-1, handle), text(0, kind)];
    group(&mut list, "{ACAD_REACTORS", 330, reactors);
    list.extend([link(330, owner), link(5, handle)]);
    list
}

/// `entget` of an object that is not drawn. `None`: there is no such object, or its kind is
/// not given to scripts.
pub(super) fn object_to_dxf(doc: &CadDocument, handle: u64) -> Option<Groups> {
    let handle = Handle::new(handle);
    if handle.is_null() {
        return None;
    }
    match doc.objects.get(&handle) {
        Some(ObjectType::Dictionary(d)) => Some(dictionary(handle, d)),
        Some(ObjectType::XRecord(x)) => Some(super::xrecord_entries_to_dxf(
            handle.value(),
            x.owner.value(),
            &x.entries,
        )),
        Some(ObjectType::Group(g)) => Some(group_object(handle, g, doc.object_reactors(handle))),
        Some(ObjectType::Layout(l)) => Some(layout(handle, l)),
        Some(ObjectType::ImageDefinition(d)) => {
            Some(image_definition(handle, d, doc.object_reactors(handle)))
        }
        Some(ObjectType::UnderlayDefinition(d)) => {
            Some(underlay_definition(handle, d, doc.object_reactors(handle)))
        }
        Some(ObjectType::Scale(s)) => Some(scale_object(handle, s, doc.object_reactors(handle))),
        Some(ObjectType::MultiLeaderStyle(s)) => {
            Some(mleader_style(handle, s, doc.object_reactors(handle)))
        }
        Some(ObjectType::Field(f)) => Some(field_object(handle, f, doc.object_reactors(handle))),
        Some(ObjectType::FieldList(fl)) => {
            Some(field_list(handle, fl, doc.object_reactors(handle)))
        }
        Some(ObjectType::DictionaryVariable(v)) => {
            Some(dictionary_variable(handle, v, doc.object_reactors(handle)))
        }
        Some(ObjectType::TableStyle(s)) => {
            Some(table_style(handle, s, doc.object_reactors(handle)))
        }
        Some(ObjectType::MLineStyle(s)) => {
            Some(mline_style(handle, s, doc.object_reactors(handle)))
        }
        Some(ObjectType::PlaceHolder(p)) => {
            Some(start("ACDBPLACEHOLDER", handle, p.owner, doc.object_reactors(handle)))
        }
        Some(ObjectType::BlockVisibilityParameter(p)) => {
            Some(visibility(handle, p, doc.object_reactors(handle)))
        }
        Some(ObjectType::DynamicBlock(o)) => match &o.data {
            DynamicBlockData::VisibilityParameter(p) => Some(visibility(handle, p, &o.reactors)),
            data => {
                let mut list = start(&o.dxf_name, handle, o.owner, &o.reactors);
                if let DynamicBlockData::EvaluationGraph(graph) = data {
                    // Its handle comes before the reactors.
                    list[2..].rotate_right(1);
                    push_graph(&mut list, graph);
                }
                Some(list)
            }
        },
        Some(_) => None,
        None => doc
            .block_records
            .iter()
            .find(|r| r.handle == handle)
            .map(|r| block_record(doc, r)),
    }
}

/// The entries of a dictionary of the drawing. `None`: the handle is not a dictionary.
pub(super) fn entries(doc: &CadDocument, handle: u64) -> Option<Vec<(String, u64)>> {
    match doc.objects.get(&Handle::new(handle))? {
        ObjectType::Dictionary(d) => Some(
            d.entries
                .iter()
                .map(|(key, h)| (key.clone(), h.value()))
                .collect(),
        ),
        _ => None,
    }
}

pub(super) fn extension_dictionary(doc: &CadDocument, owner: u64) -> Option<u64> {
    let found = doc.extension_dictionary_handle(Handle::new(owner))?;
    matches!(doc.objects.get(&found), Some(ObjectType::Dictionary(_))).then(|| found.value())
}

fn real(code: i16, value: f64) -> (i16, DxfValue) {
    (code, DxfValue::Real(value))
}

fn point(code: i16, (x, y, z): (f64, f64, f64)) -> (i16, DxfValue) {
    (code, DxfValue::Point([x, y, z]))
}

fn group_object(handle: Handle, g: &Group, reactors: &[Handle]) -> Groups {
    let mut list = start("GROUP", handle, g.owner, reactors);
    list.push(text(100, "AcDbGroup"));
    list.push(text(300, &g.description));
    list.push(int(70, g.unnamed));
    list.push(int(71, g.selectable));
    list.extend(g.entities.iter().map(|h| link(340, *h)));
    list
}

fn flag(code: i16, on: bool) -> (i16, DxfValue) {
    int(code, on)
}

/// A color as the 32-bit word of the newer styles.
fn color_word(code: i16, color: Color) -> (i16, DxfValue) {
    let word = match color {
        Color::ByLayer => 0xC000_0000_u32,
        Color::ByBlock => 0xC100_0000,
        Color::Rgb { r, g, b } => {
            0xC200_0000 | u32::from(r) << 16 | u32::from(g) << 8 | u32::from(b)
        }
        Color::Index(index) => 0xC300_0000 | u32::from(index),
        Color::None => 0xC800_0000,
    };
    int(code, word as i32)
}

/// A color as its index, a true color with its value behind it.
fn color_index(list: &mut Groups, code: i16, true_code: i16, color: Color) {
    let index = match color {
        Color::ByLayer => 256,
        Color::None => 257,
        Color::ByBlock => 0,
        Color::Index(index) => i64::from(index),
        Color::Rgb { .. } => i64::from(color.approximate_index()),
    };
    list.push(int(code, index));
    if let Some(value) = color.to_true_color_value() {
        list.push(int(true_code, value));
    }
}

/// A link that the file leaves out when it leads nowhere.
fn optional_link(list: &mut Groups, code: i16, handle: Option<Handle>) {
    list.extend(handle.filter(|h| !h.is_null()).map(|h| link(code, h)));
}

fn image_definition(handle: Handle, d: &ImageDefinition, reactors: &[Handle]) -> Groups {
    let mut list = start("IMAGEDEF", handle, d.owner, reactors);
    list.extend([
        text(100, "AcDbRasterImageDef"),
        int(90, d.class_version),
        text(1, &d.file_name),
        point(10, (f64::from(d.size_in_pixels.0), f64::from(d.size_in_pixels.1), 0.0)),
        point(11, (d.pixel_size.0, d.pixel_size.1, 0.0)),
        flag(280, d.is_loaded),
        int(281, d.resolution_unit.to_code()),
    ]);
    list
}

fn underlay_definition(handle: Handle, d: &UnderlayDefinition, reactors: &[Handle]) -> Groups {
    let mut list = start(d.entity_name(), handle, d.owner_handle, reactors);
    list.extend([
        text(100, "AcDbUnderlayDefinition"),
        text(1, &d.file_path),
        text(2, &d.page_name),
    ]);
    list
}

fn scale_object(handle: Handle, s: &Scale, reactors: &[Handle]) -> Groups {
    let mut list = start("SCALE", handle, s.owner_handle, reactors);
    list.extend([
        text(100, "AcDbScale"),
        int(70, 0),
        text(300, &s.name),
        real(140, s.paper_units),
        real(141, s.drawing_units),
        flag(290, s.is_unit_scale),
    ]);
    list
}

fn mleader_style(handle: Handle, s: &MultiLeaderStyle, reactors: &[Handle]) -> Groups {
    let mut list = start("MLEADERSTYLE", handle, s.owner_handle, reactors);
    list.extend([
        text(100, "AcDbMLeaderStyle"),
        int(179, 2),
        int(170, s.content_type as i16),
        int(171, s.multileader_draw_order as i16),
        int(172, s.leader_draw_order as i16),
        int(90, s.max_leader_points),
        real(40, s.first_segment_angle),
        real(41, s.second_segment_angle),
        int(173, s.path_type as i16),
        color_word(91, s.line_color),
    ]);
    optional_link(&mut list, 340, s.line_type_handle);
    list.extend([
        int(92, s.line_weight.value()),
        flag(290, s.enable_landing),
        real(42, s.landing_gap),
        flag(291, s.enable_dogleg),
        real(43, s.landing_distance),
        text(3, &s.description),
    ]);
    optional_link(&mut list, 341, s.arrowhead_handle);
    list.extend([real(44, s.arrowhead_size), text(300, &s.default_text)]);
    optional_link(&mut list, 342, s.text_style_handle);
    list.extend([
        int(174, s.text_left_attachment as i16),
        int(178, s.text_right_attachment as i16),
        int(175, s.text_angle_type as i16),
        int(176, s.text_alignment as i16),
        color_word(93, s.text_color),
        real(45, s.text_height),
        flag(292, s.text_frame),
        flag(297, s.text_always_left),
        real(46, s.align_space),
    ]);
    optional_link(&mut list, 343, s.block_content_handle);
    list.extend([
        color_word(94, s.block_content_color),
        real(47, s.block_content_scale_x),
        real(49, s.block_content_scale_y),
        real(140, s.block_content_scale_z),
        flag(293, s.enable_block_scale),
        real(141, s.block_content_rotation),
        flag(294, s.enable_block_rotation),
        int(177, s.block_content_connection as i16),
        real(142, s.scale_factor),
        flag(295, s.property_changed),
        flag(296, s.is_annotative),
        real(143, s.break_gap_size),
        int(271, s.text_attachment_direction as i16),
        int(272, s.text_bottom_attachment as i16),
        int(273, s.text_top_attachment as i16),
        flag(298, s.unknown_flag_298),
    ]);
    list
}

/// A value a field holds, up to the mark that ends it.
fn field_value(list: &mut Groups, value: &CellValue) {
    let kind = value.type_code();
    list.extend([int(93, value.flags), int(90, kind)]);
    if value.flags & 1 == 0 {
        match kind {
            0 | 1 => list.push(int(91, value.numeric_value as i32)),
            2 => list.push(real(140, value.numeric_value)),
            4 | 0x200 => list.push(text(1, &value.text)),
            0x10 => list.push(point(11, (value.point_value.x, value.point_value.y, 0.0))),
            0x20 => {
                let at = value.point_value;
                list.push(point(11, (at.x, at.y, at.z)));
            }
            0x40 => list.push(link(330, value.handle_value.unwrap_or(Handle::NULL))),
            _ => {}
        }
    }
    let unit = value.unit_type_code();
    list.extend([int(94, unit), text(300, &value.format)]);
    if unit != 12 {
        list.push(text(302, &value.formatted_value));
    }
    list.push(text(304, "ACVALUE_END"));
}

fn field_object(handle: Handle, f: &Field, reactors: &[Handle]) -> Groups {
    let mut list = start("FIELD", handle, f.owner, reactors);
    list.extend([
        text(100, "AcDbField"),
        text(1, &f.evaluator_id),
        text(2, &f.code),
        count(90, f.child_fields.len()),
    ]);
    list.extend(f.child_fields.iter().map(|h| link(360, *h)));
    list.push(count(97, f.referenced_objects.len()));
    list.extend(f.referenced_objects.iter().map(|h| link(331, *h)));
    list.extend([
        int(91, f.evaluation_option),
        int(92, f.filing_option),
        int(94, f.state),
        int(95, f.evaluation_status),
        int(96, f.evaluation_error_code),
        text(300, &f.evaluation_error_message),
        count(93, f.child_values.len()),
    ]);
    for child in &f.child_values {
        list.push(text(6, &child.key));
        field_value(&mut list, &child.value);
    }
    list.push(text(7, "ACFD_FIELD_VALUE"));
    field_value(&mut list, &f.value);
    list.extend([text(301, &f.value_string), int(98, f.value_string_length)]);
    list
}

fn field_list(handle: Handle, fl: &FieldList, reactors: &[Handle]) -> Groups {
    let mut list = start("FIELDLIST", handle, fl.owner, reactors);
    list.extend([text(100, "AcDbIdSet"), count(90, fl.fields.len())]);
    list.extend(fl.fields.iter().map(|h| link(330, *h)));
    list.push(text(100, "AcDbFieldList"));
    list
}

fn dictionary_variable(handle: Handle, v: &DictionaryVariable, reactors: &[Handle]) -> Groups {
    let mut list = start("DICTIONARYVAR", handle, v.owner_handle, reactors);
    list.extend([
        text(100, "DictionaryVariables"),
        int(280, i64::from(v.schema_number)),
        text(1, &v.value),
    ]);
    list
}

fn table_style(handle: Handle, s: &TableStyle, reactors: &[Handle]) -> Groups {
    let mut list = start("TABLESTYLE", handle, s.owner_handle, reactors);
    // The named cell styles describe the style when it has them.
    let mut rows = s.clone();
    if !rows.modern_overrides.is_empty() {
        rows.sync_rows_from_cell_styles();
    }
    list.extend([
        text(100, "AcDbTableStyle"),
        int(280, s.version),
        text(3, &s.description),
        int(70, s.flow_direction as i16),
        int(71, s.flags.bits()),
        real(40, s.horizontal_margin),
        real(41, s.vertical_margin),
        flag(280, !s.has_title_row()),
        flag(281, !s.has_header_row()),
    ]);
    for row in [&rows.data_row_style, &rows.title_row_style, &rows.header_row_style] {
        if !row.text_style_name.is_empty() {
            list.push(text(7, &row.text_style_name));
        }
        list.extend([real(140, row.text_height), int(170, row.alignment as i16)]);
        color_index(&mut list, 62, 420, row.text_color);
        color_index(&mut list, 63, 421, row.fill_color);
        list.extend([
            flag(283, row.fill_enabled),
            int(90, row.data_type),
            int(91, row.unit_type),
            text(1, &row.format_string),
        ]);
        let borders = [
            &row.top_border,
            &row.horizontal_inside_border,
            &row.bottom_border,
            &row.left_border,
            &row.vertical_inside_border,
            &row.right_border,
        ];
        for (at, border) in (0..).zip(borders) {
            list.push(int(274 + at, border.line_weight.as_i16()));
            list.push(flag(284 + at, !border.is_invisible));
            color_index(&mut list, 64 + at, 422 + at, border.color);
        }
    }
    list
}

fn mline_style(handle: Handle, s: &MLineStyle, reactors: &[Handle]) -> Groups {
    let mut list = start("MLINESTYLE", handle, s.owner, reactors);
    list.extend([
        text(100, "AcDbMlineStyle"),
        text(2, &s.name),
        int(70, s.flags.to_bits() as i16),
        text(3, &s.description),
    ]);
    color_index(&mut list, 62, 420, s.fill_color);
    list.extend([
        real(51, s.start_angle),
        real(52, s.end_angle),
        count(71, s.element_count()),
    ]);
    for element in s.iter() {
        list.push(real(49, element.offset));
        color_index(&mut list, 62, 420, element.color);
        list.push(text(6, &element.linetype));
    }
    list
}

/// A layout: its page setup, then the layout itself (name, tab order, limits, UCS).
fn layout(handle: Handle, l: &Layout) -> Groups {
    let mut list = start("LAYOUT", handle, l.owner, &l.reactors);
    list.extend([
        text(100, "AcDbPlotSettings"),
        text(1, &l.plot_page_name),
        text(2, &l.plot_printer_name),
        text(4, &l.paper_size),
        text(6, &l.plot_view_name),
        real(40, l.plot_margin_left),
        real(41, l.plot_margin_bottom),
        real(42, l.plot_margin_right),
        real(43, l.plot_margin_top),
        real(44, l.paper_width),
        real(45, l.paper_height),
        real(46, l.plot_origin_x),
        real(47, l.plot_origin_y),
        real(48, l.plot_window_min_x),
        real(49, l.plot_window_min_y),
        real(140, l.plot_window_max_x),
        real(141, l.plot_window_max_y),
        real(142, l.plot_scale_numerator),
        real(143, l.plot_scale_denominator),
        int(70, l.plot_flags.to_bits()),
        int(72, l.plot_paper_units),
        int(73, l.plot_rotation),
        int(74, l.plot_type),
        text(7, &l.plot_style_sheet),
        int(75, l.plot_scale_type),
        real(147, l.plot_scale_factor),
        real(148, l.paper_image_origin_x),
        real(149, l.paper_image_origin_y),
        int(76, l.shade_plot_mode),
        int(77, l.shade_plot_resolution),
        text(100, "AcDbLayout"),
        text(1, &l.name),
        int(70, l.flags),
        int(71, l.tab_order),
        point(10, (l.min_limits.0, l.min_limits.1, 0.0)),
        point(11, (l.max_limits.0, l.max_limits.1, 0.0)),
        point(12, l.insertion_base),
        point(14, l.min_extents),
        point(15, l.max_extents),
        real(146, l.elevation),
        point(13, l.ucs_origin),
        point(16, l.ucs_x_axis),
        point(17, l.ucs_y_axis),
        int(76, l.ucs_ortho_type),
        link(330, l.block_record),
    ]);
    list
}

fn dictionary(handle: Handle, d: &Dictionary) -> Groups {
    let mut list = start("DICTIONARY", handle, d.owner, &d.reactors);
    list.push(text(100, "AcDbDictionary"));
    list.push(int(280, d.hard_owner));
    list.push(int(281, d.duplicate_cloning));
    for (key, h) in &d.entries {
        let owned = d.hard_owner || d.hard_owner_entries.contains(key);
        list.push(text(3, key));
        list.push(link(if owned { 360 } else { 350 }, *h));
    }
    list
}

fn block_record(doc: &CadDocument, r: &BlockRecord) -> Groups {
    let mut list = vec![
        link(-1, r.handle),
        text(0, "BLOCK_RECORD"),
        link(5, r.handle),
    ];
    let extension = extension_dictionary(doc, r.handle.value()).map(Handle::new);
    group(&mut list, "{ACAD_XDICTIONARY", 360, extension.as_slice());
    list.extend([
        link(330, doc.block_records.handle()),
        text(100, "AcDbSymbolTableRecord"),
        text(100, "AcDbBlockTableRecord"),
        text(2, &r.name),
        link(360, r.block_entity_handle),
        link(340, r.layout),
    ]);
    group(&mut list, "{BLKREFS", 331, &r.insert_handles);
    list.extend([
        int(70, r.units),
        int(280, r.explodable),
        int(281, r.scale_uniformly),
    ]);
    list
}

fn push_graph(list: &mut Groups, graph: &BlockEvaluationGraph) {
    list.push(text(100, "AcDbEvalGraph"));
    list.push(int(96, graph.first_node_id));
    list.push(int(97, graph.first_node_id_copy));
    for node in &graph.nodes {
        list.push(int(91, node.id));
        list.push(int(93, node.edge_flags));
        list.push(int(95, node.next_id));
        list.push(link(360, node.expression));
        list.extend(node.node_data.map(|v| int(92, v)));
    }
    for edge in &graph.edges {
        list.push(int(92, edge.id));
        list.push(int(93, edge.next_id));
        list.push(int(94, edge.incoming_edge));
        list.push(int(91, edge.source_node));
        list.push(int(91, edge.destination_node));
        list.extend(edge.outgoing_edges.map(|v| int(92, v)));
    }
}

fn visibility(handle: Handle, p: &BlockVisibilityParameter, reactors: &[Handle]) -> Groups {
    let mut list = start("BLOCKVISIBILITYPARAMETER", handle, p.owner, reactors);
    let at = p.def_point;
    list.extend([
        text(100, "AcDbEvalExpr"),
        int(90, p.eval_node_id),
        int(98, p.eval_major),
        int(99, p.eval_minor),
        text(100, "AcDbBlockElement"),
        text(300, &p.element_name),
        int(98, p.element_major),
        int(99, p.element_minor),
        int(1071, p.element_eed_1071),
        text(100, "AcDbBlockParameter"),
        int(280, p.show_properties),
        int(281, p.chain_actions),
        text(100, "AcDbBlock1PtParameter"),
        (1010, DxfValue::Point([at.x, at.y, at.z])),
        int(93, p.property_info_count),
    ]);
    for (i, info) in (0i16..).zip(&p.property_info) {
        list.push(count(170 + i, info.connections.len()));
        for connection in &info.connections {
            list.push(int(91 + i, connection.code));
            list.push(text(301 + i, &connection.name));
        }
    }
    list.extend([
        text(100, "AcDbBlockVisibilityParameter"),
        int(281, p.is_initialized),
        text(301, &p.name),
        text(302, &p.description),
        int(91, p.unknown_bool),
        count(93, p.all_blocks.len()),
    ]);
    list.extend(p.all_blocks.iter().map(|h| link(331, *h)));
    list.push(count(92, p.states.len()));
    for state in &p.states {
        list.push(text(303, &state.name));
        list.push(count(94, state.visible_blocks.len()));
        list.extend(state.visible_blocks.iter().map(|h| link(332, *h)));
        list.push(count(95, state.visible_params.len()));
        list.extend(state.visible_params.iter().map(|h| link(333, *h)));
    }
    list
}

pub(super) fn is_dynamic(doc: &CadDocument, block: &str) -> bool {
    doc.block_records
        .get(block)
        .is_some_and(|r| doc.is_dynamic_block(r.handle))
}

/// The values of one insert; `definition` is the block it was made from.
pub(super) fn properties(
    doc: &CadDocument,
    definition: &str,
    insert: u64,
) -> Result<Vec<DynamicProperty>, String> {
    let record = doc
        .block_records
        .get(definition)
        .ok_or_else(|| format!("Block '{definition}' not found"))?;
    let all = doc
        .dynamic_block_properties(record.handle, Some(Handle::new(insert)))
        .map_err(|e| e.to_string())?;
    Ok(all
        .into_iter()
        .filter_map(|p| {
            Some(DynamicProperty {
                parameter: p.parameter_handle.value(),
                value: value(&p.value)?,
                allowed: p.allowed_values.iter().filter_map(value).collect(),
                name: p.name,
                description: p.description,
                units: p.units,
                show: p.show,
                read_only: p.read_only,
            })
        })
        .collect())
}

/// The block an insert shows and the dictionary with its saved values.
#[derive(Default)]
pub(super) struct Shown {
    block: String,
    dictionary: Option<Handle>,
}

pub(super) fn show(insert: &mut Insert, shown: &Shown) {
    insert.block_name.clone_from(&shown.block);
    insert.common.xdictionary_handle = shown.dictionary;
}

/// Change the visibility state of one insert. The host does it at once, also while a command
/// waits for input: an insert this command has just made goes to the host first, and the
/// command's copy of the drawing gets the result.
pub(super) fn set_visibility_state(
    insert: u64,
    parameter: u64,
    state: &str,
) -> Result<Shown, String> {
    let handle = Handle::new(insert);
    let is_visibility = super::with_document(|doc| {
        matches!(
            doc.objects.get(&Handle::new(parameter)),
            Some(ObjectType::BlockVisibilityParameter(_))
        )
    })?;
    if !is_visibility {
        return Err("Only a visibility state can be changed from a script yet".to_string());
    }
    with_host(|h| {
        let active = active_interactive();
        pass_uncommitted_handles(h)?;
        if let Some(active) = &active {
            if let Some(made) = active.coordinator.find_pending_entity(handle) {
                if h.add_entity(made).is_null() {
                    return Err("the insert is on a locked layer".to_string());
                }
                active.coordinator.remove_pending_entity(handle);
            }
        }
        h.table_operation(TableOperation::BlockVisibilitySet {
            insert: handle,
            state: state.to_owned(),
        })?;
        h.set_dirty();
        h.bump_geometry();
        let Some(active) = active else {
            return Ok(Shown::default());
        };
        let doc = host_document(h);
        active.reserve_handles_below(doc.next_handle());
        let Some(EntityType::Insert(changed)) = doc.get_entity(handle) else {
            return Err("the insert is not in the drawing".to_string());
        };
        let shown = Shown {
            block: changed.block_name.clone(),
            dictionary: doc.extension_dictionary_handle(handle),
        };
        edit_snapshot(|copy| {
            if let Some(EntityType::Insert(old)) = copy.get_entity_mut(handle) {
                show(old, &shown);
            }
            copy_block(&doc, copy, &shown.block);
            copy_objects(&doc, copy, shown.dictionary);
            if let Some(block) = doc.block_representations.get(&handle) {
                copy.block_representations.insert(handle, *block);
            }
        });
        Ok(shown)
    })
    .map_err(|e| e.to_string())?
}

/// Bring a block and what it shows from one drawing into its copy.
fn copy_block(from: &CadDocument, to: &mut CadDocument, name: &str) {
    let Some(record) = from.block_records.get(name) else {
        return;
    };
    if to.block_records.get(name).is_none() {
        let mut made = record.clone();
        made.entity_handles.clear();
        let _ = to.block_records.add(made);
    }
    if let Some(data) = from.object_xdata.get(&record.handle) {
        to.object_xdata.insert(record.handle, data.clone());
    }
    copy_objects(from, to, from.extension_dictionary_handle(record.handle));
    let markers = [record.block_entity_handle, record.block_end_handle];
    for handle in record.entity_handles.iter().chain(&markers) {
        let Some(entity) = from.get_entity(*handle) else {
            continue;
        };
        match to.get_entity_mut(*handle) {
            Some(old) => old.common_mut().invisible = entity.common().invisible,
            None => {
                let _ = to.add_entity(entity.clone());
            }
        }
    }
}

/// Bring a dictionary and everything under it.
fn copy_objects(from: &CadDocument, to: &mut CadDocument, top: Option<Handle>) {
    let mut open: Vec<Handle> = top.into_iter().collect();
    let mut seen = std::collections::HashSet::new();
    while let Some(handle) = open.pop() {
        let Some(object) = from.objects.get(&handle).filter(|_| seen.insert(handle)) else {
            continue;
        };
        if let ObjectType::Dictionary(d) = object {
            open.extend(d.entries.iter().map(|(_, h)| *h));
        }
        to.objects.insert(handle, object.clone());
    }
}

fn value(v: &BlockEvalValue) -> Option<DxfValue> {
    Some(match v {
        BlockEvalValue::None => return None,
        BlockEvalValue::Real(r) => DxfValue::Real(*r),
        BlockEvalValue::Point(p) => DxfValue::Point([p[0], p[1], 0.0]),
        BlockEvalValue::Text(s) => DxfValue::Str(s.clone()),
        BlockEvalValue::Long(n) => DxfValue::Int(i64::from(*n)),
        BlockEvalValue::Short(n) => DxfValue::Int(i64::from(*n)),
        BlockEvalValue::Handle(h) => DxfValue::Handle(h.value()),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::context::DebugHost;
    use ocs_plugin_api::host::codec::entities::{Circle, Insert};
    use ocs_plugin_api::host::codec::objects::{
        BlockEvaluationGraph, BlockEvaluationNode, BlockVisibilityParameter, BlockVisibilityState,
        Dictionary, DynamicBlockData, DynamicBlockObject, ObjectType, XRecord, XRecordEntry,
        XRecordValue,
    };
    use ocs_plugin_api::host::codec::tables::BlockRecord;
    use ocs_plugin_api::host::codec::xdata::{ExtendedDataRecord, XDataValue};
    use ocs_plugin_api::host::{Document as CadDocument, EntityType, Handle, HostApi};

    fn eval(host: &mut DebugHost, code: &str) -> String {
        host.captured_output.lock().unwrap().clear();
        let ok = super::super::eval_lisp_expr(code, host);
        let out = host.captured_output.lock().unwrap().join("|");
        assert!(ok, "{out}");
        out
    }

    /// Put a dictionary with these entries in the drawing.
    fn dictionary(doc: &mut CadDocument, owner: Handle, entries: &[(&str, Handle)]) -> Handle {
        let mut d = Dictionary::new();
        d.handle = doc.allocate_handle();
        d.owner = owner;
        d.hard_owner = true;
        for (key, h) in entries {
            d.entries.push((key.to_string(), *h));
        }
        let handle = d.handle;
        doc.objects.insert(handle, ObjectType::Dictionary(d));
        handle
    }

    /// The dictionaries that keep the state of an insert.
    fn saved_state(doc: &mut CadDocument, owner: Handle, state: &str) -> Handle {
        let mut saved = XRecord::new();
        saved.handle = doc.allocate_handle();
        saved.add_entry(XRecordEntry::new(1, XRecordValue::String(state.into())));
        let mut inner = saved.handle;
        doc.objects.insert(inner, ObjectType::XRecord(saved));
        for key in [
            "7",
            "ACAD_ENHANCEDBLOCKDATA",
            "AppDataCache",
            "AcDbBlockRepresentation",
        ] {
            inner = dictionary(doc, owner, &[(key, inner)]);
        }
        inner
    }

    /// What the host does with `BlockVisibilitySet`, as far as these tests look at it: the
    /// insert shows a new anonymous block and keeps the state.
    pub(crate) fn host_sets_state(
        doc: &mut CadDocument,
        insert: Handle,
        state: &str,
    ) -> Result<Handle, String> {
        if doc.get_entity(insert).is_none() {
            return Err("the insert is not in the host".into());
        }
        let block = doc.block_records.get("GATE").unwrap().handle;
        let mut shown = BlockRecord::new(format!("*U{}", doc.next_handle()));
        shown.handle = doc.allocate_handle();
        let (name, record) = (shown.name.clone(), shown.handle);
        doc.block_records.add(shown).unwrap();
        let mut tag = ExtendedDataRecord::new("AcDbBlockRepBTag");
        tag.values.push(XDataValue::Handle(block));
        doc.set_object_xdata_record(record, tag);
        let mut circle = Circle::new();
        circle.common.owner_handle = record;
        doc.add_entity(EntityType::Circle(circle)).unwrap();
        let saved = saved_state(doc, insert, state);
        let Some(EntityType::Insert(changed)) = doc.get_entity_mut(insert) else {
            panic!("no insert");
        };
        changed.block_name = name;
        changed.common.xdictionary_handle = Some(saved);
        Ok(insert)
    }

    /// Block GATE with the states Open (line) and Shut (circle), inserted twice. The second
    /// insert has the state Shut saved and shows an anonymous copy of the block.
    fn drawing() -> DebugHost {
        let mut host = DebugHost::new(None);
        eval(
            &mut host,
            r#"
            (entmake '((0 . "BLOCK") (2 . "GATE") (70 . 0) (10 0.0 0.0 0.0)))
            (entmake '((0 . "LINE") (8 . "0") (10 0.0 0.0 0.0) (11 5.0 0.0 0.0)))
            (entmake '((0 . "CIRCLE") (8 . "0") (10 2.0 0.0 0.0) (40 . 1.5)))
            (entmake '((0 . "ENDBLK")))
            (entmake '((0 . "INSERT") (8 . "0") (2 . "GATE") (10 1.0 0.0 0.0)))
            (entmake '((0 . "INSERT") (8 . "0") (2 . "GATE") (10 2.0 0.0 0.0)))"#,
        );
        let doc = host.document_mut();
        let record = doc.block_records.get("GATE").unwrap();
        let block = record.handle;
        let drawn: Vec<Handle> = super::super::block_objects::members(doc, record)
            .into_iter()
            .map(Handle::new)
            .collect();
        assert_eq!(drawn.len(), 2);
        let insert = doc
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(i) if i.insert_point.x == 2.0 => Some(i.common.handle),
                _ => None,
            })
            .unwrap();
        let (graph, parameter) = (doc.allocate_handle(), doc.allocate_handle());
        let state = |name: &str, h: Handle| BlockVisibilityState {
            name: name.into(),
            visible_blocks: vec![h],
            visible_params: vec![],
        };
        let p = BlockVisibilityParameter {
            handle: parameter,
            owner: graph,
            eval_node_id: 7,
            name: "Position".into(),
            description: "How it stands".into(),
            show_properties: true,
            all_blocks: drawn.clone(),
            states: vec![state("Open", drawn[0]), state("Shut", drawn[1])],
            ..Default::default()
        };
        doc.block_visibility_params.insert(parameter, p.clone());
        doc.objects
            .insert(parameter, ObjectType::BlockVisibilityParameter(Box::new(p)));
        let mut object = DynamicBlockObject::new("ACAD_EVALUATION_GRAPH", "AcDbEvalGraph");
        object.handle = graph;
        object.data = DynamicBlockData::EvaluationGraph(BlockEvaluationGraph {
            nodes: vec![BlockEvaluationNode {
                expression: parameter,
                ..Default::default()
            }],
            ..Default::default()
        });
        doc.objects.insert(graph, ObjectType::DynamicBlock(object));
        let extension = doc.ensure_extension_dictionary(block);
        let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&extension) else {
            panic!("no extension dictionary");
        };
        d.entries.push(("ACAD_ENHANCEDBLOCK".to_string(), graph));
        let inner = saved_state(doc, insert, "Shut");
        let mut copy = BlockRecord::new("*U1");
        copy.handle = doc.allocate_handle();
        let mut tag = ExtendedDataRecord::new("AcDbBlockRepBTag");
        tag.values.push(XDataValue::Handle(block));
        doc.set_object_xdata_record(copy.handle, tag);
        doc.block_records.add(copy).unwrap();
        let Some(EntityType::Insert(changed)) = doc.get_entity_mut(insert) else {
            panic!("no insert");
        };
        changed.block_name = "*U1".to_string();
        changed.common.xdictionary_handle = Some(inner);
        host
    }

    const FIND: &str = r#"
      (defun at (x / e r) (setq e (entnext))
        (while e (if (equal (cadr (assoc 10 (entget e))) x 1e-6) (setq r e)) (setq e (entnext e)))
        (vlax-ename->vla-object r))
      (setq i1 (at 1.0) i2 (at 2.0))
      (setq def (vla-Item (vla-get-Blocks (vla-get-Document i1)) (vla-get-EffectiveName i1)))
    "#;

    #[test]
    fn the_parameter_is_found_from_the_definition() {
        let mut host = drawing();
        let out = eval(
            &mut host,
            &format!(
                r#"{FIND}
              (princ (list "DYN" (vla-get-IsDynamicBlock i1) (vla-get-IsDynamicBlock i2) (vla-get-IsDynamicBlock def))) (terpri)
              (princ (list "HAS" (vla-get-HasExtensionDictionary def) (vla-get-HasExtensionDictionary i1))) (terpri)
              (setq d (vlax-vla-object->ename (vla-GetExtensionDictionary def)))
              (setq g (dictsearch d "acad_enhancedblock"))
              (princ (list "GRAPH" (cdr (assoc 0 g)) (type (cdr (assoc 360 g))))) (terpri)
              (setq p (entget (cdr (assoc 360 g))))
              (princ (list "PAR" (cdr (assoc 0 p)) (cdr (assoc 301 p)) (cdr (assoc 92 p)))) (terpri)
              (foreach x p (if (= 303 (car x)) (princ (list "STATE" (cdr x)))))
              (princ (list "SHOWN" (cdr (assoc 0 (entget (cdr (assoc 332 p))))))) (terpri)
              (princ (list "NEXT" (cdr (assoc 0 (dictnext d T))) (dictnext d))) (terpri)
              (setq r (entget (cdr (assoc 330 (entget (tblobjname "BLOCK" "GATE"))))))
              (princ (list "REC" (cdr (assoc 0 r)) (cdr (assoc 2 r)) (equal d (cdr (assoc 360 r))))) (terpri)"#
            ),
        );
        for want in [
            r#"("DYN" :vlax-true :vlax-true :vlax-true)"#,
            r#"("HAS" :vlax-true :vlax-false)"#,
            r#"("GRAPH" "ACAD_EVALUATION_GRAPH" ENAME)"#,
            r#"("PAR" "BLOCKVISIBILITYPARAMETER" "Position" 2)"#,
            r#"("STATE" "Open")"#,
            r#"("STATE" "Shut")"#,
            r#"("SHOWN" "LINE")"#,
            r#"("NEXT" "ACAD_EVALUATION_GRAPH" nil)"#,
            r#"("REC" "BLOCK_RECORD" "GATE" T)"#,
        ] {
            assert!(out.contains(want), "{want}\n{out}");
        }
    }

    #[test]
    fn an_insert_gives_its_own_state() {
        let mut host = drawing();
        let out = eval(
            &mut host,
            &format!(
                r#"{FIND}
              (foreach i (list i1 i2)
                (foreach p (vlax-invoke i 'GetDynamicBlockProperties)
                  (princ (list "P" (vla-get-PropertyName p) (vlax-variant-value (vla-get-Value p))
                    (vla-get-AllowedValues p) (vla-get-ReadOnly p) (vla-get-UnitsType p) (vla-get-Description p)))
                  (terpri)))
              (setq p (car (vlax-invoke i2 'GetDynamicBlockProperties)))
              (princ (list "SAME" (vl-catch-all-error-p (vl-catch-all-apply 'vla-put-Value (list p "Shut")))
                "OTHER" (vl-catch-all-error-p (vl-catch-all-apply 'vla-put-Value (list p "Half")))))
              (terpri)"#
            ),
        );
        for want in [
            r#"("P" "Position" "Open" ("Open" "Shut") :vlax-false 0 "How it stands")"#,
            r#"("P" "Position" "Shut" ("Open" "Shut") :vlax-false 0 "How it stands")"#,
            r#"("SAME" nil "OTHER" T)"#,
        ] {
            assert!(out.contains(want), "{want}\n{out}");
        }
    }

    #[test]
    fn a_script_changes_the_state_of_one_insert() {
        let mut host = drawing();
        let out = eval(
            &mut host,
            &format!(
                r#"{FIND}
              (defun val (i) (vlax-variant-value (vla-get-Value (car (vlax-invoke i 'GetDynamicBlockProperties)))))
              (vla-put-Value (car (vlax-invoke i1 'GetDynamicBlockProperties)) "Shut")
              (princ (list "FIRST" (val i1) (val i2) (vla-get-EffectiveName i1))) (terpri)
              (vla-put-Value (car (vlax-invoke i2 'GetDynamicBlockProperties)) (vlax-make-variant "Open"))
              (princ (list "THEN" (val i1) (val i2) (vla-get-EffectiveName i2))) (terpri)"#
            ),
        );
        for want in [
            r#"("FIRST" "Shut" "Shut" "GATE")"#,
            r#"("THEN" "Shut" "Open" "GATE")"#,
        ] {
            assert!(out.contains(want), "{want}\n{out}");
        }
    }

    /// While a command waits for input, the host does not know the inserts it has just made and
    /// not its edits; the command works on a copy.
    #[test]
    fn a_running_command_changes_the_state_of_its_new_insert() {
        use crate::context::{set_active_interactive, HostGuard};
        use crate::interactive::{InteractionMode, LispInteractiveBridge};
        use lisp_cad::bridge::{CadBridge, DxfValue};
        let mut host = drawing();
        let copy = host.document().clone();
        let base = copy.next_handle();
        let old = copy
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(i) if i.insert_point.x == 1.0 => Some(i.common.handle.value()),
                _ => None,
            })
            .unwrap();
        let _guard = HostGuard::new(&mut host);
        let (bridge, _command) =
            LispInteractiveBridge::new(String::new(), InteractionMode::Point, base, Some(copy));
        set_active_interactive(Some(bridge.clone()));
        let mut lisp = super::super::OpenCadRustBridge::new();
        let place = |x: f64| {
            vec![
                (0, DxfValue::Str("INSERT".into())),
                (2, DxfValue::Str("GATE".into())),
                (8, DxfValue::Str("0".into())),
                (10, DxfValue::Point([x, 0.0, 0.0])),
            ]
        };
        let new = lisp.ent_make(&place(3.0)).unwrap();
        let later = lisp.ent_make(&place(4.0)).unwrap();
        let moved = lisp.ent_mod(&[
            (-1, DxfValue::Handle(old)),
            (10, DxfValue::Point([5.0, 0.0, 0.0])),
        ]);
        let parameter = lisp.dynamic_properties("GATE", new).unwrap()[0].parameter;
        let wrong = lisp.set_visibility_state(new, parameter + 1, "Shut");
        let set: Vec<_> = [new, old]
            .into_iter()
            .map(|i| lisp.set_visibility_state(i, parameter, "Shut"))
            .collect();
        let values: Vec<_> = [new, old, later]
            .into_iter()
            .map(|i| {
                let name = lisp.effective_block_name(i).unwrap_or("GATE".into());
                lisp.dynamic_properties(&name, i).unwrap()[0].value.clone()
            })
            .collect();
        let next = bridge.allocate_handle();
        let waiting: Vec<u64> = bridge
            .coordinator
            .pending_entities
            .lock()
            .unwrap()
            .iter()
            .map(|e| e.common().handle.value())
            .collect();
        let edited = lisp.deferred_entmods.clone();
        let shown = super::super::with_document(|doc| {
            let Some(EntityType::Insert(i)) = doc.get_entity(Handle::new(old)) else {
                panic!("no insert");
            };
            let record = doc.block_records.get(&i.block_name).unwrap();
            (
                i.insert_point.x,
                i.block_name.clone(),
                super::super::block_objects::members(doc, record).len(),
            )
        })
        .unwrap();
        set_active_interactive(None);
        drop(_guard);

        moved.unwrap();
        assert!(wrong.is_err());
        assert!(set.iter().all(Result::is_ok), "{set:?}");
        let text = |s: &str| DxfValue::Str(s.into());
        assert_eq!(values, [text("Shut"), text("Shut"), text("Open")]);
        assert_eq!(waiting, [later], "the new insert went to the host");
        assert!(next.value() >= host.document().next_handle());
        assert_eq!((shown.0, shown.2), (5.0, 1), "the copy keeps the move");
        let in_host = |h: u64| match host.document().get_entity(Handle::new(h)) {
            Some(EntityType::Insert(i)) => Insert::clone(i),
            _ => panic!("no insert"),
        };
        assert_eq!(in_host(new).insert_point.x, 3.0);
        assert_eq!(in_host(old).block_name, shown.1);
        let Some((_, EntityType::Insert(i), _)) = edited.first() else {
            panic!("the move does not wait for the host");
        };
        assert_eq!((i.insert_point.x, &i.block_name), (5.0, &shown.1));
    }

    /// While a command waits for input, its copy of the drawing answers: the host here is empty.
    #[test]
    fn a_running_command_reads_its_copy_of_the_drawing() {
        use crate::context::{set_active_interactive, HostGuard};
        use crate::interactive::{InteractionMode, LispInteractiveBridge};
        use lisp_cad::bridge::{CadBridge, DxfValue};
        let copy = drawing().document().clone();
        let base = copy.next_handle();
        let insert = copy
            .entities()
            .find_map(|e| match e {
                EntityType::Insert(i) if i.insert_point.x == 2.0 => Some(i.common.handle.value()),
                _ => None,
            })
            .unwrap();
        let mut host = DebugHost::new(None);
        let _guard = HostGuard::new(&mut host);
        let (bridge, _command) =
            LispInteractiveBridge::new(String::new(), InteractionMode::Point, base, Some(copy));
        set_active_interactive(Some(bridge));
        let mut lisp = super::super::OpenCadRustBridge::new();
        let dynamic = lisp.block_is_dynamic("GATE");
        let name = lisp.effective_block_name(insert);
        let all = lisp.dynamic_properties("GATE", insert);
        let dictionary = lisp
            .block_record("GATE")
            .and_then(|r| lisp.extension_dictionary(r));
        let graph = dictionary.and_then(|d| lisp.dict_search(d, "ACAD_ENHANCEDBLOCK", false));
        let missing = lisp.ent_get(0xFFFF_FFFF, None);
        set_active_interactive(None);

        assert!(dynamic);
        assert_eq!(name.as_deref(), Some("GATE"));
        assert_eq!(all.unwrap()[0].value, DxfValue::Str("Shut".into()));
        let kind = (0, DxfValue::Str("ACAD_EVALUATION_GRAPH".into()));
        assert!(graph.unwrap().contains(&kind));
        assert!(missing.is_err());
    }

    #[test]
    fn a_plain_block_has_no_dynamic_data() {
        let mut host = DebugHost::new(None);
        let out = eval(
            &mut host,
            r#"
            (entmake '((0 . "BLOCK") (2 . "SYM") (70 . 0) (10 0.0 0.0 0.0)))
            (entmake '((0 . "POINT") (8 . "0") (10 0.0 0.0 0.0)))
            (entmake '((0 . "ENDBLK")))
            (entmake '((0 . "INSERT") (8 . "0") (2 . "SYM") (10 1.0 0.0 0.0)))
            (setq i (vlax-ename->vla-object (entlast)))
            (princ (list "PLAIN" (vla-get-IsDynamicBlock i) (vlax-invoke i 'GetDynamicBlockProperties)
              (vla-get-HasExtensionDictionary i)
              (vl-catch-all-error-p (vl-catch-all-apply 'vlax-invoke (list i 'GetExtensionDictionary)))))"#,
        );
        assert!(
            out.contains(r#"("PLAIN" :vlax-false nil :vlax-false T)"#),
            "{out}"
        );
    }

    #[test]
    fn the_named_object_dictionary_holds_the_drawing_groups_and_layouts() {
        let mut host = DebugHost::new(None);
        let out = eval(
            &mut host,
            r#"(entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))) (princ (cdr (assoc 5 (entget (entlast)))))"#,
        );
        let hex = out
            .split(|c: char| !c.is_ascii_hexdigit())
            .find(|t| !t.is_empty())
            .unwrap_or_else(|| panic!("no handle in {out}"));
        let line = Handle::new(u64::from_str_radix(hex, 16).unwrap());
        let doc = host.document_mut();
        doc.create_group("NDG", &[line]).unwrap();
        doc.get_group_mut("NDG").unwrap().description = "desc".into();
        let out = eval(
            &mut host,
            r#"
            (setq gd (dictsearch (cdr (assoc -1 (dictsearch (namedobjdict) "ACAD_GROUP"))) "NDG"))
            (princ (list "GROUP" (cdr (assoc 0 gd)) (cdr (assoc 300 gd)) (cdr (assoc 70 gd)) (cdr (assoc 71 gd))
              (eq (cdr (assoc 340 gd)) (entlast)))) (terpri)
            (setq ld (cdr (assoc -1 (dictsearch (namedobjdict) "ACAD_LAYOUT"))))
            (princ (list "LAYOUTS" (mapcar 'cdr (vl-remove-if-not '(lambda (p) (= 3 (car p))) (entget ld))))) (terpri)
            (setq l1 (dictsearch ld "Layout1"))
            (princ (list "LAYOUT" (cdr (assoc 0 l1)) (cdr (assoc 1 (member '(100 . "AcDbLayout") l1))) (cdr (assoc 71 l1)))) (terpri)
            (setq n 0 e (dictnext (namedobjdict) T))
            (while e (setq n (1+ n) e (dictnext (namedobjdict))))
            (princ (list "WALK" (> n 3))) (terpri)
            (princ (list "READONLY" (vl-catch-all-error-p (vl-catch-all-apply 'dictadd (list ld "X" (entmakex '((0 . "XRECORD") (100 . "AcDbXrecord") (1 . "x"))))))))"#,
        );
        for want in [
            r#"("GROUP" "GROUP" "desc" 0 1 T)"#,
            r#"("LAYOUT" "LAYOUT" "Layout1" 1)"#,
            r#"("WALK" T)"#,
            r#"("READONLY" T)"#,
        ] {
            assert!(out.contains(want), "{want} in {out}");
        }
        assert!(out.contains(r#""Model""#) && out.contains(r#""Layout1""#), "{out}");
    }

    #[test]
    fn named_object_dictionary_entget_covers_definitions_scales_styles_and_fields() {
        use ocs_plugin_api::host::codec::objects::{
            DictionaryVariable, Field, FieldList, ImageDefinition, MultiLeaderStyle, Scale,
            UnderlayDefinition,
        };
        let mut host = DebugHost::new(None);
        {
            let doc = host.document_mut();
            let root = doc.named_objects_dictionary().unwrap().handle;

            let add_dict = |doc: &mut CadDocument, name: &str| -> Handle {
                let h = doc.allocate_handle();
                let mut d = Dictionary::new();
                d.handle = h;
                d.owner = root;
                doc.objects.insert(h, ObjectType::Dictionary(d));
                if let Some(ObjectType::Dictionary(nod)) = doc.objects.get_mut(&root) {
                    nod.add_entry(name, h);
                }
                h
            };

            let img_dict = add_dict(doc, "ACAD_IMAGE_DICT");
            let img_h = doc.allocate_handle();
            let mut img = ImageDefinition::new("site_plan.png");
            img.handle = img_h;
            img.owner = img_dict;
            img.is_loaded = true;
            doc.objects.insert(img_h, ObjectType::ImageDefinition(img));
            if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&img_dict) {
                d.add_entry("SITE", img_h);
            }

            let pdf_dict = add_dict(doc, "ACAD_PDFDEFINITIONS");
            let pdf_h = doc.allocate_handle();
            let mut pdf = UnderlayDefinition::pdf("sheet1.pdf", "1");
            pdf.handle = pdf_h;
            pdf.owner_handle = pdf_dict;
            doc.objects.insert(pdf_h, ObjectType::UnderlayDefinition(pdf));
            if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&pdf_dict) {
                d.add_entry("SHEET1", pdf_h);
            }

            let scale_dict = add_dict(doc, "ACAD_SCALELIST");
            let scale_h = doc.allocate_handle();
            let mut sc = Scale::new("1:50", 1.0, 50.0);
            sc.handle = scale_h;
            sc.owner_handle = scale_dict;
            doc.objects.insert(scale_h, ObjectType::Scale(sc));
            if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&scale_dict) {
                d.add_entry("A0", scale_h);
            }

            let mls_dict = add_dict(doc, "ACAD_MLEADERSTYLE");
            let mls_h = doc.allocate_handle();
            let mut mls = MultiLeaderStyle::standard();
            mls.handle = mls_h;
            mls.owner_handle = mls_dict;
            doc.objects.insert(mls_h, ObjectType::MultiLeaderStyle(Box::new(mls)));
            if let Some(ObjectType::Dictionary(d)) = doc.objects.get_mut(&mls_dict) {
                d.add_entry("Standard", mls_h);
            }

            let fl_h = doc.allocate_handle();
            let f_h = doc.allocate_handle();
            let mut f = Field::default();
            f.evaluator_id = "AcVar".to_string();
            f.code = "%<\\AcVar Filename>%".to_string();
            f.handle = f_h;
            f.owner = fl_h;
            f.value_string = "demo.dwg".to_string();
            doc.objects.insert(f_h, ObjectType::Field(Box::new(f)));
            let mut fl = FieldList::default();
            fl.handle = fl_h;
            fl.owner = root;
            fl.fields.push(f_h);
            doc.objects.insert(fl_h, ObjectType::FieldList(fl));
            if let Some(ObjectType::Dictionary(nod)) = doc.objects.get_mut(&root) {
                nod.add_entry("ACAD_FIELDLIST", fl_h);
            }

            let var_h = doc.allocate_handle();
            let mut dv = DictionaryVariable::new("MYVAR", "hello");
            dv.handle = var_h;
            dv.owner_handle = root;
            doc.objects.insert(var_h, ObjectType::DictionaryVariable(dv));
            if let Some(ObjectType::Dictionary(nod)) = doc.objects.get_mut(&root) {
                nod.add_entry("MYVAR", var_h);
            }
        }

        let out = eval(
            &mut host,
            r#"
            (setq id (dictsearch (cdr (assoc -1 (dictsearch (namedobjdict) "ACAD_IMAGE_DICT"))) "SITE"))
            (princ (list "IMG" (cdr (assoc 0 id)) (cdr (assoc 1 id)) (cdr (assoc 280 id)))) (terpri)
            (setq pd (dictsearch (cdr (assoc -1 (dictsearch (namedobjdict) "ACAD_PDFDEFINITIONS"))) "SHEET1"))
            (princ (list "PDF" (cdr (assoc 0 pd)) (cdr (assoc 1 pd)) (cdr (assoc 2 pd)))) (terpri)
            (setq sd (dictsearch (cdr (assoc -1 (dictsearch (namedobjdict) "ACAD_SCALELIST"))) "A0"))
            (princ (list "SCALE" (cdr (assoc 0 sd)) (cdr (assoc 300 sd)) (cdr (assoc 140 sd)) (cdr (assoc 141 sd)))) (terpri)
            (setq ms (dictsearch (cdr (assoc -1 (dictsearch (namedobjdict) "ACAD_MLEADERSTYLE"))) "Standard"))
            (princ (list "MLS" (cdr (assoc 0 ms)) (cdr (assoc 45 ms)))) (terpri)
            (setq ml (cdr (assoc -1 (dictsearch (namedobjdict) "ACAD_MLINESTYLE"))))
            (setq ml (dictsearch ml "Standard"))
            (princ (list "MLINE" (cdr (assoc 71 ml)) (cdr (assoc 49 ml)) (cdr (assoc 6 ml)))) (terpri)
            (setq ts (dictsearch (cdr (assoc -1 (dictsearch (namedobjdict) "ACAD_TABLESTYLE"))) "Standard"))
            (princ (list "TABLE" (cdr (assoc 0 ts)) (length (vl-remove-if-not '(lambda (g) (= (car g) 274)) ts)))) (terpri)
            (setq fl (dictsearch (namedobjdict) "ACAD_FIELDLIST"))
            (setq fh (cdr (assoc 330 (member '(100 . "AcDbIdSet") fl))))
            (setq fd (entget fh))
            (princ (list "FIELD" (cdr (assoc 0 fl)) (cdr (assoc 90 fl)) (cdr (assoc 0 fd)) (cdr (assoc 1 fd)) (cdr (assoc 301 fd)))) (terpri)
            (setq dv (dictsearch (namedobjdict) "MYVAR"))
            (princ (list "DVAR" (cdr (assoc 0 dv)) (cdr (assoc 1 dv))))"#,
        );
        for want in [
            r#"("IMG" "IMAGEDEF" "site_plan.png" 1)"#,
            r#"("PDF" "PDFDEFINITION" "sheet1.pdf" "1")"#,
            r#"("SCALE" "SCALE" "1:50" 1.0 50.0)"#,
            r#"("MLS" "MLEADERSTYLE" 0.18)"#,
            r#"("MLINE" 2 0.5 "BYLAYER")"#,
            r#"("TABLE" "TABLESTYLE" 3)"#,
            r#"("FIELD" "FIELDLIST" 1 "FIELD" "AcVar" "demo.dwg")"#,
            r#"("DVAR" "DICTIONARYVAR" "hello")"#,
        ] {
            assert!(out.contains(want), "missing {want} in:\n{out}");
        }
    }
}
