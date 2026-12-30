//! POWERDIM: a dimension placed, locked at an even distance, toleranced, and
//! the ones in its way stepping aside.

use super::OpenCADStudio;
use crate::command::StepInput;
use document::entities::Dimension;
use document::EntityType;
use glam::DVec3;

fn app(lines: &[&str]) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for line in lines {
        let _ = app.run_command_line(line);
    }
    app
}

fn feed(app: &mut OpenCADStudio, text: &str) {
    let _ = app.feed_command(StepInput::Text(text.into()));
}

fn point(app: &mut OpenCADStudio, x: f64, y: f64) {
    let _ = app.feed_command(StepInput::Point(DVec3::new(x, y, 0.0)));
}

/// A click where the preview was drawn, as the pointer gives it.
fn click(app: &mut OpenCADStudio, x: f64, y: f64) {
    let i = app.active_tab;
    let _ = app.dimension_preview_wires(i, DVec3::new(x, y, 0.0));
    point(app, x, y);
}

fn pick(app: &mut OpenCADStudio, handle: document::Handle, x: f64, y: f64) {
    let _ = app.feed_command(StepInput::EntityPick(handle, DVec3::new(x, y, 0.0)));
}

/// Height of the line and text of each linear dimension, in drawing order.
fn dimensions(app: &OpenCADStudio) -> Vec<(f64, String)> {
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .entities()
        .filter_map(|entity| match entity {
            EntityType::Dimension(dimension) => {
                let y = match &**dimension {
                    Dimension::Linear(d) => d.definition_point.y,
                    _ => f64::NAN,
                };
                Some((y, dimension.base().user_text.clone().unwrap_or_default()))
            }
            _ => None,
        })
        .collect()
}

fn handles(app: &OpenCADStudio) -> Vec<document::Handle> {
    let document = &app.tabs[app.active_tab].scene.session.document;
    document.entities().map(|entity| entity.common().handle).collect()
}

fn running(app: &OpenCADStudio) -> bool {
    app.tabs[app.active_tab].active_cmd.is_some()
}

#[test]
fn a_placed_dimension_locks_and_takes_a_tolerance() {
    let mut app = app(&["DIMDLI 10", "POWERDIM"]);
    point(&mut app, 0.0, 0.0);
    point(&mut app, 25.0, 0.0);
    click(&mut app, 12.0, 11.5);
    assert_eq!(dimensions(&app), [(10.0, String::new())]);
    feed(&mut app, "H7");
    assert_eq!(dimensions(&app)[0].1, "<>H7{\\H0.7x;\\S+0.021^0;}");
    feed(&mut app, "ZONE");
    feed(&mut app, "PREFIX");
    feed(&mut app, "2 x ");
    assert_eq!(dimensions(&app)[0].1.trim_start(), "2 x <>H7");
    feed(&mut app, "+0.2/-0.1");
    assert_eq!(dimensions(&app)[0].1, "2 x <>{\\H0.7x;\\S+0.2^-0.1;}");
    feed(&mut app, "CLEAR");
    assert_eq!(dimensions(&app)[0].1, "");
    // Enter lets go of the dimension, asks for an object, then ends.
    for left in [true, true, false] {
        let _ = app.feed_command(StepInput::Enter);
        assert_eq!(running(&app), left);
    }
}

