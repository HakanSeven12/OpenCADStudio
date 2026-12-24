//! HELIX with its values typed into the dynamic input box at the cursor.

use super::*;
use crate::command::StepInput;
use crate::ui::command_line::CommandLineMsg;
use document::entities::Helix;
use document::EntityType;
use glam::DVec3;

const CENTER: DVec3 = DVec3::new(50.0, -20.0, -236.0);

/// HELIX at `CENTER` with `entries` typed at the prompts, the cursor at `cursor` all along.
fn helix_typed(entries: &[&str], cursor: DVec3) -> Helix {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.prefs.dyn_input = true;
    let i = app.active_tab;
    let _ = app.run_command_line("HELIX");
    let _ = app.feed_command(StepInput::Point(CENTER));
    app.point_input.last_point = Some(CENTER);
    for entry in entries {
        app.tabs[i].last_cursor_world = cursor;
        app.sync_dyn_fields();
        for c in entry.chars() {
            let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar(c.to_string())));
        }
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    }
    let document = &app.tabs[i].scene.session.document;
    let helix = document.entities().find_map(|e| match e {
        EntityType::Helix(helix) => Some((**helix).clone()),
        _ => None,
    });
    helix.unwrap_or_else(|| panic!("no helix: {}", app.command_line.history_plain_text()))
}

fn sizes(helix: &Helix) -> [f64; 4] {
    let (base, start) = (helix.axis_base_point, helix.start_point);
    let radius = DVec3::new(start.x - base.x, start.y - base.y, start.z - base.z).length();
    [radius, helix.radius, helix.turns * helix.turn_height, helix.turns]
}

#[test]
fn typed_radii_and_height_are_measured_from_the_centre() {
    let cases: [(&[&str], [f64; 4]); 3] = [
        (&["300", "300", "T", "1.1", "2836"], [300.0, 300.0, 2836.0, 1.1]),
        (&["300", "450", "T", "2", "120"], [300.0, 450.0, 120.0, 2.0]),
        (&["D", "600", "D", "900", "T", "2", "120"], [300.0, 450.0, 120.0, 2.0]),
    ];
    // Inside the radius, past it, on the other side, on the centre: it makes no difference.
    let cursors = [[60.0, -20.0], [900.0, 400.0], [-700.0, -20.0], [50.0, -20.0]];
    for (entries, expected) in cases {
        for [x, y] in cursors {
            let got = sizes(&helix_typed(entries, DVec3::new(x, y, 0.0)));
            for (got, expected) in got.iter().zip(expected) {
                assert!((got - expected).abs() < 1e-9, "{entries:?}, cursor {x},{y}: {got}, not {expected}");
            }
        }
    }
}

#[test]
fn the_box_measures_from_the_centre_while_a_value_is_typed() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    app.prefs.dyn_input = true;
    let i = app.active_tab;
    let _ = app.run_command_line("HELIX");
    let _ = app.feed_command(StepInput::Point(CENTER));
    // The base radius is picked, so the last point is on the base circle.
    let picked = CENTER + DVec3::X * 300.0;
    let _ = app.feed_command(StepInput::Point(picked));
    app.point_input.last_point = Some(picked);
    app.tabs[i].last_cursor_world = CENTER + DVec3::X * 1000.0;
    app.sync_dyn_fields();
    let _ = app.update(Message::CommandLine(CommandLineMsg::AppendChar("4".into())));
    assert_eq!(app.dyn_resolve_point(), Some(CENTER + DVec3::X * 4.0));
}
