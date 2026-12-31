use super::history::history_dropdown_labels;
use super::tab_document::DocumentTab;
use super::tab_document::DynComponent;
use super::{ArrowKey, Message, OpenCADStudio};
use crate::scene::pick::grip::{grips_to_screen, grips_to_screen_paper, grips_to_screen_rte};
use crate::scene::view::viewport_pane::ViewportPane;
use crate::scene::{VIEWCUBE_PAD, VIEWCUBE_REGION_PX};
use crate::t;
use crate::ui::wrap_bar::DensitySwap;
use crate::ui::wrap_bar::WrapFlow;
use iced::widget::{
    button, column, container, mouse_area, pane_grid, responsive, row, scrollable, shader, stack,
    text, Row, Space,
};
use iced::window;
use iced::{keyboard, Background, Border, Color, Element, Fill, Subscription, Task, Theme};
use iced_aw::ContextMenu;

#[cfg(test)]
mod hatch_panel_widget_tests;
#[cfg(test)]
mod select_similar_clipboard_tests;
#[cfg(test)]
mod table_inplace_widget_tests;
#[cfg(all(test, not(target_arch = "wasm32")))]
mod view_guard_tests;

/// True when the measured viewport size is too small to be the real one for
/// this window. The size is written during layout; for one frame after a
/// dialog or window closes the tree is rebuilt from a stale or transient
/// probe value, and the corner formula of the UCS icon (margin from the
/// bottom edge, clamped at the top) then puts the icon at the top-left.
/// A viewport under 100 px high or wide inside a window of 400 px or more
/// is never real, so overlays that anchor to a corner skip that frame.
pub(crate) fn implausible_vp_size(vp: (f32, f32), win: (f32, f32)) -> bool {
    win.0 >= 400.0 && win.1 >= 400.0 && (vp.0 < 100.0 || vp.1 < 100.0)
}

/// Vertical space the overlaid command line takes at the bottom of tab `tab_idx`.
/// Returns `0.0` for tabs whose window does not currently host the command line.
fn command_line_inset_for_tab(app: &OpenCADStudio, tab_idx: usize) -> f32 {
    if tab_idx != app.command_line_host_tab_index() {
        return 0.0;
    }
    if app.command_line.history_open {
        app.command_line.history_height.clamp(
            crate::ui::command_line::HISTORY_HEIGHT_MIN,
            crate::ui::command_line::history_max_height(app.active_command_line_host_height()),
        ) + 72.0
    } else {
        34.0 + app.command_line.overlay_lines_height()
    }
}

use std::sync::Arc;

mod controls;
mod cursor_prompt;
mod doc_tabs;
#[cfg(not(target_arch = "wasm32"))]
mod detached_window;
mod events;
mod main_window;
mod modal;
mod pointer;
mod start_page;
mod subscriptions;
mod test_block_panel;
mod toolbars;
mod viewport;
pub(in crate::app) mod overlay;
mod viewcube;

use controls::{dyn_component_value, viewport_controls, ViewportBar, VP_INSET};
use overlay::{
    mtext_editor_overlay, position_canvas_overlay, position_canvas_overlay_near_cursor,
    qselect_tool_content, qselect_tool_title, text_inline_overlay, viewport_context_menu_overlay,
    viewport_quad_overlay,
};
#[cfg(not(target_arch = "wasm32"))]
use doc_tabs::file_drop_overlay;
use doc_tabs::tab_bar_button_style;
use pointer::{PaneDragSurface, ViewportPickSurface};
use start_page::pane_mouse_area;
use test_block_panel::{
    test_block_widgets_height, test_block_widgets_panel, TEST_WIDGET_PANEL_W,
};
use viewcube::{viewcube_nav_controls, viewcube_ucs_picker, UCS_PICKER_W};
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::command_line::CommandHistoryMsg;
use crate::ui::messages::MTextMsg;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::PaneMsg;
use crate::ui::messages::SpaceMouseMsg;
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::DocTabMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::SaveMsg;
use crate::ui::messages::ControlMsg;
use crate::ui::messages::GripMsg;
use crate::ui::messages::PluginMsg;
use crate::ui::messages::SnapMsg;
use crate::ui::messages::TableMsg;
use crate::ui::messages::RecentMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::ThumbnailCaptureMsg;
use crate::ui::messages::PerfMsg;
use crate::ui::messages::FramePulseMsg;
use crate::ui::messages::ColorWindowMsg;
use crate::ui::messages::BackgroundMsg;
use crate::ui::messages::PlatformMsg;
use crate::ui::messages::WindowMsg;
use crate::ui::messages::BlockStatePickMsg;
use crate::ui::messages::GestureMsg;
use crate::ui::messages::DocumentFileMsg;

