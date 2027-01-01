//! Dock behaviour through the app: drags, hover, menus, and the real view.

use crate::app::{Message, OpenCADStudio};
use authoring::{authoring_capture, authoring_click, authoring_control, authoring_snapshot};

mod authoring;
mod layout_tab_selection;
mod pallet_windows;

pub(super) use authoring::authoring_app;

pub(super) fn fresh() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    // These tests drive dock controls, not the hardware warning dialog.
    // Software snapshots intentionally have no scene GPU adapter.
    app.prefs.gpu_warning_silenced = crate::scene::pipeline::gpu_status()
        .identity()
        .or_else(|| crate::scene::pipeline::GpuStatus::NoRenderer.identity())
        .unwrap();
    app.pending
        .pending_startup_modals
        .retain(|modal| *modal != crate::app::ModalKind::GpuWarning);
    if app.active_modal == Some(crate::app::ModalKind::GpuWarning) {
        app.active_modal = None;
    }
    app
}

#[test]
fn blockpalette_pin_toggles_autocollapse_and_close_hides() {
    let mut app = fresh();
    app.panels_shown.show_block_palette = true;
    let id = crate::ui::dock::PanelId::BlockPalette;
    let _ = app.on_dock(crate::ui::dock::DockMsg::AutoCollapseToggle(id));
    assert!(app.dock_ui.dock.auto_hides(id), "pin enables auto-hide");
    let _ = app.on_dock(crate::ui::dock::DockMsg::AutoCollapseToggle(id));
    assert!(
        !app.dock_ui.dock.auto_hides(id),
        "second pin disables auto-hide"
    );
    let _ = app.on_dock(crate::ui::dock::DockMsg::Close(id));
    assert!(
        !app.panels_shown.show_block_palette,
        "close dismisses the sidebar"
    );
}

/// A hermetic app with a 1600×900 workspace and the default dock layout
/// (Properties left, block palette right), both shown.
/// Run `f` on a thread with the stack the application's own threads get:
/// building and driving the real view is deeper than a default test thread.
/// One at a time: two headless renderers made in parallel crash the process.
fn with_stack(f: impl FnOnce() + Send + 'static) {
    let _one = crate::headless_ui_lock();
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(f)
        .expect("spawn test thread")
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

fn dock_app() -> OpenCADStudio {
    let mut app = fresh();
    // Tests load the user's persisted config; reset the dock to a known
    // state so this stays hermetic.
    app.dock_ui.dock = Default::default();
    app.dock_ui.dock.ensure_settings();
    app.panels_shown.show_properties = true;
    app.panels_shown.show_block_palette = true;
    let i = app.active_tab;
    // A 900 px workspace: the docks run its full height, the drawing-tab
    // bar between them sits over the viewport.
    let vp_h = 900.0 - crate::ui::style::kit_metrics::TAB_BAR_H;
    app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600.0, vp_h);
    app.win_size = (1600.0, 900.0);
    app
}

/// Where the current dock drag would land, if it has started.
fn drag_target(app: &OpenCADStudio) -> Option<crate::ui::dock::DropTarget> {
    app.dock_ui
        .dock_drag
        .and_then(|d| d.movement())
        .and_then(|(_, _, target)| target)
}

/// Press `id`'s title bar at `from`, drag to `to`, and return the target
/// shown just before release.
fn drag_panel(
    app: &mut OpenCADStudio,
    id: crate::ui::dock::PanelId,
    from: iced::Point,
    to: iced::Point,
) -> Option<crate::ui::dock::DropTarget> {
    use crate::ui::dock::DockMsg;
    let _ = app.on_dock(DockMsg::DockGrab(id));
    let _ = app.on_dock(DockMsg::DragMove(from));
    let _ = app.on_dock(DockMsg::DragMove(to));
    let target = drag_target(app);
    let _ = app.on_dock(DockMsg::DragRelease);
    target
}

#[test]
fn dropping_on_a_pallets_top_or_bottom_half_stacks_above_or_below_it() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DropTarget, PanelId};
    let mut app = dock_app();
    let id = PanelId::BlockPalette;
    assert_eq!(app.dock_ui.dock.location(id), Some((DockSide::Right, 0)));
    let target = drag_panel(
        &mut app,
        id,
        iced::Point::new(1500.0, 10.0),
        iced::Point::new(150.0, 300.0),
    );
    assert_eq!(
        target,
        Some(DropTarget::Join {
            side: DockSide::Left,
            group: 0,
            index: 0
        })
    );
    assert_eq!(
        app.dock_ui.dock.left[0].panels,
        vec![PanelId::BlockPalette, PanelId::Properties]
    );
    assert!(app.dock_ui.dock.right.is_empty());
    // The bottom half of a pallet stacks below it.
    let target = drag_panel(
        &mut app,
        id,
        iced::Point::new(150.0, 100.0),
        iced::Point::new(150.0, 800.0),
    );
    assert_eq!(
        target,
        Some(DropTarget::Join {
            side: DockSide::Left,
            group: 0,
            index: 2
        })
    );
    assert_eq!(
        app.dock_ui.dock.left[0].panels,
        vec![PanelId::Properties, PanelId::BlockPalette]
    );
}

#[test]
fn dock_dragging_a_lone_pallet_over_its_own_group_is_a_no_op() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DropTarget, PanelId};
    let mut app = dock_app();
    let before = app.dock_ui.dock.clone();
    // The right edge's only group holds just the block palette; drag it
    // around over itself.
    let target = drag_panel(
        &mut app,
        PanelId::BlockPalette,
        iced::Point::new(1500.0, 10.0),
        iced::Point::new(1450.0, 600.0),
    );
    assert_eq!(
        target,
        Some(DropTarget::Join {
            side: DockSide::Right,
            group: 0,
            index: 1
        })
    );
    assert_eq!(app.dock_ui.dock, before);
}

#[test]
fn dock_click_without_drag_changes_nothing() {
    let mut app = dock_app();
    let before = app.dock_ui.dock.clone();
    let id = crate::ui::dock::PanelId::BlockPalette;
    let p = iced::Point::new(1500.0, 10.0);
    let target = drag_panel(&mut app, id, p, iced::Point::new(1502.0, 11.0));
    assert_eq!(target, None, "movement under the threshold is a click");
    assert_eq!(app.dock_ui.dock, before);
}

#[test]
fn dock_drop_below_the_strip_groups_starts_a_new_shown_group() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DropTarget, PanelId};
    let mut app = dock_app();
    let (_, plus_top) = app.dock_strip_layout(DockSide::Left);
    let target = drag_panel(
        &mut app,
        PanelId::BlockPalette,
        iced::Point::new(1500.0, 10.0),
        iced::Point::new(18.0, plus_top + 10.0),
    );
    assert_eq!(
        target,
        Some(DropTarget::Edge {
            side: DockSide::Left,
            index: 1
        })
    );
    assert_eq!(app.dock_ui.dock.left.len(), 2);
    assert_eq!(app.dock_ui.dock.left[1].panels, vec![PanelId::BlockPalette]);
    // The new group is the one shown: the column holds only the palette.
    assert_eq!(app.dock_shown_group(DockSide::Left), Some(1));
    assert_eq!(app.dock_slot_spans(DockSide::Left), vec![(0, 0.0, 900.0)]);
}

#[test]
fn dock_icon_press_switches_the_shown_group() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockGroup, DockMsg, PanelId};
    let mut app = dock_app();
    app.panels_shown.show_browser = true;
    app.dock_ui.dock.left = vec![
        DockGroup::stack(vec![PanelId::Properties, PanelId::BlockPalette]),
        DockGroup::single(PanelId::Browser),
    ];
    app.dock_ui.dock.right.clear();
    // Group 0 shows both stacked pallets.
    assert_eq!(app.dock_slot_spans(DockSide::Left).len(), 2);
    let _ = app.on_dock(DockMsg::IconPress(PanelId::Browser));
    let _ = app.on_dock(DockMsg::DragRelease);
    assert_eq!(app.dock_shown_group(DockSide::Left), Some(1));
    assert_eq!(app.dock_slot_spans(DockSide::Left), vec![(0, 0.0, 900.0)]);
    // Each group keeps its own width.
    app.dock_ui.dock.set_group_width(DockSide::Left, 1, 400.0);
    assert_eq!(app.dock_column_width(DockSide::Left), 400.0);
    let _ = app.on_dock(DockMsg::IconPress(PanelId::BlockPalette));
    let _ = app.on_dock(DockMsg::DragRelease);
    assert_eq!(app.dock_column_width(DockSide::Left), 360.0);
}

#[test]
fn dock_drop_over_the_viewport_floats_the_panel() {
    use crate::ui::dock::{DropTarget, PanelId};
    let mut app = dock_app();
    let target = drag_panel(
        &mut app,
        PanelId::BlockPalette,
        iced::Point::new(1500.0, 10.0),
        iced::Point::new(800.0, 400.0),
    );
    assert!(matches!(target, Some(DropTarget::Float { .. })));
    assert!(app.dock_ui.dock.right.is_empty());
    let f = app
        .dock_ui
        .dock
        .float_rect(PanelId::BlockPalette)
        .expect("floating");
    // The pointer stays on the title bar it held, on the right (#5349).
    let bar_x = f.x + f.w;
    assert!(bar_x <= 800.0 && 800.0 <= bar_x + crate::ui::dock::DOCK_FLOAT_BAR_W);
    assert!(f.y > 350.0 && f.y < 400.0);
    // Dragging a floating panel keeps the grab point under the pointer.
    let target = drag_panel(
        &mut app,
        PanelId::BlockPalette,
        iced::Point::new(f.x + 20.0, f.y + 10.0),
        iced::Point::new(f.x + 120.0, f.y + 60.0),
    );
    assert_eq!(
        target,
        Some(DropTarget::Float {
            x: f.x + 100.0,
            y: f.y + 50.0,
            bar: crate::app::config::DockSide::Right,
        })
    );
    // Opening a floating panel must not re-dock it.
    assert!(app.dock_ui.dock.is_placed(PanelId::BlockPalette));
}

#[test]
fn dock_grip_drag_moves_a_whole_group() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockGroup, DockMsg, PanelId};
    let mut app = dock_app();
    app.panels_shown.show_browser = true;
    app.dock_ui.dock.left = vec![
        DockGroup::stack(vec![PanelId::Properties, PanelId::Browser]),
        DockGroup::single(PanelId::BlockPalette),
    ];
    app.dock_ui.dock.right.clear();
    let (layout, plus_top) = app.dock_strip_layout(DockSide::Left);
    let _ = app.on_dock(DockMsg::GroupGrab(DockSide::Left, 0));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(
        18.0,
        layout[0].top + 2.0,
    )));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(18.0, plus_top + 10.0)));
    let _ = app.on_dock(DockMsg::DragRelease);
    assert_eq!(app.dock_ui.dock.left[0].panels, vec![PanelId::BlockPalette]);
    assert_eq!(
        app.dock_ui.dock.left[1].panels,
        vec![PanelId::Properties, PanelId::Browser]
    );
    // A group dropped over the viewport does not float or split up.
    let before = app.dock_ui.dock.clone();
    let _ = app.on_dock(DockMsg::GroupGrab(DockSide::Left, 1));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(18.0, 300.0)));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(800.0, 400.0)));
    assert_eq!(drag_target(&app), None);
    let _ = app.on_dock(DockMsg::DragRelease);
    assert_eq!(app.dock_ui.dock, before);
}

#[test]
fn dock_closed_pallets_take_no_room_and_empty_groups_hide() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockGroup, PanelId};
    let mut app = dock_app();
    app.dock_ui.dock.left = vec![
        DockGroup::stack(vec![PanelId::BlockPalette, PanelId::Properties]),
        DockGroup::single(PanelId::Browser),
    ];
    app.panels_shown.show_block_palette = false;
    app.panels_shown.show_browser = false;
    // Only Properties is open: one listed group, full height.
    assert_eq!(app.dock_visible_groups(DockSide::Left), vec![0]);
    assert_eq!(app.dock_slot_spans(DockSide::Left), vec![(1, 0.0, 900.0)]);
    // A shown group with nothing open falls back to one that has.
    app.dock_ui.dock.show_group(DockSide::Left, 1);
    assert_eq!(app.dock_shown_group(DockSide::Left), Some(0));
}

