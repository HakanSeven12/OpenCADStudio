use super::*;

/// The dialog over the drawing that has the keyboard, in the focused
/// main window, is the active one; a press on the drawing makes it
/// inactive, a press on its frame active again.
#[test]
fn the_dialog_with_the_keyboard_is_the_active_one() {
    let _file = crate::app::update::customization_file_lock();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    // Opened before there is a main window, so it stays a frame over the
    // drawing (as on Android) rather than a window of its own.
    let _ = app.open_customize(None);
    let _ = app.settle_tool_windows();
    let main = iced::window::Id::unique();
    app.windows.main_window = Some(main);
    app.windows.focused_window = Some(main);
    let _ = app.update_root(Message::Noop);
    assert!(app.tool_active(ModalKind::Cui));
    let _ = app.update_root(Message::Viewport(ViewportMsg::LeftPress));
    assert!(!app.tool_active(ModalKind::Cui));
    let _ = app.update_root(Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(
        ModalKind::Cui,
    )));
    assert!(app.tool_active(ModalKind::Cui));
    // Another window of the app has the focus.
    app.windows.focused_window = Some(iced::window::Id::unique());
    assert!(!app.tool_active(ModalKind::Cui));
}

/// A dialog in a window of its own is the active one while that window has
/// the focus, and not while the main window has it.
#[test]
fn a_dialog_in_its_own_window_is_active_while_that_has_the_focus() {
    let _file = crate::app::update::customization_file_lock();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let main = iced::window::Id::unique();
    app.windows.main_window = Some(main);
    let _ = app.open_customize(None);
    let _ = app.settle_tool_windows();
    let own = iced::window::Id::unique();
    app.tool_ui.tool_windows[0].window = Some(own);
    app.windows.focused_window = Some(own);
    assert!(app.tool_active(ModalKind::Cui));
    app.windows.focused_window = Some(main);
    assert!(!app.tool_active(ModalKind::Cui));
}

/// Each edge of a tool dialog moves only its own side: the opposite
/// side stays where it was, and the natural size is the floor.
#[test]
fn a_tool_dialog_resizes_from_the_side_dragged() {
    use iced::window::Direction;
    let _file = crate::app::update::customization_file_lock();
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.open_customize(None);
    let _ = app.settle_tool_windows();
    let drag =
        |app: &mut OpenCADStudio, side: Option<Direction>, from: (f32, f32), to: (f32, f32)| {
            let _ = app.on_tool_grab(ModalKind::Cui, side);
            let _ = app.on_tool_drag_move(Point::new(from.0, from.1));
            let _ = app.on_tool_drag_move(Point::new(to.0, to.1));
            let _ = app.on_tool_drag_release();
            let tool = app
                .tool_ui
                .tool_windows
                .iter()
                .find(|tool| tool.kind == ModalKind::Cui)
                .unwrap();
            (tool.resize, tool.offset)
        };
    // The left edge 40 px out: 40 wider, the centre 20 to the left.
    let (resize, offset) = drag(
        &mut app,
        Some(Direction::West),
        (100.0, 100.0),
        (60.0, 100.0),
    );
    assert_eq!(
        (resize, offset),
        (Vector::new(40.0, 0.0), Vector::new(-20.0, 0.0))
    );
    // The bottom-right corner 10 down and right.
    let (resize, offset) = drag(
        &mut app,
        Some(Direction::SouthEast),
        (0.0, 0.0),
        (10.0, 10.0),
    );
    assert_eq!(
        (resize, offset),
        (Vector::new(50.0, 10.0), Vector::new(-15.0, 5.0))
    );
    // The top edge pulled far down: no smaller than its natural size.
    let (resize, _) = drag(&mut app, Some(Direction::North), (0.0, 0.0), (0.0, 500.0));
    assert_eq!(resize, Vector::new(50.0, 0.0));
}

/// The Customize window stops where its pages still fit; a question
/// keeps the size of its content and other dialogs the general floor.
#[test]
fn the_customize_window_has_a_least_size_of_its_own() {
    use crate::ui::window::cui_editor as customize;
    let small = WindowPlacement {
        x: 0.0,
        y: 0.0,
        w: 600.0,
        h: 90.0,
    };
    assert_eq!(
        least_window_size(ModalKind::Cui, small),
        Size::new(customize::LEAST_WIDTH, customize::LEAST_HEIGHT)
    );
    let question = ModalKind::TraverseNotice;
    assert!(question.fixed_size());
    assert_eq!(least_window_size(question, small), Size::new(600.0, 90.0));
    assert_eq!(
        least_window_size(ModalKind::PlanSheets, small),
        LEAST_WINDOW
    );
}
