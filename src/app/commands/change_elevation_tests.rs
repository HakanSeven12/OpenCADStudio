//! CHANGEELEVATION carried out, at survey coordinates (E 500 000 /
//! N 6 900 000).

use super::*;
use document::entities::{AttributeEntity, Insert, Line, LwPolyline, LwVertex, Point};
use document::types::{Vector2, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

fn v(x: f64, y: f64, z: f64) -> Vector3 {
    Vector3::new(E + x, N + y, z)
}

/// A drawing with the surface "Top": two planes meeting at a ridge x = 40
/// (level 12), 10 at x = 0 and 6 at x = 100, over y 0..100.
fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let z = |x: f64| if x <= 40.0 { 10.0 + 0.05 * x } else { 12.0 - 0.1 * (x - 40.0) };
    let points: Vec<Vector3> = [(0.0, 0.0), (40.0, 0.0), (100.0, 0.0), (0.0, 100.0), (40.0, 100.0), (100.0, 100.0)].iter().map(|&(x, y)| v(x, y, z(x))).collect();
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    c3d::add_tin_surface_from_triangles(doc, "Top", &points, &[[0, 1, 4], [0, 4, 3], [1, 2, 5], [1, 5, 4]], &[false; 4], None).unwrap();
    app
}

fn add(app: &mut OpenCADStudio, entity: EntityType) -> Handle {
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(entity)
}

fn line(app: &mut OpenCADStudio, a: (f64, f64, f64), b: (f64, f64, f64)) -> Handle {
    add(app, EntityType::Line(Line::from_points(v(a.0, a.1, a.2), v(b.0, b.1, b.2))))
}

fn polyline(app: &mut OpenCADStudio, points: &[(f64, f64)], elevation: f64) -> Handle {
    let mut p = LwPolyline::new();
    p.elevation = elevation;
    p.vertices = points.iter().map(|&(x, y)| LwVertex::new(Vector2::new(E + x, N + y))).collect();
    add(app, EntityType::LwPolyline(p))
}

fn block(app: &mut OpenCADStudio, x: f64, y: f64, z: f64) -> Handle {
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw("PEG", Vector3::ZERO, vec![EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::UNIT_X))]);
    let mut insert = Insert::new("PEG", v(x, y, z));
    let mut attribute = AttributeEntity::new("TAG".into(), "7".into());
    attribute.insertion_point = v(x + 1.0, y, z + 0.5);
    insert.attributes.push(attribute);
    add(app, EntityType::Insert(Box::new(insert)))
}

fn select(app: &mut OpenCADStudio, handles: &[Handle]) {
    let i = app.active_tab;
    app.tabs[i].scene.session.deselect_all();
    for h in handles {
        app.tabs[i].scene.select_entity(*h, false);
    }
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.run_command_line(line);
}

fn entity(app: &OpenCADStudio, h: Handle) -> EntityType {
    app.tabs[app.active_tab].scene.session.document.get_entity(h).unwrap().clone()
}

/// Every entity of the drawing, as text.
fn everything(app: &OpenCADStudio) -> String {
    let mut all: Vec<_> = app.tabs[app.active_tab].scene.session.document.entities().cloned().collect();
    all.sort_by_key(|e| e.common().handle.value());
    format!("{all:?}")
}

fn count(app: &OpenCADStudio) -> usize {
    app.tabs[app.active_tab].scene.session.document.entities().count()
}

/// Landed and still open undo steps.
fn undo_steps(app: &OpenCADStudio) -> usize {
    let history = &app.tabs[app.active_tab].history;
    history.undo_stack.len() + usize::from(history.pending.is_some())
}

fn undo(app: &mut OpenCADStudio) {
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
}

