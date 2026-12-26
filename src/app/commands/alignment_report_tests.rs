//! ALIGNMENTREPORT on made-up alignments at survey coordinates (E 500,000,
//! N 6,900,000: no real place), put in a drawing by the design-file import
//! and read back by the report. The answers are worked out by hand, or
//! taken from the report of the same design data before it went into the
//! drawing (a different way in: no drawing, no solved points).

use super::*;
use crate::modules::civil::alignreport::horizontal;
use ocs_survey::alignment_in::{Alignment, Corner, Crest, Profile, StationEquation};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// A metre drawing holding `alignments`, put in by the design-file import.
fn drawing(alignments: &[Alignment]) -> document::Document {
    let mut doc = document::Document::new();
    doc.header.insertion_units = 6;
    doc.layers.add(document::tables::Layer::new("ROADS")).ok();
    let handle = doc.allocate_handle();
    doc.layers.get_mut("ROADS").unwrap().handle = handle;
    let mut errors = Vec::new();
    let made = super::super::alignment_import::add_all(&mut doc, alignments, |_| "ROADS".to_string(), &mut errors);
    assert!(errors.is_empty(), "{errors:?}");
    assert_eq!(made.alignments, alignments.len());
    doc
}

/// The alignment named `name` as the report reads it from `doc`.
fn read_back(doc: &document::Document, name: &str) -> from_drawing::FromDrawing {
    let (_, h) = alignments(doc).into_iter().find(|(n, _)| n == name).expect("the alignment is in the drawing");
    from_drawing::read(doc, doc.get_entity(h).unwrap()).expect("the alignment reads")
}

fn alignment(name: &str, start: f64, vertices: &[[f64; 2]], corners: Vec<Corner>) -> Alignment {
    Alignment {
        name: name.into(),
        start_chainage: start,
        equations: Vec::new(),
        vertices: vertices.iter().map(|p| [E + p[0], N + p[1]]).collect(),
        first_arc: None,
        corners,
        profiles: Vec::new(),
    }
}

/// The notes say only how close the report is to the drawing, and it is
/// within a tenth of a millimetre.
fn only_the_precision(notes: &[String]) {
    assert_eq!(notes.len(), 1, "{notes:?}");
    let within: f64 = notes[0].split_whitespace().find_map(|w| w.parse().ok()).expect("a distance");
    assert!(notes[0].starts_with("Every solved point") && within <= 1e-4, "{notes:?}");
}

fn near(got: f64, want: f64, tolerance: f64) {
    assert!((got - want).abs() <= tolerance, "{got} is not {want} (to {tolerance})");
}

/// The design and the drawing give the same elements, corners and key
/// points, to a millimetre.
fn same_geometry(design: &Alignment, drawn: &from_drawing::FromDrawing) {
    assert!(drawn.largest_difference < from_drawing::SAME_PLACE, "{}", drawn.largest_difference);
    let (a, b) = (horizontal::build(design).unwrap(), horizontal::build(&drawn.alignment).unwrap());
    near(b.length, a.length, 1e-3);
    assert_eq!(a.elements.len(), b.elements.len(), "{:?}\n{:?}", a.elements, b.elements);
    for (x, y) in a.elements.iter().zip(&b.elements) {
        assert_eq!(std::mem::discriminant(&x.kind), std::mem::discriminant(&y.kind));
        near(y.chainage_start, x.chainage_start, 1e-3);
        near(y.chainage_end, x.chainage_end, 1e-3);
        near(y.length, x.length, 1e-3);
        near(y.radius().unwrap_or(0.0), x.radius().unwrap_or(0.0), 1e-3);
    }
    assert_eq!(a.key_points.len(), b.key_points.len());
    for (x, y) in a.key_points.iter().zip(&b.key_points) {
        assert_eq!(x.name, y.name);
        near(y.chainage, x.chainage, 1e-3);
        near(y.easting, x.easting, 1e-3);
        near(y.northing, x.northing, 1e-3);
    }
}

