//! The row and column headings drawn round a table being edited.

use super::*;

/// The row and column labels a selected table shows round its grid: a band
/// of column letters before the first row and a band of row numbers left of
/// the first column, sized from the smallest row text height and the table
/// margins (band height: text height plus both vertical margins; band width:
/// three digits plus both horizontal margins).
pub struct TableIndicator {
    /// Each label cell: corners and whether it is in the selected range.
    pub boxes: Vec<([Vec3; 4], bool)>,
    /// The label cells' edges.
    pub lines: Vec<[Vec3; 2]>,
    /// Label text and its centre.
    pub labels: Vec<(String, Vec3)>,
    pub text_height: f32,
    pub style: ResolvedTextStyle,
    /// Text rotation (the table's horizontal direction).
    pub rotation: f32,
    /// The selected range's outline (corners in order).
    pub outline: Option<[Vec3; 4]>,
    /// The selected range's outline in every fragment it shows in.
    pub outlines: Vec<[Vec3; 4]>,
}

/// The smallest height of the text at the start of the rows, and the last
/// text style named there.
fn label_text(
    tab: &Table,
    document: &document::Document,
    table_style: Option<&document::objects::TableStyle>,
    (title_suppressed, header_suppressed): (bool, bool),
) -> (f64, ResolvedTextStyle) {
    use document::entities::table::CellStylePropertyFlags as P;
    let mut text_height = f64::MAX;
    let mut style_handle = None;
    for (ri, row) in tab.rows.iter().enumerate() {
        // The style the row's first cell draws with: the role its ids
        // name, else the one the row's place gives it.
        let legacy = table_style.map(|ts| {
            match cell_role_kind(tab, title_suppressed, header_suppressed, ri, 0) {
                0 => &ts.title_row_style,
                1 => &ts.header_row_style,
                _ => &ts.data_row_style,
            }
        });
        let height = row
            .cells
            .first()
            .and_then(|cell| style_for_property(tab, row, 0, cell, P::TEXT_HEIGHT))
            .map(|style| style.text_height)
            .filter(|h| *h > 1e-9)
            .or_else(|| legacy.map(|style| style.text_height));
        if let Some(height) = height.filter(|h| *h > 1e-9) {
            text_height = text_height.min(height);
        }
        style_handle = row
            .cells
            .first()
            .and_then(|cell| cell_text_style(document, tab, row, 0, cell, None))
            .or_else(|| legacy.and_then(|style| style.text_style_handle))
            .or(style_handle);
    }
    if !text_height.is_finite() || text_height == f64::MAX {
        text_height = 0.18;
    }
    let style_name = style_handle
        .and_then(|handle| document.text_styles.iter().find(|s| s.handle == handle))
        .map_or_else(|| "Standard".to_string(), |s| s.name.clone());
    let style = crate::entities::text_support::resolve_mtext_style(&style_name, document);
    (text_height, style)
}

/// The row numbers' column: the ink width of three of the font's widest
/// digits, plus the cell margins (measured at height 4.5: txt 12, romans
/// 11.57, Arial 9.95 — twice that at height 9).
fn digits_width(style: &ResolvedTextStyle, text_h: f32) -> f32 {
    let ink = crate::entities::text_support::text_local_bounds(
        &style.font_name,
        "888",
        text_h,
        style.width_factor,
        0.0,
    )
    .map(|bounds| bounds.ink_max[0] - bounds.ink_min[0])
    .filter(|width| *width > 0.0);
    ink.unwrap_or_else(|| {
        layout_mtext(&MTextRenderOpts {
            layer_color: None,
            columns: Default::default(),
            value: "000",
            insertion: [0.0; 3],
            height: text_h,
            rect_w: 0.0,
            rotation: 0.0,
            style,
            attach_h_anchor: 0.0,
            v_anchor: MTextVAnchor::Middle,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            want_glyph_boxes: false,
            break_long_words: true,
        })
        .line_widths
        .first()
        .copied()
        .unwrap_or(text_h * 3.0)
    })
}

/// The rows of each fragment of the table and the height they start at, by
/// the fragment's origin. `label_rows` are repeated at a fragment's top and
/// bottom.
fn row_fragments(
    tab: &Table,
    document: &document::Document,
    (h, flow): (Vec3, Vec3),
    row_offsets: &[f32],
    label_rows: (usize, usize),
) -> Vec<(Vec3, Vec<(usize, f32)>)> {
    let mut fragments: Vec<(Vec3, Vec<(usize, f32)>)> = Vec::new();
    for ri in 0..tab.rows.len() {
        let run = RowRun { h, down: flow, row_offsets, scale: 1.0 };
        for (origin, top) in break_frames_for_row(tab, document, ri, run, label_rows) {
            match fragments
                .iter_mut()
                .find(|(o, _)| (*o - origin).length_squared() < 1e-8)
            {
                Some((_, rows)) => rows.push((ri, top)),
                None => fragments.push((origin, vec![(ri, top)])),
            }
        }
    }
    fragments
}

