//! Pallets in windows of their own (desktop).

use super::*;
#[cfg(not(target_arch = "wasm32"))]
use crate::app::tool_windows::tests::focus_targets;
use crate::ui::messages::OsWindowMsg;

// ── A pallet in a window of its own (desktop) ───────────────────────────────

/// A pallet's window: where it stands on the screen and how big it is.
#[cfg(not(target_arch = "wasm32"))]
const PALLET_WINDOW_AT: iced::Point = iced::Point::new(2000.0, 100.0);

#[cfg(not(target_arch = "wasm32"))]
const PALLET_WINDOW_SCALE: f32 = 1.5;

/// The dock workspace starts this far down the main window (the ribbon).
#[cfg(not(target_arch = "wasm32"))]
const WORKSPACE_TOP: f32 = 120.0;

/// Where these tests press a pallet window's title bar (its own space).
#[cfg(not(target_arch = "wasm32"))]
const BAR_GRAB: iced::Vector = iced::Vector::new(12.0, 60.0);

#[cfg(not(target_arch = "wasm32"))]
type Task = iced::Task<Message>;

/// A dock app whose main window stands at the screen's origin, with Quick
/// Calc in a window of its own on a second screen to the right (physical
/// `PALLET_WINDOW_AT`, scale 1.5).
#[cfg(not(target_arch = "wasm32"))]
fn app_with_pallet_window() -> (OpenCADStudio, iced::window::Id) {
    app_with_detached_pallet(crate::ui::dock::PanelId::QuickCalc)
}

#[cfg(not(target_arch = "wasm32"))]
fn app_with_detached_pallet(panel: crate::ui::dock::PanelId) -> (OpenCADStudio, iced::window::Id) {
    let mut app = dock_app();
    app.windows.main_window = Some(iced::window::Id::unique());
    app.windows.main_window_at = Some(iced::Point::ORIGIN);
    app.dock_ui.dock_workspace_origin = Some(iced::Point::new(0.0, WORKSPACE_TOP));
    let _ = app.dock_set_open(panel, true);
    let _ = app.detach_panel(panel);
    let _ = app.update_root(Message::Noop);
    let window = app
        .windows
        .os_windows
        .iter_mut()
        .find(|w| w.content == crate::app::tool_windows::Detached::Panel(panel))
        .expect("its own window");
    window.placement.x = PALLET_WINDOW_AT.x;
    window.placement.y = PALLET_WINDOW_AT.y;
    window.scale = PALLET_WINDOW_SCALE;
    window.placing = false;
    let id = window.id;
    (app, id)
}

/// Window `window` as the app knows it.
#[cfg(not(target_arch = "wasm32"))]
fn os_window(app: &OpenCADStudio, window: iced::window::Id) -> crate::app::tool_windows::OsWindow {
    *app.windows
        .os_windows
        .iter()
        .find(|w| w.id == window)
        .expect("open")
}

#[cfg(not(target_arch = "wasm32"))]
fn has_window(app: &OpenCADStudio, window: iced::window::Id) -> bool {
    app.windows.os_windows.iter().any(|w| w.id == window)
}

/// The point in Quick Calc's window (its own logical space) over the main
/// window's workspace point `p`.
#[cfg(not(target_arch = "wasm32"))]
fn over_workspace(p: iced::Point) -> iced::Point {
    use crate::app::dock::window::{placement_on_screen, unit, SCREEN_IN_POINTS};
    // Screen units: physical pixels, or points on macOS.
    let main = unit(crate::ui::icons::scale_factor(), SCREEN_IN_POINTS);
    let at = placement_on_screen(PALLET_WINDOW_AT, PALLET_WINDOW_SCALE, SCREEN_IN_POINTS);
    let u = unit(PALLET_WINDOW_SCALE, SCREEN_IN_POINTS);
    iced::Point::new(
        (p.x * main - at.x) / u,
        ((p.y + WORKSPACE_TOP) * main - at.y) / u,
    )
}

/// Press pallet window `window`'s title bar at `BAR_GRAB` and drag it to
/// `to` (in its own space). Returns where it would land just before release.
#[cfg(not(target_arch = "wasm32"))]
fn drag_window_to(
    app: &mut OpenCADStudio,
    window: iced::window::Id,
    to: iced::Point,
) -> Option<crate::ui::dock::DropTarget> {
    use crate::ui::dock::DockMsg;
    let _ = app.update_root(Message::Dock(DockMsg::WindowBarPress(window)));
    let press = iced::Point::new(BAR_GRAB.x, BAR_GRAB.y);
    let _ = app.update_root(Message::Dock(DockMsg::WindowPointer(window, press)));
    let _ = app.update_root(Message::Dock(DockMsg::WindowPointer(window, to)));
    drag_target(app)
}

#[cfg(not(target_arch = "wasm32"))]
fn release_window(app: &mut OpenCADStudio, window: iced::window::Id) -> Task {
    use crate::ui::dock::DockMsg;
    app.update_root(Message::Dock(DockMsg::WindowRelease(window)))
}

/// Whether `target` docks on the left edge (a new group or the shown one).
#[cfg(not(target_arch = "wasm32"))]
fn docks_left(target: Option<crate::ui::dock::DropTarget>) -> bool {
    use crate::app::config::DockSide;
    use crate::ui::dock::DropTarget;
    matches!(
        target,
        Some(
            DropTarget::Edge {
                side: DockSide::Left,
                ..
            } | DropTarget::Join {
                side: DockSide::Left,
                ..
            }
        )
    )
}