// Re-export the text-input element ids so sibling modules can address them at
// the `view::` path as before the split.
pub(in crate::app) use overlay::{MTEXT_TEXT_ID, TEXT_INLINE_ID};
#[cfg(test)]
pub(in crate::app) use doc_tabs::doc_tab_id;
pub(in crate::app) use doc_tabs::{doc_tab_bar, show_doc_tab};
pub use events::set_keypad_decimal_point;
#[cfg(test)]
pub(crate) use events::{main_window_event, window_event_with_context};
#[cfg(target_os = "android")]
pub(in crate::app) use pointer::PINCH_ORIGIN;
pub(in crate::app) use start_page::{start_page_view, StartPage, StartPanels};
pub(in crate::app) use subscriptions::every;

pub(in crate::app) const VIEWPORT_CAPTURE_BOUNDS_ID: &str = "viewport-capture-bounds";

/// The area the command line floats over, measured for its suggestion list.
const COMMAND_LINE_AREA_ID: &str = "command_line_area";

const VIEWCUBE_HIT_SIZE: f32 = VIEWCUBE_REGION_PX;

/// Background used by drafting overlays in model or paper space.
/// The background the viewport actually draws behind the cursor and grid. The
/// block editor draws on the model background too (#2216).
fn crosshair_background(tab: &DocumentTab, is_paper: bool) -> [f32; 4] {
    if !is_paper {
        return tab.scene.view_state.bg_color;
    }
    tab.scene.view_state.paper_bg_color
}

/// Which navigation tool the viewport cursor should advertise. The three flags
/// are mutually exclusive — every command entry point clears all of them before
/// arming one (`crate::app::commands`) — so the order here only settles a state
/// that cannot occur.
pub(in crate::app) fn nav_cursor(tab: &DocumentTab) -> crate::ui::overlay::NavCursor {
    use crate::ui::overlay::NavCursor;
    if tab.pan_mode {
        NavCursor::Pan
    } else if tab.orbit_mode {
        NavCursor::Orbit
    } else if tab.zoom_dynamic_mode {
        NavCursor::Zoom
    } else {
        NavCursor::None
    }
}

/// Clear gap (px) kept between the render-mode bar (top-left) and the ViewCube
/// (top-right) before the cube is judged to collide and hides.
const VIEWCUBE_GAP: f32 = 12.0;

/// True when a viewport `tile_w` px wide still has room for the ViewCube beside
/// a render-mode bar of measured width `bar_w`. When it doesn't, the cube hides
/// first (the bar keeps priority); the bar itself hides separately, only when it
/// no longer fits at all (its `DensitySwap`).
fn viewcube_has_room(bar_w: f32, tile_w: f32) -> bool {
    bar_w + VIEWCUBE_GAP + VIEWCUBE_REGION_PX + VIEWCUBE_PAD <= tile_w
}

/// `ViewportRenderMode` enum carries the raw DXF integers, not a label,
/// so wrap it locally with a friendly name renderer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct RenderModeChoice(pub document::entities::ViewportRenderMode);

impl std::fmt::Display for RenderModeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(crate::t!(crate::modules::view::visual_style::label_for(self.0)).as_ref())
    }
}

