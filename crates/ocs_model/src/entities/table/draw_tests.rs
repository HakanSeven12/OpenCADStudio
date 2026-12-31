//! What a table draws, measured on the drawing: the borders and fills of its
//! cells, where their texts and blocks sit, and the pieces of a broken table.

use super::*;
use crate::display::wire_model::WireModel;
use document::entities::table::{
    BorderPropertyFlags, BorderType, BreakFlowDirection, BreakOptionFlags, CellContent,
    CellContentGeometry, CellEdgeFlags, CellRange, CellStyle, CellStylePropertyFlags as P, CellType,
    ContentLayoutFlags, TableBreakData, TableBreakRange,
};
use document::objects::{ObjectType, TableStyle};
use document::types::{Color, LineWeight, Vector3};
use document::Document;

const INK: [f32; 4] = [0.5, 0.5, 0.5, 1.0];

/// A numbered colour as the screen shows it.
fn aci(index: u8) -> [f32; 4] {
    crate::display::tess_util::aci_to_rgba(&Color::Index(index))
}

fn sized(widths: &[f64], heights: &[f64]) -> Table {
    let mut table = Table::new(Vector3::ZERO, heights.len(), widths.len());
    for (column, width) in table.columns.iter_mut().zip(widths) {
        column.width = *width;
    }
    for (row, height) in table.rows.iter_mut().zip(heights) {
        row.height = *height;
    }
    table
}

fn draw(table: &Table, document: &Document) -> Vec<WireModel> {
    tessellate_table(table, document, false, INK, 1.0, 1.0, false)
}

type Segment = ([f64; 2], [f64; 2]);

/// The border lines of a wire.
fn segments(wire: &WireModel) -> Vec<Segment> {
    wire.points
        .split(|point| point[0].is_nan())
        .filter(|run| !run.is_empty())
        .map(|run| {
            assert_eq!(run.len(), 2, "a border is one straight line");
            let [a, b] = [run[0], run[1]].map(|p| [f64::from(p[0]), f64::from(p[1])]);
            (a, b)
        })
        .collect()
}

fn length(wires: &[WireModel]) -> f64 {
    let lines = wires.iter().flat_map(segments);
    lines.map(|(a, b)| (b[0] - a[0]).hypot(b[1] - a[1])).sum()
}

/// The cell's own style, with `property` set.
fn own_style(table: &mut Table, row: usize, column: usize, property: P) -> &mut CellStyle {
    let cell = table.cell_mut(row, column).unwrap();
    let style = cell.style.get_or_insert_with(CellStyle::new);
    style.property_flags.insert(property);
    style
}

/// The box round every text the table draws: [left, bottom, right, top].
fn text_box(wires: &[WireModel]) -> [f32; 4] {
    let texts: Vec<_> = wires.iter().filter(|wire| !wire.text_verts.is_empty()).collect();
    assert_eq!(texts.len(), 1, "the texts of a table are one wire");
    texts[0].aabb
}

fn close(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-4, "{a} is not {b}");
}

fn add_style(document: &mut Document, table: &mut Table, style: TableStyle) {
    let handle = document.allocate_handle();
    document.objects.insert(handle, ObjectType::TableStyle(Box::new(style)));
    table.table_style_handle = Some(handle);
}

/// Every line of the grid is drawn once, though two cells share it; the
/// line a merge covers is not drawn.
#[test]
fn the_grid_is_drawn_once_and_without_the_lines_inside_a_merge() {
    let document = Document::new();
    let mut table = sized(&[10.0, 10.0], &[5.0, 5.0]);
    // Three lines 20 long across, three lines 10 long down.
    close(length(&draw(&table, &document)), 90.0);
    // The line between the two cells of the first row.
    let between = |table: &Table| {
        let lines: Vec<Segment> = draw(table, &document).iter().flat_map(segments).collect();
        lines.iter().filter(|(a, b)| [a, b].iter().all(|p| p[0] == 10.0 && p[1] >= -5.0)).count()
    };
    assert_eq!(between(&table), 1);
    table.merge_cells(CellRange::new(0, 0, 0, 1));
    assert_eq!(between(&table), 0);
    assert!(draw(&sized(&[], &[]), &document).is_empty());
}