/// Dragged by its title bar, a pallet's window lands where it is dropped,
/// with the pointer seen by that window on another screen at another scale:
/// - over the main window's left strip it docks there, its window closes and
///   the main window gets the focus;
/// - over a docked group's pallets it joins that group;
/// - over the drawing it floats there, held where its bar was pressed, at its
///   window's size less the title bar (which the preview showed already);
/// - with Allow docking off (its menu) or Ctrl held, over the strip too;
/// - outside the main window, or over its ribbon, it stays a window there.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_pallet_window_lands_where_it_is_dropped() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, DropTarget, PanelId};
    if !crate::app::tool_windows::can_drag_dock() {
        return;
    }
    #[derive(Debug, Clone, Copy)]
    enum Before {
        Nothing,
        DockingOff,
        Ctrl,
    }
    #[derive(Debug, Clone, Copy)]
    enum Lands {
        Left,
        IntoBlocksGroup,
        Floating,
        Window,
    }
    let right_group = 1600.0 - crate::ui::dock::DOCK_STRIP_W - 80.0;
    let cases = [
        (
            Before::Nothing,
            over_workspace(iced::Point::new(10.0, 400.0)),
            Lands::Left,
        ),
        (
            Before::Nothing,
            over_workspace(iced::Point::new(right_group, 200.0)),
            Lands::IntoBlocksGroup,
        ),
        (
            Before::Nothing,
            over_workspace(iced::Point::new(800.0, 400.0)),
            Lands::Floating,
        ),
        (
            Before::DockingOff,
            over_workspace(iced::Point::new(10.0, 400.0)),
            Lands::Floating,
        ),
        (
            Before::Ctrl,
            over_workspace(iced::Point::new(10.0, 400.0)),
            Lands::Floating,
        ),
        (
            Before::Nothing,
            // Past the main window's right edge on either screen layout: in
            // points (macOS) the pallet window starts at 2000 / 1.5 = 1333.
            iced::Point::new(400.0, 300.0),
            Lands::Window,
        ),
        (
            Before::Nothing,
            over_workspace(iced::Point::new(800.0, -60.0)),
            Lands::Window,
        ),
    ];
    for (before, to, lands) in cases {
        let case = format!("{before:?} → {lands:?}");
        let (mut app, window) = app_with_pallet_window();
        let placement = os_window(&app, window).placement;
        match before {
            Before::Nothing => {}
            Before::DockingOff => {
                let _ = app.update_root(Message::Dock(DockMsg::WindowMenu(Some(window))));
                let _ = app.update_root(Message::Dock(DockMsg::FloatDockingToggle(
                    PanelId::QuickCalc,
                )));
                assert_eq!(
                    app.dock_ui.dock_window_menu, None,
                    "{case}: the menu closed"
                );
            }
            Before::Ctrl => app.keys.ctrl_down = true,
        }
        let target = drag_window_to(&mut app, window, to);
        match lands {
            Lands::Left => assert!(docks_left(target), "{case}: {target:?}"),
            Lands::IntoBlocksGroup => assert!(
                matches!(
                    target,
                    Some(DropTarget::Join {
                        side: DockSide::Right,
                        ..
                    })
                ),
                "{case}: {target:?}"
            ),
            Lands::Floating => assert!(
                matches!(target, Some(DropTarget::Float { .. })),
                "{case}: {target:?}"
            ),
            Lands::Window => assert_eq!(target, None, "{case}"),
        }
        // The size the preview floats it at is the size it lands at.
        let preview = app.dock_float_size(PanelId::QuickCalc);
        let focus = focus_targets(release_window(&mut app, window));
        assert!(app.dock_ui.dock_drag.is_none(), "{case}");
        match lands {
            Lands::Window => {
                assert!(focus.is_empty(), "{case}");
                assert!(
                    app.dock_ui.dock.is_separate(PanelId::QuickCalc) && has_window(&app, window)
                );
                // Where it was dropped, held where its bar was pressed.
                let kept = app.dock_ui.dock.detached[&PanelId::QuickCalc];
                let s = PALLET_WINDOW_SCALE;
                let expected = (
                    PALLET_WINDOW_AT.x + (to.x - BAR_GRAB.x) * s,
                    PALLET_WINDOW_AT.y + (to.y - BAR_GRAB.y) * s,
                );
                // Logical and physical pixels round-trip through the scale,
                // which is not exact in f32 on every platform.
                assert!(
                    (kept.x - expected.0).abs() < 1e-3 && (kept.y - expected.1).abs() < 1e-3,
                    "{case}: {:?} != {expected:?}",
                    (kept.x, kept.y)
                );
                continue;
            }
            Lands::Left => assert_eq!(
                app.dock_ui
                    .dock
                    .location(PanelId::QuickCalc)
                    .map(|(s, _)| s),
                Some(DockSide::Left),
                "{case}"
            ),
            Lands::IntoBlocksGroup => assert_eq!(
                app.dock_ui.dock.location(PanelId::QuickCalc),
                app.dock_ui.dock.location(PanelId::BlockPalette),
                "{case}"
            ),
            Lands::Floating => {
                let f = app
                    .dock_ui
                    .dock
                    .float_rect(PanelId::QuickCalc)
                    .expect("floats");
                let size = crate::app::tool_windows::pallet_size_in_main(placement);
                assert_eq!((f.w, f.h), size, "{case}");
                assert_eq!(preview, size, "{case}: the preview's size");
                if let Some(DropTarget::Float { x, y, .. }) = target {
                    assert_eq!((f.x, f.y), (x, y), "{case}");
                }
            }
        }
        assert_eq!(focus, vec![app.windows.main_window.unwrap()], "{case}");
        assert!(!app.dock_ui.dock.is_separate(PanelId::QuickCalc), "{case}");
        assert!(!has_window(&app, window), "{case}: its window closed");
    }
    // Over the drawing, held where its bar was pressed.
    let (mut app, window) = app_with_pallet_window();
    let target = drag_window_to(
        &mut app,
        window,
        over_workspace(iced::Point::new(800.0, 400.0)),
    );
    let Some(DropTarget::Float { x, y, .. }) = target else {
        panic!("floats: {target:?}");
    };
    assert!((x - (800.0 - BAR_GRAB.x)).abs() < 0.5 && (y - (400.0 - BAR_GRAB.y)).abs() < 0.5);
    // A click on the bar moves nothing.
    let (mut app, window) = app_with_pallet_window();
    let _ = app.update_root(Message::Dock(DockMsg::WindowBarPress(window)));
    let press = iced::Point::new(BAR_GRAB.x, BAR_GRAB.y);
    let _ = app.update_root(Message::Dock(DockMsg::WindowPointer(window, press)));
    let _ = release_window(&mut app, window);
    assert!(app.dock_ui.dock.is_separate(PanelId::QuickCalc) && app.dock_ui.dock_drag.is_none());
    assert_eq!(
        (
            os_window(&app, window).placement.x,
            os_window(&app, window).placement.y
        ),
        (PALLET_WINDOW_AT.x, PALLET_WINDOW_AT.y)
    );
}