/// The levels of an object's points.
fn levels(app: &OpenCADStudio, h: Handle) -> Vec<f64> {
    let z: Vec<f64> = match entity(app, h) {
        EntityType::Point(p) => vec![p.location.z],
        EntityType::Line(l) => vec![l.start.z, l.end.z],
        EntityType::LwPolyline(p) => vec![p.elevation],
        EntityType::Polyline3D(p) => p.vertices.iter().map(|v| v.position.z).collect(),
        EntityType::Insert(i) => std::iter::once(i.insert_point.z).chain(i.attributes.iter().map(|a| a.insertion_point.z)).collect(),
        _ => {
            let doc = &app.tabs[app.active_tab].scene.session.document;
            let number = match doc.get_entity(h) {
                Some(EntityType::Extended(x)) => match &x.data {
                    document::entities::ExtendedEntityData::Civil(a) => a.cogo_point_number(),
                    _ => None,
                },
                _ => None,
            };
            c3d::cogo_points(doc).iter().filter(|p| Some(p.number) == number).map(|p| p.position.z).collect()
        }
    };
    z.into_iter().map(|z| (z * 1e6).round() / 1e6).collect()
}

fn cogo(app: &mut OpenCADStudio, x: f64, y: f64, z: f64) -> Handle {
    let i = app.active_tab;
    c3d::create_cogo_point(&mut app.tabs[i].scene.session.document, v(x, y, z), Some("KB"), None).unwrap().0
}

fn report_file(name: &str) -> std::path::PathBuf {
    let path = std::env::temp_dir().join(format!("ocs-chgelev-{}-{name}.txt", std::process::id()));
    let _ = std::fs::remove_file(&path);
    path
}

#[test]
fn a_mixed_selection_goes_to_the_surface_as_one_undo_step() {
    let mut app = app();
    let point = add(&mut app, EntityType::Point(Point::at(v(20.0, 10.0, 0.0))));
    let peg = block(&mut app, 20.0, 30.0, 1.0);
    let survey = cogo(&mut app, 20.0, 40.0, 2.0);
    let l = line(&mut app, (10.0, 20.0, 0.0), (60.0, 20.0, 0.0));
    let p = polyline(&mut app, &[(10.0, 50.0), (60.0, 50.0)], 3.0);
    let off = add(&mut app, EntityType::Point(Point::at(v(500.0, 10.0, 4.0))));
    let all = [point, peg, survey, l, p, off];
    let (before, objects, steps) = (everything(&app), count(&app), undo_steps(&app));
    select(&mut app, &all);
    run(&mut app, "CHANGEELEVATION SURFACE Top");
    assert_eq!(levels(&app, point), [11.0]);
    // The attribute moves with its block.
    assert_eq!(levels(&app, peg), [11.0, 11.5]);
    assert_eq!(levels(&app, survey), [11.0]);
    // Across the ridge and the squares' diagonals (x = 52 at y 20, x = 20
    // at y 50).
    assert_eq!(levels(&app, l), [10.5, 12.0, 10.8, 10.0]);
    assert_eq!(levels(&app, p), [10.5, 11.0, 12.0, 10.0]);
    assert_eq!(levels(&app, off), [4.0]);
    assert!(matches!(entity(&app, l), EntityType::Polyline3D(_)) && matches!(entity(&app, p), EntityType::Polyline3D(_)));
    // Changed, not added: nothing old left behind.
    assert_eq!(count(&app), objects);
    assert_eq!(undo_steps(&app), steps + 1);
    undo(&mut app);
    assert_eq!(everything(&app), before);
    assert_eq!(levels(&app, survey), [2.0]);
}

