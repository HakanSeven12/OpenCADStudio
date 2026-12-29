//! CONFORMSTRING run on a drawing at survey coordinates, with answers
//! worked by hand.

use super::*;
use document::types::{Vector2, Vector3};

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

/// A new metre drawing at E 500,000 / N 6,000,000 with:
///
/// - a 3D polyline kerb north from (10, 0) level 100.000 to (10, 50)
///   level 100.500 (1 %);
/// - a feature line "KB02" east from (0, 100) level 50.000 to (50, 100)
///   level 50.500, then a quarter circle turning left (radius 20 about
///   (50, 120)) to (70, 120) level 51.000;
/// - an alignment "MC01" north along E 500,000 (chainage = northing - N);
/// - COGO points 1 to 5 by the kerb, 11 to 13 by KB02 (point group "FL").
///
/// By the kerb, the road (the alignment) is left of it: right is OUT.
///
/// | pt | where               | level   | chainage | offset | diff | result   |
/// |----|---------------------|---------|----------|--------|------|----------|
/// | 1  | (10.015, 10)        | 100.105 | 10       | +15    | +5   | OK       |
/// | 2  | (10.025, 25)        | 100.261 | 25       | +25    | +11  | OUT HIGH |
/// | 3  | (9.975, 30)         | 100.288 | 30       | -25    | -12  | IN LOW   |
/// | 4  | (10, 52)            | 100.500 | 52       |        |      | PAST END |
/// | 5  | (10, 45)            | none    | 45       | 0      |      | NO LEVEL |
///
/// By KB02 (heading east, right is south), with the road on its right:
///
/// | pt | where                         | level  | chainage | offset | result |
/// |----|-------------------------------|--------|----------|--------|--------|
/// | 11 | (25, 100.012)                 | 50.250 | 25       | -12 (out) | OK  |
/// | 12 | (45, 99.970)                  | 50.450 | 45       | +30 (in)  | IN  |
/// | 13 | -45 deg about (50, 120), r 20.010 | 50.750 | 50 + 5 pi = 65.708 | +10 | OK |
fn app() -> (OpenCADStudio, usize, String) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    doc.header.insertion_units = 6;
    doc.header.linear_unit_precision = 3;
    let mut kerb = document::entities::Polyline3D::from_points(vec![Vector3::new(E + 10.0, N, 100.0), Vector3::new(E + 10.0, N + 50.0, 100.5)]);
    kerb.common.layer = "KERB".into();
    let kerb = doc.add_entity(EntityType::Polyline3D(Box::new(kerb))).unwrap();
    let site = c3d::add_site(doc, "Site 1", "").unwrap();
    let fl = |x: f64, y: f64, z: f64, bulge: f64| c3d::FeatureLineVertex { point: Vector3::new(E + x, N + y, z), bulge, elevation_point: false };
    let bulge = (std::f64::consts::PI / 8.0).tan();
    c3d::add_feature_line_vertices(doc, site, "KB02", &[fl(0.0, 100.0, 50.0, 0.0), fl(50.0, 100.0, 50.5, bulge), fl(70.0, 120.0, 51.0, 0.0)], None).unwrap();
    c3d::add_alignment(doc, "MC01", &[Vector2::new(E, N), Vector2::new(E, N + 200.0)], None).unwrap();
    let a = (-45f64).to_radians();
    let shots = [
        (1, 10.015, 10.0, 100.105),
        (2, 10.025, 25.0, 100.261),
        (3, 9.975, 30.0, 100.288),
        (4, 10.0, 52.0, 100.5),
        (5, 10.0, 45.0, c3d::NO_ELEVATION),
        (11, 25.0, 100.012, 50.25),
        (12, 45.0, 99.970, 50.45),
        (13, 50.0 + 20.010 * a.cos(), 120.0 + 20.010 * a.sin(), 50.75),
    ];
    for (n, x, y, level) in shots {
        c3d::add_cogo_point(doc, Some(n), Vector3::new(E + x, N + y, level), None, None, None).unwrap();
    }
    c3d::add_point_group(doc, "Kerb", None, &[1, 2, 3, 4, 5]).unwrap();
    c3d::add_point_group(doc, "FL", None, &[11, 12, 13]).unwrap();
    app.tabs[i].dirty = false;
    (app, i, format!("{:X}", kerb.value()))
}

