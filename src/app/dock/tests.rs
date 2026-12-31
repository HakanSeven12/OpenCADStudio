//! Dock behaviour through the app: drags, hover, menus, and the real view.

use crate::app::{Message, OpenCADStudio};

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
    app.win_size = (1600.0, 900.0).into();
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
fn point_parameter_placement_starts_from_the_actual_palette_row() {
    with_stack(|| {
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let point = authoring_control(&app, "authoring-tool-point");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[i].active_cmd.as_ref().unwrap().name(),
            "BPARAMETER"
        );
        let _ = app.update(Message::CommandInput("0.25,0.25".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(app.tabs[i].scene.session.document, before);
        let _ = app.update(Message::CommandInput("0.65,0.15".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert!(
            app.tabs[i].scene.previews.preview_wires.is_empty(),
            "placement clears its rubber-band preview"
        );
        let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        assert_eq!(
            crate::scene::block_point_parameter::parameters(
                &app.tabs[i].scene.session.document,
                definition
            )
            .len(),
            1
        );
        assert!(
            app.visibility_placement_error().is_none(),
            "Visibility can join the Point graph"
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), 1);
        authoring_capture(&app, "point-parameter-placed");
        let point = authoring_control(&app, "authoring-tool-point");
        authoring_click(&mut app, point);
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert_eq!(app.tabs[i].history.undo_stack.len(), 1);
    });
}

#[test]
fn distance_parameter_batch_starts_from_actual_palette_rows() {
    with_stack(|| {
        for (id, name) in [
            ("authoring-tool-linear", "linear"),
            ("authoring-tool-polar", "polar"),
            ("authoring-tool-xy", "xy"),
        ] {
            let mut app = authoring_app();
            let _ = app.dispatch_command("BAUTHORPALETTE");
            let point = authoring_control(&app, id);
            authoring_click(&mut app, point);
            let i = app.active_tab;
            let before = app.tabs[i].scene.session.document.clone();
            for text in ["0.25,-0.15", "0.65,0.15"] {
                let _ = app.update(Message::CommandInput(text.into()));
                let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
                assert_eq!(app.tabs[i].scene.session.document, before);
            }
            // XY asks for its grip count and labels itself; Polar takes the
            // label point; Linear takes the label point and then its grip count.
            let last = if name == "xy" { "1" } else { "0.3,0.2" };
            let _ = app.update(Message::CommandInput(last.into()));
            let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            if name == "linear" {
                let _ = app.update(Message::CommandInput(String::new()));
                let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            }
            let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
            let found = crate::scene::block_distance_parameter::parameters(
                &app.tabs[i].scene.session.document,
                definition,
            );
            assert_eq!(found.len(), 1);
            assert!(found[0].kind.name().eq_ignore_ascii_case(name));
            assert_eq!(app.tabs[i].history.undo_stack.len(), 1);
            assert!(app.tabs[i].scene.previews.preview_wires.is_empty());
            let _ = app.run_command_line("ZOOM E");
            authoring_capture(&app, &format!("{name}-parameter-placed"));
        }
    });
}

#[test]
fn orientation_parameter_batch_starts_from_actual_palette_rows() {
    with_stack(|| {
        for (id, name, inputs) in [
            (
                "authoring-tool-rotation",
                "rotation",
                vec!["0.35,-0.12", "0.65,-0.12", "0.35,0.2", "0.3,0.35", ""],
            ),
            (
                "authoring-tool-alignment",
                "alignment",
                vec!["0.25,-0.1", "0.6,0.15"],
            ),
            (
                "authoring-tool-flip",
                "flip",
                vec!["0.35,-0.15", "0.35,0.15", "0.6,0.15"],
            ),
        ] {
            let mut app = authoring_app();
            let _ = app.dispatch_command("BAUTHORPALETTE");
            let point = authoring_control(&app, id);
            authoring_click(&mut app, point);
            let i = app.active_tab;
            let before = app.tabs[i].scene.session.document.clone();
            for text in &inputs[..inputs.len() - 1] {
                let _ = app.update(Message::CommandInput((*text).into()));
                let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
                assert_eq!(app.tabs[i].scene.session.document, before);
            }
            let _ = app.update(Message::CommandInput(inputs.last().unwrap().to_string()));
            let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
            let found = crate::scene::block_orientation_parameter::parameters(
                &app.tabs[i].scene.session.document,
                definition,
            );
            assert_eq!(found.len(), 1);
            assert!(found[0].kind.name().eq_ignore_ascii_case(name));
            assert!(app.tabs[i].scene.previews.preview_wires.is_empty());
            assert_eq!(app.tabs[i].history.undo_stack.len(), 1);
            let _ = app.run_command_line("ZOOM E");
            authoring_capture(&app, &format!("{name}-parameter-placed"));
        }
    });
}

pub(super) fn authoring_app() -> OpenCADStudio {
    use document::{
        entities::{Insert, Line},
        types::Vector3,
        EntityType,
    };
    let mut app = dock_app();
    let i = app.active_tab;
    app.tabs[i].scene.define_block_raw(
        "AUTHOR",
        Vector3::ZERO,
        vec![EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::UNIT_X,
        ))],
    );
    let reference = app.tabs[i]
        .scene
        .session
        .document
        .add_entity(EntityType::Insert(Box::new(Insert::new("AUTHOR", Vector3::ZERO))))
        .unwrap();
    let _ = app.dispatch_command(&format!("BEDIT_BEGIN:{}", reference.value()));
    app
}