/// A named style (Realistic, …) the active viewport draws as, by name.
fn named_visual_style(
    scene: &crate::scene::Scene,
    mode: document::entities::ViewportRenderMode,
) -> Option<String> {
    match scene.session.document.objects.get(&scene.active_visual_style()) {
        Some(document::objects::ObjectType::VisualStyle(style)) => {
            match crate::modules::view::visual_style::mode_for_style_name(&style.description) {
                Some((named_mode, true)) if named_mode == mode => {
                    Some(crate::t!(style.description.as_str()).into_owned())
                }
                _ => None,
            }
        }
        _ => None,
    }
}

/// What a window shows after its view panicked: the user can still save.
#[cfg(not(target_arch = "wasm32"))]
fn failed_window_view(window_id: window::Id) -> Element<'static, Message> {
    let actions = row![
        button(text(t!("Save As"))).on_press(Message::Save(SaveMsg::As)),
        button(text(t!("Save All"))).on_press(Message::DocTab(DocTabMsg::SaveAll)),
        button(text(t!("Try again"))).on_press(Message::Window(WindowMsg::RetryWindowView(window_id))),
    ]
    .spacing(8);
    let message = text(t!(
        "This window could not be drawn. Save your work under a new name."
    ));
    container(column![message, actions].spacing(12))
        .center(Fill)
        .into()
}

impl OpenCADStudio {
    pub(super) fn viewcube_visible_in(&self, tab: &DocumentTab, width: f32) -> bool {
        let bar_width = f32::from_bits(
            self.render_menu.render_bar_w.load(std::sync::atomic::Ordering::Relaxed),
        );
        self.prefs.show_viewcube
            && !tab.is_start
            && (tab.scene.session.current_layout == "Model" || tab.scene.session.active_viewport.is_some())
            && viewcube_has_room(bar_width + VP_INSET, width)
    }