#[test]
fn an_edge_hidden_in_both_its_cells_is_not_drawn() {
    let document = Document::new();
    let mut table = sized(&[10.0, 10.0], &[5.0]);
    close(length(&draw(&table, &document)), 55.0);
    let hide = |border: &mut document::entities::table::CellBorder| {
        border.invisible = true;
        BorderPropertyFlags::INVISIBILITY
    };
    table.edit_cell_borders_on(0, 0, CellEdgeFlags::RIGHT, hide);
    close(length(&draw(&table, &document)), 55.0);
    table.edit_cell_borders_on(0, 1, CellEdgeFlags::LEFT, hide);
    close(length(&draw(&table, &document)), 50.0);
}

/// A double border is two lines its spacing apart, about the edge.
#[test]
fn a_border_draws_with_its_own_colour_weight_and_type() {
    let document = Document::new();
    let mut table = sized(&[10.0], &[5.0]);
    table.edit_cell_borders_on(0, 0, CellEdgeFlags::TOP, |border| {
        border.border_type = BorderType::Double;
        border.double_spacing = 0.5;
        border.color = Color::Index(1);
        border.line_weight = LineWeight::Value(50);
        BorderPropertyFlags::COLOR
    });
    let wires = draw(&table, &document);
    let red: Vec<&WireModel> = wires.iter().filter(|wire| wire.color != INK).collect();
    assert_eq!(red.len(), 1);
    assert_eq!(red[0].color, aci(1));
    // 0.50 mm at 96 pixels an inch.
    close(f64::from(red[0].line_weight_px), 0.5 / 25.4 * 96.0);
    let mut heights: Vec<f64> = segments(red[0]).iter().map(|(a, _)| a[1]).collect();
    heights.sort_by(f64::total_cmp);
    assert_eq!(heights, [-0.25, 0.25]);
    // A selected table draws in the selection colour alone.
    let selected = tessellate_table(&table, &document, true, INK, 1.0, 1.0, false);
    assert!(selected.iter().all(|wire| wire.color == WireModel::SELECTED));
}

/// A border's own linetype dashes that border only.
#[test]
fn a_border_with_a_linetype_is_dashed() {
    use document::tables::linetype::{LineType, LineTypeElement};
    let mut document = Document::new();
    let mut dashed = LineType::new("TWO-ONE");
    dashed.elements = vec![LineTypeElement::dash(2.0), LineTypeElement::space(1.0)];
    dashed.pattern_length = 3.0;
    dashed.handle = document.allocate_handle();
    let handle = dashed.handle;
    document.line_types.add(dashed).unwrap();
    let mut table = sized(&[10.0], &[5.0]);
    table.edit_cell_borders_on(0, 0, CellEdgeFlags::BOTTOM, |border| {
        border.line_type_handle = Some(handle);
        BorderPropertyFlags::LINE_TYPE
    });
    let mut patterns: Vec<(f64, f32)> = draw(&table, &document)
        .iter()
        .map(|wire| (length(std::slice::from_ref(wire)), wire.pattern_length()))
        .collect();
    patterns.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(patterns, [(10.0, 3.0), (20.0, 0.0)]);
}

/// A fill covers its cell; a merged one covers the whole block.
#[test]
fn a_filled_cell_is_covered_by_its_colour() {
    let document = Document::new();
    let mut table = sized(&[10.0, 10.0], &[5.0, 5.0]);
    let style = own_style(&mut table, 1, 1, P::BACKGROUND_COLOR);
    style.fill_enabled = true;
    style.background_color = Color::Index(3);
    let fill = |table: &Table| {
        let wires = draw(table, &document);
        let fills: Vec<_> = wires.iter().filter(|wire| !wire.fill_tris.is_empty()).collect();
        assert_eq!(fills.len(), 1);
        assert_eq!(fills[0].color, aci(3));
        let tris = &fills[0].fill_tris;
        let area: f32 = tris
            .as_chunks::<3>()
            .0
            .iter()
            .map(|t| ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1]) - (t[2][0] - t[0][0]) * (t[1][1] - t[0][1])).abs() / 2.0)
            .sum();
        let left = tris.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
        let top = tris.iter().map(|p| p[1]).fold(f32::MIN, f32::max);
        (area, left, top)
    };
    assert_eq!(fill(&table), (50.0, 10.0, -5.0));
    let cell = table.cell(1, 1).unwrap().clone();
    *table.cell_mut(1, 1).unwrap() = Default::default();
    *table.cell_mut(0, 0).unwrap() = cell;
    table.merge_cells(CellRange::new(0, 0, 1, 1));
    assert_eq!(fill(&table), (200.0, 0.0, 0.0));
}

