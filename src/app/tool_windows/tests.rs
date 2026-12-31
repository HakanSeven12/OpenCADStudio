use super::*;
use crate::ui::messages::OsWindowMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::messages::SpaceMouseMsg;
use crate::ui::messages::TabMsg;

#[test]
fn a_taller_dialog_at_a_shared_position_clears_the_taskbar() {
    // #5442: measured outer heights on a 2560 x 1600 screen at 150%.
    assert_eq!(fit_dialog_axis(1227, 296, 0, 1528), (1227, 296));
    assert_eq!(fit_dialog_axis(1227, 1426, 0, 1528), (102, 1426));
    assert_eq!(fit_dialog_axis(102, 1426, 0, 1528), (102, 1426));
}

#[test]
fn a_dialog_fits_an_offset_work_area_even_when_larger_than_it() {
    assert_eq!(fit_dialog_axis(-300, 720, -1920, 0), (-720, 720));
    assert_eq!(fit_dialog_axis(-1980, 720, -1920, 0), (-1920, 720));
    assert_eq!(fit_dialog_axis(1200, 1800, 48, 1080), (48, 1032));
}

/// A prompt opens over the main window on whichever monitor it is, not
/// centred on the primary one; with the main window's place unknown the
/// placement is left alone (centred by the system).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn prompt_is_centred_over_the_main_window() {
    let prompt = WindowPlacement {
        x: f32::NAN,
        y: f32::NAN,
        w: 400.0,
        h: 200.0,
    };
    // Main window on a second monitor to the right, 1600 x 900 logical, scale 1.5.
    let placed = centred_over_main(prompt, Some(Point::new(1920.0, 0.0)), (1600.0, 900.0), 1.5);
    assert_eq!((placed.x, placed.y), ((1920.0 + 600.0) * 1.5, 350.0 * 1.5));
    assert_eq!((placed.w, placed.h), (400.0, 200.0));
    let unknown = centred_over_main(prompt, None, (1600.0, 900.0), 1.5);
    assert!(unknown.x.is_nan() && unknown.y.is_nan());
}

/// An unplaced window must not make the whole settings file unreadable.
#[test]
fn unplaced_window_round_trips_through_settings() {
    let placement = WindowPlacement {
        x: f32::NAN,
        y: f32::NAN,
        w: 300.0,
        h: 200.0,
    };
    let json = serde_json::to_string(&placement).unwrap();
    let back: WindowPlacement = serde_json::from_str(&json).unwrap();
    assert!(back.x.is_nan() && back.y.is_nan());
    assert_eq!((back.w, back.h), (300.0, 200.0));
}

/// The messages a press on widget `id` in `element` sends.
#[cfg(not(target_arch = "wasm32"))]
fn press(element: Element<'_, Message>, id: &'static str) -> Vec<Message> {
    let mut ui = iced_test::simulator::Simulator::with_size(
        iced::Settings::default(),
        (1400.0, 900.0),
        element,
    );
    ui.click(iced::widget::Id::new(id))
        .expect("the button is drawn");
    ui.into_messages().collect()
}

fn press_text(element: Element<'_, Message>, label: &'static str) -> Vec<Message> {
    let mut ui = iced_test::simulator::Simulator::with_size(
        iced::Settings::default(),
        (1400.0, 900.0),
        element,
    );
    ui.click(label).expect("the button is drawn");
    ui.into_messages().collect()
}

/// Press the button labelled `label` in the open tool frames and run
/// what it sends, as iced does.
fn press_in_tools(app: &mut OpenCADStudio, label: &'static str) {
    let sent = press_text(app.with_tool_windows(Space::new().into()), label);
    assert!(!sent.is_empty(), "{label} sent nothing");
    for msg in sent {
        let _ = app.update_root(msg);
    }
}

/// A real key press, through the app's own event listener.
#[cfg(not(target_arch = "wasm32"))]
fn key(app: &mut OpenCADStudio, key: iced::keyboard::Key, text: &str) {
    use iced::keyboard::{key::NativeCode, key::Physical, Event, Location, Modifiers};
    let main = MAIN_WINDOW
        .lock()
        .ok()
        .and_then(|main| *main)
        .unwrap_or_else(iced::window::Id::unique);
    let event = iced::Event::Keyboard(Event::KeyPressed {
        key: key.clone(),
        modified_key: key,
        physical_key: Physical::Unidentified(NativeCode::Unidentified),
        location: Location::Standard,
        modifiers: Modifiers::empty(),
        text: (!text.is_empty()).then(|| text.into()),
        repeat: false,
    });
    if let Some(msg) =
        crate::app::view::main_window_event(event, iced::event::Status::Ignored, main)
    {
        let _ = app.update_root(msg);
    }
}

/// FILTER and Quick Select open as floating tool windows of their own
/// (parked, not the one modal in the main window) and go with their
/// dialog state.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn filter_and_quick_select_open_as_floating_tool_windows() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"FILTER"}"#);
    let _ = app.update_root(Message::Noop);
    assert!(app.dialogs.filter_dialog.is_some());
    assert!(app.tool_open(ModalKind::Filter), "FILTER has no window");
    assert!(app.active_modal.is_none(), "FILTER is modal");
    app.dialogs.filter_dialog = None;
    let _ = app.update_root(Message::Noop);
    assert!(!app.tool_open(ModalKind::Filter));
    app.automation_op(r#"{"op":"run","cmd":"QSELECT"}"#);
    let _ = app.update_root(Message::Noop);
    assert!(app.dialogs.qselect.is_some());
    assert!(
        app.tool_open(ModalKind::QuickSelect),
        "no Quick Select window"
    );
    assert!(app.active_modal.is_none(), "Quick Select is modal");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn keys_go_to_the_dialog_that_has_the_keyboard() {
    use iced::keyboard::{key::Named, Key};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.automation_op(r#"{"op":"run","cmd":"BLOCK"}"#);
    let _ = app.update_root(Message::Noop);
    assert!(app.tool_open(ModalKind::BlockDefinition) && app.active_modal.is_none());
    // Typing stays out of the command line behind it.
    key(&mut app, Key::Character("l".into()), "l");
    assert_eq!(app.command_line.input, "");
    // Enter answers it: no name yet, so it says so and stays.
    key(&mut app, Key::Named(Named::Enter), "\r");
    let state = app
        .block_dialogs
        .block_definition
        .as_ref()
        .expect("still open");
    assert!(state.error_message.is_some(), "Enter pressed OK");
    assert!(app.tool_open(ModalKind::BlockDefinition));
    // A press on the drawing gives the keyboard back: typing reaches the
    // command line and Esc does not close the dialog.
    let _ = app.update_root(Message::Viewport(ViewportMsg::LeftPress));
    key(&mut app, Key::Character("l".into()), "l");
    assert_eq!(app.command_line.input, "l");
    key(&mut app, Key::Named(Named::Escape), "");
    assert!(app.tool_open(ModalKind::BlockDefinition));
    // A press on its frame takes it again: Esc first dismisses its
    // warning, then closes it.
    let _ = app.update_root(Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(
        ModalKind::BlockDefinition,
    )));
    key(&mut app, Key::Named(Named::Escape), "");
    assert!(app
        .block_dialogs
        .block_definition
        .as_ref()
        .unwrap()
        .error_message
        .is_none());
    assert!(app.tool_open(ModalKind::BlockDefinition));
    key(&mut app, Key::Named(Named::Escape), "");
    assert!(!app.tool_open(ModalKind::BlockDefinition));
}

/// A real arrow key event in a dialog's window of its own.
#[cfg(not(target_arch = "wasm32"))]
fn arrow_event(
    named: iced::keyboard::key::Named,
    modifiers: iced::keyboard::Modifiers,
) -> iced::Event {
    use iced::keyboard::{key::NativeCode, key::Physical, Event, Key, Location};
    iced::Event::Keyboard(Event::KeyPressed {
        key: Key::Named(named),
        modified_key: Key::Named(named),
        physical_key: Physical::Unidentified(NativeCode::Unidentified),
        location: Location::Standard,
        modifiers,
        text: None,
        repeat: false,
    })
}

/// A dialog's window of its own passes all four arrows to the dialog,
/// with Shift for a list that extends its selection; a text field keeps
/// the arrows it takes.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_dialog_window_passes_every_arrow_and_shift_to_its_dialog() {
    use iced::event::Status;
    use iced::keyboard::{key::Named, Modifiers};
    let id = iced::window::Id::unique();
    for (named, modifiers, name) in [
        (Named::ArrowLeft, Modifiers::empty(), "ARROWLEFT"),
        (Named::ArrowRight, Modifiers::empty(), "ARROWRIGHT"),
        (Named::ArrowDown, Modifiers::empty(), "ARROWDOWN"),
        (Named::ArrowUp, Modifiers::SHIFT, "SHIFT+ARROWUP"),
        (Named::ArrowDown, Modifiers::SHIFT, "SHIFT+ARROWDOWN"),
    ] {
        let message = crate::app::view::window_event_with_context(
            arrow_event(named, modifiers),
            Status::Ignored,
            id,
            false,
        );
        assert!(
            matches!(&message, Some(Message::OsWindow(OsWindowMsg::Key(window, key)))
                if *window == id && key == name),
            "{name}"
        );
    }
    let captured = crate::app::view::window_event_with_context(
        arrow_event(Named::ArrowLeft, Modifiers::empty()),
        Status::Captured,
        id,
        false,
    );
    assert!(captured.is_none(), "a focused text field keeps Left");
}

