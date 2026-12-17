//! ADDPARCELTABLE: the Table Creation window
//! (`parcel_dialogs::ParcelTableWindow`), its pick from the drawing
//! (`_PARCELTABLEPICKED h1,h2,…`) and the tables placed from their upper
//! left corner (`_PARCELTABLEPLACE x,y,z`). The steps are ADDPOINTTABLE's
//! (`modules::annotate::point_table_cmd`).

use document::entities::table::{CellRange, CellStylePropertyFlags as P};
use document::entities::TableBuilder;
use document::types::Vector3;
use document::{Document, EntityType, Handle};
use glam::DVec2;
use iced::Task;

use crate::app::{Message, ModalKind, OpenCADStudio};
use crate::ui::window::parcel_dialogs::ParcelTableWindow;

/// The table style offered (measured: the drawing's parcel table style).
const STYLE: &str = "Area Perimeter Length and Bearing";
/// Title, header and data text heights (plotted mm, measured).
const TEXT_MM: [f64; 3] = [3.5, 2.5, 2.5];

fn arch(doc: &Document, h: Handle) -> Option<&document::classes::arch::ArchEntityData> {
    match doc.get_entity(h)? {
        EntityType::Extended(x) => match &x.data {
            document::entities::ExtendedEntityData::Arch(a) => Some(a),
            _ => None,
        },
        _ => None,
    }
}

/// A parcel (not its site, which is a record of the same class).
fn is_parcel(doc: &Document, h: Handle) -> bool {
    arch(doc, h).is_some_and(|a| a.parcel_site().is_some())
}

/// A parcel's area label style (its fifth reference).
fn area_label_style(doc: &Document, h: Handle) -> Option<u64> {
    arch(doc, h)?.typed_handles().get(4).map(|r| r.0).filter(|r| *r != 0)
}

/// A direction as a quadrant bearing, `N90° 00' 00.00"E` (measured: due
/// east and west read from the north, due south as `S0°…E`).
fn bearing(d: DVec2) -> String {
    let seconds = (d.x.atan2(d.y).to_degrees() * 360_000.0).round().rem_euclid(129_600_000.0) / 100.0;
    let (ns, value, ew) = match seconds / 3600.0 {
        a if a <= 90.0 => ('N', seconds, 'E'),
        a if a <= 180.0 => ('S', 648_000.0 - seconds, 'E'),
        a if a < 270.0 => ('S', seconds - 648_000.0, 'W'),
        _ => ('N', 1_296_000.0 - seconds, 'W'),
    };
    let d = (value / 3600.0).floor();
    let m = ((value - d * 3600.0) / 60.0).floor();
    let s = value - d * 3600.0 - m * 60.0;
    format!("{ns}{d}° {m:02}' {s:05.2}\"{ew}")
}

/// One row: number, area, perimeter, and each segment's length and bearing
/// clockwise from the second corner of the site's face (measured).
fn parcel_row(doc: &Document, parcel: Handle, metres: f64) -> Option<(i32, [String; 4])> {
    // ponytail: the outline is the site topology's polyline, so an arc side
    // counts as its chords and a parcel's holes are not subtracted.
    let ring = super::parcels::parcel_ring_in(doc, parcel)?;
    let n = ring.len();
    let number = arch(doc, parcel)?.parcel_face().map_or(0, |f| f.0);
    let area = (0..n).map(|k| ring[k].perp_dot(ring[(k + 1) % n])).sum::<f64>().abs() / 2.0;
    let cw: Vec<DVec2> = (0..n).map(|k| ring[(n + 1 - k) % n]).collect();
    let sides: Vec<DVec2> = (0..n).map(|k| cw[(k + 1) % n] - cw[k]).collect();
    let perimeter: f64 = sides.iter().map(|s| s.length()).sum();
    // ponytail: the style's segment lengths read in feet and its areas in
    // square metres (measured in a metre drawing); a foot drawing's area
    // unit was not measured.
    let unit = if metres == 1.0 { "m²" } else { "ft²" };
    let lengths: Vec<String> = sides.iter().map(|s| format!("{:.2}", s.length() * metres / 0.3048)).collect();
    let bearings: Vec<String> = sides.iter().map(|s| bearing(*s)).collect();
    Some((number, [format!("{area:.2}{unit}"), format!("{perimeter:.2}"), lengths.join("\\P"), bearings.join("\\P")]))
}

/// A cell's text height and margins (both sides the data text height).
fn size_cell(table: &mut document::entities::Table, r: usize, c: usize, height: f64, margin: f64) {
    if let Some(cell) = table.rows.get_mut(r).and_then(|row| row.cells.get_mut(c)) {
        let mut style = cell.style.clone().unwrap_or_default();
        style.text_height = height;
        style.alignment = 5;
        (style.margin_left, style.margin_right, style.margin_top, style.margin_bottom) = (margin, margin, margin, margin);
        style.property_flags.insert(P::TEXT_HEIGHT | P::ALIGNMENT | P::MARGIN_LEFT | P::MARGIN_RIGHT | P::MARGIN_TOP | P::MARGIN_BOTTOM);
        cell.style = Some(style);
        for content in &mut cell.contents {
            content.text_height = height;
            content.alignment = 5;
            content.format_property_flags |= (P::TEXT_HEIGHT | P::ALIGNMENT).bits() as i32;
        }
    }
}