#[test]
fn block_actions_palette_controls_require_compatible_parameters_and_start_commands() {
    with_stack(|| {
        use crate::ui::window::authoring_palettes::Tab;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let point = authoring_control(&app, Tab::Actions.widget_id());
        authoring_click(&mut app, point);
        for id in ["authoring-tool-move-action", "authoring-tool-scale-action"] {
            let point = authoring_control(&app, id);
            authoring_click(&mut app, point);
            assert!(app.tabs[app.active_tab].active_cmd.is_none());
        }
        let _ = app.run_command_line("BPARAMETER POINT 0.5,0.5 0.7,0.7");
        let point = authoring_control(&app, "authoring-tool-scale-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let point = authoring_control(&app, "authoring-tool-move-action");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
            "BACTION"
        );
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0.5,0.3 1");
        let point = authoring_control(&app, "authoring-tool-scale-action");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
            "BACTION"
        );
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        authoring_capture(&app, "move-scale-actions-enabled");
        let i = app.active_tab;
        let targets = app.tabs[i]
            .scene
            .session
            .document
            .block_records
            .get("AUTHOR")
            .unwrap()
            .entity_handles
            .clone();
        let point = authoring_control(&app, "authoring-tool-scale-action");
        authoring_click(&mut app, point);
        let _ = app.feed_command(crate::command::StepInput::Point(glam::DVec3::X));
        assert!(
            app.tabs[i]
                .active_cmd
                .as_ref()
                .unwrap()
                .selection_gathering()
                .map_or(false, |cap| cap.is_selection_gathering()),
            "picking the parameter endpoint starts object selection"
        );
        let _ = app.feed_command(crate::command::StepInput::SelectionComplete(targets));
        let _ = app.feed_command(crate::command::StepInput::Enter);
        let _ = app.update(Message::CommandInput("0.8,0.5".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert!(app.tabs[i].active_cmd.is_none());
        let _ = app.run_command_line("ZOOM E");
        authoring_capture(&app, "scale-action-placed");
        let _ = app.dispatch_command("BTESTBLOCK");
        let i = app.active_tab;
        app.tabs[i].scene.selection.borrow_mut().view.vp_size = (1600., 900.);
        app.tabs[i]
            .scene
            .view_state
            .camera
            .borrow_mut()
            .fit_to_bounds_f64(
                glam::DVec3::new(-0.2, -0.4, 0.),
                glam::DVec3::new(1.2, 0.6, 0.),
                1600. / 900.,
            );
        let insert = app.tabs[i].block_test.as_ref().unwrap().insert;
        app.tabs[i].scene.select_entity(insert, true);
        app.refresh_properties();
        assert!(app.tabs[i]
            .selected_grips
            .iter()
            .any(|g| crate::app::block_actions::is_test_grip(g.id)));
        authoring_capture(&app, "scale-action-test-grip");
        // Drawing a software snapshot updates the canvas size. Use the same
        // current tile as the viewport input path, including when captures run.
        let (vw, vh) = app.tabs[i].scene.selection.borrow().view.vp_size;
        let tile = app.tabs[i].scene.active_model_tile_bounds(vw, vh);
        let bounds = iced::Rectangle {
            x: 0.,
            y: 0.,
            width: tile.width,
            height: tile.height,
        };
        let grip = app.tabs[i]
            .selected_grips
            .iter()
            .find(|g| crate::app::block_actions::is_test_grip(g.id))
            .unwrap();
        let screen = app.tabs[i]
            .scene
            .view_state
            .camera
            .borrow()
            .project(grip.world, bounds)
            .unwrap();
        app.cursor_pos = iced::Point::new(screen.x + tile.x, screen.y + tile.y);
        app.tabs[i].scene.selection.borrow_mut().input.last_move_pos = Some(app.cursor_pos);
        assert!(
            app.tabs[i].active_cmd.is_none(),
            "a running command consumes the test grip"
        );
        let hit = crate::scene::pick::grip::find_hit_grip(
            iced::Point::new(screen.x, screen.y),
            &app.tabs[i].selected_grips,
            &app.tabs[i].scene.view_state.camera.borrow(),
            bounds,
        );
        assert!(
            hit.is_some_and(|(_, id, _, _)| crate::app::block_actions::is_test_grip(id)),
            "test grip hit failed: {hit:?}; bounds={bounds:?}, cursor={:?}",
            app.cursor_pos
        );
        let _ = app.update(Message::Viewport(ViewportMsg::LeftPressAt(app.cursor_pos)));
        assert_eq!(
            app.tabs[i].active_cmd.as_ref().map(|c|c.name()),
            Some("BTESTBLOCK"),
            "viewport click routes the parameter grip to the test command: modal={:?}, active grip={:?}, selected={:?}, navigation={:?}, ucs={}",app.active_modal,app.tabs[i].active_grip,app.tabs[i].selected_handle,(app.tabs[i].orbit_mode,app.tabs[i].pan_mode,app.tabs[i].zoom_dynamic_mode),app.ucs_icon_ui.ucs_icon_selected
        );
        let _ = app.update(Message::CommandInput("2,0".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        let line = app.tabs[i]
            .scene
            .session
            .document
            .entities_in_block("AUTHOR")
            .find_map(|e| {
                if let document::EntityType::Line(l) = e {
                    Some(l)
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(line.end, document::types::Vector3::new(2., 0., 0.));
    });
}

#[test]
fn block_actions_set_ribbon_flyout_starts_action_selection_and_uses_preselected_marker() {
    with_stack(|| {
        use crate::scene::block_actions::{self as actions, Kind};
        let mut app = authoring_app();
        let _ = app.dispatch_command("BACTIONBARMODE 0");
        let i = app.active_tab;
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 10,0 5,2");
        let def = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let p = actions::parameters(&app.tabs[i].scene.session.document, def, Kind::Move)[0].handle;
        let targets = app.tabs[i]
            .scene
            .session
            .document
            .block_records
            .get("AUTHOR")
            .unwrap()
            .entity_handles
            .clone();
        let a = actions::create(
            &mut app.tabs[i].scene.session.document,
            def,
            Kind::Move,
            p,
            &targets,
            glam::DVec3::new(3., 4., 0.),
        )
        .unwrap();
        app.tabs[i].selected_authoring = Some(a);
        app.ribbon
            .set_collapse_mode(crate::ui::ribbon::CollapseMode::Collapsed);
        // The top-level Manage tab has the same label as this panel opener.
        // Open the existing panel, then click the new command in its real flyout.
        let _ = app.update(Message::Panels(PanelsMsg::ToggleRibbonPanel(
            "Manage".into(),
        )));
        assert_eq!(app.ribbon.collapsed_open.as_deref(), Some("Manage"));
        // The command is among the panel's extra tools.
        let _ = app.update(Message::Panels(PanelsMsg::ToggleRibbonDropdown(
            "uslide:ribbon/rpBlockEditorManage".into(),
        )));
        let messages = {
            let mut simulator = iced_test::Simulator::with_size(
                iced::Settings::default(),
                VIEW_SIZE,
                app.view_main(),
            );
            simulator
                .click("Action Selection")
                .expect("action selection in Manage flyout");
            simulator.into_messages().collect::<Vec<_>>()
        };
        for message in messages {
            let _ = app.update(message);
        }
        assert_eq!(
            app.tabs[i].active_cmd.as_ref().unwrap().name(),
            "BACTIONSET"
        );
        assert!(app.tabs[i]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt()
            .contains("New/Add/Remove"));
        let _ = app.feed_command(crate::command::StepInput::Enter);
        assert!(app.tabs[i]
            .active_cmd
            .as_ref()
            .unwrap()
            .selection_gathering()
            .map_or(false, |cap| cap.is_selection_gathering()));
        let before = app.tabs[i].scene.session.document.clone();
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        assert_eq!(app.tabs[i].scene.session.document, before);
    });
}

#[test]
fn block_actions_stretch_palette_requires_distance_parameter() {
    with_stack(|| {
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        app.palettes.authoring_palette_tab = crate::ui::window::authoring_palettes::Tab::Actions;
        let point = authoring_control(&app, "authoring-tool-stretch-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 10,0 5,2");
        let point = authoring_control(&app, "authoring-tool-stretch-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt()
            .contains("Stretch"));
    });
}

#[test]
fn block_actions_array_palette_requires_distance_parameter() {
    with_stack(|| {
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        app.palettes.authoring_palette_tab = crate::ui::window::authoring_palettes::Tab::Actions;
        let point = authoring_control(&app, "authoring-tool-array-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let _ = app.run_command_line("BPARAMETER POINT 0.5,0.5 0.7,0.7");
        let point = authoring_control(&app, "authoring-tool-array-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 10,0 5,2");
        let point = authoring_control(&app, "authoring-tool-array-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt()
            .contains("Array"));
    });
}

/// The Actions tab's Lookup row asks which lookup parameter to edit and opens
/// that parameter's table only once the choice is made.
#[test]
fn block_actions_lookup_palette_asks_for_the_parameter_before_the_table() {
    with_stack(|| {
        use crate::ui::window::authoring_palettes::Tab;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        app.palettes.authoring_palette_tab = Tab::Actions;
        let _ = app.run_command_line("BPARAMETER LOOKUP 0,0");
        let i = app.active_tab;
        let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let placed = |app: &OpenCADStudio| {
            crate::scene::block_lookup::parameters(&app.tabs[i].scene.session.document, definition)
                .into_iter()
                .map(|(handle, _)| handle)
                .collect::<Vec<_>>()
        };
        let first = placed(&app)[0];
        let _ = app.run_command_line("BPARAMETER LOOKUP 4,0");
        let all = placed(&app);
        assert_eq!(all.len(), 2, "the fixture places two lookup parameters");
        let second = *all.iter().find(|handle| **handle != first).unwrap();
        let name =
            crate::scene::block_lookup::parameters(&app.tabs[i].scene.session.document, definition)
                .into_iter()
                .find(|(handle, _)| *handle == second)
                .map(|(_, parameter)| parameter.lookup_name.clone())
                .expect("the second lookup parameter");
        let _ = app.dispatch_command("BACTIONBARMODE 1");
        let point = authoring_control(&app, "authoring-tool-lookup-table");
        authoring_click(&mut app, point);
        assert!(
            app.tabs[i].active_cmd.is_none(),
            "with action bars on the row defers to the bar"
        );
        let _ = app.dispatch_command("BACTIONBARMODE 0");
        let point = authoring_control(&app, "authoring-tool-lookup-table");
        authoring_click(&mut app, point);
        assert!(
            app.command_line.last_error.is_none(),
            "the row is not refused: {:?}",
            app.command_line.last_error
        );
        assert!(
            app.block_dialogs.block_lookup.is_none(),
            "the row asks for the parameter first"
        );
        let command = app.tabs[i]
            .active_cmd
            .as_ref()
            .expect("the row waits for a parameter");
        assert!(
            command.prompt().contains("Select a parameter"),
            "{}",
            command.prompt()
        );
        let _ = app.update(Message::CommandInput(name));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        let state = app
            .block_dialogs
            .block_lookup
            .as_ref()
            .expect("the chosen parameter's table opens");
        assert_eq!(state.drafts.len(), 2, "both tables are listed");
        assert_eq!(
            state.drafts[state.selected].parameter, second,
            "the table of the parameter that was named"
        );
    });
}

#[test]
fn block_actions_rotate_flip_palette_requires_matching_parameters() {
    with_stack(|| {
        use crate::ui::window::authoring_palettes::Tab;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let point = authoring_control(&app, Tab::Actions.widget_id());
        authoring_click(&mut app, point);
        for id in ["authoring-tool-rotate-action", "authoring-tool-flip-action"] {
            let point = authoring_control(&app, id);
            authoring_click(&mut app, point);
            assert!(app.tabs[app.active_tab].active_cmd.is_none());
        }
        let _ = app.run_command_line("BPARAMETER ROTATION 0,0 2 0 5,5");
        let point = authoring_control(&app, "authoring-tool-flip-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
        let point = authoring_control(&app, "authoring-tool-rotate-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt()
            .contains("Rotate"));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        let _ = app.run_command_line("BPARAMETER FLIP 0,0 2,0 -1,1");
        let point = authoring_control(&app, "authoring-tool-flip-action");
        authoring_click(&mut app, point);
        assert!(app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .prompt()
            .contains("Flip"));
    });
}

#[test]
fn block_properties_table_offers_to_discard_and_close_on_an_unusable_cell() {
    with_stack(|| {
        use crate::ui::window::block_properties_table::Action as A;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0,0.3");
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let history = app.tabs[i].history.undo_stack.len();
        let _ = app.dispatch_command("BPROPERTIESTABLE");
        assert!(
            app.block_dialogs.block_properties_table.is_some(),
            "the dialog is open before the refusal"
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Property(0),
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::AddProperty,
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::AddRow,
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Cell(0, 0, "wide".into()),
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Apply,
        )));
        let state = app
            .block_dialogs
            .block_properties_table
            .as_ref()
            .expect("an unusable cell is refused");
        assert_eq!(
            state.error.as_deref(),
            Some("Each cell must be a finite number."),
            "the refusal says why"
        );
        assert!(state.confirm_close, "and offers a way out");
        assert!(
            try_find_in_view(&app, "Discard & close").is_some(),
            "the offer is on screen, not only in the state"
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::KeepEditing,
        )));
        let state = app
            .block_dialogs
            .block_properties_table
            .as_ref()
            .expect("keeping editing leaves the work in place");
        assert!(!state.confirm_close, "the offer is gone");
        assert!(
            state.error.is_some(),
            "the diagnosis stays where it was read"
        );
        assert_eq!(state.rows[0][0], "wide");
        assert!(
            try_find_in_view(&app, "Discard & close").is_none(),
            "and the screen agrees"
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Apply,
        )));
        assert!(
            app.block_dialogs
                .block_properties_table
                .as_ref()
                .expect("the refusal offers the way out again")
                .confirm_close
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::DiscardClose,
        )));
        assert!(app.block_dialogs.block_properties_table.is_none());
        assert!(app.active_modal.is_none(), "the dialog actually leaves");
        assert!(
            app.tabs[i].scene.session.document == before,
            "nothing was applied"
        );
        assert_eq!(app.tabs[i].history.undo_stack.len(), history);
    });
}