/// Left and Right reach the Point Style grid in its window of its own.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_point_style_grid_in_its_own_window_takes_left_and_right() {
    use iced::event::Status;
    use iced::keyboard::{key::Named, Modifiers};
    let mut app = OpenCADStudio::new_for_test();
    let main = iced::window::Id::unique();
    app.windows.main_window = Some(main);
    app.tabs[app.active_tab]
        .scene
        .session
        .document
        .header
        .point_display_mode = 0;
    app.begin_point_style_dialog();
    // Parked as an update parks it: a measure before that belongs to
    // the modal and a new tool is measured afresh.
    let _ = app.update_root(Message::Noop);
    let window = dialog_window(&mut app, ModalKind::PointStyle);
    let press = |app: &mut OpenCADStudio, named| {
        let event = arrow_event(named, Modifiers::empty());
        if let Some(message) =
            crate::app::view::window_event_with_context(event, Status::Ignored, window.id, false)
        {
            let _ = app.update_root(message);
        }
    };
    press(&mut app, Named::ArrowRight);
    assert_eq!(app.point_ui.point_mode_buf, Some(1));
    press(&mut app, Named::ArrowDown);
    assert_eq!(app.point_ui.point_mode_buf, Some(33));
    press(&mut app, Named::ArrowLeft);
    assert_eq!(app.point_ui.point_mode_buf, Some(32));
}

/// Queued and separately clicked closes must never raise the main window
/// while the next native question is opening.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn sequential_unsaved_questions_keep_keyboard_focus() {
    use iced::event::Status;
    use iced::keyboard::{key::NativeCode, key::Physical, Event, Key, Location, Modifiers};

    for native in [false, true] {
        for queued in [false, true] {
            let mut app = OpenCADStudio::new_for_test();
            let first = app.push_test_document();
            let second = app.push_test_document();
            for tab in &mut app.tabs {
                if tab.id == first || tab.id == second {
                    tab.dirty = true;
                }
            }
            let main = iced::window::Id::unique();
            if native {
                app.windows.main_window = Some(main);
            }
            let open = if queued {
                Message::DocTab(crate::ui::messages::DocTabMsg::CloseAll)
            } else {
                Message::Tab(TabMsg::Close(first))
            };
            let opening_targets = focus_targets(app.update_root(open));
            if native {
                assert!(
                    !opening_targets.contains(&main),
                    "opening must not race dialog focus"
                );
            }
            let target = if native {
                dialog_window(&mut app, ModalKind::Unsaved).id
            } else {
                main
            };
            let send_n = |app: &mut OpenCADStudio| {
                let key = Key::Character("n".into());
                let event = iced::Event::Keyboard(Event::KeyPressed {
                    key: key.clone(),
                    modified_key: key,
                    physical_key: Physical::Unidentified(NativeCode::Unidentified),
                    location: Location::Standard,
                    modifiers: Modifiers::empty(),
                    text: Some("n".into()),
                    repeat: false,
                });
                let message = crate::app::view::window_event_with_context(
                    event,
                    Status::Ignored,
                    target,
                    target == main,
                )
                .expect("key reaches listener");
                focus_targets(app.update_root(message))
            };
            let targets = send_n(&mut app);
            assert!(!app.tabs.iter().any(|tab| tab.id == first));
            assert!(app.tabs.iter().any(|tab| tab.id == second));
            if !queued {
                assert!(!app.tool_open(ModalKind::Unsaved));
                let targets = focus_targets(app.update_root(Message::Tab(TabMsg::Close(second))));
                if native {
                    assert!(
                        !targets.contains(&main),
                        "second independent close must not race focus"
                    );
                }
            }
            assert!(app.tool_open(ModalKind::Unsaved));
            if native {
                if queued {
                    assert!(
                        !targets.contains(&main),
                        "must not focus command window while the next prompt opens"
                    );
                }
                let new_target = dialog_window(&mut app, ModalKind::Unsaved).id;
                let event = iced::Event::Keyboard(Event::KeyPressed {
                    key: Key::Character("n".into()),
                    modified_key: Key::Character("n".into()),
                    physical_key: Physical::Unidentified(NativeCode::Unidentified),
                    location: Location::Standard,
                    modifiers: Modifiers::empty(),
                    text: Some("n".into()),
                    repeat: false,
                });
                let message = crate::app::view::window_event_with_context(
                    event,
                    Status::Ignored,
                    new_target,
                    false,
                )
                .expect("key reaches next dialog");
                let _ = app.update_root(message);
            } else {
                assert_eq!(app.windows.keyboard_tool, Some(ModalKind::Unsaved));
                let _ = send_n(&mut app);
            }
            assert!(!app.tabs.iter().any(|tab| tab.id == second));
            assert_eq!(app.command_line.input, "");
        }
    }
}

