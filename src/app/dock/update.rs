//! Dock state changes: drags, hover, open / close, and the queries the view
//! and drop targeting share.

use crate::app::{Message, OpenCADStudio};

/// Pointer travel (px) before pressing a title bar or icon becomes a drag,
/// so a plain click never moves anything.
const DOCK_DRAG_THRESHOLD: f32 = 5.0;

impl OpenCADStudio {
    /// Dock chrome interaction (grab / pin / resize / hover / move) applied to
    /// whichever panel the message names.
    pub(crate) fn on_dock(&mut self, m: crate::ui::dock::DockMsg) -> iced::Task<Message> {
        use crate::ui::dock::{DockDrag, DockMsg};
        match m {
            DockMsg::DockGrab(id) => {
                self.dock_begin(DockDrag::moving(id, None), Some(id));
                #[cfg(not(target_arch = "wasm32"))]
                return self.ask_main_window_at();
            }
            DockMsg::IconPress(id) => {
                self.dock_press_icon(id);
                #[cfg(not(target_arch = "wasm32"))]
                return self.ask_main_window_at();
            }
            DockMsg::GroupGrab(side, gi) => {
                // The strips are rebuilt under the drag's capture layer, so
                // the grip never hears the pointer leave: unlight it now.
                self.dock_ui.dock_grip_hover = None;
                self.dock_ui.dock_grip_lit = None;
                if let Some(&id) = self.dock_group_visible(side, gi).first() {
                    self.dock_begin(DockDrag::moving(id, Some((side, gi))), Some(id));
                }
            }
            DockMsg::ResizeGrab(id) => self.dock_begin(DockDrag::Width(id), Some(id)),
            DockMsg::SplitGrab(side, group, upper, lower) => self.dock_begin(
                DockDrag::Split {
                    side,
                    group,
                    upper,
                    lower,
                },
                None,
            ),
            DockMsg::FloatResizeGrab(panel, edge) => {
                if let Some(f) = self.dock_ui.dock.float_rect(panel) {
                    self.dock_ui.dock.raise_float(panel);
                    self.dock_begin(
                        DockDrag::FloatSize {
                            panel,
                            edge,
                            start: (f.x, f.y, f.w, f.h),
                            origin: None,
                        },
                        None,
                    );
                }
            }
            DockMsg::SplitReset(side, gi) => {
                self.dock_ui.dock.reset_splits(side, gi);
                self.save_config();
            }
            DockMsg::WidthReset(id) => {
                // Only docked pallets have the divider that sends this.
                if let Some((side, gi)) = self.dock_ui.dock.location(id) {
                    self.dock_ui.dock.reset_group_width(side, gi);
                    self.save_config();
                }
            }
            DockMsg::GripHover(..) | DockMsg::GripHoverEnd(..) | DockMsg::GripLit(..) => {
                return self.dock_grip(m)
            }
            DockMsg::FloatRaise(id) => self.dock_ui.dock.raise_float(id),
            DockMsg::PanelPressed(id) => {
                // A pallet in a window of its own gets its keys there.
                if !self.dock_ui.dock.is_separate(id) {
                    self.windows.keyboard_panel = Some(id);
                }
            }
            DockMsg::PanelTab {
                panel,
                forward,
                focus,
            } => return self.on_panel_tab(panel, forward, focus),
            DockMsg::FloatOut(id) => self.dock_float_out(id),
            DockMsg::DockTo(id, side) => return self.dock_to_edge(id, side),
            #[cfg(not(target_arch = "wasm32"))]
            DockMsg::Detach(id) => {
                let _ = self.detach_panel(id);
            }
            #[cfg(target_arch = "wasm32")]
            DockMsg::Detach(_) => {}
            DockMsg::FloatMenu(_)
            | DockMsg::FloatBarPointer(_)
            | DockMsg::FloatDockingToggle(_)
            | DockMsg::EdgeMenu(_)
            | DockMsg::EdgeMenuAtPointer(_)
            | DockMsg::StripPointer(_)
            | DockMsg::StripScroll(..)
            | DockMsg::StripNames(_)
            | DockMsg::EdgeMenuToggle(..)
            | DockMsg::AutoCollapseToggle(_) => return self.dock_menu(m),
            DockMsg::Close(crate::ui::dock::PanelId::TraverseEditor) => return self.close_traverse_editor(),
            DockMsg::Close(crate::ui::dock::PanelId::ParcelLayoutTools) => return self.close_parcel_layout(),
            DockMsg::Close(crate::ui::dock::PanelId::GradingTools) => return self.close_grading_tools(),
            DockMsg::Close(id) => return self.dock_set_open(id, false),
            DockMsg::TitleHover(_)
            | DockMsg::TitleHoverEnd(_)
            | DockMsg::Hover(_)
            | DockMsg::HoverEnd(_)
            | DockMsg::HoverExit
            | DockMsg::HoverStay
            | DockMsg::HoverSettled(_) => return self.dock_hover(m),
            // A pallet window's drag has its own pointer feed.
            DockMsg::DragMove(_) if self.dock_ui.dock_drag.is_some_and(|d| d.own_window().is_some()) => {}
            DockMsg::DragMove(point) => {
                self.dock_drag_over(None);
                self.dock_drag_move(point);
            }
            DockMsg::DragMoveIn(window, point) => {
                self.dock_drag_over(Some(window));
                self.dock_drag_move(point);
            }
            DockMsg::DragRelease => {
                // A pallet's window of its own (also one just torn out of
                // the main window) lands its own way.
                #[cfg(not(target_arch = "wasm32"))]
                if let Some(window) = self.dock_ui.dock_drag.and_then(|d| d.own_window()) {
                    return self.dock_window_drag_release(window);
                }
                self.dock_drag_release();
            }
            #[cfg(not(target_arch = "wasm32"))]
            m @ (DockMsg::WindowBarPress(_)
            | DockMsg::WindowBarDoubleClick(_)
            | DockMsg::WindowMenu(_)
            | DockMsg::WindowResize(..)
            | DockMsg::WindowPointer(..)
            | DockMsg::WindowRelease(_)
            | DockMsg::WindowAt(..)
            | DockMsg::WorkspaceOrigin(_)
            | DockMsg::WindowHover(..)
            | DockMsg::WindowFoldSettled(..)
            | DockMsg::DragCancel
            | DockMsg::SystemMoveStarted(_)) => return self.on_pallet_window(m),
            #[cfg(target_arch = "wasm32")]
            DockMsg::WindowBarPress(_)
            | DockMsg::WindowBarDoubleClick(_)
            | DockMsg::WindowMenu(_)
            | DockMsg::WindowResize(..)
            | DockMsg::WindowPointer(..)
            | DockMsg::WindowRelease(_)
            | DockMsg::WindowAt(..)
            | DockMsg::WorkspaceOrigin(_)
            | DockMsg::WindowHover(..)
            | DockMsg::WindowFoldSettled(..)
            | DockMsg::DragCancel
            | DockMsg::SystemMoveStarted(_) => {}
        }
        iced::Task::none()
    }

    /// A press on the strip icon of `id`.
    fn dock_press_icon(&mut self, id: crate::ui::dock::PanelId) {
        use crate::ui::dock::DockDrag;
        // An icon press shows the icon's group and may also start
        // dragging the pallet; a plain click never passes the drag
        // threshold. On an edge that does not auto-hide, a press on
        // a folded edge unfolds it, and a click on the icon of the
        // group it shows folds it (on release, if it was no drag).
        let mut changed = false;
        self.dock_ui.dock_fold_on_release = None;
        if let Some((side, gi)) = self.dock_ui.dock.location(id) {
            if !self.dock_ui.dock.edge_auto_hide(side) {
                if self.dock_ui.dock.folded(side) {
                    changed = self.dock_ui.dock.set_folded(side, false);
                } else if self.dock_shown_group(side) == Some(gi) {
                    self.dock_ui.dock_fold_on_release = Some(side);
                }
            }
        }
        if self.dock_ui.dock.show_group_of(id) || changed {
            self.save_config();
        }
        self.dock_begin(DockDrag::moving(id, None), Some(id));
    }

    /// The pointer over a group grip, which lights after a short rest.
    fn dock_grip(&mut self, m: crate::ui::dock::DockMsg) -> iced::Task<Message> {
        use crate::ui::dock::DockMsg;
        match m {
            DockMsg::GripHover(side, gi) => {
                self.dock_ui.dock_grip_hover = Some((side, gi));
                self.dock_ui.dock_grip_gen = self.dock_ui.dock_grip_gen.wrapping_add(1);
                let gen = self.dock_ui.dock_grip_gen;
                return iced::Task::perform(
                    crate::app::update::rest(crate::ui::dock::GRIP_LIT_DELAY),
                    move |()| Message::Dock(crate::ui::dock::DockMsg::GripLit(side, gi, gen)),
                );
            }
            DockMsg::GripHoverEnd(side, gi) => {
                if self.dock_ui.dock_grip_hover == Some((side, gi)) {
                    self.dock_ui.dock_grip_hover = None;
                    self.dock_ui.dock_grip_lit = None;
                }
            }
            DockMsg::GripLit(side, gi, gen)
                if gen == self.dock_ui.dock_grip_gen && self.dock_ui.dock_grip_hover == Some((side, gi)) => {
                self.dock_ui.dock_grip_lit = Some((side, gi));
            }
            _ => {}
        }
        iced::Task::none()
    }