#[test]
fn dock_splitter_drag_changes_pallet_heights() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockGroup, DockMsg, PanelId};
    let mut app = dock_app();
    app.dock_ui.dock.left = vec![DockGroup::stack(vec![
        PanelId::BlockPalette,
        PanelId::Properties,
    ])];
    app.dock_ui.dock.right.clear();
    let _ = app.on_dock(DockMsg::SplitGrab(DockSide::Left, 0, 0, 1));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(100.0, 450.0)));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(100.0, 675.0)));
    let _ = app.on_dock(DockMsg::DragRelease);
    // 225 px of a 900 px edge holding 2 weight units = 0.5 units.
    let w = &app.dock_ui.dock.left[0].weights;
    assert!((w[0] - 1.5).abs() < 1e-4 && (w[1] - 0.5).abs() < 1e-4);
    let _ = app.on_dock(DockMsg::SplitReset(DockSide::Left, 0));
    assert_eq!(app.dock_ui.dock.left[0].weights, vec![1.0, 1.0]);
}

#[test]
fn dock_hover_reveals_groups_only_on_an_auto_hiding_edge() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockGroup, DockMsg, PanelId};
    let mut app = dock_app();
    app.panels_shown.show_browser = true;
    app.dock_ui
        .dock
        .left
        .push(DockGroup::single(PanelId::Browser));
    // The pin on any docked pallet turns auto-hide on for its edge.
    let _ = app.on_dock(DockMsg::AutoCollapseToggle(PanelId::Properties));
    assert!(app.dock_ui.dock.edge_auto_hide(DockSide::Left));
    assert!(!app.dock_ui.dock.edge_auto_hide(DockSide::Right));
    assert!(!app.dock_edge_expanded(DockSide::Left));
    // Hovering an icon flies its group out.
    let _ = app.on_dock(DockMsg::Hover(PanelId::Browser));
    // ...but only once the pointer rests: the reveal waits for the delay.
    assert!(!app.dock_edge_expanded(DockSide::Left));
    let _ = app.on_dock(DockMsg::HoverSettled(app.dock_ui.dock_hover_gen));
    assert!(app.dock_edge_expanded(DockSide::Left));
    assert_eq!(app.dock_shown_group(DockSide::Left), Some(1));
    // Leaving and coming back within the delay keeps it open.
    let _ = app.on_dock(DockMsg::HoverExit);
    let stale = app.dock_ui.dock_hover_gen;
    let _ = app.on_dock(DockMsg::HoverStay);
    let _ = app.on_dock(DockMsg::HoverSettled(stale));
    assert!(app.dock_edge_expanded(DockSide::Left));
    let _ = app.on_dock(DockMsg::HoverExit);
    let _ = app.on_dock(DockMsg::HoverSettled(app.dock_ui.dock_hover_gen));
    assert!(!app.dock_edge_expanded(DockSide::Left));
    // Without auto-hide, hovering does not switch groups (clicks do).
    let _ = app.on_dock(DockMsg::AutoCollapseToggle(PanelId::Properties));
    let _ = app.on_dock(DockMsg::Hover(PanelId::Properties));
    assert_eq!(app.dock_shown_group(DockSide::Left), Some(1));
    assert!(app.dock_edge_expanded(DockSide::Left));
}

#[test]
fn dock_auto_hide_waits_for_an_open_layer_color_dropdown() {
    use crate::ui::dock::{DockGroup, DockMsg, PanelId};
    let mut app = dock_app();
    app.dock_ui
        .dock
        .left
        .push(DockGroup::single(PanelId::Layers));
    let _ = app.on_dock(DockMsg::AutoCollapseToggle(PanelId::Layers));
    let _ = app.on_dock(DockMsg::Hover(PanelId::Layers));
    let _ = app.on_dock(DockMsg::HoverSettled(app.dock_ui.dock_hover_gen));
    assert_eq!(app.dock_ui.dock_peek, Some(PanelId::Layers));
    // Opening a row's colour swatch, then moving onto its dropdown, reads
    // as the pointer leaving the edge: the panel must stay out.
    let _ = app.update(Message::Layer(LayerMsg::ColorPickerToggle("0".to_string())));
    assert!(app.tabs[app.active_tab].layers.color_picker_row.is_some());
    let _ = app.on_dock(DockMsg::HoverExit);
    let _ = app.on_dock(DockMsg::HoverSettled(app.dock_ui.dock_hover_gen));
    assert_eq!(app.dock_ui.dock_peek, Some(PanelId::Layers));
    let _ = app.on_dock(DockMsg::HoverSettled(app.dock_ui.dock_hover_gen));
    assert_eq!(app.dock_ui.dock_peek, Some(PanelId::Layers));
    // Once the dropdown closes with the pointer still away, it hides.
    let _ = app.update(Message::Layer(LayerMsg::ColorPickerToggle("0".to_string())));
    let _ = app.on_dock(DockMsg::HoverSettled(app.dock_ui.dock_hover_gen));
    assert_eq!(app.dock_ui.dock_peek, None);
}

#[test]
fn dock_float_resize_grows_the_panel() {
    use crate::ui::dock::{DockMsg, FloatEdge, FloatPanel, PanelId};
    let mut app = dock_app();
    app.dock_ui.dock.float(FloatPanel::new(
        PanelId::BlockPalette,
        100.0,
        100.0,
        260.0,
        300.0,
    ));
    let resize = |app: &mut OpenCADStudio, edge: FloatEdge, from: (f32, f32), to: (f32, f32)| {
        let _ = app.on_dock(DockMsg::FloatResizeGrab(PanelId::BlockPalette, edge));
        let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(from.0, from.1)));
        let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(to.0, to.1)));
        let _ = app.on_dock(DockMsg::DragRelease);
        app.dock_ui.dock.float_rect(PanelId::BlockPalette).unwrap()
    };
    let f = resize(&mut app, FloatEdge::SE, (360.0, 400.0), (400.0, 450.0));
    assert_eq!((f.x, f.y, f.w, f.h), (100.0, 100.0, 300.0, 350.0));
    // The bottom-left corner grows the panel leftward, keeping its right edge.
    let f = resize(&mut app, FloatEdge::SW, (100.0, 450.0), (60.0, 450.0));
    assert_eq!((f.x, f.w, f.h), (60.0, 340.0, 350.0));
    // The top side grows it upward, keeping its bottom edge.
    let f = resize(&mut app, FloatEdge::N, (200.0, 100.0), (200.0, 70.0));
    assert_eq!((f.y, f.h), (70.0, 380.0));
    // The right side only changes the width.
    let f = resize(&mut app, FloatEdge::E, (428.0, 200.0), (408.0, 260.0));
    assert_eq!((f.x, f.y, f.w, f.h), (60.0, 70.0, 320.0, 380.0));
    // Past the minimum the size stops, and going back resumes from the
    // pointer, not from where the panel stopped.
    let _ = app.on_dock(DockMsg::FloatResizeGrab(
        PanelId::BlockPalette,
        FloatEdge::E,
    ));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(408.0, 200.0)));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(100.0, 200.0)));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(398.0, 200.0)));
    let _ = app.on_dock(DockMsg::DragRelease);
    let f = app.dock_ui.dock.float_rect(PanelId::BlockPalette).unwrap();
    assert_eq!(f.w, 310.0);
}

#[test]
fn dock_and_window_changes_set_the_viewport_size_before_layout() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    let i = app.active_tab;
    let vp = |app: &OpenCADStudio| app.tabs[i].scene.selection.borrow().view.vp_size;
    let room = |app: &OpenCADStudio| {
        let (l, r) = app.dock_edge_insets();
        l + r
    };
    let _ = app.update(Message::Dock(DockMsg::HoverExit));
    // Sizing a docked group's width: the viewport loses what the group gains.
    let (w0, h0) = vp(&app);
    let room0 = room(&app);
    let _ = app.update(Message::Dock(DockMsg::ResizeGrab(PanelId::BlockPalette)));
    let _ = app.update(Message::Dock(DockMsg::DragMove(iced::Point::new(
        1300.0, 300.0,
    ))));
    let _ = app.update(Message::Dock(DockMsg::DragMove(iced::Point::new(
        1240.0, 300.0,
    ))));
    assert_eq!(room(&app) - room0, 60.0);
    assert_eq!(vp(&app), (w0 - 60.0, h0));
    let _ = app.update(Message::Dock(DockMsg::DragRelease));
    // Auto-hide on the left: the viewport gains the group's width.
    let (w1, _) = vp(&app);
    let room1 = room(&app);
    let _ = app.update(Message::Dock(DockMsg::AutoCollapseToggle(
        PanelId::Properties,
    )));
    assert!(app.dock_ui.dock.edge_auto_hide(DockSide::Left));
    assert_eq!(vp(&app), (w1 + room1 - room(&app), h0));
    // A window resize changes it by as much as the window (no pan there).
    let (w2, h2) = vp(&app);
    let target = app.tabs[i].scene.view_state.camera.borrow().target;
    let _ = app.update(Message::Window(WindowMsg::Resized(1500.0, 850.0)));
    assert_eq!(vp(&app), (w2 - 100.0, h2 - 50.0));
    assert_eq!(app.tabs[i].scene.view_state.camera.borrow().target, target);
}

#[test]
fn floating_title_bar_only_flips_against_docked_pallets() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    // A bar starts on the side its pallet was docked on: Properties' on the
    // left, the block palette's on the right.
    let _ = app.on_dock(DockMsg::FloatOut(PanelId::Properties));
    assert_eq!(
        app.dock_ui
            .dock
            .float_rect(PanelId::Properties)
            .unwrap()
            .bar,
        DockSide::Left
    );
    let _ = app.on_dock(DockMsg::DockTo(PanelId::Properties, DockSide::Left));
    let _ = app.on_dock(DockMsg::FloatOut(PanelId::BlockPalette));
    let f = app.dock_ui.dock.float_rect(PanelId::BlockPalette).unwrap();
    assert_eq!(f.bar, DockSide::Right);
    // Across the middle of the screen it keeps its side.
    let grab = iced::Point::new(f.x + 100.0, f.y + 10.0);
    drag_panel(
        &mut app,
        PanelId::BlockPalette,
        grab,
        iced::Point::new(500.0, 300.0),
    );
    let f = app.dock_ui.dock.float_rect(PanelId::BlockPalette).unwrap();
    assert!(f.x + f.w < 800.0, "moved left of the middle");
    assert_eq!(f.bar, DockSide::Right);
    // Against the docked Properties column (strip + 250 px) it flips.
    let grab = iced::Point::new(f.x + 100.0, f.y + 10.0);
    drag_panel(
        &mut app,
        PanelId::BlockPalette,
        grab,
        iced::Point::new(380.0, 300.0),
    );
    let f = app.dock_ui.dock.float_rect(PanelId::BlockPalette).unwrap();
    assert!(f.x <= 290.0, "frame touches the docked column: {}", f.x);
    assert_eq!(f.bar, DockSide::Left);
    // Back in the open it stays on the left.
    let grab = iced::Point::new(f.x + 100.0, f.y + 10.0);
    drag_panel(
        &mut app,
        PanelId::BlockPalette,
        grab,
        iced::Point::new(1000.0, 300.0),
    );
    assert_eq!(
        app.dock_ui
            .dock
            .float_rect(PanelId::BlockPalette)
            .unwrap()
            .bar,
        DockSide::Left
    );
}

#[test]
fn floating_title_bar_without_docked_pallets_flips_at_the_screen_edge() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, DropTarget, FloatPanel, PanelId};
    let mut app = dock_app();
    let _ = app.on_dock(DockMsg::FloatOut(PanelId::Properties));
    // Nothing is docked on the left any more.
    assert!(app.dock_shown_group(DockSide::Left).is_none());
    app.dock_ui.dock.float(FloatPanel {
        bar: DockSide::Right,
        ..FloatPanel::new(PanelId::Properties, 400.0, 100.0, 250.0, 300.0)
    });
    // Near the left edge, not touching it: no flip.
    let target = drag_panel(
        &mut app,
        PanelId::Properties,
        iced::Point::new(500.0, 110.0),
        iced::Point::new(150.0, 110.0),
    );
    assert!(
        matches!(target, Some(DropTarget::Float { x, bar: DockSide::Right, .. }) if x == 50.0),
        "{target:?}"
    );
    // The frame touching the screen's left edge flips it, before the
    // pointer reaches the edge zone (no drop preview yet).
    let target = drag_panel(
        &mut app,
        PanelId::Properties,
        iced::Point::new(150.0, 110.0),
        iced::Point::new(90.0, 110.0),
    );
    assert!(
        matches!(target, Some(DropTarget::Float { x, bar: DockSide::Left, .. }) if x == 0.0),
        "{target:?}"
    );
    // Against the right edge's docked pallets it flips back.
    let target = drag_panel(
        &mut app,
        PanelId::Properties,
        iced::Point::new(100.0, 110.0),
        iced::Point::new(1150.0, 110.0),
    );
    assert!(
        matches!(
            target,
            Some(DropTarget::Float {
                bar: DockSide::Right,
                ..
            })
        ),
        "{target:?}"
    );
    app.dock_ui.dock.float(FloatPanel {
        bar: DockSide::Right,
        ..FloatPanel::new(PanelId::Properties, 0.0, 100.0, 250.0, 300.0)
    });
    // The pointer in the edge zone shows the preview; backing out of it
    // keeps the flipped side.
    let _ = app.on_dock(DockMsg::DockGrab(PanelId::Properties));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(100.0, 110.0)));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(20.0, 110.0)));
    assert!(matches!(
        drag_target(&app),
        Some(DropTarget::Edge {
            side: DockSide::Left,
            ..
        })
    ));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(300.0, 110.0)));
    assert!(matches!(
        drag_target(&app),
        Some(DropTarget::Float {
            bar: DockSide::Left,
            ..
        })
    ));
    let _ = app.on_dock(DockMsg::DragRelease);
    assert_eq!(
        app.dock_ui
            .dock
            .float_rect(PanelId::Properties)
            .unwrap()
            .bar,
        DockSide::Left
    );
}