/// Real events traverse the listener and both kinds of tool window.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn unsaved_shortcuts_follow_keyboard_focus_and_preserve_close_actions() {
    use iced::event::Status;
    use iced::keyboard::{key::NativeCode, key::Physical, Event, Key, Location, Modifiers};

    fn send(
        app: &mut OpenCADStudio,
        id: iced::window::Id,
        main: iced::window::Id,
        ch: &str,
        modifiers: Modifiers,
        status: Status,
    ) {
        let key = Key::Character(ch.into());
        let event = iced::Event::Keyboard(Event::KeyPressed {
            key: key.clone(),
            modified_key: key,
            physical_key: Physical::Unidentified(NativeCode::Unidentified),
            location: Location::Standard,
            modifiers,
            text: Some(ch.into()),
            repeat: false,
        });
        if let Some(message) =
            crate::app::view::window_event_with_context(event, status, id, id == main)
        {
            let _ = app.update_root(message);
        }
    }
    for native in [false, true] {
        for letter in ["c", "N", "s"] {
            let mut app = OpenCADStudio::new_for_test();
            let id = app.push_test_document();
            let index = app.tabs.len() - 1;
            app.active_tab = index;
            app.tabs[index].dirty = true;
            let main = iced::window::Id::unique();
            if native {
                app.windows.main_window = Some(main);
            }
            let _ = app.update_root(Message::Tab(TabMsg::Close(id)));
            assert!(app.tool_open(ModalKind::Unsaved));
            let target = if native {
                dialog_window(&mut app, ModalKind::Unsaved).id
            } else {
                main
            };
            send(
                &mut app,
                target,
                main,
                "n",
                Modifiers::empty(),
                Status::Captured,
            );
            send(
                &mut app,
                target,
                main,
                "n",
                Modifiers::CTRL,
                Status::Ignored,
            );
            assert!(app.tool_open(ModalKind::Unsaved));
            assert!(app.tabs.iter().any(|tab| tab.id == id));
            // The drawing, not the question, owns these keys until the
            // frame is raised again. A separate window is isolated by id.
            if !native {
                let _ = app.update_root(Message::Viewport(ViewportMsg::LeftPress));
            }
            send(
                &mut app,
                main,
                main,
                "n",
                Modifiers::empty(),
                Status::Ignored,
            );
            assert!(app.tabs.iter().any(|tab| tab.id == id));
            assert!(app.tool_open(ModalKind::Unsaved));
            if !native {
                let _ = app.update_root(Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(
                    ModalKind::Unsaved,
                )));
            }
            send(
                &mut app,
                target,
                main,
                letter,
                Modifiers::empty(),
                Status::Ignored,
            );
            match letter {
                "c" => {
                    assert!(app.pending.pending_close.is_none());
                    assert!(app.tabs.iter().any(|tab| tab.id == id && tab.dirty));
                }
                "N" => assert!(!app.tabs.iter().any(|tab| tab.id == id)),
                "s" => {
                    assert!(app.tabs.iter().any(|tab| tab.id == id));
                    assert!(
                        app.save_dialog.save_dialog_for_unsaved,
                        "save starts the existing save flow"
                    );
                }
                _ => unreachable!(),
            }
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_dialog_that_picks_on_the_drawing_comes_back_with_the_pick() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    app.tabs[i].scene.add_entity(document::EntityType::Line(
        document::entities::Line::from_points(
            document::types::Vector3::ZERO,
            document::types::Vector3::UNIT_X,
        ),
    ));
    app.automation_op(r#"{"op":"run","cmd":"BLOCK"}"#);
    let _ = app.update_root(Message::Noop);
    // Its own "Select objects" button: the frame steps aside for the pick.
    press_in_tools(&mut app, "Select objects");
    assert!(!app.tool_open(ModalKind::BlockDefinition));
    assert!(app.tabs[app.active_tab].active_cmd.is_some(), "picking");
    // Answered on the command line, with real keys: the keyboard left
    // with the frame.
    for ch in ["A", "L", "L"] {
        key(&mut app, iced::keyboard::Key::Character(ch.into()), ch);
    }
    // Enter takes "ALL", the next ends the selection.
    for _ in 0..2 {
        key(
            &mut app,
            iced::keyboard::Key::Named(iced::keyboard::key::Named::Enter),
            "\r",
        );
    }
    assert!(
        app.tool_open(ModalKind::BlockDefinition),
        "back with the pick"
    );
    let state = app.block_dialogs.block_definition.as_ref().unwrap();
    assert_eq!(state.selected_handles.len(), 1);
}

#[test]
fn a_dialog_opened_from_a_dialog_replaces_it_and_gives_it_back() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    // Plot › Edit… (plot style).
    let _ = app.update_root(Message::Plot(PlotMsg::DialogOpen));
    press_in_tools(&mut app, "Edit…");
    assert!(app.tool_open(ModalKind::Plotstyle) && !app.tool_open(ModalKind::Plot));
    let _ = app.update_root(Message::ToolWindow(
        ModalKind::Plotstyle,
        Box::new(Message::CloseModal),
    ));
    assert!(app.tool_open(ModalKind::Plot) && !app.tool_open(ModalKind::Plotstyle));
    let _ = app.update_root(Message::ToolWindow(
        ModalKind::Plot,
        Box::new(Message::CloseModal),
    ));
    // Insert Table › Table Style….
    app.automation_op(r#"{"op":"run","cmd":"TABLE"}"#);
    let _ = app.update_root(Message::Noop);
    assert!(app.tool_open(ModalKind::InsertTable));
    press_in_tools(&mut app, "Table Style…");
    assert!(app.tool_open(ModalKind::TableStyle) && !app.tool_open(ModalKind::InsertTable));
    let _ = app.update_root(Message::ToolWindow(
        ModalKind::TableStyle,
        Box::new(Message::CloseModal),
    ));
    assert!(app.tool_open(ModalKind::InsertTable) && !app.tool_open(ModalKind::TableStyle));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_dialog_opens_in_a_window_of_its_own() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.windows.main_window = Some(iced::window::Id::unique());
    let measured = Message::ToolWindow(
        ModalKind::About,
        Box::new(Message::Modal(ModalMsg::ContentResized(Size::new(
            400.0, 300.0,
        )))),
    );
    // On the desktop a dialog opens in a window of its own, once its
    // content was laid out off screen, at the size it needs.
    app.active_modal = Some(ModalKind::About);
    let _ = app.update_root(Message::Noop);
    assert!(app.windows.os_windows.is_empty(), "waits for its size");
    assert!(!app.tool_ui.tool_windows[0].in_canvas());
    let _ = app.update_root(measured.clone());
    let window = app
        .windows
        .os_windows
        .first()
        .copied()
        .expect("its own window");
    assert_eq!(window.content, Detached::Tool(ModalKind::About));
    assert_eq!((window.placement.w, window.placement.h), (428.0, 328.0));
    let tool = app
        .tool_ui
        .tool_windows
        .iter()
        .find(|t| t.kind == ModalKind::About)
        .unwrap();
    assert!(tool.window == Some(window.id) && !tool.in_canvas());
    // A dialog's window is only the dialog: no pallet title bar to dock
    // it with.
    let view = app.os_window_view(window.id).unwrap();
    let mut ui =
        iced_test::simulator::Simulator::with_size(iced::Settings::default(), (428.0, 328.0), view);
    assert!(ui
        .find(iced::widget::Id::new(
            crate::app::dock::PALLET_WINDOW_BAR_ID
        ))
        .is_err());
    drop(ui);
    // Esc in its window closes it, as it closed the modal.
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Key(
        window.id,
        "ESCAPE".into(),
    )));
    assert!(!app.tool_open(ModalKind::About));
    assert!(app.windows.os_windows.is_empty());
    // Closed from the window manager, the dialog closes with its window.
    app.active_modal = Some(ModalKind::About);
    let _ = app.update_root(Message::Noop);
    let _ = app.update_root(measured.clone());
    let window = app
        .windows
        .os_windows
        .first()
        .copied()
        .expect("its own window again");
    let _ = app.update_root(Message::Window(
        crate::ui::messages::WindowMsg::CloseRequested(window.id),
    ));
    assert!(app.windows.os_windows.is_empty());
    assert!(!app.tool_open(ModalKind::About));
    // Moved onto a second monitor (right of a 1920 px one) and resized,
    // closed, reopened: it comes back there, at that size.
    app.active_modal = Some(ModalKind::About);
    let _ = app.update_root(Message::Noop);
    let _ = app.update_root(measured.clone());
    let window = app.windows.os_windows[0];
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Moved(
        window.id,
        Point::new(2400.0, 120.0),
    )));
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Resized(
        window.id, 700.0, 500.0,
    )));
    let _ = app.update_root(Message::Window(
        crate::ui::messages::WindowMsg::CloseRequested(window.id),
    ));
    app.active_modal = Some(ModalKind::About);
    let _ = app.update_root(Message::Noop);
    let _ = app.update_root(measured);
    let placement = app.windows.os_windows.first().expect("reopened").placement;
    assert_eq!(
        (placement.x, placement.y, placement.w, placement.h),
        (2400.0, 120.0, 700.0, 500.0)
    );
    // #2621: on a 150 % screen the same place is 1600 logical pixels in;
    // it is kept in physical pixels, so a screen of another scale reads
    // it the same way.
    let window = app.windows.os_windows[0];
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Scale(window.id, 1.5)));
    assert!(
        !app.windows.os_windows[0].placing,
        "moved to its place once"
    );
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Moved(
        window.id,
        Point::new(1600.0, 80.0),
    )));
    let placement = app.windows.os_windows[0].placement;
    assert_eq!((placement.x, placement.y), (2400.0, 120.0));
}

/// A manager floated over the middle of the drawing (as one called like
/// a dialog the first time); the dock's menu docks it again.
#[test]
fn a_manager_floats_over_the_drawing_when_called_like_a_dialog() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.dock_ui
        .dock
        .dock(PanelId::Layers, DockSide::Right, usize::MAX);
    app.float_pallet_centred(PanelId::Layers);
    assert!(app.dock_ui.dock.float_rect(PanelId::Layers).is_some());
    assert!(app.dock_ui.dock.location(PanelId::Layers).is_none());
    let _ = app.update_root(Message::Dock(DockMsg::EdgeMenuToggle(
        DockSide::Left,
        PanelId::Layers,
    )));
    assert_eq!(
        app.dock_ui
            .dock
            .location(PanelId::Layers)
            .map(|(side, _)| side),
        Some(DockSide::Left)
    );
    assert!(app.dock_ui.dock.float_rect(PanelId::Layers).is_none());
}

/// The windows `task` gives the focus to, and the messages it answers.
#[cfg(not(target_arch = "wasm32"))]
fn drain(task: Task<Message>) -> (Vec<iced::window::Id>, Vec<Message>) {
    use iced::futures::{FutureExt, StreamExt};
    use iced_runtime::{window::Action as Window, Action};
    let Some(mut stream) = iced_runtime::task::into_stream(task) else {
        return (Vec::new(), Vec::new());
    };
    let (mut targets, mut messages) = (Vec::new(), Vec::new());
    // Only what is ready: a window opening waits for an answer that no
    // runtime gives here.
    while let Some(Some(action)) = stream.next().now_or_never() {
        match action {
            Action::Window(Window::GainFocus(id)) => targets.push(id),
            Action::Output(message) => messages.push(message),
            _ => {}
        }
    }
    (targets, messages)
}

#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn focus_targets(task: Task<Message>) -> Vec<iced::window::Id> {
    drain(task).0
}

#[cfg(not(target_arch = "wasm32"))]
fn focus(app: &mut OpenCADStudio, id: iced::window::Id) {
    let _ = app.update_root(Message::SpaceMouse(SpaceMouseMsg::Focus(id, true)));
}

/// An app with the Layer manager open in a window of its own, focused.
#[cfg(not(target_arch = "wasm32"))]
fn app_with_layer_manager_window() -> (OpenCADStudio, iced::window::Id) {
    use crate::ui::dock::PanelId;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.windows.main_window = Some(iced::window::Id::unique());
    let _ = app.dispatch_command("LAYERS");
    let _ = app.detach_panel(PanelId::Layers);
    let _ = app.update_root(Message::Noop);
    let manager = app
        .windows
        .os_windows
        .iter()
        .find(|window| window.content == Detached::Panel(PanelId::Layers))
        .expect("the manager's window")
        .id;
    focus(&mut app, manager);
    (app, manager)
}

