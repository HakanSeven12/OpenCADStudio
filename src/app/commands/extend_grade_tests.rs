//! EXTENDGRADE run as one line on a made-up road at survey coordinates,
//! with the answers worked out by hand.

use super::*;
use document::types::{Vector2, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_900_000.0;

/// A new metre drawing with:
///
/// - an alignment "MC01" north along E 500,000 from N to N + 100
///   (chainage = northing - N);
/// - a centreline 3D polyline "CL" on it at level 100.000;
/// - the subgrade edge "SG EDGE", a 3D polyline 8 m right of it at
///   99.760 (-3 %);
/// - the back of kerb, a polyline 8.5 m right, at level 0 (plan only);
/// - a barrier "BARRIER", a 3D polyline 12 m right from chainage 20 to
///   60 at level 99.000;
/// - an L-shaped kerb "KB", a 3D polyline north 30 m then east 30 m, from
///   (40, 0) at level 50.000;
/// - a flat ground "Ground" at 98.000 from E - 50 to E + 100, N - 50 to
///   N + 150.
fn app() -> (OpenCADStudio, usize, [String; 3]) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    doc.header.insertion_units = 6;
    doc.header.linear_unit_precision = 3;
    c3d::add_alignment(doc, "MC01", &[Vector2::new(E, N), Vector2::new(E, N + 100.0)], None).unwrap();
    let three = |doc: &mut document::Document, name: &str, pts: &[(f64, f64, f64)]| {
        let mut p = document::entities::Polyline3D::from_points(pts.iter().map(|&(x, y, z)| Vector3::new(E + x, N + y, z)).collect());
        let mut record = ExtendedDataRecord::new("StringName");
        record.add_value(XDataValue::String(name.into()));
        p.common.extended_data.add_record(record);
        doc.add_entity(EntityType::Polyline3D(Box::new(p))).unwrap()
    };
    let mut app_id = document::tables::AppId::new("StringName");
    app_id.handle = doc.allocate_handle();
    let _ = doc.app_ids.add(app_id);
    three(doc, "CL", &[(0.0, 0.0, 100.0), (0.0, 100.0, 100.0)]);
    let edge = three(doc, "SG EDGE", &[(8.0, 0.0, 99.76), (8.0, 100.0, 99.76)]);
    three(doc, "BARRIER", &[(12.0, 20.0, 99.0), (12.0, 60.0, 99.0)]);
    let kb = three(doc, "KB", &[(40.0, 0.0, 50.0), (40.0, 30.0, 50.0), (70.0, 30.0, 50.0)]);
    let mut back = document::entities::LwPolyline::new();
    back.vertices = vec![document::entities::LwVertex::new(Vector2::new(E + 8.5, N)), document::entities::LwVertex::new(Vector2::new(E + 8.5, N + 100.0))];
    let back = doc.add_entity(EntityType::LwPolyline(back)).unwrap();
    let corners = [Vector3::new(E - 50.0, N - 50.0, 98.0), Vector3::new(E + 100.0, N - 50.0, 98.0), Vector3::new(E + 100.0, N + 150.0, 98.0), Vector3::new(E - 50.0, N + 150.0, 98.0)];
    c3d::add_tin_surface_from_triangles(doc, "Ground", &corners, &[[0, 1, 2], [0, 2, 3]], &[false, false], None).unwrap();
    app.tabs[i].dirty = false;
    (app, i, [format!("{:X}", edge.value()), format!("{:X}", kb.value()), format!("{:X}", back.value())])
}

fn log(app: &OpenCADStudio) -> String {
    app.command_line.history.iter().map(|e| format!("{}\n", e.text)).collect()
}

/// The 3D polylines EXTENDGRADE drew, by string name.
fn drawn(app: &OpenCADStudio, i: usize) -> Vec<(String, Vec<[f64; 3]>, bool)> {
    let doc = &app.tabs[i].scene.session.document;
    doc.entities()
        .filter_map(|e| {
            let EntityType::Polyline3D(p) = e else { return None };
            let (kind, _) = tag(e)?;
            (kind == LINE || kind == BATTER).then(|| {
                let name = super::super::string_name::of(&p.common.extended_data).unwrap_or_default().to_string();
                (name, p.vertices.iter().map(|v| [v.position.x, v.position.y, v.position.z]).collect(), p.is_closed())
            })
        })
        .collect()
}