/// One table of `rows` at `corner` (its upper left), `k` drawing units a
/// plotted mm: a title row, a header row and a row per parcel, each column
/// as wide as its longest line.
fn parcel_table(corner: DVec2, rows: &[(i32, [String; 4])], k: f64) -> document::entities::Table {
    let [title_h, header_h, data_h] = TEXT_MM.map(|mm| mm * k);
    let headers = ["Parcel #", "Area", "Perimeter", "Segment Lengths", "Segment Bearings"];
    let cells: Vec<[String; 5]> = rows.iter().map(|(n, c)| [n.to_string(), c[0].clone(), c[1].clone(), c[2].clone(), c[3].clone()]).collect();
    let lines = |s: &str| s.split("\\P").map(|l| l.chars().count()).collect::<Vec<_>>();
    // ponytail: a line's width estimated at 0.9 text height a character.
    let widths: Vec<f64> = (0..5)
        .map(|c| {
            let longest = cells.iter().flat_map(|r| lines(&r[c])).chain([headers[c].chars().count()]).max().unwrap_or(1);
            longest as f64 * 0.9 * data_h + 2.0 * data_h
        })
        .collect();
    let mut table = TableBuilder::new(rows.len() + 2, 5).at(Vector3::new(corner.x, corner.y, 0.0)).row_height(3.0 * data_h).column_width(widths[0]).build();
    for (c, w) in widths.iter().enumerate().skip(1) {
        table.set_column_width(c, *w);
    }
    table.set_cell_text(0, 0, "Parcel Area Table");
    table.merge_cells(CellRange::new(0, 0, 0, 4));
    size_cell(&mut table, 0, 0, title_h, title_h);
    table.rows[0].height = 3.0 * title_h;
    for (c, h) in headers.iter().enumerate() {
        table.set_cell_text(1, c, h);
        size_cell(&mut table, 1, c, header_h, data_h);
    }
    table.rows[1].height = 2.0 * data_h + 4.0 / 3.0 * header_h;
    for (r, row) in cells.iter().enumerate() {
        for (c, value) in row.iter().enumerate() {
            table.set_cell_text(r + 2, c, value);
            size_cell(&mut table, r + 2, c, data_h, data_h);
        }
        // Measured: a line 4/3 of the text height, each next one 1.81 more.
        let count = row.iter().map(|v| lines(v).len()).max().unwrap_or(1) as f64;
        table.rows[r + 2].height = 2.0 * data_h + data_h * (4.0 / 3.0 + 1.81 * (count - 1.0));
    }
    table
}

/// Drawing metres a drawing unit (foot drawings in feet, any other in
/// metres).
fn metres(doc: &Document) -> f64 {
    if matches!(doc.header.insertion_units, 2 | 21) { 0.3048 } else { 1.0 }
}

