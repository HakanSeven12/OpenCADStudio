//! SECTIONVOLUMES carried out, at survey coordinates (E 500 000 /
//! N 6 900 000).

use super::*;
use document::classes::aec::civil as c3d;
use document::types::{Vector2, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// A grid of triangles over x 0..100 by y -30..30 (1 m apart across), the
/// level from `y`.
fn grid(z: impl Fn(f64) -> f64) -> (Vec<Vector3>, Vec<[usize; 3]>) {
    let (xs, ys): (Vec<f64>, Vec<f64>) = ((0..=10).map(|k| k as f64 * 10.0).collect(), (0..=60).map(|k| k as f64 - 30.0).collect());
    let points: Vec<Vector3> = ys.iter().flat_map(|y| xs.iter().map(|x| Vector3::new(E + x, N + y, z(*y))).collect::<Vec<_>>()).collect();
    let at = |i: usize, j: usize| j * xs.len() + i;
    let mut triangles = Vec::new();
    for j in 0..ys.len() - 1 {
        for i in 0..xs.len() - 1 {
            triangles.push([at(i, j), at(i + 1, j), at(i + 1, j + 1)]);
            triangles.push([at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    (points, triangles)
}

/// "Ground" flat at 100, "Design" a bank 20 m wide at the foot, 10 m at the
/// top and 4 m high on the road (60 m2), and "Road" 100 m east along y = 0.
fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    let bank = |y: f64| {
        let o = y.abs();
        100.0 + if o <= 5.0 { 4.0 } else if o <= 10.0 { 4.0 * (10.0 - o) / 5.0 } else { 0.0 }
    };
    for (name, z) in [("Ground", &(|_: f64| 100.0) as &dyn Fn(f64) -> f64), ("Design", &bank)] {
        let (points, triangles) = grid(z);
        c3d::add_tin_surface_from_triangles(doc, name, &points, &triangles, &vec![false; triangles.len()], None).unwrap();
    }
    c3d::add_alignment(doc, "Road", &[Vector2::new(E, N), Vector2::new(E + 100.0, N)], None).unwrap();
    app
}

fn on_layer(app: &OpenCADStudio, layer: &str) -> Vec<EntityType> {
    app.tabs[app.active_tab].scene.session.document.entities().filter(|e| e.common().layer == layer).cloned().collect()
}

fn texts(app: &OpenCADStudio) -> Vec<String> {
    on_layer(app, sv::LAYER_TABLE).iter().filter_map(|e| if let EntityType::Text(t) = e { Some(t.value.clone()) } else { None }).collect()
}

const LINE: &str = r#"SECTIONVOLUMES ALIGNMENT "Road" FROM "Ground" TO "Design" INTERVAL 20 LEFT 20 RIGHT 20 DECIMALS 3"#;

#[test]
fn a_typed_line_writes_lines_table_and_csv_as_one_undo_step_and_a_rerun_replaces_it() {
    let mut app = app();
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("volumes.csv");
    let _ = app.run_command_line(&format!(r#"{LINE} AT {},{} HEIGHT 1 CSV "{}""#, E, N - 40.0, csv.display()));
    let lines = on_layer(&app, sv::LAYER_LINES);
    assert_eq!(lines.len(), 6, "0, 20, .. 100");
    // Each line square to the road, 20 m either side.
    let EntityType::Line(first) = &lines[0] else { panic!("a line") };
    assert!((first.start.x - E).abs() < 1e-6 && ((first.start.y - first.end.y).abs() - 40.0).abs() < 1e-6, "{first:?}");
    // 60 m2 over 100 m: 6000 m3 of fill, every row and the total.
    let table = std::fs::read_to_string(&csv).unwrap();
    assert!(table.contains("Chainage") && table.contains("6000.000"), "{table}");
    assert!(std::fs::read_to_string(csv.with_extension("txt")).unwrap().contains("Total cut 0.000 m3, total fill 6000.000 m3"));
    let written = texts(&app);
    assert!(written.iter().any(|t| t == "6000.000") && written.iter().any(|t| t.starts_with("Section volumes: Ground to Design")), "{written:?}");
    // Again with another interval: it takes the place of the first.
    let _ = app.run_command_line(&LINE.replace("INTERVAL 20", "INTERVAL 50"));
    assert_eq!(on_layer(&app, sv::LAYER_LINES).len(), 3);
    assert!(texts(&app).is_empty(), "no table asked for");
    app.undo_active_tab();
    assert_eq!(on_layer(&app, sv::LAYER_LINES).len(), 6);
    app.undo_active_tab();
    assert!(on_layer(&app, sv::LAYER_LINES).is_empty() && texts(&app).is_empty());
}

#[test]
fn a_report_only_writes_nothing_and_a_missing_name_is_said() {
    let mut app = app();
    let _ = app.run_command_line(&format!("{LINE} REPORT ONLY"));
    assert!(on_layer(&app, sv::LAYER_LINES).is_empty());
    let i = app.active_tab;
    assert!(app.section_volumes(i, &parse(&LINE.replace("\"Design\"", "\"Built\"")).unwrap()).unwrap_err().contains("Built"));
    assert!(app.section_volumes(i, &parse(&LINE.replace("\"Road\"", "\"Lane\"")).unwrap()).unwrap_err().contains("Lane"));
    assert!(app.section_volumes(i, &parse(&LINE.replace("INTERVAL 20", "INTERVAL 20 START 150")).unwrap()).is_err(), "off the road");
}

#[test]
fn the_panel_works_out_shows_and_writes_once() {
    use SectionVolumesMsg as M;
    let mut app = app();
    let _ = app.run_command_line("SECTIONVOLUMES");
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::SectionVolumes));
    for m in [M::Base(0, "Ground".into()), M::Design(0, "Design".into()), M::Interval("25".into()), M::Left("20".into()), M::Right("20".into()), M::Decimals("2".into()), M::Curve(true)] {
        let _ = app.update_section_volumes(m);
    }
    // One alignment: chosen already.
    let i = app.active_tab;
    let request = app.dialogs.section_volumes_dialog.as_ref().unwrap().request().unwrap();
    assert_eq!(request.alignment, "Road");
    // Write waits for a table worked out.
    assert!(app.section_volumes_write(i).is_err());
    let (id, work) = app.section_volumes_start(i, &request).unwrap();
    work();
    app.section_volumes_done(id);
    let state = app.dialogs.section_volumes_dialog.as_ref().unwrap();
    assert!(state.current() && state.report.as_ref().unwrap().contains("6000.00"), "{:?}", state.report);
    assert!(on_layer(&app, sv::LAYER_LINES).is_empty(), "nothing written yet");
    let _ = app.update_section_volumes(M::Write);
    assert_eq!(on_layer(&app, sv::LAYER_LINES).len(), 5);
    assert_eq!(app.active_modal, None);
    app.undo_active_tab();
    assert!(on_layer(&app, sv::LAYER_LINES).is_empty());
}

#[test]
fn a_cancelled_job_writes_nothing() {
    let mut app = app();
    let _ = app.run_command_line("SECTIONVOLUMES");
    let i = app.active_tab;
    let request = parse(LINE).unwrap();
    let (id, work) = app.section_volumes_start(i, &request).unwrap();
    app.section_volumes_cancel();
    work();
    app.section_volumes_done(id);
    assert!(app.dialogs.section_volumes_job.is_none());
    assert!(app.dialogs.section_volumes_dialog.as_ref().unwrap().report.is_none());
}

#[test]
fn key_points_are_measured_along_the_curve() {
    use crate::modules::civil::cutfill::alignment::Alignment as _;
    let mut app = app();
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    // North 100 m, then a 45 degree turn right on a 150 m radius. By hand:
    // tangent 150 tan 22.5 = 62.132, arc 150 pi / 4 = 117.810, last
    // straight 169.706 - 62.132 = 107.574.
    let pis = [Vector2::new(E, N), Vector2::new(E, N + 100.0), Vector2::new(E + 120.0, N + 220.0)];
    let h = c3d::add_alignment_with_curves(doc, "Bend", &pis, &[c3d::VertexCurve::Arc(150.0)], None).unwrap();
    let road = RoadLine::of(doc.get_entity(h).unwrap()).unwrap();
    let t = 150.0 * (std::f64::consts::PI / 8.0).tan();
    let arc = 150.0 * std::f64::consts::FRAC_PI_4;
    let expected = [0.0, 100.0 - t, 100.0 - t + arc, 100.0 - t + arc + 120.0 * 2f64.sqrt() - t];
    let found = road.key_chainages();
    assert_eq!(found.len(), 4, "{found:?}");
    for (f, e) in found.iter().zip(expected) {
        assert!((f - e).abs() < 1e-3, "{found:?} against {expected:?}");
    }
    assert!((road.end() - expected[3]).abs() < 1e-3);
}

fn try_out_dir() -> std::path::PathBuf {
    std::env::var_os("OCS_TRY_OUT").map_or_else(|| std::env::temp_dir().join("ocs-cross-sections"), std::path::PathBuf::from)
}

/// A try-out drawing: a made-up road at E 500 000 / N 6 900 000 with a
/// 150 m curve, rolling ground with a pond left out of it, a design strip
/// (a 12 m road at 3 % crossfall with 1 in 3 batters to 14 m) and a sample
/// line group every 25 m. Saved as `made-up road.dwg`, then the run as
/// `made-up road - sections.dwg`, its table as CSV and text, and every
/// section's points (`section points.csv`) for drawing the pictures. Run
/// with `-- --ignored`; `OCS_TRY_OUT` names the folder.
#[test]
#[ignore]
fn make_the_try_out_drawing() {
    use crate::modules::civil::cutfill::alignment::Alignment as _;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    doc.header.insertion_units = 6;
    let pis = [Vector2::new(E, N), Vector2::new(E, N + 100.0), Vector2::new(E + 120.0, N + 220.0)];
    let mc = c3d::add_alignment_with_curves(doc, "MC01", &pis, &[c3d::VertexCurve::Arc(150.0)], None).unwrap();
    let road = RoadLine::of(doc.get_entity(mc).unwrap()).unwrap();
    let (a, b) = (road.start(), road.end());
    // The design: across from -14 to 14, every 2 m along.
    let offsets = [-14.0, -6.0, 0.0, 6.0, 14.0];
    let cl = |ch: f64| 100.6 + 0.008 * ch;
    let level = |ch: f64, o: f64| {
        let road = cl(ch) - 0.03 * o.abs().min(6.0);
        road - (o.abs() - 6.0).max(0.0) / 3.0
    };
    let mut chs: Vec<f64> = (0..).map(|k| k as f64 * 2.0).take_while(|c| *c < b).collect();
    chs.push(b);
    let mut v = Vec::new();
    for c in &chs {
        let p = road.at(*c).unwrap();
        let right = [p.direction[1], -p.direction[0]];
        for o in offsets {
            v.push(Vector3::new(p.east + right[0] * o, p.north + right[1] * o, level(*c, o)));
        }
    }
    let cols = offsets.len();
    let mut t = Vec::new();
    for r in 0..chs.len() - 1 {
        for k in 0..cols - 1 {
            let id = |k: usize, r: usize| r * cols + k;
            t.push([id(k, r), id(k + 1, r), id(k + 1, r + 1)]);
            t.push([id(k, r), id(k + 1, r + 1), id(k, r + 1)]);
        }
    }
    c3d::add_tin_surface_from_triangles(doc, "Design", &v, &t, &vec![false; t.len()], None).unwrap();
    // Rolling ground, with a pond (no data) beside the road.
    let ground = |x: f64, y: f64| 99.5 + 0.004 * y + 1.2 * (x / 23.0).sin() + 0.8 * (y / 31.0).cos();
    let (n, step) = (60usize, 5.0);
    let mut v = Vec::new();
    for r in 0..=n {
        for c in 0..=n {
            let (x, y) = (-60.0 + c as f64 * step, -40.0 + r as f64 * step);
            v.push(Vector3::new(E + x, N + y, ground(x, y)));
        }
    }
    let id = |c: usize, r: usize| r * (n + 1) + c;
    let (mut t, mut hidden) = (Vec::new(), Vec::new());
    for r in 0..n {
        for c in 0..n {
            let (x, y) = (-60.0 + c as f64 * step, -40.0 + r as f64 * step);
            let pond = (-20.0..-5.0).contains(&x) && (40.0..70.0).contains(&y);
            t.push([id(c, r), id(c + 1, r), id(c + 1, r + 1)]);
            t.push([id(c, r), id(c + 1, r + 1), id(c, r + 1)]);
            hidden.extend([pond, pond]);
        }
    }
    c3d::add_tin_surface_from_triangles(doc, "Ground", &v, &t, &hidden, None).unwrap();
    let g = c3d::add_sample_line_group(doc, mc, "SL Collection", None).unwrap();
    let mut s = a;
    let mut k = 1;
    while s <= b + 1e-9 {
        c3d::add_sample_line(doc, g, &format!("SL-{k}"), s, 20.0, 20.0, None).unwrap();
        s += 25.0;
        k += 1;
    }
    let dir = &try_out_dir();
    std::fs::create_dir_all(dir).unwrap();
    let save = |app: &mut OpenCADStudio, name: &str| {
        let saved = app.automation_op(&serde_json::json!({"op":"save", "path": dir.join(name).to_string_lossy()}).to_string());
        assert_eq!(saved["ok"], serde_json::json!(true), "{saved}");
    };
    save(&mut app, "made-up road.dwg");
    let line = format!(r#"SECTIONVOLUMES ALIGNMENT "MC01" FROM "Ground" TO "Design" INTERVAL 20 KEYPOINTS YES LEFT 14 RIGHT 14 CURVE YES DECIMALS 2 AT {},{} HEIGHT 2 CSV "{}""#, E + 60.0, N + 40.0, dir.join("made-up road - volumes.csv").display());
    std::fs::write(dir.join("command.txt"), &line).unwrap();
    let _ = app.run_command_line(&line);
    assert!(!on_layer(&app, sv::LAYER_LINES).is_empty());
    save(&mut app, "made-up road - sections.dwg");
    // Every section's points, for the pictures.
    let request = parse(&line).unwrap();
    let prepared = app.section_volumes_prepare(i, &request).unwrap();
    let results = prepared.work.run(&prepared.line, &AtomicUsize::new(0), &AtomicBool::new(false)).unwrap();
    let mut points = String::from("chainage,surface,piece,offset,level\n");
    for section in &results.sections {
        for l in &section.lines {
            for (p, piece) in l.pieces.iter().enumerate() {
                for q in piece {
                    points.push_str(&format!("{:.3},{},{},{:.3},{:.3}\n", prepared.line.shown(section.chainage), l.name, p, q.offset, q.level));
                }
            }
        }
    }
    std::fs::write(dir.join("section points.csv"), points).unwrap();
    println!("road {a} to {b}, {} sections, key points {:?}", results.sections.len(), road.key_chainages());
}

/// The panel with a worked-out table, drawn without a screen, from the
/// try-out drawing. Saved to `pictures` in `try_out_dir`. Run after
/// `make_the_try_out_drawing`, with `-- --ignored`.
#[test]
#[ignore]
fn pictures_of_the_panel() {
    use SectionVolumesMsg as M;
    let folder = &try_out_dir().join("pictures");
    let _ = std::fs::remove_dir_all(folder);
    std::fs::create_dir_all(folder).unwrap();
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
    let _ = app.run_command_line("SECTIONVOLUMES");
    shoot(&mut app, "1-empty-panel-says-what-is-needed");
    for m in [M::Base(0, "Ground".into()), M::Design(0, "Design".into()), M::Interval("20".into()), M::KeyPoints(true), M::Left("20".into()), M::Right("20".into()), M::Curve(true), M::Decimals("2".into())] {
        let _ = app.update_section_volumes(m);
    }
    let request = app.dialogs.section_volumes_dialog.as_ref().unwrap().request().unwrap();
    let (id, work) = app.section_volumes_start(i, &request).unwrap();
    work();
    app.section_volumes_done(id);
    shoot(&mut app, "2-worked-out-mass-table");
    let _ = app.update_section_volumes(M::UseGroup(true));
    let _ = app.update_section_volumes(M::Group("SL Collection".into()));
    shoot(&mut app, "3-stations-from-a-sample-line-group");
}