/// What is typed between opening a dialog and its window getting the focus
/// reaches neither the command line nor the drawing.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn keys_typed_while_a_dialog_opens_stay_off_the_drawing() {
    let key = |app: &mut OpenCADStudio, key: CommandLineMsg| {
        let _ = app.update_root(Message::CommandLine(key));
    };
    let opening = || {
        let mut app = OpenCADStudio::new_for_test();
        let main = iced::window::Id::unique();
        app.windows.main_window = Some(main);
        focus(&mut app, main);
        app.active_modal = Some(ModalKind::DraftingSettings);
        let _ = app.update_root(Message::Noop);
        key(&mut app, CommandLineMsg::AppendChar("2".into()));
        assert_eq!(app.command_line.input, "", "typed for the dialog");
        key(&mut app, CommandLineMsg::Finalize);
        assert!(app.tool_open(ModalKind::DraftingSettings), "Enter does not answer it");
        (app, main)
    };

    let (mut app, main) = opening();
    dialog_window(&mut app, ModalKind::DraftingSettings);
    focus(&mut app, main);
    key(&mut app, CommandLineMsg::AppendChar("L".into()));
    assert_eq!(app.command_line.input, "L", "back in the main window");

    let (mut app, _) = opening();
    let _ = app.update_root(Message::Viewport(ViewportMsg::LeftPress));
    key(&mut app, CommandLineMsg::AppendChar("L".into()));
    assert_eq!(app.command_line.input, "L", "a press on the drawing takes the keyboard back");

    let (mut app, _) = opening();
    key(&mut app, CommandLineMsg::Escape);
    assert!(!app.tool_open(ModalKind::DraftingSettings));
    key(&mut app, CommandLineMsg::AppendChar("L".into()));
    assert_eq!(app.command_line.input, "L", "Esc closed it");
}

/// Dialog `kind` got its size and with it its window, which has the focus.
#[cfg(not(target_arch = "wasm32"))]
fn dialog_window(app: &mut OpenCADStudio, kind: ModalKind) -> OsWindow {
    let _ = app.update_root(Message::ToolWindow(
        kind,
        Box::new(Message::Modal(ModalMsg::ContentResized(Size::new(
            400.0, 300.0,
        )))),
    ));
    let window = app
        .windows
        .os_windows
        .iter()
        .find(|window| window.content == Detached::Tool(kind))
        .copied()
        .expect("the dialog's window");
    focus(app, window.id);
    window
}

#[cfg(not(target_arch = "wasm32"))]
fn open_layer_states_from_manager(app: &mut OpenCADStudio) -> Vec<iced::window::Id> {
    let (mut targets, messages) = drain(app.update_root(Message::Layer(LayerMsg::MoreRun(
        Box::new(Message::Command("LAYERSTATE".into())),
    ))));
    for message in messages {
        targets.extend(focus_targets(app.update_root(message)));
    }
    targets
}

/// Layer States opened from the Layer manager's window leaves the main
/// window where it is, and however it is closed the manager gets the
/// focus back.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_dialog_from_the_layer_manager_returns_to_it() {
    type Close = fn(&mut OpenCADStudio, iced::window::Id) -> Task<Message>;
    let closes: [Close; 3] = [
        // The dialog's own Close button.
        |app, _| {
            app.update_root(Message::ToolWindow(
                ModalKind::LayerStateManager,
                Box::new(Message::CloseModal),
            ))
        },
        |app, id| app.update_root(Message::OsWindow(OsWindowMsg::Key(id, "ESCAPE".into()))),
        |app, id| {
            app.update_root(Message::Window(
                crate::ui::messages::WindowMsg::CloseRequested(id),
            ))
        },
    ];
    for close in closes {
        let (mut app, manager) = app_with_layer_manager_window();
        let raised = open_layer_states_from_manager(&mut app);
        assert!(raised.is_empty(), "nothing goes to the front");
        let dialog = dialog_window(&mut app, ModalKind::LayerStateManager);
        assert_eq!(dialog.opener, Some(manager));
        let closed = close(&mut app, dialog.id);
        assert!(!app.tool_open(ModalKind::LayerStateManager));
        assert_eq!(focus_targets(closed), vec![manager]);
    }
}

/// Layer States giving way to its editor still answers to the manager.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_dialog_replaced_by_another_passes_on_its_opener() {
    let (mut app, manager) = app_with_layer_manager_window();
    let _ = app.dispatch_command("LAYERSTATE SAVE First");
    let _ = open_layer_states_from_manager(&mut app);
    let _ = dialog_window(&mut app, ModalKind::LayerStateManager);
    let _ = app.update_root(Message::ToolWindow(
        ModalKind::LayerStateManager,
        Box::new(Message::LayerState(LayerStateMsg::ManagerEdit)),
    ));
    let editor = dialog_window(&mut app, ModalKind::LayerStateEditor);
    assert_eq!(editor.opener, Some(manager));
}

/// A column divider of the Layer Manager in its own window follows the
/// pointer over that window. Its window had no capture, so the column only
/// changed while the pointer was over the drawing in the main window.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_column_divider_drags_in_the_managers_own_window() {
    use crate::ui::dock::DockMsg;
    let (mut app, manager) = app_with_layer_manager_window();
    let start = app.layer_manager.layer_name_col_w;
    let _ = app.update_root(Message::Layer(LayerMsg::NameColGrab));
    let messages = {
        let mut ui = iced_test::simulator(
            app.os_window_view(manager)
                .expect("the manager's window shows it"),
        );
        for x in [200.0, 240.0] {
            let at = Point::new(x, 120.0);
            ui.point_at(at);
            ui.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: at,
            })]);
        }
        ui.into_messages().collect::<Vec<_>>()
    };
    assert!(
        messages
            .iter()
            .any(|m| matches!(m, Message::Dock(DockMsg::DragMoveIn(id, _)) if *id == manager)),
        "the window reports the pointer while the divider is held: {messages:?}"
    );
    for message in messages {
        let _ = app.update_root(message);
    }
    assert_eq!(
        app.layer_manager.layer_name_col_w,
        start + 40.0,
        "the Name column follows"
    );
    // Into the main window: its points have another origin, so the drag
    // goes on from there instead of jumping by the difference.
    let _ = app.on_dock(DockMsg::DragMove(Point::new(900.0, 500.0)));
    assert_eq!(
        app.layer_manager.layer_name_col_w,
        start + 40.0,
        "no jump between windows"
    );
    let _ = app.on_dock(DockMsg::DragMove(Point::new(910.0, 500.0)));
    assert_eq!(app.layer_manager.layer_name_col_w, start + 50.0);
    let _ = app.on_dock(DockMsg::DragRelease);
    assert!(app.dock_ui.dock_drag.is_none(), "a release ends the drag");
}

/// LAYERS brings up a manager that is behind the main window: the same
/// window, still open. The toggle of the buttons closes it, as Properties'
/// does (#5770).
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn layers_raises_the_managers_window() {
    let (mut app, manager) = app_with_layer_manager_window();
    let main = app.windows.main_window.expect("main window");
    focus(&mut app, main);
    let windows = app.windows.os_windows.len();
    assert_eq!(focus_targets(app.dispatch_command("LAYERS")), vec![manager]);
    assert!(app.panels_shown.show_layers);
    assert_eq!(app.windows.os_windows.len(), windows);
    // Automation has no use for the raise and must not fail on it.
    assert_eq!(
        app.automation_op(r#"{"op":"run","cmd":"LAYERS"}"#)["ok"],
        true
    );
    let _ = app.update_root(Message::Panels(PanelsMsg::ToggleLayers));
    assert!(!app.panels_shown.show_layers);
    assert_eq!(app.windows.os_windows.len(), windows - 1);
}

/// A window that is open already is activated on Wayland, where the focus
/// request alone does nothing; elsewhere the focus request is enough.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_window_asked_for_again_is_activated_on_wayland() {
    use iced::futures::{FutureExt, StreamExt};
    use iced_runtime::{window::Action as Window, Action};
    let id = iced::window::Id::unique();
    for wayland in [false, true] {
        let mut stream = iced_runtime::task::into_stream(super::come_forward_on(id, wayland))
            .expect("window actions");
        let (mut focused, mut activated) = (0, 0);
        while let Some(Some(action)) = stream.next().now_or_never() {
            match action {
                Action::Window(Window::GainFocus(of)) if of == id => focused += 1,
                Action::Window(Window::RequestUserAttention(of, Some(_))) if of == id => {
                    activated += 1
                }
                _ => {}
            }
        }
        assert_eq!((focused, activated), (1, usize::from(wayland)));
    }
}

/// No focus goes to an opener that has gone, nor away from where the
/// user is working.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_closing_dialog_only_returns_the_focus_when_it_can() {
    // The manager closed first.
    let (mut app, manager) = app_with_layer_manager_window();
    let _ = open_layer_states_from_manager(&mut app);
    let dialog = dialog_window(&mut app, ModalKind::LayerStateManager);
    let _ = app.update_root(Message::Window(
        crate::ui::messages::WindowMsg::CloseRequested(manager),
    ));
    let closed = app.update_root(Message::Window(
        crate::ui::messages::WindowMsg::CloseRequested(dialog.id),
    ));
    assert!(focus_targets(closed).is_empty());
    // The user moved on to the main window.
    let (mut app, _) = app_with_layer_manager_window();
    let _ = open_layer_states_from_manager(&mut app);
    let dialog = dialog_window(&mut app, ModalKind::LayerStateManager);
    let main = app.windows.main_window.expect("main window");
    let _ = app.update_root(Message::SpaceMouse(SpaceMouseMsg::Focus(dialog.id, false)));
    focus(&mut app, main);
    let closed = app.update_root(Message::Window(
        crate::ui::messages::WindowMsg::CloseRequested(dialog.id),
    ));
    assert!(focus_targets(closed).is_empty());
}

