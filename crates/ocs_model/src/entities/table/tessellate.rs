//! The coloured geometry of a table drawn from its cells: fills, borders and
//! text, for tables without a stored display block.

use super::*;
use crate::display::render_entity::TextStroke;
use crate::display::tess_util::aci_to_rgba;
use crate::display::text_vertex::TextVertex;
use crate::display::wire_model::{
    clean_searchable_text, SearchableTextRun, WireExtras, WireGeom, WireModel, WireName,
};
use crate::entities::text_support::MTextLayout;
use document::entities::table::{
    CellContent, CellEdgeFlags, CellStyle, CellStylePropertyFlags as P, TableCell, TableRow,
};
use document::objects::{NamedTableCellStyle, RowCellStyle, TableStyle};
use document::types::{Color, LineWeight};
use rustc_hash::{FxHashMap, FxHashSet};

/// Builds colored geometry for tables without a stored display block.
pub fn tessellate_table(
    tab: &Table,
    document: &document::Document,
    selected: bool,
    entity_color: [f32; 4],
    line_weight_px: f32,
    // Annotation scale: multiplies the table's paper-size geometry so an
    // annotative table renders at the current annotation scale. 1.0 for a
    // non-annotative table (its geometry is already at model size).
    anno_scale: f32,
    // FIELDDISPLAY: fields show on a gray box.
    field_display: bool,
) -> Vec<WireModel> {
    if tab.rows.is_empty() || tab.columns.is_empty() {
        return Vec::new();
    }
    let look = TableLook {
        selected,
        entity_color,
        line_weight_px,
        anno_scale,
        field_display,
    };
    let mut ink = TableInk::default();
    TableDraw::new(tab, document, look).draw_cells(&mut ink);
    ink.into_wires(tab, document, look)
}

/// How the table as a whole is shown.
#[derive(Clone, Copy)]
struct TableLook {
    selected: bool,
    entity_color: [f32; 4],
    line_weight_px: f32,
    anno_scale: f32,
    field_display: bool,
}

impl TableLook {
    fn color(&self, color: &Color) -> [f32; 4] {
        match color {
            Color::ByLayer | Color::ByBlock => self.entity_color,
            _ => aci_to_rgba(color),
        }
    }

    /// The colour of a border: that of the selection while selected.
    fn border_color(&self, color: Option<&Color>) -> [f32; 4] {
        if self.selected {
            WireModel::SELECTED
        } else {
            color.map_or(self.entity_color, |color| self.color(color))
        }
    }

    fn weight_px(&self, weight: &LineWeight) -> f32 {
        match weight {
            LineWeight::Value(v) if *v >= 0 => (*v as f32 / 100.0) * (96.0 / 25.4),
            _ => self.line_weight_px,
        }
    }
}

fn color_key(c: [f32; 4]) -> [u8; 4] {
    c.map(|channel| (channel * 255.0) as u8)
}

/// A colour and the triangles filled with it.
type ColoredFill = ([f32; 4], Vec<[f32; 3]>);

/// Lines of one colour, weight and linetype, a NaN point between two of them.
struct LineRun {
    color: [f32; 4],
    weight: f32,
    points: Vec<[f64; 3]>,
}

/// What the cells draw, gathered by colour.
#[derive(Default)]
struct TableInk {
    fills: FxHashMap<[u8; 4], ColoredFill>,
    /// The boxes behind fields.
    field_fills: Vec<[f32; 3]>,
    /// SDF cell text: glyph quads (per-vertex coloured) collected across all
    /// cells; emitted as one text-carrying wire at the end.
    text_verts: Vec<TextVertex>,
    text_by_layer: Vec<std::ops::Range<usize>>,
    searchable: Vec<SearchableTextRun>,
    /// The lines by quantised colour, weight and linetype.
    borders: FxHashMap<([u8; 4], u32, u64), LineRun>,
    /// The edges drawn so far: neighbouring cells share theirs.
    emitted: FxHashSet<(i64, i64, i64, i64, i64, i64)>,
    /// Object snaps of the visible cell borders: where they meet, each point
    /// once though up to four cells share it. The middle of one cell's border
    /// is no point of the drawn line, which runs on through its neighbours.
    border_snaps: Vec<(DVec3, SnapHint)>,
    snapped: FxHashSet<[i64; 3]>,
}

impl TableInk {
    fn fill(&mut self, color: [f32; 4]) -> &mut Vec<[f32; 3]> {
        &mut self
            .fills
            .entry(color_key(color))
            .or_insert_with(|| (color, Vec::new()))
            .1
    }