    /// The view of a window, under a panic guard (`scene/view/draw_guard.rs`).
    /// After a panic the window shows [`failed_window_view`] until the user
    /// asks to try again.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn view(&self, window_id: window::Id) -> Element<'_, Message> {
        if !self.window_view_failed(window_id) {
            let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                self.view_window(window_id)
            }));
            match drawn {
                Ok(element) => return element,
                Err(payload) => {
                    crate::scene::view::draw_guard::note_panic(payload.as_ref());
                    self.lifecycle.failed_views
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .push(window_id);
                }
            }
        }
        failed_window_view(window_id)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn window_view_failed(&self, window_id: window::Id) -> bool {
        self.lifecycle.failed_views
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(&window_id)
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn view_window(&self, window_id: window::Id) -> Element<'_, Message> {
        #[cfg(test)]
        view_guard_tests::panic_if_asked();
        crate::sys::startup_times::view_tick();
        // ── Windows of their own ──────────────────────────────────────────
        // A tool dialog or dock pallet moved out of the main window draws
        // its content there; every other window is the main one.
        if Some(window_id) != self.windows.main_window {
            if let Some(element) = self.os_window_view(window_id) {
                return element;
            }
        }
        // Pan latency on a large drawing is ~120 ms while `update`, `prepare`
        // and `encode` together account for ~1 ms of it, the GPU sits at 0-8%,
        // and encoding no scene at all changes nothing. Widget-tree
        // construction is the largest span between the input handler returning
        // and `prepare` running, and it was never measured.
        let started = crate::perf::enabled().then(iced::time::Instant::now);
        let element = self.view_main();
        if let Some(started) = started {
            let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
            if elapsed_ms >= 1.0 {
                crate::perf_record!("[perf] view {:>7.1}ms", elapsed_ms);
            }
        }
        crate::perf::note_view_finish();
        element
    }

    /// Overlays the command line (and downward suggestion popup when dragged into
    /// the upper half) on top of `base` for whichever window currently hosts it.
    fn overlay_command_line<'a>(
        &'a self,
        base: Element<'a, Message>,
        host_height: f32,
        band: f32,
    ) -> Element<'a, Message> {
        // Autocomplete shows only when no command or grip-menu action is
        // collecting its own input. A pending Lengthen / Radius / Arc Length
        // value is numeric input, not the prefix of a new command (for example,
        // `3` must not open the 3DALIGN / 3DARRAY suggestions).
        let inline_allowed = self.autocomplete_allowed();
        // Dynamic prompts list the matches at the cursor; the command line
        // keeps quiet then, unless it was clicked to type there (#4897).
        let dyn_lists = self.prefs.dyn_input
            && self.prefs.dyn_prompt
            && !self.command_line.claimed
            && !self.lists_at_command_line()
            && self.tabs[self.active_tab].scene.drawing_feedback_shown();
        let allow_autocomplete = self.command_line_lists() && !dyn_lists;
        let dyn_capturing = self.dyn_capturing();

        // Dragged into the upper half of the drawing, the command line opens
        // its suggestion list downwards: above it the list has no room and
        // would cover the input row (#4476).
        let off = self.command_line.float_offset;
        let drawing_height = crate::ui::wrap_bar::dropdown_bounds(COMMAND_LINE_AREA_ID)
            .map_or(host_height, |b| b.height);
        let suggest_below = band == 0.0 && -off.y > drawing_height / 2.0;
        let command_line = self.command_line.view(
            &self.command_line_ui.history_content,
            &self.command_line_ui.recent_contents,
            host_height,
            crate::ui::command_line::CommandLineState {
                max_prompt_lines: self.recent_line_limit(band),
                show_autocomplete: allow_autocomplete && !suggest_below,
                show_inline_completion: inline_allowed,
                dyn_capturing,
                control_enabled: self.control.enabled,
                control_busy: self.control_busy(),
                pick_pending: self.pending_pick_label().is_some(),
                graph_open: self.panels_shown.show_node_graph,
                history_below: suggest_below,
            },
        );
        let base: Element<'a, Message> = if band > 0.0 {
            column![base, iced::widget::Space::new().width(Fill).height(band)]
                .width(Fill)
                .height(Fill)
                .into()
        } else {
            base
        };
        // The command line floats over the bottom of the drawing area
        // between the docks (not over a docked pallet, #3367), on the
        // Start page as over a drawing, so no band runs under it.
        // Hidden (COMMANDLINEHIDE / Ctrl+9), the field stays in the tree,
        // collapsed, so it keeps the keyboard; Dynamic Input shows the
        // prompt and the typing at the cursor.
        let command_line_overlay = if self.prefs.command_line_hidden {
            iced::widget::container(command_line)
                .width(Fill)
                .height(iced::Length::Fixed(0.0))
                .clip(true)
        } else if suggest_below {
            // In the upper half the box hangs from the input row's top
            // edge, its prompt lines under it (#4902).
            iced::widget::container(command_line)
                .width(Fill)
                .height(Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .align_y(iced::alignment::Vertical::Top)
                .padding(iced::Padding {
                    top: (drawing_height - (2.0 - off.y).max(0.0) - crate::ui::command_line::BAR_H).max(0.0),
                    right: (-2.0 * off.x).max(0.0),
                    bottom: 0.0,
                    left: (2.0 * off.x).max(0.0),
                })
        } else {
            // Floating: shift from the bottom centre by the dragged
            // offset (padding on one side moves a centred box by half).
            iced::widget::container(command_line)
                .width(Fill)
                .height(Fill)
                .align_x(iced::alignment::Horizontal::Center)
                .align_y(iced::alignment::Vertical::Bottom)
                .padding(iced::Padding {
                    top: 0.0,
                    right: (-2.0 * off.x).max(0.0),
                    bottom: if band > 0.0 { 2.0 } else { (2.0 - off.y).max(0.0) },
                    left: (2.0 * off.x).max(0.0),
                })
        };
        // The list under the input row hangs from the input row's bottom
        // edge, which is where the bottom padding above puts it.
        let suggestions_below = (suggest_below && !self.prefs.command_line_hidden).then(|| {
            iced::widget::container(
                iced::widget::container(self.command_line.suggestions(allow_autocomplete))
                    .width(Fill.max(self.command_line.width)),
            )
            .width(Fill)
            .height(Fill)
            .align_x(iced::alignment::Horizontal::Center)
            .align_y(iced::alignment::Vertical::Top)
            .padding(iced::Padding {
                top: (drawing_height - (2.0 - off.y).max(0.0)).max(0.0),
                right: (-2.0 * off.x).max(0.0),
                bottom: 0.0,
                left: (2.0 * off.x).max(0.0),
            })
        });
        let command_line_overlay =
            crate::ui::wrap_bar::PosReport::new(COMMAND_LINE_AREA_ID, command_line_overlay);
        let stack = iced::widget::stack![base, command_line_overlay];
        match suggestions_below {
            Some(list) => stack.push(list),
            None => stack,
        }
        .width(Fill)
        .height(Fill)
        .into()
    }

    /// Wraps `content` in a persistent `mouse_area` that tracks command-line
    /// move, width-resize, and history-resize drags. The wrapper stays in the
    /// tree while nothing is dragged so the grip never loses double-clicks (#3491).
    fn wrap_command_line_drag<'a>(&'a self, content: Element<'a, Message>) -> Element<'a, Message> {
        let mut area = mouse_area(content);
        if self.command_line_ui.command_line_moving {
            area = area
                .on_move(|v0| Message::CommandLine(CommandLineMsg::MoveMove(v0)))
                .on_release(Message::CommandLine(CommandLineMsg::MoveRelease))
                .interaction(iced::mouse::Interaction::Grabbing);
        } else if self.command_line_ui.command_line_width_resizing {
            area = area
                .on_move(|v0| Message::CommandLine(CommandLineMsg::WidthMove(v0)))
                .on_release(Message::CommandLine(CommandLineMsg::WidthRelease))
                .interaction(iced::mouse::Interaction::ResizingHorizontally);
        } else if self.command_line_ui.command_history_resizing {
            area = area
                .on_move(|v0| Message::CommandHistory(CommandHistoryMsg::ResizeMove(v0)))
                .on_release(Message::CommandHistory(CommandHistoryMsg::ResizeRelease))
                .interaction(iced::mouse::Interaction::ResizingVertically);
        }
        area.into()
    }

    /// Translucent drop-zone overlay shown while an external file is dragged over a window.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn file_drop_overlay_for<'a>(
        &self,
        win_id: window::Id,
    ) -> Option<Element<'a, Message>> {
        (self.windows.file_drop_hover_window == Some(win_id)).then(file_drop_overlay)
    }

    /// The window without a system frame: invisible edges to resize it by
    /// and, while a dialog's backdrop `covered` the title bar, its window
    /// buttons and empty space laid over the backdrop, so the window can
    /// still be moved, maximized or closed. The tree keeps one shape either
    /// way, so maximizing loses no widget state.
    fn with_window_frame<'a>(
        &self,
        top: Element<'a, Message>,
        covered: bool,
    ) -> Element<'a, Message> {
        if !self.draws_title_bar() {
            return top;
        }
        let controls: Element<'a, Message> = if covered {
            crate::ui::title_bar::controls(self.windows.main_maximized, self.windows.title_bar_pressed)
        } else {
            iced::widget::Space::new().width(0).height(0).into()
        };
        // The drawn maximize button answers as the system's only while
        // nothing of the app's lies over it.
        #[cfg(target_os = "windows")]
        crate::ui::title_bar::windows::set_maximize_free(
            !covered && !self.title_buttons_overlaid(),
        );
        // Without a system frame and not maximized, the window's outline.
        let outlined = crate::ui::title_bar::frameless() && !self.windows.main_maximized;
        #[cfg(not(target_arch = "wasm32"))]
        let active = self.windows.focused_window.is_some()
            && self.windows.focused_window == self.windows.main_window;
        #[cfg(target_arch = "wasm32")]
        let active = false;
        let framed = crate::ui::title_bar::window_outline(
            iced::widget::stack![top, controls],
            if outlined {
                crate::ui::style::kit_metrics::line()
            } else {
                0.0
            },
            active,
        );
        crate::ui::title_bar::with_resize_edges(
            framed,
            crate::ui::title_bar::app_draws_edges() && !self.windows.main_maximized,
        )
    }

    /// Whether something of the app's lies over the title bar's window
    /// buttons: an open ribbon dropdown or menu, or a floating pallet.
    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    pub(in crate::app) fn title_buttons_overlaid(&self) -> bool {
        let right = self.win_size.0;
        let left = right - crate::ui::title_bar::buttons_width();
        let bottom = crate::ui::title_bar::bar_height();
        self.ribbon.open_dropdown.is_some()
            || self.ribbon.menu_open()
            || self
                .dock_ui.dock
                .floating
                .iter()
                .any(|f| f.x < right && f.x + f.w > left && f.y < bottom)
    }

    /// Measured outer pixel bounds for whichever shared modal is visible, used
    /// to keep its frame on-screen while dragging.
    pub(crate) fn modal_outer_size(&self) -> Option<(f32, f32)> {
        let size = self.modal_frame.modal_content_size?;
        // Frame padding is 10 px per side; title + body spacing is 30 px.
        Some((size.width + 20.0, size.height + 50.0))
    }
}

