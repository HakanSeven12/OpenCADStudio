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

/// A new architectural drawing to 1/16" (LUNITS 4, LUPREC 4) with TEXTSIZE
/// `height`, and the ribbon as it shows it.
fn architectural(height: f64) -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.linear_unit_format = 4;
    header.linear_unit_precision = 4;
    header.text_height = height;
    refresh(&mut app);
    app
}

/// An update that changes nothing but what the ribbon shows.
fn refresh(app: &mut OpenCADStudio) {
    let _ = app.update(Message::CommandInput(String::new()));
}

#[test]
fn the_ribbon_text_height_shows_in_the_drawing_units() {
    let mut app = architectural(18.0);
    assert_eq!(app.ribbon.text_height, "1'-6\"");
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.linear_unit_format = 2;
    header.text_height = 1.0 / 18.0;
    refresh(&mut app);
    assert_eq!(app.ribbon.text_height, "0.0556");
}

#[test]
fn the_ribbon_text_height_shows_in_the_units_of_the_tab_on_show() {
    let mut app = architectural(18.0);
    let first = app.active_tab;
    // A second drawing in decimal units.
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::New));
    let second = app.active_tab;
    assert_ne!(first, second);
    let header = &mut app.tabs[second].scene.session.document.header;
    header.linear_unit_format = 2;
    header.linear_unit_precision = 4;
    header.text_height = 2.5;
    refresh(&mut app);
    let decimal = app.ribbon.text_height.clone();
    assert!(decimal.starts_with("2.5"), "{decimal}");
    let _ = app.update(Message::Tab(crate::ui::messages::TabMsg::Switch(first)));
    assert_eq!(app.ribbon.text_height, "1'-6\"");
}

#[test]
fn enter_on_the_ribbon_text_height_keeps_the_exact_height() {
    let exact = 1.0 / 18.0;
    let mut app = architectural(exact);
    let height = |app: &OpenCADStudio| {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .header
            .text_height
    };
    // It shows the nearest 1/16".
    assert_eq!(app.ribbon.text_height, "0 1/16\"");
    let _ = app.update(Message::Ribbon(RibbonMsg::TextHeightSubmit));
    assert_eq!(height(&app), exact);
    // Typed again just as it shows, it stays too; another text is taken.
    let _ = app.update(Message::Ribbon(RibbonMsg::TextHeight("0 1/16\"".into())));
    let _ = app.update(Message::Ribbon(RibbonMsg::TextHeightSubmit));
    assert_eq!(height(&app), exact);
    let _ = app.update(Message::Ribbon(RibbonMsg::TextHeight("1/8\"".into())));
    let _ = app.update(Message::Ribbon(RibbonMsg::TextHeightSubmit));
    assert_eq!(height(&app), 0.125);
    assert_eq!(app.ribbon.text_height, "0 1/8\"");
}