    fn lines(&mut self, color: [f32; 4], weight: f32, linetype: u64) -> &mut Vec<[f64; 3]> {
        &mut self
            .borders
            .entry((color_key(color), (weight * 100.0) as u32, linetype))
            .or_insert_with(|| LineRun {
                color,
                weight,
                points: Vec::new(),
            })
            .points
    }

    fn add_edge(&mut self, a: DVec3, b: DVec3, edge: &CellEdge) {
        let k = (
            (a.x * 1000.0) as i64,
            (a.y * 1000.0) as i64,
            (a.z * 1000.0) as i64,
            (b.x * 1000.0) as i64,
            (b.y * 1000.0) as i64,
            (b.z * 1000.0) as i64,
        );
        let kr = (k.3, k.4, k.5, k.0, k.1, k.2);
        if self.emitted.contains(&k) || self.emitted.contains(&kr) {
            return;
        }
        self.emitted.insert(k);
        let points = self.lines(edge.color, edge.weight, edge.linetype);
        if !points.is_empty() {
            points.push([f64::NAN; 3]);
        }
        points.push(a.to_array());
        points.push(b.to_array());
    }

    /// Draws a cell's edge from `a` to `b`. A double edge is two lines its
    /// spacing apart, about the edge line.
    fn draw_edge(&mut self, a: DVec3, b: DVec3, edge: &CellEdge, (across, normal): (DVec3, DVec3)) {
        if !edge.visible {
            return;
        }
        for point in [a, b] {
            let key = (point * 1.0e4).round().to_array().map(|v| v as i64);
            if self.snapped.insert(key) {
                self.border_snaps.push((point, SnapHint::Endpoint));
            }
        }
        if edge.spacing > 0.0 {
            let along = (b - a).normalize_or(across);
            let offset = normal.cross(along) * f64::from(edge.spacing * 0.5);
            self.add_edge(a + offset, b + offset, edge);
            self.add_edge(a - offset, b - offset, edge);
        } else {
            self.add_edge(a, b, edge);
        }
    }

    /// FIELDDISPLAY: a field cell's text on a gray box, one per line, from
    /// the same layout's character cells (screen only).
    fn add_field_boxes(&mut self, text: &PlacedText) {
        let to = text.at;
        let (sin_r, cos_r) = (text.rotation as f64).sin_cos();
        let mut lines: Vec<[f64; 4]> = Vec::new();
        for b in &text.layout.glyph_boxes {
            let [l, base, r, top] = b.local.map(|v| v as f64);
            match lines.last_mut() {
                Some(c) if (c[1] - base).abs() <= 1e-3 * (top - base).max(c[3]) => {
                    c[0] = c[0].min(l);
                    c[2] = c[2].max(r);
                    c[3] = c[3].max(top - base);
                }
                _ => lines.push([l, base, r, top - base]),
            }
        }
        for [l, base, r, h] in lines.into_iter().filter(|[l, _, r, _]| r > l) {
            let (b, t) = (
                base - crate::entities::field::BOX_BELOW * h,
                base + crate::entities::field::BOX_ABOVE * h,
            );
            let w = |x: f64, y: f64| {
                [
                    (to.x as f64 + x * cos_r - y * sin_r) as f32,
                    (to.y as f64 + x * sin_r + y * cos_r) as f32,
                    to.z,
                ]
            };
            let q = [w(l, b), w(r, b), w(r, t), w(l, t)];
            self.field_fills.extend([q[0], q[1], q[2], q[0], q[2], q[3]]);
        }
    }

    fn add_text(&mut self, text: &PlacedText, color: [f32; 4], look: TableLook) {
        let z = text.at.z;
        for stroke in &text.layout.strokes {
            // An inline `\C` / `\c` colour wins over the cell's.
            let color = match stroke.color {
                Some([r, g, b]) if !look.selected => [r, g, b, color[3]],
                _ => color,
            };
            let letters = stroke
                .run()
                .filter(|run| !crate::text::web_font::requires_shaping(&run.text));
            // The lines along a text and in its fractions have no letters.
            let Some(run) = letters else {
                self.add_outlines(stroke, z, color, look.line_weight_px);
                continue;
            };
            let (quads, pen_adv) = crate::text::glyph_quads::layout_glyph_quads_shared(
                run.height,
                run.rotation,
                run.width_factor,
                run.oblique,
                run.tracking,
                &run.font,
                run.bold,
                &run.text,
            );
            let first_vertex = self.text_verts.len();
            crate::display::text_vertex::push_glyph_vertices(
                &mut self.text_verts,
                &quads,
                [stroke.origin[0], stroke.origin[1], z as f64],
                1.0,
                color,
                0.0,
            );
            if stroke.by_layer && !look.selected && self.text_verts.len() > first_vertex {
                self.text_by_layer
                    .push(first_vertex..self.text_verts.len());
            }
            let visible = clean_searchable_text(&run.text);
            if !visible.is_empty() {
                let adv_width =
                    crate::text::glyph_quads::written_advance(run, &visible, pen_adv);
                self.searchable.push(SearchableTextRun {
                    text: visible,
                    origin: [stroke.origin[0], stroke.origin[1], z as f64],
                    height: run.height,
                    rotation: run.rotation,
                    color,
                    bold: run.bold,
                    font: run.font.clone(),
                    adv_width,
                    shear: run.oblique.tan(),
                    mirrored: false,
                });
            }
        }
    }