/// The title, header and data rows draw as the table style's rows of those
/// names; a row or cell that names another role draws as that one.
#[test]
fn rows_draw_in_the_colours_of_their_role() {
    let mut document = Document::new();
    let mut table = sized(&[10.0], &[5.0; 3]);
    let mut style = TableStyle::standard();
    for (row, color) in [
        (&mut style.title_row_style, 1),
        (&mut style.header_row_style, 3),
        (&mut style.data_row_style, 5),
    ] {
        row.fill_enabled = true;
        row.fill_color = Color::Index(color);
    }
    add_style(&mut document, &mut table, style);
    let fills = |table: &Table, document: &Document| -> Vec<(f32, [f32; 4])> {
        let mut fills: Vec<(f32, [f32; 4])> = draw(table, document)
            .iter()
            .flat_map(|wire| {
                wire.fill_tris.as_chunks::<6>().0.iter().map(|cell| {
                    (cell.iter().map(|p| p[1]).fold(f32::MIN, f32::max), wire.color)
                }).collect::<Vec<_>>()
            })
            .collect();
        fills.sort_by(|a, b| b.0.total_cmp(&a.0));
        fills
    };
    let [red, green, blue] = [1, 3, 5].map(aci);
    assert_eq!(fills(&table, &document), [(0.0, red), (-5.0, green), (-10.0, blue)]);
    table.rows[2].style_id = 1;
    assert_eq!(fills(&table, &document)[2].1, red);
}

/// The nine places of a cell's text, in a cell with plenty of room.
#[test]
fn a_text_sits_where_its_alignment_puts_it() {
    let document = Document::new();
    let mut table = sized(&[30.0], &[30.0]);
    table.set_cell_text(0, 0, "H");
    for alignment in 1..=9 {
        let style = own_style(
            &mut table,
            0,
            0,
            P::ALIGNMENT | P::TEXT_HEIGHT | P::MARGIN_LEFT | P::MARGIN_RIGHT | P::MARGIN_TOP | P::MARGIN_BOTTOM,
        );
        style.alignment = alignment;
        style.text_height = 1.0;
        style.set_margins(3.0);
        let [left, bottom, right, top] = text_box(&draw(&table, &document));
        let (x, y) = ((left + right) / 2.0, (bottom + top) / 2.0);
        let column = [(3.0, 5.0), (14.0, 16.0), (25.0, 27.0)][(alignment as usize - 1) % 3];
        let row = [(-5.0, -3.0), (-16.0, -14.0), (-27.0, -25.0)][(alignment as usize - 1) / 3];
        assert!((column.0..=column.1).contains(&x), "{alignment}: x {x}");
        assert!((row.0..=row.1).contains(&y), "{alignment}: y {y}");
    }
}

/// A cell's text reads along the table's direction, turned by its own angle.
#[test]
fn a_texts_own_angle_turns_it_in_its_cell() {
    let document = Document::new();
    let mut table = sized(&[30.0], &[30.0]);
    table.set_cell_text(0, 0, "HHHHHH");
    let angles = |table: &Table| -> Vec<f32> {
        let wires = draw(table, &document);
        wires.iter().flat_map(|wire| wire.searchable_text.iter().map(|run| run.rotation)).collect()
    };
    assert_eq!(angles(&table), [0.0]);
    let quarter = std::f64::consts::FRAC_PI_2;
    own_style(&mut table, 0, 0, P::ROTATION).rotation = quarter;
    assert_eq!(angles(&table), [quarter as f32]);
    let [left, bottom, right, top] = text_box(&draw(&table, &document));
    assert!(top - bottom > right - left, "a row of letters stands upright");
    // The content's own angle goes before its cell's.
    let content = &mut table.cell_mut(0, 0).unwrap().contents[0];
    content.format_property_flags = P::ROTATION.bits() as i32;
    content.rotation = 0.0;
    assert_eq!(angles(&table), [0.0]);
}

