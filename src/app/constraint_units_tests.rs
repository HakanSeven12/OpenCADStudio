//! Dimensional constraints read unit names, and show their values in the
//! drawing's units at the prompt, on the dimension and on the constraint mark.
use super::OpenCADStudio;
use crate::command::StepInput;
use crate::scene::parametric_constraints::{
    ConstraintId, ParametricConstraintSet, ParametricScope,
};
use crate::ui::message::Message;
use document::{EntityType, Handle};
use glam::DVec3;

/// A drawing in the given INSUNITS, LUNITS and AUNITS with the objects that
/// `commands` draw, in that order.
fn drawing(units: (i16, i16, i16), commands: &[&str]) -> (OpenCADStudio, usize, Vec<Handle>) {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    for command in commands {
        let _ = app.automation_op(&format!(r#"{{"op":"run","cmd":"{command}"}}"#));
    }
    let i = app.active_tab;
    let scene = &mut app.tabs[i].scene;
    scene.parametrics.constraint_name_format = 2;
    let header = &mut scene.session.document.header;
    (
        header.insertion_units,
        header.linear_unit_format,
        header.angular_unit_format,
    ) = units;
    header.linear_unit_precision = 4;
    header.angular_unit_precision = 0;
    let drawn = scene
        .session
        .document
        .entities()
        .filter(|e| matches!(e, EntityType::Line(_) | EntityType::Circle(_)))
        .map(|e| e.common().handle)
        .collect();
    // Any message makes the drawing's units the ones that are read and shown.
    let _ = app.update(Message::CommandInput(String::new()));
    (app, i, drawn)
}

/// DCLINEAR on a whole line, up to the value prompt.
fn linear_prompt(app: &mut OpenCADStudio, line: Handle) {
    let _ = app.dispatch_command("DCLINEAR");
    let _ = app.feed_command(StepInput::Enter);
    let _ = app.feed_command(StepInput::EntityPick(line, DVec3::new(5.0, 0.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(5.0, -5.0, 0.0)));
}

fn angular_prompt(app: &mut OpenCADStudio, lines: &[Handle]) {
    let _ = app.dispatch_command("DCANGULAR");
    let _ = app.feed_command(StepInput::EntityPick(lines[0], DVec3::new(25.0, 0.0, 0.0)));
    let _ = app.feed_command(StepInput::EntityPick(lines[1], DVec3::new(15.0, 15.0, 0.0)));
    let _ = app.feed_command(StepInput::Point(DVec3::new(40.0, 20.0, 0.0)));
}

fn prompt(app: &OpenCADStudio, i: usize) -> String {
    let command = app.tabs[i].active_cmd.as_ref();
    command.map(|c| c.prompt()).expect("the value prompt")
}

fn source(app: &OpenCADStudio, i: usize, name: &str) -> Option<String> {
    let table = app.tabs[i].scene.named_parameters();
    table.get(name).map(|parameter| parameter.source.clone())
}

fn set(app: &OpenCADStudio, i: usize) -> &ParametricConstraintSet {
    app.tabs[i]
        .scene
        .parametric_constraint_set(ParametricScope::ModelSpace)
        .expect("the constraint")
}

fn only_dimension(app: &OpenCADStudio, i: usize) -> (ConstraintId, Handle) {
    let (id, handle) = set(app, i).dimensions.iter().next().expect("a dimension");
    (*id, *handle)
}

/// What the constraint's dimension says.
fn label(app: &OpenCADStudio, i: usize) -> String {
    let (_, handle) = only_dimension(app, i);
    let entity = app.tabs[i].scene.session.document.get_entity(handle);
    let dimension = entity.and_then(crate::entities::dimension::as_dimension);
    let text = dimension.and_then(|d| d.base().user_text.clone());
    text.expect("the dimension's text")
}

#[test]
fn a_linear_constraint_reads_and_shows_feet_and_inches() {
    let (mut app, i, drawn) = drawing((1, 4, 0), &["LINE 0,0 18,0"]);
    linear_prompt(&mut app, drawn[0]);
    assert_eq!(
        prompt(&app, i),
        "DCLINEAR  Enter value or name and value <d1=1'-6\">:"
    );
    assert!(app
        .command_line
        .history_plain_text()
        .contains("Dimension text = 1'-6\""));
    let _ = app.feed_command(StepInput::Text("5'-9\"".into()));
    assert_eq!(source(&app, i, "d1").as_deref(), Some("69"));
    assert_eq!(label(&app, i), "d1=5'-9\"");
    // The double-click prompt shows what the dimension shows, and reads units.
    let (_, dimension) = only_dimension(&app, i);
    let command = app.dynamic_dimension_value_command(i, dimension).unwrap();
    assert_eq!(
        crate::command::CadCommand::prompt(&command),
        "DCVALUE  Enter value or name and value <d1=5'-9\">:"
    );
    let _ = app.dispatch_command("DCVALUE d1 2ft");
    assert_eq!(source(&app, i, "d1").as_deref(), Some("24"));
    assert_eq!(label(&app, i), "d1=2'");
}

#[test]
fn a_value_with_a_unit_moves_the_geometry_and_enter_keeps_the_exact_size() {
    let (mut app, i, drawn) = drawing((4, 2, 0), &["CIRCLE 0,0 12.34567"]);
    let place = |app: &mut OpenCADStudio| {
        let _ = app.dispatch_command("DCRADIUS");
        let _ = app.feed_command(StepInput::EntityPick(
            drawn[0],
            DVec3::new(12.34567, 0.0, 0.0),
        ));
        let _ = app.feed_command(StepInput::Point(DVec3::new(20.0, 20.0, 0.0)));
    };
    place(&mut app);
    assert_eq!(
        prompt(&app, i),
        "DCRADIUS  Enter value or name and value <rad1=12.3457>:"
    );
    let _ = app.feed_command(StepInput::Enter);
    assert_eq!(source(&app, i, "rad1").as_deref(), Some("12.34567"));

    let (mut app, i, drawn) = drawing((4, 2, 0), &["LINE 0,0 10,0"]);
    linear_prompt(&mut app, drawn[0]);
    let _ = app.feed_command(StepInput::Text("w=2cm + 1in".into()));
    assert_eq!(source(&app, i, "w").as_deref(), Some("20 + 25.4"));
    let Some(EntityType::Line(line)) = app.tabs[i].scene.session.document.get_entity(drawn[0])
    else {
        panic!("the line");
    };
    assert!((line.end.x - line.start.x - 45.4).abs() < 1.0e-6);
}

#[test]
fn a_unit_of_the_wrong_kind_keeps_the_prompt_open() {
    let (mut app, i, drawn) = drawing((4, 2, 0), &["LINE 0,0 10,0"]);
    linear_prompt(&mut app, drawn[0]);
    let _ = app.feed_command(StepInput::Text("30deg".into()));
    assert!(app
        .command_line
        .history_plain_text()
        .contains("expected a length, found an angle"));
    let _ = app.feed_command(StepInput::Text("=2cm*2".into()));
    assert_eq!(source(&app, i, "d1").as_deref(), Some("20*2"));
}

#[test]
fn an_angular_constraint_reads_and_shows_the_drawings_angle_unit() {
    let lines = ["LINE 0,0 50,0", "LINE 0,0 30,30"];
    // AUNITS 2: gradians.
    let (mut app, i, drawn) = drawing((4, 2, 2), &lines);
    angular_prompt(&mut app, &drawn);
    assert_eq!(
        prompt(&app, i),
        "DCANGULAR  Enter value or name and value <ang1=50g>:"
    );
    // The measured angle is 45 degrees, not 45 gradians.
    let _ = app.feed_command(StepInput::Enter);
    assert_eq!(source(&app, i, "ang1").as_deref(), Some("45"));
    assert_eq!(label(&app, i), "ang1=50g");
    let (_, dimension) = only_dimension(&app, i);
    let command = app.dynamic_dimension_value_command(i, dimension).unwrap();
    assert_eq!(
        crate::command::CadCommand::prompt(&command),
        "DCVALUE  Enter value or name and value <ang1=50g>:"
    );
    let _ = app.dispatch_command("DCVALUE ang1 100");
    assert_eq!(source(&app, i, "ang1").as_deref(), Some("90"));
    assert_eq!(label(&app, i), "ang1=100g");
}

#[test]
fn a_change_of_the_length_format_rewrites_the_constraints() {
    let (mut app, i, drawn) = drawing((1, 2, 0), &["LINE 0,0 18,0"]);
    linear_prompt(&mut app, drawn[0]);
    let _ = app.feed_command(StepInput::Enter);
    assert_eq!(label(&app, i), "d1=18");
    let _ = app.dispatch_command("LUNITS 4");
    assert_eq!(label(&app, i), "d1=1'-6\"");
    let _ = app.update(Message::StatusBar(
        crate::ui::messages::StatusBarMsg::SetLinearFormat(2),
    ));
    assert_eq!(label(&app, i), "d1=18");
    use crate::ui::window::drawing_units::{DrawingUnitsMsg, Field};
    for message in [
        DrawingUnitsMsg::OpenDrawingUnits,
        DrawingUnitsMsg::Field(Field::LinearFormat(4)),
        DrawingUnitsMsg::Apply,
    ] {
        let _ = app.update(Message::DrawingUnits(message));
    }
    assert_eq!(label(&app, i), "d1=1'-6\"");
}

#[test]
fn a_constraint_mark_shows_its_number_in_the_drawings_units() {
    use crate::entities::common::{unit_context, with_unit_context, UnitContext};
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{glyph_label, ConstraintKind};
    let mark = |kind, value, lunits, aunits| {
        let mut set = ParametricConstraintSet::new(ParametricScope::ModelSpace);
        set.add(kind, Vec::new(), Some(DrivingValue::Literal(value)));
        let units = UnitContext {
            lunits,
            luprec: 4,
            aunits,
            auprec: 0,
            ..unit_context()
        };
        let label = with_unit_context(units, || glyph_label(&set.constraints[0]));
        label.rsplit(' ').next().unwrap_or_default().to_string()
    };
    assert_eq!(mark(ConstraintKind::Distance, 69.0, 4, 0), "5'-9\"");
    assert_eq!(mark(ConstraintKind::Radius, 12.5, 2, 0), "12.5");
    for kind in [ConstraintKind::Angle, ConstraintKind::Angle3Point] {
        assert_eq!(mark(kind, 45.0, 4, 0), "45.0°");
        assert_eq!(mark(kind, 45.0, 4, 2), "50g");
    }
}

#[test]
fn a_number_typed_at_the_angular_prompt_counts_the_drawings_angle_unit() {
    let lines = ["LINE 0,0 50,0", "LINE 0,0 30,30"];
    let (mut app, i, drawn) = drawing((4, 2, 2), &lines);
    angular_prompt(&mut app, &drawn);
    let _ = app.feed_command(StepInput::Text("100".into()));
    assert_eq!(source(&app, i, "ang1").as_deref(), Some("90"));
}

#[test]
fn rewriting_the_texts_leaves_the_units_of_the_drawing_on_screen() {
    use crate::entities::common::{unit_context, with_unit_context, UnitContext};
    let (mut app, i, _) = drawing((1, 4, 0), &["LINE 0,0 18,0"]);
    let on_screen = UnitContext {
        lunits: 2,
        ..unit_context()
    };
    with_unit_context(on_screen, || {
        app.tabs[i].scene.refresh_dynamic_dimension_texts();
        assert_eq!(unit_context().lunits, 2);
    });
}