    /// A text group drawn as fills and lines.
    fn add_outlines(&mut self, stroke: &TextStroke, z: f32, color: [f32; 4], weight: f32) {
        let (strokes, fill_tris) = stroke.outlines();
        if !fill_tris.is_empty() {
            let fill = self.fill(color);
            for &[x, y] in fill_tris.iter() {
                fill.push([stroke.origin[0] as f32 + x, stroke.origin[1] as f32 + y, z]);
            }
        }
        if !strokes.is_empty() {
            let points = self.lines(color, weight, 0);
            for s in strokes.iter() {
                if s.len() < 2 {
                    continue;
                }
                if !points.is_empty() {
                    points.push([f64::NAN; 3]);
                }
                for &[x, y] in s {
                    points.push([
                        stroke.origin[0] + x as f64,
                        stroke.origin[1] + y as f64,
                        z as f64,
                    ]);
                }
            }
        }
    }

    /// The wires of the table: fills first (drawn under borders and text),
    /// then the borders and one wire with all the text.
    fn into_wires(
        self,
        tab: &Table,
        document: &document::Document,
        look: TableLook,
    ) -> Vec<WireModel> {
        let name = WireName::from_handle(tab.common.handle);
        let mk = |color: [f32; 4],
                  points: Vec<[f32; 3]>,
                  fill_tris: Vec<[f32; 3]>,
                  lw: f32|
         -> WireModel {
            WireModel {
                name: name.clone(),
                color,
                selected: look.selected,
                line_weight_px: lw,
                geom: std::sync::Arc::new(WireGeom {
                    points: points.into(),
                    // fill_tris_low intentionally empty: this fill renders on the
                    // top-level path, where consumers (face3d_gpu, xclip) treat a
                    // short low half as all-zero, so it draws at f32 precision
                    // (sub-metre error at UTM scale) — not a crash. Follow-up:
                    // double-single-split via points_to_ds to match emit_wire.
                    extras: WireExtras {
                        fill_tris,
                        ..Default::default()
                    }
                    .into_optional(),
                    ..Default::default()
                }),
                ..Default::default()
            }
        };

        let mut out: Vec<WireModel> = Vec::new();
        for (_, (color, tris)) in self.fills {
            if !tris.is_empty() {
                out.push(mk(color, vec![], tris, 1.0));
            }
        }
        if !self.field_fills.is_empty() {
            let mut background = mk(
                crate::entities::field::BACKGROUND,
                vec![],
                self.field_fills,
                1.0,
            );
            background.plot_visible = false;
            out.push(background);
        }
        let line_types = &document.line_types;
        let mut border_snaps = self.border_snaps;
        for ((_, _, linetype), run) in self.borders {
            if run.points.is_empty() {
                continue;
            }
            let mut high = Vec::with_capacity(run.points.len());
            let mut low = Vec::with_capacity(run.points.len());
            for point in run.points {
                let split = point.map(WireModel::split_ds);
                high.push(split.map(|(high, _)| high));
                low.push(split.map(|(_, low)| if low.is_nan() { 0.0 } else { low }));
            }
            let mut wire = mk(run.color, high, vec![], run.weight);
            wire.geom_mut().points_low = low.into();
            if !border_snaps.is_empty() {
                wire.set_snap_pts(std::mem::take(&mut border_snaps));
            }
            if let Some(line_type) = line_types.iter().find(|lt| lt.handle.value() == linetype) {
                let (length, pattern) = crate::display::linetype_style::resolve_pattern(
                    line_types,
                    &line_type.name,
                    document.header.linetype_scale as f32,
                );
                wire.set_dash_pattern(length, pattern);
            }
            out.push(wire);
        }
        // SDF cell text: one wire carrying the glyph quads (per-vertex coloured) +
        // a glyph-bounds AABB (f64 accumulate → f32) so the text draws + picks;
        // empty points so it adds no stroke geometry.
        if !self.text_verts.is_empty() {
            let (mut nx, mut ny, mut xx, mut xy) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for v in &self.text_verts {
                let x = v.pos[0] as f64 + v.pos_low[0] as f64;
                let y = v.pos[1] as f64 + v.pos_low[1] as f64;
                nx = nx.min(x);
                xx = xx.max(x);
                ny = ny.min(y);
                xy = xy.max(y);
            }
            let mut w = mk(look.entity_color, vec![], vec![], look.line_weight_px);
            w.aabb = [nx as f32, ny as f32, xx as f32, xy as f32];
            w.geom_mut().extras = WireExtras {
                text_verts: self.text_verts,
                text_by_layer: self.text_by_layer,
                searchable_text: self.searchable,
                ..Default::default()
            }
            .into_optional();
            out.push(w);
        }
        out
    }
}

