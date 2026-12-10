//! The ribbon's text height and the Graphic Attributes linetype scale read
//! typed values as what they are: a length in the drawing's unit and a
//! factor.

use crate::app::{Message, OpenCADStudio};
use crate::ui::ribbon::RibbonMsg;
use crate::ui::window::graphic_attributes::GraphicAttributesMsg;
use document::entities::{EntityType, Line};

/// A new drawing in metres, with this thread's unit context seeded from it.
fn metres() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.session.document.header.insertion_units = 6;
    let _ = app.update(Message::CommandInput(String::new()));
    app
}

#[test]
fn the_ribbon_text_height_is_a_length() {
    let mut app = metres();
    let height = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .header
            .text_height
    };
    let submit = |app: &mut OpenCADStudio, typed: &str| {
        let _ = app.update(Message::Ribbon(RibbonMsg::TextHeight(typed.into())));
        let _ = app.update(Message::Ribbon(RibbonMsg::TextHeightSubmit));
    };
    submit(&mut app, "25mm");
    assert!((height(&app) - 0.025).abs() < 1e-12, "{}", height(&app));
    submit(&mut app, "=5/2");
    assert!((height(&app) - 2.5).abs() < 1e-12);
    // An angle is not a height: the value stays.
    submit(&mut app, "45d");
    assert!((height(&app) - 2.5).abs() < 1e-12);
}

#[test]
fn the_graphic_attributes_linetype_scale_is_a_factor() {
    let mut app = metres();
    let i = app.active_tab;
    let line = app.tabs[i].scene.add_entity(EntityType::Line(Line::new()));
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].scene.select_entity(line, false);
    let scale = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .get_entity(line)
            .expect("the line")
            .common()
            .linetype_scale
    };
    let submit = |app: &mut OpenCADStudio, typed: &str| {
        let _ = app.update(Message::GraphicAttributes(
            GraphicAttributesMsg::LineLinetypeScaleInput(typed.into()),
        ));
        let _ = app.update(Message::GraphicAttributes(
            GraphicAttributesMsg::LineLinetypeScaleSubmit,
        ));
    };
    submit(&mut app, "=3/2");
    assert_eq!(scale(&app), 1.5);
    // A factor takes no unit, and a foot mark is a length.
    submit(&mut app, "2'");
    assert_eq!(scale(&app), 1.5);
}
