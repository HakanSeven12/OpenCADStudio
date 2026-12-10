//! The drafting dialogs read each typed value as what it is: degrees in a
//! box labelled in degrees, a length in the drawing's unit, a factor or a
//! whole number.

use crate::app::{Message, OpenCADStudio};
use crate::ui::messages::{PointStyleMsg, PolarCustomMsg, SnapMsg};
use crate::ui::window::auto_constrain_settings::AutoConstrainMsg;
use crate::ui::window::drawing_units::{DrawingUnitsMsg, Field};
use crate::ui::window::options::OptionsMsg;

/// A new millimetre drawing that shows grads, with this thread's unit
/// context seeded from it.
fn millimetres_in_grads() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.insertion_units = 4;
    header.angular_unit_format = 2;
    let _ = app.update(Message::CommandInput(String::new()));
    app
}

#[test]
fn a_box_labelled_in_degrees_keeps_a_plain_number_in_degrees() {
    let mut app = millimetres_in_grads();
    // Drawing Units: the base angle.
    let _ = app.update(Message::DrawingUnits(DrawingUnitsMsg::OpenDrawingUnits));
    let _ = app.update(Message::DrawingUnits(DrawingUnitsMsg::Field(
        Field::BaseAngle("=90/2".into()),
    )));
    let _ = app.update(Message::DrawingUnits(DrawingUnitsMsg::Apply));
    let base = app.tabs[app.active_tab]
        .scene
        .session
        .document
        .header
        .angle_base;
    assert!(
        (base.to_degrees() - 45.0).abs() < 1e-9,
        "{}",
        base.to_degrees()
    );
    // Drafting settings: the snap angle, a plain number in degrees.
    let _ = app.update(Message::Snap(SnapMsg::AngleInputChanged("=60/2".into())));
    assert!((app.prefs.snap_angle_deg - 30.0).abs() < 1e-4);
    // The status bar's custom polar angle.
    let _ = app.update(Message::PolarCustom(PolarCustomMsg::Input("25g".into())));
    let _ = app.update(Message::PolarCustom(PolarCustomMsg::SubmitPolarCustom));
    assert!((app.prefs.polar_increment_deg - 22.5).abs() < 1e-4);
}

#[test]
fn a_tolerance_is_a_length_or_degrees_and_the_zoom_factor_a_whole_number() {
    let mut app = millimetres_in_grads();
    let _ = app.update(Message::AutoConstrain(AutoConstrainMsg::DistanceChanged(
        "1cm".into(),
    )));
    let _ = app.update(Message::AutoConstrain(AutoConstrainMsg::AngleChanged(
        "=3/2".into(),
    )));
    let _ = app.update(Message::AutoConstrain(AutoConstrainMsg::Apply));
    assert!((app.prefs.auto_constrain.distance_tolerance - 10.0).abs() < 1e-9);
    assert!((app.prefs.auto_constrain.angle_tolerance_deg - 1.5).abs() < 1e-9);
    let _ = app.update(Message::Options(OptionsMsg::ZoomFactorInputChanged(
        "=5*10".into(),
    )));
    assert_eq!(app.prefs.zoom_factor, 50);
}

#[test]
fn a_point_size_is_a_length_or_a_percent() {
    let mut app = millimetres_in_grads();
    let size = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .header
            .point_display_size
    };
    app.begin_point_style_dialog();
    let _ = app.update(Message::PointStyle(PointStyleMsg::SizeRelative(false)));
    let _ = app.update(Message::PointStyle(PointStyleMsg::SizeInput("2cm".into())));
    let _ = app.update(Message::PointStyle(PointStyleMsg::Ok));
    assert!((size(&app) - 20.0).abs() < 1e-9, "{}", size(&app));
    // Relative to the screen, the size is a percent: a factor.
    app.begin_point_style_dialog();
    let _ = app.update(Message::PointStyle(PointStyleMsg::SizeRelative(true)));
    let _ = app.update(Message::PointStyle(PointStyleMsg::SizeInput(
        "=10/2".into(),
    )));
    let _ = app.update(Message::PointStyle(PointStyleMsg::Ok));
    assert!((size(&app) + 5.0).abs() < 1e-9, "{}", size(&app));
    // A percent takes no unit name: OK keeps the dialog and the size.
    app.begin_point_style_dialog();
    assert!(app.point_ui.point_size_relative);
    let _ = app.update(Message::PointStyle(PointStyleMsg::SizeInput("2cm".into())));
    let _ = app.update(Message::PointStyle(PointStyleMsg::Ok));
    assert!((size(&app) + 5.0).abs() < 1e-9, "{}", size(&app));
}