#[test]
fn lookup_basepoint_palette_and_table_dialog_real_controls() {
    with_stack(|| {
        use crate::ui::window::{authoring_palettes::Tab, block_lookup::Action as A};
        let mut app = authoring_app();
        // The palette's lookup-table tool is for palette mode; with action
        // bars on it points to the Lookup parameter's bar instead.
        let _ = app.dispatch_command("BACTIONBARMODE 0");
        let _ = app.dispatch_command("BAUTHORPALETTE");
        for (id, point_text) in [
            ("authoring-tool-basepoint", "0.2,0.1"),
            ("authoring-tool-lookup", "0.5,0.2"),
        ] {
            let point = authoring_control(&app, id);
            authoring_click(&mut app, point);
            assert_eq!(
                app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
                "BPARAMETER"
            );
            let _ = app.update(Message::CommandInput(point_text.into()));
            let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            if id == "authoring-tool-lookup" {
                let _ = app.update(Message::CommandInput(String::new()));
                let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
            }
        }
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0,0.3");
        authoring_capture(&app, "lookup-basepoint-placed");
        let point = authoring_control(&app, Tab::Actions.widget_id());
        authoring_click(&mut app, point);
        let point = authoring_control(&app, "authoring-tool-lookup-table");
        authoring_click(&mut app, point);
        let i = app.active_tab;
        let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let name =
            crate::scene::block_lookup::parameters(&app.tabs[i].scene.session.document, definition)
                .into_iter()
                .next()
                .map(|(_, parameter)| parameter.lookup_name.clone())
                .expect("the placed lookup parameter");
        let _ = app.update(Message::CommandInput(name));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert_eq!(app.active_modal, Some(crate::app::ModalKind::BlockLookup));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::Lookup(A::Property(
            0,
        ))));
        let point = find_in_view(&app, "Add Property");
        authoring_click(&mut app, point);
        let point = find_in_view(&app, "Add Row");
        authoring_click(&mut app, point);
        assert_eq!(
            app.block_dialogs.block_lookup.as_ref().unwrap().drafts[0]
                .edited
                .row_count,
            1
        );
        find_in_view(&app, "<Unmatched>");
        find_in_view(&app, "Custom");
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::Lookup(A::Cell(
            0,
            0,
            "20".into(),
        ))));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::Lookup(A::Cell(
            0,
            1,
            "Small".into(),
        ))));
        let point = find_in_view(&app, "Audit");
        authoring_click(&mut app, point);
        assert!(
            app.block_dialogs
                .block_lookup
                .as_ref()
                .unwrap()
                .notice
                .is_some(),
            "audit should pass with a notice: {:?}",
            app.block_dialogs.block_lookup.as_ref().unwrap().error
        );
        authoring_capture(&app, "lookup-property-table");
        let point = find_in_view(&app, "OK");
        authoring_click(&mut app, point);
        assert!(app.block_dialogs.block_lookup.is_none());
        let i = app.active_tab;
        let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let parameter =
            crate::scene::block_lookup::parameters(&app.tabs[i].scene.session.document, definition)
                [0]
            .0;
        assert!(crate::scene::block_lookup::table(
            &app.tabs[i].scene.session.document,
            definition,
            parameter
        )
        .unwrap()
        .is_some());
    });
}

