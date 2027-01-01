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
