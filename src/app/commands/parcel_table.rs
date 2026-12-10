//! ADDPARCELTABLE: a parcel area table (Parcel, Area, Perimeter, Points)
//! from the selected parcels, or every parcel of the drawing when nothing
//! was selected. The steps are ADDPOINTTABLE's
//! (`modules::annotate::point_table_cmd`), handed here as
//! `_PARCELTABLEPLACE x,y,z h1,h2,…`.

use document::{Document, EntityType, Handle};
use glam::DVec2;
use iced::Task;

use crate::app::{Message, OpenCADStudio};

/// Whether `entity` is a parcel (not its site, which is a record of the same
/// class).
fn is_parcel(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Extended(x) if matches!(&x.data, document::entities::ExtendedEntityData::Arch(a) if a.parcel_site().is_some()))
}

/// Point numbers as a short list: runs of consecutive numbers as `3-12`.
fn number_runs(numbers: &[u32]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut i = 0;
    while i < numbers.len() {
        let mut j = i;
        while j + 1 < numbers.len() && numbers[j + 1] == numbers[j] + 1 {
            j += 1;
        }
        parts.push(match j - i {
            0 => numbers[i].to_string(),
            1 => format!("{},{}", numbers[i], numbers[j]),
            _ => format!("{}-{}", numbers[i], numbers[j]),
        });
        i = j + 1;
    }
    parts.join(",")
}

/// One row: name, area, perimeter and the COGO point numbers at the
/// corners, in the ring's order.
fn parcel_row(doc: &Document, parcel: Handle, points: &[(u32, DVec2)]) -> Option<(String, f64, f64, String)> {
    // ponytail: the outline is the site topology's polyline, so an arc side
    // counts as its chords and a parcel's holes are not subtracted.
    let ring = super::parcels::parcel_ring_in(doc, parcel)?;
    let n = ring.len();
    let area = (0..n).map(|k| ring[k].perp_dot(ring[(k + 1) % n])).sum::<f64>().abs() / 2.0;
    let perimeter = (0..n).map(|k| ring[k].distance(ring[(k + 1) % n])).sum::<f64>();
    let numbers: Vec<u32> = ring
        .iter()
        .filter_map(|v| points.iter().find(|(_, p)| p.distance(*v) < 1e-3).map(|(number, _)| *number))
        .collect();
    let name = document::classes::civil::parcel_name(doc, parcel).unwrap_or_else(|| format!("{:X}", parcel.value()));
    Some((name, area, perimeter, number_runs(&numbers)))
}

fn place_parcel_table(app: &mut OpenCADStudio, i: usize, rest: &str) {
    let (point, handles) = rest.split_once(' ').unwrap_or((rest, ""));
    let p: Vec<f64> = point.split(',').filter_map(|v| v.trim().parse().ok()).collect();
    if p.len() != 3 {
        return;
    }
    let doc = &app.tabs[i].scene.session.document;
    let selected: Vec<Handle> = handles
        .split(',')
        .filter_map(|h| u64::from_str_radix(h.trim(), 16).ok().map(Handle::new))
        .collect();
    let model: Vec<Handle> = doc
        .block_records
        .get("*Model_Space")
        .map(|record| record.entity_handles.clone())
        .unwrap_or_default();
    let points: Vec<(u32, DVec2)> = model
        .iter()
        .filter_map(|h| doc.get_entity(*h))
        .filter_map(|e| crate::entities::civil::cogo_point_row(e, doc))
        .map(|(number, p, _)| (number, DVec2::new(p.x, p.y)))
        .collect();
    let handles = if selected.is_empty() { model } else { selected };
    let rows: Vec<_> = handles
        .into_iter()
        .filter(|h| doc.get_entity(*h).is_some_and(is_parcel))
        .filter_map(|h| parcel_row(doc, h, &points))
        .collect();
    if rows.is_empty() {
        app.command_line.push_error("ADDPARCELTABLE  No parcels found.");
        return;
    }
    let decimals = usize::from(doc.header.linear_unit_precision.clamp(0, 8) as u8);
    let mut table = crate::app::annotation_data::styled_grid_table(doc, [p[0], p[1], p[2]], rows.len(), &[1.44, 2.16, 2.16, 2.88]);
    for (column, title) in ["Parcel", "Area", "Perimeter", "Points"].iter().enumerate() {
        table.set_cell_text(0, column, title);
    }
    for (r, (name, area, perimeter, numbers)) in rows.iter().enumerate() {
        table.set_cell_text(r + 1, 0, name);
        table.set_cell_text(r + 1, 1, &format!("{area:.decimals$}"));
        table.set_cell_text(r + 1, 2, &format!("{perimeter:.decimals$}"));
        table.set_cell_text(r + 1, 3, numbers);
    }
    crate::app::annotation_data::finish_grid_cells(&mut table);
    let count = rows.len();
    app.push_undo_snapshot(i, "ADDPARCELTABLE");
    if app.commit_entity_handle(EntityType::Table(Box::new(table))).is_some() {
        app.command_line.push_output(&format!("ADDPARCELTABLE  {count} parcel(s) listed."));
    }
}

fn start_parcel_table(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    use crate::modules::annotate::point_table_cmd::PointTableCommand;

    let selected = app.tabs[i].scene.selected_handles_in_order();
    let cmd = PointTableCommand::parcels(selected);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["ADDPARCELTABLE"],
    start: start_parcel_table,
});

fn start_parcel_table_place(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest);
    place_parcel_table(app, i, rest);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_PARCELTABLEPLACE ",
    start: start_parcel_table_place,
});

#[cfg(test)]
mod tests {
    #[test]
    fn point_numbers_read_as_runs() {
        assert_eq!(super::number_runs(&[1, 2, 3, 4, 12, 31, 32]), "1-4,12,31,32");
        assert_eq!(super::number_runs(&[]), "");
    }

    #[test]
    fn a_parcel_lists_its_area_and_perimeter() {
        use document::classes::civil as c3d;
        use document::types::Vector2;
        let mut app = crate::app::OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let site = c3d::add_site(doc, "Site 1", "").expect("site");
        let square = [Vector2::new(0.0, 0.0), Vector2::new(20.0, 0.0), Vector2::new(20.0, 10.0), Vector2::new(0.0, 10.0)];
        c3d::add_parcel(doc, site, &square, None).expect("parcel");
        super::place_parcel_table(&mut app, i, "100.0,0.0,0.0 ");
        let table = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .find_map(|e| match e {
                document::EntityType::Table(t) => Some(t.clone()),
                _ => None,
            })
            .expect("a table");
        assert_eq!(table.rows.len(), 2);
        assert_eq!(table.cell_text(1, 1).unwrap_or_default(), "200.0000");
        assert_eq!(table.cell_text(1, 2).unwrap_or_default(), "60.0000");
    }
}