/// East 200 m to an IP, then south 200 m: a curve of radius 100 turning
/// 90 degrees right, from chainage 1000. By hand: tangent lengths 100, the
/// tangent points at E+100 N and E+200 N-100, the arc 157.080 m (TP at
/// chainage 1100.000 and 1257.080), the end at 1357.080.
#[test]
fn a_right_hand_curve_from_a_start_chainage_that_is_not_zero() {
    let design = alignment("Right", 1000.0, &[[0.0, 0.0], [200.0, 0.0], [200.0, -200.0]], vec![Corner::Arc(100.0)]);
    let doc = drawing(std::slice::from_ref(&design));
    let drawn = read_back(&doc, "Right");
    only_the_precision(&drawn.notes);
    let Corner::Arc(radius) = drawn.alignment.corners[0] else { panic!("{:?}", drawn.alignment.corners) };
    near(radius, 100.0, 1e-6);
    near(drawn.alignment.start_chainage, 1000.0, 1e-9);
    same_geometry(&design, &drawn);
    let h = horizontal::build(&drawn.alignment).unwrap();
    let tps: Vec<_> = h.key_points.iter().filter(|k| k.name == "TP").collect();
    assert_eq!(tps.len(), 2);
    near(tps[0].chainage, 1100.0, 1e-6);
    near(tps[0].easting, E + 100.0, 1e-6);
    near(tps[0].northing, N, 1e-6);
    near(tps[1].chainage, 1100.0 + 50.0 * std::f64::consts::PI, 1e-6);
    near(tps[1].easting, E + 200.0, 1e-6);
    near(tps[1].northing, N - 100.0, 1e-6);
    near(h.length, 200.0 + 50.0 * std::f64::consts::PI, 1e-6);
    // Five metres right at the first tangent point: south of the line.
    let p = h.point_at(1100.0, 5.0).unwrap();
    near(p.easting, E + 100.0, 1e-6);
    near(p.northing, N - 5.0, 1e-6);
}

/// The same corner turning left (north), with spirals of 30 m in and
/// 40 m out round a radius of 150: the report of the drawing is the
/// report of the design, and the spiral lengths and A come back.
#[test]
fn spirals_in_and_out_on_a_left_hand_curve() {
    let corner = Corner::Spiral { spiral_in: 30.0, radius: 150.0, spiral_out: 40.0 };
    let design = alignment("Left", 0.0, &[[0.0, 0.0], [300.0, 0.0], [300.0 + 300.0 * 0.6, 300.0 * 0.8]], vec![corner]);
    let doc = drawing(std::slice::from_ref(&design));
    let drawn = read_back(&doc, "Left");
    let Corner::Spiral { spiral_in, radius, spiral_out } = drawn.alignment.corners[0] else { panic!("{:?}", drawn.alignment.corners) };
    near(spiral_in, 30.0, 1e-3);
    near(radius, 150.0, 1e-6);
    near(spiral_out, 40.0, 1e-3);
    same_geometry(&design, &drawn);
    let h = horizontal::build(&drawn.alignment).unwrap();
    let names: Vec<&str> = h.key_points.iter().map(|k| k.name.as_str()).collect();
    for name in ["TS", "SC", "CS", "ST"] {
        assert!(names.contains(&name), "{names:?}");
    }
    // A = sqrt(R L): 67.082 in, 77.460 out.
    let spirals: Vec<f64> = h.elements.iter().filter_map(|e| match &e.kind { horizontal::ElementKind::Spiral(s) => Some(s.parameter_a), _ => None }).collect();
    assert_eq!(spirals.len(), 2);
    near(spirals[0], (150.0f64 * 30.0).sqrt(), 1e-3);
    near(spirals[1], (150.0f64 * 40.0).sqrt(), 1e-3);
}