fn log(app: &OpenCADStudio) -> String {
    app.command_line.history.iter().map(|e| format!("{}\n", e.text)).collect()
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ocs_conform_string_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What the drawing holds, to show the command leaves it alone.
fn drawing(app: &OpenCADStudio, i: usize) -> (Vec<String>, usize, bool) {
    let tab = &app.tabs[i];
    (tab.scene.session.document.entities().map(|e| format!("{e:?}")).collect(), tab.history.undo_stack.len(), tab.dirty)
}

#[test]
fn a_3d_polyline_with_an_alignment() {
    let (mut app, i, kerb) = app();
    let before = drawing(&app, i);
    let file = folder("alignment").join("kerb.txt");
    let line = format!(
        r##"CONFORMSTRING STRING "#{kerb}" ALIGNMENT mc01 GROUP Kerb ROAD ALIGNMENT IN 20 OUT 20 ABOVE 10 BELOW 10 BY "A. Surveyor" FILE "{}""##,
        file.display()
    );
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let text = log(&app);
    assert!(text.contains("CONFORMSTRING: 5 shot(s): 1 OK, 3 not OK, 1 past the ends of the string; 0 left out."), "{text}");
    assert_eq!(drawing(&app, i), before, "the drawing is left as it was");

    let report = std::fs::read_to_string(&file).unwrap();
    for expected in [
        "String conformance report",
        &format!("Design string      : 3D polyline {kerb} on layer KERB (50.000 m long)"),
        "Alignment          : MC01",
        "Chainage           : along the alignment",
        "String direction   : with the alignment (chainage rising along the string)",
        "Road side          : left of the string, from the alignment (IN is toward the road)",
        "Points             : Kerb (5 shots listed)",
        "Reported by        : A. Surveyor",
    ] {
        assert!(report.contains(expected), "missing {expected:?} in\n{report}");
    }
    assert!(report.contains("0 shot(s) past the start and 1 past the end of the string"), "{report}");
    let csv = std::fs::read_to_string(file.with_extension("csv")).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines,
        [
            "Point,Chainage,Easting,Northing,Offset (mm),Measured,Design,Diff (mm),Result",
            "1,10.000,500010.015,6000010.000,+15.0,100.105,100.100,+5.0,OK",
            "2,25.000,500010.025,6000025.000,+25.0,100.261,100.250,+11.0,OUT HIGH",
            "3,30.000,500009.975,6000030.000,-25.0,100.288,100.300,-12.0,IN LOW",
            "5,45.000,500010.000,6000045.000,0.0,,100.450,,NO LEVEL",
            "4,52.000,500010.000,6000052.000,,100.500,,,PAST END",
        ]
    );
    assert_eq!((app.prefs.conform_in_mm, app.prefs.conform_string_above_mm), (20.0, 10.0));
}