impl OpenCADStudio {
    /// The open drawings for the Quick Access Switch Windows menu, as
    /// (tab index, name, is the current one); empty while that menu is
    /// closed.
    fn open_drawing_names(&self) -> Vec<(usize, String, bool)> {
        if self.ribbon.open_dropdown.as_deref() != Some(crate::ui::ribbon::QAT_SWITCH_ID) {
            return Vec::new();
        }
        self.tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| !tab.is_start)
            .map(|(index, tab)| (index, tab.tab_display_name(), index == self.active_tab))
            .collect()
    }

    /// Whether typed text may open the command suggestions. A clicked box
    /// waiting for its opposite corner takes the text as its answer (Fence /
    /// WPolygon / CPolygon), not as the start of a command name.
    /// The last key is younger than INPUTSEARCHDELAY: the list waits.
    pub(in crate::app) fn input_search_pending(&self) -> bool {
        self.command_line.typed_at.is_some_and(|at| {
            at.elapsed() < std::time::Duration::from_millis(self.prefs.input_search_delay_ms)
        })
    }

    pub(in crate::app) fn autocomplete_allowed(&self) -> bool {
        let tab = &self.tabs[self.active_tab];
        self.grip_edit.grip_pending.is_none()
            && !self.box_corner_prompt_pending()
            && (tab.active_cmd.is_none() || self.command_line.has_contextual_suggestions())
    }

    /// Whether the matches for what is typed are listed now, at the cursor or
    /// at the command line.
    pub(in crate::app) fn command_line_lists(&self) -> bool {
        self.autocomplete_allowed() && !self.input_search_pending()
    }

    /// Whether the value boxes of Dynamic Input show at the cursor.
    fn dyn_boxes_shown(&self) -> bool {
        let i = self.active_tab;
        let tab = &self.tabs[i];
        // A pick step (object selection) has no input box, but still shows
        // its prompt ("Select first object …") near the cursor as a hint.
        let dyn_picks_object = tab
            .active_cmd
            .as_ref()
            .map(|c| {
                c.needs_entity_pick()
                    || c.object_point_pick()
                        .is_some_and(|c| c.needs_structure_point_pick())
            })
            .unwrap_or(false);
        #[cfg(not(target_arch = "wasm32"))]
        let plugin_grip_active = tab.active_plugin_grip.is_some();
        #[cfg(target_arch = "wasm32")]
        let plugin_grip_active = false;
        self.prefs.dyn_input
            && tab.scene.drawing_feedback_shown()
            && (tab.active_cmd.is_some() || tab.active_grip.is_some() || plugin_grip_active)
            && (!tab.dyn_fields.is_empty() || dyn_picks_object)
            && !self.dyn_pointer_tooltip_hidden(i)
    }

    /// Whether the prompt and what is typed show at the cursor, with no
    /// value boxes.
    fn cursor_prompt_shown(&self) -> bool {
        let tab = &self.tabs[self.active_tab];
        !self.dyn_boxes_shown()
            && self.prefs.dyn_input
            && (self.prefs.command_line_hidden || self.prefs.dyn_prompt)
            && tab.scene.drawing_feedback_shown()
            && (tab.active_cmd.is_some()
                || self.pending.pending_setvar.is_some()
                || !self.command_line.input.is_empty())
    }

    /// The first matches for what is typed, as the command line lists them,
    /// and the highlighted one. Five rows, scrolled so the highlighted match
    /// stays in them. Text typed at a clicked box answers it (Fence /
    /// WPolygon / CPolygon): no command names are offered, as on the command
    /// line. None while the command line lists them itself.
    fn cursor_list_rows(&self) -> (Vec<crate::ui::command_line::CursorRow>, usize) {
        if self.command_line.input.trim().is_empty()
            || self.lists_at_command_line()
            || !self.command_line_lists()
            || self.command_line.cursor_list_closed()
        {
            (Vec::new(), 0)
        } else {
            self.command_line.dynamic_prompt_rows()
        }
    }

    /// Whether the matches are listed at the command line, also for what is
    /// typed in the drawing: chosen in Options, and only while it shows
    /// (Ctrl+9). Else they are listed at the cursor.
    fn lists_at_command_line(&self) -> bool {
        self.prefs.suggestions_at_command_line && !self.prefs.command_line_hidden
    }

    /// Whether the list of matches is open at the cursor.
    pub(in crate::app) fn cursor_list_open(&self) -> bool {
        self.cursor_prompt_shown() && !self.cursor_list_rows().0.is_empty()
    }

    pub(super) fn focus_cmd_input(&self) -> Task<Message> {
        if self.table_edit_ui.table_cell_editor.is_some() {
            return self.unfocus_widgets();
        }
        iced::widget::operation::focus(iced::widget::Id::new(crate::ui::command_line::CMD_INPUT_ID))
    }

    pub(super) fn unfocus_widgets(&self) -> Task<Message> {
        iced::advanced::widget::operate(iced::advanced::widget::operation::focusable::unfocus())
    }
}