/// Two curves turning left one after the other (a compound curve): from
/// (100, 0) heading east, radius 200 through 30 degrees, then radius 400
/// through 20 degrees, then straight on, each arc through its own middle.
/// By hand: the first arc ends at (200, 26.795), the second at (306.418,
/// 116.090); the arcs are 104.720 and 139.626 long.
#[test]
fn a_compound_curve_reads_back() {
    let deg = std::f64::consts::PI / 180.0;
    // A point on a left-hand arc of radius r round `centre` where the
    // heading (from east, anticlockwise) is h.
    let on = |centre: [f64; 2], r: f64, h: f64| [centre[0] + r * h.sin(), centre[1] - r * h.cos()];
    let (c1, c2) = ([100.0, 200.0], [0.0, 200.0 - 200.0 * (30.0 * deg).cos() + 400.0 * (30.0 * deg).cos()]);
    let b = on(c1, 200.0, 30.0 * deg);
    let c = on(c2, 400.0, 50.0 * deg);
    near(b[0], 200.0, 1e-9);
    near(b[1], 26.795, 1e-3);
    near(on(c2, 400.0, 30.0 * deg)[0], b[0], 1e-9);
    near(c[0], 306.418, 1e-3);
    near(c[1], 116.090, 1e-3);
    let end = [c[0] + 150.0 * (50.0 * deg).cos(), c[1] + 150.0 * (50.0 * deg).sin()];
    let mut design = alignment("Compound", 500.0, &[[0.0, 0.0], [100.0, 0.0], b, c, end], vec![Corner::Sharp, Corner::Sharp, Corner::Sharp]);
    let mid = |centre: [f64; 2], r: f64, h: f64| {
        let p = on(centre, r, h);
        [E + p[0], N + p[1]]
    };
    design.corners = vec![Corner::ArcToNext { mid: mid(c1, 200.0, 15.0 * deg) }, Corner::ArcToNext { mid: mid(c2, 400.0, 40.0 * deg) }, Corner::Sharp];
    let doc = drawing(std::slice::from_ref(&design));
    let drawn = read_back(&doc, "Compound");
    same_geometry(&design, &drawn);
    let h = horizontal::build(&drawn.alignment).unwrap();
    let arcs: Vec<(f64, f64)> = h.elements.iter().filter_map(|e| e.radius().map(|r| (r, e.length))).collect();
    assert_eq!(arcs.len(), 2, "{arcs:?}");
    // The drawing solves a curve through a middle point to within a few
    // tenths of a millimetre in its radius, so the report is held to 1 mm.
    near(arcs[0].0, 200.0, 1e-3);
    near(arcs[0].1, 200.0 * 30.0 * deg, 1e-3);
    near(arcs[1].0, 400.0, 1e-3);
    near(arcs[1].1, 400.0 * 20.0 * deg, 1e-3);
    near(h.length, 100.0 + 200.0 * 30.0 * deg + 400.0 * 20.0 * deg + 150.0, 1e-3);
}

/// A profile with a crest: PVIs at 1000 (100.000), 1200 (105.000) and
/// 1357.080 (97.146: -5 %), a parabola of 100 m at 1200. By hand: the
/// curve from 1150 to 1250, the level at 1200 105 - 7.5 x 100 / 800 =
/// 104.0625, the high point at 1150 + 2.5 x 100 / 7.5 = 1183.333 at
/// 103.750 + 0.025 x 33.333 - 0.075 / 200 x 33.333^2 = 104.1667.
fn with_profile() -> Alignment {
    let mut design = alignment("Right", 1000.0, &[[0.0, 0.0], [200.0, 0.0], [200.0, -200.0]], vec![Corner::Arc(100.0)]);
    let end = 1000.0 + 300.0 + 50.0 * std::f64::consts::PI;
    design.profiles = vec![Profile { name: "Design".into(), pvis: vec![[1000.0, 100.0], [1200.0, 105.0], [end, 105.0 - 0.05 * (end - 1200.0)]], curves: vec![Crest::Length(100.0)] }];
    design
}

