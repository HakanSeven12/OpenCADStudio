//! Up and Down in the Files palette's list after a click in it.

use std::path::{Path, PathBuf};

use crate::app::{ArrowKey, Message, OpenCADStudio};
use crate::ui::list_keys::ListView;
use crate::ui::messages::ViewportMsg;
use crate::ui::window::files_palette::FilesMsg;

/// The open palette on a folder of its own (tests run in parallel): `Sub`,
/// then `A.dwg`, `B.dwg` and `Plan.dwg`.
fn app_with_folder(test: &str) -> (OpenCADStudio, PathBuf) {
    let dir = std::env::temp_dir().join(format!(
        "ocs-files-palette-keys-{test}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("Sub")).unwrap();
    for name in ["A.dwg", "B.dwg", "Plan.dwg"] {
        std::fs::write(dir.join(name), b"").unwrap();
    }
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.run_command_line("FILESPALETTE");
    let _ = app.on_files_palette(FilesMsg::Picked(Ok(dir.clone())));
    (app, dir)
}

fn arrow(direction: ArrowKey) -> Message {
    Message::ArrowKeyPressed {
        direction,
        shortcut: String::new(),
        extend_selection: false,
    }
}

fn click(app: &mut OpenCADStudio, path: PathBuf) {
    let _ = app.on_files_palette(FilesMsg::Press(path.clone()));
    let _ = app.on_files_palette(FilesMsg::Release(path));
}

fn selected(app: &OpenCADStudio) -> Option<&Path> {
    app.palettes.files_palette.selected.as_deref()
}

#[test]
fn after_a_click_up_and_down_step_through_the_entries_and_stop_at_the_ends() {
    let (mut app, dir) = app_with_folder("step");
    click(&mut app, dir.join("Sub"));
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(selected(&app), Some(dir.join("A.dwg").as_path()));
    assert!(
        app.block_dialogs.block_palette.pressed.is_none(),
        "an arrow selects only: no drag starts"
    );
    let _ = app.update(arrow(ArrowKey::Down));
    let _ = app.update(arrow(ArrowKey::Down));
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(
        selected(&app),
        Some(dir.join("Plan.dwg").as_path()),
        "the last entry: Down stops"
    );
    for _ in 0..4 {
        let _ = app.update(arrow(ArrowKey::Up));
    }
    assert_eq!(
        selected(&app),
        Some(dir.join("Sub").as_path()),
        "the first entry: Up stops"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_arrows_step_through_the_entries_the_filter_shows() {
    let (mut app, dir) = app_with_folder("filter");
    click(&mut app, dir.join("Sub"));
    let _ = app.on_files_palette(FilesMsg::Filter(".dwg".into()));
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(
        selected(&app),
        Some(dir.join("A.dwg").as_path()),
        "from an entry the filter hides, the first shown"
    );
    let _ = app.on_files_palette(FilesMsg::Filter("a".into()));
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(
        selected(&app),
        Some(dir.join("Plan.dwg").as_path()),
        "B.dwg is hidden: passed over"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_a_click_in_the_list_the_arrows_are_not_the_lists() {
    let (mut app, dir) = app_with_folder("no-click");
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(selected(&app), None);
    click(&mut app, dir.join("A.dwg"));
    // A click in the drawing hands the keys back.
    let _ = app.update(Message::Viewport(ViewportMsg::LeftPress));
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(selected(&app), Some(dir.join("A.dwg").as_path()));
    // So does typing a command.
    click(&mut app, dir.join("A.dwg"));
    let _ = app.update(Message::CommandInput("L".into()));
    let _ = app.update(arrow(ArrowKey::Down));
    assert_eq!(selected(&app), Some(dir.join("A.dwg").as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn left_and_right_are_not_the_lists() {
    let (mut app, dir) = app_with_folder("left-right");
    click(&mut app, dir.join("A.dwg"));
    assert!(app.files_palette_arrow(ArrowKey::Right).is_none());
    assert!(app.files_palette_arrow(ArrowKey::Left).is_none());
    assert_eq!(selected(&app), Some(dir.join("A.dwg").as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_list_scrolls_to_keep_the_reached_entry_in_view() {
    let (mut app, dir) = app_with_folder("scroll");
    click(&mut app, dir.join("Sub"));
    // Four rows of 20, two in view.
    let _ = app.on_files_palette(FilesMsg::ListScrolled(ListView {
        offset: 0.0,
        height: 40.0,
        content: 80.0,
    }));
    let _ = app.update(arrow(ArrowKey::Down));
    let view = |app: &OpenCADStudio| app.palettes.files_palette.list_view.unwrap().offset;
    assert_eq!(view(&app), 0.0, "the second row is in view");
    let _ = app.update(arrow(ArrowKey::Down));
    assert!(view(&app) > 0.0, "the third row: the list scrolls down");
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_arrows_work_in_the_palettes_own_window() {
    use crate::app::tool_windows::Detached;
    use crate::ui::dock::PanelId;
    let (mut app, dir) = app_with_folder("window");
    app.windows.main_window = Some(iced::window::Id::unique());
    app.windows.main_window_at = Some(iced::Point::ORIGIN);
    let _ = app.detach_panel(PanelId::Files);
    let _ = app.update_root(Message::Noop);
    let window = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == Detached::Panel(PanelId::Files))
        .expect("its own window")
        .id;
    click(&mut app, dir.join("Sub"));
    let _ = app.os_window_key(window, "ARROWDOWN".into());
    assert_eq!(selected(&app), Some(dir.join("A.dwg").as_path()));
    let _ = app.os_window_key(window, "ARROWUP".into());
    assert_eq!(selected(&app), Some(dir.join("Sub").as_path()));
    let _ = std::fs::remove_dir_all(&dir);
}