/// One edge of a cell as it is drawn.
struct CellEdge {
    visible: bool,
    color: [f32; 4],
    weight: f32,
    /// Between the two lines of a double edge; zero for a single one.
    spacing: f32,
    /// The linetype's handle, zero for none.
    linetype: u64,
}

/// A cell and the styles it draws with.
struct DrawnCell<'a> {
    tab: &'a Table,
    row: &'a TableRow,
    cell: &'a TableCell,
    ri: usize,
    ci: usize,
    /// The last row and column of a merged cell, else its own.
    row_end: usize,
    column_end: usize,
    row_cell: Option<&'a NamedTableCellStyle>,
    row_style: Option<&'a RowCellStyle>,
    h_margin: f32,
    v_margin: f32,
}

impl DrawnCell<'_> {
    /// The cell, row or column override that sets `property`.
    fn style(&self, property: P) -> Option<&CellStyle> {
        style_for_property(self.tab, self.row, self.ci, self.cell, property)
    }

    /// The height of the text of `content` as the table stores it.
    fn text_height(&self, content: &CellContent) -> Option<f64> {
        let row_height = self.row_style.map(|s| s.text_height);
        cell_text_height(self.tab, self.row, self.ci, self.cell, content, row_height)
    }

    /// The left, top, right and bottom margins of text of `text_height`:
    /// the cell's own where `counts` accepts them, else the table's.
    fn margins(&self, anno_scale: f32, text_height: f32, counts: fn(f32) -> bool) -> [f32; 4] {
        let side = |property: P, own: fn(&CellStyle) -> f64, table_margin: f32| {
            self.style(property)
                .map(|style| own(style) as f32 * anno_scale)
                .filter(|margin| counts(*margin) && margin_in_scale(*margin, text_height))
                .unwrap_or_else(|| side_margin(table_margin, text_height))
        };
        [
            side(P::MARGIN_LEFT, |style| style.margin_left, self.h_margin),
            side(P::MARGIN_TOP, |style| style.margin_top, self.v_margin),
            side(P::MARGIN_RIGHT, |style| style.margin_right, self.h_margin),
            side(P::MARGIN_BOTTOM, |style| style.margin_bottom, self.v_margin),
        ]
    }
}

/// Where a cell is drawn: its edges measured from the origin of the fragment
/// of the table it is in.
struct CellBox {
    origin: Vec3,
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

/// The text of a cell, laid out where it is drawn.
struct PlacedText {
    layout: MTextLayout,
    at: Vec3,
    rotation: f32,
}

/// The frame a table's cells are laid out in.
struct TableDraw<'a> {
    tab: &'a Table,
    document: &'a document::Document,
    look: TableLook,
    table_style: Option<&'a TableStyle>,
    title_suppressed: bool,
    header_suppressed: bool,
    /// Along the rows and from row to row.
    h: Vec3,
    v_flow: Vec3,
    normal: Vec3,
    col_offsets: Vec<f32>,
    row_offsets: Vec<f32>,
    /// The borders are laid out in f64 from the insertion point, so they and
    /// their snaps stay exact far from the origin.
    insertion: DVec3,
    across: DVec3,
    flow: DVec3,
    column_lines: Vec<f64>,
    row_lines: Vec<f64>,
    text_styles: CellTextStyles,
    /// Each row's named cell style: the one its id names, else the title,
    /// header or data style of its role — the one its id names (1 to 3),
    /// else the one its place gives it.
    row_cells: Vec<Option<&'a NamedTableCellStyle>>,
}