#[test]
fn the_vertical_geometry_of_the_layout_profile() {
    let doc = drawing(&[with_profile()]);
    let r = parse("ALIGNMENTREPORT ALIGNMENT \"Right\" PROFILE \"Design\" DECIMALS 4 SECONDS 1 INTERVAL 50 RIGHT \"5@2\"").unwrap();
    let made = work_out(&doc, &r).unwrap();
    only_the_precision(&made.notes);
    assert!(made.geometry_text.contains("1183.3333"), "{}", made.geometry_text);
    assert!(made.geometry_text.contains("104.1667"), "{}", made.geometry_text);
    let table = made.table.unwrap();
    let at = |ch: f64| table.stations.iter().find(|s| (s.chainage - ch).abs() < 1e-6).unwrap_or_else(|| panic!("no station {ch}"));
    near(at(1200.0).points[0].level.unwrap(), 104.0625, 1e-9);
    // 5 m right at a 2 % fall: 0.100 lower.
    near(at(1200.0).points[1].level.unwrap(), 104.0625 - 0.1, 1e-9);
    // The curve's ends are stations of their own.
    assert!(at(1150.0).key_points.iter().any(|k| k == "PVC"));
    assert!(at(1250.0).key_points.iter().any(|k| k == "PVT"));
    // Without a profile: no levels, and no vertical geometry.
    let r = parse("ALIGNMENTREPORT ALIGNMENT \"Right\" DECIMALS 4 SECONDS 1 INTERVAL 50").unwrap();
    let made = work_out(&doc, &r).unwrap();
    assert!(made.table.unwrap().stations.iter().all(|s| s.points.iter().all(|p| p.level.is_none())));
    assert!(!made.geometry_text.contains("PROFILE"));
    // A profile the alignment does not have is refused with the names it has.
    let wrong = work_out(&doc, &parse("ALIGNMENTREPORT ALIGNMENT \"Right\" PROFILE \"Other\" DECIMALS 3 SECONDS 0").unwrap()).unwrap_err();
    assert!(wrong.contains("Design"), "{wrong}");
}

/// A chainage equation at 150 m along (chainage 1150) to 2000: the
/// stations after it read from 2000, and the profile's levels still come
/// from the place on the ground.
#[test]
fn a_chainage_equation_is_respected() {
    let mut design = with_profile();
    design.equations = vec![StationEquation { along: 150.0, ahead: 2000.0, increasing: true }];
    let doc = drawing(std::slice::from_ref(&design));
    let drawn = read_back(&doc, "Right");
    near(drawn.alignment.start_chainage, 1000.0, 1e-6);
    assert_eq!(drawn.alignment.equations.len(), 1, "{:?}", drawn.alignment.equations);
    near(drawn.alignment.equations[0].along, 150.0, 1e-6);
    near(drawn.alignment.equations[0].ahead, 2000.0, 1e-6);
    let r = parse("ALIGNMENTREPORT ALIGNMENT \"Right\" PROFILE \"Design\" DECIMALS 3 SECONDS 0 INTERVAL 50").unwrap();
    let made = work_out(&doc, &r).unwrap();
    let table = made.table.unwrap();
    // 200 m along: chainage 2050; the level is the profile's at 1200 m on
    // its own count (1000 + 200), the middle of the crest: 104.0625.
    let s = table.stations.iter().find(|s| (s.along - 200.0).abs() < 1e-6).unwrap();
    near(s.chainage, 2050.0, 1e-6);
    near(s.points[0].level.unwrap(), 104.0625, 1e-6);
    // The tangent point at 100 m along still reads 1100.
    let tp = table.stations.iter().find(|s| s.key_points.iter().any(|k| k == "TP")).unwrap();
    near(tp.chainage, 1100.0, 1e-6);
    assert!(made.geometry_text.contains("2000"), "the equation is in the report");
}