#[test]
fn floating_title_bar_without_docking_flips_at_the_screen_edge() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{FloatPanel, PanelId};
    let mut app = dock_app();
    app.dock_ui.dock.set_docking(PanelId::Count, false);
    app.dock_ui
        .dock
        .float(FloatPanel::new(PanelId::Count, 600.0, 100.0, 280.0, 300.0));
    app.palettes.count_palette.show = true;
    // Against the docked Properties column it does not flip...
    drag_panel(
        &mut app,
        PanelId::Count,
        iced::Point::new(700.0, 110.0),
        iced::Point::new(350.0, 110.0),
    );
    let f = app.dock_ui.dock.float_rect(PanelId::Count).unwrap();
    assert!(f.x > 0.0 && f.x < 290.0);
    assert_eq!(f.bar, DockSide::Left);
    // ...nor at the right docked column; only at the screen edge.
    drag_panel(
        &mut app,
        PanelId::Count,
        iced::Point::new(f.x + 100.0, 110.0),
        iced::Point::new(1300.0, 110.0),
    );
    let f = app.dock_ui.dock.float_rect(PanelId::Count).unwrap();
    assert!(f.x + f.w + crate::ui::dock::DOCK_FLOAT_BAR_W < 1600.0);
    assert_eq!(f.bar, DockSide::Left);
    drag_panel(
        &mut app,
        PanelId::Count,
        iced::Point::new(f.x + 100.0, 110.0),
        iced::Point::new(1590.0, 110.0),
    );
    assert_eq!(
        app.dock_ui.dock.float_rect(PanelId::Count).unwrap().bar,
        DockSide::Right
    );
}

/// The screen x (in the window) of the model camera's target, measured
/// against the current docked edges.
fn target_screen_x(app: &OpenCADStudio, probe: glam::DVec3) -> f64 {
    let i = app.active_tab;
    let cam = app.tabs[i].scene.view_state.camera.borrow();
    let (left, right) = app.dock_edge_insets();
    let vw = f64::from(app.win_size.0 - left - right);
    let vh = app.tabs[i].scene.selection.borrow().view.vp_size.1;
    let wpp = f64::from(2.0 * cam.ortho_size()) / f64::from(vh);
    let cam_right = (cam.rotation * glam::Vec3::X).as_dvec3();
    f64::from(left) + vw * 0.5 + (probe - cam.target).dot(cam_right) / wpp
}

#[test]
fn docking_or_auto_hiding_keeps_the_drawing_in_place() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    let _ = app.update(Message::Dock(DockMsg::HoverExit));
    let probe = app.tabs[app.active_tab]
        .scene
        .view_state
        .camera
        .borrow()
        .target
        + glam::DVec3::new(3.0, 0.0, 0.0);
    let at = target_screen_x(&app, probe);
    let close = |a: f64, b: f64| (a - b).abs() < 1e-3;
    // Auto-hide on the left: the edge shrinks to its strip.
    let before = app.dock_edge_insets();
    let _ = app.update(Message::Dock(DockMsg::AutoCollapseToggle(
        PanelId::Properties,
    )));
    assert!(app.dock_ui.dock.edge_auto_hide(DockSide::Left));
    assert_ne!(app.dock_edge_insets(), before);
    assert!(close(target_screen_x(&app, probe), at));
    // Revealing the auto-hidden group draws over the drawing: no change.
    let insets = app.dock_edge_insets();
    let _ = app.update(Message::Dock(DockMsg::Hover(PanelId::Properties)));
    let _ = app.update(Message::Dock(DockMsg::HoverSettled(
        app.dock_ui.dock_hover_gen,
    )));
    assert!(app.dock_edge_expanded(DockSide::Left));
    assert_eq!(app.dock_edge_insets(), insets);
    // Floating and docking the right pallet.
    let _ = app.update(Message::Dock(DockMsg::FloatOut(PanelId::BlockPalette)));
    assert_eq!(app.dock_edge_insets().1, 0.0);
    assert!(close(target_screen_x(&app, probe), at));
    let _ = app.update(Message::Dock(DockMsg::DockTo(
        PanelId::BlockPalette,
        DockSide::Right,
    )));
    assert!(app.dock_edge_insets().1 > 0.0);
    assert!(close(target_screen_x(&app, probe), at));
    // Sizing a docked group's width.
    let _ = app.update(Message::Dock(DockMsg::ResizeGrab(PanelId::BlockPalette)));
    let _ = app.update(Message::Dock(DockMsg::DragMove(iced::Point::new(
        1300.0, 300.0,
    ))));
    let _ = app.update(Message::Dock(DockMsg::DragMove(iced::Point::new(
        1250.0, 300.0,
    ))));
    let _ = app.update(Message::Dock(DockMsg::DragRelease));
    assert!(close(target_screen_x(&app, probe), at));
}

#[test]
fn opening_a_pallet_is_not_an_edit_of_the_drawing() {
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    let i = app.active_tab;
    let settle = |app: &mut OpenCADStudio| {
        let _ = app.on_tick(iced::time::Instant::now());
    };
    let pan = |app: &mut OpenCADStudio| {
        app.tabs[i].scene.view_state.camera.borrow_mut().pan_screen(40.0, 0.0, 800.0);
        app.tabs[i].scene.epochs.camera_generation += 1;
    };
    let toggle = |app: &mut OpenCADStudio| {
        let before = app.tabs[i].scene.view_state.camera.borrow().target;
        let _ = app.update(Message::Dock(DockMsg::AutoCollapseToggle(PanelId::Properties)));
        assert_ne!(app.tabs[i].scene.view_state.camera.borrow().target, before);
    };
    let _ = app.update(Message::Dock(DockMsg::HoverExit));
    settle(&mut app);
    app.tabs[i].dirty = false;

    toggle(&mut app);
    toggle(&mut app);
    settle(&mut app);
    assert!(!app.tabs[i].dirty, "the docks moved the view");

    pan(&mut app);
    toggle(&mut app);
    settle(&mut app);
    assert!(app.tabs[i].dirty, "the user panned before the docks moved the view");

    app.tabs[i].dirty = false;
    toggle(&mut app);
    pan(&mut app);
    settle(&mut app);
    assert!(app.tabs[i].dirty, "the user panned after it");
}

#[test]
fn dock_edge_menu_adds_and_hides_pallets() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    app.panels_shown.show_browser = false;
    let _ = app.on_dock(DockMsg::EdgeMenu(Some(DockSide::Left)));
    // A drawing without point clouds: their pallets cannot open, and say why.
    let without = app.pallets_without_clouds(&app.tabs[app.active_tab]);
    assert_eq!(
        without.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
        [PanelId::CloudAlign, PanelId::CloudAdjust, PanelId::CloudCompare, PanelId::CloudWeed]
    );
    let plus_top = app.dock_strip_layout(DockSide::Left).1;
    // Checking a closed pallet opens it as a new, shown group here.
    let _ = app.on_dock(DockMsg::EdgeMenuToggle(DockSide::Left, PanelId::Browser));
    assert!(app.panels_shown.show_browser);
    assert_eq!(app.dock_ui.dock.left.len(), 2);
    assert_eq!(app.dock_ui.dock.left[1].panels, vec![PanelId::Browser]);
    assert_eq!(app.dock_shown_group(DockSide::Left), Some(1));
    // The menu stays for the next pick, and its rows stay under the pointer.
    assert_eq!(app.dock_ui.dock_edge_menu, Some(DockSide::Left));
    assert!(app.dock_strip_layout(DockSide::Left).1 > plus_top);
    assert_eq!(app.dock_ui.dock_edge_menu_y, Some(plus_top));
    // Unchecking hides it but keeps its place.
    let _ = app.on_dock(DockMsg::EdgeMenuToggle(DockSide::Left, PanelId::Browser));
    assert!(!app.panels_shown.show_browser);
    assert_eq!(
        app.dock_ui.dock.location(PanelId::Browser),
        Some((DockSide::Left, 1))
    );
    // Opening it again from the same edge reuses that place.
    let _ = app.on_dock(DockMsg::EdgeMenuToggle(DockSide::Left, PanelId::Browser));
    assert_eq!(app.dock_ui.dock.left.len(), 2);
    // A pallet open on the other edge is not checked here: picking it
    // moves it over instead of hiding it.
    let _ = app.on_dock(DockMsg::EdgeMenuToggle(
        DockSide::Left,
        PanelId::BlockPalette,
    ));
    assert!(app.panels_shown.show_block_palette);
    assert!(app.dock_ui.dock.right.is_empty());
    assert_eq!(
        app.dock_ui.dock.location(PanelId::BlockPalette),
        Some((DockSide::Left, 2))
    );
}

#[test]
fn edge_menu_lists_and_toggles_registered_plugin_panels() {
    use crate::app::config::DockSide;
    use crate::app::dock::view::MenuPanel;
    use crate::ui::dock::{DockMsg, PanelId};
    use crate::ui::window::plugin_panel::PluginPanelState;
    use ocs_plugin_api::dialog::PanelDef;

    let mut app = dock_app();
    // Register exactly like the plugin-host does: numeric dock id, id and
    // owned state; `visible` starts false until the menu (or a command)
    // shows the pallet.
    let panel = PanelDef::new("epl_panel", "Panel Example").with_command("EPL_OPEN");
    let id = panel.id.clone();
    let num = app.plugins.plugin_panel_ids.len() as u32 + 1;
    app.plugins.plugin_panel_ids.insert(id.clone(), num);
    app.plugins.plugin_panel_by_num.insert(num, id.clone());
    app.plugin_panels
        .insert(id, PluginPanelState::from_def(panel));

    // A real drawing tab: the Start page hides every pallet regardless of
    // state, which would make the checked column meaningless here.
    let tab_index = app.active_tab;
    app.tabs[tab_index].is_start = false;

    // Built-ins first in their historical order (edit-session-gated entries
    // are filtered out), then the plugin panel last by title.
    let entries = app.pallet_menu_entries(DockSide::Right, &app.tabs[app.active_tab]);
    assert_eq!(entries.len(), crate::ui::dock::PanelId::ALL.len() - 2 + 1);
    assert!(matches!(entries[0].0, MenuPanel::Builtin(_)));
    assert!(
        entries[..entries.len() - 1]
            .iter()
            .all(|(e, _)| matches!(e, MenuPanel::Builtin(_))),
        "plugin panels sort after every built-in"
    );
    let (last, checked) = entries.last().unwrap();
    assert!(matches!(last, MenuPanel::Plugin(..)));
    assert_eq!(last.title(), "Panel Example");
    assert!(!checked, "not docked yet, so the row is unchecked");

    // It has the icon all plugin panels share until its plugin gives it one;
    // art the host cannot draw leaves it at that.
    let shared = PanelId::Plugin(num).icon();
    assert_eq!(last.icon(), shared);
    let mut with_icon = |art: &'static [u8]| {
        let panel = PanelDef::new("epl_panel", "Panel Example")
            .with_icon(ocs_plugin_api::ribbon::IconKind::Svg(art));
        app.plugin_panels.insert("epl_panel".into(), PluginPanelState::from_def(panel));
        let entries = app.pallet_menu_entries(DockSide::Right, &app.tabs[app.active_tab]);
        let row = entries.last().unwrap().0.icon();
        assert_eq!(app.panel_icon(PanelId::Plugin(num)), row, "strip and menu agree");
        row
    };
    let art: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"/>"#;
    assert_eq!(with_icon(art), art);
    assert_eq!(with_icon(b"not a picture"), shared);

    // Checking the row docks the plugin panel on this edge and shows it —
    // the generic PaletteId::Plugin plumbing, no pallet-menu special case.
    let _ = app.on_dock(DockMsg::EdgeMenuToggle(
        DockSide::Right,
        PanelId::Plugin(num),
    ));
    assert!(app.plugin_panels["epl_panel"].visible);
    assert!(matches!(
        app.dock_ui.dock.location(PanelId::Plugin(num)),
        Some((DockSide::Right, _))
    ));
    let entries = app.pallet_menu_entries(DockSide::Right, &app.tabs[app.active_tab]);
    assert!(entries.last().unwrap().1, "the row is checked while shown");

    // Unchecking hides it but keeps its docked place for the next show.
    let _ = app.on_dock(DockMsg::EdgeMenuToggle(
        DockSide::Right,
        PanelId::Plugin(num),
    ));
    assert!(!app.plugin_panels["epl_panel"].visible);
    assert!(app.dock_ui.dock.location(PanelId::Plugin(num)).is_some());
}

