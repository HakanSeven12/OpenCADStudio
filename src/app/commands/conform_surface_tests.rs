//! CONFORMSURFACE run on a drawing at survey coordinates, with answers
//! worked by hand.

use super::*;
use document::types::{Vector2, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

/// A new metre drawing with a design surface 100 m square at E 500,000 /
/// N 6,000,000, level 100.000 at its west edge and rising 2 % to the east
/// (100 + 0.02 x), an alignment "MC01" running north along E 500,040,
/// and these COGO points (design level in brackets):
///
/// 1  x 30, y 10, 100.604 (100.600)  +4   inside
/// 2  x 50, y 20, 101.015 (101.000)  +15  on the limit: inside
/// 3  x 50, y 30, 101.020 (101.000)  +20  high
/// 4  x 45, y 40, 100.881 (100.900)  -19  low
/// 5  x 120, y 50                         off the surface
/// 6  x 20, y 60, no level (100.400)      no level
fn app() -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    doc.header.insertion_units = 6;
    doc.header.linear_unit_precision = 3;
    let z = |x: f64| 100.0 + 0.02 * x;
    let v: Vec<Vector3> = [(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)].iter().map(|&(x, y)| Vector3::new(E + x, N + y, z(x))).collect();
    c3d::add_tin_surface_from_triangles(doc, "Design", &v, &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap();
    c3d::add_alignment(doc, "MC01", &[Vector2::new(E + 40.0, N), Vector2::new(E + 40.0, N + 100.0)], None).unwrap();
    let shots = [
        (1, 30.0, 10.0, 100.604),
        (2, 50.0, 20.0, 101.015),
        (3, 50.0, 30.0, 101.020),
        (4, 45.0, 40.0, 100.881),
        (5, 120.0, 50.0, 102.0),
        (6, 20.0, 60.0, c3d::NO_ELEVATION),
    ];
    for (n, x, y, level) in shots {
        c3d::add_cogo_point(doc, Some(n), Vector3::new(E + x, N + y, level), None, None, None).unwrap();
    }
    c3d::add_point_group(doc, "Kerb", None, &[1, 3]).unwrap();
    app.tabs[i].dirty = false;
    (app, i)
}

fn log(app: &OpenCADStudio) -> String {
    app.command_line.history.iter().map(|e| format!("{}\n", e.text)).collect()
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ocs_conform_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What the drawing holds, to show the command leaves it alone.
fn drawing(app: &OpenCADStudio, i: usize) -> (Vec<String>, usize, bool) {
    let tab = &app.tabs[i];
    (tab.scene.session.document.entities().map(|e| format!("{e:?}")).collect(), tab.history.undo_stack.len(), tab.dirty)
}

#[test]
fn the_report_with_an_alignment() {
    let (mut app, i) = app();
    let before = drawing(&app, i);
    let file = folder("alignment").join("report.txt");
    let line = format!(r#"CONFORMSURFACE SURFACE "design" ALIGNMENT "mc01" ABOVE 15 BELOW 15 DEPTH 0 BY "A. Surveyor" FILE "{}""#, file.display());
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let text = log(&app);
    assert!(text.contains("CONFORMSURFACE: 6 shot(s): 2 inside, 1 high, 1 low, 1 off the surface, 1 with no level."), "{text}");
    assert_eq!(drawing(&app, i), before, "the drawing is left as it was");

    let report = std::fs::read_to_string(&file).unwrap();
    for expected in [
        "Surface conformance report",
        "Design surface     : Design",
        "Alignment          : MC01 (offset + right, - left)",
        "Points             : All points (6 shots)",
        "Depth below design : 0.000 m",
        "Reported by        : A. Surveyor",
        "Point  Chainage   Offset     Easting     Northing  Measured   Design  Diff (mm)  Result",
        "1        10.000  -10.000  500030.000  6000010.000   100.604  100.600       +4.0  OK",
        "2        20.000  +10.000  500050.000  6000020.000   101.015  101.000      +15.0  OK",
        "3        30.000  +10.000  500050.000  6000030.000   101.020  101.000      +20.0  HIGH",
        "4        40.000   +5.000  500045.000  6000040.000   100.881  100.900      -19.0  LOW",
        "5        50.000  +80.000  500120.000  6000050.000   102.000                      OFF SURFACE",
        "6        60.000  -20.000  500020.000  6000060.000            100.400             NO LEVEL",
        // +4, +15, +20, -19: mean +5, sd sqrt((1 + 100 + 225 + 576) / 3)
        // = sqrt(300.667) = 17.34.
        "  Count                   4",
        "  Mean                 +5.0",
        "  Standard deviation   17.3",
        "  Minimum             -19.0",
        "  Maximum             +20.0",
        "  Above tolerance         1",
        "  Within tolerance        2",
        "  Below tolerance         1",
        "1 shot(s) off the design surface: listed, not compared.",
        "1 shot(s) with no level: listed, not compared.",
    ] {
        assert!(report.contains(expected), "missing {expected:?} in\n{report}");
    }
    let csv = std::fs::read_to_string(file.with_extension("csv")).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(lines[0], "Point,Chainage,Offset,Easting,Northing,Measured,Design,Diff (mm),Result");
    assert_eq!(lines[3], "3,30.000,+10.000,500050.000,6000030.000,101.020,101.000,+20.0,HIGH");
    assert_eq!(lines.len(), 7);

    // The tolerances and depth are kept for the next run.
    assert_eq!((app.prefs.conform_depth, app.prefs.conform_above_mm, app.prefs.conform_below_mm), (0.0, 15.0, 15.0));
}

/// A layer 25 mm under the design, a point group, no alignment, and the
/// tolerances of the last run.
#[test]
fn a_depth_and_a_point_group_without_an_alignment() {
    let (mut app, i) = app();
    app.prefs.conform_above_mm = 10.0;
    app.prefs.conform_below_mm = 30.0;
    let file = folder("group").join("layer.txt");
    let line = format!(r#"CONFORMSURFACE SURFACE Design GROUP Kerb DEPTH 0.025 FILE "{}""#, file.display());
    let _ = start_conformsurface(&mut app, &line, i);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let report = std::fs::read_to_string(&file).unwrap();
    assert!(!report.contains("Chainage"), "{report}");
    assert!(report.contains("Points             : Kerb (2 shots)"), "{report}");
    assert!(report.contains("Tolerance          : +10.0 mm above, -30.0 mm below"), "{report}");
    // Point 1: 100.604 against 100.575 is +29 (high); point 3: 101.020
    // against 100.975 is +45 (high).
    assert!(report.contains("1      500030.000  6000010.000   100.604  100.575      +29.0  HIGH"), "{report}");
    assert!(report.contains("3      500050.000  6000030.000   101.020  100.975      +45.0  HIGH"), "{report}");
    assert_eq!(app.prefs.conform_depth, 0.025);
}

#[test]
fn bad_names_say_so() {
    let (mut app, i) = app();
    let dir = folder("bad");
    let file = dir.join("x.txt");
    for (line, says) in [
        (format!(r#"CONFORMSURFACE SURFACE Nope FILE "{}""#, file.display()), "no surface named \"Nope\""),
        (format!(r#"CONFORMSURFACE SURFACE Design ALIGNMENT Nope FILE "{}""#, file.display()), "no alignment named \"Nope\""),
        (format!(r#"CONFORMSURFACE SURFACE Design GROUP Nope FILE "{}""#, file.display()), "no point group named \"Nope\""),
        ("CONFORMSURFACE SURFACE Design".to_string(), "save the drawing first"),
        ("CONFORMSURFACE DEPTH x".to_string(), "needs a number"),
    ] {
        app.command_line.last_error = None;
        let _ = start_conformsurface(&mut app, &line, i);
        let error = app.command_line.last_error.clone().unwrap_or_default();
        assert!(error.contains(says), "{line}: {error}");
    }
    assert!(!file.exists());
}

/// Bare, the command opens its dialog with the drawing's names and the
/// remembered values; OK runs the line it makes.
#[test]
fn the_dialog_runs_the_command() {
    let (mut app, i) = app();
    let _ = start_conformsurface(&mut app, "CONFORMSURFACE", i);
    if !crate::sys::file_dia() {
        return;
    }
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::ConformSurface));
    let state = app.dialogs.conform_surface_dialog.as_mut().expect("the dialog's state");
    assert_eq!(state.surfaces, ["Design"]);
    assert_eq!(state.alignments, ["MC01"]);
    assert!(state.groups.iter().any(|g| g == "Kerb"));
    assert_eq!((state.depth.as_str(), state.above.as_str(), state.below.as_str()), ("0", "15", "15"));
    let file = folder("dialog").join("d.txt");
    state.file = file.to_string_lossy().into_owned();
    use crate::ui::window::conform_surface::ConformSurfaceMsg;
    let _ = app.update(Message::ConformSurface(ConformSurfaceMsg::Above("12".into())));
    let _ = app.update(Message::ConformSurface(ConformSurfaceMsg::Ok));
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    assert!(app.dialogs.conform_surface_dialog.is_none());
    assert!(std::fs::read_to_string(&file).unwrap().contains("+12.0 mm above"));
    assert_eq!(app.prefs.conform_above_mm, 12.0);
}