/// Esc during the drag puts the window back where the drag began; nothing
/// lands on the release that follows.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn esc_puts_a_dragged_pallet_window_back() {
    use crate::ui::dock::PanelId;
    if !crate::app::tool_windows::can_drag_dock() {
        return;
    }
    let (mut app, window) = app_with_pallet_window();
    let _ = drag_window_to(
        &mut app,
        window,
        over_workspace(iced::Point::new(10.0, 400.0)),
    );
    assert_ne!(
        os_window(&app, window).placement.x,
        PALLET_WINDOW_AT.x,
        "it moved"
    );
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Key(window, "ESCAPE".into())));
    assert!(app.dock_ui.dock_drag.is_none());
    let back = os_window(&app, window).placement;
    assert_eq!((back.x, back.y), (PALLET_WINDOW_AT.x, PALLET_WINDOW_AT.y));
    let _ = release_window(&mut app, window);
    assert!(app.dock_ui.dock.is_separate(PanelId::QuickCalc) && has_window(&app, window));
}

/// Where the window manager moves the window (native Wayland), the first
/// motion hands the press over to it and nothing docks.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_system_moved_pallet_window_hands_the_drag_over() {
    use crate::ui::dock::{DockDrag, DockMsg, PanelId};
    let (mut app, window) = app_with_pallet_window();
    app.dock_ui.dock_drag = Some(DockDrag::moving_window(
        PanelId::QuickCalc,
        window,
        PALLET_WINDOW_AT,
        PALLET_WINDOW_SCALE,
        true,
    ));
    let press = iced::Point::new(BAR_GRAB.x, BAR_GRAB.y);
    let task = app.update_root(Message::Dock(DockMsg::WindowPointer(window, press)));
    assert!(app.dock_ui.dock_drag.is_none());
    let drags = window_actions(task)
        .into_iter()
        .filter(|a| matches!(a, iced_runtime::window::Action::Drag(id) if *id == window))
        .count();
    assert_eq!(drags, 1, "the window manager moves it");
}

/// The window actions `task` asks for, as far as they are ready.
#[cfg(not(target_arch = "wasm32"))]
fn window_actions(task: Task) -> Vec<iced_runtime::window::Action> {
    use iced::futures::{FutureExt, StreamExt};
    let Some(mut stream) = iced_runtime::task::into_stream(task) else {
        return Vec::new();
    };
    let mut actions = Vec::new();
    while let Some(Some(action)) = stream.next().now_or_never() {
        if let iced_runtime::Action::Window(action) = action {
            actions.push(action);
        }
    }
    actions
}

/// Double-click on its title bar, or the menu's Float in main window,
/// floats it in the main window; Dock left docks it. Either way the window
/// closes.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_pallet_windows_bar_floats_or_docks_it() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let (mut app, window) = app_with_pallet_window();
    let _ = app.update_root(Message::Dock(DockMsg::WindowBarPress(window)));
    let _ = app.update_root(Message::Dock(DockMsg::WindowBarDoubleClick(window)));
    assert!(app.dock_ui.dock_drag.is_none());
    assert!(app.dock_ui.dock.float_rect(PanelId::QuickCalc).is_some());
    assert!(!has_window(&app, window));

    let (mut app, window) = app_with_pallet_window();
    let _ = app.update_root(Message::Dock(DockMsg::WindowMenu(Some(window))));
    let focus = app.update_root(Message::Dock(DockMsg::DockTo(
        PanelId::QuickCalc,
        DockSide::Left,
    )));
    assert_eq!(focus_targets(focus), vec![app.windows.main_window.unwrap()]);
    assert_eq!(
        app.dock_ui
            .dock
            .location(PanelId::QuickCalc)
            .map(|(s, _)| s),
        Some(DockSide::Left)
    );
    assert!(!app.dock_ui.dock.is_separate(PanelId::QuickCalc) && !has_window(&app, window));
    assert_eq!(app.dock_ui.dock_window_menu, None);
}