impl<'a> TableDraw<'a> {
    fn new(tab: &'a Table, document: &'a document::Document, look: TableLook) -> Self {
        let (h, v_down) = table_axes(tab);
        let table_style: Option<&TableStyle> = tab.table_style_handle.and_then(|h| {
            document.objects.get(&h).and_then(|obj| match obj {
                document::objects::ObjectType::TableStyle(ts) => Some(&**ts),
                _ => None,
            })
        });
        // Flow direction: `Up` stacks rows upward instead of downward.
        let flow_up = resolved_flow_up(tab, table_style);
        let (col_offsets, row_offsets) = table_offsets(tab, look.anno_scale);
        let title_suppressed = resolved_title_suppressed(tab, table_style);
        let header_suppressed = resolved_header_suppressed(tab, table_style);
        let (insertion, across, down) = grip_frame(tab);
        let running = |sizes: &mut dyn Iterator<Item = f64>| -> Vec<f64> {
            let mut total = 0.0;
            std::iter::once(0.0)
                .chain(sizes.map(|size| {
                    total += size * f64::from(look.anno_scale);
                    total
                }))
                .collect()
        };
        let row_cells = tab
            .rows
            .iter()
            .enumerate()
            .map(|(ri, row)| {
                let ts = table_style?;
                let kind = match row_role_kind(tab, title_suppressed, header_suppressed, ri) {
                    0 => document::objects::TITLE_CELL_STYLE,
                    1 => document::objects::HEADER_CELL_STYLE,
                    _ => document::objects::DATA_CELL_STYLE,
                };
                (row.style_id != 0)
                    .then(|| ts.cell_style_by_id(row.style_id))
                    .flatten()
                    .or_else(|| ts.cell_style(kind))
            })
            .collect();
        Self {
            tab,
            document,
            look,
            table_style,
            title_suppressed,
            header_suppressed,
            h,
            v_flow: if flow_up { -v_down } else { v_down },
            normal: v3(&tab.normal).normalize_or(Vec3::Z),
            col_offsets,
            row_offsets,
            insertion,
            across,
            flow: if flow_up { -down } else { down },
            column_lines: running(&mut tab.columns.iter().map(|column| column.width)),
            row_lines: running(&mut tab.rows.iter().map(|row| row.height)),
            text_styles: CellTextStyles::of(document),
            row_cells,
        }
    }

    fn draw_cells(&self, ink: &mut TableInk) {
        let tab = self.tab;
        let anno_scale = self.look.anno_scale;
        let top_label_rows = (usize::from(!self.title_suppressed)
            + usize::from(!self.header_suppressed))
        .min(tab.rows.len());
        let bottom_label_rows = usize::from(!tab.rows.is_empty());
        let (horizontal_margin, vertical_margin) = resolved_table_margins(tab, self.table_style);
        let h_margin = horizontal_margin as f32 * anno_scale;
        let v_margin = vertical_margin as f32 * anno_scale;
        for (ri, row) in tab.rows.iter().enumerate() {
            // A table style with its three row styles only has no cell style
            // for a row's id to name: the row's role still picks among them.
            let legacy_row_style: Option<&RowCellStyle> = self.table_style.map(|ts| {
                match row_role_kind(tab, self.title_suppressed, self.header_suppressed, ri) {
                    0 => &ts.title_row_style,
                    1 => &ts.header_row_style,
                    _ => &ts.data_row_style,
                }
            });
            let row_cell = self.row_cells[ri];
            let row_projection = row_cell.map(|cell| cell.cell_style.to_row_style());
            let row_style: Option<&RowCellStyle> = row_projection.as_ref().or(legacy_row_style);
            // The cell style's margins, where it has its own.
            let cell_margins = row_cell.and_then(|cell| cell.cell_style.margins());
            let h_margin = cell_margins.map_or(h_margin, |(h, _)| h as f32 * anno_scale);
            let v_margin = cell_margins.map_or(v_margin, |(_, v)| v as f32 * anno_scale);

            for (ci, cell) in row.cells.iter().enumerate() {
                let Some((_, _, row_end, column_end)) = merged_owner_and_span(tab, ri, ci) else {
                    continue;
                };
                // A cell's own cell style id, else its column's (a column's
                // wins over its row's), names the cell style it draws with.
                let cell_projection = self.table_style.and_then(|ts| {
                    let id = if cell.style_id != 0 {
                        cell.style_id
                    } else {
                        tab.columns.get(ci).map_or(0, |column| column.style_id)
                    };
                    (id != 0)
                        .then(|| ts.cell_style_by_id(id))
                        .flatten()
                        .map(|named| named.cell_style.to_row_style())
                });
                let drawn = DrawnCell {
                    tab,
                    row,
                    cell,
                    ri,
                    ci,
                    row_end,
                    column_end,
                    row_cell,
                    row_style: cell_projection.as_ref().or(row_style),
                    h_margin,
                    v_margin,
                };
                let frames = break_frames_for_row(
                    tab,
                    self.document,
                    ri,
                    RowRun {
                        h: self.h,
                        down: self.v_flow,
                        row_offsets: &self.row_offsets,
                        scale: anno_scale,
                    },
                    (top_label_rows, bottom_label_rows),
                );
                for (origin, row_top) in frames {
                    let merged_height = self
                        .row_offsets
                        .get(row_end + 1)
                        .copied()
                        .unwrap_or(self.row_offsets[ri])
                        - self.row_offsets[ri];
                    let col_left = self.col_offsets[ci];
                    let place = CellBox {
                        origin,
                        left: col_left,
                        right: self
                            .col_offsets
                            .get(column_end + 1)
                            .copied()
                            .unwrap_or(col_left),
                        top: row_top,
                        bottom: row_top + merged_height,
                    };
                    self.draw_fill(&drawn, &place, ink);
                    self.draw_borders(&drawn, &place, ink);
                    self.draw_contents(&drawn, &place, ink);
                }
            }
        }
    }