#[test]
fn along_an_alignment_at_a_typed_grade() {
    let (mut app, i, _) = app();
    let undo = app.tabs[i].history.undo_stack.len();
    let _ = app.dispatch_command(r#"EXTENDGRADE START "SG EDGE" ALIGNMENT MC01 GRADE -3 DISTANCE 2 SPACING 20 NAME "SG EXT""#);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let lines = drawn(&app, i);
    assert_eq!(lines.len(), 1, "{lines:?}");
    let (name, pts, _) = &lines[0];
    assert_eq!(name, "SG EXT");
    assert_eq!(pts.len(), 6);
    for (k, p) in pts.iter().enumerate() {
        assert!((p[0] - (E + 10.0)).abs() < 1e-6 && (p[1] - (N + 20.0 * k as f64)).abs() < 1e-6, "{p:?}");
        assert!((p[2] - 99.70).abs() < 1e-9, "{p:?}");
    }
    app.finish_pending_history(i);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo + 1, "one undo step");
    let text = log(&app);
    assert!(text.contains("\"SG EXT\" (right): 6 point(s) in 1 piece(s), chainage 0.000 - 100.000; 0 gap(s)."), "{text}");
    // The drawing remembers the line.
    let r = remembered(&app.tabs[i].scene.session.document).unwrap();
    assert_eq!((r.grade, r.distance, r.spacing), (Some(-3.0), Some(2.0), Some(20.0)));

    // Again with the same name: the old one is replaced.
    let _ = app.dispatch_command(r#"EXTENDGRADE START "SG EDGE" ALIGNMENT MC01 GRADE -3 DISTANCE 3 NAME "SG EXT""#);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let lines = drawn(&app, i);
    assert_eq!(lines.len(), 1);
    assert!((lines[0].1[0][0] - (E + 11.0)).abs() < 1e-6);
    assert!(log(&app).contains("Replaced the earlier result (1 object(s))."));
}

#[test]
fn past_the_back_of_kerb_at_the_grade_of_the_road() {
    let (mut app, i, [_, _, back]) = app();
    // The grade from the centreline to the edge is -3 %; the back of kerb
    // (plan only) is at 8.5, and 0.3 past it is 8.8: 99.76 - 0.03 * 0.8.
    let line = format!(r##"EXTENDGRADE START "SG EDGE" ALIGNMENT MC01 GRADEFROM CL GRADETO "SG EDGE" TARGET "#{back}" PAST 0.3 SPACING 50 NAME SG"##);
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let lines = drawn(&app, i);
    assert_eq!(lines.len(), 1);
    for p in &lines[0].1 {
        assert!((p[0] - (E + 8.8)).abs() < 1e-6, "{p:?}");
        assert!((p[2] - 99.736).abs() < 1e-9, "{p:?}");
    }
}

#[test]
fn without_an_alignment_the_start_string_is_the_baseline() {
    let (mut app, i, [_, kb, _]) = app();
    // North then east: the right is the inside of the corner (cut back to
    // (42, 28)), the left the outside (joined at (38, 32)).
    let line = format!(r##"EXTENDGRADE START "#{kb}" GRADE -2 DISTANCE 2 SIDE BOTH SPACING 10 NAME KBX"##);
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let lines = drawn(&app, i);
    let left = lines.iter().find(|l| l.0 == "KBX L").unwrap();
    let right = lines.iter().find(|l| l.0 == "KBX R").unwrap();
    let has = |pts: &[[f64; 3]], x: f64, y: f64| pts.iter().any(|p| (p[0] - (E + x)).abs() < 1e-6 && (p[1] - (N + y)).abs() < 1e-6);
    assert!(has(&left.1, 38.0, 32.0), "{:?}", left.1);
    assert!(has(&right.1, 42.0, 28.0), "{:?}", right.1);
    assert!(right.1.iter().all(|p| p[1] <= N + 28.0 + 1e-6), "{:?}", right.1);
    for p in left.1.iter().chain(&right.1) {
        assert!((p[2] - 49.96).abs() < 1e-9, "{p:?}");
    }
    assert!(log(&app).contains("(no alignment)"), "{}", log(&app));
    // REVERSE swaps the sides.
    let line = format!(r##"EXTENDGRADE START "#{kb}" REVERSE YES GRADE -2 DISTANCE 2 SIDE RIGHT SPACING 10 NAME KBY"##);
    let _ = app.dispatch_command(&line);
    let lines = drawn(&app, i);
    let turned = lines.iter().find(|l| l.0 == "KBY").unwrap();
    assert!(has(&turned.1, 38.0, 32.0), "{:?}", turned.1);
}

/// Without an alignment, at hard corners: a chamfer shorter than the
/// distance is swallowed and said; 40 m inside the 30 m kerb there is
/// nothing far enough, one gap says why; LONGEST cuts an outside corner
/// off square and says so.
#[test]
fn hard_corners_without_an_alignment_are_said() {
    let (mut app, i, [_, kb, _]) = app();
    let chamfer = {
        let doc = &mut app.tabs[i].scene.session.document;
        let p = document::entities::Polyline3D::from_points(
            [(200.0, -10.0), (200.0, 0.0), (200.5, 0.5), (210.0, 0.5)].iter().map(|&(x, y)| Vector3::new(E + x, N + y, 10.0)).collect(),
        );
        format!("{:X}", doc.add_entity(EntityType::Polyline3D(Box::new(p))).unwrap().value())
    };
    let line = format!(r##"EXTENDGRADE START "#{chamfer}" GRADE -2 DISTANCE 3 SIDE RIGHT SPACING 1 NAME CHX"##);
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let text = log(&app);
    assert!(text.contains("is swallowed"), "{text}");
    let lines = drawn(&app, i);
    let chx: Vec<_> = lines.iter().filter(|l| l.0 == "CHX").collect();
    assert_eq!(chx.len(), 1, "one piece");
    assert!(chx[0].1.iter().any(|p| (p[0] - (E + 203.0)).abs() < 1e-6 && (p[1] - (N - 2.5)).abs() < 1e-6), "{:?}", chx[0].1);

    let line = format!(r##"EXTENDGRADE START "#{kb}" GRADE -2 DISTANCE 40 SIDE BOTH SPACING 10 LONGEST 1.2 NAME KB40"##);
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let text = log(&app);
    assert!(text.contains("\"KB40 R\" (right): 0 point(s) in 0 piece(s)"), "{text}");
    assert!(text.contains("distance out from the whole start line"), "{text}");
    assert!(text.contains("the corner is cut off square 48.000 out from the corner"), "{text}");
    let lines = drawn(&app, i);
    assert!(lines.iter().any(|l| l.0 == "KB40 L"));
    assert!(!lines.iter().any(|l| l.0 == "KB40 R"));
}

#[test]
fn report_only_draws_nothing_and_says_the_gaps() {
    let (mut app, i, _) = app();
    let before = app.tabs[i].scene.session.document.entities().count();
    let undo = app.tabs[i].history.undo_stack.len();
    // The barrier is only beside the road from chainage 20 to 60, so the
    // rest of the road is two gaps, said with their reason.
    let _ = app.dispatch_command(r#"EXTENDGRADE START "SG EDGE" ALIGNMENT MC01 GRADE -3 TARGET BARRIER SPACING 10 REPORT YES"#);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let text = log(&app);
    assert!(text.contains("REPORT YES: nothing drawn."), "{text}");
    assert!(text.contains("2 gap(s)."), "{text}");
    assert_eq!(text.matches("  gap ").count(), 2, "{text}");
    assert!(text.contains("  gap 0.000 to "), "{text}");
    assert!(text.contains(" to 100.000: "), "{text}");
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), before);
    assert_eq!(app.tabs[i].history.undo_stack.len(), undo);
}

#[test]
fn a_strip_a_batter_and_a_table() {
    let (mut app, i, _) = app();
    let dir = std::env::temp_dir().join(format!("ocs_extend_grade_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let csv = dir.join("sg.csv");
    // At 99.70 the batter falls 1 in 4 to the ground at 98.000: 6.8 m out.
    let line = format!(
        r#"EXTENDGRADE START "SG EDGE" ALIGNMENT MC01 GRADE -3 DISTANCE 2 SPACING 25 NAME SG STRIP YES BATTER Ground CUT 2 FILL 4 BATTERREACH 50 FILE "{}""#,
        csv.display()
    );
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let lines = drawn(&app, i);
    let batter = lines.iter().find(|l| l.0 == "SG batter").expect("the batter line");
    for p in &batter.1 {
        assert!((p[0] - (E + 16.8)).abs() < 1e-6 && (p[2] - 98.0).abs() < 1e-9, "{p:?}");
    }
    let doc = &app.tabs[i].scene.session.document;
    let strip = super::super::surfaces::surfaces(doc).into_iter().find(|(n, _)| n == "SG strip").expect("the strip surface");
    let tin = cv::engine_tin(doc, Handle::new(strip.1)).unwrap();
    // Two triangles between each pair of chainages; the surface as kept
    // may add hidden triangles of its own.
    assert_eq!(tin.drawn.iter().filter(|d| **d).count(), 8);
    let table = std::fs::read_to_string(&csv).unwrap();
    assert!(table.lines().next().unwrap().starts_with("Chainage,Side,Start offset,Start level,Grade %,New offset,New level"), "{table}");
    assert!(std::fs::read_to_string(csv.with_extension("txt")).unwrap().contains("Grade"));
}

#[test]
fn bad_jobs_say_why_and_change_nothing() {
    let (mut app, i, _) = app();
    let before = app.tabs[i].scene.session.document.entities().count();
    for (line, says) in [
        (r#"EXTENDGRADE START "SG EDGE" DISTANCE 2"#, "give the grade"),
        (r#"EXTENDGRADE START "SG EDGE" GRADE 1"#, "how far to go"),
        (r#"EXTENDGRADE START NOPE GRADE 1 DISTANCE 1"#, "no string \"NOPE\""),
        (r#"EXTENDGRADE START "SG EDGE" ALIGNMENT X GRADE 1 DISTANCE 1"#, "no alignment named \"X\""),
        (r#"EXTENDGRADE START "SG EDGE" ALIGNMENT MC01 REVERSE YES GRADE 1 DISTANCE 1"#, "REVERSE is for"),
        (r#"EXTENDGRADE START "SG EDGE" GRADE 1 GROUND Nope REACH 5"#, "no surface named \"Nope\""),
    ] {
        app.command_line.last_error = None;
        let _ = app.dispatch_command(line);
        let error = app.command_line.last_error.clone().unwrap_or_default();
        assert!(error.contains(says), "{line}: {error}");
    }
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), before);
}

/// The folder of the two hand-run tests below: `OCS_TRY_OUT`, or
/// `ocs-extend-grade` in the temporary folder.
fn try_out_dir() -> std::path::PathBuf {
    std::env::var_os("OCS_TRY_OUT").map_or_else(|| std::env::temp_dir().join("ocs-extend-grade"), std::path::PathBuf::from)
}

/// A try-out drawing: a made-up road at E 500,000 / N 6,900,000
/// (no real place), saved to `made-up road.dwg` in `try_out_dir`.
/// `cargo test ... make_the_try_out_drawing -- --ignored`.
///
/// - alignment "MC01": north 100 m, then a curve of radius 150 to the
///   right (45 degrees), then straight;
/// - centreline "CL" rising 1 %, crossfall -3 % on both sides on the
///   straights, turning to +5 % left / -5 % right through the curve
///   (superelevation), run in and out over 40 m;
/// - subgrade edges "SG L" and "SG R" 7 m out;
/// - the back of kerb on the right, a polyline at level 0 (plan only),
///   7.4 m out, broken from chainage 20 to 40 for a side road, and a
///   kerb return "KB RET" (3D) from the edge at chainage 20 turning
///   right into the side road on a radius of 10 m;
/// - a slip-form barrier on the left: "BAR TOP" 7.6 m out 0.8 m above the
///   edge, "BAR TOE" 7.9 m out 0.25 m below it (a leaning far face);
/// - natural surface "NS": rolling ground, about 1 to 2 m below the road.
#[test]
#[ignore]
fn make_the_try_out_drawing() {
    use crate::modules::civil::grade::alignment::Alignment as _;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    doc.header.insertion_units = 6;
    doc.header.linear_unit_precision = 3;
    let pis = [Vector2::new(E, N), Vector2::new(E, N + 100.0), Vector2::new(E + 120.0, N + 220.0)];
    let mc = c3d::add_alignment_with_curves(doc, "MC01", &pis, &[c3d::VertexCurve::Arc(150.0)], None).unwrap();
    let road = RoadLine::of(doc.get_entity(mc).unwrap()).unwrap();
    let (a, b) = (road.start(), road.end());
    // The curve: where the way turns.
    let turning = |ch: f64| road.curvature(ch).abs() > 1e-4;
    let turns: Vec<f64> = (0..).map(|k| a + k as f64 * 0.5).take_while(|c| *c <= b).filter(|c| turning(*c)).collect();
    let (curve_from, curve_to) = (turns[0], turns[turns.len() - 1]);
    // Crossfall going away from the centreline, left and right.
    let ramp = |ch: f64| ((ch - (curve_from - 40.0)) / 40.0).clamp(0.0, 1.0).min(((curve_to + 40.0) - ch) / 40.0).clamp(0.0, 1.0);
    let fall = |ch: f64, left: bool| {
        let t = ramp(ch);
        if left { -0.03 + t * 0.08 } else { -0.03 - t * 0.02 }
    };
    let cl = |ch: f64| 100.0 + 0.01 * ch;
    let at = |ch: f64, off: f64| {
        let p = road.at(ch).unwrap();
        let right = [p.direction[1], -p.direction[0]];
        (p.east + right[0] * off, p.north + right[1] * off)
    };
    let mut chs: Vec<f64> = (0..).map(|k| k as f64 * 2.0).take_while(|c| *c < b).collect();
    chs.push(b);
    let add3 = |doc: &mut document::Document, name: &str, pts: Vec<Vector3>| {
        let mut p = document::entities::Polyline3D::from_points(pts);
        let mut record = ExtendedDataRecord::new("StringName");
        record.add_value(XDataValue::String(name.into()));
        p.common.extended_data.add_record(record);
        p.common.layer = "DESIGN".into();
        doc.add_entity(EntityType::Polyline3D(Box::new(p))).unwrap()
    };
    let mut app_id = document::tables::AppId::new("StringName");
    app_id.handle = doc.allocate_handle();
    let _ = doc.app_ids.add(app_id);
    let _ = doc.layers.add(document::tables::Layer::new("DESIGN"));
    let string = |off: f64, dz: f64, left: bool| -> Vec<Vector3> {
        chs.iter().map(|&c| {
            let (x, y) = at(c, off);
            Vector3::new(x, y, cl(c) + fall(c, left) * off.abs() + dz)
        }).collect()
    };
    add3(doc, "CL", string(0.0, 0.0, false));
    add3(doc, "SG L", string(-7.0, 0.0, true));
    add3(doc, "SG R", string(7.0, 0.0, false));
    let edge = |c: f64| cl(c) + fall(c, true) * 7.0;
    add3(doc, "BAR TOP", chs.iter().map(|&c| { let (x, y) = at(c, -7.6); Vector3::new(x, y, edge(c) + 0.8) }).collect());
    add3(doc, "BAR TOE", chs.iter().map(|&c| { let (x, y) = at(c, -7.9); Vector3::new(x, y, edge(c) - 0.25) }).collect());
    // The back of kerb, plan only, stopping at the return.
    let mut back = document::entities::LwPolyline::new();
    back.vertices = chs.iter().filter(|c| **c <= 20.0 || **c >= 40.0).map(|&c| { let (x, y) = at(c, 7.4); document::entities::LwVertex::new(Vector2::new(x, y)) }).collect();
    back.common.layer = "DESIGN".into();
    doc.add_entity(EntityType::LwPolyline(back)).unwrap();
    // The kerb return: from the edge at chainage 20 a quarter circle of
    // radius 10 turning right into a side road, then 20 m straight east.
    let mut ret = Vec::new();
    for k in 0..=12 {
        let t = std::f64::consts::FRAC_PI_2 * k as f64 / 12.0;
        let (x, y) = (17.0 - 10.0 * t.cos(), 20.0 + 10.0 * t.sin());
        ret.push(Vector3::new(E + x, N + y, cl(20.0) - 0.03 * 7.0 - 0.02 * 10.0 * t));
    }
    let last = *ret.last().unwrap();
    ret.push(Vector3::new(last.x + 20.0, last.y, last.z - 0.2));
    add3(doc, "KB RET", ret);
    // Rolling ground.
    let ground = |x: f64, y: f64| 98.5 + 0.004 * y + 0.4 * (x / 23.0).sin() + 0.3 * (y / 31.0).cos();
    let (n, step) = (30usize, 10.0);
    let mut v = Vec::new();
    for r in 0..=n {
        for c in 0..=n {
            let (x, y) = (-60.0 + c as f64 * step, -40.0 + r as f64 * step);
            v.push(Vector3::new(E + x, N + y, ground(x, y)));
        }
    }
    let id = |c: usize, r: usize| r * (n + 1) + c;
    let mut t = Vec::new();
    for r in 0..n {
        for c in 0..n {
            t.push([id(c, r), id(c + 1, r), id(c + 1, r + 1)]);
            t.push([id(c, r), id(c + 1, r + 1), id(c, r + 1)]);
        }
    }
    let hidden = vec![false; t.len()];
    c3d::add_tin_surface_from_triangles(doc, "NS", &v, &t, &hidden, None).unwrap();
    let dir = &try_out_dir();
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("made-up road.dwg");
    let saved = app.automation_op(&serde_json::json!({"op":"save", "path": path.to_string_lossy()}).to_string());
    assert_eq!(saved["ok"], serde_json::json!(true), "{saved}");
    println!("curve from {curve_from} to {curve_to}, road {a} to {b}");
}

/// Pictures of the panel, the plan preview and the section, drawn without
/// a screen, from the try-out drawing with its results
/// (`made-up road - extended.dwg`, made by the scripted run). Saved to
/// `pictures` in `try_out_dir`. Run with `-- --ignored`.
#[test]
#[ignore]
fn pictures_of_the_panel() {
    use crate::ui::window::extend_grade::ExtendGradeMsg as M;
    let folder = &try_out_dir().join("pictures");
    let _ = std::fs::remove_dir_all(folder);
    let mut app = OpenCADStudio::new_for_test();
    let opened = app.automation_op(&serde_json::json!({"op":"open", "path": try_out_dir().join("made-up road - extended.dwg").to_string_lossy()}).to_string());
    assert_eq!(opened["ok"], serde_json::json!(true), "{opened}");
    let i = app.active_tab;
    let mut shoot = |app: &mut OpenCADStudio, name: &str| {
        let _one = crate::headless_ui_lock();
        let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), iced::Size::new(1600.0, 1000.0), app.view_main());
        let snapshot = ui.snapshot(&iced::Theme::Dark).expect("a snapshot");
        assert!(snapshot.matches_image(folder.join(name)).expect("written"));
    };
    // The kerb return, no alignment: the arrow along the start string.
    let _ = app.dispatch_command(r#"EXTENDGRADE START "KB RET" GRADE -3 DISTANCE 0.6 SIDE RIGHT SPACING 2 NAME "KB RET EXT""#);
    app.open_extend_grade(i);
    let _ = app.update(Message::ExtendGrade(M::Preview));
    let _ = app.update(Message::ExtendGrade(M::Step(5)));
    shoot(&mut app, "1-kerb-return-no-alignment");
    let _ = app.update(Message::CloseModal);
    // The left subgrade past the barrier's far face, with the batter.
    let _ = app.dispatch_command(r#"EXTENDGRADE START "SG L" ALIGNMENT MC01 GRADEFROM CL GRADETO "SG L" FACE1 "BAR TOP" FACE2 "BAR TOE" PAST 0.5 SIDE LEFT SPACING 10 NAME "SG L EXT" STRIP YES BATTER NS CUT 2 FILL 4 BATTERREACH 30"#);
    app.open_extend_grade(i);
    let _ = app.update(Message::ExtendGrade(M::PastMm(true)));
    let _ = app.update(Message::ExtendGrade(M::Preview));
    for _ in 0..6 {
        let _ = app.update(Message::ExtendGrade(M::Step(1)));
    }
    shoot(&mut app, "2-past-the-barrier-face");
    // A target that leaves gaps: the barrier string runs part of the way.
    let _ = app.update(Message::ExtendGrade(M::Goal(crate::ui::window::extend_grade::GoalMode::ToString)));
    let _ = app.update(Message::ExtendGrade(M::Target("BAR TOP".into())));
    let _ = app.update(Message::ExtendGrade(M::To("120".into())));
    let _ = app.update(Message::ExtendGrade(M::Preview));
    shoot(&mut app, "3-to-a-string");
}

/// The panel: Preview puts the new line (dashed) and the way along the
/// start string (no alignment) on the drawing, the section can be
/// stepped, a gap can be zoomed to, and closing the panel takes the
/// preview away.
#[test]
fn the_panel_previews_on_the_drawing_and_closes_clean() {
    use crate::ui::window::extend_grade::{ExtendGradeMsg as M, GoalMode};
    let (mut app, i, _) = app();
    app.open_extend_grade(i);
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::ExtendGrade));
    for m in [M::Start("KB".into()), M::Grade("-2".into()), M::Distance("1".into()), M::Spacing("5".into())] {
        let _ = app.update(Message::ExtendGrade(m));
    }
    let _ = app.update(Message::ExtendGrade(M::Preview));
    let wires = app.tabs[i].scene.previews.temp_graphics.len();
    assert!(wires > 10, "dashes, arrow: {wires}");
    let state = app.dialogs.extend_grade_dialog.as_ref().unwrap();
    let p = state.preview.as_ref().expect("the preview");
    assert!(p.section.is_some() && p.chainages.len() > 2);
    let _ = app.update(Message::ExtendGrade(M::Step(1)));
    assert_eq!(app.dialogs.extend_grade_dialog.as_ref().unwrap().preview.as_ref().unwrap().at, 1);
    // Along the alignment to the barrier: two gaps, each can be zoomed to.
    for m in [M::Start("SG EDGE".into()), M::Alignment("MC01".into()), M::Goal(GoalMode::ToString), M::Target("BARRIER".into())] {
        let _ = app.update(Message::ExtendGrade(m));
    }
    let _ = app.update(Message::ExtendGrade(M::Preview));
    let gaps = app.dialogs.extend_grade_dialog.as_ref().unwrap().preview.as_ref().unwrap().gaps.len();
    assert_eq!(gaps, 2);
    let _ = app.update(Message::ExtendGrade(M::ZoomGap(1)));
    let before = app.tabs[i].scene.session.document.entities().count();
    let _ = app.update(Message::CloseModal);
    assert!(app.tabs[i].scene.previews.temp_graphics.is_empty(), "the preview goes with the panel");
    assert_eq!(app.tabs[i].scene.session.document.entities().count(), before, "a preview draws nothing");
}