/// The pointer enters (`inside`) or leaves pallet window `window`, and the
/// hover delay runs out: the update of that.
#[cfg(not(target_arch = "wasm32"))]
fn hover_settled(app: &mut OpenCADStudio, window: iced::window::Id, inside: bool) -> Task {
    use crate::ui::dock::DockMsg;
    let _ = app.update_root(Message::Dock(DockMsg::WindowHover(window, inside)));
    let gen = os_window(app, window).fold_gen;
    app.update_root(Message::Dock(DockMsg::WindowFoldSettled(
        window, !inside, gen,
    )))
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn layers_unfolds_its_window_and_keeps_auto_hide() {
    use crate::ui::dock::{DockMsg, PanelId};
    use iced_runtime::window::Action;
    let (mut app, window) = app_with_detached_pallet(PanelId::Layers);
    let full = os_window(&app, window).placement;
    let _ = app.update_root(Message::Dock(DockMsg::AutoCollapseToggle(PanelId::Layers)));
    let _ = hover_settled(&mut app, window, false);
    assert!(os_window(&app, window).folded);

    let actions = window_actions(submit_layers(&mut app));
    assert!(!os_window(&app, window).folded);
    assert!(actions.iter().any(|a| matches!(a, Action::Resize(id, size)
        if *id == window && (size.width, size.height) == (full.w, full.h))));
    assert!(actions
        .iter()
        .any(|a| matches!(a, Action::GainFocus(id) if *id == window)));

    // An earlier pointer exit must not fold the window just raised by LAYERS.
    let _ = app.update_root(Message::Dock(DockMsg::WindowHover(window, false)));
    let gen = os_window(&app, window).fold_gen;
    let _ = submit_layers(&mut app);
    let _ = app.update_root(Message::Dock(DockMsg::WindowFoldSettled(window, true, gen)));
    assert!(!os_window(&app, window).folded);
    let _ = hover_settled(&mut app, window, false);
    assert!(os_window(&app, window).folded);
}

/// With its pin off, a pallet's window folds down to its title bar once the
/// pointer has been away for the hover delay, as wide as a pallet folded in
/// the main window, keeps its full size for the next time it opens, and
/// opens again once the pointer is back or the pin is on again.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn an_auto_hiding_pallet_window_folds_to_its_title_bar() {
    use crate::ui::dock::{DockMsg, PanelId};
    let (mut app, window) = app_with_pallet_window();
    let full = os_window(&app, window).placement;
    let folded = |app: &OpenCADStudio| os_window(app, window).folded;
    // Pinned: leaving changes nothing.
    let _ = hover_settled(&mut app, window, false);
    assert!(!folded(&app));
    let pin = Message::Dock(DockMsg::AutoCollapseToggle(PanelId::QuickCalc));
    let _ = app.update_root(pin.clone());
    assert!(app.dock_ui.dock.auto_collapse(PanelId::QuickCalc));
    // Back before the delay ran out: it stays open.
    let _ = app.update_root(Message::Dock(DockMsg::WindowHover(window, false)));
    let gen = os_window(&app, window).fold_gen;
    let _ = app.update_root(Message::Dock(DockMsg::WindowHover(window, true)));
    let _ = app.update_root(Message::Dock(DockMsg::WindowFoldSettled(window, true, gen)));
    assert!(!folded(&app));
    // Away for the delay: folded, as wide as a folded floating pallet.
    let fold = hover_settled(&mut app, window, false);
    assert!(folded(&app));
    let outline = if crate::app::tool_windows::pallet_window_frameless() {
        // One pixel of the window's own screen (scale 1.5), each side.
        2.0 * crate::ui::icons::hairline_at(PALLET_WINDOW_SCALE)
    } else {
        0.0
    };
    let widths: Vec<f32> = window_actions(fold)
        .into_iter()
        .filter_map(|a| match a {
            iced_runtime::window::Action::Resize(id, size) if id == window => Some(size.width),
            _ => None,
        })
        .collect();
    assert_eq!(widths, vec![crate::ui::dock::DOCK_FLOAT_BAR_W + outline]);
    // The system reports the folded size: the window keeps its own.
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Resized(
        window, widths[0], full.h,
    )));
    let kept = app.dock_ui.dock.detached[&PanelId::QuickCalc];
    assert_eq!((kept.w, kept.h), (full.w, full.h));
    // The pointer back: open.
    let _ = hover_settled(&mut app, window, true);
    assert!(!folded(&app));
    // Folded again, the pin on opens it at once.
    let _ = hover_settled(&mut app, window, false);
    assert!(folded(&app));
    let _ = app.update_root(pin);
    assert!(!folded(&app));
}

/// Two pallet windows side by side: passing from one into the other within
/// the hover delay still folds the one that was left.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn leaving_one_pallet_window_for_another_still_folds_it() {
    use crate::ui::dock::{DockMsg, PanelId};
    let (mut app, left) = app_with_pallet_window();
    let _ = app.dock_set_open(PanelId::Count, true);
    let _ = app.detach_panel(PanelId::Count);
    let _ = app.update_root(Message::Noop);
    let other = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == crate::app::tool_windows::Detached::Panel(PanelId::Count))
        .expect("its own window")
        .id;
    let _ = app.update_root(Message::Dock(DockMsg::AutoCollapseToggle(
        PanelId::QuickCalc,
    )));
    let _ = app.update_root(Message::Dock(DockMsg::WindowHover(left, false)));
    let gen = os_window(&app, left).fold_gen;
    let _ = app.update_root(Message::Dock(DockMsg::WindowHover(other, true)));
    let _ = app.update_root(Message::Dock(DockMsg::WindowFoldSettled(left, true, gen)));
    assert!(os_window(&app, left).folded);
    assert!(!os_window(&app, other).folded);
}

/// The pallet's window draws its title bar, with its menu when open.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_pallet_window_draws_its_title_bar_and_menu() {
    use crate::ui::dock::DockMsg;
    let (mut app, window) = app_with_pallet_window();
    let view = app.os_window_view(window).expect("its view");
    let mut ui =
        iced_test::simulator::Simulator::with_size(iced::Settings::default(), (360.0, 500.0), view);
    assert!(ui
        .find(iced::widget::Id::new(
            crate::app::dock::PALLET_WINDOW_BAR_ID
        ))
        .is_ok());
    drop(ui);
    let _ = app.update_root(Message::Dock(DockMsg::WindowMenu(Some(window))));
    let view = app.os_window_view(window).expect("its view");
    let mut ui =
        iced_test::simulator::Simulator::with_size(iced::Settings::default(), (360.0, 500.0), view);
    ui.click(crate::t!("Float in main window").into_owned())
        .expect("the menu's entry");
    let sent: Vec<Message> = ui.into_messages().collect();
    assert!(sent
        .iter()
        .any(|m| matches!(m, Message::OsWindow(OsWindowMsg::Return(w)) if *w == window)));
}

// ── Tearing a pallet out of the main window (desktop) ───────────────────────

/// A dock app whose main window stands at (100, 50), Properties docked.
#[cfg(not(target_arch = "wasm32"))]
fn app_for_tear_out() -> (OpenCADStudio, iced::window::Id) {
    let mut app = dock_app();
    let main = iced::window::Id::unique();
    app.windows.main_window = Some(main);
    app.windows.main_window_at = Some(iced::Point::new(100.0, 50.0));
    (app, main)
}

/// Press Properties' title bar and drag it towards the right edge; the
/// grab offset the drag holds it at.
#[cfg(not(target_arch = "wasm32"))]
fn drag_to_the_edge(app: &mut OpenCADStudio) -> iced::Vector {
    use crate::ui::dock::{DockDrag, DockMsg, PanelId};
    let _ = app.update_root(Message::Dock(DockMsg::DockGrab(PanelId::Properties)));
    assert_eq!(
        app.dock_pointer_feed(),
        app.windows.main_window,
        "the main window feeds the drag"
    );
    for x in [100.0, 300.0, 1590.0] {
        let _ = app.update_root(Message::Dock(DockMsg::DragMove(iced::Point::new(x, 300.0))));
    }
    match app.dock_ui.dock_drag {
        Some(DockDrag::Move { grab, .. }) => grab,
        _ => panic!("dragging"),
    }
}

