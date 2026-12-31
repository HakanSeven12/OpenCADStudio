//! Clicks on a part of a block reference: the layer commands act on the layer
//! that shows the part (#6435), LAYDEL takes it too (#6436), and XLIST tells
//! what the part is (#6445).

use super::*;
use crate::ui::messages::ViewportMsg;
use crate::command::StepInput;
use document::entities::{Insert, Line};
use document::tables::{BlockRecord, Layer};
use document::types::Vector3;
use document::EntityType;

/// A block `Part` on the layer HOLDER, with a line on 0 at y 30 and one on
/// DOOR at y 50; seen whole in an 800 by 600 view.
fn app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (800.0, 600.0);
    app.snapper.snap_enabled = false;
    app.snapper.snap3d_enabled = false;
    let document = &mut app.tabs[i].scene.session.document;
    for name in ["HOLDER", "DOOR"] {
        let mut layer = Layer::new(name);
        layer.handle = document.allocate_handle();
        document.layers.add(layer).unwrap();
    }
    let mut block = BlockRecord::new("Part");
    block.handle = document.allocate_handle();
    let owner = block.handle;
    document.block_records.add(block).unwrap();
    for (layer, y) in [("0", 30.0), ("DOOR", 50.0)] {
        let mut line = Line::from_points(Vector3::new(40.0, y, 0.0), Vector3::new(80.0, y, 0.0));
        line.common.layer = layer.into();
        line.common.owner_handle = owner;
        document.add_entity(EntityType::Line(line)).unwrap();
    }
    let mut insert = Insert::new("Part", Vector3::ZERO);
    insert.common.layer = "HOLDER".into();
    app.tabs[i].scene.add_entity(EntityType::Insert(Box::new(insert)));
    app.tabs[i].scene.view_state.camera.borrow_mut().fit_to_bounds_f64(
        glam::DVec3::new(35.0, 25.0, 0.0),
        glam::DVec3::new(85.0, 55.0, 0.0),
        800.0 / 600.0,
    );
    app
}

fn click(app: &mut OpenCADStudio, y: f64) {
    let i = app.active_tab;
    let tile = app.tabs[i].scene.active_model_tile_bounds(800.0, 600.0);
    let point = app.tabs[i]
        .scene
        .view_state
        .camera
        .borrow()
        .project(
            glam::DVec3::new(60.0, y, 0.0),
            iced::Rectangle::with_size(iced::Size::new(tile.width, tile.height)),
        )
        .unwrap();
    let at = Point::new(tile.x + point.x, tile.y + point.y);
    app.pointer_pulses.move_pass_due = None;
    let _ = app.update(Message::Viewport(ViewportMsg::Move(at)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(at)));
    let _ = app.update(Message::Viewport(ViewportMsg::LeftRelease));
}

fn layer(app: &OpenCADStudio, name: &str) -> Layer {
    app.tabs[app.active_tab].scene.session.document.layers.get(name).unwrap().clone()
}

/// Whether a command changed the layer.
type LayerCheck = fn(&Layer) -> bool;

#[test]
fn gathering_layer_commands_act_on_the_layer_that_shows_the_clicked_part() {
    let checks: [(&str, LayerCheck); 3] =
        [("LAYFRZ", |l| l.flags.frozen), ("LAYLCK", |l| l.flags.locked), ("LAYOFF", |l| l.flags.off)];
    for (command, changed) in checks {
        for (y, wanted, other) in [(50.0, "DOOR", "HOLDER"), (30.0, "HOLDER", "DOOR")] {
            let mut app = app();
            let _ = app.run_command_line(command);
            click(&mut app, y);
            let _ = app.feed_command(StepInput::Enter);
            assert!(changed(&layer(&app, wanted)), "{command} at y {y}");
            assert!(!changed(&layer(&app, other)), "{command} at y {y}");
        }
    }
}

/// The settings: the block's own layer instead, and no click is remembered
/// for a later command.
#[test]
fn the_block_selection_setting_gives_the_reference_its_own_layer() {
    let mut app = app();
    let _ = app.run_command_line("LAYFRZ");
    for word in ["SE", "NESTING", "BLOCK"] {
        let _ = app.feed_active_cmd(word);
    }
    assert_eq!(app.prefs.layer_pick_nesting, 1);
    click(&mut app, 50.0);
    let _ = app.feed_command(StepInput::Enter);
    assert!(layer(&app, "HOLDER").flags.frozen && !layer(&app, "DOOR").flags.frozen);
    assert!(app.selection_ui.clicked_parts.is_empty());
}

#[test]
fn laydel_takes_clicked_and_named_layers_and_asks_before_it_deletes() {
    let mut app = app();
    let i = app.active_tab;
    let names = |app: &OpenCADStudio| app.layer_names(i);
    let _ = app.run_command_line("LAYDEL");
    click(&mut app, 50.0);
    let _ = app.feed_active_cmd("U");
    let _ = app.feed_active_cmd("N");
    let _ = app.feed_active_cmd("door");
    let _ = app.feed_command(StepInput::Enter);
    assert!(names(&app).contains(&"DOOR".to_string()), "not before the answer");
    let _ = app.feed_active_cmd("Yes");
    assert!(!names(&app).contains(&"DOOR".to_string()));
    let on_door = |e: &EntityType| e.common().layer == "DOOR";
    assert!(!app.tabs[i].scene.session.document.entities().any(on_door));
    assert!(app.tabs[i].active_cmd.is_none());
}

#[test]
fn xlist_names_the_part_its_layer_and_its_block() {
    let mut app = app();
    let _ = app.run_command_line("XLIST");
    click(&mut app, 50.0);
    let text = app.command_line.history_plain_text();
    for line in ["Object: Line", "Layer: DOOR", "Block name: Part"] {
        assert!(text.to_lowercase().contains(&line.to_lowercase()), "{line}: {text}");
    }
    assert!(app.tabs[app.active_tab].active_cmd.is_none());
}
