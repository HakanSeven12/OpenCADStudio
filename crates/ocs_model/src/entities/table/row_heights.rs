//! Row heights that follow the cell texts, and the stored cell geometry.

use super::*;
use crate::entities::text_support::MTextLayout;

/// After an edit of a table: text typed into a cell that has a data type
/// is read as that type and shown in its format, and a row lower than the
/// wrapped text of its cells grows to hold it (rows never shrink — the
/// stored height is the row's minimum). Returns whether the table changed.
pub fn settle_table(table: &mut Table, document: &document::Document) -> bool {
    use document::entities::table::CellValueType as V;
    let mut changed = false;
    for row in 0..table.rows.len() {
        for column in 0..table.columns.len() {
            let Some((kind, picture)) = cell_data_kind(table, row, column) else {
                continue;
            };
            if matches!(kind, 4 | 7) {
                continue;
            }
            let Some(content) = table
                .cell(row, column)
                .and_then(|cell| cell.contents.first())
                .filter(|c| c.block_handle.is_none() && c.field_handle.is_none())
                .filter(|c| matches!(c.value.value_type, V::String | V::Unknown))
            else {
                continue;
            };
            if let TypedValue::Converted(value) =
                typed_cell_value(document, &content.value, kind, &picture)
            {
                if value.display() != content.value.display()
                    || value.value_type != content.value.value_type
                {
                    if let Some(content) = table
                        .cell_mut(row, column)
                        .and_then(|cell| cell.contents.first_mut())
                    {
                        content.value = value;
                        changed = true;
                    }
                }
            }
        }
    }
    let needed = fitted_row_heights(table, document);
    for (row, height) in table.rows.iter_mut().zip(needed) {
        if height > row.height + 1e-9 {
            row.height = height;
            changed = true;
        }
    }
    changed
}

/// The laid-out text of a table cell: the cell (first row and column of a
/// merge, and its last row and column), the text block's height by its
/// lines, the width and height of the drawn ink, and the cell's left,
/// right, top and bottom margins.
pub(super) struct CellTextExtent {
    pub(super) row: usize,
    pub(super) column: usize,
    pub(super) last_row: usize,
    pub(super) last_column: usize,
    pub(super) height: f64,
    pub(super) ink: [f64; 2],
    pub(super) margins: [f64; 4],
    /// Top and bottom margins the text is drawn between (half the text
    /// height where none is set), which a row is fitted with.
    pub(super) drawn_margins: [f64; 2],
    /// Left and right margins the text is drawn between.
    pub(super) side_margins: [f64; 2],
    /// The height of the text itself, and whether the cell shows none.
    pub(super) text_height: f64,
    pub(super) empty: bool,
}

/// `text` wrapped at `width`; with `words`, only between words.
fn wrapped_cell_text(
    text: &str,
    height: f64,
    width: f64,
    style: &ResolvedTextStyle,
    words: bool,
) -> MTextLayout {
    layout_mtext(&MTextRenderOpts {
        layer_color: None,
        columns: Default::default(),
        value: text,
        insertion: [0.0; 3],
        height: height as f32,
        rect_w: width.max(0.0) as f32,
        rotation: 0.0,
        style,
        attach_h_anchor: 0.0,
        v_anchor: MTextVAnchor::Top,
        line_spacing_factor: 1.0,
        exact_line_spacing: false,
        rectangle_height: 0.0,
        vertical_text: false,
        want_glyph_boxes: false,
        break_long_words: !words,
    })
}

/// The width and height of a laid out text's ink. `lines_height` runs from
/// the first line's top to the last baseline; a `blank` text has no width
/// and one text height.
fn text_ink(layout: &MTextLayout, text_height: f64, lines_height: f64, blank: bool) -> [f64; 2] {
    let (mut low, mut high) = ([f64::MAX; 2], [f64::MIN; 2]);
    for run in &layout.strokes {
        let (strokes, fill_tris) = run.outlines();
        for point in strokes.iter().flatten().chain(fill_tris.iter()) {
            for axis in 0..2 {
                let at = run.origin[axis] + f64::from(point[axis]);
                low[axis] = low[axis].min(at);
                high[axis] = high[axis].max(at);
            }
        }
    }
    // Ink left of the text start (a first glyph's negative side
    // bearing: Arial A, j) is not counted (measured: ABC 4130 units).
    // Upright, the box spans at least the lines' text height, from
    // the first line's top to the last baseline (txt "x": 4.5).
    if low[0] <= high[0] && !blank {
        [
            high[0] - low[0].max(0.0),
            high[1].max(0.0) - low[1].min(-lines_height),
        ]
    } else {
        [0.0, text_height]
    }
}