// ── Layout context-menu overlay ────────────────────────────────────────────

// ── Canvas-relative overlay positioning ────────────────────────────────────

/// The open value list: a heading and one row per table row, the chosen row
/// marked. Its width comes from the lines it shows, never from the canvas.
fn value_list_panel(popup: &crate::app::visibility::TablePopup) -> Element<'_, Message> {
    let mut col = column![text(popup.header.clone())
        .size(12)
        .wrapping(iced::widget::text::Wrapping::None)]
    .spacing(2);
    for (idx, name) in popup.rows.iter().enumerate() {
        let mark: Element<'_, Message> = if popup.current == Some(idx) {
            crate::ui::icons::themed_check_cell(true)
        } else {
            Space::new().width(11).into()
        };
        col = col.push(
            button(
                row![
                    container(mark).width(16),
                    text(name)
                        .size(12)
                        .wrapping(iced::widget::text::Wrapping::None)
                ]
                .spacing(2)
                .align_y(iced::Center),
            )
            .on_press(Message::Table(TableMsg::RowPick(idx)))
            .padding([3, 10])
            .width(Fill),
        );
    }
    container(
        iced::widget::scrollable(col)
            .height(iced::Length::Shrink)
            .width(iced::Length::Fixed(table_popup_width(
                &popup.header,
                &popup.rows,
            ))),
    )
    .padding(2)
    .id(iced::widget::Id::new("value-list"))
    .into()
}

