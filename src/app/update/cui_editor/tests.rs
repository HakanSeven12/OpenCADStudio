use crate::app::OpenCADStudio;
use crate::ui::cui::ToolbarItem;
use crate::ui::window::cui_editor::{Dialog, Msg, TitleFor, ToolDraft, ToolField, TreeTarget};

/// A message to the window: its edit stays in the working copy.
fn send(app: &mut OpenCADStudio, msg: Msg) {
    let _ = app.update_cui_editor(msg);
}

/// A message to the window, then Apply: its edit is in effect.
fn editor(app: &mut OpenCADStudio, msg: Msg) {
    send(app, msg);
    send(app, Msg::Apply);
}

/// The tool dialog's OK: `command` goes in after the picked row.
fn add_command(app: &mut OpenCADStudio, command: &str) {
    app.cui_editor.as_mut().unwrap().command_draft = command.into();
    editor(app, Msg::AppendTool);
}

/// The title dialog's OK for a new toolbar.
fn add_toolbar(app: &mut OpenCADStudio, title: &str) {
    app.cui_editor.as_mut().unwrap().toolbar_draft = title.into();
    editor(app, Msg::AppendToolbar);
}

/// The window's working copy.
fn draft(app: &OpenCADStudio) -> &crate::ui::cui::merge::Cui {
    &app.cui_editor.as_ref().unwrap().draft.as_ref().unwrap().cui
}

/// An edit shows in the window only; Apply puts it in effect and
/// writes it. Closed with edits not applied, the window asks: back to
/// it, or closed without them.
#[test]
fn an_edit_waits_for_apply_and_closing_asks_first() {
    let _file = crate::app::update::customization_file_lock();
    let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
    let on_disk = || {
        crate::ui::cui::store::user_file()
            .and_then(|path| std::fs::read_to_string(path).ok())
            .unwrap_or_default()
    };
    let title = |cui: &crate::ui::cui::merge::Cui| {
        cui.resolved().toolbar("TB_Draw").unwrap().title.clone()
    };
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let shipped = title(&app.cui);
    let _ = app.open_customize(Some("TB_Draw".into()));
    send(&mut app, Msg::Title("Kept Back".into()));
    assert_eq!(title(draft(&app)), "Kept Back");
    assert_eq!(title(&app.cui), shipped);
    assert!(app.cui_draft_changed());
    assert!(!on_disk().contains("Kept Back"));
    send(&mut app, Msg::Apply);
    assert_eq!(title(&app.cui), "Kept Back");
    assert!(!app.cui_draft_changed());
    assert!(on_disk().contains("Kept Back"));

    // Closed with an edit not applied: asked first.
    send(&mut app, Msg::Title("Dropped".into()));
    let _ = app.update(crate::ui::message::Message::CloseModal);
    assert_eq!(
        app.cui_editor.as_ref().unwrap().dialog,
        Some(Dialog::ConfirmClose)
    );
    let _ = app.view_main();
    send(&mut app, Msg::CloseAnswer(None));
    assert!(app.cui_editor.as_ref().unwrap().dialog.is_none());
    send(&mut app, Msg::Close);
    send(&mut app, Msg::CloseAnswer(Some(false)));
    assert!(app.cui_editor.is_none());
    assert_eq!(title(&app.cui), "Kept Back");

    // Answered "Apply": in effect.
    let _ = app.open_customize(Some("TB_Draw".into()));
    send(&mut app, Msg::Title("Applied".into()));
    send(&mut app, Msg::Close);
    send(&mut app, Msg::CloseAnswer(Some(true)));
    assert!(app.cui_editor.is_none());
    assert_eq!(title(&app.cui), "Applied");

    // Nothing changed: it closes without asking.
    let _ = app.open_customize(Some("TB_Draw".into()));
    send(&mut app, Msg::Close);
    assert!(app.cui_editor.is_none());

    // A partial file loaded in the window shows there; Cancel drops
    // it, Apply puts it in effect, and an unload waits for Apply too.
    let partial = || {
        let mut file = crate::ui::cui::CuiFile {
            group: "PTEST".into(),
            ..Default::default()
        };
        file.toolbars.push(crate::ui::cui::Toolbar {
            alias: "Mine".into(),
            title: "Mine".into(),
            ..Default::default()
        });
        file
    };
    let loaded =
        |cui: &crate::ui::cui::merge::Cui| cui.partials().iter().any(|p| p.group == "PTEST");
    let load = |app: &mut OpenCADStudio| {
        let _ = app.update_cui(crate::ui::cui::Msg::Loaded(
            "p.cui".into(),
            Box::new(Ok((partial(), String::new()))),
        ));
    };
    let _ = app.open_customize(None);
    load(&mut app);
    assert!(loaded(draft(&app)) && !loaded(&app.cui));
    send(&mut app, Msg::Close);
    send(&mut app, Msg::CloseAnswer(Some(false)));
    assert!(!loaded(&app.cui));
    let _ = app.open_customize(None);
    load(&mut app);
    send(&mut app, Msg::Ok);
    assert!(loaded(&app.cui));
    let _ = app.open_customize(None);
    send(&mut app, Msg::UnloadPartial("PTEST".into()));
    assert!(!loaded(draft(&app)) && loaded(&app.cui));
    send(&mut app, Msg::Apply);
    assert!(!loaded(&app.cui));
    send(&mut app, Msg::Close);
    let _ = crate::ui::cui::store::save_partials(&[]);
    let _ = crate::ui::cui::store::save_user(&crate::ui::cui::CuiFile::default());
}