impl OpenCADStudio {
    /// Table Creation with the measured defaults and the drawing's parcel
    /// area label styles, none ticked.
    pub(super) fn open_parcel_table(&mut self) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let choices = document::classes::civil::parcel_style_choices(doc, "AeccCreateParcelFromObjects");
        let mut label_styles: Vec<(String, u64, bool)> = choices.area_label_styles.iter().map(|(n, h)| (n.clone(), h.value(), false)).collect();
        label_styles.sort_by_key(|s| s.0.to_lowercase());
        let d = &mut self.dialogs.parcel_dialogs;
        d.site_edit = None;
        d.renumber = None;
        d.table = Some(ParcelTableWindow {
            style: STYLE.into(),
            layer: "C-PROP-TABL".into(),
            label_styles,
            picked: Vec::new(),
            count: 0,
            split: true,
            max_rows: "20".into(),
            max_stack: "3".into(),
            offset: "40.00".into(),
            across: true,
            error: None,
        });
        self.active_modal = Some(ModalKind::ParcelMisc);
    }

    /// The parcels of the pick (the other objects filtered out); back to
    /// the window.
    fn parcel_table_picked(&mut self, rest: &str) {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let picked: Vec<u64> = rest
            .split(',')
            .filter_map(|h| u64::from_str_radix(h.trim(), 16).ok())
            .filter(|h| is_parcel(doc, Handle::new(*h)))
            .collect();
        if let Some(w) = self.dialogs.parcel_dialogs.table.as_mut() {
            w.picked = picked;
            self.active_modal = Some(ModalKind::ParcelMisc);
        }
        self.recount_parcel_table();
    }

    pub(super) fn recount_parcel_table(&mut self) {
        let Some(w) = self.dialogs.parcel_dialogs.table.as_ref() else { return };
        let count = self.parcel_table_parcels(w).len();
        if let Some(w) = self.dialogs.parcel_dialogs.table.as_mut() {
            w.count = count;
        }
    }

    /// The parcels the table lists: the picked ones and those whose area
    /// label takes a ticked style.
    fn parcel_table_parcels(&self, w: &ParcelTableWindow) -> Vec<Handle> {
        let doc = &self.tabs[self.active_tab].scene.session.document;
        let ticked: Vec<u64> = w.label_styles.iter().filter(|s| s.2).map(|s| s.1).collect();
        let model = doc.block_records.get("*Model_Space").map(|r| r.entity_handles.clone()).unwrap_or_default();
        let mut out: Vec<Handle> = w.picked.iter().map(|h| Handle::new(*h)).collect();
        out.extend(model.into_iter().filter(|h| is_parcel(doc, *h) && area_label_style(doc, *h).is_some_and(|s| ticked.contains(&s))));
        out.sort_by_key(|h| h.value());
        out.dedup();
        out
    }

    pub(super) fn parcel_table_ok(&mut self) {
        use crate::command::CadCommand;
        let Some(w) = self.dialogs.parcel_dialogs.table.clone() else { return };
        let error = if self.parcel_table_parcels(&w).is_empty() {
            Some("No parcels selected.")
        } else if w.layer.trim().is_empty() {
            Some("Enter a layer name.")
        } else if w.split && (w.max_rows.trim().parse::<usize>().map_or(true, |n| n == 0) || w.max_stack.trim().parse::<usize>().map_or(true, |n| n == 0)) {
            Some("Enter a whole number greater than 0.")
        } else if w.split && w.offset.trim().trim_end_matches("mm").trim().parse::<f64>().map_or(true, |v| !(v >= 0.0)) {
            Some("Enter a distance of 0 or more.")
        } else {
            None
        };
        if let Some(e) = error {
            if let Some(w) = self.dialogs.parcel_dialogs.table.as_mut() {
                w.error = Some(crate::t!(e).into_owned());
            }
            return;
        }
        let i = self.active_tab;
        self.active_modal = None;
        let c = crate::modules::annotate::point_table_cmd::PointTableCommand::parcel_corner();
        self.command_line.push_info(&c.prompt());
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    /// The tables at `rest` (`x,y,z`, the first one's upper left corner):
    /// split at the maximum rows, the tables of a stack side by side
    /// (across) or one under the other (down), the stacks the other way.
    fn place_parcel_table(&mut self, i: usize, rest: &str) {
        let Some(w) = self.dialogs.parcel_dialogs.table.take() else { return };
        let p: Vec<f64> = rest.split(',').filter_map(|v| v.trim().parse().ok()).collect();
        if p.len() != 3 {
            return;
        }
        let parcels = self.parcel_table_parcels(&w);
        let doc = &self.tabs[i].scene.session.document;
        let m = metres(doc);
        let mut rows: Vec<(i32, [String; 4])> = parcels.iter().filter_map(|h| parcel_row(doc, *h, m)).collect();
        rows.sort_by_key(|r| r.0);
        if rows.is_empty() {
            self.command_line.push_error(&crate::t!("No parcels selected."));
            return;
        }
        let k = crate::entities::civil::drawing_scale(doc) / 1000.0 / m;
        let max_rows = if w.split { w.max_rows.trim().parse().unwrap_or(20).max(1) } else { rows.len() };
        let stack = w.max_stack.trim().parse::<usize>().unwrap_or(3).max(1);
        let gap = w.offset.trim().trim_end_matches("mm").trim().parse::<f64>().unwrap_or(40.0) * k;
        // ponytail: every table of a stack laid out at the first one's
        // size; tables of different widths or heights would overlap.
        let mut tables: Vec<document::entities::Table> = Vec::new();
        let (mut width, mut height) = (0.0, 0.0);
        for (t, chunk) in rows.chunks(max_rows).enumerate() {
            let first = parcel_table(DVec2::ZERO, chunk, k);
            if t == 0 {
                width = first.columns.iter().map(|c| c.width).sum::<f64>() + gap;
                height = first.rows.iter().map(|r| r.height).sum::<f64>() + gap;
            }
            let (along, across) = ((t % stack) as f64, (t / stack) as f64);
            let (dx, dy) = if w.across { (along * width, across * height) } else { (across * width, along * height) };
            tables.push(parcel_table(DVec2::new(p[0] + dx, p[1] - dy), chunk, k));
        }
        if !self.ensure_layer(i, w.layer.trim()) {
            return;
        }
        self.push_undo_snapshot(i, "ADDPARCELTABLE");
        for mut table in tables {
            table.common.layer = w.layer.trim().to_string();
            self.commit_entity_handle_preserve_layer(EntityType::Table(Box::new(table)));
        }
    }
}

fn start_parcel_table(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.open_parcel_table();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ADDPARCELTABLE"],
    start_parcel_table
));

fn start_parcel_table_picked(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest);
    app.parcel_table_picked(rest);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_PARCELTABLEPICKED",
    start: start_parcel_table_picked,
});

fn start_parcel_table_place(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest);
    app.place_parcel_table(i, rest);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_PARCELTABLEPLACE ",
    start: start_parcel_table_place,
});
