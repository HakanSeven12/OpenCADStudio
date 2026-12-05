use crate::ui::ribbon::{CustomPanel, RibbonMsg};
use crate::ui::window::ribbon_customize::{panels_to_string, Msg};

fn panel(title: &str, commands: &[&str]) -> CustomPanel {
    CustomPanel {
        title: title.to_owned(),
        commands: commands.iter().map(|c| c.to_string()).collect(),
    }
}

/// An import that fails leaves the user's panels as they were; one that
/// works adds the file's panels once Import is pressed.
#[test]
fn an_import_adds_the_panels_and_a_bad_one_changes_nothing() {
    use crate::app::{Message, OpenCADStudio};
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.update(Message::Ribbon(RibbonMsg::CustomizeOpen));
    let _ = app.update(Message::RibbonCustomize(Msg::NewPanel));
    let before = app.ribbon.custom_panels().to_vec();
    assert_eq!(before.len(), 1);

    let _ = app.update(Message::RibbonCustomize(Msg::Imported(Some(Ok(
        "garbage".to_owned()
    )))));
    assert_eq!(app.ribbon.custom_panels(), before);
    let _ = app.update(Message::RibbonCustomize(Msg::Imported(Some(Err(
        "unreadable".to_owned()
    )))));
    assert_eq!(app.ribbon.custom_panels(), before);

    let wanted = vec![panel("A", &["LINE"]), panel("B", &["CIRCLE"])];
    let _ = app.update(Message::RibbonCustomize(Msg::Imported(Some(Ok(
        panels_to_string(&wanted, &[]),
    )))));
    assert_eq!(app.ribbon.custom_panels(), before);
    let _ = app.update(Message::RibbonCustomize(Msg::Transfer(
        crate::ui::window::cui_transfer::Msg::Done,
    )));
    let after: Vec<CustomPanel> = before.iter().chain(&wanted).cloned().collect();
    assert_eq!(app.ribbon.custom_panels(), after);
}
