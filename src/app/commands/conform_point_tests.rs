//! CONFORMPOINT run on a drawing at survey coordinates, with answers
//! worked by hand.

use super::*;
use document::types::{Vector2, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

/// A new metre drawing at E 500,000 / N 6,000,000 with:
///
/// - design pits P1, P2, P3 (numbers 1 to 3, point group "Design", layer
///   PIT DESIGN) at (10, 10), (20, 10), (30, 10), level 100.000;
/// - shots 101 to 104 (point group "Shots", layer PIT ASBUILT): 101 described "P1", 102
///   "P2 lid", 103 and 104 with no description;
/// - an alignment "MC01" north along E 500,000 (chainage = northing - N,
///   offset = easting - E, + right).
///
/// | shot     | where           | level   | dE   | dN  | 2D    | dZ  |
/// |----------|-----------------|---------|------|-----|-------|-----|
/// | 101 (P1) | (10.010, 9.990) | 100.010 | +10  | -10 | 14.1  | +10 |
/// | 102 (P2) | (20.004, 10.003)| 99.995  | +4   | +3  | 5.0   | -5  |
/// | 103      | (30.2, 10)      | 100.000 | 0.2 m from P3                |
/// | 104      | (60, 10)        | 100.000 | 30 m from anything           |
fn app() -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    doc.header.insertion_units = 6;
    doc.header.linear_unit_precision = 3;
    for layer in ["PIT DESIGN", "PIT ASBUILT"] {
        let _ = doc.layers.add(document::tables::Layer::new(layer));
    }
    c3d::add_alignment(doc, "MC01", &[Vector2::new(E, N), Vector2::new(E, N + 200.0)], None).unwrap();
    let points = [
        (1, Some("P1"), None, 10.0, 10.0, 100.0),
        (2, Some("P2"), None, 20.0, 10.0, 100.0),
        (3, Some("P3"), None, 30.0, 10.0, 100.0),
        (101, None, Some("P1"), 10.010, 9.990, 100.010),
        (102, None, Some("P2 lid"), 20.004, 10.003, 99.995),
        (103, None, None, 30.2, 10.0, 100.0),
        (104, None, None, 60.0, 10.0, 100.0),
    ];
    for (n, name, description, x, y, level) in points {
        let layer = if n < 100 { "PIT DESIGN" } else { "PIT ASBUILT" };
        let h = c3d::add_cogo_point(doc, Some(n), Vector3::new(E + x, N + y, level), description, None, Some(layer)).unwrap();
        if name.is_some() {
            c3d::set_cogo_point_name(doc, h, name).unwrap();
        }
    }
    c3d::add_point_group(doc, "Design", None, &[1, 2, 3]).unwrap();
    c3d::add_point_group(doc, "Shots", None, &[101, 102, 103, 104]).unwrap();
    app.tabs[i].dirty = false;
    (app, i)
}

fn log(app: &OpenCADStudio) -> String {
    app.command_line.history.iter().map(|e| format!("{}\n", e.text)).collect()
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ocs_conform_point_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What the drawing holds, to show the command leaves it alone.
fn drawing(app: &OpenCADStudio, i: usize) -> (Vec<String>, usize, bool) {
    let tab = &app.tabs[i];
    (tab.scene.session.document.entities().map(|e| format!("{e:?}")).collect(), tab.history.undo_stack.len(), tab.dirty)
}

/// Description then nearest within 0.5 m, radial 10 mm, level +-10 mm, the shots
/// every point not in "Design": P1 is 14.1 mm off (out), P2 5.0 mm and
/// 5 mm low (OK), 103 pairs with P3 by distance but is 200 mm off, 104
/// has no design point.
#[test]
fn description_then_nearest_radial_with_level() {
    let (mut app, i) = app();
    let before = drawing(&app, i);
    let file = folder("radial").join("pits.txt");
    let line = format!(
        r#"CONFORMPOINT DESIGN design PAIR DESCNEAREST SEARCH 0.5 DISTANCE 2D CHECK RADIAL PLAN 10 LEVEL ON ABOVE 10 BELOW 10 BY "A. Surveyor" FILE "{}""#,
        file.display()
    );
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let text = log(&app);
    assert!(
        text.contains("CONFORMPOINT: 3 pair(s): 1 OK, 2 not OK; 0 design point(s) with no shot, 1 shot(s) with no design point."),
        "{text}"
    );
    assert_eq!(drawing(&app, i), before, "the drawing is left as it was");

    let report = std::fs::read_to_string(&file).unwrap();
    for expected in [
        "Point conformance report",
        "Design points   : Design (3 points)",
        "As-built points : All other points (4 shots)",
        "Pairing         : the shot's description is the design point's ID, else the nearest design point in plan within 0.500 m",
        "Plan tolerance  : radial (2D) distance, 10.0 mm",
        "Level tolerance : +10.0 mm above, -10.0 mm below",
        "Reported by     : A. Surveyor",
        "2 shot(s) paired by description, 1 by the nearest design point.",
    ] {
        assert!(report.contains(expected), "missing {expected:?} in\n{report}");
    }
    let csv = std::fs::read_to_string(file.with_extension("csv")).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines,
        [
            "Design,As-built,Easting,Northing,dE (mm),dN (mm),2D (mm),Design Z,As-built Z,dZ (mm),Result",
            "P1,101,500010.000,6000010.000,+10.0,-10.0,14.1,100.000,100.010,+10.0,2D",
            "P2,102,500020.000,6000010.000,+4.0,+3.0,5.0,100.000,99.995,-5.0,OK",
            "P3,103,500030.000,6000010.000,+200.0,0.0,200.0,100.000,100.000,0.0,2D",
            "# shots with no design point",
            ",104,500060.000,6000010.000,,,,,100.000,,NO DESIGN",
        ]
    );
    assert_eq!(
        (app.prefs.conform_point_pair.as_str(), app.prefs.conform_point_check.as_str(), app.prefs.conform_point_plan_mm),
        ("DESCNEAREST", "RADIAL", 10.0)
    );
}