#[test]
fn block_properties_table_palette_dialog_authors_rows() {
    with_stack(|| {
        use crate::ui::window::{authoring_palettes::Tab, block_properties_table::Action as A};
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0,0.3");
        let point = authoring_control(&app, Tab::Actions.widget_id());
        authoring_click(&mut app, point);
        let point = authoring_control(&app, "authoring-tool-properties-table");
        authoring_click(&mut app, point);
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::BlockPropertiesTable)
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Property(0),
        )));
        let point = find_in_view(&app, "Add Property");
        authoring_click(&mut app, point);
        let point = find_in_view(&app, "Add Row");
        authoring_click(&mut app, point);
        assert_eq!(
            app.block_dialogs
                .block_properties_table
                .as_ref()
                .unwrap()
                .rows
                .len(),
            1
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Cell(0, 0, "2.5".into()),
        )));
        let point = find_in_view(&app, "OK");
        authoring_click(&mut app, point);
        assert!(app.block_dialogs.block_properties_table.is_none());
        assert!(app.active_modal.is_none());
        let i = app.active_tab;
        let definition = app.tabs[i].active_block_edit_session().unwrap().br_handle;
        let view = crate::scene::block_properties_table::table(
            &app.tabs[i].scene.session.document,
            definition,
        )
        .unwrap()
        .expect("the table was written");
        assert_eq!(view.columns.len(), 1);
        assert_eq!(view.rows, vec![vec![2.5]]);
    });
}

