//! Shapes made from a spline-fit polyline follow the drawn curve, not the
//! control frame stored beside it.

use super::super::*;

/// The number after `label` in what `command` reports.
fn reported(app: &mut OpenCADStudio, command: &str, label: &str) -> f64 {
    let from = app.command_line.history.len();
    let _ = app.run_command_line(command);
    let text: String = app.command_line.history[from..]
        .iter()
        .map(|entry| format!("{}\n", entry.text))
        .collect::<String>()
        .replace(['\u{2068}', '\u{2069}'], "");
    let rest = text.split(label).nth(1).unwrap_or_else(|| panic!("{command}: {text}"));
    let digits: String =
        rest.trim_start().chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    digits.parse().unwrap_or_else(|_| panic!("{command}: {text}"))
}

/// A square of side 10 smoothed to a closed curve.
fn smoothed(draw: &str) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line(draw);
    let _ = app.run_command_line(r#"PEDIT L S """#);
    assert!(app.command_line.last_error.is_none(), "{:?}", app.command_line.last_error);
    app
}

#[test]
fn a_spline_fit_polyline_bounds_its_curve_and_not_its_frame() {
    for draw in ["PLINE 0,0 10,0 10,10 0,10 C", "3DPOLY 0,0,0 10,0,0 10,10,0 0,10,0 C"] {
        // The curve encloses about two thirds of the square.
        let curve = 67.3;
        let near = |value: f64, wanted: f64| (value - wanted).abs() < wanted * 0.01;

        let mut app = smoothed(draw);
        let area = reported(&mut app, "AREA O L", "Area =");
        assert!(near(area, curve), "{draw}: AREA {area}");

        let _ = app.run_command_line(r#"REGION L """#);
        let area = reported(&mut app, r#"LIST L """#, "Area=");
        assert!(near(area, curve), "{draw}: REGION {area}");

        let mut app = smoothed(draw);
        let _ = app.run_command_line(r#"EXTRUDE L "" 5"#);
        let volume = reported(&mut app, r#"MASSPROP L """#, "Volume=");
        assert!(near(volume, curve * 5.0), "{draw}: EXTRUDE {volume}");

        // Around the line x = 20 the centre of area travels 2π·15.
        let mut app = smoothed(draw);
        let _ = app.run_command_line(r#"REVOLVE L "" 20,0 20,10 """#);
        let volume = reported(&mut app, r#"MASSPROP L """#, "Volume=");
        let wanted = curve * std::f64::consts::TAU * 15.0;
        assert!(near(volume, wanted), "{draw}: REVOLVE {volume}");
    }
}