/// A renamed toolbar stays shown under its old name until applied; Cancel
/// drops the rename, Apply shows it under the new one.
#[test]
fn a_renamed_toolbar_moves_in_the_layout_once_applied() {
    let _file = crate::app::update::customization_file_lock();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.set_workspace("Classic");
    assert!(app.toolbar_layout().is_shown("TB_Draw"));
    let _ = app.open_customize(Some("TB_Draw".into()));
    send(&mut app, Msg::AliasDraft("draw-renamed".into()));
    send(&mut app, Msg::AliasCommit);
    assert!(app.toolbar_layout().is_shown("TB_Draw"));
    send(&mut app, Msg::Cancel);
    send(&mut app, Msg::CloseAnswer(Some(false)));
    assert!(app.toolbar_layout().is_shown("TB_Draw"));
    assert!(!app.toolbar_layout().is_shown("draw-renamed"));
    assert!(app.cui.resolved().toolbar("TB_Draw").is_some());

    let _ = app.open_customize(Some("TB_Draw".into()));
    send(&mut app, Msg::AliasDraft("draw-renamed".into()));
    send(&mut app, Msg::AliasCommit);
    send(&mut app, Msg::Ok);
    assert!(app.toolbar_layout().is_shown("draw-renamed"));
    assert!(!app.toolbar_layout().is_shown("TB_Draw"));
    let _ = crate::ui::cui::store::save_user(&Default::default());
}