/// Lays out the text of every text cell in its wrapped width. A cell
/// whose text content is empty has no ink: no width, one text height.
/// With `blank_cells`, a cell without any content counts as such an empty
/// one (row fitting); without, it is left out (stored cell geometry).
/// With `words`, every word takes a line of its own, so the ink is as wide
/// as the longest word.
// ponytail: lays out every text cell; cache per cell if large tables slow edits.
pub(super) fn cell_text_extents(
    table: &Table,
    document: &document::Document,
    blank_cells: bool,
    words: bool,
) -> Vec<CellTextExtent> {
    let blank = document::entities::table::CellContent::new();
    use document::entities::table::CellStylePropertyFlags as P;
    let table_style =
        table
            .table_style_handle
            .and_then(|handle| match document.objects.get(&handle) {
                Some(document::objects::ObjectType::TableStyle(style)) => Some(&**style),
                _ => None,
            });
    let title_suppressed = resolved_title_suppressed(table, table_style);
    let header_suppressed = resolved_header_suppressed(table, table_style);
    let (h_margin, v_margin) = resolved_table_margins(table, table_style);
    let text_styles = CellTextStyles::of(document);
    let merged = has_merged_cells(table);
    let mut extents = Vec::new();
    for (ri, row) in table.rows.iter().enumerate() {
        for (ci, cell) in row.cells.iter().enumerate() {
            // Looking up a merged cell goes through the whole table.
            let span = if merged {
                merged_owner_and_span(table, ri, ci)
            } else {
                Some((ri, ci, ri, ci))
            };
            let Some((r0, c0, r1, c1)) = span else {
                continue;
            };
            if r0 != ri || c0 != ci {
                continue;
            }
            let content = match cell.contents.first() {
                Some(content) if content.block_handle.is_some() => continue,
                Some(content) => content,
                None if blank_cells => &blank,
                None => continue,
            };
            let text = cell.text_value();
            let role = table_style.map(|ts| {
                match cell_role_kind(table, title_suppressed, header_suppressed, ri, ci) {
                    0 => &ts.title_row_style,
                    1 => &ts.header_row_style,
                    _ => &ts.data_row_style,
                }
            });
            let height =
                cell_text_height(table, row, ci, cell, content, role.map(|s| s.text_height))
                    .unwrap_or(0.18);
            let style_handle = cell_text_style_or_standard(
                document,
                table,
                row,
                ci,
                cell,
                Some(content),
                row_style_text_style(document, role),
            );
            let resolved = ResolvedTextStyle {
                is_backward: false,
                is_upside_down: false,
                is_vertical: false,
                ..text_styles.get(style_handle).clone()
            };
            let margin = |property: P, fallback: f64| {
                style_for_property(table, row, ci, cell, property)
                    .map(|style| match property {
                        P::MARGIN_LEFT => style.margin_left,
                        P::MARGIN_RIGHT => style.margin_right,
                        P::MARGIN_TOP => style.margin_top,
                        _ => style.margin_bottom,
                    })
                    .filter(|margin| margin_in_scale(*margin, height))
                    .unwrap_or(if fallback > 0.0 {
                        side_margin(fallback, height)
                    } else {
                        fallback
                    })
            };
            // The side margins the text is drawn between: the cell's own,
            // else the table's (half the text height when it has none).
            let side = |property: P| {
                style_for_property(table, row, ci, cell, property)
                    .map(|style| match property {
                        P::MARGIN_LEFT => style.margin_left,
                        _ => style.margin_right,
                    })
                    .filter(|margin| *margin > 1e-6 && margin_in_scale(*margin, height))
                    .unwrap_or(side_margin(h_margin, height))
            };
            let width: f64 = table.columns[ci..=c1.min(table.columns.len() - 1)]
                .iter()
                .map(|column| column.width)
                .sum::<f64>()
                - side(P::MARGIN_LEFT)
                - side(P::MARGIN_RIGHT);
            // A box just too wide to count as none: one word to a line.
            let width = if words { 0.11 * height } else { width };
            let layout = wrapped_cell_text(text, height, width, &resolved, words);
            let lines = layout.line_count.max(1) as f64;
            // First baseline to last, as the lines are drawn: a line whose ink
            // rises above its capitals (an accent, a round C) sits lower by
            // that much, which adds up over many lines.
            let drop = match (layout.line_baselines.first(), layout.line_baselines.last()) {
                (Some(first), Some(last)) => f64::from(first - last),
                _ => 0.0,
            }
            .max((lines - 1.0) * layout.line_height as f64);
            let empty = text.trim().is_empty();
            let ink = text_ink(&layout, height, height + drop, empty);
            extents.push(CellTextExtent {
                row: ri,
                column: ci,
                last_row: r1,
                last_column: c1,
                height: height + drop,
                ink,
                text_height: height,
                empty,
                margins: [
                    margin(P::MARGIN_LEFT, h_margin),
                    margin(P::MARGIN_RIGHT, h_margin),
                    margin(P::MARGIN_TOP, v_margin),
                    margin(P::MARGIN_BOTTOM, v_margin),
                ],
                side_margins: [side(P::MARGIN_LEFT), side(P::MARGIN_RIGHT)],
                drawn_margins: [P::MARGIN_TOP, P::MARGIN_BOTTOM].map(|property| {
                    let set = margin(property, 0.0);
                    if set > 1e-6 {
                        set
                    } else {
                        side_margin(v_margin, height)
                    }
                }),
            });
        }
    }
    extents
}