/// The value list is as wide as the widest line it shows, plus the marker
/// column and the padding around it, and it has no opinion about the canvas.
fn table_popup_width(header: &str, rows: &[String]) -> f32 {
    let widest = rows
        .iter()
        .map(|row| row.chars().count())
        .max()
        .unwrap_or(0)
        .max(header.chars().count());
    (widest as f32 + 2.0) * 7.0 + 24.0
}

#[cfg(test)]
mod tests;

/// The objects in a REFEDIT session's working set: the checked-out copies and
/// objects added with REFSET still in it, and everything created in the
/// space since.
/// REFSET, checkout, edits and history replay advance the geometry epoch.
/// Camera moves and pointer updates can reuse the previous count.
fn refedit_working_set_count(
    session: &crate::modules::draw::modify::refedit::RefEditSession,
    tab: &DocumentTab,
) -> usize {
    let scene = &tab.scene;
    let epoch = scene.epochs.geometry_epoch;
    let space = scene.current_layout_block_handle_pub();
    if let Some((cached_epoch, cached_space, count)) = tab.refedit_count.get() {
        if (cached_epoch, cached_space) == (epoch, space) {
            return count;
        }
    }
    let count = scene
        .session.document
        .entities()
        .filter(|entity| {
            entity.common().owner_handle == space && session.in_working_set(entity.common().handle)
        })
        .count();
    tab.refedit_count.set(Some((epoch, space, count)));
    count
}