/// Customize… on a toolbar opens the window on it; a new toolbar with a
/// tool, a flyout, a separator and a control shows at once.
#[test]
fn the_window_makes_a_toolbar_that_shows_at_once() {
    let _file = crate::app::update::customization_file_lock();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.open_customize(Some("TB_Draw".into()));
    assert_eq!(app.active_modal, Some(crate::app::ModalKind::Cui));
    assert_eq!(
        app.cui_editor.as_ref().unwrap().toolbar.as_deref(),
        Some("TB_Draw")
    );

    // Its list, folded shut, unfolds to show the new one.
    let fold = crate::ui::window::cui_editor::tree::node_fold(
        "",
        crate::ui::window::cui_editor::Node::Toolbars,
    );
    app.cui_editor.as_mut().unwrap().folded.insert(fold.clone());
    add_toolbar(&mut app, "My Toolbar");
    assert!(app.toolbar_layout().is_shown("TB_MyToolbar"));
    assert!(!app.cui_editor.as_ref().unwrap().folded.contains(&fold));
    add_command(&mut app, "LINE");
    editor(&mut app, Msg::AppendFlyout("TB_FlyZoom".into()));
    editor(&mut app, Msg::AppendSeparator);
    editor(
        &mut app,
        Msg::AppendControl(crate::ui::cui::ControlKind::Layer),
    );
    let toolbar = app.cui.resolved().toolbar("TB_MyToolbar").cloned().unwrap();
    assert!(
        matches!(&toolbar.items[0], ToolbarItem::Tool(t) if crate::ui::cui::command::same_macro(&t.command, "LINE"))
    );
    assert!(matches!(&toolbar.items[1], ToolbarItem::Flyout(f) if f.target == "TB_FlyZoom"));
    assert!(matches!(toolbar.items[2], ToolbarItem::Separator));
    assert!(matches!(toolbar.items[3], ToolbarItem::Control(..)));
    // A control dragged from the Command List goes after the row it
    // is let go on.
    editor(
        &mut app,
        Msg::DragControl(crate::ui::cui::ControlKind::Color),
    );
    editor(
        &mut app,
        Msg::DropOn(TreeTarget::ToolbarItem("TB_MyToolbar".into(), 0)),
    );
    let toolbar = app.cui.resolved().toolbar("TB_MyToolbar").cloned().unwrap();
    assert_eq!(
        toolbar.items[1],
        ToolbarItem::Control(crate::ui::cui::ControlKind::Color, None)
    );

    // A bad name is refused with a reason.
    add_toolbar(&mut app, "Bad/Name");
    assert!(app.cui_editor.as_ref().unwrap().error.is_some());

    // A shipped toolbar: edited, then reverted.
    editor(&mut app, Msg::SelectItem("TB_Draw".into(), 0));
    editor(&mut app, Msg::Delete);
    assert!(app.cui.user().toolbar("TB_Draw").is_some());
    editor(&mut app, Msg::SelectToolbar("TB_Draw".into()));
    editor(&mut app, Msg::Revert);
    assert!(app.cui.user().toolbar("TB_Draw").is_none());

    // The toolbar of one's own goes again.
    editor(&mut app, Msg::SelectToolbar("TB_MyToolbar".into()));
    editor(&mut app, Msg::Delete);
    assert!(app.cui.resolved().toolbar("TB_MyToolbar").is_none());
    assert!(!app.toolbar_layout().is_shown("TB_MyToolbar"));
    let _ = crate::ui::cui::store::save_user(&Default::default());
}

/// Add puts the new item after the picked row; Move up takes it to the
/// first place.
#[test]
fn add_goes_after_the_picked_row() {
    let _file = crate::app::update::customization_file_lock();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.open_customize(Some("TB_Draw".into()));
    add_toolbar(&mut app, "Mine");
    editor(
        &mut app,
        Msg::AppendControl(crate::ui::cui::ControlKind::Layer),
    );
    editor(&mut app, Msg::AppendFlyout("TB_FlyZoom".into()));
    editor(&mut app, Msg::SelectItem("TB_Mine".into(), 0));
    editor(&mut app, Msg::AppendSeparator);
    let items =
        |app: &OpenCADStudio| app.cui.resolved().toolbar("TB_Mine").unwrap().items.clone();
    assert!(matches!(items(&app)[0], ToolbarItem::Control(..)));
    assert!(matches!(items(&app)[1], ToolbarItem::Separator));
    assert_eq!(app.cui_editor.as_ref().unwrap().item, Some(1));
    editor(&mut app, Msg::Move(true));
    assert!(matches!(items(&app)[0], ToolbarItem::Separator));
    let _ = crate::ui::cui::store::save_user(&Default::default());
}

/// The window draws without panicking for every node.
#[test]
fn every_node_draws() {
    use crate::ui::window::cui_editor::Node;
    // Each `editor` applies, which writes the file the other tests read.
    let _file = crate::app::update::customization_file_lock();
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.open_customize(Some("TB_Draw".into()));
    editor(&mut app, Msg::SelectItem("TB_Draw".into(), 0));
    let _ = app.view_main();
    for node in Node::ALL {
        editor(&mut app, Msg::Node(node));
        let _ = app.view_main();
    }
}

/// Each page keeps its search; it hides no toolbar that is just made.
#[test]
fn a_page_keeps_its_search_until_something_is_made() {
    let _file = crate::app::update::customization_file_lock();
    use crate::ui::window::cui_editor::Tab;
    let mut app = OpenCADStudio::new_for_test();
    let _ = crate::ui::cui::store::save_user(&Default::default());
    app.cui.set_user(Default::default());
    let _ = app.open_customize(None);
    let searched = |app: &OpenCADStudio, tab| {
        let state = app.cui_editor.as_ref().unwrap();
        state.tree_search(tab).to_string()
    };
    send(&mut app, Msg::Tab(Tab::Toolbars));
    send(&mut app, Msg::TreeSearch("draw".into()));
    let _ = app.view_main();
    for tab in [Tab::Menus, Tab::Toolbars] {
        send(&mut app, Msg::Tab(tab));
    }
    assert_eq!(searched(&app, Tab::Toolbars), "draw");
    assert_eq!(searched(&app, Tab::Menus), "");
    send(
        &mut app,
        Msg::Dialog(Some(Dialog::Title(TitleFor::Toolbar(None), String::new()))),
    );
    send(&mut app, Msg::DialogTitle("Mine".into()));
    send(&mut app, Msg::DialogOk);
    assert_eq!(searched(&app, Tab::Toolbars), "");
}