/// The owner of a plugin panel is told once when its panel comes on screen and
/// once when it leaves it: closed here, or with no drawing in front.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_plugin_hears_when_its_panel_comes_on_screen_and_leaves_it() {
    use crate::app::config::DockSide;
    use crate::plugin::v4_support::take_test_dispatch_log;
    use crate::ui::dock::{DockMsg, PanelId};
    use crate::ui::window::plugin_panel::PluginPanelState;

    let mut app = dock_app();
    let mut panel = PluginPanelState::from_def(ocs_plugin_api::dialog::PanelDef::new("map", "Map"));
    panel.owner_plugin_id = Some("map_plugin".into());
    let num = app.plugins.plugin_panel_ids.len() as u32 + 1;
    app.plugins.plugin_panel_ids.insert("map".into(), num);
    app.plugins.plugin_panel_by_num.insert(num, "map".into());
    app.plugin_panels.insert("map".into(), panel);
    let tab = app.active_tab;
    app.tabs[tab].is_start = false;
    let told = |app: &mut OpenCADStudio| -> Vec<String> {
        app.notify_plugins_document_changed();
        take_test_dispatch_log().into_iter().filter(|entry| entry.starts_with("PanelAction(map.")).collect()
    };
    assert!(told(&mut app).is_empty(), "a panel that was never opened is not hidden either");

    let toggle = DockMsg::EdgeMenuToggle(DockSide::Right, PanelId::Plugin(num));
    let _ = app.on_dock(toggle.clone());
    assert_eq!(told(&mut app), ["PanelAction(map., shown)"]);
    assert!(told(&mut app).is_empty(), "staying on screen is no change");
    let _ = app.on_dock(toggle.clone());
    assert_eq!(told(&mut app), ["PanelAction(map., hidden)"]);

    let _ = app.on_dock(toggle);
    assert_eq!(told(&mut app), ["PanelAction(map., shown)"]);

    // A change of language starts the plugins again: the new runner is told
    // what the one before it was.
    app.plugins.plugin_restart_pending = true;
    app.restart_plugins_when_idle();
    app.notify_plugins_document_changed();
    let log = take_test_dispatch_log();
    for wanted in ["PanelAction(map., shown)".to_string(), format!("TabActivated({})", app.tabs[tab].id)] {
        assert_eq!(log.iter().filter(|entry| **entry == wanted).count(), 1, "{wanted}: {log:?}");
    }

    app.tabs[tab].is_start = true;
    assert_eq!(told(&mut app), ["PanelAction(map., hidden)"]);
}

#[test]
fn dock_divider_resizes_only_its_group() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockGroup, DockMsg, PanelId};
    let mut app = dock_app();
    app.dock_ui.dock.left = vec![
        DockGroup::stack(vec![PanelId::Properties, PanelId::BlockPalette]),
        DockGroup::single(PanelId::Count),
    ];
    app.dock_ui.dock.right.clear();
    let _ = app.on_dock(DockMsg::ResizeGrab(PanelId::Properties));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(300.0, 100.0)));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(330.0, 100.0)));
    let _ = app.on_dock(DockMsg::DragRelease);
    // The group was 360 wide (its widest pallet); it is now 390, while
    // the other group and the pallets' own widths are untouched.
    assert_eq!(app.dock_group_width(DockSide::Left, 0), 390.0);
    assert_eq!(app.dock_group_width(DockSide::Left, 1), 280.0);
    assert_eq!(app.dock_ui.dock.settings(PanelId::Properties).width, 250.0);
}

#[test]
fn layers_command_opens_a_floating_pallet_and_toggles_it_closed() {
    use crate::ui::dock::PanelId;
    let mut app = dock_app();
    let _ = app.update(Message::Panels(PanelsMsg::ToggleLayers));
    assert!(app.panels_shown.show_layers);
    assert!(app.active_modal.is_none(), "no modal backdrop");
    let f = app
        .dock_ui
        .dock
        .float_rect(PanelId::Layers)
        .expect("floats on first use");
    assert!(f.x > 0.0 && f.y >= 0.0);
    let _ = app.update(Message::Panels(PanelsMsg::ToggleLayers));
    assert!(!app.panels_shown.show_layers);
    // Its place is kept for next time.
    assert!(app.dock_ui.dock.float_rect(PanelId::Layers).is_some());
}

fn submit_layers(app: &mut OpenCADStudio) -> iced::Task<Message> {
    let _ = app.update(Message::CommandInput("LAYERS".into()));
    app.update(Message::CommandLine(CommandLineMsg::Submit))
}

#[test]
fn layers_reopens_only_the_manager_in_clean_screen() {
    use crate::ui::dock::PanelId;
    with_stack(|| {
        let toggle = || Message::Panels(PanelsMsg::ToggleCleanScreen);
        for initially_open in [false, true] {
            let mut app = dock_app();
            if initially_open {
                let _ = submit_layers(&mut app);
            }
            let _ = app.update(toggle());
            assert!(!app.dock_panel_visible(PanelId::Layers));

            let _ = submit_layers(&mut app);
            assert!(app.clean_screen_saved.clean_screen);
            assert!(!app.dock_panel_visible(PanelId::Properties));
            assert!(try_find_in_view(&app, "Current layer:").is_some());

            let _ = app.update(toggle());
            assert!(app.dock_panel_visible(PanelId::Layers));
            let _ = app.update(toggle());
            assert!(!app.dock_panel_visible(PanelId::Layers));
        }
    });
}

/// A headless renderer for driving the real view.
fn headless_renderer() -> iced::Renderer {
    iced_test::futures::futures::executor::block_on(
        <iced::Renderer as iced_test::core::renderer::Headless>::new(
            iced_test::core::renderer::Settings::default(),
            std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
        ),
    )
    .expect("headless renderer")
}

/// Size the real view is laid out at.
const VIEW_SIZE: iced::Size = iced::Size::new(1600.0, 900.0);

/// Centre of the first text `label` in the real view.
fn find_in_view(app: &OpenCADStudio, label: &str) -> iced::Point {
    try_find_in_view(app, label).unwrap_or_else(|| panic!("{label} not found"))
}

/// More drawings than the tab bar holds: the bar scrolls to the one in front.
#[test]
fn the_tab_bar_scrolls_to_the_drawing_in_front() {
    use iced_test::core::widget::{operation::Outcome, Operation};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;
    let mut app = dock_app();
    for n in app.tabs.len()..40 {
        app.tabs.push(crate::app::tab_document::DocumentTab::new_drawing(n));
    }
    let mut renderer = headless_renderer();
    for front in [39, 20] {
        app.active_tab = front;
        let mut ui = UserInterface::build(app.view_main(), VIEW_SIZE, Cache::default(), &mut renderer);
        let label = app.tabs[front].tab_display_name();
        let mut shown = |scroll: bool| {
            let mut next: Option<Box<dyn Operation<()>>> =
                scroll.then(|| Box::new(crate::app::view::show_doc_tab(app.tabs[front].id)) as _);
            while let Some(mut operation) = next.take() {
                ui.operate(&renderer, operation.as_mut());
                if let Outcome::Chain(more) = operation.finish() {
                    next = Some(more);
                }
            }
            let mut find = Selector::find(crate::app::view::doc_tab_id(app.tabs[front].id));
            ui.operate(&renderer, &mut iced_test::core::widget::operation::black_box(&mut find));
            let Outcome::Some(Some(target)) = Operation::finish(&find) else { panic!("no tab {label}") };
            target.visible_bounds().is_some_and(|seen| seen.width >= target.bounds().width - 0.5)
        };
        assert!(!shown(false), "{label} is past the end of the bar");
        assert!(shown(true), "{label} came into view");
        // Its place on the screen, where its list opens and a tab is dropped.
        ui.draw(
            &mut renderer,
            &iced::Theme::Dark,
            &iced_test::core::renderer::Style { text_color: iced::Color::WHITE },
            iced_test::core::mouse::Cursor::Unavailable,
        );
        let tab = crate::ui::wrap_bar::doc_tab_on_screen(front).unwrap();
        assert!(tab.x >= 0.0 && tab.x + tab.width <= VIEW_SIZE.width, "{tab:?}");
        let slot = app.tab_bar_drop_slot_at(iced::Point::new(tab.x + 2.0, tab.center_y()));
        assert_eq!(slot, Some(Some(front)));
    }
}

/// Many layouts with their tabs in one row: Model stays on show, the current
/// layout scrolls into view, and stays there once Model is current (#6245).
#[test]
fn layout_tabs_in_one_row_show_model_and_the_last_layout() {
    use crate::ui::statusbar::{show_layout_tab, LAYOUT_TAB_KEY};
    use iced_test::core::{shell, window};
    use iced_test::core::widget::{operation::Outcome, Operation};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;
    let mut app = dock_app();
    let _ = app.update(Message::Tab(TabMsg::New));
    for _ in 0..40 {
        let _ = app.update(Message::Layout(LayoutMsg::Create));
    }
    let names = app.tabs[app.active_tab].scene.layout_names();
    let last = names.last().unwrap().clone();
    app.panels_shown.show_layout_tabs = true;
    let _ = app.update(Message::Layout(LayoutMsg::Switch(last.clone())));
    app.note_last_layout();
    let mut renderer = headless_renderer();
    let mut laid_out = |app: &OpenCADStudio| {
        let mut ui =
            UserInterface::build(app.view_main(), VIEW_SIZE, Cache::default(), &mut renderer);
        let mut place = |name: &str, scroll: bool| {
            let key = format!("{LAYOUT_TAB_KEY}:{name}");
            let mut next: Option<Box<dyn Operation<()>>> =
                scroll.then(|| Box::new(show_layout_tab(key.clone())) as _);
            while let Some(mut operation) = next.take() {
                ui.operate(&renderer, operation.as_mut());
                if let Outcome::Chain(more) = operation.finish() {
                    next = Some(more);
                }
            }
            let mut find = Selector::find(iced::advanced::widget::Id::from(key));
            ui.operate(&renderer, &mut iced_test::core::widget::operation::black_box(&mut find));
            match Operation::finish(&find) {
                Outcome::Some(found) => found.and_then(|target| {
                    let seen = target.visible_bounds()?;
                    (seen.width >= target.bounds().width - 0.5).then_some(seen)
                }),
                _ => None,
            }
        };
        let shown = (place(&last, false), place(&last, true));
        ui.draw(
            &mut renderer,
            &iced::Theme::Dark,
            &iced_test::core::renderer::Style { text_color: iced::Color::WHITE },
            iced_test::core::mouse::Cursor::Unavailable,
        );
        let tab = |name: &str| {
            crate::ui::wrap_bar::fresh_bounds(&format!("{LAYOUT_TAB_KEY}:{name}")).unwrap()
        };
        // The wheel over the row, just scrolled: each turn counts.
        let model = tab("Model");
        let at = iced::Point::new(model.x + model.width + 60.0, model.center_y());
        let turn = iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
            delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 },
        });
        let mut messages = Vec::new();
        let _ = ui.update(
            &window::Headless,
            &shell::Waker::noop(),
            &[turn.clone(), turn],
            iced::mouse::Cursor::Available(at),
            &mut renderer,
            &mut messages,
        );
        let turns = messages
            .iter()
            .filter(|m| matches!(m, Message::Chrome(ChromeMsg::ScrollLayoutTabs(dx)) if *dx < 0.0))
            .count();
        (shown, model, tab(&names[1]), tab(&last), turns)
    };
    // As it comes the tabs wrap onto more rows.
    let (_, _, first, end, _) = laid_out(&app);
    assert!(end.y > first.y + 10.0, "{first:?} {end:?}");
    // The bar's menus open above all of its rows, and end there (#6246).
    let room = app.status_bar.menu_room(700.0);
    assert!(room <= 700.0 - (end.y - first.y), "{room}");

    app.panels_shown.layout_tabs_one_row = true;
    for current in [last.as_str(), "Model"] {
        let _ = app.update(Message::Layout(LayoutMsg::Switch(current.into())));
        app.note_last_layout();
        assert_eq!(app.tabs[app.active_tab].last_layout.as_ref(), Some(&last));
        let ((before, after), model, _, end, turns) = laid_out(&app);
        assert_eq!(turns, 2);
        assert!(before.is_none(), "{last} is past the end of the row");
        let seen = after.expect("the last layout scrolled into view");
        assert!(
            (model.y - end.y).abs() < 0.5,
            "one row: {model:?} {end:?}"
        );
        assert!(seen.x >= model.x + model.width, "{seen:?} beside {model:?}");
        assert!(seen.x + seen.width <= VIEW_SIZE.width);
        assert!(app.status_bar.menu_room(700.0) > room);
    }
}

