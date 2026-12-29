//! CONFORMDRAINAGE run on a drawing at survey coordinates, with answers
//! worked by hand.

use super::*;
use document::types::Vector3;

const E: f64 = 500_000.0;
const N: f64 = 6_000_000.0;

/// A new metre drawing at E 500,000 / N 6,000,000 with, on layer STW:
///
/// - a line, pipe A, east from (0, 0) invert 10.000 to (20, 0) invert
///   9.800 (1.00 % falling);
/// - a 3D polyline, pipe B, north from (20, 0) invert 9.780 to (20, 10)
///   invert 9.680 (1.00 %);
///
/// and a line on layer 0 that is not a pipe. COGO points (point group
/// "Pipe shots" 1 to 5; "Design pits" 101, 102; "Pit shots" 201 to 203):
///
/// | pt | where        | level  | pipe | design | offset | diff | grade        | result     |
/// |----|--------------|--------|------|--------|--------|------|--------------|------------|
/// | 1  | (2, 0.03)    | 9.985  | A    | 9.980  | -30    | +5   |              | OK         |
/// | 2  | (6, 0)       | 9.930  | A    | 9.940  | 0      | -10  | 1.375 from 1 | OK         |
/// | 3  | (10, -0.07)  | 9.930  | A    | 9.900  | +70    | +30  | 0.00 from 2  | OFF LINE HIGH FLAT |
/// | 4  | (20.02, 5)   | 9.730  | B    | 9.730  | +20    | 0    |              | OK         |
/// | 5  | (20, 10.5)   | 9.600  | B    |        |        |      |              | PAST END   |
///
/// Pits: 101 at (0, 0) level 11.000 with 201 at (0.03, -0.04) level
/// 11.008 (50 mm, +8: OK); 102 at (20, 0) level 10.800 with 202 at
/// (20.1, 0) level 10.800 (100 mm: OFF); 203 at (40, 0): NO DESIGN.
fn app() -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let doc = &mut app.tabs[i].scene.session.document;
    doc.header.insertion_units = 6;
    doc.header.linear_unit_precision = 3;
    let mut a = document::entities::Line::from_points(Vector3::new(E, N, 10.0), Vector3::new(E + 20.0, N, 9.8));
    a.common.layer = "STW".into();
    doc.add_entity(EntityType::Line(a)).unwrap();
    let mut b = document::entities::Polyline3D::from_points(vec![Vector3::new(E + 20.0, N, 9.78), Vector3::new(E + 20.0, N + 10.0, 9.68)]);
    b.common.layer = "STW".into();
    doc.add_entity(EntityType::Polyline3D(Box::new(b))).unwrap();
    let other = document::entities::Line::from_points(Vector3::new(E, N + 0.5, 0.0), Vector3::new(E + 20.0, N + 0.5, 0.0));
    doc.add_entity(EntityType::Line(other)).unwrap();
    let points = [
        (1, 2.0, 0.03, 9.985),
        (2, 6.0, 0.0, 9.93),
        (3, 10.0, -0.07, 9.93),
        (4, 20.02, 5.0, 9.73),
        (5, 20.0, 10.5, 9.6),
        (101, 0.0, 0.0, 11.0),
        (102, 20.0, 0.0, 10.8),
        (201, 0.03, -0.04, 11.008),
        (202, 20.1, 0.0, 10.8),
        (203, 40.0, 0.0, 10.0),
    ];
    for (n, x, y, level) in points {
        c3d::add_cogo_point(doc, Some(n), Vector3::new(E + x, N + y, level), None, None, None).unwrap();
    }
    c3d::add_point_group(doc, "Pipe shots", None, &[1, 2, 3, 4, 5]).unwrap();
    c3d::add_point_group(doc, "Design pits", None, &[101, 102]).unwrap();
    c3d::add_point_group(doc, "Pit shots", None, &[201, 202, 203]).unwrap();
    app.tabs[i].dirty = false;
    (app, i)
}

fn log(app: &OpenCADStudio) -> String {
    app.command_line.history.iter().map(|e| format!("{}\n", e.text)).collect()
}

fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("ocs_conform_drainage_{}_{name}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// What the drawing holds, to show the command leaves it alone.
fn drawing(app: &OpenCADStudio, i: usize) -> (Vec<String>, usize, bool) {
    let tab = &app.tabs[i];
    (tab.scene.session.document.entities().map(|e| format!("{e:?}")).collect(), tab.history.undo_stack.len(), tab.dirty)
}

#[test]
fn pipes_and_pits() {
    let (mut app, i) = app();
    let before = drawing(&app, i);
    let file = folder("pipes").join("drain.txt");
    let line = format!(
        r#"CONFORMDRAINAGE LAYER stw GROUP "Pipe shots" PITS "Design pits" PITSHOTS "Pit shots" PLAN 50 ABOVE 10 BELOW 10 GRADE 0.5 SEARCH 1 BY "A. Surveyor" FILE "{}""#,
        file.display()
    );
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    let said = log(&app);
    assert!(said.contains("CONFORMDRAINAGE: 5 pipe shot(s): 3 OK, 1 not OK, 1 past the ends of their pipe; 0 not near a pipe."), "{said}");
    assert!(said.contains("CONFORMDRAINAGE: 3 pit row(s): 1 OK, 2 not OK."), "{said}");
    assert_eq!(drawing(&app, i), before, "the drawing is left as it was");

    let report = std::fs::read_to_string(&file).unwrap();
    for expected in [
        "Drainage conformance report: pipes",
        "Design pipes    : layer STW (2 pipes)",
        "Points          : Pipe shots (5 shots listed)",
        "Reported by     : A. Surveyor",
        "Drainage conformance report: pits",
        "Design pits     : Design pits",
        "0 design pit(s) with no shot and 1 shot(s) with no design pit.",
    ] {
        assert!(report.contains(expected), "missing {expected:?} in\n{report}");
    }
    let csv = std::fs::read_to_string(file.with_extension("csv")).unwrap();
    let lines: Vec<&str> = csv.lines().collect();
    assert_eq!(
        lines,
        [
            "Pipe,Point,Chainage,Easting,Northing,Offset (mm),Measured,Design,Diff (mm),Grade %,Design %,Result",
            "# pipe line 1: 20.000 m long; design grade +1.00 %",
            "line 1,1,2.000,500002.000,6000000.030,-30.0,9.985,9.980,+5.0,,,OK",
            "line 1,2,6.000,500006.000,6000000.000,0.0,9.930,9.940,-10.0,+1.37,+1.00,OK",
            "line 1,3,10.000,500010.000,5999999.930,+70.0,9.930,9.900,+30.0,0.00,+1.00,OFF LINE HIGH FLAT",
            "# pipe 3D polyline 2: 10.000 m long; design grade +1.00 %",
            "3D polyline 2,4,5.000,500020.020,6000005.000,+20.0,9.730,9.730,0.0,,,OK",
            "3D polyline 2,5,10.500,500020.000,6000010.500,,9.600,,,,,PAST END",
        ]
        .iter()
        .map(|l| l.replace("line 1", &format!("line {}", pipe_hex(&app, i, 0))).replace("polyline 2", &format!("polyline {}", pipe_hex(&app, i, 1))))
        .collect::<Vec<_>>()
    );
    let pits = std::fs::read_to_string(file.with_file_name("drain pits.csv")).unwrap();
    let lines: Vec<&str> = pits.lines().collect();
    assert_eq!(
        lines,
        [
            "Design pit,As-built,Easting,Northing,dE (mm),dN (mm),Dist (mm),Measured,Design,dZ (mm),Result",
            "101,201,500000.030,5999999.960,+30.0,-40.0,50.0,11.008,11.000,+8.0,OK",
            "102,202,500020.100,6000000.000,+100.0,0.0,100.0,10.800,10.800,0.0,OFF",
            ",203,500040.000,6000000.000,,,,10.000,,,NO DESIGN",
        ]
    );
    assert_eq!((app.prefs.conform_drainage_plan_mm, app.prefs.conform_drainage_grade), (50.0, 0.5));
}

/// Design pits as points on one layer; as-built pits on another, a COGO
/// point (field shot 301) and a block insert. Worked by hand: design
/// point at (0, 0) 11.000 with 301 at (0.03, -0.04) 11.008: 50 mm, +8 mm,
/// OK; design point at (20, 0) 10.800 with the block at (20.1, 0) 10.800:
/// 100 mm, OFF.
#[test]
fn pits_by_layer() {
    let (mut app, i) = app();
    let doc = &mut app.tabs[i].scene.session.document;
    let mut design = Vec::new();
    for (x, y, z) in [(0.0, 0.0, 11.0), (20.0, 0.0, 10.8)] {
        let mut p = document::entities::Point::new();
        p.location = Vector3::new(E + x, N + y, z);
        p.common.layer = "PIT DESIGN".into();
        design.push(format!("{:X}", doc.add_entity(EntityType::Point(p)).unwrap().value()));
    }
    let _ = doc.layers.add(document::tables::Layer::new("PIT ASBUILT"));
    c3d::add_cogo_point(doc, Some(301), Vector3::new(E + 0.03, N - 0.04, 11.008), None, None, Some("PIT ASBUILT")).unwrap();
    let mut b = document::entities::Insert::new("PIT", Vector3::new(E + 20.1, N, 10.8));
    b.common.layer = "PIT ASBUILT".into();
    let built = ["301".to_string(), format!("PIT {:X}", doc.add_entity(EntityType::Insert(Box::new(b))).unwrap().value())];
    let file = folder("pitlayers").join("drain.txt");
    let line = format!(
        r#"CONFORMDRAINAGE LAYER STW GROUP "Pipe shots" PITSLAYER "pit design" PITSHOTSLAYER "PIT ASBUILT" FILE "{}""#,
        file.display()
    );
    let _ = app.dispatch_command(&line);
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    assert!(log(&app).contains("CONFORMDRAINAGE: 2 pit row(s): 1 OK, 1 not OK."), "{}", log(&app));
    let report = std::fs::read_to_string(&file).unwrap();
    assert!(report.contains("Design pits     : Layer PIT DESIGN"), "{report}");
    assert!(report.contains("As-built pits   : Layer PIT ASBUILT"), "{report}");
    let pits = std::fs::read_to_string(file.with_file_name("drain pits.csv")).unwrap();
    let lines: Vec<&str> = pits.lines().collect();
    assert_eq!(
        lines[1..],
        [
            format!("{},{},500000.030,5999999.960,+30.0,-40.0,50.0,11.008,11.000,+8.0,OK", design[0], built[0]),
            format!("{},{},500020.100,6000000.000,+100.0,0.0,100.0,10.800,10.800,0.0,OFF", design[1], built[1]),
        ]
    );

    // The dialog lists both layers for the pits.
    let _ = start_conformdrainage(&mut app, "CONFORMDRAINAGE", i);
    if crate::sys::file_dia() {
        let state = app.dialogs.conform_drainage_dialog.as_ref().unwrap();
        assert!(state.pit_layers.contains(&("PIT ASBUILT".to_string(), 2)), "{:?}", state.pit_layers);
        assert!(state.pit_layers.contains(&("PIT DESIGN".to_string(), 2)), "{:?}", state.pit_layers);
    }
}

/// The handle (hex) of the `k`th entity on layer STW.
fn pipe_hex(app: &OpenCADStudio, i: usize, k: usize) -> String {
    let doc = &app.tabs[i].scene.session.document;
    let e = doc.entities().filter(|e| e.common().layer == "STW").nth(k).unwrap();
    format!("{:X}", e.common().handle.value())
}

#[test]
fn bad_names_say_so() {
    let (mut app, i) = app();
    let file = folder("bad").join("x.txt");
    for (line, says) in [
        (format!(r#"CONFORMDRAINAGE LAYER Nope FILE "{}""#, file.display()), "no line, 3D polyline or feature line on layer \"Nope\""),
        (format!(r#"CONFORMDRAINAGE LAYER STW GROUP Nope FILE "{}""#, file.display()), "no point group named \"Nope\""),
        (format!(r#"CONFORMDRAINAGE LAYER STW PITS Nope PITSHOTS "Pit shots" FILE "{}""#, file.display()), "no point group named \"Nope\""),
        (format!(r#"CONFORMDRAINAGE LAYER STW PITSLAYER Nope PITSHOTS "Pit shots" FILE "{}""#, file.display()), "no COGO point, point or block on layer \"Nope\""),
        ("CONFORMDRAINAGE LAYER STW".to_string(), "save the drawing first"),
        ("CONFORMDRAINAGE GRADE x".to_string(), "needs a number"),
        (format!(r#"CONFORMDRAINAGE PLAN 50 FILE "{}""#, file.display()), "name the design pipes' layer"),
    ] {
        app.command_line.last_error = None;
        let _ = start_conformdrainage(&mut app, &line, i);
        let error = app.command_line.last_error.clone().unwrap_or_default();
        assert!(error.contains(says), "{line}: {error}");
    }
    assert!(!file.exists());
}

/// Bare, the command opens its dialog with the drawing's layers and the
/// remembered values; OK runs the line it makes.
#[test]
fn the_dialog_runs_the_command() {
    let (mut app, i) = app();
    let _ = start_conformdrainage(&mut app, "CONFORMDRAINAGE", i);
    if !crate::sys::file_dia() {
        return;
    }
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::ConformDrainage));
    let state = app.dialogs.conform_drainage_dialog.as_mut().expect("the dialog's state");
    assert_eq!(state.layers, [("0".to_string(), 1), ("STW".to_string(), 2)]);
    assert_eq!(
        (state.plan.as_str(), state.above.as_str(), state.below.as_str(), state.grade.as_str(), state.search.as_str()),
        ("50", "10", "10", "0.5", "1")
    );
    let file = folder("dialog").join("d.txt");
    state.file = file.to_string_lossy().into_owned();
    use crate::ui::window::conform_drainage::ConformDrainageMsg;
    let _ = app.update(Message::ConformDrainage(ConformDrainageMsg::Layer("STW (2)".into())));
    let _ = app.update(Message::ConformDrainage(ConformDrainageMsg::Points("Pipe shots".into())));
    let _ = app.update(Message::ConformDrainage(ConformDrainageMsg::Plan("75".into())));
    let _ = app.update(Message::ConformDrainage(ConformDrainageMsg::Ok));
    assert_eq!(app.command_line.last_error, None, "{}", log(&app));
    assert!(app.dialogs.conform_drainage_dialog.is_none());
    let report = std::fs::read_to_string(&file).unwrap();
    assert!(report.contains("75.0 mm either side of the line"), "{report}");
    // 70 mm off is inside 75 now; still high and flat.
    assert!(report.contains("HIGH FLAT\n"), "{report}");
    assert!(!report.contains("OFF LINE"), "{report}");
    assert!(!file.with_file_name("d pits.csv").exists(), "no pits asked for");
    assert_eq!(app.prefs.conform_drainage_plan_mm, 75.0);
}