/// The window's tabs, the tree's right-click menu, its dialogs, a tool
/// dragged from the Command List, and Cancel, which takes it all
/// back.
#[test]
fn the_tree_menu_and_dialogs_add_and_cancel_takes_them_back() {
    let _file = crate::app::update::customization_file_lock();
    use crate::ui::window::cui_editor::{Node, Tab};
    let mut app = OpenCADStudio::new_for_test();
    let _ = crate::ui::cui::store::save_user(&Default::default());
    app.cui.set_user(Default::default());
    let _ = app.open_customize(None);
    // WSAUTOSAVE keeps the workspace in use as it is on screen.
    let opened = app.cui.user().clone();
    let _ = app.view_main();

    // Tabs pick their first node.
    send(&mut app, Msg::Tab(Tab::Menus));
    assert_eq!(app.cui_editor.as_ref().unwrap().node, Node::Menus);
    send(&mut app, Msg::Tab(Tab::Toolbars));
    assert_eq!(app.cui_editor.as_ref().unwrap().node, Node::Toolbars);

    // A right-click on a toolbar picks it and opens its menu where the
    // pointer is.
    send(
        &mut app,
        Msg::PressAt(iced::Point::new(40.0, 120.0), iced::Size::new(700.0, 600.0)),
    );
    send(
        &mut app,
        Msg::TreeMenu(TreeTarget::Toolbar("TB_Draw".into())),
    );
    let state = app.cui_editor.as_ref().unwrap();
    assert_eq!(state.toolbar.as_deref(), Some("TB_Draw"));
    assert_eq!(state.tree_menu, Some(TreeTarget::Toolbar("TB_Draw".into())));
    assert_eq!(state.menu_at, Some(iced::Point::new(40.0, 120.0)));
    let _ = app.view_main();

    // "Add tool…": a new tool, with its title and help.
    send(
        &mut app,
        Msg::Dialog(Some(Dialog::Tool {
            create: false,
            picked: None,
            toolbox: String::new(),
            draft: ToolDraft::default(),
            replace: false,
        })),
    );
    assert!(app.cui_editor.as_ref().unwrap().tree_menu.is_none());
    let _ = app.view_main();
    send(&mut app, Msg::DialogCreate(true));
    send(
        &mut app,
        Msg::DialogField(ToolField::Command, "DONUT".into()),
    );
    send(&mut app, Msg::DialogField(ToolField::Title, "Ring".into()));
    send(
        &mut app,
        Msg::DialogField(ToolField::Help, "A filled ring".into()),
    );
    // "…": a small and a large picture file, back in Add tool.
    send(&mut app, Msg::ToolImage);
    {
        use crate::ui::window::cui_editor::picture::{PicEdit, PicKind};
        send(&mut app, Msg::Pic(PicEdit::Kind(PicKind::File)));
        send(&mut app, Msg::Pic(PicEdit::Two(true)));
        let Some(Dialog::Picture(pic)) =
            app.cui_editor.as_mut().and_then(|s| s.dialog.as_mut())
        else {
            panic!("Tool image is open");
        };
        pic.take_file(false, "ring16.png".into());
        pic.take_file(true, "ring32.png".into());
        let _ = app.view_main();
        send(&mut app, Msg::Pic(PicEdit::Ok));
    }
    let Some(Dialog::Tool { draft: tool, .. }) =
        app.cui_editor.as_ref().and_then(|s| s.dialog.as_ref())
    else {
        panic!("back in Add tool");
    };
    assert_eq!(
        (tool.small.as_str(), tool.large.as_str()),
        ("file:ring16.png", "file:ring32.png")
    );
    let _ = app.view_main();
    send(&mut app, Msg::DialogOk);
    let draw = draft(&app).resolved().toolbar("TB_Draw").cloned().unwrap();
    let ToolbarItem::Tool(ring) = draw.items.last().unwrap() else {
        panic!("a tool at the end of Draw");
    };
    assert_eq!(
        (
            ring.title.as_str(),
            ring.help.as_str(),
            crate::ui::cui::xml::macro_as_line(&ring.command).unwrap_or_default()
        ),
        ("Ring", "A filled ring", "DONUT".to_string())
    );
    assert_eq!(
        (ring.small.clone(), ring.large.clone()),
        (
            Some(crate::ui::cui::Image::File("ring16.png".into())),
            Some(crate::ui::cui::Image::File("ring32.png".into()))
        )
    );
    assert!(app.cui_editor.as_ref().unwrap().dialog.is_none());

    // "Add toolbar…": a title.
    send(
        &mut app,
        Msg::Dialog(Some(Dialog::Title(TitleFor::Toolbar(None), String::new()))),
    );
    let _ = app.view_main();
    send(&mut app, Msg::DialogTitle("Mine".into()));
    send(&mut app, Msg::DialogOk);
    assert!(draft(&app)
        .resolved()
        .toolbars
        .iter()
        .any(|t| t.title == "Mine"));
    // Not in effect before Apply.
    assert!(!app
        .cui
        .resolved()
        .toolbars
        .iter()
        .any(|t| t.title == "Mine"));

    // A tool dragged from the Command List keeps its title.
    let line = ToolDraft {
        title: "My Line".into(),
        command: "LINE".into(),
        ..ToolDraft::default()
    };
    send(&mut app, Msg::SelectToolbar("TB_Draw".into()));
    send(&mut app, Msg::DragTool(line));
    send(
        &mut app,
        Msg::DropOn(TreeTarget::ToolbarItem("TB_Draw".into(), 0)),
    );
    let draw = draft(&app).resolved().toolbar("TB_Draw").cloned().unwrap();
    assert!(matches!(&draw.items[1], ToolbarItem::Tool(t) if t.title == "My Line"));
    assert!(app.cui_editor.as_ref().unwrap().drag.is_none());

    // Cancel asks first; not applied, the user's file is as it was
    // when the window opened.
    send(&mut app, Msg::Cancel);
    assert_eq!(
        app.cui_editor.as_ref().unwrap().dialog,
        Some(Dialog::ConfirmClose)
    );
    send(&mut app, Msg::CloseAnswer(Some(false)));
    assert!(app.cui_editor.is_none());
    assert_eq!(*app.cui.user(), opened);
    assert!(!app
        .cui
        .resolved()
        .toolbars
        .iter()
        .any(|t| t.title == "Mine"));
    let _ = crate::ui::cui::store::save_user(&Default::default());
    // Was `a_command_is_dragged_in_or_clicked_in`.
    {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.open_customize(None);
        let tool = |command: &str| ToolDraft {
            title: command.into(),
            command: command.into(),
            ..ToolDraft::default()
        };
        editor(
            &mut app,
            Msg::Node(crate::ui::window::cui_editor::Node::Toolbars),
        );
        editor(&mut app, Msg::DragTool(tool("CIRCLE")));
        // Moved, a preview of the tool follows the pointer.
        send(&mut app, Msg::DragMove(iced::Point::new(500.0, 100.0)));
        send(&mut app, Msg::DragMove(iced::Point::new(200.0, 120.0)));
        assert_eq!(
            app.cui_editor.as_ref().unwrap().drag_at,
            Some((
                iced::Point::new(500.0, 100.0),
                iced::Point::new(200.0, 120.0)
            ))
        );
        let _ = app.view_main();
        editor(
            &mut app,
            Msg::DropOn(TreeTarget::ToolbarItem("TB_Draw".into(), 0)),
        );
        editor(&mut app, Msg::DragEnd);
        let draw = app.cui.resolved().toolbar("TB_Draw").cloned().unwrap();
        assert!(
            matches!(&draw.items[1], ToolbarItem::Tool(t) if crate::ui::cui::command::same_macro(&t.command, "CIRCLE"))
        );
        let state = app.cui_editor.as_ref().unwrap();
        assert!(state.drag.is_none() && state.drag_at.is_none());

        // A double-click adds after the picked item: the one just dropped.
        editor(&mut app, Msg::DragTool(tool("ARC")));
        editor(&mut app, Msg::AddTool(tool("ARC")));
        let draw = app.cui.resolved().toolbar("TB_Draw").cloned().unwrap();
        assert!(
            matches!(&draw.items[2], ToolbarItem::Tool(t) if crate::ui::cui::command::same_macro(&t.command, "ARC"))
        );
        let _ = crate::ui::cui::store::save_user(&Default::default());
    }
}