    fn draw_fill(&self, c: &DrawnCell, place: &CellBox, ink: &mut TableInk) {
        let (fill_on, fill_color) = if let Some(cs) = c.style(P::BACKGROUND_COLOR) {
            (cs.fill_enabled, cs.background_color)
        } else if let Some(rs) = c.row_style {
            (rs.fill_enabled, rs.fill_color)
        } else {
            (false, Color::ByLayer)
        };
        if fill_on {
            let corner =
                |x: f32, y: f32| (place.origin + self.h * x + self.v_flow * y).to_array();
            let tl = corner(place.left, place.top);
            let tr = corner(place.right, place.top);
            let br = corner(place.right, place.bottom);
            let bl = corner(place.left, place.bottom);
            ink.fill(self.look.color(&fill_color))
                .extend([bl, br, tr, bl, tr, tl]);
        }
    }

    /// The grid line an edge of the cell is: top 0, right 1, bottom 2, left 3.
    /// A row edge shared with a row of the same cell style is its inside
    /// line; a column edge inside the table likewise.
    fn grid_edge(&self, c: &DrawnCell, which: u8) -> i32 {
        let same_style =
            |row: usize| self.row_cells[row].map(|c| c.id) == c.row_cell.map(|c| c.id);
        match which {
            0 if c.ri > 0 && same_style(c.ri - 1) => 2,
            0 => 1,
            2 if c.row_end + 1 < self.tab.rows.len() && same_style(c.row_end + 1) => 2,
            2 => 4,
            1 if c.column_end + 1 < self.tab.columns.len() => 16,
            1 => 32,
            _ if c.ci > 0 => 16,
            _ => 8,
        }
    }

    /// How an edge draws: cell override → row style → default.
    fn edge(&self, c: &DrawnCell, which: u8) -> CellEdge {
        let look = self.look;
        let edge_flag = match which {
            0 => CellEdgeFlags::TOP,
            1 => CellEdgeFlags::RIGHT,
            2 => CellEdgeFlags::BOTTOM,
            _ => CellEdgeFlags::LEFT,
        };
        if let Some(cs) = style_for_border(self.tab, c.row, c.ci, c.cell, edge_flag) {
            let b = match which {
                0 => &cs.top_border,
                1 => &cs.right_border,
                2 => &cs.bottom_border,
                _ => &cs.left_border,
            };
            CellEdge {
                visible: !b.invisible,
                color: look.border_color(Some(&b.color)),
                weight: look.weight_px(&b.line_weight),
                spacing: if b.border_type == document::entities::table::BorderType::Double {
                    b.double_spacing as f32 * look.anno_scale
                } else {
                    0.0
                },
                linetype: b.line_type_handle.map_or(0, |handle| handle.value()),
            }
        } else if let Some(cs) = c.row_cell {
            let mask = self.grid_edge(c, which);
            let data = &cs.cell_style;
            let grid = data.grid(mask);
            let double = grid.is_some_and(|g| {
                g.border.border_type == document::objects::TableBorderType::Double
            });
            CellEdge {
                visible: !data.edge_hidden(mask),
                color: look.border_color(grid.map(|g| &g.border.color)),
                weight: grid.map_or(look.line_weight_px, |g| look.weight_px(&g.border.line_weight)),
                spacing: if double {
                    grid.map_or(0.0, |g| g.border.double_line_spacing as f32) * look.anno_scale
                } else {
                    0.0
                },
                linetype: grid.map_or(0, |g| g.line_type.value()),
            }
        } else if let Some(rs) = c.row_style {
            let b = match which {
                0 => &rs.top_border,
                1 => &rs.right_border,
                2 => &rs.bottom_border,
                _ => &rs.left_border,
            };
            CellEdge {
                visible: !b.is_invisible,
                color: look.border_color(Some(&b.color)),
                weight: look.weight_px(&b.line_weight),
                spacing: 0.0,
                linetype: 0,
            }
        } else {
            CellEdge {
                visible: true,
                color: look.border_color(None),
                weight: look.line_weight_px,
                spacing: 0.0,
                linetype: 0,
            }
        }
    }