/// Centre of the first text `label` in the real view, if it is there.
fn try_find_in_view(app: &OpenCADStudio, label: &str) -> Option<iced::Point> {
    use iced_test::core::widget;
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;
    let mut renderer = headless_renderer();
    let mut ui = UserInterface::build(app.view_main(), VIEW_SIZE, Cache::default(), &mut renderer);
    let mut find = Selector::find(label);
    ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
    match widget::Operation::finish(&find) {
        widget::operation::Outcome::Some(Some(target)) => {
            target.visible_bounds().map(|b| b.center())
        }
        _ => None,
    }
}

/// Centre of the drawing tab named `name`: the lowest text `name` in the real
/// view, the title bar showing the same name above it.
fn find_tab_in_view(app: &OpenCADStudio, name: &str) -> iced::Point {
    use iced_test::core::widget;
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;
    let mut renderer = headless_renderer();
    let mut ui = UserInterface::build(app.view_main(), VIEW_SIZE, Cache::default(), &mut renderer);
    let mut find = Selector::find_all(name);
    ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
    let widget::operation::Outcome::Some(targets) = widget::Operation::finish(&find) else {
        panic!("{name} not found")
    };
    targets
        .iter()
        .filter_map(|t| t.visible_bounds().map(|b| b.center()))
        .max_by(|a, b| a.y.total_cmp(&b.y))
        .unwrap_or_else(|| panic!("{name} not found"))
}

/// Drive the real view through iced's `UserInterface` with the pointer at
/// `at`: feed `events` one at a time, and between events hand the
/// published messages to the app and rebuild the view while keeping the
/// widget-tree cache, as the runtime does.
fn drive_view(app: &mut OpenCADStudio, at: iced::Point, events: &[iced::Event]) {
    use iced_test::core::{mouse, shell, window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let mut renderer = headless_renderer();
    let mut cache = Cache::default();
    let cursor = mouse::Cursor::Available(at);
    for event in events {
        let mut messages = Vec::new();
        {
            let mut ui = UserInterface::build(app.view_main(), VIEW_SIZE, cache, &mut renderer);
            let _ = ui.update(
                &window::Headless,
                &shell::Waker::noop(),
                std::slice::from_ref(event),
                cursor,
                &mut renderer,
                &mut messages,
            );
            cache = ui.into_cache();
        }
        for message in messages {
            let _ = app.update(message);
        }
    }
}

/// The hover messages an open dropdown inside a hover zone (`zone`) or a
/// `mouse_area` publishes as the pointer goes from the field onto the
/// dropdown's list, then out of the area, each tagged with where the pointer
/// was.
fn hover_messages_over_an_open_dropdown(zone: bool) -> Vec<(&'static str, &'static str)> {
    use crate::ui::dock::DockMsg;
    use iced::widget::{button, column, container, mouse_area, text};
    use iced_test::core::{mouse, shell, window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    let view = || -> iced::Element<'static, Message> {
        let field = button(text("ByLayer")).width(120).height(20);
        // A pointer-wanting list, like a linetype combo's, under the field.
        let list = button(column![text("Continuous"), text("Dashed")])
            .on_press(Message::Dock(DockMsg::HoverEnd(
                crate::ui::dock::PanelId::Layers,
            )))
            .width(120)
            .height(100);
        let dd = iced_aw::DropDown::new(field, list, true)
            .alignment(iced_aw::drop_down::Alignment::Bottom);
        let area = container(dd).width(300).height(400);
        let (enter, exit) = (
            Message::Dock(DockMsg::HoverStay),
            Message::Dock(DockMsg::HoverExit),
        );
        if zone {
            crate::ui::hover_zone::hover_zone(area, enter, exit)
        } else {
            mouse_area(area).on_enter(enter).on_exit(exit).into()
        }
    };
    let mut renderer = headless_renderer();
    let mut cache = Cache::default();
    let mut seen = Vec::new();
    // On the field, on the open list (both inside the area), then outside.
    for (place, x, y) in [
        ("field", 60.0, 10.0),
        ("list", 60.0, 70.0),
        ("list", 60.0, 90.0),
        ("outside", 500.0, 70.0),
    ] {
        let at = iced::Point::new(x, y);
        let mut messages = Vec::new();
        let mut ui = UserInterface::build(view(), VIEW_SIZE, cache, &mut renderer);
        let _ = ui.update(
            &window::Headless,
            &shell::Waker::noop(),
            &[iced::Event::Mouse(mouse::Event::CursorMoved {
                position: at,
            })],
            mouse::Cursor::Available(at),
            &mut renderer,
            &mut messages,
        );
        cache = ui.into_cache();
        seen.extend(messages.into_iter().filter_map(|m| match m {
            Message::Dock(DockMsg::HoverStay) => Some(("enter", place)),
            Message::Dock(DockMsg::HoverExit) => Some(("exit", place)),
            _ => None,
        }));
    }
    seen
}

#[test]
fn an_open_dropdown_in_a_hover_zone_does_not_read_as_leaving() {
    with_stack(|| {
        // The bug: a mouse area reads the pointer on the list as gone.
        assert_eq!(
            hover_messages_over_an_open_dropdown(false),
            [("enter", "field"), ("exit", "list")]
        );
        assert_eq!(
            hover_messages_over_an_open_dropdown(true),
            [("enter", "field"), ("exit", "outside")]
        );
    });
}

/// Bounds of the field (text `ByLayer`) and of its open list (text `Opaque`)
/// for a `drop_down_below` in a scrollable that, like a pallet, sits away
/// from the window's top-left corner.
fn drop_down_below_in_an_offset_scrollable() -> (iced::Rectangle, iced::Rectangle) {
    use iced::widget::{button, column, container, row, scrollable, text, Space};
    use iced_test::core::widget;
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;
    let view = || -> iced::Element<'static, Message> {
        let field = container(text("ByLayer")).width(200).height(20);
        let list = column![
            button(text("Opaque")).width(iced::Fill),
            button(text("50")).width(iced::Fill),
        ];
        let dd = crate::ui::color_select::drop_down_below(
            field.into(),
            list.into(),
            None,
            iced::Length::Shrink,
            Message::Prop(PropMsg::EditChoiceToggle("transparency")),
        );
        let pallet = scrollable(column![Space::new().height(300), dd]).height(500);
        row![
            Space::new().width(1000),
            container(pallet).width(300).height(iced::Fill)
        ]
        .into()
    };
    let mut renderer = headless_renderer();
    let mut ui = UserInterface::build(view(), VIEW_SIZE, Cache::default(), &mut renderer);
    let mut find = |label: &str| {
        let mut find = Selector::find(label);
        ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
        match widget::Operation::finish(&find) {
            widget::operation::Outcome::Some(Some(target)) => target.bounds(),
            _ => panic!("{label} not found"),
        }
    };
    (find("ByLayer"), find("Opaque"))
}

#[test]
fn a_drop_down_in_a_pallet_opens_right_below_its_field() {
    with_stack(|| {
        let (field, item) = drop_down_below_in_an_offset_scrollable();
        assert!(
            item.y >= field.y + field.height && item.y < field.y + field.height + 20.0,
            "list starts below the field: field {field:?}, first item {item:?}"
        );
        assert!(
            item.x >= field.x - 1.0 && item.x < field.x + field.width,
            "list lines up with the field: field {field:?}, first item {item:?}"
        );
    });
}

#[test]
fn docked_title_bar_double_click_floats_the_pallet_in_the_real_view() {
    // Building the real view is deeper than a default test thread's stack.
    with_stack(|| {
        use crate::ui::dock::PanelId;
        let mut app = dock_app();
        let press =
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left));
        let release = iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
            iced::mouse::Button::Left,
        ));
        // The block palette's title text sits in its docked title bar.
        let title = find_in_view(&app, "BLOCKS");
        drive_view(
            &mut app,
            title,
            &[press.clone(), release.clone(), press, release],
        );
        assert!(
            app.dock_ui.dock.float_rect(PanelId::BlockPalette).is_some(),
            "a double-click on a docked title bar floats the pallet"
        );
    });
}

#[test]
fn dragging_a_floating_pallet_moves_the_real_window_in_the_real_view() {
    // Building the real view is deeper than a default test thread's stack.
    with_stack(|| {
        use crate::app::config::DockSide;
        use crate::ui::dock::{DockMsg, DropTarget, FloatPanel, PanelId};
        let mut app = dock_app();
        app.dock_ui.dock.float(FloatPanel::new(
            PanelId::BlockPalette,
            500.0,
            200.0,
            260.0,
            400.0,
        ));
        let saved = app.dock_ui.dock.float_rect(PanelId::BlockPalette).unwrap();
        // Some text inside the pallet marks where its window is drawn.
        let label = "Current Drawing";
        let before = find_in_view(&app, label);
        let _ = app.on_dock(DockMsg::DockGrab(PanelId::BlockPalette));
        let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(510.0, 210.0)));
        let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(610.0, 260.0)));
        assert!(matches!(
            drag_target(&app),
            Some(DropTarget::Float { x, y, .. }) if x == 600.0 && y == 250.0
        ));
        // The window itself follows the pointer; no ghost with its title.
        let during = find_in_view(&app, label);
        assert_eq!(
            (during.x - before.x, during.y - before.y),
            (100.0, 50.0),
            "the real window moves with the pointer"
        );
        assert!(
            try_find_in_view(&app, "Block Palette").is_none(),
            "no drop ghost for a pallet that already floats"
        );
        // The layout only changes on release.
        assert_eq!(
            app.dock_ui.dock.float_rect(PanelId::BlockPalette),
            Some(saved)
        );
        // Over a dock zone the window hides and the column preview shows.
        let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(20.0, 300.0)));
        assert!(matches!(
            drag_target(&app),
            Some(
                DropTarget::Join {
                    side: DockSide::Left,
                    ..
                } | DropTarget::Edge {
                    side: DockSide::Left,
                    ..
                }
            )
        ));
        assert!(try_find_in_view(&app, label).is_none());
        assert!(
            try_find_in_view(&app, "Block Palette").is_some(),
            "column ghost"
        );
        // Back in the open it shows again, and lands where it was drawn.
        let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(610.0, 260.0)));
        let during = find_in_view(&app, label);
        let _ = app.on_dock(DockMsg::DragRelease);
        assert_eq!(find_in_view(&app, label), during);
        let f = app.dock_ui.dock.float_rect(PanelId::BlockPalette).unwrap();
        assert_eq!((f.x, f.y), (600.0, 250.0));
    });
}

#[test]
fn hovering_a_strip_icon_reveals_an_auto_hiding_edge_in_the_real_view() {
    // Building the real view is deeper than a default test thread's stack.
    with_stack(|| {
        use crate::app::config::DockSide;
        use crate::ui::dock::{DockMsg, PanelId, STRIP_CELL_H, STRIP_PAD};
        let mut app = dock_app();
        // Mirror the layout onto the left so the block palette's title marks
        // where the workspace starts, then auto-hide the right edge.
        let title = find_in_view(&app, "BLOCKS");
        let _ = app.on_dock(DockMsg::AutoCollapseToggle(PanelId::BlockPalette));
        assert!(!app.dock_edge_expanded(DockSide::Right));
        // The title bar text sits ~13 px below the workspace top; the strip's
        // first icon is centred STRIP_PAD + half a cell below it.
        let workspace_top = title.y - 13.0;
        let icon = iced::Point::new(
            VIEW_SIZE.width - crate::ui::dock::DOCK_STRIP_W / 2.0,
            workspace_top + STRIP_PAD + STRIP_CELL_H / 2.0,
        );
        drive_view(
            &mut app,
            icon,
            &[iced::Event::Mouse(iced::mouse::Event::CursorMoved {
                position: icon,
            })],
        );
        let _ = app.on_dock(DockMsg::HoverSettled(app.dock_ui.dock_hover_gen));
        assert!(
            app.dock_edge_expanded(DockSide::Right),
            "hovering the icon reveals the auto-hiding edge"
        );
    });
}