/// Manage lists a toolbar of the user's as added; unchecked, OK puts
/// it back (gone), and Apply makes that so. Revert to defaults unchecks
/// everything, Retain customizations checks it again.
#[test]
fn manage_puts_an_unchecked_change_back() {
    use crate::ui::cui::changes::{Kind, Part};
    let _file = crate::app::update::customization_file_lock();
    let _ = crate::ui::cui::store::save_user(&Default::default());
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.open_customize(Some("TB_Draw".into()));
    add_toolbar(&mut app, "Mine");
    let list = crate::ui::cui::changes::changes(&app.cui);
    let mine = list
        .iter()
        .find(|c| c.part == Part::Toolbar("TB_Mine".into()))
        .expect("the new toolbar is listed");
    assert_eq!(mine.kind, Kind::Added);

    send(&mut app, Msg::Dialog(Some(Dialog::Manage)));
    send(&mut app, Msg::ManageAll(false));
    assert!(!app.cui_editor.as_ref().unwrap().manage.unchecked.is_empty());
    send(&mut app, Msg::ManageAll(true));
    assert!(app.cui_editor.as_ref().unwrap().manage.unchecked.is_empty());
    send(
        &mut app,
        Msg::ManageCheck(Part::Toolbar("TB_Mine".into()), false),
    );
    send(&mut app, Msg::ManageOk);
    assert!(app.cui_editor.as_ref().unwrap().dialog.is_none());
    assert!(draft(&app).resolved().toolbar("TB_Mine").is_none());
    send(&mut app, Msg::Apply);
    assert!(app.cui.resolved().toolbar("TB_Mine").is_none());
    let _ = crate::ui::cui::store::save_user(&Default::default());
}