/// A feature line by name, with its arc; the road on its right; only
/// chainages 20 to 60; runs more than 15 m apart separated.
#[test]
fn a_feature_line_with_limits_and_a_gap() {
    let (mut app, i, _) = app();
    let file = folder("featureline").join("kb02.txt");
    let line = format!(r#"CONFORMSTRING STRING kb02 GROUP FL ROAD RIGHT START 20 END 60 GAP 15 FILE "{}""#, file.display());
    let _ = start_conformstring(&mut app, &line, i);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    assert!(log(&app).contains("2 shot(s): 1 OK, 1 not OK, 0 past the ends of the string; 1 left out."), "{}", log(&app));
    let report = std::fs::read_to_string(&file).unwrap();
    for expected in [
        "Design string      : KB02 (81.416 m long)",
        "Chainage           : along the string, from its start",
        "Road side          : right of the string (IN is toward the road)",
        "Checked from / to  : 20.000 to 60.000",
        "Tolerance in / out : -20.0 mm in, +20.0 mm out",
        "1 shot(s) outside the chainages checked: left out.",
    ] {
        assert!(report.contains(expected), "missing {expected:?} in\n{report}");
    }
    let csv = std::fs::read_to_string(file.with_extension("csv")).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines[1..],
        [
            "11,25.000,500025.000,6000100.012,-12.0,50.250,50.250,0.0,OK",
            "# gap of 20.000 m along the string",
            "12,45.000,500045.000,6000099.970,+30.0,50.450,50.450,0.0,IN",
        ]
    );

    // The whole string: shot 13 on the arc, 10 mm outside it (right of a
    // left turn, toward the road on the right).
    let _ = start_conformstring(&mut app, &format!(r#"CONFORMSTRING STRING KB02 GROUP FL ROAD RIGHT FILE "{}""#, file.display()), i);
    let csv = std::fs::read_to_string(file.with_extension("csv")).unwrap();
    assert!(csv.contains("\r\n13,65.708,500064.149,6000105.851,+10.0,50.750,50.750,0.0,OK\r\n"), "{csv}");
}

#[test]
fn bad_names_say_so() {
    let (mut app, i, _) = app();
    let file = folder("bad").join("x.txt");
    for (line, says) in [
        (format!(r#"CONFORMSTRING STRING Nope FILE "{}""#, file.display()), "no feature line or 3D polyline \"Nope\""),
        (format!(r#"CONFORMSTRING STRING KB02 ALIGNMENT Nope FILE "{}""#, file.display()), "no alignment named \"Nope\""),
        (format!(r#"CONFORMSTRING STRING KB02 GROUP Nope FILE "{}""#, file.display()), "no point group named \"Nope\""),
        ("CONFORMSTRING STRING KB02".to_string(), "save the drawing first"),
        ("CONFORMSTRING GAP x".to_string(), "needs a number"),
        (format!(r#"CONFORMSTRING ROAD LEFT FILE "{}""#, file.display()), "name the design string"),
    ] {
        app.command_line.last_error = None;
        let _ = start_conformstring(&mut app, &line, i);
        let error = app.command_line.last_error.clone().unwrap_or_default();
        assert!(error.contains(says), "{line}: {error}");
    }
    assert!(!file.exists());
}

/// Bare, the command opens its dialog with the drawing's strings and the
/// remembered values; OK runs the line it makes.
#[test]
fn the_dialog_runs_the_command() {
    let (mut app, i, kerb) = app();
    let _ = start_conformstring(&mut app, "CONFORMSTRING", i);
    if !crate::sys::file_dia() {
        return;
    }
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::ConformString));
    let state = app.dialogs.conform_string_dialog.as_mut().expect("the dialog's state");
    let labels: Vec<&str> = state.strings.iter().map(|s| s.0.as_str()).collect();
    assert_eq!(labels, ["KB02", &format!("3D polyline {kerb} (KERB)")]);
    assert_eq!(state.string.as_deref(), Some("KB02"));
    assert_eq!(state.alignments, ["MC01"]);
    assert_eq!(
        (state.inward.as_str(), state.outward.as_str(), state.above.as_str(), state.below.as_str(), state.gap.as_str()),
        ("20", "20", "10", "10", "15")
    );
    let file = folder("dialog").join("d.txt");
    state.file = file.to_string_lossy().into_owned();
    use crate::ui::window::conform_string::ConformStringMsg;
    let _ = app.update(Message::ConformString(ConformStringMsg::String(format!("3D polyline {kerb} (KERB)"))));
    let _ = app.update(Message::ConformString(ConformStringMsg::Points("Kerb".into())));
    let _ = app.update(Message::ConformString(ConformStringMsg::Out("30".into())));
    let _ = app.update(Message::ConformString(ConformStringMsg::Ok));
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    assert!(app.dialogs.conform_string_dialog.is_none());
    let report = std::fs::read_to_string(&file).unwrap();
    assert!(report.contains("-20.0 mm in, +30.0 mm out"), "{report}");
    // 25 mm out is inside 30 now; still high.
    assert!(report.contains("+25.0   100.261  100.250      +11.0  HIGH\n"), "{report}");
    assert_eq!(app.prefs.conform_out_mm, 30.0);
}