#[test]
fn block_properties_table_apply_writes_undo_once_and_stale_edits_stay_open() {
    with_stack(|| {
        use crate::ui::window::block_properties_table::Action as A;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let _ = app.run_command_line("BPARAMETER LINEAR 0,0 1,0 0,0.3");
        let i = app.active_tab;
        let history = app.tabs[i].history.undo_stack.len();
        let _ = app.dispatch_command("BPROPERTIESTABLE");
        assert_eq!(
            app.active_modal,
            Some(crate::app::ModalKind::BlockPropertiesTable)
        );
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Property(0),
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::AddProperty,
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::AddRow,
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Apply,
        )));
        assert!(app.block_dialogs.block_properties_table.is_none());
        assert_eq!(app.tabs[i].history.undo_stack.len(), history + 1);
        let _ = app.dispatch_command("BPROPERTIESTABLE");
        assert!(app.block_dialogs.block_properties_table.is_some());
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Apply,
        )));
        assert!(app.block_dialogs.block_properties_table.is_none());
        assert_eq!(app.tabs[i].history.undo_stack.len(), history + 1);
        let _ = app.dispatch_command("BPROPERTIESTABLE");
        app.tabs[i].scene.bump_geometry();
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::AddRow,
        )));
        let _ = app.update(Message::BlockWindows(BlockWindowsMsg::PropertiesTable(
            A::Apply,
        )));
        assert!(app.block_dialogs.block_properties_table.is_some());
        assert!(app
            .block_dialogs
            .block_properties_table
            .as_ref()
            .unwrap()
            .error
            .is_some());
        let _ = app.update(Message::CloseModal);
        assert!(app.block_dialogs.block_properties_table.is_none());
        assert!(app.active_modal.is_none());
    });
}

#[test]
fn authoring_palettes_ribbon_toggle_and_dock_close_leave_document_and_history_unchanged() {
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = authoring_app();
    let i = app.active_tab;
    let before = app.tabs[i].scene.session.document.clone();
    let history = app.tabs[i].history.undo_stack.len();
    let click = || {
        Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: "BAUTHORPALETTE".into(),
            event: crate::modules::ModuleEvent::Command("BAUTHORPALETTE".into()),
        })
    };
    let _ = app.update(click());
    assert!(app.dock_panel_visible(PanelId::AuthoringPalettes));
    assert!(app.ribbon.show_authoring_palettes);
    assert!(app.dock_ui.dock.is_placed(PanelId::AuthoringPalettes));
    let _ = app.update(click());
    assert!(!app.dock_panel_visible(PanelId::AuthoringPalettes));
    assert!(!app.ribbon.show_authoring_palettes);
    let _ = app.dispatch_command("BAUTHORPALETTE");
    // The command line changes state without a frame; the light follows on the
    // frame that renders it.
    let _ = app.update(Message::Tick(std::time::Instant::now()));
    assert!(app.ribbon.show_authoring_palettes);
    let _ = app.on_dock(DockMsg::Close(PanelId::AuthoringPalettes));
    let _ = app.update(Message::Tick(std::time::Instant::now()));
    assert!(!app.panels_shown.show_authoring_palettes);
    assert!(!app.ribbon.show_authoring_palettes);
    assert_eq!(app.tabs[i].scene.session.document, before);
    assert_eq!(app.tabs[i].history.undo_stack.len(), history);
    assert!(!app.block_edit_dirty(i));
}

#[test]
fn the_authoring_palettes_light_goes_out_with_the_session() {
    use crate::ui::dock::PanelId;
    let mut app = authoring_app();
    let _ = app.dispatch_command("BAUTHORPALETTE");
    let _ = app.update(Message::Tick(std::time::Instant::now()));
    assert!(app.ribbon.show_authoring_palettes, "the pane is open");
    let _ = app.dispatch_command("BEDIT_DISCARD");
    let _ = app.update(Message::Tick(std::time::Instant::now()));
    assert!(
        !app.dock_panel_visible(PanelId::AuthoringPalettes),
        "the discarded session has no palette to show"
    );
    assert!(
        app.panels_shown.show_authoring_palettes,
        "the user never closed the pane, so it is still wanted"
    );
    assert!(
        !app.ribbon.show_authoring_palettes,
        "but with no session the pane prints nothing, so its tool is dark"
    );
}