/// The nearest colour wins: the letters' own, the content's, the cell's.
#[test]
fn a_texts_colour_comes_from_the_nearest_that_sets_one() {
    let document = Document::new();
    let mut table = sized(&[30.0], &[30.0]);
    table.set_cell_text(0, 0, "H");
    let color = |table: &Table| -> [f32; 4] {
        let wires = draw(table, &document);
        let runs: Vec<_> = wires.iter().flat_map(|wire| wire.searchable_text.to_vec()).collect();
        assert_eq!((runs.len(), runs[0].text.as_str()), (1, "H"));
        runs[0].color
    };
    assert_eq!(color(&table), INK);
    own_style(&mut table, 0, 0, P::CONTENT_COLOR).content_color = Color::Index(1);
    assert_eq!(color(&table), aci(1));
    table.cell_mut(0, 0).unwrap().contents[0].color = Color::Index(3);
    assert_eq!(color(&table), aci(3));
    table.set_cell_text(0, 0, "{\\C5;H}");
    assert_eq!(table.cell(0, 0).unwrap().contents[0].color, Color::Index(3), "the content keeps its own");
    assert_eq!(color(&table), aci(5));
}

/// Where a file stores the centre of a content, from the cell's top left, it
/// is drawn there.
#[test]
fn a_stored_content_centre_places_the_text() {
    let document = Document::new();
    let mut table = sized(&[30.0], &[30.0]);
    table.set_cell_text(0, 0, "H");
    table.block_record_handle = Some(document::Handle::new(0x77));
    let zero = Vector3::ZERO;
    table.cell_mut(0, 0).unwrap().contents[0].geometry = Some(CellContentGeometry {
        distance_to_top_left: zero,
        distance_to_center: Vector3::new(8.0, -20.0, 0.0),
        width: 1.0,
        height: 1.0,
        outer_width: 1.0,
        outer_height: 1.0,
        flags: 0,
    });
    let [left, bottom, right, top] = text_box(&draw(&table, &document));
    assert!((left + right - 16.0).abs() < 0.2, "x {left} {right}");
    assert!((bottom + top + 40.0).abs() < 0.2, "y {bottom} {top}");
}

/// Contents of 4 by 2 and 6 by 4 in a box 20 wide and 10 high.
#[test]
fn several_contents_of_a_cell_share_its_box() {
    let sizes = [(4.0, 2.0), (6.0, 4.0)];
    let bounds = [0.0, 0.0, 20.0, 10.0];
    let place = |layout, alignment| fallback_content_centers(bounds, &sizes, layout, alignment, 1.0, 1.0);
    // Top left, side by side: the lower one is centred on the taller.
    assert_eq!(place(ContentLayoutFlags::FLOW, 1), [(2.0, 2.0), (8.0, 2.0)]);
    assert_eq!(place(ContentLayoutFlags::STACKED_HORIZONTAL, 1), [(2.0, 2.0), (8.0, 2.0)]);
    // Bottom right, on top of each other: 2 + 1 + 4 high.
    assert_eq!(place(ContentLayoutFlags::STACKED_VERTICAL, 9), [(18.0, 4.0), (17.0, 8.0)]);
    // Middle centre: a row 11 wide and 4 high.
    assert_eq!(place(ContentLayoutFlags::FLOW, 5), [(6.5, 5.0), (12.5, 5.0)]);
    // Flowing contents wrap where the box ends.
    let narrow = fallback_content_centers([0.0, 0.0, 8.0, 10.0], &sizes, ContentLayoutFlags::FLOW, 1, 1.0, 1.0);
    assert_eq!(narrow, [(2.0, 1.0), (3.0, 5.0)]);
    assert!(fallback_content_centers(bounds, &[], ContentLayoutFlags::FLOW, 1, 1.0, 1.0).is_empty());
}