/// A manager docked in the main window has no window to go back to, and
/// its toggle still closes it.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_docked_layer_manager_changes_no_focus() {
    use crate::ui::dock::PanelId;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let main = iced::window::Id::unique();
    app.windows.main_window = Some(main);
    app.dock_open_at_default(PanelId::Layers);
    app.panels_shown.show_layers = true;
    focus(&mut app, main);
    assert!(focus_targets(app.dispatch_command("LAYERS")).is_empty());
    let _ = open_layer_states_from_manager(&mut app);
    let dialog = dialog_window(&mut app, ModalKind::LayerStateManager);
    assert_eq!(dialog.opener, None);
    let closed = app.update_root(Message::Window(
        crate::ui::messages::WindowMsg::CloseRequested(dialog.id),
    ));
    assert!(focus_targets(closed).is_empty());
    let _ = app.update_root(Message::Panels(PanelsMsg::ToggleLayers));
    assert!(!app.panels_shown.show_layers);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_layer_manager_opens_where_it_was_left() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.windows.main_window = Some(iced::window::Id::unique());
    let in_window = |app: &OpenCADStudio| {
        app.windows
            .os_windows
            .iter()
            .any(|window| window.content == Detached::Panel(PanelId::Layers))
    };
    // Its command: a pallet floating over the drawing, not a window of
    // its own (a pallet can be moved out of the main window by hand).
    let _ = app.dispatch_command("LAYERS");
    let _ = app.update_root(Message::Noop);
    assert!(!app.dock_ui.dock.is_separate(PanelId::Layers) && !in_window(&app));
    assert!(app.dock_ui.dock.float_rect(PanelId::Layers).is_some());
    // Moved into a window of its own, closed there, then opened from the
    // dock's pallet menu: a pallet.
    let _ = app.detach_panel(PanelId::Layers);
    let _ = app.update_root(Message::Noop);
    assert!(in_window(&app));
    let id = app.windows.os_windows[0].id;
    let _ = app.update_root(Message::Window(
        crate::ui::messages::WindowMsg::CloseRequested(id),
    ));
    assert!(!app.dock_panel_wanted(PanelId::Layers));
    let _ = app.update_root(Message::Dock(DockMsg::EdgeMenuToggle(
        DockSide::Right,
        PanelId::Layers,
    )));
    assert!(!app.dock_ui.dock.is_separate(PanelId::Layers) && !in_window(&app));
    assert_eq!(
        app.dock_ui
            .dock
            .location(PanelId::Layers)
            .map(|(side, _)| side),
        Some(DockSide::Right)
    );
    assert!(app.dock_panel_wanted(PanelId::Layers));
    // Its command while it shows as a pallet leaves it there.
    let _ = app.dispatch_command("LAYERS");
    let _ = app.update_root(Message::Noop);
    assert!(!app.dock_ui.dock.is_separate(PanelId::Layers) && !in_window(&app));
}

/// A manager pallet called up as a dialog (QUICKCALC here, as LAYERS,
/// COUNTLIST, XREF and the others) opens in the main window, floating
/// over the drawing the first time, never in a window of its own; after
/// that it opens where it was left.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_manager_called_as_a_dialog_opens_where_it_was_last() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.windows.main_window = Some(iced::window::Id::unique());
    let id = PanelId::QuickCalc;
    let _ = app.dispatch_command("QUICKCALC");
    let _ = app.update_root(Message::Noop);
    assert!(app.dock_panel_wanted(id));
    assert!(
        app.dock_ui.dock.float_rect(id).is_some(),
        "floats the first time"
    );
    assert!(!app.dock_ui.dock.is_separate(id) && app.windows.os_windows.is_empty());
    // Docked, closed, called again: docked where it was.
    let _ = app.update_root(Message::Dock(DockMsg::DockTo(id, DockSide::Left)));
    let _ = app.dispatch_command("QUICKCALC");
    assert!(!app.dock_panel_wanted(id), "toggled closed");
    let _ = app.dispatch_command("QUICKCALC");
    let _ = app.update_root(Message::Noop);
    assert_eq!(
        app.dock_ui.dock.location(id).map(|(side, _)| side),
        Some(DockSide::Left)
    );
    assert!(app.windows.os_windows.is_empty());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_pallet_moves_into_its_own_window_hides_and_comes_back() {
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    app.windows.main_window = Some(iced::window::Id::unique());
    let _ = app.dock_set_open(PanelId::QuickCalc, true);
    // The docked title bar's Detach palette button, shown while it is
    // hovered: the pallet floats over the drawing.
    app.dock_ui.dock_title_hover = Some(PanelId::QuickCalc);
    let sent = {
        let tab = &app.tabs[app.active_tab];
        press(
            app.panel_body(PanelId::QuickCalc, 320.0, false, tab),
            crate::ui::modal::DETACH_BUTTON_ID,
        )
    };
    assert!(sent
        .iter()
        .any(|m| matches!(m, Message::Dock(DockMsg::FloatOut(PanelId::QuickCalc)))));
    for msg in sent {
        let _ = app.update_root(msg);
    }
    assert!(app.dock_ui.dock.float_rect(PanelId::QuickCalc).is_some());
    // Into a window of its own.
    let _ = app.detach_panel(PanelId::QuickCalc);
    let _ = app.update_root(Message::Noop);
    assert!(
        app.dock_ui.dock.is_separate(PanelId::QuickCalc)
            && !app.dock_ui.dock.is_placed(PanelId::QuickCalc)
    );
    let window = app
        .windows
        .os_windows
        .first()
        .copied()
        .expect("its own window");
    assert_eq!(window.content, Detached::Panel(PanelId::QuickCalc));
    // Closed from the window manager it hides, and stays a window.
    let _ = app.update_root(Message::Window(
        crate::ui::messages::WindowMsg::CloseRequested(window.id),
    ));
    assert!(app.windows.os_windows.is_empty() && !app.dock_panel_wanted(PanelId::QuickCalc));
    assert!(app.dock_ui.dock.is_separate(PanelId::QuickCalc));
    // Opened again (QUICKCALC), it comes back in its own window.
    let _ = app.update_root(Message::Dock(DockMsg::Close(PanelId::QuickCalc)));
    let _ = app.dock_set_open(PanelId::QuickCalc, true);
    let _ = app.update_root(Message::Noop);
    let window = app
        .windows
        .os_windows
        .first()
        .copied()
        .expect("reopened in its own window");
    // Back into the main window, floating.
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Return(window.id)));
    assert!(app.windows.os_windows.is_empty());
    assert!(!app.dock_ui.dock.is_separate(PanelId::QuickCalc));
    assert!(app.dock_ui.dock.float_rect(PanelId::QuickCalc).is_some());
}

#[test]
fn plot_commit_from_its_window_closes_the_plot_tool() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.update_root(Message::Plot(PlotMsg::DialogOpen));
    assert!(app.tool_open(ModalKind::Plot));
    app.plot_ui.plot_dialog.to_file = true;
    app.plot_ui.plot_dialog.file_svg = false;
    app.plot_ui.plot_dialog.area = "Layout".into();
    app.plot_ui.plot_dialog.style_missing = false;
    press_in_tools(&mut app, "Export PDF");
    assert!(
        !app.tool_open(ModalKind::Plot),
        "Export PDF reached the dialog"
    );
}

#[test]
fn plot_with_a_missing_style_table_goes_on_and_says_so() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.update_root(Message::Plot(PlotMsg::DialogOpen));
    app.plot_ui.plot_dialog.to_file = true;
    app.plot_ui.plot_dialog.file_svg = false;
    app.plot_ui.plot_dialog.area = "Layout".into();
    app.plot_ui.plot_dialog.style_name = "missing.ctb".into();
    app.plot_ui.plot_dialog.style_missing = true;
    app.plot_ui.plot_dialog.apply_plot_styles = true;
    app.plot_ui.plot_dialog.style_error = None;
    press_in_tools(&mut app, "Export PDF");
    assert!(
        !app.tool_open(ModalKind::Plot),
        "a missing table must not keep Export PDF from going on"
    );
    assert!(
        app.command_line
            .history_plain_text()
            .contains("missing.ctb"),
        "the command line says which table was missing"
    );
}

#[test]
fn plot_stays_open_beside_the_drawing() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let _ = app.update_root(Message::Plot(PlotMsg::DialogOpen));
    assert_eq!(app.active_modal, None);
    assert!(app.tool_open(ModalKind::Plot));
}