/// The height each row needs for the wrapped text of its single-row cells:
/// the text height, the line spacing for each further line, and the
/// cell's top and bottom margins (measured: 4.5 text, 1.5 margins — two
/// lines 15, four 30).
pub(super) fn fitted_row_heights(table: &Table, document: &document::Document) -> Vec<f64> {
    let mut needed = vec![0.0f64; table.rows.len()];
    // A cell without content counts as one blank line, so an empty row
    // keeps the height of a line and its margins.
    let extents = cell_text_extents(table, document, true, false);
    // Its line is no higher than the text the table does show: the style's
    // own height can be many times that.
    let largest = extents
        .iter()
        .filter(|extent| !extent.empty)
        .map(|extent| extent.text_height)
        .reduce(f64::max);
    for extent in extents {
        if extent.last_row == extent.row {
            let shown = largest.filter(|_| extent.empty).unwrap_or(f64::MAX);
            let need = if extent.height > shown {
                shown + 2.0 * side_margin(0.0, shown).min(extent.drawn_margins[0])
            } else {
                extent.height + extent.drawn_margins[0] + extent.drawn_margins[1]
            };
            needed[extent.row] = needed[extent.row].max(need);
        }
    }
    needed
}

/// Text heights a table lost: its cells set none, so they take the table
/// style's, which is higher than their row, while the table's stored picture
/// shows text that fits. The first edit drops the picture and redraws the
/// table at the style's height, so such cells take the height their picture
/// shows (by their text, else the picture's most common one). Run when a
/// drawing is opened.
pub fn restore_table_text_heights(document: &mut document::Document) {
    use document::entities::table::CellStylePropertyFlags as P;
    use document::EntityType;
    let mut restored = Vec::new();
    for entity in document.entities() {
        let EntityType::Table(table) = entity else {
            continue;
        };
        let Some(record) = table
            .block_record_handle
            .and_then(|handle| document.block_records.iter().find(|r| r.handle == handle))
        else {
            continue;
        };
        let style = table
            .table_style_handle
            .and_then(|handle| match document.objects.get(&handle) {
                Some(document::objects::ObjectType::TableStyle(style)) => Some(&**style),
                _ => None,
            });
        let Some(style) = style else { continue };
        let title = resolved_title_suppressed(table, Some(style));
        let header = resolved_header_suppressed(table, Some(style));
        let mut lost = Vec::new();
        for (ri, row) in table.rows.iter().enumerate() {
            for (ci, cell) in row.cells.iter().enumerate() {
                let blank = document::entities::table::CellContent::new();
                let content = cell.contents.first().unwrap_or(&blank);
                if content.block_handle.is_some()
                    || (content.sets(P::TEXT_HEIGHT) && content.text_height > 1e-6)
                    || style_for_property(table, row, ci, cell, P::TEXT_HEIGHT)
                        .is_some_and(|style| style.text_height > 1e-6)
                {
                    continue;
                }
                let inherited = match cell_role_kind(table, title, header, ri, ci) {
                    0 => style.title_row_style.text_height,
                    1 => style.header_row_style.text_height,
                    _ => style.data_row_style.text_height,
                };
                if inherited > row.height {
                    lost.push((ri, ci));
                }
            }
        }
        if lost.is_empty() {
            continue;
        }
        let shown: Vec<(&str, f64)> = record
            .entity_handles
            .iter()
            .filter_map(|handle| match document.get_entity(*handle) {
                Some(EntityType::MText(text)) => Some((text.value.as_str(), text.height)),
                Some(EntityType::Text(text)) => Some((text.value.as_str(), text.height)),
                _ => None,
            })
            .filter(|(_, height)| *height > 1e-6)
            .collect();
        let Some(common) = shown
            .iter()
            .map(|(_, height)| *height)
            .max_by_key(|h| shown.iter().filter(|(_, o)| (o - h).abs() < 1e-9).count())
        else {
            continue;
        };
        let mut next = (**table).clone();
        let mut changed = false;
        for (ri, ci) in lost {
            let text = table.rows[ri].cells[ci].text_value();
            let height = shown
                .iter()
                .find(|(value, _)| !text.is_empty() && *value == text)
                .map_or(common, |(_, height)| *height);
            if height <= table.rows[ri].height {
                let style = next.rows[ri].cells[ci].style.get_or_insert_with(Default::default);
                style.text_height = height;
                style.property_flags.insert(P::TEXT_HEIGHT);
                changed = true;
            }
        }
        if changed {
            restored.push((table.common.handle, next));
        }
    }
    for (handle, next) in restored {
        if let Some(EntityType::Table(table)) = document.get_entity_mut(handle) {
            **table = next;
        }
    }
}