/// Menus, the Quick Access Toolbar, the right-click menu and workspaces
/// are edited in the same window, and take effect at once.
#[test]
fn the_other_nodes_edit_menus_qat_context_and_workspaces() {
    let _file = crate::app::update::customization_file_lock();
    use crate::ui::cui::MenuItem;
    use crate::ui::window::cui_editor::Node;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.open_customize(None);

    // Menus: an item at the end of File, renamed, moved up, reverted.
    editor(&mut app, Msg::Node(Node::Menus));
    editor(&mut app, Msg::SelectMenu(("mnFile".into(), Vec::new())));
    add_command(&mut app, "CIRCLE");
    let path = app.cui_editor.as_ref().unwrap().menu.clone().unwrap();
    let last = app.cui.resolved().menu("mnFile").unwrap().items.len() - 1;
    assert_eq!(path, ("mnFile".to_string(), vec![last]));
    editor(&mut app, Msg::Label("&Round".into()));
    editor(&mut app, Msg::Move(true));
    let file = app.cui.resolved().menu("mnFile").cloned().unwrap();
    assert!(
        matches!(&file.items[last - 1], MenuItem::Item(t) if t.title == "&Round" && crate::ui::cui::command::same_macro(&t.command, "CIRCLE"))
    );
    editor(&mut app, Msg::Revert);
    assert!(app.cui.user().menu("mnFile").is_none());

    // A menu of one's own.
    app.cui_editor.as_mut().unwrap().menu_draft = "Mine".into();
    editor(&mut app, Msg::AppendMenu);
    assert!(app.cui.resolved().menus.iter().any(|m| m.title == "Mine"));
    editor(&mut app, Msg::Delete);
    assert!(!app.cui.resolved().menus.iter().any(|m| m.title == "Mine"));

    // The QAT: a tool added after the picked item, then taken out.
    editor(&mut app, Msg::Node(Node::Qat));
    let before = app.cui.resolved().qat.as_ref().map_or(0, |q| q.items.len());
    editor(&mut app, Msg::SelectQat(0));
    add_command(&mut app, "CIRCLE");
    let qat = app.cui.resolved().qat.clone().unwrap();
    assert_eq!(qat.items.len(), before + 1);
    assert!(
        matches!(&qat.items[1], ToolbarItem::Tool(t) if crate::ui::cui::command::same_macro(&t.command, "CIRCLE"))
    );
    editor(&mut app, Msg::Delete);
    assert_eq!(app.cui.resolved().qat.as_ref().unwrap().items.len(), before);
    editor(&mut app, Msg::Revert);
    assert!(app.cui.user().qat.is_none());

    // A right-click menu, edited as a menu: a submenu deleted is gone
    // from the menu shown with nothing selected, a command added after
    // the picked row shows, a row dragged onto another takes its place,
    // and Revert brings back the shipped menu.
    use crate::ui::cui::shortcut::DEFAULT;
    use crate::ui::popup::context_menu::MenuAction;
    editor(&mut app, Msg::Node(Node::ShortcutMenus));
    let shown = |app: &OpenCADStudio| -> Vec<MenuAction> {
        app.current_context_menu()
            .selectable()
            .into_iter()
            .map(|s| s.action)
            .collect()
    };
    let clipboard =
        MenuAction::ToggleSubmenu(crate::ui::popup::context_menu::SubmenuId::Clipboard);
    assert!(shown(&app).contains(&clipboard));
    let default = app.cui.resolved().shortcut_menu(DEFAULT).unwrap().clone();
    let at = default
        .items
        .iter()
        .position(|i| matches!(i, MenuItem::Sub(s) if s.alias == "mnClipboard"))
        .unwrap();
    editor(&mut app, Msg::SelectMenu((DEFAULT.into(), vec![at])));
    editor(&mut app, Msg::Delete);
    assert!(!shown(&app).contains(&clipboard));
    assert!(app.cui.user().shortcut_menu(DEFAULT).is_some());
    editor(&mut app, Msg::SelectMenu((DEFAULT.into(), vec![0])));
    add_command(&mut app, "CIRCLE");
    let circle = MenuAction::Command("CIRCLE".into());
    assert!(shown(&app).contains(&circle));
    let menu = |app: &OpenCADStudio| {
        app.cui
            .resolved()
            .shortcut_menu(DEFAULT)
            .unwrap()
            .items
            .clone()
    };
    assert!(
        matches!(&menu(&app)[1], MenuItem::Item(t) if crate::ui::cui::command::same_macro(&t.command, "CIRCLE"))
    );
    editor(&mut app, Msg::SelectMenu((DEFAULT.into(), vec![1])));
    editor(
        &mut app,
        Msg::DropOn(TreeTarget::Menu((DEFAULT.into(), vec![0]))),
    );
    assert!(
        matches!(&menu(&app)[0], MenuItem::Item(t) if crate::ui::cui::command::same_macro(&t.command, "CIRCLE"))
    );
    editor(&mut app, Msg::SelectMenu((DEFAULT.into(), Vec::new())));
    editor(&mut app, Msg::Revert);
    assert!(app.cui.user().shortcut_menu(DEFAULT).is_none());
    assert!(shown(&app).contains(&clipboard));
    assert!(!shown(&app).contains(&circle));

    // Workspaces: the one in use follows a toolbar taken out, once
    // applied.
    editor(&mut app, Msg::Node(Node::Workspaces));
    let _ = app.set_workspace("Classic");
    let alias = app.cui.resolved().workspace("Classic").unwrap().toolbars[0]
        .alias
        .clone();
    assert!(app.toolbar_layout().is_shown(&alias));
    use crate::ui::window::cui_editor::workspaces::WsEdit;
    let ws = |e: WsEdit| Msg::Ws(e);
    use crate::ui::cui::edit_workspace::WsList;
    editor(
        &mut app,
        ws(WsEdit::Remove("Classic".into(), WsList::Toolbars, 0)),
    );
    editor(&mut app, Msg::Apply);
    assert!(!app.toolbar_layout().is_shown(&alias));
    assert!(!app
        .cui
        .resolved()
        .workspace("Classic")
        .unwrap()
        .toolbars
        .iter()
        .any(|t| t.alias == alias));
    editor(
        &mut app,
        ws(WsEdit::Add("Classic".into(), WsList::Toolbars, Some(0))),
    );
    editor(&mut app, Msg::DialogPicked(alias.clone()));
    editor(&mut app, Msg::DialogOk);
    editor(&mut app, Msg::Apply);
    assert!(app.toolbar_layout().is_shown(&alias));
    let _ = crate::ui::cui::store::save_user(&Default::default());
}