#[test]
fn to_a_level_and_raise_then_lower() {
    let mut app = app();
    let point = add(&mut app, EntityType::Point(Point::at(v(20.0, 10.0, 7.3))));
    let peg = block(&mut app, 20.0, 30.0, 1.0);
    let survey = cogo(&mut app, 20.0, 40.0, 2.0);
    let l = line(&mut app, (10.0, 20.0, 0.1), (60.0, 20.0, 0.2));
    let p = polyline(&mut app, &[(10.0, 50.0), (60.0, 50.0)], 3.0);
    let all = [point, peg, survey, l, p];
    let start: Vec<_> = all.iter().map(|h| levels(&app, *h)).collect();
    select(&mut app, &all);
    run(&mut app, "CHANGEELEVATION RAISE +0.150");
    assert_eq!(levels(&app, point), [7.45]);
    assert_eq!(levels(&app, survey), [2.15]);
    assert_eq!(levels(&app, l), [0.25, 0.35]);
    select(&mut app, &all);
    run(&mut app, "CHANGEELEVATION RAISE -0.150");
    assert_eq!(all.iter().map(|h| levels(&app, *h)).collect::<Vec<_>>(), start);
    select(&mut app, &all);
    run(&mut app, "CHANGEELEVATION LEVEL 12.345");
    assert_eq!(levels(&app, point), [12.345]);
    assert_eq!(levels(&app, peg), [12.345, 12.845]);
    assert_eq!(levels(&app, survey), [12.345]);
    assert_eq!(levels(&app, l), [12.345, 12.345]);
    assert_eq!(levels(&app, p), [12.345]);
    assert!(matches!(entity(&app, p), EntityType::LwPolyline(_)));
}

#[test]
fn copies_go_to_their_layer_and_the_old_objects_stay() {
    let mut app = app();
    let point = add(&mut app, EntityType::Point(Point::at(v(20.0, 10.0, 0.0))));
    let peg = block(&mut app, 20.0, 30.0, 1.0);
    let survey = cogo(&mut app, 20.0, 40.0, 2.0);
    let l = line(&mut app, (10.0, 20.0, 0.0), (60.0, 20.0, 0.0));
    let all = [point, peg, survey, l];
    let before: Vec<EntityType> = all.iter().map(|h| entity(&app, *h)).collect();
    let (objects, survey_level) = (count(&app), levels(&app, survey));
    select(&mut app, &all);
    run(&mut app, "CHANGEELEVATION SURFACE Top COPY \"As built\"");
    assert_eq!(all.iter().map(|h| entity(&app, *h)).collect::<Vec<_>>(), before);
    assert_eq!(levels(&app, survey), survey_level);
    let doc = &app.tabs[app.active_tab].scene.session.document;
    let made: Vec<&EntityType> = doc.entities().filter(|e| e.common().layer == "As built").collect();
    assert_eq!(made.len(), 4, "{}", count(&app) - objects);
    assert!(made.iter().any(|e| matches!(e, EntityType::Polyline3D(_))));
    assert!(made.iter().any(|e| matches!(e, EntityType::Insert(i) if (i.insert_point.z - 11.0).abs() < 1e-9 && (i.attributes[0].insertion_point.z - 11.5).abs() < 1e-9)));
    assert!(c3d::cogo_points(doc).iter().any(|p| (p.position.z - 11.0).abs() < 1e-9));
    undo(&mut app);
    assert_eq!(count(&app), objects);
}

#[test]
fn a_report_only_changes_nothing_and_says_the_differences() {
    let mut app = app();
    let point = add(&mut app, EntityType::Point(Point::at(v(20.0, 10.0, 11.25))));
    let l = line(&mut app, (10.0, 20.0, 10.4), (60.0, 20.0, 10.3));
    let off = add(&mut app, EntityType::Point(Point::at(v(500.0, 10.0, 4.0))));
    let (before, steps) = (everything(&app), undo_steps(&app));
    let file = report_file("report-only");
    select(&mut app, &[point, l, off]);
    run(&mut app, &format!("CHANGEELEVATION SURFACE Top REPORT ONLY FILE \"{}\"", file.display()));
    assert_eq!(everything(&app), before);
    assert_eq!(undo_steps(&app), steps);
    let text = std::fs::read_to_string(&file).unwrap();
    let csv = std::fs::read_to_string(file.with_extension("csv")).unwrap();
    for wanted in ["plus is above, minus is below", "Top", "+0.250", "-0.100", "+0.300", "lowest", "highest", "mean", "off the surface"] {
        assert!(text.contains(wanted), "{wanted}\n{text}");
    }
    assert!(csv.starts_with("Kind,Name,Layer,Vertex,E,N,Level,Surface level,Difference,Note"), "{csv}");
    let _ = (std::fs::remove_file(&file), std::fs::remove_file(file.with_extension("csv")));
}