#[test]
fn layers_ribbon_button_opens_the_pallet_without_staying_highlighted() {
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    // The ribbon's LAYERS button runs the LAYERS command.
    let click = || {
        Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: "LAYERS".to_string(),
            event: crate::modules::ModuleEvent::Command("LAYERS".to_string()),
        })
    };
    let _ = app.update(click());
    assert!(app.panels_shown.show_layers);
    assert_eq!(app.ribbon.active_tool(), None);
    // When only its title bar shows, the first click brings the tools back.
    let _ = app.on_dock(DockMsg::AutoCollapseToggle(PanelId::Layers));
    assert!(!app.dock_panel_on_screen(PanelId::Layers));
    let _ = app.update(click());
    assert!(app.dock_panel_visible(PanelId::Layers));
    assert!(app.dock_panel_on_screen(PanelId::Layers));
    // Pressing it again closes it, like the other palettes' buttons.
    let _ = app.update(click());
    assert!(!app.panels_shown.show_layers);
}

#[test]
fn dock_double_clicks_float_and_dock_panels() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    let _ = app.on_dock(DockMsg::FloatOut(PanelId::Properties));
    assert!(app.dock_ui.dock.left.is_empty());
    let f = app
        .dock_ui
        .dock
        .float_rect(PanelId::Properties)
        .expect("floating");
    assert!(f.x > 0.0, "floats clear of the left edge");
    let _ = app.on_dock(DockMsg::DockTo(PanelId::Properties, DockSide::Right));
    assert!(app.dock_ui.dock.floating.is_empty());
    assert_eq!(
        app.dock_ui.dock.location(PanelId::Properties),
        Some((DockSide::Right, 1))
    );
}

#[test]
fn blockpalette_width_reset() {
    use crate::app::config::DockSide;
    let mut app = dock_app();
    let id = crate::ui::dock::PanelId::BlockPalette;
    app.dock_ui.dock.set_group_width(DockSide::Right, 0, 500.0);
    let _ = app.on_dock(crate::ui::dock::DockMsg::WidthReset(id));
    assert_eq!(app.dock_ui.dock.group_width(DockSide::Right, 0), 360.0);
}

#[test]
fn floating_menu_docks_and_allow_docking_keeps_a_drag_floating() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, DropTarget, PanelId};
    let mut app = dock_app();
    let _ = app.on_dock(DockMsg::FloatOut(PanelId::BlockPalette));
    // With Allow docking off, a drag onto the left edge's strip stays
    // floating.
    let _ = app.on_dock(DockMsg::FloatMenu(Some(PanelId::BlockPalette)));
    let _ = app.on_dock(DockMsg::FloatDockingToggle(PanelId::BlockPalette));
    assert_eq!(app.dock_ui.dock_float_menu, None);
    assert!(!app.dock_ui.dock.docking(PanelId::BlockPalette));
    let _ = app.on_dock(DockMsg::DockGrab(PanelId::BlockPalette));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(500.0, 300.0)));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(10.0, 60.0)));
    assert!(matches!(drag_target(&app), Some(DropTarget::Float { .. })));
    let _ = app.on_dock(DockMsg::DragRelease);
    assert!(
        app.dock_ui.dock.float_rect(PanelId::BlockPalette).is_some(),
        "still floating"
    );
    assert!(
        !app.dock_ui.dock.docking(PanelId::BlockPalette),
        "moving it keeps the choice"
    );
    // The menu's Dock left still docks it.
    let _ = app.on_dock(DockMsg::FloatMenu(Some(PanelId::BlockPalette)));
    let _ = app.on_dock(DockMsg::DockTo(PanelId::BlockPalette, DockSide::Left));
    assert_eq!(app.dock_ui.dock_float_menu, None);
    assert_eq!(
        app.dock_ui
            .dock
            .location(PanelId::BlockPalette)
            .map(|(s, _)| s),
        Some(DockSide::Left)
    );
}

#[test]
fn visibility_ribbon_real_controls_disable_enable_and_open_manager() {
    with_stack(|| {
        use crate::ui::window::block_visibility::Action as A;
        let mut app = authoring_app();
        app.ribbon.set_block_editing(true);
        app.ribbon
            .set_collapse_mode(crate::ui::ribbon::CollapseMode::Compact);
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let point = authoring_control(&app, "BVSTATE_MANAGER");
        authoring_click(&mut app, point);
        assert!(app.block_dialogs.block_visibility.is_none());
        assert_eq!(app.tabs[i].scene.session.document, before);
        authoring_capture(&app, "visibility-ribbon-disabled");
        let _ = app.run_command_line("BPARAMETER VISIBILITY 0.5,0.5");
        let target = app.block_visibility_context().unwrap().target;
        let point = authoring_control(&app, "BVSTATE_MANAGER");
        authoring_click(&mut app, point);
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::BlockVisibility)
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::Visibility(A::Name(
            "Alternate".into(),
        ))));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::Visibility(A::New)));
        authoring_capture(&app, "visibility-states-dialog");
        let point = find_in_view(&app, "OK");
        authoring_click(&mut app, point);
        assert!(app.block_dialogs.block_visibility.is_none());
        assert_eq!(app.block_visibility_context().unwrap().names.len(), 2);
        let messages = {
            let mut simulator = iced_test::Simulator::with_size(
                iced::Settings::default(),
                VIEW_SIZE,
                app.view_main(),
            );
            let target = simulator
                .click(iced::widget::Id::new("BVSTATE_CURRENT"))
                .expect("current-state selector");
            let bounds = target.visible_bounds().unwrap();
            authoring_snapshot(
                &mut simulator,
                &app.theme.active_theme,
                "visibility-state-dropdown",
            );
            // Native pick-list options are painted text, not Text widgets.
            // Pick the second row using the measured selector/row height.
            let position = iced::Point::new(bounds.center_x(), bounds.y + bounds.height * 2.5);
            simulator.point_at(position);
            simulator.simulate([
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }),
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
            ]);
            simulator.into_messages().collect::<Vec<_>>()
        };
        for message in messages {
            let _ = app.update(message);
        }
        assert_eq!(
            app.block_visibility_context().unwrap().current.as_deref(),
            Some("Alternate")
        );
        let point = authoring_control(&app, "BVMODE_TOGGLE");
        authoring_click(&mut app, point);
        assert!(app.block_dialogs.block_visibility_mode);
        authoring_capture(&app, "visibility-ribbon-enabled");
        app.ribbon
            .set_collapse_mode(crate::ui::ribbon::CollapseMode::Collapsed);
        let point = find_in_view(&app, "Visibility");
        authoring_click(&mut app, point);
        let messages = {
            let mut simulator = iced_test::Simulator::with_size(
                iced::Settings::default(),
                VIEW_SIZE,
                app.view_main(),
            );
            simulator
                .click("Visibility States")
                .expect("manager in flyout");
            simulator.into_messages().collect::<Vec<_>>()
        };
        for message in messages {
            let _ = app.update(message);
        }
        assert_eq!(
            app.block_dialogs.block_visibility.as_ref().unwrap().target,
            target
        );
    });
}

#[test]
fn labelled_strip_tabs_are_as_long_as_their_names() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId, STRIP_CELL_H};
    let mut app = dock_app();
    app.panels_shown.show_browser = false;
    let _ = app.on_dock(DockMsg::EdgeMenuToggle(DockSide::Left, PanelId::Browser));
    let (icons, _) = app.dock_strip_layout(DockSide::Left);
    assert!(icons
        .iter()
        .flat_map(|g| &g.cells)
        .all(|&h| h == STRIP_CELL_H));
    let _ = app.on_dock(DockMsg::StripNames(
        crate::ui::dock::StripNames::IconsAndNames,
    ));
    let (labelled, plus_top) = app.dock_strip_layout(DockSide::Left);
    // A tab holds its icon and name, stacked like a tab bar: a short strip,
    // not one that stretches down the whole edge.
    let tabs: Vec<f32> = labelled.iter().flat_map(|g| g.cells.clone()).collect();
    assert!(
        tabs.iter().all(|&h| h > STRIP_CELL_H && h < 200.0),
        "{tabs:?}"
    );
    assert!(plus_top < app.dock_workspace_size().1 / 2.0, "{plus_top}");
    let _ = app.on_dock(DockMsg::StripNames(crate::ui::dock::StripNames::Icons));
    assert_eq!(app.dock_strip_layout(DockSide::Left).0, icons);
}

/// #2610: a filter tree node's right-click menu, driven through the real
/// view as the runtime does: the item clicked does its job.
#[test]
fn layer_tree_node_menu_items_act() {
    use crate::ui::dock::{FloatPanel, PanelId};
    use iced_test::core::{mouse, shell, widget, window};
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;
    let mut app = dock_app();
    let i = app.active_tab;
    let _ = app.run_command_line("-LAYER N ZULU ");
    let _ = app.run_command_line("LAYERGROUP NEW GRP ZULU");
    app.panels_shown.show_layers = true;
    app.dock_ui
        .dock
        .float(FloatPanel::new(PanelId::Layers, 50.0, 50.0, 1300.0, 700.0));
    app.refresh_layer_counts();
    let mut renderer = headless_renderer();
    let mut cache = Cache::default();
    let mut step =
        |app: &mut OpenCADStudio, at: iced::Point, events: &[iced::Event], find: Option<&str>| {
            let cursor = mouse::Cursor::Available(at);
            let mut found = None;
            for event in events {
                let mut messages = Vec::new();
                {
                    let mut ui = UserInterface::build(
                        app.view_main(),
                        VIEW_SIZE,
                        std::mem::take(&mut cache),
                        &mut renderer,
                    );
                    let _ = ui.update(
                        &window::Headless,
                        &shell::Waker::noop(),
                        std::slice::from_ref(event),
                        cursor,
                        &mut renderer,
                        &mut messages,
                    );
                    cache = ui.into_cache();
                }
                for message in messages {
                    let _ = app.update(message);
                }
            }
            if let Some(label) = find {
                let mut ui = UserInterface::build(
                    app.view_main(),
                    VIEW_SIZE,
                    std::mem::take(&mut cache),
                    &mut renderer,
                );
                let mut sel = Selector::find(label);
                ui.operate(&renderer, &mut widget::operation::black_box(&mut sel));
                if let widget::operation::Outcome::Some(Some(t)) = widget::Operation::finish(&sel) {
                    found = t.visible_bounds().map(|b| b.center());
                }
                cache = ui.into_cache();
            }
            found
        };
    let node = find_in_view(&app, "GRP");
    // The pointer comes onto the pallet first, as a real one does.
    step(
        &mut app,
        node,
        &[iced::Event::Mouse(mouse::Event::CursorMoved {
            position: node,
        })],
        None,
    );
    // Over the pallet it may move (hover), so look again.
    let node = find_in_view(&app, "GRP");
    let right = [
        iced::Event::Mouse(mouse::Event::CursorMoved { position: node }),
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Right)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Right)),
    ];
    // The menu opens at the pointer; "Freeze all" is its fourth line
    // after "Delete group", "Turn All Layers On", "Turn all off".
    let item = step(&mut app, node, &right, Some("Freeze all")).unwrap_or(iced::Point::new(
        node.x + 60.0,
        node.y + 4.0 + 3.0 * 23.3 + 11.0,
    ));
    let left = [
        iced::Event::Mouse(mouse::Event::CursorMoved { position: item }),
        iced::Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
    ];
    step(&mut app, item, &left, None);
    let zulu = app.tabs[i]
        .scene
        .session
        .document
        .layers
        .iter()
        .find(|l| l.name == "ZULU")
        .unwrap()
        .is_frozen();
    assert!(zulu, "Freeze all froze the group's layer");
}