/// By description only, chainage / offset from MC01, plan only, shots from the
/// "Shots" group: P1 is -10 along and +10 across (on both limits), P2 +3
/// and +4; P3 has no shot; 103 and 104 have no design point.
#[test]
fn description_chainage_offset_plan_only() {
    let (mut app, i) = app();
    let file = folder("choff").join("pits.txt");
    let line = format!(r#"CONFORMPOINT DESIGN Design ASBUILT Shots PAIR DESC CHECK CHOFF ALIGNMENT mc01 PLAN 10 LEVEL OFF FILE "{}""#, file.display());
    let _ = start_conformpoint(&mut app, &line, i);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    assert!(log(&app).contains("2 pair(s): 2 OK, 0 not OK; 1 design point(s) with no shot, 2 shot(s) with no design point."), "{}", log(&app));
    let report = std::fs::read_to_string(&file).unwrap();
    for expected in [
        "As-built points : Shots (4 shots)",
        "Pairing         : the shot's description is the design point's ID",
        "Plan tolerance  : chainage and offset differences, each +/-10.0 mm",
        "Alignment       : MC01",
        "Level tolerance : not checked (plan only)",
    ] {
        assert!(report.contains(expected), "missing {expected:?} in\n{report}");
    }
    let csv = std::fs::read_to_string(file.with_extension("csv")).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines,
        [
            "Design,As-built,Easting,Northing,Chainage,Offset,dCh (mm),dOff (mm),2D (mm),Result",
            "P1,101,500010.000,6000010.000,10.000,10.000,-10.0,+10.0,14.1,OK",
            "P2,102,500020.000,6000010.000,10.000,20.000,+3.0,+4.0,5.0,OK",
            "# design points with no shot",
            "P3,,500030.000,6000010.000,,,,,,NO SHOT",
            "# shots with no design point",
            ",103,500030.200,6000010.000,,,,,,NO DESIGN",
            ",104,500060.000,6000010.000,,,,,,NO DESIGN",
        ]
    );
    assert_eq!((app.prefs.conform_point_pair.as_str(), app.prefs.conform_point_check.as_str(), app.prefs.conform_point_level), ("DESC", "CHOFF", false));
}

