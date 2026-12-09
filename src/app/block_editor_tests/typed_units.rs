use super::*;
use crate::ui::messages::BlockActionBarMsg;
use crate::ui::properties::PropMsg;

fn type_into(app: &mut OpenCADStudio, field: &'static str, value: &str) {
    let _ = app.update(Message::Prop(PropMsg::GeomInput {
        field,
        value: value.into(),
    }));
    let _ = app.update(Message::Prop(PropMsg::GeomCommit(field)));
}

/// A millimetre drawing that shows grads.
fn millimetres_in_grads(app: &mut OpenCADStudio) {
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.insertion_units = 4;
    header.angular_unit_format = 2;
}

#[test]
fn an_action_reads_its_base_point_as_a_length_and_its_overrides_as_a_factor_and_degrees() {
    use crate::scene::block_actions::{self as actions, Kind};
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    millimetres_in_grads(&mut app);
    let i = app.active_tab;
    let _ = app.run_command_line("BPARAMETER LINEAR 0,0 10,0 5,2");
    let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
    let parameter =
        actions::all_parameters(&app.tabs[i].scene.session.document, definition)[0].handle;
    let targets = members(&app);
    let create = |app: &mut OpenCADStudio, kind| {
        actions::create(
            &mut app.tabs[i].scene.session.document,
            definition,
            kind,
            parameter,
            &targets,
            glam::DVec3::ZERO,
        )
        .unwrap()
    };
    // Only Move, Stretch and Polar Stretch have overrides; Scale has a base point.
    let action = create(&mut app, Kind::Move);
    let scale = create(&mut app, Kind::Scale);
    let _ = app.update(Message::BlockActionBar(BlockActionBarMsg::Select(action)));
    let offsets = |app: &OpenCADStudio| {
        actions::options::offsets(&app.tabs[i].scene.session.document, action).unwrap()
    };

    type_into(&mut app, "authoring_action_multiplier", "=3/2");
    assert_eq!(offsets(&app).distance_multiplier, 1.5);
    type_into(&mut app, "authoring_action_multiplier", "2m");
    assert_eq!(
        offsets(&app).distance_multiplier,
        1.5,
        "a multiplier has no unit"
    );

    // The row is in degrees whatever the drawing shows; a unit name converts.
    type_into(&mut app, "authoring_action_angle", "45");
    assert!((offsets(&app).angle_offset - 45f64.to_radians()).abs() < 1e-12);
    type_into(&mut app, "authoring_action_angle", "100g");
    assert!((offsets(&app).angle_offset - std::f64::consts::FRAC_PI_2).abs() < 1e-12);

    let _ = app.update(Message::BlockActionBar(BlockActionBarMsg::Select(scale)));
    let _ = app.update(Message::Prop(PropMsg::BoolToggle(
        "authoring_action_base_dependent",
    )));
    type_into(&mut app, "authoring_action_base_x", "2cm");
    let base = actions::options::base(&app.tabs[i].scene.session.document, scale).unwrap();
    assert_eq!(base.base_point.x, 20.0);
}

#[test]
fn a_value_set_reads_distances_as_lengths_and_angles_as_the_radians_it_shows() {
    use crate::scene::block_actions as actions;
    use document::objects::{DynamicBlockData, ObjectType};
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    millimetres_in_grads(&mut app);
    let i = app.active_tab;
    let _ = app.run_command_line("BPARAMETER POLAR 0,0 10,0 5,2");
    let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
    let parameter =
        actions::all_parameters(&app.tabs[i].scene.session.document, definition)[0].handle;
    app.tabs[i].selected_authoring = Some(parameter);
    app.refresh_properties();

    type_into(&mut app, "authoring_set_polar_distance_maximum", "3cm");
    type_into(
        &mut app,
        "authoring_set_polar_distance_values",
        "1cm, 15, 2cm",
    );
    type_into(&mut app, "authoring_set_polar_angle_maximum", "=3/2");
    type_into(&mut app, "authoring_set_polar_angle_minimum", "100g");
    type_into(&mut app, "authoring_set_polar_angle_increment", "2cm");

    let ObjectType::DynamicBlock(object) = &app.tabs[i].scene.session.document.objects[&parameter]
    else {
        panic!("expected a dynamic parameter")
    };
    let DynamicBlockData::PolarParameter(polar) = &object.data else {
        panic!("expected a Polar parameter")
    };
    assert_eq!(polar.distance_value_set.maximum, 30.0);
    assert_eq!(polar.distance_value_set.values, vec![10.0, 15.0, 20.0]);
    assert_eq!(polar.angle_value_set.maximum, 1.5);
    assert_eq!(
        polar.angle_value_set.minimum, 0.0,
        "an angle set shows radians, so a unit name is refused"
    );
    assert_eq!(
        polar.angle_value_set.increment, 0.0,
        "an angle set is not a length"
    );
}

#[test]
fn a_grip_location_reads_as_a_length() {
    use crate::scene::block_actions::{self as actions, Kind};
    use crate::scene::block_grips::config;
    let (mut app, reference) = fixture();
    begin(&mut app, reference);
    millimetres_in_grads(&mut app);
    let i = app.active_tab;
    let _ = app.run_command_line("BPARAMETER LINEAR 0,0 10,0 5,2");
    let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
    let parameter =
        actions::all_parameters(&app.tabs[i].scene.session.document, definition)[0].handle;
    let targets = members(&app);
    actions::create(
        &mut app.tabs[i].scene.session.document,
        definition,
        Kind::Move,
        parameter,
        &targets,
        glam::DVec3::ZERO,
    )
    .unwrap();
    app.tabs[i].selected_authoring = Some(parameter);
    app.refresh_properties();

    type_into(&mut app, "authoring_display_grip_end_x", "2cm");
    let end = config::locations(&app.tabs[i].scene.session.document, definition, parameter)
        .unwrap()
        .into_iter()
        .find(|grip| grip.role == 1)
        .unwrap();
    assert_eq!(end.point.x, 20.0);
}

#[test]
fn a_dynamic_block_row_reads_as_its_component() {
    use crate::app::block_parameter_properties::parse_row_value;
    use crate::entities::common::{set_unit_context, UnitContext};
    use crate::scene::model::object::BlockParameterComponent as Component;

    set_unit_context(UnitContext {
        lunits: 2,
        luprec: 4,
        aunits: 2,
        insunits: 4,
        ..Default::default()
    });
    assert_eq!(parse_row_value("2cm", Component::Distance), Some(20.0));
    assert_eq!(parse_row_value("=3/2", Component::X), Some(1.5));
    // Angle rows print plain degrees whatever AUNITS is.
    assert_eq!(parse_row_value("45", Component::Angle), Some(45.0));
    assert!((parse_row_value("100g", Component::Angle).unwrap() - 90.0).abs() < 1e-9);
    assert_eq!(parse_row_value("2m", Component::Angle), None);
}
