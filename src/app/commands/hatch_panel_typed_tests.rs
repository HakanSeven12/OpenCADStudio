//! Typed values in the Hatch panel and the gradient editor: each box reads
//! with its kind. The angle boxes show degrees, so a plain number stays
//! degrees; a unit name converts.

use crate::app::{Message, OpenCADStudio};
use crate::modules::draw::draw::hatch::{HatchFill, HatchSettings};
use crate::ui::window::gradient_editor::{GradientEditorState, GradientMsg};
use crate::ui::window::graphic_attributes::GraphicAttributesMsg;
use crate::ui::window::hatch_panel::HatchPanelMsg as M;

/// HATCH running in a new millimetre drawing whose angles show in grads,
/// with this thread's unit context read from it.
fn hatching_in_grads() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.insertion_units = 4;
    header.angular_unit_format = 2;
    // An update seeds this thread's unit context from the drawing.
    let _ = app.update(Message::CommandInput(String::new()));
    let _ = app.dispatch_command("HATCH");
    app
}

fn settings(app: &OpenCADStudio) -> HatchSettings {
    app.tabs[app.active_tab]
        .active_cmd
        .as_ref()
        .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_settings()))
        .expect("HATCH runs")
}

#[test]
fn the_hatch_panel_reads_each_box_with_its_kind() {
    let mut app = hatching_in_grads();
    let _ = app.on_hatch_panel(M::Pattern("ANSI31".into()));
    // The angle box shows degrees: a plain number stays degrees in a grads
    // drawing, and a unit name converts.
    let _ = app.on_hatch_panel(M::Angle("=30+15".into()));
    // HATCH keeps its angle as an f32.
    assert!((settings(&app).angle_deg - 45.0).abs() < 1e-4);
    let _ = app.on_hatch_panel(M::Angle("100g".into()));
    assert!((settings(&app).angle_deg - 90.0).abs() < 1e-4);
    // The scale is a factor.
    let _ = app.on_hatch_panel(M::Scale("=3/2".into()));
    assert!((settings(&app).scale - 1.5).abs() < 1e-9);
    let _ = app.on_hatch_panel(M::Scale("2m".into()));
    assert!(
        (settings(&app).scale - 1.5).abs() < 1e-9,
        "a length is no scale"
    );
    // The origin and the gap are lengths in the drawing's unit.
    let _ = app.on_hatch_panel(M::OriginX("1cm".into()));
    let _ = app.on_hatch_panel(M::OriginY("2cm + 5".into()));
    assert_eq!(settings(&app).origin, [10.0, 25.0]);
    let _ = app.on_hatch_panel(M::Gap("1in".into()));
    assert!((settings(&app).gap_tolerance - 25.4).abs() < 1e-9);
    let _ = app.on_hatch_panel(M::Gap("-1cm".into()));
    assert!(
        (settings(&app).gap_tolerance - 25.4).abs() < 1e-9,
        "no negative gap"
    );
    // The transparency is a whole number up to 90.
    let _ = app.on_hatch_panel(M::Transparency("=10*5".into()));
    assert_eq!(settings(&app).transparency, Some(50));
    let _ = app.on_hatch_panel(M::Transparency("95".into()));
    assert_eq!(settings(&app).transparency, Some(50));
    let _ = app.on_hatch_panel(M::Transparency("".into()));
    assert_eq!(settings(&app).transparency, None);
    // A user-defined pattern's spacing is a length.
    let _ = app.on_hatch_panel(M::Kind(3));
    let _ = app.on_hatch_panel(M::Spacing("0.5cm".into()));
    let _ = app.on_hatch_panel(M::Spacing("=1-1".into()));
    assert!(matches!(
        settings(&app).fill,
        HatchFill::User { spacing, .. } if (spacing - 5.0).abs() < 1e-9
    ));
}

/// A gradient hatch, selected, with the gradient editor open on it.
fn gradient_editor_on_a_hatch(app: &mut OpenCADStudio) -> document::Handle {
    use document::entities::{BoundaryEdge, BoundaryPath, Hatch, PolylineEdge};
    let mut hatch = Hatch::new();
    hatch.gradient_color.enabled = true;
    hatch.gradient_color.name = "LINEAR".into();
    hatch.gradient_color.angle = 10f64.to_radians();
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]
            .into_iter()
            .map(|p| document::types::Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    let i = app.active_tab;
    let handle = app.tabs[i]
        .scene
        .add_entity(document::EntityType::Hatch(Box::new(hatch.clone())));
    // The editor closes when the selection is not the one it opened for.
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(handle, true);
    app.palettes.graphic_attributes.gradient_editor =
        Some(GradientEditorState::from_hatch(vec![handle], &hatch));
    handle
}

fn gradient(app: &mut OpenCADStudio, message: GradientMsg) {
    let _ = app.update(Message::GraphicAttributes(GraphicAttributesMsg::Gradient(
        message,
    )));
}

fn gradient_angle_deg(app: &OpenCADStudio, handle: document::Handle) -> f64 {
    match app.tabs[app.active_tab]
        .scene
        .session
        .document
        .get_entity(handle)
    {
        Some(document::EntityType::Hatch(hatch)) => hatch.gradient_color.angle.to_degrees(),
        _ => panic!("the hatch is gone"),
    }
}

#[test]
fn the_gradient_angle_takes_unit_names_and_keeps_its_value_while_it_does_not_read() {
    let mut app = hatching_in_grads();
    let _ = app.dispatch_command("CANCEL");
    // The box shows degrees: a unit name converts, and a plain number stays
    // degrees in a grads drawing.
    // An empty box is 0, as its placeholder says.
    for (typed, degrees) in [("100g", 90.0), ("=60/2", 30.0), ("", 0.0)] {
        let handle = gradient_editor_on_a_hatch(&mut app);
        gradient(&mut app, GradientMsg::Angle(typed.into()));
        gradient(&mut app, GradientMsg::Apply);
        let angle = gradient_angle_deg(&app, handle);
        assert!((angle - degrees).abs() < 1e-9, "{typed}: {angle}");
    }
    // Text that does not read keeps the hatch's angle, not 0.
    let kept = gradient_editor_on_a_hatch(&mut app);
    gradient(&mut app, GradientMsg::Angle("30x".into()));
    gradient(&mut app, GradientMsg::Apply);
    assert!((gradient_angle_deg(&app, kept) - 10.0).abs() < 1e-9);
}
