//! ADDPOINTTABLE: a table of point coordinates (Point Number, Easting,
//! Northing, Elevation, Description) from the selected COGO points, POINT
//! objects and polyline vertices, or every COGO point and POINT in model
//! space when nothing was selected. The command asks for the objects and
//! the insertion point (`modules::annotate::point_table_cmd`) and hands
//! them here as `_POINTTABLEPLACE x,y,z h1,h2,…`.

use document::{Document, EntityType, Handle};
use iced::Task;

use crate::app::{Message, OpenCADStudio};

/// One table row: number or name, easting, northing, elevation, description.
type Row = (String, f64, f64, f64, String);

/// The rows `entity` adds; `next` numbers the rows of objects that carry no
/// number of their own (POINT objects and vertices).
fn rows_of(entity: &EntityType, doc: &Document, next: &mut usize, out: &mut Vec<Row>) {
    if let Some((number, p, description)) = crate::entities::civil::cogo_point_row(entity, doc) {
        out.push((number.to_string(), p.x, p.y, p.z, description));
        return;
    }
    let mut push = |x: f64, y: f64, z: f64| {
        *next += 1;
        out.push((next.to_string(), x, y, z, String::new()));
    };
    match entity {
        EntityType::Point(p) => push(p.location.x, p.location.y, p.location.z),
        EntityType::LwPolyline(p) => {
            for v in &p.vertices {
                push(v.location.x, v.location.y, p.elevation);
            }
        }
        EntityType::Polyline2D(p) => {
            for v in &p.vertices {
                push(v.location.x, v.location.y, p.elevation);
            }
        }
        EntityType::Polyline3D(p) => {
            for v in &p.vertices {
                push(v.position.x, v.position.y, v.position.z);
            }
        }
        _ => {}
    }
}

fn place_point_table(app: &mut OpenCADStudio, i: usize, rest: &str) {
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
    let all = selected.is_empty();
    let handles = if all {
        doc.block_records
            .get("*Model_Space")
            .map(|record| record.entity_handles.clone())
            .unwrap_or_default()
    } else {
        selected
    };
    let mut rows = Vec::new();
    let mut next = 0;
    for handle in handles {
        let Some(entity) = doc.get_entity(handle) else { continue };
        if all && !matches!(entity, EntityType::Point(_) | EntityType::Extended(_)) {
            continue;
        }
        rows_of(entity, doc, &mut next, &mut rows);
    }
    if rows.is_empty() {
        app.command_line.push_error("ADDPOINTTABLE  No COGO points, points or polyline vertices found.");
        return;
    }
    let decimals = usize::from(doc.header.linear_unit_precision.clamp(0, 8) as u8);
    let mut table = crate::app::annotation_data::styled_grid_table(
        doc,
        [p[0], p[1], p[2]],
        rows.len(),
        &[1.44, 2.16, 2.16, 1.44, 2.88],
    );
    for (column, title) in ["Point Number", "Easting", "Northing", "Elevation", "Description"].iter().enumerate() {
        table.set_cell_text(0, column, title);
    }
    for (r, (name, x, y, z, description)) in rows.iter().enumerate() {
        table.set_cell_text(r + 1, 0, name);
        table.set_cell_text(r + 1, 1, &format!("{x:.decimals$}"));
        table.set_cell_text(r + 1, 2, &format!("{y:.decimals$}"));
        table.set_cell_text(r + 1, 3, &format!("{z:.decimals$}"));
        table.set_cell_text(r + 1, 4, description);
    }
    crate::app::annotation_data::finish_grid_cells(&mut table);
    let count = rows.len();
    app.push_undo_snapshot(i, "ADDPOINTTABLE");
    if app.commit_entity_handle(EntityType::Table(Box::new(table))).is_some() {
        app.command_line.push_output(&format!("ADDPOINTTABLE  {count} point(s) listed."));
    }
}

fn start_point_table(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CadCommand;
    use crate::modules::annotate::point_table_cmd::PointTableCommand;

    let selected = app.tabs[i].scene.selected_handles_in_order();
    let cmd = PointTableCommand::with_selection(selected);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart {
    names: &["ADDPOINTTABLE"],
    start: start_point_table,
});

fn start_point_table_place(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let rest = command_text.split_once(' ').map_or("", |(_, rest)| rest);
    place_point_table(app, i, rest);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_POINTTABLEPLACE ",
    start: start_point_table_place,
});

#[cfg(test)]
mod tests {
    use crate::app::OpenCADStudio;
    use document::entities::{LwPolyline, LwVertex, Point};
    use document::types::{Vector2, Vector3};
    use document::EntityType;

    #[test]
    fn point_table_lists_points_and_vertices() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let mut point = Point::new();
        point.location = Vector3::new(100.0, 200.0, 5.5);
        app.tabs[i].scene.add_entity(EntityType::Point(point));
        let mut pline = LwPolyline::new();
        pline.elevation = 2.0;
        pline.vertices = vec![LwVertex::new(Vector2::new(0.0, 0.0)), LwVertex::new(Vector2::new(10.0, 0.0))];
        let pline = app.tabs[i].scene.add_entity(EntityType::LwPolyline(pline));
        // Nothing selected: every POINT in model space, not the polyline.
        super::place_point_table(&mut app, i, "0.0,0.0,0.0 ");
        // The polyline: one row per vertex.
        super::place_point_table(&mut app, i, &format!("50.0,0.0,0.0 {:X}", pline.value()));
        let tables: Vec<_> = app.tabs[i]
            .scene
            .session
            .document
            .entities()
            .filter_map(|e| match e {
                EntityType::Table(t) => Some(t.clone()),
                _ => None,
            })
            .collect();
        assert_eq!(tables.len(), 2);
        let text = |t: &document::entities::Table, r: usize, c: usize| t.cell_text(r, c).unwrap_or_default().to_string();
        assert_eq!(tables[0].rows.len(), 2);
        assert_eq!(text(&tables[0], 1, 1), "100.0000");
        assert_eq!(text(&tables[0], 1, 3), "5.5000");
        assert_eq!(tables[1].rows.len(), 3);
        assert_eq!(text(&tables[1], 2, 1), "10.0000");
        assert_eq!(text(&tables[1], 2, 3), "2.0000");
    }
}