#[test]
fn authoring_palettes_follow_editor_context_and_keep_the_docked_placement() {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let mut app = authoring_app();
    let _ = app.dispatch_command("BAUTHORPALETTE");
    let _ = app.on_dock(DockMsg::DockTo(PanelId::AuthoringPalettes, DockSide::Left));
    let placement = app.dock_ui.dock.location(PanelId::AuthoringPalettes);
    let _ = app.dispatch_command("BTESTBLOCK");
    assert!(!app.dock_panel_visible(PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("BCLOSETESTBLOCK");
    assert!(app.dock_panel_visible(PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("BTESTBLOCK");
    assert!(!app.dock_panel_visible(PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("BAUTHORPALETTECLOSE");
    let _ = app.dispatch_command("BAUTHORPALETTE");
    assert!(!app.panels_shown.show_authoring_palettes);
    assert!(!app.dock_panel_visible(PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("BCLOSETESTBLOCK");
    let _ = app.dispatch_command("BAUTHORPALETTE");
    assert!(app.dock_panel_visible(PanelId::AuthoringPalettes));
    assert_eq!(
        app.dock_ui.dock.location(PanelId::AuthoringPalettes),
        placement
    );
    let _ = app.dispatch_command("BEDIT_DISCARD");
    assert!(!app.dock_panel_visible(PanelId::AuthoringPalettes));
    let _ = app.dispatch_command("BAUTHORPALETTECLOSE");
    let _ = app.dispatch_command("BAUTHORPALETTE");
    assert!(!app.panels_shown.show_authoring_palettes);
}

#[test]
fn authoring_palettes_toggle_keeps_the_running_drawing_command() {
    let mut app = authoring_app();
    let _ = app.dispatch_command("LINE");
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
    let _ = app.update(Message::Ribbon(RibbonMsg::ToolClick {
        tool_id: "BAUTHORPALETTE".into(),
        event: crate::modules::ModuleEvent::Command("BAUTHORPALETTE".into()),
    }));
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
    let _ = app.dispatch_command("BAUTHORPALETTECLOSE");
    assert!(app.tabs[app.active_tab].active_cmd.is_some());
}

#[test]
fn authoring_palettes_unwired_move_action_does_not_start_a_command() {
    with_stack(|| {
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        app.palettes.authoring_palette_tab = crate::ui::window::authoring_palettes::Tab::Actions;
        // The ribbon has a Move of its own.
        app.prefs.ribbon_closed = true;
        let point = find_in_view(&app, "Move");
        let before = app.tabs[app.active_tab].scene.session.document.clone();
        drive_view(
            &mut app,
            point,
            &[
                iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
                iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                    iced::mouse::Button::Left,
                )),
            ],
        );
        assert_eq!(app.tabs[app.active_tab].scene.session.document, before);
        assert!(app.tabs[app.active_tab].active_cmd.is_none());
    });
}

/// Locate rotated category controls by their stable widget IDs.
fn authoring_control(app: &OpenCADStudio, id: &'static str) -> iced::Point {
    use iced_test::core::widget;
    use iced_test::runtime::user_interface::{Cache, UserInterface};
    use iced_test::Selector;
    let mut renderer = headless_renderer();
    let mut ui = UserInterface::build(app.view_main(), VIEW_SIZE, Cache::default(), &mut renderer);
    let mut find = widget::Id::new(id).find();
    ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
    match widget::Operation::finish(&find) {
        widget::operation::Outcome::Some(Some(target)) => {
            target.visible_bounds().expect("visible").center()
        }
        _ => panic!("{id} not found"),
    }
}

/// An empty name has to be answered by clicking `OK`: while the button is
/// disabled for an empty field the dialog's own refusal is unreachable.
#[test]
fn block_edit_entry_dialog_answers_an_empty_name_when_ok_is_clicked() {
    use crate::app::ModalKind;
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let tab = app.active_tab;
    app.tabs[tab].scene.session.deselect_all();
    let _ = app.dispatch_command("BEDIT");
    assert_eq!(app.active_modal, Some(ModalKind::BlockEditPicker));
    let _ = app.update(Message::BlockEdit(BlockEditMsg::PickerName(String::new())));
    assert!(app
        .block_dialogs
        .block_edit_picker
        .as_ref()
        .unwrap()
        .error
        .is_none());
    assert!(
        try_find_in_view(&app, "The name must be at least one character long.").is_none(),
        "nothing is said before the button is pressed"
    );
    let point = find_in_view(&app, "OK");
    drive_view(
        &mut app,
        point,
        &[
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ],
    );
    assert_eq!(
        app.block_dialogs
            .block_edit_picker
            .as_ref()
            .unwrap()
            .error
            .as_deref(),
        Some("The name must be at least one character long."),
        "the click reached the dialog"
    );
    assert!(
        try_find_in_view(&app, "The name must be at least one character long.").is_some(),
        "the reason is on screen"
    );
    assert_eq!(app.active_modal, Some(ModalKind::BlockEditPicker));
    assert!(app.tabs[tab].active_block_edit.is_none());
}

fn authoring_click(app: &mut OpenCADStudio, point: iced::Point) {
    drive_view(
        app,
        point,
        &[
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(
                iced::mouse::Button::Left,
            )),
        ],
    );
}

#[test]
fn authoring_palettes_real_tabs_start_supported_rows_without_placing_until_picked() {
    with_stack(|| {
        use crate::ui::window::authoring_palettes::Tab;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let history = app.tabs[i].history.undo_stack.len();
        let _ = app.dispatch_command("LINE");
        for (tab, row) in [
            (Tab::Actions, "Block Properties Table"),
            (Tab::ParameterSets, "Point Move"),
            (Tab::Parameters, "Basepoint"),
        ] {
            let point = authoring_control(&app, tab.widget_id());
            authoring_click(&mut app, point);
            assert_eq!(app.palettes.authoring_palette_tab, tab);
            authoring_capture(&app, tab.widget_id());
            let point = find_in_view(&app, row);
            authoring_click(&mut app, point);
            if tab == Tab::ParameterSets {
                let mut simulator = iced_test::Simulator::with_size(
                    iced::Settings::default(),
                    VIEW_SIZE,
                    app.view_main(),
                );
                simulator.point_at(point);
                simulator.simulate([iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                    delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -100.0 },
                })]);
                simulator
                    .click("Lookup Set")
                    .expect("last set is reachable by scrolling");
                authoring_snapshot(
                    &mut simulator,
                    &app.theme.active_theme,
                    "parameter-sets-bottom",
                );
                let messages = simulator.into_messages().collect::<Vec<_>>();
                for message in messages {
                    let _ = app.update(message);
                }
            }
            assert_eq!(
                app.tabs[i]
                    .active_cmd
                    .as_ref()
                    .map(|command| command.name()),
                Some(if matches!(tab, Tab::Parameters | Tab::ParameterSets) {
                    "BPARAMETER"
                } else {
                    "LINE"
                })
            );
        }
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), history);
        assert!(!app.block_edit_dirty(i));
    });
}