    /// Undock `id` and float it.
    fn dock_float_out(&mut self, id: crate::ui::dock::PanelId) {
        use crate::app::config::DockSide;
        use crate::ui::dock::FloatPanel;
        // Float beside the edge it was docked on, near the top, with
        // its title bar on that side.
        let (ww, _) = self.dock_workspace_size();
        let (w, h) = self.dock_float_size(id);
        let bar = self.dock_ui.dock.location(id).map_or(DockSide::Left, |(s, _)| s);
        let strip = self.dock_strip_width(bar);
        let x = match bar {
            DockSide::Right => {
                ww - strip - self.dock_column_width(DockSide::Right) - w - 60.0
            }
            DockSide::Left => strip + self.dock_column_width(DockSide::Left) + 40.0,
        };
        self.dock_ui.dock_drag = None;
        let rect = FloatPanel {
            bar,
            ..FloatPanel::new(id, x.max(0.0), 40.0, w, h)
        };
        if self.dock_ui.dock.float(rect) {
            self.save_config();
        }
    }

    /// Dock `id` as a new group of the `side` edge.
    fn dock_to_edge(
        &mut self,
        id: crate::ui::dock::PanelId,
        side: crate::app::config::DockSide,
    ) -> iced::Task<Message> {
        self.dock_ui.dock_drag = None;
        self.dock_ui.dock_float_menu = None;
        self.dock_clear_hover();
        // From a pallet window's menu: the window closes as the
        // update settles, and the main window gets the focus.
        let separate = self.dock_ui.dock.detached.remove(&id).is_some();
        if self.dock_ui.dock.dock(id, side, usize::MAX) {
            self.save_config();
        }
        #[cfg(not(target_arch = "wasm32"))]
        if separate {
            self.dock_ui.dock_window_menu = None;
            self.dock_reveal(id);
            return self.focus_main_window();
        }
        #[cfg(target_arch = "wasm32")]
        let _ = separate;
        iced::Task::none()
    }