#[test]
fn locked_layers_are_left_and_nothing_to_do_makes_no_undo_step() {
    let mut app = app();
    let point = add(&mut app, EntityType::Point(Point::at(v(500.0, 10.0, 4.0))));
    let steps = undo_steps(&app);
    select(&mut app, &[point]);
    run(&mut app, "CHANGEELEVATION SURFACE Top");
    run(&mut app, "CHANGEELEVATION LEVEL 4");
    assert_eq!(undo_steps(&app), steps);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.layers.get_mut("0").unwrap().lock();
    run(&mut app, &format!("CHANGEELEVATION LEVEL 9 OBJECT {:X}", point.value()));
    assert_eq!(levels(&app, point), [4.0]);
}

#[test]
fn a_feature_line_is_changed_or_copied() {
    let mut app = app();
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    let site = c3d::add_site(doc, "Site", "").unwrap();
    let f = c3d::add_feature_line(doc, site, "FL1", &[v(10.0, 20.0, 0.0), v(60.0, 20.0, 0.0)], None).unwrap();
    let points = |app: &OpenCADStudio, h| c3d::feature_line_vertices(&app.tabs[app.active_tab].scene.session.document, h).unwrap().iter().map(|p| (p.point.z * 1e6).round() / 1e6).collect::<Vec<_>>();
    run(&mut app, &format!("CHANGEELEVATION SURFACE Top COPY Copies OBJECT {:X}", f.value()));
    assert_eq!(points(&app, f), [0.0, 0.0]);
    let made = app.tabs[i].scene.session.document.entities().find(|e| e.common().layer == "Copies").map(|e| e.common().handle).expect("a copy");
    assert_eq!(points(&app, made), [10.5, 12.0, 10.8, 10.0]);
    run(&mut app, &format!("CHANGEELEVATION SURFACE Top OBJECT {:X}", f.value()));
    assert_eq!(points(&app, f), [10.5, 12.0, 10.8, 10.0]);
    undo(&mut app);
    assert_eq!(points(&app, f), [0.0, 0.0]);
}

/// A line's new points leave a neighbour's grading in place, a graded line
/// takes its grading along, and undo brings back every entity.
#[test]
fn undo_brings_back_a_graded_site() {
    use crate::scene::grading::{create, Link, Side, Spec, Target};
    let mut app = app();
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    let site = c3d::add_site(doc, "Site", "").unwrap();
    let graded = c3d::add_feature_line(doc, site, "FL1", &[v(10.0, 20.0, 0.0), v(60.0, 20.0, 0.0)], None).unwrap();
    let lone = c3d::add_feature_line(doc, site, "FL2", &[v(10.0, 70.0, 0.0), v(60.0, 70.0, 0.0)], None).unwrap();
    let group = c3d::create::add_grading_group_named(doc, "Group").unwrap();
    let spec = Spec { target: Target::Distance(5.0), cut_grade: 0.5, fill_grade: 0.5, grade: -0.5, side: Side::Right, range: None };
    create(doc, Link { footprint: graded, group, criteria: "Grade to Distance".into(), spec, grades: [false; 3], styles: Default::default(), anchor: None, kept: None }, "0").unwrap();
    for line in [lone, graded] {
        let before = everything(&app);
        run(&mut app, &format!("CHANGEELEVATION LEVEL 7 OBJECT {:X}", line.value()));
        let points = c3d::feature_line_vertices(&app.tabs[i].scene.session.document, line).unwrap();
        assert!(points.iter().all(|p| (p.point.z - 7.0).abs() < 1e-6));
        undo(&mut app);
        assert!(everything(&app) == before, "undo of {line:?}");
    }
}

