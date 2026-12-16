//! Named parameters read unit names and show their values in the drawing's
//! units, on the command line, in Properties and in the Named Parameters
//! dialog.
use super::OpenCADStudio;
use crate::scene::model::object::PropValue;
use crate::scene::named_parameters::DrivingValue;
use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef, ParametricScope};
use crate::ui::message::Message;
use crate::ui::window::named_parameters::{NamedParametersMsg, ParamField};
use document::{EntityType, Handle};

/// A drawing in the given INSUNITS and LUNITS with a 10 long line that the
/// parameter `d1` drives.
fn drawing(insunits: i16, lunits: i16) -> (OpenCADStudio, usize, Handle) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,0"}"#);
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    let header = &mut scene.session.document.header;
    header.insertion_units = insunits;
    header.linear_unit_format = lunits;
    header.linear_unit_precision = 4;
    let line = scene
        .session
        .document
        .entities()
        .find(|entity| matches!(entity, EntityType::Line(_)))
        .map(|entity| entity.common().handle)
        .expect("the line");
    scene.named_parameters_mut().set("d1", "10").unwrap();
    scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Distance,
            vec![ParametricRef::point(line, 0), ParametricRef::point(line, 1)],
            Some(DrivingValue::Named("d1".to_string())),
        );
    // Any message makes the drawing's units the ones that are read and shown.
    let _ = app.update(Message::CommandInput(String::new()));
    (app, i, line)
}

fn source(app: &OpenCADStudio, i: usize, name: &str) -> Option<String> {
    let table = app.tabs[i].scene.named_parameters();
    table.get(name).map(|parameter| parameter.source.clone())
}

fn length(app: &OpenCADStudio, i: usize, line: Handle) -> f64 {
    match app.tabs[i].scene.session.document.get_entity(line) {
        Some(EntityType::Line(line)) => {
            (line.end.x - line.start.x).hypot(line.end.y - line.start.y)
        }
        other => panic!("the line is in the drawing, found {other:?}"),
    }
}

/// The value the Parameters section of Properties shows for `name`.
fn shown_in_properties(app: &mut OpenCADStudio, i: usize, name: &str) -> String {
    app.refresh_properties();
    app.tabs[i]
        .properties
        .sections
        .iter()
        .flat_map(|section| &section.props)
        .find_map(|property| match &property.value {
            PropValue::ParamRow {
                name: row,
                resolved,
                ..
            } if row == name => Some(resolved.clone().expect("a value")),
            _ => None,
        })
        .expect("the parameter's row")
}

#[test]
fn the_command_line_reads_units_into_a_formula() {
    let (mut app, i, line) = drawing(4, 2);
    let _ = app.dispatch_command("-PARAMETERS NEW width 2m + 5cm");
    assert_eq!(source(&app, i, "width").as_deref(), Some("2000 + 50"));
    let _ = app.dispatch_command("-PARAMETERS SET d1 width + 1in");
    assert_eq!(source(&app, i, "d1").as_deref(), Some("width + 25.4"));
    assert!((length(&app, i, line) - 2075.4).abs() < 1.0e-6);
}

#[test]
fn a_leading_equals_sign_is_arithmetic_and_a_name_before_it_renames() {
    let (mut app, i, _) = drawing(4, 2);
    let _ = app.dispatch_command("-PARAMETERS SET d1 =2cm*3");
    assert_eq!(source(&app, i, "d1").as_deref(), Some("20*3"));
    let _ = app.dispatch_command("-PARAMETERS SET d1 reach=4cm");
    assert_eq!(source(&app, i, "d1"), None);
    assert_eq!(source(&app, i, "reach").as_deref(), Some("40"));
}

#[test]
fn values_show_in_the_units_of_an_architectural_drawing() {
    let (mut app, i, _) = drawing(1, 4);
    let _ = app.dispatch_command("-PARAMETERS NEW width 5'-9\"");
    let _ = app.dispatch_command("-PARAMETERS NEW count 3");
    let _ = app.dispatch_command("-PARAMETERS SET d1 width*2");
    assert_eq!(source(&app, i, "width").as_deref(), Some("69"));
    let _ = app.dispatch_command("-PARAMETERS LIST");
    let listed = app.command_line.history_plain_text();
    for value in ["Value: 5'-9\"", "Value: 11'-6\"", "Value: 3.0000"] {
        assert!(listed.contains(value), "{value} in {listed}");
    }
    assert_eq!(shown_in_properties(&mut app, i, "width"), "5'-9\"");
    assert_eq!(shown_in_properties(&mut app, i, "d1"), "11'-6\"");
    assert_eq!(shown_in_properties(&mut app, i, "count"), "3.0000");
}

#[test]
fn a_length_refuses_an_angle_and_keeps_its_formula() {
    let (mut app, i, line) = drawing(4, 2);
    let _ = app.dispatch_command("-PARAMETERS SET d1 30deg");
    assert_eq!(source(&app, i, "d1").as_deref(), Some("10"));
    assert!((length(&app, i, line) - 10.0).abs() < 1.0e-9);
    assert!(app
        .command_line
        .history_plain_text()
        .contains("expected a length, found an angle"));
}

#[test]
fn an_angle_reads_and_shows_the_drawings_angle_unit() {
    let (mut app, i, _) = drawing(4, 2);
    let header = &mut app.tabs[i].scene.session.document.header;
    header.angular_unit_format = 2;
    header.angular_unit_precision = 0;
    app.tabs[i]
        .scene
        .parametric_constraint_set_mut(ParametricScope::ModelSpace)
        .add(
            ConstraintKind::Angle,
            Vec::new(),
            Some(DrivingValue::Named("ang1".to_string())),
        );
    let _ = app.update(Message::CommandInput(String::new()));
    let _ = app.dispatch_command("-PARAMETERS NEW ang1 50");
    assert_eq!(source(&app, i, "ang1").as_deref(), Some("45"));
    // Typed, so in gradians, also when it is the text of the formula now.
    let _ = app.dispatch_command("-PARAMETERS SET ang1 45");
    assert_eq!(source(&app, i, "ang1").as_deref(), Some("40.5"));
    let _ = app.dispatch_command("-PARAMETERS SET ang1 50g");
    assert_eq!(shown_in_properties(&mut app, i, "ang1"), "50g");
}

#[test]
fn the_dialog_applies_a_formula_with_units() {
    let (mut app, i, line) = drawing(4, 2);
    let _ = app.update(Message::NamedParameters(NamedParametersMsg::Open));
    let _ = app.update(Message::NamedParameters(NamedParametersMsg::Input {
        idx: 0,
        field: ParamField::Formula,
        value: "3cm".to_string(),
    }));
    let _ = app.update(Message::NamedParameters(NamedParametersMsg::Apply));
    assert_eq!(source(&app, i, "d1").as_deref(), Some("30"));
    assert_eq!(app.named_parameter_editor_rows[0].formula, "30");
    assert!((length(&app, i, line) - 30.0).abs() < 1.0e-6);
}

#[test]
fn the_command_line_shows_every_place_and_properties_follows_dimzin() {
    let (mut app, i, _) = drawing(4, 2);
    let header = &mut app.tabs[i].scene.session.document.header;
    header.dim_zero_suppression = 8;
    let _ = app.update(Message::CommandInput(String::new()));
    let _ = app.dispatch_command("-PARAMETERS LIST");
    let listed = app.command_line.history_plain_text();
    assert!(listed.contains("Value: 10.0000"), "{listed}");
    assert_eq!(shown_in_properties(&mut app, i, "d1"), "10");
}
