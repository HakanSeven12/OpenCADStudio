//! Up and Down in the External References list after a click in it.

use crate::app::{ArrowKey, Message, OpenCADStudio};
use crate::ui::list_keys::ListView;
use crate::ui::messages::ViewportMsg;
use crate::ui::window::xref_manager::{XrefMsg, XrefRowId};
use document::Handle;

/// A drawing with the images `a.png`, `b.png` and `c.png`, and the External
/// References palette open, sorted by name (the scan does not keep the
/// drawing's order); the image entity of each.
fn app_with_images() -> (OpenCADStudio, Vec<Handle>) {
    use document::objects::{ImageDefinition, ObjectType};
    let mut app = OpenCADStudio::new_for_test();
    let _ = app.automation_op(r#"{"op":"new"}"#);
    let mut images = Vec::new();
    for name in ["a.png", "b.png", "c.png"] {
        let doc = &mut app.tabs[app.active_tab].scene.session.document;
        let def_handle = doc.allocate_handle();
        let mut def = ImageDefinition::with_dimensions(name.to_string(), 8, 8);
        def.handle = def_handle;
        doc.objects
            .insert(def_handle, ObjectType::ImageDefinition(def));
        let mut image =
            document::entities::RasterImage::new(name, document::types::Vector3::ZERO, 8.0, 8.0);
        image.definition_handle = Some(def_handle);
        images.push(
            doc.add_entity(document::EntityType::RasterImage(Box::new(image)))
                .unwrap(),
        );
    }
    app.panels_shown.show_external_references = true;
    app.dock_open_at_default(crate::ui::dock::PanelId::ExternalReferences);
    app.refresh_xref_manager();
    app.xref_ui.xref_manager.sort = Some((0, true));
    (app, images)
}

fn row(app: &OpenCADStudio, saved_path: &str) -> XrefRowId {
    let entry = app
        .xref_ui
        .xref_manager
        .entries
        .iter()
        .find(|e| e.saved_path == saved_path)
        .expect("the image's row");
    XrefRowId::of(entry.key, &entry.saved_path)
}

fn click(app: &mut OpenCADStudio, saved_path: &str) {
    let row = row(app, saved_path);
    let _ = app.update(Message::Xref(XrefMsg::ManagerSelect(row)));
}

fn arrow(direction: ArrowKey) -> Message {
    Message::ArrowKeyPressed {
        direction,
        shortcut: String::new(),
        extend_selection: false,
    }
}

/// The saved paths of the selected rows.
fn selected(app: &OpenCADStudio) -> Vec<&str> {
    let panel = &app.xref_ui.xref_manager;
    let mut paths: Vec<&str> = panel
        .selected
        .iter()
        .map(|&index| panel.entries[index].saved_path.as_str())
        .collect();
    paths.sort_unstable();
    paths
}

fn highlighted(app: &OpenCADStudio) -> Vec<Handle> {
    app.tabs[app.active_tab]
        .scene
        .box_hover_highlights()
        .iter()
        .copied()
        .collect()
}

#[test]
fn xref_rename_image_escape_undo_and_redo_preserve_the_selection_and_file() {
    use crate::ui::messages::HistoryMsg;
    use crate::ui::window::shortcuts::ShortcutMsg;
    let (mut app, images) = app_with_images();
    let id = row(&app, "a.png");
    let send = |app: &mut OpenCADStudio, msg| {
        let _ = app.update(Message::Xref(msg));
    };
    let check = |app: &OpenCADStudio, expected: &str| {
        let panel = &app.xref_ui.xref_manager;
        assert_eq!(panel.entries[panel.row_index(&id).unwrap()].name, expected);
        assert_eq!(selected(app), ["a.png"]);
        let doc = &app.tabs[app.active_tab].scene.session.document;
        assert!(matches!(doc.get_entity(images[0]), Some(document::EntityType::RasterImage(img))
            if img.file_path == "a.png" && img.definition_handle == Some(Handle::new(id.key))));
    };
    send(&mut app, XrefMsg::RenameStart(id.clone()));
    send(&mut app, XrefMsg::RenameInput("discard".into()));
    let _ = app.update(Message::Shortcut(ShortcutMsg::Pressed("ESCAPE".into())));
    assert!(app.xref_ui.xref_manager.rename.is_none());
    check(&app, "a.png");

    send(&mut app, XrefMsg::RenameStart(id.clone()));
    send(&mut app, XrefMsg::RenameInput("Ortho".into()));
    let other = row(&app, "b.png");
    send(&mut app, XrefMsg::RenameApply(other));
    check(&app, "a.png");
    send(&mut app, XrefMsg::RenameApply(id.clone()));
    check(&app, "Ortho");
    let _ = app.update(Message::History(HistoryMsg::Undo));
    app.refresh_xref_manager();
    check(&app, "a.png");
    let _ = app.update(Message::History(HistoryMsg::Redo));
    app.refresh_xref_manager();
    check(&app, "Ortho");
}

#[test]
fn after_a_click_up_and_down_select_the_next_reference_as_a_click_does() {
    let (mut app, images) = app_with_images();
    click(&mut app, "a.png");
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(selected(&app), ["b.png"]);
    assert_eq!(
        highlighted(&app),
        [images[1]],
        "the reached image lights in the drawing"
    );
    let _ = app.update(arrow(ArrowKey::Down));
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(selected(&app), ["c.png"], "the last reference: Down stops");
    for _ in 0..3 {
        let _ = app.update(arrow(ArrowKey::Up));
    }
    assert_eq!(
        selected(&app),
        ["a.png"],
        "the first reference: Up stops, and does not go to the drawing's own row"
    );
}

#[test]
fn the_arrows_follow_the_sorted_order() {
    let (mut app, _) = app_with_images();
    // Reference name, descending.
    app.xref_ui.xref_manager.sort = Some((0, false));
    click(&mut app, "c.png");
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(selected(&app), ["b.png"]);
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(selected(&app), ["a.png"]);
}

#[test]
fn an_arrow_leaves_a_selection_of_several_with_one_reference() {
    let (mut app, _) = app_with_images();
    click(&mut app, "a.png");
    app.keys.ctrl_down = true;
    click(&mut app, "c.png");
    app.keys.ctrl_down = false;
    assert_eq!(selected(&app), ["a.png", "c.png"]);
    let _ = app.update(arrow(ArrowKey::Up));
    assert_eq!(selected(&app), ["b.png"], "one step from the anchor, c.png");
}

#[test]
fn a_click_in_the_drawing_hands_the_arrows_back() {
    let (mut app, _) = app_with_images();
    click(&mut app, "a.png");
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(selected(&app), ["a.png"]);
}

#[test]
fn the_list_scrolls_to_keep_the_reached_reference_in_view() {
    let (mut app, _) = app_with_images();
    click(&mut app, "a.png");
    // The drawing's own row and three references, 20 high, two in view.
    let _ = app.update(Message::Xref(XrefMsg::ManagerListScrolled(ListView {
        offset: 0.0,
        height: 40.0,
        content: 80.0,
    })));
    let offset = |app: &OpenCADStudio| app.xref_ui.xref_manager.list_view.unwrap().offset;
    let _ = app.update(arrow(ArrowKey::Down));
    assert!(
        offset(&app) > 0.0,
        "b.png is the third row: the list scrolls"
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_arrows_work_in_the_palettes_own_window() {
    use crate::app::tool_windows::Detached;
    use crate::ui::dock::PanelId;
    let (mut app, _) = app_with_images();
    app.windows.main_window = Some(iced::window::Id::unique());
    app.windows.main_window_at = Some(iced::Point::ORIGIN);
    let _ = app.detach_panel(PanelId::ExternalReferences);
    let _ = app.update_root(Message::Noop);
    let window = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == Detached::Panel(PanelId::ExternalReferences))
        .expect("its own window")
        .id;
    click(&mut app, "a.png");
    let _ = app.os_window_key(window, "ARROWDOWN".into());
    assert_eq!(selected(&app), ["b.png"]);
    let _ = app.os_window_key(window, "ARROWUP".into());
    assert_eq!(selected(&app), ["a.png"]);
    // Esc still gives the keys back there.
    let _ = app.os_window_key(window, "ESCAPE".into());
    assert!(!app.xref_ui.xref_manager.keys_active);
}