/// The new 3D polyline keeps its handle and extended data through a save.
#[test]
fn a_saved_drawing_holds_the_changes() {
    let mut app = app();
    let l = line(&mut app, (10.0, 20.0, 0.0), (60.0, 20.0, 0.0));
    let p = polyline(&mut app, &[(10.0, 50.0), (60.0, 50.0)], 3.0);
    let survey = cogo(&mut app, 20.0, 40.0, 2.0);
    select(&mut app, &[l, p, survey]);
    run(&mut app, "CHANGEELEVATION SURFACE Top");
    let path = std::env::temp_dir().join(format!("ocs-chgelev-{}.dwg", std::process::id()));
    app.automation_op(&serde_json::json!({"op":"save","path":path}).to_string());
    let mut reopened = OpenCADStudio::new_for_test();
    reopened.automation_op(&serde_json::json!({"op":"open","path":path}).to_string());
    assert_eq!(levels(&reopened, l), [10.5, 12.0, 10.8, 10.0]);
    assert_eq!(levels(&reopened, p), [10.5, 11.0, 12.0, 10.0]);
    assert_eq!(levels(&reopened, survey), [11.0]);
    let _ = std::fs::remove_file(path);
}

/// The window: opened on the selection, a way chosen, Apply.
#[test]
fn the_window_applies() {
    use crate::app::ModalKind;
    use crate::ui::window::change_elevation::{ChangeElevationMsg as M, Mode};
    let mut app = app();
    let point = add(&mut app, EntityType::Point(Point::at(v(20.0, 10.0, 1.0))));
    select(&mut app, &[point]);
    run(&mut app, "CHANGEELEVATION");
    assert_eq!(app.active_modal, Some(ModalKind::ChangeElevation));
    let state = app.dialogs.change_elevation_dialog.clone().unwrap();
    assert_eq!((state.objects, state.surface.as_deref(), state.height.as_str(), state.vertices), (1, Some("Top"), "0.000", true));
    let send = |app: &mut OpenCADStudio, m| drop(app.update(Message::ChangeElevation(m)));
    send(&mut app, M::Mode(Mode::Level));
    send(&mut app, M::Apply);
    assert_eq!((app.active_modal, levels(&app, point)), (Some(ModalKind::ChangeElevation), vec![1.0]), "no level typed");
    send(&mut app, M::Level("8".into()));
    send(&mut app, M::Apply);
    assert_eq!((app.active_modal, levels(&app, point)), (None, vec![8.0]));
}

/// Many points at once: each keeps its own level change.
#[test]
fn many_points_are_quick() {
    let mut app = app();
    let points: Vec<Handle> = (0..5_000).map(|k| add(&mut app, EntityType::Point(Point::at(v((k % 100) as f64 * 0.9 + 0.3, (k / 100) as f64 + 0.5, 0.0))))).collect();
    let start = std::time::Instant::now();
    let request = Request { way: Way::Surface { surface: "Top".into(), height: 0.0, vertices: true, tolerance: TOLERANCE }, objects: points.clone(), copy: None, report_only: false, file: None, crossings: false };
    let i = app.active_tab;
    app.change_elevation(i, &request).unwrap();
    println!("5 000 points: {:?}", start.elapsed());
    let cogos: Vec<Handle> = (0..300).map(|k| cogo(&mut app, (k % 90) as f64 + 0.5, (k / 90) as f64 + 0.5, 0.0)).collect();
    let start = std::time::Instant::now();
    app.change_elevation(i, &Request { objects: cogos, ..request }).unwrap();
    println!("300 COGO points: {:?}", start.elapsed());
    assert!(levels(&app, points[4_999])[0] > 0.0);
}