/// Where the profile stops short of the alignment, the level is left
/// blank in the table and in the files, never 0.
#[test]
fn a_missing_level_is_left_blank() {
    let mut design = with_profile();
    design.profiles[0].pvis = vec![[1100.0, 100.0], [1200.0, 105.0], [1300.0, 100.0]];
    let doc = drawing(std::slice::from_ref(&design));
    let r = parse("ALIGNMENTREPORT ALIGNMENT \"Right\" PROFILE \"Design\" DECIMALS 3 SECONDS 0 INTERVAL 50").unwrap();
    let made = work_out(&doc, &r).unwrap();
    let first = &made.table.as_ref().unwrap().stations[0];
    assert_eq!(first.points[0].level, None);
    let csv = csv_file(&made);
    let row = csv.lines().find(|l| l.starts_with("1000.000,0.000,")).expect("the first station");
    assert_eq!(row.split(',').nth(6), Some(""), "{row}");
    // A point added at a station without a level has no elevation.
    let pts = points(made.table.as_ref().unwrap(), 3);
    assert_eq!(pts[0].2, None);
    assert!(pts[0].1.starts_with("CH 1000.000 OS 0.000 BOA"), "{}", pts[0].1);
}

/// The panel opens on the drawing's alignments; Report shows the report,
/// saves the files, and adds the points as one undo step.
#[test]
fn the_panel_reports_saves_and_adds_points_in_one_step() {
    use crate::ui::window::alignment_report::AlignmentReportMsg as M;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    {
        let doc = &mut app.tabs[i].scene.session.document;
        doc.header.insertion_units = 6;
        doc.layers.add(document::tables::Layer::new("ROADS")).ok();
        let handle = doc.allocate_handle();
        doc.layers.get_mut("ROADS").unwrap().handle = handle;
        let mut errors = Vec::new();
        super::super::alignment_import::add_all(doc, &[with_profile()], |_| "ROADS".to_string(), &mut errors);
        assert!(errors.is_empty());
    }
    app.open_alignment_report(i);
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::AlignmentReport));
    let folder = std::env::temp_dir().join("ocs-alignment-report-test");
    std::fs::create_dir_all(&folder).unwrap();
    let (txt, csv) = (folder.join("r.txt"), folder.join("r.csv"));
    let before = app.tabs[i].scene.session.document.entities().count();
    for m in [
        M::Alignment("Right".into()),
        M::Profile("Design".into()),
        M::Decimals("3".into()),
        M::Seconds("1".into()),
        M::Interval("100".into()),
        M::Left("3.5".into()),
        M::TextFile(txt.to_string_lossy().into()),
        M::CsvFile(csv.to_string_lossy().into()),
        M::Points(true),
        M::Report,
    ] {
        let _ = app.update(Message::AlignmentReport(m));
    }
    let shown = app.dialogs.alignment_report_dialog.as_ref().unwrap().shown.clone().unwrap().expect("a report");
    assert!(shown.geometry.contains("TP"));
    assert!(shown.setout.as_ref().unwrap().contains("1100.000"));
    assert!(std::fs::read_to_string(&txt).unwrap().contains("TP"));
    assert!(std::fs::read_to_string(&csv).unwrap().contains("# set out"));
    let added = app.tabs[i].scene.session.document.entities().count() - before;
    // Stations: 1000, 1100 (TP and interval), 1150 PVC, 1183.333 HIGH, 1200,
    // 1250 PVT, 1257.080 TP, 1178.540 APEX, 1300, 1357.080 EOA; two points each.
    assert!(added >= 16 && added % 2 == 0, "{added}");
    let _ = app.update(Message::CloseModal);
    let _ = app.update(Message::History(crate::ui::messages::HistoryMsg::Undo));
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), before, "one undo takes all the points away");
}

/// The folder of the try-out copy and its pictures: `OCS_TRY_OUT`, or a
/// folder in the temporary folder.
fn try_out_dir() -> std::path::PathBuf {
    std::env::var_os("OCS_TRY_OUT").map_or_else(|| std::env::temp_dir().join("ocs-alignment-report"), std::path::PathBuf::from)
}