/// Properties torn out of the main window (pointer at (1700, 300) in it).
#[cfg(not(target_arch = "wasm32"))]
fn torn_out() -> (
    OpenCADStudio,
    iced::window::Id,
    iced::window::Id,
    iced::Vector,
) {
    let (mut app, main) = app_for_tear_out();
    let grab = drag_to_the_edge(&mut app);
    let _ = app.update_root(pointer(main, 1700.0, 300.0));
    let window = torn_window(&app).expect("torn out");
    (app, main, window, grab)
}

#[cfg(not(target_arch = "wasm32"))]
fn pointer(window: iced::window::Id, x: f32, y: f32) -> Message {
    Message::Dock(crate::ui::dock::DockMsg::WindowPointer(
        window,
        iced::Point::new(x, y),
    ))
}

#[cfg(not(target_arch = "wasm32"))]
fn torn_window(app: &OpenCADStudio) -> Option<iced::window::Id> {
    app.windows
        .os_windows
        .iter()
        .find(|w| {
            w.content
                == crate::app::tool_windows::Detached::Panel(crate::ui::dock::PanelId::Properties)
        })
        .map(|w| w.id)
}

/// A docked pallet dragged past the main window's edge is torn out there
/// and then: it opens in a window of its own under the pointer, held where
/// it was grabbed, which follows the pointer (the main window still feeds
/// it). Released outside it stays there and gets the focus.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_pallet_dragged_past_the_main_windows_edge_tears_out_at_once() {
    use crate::ui::dock::{DockMsg, PanelId};
    if !crate::app::tool_windows::can_drag_dock() {
        return;
    }
    let (mut app, main) = app_for_tear_out();
    let grab = drag_to_the_edge(&mut app);
    // Just past the edge, within the margin: still in the main window.
    let _ = app.update_root(pointer(main, 1605.0, 300.0));
    assert!(!app.dock_ui.dock.is_separate(PanelId::Properties));
    // Past the margin: torn out, its window open under the pointer.
    let _ = app.update_root(pointer(main, 1700.0, 300.0));
    assert!(app.dock_ui.dock.is_separate(PanelId::Properties));
    let window = torn_window(&app).expect("its window opened at once");
    assert_eq!(
        app.dock_ui.dock_drag.and_then(|d| d.own_window()),
        Some(window)
    );
    assert_eq!(
        app.dock_pointer_feed(),
        Some(main),
        "the main window still feeds it"
    );
    let s = crate::ui::icons::scale_factor();
    let placement = |app: &OpenCADStudio| {
        let p = os_window(app, window).placement;
        (p.x, p.y)
    };
    assert_eq!(
        placement(&app),
        ((100.0 + 1700.0 - grab.x) * s, (50.0 + 300.0 - grab.y) * s)
    );
    // It follows the pointer.
    let _ = app.update_root(pointer(main, 1800.0, 320.0));
    let (x, y) = placement(&app);
    assert!((x - (100.0 + 1800.0 - grab.x) * s).abs() < 0.01);
    assert!((y - (50.0 + 320.0 - grab.y) * s).abs() < 0.01);
    // Released there: it stays, and takes the focus.
    let focus = app.update_root(Message::Dock(DockMsg::WindowRelease(main)));
    assert_eq!(focus_targets(focus), vec![window]);
    assert!(app.dock_ui.dock_drag.is_none() && app.dock_ui.dock_tear_undo.is_none());
    assert!(app.dock_ui.dock.is_separate(PanelId::Properties) && has_window(&app, window));
}

/// Torn out and brought back over the left strip before the release: it
/// docks there and its window closes, as a pallet window dragged there.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_torn_out_pallet_brought_back_docks() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    if !crate::app::tool_windows::can_drag_dock() {
        return;
    }
    let (mut app, main, window, _) = torn_out();
    // The workspace starts at the main window's top-left here.
    app.dock_ui.dock_workspace_origin = Some(iced::Point::ORIGIN);
    let _ = app.update_root(pointer(main, 10.0, 400.0));
    assert!(docks_left(drag_target(&app)), "{:?}", drag_target(&app));
    let _ = app.update_root(Message::Dock(DockMsg::WindowRelease(main)));
    assert!(!app.dock_ui.dock.is_separate(PanelId::Properties));
    assert_eq!(
        app.dock_ui
            .dock
            .location(PanelId::Properties)
            .map(|(s, _)| s),
        Some(DockSide::Left)
    );
    assert!(!has_window(&app, window));
}

/// Esc after a tear-out, whichever window has the keyboard (the main one,
/// or the torn-out one a window manager gave the focus): the pallet is back
/// where it was, its window gone.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn esc_puts_a_torn_out_pallet_back() {
    use crate::ui::dock::{DockMsg, PanelId};
    if !crate::app::tool_windows::can_drag_dock() {
        return;
    }
    for in_torn_window in [false, true] {
        let before = app_for_tear_out()
            .0
            .dock_ui
            .dock
            .location(PanelId::Properties);
        let (mut app, _, window, _) = torn_out();
        let esc = if in_torn_window {
            Message::OsWindow(OsWindowMsg::Key(window, "ESCAPE".into()))
        } else {
            Message::Dock(DockMsg::DragCancel)
        };
        let _ = app.update_root(esc);
        assert!(app.dock_ui.dock_drag.is_none() && app.dock_ui.dock_tear_undo.is_none());
        assert_eq!(app.dock_ui.dock.location(PanelId::Properties), before);
        assert!(!app.dock_ui.dock.is_separate(PanelId::Properties) && !has_window(&app, window));
    }
}

/// A whole group never leaves the main window, and with the main window's
/// place unknown nothing does.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_group_or_an_unplaced_main_window_never_drags_out() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    let main = iced::window::Id::unique();
    app.windows.main_window = Some(main);
    let _ = app.update_root(Message::Dock(DockMsg::DockGrab(PanelId::Properties)));
    assert_eq!(
        app.dock_pointer_feed(),
        None,
        "where the main window is is unknown"
    );
    let _ = app.update_root(Message::Dock(DockMsg::DragRelease));
    app.windows.main_window_at = Some(iced::Point::ORIGIN);
    let _ = app.update_root(Message::Dock(DockMsg::GroupGrab(DockSide::Left, 0)));
    assert_eq!(app.dock_pointer_feed(), None);
    for y in [200.0, 260.0] {
        let _ = app.update_root(Message::Dock(DockMsg::DragMove(iced::Point::new(10.0, y))));
    }
    let _ = app.update_root(pointer(main, -200.0, 300.0));
    assert!(
        !app.dock_ui.dock.is_separate(PanelId::Properties),
        "not torn out"
    );
    let _ = app.update_root(Message::Dock(DockMsg::WindowRelease(main)));
    assert!(!app.dock_ui.dock.is_separate(PanelId::Properties));
}