/// The cursor chooses the kind for a slanted line: above it horizontal,
/// beside it vertical, along it aligned (#6371).
#[test]
fn the_place_of_the_line_chooses_horizontal_vertical_or_aligned() {
    let kind = |app: &OpenCADStudio| {
        let document = &app.tabs[app.active_tab].scene.session.document;
        let made = document.entities().find_map(crate::entities::dimension::as_dimension).cloned();
        match made.expect("a dimension") {
            Dimension::Linear(d) => if d.rotation.abs() < 1e-9 { "horizontal" } else { "vertical" },
            Dimension::Aligned(_) => "aligned",
            _ => "another",
        }
    };
    let slope = ([0.0, 0.0], [70.0, 40.0]);
    let shallow = ([0.0, 0.0], [70.0, 4.0]);
    for ((from, to), at, wanted) in [
        (slope, [33.0, 58.0], "horizontal"),
        (slope, [33.0, -20.0], "horizontal"),
        (slope, [-16.0, 20.0], "vertical"),
        (slope, [90.0, 20.0], "vertical"),
        (slope, [48.0, 6.0], "aligned"),
        (slope, [72.0, -12.0], "aligned"),
        (shallow, [35.0, 20.0], "aligned"),
        (shallow, [90.0, 2.0], "vertical"),
    ] {
        for picked in [false, true] {
            let mut app = app(&["DIMDLI 10", &format!("LINE {},{} {},{} ", from[0], from[1], to[0], to[1]), "POWERDIM"]);
            if picked {
                let line = handles(&app)[0];
                pick(&mut app, line, to[0] / 2.0, to[1] / 2.0);
            } else {
                point(&mut app, from[0], from[1]);
                point(&mut app, to[0], to[1]);
            }
            click(&mut app, at[0], at[1]);
            assert_eq!(kind(&app), wanted, "{to:?} at {at:?}, picked {picked}");
        }
    }
    let mut app = app(&["POWERDIM"]);
    point(&mut app, 0.0, 0.0);
    point(&mut app, 70.0, 40.0);
    feed(&mut app, "ALIGNED");
    point(&mut app, 33.0, 58.0);
    assert_eq!(kind(&app), "aligned");
}

#[test]
fn a_typed_place_is_taken_as_typed() {
    let mut app = app(&["DIMDLI 10", "POWERDIM"]);
    for (x, y) in [(0.0, 0.0), (25.0, 0.0), (12.0, 11.5)] {
        point(&mut app, x, y);
    }
    assert_eq!(dimensions(&app)[0].0, 11.5);
}

#[test]
fn dimensions_in_the_way_step_outwards_in_the_same_undo_step() {
    let mut app = app(&["DIMDLI 10", "POWERDIM"]);
    for (n, y) in [20.0, 10.0, 10.0].into_iter().enumerate() {
        // The last one in a run of its own: undo takes back a whole run.
        if n == 2 {
            let _ = app.feed_command(StepInput::Escape);
            let _ = app.dispatch_command("POWERDIM");
        }
        point(&mut app, 0.0, 0.0);
        point(&mut app, 25.0, 0.0);
        click(&mut app, 12.0, y);
    }
    let heights = |app: &OpenCADStudio| dimensions(app).iter().map(|d| d.0).collect::<Vec<_>>();
    assert_eq!(heights(&app), [30.0, 20.0, 10.0]);
    let _ = app.feed_command(StepInput::Escape);
    app.undo_active_tab();
    assert_eq!(heights(&app), [20.0, 10.0]);
}

#[test]
fn a_chamfer_reads_its_length_and_angle_and_a_picked_dimension_is_edited() {
    let mut app = app(&["LINE 0,0 20,0 ", "LINE 20,0 22,2 ", "POWERDIM"]);
    let objects = handles(&app);
    feed(&mut app, "CHAMFER");
    pick(&mut app, objects[1], 21.0, 1.0);
    pick(&mut app, objects[0], 10.0, 0.0);
    point(&mut app, 21.0, -10.0);
    assert_eq!(dimensions(&app)[0].1, "<> x 45%%d");
    let _ = app.feed_command(StepInput::Enter);
    let dimension = *handles(&app).last().unwrap();
    pick(&mut app, dimension, 21.0, -10.0);
    feed(&mut app, "SUFFIX");
    feed(&mut app, " (2x)");
    assert_eq!(dimensions(&app)[0].1.trim_end(), "<> x 45%%d (2x)");
}

#[test]
fn the_ribbon_tab_answers_the_running_command() {
    let mut app = app(&["POWERDIM"]);
    app.sync_power_dim_ribbon();
    assert_eq!(app.ribbon.tab_state("power_dim"), ("power_dim", true));
    point(&mut app, 0.0, 0.0);
    point(&mut app, 25.0, 0.0);
    point(&mut app, 12.0, 10.0);
    let _ = app.dispatch_command("_POWERDIMTAB H7/g6");
    assert_eq!(dimensions(&app)[0].1, "<>H7/g6");
    let _ = app.dispatch_command("_POWERDIMTAB OK");
    assert!(!running(&app));
    app.sync_power_dim_ribbon();
    assert!(!app.ribbon.tab_state("power_dim").1);
}
