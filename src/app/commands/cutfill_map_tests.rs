//! CUTFILLMAP carried out, at survey coordinates (E 500 000 / N 6 900 000),
//! against hand numbers.
//!
//! "Ground" is 40 m square and flat at 10.0. "Design" is a plane over the
//! same square, 9.6 on the west edge and 10.4 on the east: the difference
//! runs from -0.4 to +0.4 and is nothing on x = 20. The cut is 800 m2 at a
//! mean depth of 0.2, 160 m3, and so is the fill.

use super::*;
use crate::modules::civil::cutfill_map::{cut_and_fill, LAYER_CONTOURS, LAYER_LABELS, LAYER_LEGEND, LAYER_ZERO};
use document::entities::LwPolyline;
use document::types::{Vector2, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

fn square_surface(doc: &mut document::Document, name: &str, z: impl Fn(f64) -> f64) {
    let v: Vec<Vector3> = [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)].iter().map(|&(x, y)| Vector3::new(E + x, N + y, z(x))).collect();
    c3d::add_tin_surface_from_triangles(doc, name, &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
}

fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let doc = &mut app.tabs[app.active_tab].scene.session.document;
    square_surface(doc, "Ground", |_| 10.0);
    square_surface(doc, "Design", |x| 10.0 + 0.02 * (x - 20.0));
    app
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let _ = app.run_command_line(line);
}

fn doc(app: &OpenCADStudio) -> &document::Document {
    &app.tabs[app.active_tab].scene.session.document
}

fn surface(app: &OpenCADStudio, name: &str) -> Option<Handle> {
    crate::app::commands::surfaces::surfaces(doc(app)).into_iter().find(|(n, _)| n == name).map(|s| Handle::new(s.1))
}

fn on_layer<'a>(app: &'a OpenCADStudio, layer: &'a str) -> impl Iterator<Item = &'a EntityType> {
    doc(app).entities().filter(move |e| e.common().layer == layer)
}

/// The texts on `layer` with their places east and north of the corner.
fn texts(app: &OpenCADStudio, layer: &str) -> Vec<(String, f64, f64)> {
    on_layer(app, layer)
        .filter_map(|e| match e {
            EntityType::Text(t) => Some((t.value.clone(), t.insertion_point.x - E, t.insertion_point.y - N)),
            _ => None,
        })
        .collect()
}

/// The legend row by row: the texts of one line, left to right. Name, area
/// and volume are texts of their own, each in its column.
fn legend_rows(app: &OpenCADStudio) -> Vec<String> {
    let mut all = texts(app, LAYER_LEGEND);
    all.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.1.total_cmp(&b.1)));
    all.chunk_by(|a, b| (a.2 - b.2).abs() < 1e-6).map(|row| row.iter().map(|t| t.0.as_str()).collect::<Vec<_>>().join("   ")).collect()
}