#[test]
fn authoring_palettes_constraints_start_the_existing_commands_from_real_rows() {
    with_stack(|| {
        use crate::ui::window::authoring_palettes::Tab;
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let point = authoring_control(&app, Tab::Constraints.widget_id());
        authoring_click(&mut app, point);
        assert_eq!(app.palettes.authoring_palette_tab, Tab::Constraints);
        authoring_capture(&app, Tab::Constraints.widget_id());
        // The palette row is distinct from the ribbon's Coincident button.
        let point = authoring_control(&app, "authoring-tool-CCONSTRAINT");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[app.active_tab]
                .active_cmd
                .as_ref()
                .map(|command| command.name()),
            Some("GCCOINCIDENT")
        );
        let messages = {
            let mut simulator = iced_test::Simulator::with_size(
                iced::Settings::default(),
                VIEW_SIZE,
                app.view_main(),
            );
            simulator.point_at(point);
            simulator.simulate([iced::Event::Mouse(iced::mouse::Event::WheelScrolled {
                delta: iced::mouse::ScrollDelta::Lines { x: 0.0, y: -100.0 },
            })]);
            simulator
                .click(iced_test::core::widget::Id::new(
                    "authoring-tool-DCDIAMETER",
                ))
                .expect("last dimensional constraint is reachable by scrolling");
            authoring_snapshot(
                &mut simulator,
                &app.theme.active_theme,
                "constraints-bottom",
            );
            simulator.into_messages().collect::<Vec<_>>()
        };
        for message in messages {
            let _ = app.update(message);
        }
        assert_eq!(
            app.tabs[app.active_tab]
                .active_cmd
                .as_ref()
                .map(|command| command.name()),
            Some("DCDIAMETER")
        );
        assert!(!app.block_edit_dirty(app.active_tab));
    });
}

#[test]
fn authoring_palettes_selected_page_survives_test_block_and_close_and_ignores_hidden_input() {
    use crate::ui::window::authoring_palettes::Tab;
    let mut app = authoring_app();
    let _ = app.dispatch_command("BAUTHORPALETTE");
    let _ = app.update(Message::BlockWindows(
        BlockWindowsMsg::AuthoringPaletteTabSelected(Tab::ParameterSets),
    ));
    let _ = app.dispatch_command("BTESTBLOCK");
    let _ = app.update(Message::BlockWindows(
        BlockWindowsMsg::AuthoringPaletteTabSelected(Tab::Constraints),
    ));
    assert_eq!(app.palettes.authoring_palette_tab, Tab::ParameterSets);
    let _ = app.dispatch_command("BCLOSETESTBLOCK");
    assert_eq!(app.palettes.authoring_palette_tab, Tab::ParameterSets);
    let _ = app.dispatch_command("BAUTHORPALETTECLOSE");
    let _ = app.update(Message::BlockWindows(
        BlockWindowsMsg::AuthoringPaletteTabSelected(Tab::Actions),
    ));
    assert_eq!(app.palettes.authoring_palette_tab, Tab::ParameterSets);
    let _ = app.dispatch_command("BAUTHORPALETTE");
    assert_eq!(app.palettes.authoring_palette_tab, Tab::ParameterSets);
}

/// Optional rendered evidence when reviewing palette layout changes.
fn authoring_capture(app: &OpenCADStudio, name: &str) {
    if std::env::var_os("OCS_AUTHORING_PALETTE_CAPTURES").is_none() {
        return;
    }
    let mut simulator =
        iced_test::Simulator::with_size(iced::Settings::default(), VIEW_SIZE, app.view_main());
    authoring_snapshot(&mut simulator, &app.theme.active_theme, name);
}

fn authoring_snapshot(
    simulator: &mut iced_test::Simulator<'_, Message>,
    theme: &iced::Theme,
    name: &str,
) {
    let Some(directory) = std::env::var_os("OCS_AUTHORING_PALETTE_CAPTURES") else {
        return;
    };
    let path = std::path::PathBuf::from(directory).join(format!("{name}.png"));
    assert!(simulator
        .snapshot(theme)
        .expect("render palette")
        .matches_image(path)
        .expect("write palette evidence"));
}