pub fn table_indicator(
    tab: &Table,
    document: &document::Document,
    range: Option<(usize, usize, usize, usize)>,
) -> Option<TableIndicator> {
    if tab.rows.is_empty() || tab.columns.is_empty() {
        return None;
    }
    let table_style: Option<&document::objects::TableStyle> =
        tab.table_style_handle
            .and_then(|h| match document.objects.get(&h)? {
                document::objects::ObjectType::TableStyle(ts) => Some(&**ts),
                _ => None,
            });
    let (h, down) = table_axes(tab);
    let flow = if resolved_flow_up(tab, table_style) {
        -down
    } else {
        down
    };
    let (col_offsets, row_offsets) = table_offsets(tab, 1.0);
    let (hm, vm) = resolved_table_margins(tab, table_style);
    let title_suppressed = resolved_title_suppressed(tab, table_style);
    let header_suppressed = resolved_header_suppressed(tab, table_style);
    let suppressed = (title_suppressed, header_suppressed);
    let (text_height, style) = label_text(tab, document, table_style, suppressed);
    // The grid's typical row / column (the median), not its smallest: one
    // row or column dragged down to almost nothing must not shrink every
    // band and label with it.
    let typical = |sizes: &mut dyn Iterator<Item = f32>| {
        let mut sizes: Vec<f32> = sizes.filter(|size| *size > 0.0).collect();
        if sizes.is_empty() {
            return f32::INFINITY;
        }
        sizes.sort_by(f32::total_cmp);
        sizes[sizes.len() / 2]
    };
    let min_row = typical(&mut tab.rows.iter().map(|row| row.height as f32));
    let min_column = typical(&mut tab.columns.iter().map(|column| column.width as f32));
    let label_chars = column_label(tab.columns.len() - 1).len().max(3) as f32;
    // Labels and padding must fit the current grid, including multi-letter
    // columns and tables whose inherited text style is much larger than a cell.
    let text_h = (text_height as f32)
        .min(min_row * 0.3)
        .min(min_column / (label_chars * 2.0));
    let hm = (hm as f32).min(min_column * 0.1);
    let vm = (vm as f32).min(min_row * 0.1);
    let digits = digits_width(&style, text_h);
    let band_h = (text_h + 2.0 * vm).min(min_row);
    let band_w = (digits + 2.0 * hm).min(min_column);
    let range = range.map(|r| widen_to_merged(tab, r));
    let in_range = |index: usize, row: bool| {
        range.is_some_and(|(r0, c0, r1, c1)| {
            if row {
                (r0..=r1).contains(&index)
            } else {
                (c0..=c1).contains(&index)
            }
        })
    };
    let width = *col_offsets.last()?;
    let mut indicator = TableIndicator {
        boxes: Vec::new(),
        lines: Vec::new(),
        labels: Vec::new(),
        text_height: text_h,
        style,
        rotation: h.y.atan2(h.x),
        outline: None,
        outlines: Vec::new(),
    };
    // Each fragment of a broken table carries its own strips: its rows
    // (repeated label rows included) and the column letters above it.
    let top_label_rows =
        (usize::from(!title_suppressed) + usize::from(!header_suppressed)).min(tab.rows.len());
    let bottom_label_rows = usize::from(!tab.rows.is_empty());
    let fragments = row_fragments(
        tab,
        document,
        (h, flow),
        &row_offsets,
        (top_label_rows, bottom_label_rows),
    );
    for (origin, rows) in &fragments {
        let at = |x: f32, y: f32| *origin + h * x + flow * y;
        let quad =
            |x0: f32, y0: f32, x1: f32, y1: f32| [at(x0, y0), at(x1, y0), at(x1, y1), at(x0, y1)];
        let bottom = rows
            .iter()
            .map(|&(ri, top)| top + (row_offsets[ri + 1] - row_offsets[ri]))
            .fold(0.0f32, f32::max);
        indicator
            .boxes
            .push((quad(-band_w, -band_h, 0.0, 0.0), false));
        for (ci, pair) in col_offsets.windows(2).enumerate() {
            indicator
                .boxes
                .push((quad(pair[0], -band_h, pair[1], 0.0), in_range(ci, false)));
            indicator.labels.push((
                column_label(ci),
                at((pair[0] + pair[1]) * 0.5, -band_h * 0.5),
            ));
        }
        for &(ri, top) in rows {
            let bottom = top + (row_offsets[ri + 1] - row_offsets[ri]);
            indicator
                .boxes
                .push((quad(-band_w, top, 0.0, bottom), in_range(ri, true)));
            indicator.labels.push((
                (ri + 1).to_string(),
                at(-band_w * 0.5, (top + bottom) * 0.5),
            ));
            indicator.lines.push([at(-band_w, bottom), at(0.0, bottom)]);
            indicator.lines.push([at(-band_w, top), at(0.0, top)]);
        }
        for x in std::iter::once(-band_w).chain(col_offsets.iter().copied()) {
            indicator.lines.push([at(x, -band_h), at(x, 0.0)]);
        }
        indicator
            .lines
            .push([at(-band_w, -band_h), at(0.0, -band_h)]);
        indicator
            .lines
            .push([at(-band_w, -band_h), at(width, -band_h)]);
        indicator
            .lines
            .push([at(-band_w, -band_h), at(-band_w, bottom)]);
        // The picked range's part in this fragment.
        if let Some((r0, c0, r1, c1)) = range {
            let picked: Vec<_> = rows
                .iter()
                .filter(|(ri, _)| (r0..=r1).contains(ri))
                .collect();
            if let (Some(first), Some(last)) = (
                picked.iter().map(|(_, top)| *top).reduce(f32::min),
                picked
                    .iter()
                    .map(|&&(ri, top)| top + (row_offsets[ri + 1] - row_offsets[ri]))
                    .reduce(f32::max),
            ) {
                let outline = quad(col_offsets[c0], first, col_offsets[c1 + 1], last);
                indicator.outline.get_or_insert(outline);
                indicator.outlines.push(outline);
            }
        }
    }
    Some(indicator)
}
