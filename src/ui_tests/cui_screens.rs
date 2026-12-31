//! The Customize window with a partial file loaded: new toolbars and menus
//! go into that file.

use crate::app::{Message, OpenCADStudio};
use crate::ui::window::cui_editor::{Msg, Tab};

fn send(app: &mut OpenCADStudio, msg: Msg) {
    let _ = app.update(Message::Cui(crate::ui::cui::Msg::Editor(Box::new(msg))));
}

/// The window, laid out at 1100 by 720.
fn window(app: &OpenCADStudio) -> iced_test::Simulator<'_, Message> {
    let size = iced::Size::new(1100.0, 720.0);
    let view = iced::widget::container(
        app.cui_ctx()
            .map(crate::ui::window::cui_editor::view_window)
            .expect("the Customize window is open"),
    )
    .width(size.width)
    .height(size.height);
    iced_test::Simulator::with_size(iced::Settings::default(), size, view)
}

/// A partial file with one toolbar, `Mine`, in group `MYTOOLS`.
fn partial() -> crate::ui::cui::CuiFile {
    crate::ui::cui::xml::read(
        "<CustSection><MenuGroup Name=\"MYTOOLS\"><MenuRoot><ToolbarRoot>\
         <Toolbar UID=\"Mine\"><Alias>Mine</Alias><Name>My toolbar</Name>\
         <ToolbarButton><MenuItem><MacroRef MenuMacroID=\"line\"/></MenuItem></ToolbarButton>\
         </Toolbar></ToolbarRoot></MenuRoot></MenuGroup></CustSection>",
    )
    .expect("the partial file reads")
}

/// "Append toolbar…" and "Append menu…" on a partial file's row put the
/// new one in that file, under its group.
#[test]
fn a_partial_file_takes_a_new_toolbar_and_menu() {
    use crate::ui::window::cui_editor::{Dialog, TitleFor};
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.open_customize_at(crate::ui::window::cui_editor::Node::Toolbars);
    if let Some(draft) = app.cui_editor.as_mut().and_then(|s| s.draft.as_mut()) {
        draft.cui.load_partial(partial());
    }
    let group = || Some("MYTOOLS".to_string());
    for (kind, title) in [
        (TitleFor::Toolbar(group()), "Mine A"),
        (TitleFor::Toolbar(group()), "Mine A"),
        (TitleFor::Menu(group()), "Mine B"),
    ] {
        send(
            &mut app,
            Msg::Dialog(Some(Dialog::Title(kind, title.into()))),
        );
        send(&mut app, Msg::DialogOk);
    }
    let state = app.cui_editor.as_ref().expect("open");
    let draft = state.draft.as_ref().expect("a working copy");
    let file = &draft.cui.partials()[0];
    assert_eq!(
        file.toolbars.iter().filter(|t| t.title == "Mine A").count(),
        2
    );
    assert!(file.menus.iter().any(|m| m.title == "Mine B"));
    assert!(draft
        .cui
        .user()
        .toolbars
        .iter()
        .all(|t| t.title != "Mine A"));
    assert!(state
        .menu
        .as_ref()
        .is_some_and(|(alias, _)| alias.starts_with("MYTOOLS:")));
    // Was `a_partial_file_shows_as_a_group_of_its_own`.
    {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.open_customize_at(crate::ui::window::cui_editor::Node::Toolbars);
        if let Some(draft) = app.cui_editor.as_mut().and_then(|s| s.draft.as_mut()) {
            draft.cui.load_partial(partial());
        }
        {
            let mut ui = window(&app);
            let group = ui
                .find("MYTOOLS")
                .expect("the partial file's group")
                .bounds();
            let toolbar = ui.find("My toolbar").expect("its toolbar").bounds();
            assert!(toolbar.y > group.y, "the toolbar shows under its group");
        }
        // A file holds menus, ribbon tabs and workspaces too: its group shows
        // on Menus, Ribbon and Workspaces, empty, as a file just made does; not on a page of what
        // a file does not hold.
        send(&mut app, Msg::Tab(Tab::Menus));
        assert!(window(&app).find("MYTOOLS").is_ok(), "its group on Menus");
        send(&mut app, Msg::Tab(Tab::Ribbon));
        assert!(window(&app).find("MYTOOLS").is_ok(), "its group on Ribbon");
        send(&mut app, Msg::Tab(Tab::Workspaces));
        assert!(
            window(&app).find("MYTOOLS").is_ok(),
            "its group on Workspaces"
        );
        send(&mut app, Msg::Tab(Tab::Qat));
        assert!(window(&app).find("MYTOOLS").is_err(), "no group on the QAT");
    }
}

/// The tree builds only its rows in view: its last toolbar once scrolled
/// there, and on a page whose shorter tree fits, its rows, though the tree
/// was scrolled further before.
#[test]
fn the_tree_shows_the_rows_in_view() {
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.open_customize_at(crate::ui::window::cui_editor::Node::Toolbars);
    if let Some(draft) = app.cui_editor.as_mut().and_then(|s| s.draft.as_mut()) {
        draft.cui.load_partial(partial());
    }
    send(&mut app, Msg::TreeHeight(500.0));
    assert!(window(&app).find("My toolbar").is_err(), "out of view");
    send(&mut app, Msg::TreeScroll(5000.0));
    assert!(window(&app).find("My toolbar").is_ok(), "scrolled to");
    send(&mut app, Msg::Tab(Tab::Menus));
    assert!(window(&app).find("MYTOOLS").is_ok(), "a shorter tree");
}