/// The vertices of a 3D polyline are on its layer, whether it came from a
/// conversion or from a copy.
#[test]
fn vertices_follow_their_polylines_layer() {
    let mut app = app();
    let l = line(&mut app, (10.0, 20.0, 0.0), (60.0, 20.0, 0.0));
    let i = app.active_tab;
    app.tabs[i].scene.ensure_layer("Kerb");
    app.tabs[i].scene.session.document.get_entity_mut(l).unwrap().common_mut().layer = "Kerb".into();
    run(&mut app, &format!("CHANGEELEVATION SURFACE Top OBJECT {:X}", l.value()));
    let layers = |app: &OpenCADStudio, layer: &str| {
        let mut seen = Vec::new();
        for e in app.tabs[app.active_tab].scene.session.document.entities() {
            if let EntityType::Polyline3D(p) = e {
                if p.common.layer == layer {
                    seen.extend(p.vertices.iter().map(|v| v.layer.clone()));
                }
            }
        }
        seen.dedup();
        seen
    };
    assert_eq!(layers(&app, "Kerb"), ["Kerb"]);
    // Copies of it, made by moving (RAISE) and by new vertices.
    run(&mut app, &format!("CHANGEELEVATION RAISE 1 COPY Up OBJECT {:X}", l.value()));
    assert_eq!(layers(&app, "Up"), ["Up"]);
    run(&mut app, &format!("CHANGEELEVATION LEVEL 9 COPY Flat OBJECT {:X}", l.value()));
    assert_eq!(layers(&app, "Flat"), ["Flat"]);
    assert_eq!(layers(&app, "Kerb"), ["Kerb"]);
}

/// Runs `options` on `handles` with a report; its CSV rows, cell by cell.
fn report(app: &mut OpenCADStudio, handles: &[Handle], options: &str, name: &str) -> Vec<Vec<String>> {
    let file = report_file(name);
    let csv = file.with_extension("csv");
    let _ = std::fs::remove_file(&csv);
    select(app, handles);
    run(app, &format!("CHANGEELEVATION {options} FILE \"{}\"", file.display()));
    let rows = std::fs::read_to_string(&csv).unwrap_or_default();
    let _ = (std::fs::remove_file(&file), std::fs::remove_file(&csv));
    rows.lines().map(|l| l.split(',').map(str::to_string).collect()).collect()
}

/// The rows whose Vertex cell is `what`, as E, level, surface level and
/// difference.
fn found(rows: &[Vec<String>], what: &str) -> Vec<[f64; 4]> {
    let number = |cell: &str| (cell.parse::<f64>().unwrap_or(f64::NAN) * 1e3).round() / 1e3;
    rows.iter().filter(|r| r.get(3).is_some_and(|c| c == what)).map(|r| [number(&r[4]) - E, number(&r[6]), number(&r[7]), number(&r[8])]).collect()
}

fn order(rows: &[Vec<String>]) -> Vec<&str> {
    rows.iter().skip(1).filter(|r| r.first().is_some_and(|c| c == "Line")).map(|r| r[3].as_str()).collect()
}

/// Across the ridge (x = 40) and the east square's diagonal (x = 52), where
/// the line is farthest from the surface.
fn crossing_line(app: &mut OpenCADStudio) -> Handle {
    line(app, (10.0, 20.0, 10.4), (60.0, 20.0, 10.3))
}

#[test]
fn crossing_points_are_listed_in_order_when_asked() {
    let mut app = app();
    let l = crossing_line(&mut app);
    let before = everything(&app);
    for (k, vertices) in ["ON", "OFF"].iter().enumerate() {
        let rows = report(&mut app, &[l], &format!("SURFACE Top VERTICES {vertices} CROSSINGS ON REPORT ONLY"), &format!("on{k}"));
        assert_eq!(order(&rows), ["1", "crossing", "crossing", "2", "lowest", "highest", "mean"], "{rows:?}");
        assert_eq!(found(&rows, "crossing"), [[40.0, 10.34, 12.0, -1.66], [52.0, 10.316, 10.8, -0.484]]);
        // The crossings are among the lowest, highest and mean.
        assert_eq!(found(&rows, "lowest")[0][3], -1.66);
        assert!(found(&rows, "greatest").is_empty());
        assert_eq!(everything(&app), before);
    }
}