#[test]
fn tool_dialogs_park_beside_the_drawing_and_close_through_their_frame() {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    // A tool opens the way a modal does, then parks: the drawing is free.
    app.active_modal = Some(ModalKind::About);
    let _ = app.update_root(Message::Noop);
    assert_eq!(app.active_modal, None);
    assert!(app.tool_open(ModalKind::About));
    app.active_modal = Some(ModalKind::DraftingSettings);
    let _ = app.update_root(Message::Noop);
    assert!(app.tool_open(ModalKind::About) && app.tool_open(ModalKind::DraftingSettings));
    // A message for one (its layout measuring it) keeps the stacking
    // order; opening it again brings it to the front.
    let front = |app: &OpenCADStudio| app.tool_ui.tool_windows.last().map(|tool| tool.kind);
    let _ = app.update_root(Message::ToolWindow(
        ModalKind::About,
        Box::new(Message::Modal(ModalMsg::ContentResized(Size::new(
            300.0, 200.0,
        )))),
    ));
    assert_eq!(front(&app), Some(ModalKind::DraftingSettings));
    app.active_modal = Some(ModalKind::About);
    let _ = app.update_root(Message::Noop);
    assert_eq!(front(&app), Some(ModalKind::About));
    // A question parks too, and has the keyboard as it opens: Esc
    // answers it and leaves the others.
    app.active_modal = Some(ModalKind::Unsaved);
    let _ = app.update_root(Message::Noop);
    assert_eq!(app.active_modal, None);
    assert_eq!(app.windows.keyboard_tool, Some(ModalKind::Unsaved));
    let _ = app.update_root(Message::CommandLine(CommandLineMsg::Escape));
    assert!(!app.tool_open(ModalKind::Unsaved), "Esc went to the dialog");
    assert!(app.tool_open(ModalKind::About) && app.tool_open(ModalKind::DraftingSettings));
    assert_eq!(
        app.windows.keyboard_tool, None,
        "the keyboard is the drawing's again"
    );
    let _ = app.update_root(Message::CommandLine(CommandLineMsg::Escape));
    assert!(
        app.tool_open(ModalKind::About),
        "Esc on the drawing leaves tools open"
    );
    // A press on a frame takes the keyboard; one on the drawing gives it back.
    let _ = app.update_root(Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(
        ModalKind::About,
    )));
    assert_eq!(app.windows.keyboard_tool, Some(ModalKind::About));
    let _ = app.update_root(Message::Viewport(ViewportMsg::LeftPress));
    assert_eq!(app.windows.keyboard_tool, None);
    // Its own close closes the tool, and only that one.
    let _ = app.update_root(Message::ToolWindow(
        ModalKind::About,
        Box::new(Message::CloseModal),
    ));
    assert!(!app.tool_open(ModalKind::About));
    assert!(app.tool_open(ModalKind::DraftingSettings));
    assert_eq!(app.active_modal, None);
    // Another drawing: tools on the outgoing one close.
    app.tabs
        .push(crate::app::tab_document::DocumentTab::new_drawing(
            app.tabs.len() + 1,
        ));
    let other = app.tabs.len() - 1;
    let _ = app.update_root(Message::Tab(TabMsg::Switch(other)));
    assert!(!app.tool_open(ModalKind::DraftingSettings));
    // However the drawing goes (here: removed under it), its tools close.
    app.active_modal = Some(ModalKind::DraftingSettings);
    let _ = app.update_root(Message::Noop);
    assert!(app.tool_open(ModalKind::DraftingSettings));
    app.tabs.remove(other);
    app.active_tab = 0;
    let _ = app.update_root(Message::Noop);
    assert!(!app.tool_open(ModalKind::DraftingSettings));
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn drawing_tab_detaches_into_peer_window_and_reattaches() {
    use crate::ui::messages::{DocumentFileMsg, ViewportMsg};
    let mut app = OpenCADStudio::new_for_test();
    let main_id = iced::window::Id::unique();
    app.windows.main_window = Some(main_id);

    let _ = app.update_root(Message::Tab(TabMsg::New));
    let _ = app.update_root(Message::Tab(TabMsg::New));
    let drawing_indices: Vec<usize> = app
        .tabs
        .iter()
        .enumerate()
        .filter_map(|(i, t)| (!t.is_start).then_some(i))
        .collect();
    assert_eq!(drawing_indices.len(), 2);
    let first_idx = drawing_indices[0];
    let second_idx = drawing_indices[1];
    let first_id = app.tabs[first_idx].id;
    let second_id = app.tabs[second_idx].id;

    if let Some(start_tab) = app.tabs.iter().find(|t| t.is_start) {
        let start_id = start_tab.id;
        let _ = app.update_root(Message::Tab(TabMsg::Detach(start_id)));
        assert!(!app.is_tab_detached(start_id));
        assert!(app.windows.os_windows.is_empty());
    }

    let _ = app.update_root(Message::Tab(TabMsg::Detach(second_id)));
    assert!(app.is_tab_detached(second_id));
    assert_eq!(app.tabs[app.active_tab].id, second_id);
    assert_eq!(app.tabs[app.main_window_tab_index()].id, first_id);
    let doc_win = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == Detached::Document(second_id))
        .copied()
        .expect("detached document OS window");
    assert!(is_document_window(doc_win.id));

    let _ = app.update_root(Message::DocWindow(
        first_id,
        Box::new(Message::Viewport(ViewportMsg::Move(Point::new(50.0, 50.0)))),
    ));
    assert_eq!(app.tabs[app.active_tab].id, second_id);

    let _ = app.update_root(Message::SpaceMouse(SpaceMouseMsg::Focus(doc_win.id, true)));
    assert_eq!(app.tabs[app.active_tab].id, second_id);
    assert_eq!(app.tabs[app.main_window_tab_index()].id, first_id);

    let _ = app.update_root(Message::DocumentFile(DocumentFileMsg::FileHovered(
        doc_win.id,
    )));
    assert!(app.file_drop_overlay_for(doc_win.id).is_some());
    assert!(app.file_drop_overlay_for(main_id).is_none());
    let _ = app.update_root(Message::DocumentFile(DocumentFileMsg::FilesHoveredLeft(
        doc_win.id,
    )));
    assert!(app.file_drop_overlay_for(doc_win.id).is_none());

    let _ = app.update_root(Message::Tab(TabMsg::Reattach {
        tab_id: second_id,
        insert_before: Some(first_idx),
    }));
    assert!(!app.is_tab_detached(second_id));
    assert!(!is_document_window(doc_win.id));
    assert!(app.windows.os_windows.is_empty());
    assert_eq!(app.tabs[app.active_tab].id, second_id);
    assert_eq!(app.tabs[app.main_window_tab_index()].id, second_id);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn closing_detached_document_window_closes_clean_tab() {
    use crate::ui::messages::WindowMsg;
    let mut app = OpenCADStudio::new_for_test();
    let main_id = iced::window::Id::unique();
    app.windows.main_window = Some(main_id);

    let _ = app.update_root(Message::Tab(TabMsg::New));
    let _ = app.update_root(Message::Tab(TabMsg::New));
    let tab_id = app.tabs[app.active_tab].id;

    let _ = app.update_root(Message::Tab(TabMsg::Detach(tab_id)));
    let doc_win = app
        .doc_window_id(tab_id)
        .expect("detached document window opened");

    let _ = app.update_root(Message::Window(WindowMsg::CloseRequested(doc_win)));
    assert!(!app.tabs.iter().any(|t| t.id == tab_id));
    assert!(!app.is_tab_detached(tab_id));
    assert!(app.doc_window_id(tab_id).is_none());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn wayland_drag_reattaches_detached_document_tab_on_tab_bar_drop() {
    use crate::ui::messages::WindowMsg;
    let mut app = OpenCADStudio::new_for_test();
    let main_id = iced::window::Id::unique();
    app.windows.main_window = Some(main_id);
    app.windows.wayland_toplevel_drag = true;

    let _ = app.update_root(Message::Tab(TabMsg::New));
    let _ = app.update_root(Message::Tab(TabMsg::New));
    let tab_id = app.tabs[app.active_tab].id;

    let _ = app.update_root(Message::Tab(TabMsg::Detach(tab_id)));
    assert!(app.is_tab_detached(tab_id));
    app.windows.wayland_active_drag_tab = Some(tab_id);

    let _ = app.update_root(Message::Window(WindowMsg::DragEntered {
        window: main_id,
        mime_types: vec![TAB_DRAG_MIME.to_string()],
        position: Point::new(120.0, 90.0),
    }));
    assert!(app.windows.tab_bar_drop_hover.is_some());

    let _ = app.update_root(Message::Window(WindowMsg::DragDropped {
        window: main_id,
        mime: TAB_DRAG_MIME.to_string(),
        data: encode_tab_drag(tab_id),
        position: Point::new(120.0, 90.0),
    }));
    assert!(!app.is_tab_detached(tab_id));
    assert!(app.windows.tab_bar_drop_hover.is_none());
    assert!(app.doc_window_id(tab_id).is_none());
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn switching_between_detached_and_main_window_cancels_active_command() {
    use crate::ui::messages::ViewportMsg;
    let mut app = OpenCADStudio::new_for_test();
    let main_id = iced::window::Id::unique();
    app.windows.main_window = Some(main_id);

    let _ = app.update_root(Message::Tab(TabMsg::New));
    let _ = app.update_root(Message::Tab(TabMsg::New));
    let drawing_indices: Vec<usize> = app
        .tabs
        .iter()
        .enumerate()
        .filter_map(|(i, t)| (!t.is_start).then_some(i))
        .collect();
    let first_idx = drawing_indices[0];
    let second_idx = drawing_indices[1];
    let first_id = app.tabs[first_idx].id;
    let second_id = app.tabs[second_idx].id;

    // Detach the second drawing into its own window.
    let _ = app.update_root(Message::Tab(TabMsg::Detach(second_id)));
    assert_eq!(app.tabs[app.active_tab].id, second_id);

    // Start CIRCLE in the detached drawing window.
    let _ = app.update_root(Message::Command("CIRCLE".to_string()));
    assert_eq!(
        app.tabs[second_idx].active_cmd.as_ref().map(|c| c.name()),
        Some("CIRCLE")
    );

    // Click into the main window's drawing and start DIMLINEAR.
    let _ = app.update_root(Message::DocWindow(
        first_id,
        Box::new(Message::Viewport(ViewportMsg::LeftPress)),
    ));
    assert_eq!(app.tabs[app.active_tab].id, first_id);
    // CIRCLE on the detached drawing must have been cancelled cleanly.
    assert!(app.tabs[second_idx].active_cmd.is_none());
    assert!(app.tabs[second_idx].dyn_fields.is_empty());

    let _ = app.update_root(Message::Command("DIMLINEAR".to_string()));
    assert_eq!(
        app.tabs[first_idx].active_cmd.as_ref().map(|c| c.name()),
        Some("DIMLINEAR")
    );

    // Focusing back to the detached window cancels DIMLINEAR on the main drawing.
    let doc_win = app.doc_window_id(second_id).expect("doc window");
    let _ = app.update_root(Message::SpaceMouse(SpaceMouseMsg::Focus(doc_win, true)));
    assert_eq!(app.tabs[app.active_tab].id, second_id);
    assert!(app.tabs[first_idx].active_cmd.is_none());
    assert!(app.tabs[first_idx].dyn_fields.is_empty());
    unregister_document_window(doc_win);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn detached_window_viewport_moves_are_coalesced_not_flushed() {
    use crate::ui::messages::ViewportMsg;
    let mut app = OpenCADStudio::new_for_test();
    let main_id = iced::window::Id::unique();
    app.windows.main_window = Some(main_id);

    let _ = app.update_root(Message::Tab(TabMsg::New));
    let tab_id = app.tabs[app.active_tab].id;
    let _ = app.update_root(Message::Tab(TabMsg::Detach(tab_id)));

    // Simulate an active coalescing gate (as on a dense drawing).
    app.pointer_pulses.move_pass_due =
        Some(iced::time::Instant::now() + std::time::Duration::from_secs(10));
    let _ = app.update_root(Message::DocWindow(
        tab_id,
        Box::new(Message::Viewport(ViewportMsg::Move(Point::new(10.0, 10.0)))),
    ));
    assert_eq!(
        app.pointer_pulses.move_owed,
        Some((Point::new(10.0, 10.0), app.active_tab))
    );
    assert_eq!(app.pointer_pulses.move_withheld, 1);

    // A second wrapped ViewportMove must supersede move_owed rather than
    // flushing the first move synchronously.
    let _ = app.update_root(Message::DocWindow(
        tab_id,
        Box::new(Message::Viewport(ViewportMsg::Move(Point::new(20.0, 25.0)))),
    ));
    assert_eq!(
        app.pointer_pulses.move_owed,
        Some((Point::new(20.0, 25.0), app.active_tab))
    );
    assert_eq!(app.pointer_pulses.move_withheld, 2);
    if let Some(doc_win) = app.doc_window_id(tab_id) {
        unregister_document_window(doc_win);
    }
}

/// Escape in a dialog's window of its own first closes an open drop-down
/// list, and only then the dialog.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn escape_in_a_dialog_window_closes_an_open_list_before_the_dialog() {
    use iced::event::Status;
    use iced::keyboard::{key::Named, Modifiers};
    let id = iced::window::Id::unique();
    let escape = || {
        crate::app::view::window_event_with_context(
            arrow_event(Named::Escape, Modifiers::empty()),
            Status::Captured,
            id,
            false,
        )
    };
    crate::ui::dropdown_list::mark_dropdown_escape_captured();
    assert!(escape().is_none(), "the list took it");
    assert!(
        matches!(escape(), Some(Message::OsWindow(OsWindowMsg::Key(window, key)))
        if window == id && key == "ESCAPE")
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn save_dialog_detached_format_menu_and_review_fit_the_opened_window() {
    use crate::ui::messages::SaveMsg;
    use iced::{mouse, Event};
    fn capture(ui: &mut iced_test::Simulator<'_, Message>, name: &str) {
        if let Some(dir) = std::env::var_os("OCS_SAVE_DIALOG_CAPTURES") {
            assert!(ui
                .snapshot(&iced::Theme::Dark)
                .unwrap()
                .matches_image(std::path::PathBuf::from(dir).join(format!("{name}.png")))
                .unwrap());
        }
    }
    let _lock = crate::headless_ui_lock();
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    app.prefs.default_save_format = "DWG 2018".into();
    let kind = ModalKind::SaveDialog;
    let _ = app.update_root(Message::Save(SaveMsg::As));
    // Use the same off-screen measurement and notification as the native
    // main window. Feeding the expected height back here hides sizing bugs.
    fn measure(app: &mut OpenCADStudio) {
        app.win_size = (1000.0, 750.0);
        let mut main = iced_test::Simulator::with_size(
            iced::Settings::default(),
            app.win_size,
            app.with_tool_windows(Space::new().width(Fill).height(Fill).into()),
        );
        main.snapshot(&iced::Theme::Dark).unwrap();
        let measured = main
            .into_messages()
            .find(|m| {
                matches!(m, Message::ToolWindow(
            ModalKind::SaveDialog, inner
        ) if matches!(**inner, Message::Modal(ModalMsg::ContentResized(_))))
            })
            .unwrap();
        let _ = app.update_root(measured);
    }
    measure(&mut app);
    let window = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == Detached::Tool(kind))
        .copied()
        .unwrap();
    let mut ui = iced_test::Simulator::with_size(
        iced::Settings::default(),
        (window.placement.w, window.placement.h),
        app.os_window_view(window.id).unwrap(),
    );
    assert!(
        window.placement.h <= 185.0,
        "oversized DWG dialog: {:?}",
        window.placement.h
    );
    capture(&mut ui, "dwg");
    fn select_oldest(app: &mut OpenCADStudio, window: OsWindow, family: &str) {
        let mut list = iced_test::Simulator::with_size(
            iced::Settings::default(),
            (window.placement.w, window.placement.h),
            app.os_window_view(window.id).unwrap(),
        );
        let label = crate::t!("Version");
        let y = list.find(label.as_ref()).unwrap().bounds().center().y;
        let x = window.placement.w * 0.6;
        list.point_at(Point::new(x, y));
        list.simulate(iced_test::simulator::click());
        capture(&mut list, &format!("{family}-versions"));
        list.point_at(Point::new(x, y + 30.0));
        list.simulate([Event::Mouse(mouse::Event::WheelScrolled {
            delta: mouse::ScrollDelta::Lines { x: 0.0, y: -50.0 },
        })]);
        let position = Point::new(x, y + 4.0 * 21.6);
        list.point_at(position);
        list.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
        capture(&mut list, &format!("{family}-versions-end"));
        list.simulate(iced_test::simulator::click());
        for message in list.into_messages() {
            let _ = app.update_root(message);
        }
        assert_eq!(app.save_dialog.save_dialog_format, format!("{family} R14"));
    }
    let label = crate::t!("Format:");
    let pos = ui.find(label.as_ref()).unwrap().bounds().center();
    let x = window.placement.w * 0.6;
    ui.point_at(Point::new(x, pos.y));
    ui.simulate(iced_test::simulator::click());
    capture(&mut ui, "formats");
    // Iced tracks the hovered menu row on motion, not on press.
    let position = Point::new(x, pos.y + 4.0 * 21.6);
    ui.point_at(position);
    ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
    ui.simulate(iced_test::simulator::click());
    for msg in ui.into_messages() {
        let _ = app.update_root(msg);
    }
    assert_eq!(app.save_dialog.save_dialog_format, "IFCCAD");
    let request = app.save_dialog.preview.request;
    let send = |msg| Message::ToolWindow(kind, Box::new(Message::Save(msg)));
    let _ = app.update_root(send(SaveMsg::DialogPreviewReady(
        request,
        Ok((1..=90).map(|i| format!("Diagnostic {i}")).collect()),
    )));
    let mut compact = None;
    for expanded in [false, true, false] {
        if app.save_dialog.preview.expanded != expanded {
            let _ = app.update_root(send(SaveMsg::DialogToggleWarnings));
        }
        measure(&mut app);
        let placement = app
            .windows
            .os_windows
            .iter()
            .find(|w| w.id == window.id)
            .unwrap()
            .placement;
        if expanded {
            assert!(placement.h > compact.unwrap() + 100.0);
        } else {
            assert!(placement.h < 330.0);
            assert_eq!(placement.h, *compact.get_or_insert(placement.h));
        }
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            (placement.w, placement.h),
            app.os_window_view(window.id).unwrap(),
        );
        let save = crate::t!("Save");
        let cancel = crate::t!("Cancel");
        let encoding = crate::tr!("ifccad-ui", "encoding");
        let impact = crate::tr!("ifccad-ui", "impact");
        capture(&mut ui, if expanded { "expanded" } else { "collapsed" });
        for label in [save.as_ref(), cancel.as_ref(), &encoding, &impact] {
            let item = ui.find(label).unwrap();
            let visible = item.visible_bounds().expect("visible control");
            let bounds = item.bounds();
            assert!(
                visible.width >= bounds.width - 0.1 && visible.height >= bounds.height - 0.1,
                "{label} clipped from {bounds:?} to {visible:?}"
            );
        }
        let footer = ui.find(save.as_ref()).unwrap().bounds();
        if expanded {
            let first = ui.find("• Diagnostic 1").unwrap().visible_bounds().unwrap();
            assert!(ui
                .find("• Diagnostic 90")
                .unwrap()
                .visible_bounds()
                .is_none());
            ui.point_at(first.center());
            ui.simulate([Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1000.0 },
            })]);
            assert!(ui
                .find("• Diagnostic 90")
                .unwrap()
                .visible_bounds()
                .is_some());
            capture(&mut ui, "scrolled");
            assert_eq!(ui.find(save.as_ref()).unwrap().bounds(), footer);
        }
        ui.click(save.as_ref()).unwrap();
        assert!(ui
            .into_messages()
            .any(|m| matches!(m, Message::ToolWindow(_, inner)
            if matches!(*inner, Message::Save(SaveMsg::DialogConfirm)))));
    }
    let _ = app.update_root(send(SaveMsg::DialogFormatChanged("DXF 2013".into())));
    measure(&mut app);
    let dxf = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.id == window.id)
        .unwrap();
    assert_eq!(dxf.placement.h, window.placement.h);
    let dxf = *dxf;
    select_oldest(&mut app, dxf, "DXF");
    let _ = app.update_root(send(SaveMsg::DialogFormatChanged("DWG 2018".into())));
    measure(&mut app);
    select_oldest(&mut app, window, "DWG");
}