    /// The menus of the edges and of the floating pallets, with what the
    /// pointer reports to place them.
    fn dock_menu(&mut self, m: crate::ui::dock::DockMsg) -> iced::Task<Message> {
        use crate::ui::dock::DockMsg;
        match m {
            DockMsg::FloatMenu(id) => {
                self.dock_ui.dock_float_menu = id;
                self.dock_ui.dock_float_menu_at = self.dock_ui.dock_float_pointer;
                if let Some(id) = id {
                    self.dock_ui.dock.raise_float(id);
                }
            }
            DockMsg::FloatBarPointer(p) => self.dock_ui.dock_float_pointer = p,
            DockMsg::FloatDockingToggle(id) => {
                self.dock_ui.dock_float_menu = None;
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.dock_ui.dock_window_menu = None;
                }
                self.dock_ui.dock.toggle_docking(id);
                self.save_config();
            }
            DockMsg::EdgeMenu(side) => {
                self.dock_ui.dock_edge_menu = side;
                self.dock_ui.dock_edge_menu_y = None;
            }
            DockMsg::EdgeMenuAtPointer(side) => {
                self.dock_ui.dock_edge_menu = Some(side);
                self.dock_ui.dock_edge_menu_y = Some(self.dock_ui.dock_strip_pointer_y);
            }
            DockMsg::StripPointer(p) => self.dock_ui.dock_strip_pointer_y = p.y,
            DockMsg::StripScroll(side, y) => match side {
                crate::app::config::DockSide::Left => self.dock_ui.dock_strip_scroll.0 = y,
                crate::app::config::DockSide::Right => self.dock_ui.dock_strip_scroll.1 = y,
            },
            DockMsg::StripNames(names) => {
                self.dock_ui.dock_edge_menu = None;
                self.dock_ui.dock.strip_names = names;
                self.save_config();
            }
            DockMsg::EdgeMenuToggle(side, id) => {
                // Checked = open and docked on this edge: unchecking hides it.
                // Anything else (closed, floating, on the other edge) moves
                // here and opens, in its own group here if it has one, else
                // as a new group. The menu stays for the next pick, where it is:
                // a new group moves the + down, and the rows would go with it.
                // Called from the dock, a pallet in a window of its own comes
                // back as a pallet.
                let plus_top = self.dock_strip_layout(side).1;
                self.dock_ui.dock_edge_menu_y.get_or_insert(plus_top);
                self.dock_ui.dock.detached.remove(&id);
                let here = self.dock_ui.dock.location(id).map(|(s, _)| s) == Some(side);
                if !here {
                    self.dock_ui.dock.dock(id, side, usize::MAX);
                } else if self.dock_panel_visible(id) {
                    let task = self.dock_set_open(id, false);
                    self.save_config();
                    return task;
                }
                let task = self.dock_set_open(id, true);
                self.save_config();
                return task;
            }
            DockMsg::AutoCollapseToggle(id) => {
                // Docked: auto-hide for the whole edge; floating: this pallet.
                let on = self.dock_ui.dock.toggle_auto_hide(id);
                if on {
                    self.dock_ui.dock_peek = None;
                }
                self.save_config();
                // A pallet window folded to its title bar opens again.
                #[cfg(not(target_arch = "wasm32"))]
                if !on {
                    return self.unfold_pallet_windows(id);
                }
            }
            _ => {}
        }
        iced::Task::none()
    }

    /// Pointer entering / leaving strip icons, edge columns and floating
    /// frames, and the delayed auto-hide reveal / hide that follows.
    fn dock_hover(&mut self, m: crate::ui::dock::DockMsg) -> iced::Task<Message> {
        use crate::ui::dock::{DockMsg, HoverPending};
        match m {
            DockMsg::TitleHover(id) => self.dock_ui.dock_title_hover = Some(id),
            DockMsg::TitleHoverEnd(id) => {
                if self.dock_ui.dock_title_hover == Some(id) {
                    self.dock_ui.dock_title_hover = None;
                }
            }
            DockMsg::Hover(id) => {
                self.dock_ui.dock_icon_hover = Some(id);
                // Only an auto-hiding edge (or floating pallet) reacts to
                // hover: after a short rest it reveals the hovered pallet's
                // group. Otherwise groups switch on click. Ignored mid-drag,
                // when the pointer is over the preview rather than the strip.
                if self.dock_ui.dock_drag.is_none() && self.dock_ui.dock.auto_hides(id) {
                    if self.dock_ui.dock_peek == Some(id) {
                        self.dock_hover_cancel();
                    } else {
                        return self.dock_hover_arm(HoverPending::Reveal(id));
                    }
                }
            }
            DockMsg::HoverEnd(id) => {
                if self.dock_ui.dock_icon_hover == Some(id) {
                    self.dock_ui.dock_icon_hover = None;
                }
            }
            DockMsg::HoverExit => {
                if self.dock_ui.dock_drag.is_none()
                    && self.dock_ui.dock_peek.is_some_and(|id| self.dock_ui.dock.auto_hides(id))
                {
                    return self.dock_hover_arm(HoverPending::Hide);
                }
                // Left before a pending reveal ran out: it never happens.
                self.dock_hover_cancel();
            }
            DockMsg::HoverStay => {
                if self.dock_ui.dock_hover_pending == Some(HoverPending::Hide) {
                    self.dock_hover_cancel();
                }
            }
            DockMsg::HoverSettled(gen)
                if gen == self.dock_ui.dock_hover_gen && self.dock_ui.dock_drag.is_none() => {
                match self.dock_ui.dock_hover_pending.take() {
                    Some(HoverPending::Reveal(id)) if self.dock_ui.dock.auto_hides(id) => {
                        self.dock_reveal(id)
                    }
                    Some(HoverPending::Hide)
                        if self.dock_ui.dock_peek.is_some_and(|id| self.dock_ui.dock.auto_hides(id)) =>
                    {
                        // The edge's hover zone keeps a dropdown inside
                        // it from reading as a leave; a colour popup can
                        // still reach past it (or be the Select Color
                        // window). Keep the panel out until it closes, so
                        // a pick can still land; then hide unless the
                        // pointer is back (its re-entry cancels this).
                        if self.dock_popup_open() {
                            return self.dock_hover_arm(HoverPending::Hide);
                        }
                        self.dock_ui.dock_peek = None;
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        iced::Task::none()
    }

    /// Forget which strip cell and group grip are hovered, after the strips
    /// were rebuilt without the pointer leaving them.
    pub(super) fn dock_clear_hover(&mut self) {
        self.dock_ui.dock_icon_hover = None;
        self.dock_ui.dock_grip_hover = None;
        self.dock_ui.dock_grip_lit = None;
    }

    /// The pointer moved over `window` (`None`: the main window). Points of
    /// two windows have different origins, so moving from one into the other
    /// starts the drag's deltas afresh instead of jumping by the windows'
    /// offset.
    fn dock_drag_over(&mut self, window: Option<iced::window::Id>) {
        if self.dock_ui.dock_drag_window != window {
            self.dock_ui.dock_drag_window = window;
            self.dock_ui.dock_drag_last = None;
        }
    }

    /// Pointer released: land what was dragged and save a changed layout.
    pub(super) fn dock_drag_release(&mut self) {
        use crate::ui::dock::{DockDrag, DropTarget, FloatPanel};
        // A real drag rebuilds the strips under the drag's capture layer,
        // so no cell ever hears the pointer leave: drop the hover marks,
        // or a cell stays lit as if hovered. A plain click keeps them.
        let dragged = self
            .dock_ui.dock_drag
            .and_then(|d| d.movement())
            .is_some_and(|(_, _, target)| target.is_some());
        if dragged {
            self.dock_clear_hover();
        }
        let mut changed = false;
        // A plain click on the icon of the group its edge shows: fold the
        // edge.
        if let Some(side) = self.dock_ui.dock_fold_on_release.take() {
            if !dragged && matches!(self.dock_ui.dock_drag, Some(DockDrag::Move { group: None, .. })) {
                changed |= self.dock_ui.dock.set_folded(side, true);
            }
        }
        match self.dock_ui.dock_drag.take() {
            Some(DockDrag::Move {
                group: Some((side, gi)),
                target: Some(DropTarget::Edge { side: to, index }),
                ..
            }) => changed = self.dock_ui.dock.move_group(side, gi, to, index),
            Some(DockDrag::Move {
                panel,
                group: None,
                target: Some(target),
                ..
            }) => {
                changed = match target {
                    DropTarget::Edge { side, index } => self.dock_ui.dock.dock(panel, side, index),
                    DropTarget::Join { side, group, index } => {
                        self.dock_ui.dock.join_group(panel, side, group, index)
                    }
                    DropTarget::Float { x, y, bar } => {
                        let (w, h) = self.dock_float_size(panel);
                        self.dock_ui.dock.float(FloatPanel {
                            bar,
                            ..FloatPanel::new(panel, x, y, w, h)
                        })
                    }
                };
            }
            Some(
                DockDrag::Move { .. }
                | DockDrag::LayerColumn(_)
                | DockDrag::WalkColumn(_)
                | DockDrag::Rollover,
            )
            | None => {}
            Some(
                DockDrag::Width(_)
                | DockDrag::Split { .. }
                | DockDrag::FloatSize { .. }
                | DockDrag::QuickProperties,
            ) => {
                changed = true;
            }
        }
        if changed {
            self.save_config();
        }
        self.dock_ui.dock_drag_last = None;
        self.dock_ui.dock_drag_window = None;
        self.xref_ui.xref_col_drag = None;
        self.xref_ui.xref_col_last = None;
        self.xref_ui.xref_split_drag = false;
    }

    /// Pointer motion while something in the dock is dragged.
    fn dock_drag_move(&mut self, point: iced::Point) {
        // NOTE: xref column drags intentionally do NOT ride this path: its
        // points live in workspace space while the header tracker reports
        // header-local points, and mixing the two produced a one-time jump
        // plus a stuck drag. Column moves arrive via |v0| Message::Xref(XrefMsg::ColMove(v0))
        // only.
        use crate::app::config::DockSide;
        use crate::ui::dock::DockDrag;
        let last = self.dock_ui.dock_drag_last.replace(point);
        let Some(drag) = self.dock_ui.dock_drag else {
            return;
        };
        match drag {
            DockDrag::Move { .. } => self.dock_drag_pallet(drag, point),
            DockDrag::Split {
                side,
                group,
                upper,
                lower,
            } => {
                let Some(last) = last else { return };
                let Some(weights) = self.dock_ui.dock.groups(side).get(group).map(|g| &g.weights) else {
                    return;
                };
                let (_, avail) = self.dock_workspace_size();
                let total: f32 = self
                    .dock_slot_spans(side)
                    .iter()
                    .filter_map(|(i, _, _)| weights.get(*i))
                    .sum();
                if avail > 0.0 && total > 0.0 {
                    let per_px = total / avail;
                    self.dock_ui.dock.shift_split(
                        side,
                        group,
                        upper,
                        lower,
                        (point.y - last.y) * per_px,
                        crate::ui::dock::GROUP_MIN_H * per_px,
                    );
                }
            }
            DockDrag::FloatSize {
                panel,
                edge,
                start,
                origin,
            } => {
                let origin = origin.unwrap_or(point);
                self.dock_ui.dock_drag = Some(DockDrag::FloatSize {
                    panel,
                    edge,
                    start,
                    origin: Some(origin),
                });
                self.dock_ui.dock
                    .resize_float(panel, edge, start, point.x - origin.x, point.y - origin.y);
            }
            DockDrag::QuickProperties => {
                let Some(last) = last else { return };
                let pos = self.quick_properties_pos + (point - last);
                self.quick_properties_pos = iced::Point::new(pos.x.max(0.0), pos.y.max(0.0));
            }
            DockDrag::Rollover => {
                let Some(last) = last else { return };
                self.rollover.move_by(point - last);
            }
            DockDrag::LayerColumn(col) => {
                let Some(last) = last else { return };
                let dx = point.x - last.x;
                match col {
                    None => {
                        self.layer_manager.layer_name_col_w = (self.layer_manager.layer_name_col_w + dx).clamp(60.0, 640.0);
                    }
                    Some(col) => {
                        let w = crate::ui::window::layers::column_width(&self.layer_manager.layer_col_w, col);
                        self.layer_manager.layer_col_w.insert(
                            col,
                            (w + dx).clamp(crate::ui::window::layers::COL_MIN_W, 640.0),
                        );
                    }
                }
            }
            DockDrag::WalkColumn(i) => {
                let Some(last) = last else { return };
                if let Some(w) = self.layer_manager.layer_walk_col_w.get_mut(i) {
                    *w = (*w + point.x - last.x)
                        .clamp(crate::ui::window::layer_walk::COL_MIN_W, 640.0);
                }
            }
            DockDrag::Width(id) => {
                let Some(last) = last else { return };
                // The divider sizes the docked pallet's group.
                if let Some((side, gi)) = self.dock_ui.dock.location(id) {
                    let dx = point.x - last.x;
                    let delta = if side == DockSide::Left { dx } else { -dx };
                    let cur = self.dock_group_width(side, gi) + delta;
                    self.dock_ui.dock.set_group_width(side, gi, cur);
                }
            }
        }
    }

    /// The pointer moved with a pallet, or a group of them, held by the title
    /// bar or the icon.
    fn dock_drag_pallet(&mut self, drag: crate::ui::dock::DockDrag, point: iced::Point) {
        use crate::app::config::DockSide;
        use crate::ui::dock::{DockDrag, DropTarget};
        let DockDrag::Move {
            panel,
            group,
            origin,
            target,
            grab,
            bar,
            source,
        } = drag
        else {
            return;
        };
        let origin = origin.unwrap_or(point);
        let moved = (point.x - origin.x).hypot(point.y - origin.y);
        let started = target.is_some() || moved >= DOCK_DRAG_THRESHOLD;
        // Hold a floating panel where it was grabbed; a docked one by
        // its title bar. Its title bar starts on the side it floats
        // with, or the side it was docked on.
        let (grab, bar) = if target.is_none() && started {
            // The title bar under the pointer stops counting as
            // hovered: its buttons must not ride along.
            self.dock_ui.dock_title_hover = None;
            match self.dock_ui.dock.float_rect(panel) {
                Some(f) => (iced::Vector::new(origin.x - f.x, origin.y - f.y), f.bar),
                None => {
                    let side =
                        self.dock_ui.dock.location(panel).map_or(DockSide::Left, |(s, _)| s);
                    (self.dock_docked_grab(panel, side, origin), side)
                }
            }
        } else {
            (grab, bar)
        };
        let target = if started {
            // A floating panel that may not dock only floats.
            // Ctrl held, or docking off for the pallet: it only
            // floats.
            let found = if self.dock_ui.dock.docking(panel) && !self.keys.ctrl_down {
                self.dock_drop_target(panel, point, grab, bar)
            } else {
                self.dock_float_target(panel, point, grab, bar)
            };
            // A whole group only moves between group positions: it
            // cannot join another group or float.
            match (group, found) {
                (Some(_), found @ DropTarget::Edge { .. }) | (None, found) => Some(found),
                (Some(_), _) => None,
            }
        } else {
            target
        };
        // The bar keeps the side it lands on: where a drop preview
        // shows on an edge, or where the floating frame touched one.
        let bar = match target {
            Some(
                DropTarget::Edge { side, .. }
                | DropTarget::Join { side, .. }
                | DropTarget::Float { bar: side, .. },
            ) => side,
            None => bar,
        };
        self.dock_ui.dock_drag = Some(DockDrag::Move {
            panel,
            group,
            origin: Some(origin),
            target,
            grab,
            bar,
            source,
        });
    }

    /// Start `drag`, peeking `peek` (a pallet being dragged or resized stays
    /// shown on an auto-hiding edge).
    fn dock_begin(
        &mut self,
        drag: crate::ui::dock::DockDrag,
        peek: Option<crate::ui::dock::PanelId>,
    ) {
        if let crate::ui::dock::DockDrag::Move { panel, .. } = drag {
            self.dock_ui.dock.raise_float(panel);
        }
        self.dock_ui.dock_drag = Some(drag);
        self.dock_ui.dock_drag_last = None;
        // Whatever an earlier drag left to undo.
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.dock_ui.dock_tear_undo = None;
        }
        self.dock_ui.dock_edge_menu = None;
        self.dock_ui.dock_float_menu = None;
        if peek.is_some() {
            self.dock_ui.dock_peek = peek;
        }
    }

    /// Arm a delayed reveal or hide; it applies when its timer reports back
    /// unless a newer hover superseded it.
    fn dock_hover_arm(&mut self, target: crate::ui::dock::HoverPending) -> iced::Task<Message> {
        self.dock_ui.dock_hover_gen = self.dock_ui.dock_hover_gen.wrapping_add(1);
        self.dock_ui.dock_hover_pending = Some(target);
        let gen = self.dock_ui.dock_hover_gen;
        iced::Task::perform(
            crate::app::update::rest(crate::ui::dock::DOCK_HOVER_DELAY),
            move |()| Message::Dock(crate::ui::dock::DockMsg::HoverSettled(gen)),
        )
    }

    /// Whether a popup a pallet opened is showing: a colour dropdown in the
    /// Layer Manager or Properties, one of the Properties lists, or the
    /// Select Color window.
    pub(super) fn dock_popup_open(&self) -> bool {
        let tab = &self.tabs[self.active_tab];
        tab.layers.color_picker_row.is_some()
            || tab.properties.color_picker_open
            || tab.properties.bg_color_picker_open
            || tab.properties.open_color_field.is_some()
            || tab.properties.hatch_pattern_picker_open
            || tab.properties.edit_choice_open.is_some()
            || tab.properties.open_block_picker.is_some()
            || tab.properties.open_choice.is_some()
            || self.colors.color_picker.is_some()
    }

    /// Drop any pending delayed reveal / hide.
    fn dock_hover_cancel(&mut self) {
        self.dock_ui.dock_hover_gen = self.dock_ui.dock_hover_gen.wrapping_add(1);
        self.dock_ui.dock_hover_pending = None;
    }

    /// Bring `id` into view: show its group on its edge and, where it
    /// auto-hides, keep it revealed until the pointer leaves.
    pub(crate) fn dock_reveal(&mut self, id: crate::ui::dock::PanelId) {
        self.dock_ui.dock.show_group_of(id);
        self.dock_ui.dock_peek = Some(id);
        if let Some((side, _)) = self.dock_ui.dock.location(id) {
            if self.dock_ui.dock.set_folded(side, false) {
                self.save_config();
            }
        }
    }

    /// Open or close pallet `id`, running its usual open path (refreshes,
    /// ribbon highlight) or close path. An opened pallet is revealed where
    /// the layout has it.
    pub(crate) fn dock_set_open(
        &mut self,
        id: crate::ui::dock::PanelId,
        open: bool,
    ) -> iced::Task<Message> {
        use crate::ui::dock::{DockDrag, PanelId};
        let mut task = iced::Task::none();
        if open
            && matches!(id, PanelId::AuthoringPalettes | PanelId::ParametersManager)
            && self.tabs[self.active_tab]
                .active_block_edit_session()
                .is_none()
        {
            let tool = if id == PanelId::ParametersManager {
                "Open the Block Editor to use the Parameters Manager."
            } else {
                "Open the Block Editor to use Authoring Palettes."
            };
            self.command_line.push_error(crate::t!(tool).as_ref());
            return task;
        }
        if open {
            if !self.dock_panel_visible(id) {
                task = self.dock_panel_opened(id);
                if id == PanelId::Layers {
                    return task;
                }
            }
            if self.clean_screen_saved.clean_screen {
                match id {
                    PanelId::ParametersManager => self.clean_screen_saved.clean_screen_parameters_manager = true,
                    PanelId::AuthoringPalettes => self.clean_screen_saved.clean_screen_authoring_palettes = true,
                    PanelId::ToolPalettes => self.clean_screen_saved.clean_screen_tool_palettes = true,
                    _ => {}
                }
            }
            self.dock_reveal(id);
            return task;
        }
        self.dock_panel_closed(id);
        self.dock_unpeek(id);
        // A closed pallet cannot stay held by the pointer.
        let held = match self.dock_ui.dock_drag {
            Some(DockDrag::Move { panel, .. } | DockDrag::Width(panel)) => panel == id,
            _ => false,
        };
        if held {
            self.dock_ui.dock_drag = None;
        }
        task
    }

    /// Take pallet `id` down: its flag, what it held and its ribbon button.
    fn dock_panel_closed(&mut self, id: crate::ui::dock::PanelId) {
        use crate::ui::dock::PanelId;
        match id {
            PanelId::BlockPalette => {
                self.panels_shown.show_block_palette = false;
                self.block_dialogs.block_palette.placing = None;
            }
            PanelId::AuthoringPalettes => {
                self.clean_screen_saved.clean_screen_authoring_palettes = false;
                self.panels_shown.show_authoring_palettes = false;
            }
            PanelId::ToolPalettes => {
                self.clean_screen_saved.clean_screen_tool_palettes = false;
                self.panels_shown.show_tool_palettes = false;
                self.tool_ui.tool_palettes.placing = None;
                self.ribbon.show_tool_palettes = false;
                self.save_config();
            }
            PanelId::ParametersManager => {
                self.clean_screen_saved.clean_screen_parameters_manager = false;
                // Closing the pane moves the click off an open cell, which is how
                // every other route out of a cell applies what was typed. A cell
                // left on another definition is not this pane's to apply, so it
                // goes with the pane instead of printing a refusal.
                let i = self.active_tab;
                let cell_of_this_session = self.tabs[i]
                    .parameters_panel
                    .editing
                    .as_ref()
                    .is_some_and(|edit| {
                        self.tabs[i]
                            .active_block_edit_session()
                            .is_some_and(|session| session.br_handle == edit.definition)
                    });
                if cell_of_this_session {
                    let _ = self.commit_parameters_manager(false);
                }
                self.panels_shown.show_parameters_manager = false;
                // The column choice is the pane's own setting, not the
                // transient state of this opening: it survives the close.
                let columns = self.tabs[i].parameters_panel.columns;
                self.tabs[i].parameters_panel = crate::ui::window::parameters_manager::Panel {
                    columns,
                    ..Default::default()
                };
            }
            PanelId::ExternalReferences => self.panels_shown.show_external_references = false,
            PanelId::Browser => self.panels_shown.show_browser = false,
            PanelId::NodeGraph => self.panels_shown.show_node_graph = false,
            PanelId::PointCloudManager => self.palettes.pc_manager.show = false,
            PanelId::Count => {
                self.palettes.count_palette.show = false;
                self.ribbon.set_count_palette(false);
            }
            // As GEOMETRYCLEANUPCLOSE: a scan that runs stops, and review mode
            // ends.
            PanelId::GeometryCleanup => self.set_geometry_cleanup(false),
            PanelId::QuickProfile => self.quick_profile_closed(),
            PanelId::CloudAlign => self.cloud_align_closed(),
            PanelId::CloudAdjust => self.cloud_adjust_closed(),
            PanelId::CloudCompare => self.cloud_compare_closed(),
            PanelId::CloudWeed => self.cloud_weed_closed(),
            PanelId::SurfaceExplorer => self.palettes.surface_explorer.show = false,
            PanelId::NamedSelections => {
                self.palettes.named_selections.show = false;
                self.palettes.named_selections.close_boxes();
                self.apply_named_selection_reveal();
            }
            PanelId::Keynotes => {
                self.palettes.keynotes.show = false;
                self.palettes.keynotes.edit = None;
            }
            PanelId::BricscadVisibility => {
                self.palettes.bricscad_visibility.show = false;
                self.apply_named_selection_reveal();
            }
            PanelId::SheetSetManager => {
                self.sheet_sets.sheet_set.show = false;
                self.ribbon.set_sheet_set(false);
            }
            PanelId::Files => {
                self.palettes.files_palette.show = false;
                self.persist_settings_if_changed();
            }
            PanelId::Properties => {
                self.panels_shown.show_properties = false;
                self.ribbon.set_properties(false);
                // A hidden panel must not leave its list behind to keep the
                // keyboard guard swallowing keys.
                self.tabs[self.active_tab].properties.open_block_picker = None;
                self.tabs[self.active_tab].properties.open_choice = None;
            }
            PanelId::Layers => {
                self.clean_screen_saved.clean_screen_layers = false;
                self.panels_shown.show_layers = false;
                self.ribbon.deactivate_tool_if("LAYERS");
                self.save_config();
            }
            PanelId::Laywalk => self.close_layer_walk(false),
            PanelId::QuickCalc => self.palettes.quick_calc.show = false,
            PanelId::DesignCenter => self.dialogs.design_center = None,
            PanelId::Assistant => self.palettes.assistant.show = false,
            PanelId::CreatePoints => self.palettes.points_menu.open = false,
            PanelId::TraverseEditor => self.palettes.traverse.open = false,
            PanelId::ParcelLayoutTools => self.palettes.parcel_layout.open = false,
            PanelId::ParcelLayoutParameters => self.palettes.parcel_layout.parameters_open = false,
            PanelId::GradingTools => self.dialogs.grading_dialogs.tools.open = false,
            PanelId::GradingVolumeTools => self.dialogs.grading_dialogs.volume.open = false,
            PanelId::GradingEditor => {
                self.dialogs.grading_dialogs.editor.open = false;
                self.grading_editor_closed(id);
            }
            PanelId::GradingElevationEditor => {
                self.dialogs.grading_dialogs.elevations.open = false;
                self.grading_editor_closed(id);
                self.elevation_marks();
            }
            PanelId::CommandHistory => {
                self.panels_shown.show_command_history = false;
                self.save_config();
            }
            PanelId::GraphicAttributes => {
                self.panels_shown.show_graphic_attributes = false;
                self.ribbon.set_graphic_attributes(false);
                self.palettes.graphic_attributes.close_popups();
                self.save_config();
            }
            PanelId::Plugin(num) => {
                if let Some(panel_id) = self.plugins.plugin_panel_by_num.get(&num) {
                    if let Some(panel) = self.plugin_panels.get_mut(panel_id) {
                        panel.visible = false;
                    }
                }
            }
        }
    }

    /// Show pallet `id`: its flag, its content and its ribbon button.
    fn dock_panel_opened(&mut self, id: crate::ui::dock::PanelId) -> iced::Task<Message> {
        use crate::ui::dock::PanelId;
        match id {
            PanelId::Properties => {
                self.panels_shown.show_properties = true;
                self.ribbon.set_properties(true);
            }
            PanelId::GraphicAttributes => {
                self.panels_shown.show_graphic_attributes = true;
                self.ribbon.set_graphic_attributes(true);
                self.save_config();
            }
            PanelId::BlockPalette => return self.open_blocks_palette(None),
            PanelId::ParametersManager => {
                self.panels_shown.show_parameters_manager = true;
                self.dock_open_above_palettes(id);
                self.save_config();
            }
            PanelId::AuthoringPalettes => {
                self.panels_shown.show_authoring_palettes = true;
                self.dock_open_at_default(id);
                self.save_config();
            }
            PanelId::ToolPalettes => {
                self.panels_shown.show_tool_palettes = true;
                self.refresh_tool_palettes();
                self.dock_open_at_default(id);
                self.ribbon.show_tool_palettes = !self.tabs[self.active_tab].is_start;
                self.save_config();
            }
            PanelId::ExternalReferences => {
                self.panels_shown.show_external_references = true;
                self.refresh_xref_manager();
            }
            PanelId::Browser => self.panels_shown.show_browser = true,
            PanelId::NodeGraph => {
                return self.on_graph(crate::ui::node_graph::GraphMsg::Toggle);
            }
            PanelId::PointCloudManager => self.palettes.pc_manager.show = true,
            PanelId::Count => self.set_count_palette(true),
            PanelId::GeometryCleanup => self.palettes.geometry_cleanup.show = true,
            PanelId::QuickProfile => self.palettes.quick_profile.show = true,
            PanelId::CloudAlign => return self.dispatch_command("POINTCLOUDALIGN"),
            PanelId::CloudAdjust => return self.dispatch_command("POINTCLOUDADJUST"),
            PanelId::CloudCompare => return self.dispatch_command("POINTCLOUDCOMPARE"),
            PanelId::CloudWeed => return self.dispatch_command("POINTCLOUDWEED"),
            PanelId::SurfaceExplorer => self.palettes.surface_explorer.show = true,
            PanelId::NamedSelections => {
                if !self.palettes.named_selections.show {
                    self.palettes.named_selections.show_hidden = false;
                }
                self.palettes.named_selections.show = true;
            }
            PanelId::Keynotes => self.palettes.keynotes.show = true,
            PanelId::BricscadVisibility => self.set_bricscad_visibility_panel(true),
            PanelId::SheetSetManager => self.show_sheet_set_manager(true),
            PanelId::Files => self.set_files_palette(true),
            PanelId::Layers => self.open_layers_pallet(),
            // The walk session is the pallet's state, so opening from
            // a collapsed tab starts a walk exactly like LAYWALK does.
            PanelId::Laywalk => {
                if self.tabs[self.active_tab].layer_walk.is_none() {
                    self.open_layer_walk();
                }
            }
            PanelId::QuickCalc => self.palettes.quick_calc.show = true,
            PanelId::DesignCenter => {
                if self.dialogs.design_center.is_none() {
                    self.open_design_center();
                }
            }
            PanelId::Assistant => self.palettes.assistant.opened(),
            PanelId::CreatePoints => self.palettes.points_menu.open = true,
            PanelId::TraverseEditor => self.palettes.traverse.open = true,
            PanelId::ParcelLayoutTools => self.palettes.parcel_layout.open = true,
            PanelId::ParcelLayoutParameters => self.palettes.parcel_layout.parameters_open = true,
            PanelId::GradingTools => self.dialogs.grading_dialogs.tools.open = true,
            PanelId::GradingVolumeTools => self.dialogs.grading_dialogs.volume.open = true,
            PanelId::GradingEditor => self.dialogs.grading_dialogs.editor.open = true,
            PanelId::GradingElevationEditor => self.dialogs.grading_dialogs.elevations.open = true,
            PanelId::CommandHistory => {
                self.panels_shown.show_command_history = true;
                self.sync_command_history_panel();
                self.dock_open_at_default(id);
                self.save_config();
            }
            PanelId::Plugin(num) => {
                if let Some(panel_id) = self.plugins.plugin_panel_by_num.get(&num) {
                    if let Some(panel) = self.plugin_panels.get_mut(panel_id) {
                        panel.visible = true;
                    }
                }
                // Visibility alone does not place a newly registered
                // panel. Give it the same default dock as other
                // pallets so an explicit show is actually rendered.
                self.dock_open_at_default(id);
            }
        }
        iced::Task::none()
    }

    /// Show `id` where the layout has it, first docking it on its
    /// `default_side` when it has no place yet (opened for the first time).
    pub(crate) fn dock_open_at_default(&mut self, id: crate::ui::dock::PanelId) {
        self.dock_open_at(id, usize::MAX);
    }

    /// Dock `id` at the top of the right edge when it has no place yet, so it
    /// lists above palettes docked later.
    pub(crate) fn dock_open_above_palettes(&mut self, id: crate::ui::dock::PanelId) {
        self.dock_open_at(id, 0);
    }

    fn dock_open_at(&mut self, id: crate::ui::dock::PanelId, index: usize) {
        if !self.dock_ui.dock.is_placed(id) {
            let side = self.dock_ui.dock.default_side(id);
            self.dock_ui.dock.dock(id, side, index);
        }
        self.dock_reveal(id);
    }

    /// Open the Layer Manager pallet (LAYERS). The first time it floats over
    /// the middle of the drawing, where the dialog it replaced used to open;
    /// after that it opens wherever the user left it.
    pub(crate) fn open_layers_pallet(&mut self) {
        use crate::ui::dock::PanelId;
        self.sync_ribbon_layers();
        self.clean_screen_saved.clean_screen_layers = self.clean_screen_saved.clean_screen;
        self.panels_shown.show_layers = true;
        if self.dock_ui.dock.is_placed(PanelId::Layers) {
            self.dock_ui.dock.raise_float(PanelId::Layers);
        } else {
            self.float_pallet_centred(PanelId::Layers);
        }
        self.dock_reveal(PanelId::Layers);
        self.save_config();
    }

    /// Stop revealing `id` (it closed).
    pub(crate) fn dock_unpeek(&mut self, id: crate::ui::dock::PanelId) {
        if self.dock_ui.dock_peek == Some(id) {
            self.dock_ui.dock_peek = None;
        }
        self.panel_list_release_keys(id);
        if self.windows.keyboard_panel == Some(id) {
            self.windows.keyboard_panel = None;
        }
    }

    /// Whether `id` is currently rendered (not closed, not on the start screen /
    /// clean-screen viewport). Mirrors the visibility filter the edge column
    /// renderer applies before building each side's stack.
    pub(crate) fn dock_panel_visible(&self, id: crate::ui::dock::PanelId) -> bool {
        use crate::ui::dock::PanelId;
        if self.tabs[self.active_tab].is_start {
            return false;
        }
        if self.clean_screen_saved.clean_screen {
            let reopened = match id {
                PanelId::Properties => self.clean_screen_saved.clean_screen_properties,
                PanelId::Layers => self.clean_screen_saved.clean_screen_layers,
                PanelId::ParametersManager => self.clean_screen_saved.clean_screen_parameters_manager,
                PanelId::AuthoringPalettes => self.clean_screen_saved.clean_screen_authoring_palettes,
                PanelId::ToolPalettes => self.clean_screen_saved.clean_screen_tool_palettes,
                // A plugin panel explicitly opened after Clean Screen was
                // entered must be visible just like a built-in reopened
                // pallet. `dock_reveal` marks that explicit request; other
                // plugin panels still stay hidden for the whole session.
                PanelId::Plugin(_) if self.dock_ui.dock_peek == Some(id) => true,
                _ => false,
            };
            if !reopened {
                return false;
            }
        }
        self.dock_panel_wanted(id)
    }

    /// Pallets whose open state only `DockState::reopen` keeps (#4738).
    /// The others have a setting of their own, need a drawing state to
    /// open (Block Editor, a walk, point clouds), or start a process. One
    /// that shows an object of the drawing comes back empty (#6152).
    pub(crate) const DOCK_REOPENED: [crate::ui::dock::PanelId; 21] = {
        use crate::ui::dock::PanelId;
        [
            PanelId::Browser,
            PanelId::NodeGraph,
            PanelId::BricscadVisibility,
            PanelId::PointCloudManager,
            PanelId::Count,
            PanelId::GeometryCleanup,
            PanelId::NamedSelections,
            PanelId::Keynotes,
            PanelId::SheetSetManager,
            PanelId::QuickCalc,
            PanelId::CreatePoints,
            PanelId::TraverseEditor,
            PanelId::DesignCenter,
            PanelId::GradingTools,
            PanelId::QuickProfile,
            PanelId::SurfaceExplorer,
            PanelId::ParcelLayoutTools,
            PanelId::ParcelLayoutParameters,
            PanelId::GradingVolumeTools,
            PanelId::GradingEditor,
            PanelId::GradingElevationEditor,
        ]
    };

    /// The open state of the `DOCK_REOPENED` pallets, for the settings.
    pub(crate) fn dock_reopen_state(&self) -> std::collections::BTreeMap<crate::ui::dock::PanelId, bool> {
        Self::DOCK_REOPENED
            .into_iter()
            .filter(|id| self.dock_panel_wanted(*id))
            .map(|id| (id, true))
            .collect()
    }

    /// Open again the pallets the settings recorded as open, where the
    /// layout still places them. Flags only: nothing is saved from here.
    pub(crate) fn dock_restore_reopened(&mut self) {
        use crate::ui::dock::PanelId;
        let reopen: Vec<PanelId> = self
            .dock_ui
            .dock
            .reopen
            .iter()
            .filter(|(id, on)| **on && Self::DOCK_REOPENED.contains(id))
            .map(|(id, _)| *id)
            .collect();
        for id in reopen {
            if !self.dock_ui.dock.is_placed(id) {
                continue;
            }
            match id {
                PanelId::Browser => self.panels_shown.show_browser = true,
                PanelId::NodeGraph => self.panels_shown.show_node_graph = true,
                PanelId::BricscadVisibility => self.palettes.bricscad_visibility.show = true,
                PanelId::PointCloudManager => self.palettes.pc_manager.show = true,
                PanelId::Count => self.set_count_palette(true),
                PanelId::GeometryCleanup => self.palettes.geometry_cleanup.show = true,
                PanelId::NamedSelections => self.palettes.named_selections.show = true,
                PanelId::Keynotes => self.palettes.keynotes.show = true,
                PanelId::SheetSetManager => self.show_sheet_set_manager(true),
                PanelId::QuickCalc => self.palettes.quick_calc.show = true,
                PanelId::CreatePoints => self.palettes.points_menu.open = true,
                PanelId::TraverseEditor => self.palettes.traverse.open = true,
                PanelId::DesignCenter => self.open_design_center(),
                PanelId::GradingTools => self.dialogs.grading_dialogs.tools.open = true,
                PanelId::QuickProfile => self.palettes.quick_profile.show = true,
                PanelId::SurfaceExplorer => self.palettes.surface_explorer.show = true,
                PanelId::ParcelLayoutTools => self.palettes.parcel_layout.open = true,
                PanelId::ParcelLayoutParameters => self.palettes.parcel_layout.parameters_open = true,
                PanelId::GradingVolumeTools => self.dialogs.grading_dialogs.volume.open = true,
                PanelId::GradingEditor => self.dialogs.grading_dialogs.editor.open = true,
                PanelId::GradingElevationEditor => self.dialogs.grading_dialogs.elevations.open = true,
                _ => {}
            }
        }
    }

    /// Whether pallet `id` is open, wherever it is shown: the main window
    /// hides pallets on the Start page and in clean screen, a window of its
    /// own does not.
    pub(crate) fn dock_panel_wanted(&self, id: crate::ui::dock::PanelId) -> bool {
        use crate::ui::dock::PanelId;
        match id {
            PanelId::Properties => self.panels_shown.show_properties,
            PanelId::BlockPalette => self.panels_shown.show_block_palette,
            PanelId::ToolPalettes => self.panels_shown.show_tool_palettes,
            PanelId::ParametersManager => {
                self.panels_shown.show_parameters_manager
                    && self.tabs[self.active_tab]
                        .active_block_edit_session()
                        .is_some()
            }
            PanelId::AuthoringPalettes => {
                self.panels_shown.show_authoring_palettes
                    && self.tabs[self.active_tab]
                        .active_block_edit_session()
                        .is_some()
            }
            PanelId::ExternalReferences => self.panels_shown.show_external_references,
            PanelId::Browser => self.panels_shown.show_browser,
            PanelId::NodeGraph => self.panels_shown.show_node_graph,
            PanelId::PointCloudManager => self.palettes.pc_manager.show,
            PanelId::Count => self.palettes.count_palette.show,
            PanelId::GeometryCleanup => self.palettes.geometry_cleanup.show,
            PanelId::QuickProfile => self.palettes.quick_profile.show,
            PanelId::CloudAlign => self.palettes.cloud_align.show,
            PanelId::CloudAdjust => self.palettes.cloud_adjust.show,
            PanelId::CloudCompare => self.palettes.cloud_compare.show,
            PanelId::CloudWeed => self.palettes.cloud_weed.show,
            PanelId::SurfaceExplorer => self.palettes.surface_explorer.show,
            PanelId::NamedSelections => self.palettes.named_selections.show,
            PanelId::Keynotes => self.palettes.keynotes.show,
            PanelId::BricscadVisibility => self.palettes.bricscad_visibility.show,
            PanelId::SheetSetManager => self.sheet_sets.sheet_set.show,
            PanelId::Files => self.palettes.files_palette.show,
            PanelId::Layers => self.panels_shown.show_layers,
            // The walk session is the pallet's state. While the Select Objects
            // prompt owns the pointer the pallet steps out of the way, and
            // comes back when the pick ends or is cancelled.
            PanelId::Laywalk => {
                let tab = &self.tabs[self.active_tab];
                tab.layer_walk.is_some() && !(tab.layer_walk_picking && tab.active_cmd.is_some())
            }
            PanelId::QuickCalc => self.palettes.quick_calc.show,
            PanelId::DesignCenter => self.dialogs.design_center.is_some(),
            PanelId::Assistant => self.palettes.assistant.show,
            PanelId::CreatePoints => self.palettes.points_menu.open,
            PanelId::TraverseEditor => self.palettes.traverse.open,
            PanelId::ParcelLayoutTools => self.palettes.parcel_layout.open,
            PanelId::ParcelLayoutParameters => self.palettes.parcel_layout.parameters_open,
            PanelId::GradingTools => self.dialogs.grading_dialogs.tools.open,
            PanelId::GradingVolumeTools => self.dialogs.grading_dialogs.volume.open,
            PanelId::GradingEditor => self.dialogs.grading_dialogs.editor.open,
            PanelId::GradingElevationEditor => self.dialogs.grading_dialogs.elevations.open,
            PanelId::CommandHistory => self.panels_shown.show_command_history,
            PanelId::GraphicAttributes => self.panels_shown.show_graphic_attributes,
            PanelId::Plugin(num) => {
                if let Some(panel_id) = self.plugins.plugin_panel_by_num.get(&num) {
                    self.plugin_panels
                        .get(panel_id)
                        .map(|p| p.visible)
                        .unwrap_or(false)
                } else {
                    false
                }
            }
        }
    }

    /// Size of the workspace the dock lays out in: window width by viewport
    /// height, plus the drawing-tab bar when it sits over the drawing
    /// between the docks (the docks then run from the ribbon down).
    pub(crate) fn dock_workspace_size(&self) -> (f32, f32) {
        let tabs = if self.doc_tabs_in_center() {
            crate::ui::style::kit_metrics::TAB_BAR_H
        } else {
            0.0
        };
        let tab = &self.tabs[self.main_window_tab_index()];
        let bottom = tab.dock_inset.map_or(0.0, |d| d.2);
        (self.win_size.0, tab.scene.selection.borrow().view.vp_size.1 + tabs + bottom)
    }

    /// Room a pallet docked along the bottom of the workspace takes from
    /// the drawing: the Traverse Editor across the whole width at the
    /// bottom (where it opens) ends the drawing above it, as a docked
    /// editor does.
    pub(crate) fn dock_bottom_inset(&self) -> f32 {
        let id = crate::ui::dock::PanelId::TraverseEditor;
        if !self.palettes.traverse.open || !self.dock_panel_visible(id) {
            return 0.0;
        }
        let Some(f) = self.dock_ui.dock.float_rect(id) else { return 0.0 };
        let (ww, wh) = self.dock_workspace_size();
        if f.x <= 1.0 && f.w >= ww - 2.0 && f.y + f.h >= wh - 2.0 && f.h < wh * 0.7 {
            f.h + self.command_line_band()
        } else {
            0.0
        }
    }

    /// Room the command bar takes between the drawing and a pallet docked
    /// along the bottom; its one prompt line floats over the drawing's
    /// bottom edge. Measured: with the editor docked the reference's
    /// drawing area is as tall as this leaves (same ZOOM W, same scale).
    pub(crate) fn command_line_band(&self) -> f32 {
        if self.prefs.command_line_hidden {
            0.0
        } else {
            crate::ui::command_line::BAR_H + 2.0
        }
    }

    /// Whether the drawing-tab bar sits over the drawing, between the
    /// docks, rather than across the window above them.
    pub(crate) fn doc_tabs_in_center(&self) -> bool {
        self.panels_shown.show_file_tabs
            && !self.doc_tabs_ui.file_tabs_above_docks
            && !self.doc_tabs_ui.file_tabs_above_ribbon
    }

    /// The open pallets of group `gi` on `side`, top → bottom. Closed
    /// pallets keep their place but take no space, so a group with none open
    /// is not drawn at all.
    pub(crate) fn dock_group_visible(
        &self,
        side: crate::app::config::DockSide,
        gi: usize,
    ) -> Vec<crate::ui::dock::PanelId> {
        // A stale index (a message from before the layout changed) reads as
        // an empty group rather than a crash.
        self.dock_ui.dock
            .groups(side)
            .get(gi)
            .into_iter()
            .flat_map(|g| g.panels.iter().copied())
            .filter(|id| self.dock_panel_visible(*id))
            .collect()
    }

    /// Indices of the groups on `side` with an open pallet (listed in the
    /// icon strip).
    pub(crate) fn dock_visible_groups(&self, side: crate::app::config::DockSide) -> Vec<usize> {
        (0..self.dock_ui.dock.groups(side).len())
            .filter(|gi| !self.dock_group_visible(side, *gi).is_empty())
            .collect()
    }

    /// Whether open pallet `id` is drawn: in a window of its own, floating
    /// unless it collapsed itself, or in the shown group of an expanded edge.
    pub(crate) fn dock_panel_on_screen(&self, id: crate::ui::dock::PanelId) -> bool {
        match self.dock_ui.dock.location(id) {
            Some((side, group)) => {
                self.dock_shown_group(side) == Some(group) && self.dock_edge_expanded(side)
            }
            None if self.dock_ui.dock.is_separate(id) => true,
            None => !self.dock_ui.dock.auto_collapse(id) || self.dock_ui.dock_peek == Some(id),
        }
    }

    /// The group `side` draws: the one it shows, or the first with an open
    /// pallet when that one has none.
    pub(crate) fn dock_shown_group(&self, side: crate::app::config::DockSide) -> Option<usize> {
        let visible = self.dock_visible_groups(side);
        let shown = self.dock_ui.dock.shown(side);
        if visible.contains(&shown) {
            Some(shown)
        } else {
            visible.first().copied()
        }
    }

    /// Whether `side` draws its shown group beside the icon strip: always,
    /// unless the edge is folded, or it auto-hides and none of the group's
    /// icons is hovered.
    pub(crate) fn dock_edge_expanded(&self, side: crate::app::config::DockSide) -> bool {
        let Some(gi) = self.dock_shown_group(side) else {
            return false;
        };
        if !self.dock_ui.dock.edge_auto_hide(side) {
            return !self.dock_ui.dock.folded(side);
        }
        self.dock_ui.dock_peek
            .is_some_and(|e| self.dock_group_visible(side, gi).contains(&e))
    }

    /// On-screen width of group `gi` on `side`.
    pub(crate) fn dock_group_width(&self, side: crate::app::config::DockSide, gi: usize) -> f32 {
        self.dock_ui.dock.group_width_px(side, gi, self.win_size.0)
    }

    /// Width of the pallet column beside `side`'s icon strip: the shown
    /// group's width, or nothing when it is hidden.
    pub(crate) fn dock_column_width(&self, side: crate::app::config::DockSide) -> f32 {
        match self.dock_shown_group(side) {
            Some(gi) if self.dock_edge_expanded(side) => self.dock_group_width(side, gi),
            _ => 0.0,
        }
    }

    /// The icon strip of `side`: each listed group's place, and the top of
    /// the + button.
    pub(crate) fn dock_strip_layout(
        &self,
        side: crate::app::config::DockSide,
    ) -> (Vec<crate::ui::dock::StripGroup>, f32) {
        let names = self.dock_ui.dock.strip_names;
        let groups: Vec<(usize, Vec<f32>)> = self
            .dock_visible_groups(side)
            .into_iter()
            .map(|gi| {
                let cells = self
                    .dock_group_visible(side, gi)
                    .into_iter()
                    .map(|id| crate::ui::dock::strip_tab_h(&crate::t!(id.title()), names))
                    .collect();
                (gi, cells)
            })
            .collect();
        let (mut layout, natural) = crate::ui::dock::strip_layout(&groups);
        let plus_top = crate::ui::dock::strip_plus_top(natural, self.dock_workspace_size().1);
        // Tabs that overflow the strip scroll; hit tests and drop marks
        // follow the scrolled place, kept within what can scroll.
        let scroll = match side {
            crate::app::config::DockSide::Left => self.dock_ui.dock_strip_scroll.0,
            crate::app::config::DockSide::Right => self.dock_ui.dock_strip_scroll.1,
        }
        .min((natural - plus_top).max(0.0));
        for g in &mut layout {
            g.top -= scroll;
            g.icons_top -= scroll;
        }
        (layout, plus_top)
    }

    /// Width of `side`'s icon strip: wider by the scroll bar when its tabs
    /// overflow, so the bar stands beside the icons and not over them.
    pub(crate) fn dock_strip_width(&self, side: crate::app::config::DockSide) -> f32 {
        let (layout, plus_top) = self.dock_strip_layout(side);
        let tabs_h = layout.last().map_or(0.0, |last| last.bottom() - layout[0].top);
        let shown_h = plus_top - crate::ui::dock::STRIP_PLUS_GAP;
        // Before the first layout nothing is measured, so nothing overflows.
        let tab = &self.tabs[self.main_window_tab_index()];
        let measured = tab.scene.selection.borrow().view.vp_size.1 >= 1.0;
        let bar = if measured && tabs_h + crate::ui::dock::STRIP_DIVIDER_H > shown_h + 0.5 { super::view::STRIP_SCROLLBAR_W } else { 0.0 };
        crate::ui::dock::DOCK_STRIP_W + bar
    }

    /// The open pallets of `side`'s shown group, each as (position in the
    /// group, top, bottom) in the workspace.
    pub(crate) fn dock_slot_spans(
        &self,
        side: crate::app::config::DockSide,
    ) -> Vec<(usize, f32, f32)> {
        match self.dock_shown_group(side) {
            Some(gi) => self.dock_open_spans(&self.dock_ui.dock.groups(side)[gi], None),
            None => Vec::new(),
        }
    }

    /// The open pallets of `group` (plus `extra`, a pallet about to land
    /// there), each as (position in the group, top, bottom) down the
    /// workspace height.
    pub(crate) fn dock_open_spans(
        &self,
        group: &crate::ui::dock::DockGroup,
        extra: Option<crate::ui::dock::PanelId>,
    ) -> Vec<(usize, f32, f32)> {
        let (_, avail) = self.dock_workspace_size();
        let open: Vec<usize> = (0..group.panels.len())
            .filter(|i| {
                let id = group.panels[*i];
                Some(id) == extra || self.dock_panel_visible(id)
            })
            .collect();
        let weights: Vec<f32> = open.iter().map(|i| group.weights[*i]).collect();
        open.into_iter()
            .zip(crate::ui::dock::slot_spans(&weights, avail))
            .map(|(i, (top, bottom))| (i, top, bottom))
            .collect()
    }

    /// Room the docked edges take beside the viewport (left, right): an
    /// edge's icon strip, plus its shown group and divider unless the edge
    /// auto-hides (a revealed auto-hide group draws over the drawing).
    pub(crate) fn dock_edge_insets(&self) -> (f32, f32) {
        use crate::app::config::DockSide;
        // Runs after every message: the shown group is looked up once. An
        // edge that doesn't auto-hide always shows it.
        let inset = |side: DockSide| match self.dock_shown_group(side) {
            None => 0.0,
            Some(_) if self.dock_ui.dock.edge_auto_hide(side) => self.dock_strip_width(side),
            // The grab band lies over the drawing: it takes no room.
            Some(gi) => self.dock_strip_width(side) + self.dock_group_width(side, gi),
        };
        (inset(DockSide::Left), inset(DockSide::Right))
    }

    /// Keep the drawing where it is on screen when the docked edges take
    /// more or less room beside the viewport (a pallet docks or undocks, an
    /// edge switches to auto-hide, a group is resized): the viewport's
    /// centre moves, so the view pans by as much. Runs after every message;
    /// a window resize doesn't pan.
    ///
    /// Either way the viewport's new size is set here too. It is otherwise
    /// only measured during layout, after `view()` has built the overlays
    /// from the old size (the ViewCube's controls, the UCS icon, the grid),
    /// which then trail the drawing by a frame while the size keeps changing.
    /// Layout still measures it afterwards, so a guess that is off (a ribbon
    /// that wraps as the window narrows) only lasts that one frame.
    pub(crate) fn dock_keep_view(&mut self) {
        let (left, right) = self.dock_edge_insets();
        let bottom = self.dock_bottom_inset();
        let win = self.win_size;
        let Some(tab) = self.tabs.get_mut(self.active_tab) else {
            return;
        };
        if tab.is_start {
            return;
        }
        let Some((was_left, was_right, was_bottom, was_win)) = tab.dock_inset.replace((left, right, bottom, win))
        else {
            return;
        };
        let resized = was_win != win;
        if !resized && was_left == left && was_right == right && was_bottom == bottom {
            return;
        }
        let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
        if vw < 1.0 || vh < 1.0 {
            return;
        }
        let w = vw + (win.0 - was_win.0) - ((left - was_left) + (right - was_right));
        let h = vh + (win.1 - was_win.1) - (bottom - was_bottom);
        if w >= 1.0 && h >= 1.0 {
            tab.scene.selection.borrow_mut().view.vp_size = (w, h);
            tab.scene.sync_tiles_from_panes(w, h);
        }
        if resized {
            return;
        }
        // Tiled model viewports each have their own view; they are left be.
        let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
        let tile = tab.scene.active_model_tile_bounds(vw, vh);
        if tile.width < vw - 0.5 || tile.height < vh - 0.5 {
            return;
        }
        // How far right the viewport's centre moved.
        let shift = ((left - was_left) - (right - was_right)) * 0.5;
        let rise = (bottom - was_bottom) * 0.5;
        tab.scene.view_state.camera.borrow_mut().pan_screen(-shift, rise, vh);
        let was = tab.scene.epochs.camera_generation;
        tab.scene.epochs.camera_generation += 1;
        if was == tab.last_synced_camera_gen || Some(was) == tab.docked_camera_gen {
            tab.docked_camera_gen = Some(tab.scene.epochs.camera_generation);
        }
    }

    /// Size a panel takes when floated: its current floating size, or its
    /// docked width by a comfortable share of the workspace height.
    pub(crate) fn dock_float_size(&self, id: crate::ui::dock::PanelId) -> (f32, f32) {
        if let Some(f) = self.dock_ui.dock.float_rect(id) {
            return (f.w, f.h);
        }
        // In a window of its own: that window less its title bar, the size
        // it floats at once it comes back (the drop preview places that).
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(window) = self
            .windows.os_windows
            .iter()
            .find(|w| w.content == crate::app::tool_windows::Detached::Panel(id))
        {
            return crate::app::tool_windows::pallet_size_in_main(window.placement);
        }
        let (_, avail) = self.dock_workspace_size();
        let mut h = (avail * 0.6).clamp(crate::ui::dock::FLOAT_MIN_H, 520.0);
        // QuickCalc opens tall enough for its keypad and section headers.
        if id == crate::ui::dock::PanelId::QuickCalc {
            h = h.max(crate::ui::window::quick_calc::float_height().min(avail));
        }
        (self.dock_ui.dock.width(id, self.win_size.0), h)
    }

    /// Where the pointer holds docked `panel`, pressed at workspace point
    /// `origin`, once it floats with its title bar on `side`: on that bar, as
    /// far down as it was pressed on the docked pallet, inside the smaller
    /// floating frame. Holding it by its middle threw the frame away from
    /// the pointer (#5349).
    fn dock_docked_grab(
        &self,
        panel: crate::ui::dock::PanelId,
        side: crate::app::config::DockSide,
        origin: iced::Point,
    ) -> iced::Vector {
        let (w, h) = self.dock_float_size(panel);
        let half_bar = crate::ui::dock::DOCK_FLOAT_BAR_W * 0.5;
        let x = match side {
            crate::app::config::DockSide::Left => half_bar,
            crate::app::config::DockSide::Right => w + half_bar,
        };
        let top = self.dock_shown_group(side).and_then(|gi| {
            let panels = &self.dock_ui.dock.groups(side)[gi].panels;
            self.dock_slot_spans(side)
                .into_iter()
                .find(|(pos, _, _)| panels.get(*pos) == Some(&panel))
                .map(|(_, top, _)| top)
        });
        let y = top.map_or(14.0, |top| origin.y - top);
        iced::Vector::new(x, y.clamp(14.0, (h - 14.0).max(14.0)))
    }

    /// Where a dragged pallet lands if released at workspace point `p`:
    /// on an edge's icon strip it joins a group between its icons or starts a
    /// new group; over the shown group's pallets it stacks above / below the
    /// one under the pointer; on an empty edge it starts a group; anywhere
    /// else it floats, held at `grab` from its top-left corner, its title bar
    /// on `bar` unless the frame touches an edge (see `dock_float_target`).
    pub(crate) fn dock_drop_target(
        &self,
        panel: crate::ui::dock::PanelId,
        p: iced::Point,
        grab: iced::Vector,
        bar: crate::app::config::DockSide,
    ) -> crate::ui::dock::DropTarget {
        use crate::app::config::DockSide;
        use crate::ui::dock::{DropTarget, StripHit, DOCK_EDGE_ZONE};
        let (ww, _) = self.dock_workspace_size();
        for side in [DockSide::Left, DockSide::Right] {
            let listed = !self.dock_visible_groups(side).is_empty();
            let from_edge = match side {
                DockSide::Left => p.x,
                DockSide::Right => ww - p.x,
            };
            if !listed {
                if from_edge <= DOCK_EDGE_ZONE {
                    return DropTarget::Edge {
                        side,
                        index: self.dock_ui.dock.groups(side).len(),
                    };
                }
                continue;
            }
            // Over the icon strip.
            let strip = self.dock_strip_width(side);
            if from_edge <= strip {
                let (layout, _) = self.dock_strip_layout(side);
                return match crate::ui::dock::strip_hit(p.y, &layout) {
                    StripHit::NewGroup(at) => DropTarget::Edge {
                        side,
                        index: at.unwrap_or(self.dock_ui.dock.groups(side).len()),
                    },
                    StripHit::Join { group, index } => {
                        // Map the gap among open pallets to a position among
                        // all of the group's pallets.
                        let open = self.dock_group_visible(side, group);
                        let all = &self.dock_ui.dock.groups(side)[group].panels;
                        let index = open
                            .get(index)
                            .and_then(|t| all.iter().position(|a| a == t))
                            .unwrap_or(all.len());
                        DropTarget::Join { side, group, index }
                    }
                };
            }
            // Over the shown group's pallets: above or below the one there.
            if from_edge <= strip + self.dock_column_width(side) {
                let Some(gi) = self.dock_shown_group(side) else {
                    continue;
                };
                let spans = self.dock_slot_spans(side);
                if let Some(&(pos, top, bottom)) = spans
                    .iter()
                    .find(|(_, _, bottom)| p.y < *bottom)
                    .or(spans.last())
                {
                    let index = if p.y < (top + bottom) * 0.5 {
                        pos
                    } else {
                        pos + 1
                    };
                    return DropTarget::Join {
                        side,
                        group: gi,
                        index,
                    };
                }
            }
        }
        self.dock_float_target(panel, p, grab, bar)
    }

    /// `panel` floating at workspace point `p`, held at `grab` from its
    /// top-left corner (kept on the workspace). Its title bar stays on `bar`
    /// and only moves to the side whose edge the frame touches: the docked
    /// pallets there (unless docking is off for the panel), else the
    /// workspace edge. A drop preview on an edge moves it too (see
    /// `dock_drag_move`).
    pub(crate) fn dock_float_target(
        &self,
        panel: crate::ui::dock::PanelId,
        p: iced::Point,
        grab: iced::Vector,
        bar: crate::app::config::DockSide,
    ) -> crate::ui::dock::DropTarget {
        use crate::app::config::DockSide;
        let (ww, wh) = self.dock_workspace_size();
        let x = (p.x - grab.x).clamp(0.0, (ww - 60.0).max(0.0));
        let y = (p.y - grab.y).clamp(0.0, (wh - 30.0).max(0.0));
        let (w, h) = self.dock_float_size(panel);
        let iced::Point { x, y } = self.dock_float_snap(
            panel,
            iced::Rectangle::new(
                iced::Point::new(x, y),
                iced::Size::new(w + crate::ui::dock::DOCK_FLOAT_BAR_W, h),
            ),
        );
        let right = x + w + crate::ui::dock::DOCK_FLOAT_BAR_W;
        let docking = self.dock_ui.dock.docking(panel) && !self.keys.ctrl_down;
        // How far in from the workspace edge `side` the frame has to come to
        // touch it: the docked pallets there, else the edge itself.
        let reach = |side: DockSide| -> f32 {
            match self.dock_shown_group(side) {
                Some(_) if docking => self.dock_strip_width(side) + self.dock_column_width(side),
                _ => 0.0,
            }
        };
        let touches_left = x <= reach(DockSide::Left);
        let touches_right = right >= ww - reach(DockSide::Right);
        let bar = match (touches_left, touches_right) {
            (true, false) => DockSide::Left,
            (false, true) => DockSide::Right,
            _ => bar,
        };
        crate::ui::dock::DropTarget::Float { x, y, bar }
    }

    /// Where floating `panel`, moved to `frame` (workspace pixels), lands:
    /// edge to edge with the other floating pallets and the floating
    /// toolbars, or against the workspace's edges, as ribbon panels snap.
    fn dock_float_snap(&self, panel: crate::ui::dock::PanelId, frame: iced::Rectangle) -> iced::Point {
        use crate::ui::wrap_bar::recent_bounds;
        let (ww, wh) = self.dock_workspace_size();
        let mut others: Vec<iced::Rectangle> = self
            .dock_ui
            .dock
            .floating
            .iter()
            .filter(|f| f.id != panel && self.dock_panel_visible(f.id))
            .map(|f| self.dock_float_bounds(*f))
            .collect();
        // Toolbars report window pixels; the workspace is offset in it.
        if let Some(origin) = recent_bounds(super::DOCK_WORKSPACE_ID) {
            let shift = iced::Vector::new(-origin.x, -origin.y);
            let layout = self.toolbar_layout();
            others.extend(
                layout
                    .z
                    .iter()
                    .filter_map(|alias| recent_bounds(&crate::ui::toolbars::band::bounds_id(alias)))
                    .map(|bounds| bounds + shift),
            );
        }
        crate::ui::snap::snap(
            frame,
            &others,
            iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(ww, wh)),
            None,
            crate::ui::style::toolbar_metrics::FLOAT_SNAP,
        )
    }
}

#[cfg(test)]
mod ui_state_tests {
    use crate::ui::messages::PanelsMsg;
    use crate::app::{Message, OpenCADStudio};

    /// #2616: the Layer Manager and the file tabs come back as they were left.
    #[test]
    fn layers_pallet_and_file_tabs_survive_a_restart() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.open_layers_pallet();
        let _ = app.open_blocks_palette(None);
        let _ = app.update(Message::Panels(PanelsMsg::ToggleFileTabs));
        let saved = app.current_config();
        assert!(saved.show_layers);
        assert!(saved.show_block_palette);
        assert!(!saved.show_file_tabs);

        let mut again = OpenCADStudio::new_for_test();
        again.apply_config(saved);
        assert!(again.panels_shown.show_layers);
        assert!(again.panels_shown.show_block_palette);
        assert!(!again.panels_shown.show_file_tabs);
    }

    /// #3527: the External References pallet docked on the right comes back
    /// open, in its place.
    #[test]
    fn external_references_pallet_survives_a_restart() {
        use crate::ui::dock::PanelId;
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let _ = app.update(Message::Panels(PanelsMsg::ToggleXrefManager));
        assert!(app.dock_panel_visible(PanelId::ExternalReferences));
        let place = app.dock_ui.dock.location(PanelId::ExternalReferences);
        let saved = app.current_config();
        assert!(saved.show_external_references);

        let mut again = OpenCADStudio::new_for_test();
        again.apply_config(saved);
        again.automation_op(r#"{"op":"new"}"#);
        assert!(again.panels_shown.show_external_references);
        assert_eq!(again.dock_ui.dock.location(PanelId::ExternalReferences), place);
        assert!(again.dock_panel_visible(PanelId::ExternalReferences));
    }

    /// #4738: pallets with no setting of their own come back open too.
    #[test]
    fn every_reopenable_pallet_survives_a_restart() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        for id in OpenCADStudio::DOCK_REOPENED {
            // Picked in the + menu of the left strip, as a user would.
            let _ = app.update(Message::Dock(crate::ui::dock::DockMsg::EdgeMenuToggle(
                crate::app::config::DockSide::Left,
                id,
            )));
            assert!(app.dock_panel_wanted(id), "{id:?} opens");
        }
        let saved = app.current_config();

        let mut again = OpenCADStudio::new_for_test();
        again.apply_config(saved);
        for id in OpenCADStudio::DOCK_REOPENED {
            assert!(again.dock_panel_wanted(id), "{id:?} comes back open");
        }
    }
}