/// A made-up road at E 500,000 / N 6,900,000 (no real place), from
/// chainage 2500: a spiral, arc, spiral turning left (spirals of 40 m round
/// a radius of 250), then an arc of 300 turning right; a chainage equation
/// 300 m along (to 3000), and the layout profile "Design FSL" with a
/// parabolic crest and a circular sag.
fn made_up_road() -> Alignment {
    let mut road = alignment("MC10", 2500.0, &[[0.0, 0.0], [400.0, 50.0], [700.0, 350.0], [1100.0, 300.0]], vec![Corner::Spiral { spiral_in: 40.0, radius: 250.0, spiral_out: 40.0 }, Corner::Arc(300.0)]);
    road.equations = vec![StationEquation { along: 300.0, ahead: 3000.0, increasing: true }];
    let length = horizontal::build(&road).unwrap().length;
    road.profiles = vec![Profile {
        name: "Design FSL".into(),
        pvis: vec![[2500.0, 30.0], [2800.0, 33.0], [3150.0, 29.5], [2500.0 + length, 31.0]],
        curves: vec![Crest::Length(120.0), Crest::Circular(3000.0)],
    }];
    road
}

/// The try-out drawing `made-up road.dwg` in `try_out_dir`. Run with
/// `-- --ignored`.
#[test]
#[ignore]
fn make_the_try_out_drawing() {
    let folder = try_out_dir();
    std::fs::create_dir_all(&folder).unwrap();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    {
        let doc = &mut app.tabs[i].scene.session.document;
        doc.header.insertion_units = 6;
        doc.layers.add(document::tables::Layer::new("ROADS")).ok();
        let handle = doc.allocate_handle();
        doc.layers.get_mut("ROADS").unwrap().handle = handle;
        let mut errors = Vec::new();
        super::super::alignment_import::add_all(doc, &[made_up_road()], |_| "ROADS".to_string(), &mut errors);
        assert!(errors.is_empty(), "{errors:?}");
    }
    let path = folder.join("made-up road.dwg");
    let saved = app.automation_op(&serde_json::json!({"op":"save", "path": path.to_string_lossy()}).to_string());
    assert_eq!(saved["ok"], serde_json::json!(true), "{saved}");
    // The same road with the report saved as text and CSV and the set-out
    // points in the drawing, saved as a second drawing.
    let (txt, csv) = (folder.join("made-up road report.txt"), folder.join("made-up road report.csv"));
    let line = format!(
        r#"ALIGNMENTREPORT ALIGNMENT "MC10" PROFILE "Design FSL" DECIMALS 3 SECONDS 1 INTERVAL 20 LEFT "3.5@3 7@3" RIGHT "3.5@3" TEXT "{}" CSV "{}" POINTS YES"#,
        txt.to_string_lossy().replace('\\', "/"),
        csv.to_string_lossy().replace('\\', "/")
    );
    let request = crate::modules::civil::alignment_report::parse(&line).unwrap();
    let (said, _) = app.alignment_report(i, &request).unwrap();
    println!("{}", said.join("\n"));
    let with_points = folder.join("made-up road with set-out points.dwg");
    let saved = app.automation_op(&serde_json::json!({"op":"save", "path": with_points.to_string_lossy()}).to_string());
    assert_eq!(saved["ok"], serde_json::json!(true), "{saved}");
}