/// A dialog that opens or closes keeps the widgets under it in their
/// place in the tree, so no list jumps back to its top.
#[test]
fn a_dialog_leaves_the_window_under_it_as_it_was() {
    fn under(app: &OpenCADStudio) -> Vec<iced::advanced::widget::tree::Tag> {
        let mut root = iced::advanced::widget::Tree::empty();
        root.diff(&mut app.view_main());
        let mut tree = &root;
        let mut tags = Vec::new();
        loop {
            tags.push(tree.tag);
            match tree.children.first() {
                Some(first) => tree = first,
                None => return tags,
            }
        }
    }
    let mut app = OpenCADStudio::new_for_test();
    app.active_modal = None;
    let alone = under(&app);
    assert!(alone.len() > 5, "{} widgets under each other", alone.len());
    app.active_modal = Some(ModalKind::About);
    assert_eq!(under(&app), alone, "a dialog over the whole window");
    app.active_modal = None;
    let _ = app.update_root(Message::Plot(PlotMsg::DialogOpen));
    assert_eq!(under(&app), alone, "a dialog beside the drawing");
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn command_line_ownership_follows_active_detached_tab_and_respects_option() {
    use crate::ui::window::options::OptionsMsg;

    let mut app = OpenCADStudio::new_for_test();
    let main_id = iced::window::Id::unique();
    app.windows.main_window = Some(main_id);
    app.win_size = (1400.0, 900.0);

    let _ = app.update_root(Message::Tab(TabMsg::New));
    let first_idx = app.active_tab;
    let first_id = app.tabs[first_idx].id;
    let _ = app.update_root(Message::Tab(TabMsg::New));
    let second_idx = app.active_tab;
    let second_id = app.tabs[second_idx].id;

    // Default: option is on, both tabs docked -> main window hosts command line.
    assert!(app.prefs.command_line_follow_active_tab);
    assert!(app.main_window_hosts_command_line());
    assert_eq!(app.command_line_host_tab_index(), second_idx);
    assert_eq!(app.active_command_line_host_height(), 900.0);

    // Detach Tab 2 -> detached window now hosts the command line.
    let _ = app.update_root(Message::Tab(TabMsg::Detach(second_id)));
    assert!(!app.main_window_hosts_command_line());
    assert_eq!(app.command_line_host_tab_index(), second_idx);
    let doc_win = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == Detached::Document(second_id))
        .copied()
        .expect("detached document OS window");

    // Resizing the detached window updates active_command_line_host_height.
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Resized(
        doc_win.id, 1000.0, 620.0,
    )));
    assert_eq!(app.active_command_line_host_height(), 620.0);

    // Both main and detached views render cleanly while detached tab owns the command line
    // (both visible and collapsed via COMMANDLINEHIDE).
    let updated_win = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.id == doc_win.id)
        .copied()
        .unwrap();
    let _ = app.view_main();
    assert!(app
        .view_detached_document(&updated_win, second_id)
        .is_some());
    app.prefs.command_line_hidden = true;
    let _ = app.view_main();
    assert!(app
        .view_detached_document(&updated_win, second_id)
        .is_some());
    app.prefs.command_line_hidden = false;

    // Turning the option off returns command-line ownership to the main window.
    app.command_line_ui.command_line_moving = true;
    let _ = app.update_root(Message::Options(
        OptionsMsg::CommandLineFollowActiveTabChanged(false),
    ));
    assert!(!app.prefs.command_line_follow_active_tab);
    assert!(!app.command_line_ui.command_line_moving);
    assert!(app.main_window_hosts_command_line());
    assert_eq!(app.command_line_host_tab_index(), first_idx);
    assert_eq!(app.active_command_line_host_height(), 900.0);
    let _ = app.view_main();
    assert!(app
        .view_detached_document(&updated_win, second_id)
        .is_some());

    // Turning it back on moves ownership back to the active detached tab;
    // activating Tab 1 clears any active drag and returns ownership to the main window.
    let _ = app.update_root(Message::Options(
        OptionsMsg::CommandLineFollowActiveTabChanged(true),
    ));
    assert!(!app.main_window_hosts_command_line());
    app.command_line_ui.command_line_width_resizing = true;
    let _ = app.update_root(Message::DocWindow(
        first_id,
        Box::new(Message::Viewport(ViewportMsg::LeftPress)),
    ));
    assert_eq!(app.tabs[app.active_tab].id, first_id);
    assert!(!app.command_line_ui.command_line_width_resizing);
    assert!(app.main_window_hosts_command_line());
    assert_eq!(app.command_line_host_tab_index(), first_idx);

    unregister_document_window(doc_win.id);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn layer_select_all_in_a_separate_window_uses_the_filtered_table() {
    let (mut app, manager) = app_with_layer_manager_window();
    let _ = app.run_command_line("-LAYER N A1,A2,B ");
    let _ = app.update_root(Message::Layer(LayerMsg::ManagerFilterChanged("A".into())));
    let _ = app.update_root(Message::Layer(LayerMsg::Select("A1".into())));
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Key(
        manager,
        "CTRL+A".into(),
    )));
    assert_eq!(
        app.tabs[app.active_tab].layers.selected_names(),
        ["A1", "A2"]
    );
}