#[test]
fn without_the_tick_a_worse_crossing_still_shows_as_one_line() {
    let mut app = app();
    let l = crossing_line(&mut app);
    let before = everything(&app);
    let rows = report(&mut app, &[l], "SURFACE Top REPORT ONLY", "off");
    assert_eq!(order(&rows), ["1", "2", "lowest", "highest", "mean", "greatest"], "{rows:?}");
    assert_eq!(found(&rows, "lowest")[0][3], -0.1);
    let greatest = found(&rows, "greatest")[0];
    assert_eq!((greatest[0], greatest[3]), (40.0, -1.66));
    assert_eq!(everything(&app), before);
    // Nothing added when a vertex is the farthest.
    let high = line(&mut app, (10.0, 20.0, 20.0), (60.0, 20.0, 20.0));
    let rows = report(&mut app, &[high], "SURFACE Top REPORT ONLY", "high");
    assert_eq!(order(&rows), ["1", "2", "lowest", "highest", "mean"], "{rows:?}");
}

#[test]
fn the_crossing_points_of_a_change_and_what_the_option_needs() {
    let mut app = app();
    let l = crossing_line(&mut app);
    // Without a report, or without a surface, it is refused.
    let (before, steps) = (everything(&app), undo_steps(&app));
    select(&mut app, &[l]);
    run(&mut app, "CHANGEELEVATION SURFACE Top CROSSINGS ON");
    select(&mut app, &[l]);
    run(&mut app, "CHANGEELEVATION LEVEL 9 CROSSINGS ON REPORT ONLY");
    assert_eq!((everything(&app), undo_steps(&app)), (before, steps));
    // With a change the levels listed are those before it.
    let rows = report(&mut app, &[l], "SURFACE Top CROSSINGS ON", "change");
    assert_eq!(found(&rows, "crossing")[0], [40.0, 10.34, 12.0, -1.66]);
    assert_eq!(levels(&app, l), [10.5, 12.0, 10.8, 10.0]);
}

/// Enough points for the window to work in the background, and the request
/// to set them to level 8.
fn many(app: &mut OpenCADStudio) -> (Vec<Handle>, Request) {
    let points: Vec<Handle> = (0..BACKGROUND_FROM + 1).map(|k| add(app, EntityType::Point(Point::at(v((k % 90) as f64 + 0.5, (k / 90) as f64 + 0.5, 1.0))))).collect();
    select(app, &points);
    run(app, "CHANGEELEVATION");
    let request = Request { way: Way::Level(8.0), objects: Vec::new(), copy: None, report_only: false, file: None, crossings: false };
    (points, request)
}

fn send(app: &mut OpenCADStudio, m: crate::ui::window::change_elevation::ChangeElevationMsg) {
    drop(app.update(Message::ChangeElevation(m)));
}

fn running(app: &OpenCADStudio) -> bool {
    app.dialogs.change_elevation_dialog.as_ref().is_some_and(|s| s.running.is_some())
}

#[test]
fn a_big_job_changes_nothing_until_it_is_written_as_one_step() {
    use crate::ui::window::change_elevation::ChangeElevationMsg as M;
    let mut app = app();
    let (points, request) = many(&mut app);
    let (before, steps, i) = (everything(&app), undo_steps(&app), app.active_tab);
    let (id, work) = app.elevation_apply(i, request.clone()).unwrap().expect("in the background");
    assert!(running(&app));
    // No second Apply while it runs.
    assert!(app.elevation_apply(i, request).unwrap().is_none());
    work();
    assert_eq!(everything(&app), before, "working it out only reads");
    send(&mut app, M::Planned(id));
    assert_eq!(everything(&app), before, "the window says it is writing first");
    send(&mut app, M::Write(id));
    assert!(points.iter().all(|h| levels(&app, *h) == [8.0]));
    assert_eq!((undo_steps(&app), app.active_modal), (steps + 1, None));
    undo(&mut app);
    assert_eq!(everything(&app), before);
}