/// Two contents stacked in one cell are drawn one under the other.
#[test]
fn stacked_contents_are_drawn_one_under_the_other() {
    let document = Document::new();
    let mut table = sized(&[30.0], &[30.0]);
    table.cell_mut(0, 0).unwrap().contents = vec![CellContent::text("AA"), CellContent::text("BB")];
    own_style(&mut table, 0, 0, P::CONTENT_LAYOUT).layout_flags = ContentLayoutFlags::STACKED_VERTICAL;
    let wires = draw(&table, &document);
    let runs: Vec<_> = wires.iter().flat_map(|wire| wire.searchable_text.to_vec()).collect();
    let texts: Vec<&str> = runs.iter().map(|run| run.text.as_str()).collect();
    assert_eq!(texts, ["AA", "BB"]);
    assert!(runs[0].origin[1] > runs[1].origin[1]);
}

/// Six rows of 2 broken at 5: two rows a piece. The next piece starts beside
/// or under the one before, past the spacing.
#[test]
fn a_broken_table_goes_on_in_the_next_piece() {
    let document = Document::new();
    let mut table = sized(&[10.0], &[2.0; 6]);
    table.break_options = BreakOptionFlags::ENABLE_BREAKS;
    table.break_spacing = 3.0;
    table.break_data = vec![TableBreakData { position: Vector3::ZERO, height: 5.0, flags: 0 }];
    let (_, rows) = table_offsets(&table, 1.0);
    let run = RowRun { h: Vec3::X, down: Vec3::NEG_Y, row_offsets: &rows, scale: 1.0 };
    let place = |table: &Table, row: usize| {
        let (origin, top) = break_frame_for_row(table, &document, row, run);
        (origin.x, origin.y, top)
    };
    for (direction, second, third) in [
        (BreakFlowDirection::Right, (13.0, 0.0), (26.0, 0.0)),
        (BreakFlowDirection::Left, (-13.0, 0.0), (-26.0, 0.0)),
        (BreakFlowDirection::Vertical, (0.0, -8.0), (0.0, -16.0)),
    ] {
        table.break_flow_direction = direction;
        assert_eq!(place(&table, 1), (0.0, 0.0, 2.0));
        assert_eq!(place(&table, 2), (second.0, second.1, 0.0), "{direction:?}");
        assert_eq!(place(&table, 5), (third.0, third.1, 2.0), "{direction:?}");
    }
    // Three pieces 10 by 4 with a line across the middle.
    close(length(&draw(&table, &document)), 3.0 * (30.0 + 8.0));

    // Placed by hand: each piece where the drawing says, each its height.
    table.break_options |= BreakOptionFlags::ALLOW_MANUAL_POSITIONS | BreakOptionFlags::ALLOW_MANUAL_HEIGHTS;
    let at = |x: f64, y: f64, height: f64| TableBreakData { position: Vector3::new(x, y, 0.0), height, flags: 0 };
    table.break_data = vec![at(0.0, 0.0, 2.0), at(50.0, 7.0, 8.0), at(90.0, 1.0, 9.0)];
    assert_eq!(place(&table, 0), (0.0, 0.0, 0.0));
    assert_eq!(place(&table, 1), (50.0, 7.0, 0.0));
    assert_eq!(place(&table, 4), (50.0, 7.0, 6.0));
    assert_eq!(place(&table, 5), (90.0, 1.0, 0.0));

    // Stored pieces that cover every row are taken as they are; pieces with
    // a gap between them are not.
    let range = |x: f64, start_row, end_row| TableBreakRange { position: Vector3::new(x, 0.0, 0.0), start_row, end_row };
    table.break_ranges = vec![range(40.0, 3, 5), range(0.0, 0, 2)];
    assert_eq!(place(&table, 4), (40.0, 0.0, 2.0));
    table.break_ranges[0].start_row = 4;
    assert_eq!(place(&table, 4), (50.0, 7.0, 6.0));
}