/// A dialog opened from Options stands in front of it: Options stays open
/// behind, and does not come back over the dialog with the next message.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn options_stays_behind_the_dialog_it_opened() {
    use crate::ui::messages::PluginMsg;
    use crate::ui::window::options::OptionsMsg;
    let mut app = OpenCADStudio::new_for_test();
    app.windows.main_window = Some(iced::window::Id::unique());
    let _ = app.update_root(Message::Options(OptionsMsg::Open));
    let options = dialog_window(&mut app, ModalKind::Options).id;
    let window_of = |app: &OpenCADStudio, kind| {
        let mut open = app.windows.os_windows.iter();
        open.find(|w| w.content == Detached::Tool(kind)).map(|w| w.id)
    };
    let front = |app: &OpenCADStudio| app.tool_ui.tool_windows.last().map(|tool| tool.kind);
    let plugins = |app: &mut OpenCADStudio, msg| {
        let _ = app.update_root(Message::ToolWindow(ModalKind::PluginManager, Box::new(msg)));
    };

    let open = Message::Plugin(PluginMsg::ManagerOpen);
    let _ = app.update_root(Message::ToolWindow(ModalKind::Options, Box::new(open)));
    for _ in 0..3 {
        assert!(app.tool_open(ModalKind::PluginManager));
        assert_eq!(front(&app), Some(ModalKind::PluginManager));
        assert_eq!(window_of(&app, ModalKind::Options), Some(options), "never closed");
        let _ = app.update_root(Message::Noop);
    }

    // The dialog closed: Options is in front again, in the same window.
    plugins(&mut app, Message::CloseModal);
    let _ = app.update_root(Message::Noop);
    assert!(!app.tool_open(ModalKind::PluginManager));
    assert_eq!(front(&app), Some(ModalKind::Options));
    assert_eq!(window_of(&app, ModalKind::Options), Some(options));

    // Options closed while a dialog of it is up stays closed.
    let open = Message::Plugin(PluginMsg::ManagerOpen);
    let _ = app.update_root(Message::ToolWindow(ModalKind::Options, Box::new(open)));
    let close = Box::new(Message::CloseModal);
    let _ = app.update_root(Message::ToolWindow(ModalKind::Options, close));
    plugins(&mut app, Message::CloseModal);
    let _ = app.update_root(Message::Noop);
    assert!(!app.tool_open(ModalKind::Options) && !app.tool_open(ModalKind::PluginManager));
}