/// Pictures of the panel on the try-out drawing: the geometry report and
/// the set-out table. Saved to `pictures` in `try_out_dir`. Run with
/// `-- --ignored` after `make_the_try_out_drawing`.
#[test]
#[ignore]
fn pictures_of_the_panel() {
    use crate::ui::window::alignment_report::{AlignmentReportMsg as M, Page};
    let folder = &try_out_dir().join("pictures");
    let _ = std::fs::remove_dir_all(folder);
    let mut app = OpenCADStudio::new_for_test();
    let opened = app.automation_op(&serde_json::json!({"op":"open", "path": try_out_dir().join("made-up road.dwg").to_string_lossy()}).to_string());
    assert_eq!(opened["ok"], serde_json::json!(true), "{opened}");
    let i = app.active_tab;
    let shoot = |app: &mut OpenCADStudio, name: &str| {
        let _one = crate::headless_ui_lock();
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), iced::Size::new(1600.0, 1000.0), app.view_main());
        let snapshot = ui.snapshot(&iced::Theme::Dark).expect("a snapshot");
        assert!(snapshot.matches_image(folder.join(name)).expect("written"));
    };
    app.open_alignment_report(i);
    shoot(&mut app, "1-empty-panel-says-what-is-needed");
    for m in [M::Alignment("MC10".into()), M::Profile("Design FSL".into()), M::Decimals("3".into()), M::Seconds("1".into()), M::Interval("20".into()), M::Left("3.5@3 7@3".into()), M::Right("3.5@3".into()), M::Report] {
        let _ = app.update(Message::AlignmentReport(m));
    }
    shoot(&mut app, "2-geometry-report");
    let _ = app.update(Message::AlignmentReport(M::Page(Page::Setout)));
    shoot(&mut app, "3-set-out-table");
}

/// The made-up road's report written with numbers checked here by hand:
/// its start, the equation and the radii.
#[test]
fn the_made_up_road_reads_back_as_designed() {
    let road = made_up_road();
    let doc = drawing(std::slice::from_ref(&road));
    let drawn = read_back(&doc, "MC10");
    same_geometry(&road, &drawn);
    let r = parse("ALIGNMENTREPORT ALIGNMENT \"MC10\" PROFILE \"Design FSL\" DECIMALS 3 SECONDS 1 INTERVAL 20 LEFT \"3.5@3\" RIGHT \"3.5@3\"").unwrap();
    let made = work_out(&doc, &r).unwrap();
    only_the_precision(&made.notes);
    let table = made.table.unwrap();
    near(table.stations[0].chainage, 2500.0, 1e-9);
    near(table.stations[0].points[0].easting, E, 1e-6);
    near(table.stations[0].points[0].level.unwrap(), 30.0, 1e-9);
    // Past the equation the chainage reads from 3000 (300 m along).
    let s = table.stations.iter().find(|s| (s.along - 320.0).abs() < 1e-6).unwrap();
    near(s.chainage, 3020.0, 1e-6);
}