#[test]
fn the_map_has_the_volumes_the_zero_line_and_the_labels_by_hand() {
    let mut app = app();
    run(&mut app, r#"CUTFILLMAP FROM "Ground" TO "Design" GRID 10 HEIGHT 1 MARK NONE"#);
    let map = surface(&app, "Design - Ground").expect("the difference surface");
    // The surface engine's own volume of the difference surface.
    let tin = cv::engine_tin(doc(&app), map).unwrap();
    let (cut, fill) = cut_and_fill(&tin);
    assert!((cut - 160.0).abs() < 1e-6 && (fill - 160.0).abs() < 1e-6, "{cut} {fill}");
    // The colours are ranges of the surface's own elevation analysis.
    let ranges = cv::elevation_ranges(doc(&app), map);
    assert!(ranges.len() > 10 && ranges.len() <= 63, "{}", ranges.len());

    // One zero line, along x = 20 for 40 m, at the level of the ground.
    // Drawn wide, and as a named string to set out.
    let width = on_layer(&app, LAYER_ZERO).find_map(|e| if let EntityType::LwPolyline(l) = e { Some(l.constant_width) } else { None });
    assert_eq!(width, Some(0.25));
    let zero: Vec<_> = on_layer(&app, LAYER_ZERO).filter(|e| matches!(e, EntityType::Polyline3D(_))).collect();
    let name = crate::app::commands::string_name::of(&zero[0].common().extended_data).map(str::to_string);
    assert_eq!(name.as_deref(), Some("Design - Ground zero"));
    let [EntityType::Polyline3D(line)] = zero.as_slice() else { panic!("{} zero objects", zero.len()) };
    let length: f64 = line.vertices.windows(2).map(|w| (w[1].position.x - w[0].position.x).hypot(w[1].position.y - w[0].position.y)).sum();
    assert!((length - 40.0).abs() < 1e-6, "{length}");
    for v in &line.vertices {
        assert!((v.position.x - E - 20.0).abs() < 1e-6 && (v.position.z - 10.0).abs() < 1e-6, "{:?}", v.position);
    }

    // 5 by 5 points on the round coordinates, the west column 0.4 cut.
    let labels = texts(&app, LAYER_LABELS);
    assert_eq!(labels.len(), 25, "{labels:?}");
    for (value, x, y) in &labels {
        let (x, y) = (x - 0.3, y - 0.3);
        assert!((x / 10.0 - (x / 10.0).round()).abs() < 1e-6 && (y / 10.0 - (y / 10.0).round()).abs() < 1e-6, "{x} {y}");
        let expected = 0.02 * (x - 20.0);
        let shown: f64 = value.parse().unwrap_or_else(|_| panic!("{value}"));
        assert!((shown - expected).abs() < 5e-4, "{value} at {x}");
    }
    assert!(labels.iter().any(|l| l.0 == "-0.400") && labels.iter().any(|l| l.0 == "+0.200"));
    let legend = legend_rows(&app);
    assert!(legend.iter().any(|l| l == "Cut   800.0 m2   160.00 m3"), "{legend:?}");
    assert!(legend.iter().any(|l| l == "Fill   800.0 m2   160.00 m3"), "{legend:?}");
}

#[test]
fn a_second_run_takes_the_place_of_the_first_and_one_undo_takes_it_back() {
    let mut app = app();
    let empty = doc(&app).entities().count();
    run(&mut app, r#"CUTFILLMAP FROM "Ground" TO "Design" NAME "Map" GRID 10 HEIGHT 1"#);
    let first = doc(&app).entities().count();
    run(&mut app, r#"CUTFILLMAP FROM "Ground" TO "Design" NAME "Map" GRID 20 HEIGHT 1"#);
    assert_eq!(crate::app::commands::surfaces::surfaces(doc(&app)).len(), 3, "one map");
    assert_eq!(texts(&app, LAYER_LABELS).len(), 9);
    app.undo_active_tab();
    assert_eq!(doc(&app).entities().count(), first);
    assert_eq!(texts(&app, LAYER_LABELS).len(), 25);
    app.undo_active_tab();
    assert_eq!(doc(&app).entities().count(), empty);
}

#[test]
fn labels_along_an_alignment_are_left_negative_and_the_table_has_them() {
    let mut app = app();
    let doc_mut = &mut app.tabs[app.active_tab].scene.session.document;
    // Up the north through x = 10: right is east.
    c3d::add_alignment(doc_mut, "Road", &[Vector2::new(E + 10.0, N), Vector2::new(E + 10.0, N + 40.0)], None).unwrap();
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("map.csv");
    run(&mut app, &format!(r#"CUTFILLMAP FROM "Ground" TO "Design" ALIGNMENT "Road" CHAINAGE 20 OFFSETS -5,0,5 HEIGHT 1 UNIT MM CSV "{}""#, csv.display()));
    let labels = texts(&app, LAYER_LABELS);
    assert_eq!(labels.len(), 9, "{labels:?}");
    let table = std::fs::read_to_string(&csv).unwrap();
    let rows: Vec<&str> = table.lines().collect();
    assert_eq!(rows.len(), 10, "{table}");
    assert!(rows[0].contains("Chainage") && rows[0].contains("Difference (mm)"), "{table}");
    // Chainage 0, 5 m left: x = 5, design 9.7, 300 mm of cut.
    assert!(rows[1].contains("-5.000") && rows[1].contains("9.700") && rows[1].contains("-300"), "{table}");
}

#[test]
fn a_tolerance_a_milling_depth_and_contours_move_what_is_drawn() {
    let mut app = app();
    run(&mut app, r#"CUTFILLMAP FROM "Ground" TO "Design" SHIFT 0.2 TOLERANCE 0.05 LIMITS 0.1,0.3 CONTOURS -0.4,0.1 HEIGHT 1"#);
    // Nothing to do where the difference is 0.2: x = 30.
    let zero: Vec<_> = on_layer(&app, LAYER_ZERO).filter(|e| matches!(e, EntityType::Polyline3D(_))).collect();
    let [EntityType::Polyline3D(line)] = zero.as_slice() else { panic!("{} zero objects", zero.len()) };
    assert!(line.vertices.iter().all(|v| (v.position.x - E - 30.0).abs() < 1e-6 && (v.position.z - 10.2).abs() < 1e-6));
    // -0.4 from the new zero is x = 10, +0.1 is x = 35.
    let mut at: Vec<f64> = on_layer(&app, LAYER_CONTOURS)
        .filter_map(|e| match e {
            EntityType::Polyline3D(p) => Some(p.vertices[0].position.x - E),
            _ => None,
        })
        .collect();
    at.sort_by(f64::total_cmp);
    assert_eq!(at.len(), 2);
    assert!((at[0] - 10.0).abs() < 1e-6 && (at[1] - 35.0).abs() < 1e-6, "{at:?}");
}

#[test]
fn a_boundary_limits_the_map() {
    let mut app = app();
    let mut p = LwPolyline::new();
    for (x, y) in [(0.0, 0.0), (20.0, 0.0), (20.0, 40.0), (0.0, 40.0)] {
        p.vertices.push(document::entities::LwVertex::new(Vector2::new(E + x, N + y)));
    }
    p.is_closed = true;
    let i = app.active_tab;
    let boundary = app.tabs[i].scene.add_entity(EntityType::LwPolyline(p));
    run(&mut app, &format!(r#"CUTFILLMAP FROM "Ground" TO "Design" BOUNDARY {:X} HEIGHT 1"#, boundary.value()));
    let map = surface(&app, "Design - Ground").expect("the difference surface");
    let (cut, fill) = cut_and_fill(&cv::engine_tin(doc(&app), map).unwrap());
    assert!((cut - 160.0).abs() < 1e-6 && fill.abs() < 1e-6, "{cut} {fill}");
}

#[test]
fn a_changed_source_is_said_and_bad_requests_change_nothing() {
    let mut app = app();
    let empty = doc(&app).entities().count();
    for line in [
        r#"CUTFILLMAP FROM "Ground" TO "Nothing""#,
        r#"CUTFILLMAP FROM "Ground" TO "Ground""#,
        r#"CUTFILLMAP FROM "Ground" TO "Design" NAME "Design""#,
        r#"CUTFILLMAP FROM "Ground" TO "Design" ALIGNMENT "Road" CHAINAGE 10 OFFSETS 0"#,
        r#"CUTFILLMAP FROM "Ground" TO "Design" GRID 0.001"#,
        r#"CUTFILLMAP FROM "Ground" TO "Design" STEP 0.001 HEIGHT 1"#,
    ] {
        run(&mut app, line);
        assert_eq!(doc(&app).entities().count(), empty, "{line}");
    }
    run(&mut app, r#"CUTFILLMAP FROM "Ground" TO "Design" HEIGHT 1"#);
    assert!(outdated(doc(&app)).is_empty());
    let design = surface(&app, "Design").unwrap();
    let i = app.active_tab;
    app.tabs[i].scene.erase_entities(&[design]);
    assert_eq!(outdated(doc(&app)), ["Design - Ground"]);
}

/// A drawing in millimetres: the panel is typed in the display units, the
/// command gets drawing units and the areas and volumes are in metres.
#[test]
fn the_panel_in_a_millimetre_drawing_is_typed_in_the_display_units() {
    use crate::ui::window::cutfill_map::CutFillMsg as M;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let doc_mut = &mut app.tabs[app.active_tab].scene.session.document;
    doc_mut.header.insertion_units = 4;
    for (name, west) in [("Ground", 10_000.0), ("Design", 9_600.0)] {
        let east = 20_000.0 - west;
        let v: Vec<Vector3> = [(0.0, 0.0, west), (40_000.0, 0.0, east), (40_000.0, 40_000.0, east), (0.0, 40_000.0, west)].iter().map(|&(x, y, z)| Vector3::new(x, y, z)).collect();
        c3d::add_tin_surface_from_triangles(doc_mut, name, &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
    }
    run(&mut app, "CUTFILLMAP");
    for msg in [M::From("Ground".into()), M::To("Design".into()), M::Height("1000".into()), M::Millimetres(true), M::Stepped(true), M::Limits("100, 200".into()), M::Millimetres(false)] {
        let _ = app.update_cutfill_map(msg);
    }
    let state = app.dialogs.cutfill_map_dialog.as_ref().unwrap();
    assert_eq!(state.limits, "0.1, 0.2");
    assert_eq!(state.request().unwrap().cut_limits, [100.0, 200.0]);
    let _ = app.update_cutfill_map(M::Millimetres(true));
    let _ = app.update_cutfill_map(M::Apply);
    let said = app.dialogs.cutfill_map_dialog.as_ref().unwrap().said.clone().unwrap().unwrap();
    assert!(said.contains("cut 160.000 over 800.0") && said.contains("(m3 and m2)"), "{said}");
    let legend = legend_rows(&app);
    assert!(legend.iter().any(|l| l == "Difference in mm"), "{legend:?}");
    assert!(legend.iter().any(|l| l.starts_with("+100 .. +200   ")), "{legend:?}");
    assert!(legend.iter().any(|l| l == "Cut   800.0 m2   160.00 m3"), "{legend:?}");
}

/// Jan's uneven bands, worked out by hand. The difference is 0.02 m a metre
/// from x = 20, on 40 m: below -200 mm is x 0..10 (400 m2, mean 300 mm,
/// 120 m3), -200..-20 is x 10..19 (360 m2, mean 110 mm, 39.6 m3), the
/// tolerance x 19..21 (80 m2, no net) and above +20 x 21..40 (760 m2, mean
/// 210 mm, 159.6 m3).
#[test]
fn uneven_cut_bands_by_hand_through_the_line_and_the_panel() {
    use crate::ui::window::cutfill_map::CutFillMsg as M;
    let rows = |app: &OpenCADStudio| -> Vec<String> {
        // The rows of the bands: they start with a limit, not with a word.
        let mut rows: Vec<String> = legend_rows(app).into_iter().filter(|t| t.starts_with(['<', '>', '-', '+'])).collect();
        rows.sort();
        rows
    };
    let mut expected = vec![
        "< -200   400.0 m2   120.00 m3",
        "-200 .. -20   360.0 m2   39.60 m3",
        "-20 .. +20   80.0 m2   0.00 m3",
        "> +20   760.0 m2   159.60 m3",
    ];
    expected.sort();
    let mut typed = app();
    run(&mut typed, r#"CUTFILLMAP FROM "Ground" TO "Design" TOLERANCE 0.02 CUTLIMITS -0.2 UNIT MM HEIGHT 1"#);
    assert_eq!(rows(&typed), expected);
    let mut panel = app();
    run(&mut panel, "CUTFILLMAP");
    for msg in [M::From("Ground".into()), M::To("Design".into()), M::Height("1".into()), M::Millimetres(true), M::Stepped(true), M::Tolerance("20".into()), M::Limits("-200".into()), M::SameForFill(false), M::Apply] {
        let _ = panel.update_cutfill_map(msg);
    }
    assert_eq!(rows(&panel), expected);
}