impl OpenCADStudio {
    /// Whether the dynamic-input fields, the MText preview or an inline text
    /// edit take the keystrokes: the command-line field is read-only then.
    pub(in crate::app) fn dyn_capturing(&self) -> bool {
        let tab = &self.tabs[self.active_tab];
        // Dynamic input captures keystrokes when its fields are showing,
        // so the command-line field must release focus / its on_input.
        // The MText preview also captures keystrokes (typing edits it), so the
        // command line must likewise release its on_input there.
        let interactive_value_grip = tab.active_grip.as_ref().is_some_and(|grip| {
            grip.mode.uses_scalar_dynamic_input()
        });
        // A plugin's custom grip shows the same distance/angle fields
        // (`dyn_boxes_shown`), so its digits must stay in them too.
        #[cfg(not(target_arch = "wasm32"))]
        let plugin_grip_active = tab.active_plugin_grip.is_some();
        #[cfg(target_arch = "wasm32")]
        let plugin_grip_active = false;
        (self.prefs.dyn_input
            && (tab.active_cmd.is_some() || tab.active_grip.is_some() || plugin_grip_active)
            && !tab.dyn_fields.is_empty()
            && !interactive_value_grip
            && !self.command_line.claimed)
            || self.mtext_editor.as_ref().is_some_and(|e| e.show_preview)
            || self.text_inline.is_some()
    }
}

impl OpenCADStudio {
    /// VPHIGHLIGHT: the Model viewport to outline and the outline's alpha.
    /// The one under the pointer (only with several viewports; none while
    /// the pointer is away), or the active one while the pointer is on the
    /// chip's outline switch, so each wheel step shows on it at once.
    pub(in crate::app) fn model_viewport_outline(
        &self,
        tab: &DocumentTab,
    ) -> Option<(iced::Rectangle, f32)> {
        if !self.theme.model_space.viewport_hover_highlight {
            return None;
        }
        let selection = tab.scene.selection.borrow();
        let (vw, vh) = selection.view.vp_size;
        let input = &selection.input;
        let cursor = (!input.pointer_away)
            .then_some(input.last_move_pos)
            .flatten();
        let rect = if self.outline_switch_hover && tab.scene.view_state.model_tiles.borrow().len() > 1 {
            Some(tab.scene.active_model_tile_bounds(vw, vh))
        } else {
            tab.scene.hovered_model_pane_px(vw, vh, cursor)
        };
        rect.map(|r| {
            (
                r,
                f32::from(self.theme.model_space.viewport_hover_opacity.min(100)) / 100.0,
            )
        })
    }
}

impl OpenCADStudio {
    /// The Quick Select dialog's content, when it is open (tests render it
    /// headless; the app shows it in its tool window).
    #[cfg(test)]
    pub(in crate::app) fn qselect_dialog(&self) -> Option<Element<'_, Message>> {
        let state = self.dialogs.qselect.as_ref()?;
        Some(qselect_tool_content(
            state,
            self.selection_ui.transparent_select.as_deref(),
            self.set_target_row(state.target, state.result, &state.set_name),
            self.modal_frame.modal_resize,
        ))
    }
}