/// Ctrl held: a drag in the main window does not dock, it only floats (a
/// pallet window's drag: see `a_pallet_window_lands_where_it_is_dropped`).
#[test]
fn ctrl_keeps_a_drag_in_the_main_window_from_docking() {
    use crate::ui::dock::{DropTarget, PanelId};
    let mut app = dock_app();
    let _ = app.on_dock(crate::ui::dock::DockMsg::FloatOut(PanelId::BlockPalette));
    app.keys.ctrl_down = true;
    let target = drag_panel(
        &mut app,
        PanelId::BlockPalette,
        iced::Point::new(500.0, 300.0),
        iced::Point::new(10.0, 60.0),
    );
    assert!(
        matches!(target, Some(DropTarget::Float { .. })),
        "{target:?}"
    );
    assert!(app.dock_ui.dock.float_rect(PanelId::BlockPalette).is_some());
}

/// A tear-out whose drag ends without a release (its pallet closed) leaves
/// nothing to undo behind, and a later drag lands as usual.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_tear_out_that_never_released_leaves_nothing_behind() {
    use crate::ui::dock::{DockMsg, PanelId};
    if !crate::app::tool_windows::can_drag_dock() {
        return;
    }
    let (mut app, _, _, _) = torn_out();
    assert!(app.dock_ui.dock_tear_undo.is_some());
    let _ = app.update_root(Message::Dock(DockMsg::Close(PanelId::Properties)));
    assert!(app.dock_ui.dock_drag.is_none() && app.dock_ui.dock_tear_undo.is_none());
    // A width drag after it starts clean and ends on its release.
    let _ = app.on_dock(DockMsg::ResizeGrab(PanelId::BlockPalette));
    let _ = app.on_dock(DockMsg::DragRelease);
    assert!(app.dock_ui.dock_drag.is_none(), "the width drag ended");
    assert!(!app.dock_ui.dock.is_separate(PanelId::BlockPalette));
}

// ── The system's move loop (Windows) ────────────────────────────────────────

/// Quick Calc's window as the system's move loop moves it (Windows).
#[cfg(not(target_arch = "wasm32"))]
fn system_moving(app: &mut OpenCADStudio, window: iced::window::Id) {
    use crate::ui::dock::{DockDrag, DragSource, PanelId};
    app.windows.main_window_at = Some(iced::Point::ORIGIN);
    app.dock_ui.dock_drag = Some(DockDrag::Move {
        panel: PanelId::QuickCalc,
        group: None,
        origin: None,
        target: None,
        grab: BAR_GRAB,
        bar: crate::app::config::DockSide::Left,
        source: DragSource::OwnWindow {
            window,
            start: PALLET_WINDOW_AT,
            start_scale: PALLET_WINDOW_SCALE,
            grab: Some(BAR_GRAB),
            system: false,
            torn_out: false,
            os_moved: true,
        },
    });
}

/// Where (logical) the system moves Quick Calc's window to have the pointer
/// over the main window's workspace point `p`.
#[cfg(not(target_arch = "wasm32"))]
fn window_at_for(p: iced::Point) -> iced::Point {
    let main = crate::ui::icons::scale_factor();
    let s = PALLET_WINDOW_SCALE;
    iced::Point::new(
        p.x * main / s - BAR_GRAB.x,
        (p.y + WORKSPACE_TOP) * main / s - BAR_GRAB.y,
    )
}

/// Windows: the system's move loop moves the pallet window (it snaps). Each
/// of its moves reports where the window is: with the pointer there over
/// the main window's left strip the dock preview shows, and the release the
/// loop posts docks the pallet. Esc in the loop puts the window back where
/// the drag began before the release: nothing lands then.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_pallet_window_moved_by_the_system_docks_unless_cancelled() {
    use crate::app::config::DockSide;
    use crate::ui::dock::PanelId;
    if !crate::app::tool_windows::can_drag_dock() {
        return;
    }
    for cancelled in [false, true] {
        let (mut app, window) = app_with_pallet_window();
        system_moving(&mut app, window);
        let over_strip = window_at_for(iced::Point::new(10.0, 400.0));
        let _ = app.update_root(Message::OsWindow(OsWindowMsg::Moved(window, over_strip)));
        assert!(docks_left(drag_target(&app)), "{:?}", drag_target(&app));
        if cancelled {
            let s = PALLET_WINDOW_SCALE;
            let start = iced::Point::new(PALLET_WINDOW_AT.x / s, PALLET_WINDOW_AT.y / s);
            let _ = app.update_root(Message::OsWindow(OsWindowMsg::Moved(window, start)));
        }
        let _ = release_window(&mut app, window);
        if cancelled {
            assert!(app.dock_ui.dock.is_separate(PanelId::QuickCalc) && has_window(&app, window));
        } else {
            assert_eq!(
                app.dock_ui
                    .dock
                    .location(PanelId::QuickCalc)
                    .map(|(s, _)| s),
                Some(DockSide::Left)
            );
            assert!(!has_window(&app, window));
        }
    }
}