#[test]
fn a_cancelled_job_leaves_the_drawing_alone() {
    use crate::ui::window::change_elevation::ChangeElevationMsg as M;
    let mut app = app();
    let (_, request) = many(&mut app);
    let (before, i) = (everything(&app), app.active_tab);
    for cancel_by_closing in [false, true] {
        run(&mut app, "CHANGEELEVATION");
        let (id, work) = app.elevation_apply(i, request.clone()).unwrap().unwrap();
        match cancel_by_closing {
            false => send(&mut app, M::Cancel),
            true => drop(app.update(Message::CloseModal)),
        }
        assert!(!running(&app));
        work();
        send(&mut app, M::Planned(id));
        send(&mut app, M::Write(id));
        assert_eq!(everything(&app), before);
    }
}

#[test]
fn another_tab_or_a_closed_one_is_safe() {
    use crate::ui::window::change_elevation::ChangeElevationMsg as M;
    // Switched to another drawing: its own drawing is still the one changed.
    let mut app = app();
    let (points, request) = many(&mut app);
    let first = app.active_tab;
    let (id, work) = app.elevation_apply(first, request.clone()).unwrap().unwrap();
    app.push_test_document();
    app.active_tab = app.tabs.len() - 1;
    assert_ne!(app.active_tab, first);
    let other = everything(&app);
    work();
    send(&mut app, M::Planned(id));
    send(&mut app, M::Write(id));
    assert_eq!(everything(&app), other);
    app.active_tab = first;
    assert_eq!(levels(&app, points[0]), [8.0]);
    // Closed: nothing happens.
    run(&mut app, "CHANGEELEVATION");
    select(&mut app, &points);
    run(&mut app, "CHANGEELEVATION");
    let (id, work) = app.elevation_apply(first, request).unwrap().unwrap();
    app.close_tab_at(first, None, false);
    work();
    send(&mut app, M::Planned(id));
    send(&mut app, M::Write(id));
    assert!(!running(&app));
}

#[test]
fn a_drawing_edited_meanwhile_is_not_written() {
    use crate::ui::window::change_elevation::ChangeElevationMsg as M;
    let mut app = app();
    let (points, request) = many(&mut app);
    let i = app.active_tab;
    let (id, work) = app.elevation_apply(i, request).unwrap().unwrap();
    add(&mut app, EntityType::Point(Point::at(v(1.0, 1.0, 1.0))));
    let before = everything(&app);
    work();
    send(&mut app, M::Planned(id));
    send(&mut app, M::Write(id));
    assert_eq!(everything(&app), before);
    assert_eq!(levels(&app, points[0]), [1.0]);
    assert!(app.dialogs.change_elevation_dialog.as_ref().unwrap().error.is_some());
}

/// Writing very many COGO points takes a moment however fast they were worked
/// out, so the window says so at once.
#[test]
fn a_long_write_is_announced_at_once() {
    use crate::ui::window::change_elevation::ChangeElevationMsg as M;
    let mut app = app();
    let i = app.active_tab;
    let new: Vec<_> = (0..BACKGROUND_FROM).map(|k| (None, v((k % 90) as f64 + 0.5, (k / 90) as f64 + 0.5, 1.0), None)).collect();
    let points = c3d::create::add_cogo_points(&mut app.tabs[i].scene.session.document, &new, None).unwrap();
    let request = Request { way: Way::Level(8.0), objects: points, copy: None, report_only: false, file: None, crossings: false };
    run(&mut app, "CHANGEELEVATION");
    app.dialogs.change_elevation_dialog = Some(Default::default());
    let (id, work) = app.elevation_apply(i, request).unwrap().unwrap();
    work();
    send(&mut app, M::Planned(id));
    let running = app.dialogs.change_elevation_dialog.as_ref().unwrap().running.as_ref().unwrap();
    assert!(running.shown(running.started));
}