/// Repeated labels: the title row again on top of every piece, the last row
/// again under every piece.
#[test]
fn repeated_label_rows_are_drawn_in_every_piece() {
    let document = Document::new();
    let mut table = sized(&[10.0], &[2.0; 6]);
    table.break_options =
        BreakOptionFlags::ENABLE_BREAKS | BreakOptionFlags::REPEAT_TOP_LABELS | BreakOptionFlags::REPEAT_BOTTOM_LABELS;
    table.break_spacing = 3.0;
    table.break_data = vec![TableBreakData { position: Vector3::ZERO, height: 4.0, flags: 0 }];
    let (_, rows) = table_offsets(&table, 1.0);
    let run = RowRun { h: Vec3::X, down: Vec3::NEG_Y, row_offsets: &rows, scale: 1.0 };
    let places = |row: usize| -> Vec<(f32, f32)> {
        break_frames_for_row(&table, &document, row, run, (1, 1))
            .into_iter()
            .map(|(origin, top)| (origin.x, top))
            .collect()
    };
    // The title, on top of each of the three pieces.
    assert_eq!(places(0), [(0.0, 0.0), (13.0, 0.0), (26.0, 0.0)]);
    assert_eq!(places(1), [(0.0, 2.0)]);
    // The rows of a later piece start under the repeated title.
    assert_eq!(places(2), [(13.0, 2.0)]);
    assert_eq!(places(3), [(13.0, 4.0)]);
    // The last row: in its own piece, under the 4 of the first piece and
    // under the title and the 4 of the second.
    assert_eq!(places(5), [(26.0, 4.0), (0.0, 4.0), (13.0, 6.0)]);
}

/// A table inside a block is drawn from its cells too: its grid without the
/// hidden edges, and its texts, at the insertion point.
#[test]
fn a_table_inside_a_block_draws_its_grid_and_texts() {
    let document = Document::new();
    let mut table = sized(&[10.0, 10.0], &[5.0]);
    table.insertion_point = Vector3::new(500_000.25, 4_000_000.5, 7.0);
    let drawn = |table: &Table| {
        let render = table.to_render(&document).expect("a table with cells draws");
        let RenderObject::Lines(points) = render.object else { panic!("lines") };
        points
    };
    let grid = drawn(&table);
    assert_eq!(grid.iter().filter(|p| !p[0].is_nan()).count(), 14, "seven edges");
    let real = || grid.iter().filter(|p| !p[0].is_nan());
    assert_eq!(real().map(|p| p[0]).fold(f64::MAX, f64::min), 500_000.25);
    assert_eq!(real().map(|p| p[0]).fold(f64::MIN, f64::max), 500_020.25);
    assert_eq!(real().map(|p| p[1]).fold(f64::MAX, f64::min), 3_999_995.5);
    assert!(real().all(|p| p[2] == 7.0));

    for (column, left) in [(0, false), (1, true)] {
        let style = table.cell_mut(0, column).unwrap().style.get_or_insert_with(CellStyle::new);
        let border = if left { &mut style.left_border } else { &mut style.right_border };
        border.invisible = true;
    }
    assert_eq!(drawn(&table).iter().filter(|p| !p[0].is_nan()).count(), 12);
    let plain = drawn(&table).len();
    table.set_cell_text(0, 0, "H");
    let with_text = drawn(&table);
    assert!(with_text.len() > plain);
    for p in with_text[plain..].iter().filter(|p| !p[0].is_nan()) {
        assert!((500_000.25..500_010.25).contains(&p[0]) && (3_999_995.5..4_000_000.5).contains(&p[1]), "{p:?}");
    }
    assert!(sized(&[], &[]).to_render(&document).is_none());
}

/// A block of a 2 by 1 line's box, and an attribute, in the only cell.
fn block_cell(document: &mut Document, width: f64, height: f64) -> Table {
    use document::entities::{AttributeDefinition, Block, BlockEnd, EntityType, Line};
    let owner = document.allocate_handle();
    let mut record = document::tables::BlockRecord::new("TAG");
    record.handle = owner;
    document.block_records.add(record).unwrap();
    let mut line = Line::new();
    line.start = Vector3::new(4.0, 4.0, 0.0);
    line.end = Vector3::new(6.0, 5.0, 0.0);
    let mut number = AttributeDefinition::new("NO".to_string(), "Number".to_string(), "0".to_string());
    number.insertion_point = Vector3::new(4.5, 4.25, 0.0);
    number.height = 0.1;
    for mut entity in [
        EntityType::Block(Box::new(Block::new("TAG", Vector3::ZERO))),
        EntityType::Line(line),
        EntityType::AttributeDefinition(Box::new(number)),
        EntityType::BlockEnd(BlockEnd::new()),
    ] {
        entity.common_mut().owner_handle = owner;
        document.add_entity(entity).unwrap();
    }
    let mut table = sized(&[width], &[height]);
    let cell = table.cell_mut(0, 0).unwrap();
    cell.contents = vec![CellContent::block(owner)];
    cell.cell_type = CellType::Block;
    table
}