/// Windows, one drag: torn out of the main window, then handed to the
/// system's move loop while the button is still held. From then on the new
/// window feeds the drag; the loop's moves drive the dock preview and the
/// release it posts docks the pallet back.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_torn_out_pallet_handed_to_the_system_still_docks() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    if !crate::app::tool_windows::can_drag_dock() {
        return;
    }
    let (mut app, main, window, grab) = torn_out();
    assert_eq!(app.dock_pointer_feed(), Some(main));
    // A hand-off for some other window changes nothing.
    let _ = app.update_root(Message::Dock(DockMsg::SystemMoveStarted(main)));
    assert_eq!(app.dock_pointer_feed(), Some(main));
    let _ = app.update_root(Message::Dock(DockMsg::SystemMoveStarted(window)));
    assert_eq!(
        app.dock_pointer_feed(),
        Some(window),
        "the system's loop feeds it now"
    );
    app.dock_ui.dock_workspace_origin = Some(iced::Point::ORIGIN);
    // The system moved the window so that the pointer is over the left strip.
    let at = iced::Point::new(100.0 + 10.0 - grab.x, 50.0 + 400.0 - grab.y);
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Moved(window, at)));
    assert!(docks_left(drag_target(&app)), "{:?}", drag_target(&app));
    let _ = release_window(&mut app, window);
    assert_eq!(
        app.dock_ui
            .dock
            .location(PanelId::Properties)
            .map(|(s, _)| s),
        Some(DockSide::Left)
    );
    assert!(!app.dock_ui.dock.is_separate(PanelId::Properties) && !has_window(&app, window));
}

/// Windows: the torn-out window followed the pointer for a moment before the
/// system's loop took it over; Esc in that loop puts it back where it was
/// handed over, which reads as cancelled: the pallet goes back where it was
/// before the drag and its window closes.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn esc_after_a_moved_hand_over_still_puts_the_pallet_back() {
    use crate::ui::dock::{DockMsg, PanelId};
    if !crate::app::tool_windows::can_drag_dock() {
        return;
    }
    let before = app_for_tear_out()
        .0
        .dock_ui
        .dock
        .location(PanelId::Properties);
    let (mut app, main, window, grab) = torn_out();
    // It follows the pointer until the system takes it over.
    let _ = app.update_root(pointer(main, 1760.0, 330.0));
    let _ = app.update_root(Message::Dock(DockMsg::SystemMoveStarted(window)));
    app.dock_ui.dock_workspace_origin = Some(iced::Point::ORIGIN);
    let away = iced::Point::new(100.0 + 10.0 - grab.x, 50.0 + 400.0 - grab.y);
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Moved(window, away)));
    // Esc: back where it was handed over, then the release.
    let handed_at = iced::Point::new(100.0 + 1760.0 - grab.x, 50.0 + 330.0 - grab.y);
    let _ = app.update_root(Message::OsWindow(OsWindowMsg::Moved(window, handed_at)));
    let _ = release_window(&mut app, window);
    assert_eq!(app.dock_ui.dock.location(PanelId::Properties), before);
    assert!(!app.dock_ui.dock.is_separate(PanelId::Properties) && !has_window(&app, window));
}

/// The floating menu's Open in its own window (offered where no drag can
/// take a pallet out, native Wayland): the pallet leaves the layout for a
/// window of its own.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn open_in_its_own_window_moves_a_floating_pallet_out() {
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    app.windows.main_window = Some(iced::window::Id::unique());
    let id = PanelId::QuickCalc;
    let _ = app.dock_set_open(id, true);
    let _ = app.update_root(Message::Dock(DockMsg::FloatOut(id)));
    assert!(app.dock_ui.dock.float_rect(id).is_some());
    let _ = app.update_root(Message::Dock(DockMsg::Detach(id)));
    let _ = app.update_root(Message::Noop);
    assert!(app.dock_ui.dock.is_separate(id) && !app.dock_ui.dock.is_placed(id));
    assert!(app
        .windows
        .os_windows
        .iter()
        .any(|w| w.content == crate::app::tool_windows::Detached::Panel(id)));
}

/// A right-click on a drawing's tab opens the tab's own menu (Open File
/// Location and the like), not the tab bar's menu on top of it; the empty
/// part of the bar opens the bar's. Both bar places.
#[test]
fn a_right_click_on_a_tab_opens_only_the_tabs_own_menu() {
    use crate::ui::messages::DocTabMsg;
    use iced_test::core::{mouse, shell, window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    for above in [false, true] {
        let mut app = dock_app();
        let i = app.active_tab;
        app.doc_tabs_ui.file_tabs_above_docks = above;
        app.tabs[i].current_path = Some("plan-a.dwg".into());
        let name = app.tabs[i].tab_display_name();
        let tab = find_tab_in_view(&app, &name);
        // Every message the opened menu can send, one click per 8 px.
        let menu_at = |at: iced::Point| {
            let mut sent = Vec::new();
            for row in 0..40 {
                let mut renderer = headless_renderer();
                let mut cache = Cache::default();
                let item = iced::Point::new(at.x + 30.0, at.y + 4.0 + 8.0 * row as f32);
                let press = |button| iced::Event::Mouse(mouse::Event::ButtonPressed(button));
                let release = |button| iced::Event::Mouse(mouse::Event::ButtonReleased(button));
                let moved = |position| iced::Event::Mouse(mouse::Event::CursorMoved { position });
                for (point, event) in [
                    (at, moved(at)),
                    (at, press(mouse::Button::Right)),
                    (at, release(mouse::Button::Right)),
                    (item, moved(item)),
                    (item, press(mouse::Button::Left)),
                    (item, release(mouse::Button::Left)),
                ] {
                    let mut ui =
                        UserInterface::build(app.view_main(), VIEW_SIZE, cache, &mut renderer);
                    let _ = ui.update(
                        &window::Headless,
                        &shell::Waker::noop(),
                        &[event],
                        mouse::Cursor::Available(point),
                        &mut renderer,
                        &mut sent,
                    );
                    cache = ui.into_cache();
                }
            }
            let tabs = sent
                .iter()
                .any(|m| matches!(m, Message::DocTab(DocTabMsg::OpenFileLocation(_))));
            let bars = sent.iter().any(|m| {
                matches!(
                    m,
                    Message::Chrome(crate::ui::messages::ChromeMsg::DocTabsAboveDocks(_))
                )
            });
            (tabs, bars)
        };
        assert_eq!(menu_at(tab), (true, false), "on the tab, bar above: {above}");
        let empty = iced::Point::new(tab.x + 400.0, tab.y);
        assert_eq!(menu_at(empty), (false, true), "on the empty bar, bar above: {above}");
    }
}

/// Wayland `window::Event::Drag*`: dragging a detached pallet window over the
/// main window's left edge previews a dock target, and dropping docks it back
/// and closes its separate OS window.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn wayland_drag_docks_detached_pallet_back_into_main_window() {
    use crate::app::config::DockSide;
    use crate::app::dock::window::{encode_panel_drag, PANEL_DRAG_MIME};
    use crate::ui::dock::{DockDrag, DockMsg, DropTarget, PanelId};
    let mut app = dock_app();
    let main = iced::window::Id::unique();
    app.windows.main_window = Some(main);
    app.win_size = (1600.0, 900.0);
    app.dock_ui.dock_workspace_origin = Some(iced::Point::new(0.0, 120.0));
    app.windows.wayland_toplevel_drag = true;

    let id = PanelId::Properties;
    let _ = app.dock_set_open(id, true);
    let _ = app.update_root(Message::Dock(DockMsg::Detach(id)));
    let _ = app.update_root(Message::Noop);
    assert!(app.dock_ui.dock.is_separate(id));
    let win = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == crate::app::tool_windows::Detached::Panel(id))
        .expect("detached pallet window opened")
        .id;

    // Simulate active Wayland drag from the detached pallet window.
    app.dock_ui.dock_drag = Some(DockDrag::moving_window(
        id,
        win,
        iced::Point::new(f32::NAN, f32::NAN),
        1.0,
        true,
    ));

    let _ = app.update_root(Message::Window(WindowMsg::DragEntered {
        window: main,
        mime_types: vec![PANEL_DRAG_MIME.to_string()],
        position: iced::Point::new(12.0, 350.0),
    }));
    assert!(matches!(
        app.dock_ui.dock_drag,
        Some(DockDrag::Move {
            target: Some(DropTarget::Edge {
                side: DockSide::Left,
                ..
            }),
            ..
        })
    ));

    let _ = app.update_root(Message::Window(WindowMsg::DragDropped {
        window: main,
        mime: PANEL_DRAG_MIME.to_string(),
        data: encode_panel_drag(id),
        position: iced::Point::new(12.0, 350.0),
    }));
    assert!(!app.dock_ui.dock.is_separate(id));
    assert_eq!(app.dock_ui.dock.location(id).map(|(s, _)| s), Some(DockSide::Left));
    assert!(!has_window(&app, win));
}

