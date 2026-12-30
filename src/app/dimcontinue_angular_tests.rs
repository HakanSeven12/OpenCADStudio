//! DIMCONTINUE straight after an angular dimension.

use super::OpenCADStudio;
use document::entities::Dimension;
use document::EntityType;

/// Handles of the drawing's lines, oldest first.
fn drawn_lines(app: &OpenCADStudio) -> Vec<u64> {
    let mut all: Vec<_> = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Line(line) => Some(line.common.handle.value()),
            _ => None,
        })
        .collect();
    all.sort_unstable();
    all
}

/// The angles of the drawing's angular dimensions in degrees, oldest first.
fn angles(lines: &[&str]) -> Vec<f64> {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        // `{0}` and `{1}` name the first and the second line.
        let mut line = line.to_string();
        for (at, handle) in drawn_lines(&app).into_iter().enumerate() {
            line = line.replace(&format!("{{{at}}}"), &format!("{handle:X}"));
        }
        let _ = app.run_command_line(&line);
    }
    let mut all: Vec<_> = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Dimension(d) => match &**d {
                Dimension::Angular2Ln(a) => {
                    Some((a.base.common.handle.value(), a.measurement_radians().to_degrees()))
                }
                Dimension::Angular3Pt(a) => {
                    Some((a.base.common.handle.value(), a.measurement_radians().to_degrees()))
                }
                _ => None,
            },
            _ => None,
        })
        .collect();
    all.sort_by_key(|(handle, _)| *handle);
    all.into_iter().map(|(_, angle)| angle).collect()
}

#[test]
fn an_angle_continues_from_its_second_line() {
    // 0 to 30 degrees, on to 90, then on to 135: once in one command and once
    // with DIMCONTINUE started again.
    let two_lines = ["LINE 0,0 10,0 \"\"", "LINE 0,0 8.660254037844387,5 \"\"", "DIMANGULAR {0} {1} 6,1"];
    let vertex = ["ZOOM W -20,-20 20,20", "DIMANGULAR \"\" 0,0 10,0 8.660254037844387,5 6,1"];
    let again: &[&str] = &["DIMCONTINUE 0,10 \"\" \"\"", "DIMCONTINUE -10,10 \"\" \"\""];
    let at_once: &[&str] = &["DIMCONTINUE 0,10 -10,10 \"\" \"\""];
    for start in [&two_lines[..], &vertex[..]] {
        for go_on in [again, at_once] {
            let found = angles(&[start, go_on].concat());
            assert_eq!(found.len(), 3, "{start:?} {go_on:?}: {found:?}");
            for (angle, wanted) in found.iter().zip([30.0, 60.0, 45.0]) {
                assert!((angle - wanted).abs() < 1e-6, "{start:?} {go_on:?}: {found:?}");
            }
        }
    }
}