    fn draw_borders(&self, c: &DrawnCell, place: &CellBox, ink: &mut TableInk) {
        // The piece of a broken table the row is drawn in starts off the
        // insertion point, and its rows off their own lines.
        let piece = self.insertion + (place.origin - v3(&self.tab.insertion_point)).as_dvec3();
        let shift = f64::from(place.top - self.row_offsets[c.ri]);
        let corner = |column: usize, row: usize| {
            piece
                + self.across * self.column_lines[column.min(self.column_lines.len() - 1)]
                + self.flow * (self.row_lines[row.min(self.row_lines.len() - 1)] + shift)
        };
        let (left, right) = (c.ci, c.column_end + 1);
        let (top, bottom) = (c.ri, c.row_end + 1);
        let sides = [
            (corner(left, top), corner(right, top)),
            (corner(right, top), corner(right, bottom)),
            (corner(left, bottom), corner(right, bottom)),
            (corner(left, top), corner(left, bottom)),
        ];
        let axes = (self.across, self.normal.as_dvec3());
        for (which, (a, b)) in (0u8..).zip(sides) {
            ink.draw_edge(a, b, &self.edge(c, which), axes);
        }
    }

    fn draw_contents(&self, c: &DrawnCell, place: &CellBox, ink: &mut TableInk) {
        let contents: Vec<_> = c
            .cell
            .contents
            .iter()
            .enumerate()
            .filter_map(|(index, content)| {
                let text = content_display_value(self.document, self.tab, content);
                (!text.is_empty()).then_some((index, content, text))
            })
            .collect();
        // Several contents share the cell.
        let centers = if contents.len() > 1 {
            self.content_centers(c, place, &contents)
        } else {
            Vec::new()
        };
        for (slot, (index, content, text)) in contents.iter().enumerate() {
            let center = centers.get(slot).copied();
            let placed = self.place_text(c, place, (*index, content, text), center);
            if self.field_box(content) {
                ink.add_field_boxes(&placed);
            }
            ink.add_text(&placed, self.text_color(c, content), self.look);
        }
    }

    /// FIELDDISPLAY shows a box behind this content.
    fn field_box(&self, content: &CellContent) -> bool {
        content.field_handle.is_some() && self.look.field_display
    }

    /// The middles of the contents of a cell that has several.
    fn content_centers(
        &self,
        c: &DrawnCell,
        place: &CellBox,
        contents: &[(usize, &CellContent, String)],
    ) -> Vec<(f32, f32)> {
        let anno_scale = self.look.anno_scale;
        let text_height = c
            .style(P::TEXT_HEIGHT)
            .map(|style| style.text_height as f32)
            .or_else(|| c.row_style.map(|style| style.text_height as f32))
            .filter(|height| *height > 1e-6)
            .unwrap_or(0.18)
            * anno_scale;
        let [margin_left, margin_top, margin_right, margin_bottom] =
            c.margins(anno_scale, text_height, |_| true);
        let layout = c
            .style(P::CONTENT_LAYOUT)
            .map(|style| style.layout_flags)
            .unwrap_or(document::entities::table::ContentLayoutFlags::FLOW);
        let alignment = c
            .style(P::ALIGNMENT)
            .map(|style| style.alignment)
            .or_else(|| c.row_style.map(|style| style.alignment as i32))
            .unwrap_or(5);
        let h_spacing = c
            .style(P::MARGIN_HORIZONTAL_SPACING)
            .map(|style| style.horizontal_spacing as f32 * anno_scale)
            .unwrap_or(0.0);
        let v_spacing = c
            .style(P::MARGIN_VERTICAL_SPACING)
            .map(|style| style.vertical_spacing as f32 * anno_scale)
            .unwrap_or(0.0);
        let sizes: Vec<_> = contents
            .iter()
            .map(|(_, content, text)| {
                let height = c
                    .text_height(content)
                    .map_or(text_height, |h| h as f32 * anno_scale);
                let mut max_chars = 0usize;
                let mut line_count = 0usize;
                for line in text.split("\\P") {
                    max_chars = max_chars.max(line.chars().count());
                    line_count += 1;
                }
                (
                    (max_chars as f32 * height * 0.6).max(height * 0.5),
                    line_count.max(1) as f32 * height * 1.2,
                )
            })
            .collect();
        fallback_content_centers(
            [
                place.left + margin_left,
                place.top + margin_top,
                place.right - margin_right,
                place.bottom - margin_bottom,
            ],
            &sizes,
            layout,
            alignment,
            h_spacing,
            v_spacing,
        )
    }