/// Wayland: motion that still arrives after the platform drag began does not
/// begin a second one. That would end the first while it runs, a protocol
/// error for which the compositor closes the app.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn wayland_pallet_drag_starts_only_once() {
    use crate::ui::dock::{DockDrag, DockMsg, PanelId};
    let mut app = dock_app();
    app.windows.main_window = Some(iced::window::Id::unique());
    app.windows.wayland_toplevel_drag = true;
    let id = PanelId::QuickCalc;
    let _ = app.dock_set_open(id, true);
    let _ = app.update_root(Message::Dock(DockMsg::Detach(id)));
    let _ = app.update_root(Message::Noop);
    let win = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == crate::app::tool_windows::Detached::Panel(id))
        .expect("detached pallet window opened")
        .id;
    let nowhere = iced::Point::new(f32::NAN, f32::NAN);
    app.dock_ui.dock_drag = Some(DockDrag::moving_window(id, win, nowhere, 1.0, true));

    let mut at = |x: f32| {
        let point = iced::Point::new(x, 200.0);
        app.update_root(Message::Dock(DockMsg::WindowPointer(win, point))).units()
    };
    at(10.0);
    let idle = at(11.0);
    assert!(at(20.0) > idle, "past the threshold the drag begins");
    for x in [21.0, 40.0, 60.0, 80.0] {
        assert_eq!(at(x), idle, "at {x} no second drag");
    }
}

/// Wayland `window::Event::Drag*`: dropping a detached pallet over the center
/// of the workspace (or with Ctrl held) floats it in the main window; leaving
/// and finishing outside keeps it as a detached window.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn wayland_drag_floats_or_stays_detached_outside_main_window() {
    use crate::app::dock::window::{encode_panel_drag, PANEL_DRAG_MIME};
    use crate::ui::dock::{DockDrag, DockMsg, PanelId};
    let mut app = dock_app();
    let main = iced::window::Id::unique();
    app.windows.main_window = Some(main);
    app.win_size = (1600.0, 900.0);
    app.dock_ui.dock_workspace_origin = Some(iced::Point::new(0.0, 120.0));
    app.windows.wayland_toplevel_drag = true;

    let id = PanelId::QuickCalc;
    let _ = app.dock_set_open(id, true);
    let _ = app.update_root(Message::Dock(DockMsg::Detach(id)));
    let _ = app.update_root(Message::Noop);
    let win = app
        .windows
        .os_windows
        .iter()
        .find(|w| w.content == crate::app::tool_windows::Detached::Panel(id))
        .expect("detached pallet window opened")
        .id;

    // Enter, leave, and finish outside -> stays detached.
    app.dock_ui.dock_drag = Some(DockDrag::moving_window(
        id,
        win,
        iced::Point::new(f32::NAN, f32::NAN),
        1.0,
        true,
    ));
    let _ = app.update_root(Message::Window(WindowMsg::DragEntered {
        window: main,
        mime_types: vec![PANEL_DRAG_MIME.to_string()],
        position: iced::Point::new(600.0, 400.0),
    }));
    let _ = app.update_root(Message::Window(WindowMsg::DragLeft(main)));
    assert!(matches!(
        app.dock_ui.dock_drag,
        Some(DockDrag::Move { target: None, .. })
    ));
    let _ = app.update_root(Message::Window(WindowMsg::DragFinished(
        iced::window::DragOutcome::Cancelled,
    )));
    assert!(app.dock_ui.dock_drag.is_none());
    assert!(app.dock_ui.dock.is_separate(id) && has_window(&app, win));

    // Drop over workspace center -> floats in main window and closes OS window.
    app.dock_ui.dock_drag = Some(DockDrag::moving_window(
        id,
        win,
        iced::Point::new(f32::NAN, f32::NAN),
        1.0,
        true,
    ));
    let _ = app.update_root(Message::Window(WindowMsg::DragDropped {
        window: main,
        mime: PANEL_DRAG_MIME.to_string(),
        data: encode_panel_drag(id),
        position: iced::Point::new(700.0, 420.0),
    }));
    assert!(!app.dock_ui.dock.is_separate(id));
    assert!(app.dock_ui.dock.float_rect(id).is_some());
    assert!(!has_window(&app, win));
}