#[test]
fn toolpalettes_commands_transparency_and_distinct_from_authoring_palettes() {
    let mut app = authoring_app();
    let i = app.active_tab;
    let before_doc = app.tabs[i].scene.session.document.clone();
    let before_history = app.tabs[i].history.undo_stack.len();

    // Start an active command (e.g. LINE)
    let _ = app.dispatch_command("LINE");
    assert_eq!(
        app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE")
    );

    // Verify commands are transparent and do not cancel running command
    assert!(crate::app::commands::is_transparent("TOOLPALETTES"));
    assert!(crate::app::commands::is_transparent("TOOLPALETTESCLOSE"));
    assert!(crate::app::commands::is_transparent("TP"));

    // Dispatch TOOLPALETTES, TOOLPALETTESCLOSE and alias TP
    let _ = app.dispatch_command("TOOLPALETTES");
    assert_eq!(
        app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE"),
        "TOOLPALETTES must be transparent and preserve running command"
    );
    assert!(app.dock_panel_visible(crate::ui::dock::PanelId::ToolPalettes));

    let _ = app.dispatch_command("TOOLPALETTESCLOSE");
    assert_eq!(
        app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE"),
        "TOOLPALETTESCLOSE must be transparent and preserve running command"
    );
    assert!(!app.dock_panel_visible(crate::ui::dock::PanelId::ToolPalettes));

    let _ = app.dispatch_command("TP");
    assert_eq!(
        app.tabs[i].active_cmd.as_ref().map(|c| c.name()),
        Some("LINE"),
        "TP must be transparent and preserve running command"
    );
    assert!(app.dock_panel_visible(crate::ui::dock::PanelId::ToolPalettes));

    let _ = app.dispatch_command("TOOLPALETTESCLOSE");
    assert!(!app.dock_panel_visible(crate::ui::dock::PanelId::ToolPalettes));

    // Cancel LINE command
    let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
    assert!(app.tabs[i].active_cmd.is_none());

    // Verify general Tool Palettes commands do NOT alter Authoring Palettes dock state
    assert!(!app.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("TOOLPALETTES");
    assert!(
        !app.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes),
        "TOOLPALETTES must remain distinct from Authoring Palettes"
    );
    let _ = app.dispatch_command("TOOLPALETTESCLOSE");
    assert!(
        !app.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes),
        "TOOLPALETTESCLOSE must remain distinct from Authoring Palettes"
    );

    // Open Authoring Palettes with BAUTHORPALETTE
    let _ = app.dispatch_command("BAUTHORPALETTE");
    assert!(app.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes));

    // TOOLPALETTES / TOOLPALETTESCLOSE must not close or displace Authoring Palettes
    let _ = app.dispatch_command("TOOLPALETTES");
    assert!(app.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("TOOLPALETTESCLOSE");
    assert!(app.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes));

    // BAUTHORPALETTECLOSE closes Authoring Palettes
    let _ = app.dispatch_command("BAUTHORPALETTECLOSE");
    assert!(!app.dock_panel_visible(crate::ui::dock::PanelId::AuthoringPalettes));

    // Document, undo stack, and dirty state must be pristine
    assert_eq!(app.tabs[i].scene.session.document, before_doc);
    assert_eq!(app.tabs[i].history.undo_stack.len(), before_history);
    assert!(!app.block_edit_dirty(i));
}

#[test]
fn strip_names_reads_the_old_strip_labels_flag() {
    use crate::ui::dock::{DockState, StripNames};
    let read = |json: &str| serde_json::from_str::<DockState>(json).unwrap().strip_names;
    assert_eq!(read(r#"{"strip_labels": true}"#), StripNames::IconsAndNames);
    assert_eq!(read(r#"{"strip_labels": false}"#), StripNames::Icons);
    assert_eq!(
        read(r#"{"strip_names": "NamesOnly"}"#),
        StripNames::NamesOnly
    );
    assert_eq!(read("{}"), StripNames::Icons, "icons by default");
    // Saved under the new name only, and read back the same.
    let state = DockState {
        strip_names: StripNames::NamesOnly,
        ..DockState::default()
    };
    let json = serde_json::to_string(&state).unwrap();
    assert!(json.contains("\"strip_names\":\"NamesOnly\"") && !json.contains("strip_labels"));
    assert_eq!(read(&json), StripNames::NamesOnly);
}

#[test]
fn strip_layout_places_groups_and_dividers() {
    use crate::ui::dock::{strip_hit, strip_layout, StripHit, STRIP_CELL_H};
    use crate::ui::style::kit_metrics as km;
    let (layout, plus_top) = strip_layout(&[(0, vec![STRIP_CELL_H; 2]), (1, vec![STRIP_CELL_H])]);
    // The 2 px group padding sits inside the first and last cells.
    assert_eq!(layout[0].icons_top, km::STRIP_GROUP_PAD);
    assert_eq!(
        layout[0].bottom(),
        2.0 * km::STRIP_GROUP_PAD + 2.0 * STRIP_CELL_H
    );
    assert_eq!(layout[1].top, layout[0].bottom() + km::LINE);
    assert_eq!(
        plus_top,
        layout[1].bottom() + km::LINE + km::STRIP_GROUP_PAD
    );
    // Centre of each cell joins its group, before or after the cell's own
    // pallet depending on the half; the line between groups starts one.
    let mid = layout[0].icons_top + STRIP_CELL_H * 0.75;
    assert_eq!(
        strip_hit(mid, &layout),
        StripHit::Join { group: 0, index: 1 }
    );
    assert_eq!(
        strip_hit(layout[1].top, &layout),
        StripHit::NewGroup(Some(1))
    );
    assert_eq!(
        strip_hit(plus_top + 50.0, &layout),
        StripHit::NewGroup(None)
    );
}

#[test]
fn strip_tabs_follow_the_names_mode() {
    use crate::ui::dock::{strip_tab_h, StripNames, STRIP_CELL_H};
    use crate::ui::style::kit_metrics as km;
    assert_eq!(strip_tab_h("Properties", StripNames::Icons), STRIP_CELL_H);
    let both = strip_tab_h("Properties", StripNames::IconsAndNames);
    let names = strip_tab_h("Properties", StripNames::NamesOnly);
    assert_eq!(both - names, km::STRIP_ICON + km::STRIP_NAME_GAP);
    assert!(names > 2.0 * km::STRIP_NAME_PAD + 40.0, "{names}");
    for h in [both, names] {
        assert_eq!(h.fract(), 0.0, "whole pixels: {h}");
    }
}

/// The scroll bar of a strip whose tabs overflow stands beside the icons: the
/// strip, and the room the edge takes from the drawing, grow by it (#6147).
#[test]
fn an_overflowing_strip_makes_room_for_its_scroll_bar() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockGroup, PanelId, DOCK_STRIP_W};
    let mut app = dock_app();
    app.panels_shown.show_browser = true;
    app.panels_shown.show_layers = true;
    app.dock_ui.dock.left = vec![
        DockGroup::stack(vec![PanelId::Properties, PanelId::Browser]),
        DockGroup::single(PanelId::Layers),
    ];
    let set_height = |app: &mut OpenCADStudio, height: f32| {
        let tab = app.main_window_tab_index();
        app.tabs[tab].scene.selection.borrow_mut().view.vp_size.1 = height;
    };
    set_height(&mut app, 900.0);
    let (wide, _) = app.dock_edge_insets();
    assert_eq!(app.dock_strip_width(DockSide::Left), DOCK_STRIP_W);
    set_height(&mut app, 60.0);
    assert_eq!(app.dock_strip_width(DockSide::Left), DOCK_STRIP_W + 6.0);
    assert_eq!(app.dock_edge_insets().0, wide + 6.0);
}

/// A pallet dragged over either strip lands where the pointer is: the
/// right strip mirrors the left one, measured from its own window edge.
#[test]
fn strip_drops_hit_the_same_cells_on_both_sides() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockGroup, DockMsg, DropTarget, PanelId, DOCK_STRIP_W, STRIP_CELL_H};
    for side in [DockSide::Left, DockSide::Right] {
        let mut app = dock_app();
        app.panels_shown.show_browser = true;
        app.panels_shown.show_layers = true;
        let groups = vec![
            DockGroup::stack(vec![PanelId::Properties, PanelId::Browser]),
            DockGroup::single(PanelId::Layers),
        ];
        let (here, there) = match side {
            DockSide::Left => (&mut app.dock_ui.dock.left, &mut app.dock_ui.dock.right),
            DockSide::Right => (&mut app.dock_ui.dock.right, &mut app.dock_ui.dock.left),
        };
        *here = groups;
        *there = vec![DockGroup::single(PanelId::BlockPalette)];
        let (layout, _) = app.dock_strip_layout(side);
        let (ww, _) = app.dock_workspace_size();
        // The middle of the strip's light part, from its own window edge.
        let x = match side {
            DockSide::Left => (DOCK_STRIP_W - 1.0) / 2.0,
            DockSide::Right => ww - (DOCK_STRIP_W - 1.0) / 2.0,
        };
        let _ = app.on_dock(DockMsg::IconPress(PanelId::BlockPalette));
        let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(ww / 2.0, 300.0)));
        let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(
            x,
            layout[0].icons_top + STRIP_CELL_H + 2.0,
        )));
        assert_eq!(
            drag_target(&app),
            Some(DropTarget::Join {
                side,
                group: 0,
                index: 1
            }),
            "{side:?}"
        );
        let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(x, layout[1].top)));
        assert_eq!(
            drag_target(&app),
            Some(DropTarget::Edge { side, index: 1 }),
            "{side:?}"
        );
        // Released between the icons, it lands there; the edge it left,
        // empty now, has no group any more.
        let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(
            x,
            layout[0].icons_top + STRIP_CELL_H + 2.0,
        )));
        let _ = app.on_dock(DockMsg::DragRelease);
        assert_eq!(
            app.dock_ui.dock.groups(side)[0].panels,
            vec![PanelId::Properties, PanelId::BlockPalette, PanelId::Browser],
            "{side:?}"
        );
        let other = match side {
            DockSide::Left => DockSide::Right,
            DockSide::Right => DockSide::Left,
        };
        assert!(app.dock_ui.dock.groups(other).is_empty(), "{side:?}");
    }
}

#[test]
fn the_docks_run_up_to_the_ribbon_beside_the_drawing_tabs() {
    with_stack(|| {
        use crate::ui::style::kit_metrics as km;
        let mut app = dock_app();
        let _ = app.update(Message::Tab(TabMsg::New));
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1200.0, 700.0);
        let name = app.tabs[i].tab_display_name();
        let (left, right) = app.dock_edge_insets();
        assert!(left > 0.0 && right > 0.0);
        // By default the tabs sit over the drawing, between the docks, and
        // the docks are a tab bar taller than the drawing.
        assert!(!app.doc_tabs_ui.file_tabs_above_docks);
        // The viewport's height is measured whenever the view lays out.
        let vp_h = |app: &OpenCADStudio| {
            app.tabs[app.active_tab]
                .scene
                .selection
                .borrow()
                .view
                .vp_size
                .1
        };
        assert_eq!(app.dock_workspace_size().1, vp_h(&app) + km::TAB_BAR_H);
        let tab = find_tab_in_view(&app, &name);
        assert!(tab.x > left && tab.x < VIEW_SIZE.width - right, "{tab:?}");
        let title = find_in_view(&app, "PROPERTIES");
        assert!(title.y < tab.y + km::TAB_BAR_H, "{title:?} beside {tab:?}");
        // Above the palettes: the bar runs across the window, over the docks.
        let _ = app.update(Message::Chrome(ChromeMsg::DocTabsAboveDocks(true)));
        assert!(app.doc_tabs_ui.file_tabs_above_docks);
        assert_eq!(app.dock_workspace_size().1, vp_h(&app));
        let tab_above = find_tab_in_view(&app, &name);
        let title = find_in_view(&app, "PROPERTIES");
        assert!(tab_above.x < tab.x, "{tab_above:?}");
        assert!(
            title.y > tab_above.y + km::TAB_H / 2.0,
            "{title:?} under {tab_above:?}"
        );
    });
}

/// A strip cell stays lit only while hovered: after a drag (which rebuilds
/// the strip without the cell hearing the pointer leave) the mark goes;
/// after a plain click it stays, as the pointer is still on the cell.
#[test]
fn docking_by_drag_leaves_no_strip_cell_lit() {
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    let _ = app.on_dock(DockMsg::Hover(PanelId::Properties));
    let _ = app.on_dock(DockMsg::IconPress(PanelId::Properties));
    let _ = app.on_dock(DockMsg::DragRelease);
    assert_eq!(
        app.dock_ui.dock_icon_hover,
        Some(PanelId::Properties),
        "a click"
    );

    // Dragging the shown group's icon to the other edge docks it there and
    // folds neither edge (a click on that icon would fold its edge).
    let _ = app.on_dock(DockMsg::IconPress(PanelId::Properties));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(20.0, 100.0)));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(1580.0, 120.0)));
    let _ = app.on_dock(DockMsg::DragRelease);
    assert_eq!(app.dock_ui.dock_icon_hover, None, "a drag");
    assert_eq!(
        app.dock_ui
            .dock
            .location(PanelId::Properties)
            .map(|(s, _)| s),
        Some(crate::app::config::DockSide::Right)
    );
    assert!(!app.dock_ui.dock.folded(crate::app::config::DockSide::Left));
    assert!(!app.dock_ui.dock.folded(crate::app::config::DockSide::Right));
    assert!(app.dock_panel_on_screen(PanelId::Properties));

    // A drag ended with Esc changes nothing and leaves no cell lit either.
    let before = app.dock_ui.dock.clone();
    let _ = app.on_dock(DockMsg::Hover(PanelId::Properties));
    let _ = app.on_dock(DockMsg::IconPress(PanelId::Properties));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(1580.0, 100.0)));
    let _ = app.on_dock(DockMsg::DragMove(iced::Point::new(400.0, 300.0)));
    assert!(drag_target(&app).is_some());
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = app.on_dock(DockMsg::DragCancel);
        assert!(app.dock_ui.dock_drag.is_none());
        assert_eq!(app.dock_ui.dock_icon_hover, None, "a drag ended with Esc");
        assert_eq!(app.dock_ui.dock, before, "nothing moved");
    }
    #[cfg(target_arch = "wasm32")]
    let _ = (app.on_dock(DockMsg::DragRelease), before);

    let _ = app.on_dock(DockMsg::Hover(PanelId::BlockPalette));
    let _ = app.on_dock(DockMsg::DockTo(
        PanelId::BlockPalette,
        crate::app::config::DockSide::Left,
    ));
    assert_eq!(app.dock_ui.dock_icon_hover, None, "docked by double-click");
}