/// The corners of the block's line as placed in the table.
fn placed_line(document: &Document, table: &Table) -> [Vector3; 2] {
    let inserts = block_cell_inserts(table, document, 1.0);
    assert_eq!(inserts.len(), 1);
    let transform = crate::entities::block_ref::insert_transform(document, &inserts[0]);
    [Vector3::new(4.0, 4.0, 0.0), Vector3::new(6.0, 5.0, 0.0)].map(|p| transform.apply(p))
}

#[test]
fn a_block_sits_in_its_cell_by_its_alignment_scale_and_angle() {
    let mut document = Document::new();
    let mut table = block_cell(&mut document, 20.0, 10.0);
    let near = |table: &Table, document: &Document, expected: [[f64; 2]; 2]| {
        for (p, [x, y]) in placed_line(document, table).into_iter().zip(expected) {
            close(p.x, x);
            close(p.y, y);
        }
    };
    // Its box, 2 by 1, about the middle of the cell.
    near(&table, &document, [[9.0, -5.5], [11.0, -4.5]]);

    let style = own_style(
        &mut table,
        0,
        0,
        P::ALIGNMENT | P::MARGIN_LEFT | P::MARGIN_TOP | P::MARGIN_RIGHT | P::MARGIN_BOTTOM,
    );
    style.alignment = 1;
    style.set_margins(1.0);
    near(&table, &document, [[1.0, -2.0], [3.0, -1.0]]);
    own_style(&mut table, 0, 0, P::BLOCK_SCALE).scale = 3.0;
    near(&table, &document, [[1.0, -4.0], [7.0, -1.0]]);
    own_style(&mut table, 0, 0, P::ALIGNMENT).alignment = 9;
    near(&table, &document, [[13.0, -9.0], [19.0, -6.0]]);
    // A quarter turn: 3 wide and 6 high, still against the corner's margins.
    own_style(&mut table, 0, 0, P::ROTATION).rotation = std::f64::consts::FRAC_PI_2;
    near(&table, &document, [[19.0, -9.0], [16.0, -3.0]]);
}

/// Fitted to a cell 20 by 10 with margins of 1: 8 high allows 8 times, 18
/// wide allows 9 times.
#[test]
fn a_fitted_block_is_as_large_as_the_margins_allow() {
    let mut document = Document::new();
    let mut table = block_cell(&mut document, 20.0, 10.0);
    own_style(&mut table, 0, 0, P::MARGIN_LEFT | P::MARGIN_TOP | P::MARGIN_RIGHT | P::MARGIN_BOTTOM).set_margins(1.0);
    table.cell_mut(0, 0).unwrap().auto_fit = true;
    let [a, b] = placed_line(&document, &table);
    close(b.x - a.x, 16.0);
    close(b.y - a.y, 8.0);
    close(a.y, -9.0);
}

/// The attribute values a cell stores are drawn at the block's definitions.
#[test]
fn a_block_cell_fills_in_its_attributes() {
    let mut document = Document::new();
    let mut table = block_cell(&mut document, 20.0, 10.0);
    let definition = document
        .entities()
        .find(|entity| matches!(entity, document::EntityType::AttributeDefinition(_)))
        .map(|entity| entity.common().handle)
        .unwrap();
    table.cell_mut(0, 0).unwrap().contents[0].attributes = vec![document::entities::table::TableAttribute {
        definition_handle: definition,
        value: "17".to_string(),
        index: 0,
    }];
    let insert = block_cell_inserts(&table, &document, 1.0).remove(0);
    assert_eq!(insert.attributes.len(), 1);
    let attribute = &insert.attributes[0];
    assert_eq!((attribute.tag.as_str(), attribute.get_value()), ("NO", "17"));
    // Half right of and a quarter over the line's start, at (9, -5.5).
    close(attribute.insertion_point.x, 9.5);
    close(attribute.insertion_point.y, -5.25);
}