#[test]
fn visibility_parameter_placement_starts_from_the_actual_palette_row() {
    with_stack(|| {
        let mut app = authoring_app();
        let _ = app.dispatch_command("BAUTHORPALETTE");
        let before = app.tabs[app.active_tab].scene.session.document.clone();
        let point = authoring_control(&app, "authoring-tool-visibility");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
            "BPARAMETER"
        );
        assert_eq!(app.tabs[app.active_tab].scene.session.document, before);
        let _ = app.update(Message::CommandInput("0.25,0.25,0".into()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        assert!(app
            .visibility_placement_error()
            .unwrap()
            .contains("already"));
        let before = app.tabs[app.active_tab].scene.session.document.clone();
        let _ = app.dispatch_command("LINE");
        let point = authoring_control(&app, "authoring-tool-visibility");
        authoring_click(&mut app, point);
        assert_eq!(
            app.tabs[app.active_tab].active_cmd.as_ref().unwrap().name(),
            "LINE"
        );
        assert_eq!(app.tabs[app.active_tab].scene.session.document, before);
        authoring_capture(&app, "visibility-parameter-placed");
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

/// The manager sits above the authoring palettes on the right edge, as the
/// pane does when the editor opens with both surfaces up. A panel docked last
/// would land below whichever palette got there first.
#[test]
fn the_parameters_manager_docks_above_the_authoring_palettes() {
    let mut app = authoring_app();
    let _ = app.dispatch_command("BAUTHORPALETTE");
    let _ = app.dispatch_command("PARAMETERS");
    let palettes = app
        .dock_ui
        .dock
        .location(crate::ui::dock::PanelId::AuthoringPalettes)
        .expect("the palettes are placed");
    let manager = app
        .dock_ui
        .dock
        .location(crate::ui::dock::PanelId::ParametersManager)
        .expect("the manager is placed");
    assert!(app.panels_shown.show_authoring_palettes && app.panels_shown.show_parameters_manager);
    assert_eq!(
        palettes.0,
        crate::app::config::DockSide::Right,
        "the palettes dock on the right"
    );
    assert_eq!(
        manager.0,
        crate::app::config::DockSide::Right,
        "the manager docks on the right"
    );
    assert!(
        manager.1 < palettes.1,
        "the manager is above the palettes: manager group {}, palettes group {}",
        manager.1,
        palettes.1
    );
}

#[test]
fn parameters_command_reopens_the_manager_in_clean_screen() {
    with_stack(|| authoring_clean_screen("PARAMETERS", "PARAMETERSCLOSE", true));
}

#[test]
fn bparameters_command_reopens_the_manager_in_clean_screen() {
    with_stack(|| authoring_clean_screen("BPARAMETERS", "BPARAMETERSCLOSE", true));
}

#[test]
fn authoring_palette_command_reopens_the_palettes_in_clean_screen() {
    with_stack(|| authoring_clean_screen("BAUTHORPALETTE", "BAUTHORPALETTECLOSE", false));
}

fn authoring_clean_screen(open: &str, close: &str, manager: bool) {
    use crate::app::config::DockSide;
    use crate::ui::dock::{DockMsg, PanelId};
    let (id, label, other, other_open) = if manager {
        (
            PanelId::ParametersManager,
            "PARAMETERS MANAGER",
            PanelId::AuthoringPalettes,
            "BAUTHORPALETTE",
        )
    } else {
        (
            PanelId::AuthoringPalettes,
            "AUTHORING PALETTES",
            PanelId::ParametersManager,
            "PARAMETERS",
        )
    };
    for initially_open in [false, true] {
        let mut app = authoring_app();
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.clone();
        let history = app.tabs[i].history.undo_stack.len();
        let _ = app.dispatch_command(other_open);
        if initially_open {
            let _ = app.dispatch_command(open);
            let _ = app.on_dock(DockMsg::DockTo(id, DockSide::Left));
        }
        let placement = app.dock_ui.dock.location(id);
        assert!(try_find_in_view(&app, "Parametric").is_some());
        let _ = app.update(Message::Panels(PanelsMsg::ToggleCleanScreen));
        assert!(app.clean_screen_saved.clean_screen);
        assert!(try_find_in_view(&app, "Parametric").is_none());
        assert!(!app.dock_panel_visible(id));
        assert!(!app.dock_panel_visible(other));
        assert!(try_find_in_view(&app, label).is_none());

        let _ = app.dispatch_command(open);
        assert!(
            app.dock_panel_visible(id),
            "{open} reopens its pane in clean screen (initially open: {initially_open})"
        );
        assert!(try_find_in_view(&app, label).is_some());
        assert!(
            app.clean_screen_saved.clean_screen,
            "opening a pane keeps clean screen active"
        );
        assert!(try_find_in_view(&app, "Parametric").is_none());
        assert!(!app.dock_panel_visible(other));
        assert!(!app.dock_panel_visible(PanelId::Properties));
        if initially_open {
            assert_eq!(app.dock_ui.dock.location(id), placement);
        } else {
            assert!(app.dock_ui.dock.is_placed(id));
        }
        authoring_capture(&app, &format!("cleanscreen-{open}-{initially_open}"));

        let _ = app.dispatch_command(open);
        assert!(
            !app.dock_panel_visible(id),
            "a visible pane still toggles off"
        );
        let _ = app.dispatch_command(open);
        assert!(app.dock_panel_visible(id));
        let _ = app.dispatch_command(other_open);
        assert!(app.dock_panel_visible(other));
        let _ = app.dispatch_command(close);
        assert!(!app.dock_panel_visible(id));
        assert!(
            app.dock_panel_visible(other),
            "close affects only its own pane"
        );

        let _ = app.update(Message::Panels(PanelsMsg::ToggleCleanScreen));
        assert!(!app.clean_screen_saved.clean_screen);
        assert!(try_find_in_view(&app, "Parametric").is_some());
        assert!(
            !app.dock_panel_visible(id),
            "an explicit close survives clean-screen exit"
        );
        assert!(app.dock_panel_visible(other));
        assert!(app.dock_panel_visible(PanelId::Properties));
        let _ = app.update(Message::Panels(PanelsMsg::ToggleCleanScreen));
        assert!(!app.dock_panel_visible(id));
        assert!(
            !app.dock_panel_visible(other),
            "a new clean-screen session hides reopened panes"
        );
        assert_eq!(app.tabs[i].scene.session.document, before);
        assert_eq!(app.tabs[i].history.undo_stack.len(), history);
        assert!(!app.block_edit_dirty(i));
    }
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

#[cfg(not(target_arch = "wasm32"))]
use crate::app::tool_windows::tests::focus_targets;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::BlockEditMsg;
use crate::ui::messages::BlockWindowsMsg;
use crate::ui::messages::ChromeMsg;
use crate::ui::messages::OsWindowMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::WindowMsg;
use crate::ui::properties::PropMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::window::layers::LayerMsg;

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
    use super::window::{placement_on_screen, unit, SCREEN_IN_POINTS};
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