#[test]
fn a_group_grip_lights_only_after_its_latest_hover_rests() {
    use crate::app::config::DockSide;
    use crate::ui::dock::DockMsg;
    let mut app = dock_app();
    let grip = (DockSide::Left, 0);
    // A timer that reports while the pointer is still there lights it.
    let _ = app.on_dock(DockMsg::GripHover(grip.0, grip.1));
    let first = app.dock_ui.dock_grip_gen;
    let _ = app.on_dock(DockMsg::GripLit(grip.0, grip.1, first));
    assert_eq!(app.dock_ui.dock_grip_lit, Some(grip));
    // Leaving unlights it.
    let _ = app.on_dock(DockMsg::GripHoverEnd(grip.0, grip.1));
    assert_eq!(app.dock_ui.dock_grip_lit, None);
    // Back within the delay: the first visit's timer does not light it.
    let _ = app.on_dock(DockMsg::GripHover(grip.0, grip.1));
    let _ = app.on_dock(DockMsg::GripLit(grip.0, grip.1, first));
    assert_eq!(app.dock_ui.dock_grip_lit, None);
    // Nor does a timer after the pointer left.
    let second = app.dock_ui.dock_grip_gen;
    let _ = app.on_dock(DockMsg::GripHoverEnd(grip.0, grip.1));
    let _ = app.on_dock(DockMsg::GripLit(grip.0, grip.1, second));
    assert_eq!(app.dock_ui.dock_grip_lit, None);
    // Grabbing a lit grip unlights it: the drag hides the pointer leaving.
    let _ = app.on_dock(DockMsg::GripHover(grip.0, grip.1));
    let third = app.dock_ui.dock_grip_gen;
    let _ = app.on_dock(DockMsg::GripLit(grip.0, grip.1, third));
    let _ = app.on_dock(DockMsg::GroupGrab(grip.0, grip.1));
    assert_eq!(
        (app.dock_ui.dock_grip_hover, app.dock_ui.dock_grip_lit),
        (None, None)
    );
}

/// Click on a strip icon: press and release without moving.
fn click_icon(app: &mut OpenCADStudio, id: crate::ui::dock::PanelId) {
    let _ = app.on_dock(crate::ui::dock::DockMsg::IconPress(id));
    let _ = app.on_dock(crate::ui::dock::DockMsg::DragRelease);
}

/// A click on the icon of the group an edge shows folds the edge to its
/// icon strip and gives the drawing the room; a click on any of its icons
/// brings the edge back, with that icon's group.
#[test]
fn a_click_on_the_shown_icon_folds_the_edge() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockGroup, PanelId};
    let mut app = dock_app();
    app.panels_shown.show_browser = true;
    app.dock_ui.dock.left = vec![
        DockGroup::single(PanelId::Properties),
        DockGroup::single(PanelId::Browser),
    ];
    let wide = app.dock_column_width(DockSide::Left);
    assert!(wide > 0.0);

    click_icon(&mut app, PanelId::Properties);
    assert!(app.dock_ui.dock.folded(DockSide::Left));
    assert!(!app.dock_edge_expanded(DockSide::Left));
    assert_eq!(app.dock_column_width(DockSide::Left), 0.0);
    assert!(app.dock_panel_visible(PanelId::Properties), "still open");
    assert!(!app.dock_panel_on_screen(PanelId::Properties));
    assert!(
        app.dock_edge_expanded(DockSide::Right),
        "the other edge stays"
    );

    click_icon(&mut app, PanelId::Properties);
    assert!(!app.dock_ui.dock.folded(DockSide::Left));
    assert_eq!(app.dock_shown_group(DockSide::Left), Some(0));
    assert_eq!(app.dock_column_width(DockSide::Left), wide);

    // Folded, another group's icon brings the edge back with that group.
    click_icon(&mut app, PanelId::Properties);
    click_icon(&mut app, PanelId::Browser);
    assert!(app.dock_edge_expanded(DockSide::Left));
    assert_eq!(app.dock_shown_group(DockSide::Left), Some(1));

    // The icon of a group not shown switches to it, as before.
    click_icon(&mut app, PanelId::Properties);
    assert!(app.dock_edge_expanded(DockSide::Left));
    assert_eq!(app.dock_shown_group(DockSide::Left), Some(0));
}

/// Opening a pallet of a folded edge (its command, the ribbon, a plugin)
/// brings the edge back, and so does docking a pallet there.
#[test]
fn opening_or_docking_a_pallet_unfolds_its_edge() {
    use crate::app::config::DockSide;
    use crate::ui::dock::PanelId;
    let mut app = dock_app();
    click_icon(&mut app, PanelId::Properties);
    assert!(app.dock_ui.dock.folded(DockSide::Left));
    let _ = app.dock_set_open(PanelId::Properties, true);
    assert!(!app.dock_ui.dock.folded(DockSide::Left));
    assert!(app.dock_panel_on_screen(PanelId::Properties));

    click_icon(&mut app, PanelId::Properties);
    assert!(app
        .dock_ui
        .dock
        .dock(PanelId::BlockPalette, DockSide::Left, 1));
    assert!(!app.dock_ui.dock.folded(DockSide::Left));
    assert!(app.dock_panel_on_screen(PanelId::BlockPalette));
}

/// An auto-hiding edge never folds; switching auto-hide clears a fold.
#[test]
fn an_auto_hiding_edge_does_not_fold() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = dock_app();
    app.dock_ui.dock.auto_hide.0 = true;
    click_icon(&mut app, PanelId::Properties);
    assert!(!app.dock_ui.dock.folded(DockSide::Left));

    app.dock_ui.dock.auto_hide.0 = false;
    click_icon(&mut app, PanelId::Properties);
    assert!(app.dock_ui.dock.folded(DockSide::Left));
    let _ = app.on_dock(DockMsg::AutoCollapseToggle(PanelId::Properties));
    let _ = app.on_dock(DockMsg::AutoCollapseToggle(PanelId::Properties));
    assert!(!app.dock_ui.dock.folded(DockSide::Left));
    assert!(app.dock_edge_expanded(DockSide::Left));
}

/// The fold is part of the saved layout; a layout saved before it reads as
/// unfolded.
#[test]
fn the_fold_is_kept_with_the_layout() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockState, PanelId};
    let mut app = dock_app();
    click_icon(&mut app, PanelId::Properties);
    let saved = serde_json::to_value(&app.dock_ui.dock).unwrap();
    let back: DockState = serde_json::from_value(saved.clone()).unwrap();
    assert!(back.folded(DockSide::Left));
    assert!(!back.folded(DockSide::Right));
    let mut older = saved;
    older.as_object_mut().unwrap().remove("folded");
    let older: DockState = serde_json::from_value(older).unwrap();
    assert!(!older.folded(DockSide::Left));
}

/// A click whose press and release arrive together (a scripted click does)
/// folds the edge too and leaves no drag behind: the press starts the drag's
/// capture layer only with the next frame, so the icon hears its own
/// release.
#[test]
fn a_click_on_the_shown_icon_folds_the_edge_in_the_real_view() {
    with_stack(|| {
        use crate::app::config::DockSide;
        let mut app = dock_app();
        let title = find_in_view(&app, "PROPERTIES");
        let at = iced::Point::new(crate::ui::dock::DOCK_STRIP_W / 2.0, title.y);
        let click = |app: &mut OpenCADStudio| {
            let mut simulator = iced_test::Simulator::with_size(
                iced::Settings::default(),
                VIEW_SIZE,
                app.view_main(),
            );
            simulator.point_at(at);
            simulator.simulate([
                iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: at }),
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
            ]);
            let messages = simulator.into_messages().collect::<Vec<_>>();
            for message in messages {
                let _ = app.update(message);
            }
        };
        click(&mut app);
        assert!(app.dock_ui.dock_drag.is_none(), "no drag left behind");
        assert!(app.dock_ui.dock.folded(DockSide::Left));
        click(&mut app);
        assert!(app.dock_ui.dock_drag.is_none());
        assert!(!app.dock_ui.dock.folded(DockSide::Left));
    });
}

use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::BlockWindowsMsg;
use crate::ui::messages::ChromeMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::WindowMsg;
use crate::ui::properties::PropMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::window::layers::LayerMsg;

/// Part of a paragraph gets a colour of its own: with the word selected, a
/// colour picked from the Text Editor ribbon's list goes to that word, and
/// the list shows it (#6163), also with the editor's own toolbar on show, whose
/// colour list stays closed then (#6192).
#[test]
fn a_colour_picked_in_the_text_editor_ribbon_goes_to_the_selected_word() {
    with_stack(|| {
        use document::types::Color;
        for toolbar in [2, 1] {
            let mut app = dock_app();
            app.prefs.mtext_toolbar = toolbar;
            app.panels_shown.show_properties = false;
            app.panels_shown.show_block_palette = false;
            app.automation_op(r#"{"op":"new"}"#);
            let tab = app.active_tab;
            let text = document::MText::with_value("red word", document::types::Vector3::new(0., 0., 0.));
            let h = app.tabs[tab]
                .scene
                .session
                .document
                .add_entity(document::EntityType::MText(Box::new(text)))
                .unwrap();
            app.open_mtext_editor(glam::DVec3::ZERO, Some(h), "red word", 2.5, None);
            app.mtext_select_word(1);
            app.sync_text_editor_ribbon();
            let click = |app: &mut OpenCADStudio, label: &str| {
                use iced::mouse::{Button, Event};
                let at = find_in_view(app, label);
                drive_view(
                    app,
                    at,
                    &[
                        iced::Event::Mouse(Event::ButtonPressed(Button::Left)),
                        iced::Event::Mouse(Event::ButtonReleased(Button::Left)),
                    ],
                );
            };
            click(&mut app, "ByLayer");
            assert!(app.mtext_editor.as_ref().unwrap().color_list_open.is_some());
            click(&mut app, "Red");
            let ed = app.mtext_editor.as_ref().unwrap();
            assert_eq!(ed.color_field(), Color::Index(1));
            assert_eq!(ed.object_color, None);
            assert!(app.mtext_commit());
            let Some(document::EntityType::MText(m)) =
                app.tabs[tab].scene.session.document.get_entity(h)
            else {
                panic!("the paragraph");
            };
            assert_eq!(m.value, r"{\C1;red} word");
            assert_eq!(m.common.color, Color::ByLayer);
        }
    });
}

/// A floating palette's bar shows close and the auto-hide pin all the time,
/// also while the pointer is elsewhere.
#[cfg(not(target_arch = "wasm32"))]
#[test]
fn a_floating_bar_always_has_its_close_and_pin() {
    use crate::ui::dock::{DockMsg, PanelId};
    let app = OpenCADStudio::new_for_test();
    assert!(app.dock_ui.dock_title_hover.is_none());
    let id = PanelId::DesignCenter;
    let mut sent = Vec::new();
    for y in (4..80).step_by(4) {
        let mut ui = iced_test::simulator::Simulator::with_size(
            iced::Settings::default(),
            (400.0, 600.0),
            app.pallet_window_bar(iced::window::Id::unique(), id),
        );
        ui.point_at(iced::Point::new(
            crate::ui::style::kit_metrics::FLOAT_BAR_W / 2.0,
            y as f32,
        ));
        ui.simulate(iced_test::simulator::click());
        sent.extend(ui.into_messages());
    }
    assert!(sent.iter().any(|m| matches!(m, Message::Dock(DockMsg::Close(of)) if *of == id)));
    assert!(sent
        .iter()
        .any(|m| matches!(m, Message::Dock(DockMsg::AutoCollapseToggle(of)) if *of == id)));
}