/// Stores where each cell's content sits, as a DXF file keeps it beside
/// the table (measured): every cell its size with the margins around its
/// text; a text cell its text block too — the box of the drawn ink, the
/// offsets of the box's top left corner and of its alignment point from
/// the cell's top left corner, and the box's width and height. Cells
/// without content keep only the margins. Each cell's flag is 7 when the
/// table changed since it was opened or last saved (`modified`), else the
/// flag it holds (a file's 7 stays until the table changes and saves), 3
/// by default.
pub fn store_cell_geometry(
    table: &mut Table,
    document: &document::Document,
    modified: bool,
) {
    let table_style =
        table
            .table_style_handle
            .and_then(|handle| match document.objects.get(&handle) {
                Some(document::objects::ObjectType::TableStyle(style)) => Some(style.clone()),
                _ => None,
            });
    let (h_margin, v_margin) = resolved_table_margins(table, table_style.as_deref());
    let title_suppressed = resolved_title_suppressed(table, table_style.as_deref());
    let header_suppressed = resolved_header_suppressed(table, table_style.as_deref());
    let mut placed = Vec::new();
    for extent in cell_text_extents(table, document, false, false) {
        let row = &table.rows[extent.row];
        let cell = &row.cells[extent.column];
        let role = table_style.as_ref().map(|ts| {
            match cell_role_kind(
                table,
                title_suppressed,
                header_suppressed,
                extent.row,
                extent.column,
            ) {
                0 => ts.title_row_style.alignment as i32,
                1 => ts.header_row_style.alignment as i32,
                _ => ts.data_row_style.alignment as i32,
            }
        });
        let align =
            cell_content_alignment(table, row, extent.column, cell, cell.contents.first(), role);
        let last_column = extent.last_column.min(table.columns.len() - 1);
        let last_row = extent.last_row.min(table.rows.len() - 1);
        let cell_width: f64 = table.columns[extent.column..=last_column]
            .iter()
            .map(|column| column.width)
            .sum();
        let cell_height: f64 = table.rows[extent.row..=last_row]
            .iter()
            .map(|row| row.height)
            .sum();
        let [left, right, top, bottom] = extent.margins;
        // The stored width runs 0.1 past the ink of any text that has
        // width (measured alike for txt, romans and Arial at heights 2.5 to
        // 10; a single stroke, like txt's "i", stays 0).
        let [ink_width, h] = extent.ink;
        let w = if ink_width > 1e-9 {
            ink_width + 0.1
        } else {
            0.0
        };
        let (column_step, row_step) = ((align - 1).rem_euclid(3), (align - 1).div_euclid(3));
        let x = match column_step {
            0 => left,
            1 => (cell_width - w) / 2.0,
            _ => cell_width - right - w,
        };
        let y = match row_step {
            0 => -top,
            1 => -(cell_height - h) / 2.0,
            _ => -(cell_height - bottom - h),
        };
        placed.push((
            extent.row,
            extent.column,
            w + left + right,
            h + top + bottom,
            document::entities::table::CellContentGeometry {
                distance_to_top_left: document::types::Vector3::new(x, y, 0.0),
                distance_to_center: document::types::Vector3::new(
                    x + w * column_step as f64 / 2.0,
                    y - h * row_step as f64 / 2.0,
                    0.0,
                ),
                width: w,
                height: h,
                outer_width: w,
                outer_height: h,
                flags: 0,
            },
        ));
    }
    for row in &mut table.rows {
        for cell in &mut row.cells {
            cell.geometry_data_flag = if modified || cell.geometry_data_flag & 4 != 0 {
                7
            } else {
                3
            };
            cell.geometry_width_with_gap = 2.0 * h_margin;
            cell.geometry_height_with_gap = 2.0 * v_margin;
            cell.geometries.clear();
        }
    }
    for (ri, ci, width, height, geometry) in placed {
        if let Some(cell) = table.rows.get_mut(ri).and_then(|row| row.cells.get_mut(ci)) {
            cell.geometry_width_with_gap = width;
            cell.geometry_height_with_gap = height;
            cell.geometries = vec![geometry];
        }
    }
}