#[test]
fn bad_lines_say_so() {
    let (mut app, i) = app();
    let file = folder("bad").join("x.txt");
    for (line, says) in [
        (format!(r#"CONFORMPOINT DESIGN Nope FILE "{}""#, file.display()), "no point group named \"Nope\""),
        (format!(r#"CONFORMPOINT DESIGN Design ASBUILT Nope FILE "{}""#, file.display()), "no point group named \"Nope\""),
        (format!(r#"CONFORMPOINT DESIGN Design ASBUILT design FILE "{}""#, file.display()), "are the same"),
        (format!(r#"CONFORMPOINT DESIGNLAYER Nope FILE "{}""#, file.display()), "\"Layer: Nope\" has no COGO points"),
        (format!(r#"CONFORMPOINT DESIGN Design CHECK CHOFF FILE "{}""#, file.display()), "needs an alignment"),
        (format!(r#"CONFORMPOINT DESIGN Design CHECK CHOFF ALIGNMENT Nope FILE "{}""#, file.display()), "no alignment named \"Nope\""),
        ("CONFORMPOINT DESIGN Design".to_string(), "save the drawing first"),
        ("CONFORMPOINT PLAN x".to_string(), "needs a number"),
        (format!(r#"CONFORMPOINT PLAN 5 FILE "{}""#, file.display()), "name the design points"),
    ] {
        app.command_line.last_error = None;
        let _ = start_conformpoint(&mut app, &line, i);
        let error = app.command_line.last_error.clone().unwrap_or_default();
        assert!(error.contains(says), "{line}: {error}");
    }
    assert!(!file.exists());
}

/// Bare, the command opens its dialog with the drawing's point groups and
/// the remembered values; OK runs the line it makes.
#[test]
fn the_dialog_runs_the_command() {
    let (mut app, i) = app();
    let _ = start_conformpoint(&mut app, "CONFORMPOINT", i);
    if !crate::sys::file_dia() {
        return;
    }
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::ConformPoint));
    let state = app.dialogs.conform_point_dialog.as_mut().expect("the dialog's state");
    let labels: Vec<&str> = state.sources.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(labels, ["Design", "Shots", "Layer: PIT ASBUILT", "Layer: PIT DESIGN"]);
    assert_eq!(state.design.as_deref(), Some("Design"));
    assert_eq!(state.alignments, ["MC01"]);
    assert_eq!((state.pair, state.three_d, state.check, state.level), (Pair::Nearest, false, Check::Radial, true));
    assert_eq!(
        (state.search.as_str(), state.plan.as_str(), state.above.as_str(), state.below.as_str()),
        ("0.5", "10", "10", "10")
    );
    let file = folder("dialog").join("d.txt");
    state.file = file.to_string_lossy().into_owned();
    use crate::ui::window::conform_point::ConformPointMsg;
    let _ = app.update(Message::ConformPoint(ConformPointMsg::AsBuilt("Shots".into())));
    let _ = app.update(Message::ConformPoint(ConformPointMsg::Plan("15".into())));
    let _ = app.update(Message::ConformPoint(ConformPointMsg::Ok));
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    assert!(app.dialogs.conform_point_dialog.is_none());
    let report = std::fs::read_to_string(&file).unwrap();
    assert!(report.contains("radial (2D) distance, 15.0 mm"), "{report}");
    // P1's 14.1 mm is inside 15 now.
    assert!(report.contains("+10.0  OK\n"), "{report}");
    assert_eq!(app.prefs.conform_point_plan_mm, 15.0);
}

/// Design points and shots by layer, nearest in plan, dE / dN: 101 and
/// 102 pair with P1 and P2 (P1 on the limits: +10 / -10, +10 high), 103
/// is 0.2 from P3 (dE +200), 104 has no design point.
#[test]
fn design_and_shots_by_layer() {
    let (mut app, i) = app();
    let file = folder("layers").join("pits.txt");
    let line = format!(
        r#"CONFORMPOINT DESIGNLAYER "PIT DESIGN" ASBUILTLAYER "pit asbuilt" PAIR NEAREST SEARCH 0.5 DISTANCE 2D CHECK EN PLAN 10 LEVEL ON ABOVE 10 BELOW 10 FILE "{}""#,
        file.display()
    );
    let _ = start_conformpoint(&mut app, &line, i);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    assert!(log(&app).contains("3 pair(s): 2 OK, 1 not OK; 0 design point(s) with no shot, 1 shot(s) with no design point."), "{}", log(&app));
    let report = std::fs::read_to_string(&file).unwrap();
    for expected in [
        "Design points   : Layer: PIT DESIGN (3 points)",
        "As-built points : Layer: PIT ASBUILT (4 shots)",
        "Pairing         : the nearest design point in plan within 0.500 m",
        "Plan tolerance  : dE and dN, each +/-10.0 mm",
    ] {
        assert!(report.contains(expected), "missing {expected:?} in\n{report}");
    }
    let csv = std::fs::read_to_string(file.with_extension("csv")).unwrap();
    assert!(csv.contains("\r\nP3,103,500030.000,6000010.000,+200.0,0.0,200.0,100.000,100.000,0.0,dE\r\n"), "{csv}");
}