/// Curb returns drawn with each of the seven transition shapes, turning
/// left and right, with a shorter transition in than out: each reads back
/// as its own shape, with its lengths and radius, and the report's
/// geometry is within a tenth of a millimetre of every solved point.
#[test]
fn every_transition_shape_drawn_reads_back_as_itself() {
    use crate::modules::civil::alignreport::transition::Shape;
    use document::classes::aec::civil::{add_alignment, add_curb_return_with, CurbReturnCurve, SpiralShape};
    let v = |x: f64, y: f64| document::types::Vector2::new(E + x, N + y);
    let shapes = [
        (SpiralShape::Clothoid, Shape::Clothoid),
        (SpiralShape::SineHalfWave, Shape::SineHalfWave),
        (SpiralShape::JapaneseCubic, Shape::JapaneseCubic),
        (SpiralShape::Bloss, Shape::Bloss),
        (SpiralShape::CubicParabola, Shape::CubicParabola),
        (SpiralShape::Sinusoidal, Shape::Sinusoidal),
        (SpiralShape::Biquadratic, Shape::Biquadratic),
    ];
    let mut worst = 0.0f64;
    for (drawn_shape, shape) in shapes {
        for left in [true, false] {
            let mut doc = document::Document::new();
            doc.header.insertion_units = 6;
            let a = add_alignment(&mut doc, "AL1", &[v(0.0, 0.0), v(400.0, 0.0)], None).unwrap();
            let b = if left {
                add_alignment(&mut doc, "AL2", &[v(200.0, -200.0), v(200.0, 200.0)], None).unwrap()
            } else {
                add_alignment(&mut doc, "AL2", &[v(200.0, 200.0), v(200.0, -200.0)], None).unwrap()
            };
            let curve = CurbReturnCurve::SpiralCurveSpiral { spiral_in: 20.0, radius: 60.0, spiral_out: 30.0, shape: drawn_shape };
            let offset = if left { -10.0 } else { 10.0 };
            let h = add_curb_return_with(&mut doc, "CR", a, offset, b, offset, true, curve, (5.0, 5.0), None).unwrap_or_else(|e| panic!("{shape:?} left {left}: {e:?}"));
            let read = from_drawing::read(&doc, doc.get_entity(h).unwrap()).unwrap_or_else(|e| panic!("{shape:?} left {left}: {e}"));
            // The drawing stores the arc a little off the 60 m asked for
            // (its writer places the transitions first): the report is held
            // to the drawing's own radius.
            let parts = crate::modules::civil::point_alignment::alignment_parts(doc.get_entity(h).unwrap()).unwrap();
            let drawn_radius = parts.pieces.iter().find(|p| p.0 == document::classes::aec::civil::AlignmentPiece::Curve).map(|p| 1.0 / p.1.abs()).unwrap();
            near(drawn_radius, 60.0, 1e-3);
            // The library draws three of the shapes as 1 m chords: the
            // report says how far their corners stand off the true curve,
            // and the straight after such a transition starts at the last
            // corner, which the joins show.
            let chorded = matches!(shape, Shape::Bloss | Shape::Sinusoidal | Shape::Biquadratic);
            let chords_off = if chorded {
                assert_eq!(read.notes.len(), 2, "{shape:?}: {:?}", read.notes);
                let note = read.notes.iter().find(|n| n.contains("chords")).expect("the chords are named");
                let off: f64 = note.split_whitespace().filter_map(|w| w.parse().ok()).nth(1).expect("how far");
                assert!(off > 1e-4 && off < 1e-3, "{note}");
                only_the_precision(&read.notes.iter().filter(|n| !n.contains("chords")).cloned().collect::<Vec<_>>());
                off
            } else {
                only_the_precision(&read.notes);
                0.0
            };
            worst = worst.max(read.largest_difference);
            let transitions: Vec<_> = read
                .horizontal
                .elements
                .iter()
                .filter_map(|e| match e.kind {
                    horizontal::ElementKind::Spiral(s) => Some(s.transition),
                    _ => None,
                })
                .collect();
            assert_eq!(transitions.len(), 2, "{shape:?} left {left}: {:?}", read.horizontal.elements);
            let turn = if left { 1.0 } else { -1.0 };
            for (t, length, inward) in [(transitions[0], 20.0, true), (transitions[1], 30.0, false)] {
                assert_eq!(t.shape, shape, "left {left}");
                near(t.length, length, 1e-4);
                let curved = if inward { t.k_end } else { t.k_start };
                assert_eq!(curved.signum(), turn, "{shape:?} left {left}");
                near(1.0 / curved.abs(), drawn_radius, 1e-6);
                let (start, end) = t.end_radii();
                assert!((if inward { start } else { end }).is_none(), "{shape:?}: one end straight");
            }
            let arc = read.horizontal.elements.iter().find_map(|e| match e.kind {
                horizontal::ElementKind::Arc(_) => e.radius(),
                _ => None,
            });
            near(arc.expect("the arc between"), drawn_radius, 1e-6);
            let gap = read.horizontal.joins.iter().map(|j| j.position).fold(0.0, f64::max);
            assert!(gap < 1e-4 + chords_off, "{shape:?} left {left}: joins {gap}");
        }
    }
    eprintln!("every shape drawn: worst {worst:.2e} m from the solved points");
}
