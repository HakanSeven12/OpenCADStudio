//! INSUNITSDEFSOURCE and INSUNITSDEFTARGET: per-user settings that give a
//! side with INSUNITS 0 its units when a block is placed. Set at the command
//! line or in Options, kept in the profile, used by -INSERT.
use super::{Message, OpenCADStudio};
use crate::modules::draw::defaults;
use crate::ui::window::options::OptionsMsg;
use document::types::Vector3;
use document::EntityType;

const UNITLESS: i16 = 0;
const INCHES: i16 = 1;
const MILLIMETERS: i16 = 4;
const METERS: i16 = 6;

/// A drawing with INSUNITS `drawing_units` holding PART, a line from 0,0 to
/// 10,0 in a block whose units are `block_units`.
fn drawing(drawing_units: i16, block_units: i16) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = drawing_units;
    app.tabs[i].scene.define_block_raw(
        "PART",
        Vector3::ZERO,
        vec![EntityType::Line(document::entities::Line::from_points(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
        ))],
    );
    app.tabs[i]
        .scene
        .session
        .document
        .block_records
        .get_mut("PART")
        .expect("the block is defined")
        .units = block_units;
    app
}

/// The X scale of PART placed at 0,0 with -INSERT.
fn placed_scale(app: &mut OpenCADStudio) -> f64 {
    let _ = app.run_command_line("-INSERT PART 0,0 1 1 0");
    let i = app.active_tab;
    app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Insert(insert) if insert.block_name == "PART" => Some(insert.x_scale()),
            _ => None,
        })
        .expect("a reference of PART was placed")
}

#[test]
fn by_default_a_unitless_block_keeps_its_size() {
    let mut app = drawing(MILLIMETERS, UNITLESS);
    assert!((placed_scale(&mut app) - 1.0).abs() < 1e-9);
}

#[test]
fn a_unitless_block_takes_insunitsdefsource() {
    let mut app = drawing(MILLIMETERS, UNITLESS);
    let _ = app.dispatch_command("INSUNITSDEFSOURCE 1");
    assert_eq!(app.prefs.insunits_def_source, INCHES);
    let scale = placed_scale(&mut app);
    assert!((scale - 25.4).abs() < 1e-9, "scale {scale}");
}

#[test]
fn a_unitless_drawing_takes_insunitsdeftarget() {
    let mut app = drawing(UNITLESS, METERS);
    let _ = app.dispatch_command("INSUNITSDEFTARGET 4");
    assert_eq!(app.prefs.insunits_def_target, MILLIMETERS);
    let scale = placed_scale(&mut app);
    assert!((scale - 1000.0).abs() < 1e-9, "scale {scale}");
}

#[test]
fn setvar_refuses_a_code_with_no_size() {
    let mut app = drawing(MILLIMETERS, UNITLESS);
    let _ = app.dispatch_command("INSUNITSDEFSOURCE 6");
    let _ = app.dispatch_command("INSUNITSDEFSOURCE 25");
    let _ = app.dispatch_command("INSUNITSDEFTARGET -1");
    assert_eq!(defaults::get_insunits_def_source(), METERS);
    assert_eq!(app.prefs.insunits_def_source, METERS);
    assert_eq!(defaults::get_insunits_def_target(), UNITLESS);
}

#[test]
fn options_sets_both_and_the_next_session_keeps_them() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.update(Message::Options(OptionsMsg::InsunitsDefSourceChanged(
        INCHES,
    )));
    let _ = app.update(Message::Options(OptionsMsg::InsunitsDefTargetChanged(
        MILLIMETERS,
    )));
    assert_eq!(defaults::get_insunits_def_source(), INCHES);
    assert_eq!(defaults::get_insunits_def_target(), MILLIMETERS);
    let saved = app
        .lifecycle
        .last_saved_config
        .clone()
        .expect("the change is saved")
        .settings;
    assert_eq!(
        (saved.insunits_def_source, saved.insunits_def_target),
        (INCHES, MILLIMETERS)
    );

    defaults::set_insunits_def_source(UNITLESS);
    defaults::set_insunits_def_target(UNITLESS);
    let mut next = OpenCADStudio::new_for_test();
    next.apply_settings(&saved);
    assert_eq!(defaults::get_insunits_def_source(), INCHES);
    assert_eq!(defaults::get_insunits_def_target(), MILLIMETERS);
    assert_eq!(next.prefs.insunits_def_target, MILLIMETERS);
}