    /// Lays out one content of the cell: at its stored place, else at
    /// `center`, else where the cell's alignment puts it.
    fn place_text(
        &self,
        c: &DrawnCell,
        place: &CellBox,
        (content_index, content, text): (usize, &CellContent, &str),
        center: Option<(f32, f32)>,
    ) -> PlacedText {
        let (tab, document, anno_scale) = (self.tab, self.document, self.look.anno_scale);
        let cell_h = c
            .text_height(content)
            .or_else(|| {
                c.row_style
                    .map(|style| style.text_height)
                    .filter(|height| *height > 1e-6)
            })
            .map(|height| height as f32)
            .unwrap_or(0.18)
            * anno_scale;
        let [margin_left, margin_top, margin_right, margin_bottom] =
            c.margins(anno_scale, cell_h, |margin| margin > 1e-6);
        let style_handle = cell_text_style_or_standard(
            document,
            tab,
            c.row,
            c.ci,
            c.cell,
            Some(content),
            row_style_text_style(document, c.row_style),
        );
        let align = cell_content_alignment(
            tab,
            c.row,
            c.ci,
            c.cell,
            Some(content),
            c.row_style.map(|style| style.alignment as i32),
        );
        let col_width = place.right - place.left;
        let horiz = ((align - 1).rem_euclid(3)) + 1;
        let vert = ((align - 1) / 3) + 1;
        let (mut x_offset, mut attach_h_anchor) = match horiz {
            1 => (place.left + margin_left, 0.0_f32),
            3 => (place.right - margin_right, 1.0_f32),
            _ => (place.left + col_width * 0.5, 0.5_f32),
        };
        let (mut y_offset, mut v_anchor) = match vert {
            1 => (place.top + margin_top, MTextVAnchor::Top),
            3 => (place.bottom - margin_bottom, MTextVAnchor::Bottom),
            _ => ((place.top + place.bottom) * 0.5, MTextVAnchor::Middle),
        };
        let mut z_offset = 0.0;
        if let Some(geometry) =
            resolved_content_geometry(document, tab, c.ri, c.ci, c.cell, content_index)
        {
            x_offset = place.left + geometry.distance_to_center.x as f32 * anno_scale;
            y_offset = place.top - geometry.distance_to_center.y as f32 * anno_scale;
            z_offset = geometry.distance_to_center.z as f32 * anno_scale;
            attach_h_anchor = 0.5;
            v_anchor = MTextVAnchor::Middle;
        } else if let Some((x, y)) = center {
            x_offset = x;
            y_offset = y;
            attach_h_anchor = 0.5;
            v_anchor = MTextVAnchor::Middle;
        }
        let at = place.origin + self.h * x_offset + self.v_flow * y_offset + self.normal * z_offset;
        let rotation = if content.format_property_flags & P::ROTATION.bits() as i32 != 0 {
            content.rotation as f32
        } else {
            c.style(P::ROTATION)
                .map(|style| style.rotation as f32)
                .unwrap_or(c.cell.rotation as f32)
        };
        let layout = layout_mtext(&MTextRenderOpts {
            layer_color: crate::entities::text_support::layer_inline_color(
                &tab.common.layer,
                document,
            ),
            columns: Default::default(),
            value: text,
            insertion: [at.x as f64, at.y as f64, at.z as f64],
            height: cell_h,
            // Wraps between the same margins the text is placed against, as
            // its row height is fitted, so a line never runs past the cell's
            // edge.
            rect_w: (col_width - margin_left - margin_right).max(0.0),
            rotation,
            style: self.text_styles.get(style_handle),
            attach_h_anchor,
            v_anchor,
            line_spacing_factor: 1.0,
            exact_line_spacing: false,
            rectangle_height: 0.0,
            vertical_text: false,
            // FIELDDISPLAY boxes come from this same layout's cells.
            want_glyph_boxes: self.field_box(content),
            break_long_words: true,
        });
        PlacedText {
            layout,
            at,
            rotation,
        }
    }

    fn text_color(&self, c: &DrawnCell, content: &CellContent) -> [f32; 4] {
        let look = self.look;
        if look.selected {
            WireModel::SELECTED
        } else if !matches!(content.color, Color::ByLayer | Color::ByBlock) {
            look.color(&content.color)
        } else if let Some(style) = c.style(P::CONTENT_COLOR) {
            look.color(&style.content_color)
        } else if let Some(style) = c.row_style {
            look.color(&style.text_color)
        } else {
            look.entity_color
        }
    }
}
