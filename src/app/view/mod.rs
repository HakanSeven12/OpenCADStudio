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

/// Invisible event surface for accurate point picking. MouseArea emits a
/// positionless press message; capturing the cursor in the actual button
/// event avoids using the previous hover location when clicking quickly.
#[derive(Debug, Clone, Copy)]
struct ViewportPickSurface {
    /// Keep a selection box following the pointer past the canvas edge (#3365).
    follow_selection: bool,
    paper: bool,
}

#[derive(Default)]
struct ViewportPointerState {
    middle_drag: bool,
    left_drag: bool,
    /// The left button is down from the click that activated the application.
    activating: bool,
    position: Option<iced::Point>,
}

impl ViewportPointerState {
    fn event_cursor(
        &mut self,
        event: &iced::mouse::Event,
        fallback: iced::mouse::Cursor,
    ) -> iced::mouse::Cursor {
        // iced passes the final window cursor to every event in a batch.
        // Preserve event order: a press must see the preceding CursorMoved,
        // never the cursor from a later move in that same batch.
        match event {
            iced::mouse::Event::CursorMoved { position } => self.position = Some(*position),
            iced::mouse::Event::CursorLeft => self.position = None,
            _ => {}
        }
        // An overlay can deliberately hide/levitate the base cursor. Retain
        // that ownership even though we know a historical pointer position.
        if !matches!(fallback, iced::mouse::Cursor::Available(_)) {
            return fallback;
        }
        self.position
            .map(iced::mouse::Cursor::Available)
            .unwrap_or(fallback)
    }

    /// Whether `event` belongs to the click that brought the application to
    /// the front, which does nothing in the drawing. The release goes with its
    /// press: on its own it would still place a hot grip.
    fn takes_activating_click(
        &mut self,
        event: &iced::mouse::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> bool {
        use iced::mouse::{Button, Event as Mouse};
        match event {
            Mouse::ButtonPressed(Button::Left) => {
                self.activating =
                    cursor.is_over(bounds) && crate::input::activation::last_press_activated();
                self.activating
            }
            Mouse::ButtonReleased(Button::Left) => {
                std::mem::take(&mut self.activating) && cursor.is_over(bounds)
            }
            _ => false,
        }
    }
}

/// Width of the floating Test Block widget panel, including its padding.
const TEST_WIDGET_PANEL_W: f32 = 202.0;
const TEST_WIDGET_ROW_H: f32 = 26.0;
const TEST_WIDGET_ROW_GAP: f32 = 6.0;
const TEST_WIDGET_PAD: f32 = 6.0;

/// Height of the floating Test Block widget panel for the rows it shows.
fn test_block_widgets_height(widgets: &super::visibility::TestBlockWidgets) -> f32 {
    let rows = widgets.visibility.is_some() as usize + widgets.lookup.is_some() as usize;
    if rows == 0 {
        return 0.0;
    }
    TEST_WIDGET_PAD * 2.0
        + rows as f32 * TEST_WIDGET_ROW_H
        + (rows - 1) as f32 * TEST_WIDGET_ROW_GAP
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

/// Floating lists for the Test Block window: the current visibility state
/// and lookup value stay on screen instead of living only on a grip of the
/// selected reference.
fn test_block_widgets_panel<'a>(
    widgets: &super::visibility::TestBlockWidgets,
) -> Element<'a, Message> {
    let mut col = column![].spacing(TEST_WIDGET_ROW_GAP);
    if let Some(widget) = &widgets.visibility {
        col = col.push(test_block_widget_picker(
            widget,
            "test-block-visibility",
            |v0| Message::BlockStatePick(BlockStatePickMsg::TestVisibilityPick(v0)),
        ));
    }
    if let Some(widget) = &widgets.lookup {
        col = col.push(test_block_widget_picker(
            widget,
            "test-block-lookup",
            |v0| Message::BlockStatePick(BlockStatePickMsg::TestLookupPick(v0)),
        ));
    }
    container(col)
        .padding(TEST_WIDGET_PAD)
        .width(iced::Length::Fixed(TEST_WIDGET_PANEL_W))
        .style(|theme: &Theme| {
            let palette = theme.palette();
            container::Style {
                background: Some(Background::Color(palette.background.weak.color)),
                border: Border {
                    color: palette.background.neutral.color,
                    width: 1.0,
                    radius: 4.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

fn test_block_widget_picker<'a>(
    widget: &super::visibility::TestWidget,
    id: &'static str,
    on_pick: fn(usize) -> Message,
) -> Element<'a, Message> {
    let labels = widget.items.clone();
    container(
        crate::ui::dropdown_list::pick_list(
            widget.current,
            (0..widget.items.len()).collect::<Vec<_>>(),
            move |idx: &usize| labels.get(*idx).cloned().unwrap_or_default(),
        )
        .on_select(on_pick)
        .placeholder(widget.label.clone())
        .text_size(12)
        .padding([4, 6])
        .width(Fill),
    )
    .id(iced::widget::Id::new(id))
    .into()
}

// Canvas events and the gesture subscription run on the same UI thread.
// Record the logical origin without capturing or republishing touch events.
#[cfg(target_os = "android")]
std::thread_local! {
    pub(super) static PINCH_ORIGIN: std::cell::Cell<Option<(iced::Point, Option<usize>)>> =
        const { std::cell::Cell::new(None) };
}

/// Pane-local point of a lone finger driving the cursor. Touch events stay
/// uncaptured: the gesture handler listens to them as well.
fn touch_cursor_move(event: &iced::Event, bounds: iced::Rectangle) -> Option<iced::Point> {
    use iced::touch::Event as Touch;
    match event {
        iced::Event::Touch(
            Touch::FingerPressed { position, .. } | Touch::FingerMoved { position, .. },
        ) if bounds.contains(*position) => Some(iced::Point::new(
            position.x - bounds.x,
            position.y - bounds.y,
        )),
        _ => None,
    }
}

impl iced::widget::canvas::Program<Message> for ViewportPickSurface {
    type State = ViewportPointerState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<Message>> {
        use iced::mouse::{Button, Event as Mouse};
        use iced::widget::canvas::Action;
        if let Some(local) = touch_cursor_move(event, bounds) {
            #[cfg(target_os = "android")]
            PINCH_ORIGIN.with(|origin| origin.set(Some((bounds.position(), None))));
            return Some(Action::publish(Message::Viewport(ViewportMsg::Move(local))));
        }
        let iced::Event::Mouse(event) = event else {
            return None;
        };
        let cursor = state.event_cursor(event, cursor);
        if state.takes_activating_click(event, bounds, cursor) {
            return Some(Action::capture());
        }
        match event {
            Mouse::ButtonPressed(Button::Left) => cursor.position_in(bounds).map(|position| {
                state.left_drag = true;
                let window_position = position + iced::Vector::new(bounds.x, bounds.y);
                #[cfg(target_os = "windows")]
                let time = crate::ui::title_bar::windows::take_left_press_time(window_position);
                #[cfg(not(target_os = "windows"))]
                let time = None;
                let press = if self.paper {
                    ViewportMsg::LayoutPressAt {
                        position,
                        window_position,
                        time: time.unwrap_or_else(iced::time::Instant::now),
                    }
                } else {
                    ViewportMsg::LeftPressAt(position)
                };
                Action::publish(Message::Viewport(press)).and_capture()
            }),
            Mouse::ButtonPressed(Button::Middle) => {
                state.middle_drag = cursor.is_over(bounds);
                None
            }
            // Motion comes from the event, not the final batch cursor, so the
            // MouseArea around this canvas reports no moves of its own. Left
            // uncaptured so it still tracks hover for `on_exit`. A middle
            // drag keeps following the pointer past the viewport edge.
            Mouse::CursorMoved { position }
                if cursor.is_over(bounds) || state.middle_drag || state.left_drag || self.follow_selection =>
            {
                Some(Action::publish(Message::Viewport(ViewportMsg::Move(iced::Point::new(
                    position.x - bounds.x,
                    position.y - bounds.y,
                )))))
            }
            Mouse::ButtonReleased(Button::Middle) if state.middle_drag => {
                state.middle_drag = false;
                (!cursor.is_over(bounds)).then(|| Action::publish(Message::Viewport(ViewportMsg::MiddleRelease)))
            }
            Mouse::ButtonReleased(Button::Left) if state.left_drag => {
                state.left_drag = false;
                (!cursor.is_over(bounds)).then(|| Action::publish(Message::Viewport(ViewportMsg::LeftRelease)))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _state: &Self::State,
        _renderer: &iced::Renderer,
        _theme: &iced::Theme,
        _bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        Vec::new()
    }
}

/// Input layer of one Model pane: keeps a pan or orbit that began in the pane
/// following the pointer past its edge, and hears the release there.
struct PaneDragSurface(usize);

impl iced::widget::canvas::Program<Message> for PaneDragSurface {
    type State = ViewportPointerState;

    fn update(
        &self,
        state: &mut Self::State,
        event: &iced::Event,
        bounds: iced::Rectangle,
        cursor: iced::mouse::Cursor,
    ) -> Option<iced::widget::canvas::Action<Message>> {
        use iced::mouse::{Button, Event as Mouse};
        use iced::widget::canvas::Action;
        if let Some(local) = touch_cursor_move(event, bounds) {
            #[cfg(target_os = "android")]
            PINCH_ORIGIN.with(|origin| origin.set(Some((bounds.position(), Some(self.0)))));
            return Some(Action::publish(Message::Pane(PaneMsg::Move(self.0, local))));
        }
        let iced::Event::Mouse(event) = event else {
            return None;
        };
        let cursor = state.event_cursor(event, cursor);
        if state.takes_activating_click(event, bounds, cursor) {
            return Some(Action::capture());
        }
        match event {
            Mouse::ButtonPressed(Button::Left) => cursor.position_in(bounds).map(|position| {
                state.left_drag = true;
                Action::publish(Message::Pane(PaneMsg::PressAt(self.0, position))).and_capture()
            }),
            Mouse::ButtonPressed(Button::Middle) => {
                state.middle_drag = cursor.is_over(bounds);
                None
            }
            Mouse::CursorMoved { position }
                if cursor.is_over(bounds) || state.middle_drag || state.left_drag =>
            {
                let local = iced::Point::new(position.x - bounds.x, position.y - bounds.y);
                Some(Action::publish(Message::Pane(PaneMsg::Move(self.0, local))))
            }
            Mouse::ButtonReleased(Button::Middle) if state.middle_drag => {
                state.middle_drag = false;
                (!cursor.is_over(bounds))
                    .then(|| Action::publish(Message::Pane(PaneMsg::MiddleRelease(self.0))))
            }
            Mouse::ButtonReleased(Button::Left) if state.left_drag => {
                state.left_drag = false;
                (!cursor.is_over(bounds)).then(|| Action::publish(Message::Pane(PaneMsg::Release(self.0))))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _state: &Self::State,
        _renderer: &iced::Renderer,
        _theme: &iced::Theme,
        _bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        Vec::new()
    }
}

use std::sync::Arc;

mod controls;
mod cursor_prompt;
mod modal;
mod toolbars;
pub(in crate::app) mod overlay;
mod viewcube;

use controls::{dyn_component_value, viewport_controls, VP_INSET};
use overlay::{
    mtext_editor_overlay, position_canvas_overlay, position_canvas_overlay_near_cursor,
    qselect_tool_content, qselect_tool_title, text_inline_overlay, viewport_context_menu_overlay,
    viewport_quad_overlay,
};
use viewcube::{viewcube_nav_controls, viewcube_ucs_picker, UCS_PICKER_W};
use crate::ui::window::shortcuts::ShortcutMsg;
use crate::ui::window::options::OptionsMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::properties::PropMsg;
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
use crate::ui::messages::OsWindowMsg;
#[cfg(target_arch = "wasm32")]
use crate::ui::messages::WebMsg;
use crate::ui::messages::RecentMsg;
use crate::ui::messages::TabMsg;
use crate::ui::messages::FileOpenMsg;
use crate::ui::messages::ThumbnailCaptureMsg;
use crate::ui::messages::StartPageMsg;
use crate::ui::messages::PerfMsg;
use crate::ui::messages::FramePulseMsg;
use crate::ui::messages::ColorWindowMsg;
use crate::ui::messages::BackgroundMsg;
use crate::ui::messages::PlatformMsg;
use crate::ui::messages::WindowMsg;
use crate::ui::messages::BlockStatePickMsg;
use crate::ui::messages::GestureMsg;
use crate::ui::messages::DocumentFileMsg;
use crate::ui::messages::ChromeMsg;

// Re-export the text-input element ids so sibling modules can address them at
// the `view::` path as before the split.
pub(in crate::app) use overlay::{MTEXT_TEXT_ID, TEXT_INLINE_ID};

pub(in crate::app) const VIEWPORT_CAPTURE_BOUNDS_ID: &str = "viewport-capture-bounds";

/// The area the command line floats over, measured for its suggestion list.
const COMMAND_LINE_AREA_ID: &str = "command_line_area";

const VIEWCUBE_HIT_SIZE: f32 = VIEWCUBE_REGION_PX;

/// `iced::time::every`, except on the web, where each period rides its own
/// `setInterval`: iced's wasm `every` shares wasmtimer's one driver, which
/// stops for good once enough of its armed timeouts were replaced, and with
/// it the control poll that carries the embed bridge, web automation and
/// drop-open — a few seconds after load (#1775, #3882).
#[cfg(not(target_arch = "wasm32"))]
pub(in crate::app) fn every(period: std::time::Duration) -> Subscription<iced::time::Instant> {
    iced::time::every(period)
}

#[cfg(target_arch = "wasm32")]
pub(in crate::app) fn every(period: std::time::Duration) -> Subscription<()> {
    Subscription::run_with(period, |period| {
        use iced::futures::StreamExt;
        use wasm_bindgen::{closure::Closure, JsCast};

        struct Interval {
            id: Option<i32>,
            _tick: Closure<dyn FnMut()>,
        }
        impl Drop for Interval {
            fn drop(&mut self) {
                if let (Some(id), Some(window)) = (self.id, web_sys::window()) {
                    window.clear_interval_with_handle(id);
                }
            }
        }

        let (sender, ticks) = iced::futures::channel::mpsc::unbounded();
        let tick = Closure::<dyn FnMut()>::new(move || {
            let _ = sender.unbounded_send(());
        });
        let millis = i32::try_from(period.as_millis()).unwrap_or(i32::MAX);
        let id = web_sys::window().and_then(|window| {
            window
                .set_interval_with_callback_and_timeout_and_arguments_0(
                    tick.as_ref().unchecked_ref(),
                    millis,
                )
                .ok()
        });
        // The interval lives as long as the stream iced holds.
        let interval = Interval { id, _tick: tick };
        ticks.map(move |()| {
            let _ = &interval;
        })
    })
}

/// Desktop UI-font changes while running. Linux listens for the Settings
/// portal's `SettingChanged` (no portal: restart to apply). Windows exposes no
/// change notification through iced, but the metrics read is a cheap system
/// call, so it is polled. macOS has no user-adjustable UI font, and the web
/// build follows the font it loads for the UI language.
fn ui_font_changes() -> Subscription<Message> {
    #[cfg(target_os = "linux")]
    return Subscription::run(crate::sys::ui_font::change_signals)
        .map(|()| Message::Platform(PlatformMsg::UiFontSettingsChanged));
    #[cfg(target_os = "windows")]
    return every(std::time::Duration::from_secs(2))
        .map(|_| Message::Platform(PlatformMsg::UiFontSettingsChanged));
    #[allow(unreachable_code)]
    Subscription::none()
}

fn terminate_requests() -> Subscription<Message> {
    #[cfg(unix)]
    return Subscription::run(crate::sys::terminate_requests).map(|()| Message::Terminate);
    #[allow(unreachable_code)]
    Subscription::none()
}

#[cfg(target_os = "android")]
fn android_open_worker() -> impl iced::futures::Stream<Item = std::path::PathBuf> {
    iced::stream::channel(
        32,
        |mut sender: iced::futures::channel::mpsc::Sender<std::path::PathBuf>| async move {
            std::thread::spawn(move || loop {
                while let Some(path) = rfd_android::take_pending_open() {
                    if sender.try_send(path).is_err_and(|e| e.is_disconnected()) {
                        return;
                    }
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            });
            iced::futures::future::pending::<()>().await;
        },
    )
}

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

/// `main_window_event`, after watching the keys for Windows Alt codes
/// (#3317); kept out of `main_window_event` so tests never type keys.
fn window_event(
    ev: iced::Event,
    status: iced::event::Status,
    win_id: window::Id,
) -> Option<Message> {
    #[cfg(windows)]
    if let iced::Event::Keyboard(key) = &ev {
        crate::app::alt_code::observe(key);
    }
    main_window_event(ev, status, win_id)
}

/// The app-wide input events: keys for the command line and shortcuts,
/// pointer presses, window changes. Split out of `subscription` so tests
/// can feed it real events.
pub(crate) fn main_window_event(
    ev: iced::Event,
    status: iced::event::Status,
    win_id: window::Id,
) -> Option<Message> {
    #[cfg(not(target_arch = "wasm32"))]
    let is_main = crate::app::tool_windows::is_main_window(win_id);
    #[cfg(target_arch = "wasm32")]
    let is_main = true;
    window_event_with_context(ev, status, win_id, is_main)
}

/// Classify an event using the window identity resolved by the caller.
pub(crate) fn window_event_with_context(
    ev: iced::Event,
    status: iced::event::Status,
    win_id: window::Id,
    #[cfg_attr(target_arch = "wasm32", allow(unused_variables))] is_main: bool,
) -> Option<Message> {
    use iced::event::Status;
    #[cfg(not(target_arch = "wasm32"))]
    let is_doc_win = crate::app::tool_windows::is_document_window(win_id);
    #[cfg(target_arch = "wasm32")]
    let is_doc_win = false;
    // A pallet's window dragged by its title bar: its raw pointer, which the
    // system keeps sending while the button is held, even outside it.
    #[cfg(not(target_arch = "wasm32"))]
    if crate::app::tool_windows::pointer_feed() == Some(win_id) {
        use crate::ui::dock::DockMsg;
        match ev {
            iced::Event::Mouse(iced::mouse::Event::CursorMoved { position }) => {
                return Some(Message::Dock(DockMsg::WindowPointer(win_id, position)));
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                crate::ui::ribbon::keytip_pointer_pressed();
                return Some(Message::Dock(DockMsg::WindowRelease(win_id)));
            }
            iced::Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            }) => return Some(Message::Dock(DockMsg::DragCancel)),
            _ => {}
        }
    }
    match ev {
        // The pointer over a window of its own: an auto-hiding pallet's
        // window folds while it is away.
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Mouse(iced::mouse::Event::CursorEntered) if !is_main => Some(Message::Dock(
            crate::ui::dock::DockMsg::WindowHover(win_id, true),
        )),
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Mouse(iced::mouse::Event::CursorLeft) if !is_main => Some(Message::Dock(
            crate::ui::dock::DockMsg::WindowHover(win_id, false),
        )),
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(_))
            if crate::ui::ribbon::keytips_active() =>
        {
            crate::ui::ribbon::keytip_pointer_pressed();
            Some(Message::Ribbon(RibbonMsg::KeyTip(crate::ui::ribbon::KeyTipInput::Hide)))
        }
        iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
            crate::ui::ribbon::keytip_pointer_pressed();
            Some(Message::Prop(PropMsg::PointerPressed))
        }
        // A popup (a tab's right-click menu) that the press closed still
        // takes the release of that press, so the viewport never hears it.
        iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left))
            if status == Status::Captured && (is_main || is_doc_win) =>
        {
            crate::ui::ribbon::keytip_pointer_pressed();
            Some(Message::Viewport(ViewportMsg::LeftReleaseCaptured))
        }
        iced::Event::Mouse(
            iced::mouse::Event::ButtonPressed(_)
            | iced::mouse::Event::ButtonReleased(_)
            | iced::mouse::Event::WheelScrolled { .. },
        ) => {
            crate::ui::ribbon::keytip_pointer_pressed();
            None
        }
        iced::Event::Window(window::Event::CloseRequested) => {
            Some(Message::Window(WindowMsg::CloseRequested(win_id)))
        }
        iced::Event::Window(window::Event::Closed) => Some(Message::OsWindow(OsWindowMsg::Closed(win_id))),
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::Resized(sz)) if !is_main => {
            Some(Message::OsWindow(OsWindowMsg::Resized(win_id, sz.width, sz.height)))
        }
        // The main window's moves too: dialogs open over it (`os_window_moved`).
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::Moved(at)) => Some(Message::OsWindow(OsWindowMsg::Moved(win_id, at))),
        // Keys typed in a window of its own stay with its widgets; only Esc,
        // an unclaimed Enter and a list's arrow keys reach its dialog.
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            modifiers,
            text,
            repeat,
            ..
        }) if !is_main && !is_doc_win => {
            let name = match key {
                keyboard::Key::Character(ref value)
                    if status == Status::Ignored
                        && !repeat
                        && !modifiers.control()
                        && !modifiers.alt()
                        && !modifiers.logo()
                        && text
                            .as_deref()
                            .is_some_and(|s| s.eq_ignore_ascii_case(value.as_str()))
                        && ["s", "n", "c"]
                            .iter()
                            .any(|s| value.eq_ignore_ascii_case(s)) =>
                {
                    return Some(Message::OsWindow(OsWindowMsg::Key(win_id, value.to_ascii_uppercase())));
                }
                // Ctrl+A and F2 of a pallet's list (the Layer manager selects
                // every row, renames the current one); a text field keeps them.
                keyboard::Key::Character(ref value)
                    if status == Status::Ignored
                        && modifiers.command()
                        && value.eq_ignore_ascii_case("a") =>
                {
                    "CTRL+A"
                }
                keyboard::Key::Named(keyboard::key::Named::F2) if status == Status::Ignored => "F2",
                // An open drop-down list took it to close itself.
                keyboard::Key::Named(keyboard::key::Named::Escape)
                    if status == Status::Captured
                        && crate::ui::dropdown_list::take_dropdown_escape_captured() =>
                {
                    return None;
                }
                keyboard::Key::Named(keyboard::key::Named::Escape) => "ESCAPE",
                // Not the repeats of a held key: the Enter that opened a dialog
                // must not answer it too.
                keyboard::Key::Named(keyboard::key::Named::Enter)
                    if status == Status::Ignored && !repeat =>
                {
                    "ENTER"
                }
                // A list's or a grid's arrow keys, with Shift for a list that
                // extends its selection; a focused text field keeps them.
                keyboard::Key::Named(
                    named @ (keyboard::key::Named::ArrowUp
                    | keyboard::key::Named::ArrowDown
                    | keyboard::key::Named::ArrowLeft
                    | keyboard::key::Named::ArrowRight),
                ) if status == Status::Ignored => {
                    let arrow = match named {
                        keyboard::key::Named::ArrowUp => "ARROWUP",
                        keyboard::key::Named::ArrowDown => "ARROWDOWN",
                        keyboard::key::Named::ArrowLeft => "ARROWLEFT",
                        _ => "ARROWRIGHT",
                    };
                    if modifiers.shift() {
                        return Some(Message::OsWindow(OsWindowMsg::Key(
                            win_id,
                            format!("SHIFT+{arrow}"),
                        )));
                    }
                    arrow
                }
                // Tab and Shift+Tab step through a dialog's text fields; a
                // text editor that takes Tab keeps it.
                keyboard::Key::Named(keyboard::key::Named::Tab) if status == Status::Ignored => {
                    if modifiers.shift() {
                        "SHIFT+TAB"
                    } else {
                        "TAB"
                    }
                }
                // A pallet's list in a window of its own (the External
                // References list detaches on Delete); a text field keeps it.
                keyboard::Key::Named(keyboard::key::Named::Delete) if status == Status::Ignored => {
                    "DELETE"
                }
                _ => return None,
            };
            Some(Message::OsWindow(OsWindowMsg::Key(win_id, name.to_string())))
        }
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Keyboard(keyboard::Event::KeyReleased { .. }) if !is_main && !is_doc_win => {
            None
        }
        iced::Event::Window(window::Event::Resized(sz)) => {
            Some(Message::Window(WindowMsg::Resized(sz.width, sz.height)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::Opened { scale_factor, .. }) if !is_main => {
            Some(Message::OsWindow(OsWindowMsg::Scale(win_id, scale_factor)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::Rescaled(scale_factor)) if !is_main => {
            Some(Message::OsWindow(OsWindowMsg::Scale(win_id, scale_factor)))
        }
        // The ribbon's arrows sit on whole physical pixels.
        iced::Event::Window(window::Event::Opened {
            scale_factor, size, ..
        }) => {
            crate::ui::icons::set_scale_factor(scale_factor);
            Some(Message::Window(WindowMsg::Opened(win_id, size.width, size.height)))
        }
        iced::Event::Window(window::Event::Rescaled(scale_factor)) => {
            crate::ui::icons::set_scale_factor(scale_factor);
            None
        }
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::FileHovered(_)) => {
            Some(Message::DocumentFile(DocumentFileMsg::FileHovered(win_id)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::FilesHoveredLeft) => Some(Message::DocumentFile(
            DocumentFileMsg::FilesHoveredLeft(win_id),
        )),
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::FileDropped(path)) => {
            Some(Message::DocumentFile(DocumentFileMsg::FileDroppedOn(win_id, path)))
        }
        #[cfg(target_arch = "wasm32")]
        iced::Event::Window(window::Event::FileDropped(path)) => {
            Some(Message::DocumentFile(DocumentFileMsg::FileDropped(path)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::DragEntered {
            mime_types,
            position,
        }) => Some(Message::Window(WindowMsg::DragEntered {
            window: win_id,
            mime_types,
            position,
        })),
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::DragMoved(position)) => {
            Some(Message::Window(WindowMsg::DragMoved {
                window: win_id,
                position,
            }))
        }
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::DragLeft) => {
            Some(Message::Window(WindowMsg::DragLeft(win_id)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        iced::Event::Window(window::Event::DragDropped {
            mime,
            data,
            position,
        }) => Some(Message::Window(WindowMsg::DragDropped {
            window: win_id,
            mime,
            data,
            position,
        })),
        iced::Event::Keyboard(keyboard::Event::KeyReleased { key, .. }) => {
            crate::ui::ribbon::keytip_key_released(&key).or_else(|| {
                matches!(key, keyboard::Key::Character(_)).then_some(Message::CommandLine(CommandLineMsg::HeldOverrideRelease))
            })
        }
        iced::Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => {
            // `command()` is Cmd on macOS, Ctrl elsewhere — the
            // platform multi-select modifier for the layer list.
            Some(Message::SetModifiers {
                shift: m.shift(),
                ctrl: m.command() || m.control(),
                alt: m.alt(),
            })
        }
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key,
            physical_key,
            modifiers,
            text,
            repeat,
            ..
        }) => {
            if let Some(keytip) = crate::ui::ribbon::keytip_key_pressed(&key, modifiers, repeat) {
                return keytip;
            }
            // The focused field has taken the letter; the text editor on the
            // drawing also wants to know its key (#6368).
            if status == Status::Captured {
                if let Some((letter, key)) =
                    crate::app::text_inline::arabic_key(text.as_deref(), &physical_key, modifiers.shift())
                {
                    return Some(Message::TextInline(crate::ui::messages::TextInlineMsg::TypedKey(letter, key)));
                }
            }
            #[cfg(target_arch = "wasm32")]
            let accel = modifiers.command();
            // AltGr reaches Windows apps as Ctrl+Alt, and a macOS
            // layout types some characters with Option: when such a
            // chord produces a printable glyph (`@`, `<`, `{` on many
            // European layouts) it is typing, not a shortcut. (#1236)
            let types_glyph = text.as_deref().is_some_and(|value| {
                !value.is_empty()
                    && value
                        .chars()
                        .all(|ch| !ch.is_control() && !ch.is_whitespace())
            });
            let altgr = modifiers.control() && modifiers.alt();
            let mac_option = cfg!(target_os = "macos")
                && modifiers.alt()
                && !modifiers.control()
                && !modifiers.logo();
            let shortcut_modifier = (modifiers.control() || modifiers.alt() || modifiers.logo())
                && !(types_glyph && (altgr || mac_option));
            // Any key that produces a printable glyph types it,
            // even when its logical key resolves to navigation
            // (NumLock-on Numpad8 / Numpad2 arrive as
            // ArrowUp / ArrowDown but still carry text "8" /
            // "2"). Checked before the Arrow / history arms so
            // those numpad digits aren't swallowed as history
            // navigation. Whitespace / control text (Space,
            // Enter, Tab) falls through to the named handlers.
            // The numpad decimal key emits the OS-layout separator
            // (a comma on German/European layouts), which the
            // coordinate parser rejects. Force it to a decimal point
            // from the physical key, independent of layout, unless the
            // user keeps the layout's character (Options › User
            // Preferences; there a comma separates coordinates, #3641).
            // A key an input method composes arrives without text: it is
            // the method's, and the focused field keeps it (#2835).
            if !shortcut_modifier
                && keypad_decimal_point()
                && status == Status::Ignored
                && text.as_deref().is_some_and(|t| !t.is_empty())
                && matches!(
                    physical_key,
                    keyboard::key::Physical::Code(
                        keyboard::key::Code::NumpadDecimal | keyboard::key::Code::NumpadComma
                    )
                )
            {
                return Some(Message::CommandLine(CommandLineMsg::AppendChar(".".to_string())));
            }
            if !shortcut_modifier && status == Status::Ignored {
                if let Some(t) = text.as_deref() {
                    if !t.is_empty() && t.chars().all(|c| !c.is_control() && !c.is_whitespace()) {
                        return Some(Message::CommandLine(CommandLineMsg::AppendChar(t.to_string())));
                    }
                }
            }
            let has_printable_text = text.as_deref().is_some_and(|value| {
                !value.is_empty()
                    && value
                        .chars()
                        .all(|ch| !ch.is_control() && !ch.is_whitespace())
            });
            let arrow = match &key {
                keyboard::Key::Named(keyboard::key::Named::ArrowUp) => Some(ArrowKey::Up),
                keyboard::Key::Named(keyboard::key::Named::ArrowDown) => Some(ArrowKey::Down),
                keyboard::Key::Named(keyboard::key::Named::ArrowLeft) => Some(ArrowKey::Left),
                keyboard::Key::Named(keyboard::key::Named::ArrowRight) => Some(ArrowKey::Right),
                _ => None,
            };
            if !has_printable_text && status == Status::Ignored {
                if let Some(direction) = arrow {
                    return Some(Message::ArrowKeyPressed {
                        direction,
                        shortcut: shortcut_key_name(&key, modifiers)?,
                        extend_selection: modifiers.shift(),
                    });
                }
            }
            if !has_printable_text
                && status == Status::Captured
                && matches!(arrow, Some(ArrowKey::Up | ArrowKey::Down))
                && !crate::ui::dropdown_list::take_dropdown_arrow_captured()
            {
                return Some(Message::CommandLine(CommandLineMsg::ArrowProbe {
                    direction: arrow?,
                    extend_selection: modifiers.shift(),
                }));
            }
            // A focused web text field needs the browser clipboard;
            // drawing shortcuts only run for ignored C/V events.
            #[cfg(target_arch = "wasm32")]
            if accel && status == Status::Captured {
                if let keyboard::Key::Character(value) = &key {
                    if value.eq_ignore_ascii_case("v") {
                        return Some(Message::Web(WebMsg::FieldPaste));
                    }
                    if value.eq_ignore_ascii_case("c") {
                        return Some(Message::Web(WebMsg::FieldCopy));
                    }
                }
            }
            // With an input method open (Bopomofo, Pinyin, ...) a character key
            // arrives without text and the method hands what it composes to the
            // focused field; it is not a shortcut, so the field keeps focus (#2835).
            #[cfg(not(target_arch = "wasm32"))]
            if status == Status::Ignored
                && !shortcut_modifier
                && text.as_deref().is_none_or(str::is_empty)
                && matches!(key, keyboard::Key::Character(_))
            {
                return None;
            }
            // An input method (Bopomofo, Pinyin, ...) takes the key, so
            // Ctrl+9 arrives without a logical key, or as the layout's own
            // letter (Bopomofo's ㄞ on the 9 key): name the chord from the
            // key's place on the keyboard instead (#4321, #4904).
            let physical = || {
                physical_glyph(&physical_key)
                    .filter(|_| shortcut_modifier)
                    .and_then(|glyph| shortcut_key_name(&glyph, modifiers))
            };
            let shortcut = match &key {
                keyboard::Key::Character(value) if !value.is_ascii() => {
                    physical().or_else(|| shortcut_key_name(&key, modifiers))
                }
                // A keypad digit names its digit whatever the key reports
                // with Ctrl held (#5046). With NumLock off the key is its
                // navigation key (Ctrl+9 there is Ctrl+PageUp, #5327).
                _ if !matches!(key, keyboard::Key::Named(_))
                    && matches!(&physical_key, keyboard::key::Physical::Code(code) if format!("{code:?}").starts_with("Numpad")) =>
                {
                    physical().or_else(|| shortcut_key_name(&key, modifiers))
                }
                _ => shortcut_key_name(&key, modifiers).or_else(physical),
            }?;
            if shortcut == "ESCAPE"
                && status == Status::Captured
                && crate::ui::dropdown_list::take_dropdown_escape_captured()
            {
                return None;
            }
            // A text field used Ctrl+Z or Ctrl+Y for its own text.
            if status == Status::Captured
                && crate::ui::kit::undo_or_redo(&key, physical_key, modifiers).is_some()
                && crate::ui::kit::take_undo_captured()
            {
                return None;
            }
            if status == Status::Ignored || crate::app::shortcuts::is_global_key(&shortcut) {
                return Some(Message::Shortcut(ShortcutMsg::Pressed(shortcut)));
            }
            // Only in the main window: there one field at a time has the focus,
            // while a field of another window leaves the command line its own.
            if is_main && crate::app::shortcuts::is_text_chord(&shortcut) {
                return Some(Message::CommandLine(CommandLineMsg::ChordProbe(shortcut)));
            }
            // A text field captured the key. SPACE rebound away from
            // COMMANDSPACE still fires from the command line, but
            // only there: other fields keep typing spaces. This
            // closure is a plain fn, so the binding is read from a
            // flag and the focus is asked for in update. (#1710)
            (shortcut == "SPACE"
                && crate::app::shortcuts::SPACE_REBOUND_OFF_COMMANDSPACE
                    .load(std::sync::atomic::Ordering::Relaxed))
            .then_some(Message::CommandLine(CommandLineMsg::SpaceProbe))
        }
        _ => None,
    }
}

fn hatch_pattern_key_event(
    event: iced::Event,
    status: iced::event::Status,
    _window: window::Id,
) -> Option<Message> {
    if !matches!(status, iced::event::Status::Captured) {
        return None;
    }
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, .. }) = event else {
        return None;
    };
    match key {
        keyboard::Key::Named(keyboard::key::Named::ArrowLeft) => {
            Some(Message::Prop(PropMsg::HatchPatternNavigate(-1)))
        }
        keyboard::Key::Named(keyboard::key::Named::ArrowRight) => {
            Some(Message::Prop(PropMsg::HatchPatternNavigate(1)))
        }
        keyboard::Key::Named(keyboard::key::Named::ArrowUp) => {
            Some(Message::Prop(PropMsg::HatchPatternNavigate(-2)))
        }
        keyboard::Key::Named(keyboard::key::Named::ArrowDown) => {
            Some(Message::Prop(PropMsg::HatchPatternNavigate(2)))
        }
        _ => None,
    }
}

fn shortcut_capture_key_event(
    event: iced::Event,
    _status: iced::event::Status,
    _window: window::Id,
) -> Option<Message> {
    let iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) = event else {
        return None;
    };
    // Ignore bare modifier presses so holding Ctrl+Shift before the final
    // key doesn't end the capture early.
    if let keyboard::Key::Named(named) = &key {
        if matches!(
            named,
            keyboard::key::Named::Control
                | keyboard::key::Named::Shift
                | keyboard::key::Named::Alt
                | keyboard::key::Named::Super
                | keyboard::key::Named::Meta
        ) {
            return None;
        }
    }
    // Esc backs out of capture (and abandons an unfinished draft row) —
    // binding the ESCAPE key itself is still possible via SHORTCUTS SET.
    if matches!(key, keyboard::Key::Named(keyboard::key::Named::Escape)) {
        return Some(Message::Shortcut(ShortcutMsg::CaptureCancel));
    }
    shortcut_key_name(&key, modifiers).map(|v0| Message::Shortcut(ShortcutMsg::CaptureKey(v0)))
}

/// The letter or digit printed on a physical key (`KeyS` → `s`, `Digit9` → `9`).
fn physical_glyph(physical: &keyboard::key::Physical) -> Option<keyboard::Key> {
    let keyboard::key::Physical::Code(code) = physical else {
        return None;
    };
    let name = format!("{code:?}");
    let glyph = name
        .strip_prefix("Digit")
        .or_else(|| name.strip_prefix("Key"))
        // Ctrl+1 on the numeric keypad is Ctrl+1 too (#5046).
        .or_else(|| name.strip_prefix("Numpad"))
        .filter(|glyph| glyph.len() == 1)?;
    Some(keyboard::Key::Character(glyph.to_lowercase().as_str().into()))
}

fn shortcut_key_name(key: &keyboard::Key, modifiers: keyboard::Modifiers) -> Option<String> {
    let key = match key {
        keyboard::Key::Character(value) if !value.is_empty() => value.to_uppercase(),
        keyboard::Key::Named(named) => {
            let name = format!("{named:?}");
            match name.as_str() {
                "ArrowUp" => "UP".to_string(),
                "ArrowDown" => "DOWN".to_string(),
                "ArrowLeft" => "LEFT".to_string(),
                "ArrowRight" => "RIGHT".to_string(),
                "PageUp" => "PAGEUP".to_string(),
                "PageDown" => "PAGEDOWN".to_string(),
                "Enter" | "Space" | "Escape" | "Delete" | "Backspace" | "Tab" | "Home" | "End"
                | "Insert" => name.to_uppercase(),
                _ if name.starts_with('F') && name[1..].chars().all(|ch| ch.is_ascii_digit()) => {
                    name
                }
                _ => return None,
            }
        }
        _ => return None,
    };
    let mut parts = Vec::with_capacity(5);
    if modifiers.control() {
        parts.push("CTRL".to_string());
    }
    if modifiers.logo() {
        parts.push("CMD".to_string());
    }
    if modifiers.alt() {
        parts.push("ALT".to_string());
    }
    if modifiers.shift() {
        parts.push("SHIFT".to_string());
    }
    parts.push(key);
    Some(parts.join("+"))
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

#[cfg(test)]
thread_local! {
    /// A test sets it to make the next window view panic.
    pub(in crate::app) static TEST_VIEW_PANIC: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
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
        if TEST_VIEW_PANIC.with(|panic| panic.replace(false)) {
            panic!("test panic in view");
        }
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

    /// Builds the full interactive CAD viewport stack (GPU shaders, grid,
    /// overlays, viewcube, controls, menus) for document tab `i`. Shared
    /// between the main window and detached peer document windows.
    fn build_document_viewport<'a>(
        &'a self,
        i: usize,
        mark: &dyn Fn(&'static str),
    ) -> iced::widget::Stack<'a, Message> {
        let tab = &self.tabs[i];
        // Dynamic input is built before the status bar and properties panel,
        // so seed its shared formatter here rather than relying on either of
        // those later views to have done it for this drawing/thread.
        crate::entities::common::set_unit_context(
            crate::entities::common::UnitContext::from_header(&tab.scene.session.document.header),
        );
        crate::ui::properties::set_light_canvas(crate::ui::style::common::canvas_is_light(
            tab.scene.current_bg(),
        ));
        crate::ui::color_select::set_recent_colors(&tab.recent_colors);
        let thumbnail_capture_clean = self.thumbnail_capture_clean;
        let theme_text = self.theme.active_theme.palette().background.base.text;
        let viewcube_text_color = [theme_text.r, theme_text.g, theme_text.b, theme_text.a];
        let is_paper = tab.scene.session.current_layout != "Model";
        let committed_render_mode = if is_paper {
            tab.scene
                .session.active_viewport_render_mode()
                .unwrap_or(tab.render_mode)
        } else {
            tab.render_mode
        };
        // Gallery hover is a non-destructive live preview: only the shader's
        // input changes. Dismissal restores the committed mode, while clicking
        // a row follows the normal SetRenderMode path and persists it.
        let viewport_render_mode = if self.render_menu.render_mode_menu_open {
            self.render_menu.render_mode_preview.unwrap_or(committed_render_mode)
        } else {
            committed_render_mode
        };
        // Adaptive corner widgets: the ViewCube shows only while the active
        // viewport is wide enough to hold it *beside* the render-mode bar, whose
        // real width is measured each frame by its `DensitySwap` and read back
        // here (from the previous frame). This drives the GPU cube (via the pane
        // flag), the ViewCube nav/UCS widgets, and the hover hit-test alike, so
        // they never overlap. The bar itself hides independently (its own
        // DensitySwap) only when it no longer fits at all.
        let active_vp_w = if is_paper {
            tab.scene
                .session.active_viewport
                .and_then(|h| {
                    let (cw, ch) = tab.scene.selection.borrow().view.vp_size;
                    tab.scene.viewport_screen_rect(h, (cw, ch))
                })
                .map(|r| r.width)
                .unwrap_or(f32::INFINITY)
        } else {
            let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
            tab.scene.active_model_tile_bounds(vw, vh).width
        };
        let viewcube_visible = !thumbnail_capture_clean && self.viewcube_visible_in(tab, active_vp_w);
        tab.scene.view_state.viewcube_on_world.set(!self.prefs.viewcube_follows_ucs);
        // Start tab: render welcome page in place of the viewport.
        // Surrounding chrome (tab bar, status bar) stays; the welcome widget
        // returned here also flags the rest of `view` to skip drawing-only
        // overlays via `tab.is_start`.
        // Unified GPU widget for both layouts. A paper layout renders through
        // the same shader as model space: a full-canvas top-locked "sheet"
        // viewport draws the layout's own geometry (white sheet + entities +
        // borders) and the floating content viewports blit on top.
        mark("viewport_3d");
        let viewport_3d: Element<'_, Message> = if self.layout_ui.layout_settling && !tab.is_start {
            // Omit the shader and drafting overlays for the notice frame.
            let bg = crosshair_background(tab, is_paper);
            let lum = 0.299 * bg[0] + 0.587 * bg[1] + 0.114 * bg[2];
            let ink = if lum > 0.5 {
                Color::from_rgba(0.0, 0.0, 0.0, 0.55)
            } else {
                Color::from_rgba(1.0, 1.0, 1.0, 0.55)
            };
            container(
                text(crate::tr!("viewport", "preparing-layout"))
                    .size(15)
                    .color(ink),
            )
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| container::Style {
                background: Some(Color::from_rgba(bg[0], bg[1], bg[2], bg[3]).into()),
                ..container::Style::default()
            })
            .into()
        } else if tab.is_start {
            let page = start_page_view(
                &self.start_feeds.patrons,
                &self.start_feeds.videos,
                self.start_feeds.videos_loading,
                &self.start_feeds.video_thumbs,
                &self.start_feeds.discussions,
                self.start_feeds.discussions_loading,
                &self.recent.recent_files,
                self.recent.recent_pinned,
                &self.recent_thumbs,
                self.recent.recent_limit,
                &self.recent.recent_limit_input,
                self.recent.recent_view,
                self.start_page.start_action_w.clone(),
                self.start_page.start_section,
                self.start_page.start_templates.as_deref(),
                StartPanels {
                    recent: self.prefs.start_recent,
                    recent_centre: self.prefs.start_recent_centre,
                    tutorials: self.prefs.start_tutorials,
                    discussions: self.prefs.start_discussions,
                },
            );
            if crate::scene::pipeline::viewport_pipeline_initialized() {
                stack![
                    page,
                    shader(crate::scene::view::viewport_pane::ReleaseClosedViewports)
                        .width(1)
                        .height(1),
                ]
                .into()
            } else {
                // Gets the first drawing's shaders ready meanwhile.
                #[cfg(not(target_arch = "wasm32"))]
                let page = stack![page, shader(crate::scene::pipeline::warm::WarmViewports).width(1).height(1)].into();
                page
            }
        } else if is_paper {
            shader(ViewportPane::model(
                &tab.scene,
                viewcube_visible,
                !thumbnail_capture_clean,
                viewport_render_mode,
                viewcube_text_color,
            ))
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            // Model space: a pane_grid of per-pane shader widgets (rendering
            // only). The input mouse_areas live in a SECOND, identical pane_grid
            // layered ABOVE the crosshair overlay (`model_input_layer` below) —
            // they must sit above the selection overlay, whose `Hidden` cursor
            // interaction otherwise "levitates" the cursor and starves any layer
            // beneath it of mouse events. A separate eventless `responsive`
            // Space captures the area size to keep `vp_size` / tile rects
            // current (building the pane_grid inside `responsive` resets the
            // mouse_areas' hover state and drops their move events).
            let scene = &tab.scene;
            let show_viewcube = viewcube_visible;
            let show_interaction = !thumbnail_capture_clean;
            let render_mode = viewport_render_mode;
            let size_probe: Element<'_, Message> = responsive(move |size| {
                {
                    let mut sel = scene.selection.borrow_mut();
                    sel.view.vp_size = (size.width, size.height);
                }
                scene.sync_tiles_from_panes(size.width, size.height);
                Space::new().width(Fill).height(Fill)
            })
            .into();
            let shaders =
                pane_grid::PaneGrid::new(&scene.view_state.model_panes, move |_pane, &idx, _maximized| {
                    pane_grid::Content::new(
                        shader(ViewportPane::for_pane(
                            scene,
                            show_viewcube,
                            show_interaction,
                            render_mode,
                            idx,
                            viewcube_text_color,
                        ))
                        .width(Fill)
                        .height(Fill),
                    )
                })
                .width(Fill)
                .height(Fill)
                .min_size(scene.model_pane_min_px())
                .spacing(crate::scene::TILE_DIVIDER_PX);
            stack![size_probe, shaders].width(Fill).height(Fill).into()
        };

        // Per-pane input layer: a pane_grid of transparent mouse_areas matching
        // the shader pane_grid (same `model_panes` → identical layout). Layered
        // above the crosshair overlay so it actually receives mouse events, and
        // it owns the divider resize. Only built for the Model layout.
        mark("model_input");
        let model_input_layer: Option<Element<'_, Message>> =
            if is_paper || tab.is_start || self.layout_ui.layout_settling {
                None
            } else {
                let scene = &tab.scene;
                Some(
                    pane_grid::PaneGrid::new(&scene.view_state.model_panes, |_pane, &idx, _maximized| {
                        pane_grid::Content::new(pane_mouse_area(idx))
                    })
                    .width(Fill)
                    .height(Fill)
                    .min_size(scene.model_pane_min_px())
                    .spacing(crate::scene::TILE_DIVIDER_PX)
                    .on_resize(crate::scene::TILE_RESIZE_LEEWAY_PX, |v0| Message::Pane(PaneMsg::Resized(v0)))
                    .into(),
                )
            };

        mark("grid");
        let grid_overlay = if self.layout_ui.layout_settling || tab.is_start {
            Space::new().into()
        } else {
            let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
            let model_basis = {
                let (o, ux, uy, uz) = tab.ucs_xform().axes();
                let (ux, uy, uz) = super::helpers::drafting_axes(
                    ux,
                    uy,
                    uz,
                    self.prefs.isometric_drafting,
                    self.prefs.iso_plane,
                    self.prefs.snap_angle_deg,
                );
                (o, (ux.as_vec3(), uy.as_vec3(), uz.as_vec3()))
            };
            // The first paper frame spends seconds in this block and `grid`
            // alone cannot say which part. Reported only when it costs
            // something, so ordinary frames stay quiet.
            let t_grid = crate::perf::enabled().then(iced::time::Instant::now);
            let views = tab.scene.grid_views(vw, vh);
            let views_ms = crate::perf::elapsed_ms(t_grid);
            let view_count = views.len();
            let t_params = crate::perf::enabled().then(iced::time::Instant::now);
            let grid: Vec<crate::ui::overlay::GridParams> = views
                .into_iter()
                .map(|(bounds, cam, handle, spacing)| {
                    let (origin, mut axes): (glam::DVec3, _) = if is_paper {
                        match tab.ucs_from_viewport(handle) {
                            Some(u) => {
                                let (o, ux, uy, uz) = super::helpers::UcsXform::from_ucs(&u).axes();
                                (o, (ux.as_vec3(), uy.as_vec3(), uz.as_vec3()))
                            }
                            None => (
                                glam::DVec3::ZERO,
                                (glam::Vec3::X, glam::Vec3::Y, glam::Vec3::Z),
                            ),
                        }
                    } else {
                        model_basis
                    };
                    if is_paper {
                        let (ux, uy, uz) = super::helpers::drafting_axes(
                            axes.0.as_dvec3(),
                            axes.1.as_dvec3(),
                            axes.2.as_dvec3(),
                            self.prefs.isometric_drafting,
                            self.prefs.iso_plane,
                            self.prefs.snap_angle_deg,
                        );
                        axes = (ux.as_vec3(), uy.as_vec3(), uz.as_vec3());
                    }
                    // BUG FIX: the display step used to ignore GRIDUNIT entirely
                    // (hardcoded 1.0 base). It now resizes from the DSettings
                    // grid spacing, and honors "Display grid beyond Limits".
                    let (step_x, step_y) = crate::ui::overlay::compute_grid_steps(
                        spacing.grid[0] as f32,
                        spacing.grid[1] as f32,
                        cam.distance,
                        cam.fov_y,
                        bounds,
                        self.prefs.grid_adaptive,
                    );
                    let limits = if self.prefs.grid_beyond_limits {
                        None
                    } else {
                        tab.scene.grid_limits_for_viewport(handle)
                    };
                    crate::ui::overlay::GridParams {
                        view_rot: cam.view_proj_rte(bounds),
                        eye: cam.eye(),
                        bounds,
                        step_x,
                        step_y,
                        major_every: spacing.major_every,
                        fade: crate::ui::overlay::grid_fade(
                            (step_x, step_y),
                            cam.distance,
                            cam.fov_y,
                            bounds,
                            self.prefs.grid_adaptive,
                        ),
                        origin,
                        axes,
                        limits,
                    }
                })
                .collect();
            let params_ms = crate::perf::elapsed_ms(t_params);
            let t_bg = crate::perf::enabled().then(iced::time::Instant::now);
            let in_block_editor = tab.active_block_edit_session().is_some();
            let bg = crosshair_background(tab, is_paper);
            let bg_ms = crate::perf::elapsed_ms(t_bg);
            if views_ms + params_ms + bg_ms >= 1.0 {
                crate::perf_record!(
                    "[perf] grid-detail views={views_ms:.1}ms params={params_ms:.1}ms \
bg={bg_ms:.1}ms n={view_count}"
                );
            }
            let bg_lum = 0.299 * bg[0] + 0.587 * bg[1] + 0.114 * bg[2];
            let grid_style = crate::ui::overlay::GridStyle {
                opacity: if in_block_editor {
                    38
                } else {
                    self.theme.model_space.grid_opacity
                },
                major_opacity: if in_block_editor {
                    crate::ui::overlay::GridStyle::major_opacity_following(38)
                } else {
                    self.theme.model_space.resolve_grid_major_opacity()
                },
                axis_opacity: self.theme.model_space.grid_axis_opacity,
                bg_luminance: bg_lum,
                color: if in_block_editor {
                    [0.27, 0.48, 0.91]
                } else {
                    [0.80, 0.80, 0.80]
                },
                axes: self.prefs.grid_axes,
            };
            // Wipeouts hide the model-space grid (the grid is an
            // overlay above the GPU scene, so it is cut around them instead).
            let masks = (!is_paper && !grid.is_empty()).then(|| tab.scene.wipeout_models_arc());
            crate::ui::overlay::grid_overlay_masked(grid, grid_style, masks)
        };

        mark("selection_overlay");
        let selection_overlay = if self.layout_ui.layout_settling || tab.is_start {
            Space::new().into()
        } else {
            // Hold a single `Ref<'_, SelectionState>` for the whole overlay
            // block. The `vp_size` and `last_move_pos` reads below become
            // field accesses on `sel_ref` (no redundant `borrow()`s), and
            // the final widget call takes `Arc::clone(&selection)` — atomic
            // bump per frame instead of a deep `SelectionState` clone.
            // `sel_ref` is a borrowed view for field reads; the widget owns
            // the Arc clone. No `selection` mutation occurs inside this block.
            let sel_ref = tab.scene.selection.borrow();
            let is_active_tab = i == self.active_tab;
            let snap_info = is_active_tab
                .then(|| tab.snap_result.map(|s| (s.screen, s.snap_type)))
                .flatten();
            let snap_ext_base = is_active_tab
                .then(|| tab.snap_result.and_then(|s| s.extension_base))
                .flatten();
            let snap_ext_base2 = is_active_tab
                .then(|| tab.snap_result.and_then(|s| s.extension_base2))
                .flatten();

            // The box a table cell is typed in has no grips on it.
            let show_grips = tab.scene.table_edit.table_cell_editing.is_none()
                && (tab.active_cmd.is_none()
                    || tab
                        .active_cmd
                        .as_ref()
                        .is_some_and(|cmd| cmd.name() == "STRETCH"));

            // Screen grips with the object they belong to, for the frames.
            let mut owned_grips: Vec<(
                document::Handle,
                iced::Point,
                crate::scene::model::object::GripShape,
            )> = Vec::new();
            let mut grip_rubber: Option<(iced::Point, iced::Point)> = None;
            let (grips, group_boxes): (Vec<crate::ui::overlay::GripMarker>, Vec<Vec<iced::Point>>) =
                if show_grips && !tab.selected_grips.is_empty() {
                    let (vw, vh) = sel_ref.view.vp_size;
                    // Overlays project through the active tile's camera, so
                    // they must use the active tile's screen rectangle (with
                    // its canvas offset) — not the whole canvas — or they
                    // land in the wrong place in a tiled layout.
                    // Inside a floating viewport the pane is the viewport's own
                    // rect + camera; otherwise the active model tile.
                    let edit_frame = tab.scene.viewport_edit_frame((vw, vh));
                    let bounds = match &edit_frame {
                        Some((_, full)) => *full,
                        None => tab.scene.active_model_tile_bounds(vw, vh),
                    };
                    let sel_h = tab.selected_handle;
                    // Mark the Properties panel's current point grip hot.
                    let current_vertex_grip: Option<usize> = tab
                        .properties
                        .prop_vertex_indicator_active
                        .then_some(sel_h)
                        .flatten()
                        .and_then(|h| {
                            let indexed = match tab.scene.session.document.get_entity(h) {
                                Some(document::EntityType::LwPolyline(_))
                                | Some(document::EntityType::Polyline2D(_))
                                | Some(document::EntityType::Polyline3D(_))
                                | Some(document::EntityType::Spline(_))
                                | Some(document::EntityType::Face3D(_))
                                | Some(document::EntityType::PolygonMesh(_)) => true,
                                _ => false,
                            };
                            indexed.then_some(tab.properties.prop_vertex)
                        });
                    // In-viewport grips are model-space; project them with the
                    // viewport camera so they sit on the wire the GPU draws.
                    // Paper entities use the 2-D paper transform; the model tab
                    // uses the model camera.
                    let project = |list: &[crate::scene::model::object::GripDef]| {
                        if let Some((cam, _)) = &edit_frame {
                            grips_to_screen_rte(list, cam.view_proj_rte(bounds), cam.eye(), bounds)
                        } else if is_paper {
                            let cam = tab.scene.view_state.camera.borrow();
                            let aspect = if vh > 0.0 { vw / vh } else { 1.0 };
                            let half_h = cam.ortho_size();
                            let half_w = half_h * aspect;
                            let tx = cam.target.x as f32;
                            let ty = cam.target.y as f32;
                            drop(cam);
                            grips_to_screen_paper(list, tx, ty, half_w, half_h, bounds)
                        } else {
                            let cam = tab.scene.view_state.camera.borrow();
                            grips_to_screen(list, &cam, bounds)
                        }
                    };
                    // A dragged grip stays where the drag started, and so does a
                    // frame through it; a rubber band runs from it to the cursor.
                    let screen_grips = match tab.active_grip.as_ref() {
                        Some(edit) => {
                            // Every grip stays where it was when the drag
                            // started; the dragged one marks its start point.
                            // Borrow the grip list instead of deep-cloning
                            // it (up to MAX_SELECTED_GRIPS GripDefs) per frame.
                            let list: &[crate::scene::model::object::GripDef] =
                                match &tab.drag_start_grips {
                                    Some(((handle, id, start), grips, owners))
                                        if (*handle, *id, *start)
                                            == (edit.handle, edit.grip_id, edit.origin_world)
                                            && grips.len() == tab.selected_grips.len()
                                            && owners == &tab.selected_grip_handles =>
                                    {
                                        grips.as_slice()
                                    }
                                    _ => &tab.selected_grips,
                                };
                            // A circle's quadrant stretches from its centre.
                            let base = match tab.scene.session.document.get_entity(edit.handle) {
                                Some(document::EntityType::Circle(circle)) => {
                                    let centre = circle.center_wcs();
                                    glam::DVec3::new(centre.x, centre.y, centre.z)
                                }
                                _ => edit.origin_world,
                            };
                            let ends = project(&[
                                crate::entities::common::square_grip(0, base),
                                crate::entities::common::square_grip(1, edit.last_world),
                            ]);
                            if let [(_, from, ..), (_, to, ..)] = ends.as_slice() {
                                grip_rubber = Some((*from, *to));
                            }
                            project(list)
                        }
                        None => project(&tab.selected_grips),
                    };
                    // Pre-size: collect() from capacity 0 reallocates by
                    // doubling on every frame grips are shown.
                    owned_grips = Vec::with_capacity(screen_grips.len());
                    owned_grips.extend(
                        screen_grips
                            .iter()
                            .enumerate()
                            .filter_map(|(index, (_, screen, _, shape, _))| {
                                Some((*tab.selected_grip_handles.get(index)?, *screen, *shape))
                            }),
                    );
                    // GROUPDISPLAYMODE 2: each group box's four corners on screen.
                    let mut boxes: Vec<Vec<iced::Point>> = tab
                        .group_boxes
                        .iter()
                        .map(|[min, max]| {
                            let z = (min.z + max.z) * 0.5;
                            let corners: Vec<crate::scene::model::object::GripDef> = [
                                (min.x, min.y),
                                (max.x, min.y),
                                (max.x, max.y),
                                (min.x, max.y),
                            ]
                            .into_iter()
                            .map(|(x, y)| {
                                crate::entities::common::square_grip(0, glam::DVec3::new(x, y, z))
                            })
                            .collect();
                            project(&corners).into_iter().map(|grip| grip.1).collect()
                        })
                        .collect();
                    // A single selected MTEXT shows its actual text-box frame,
                    // with the same insertion, width and rotation as its grips.
                    if let Some(handle) = tab.selected_grip_handles.first().copied().filter(|h| {
                        tab.selected_grip_handles.iter().all(|owner| owner == h)
                    }) {
                        if let Some(document::EntityType::MText(mt)) = tab.scene.session.document.get_entity(handle) {
                            // Layout is independent of the camera. Reuse it while the
                            // document revision and selected entity stay unchanged.
                            thread_local! {
                                static MTEXT_FRAME_BOUNDS: std::cell::RefCell<Option<(u64, u64, document::Handle, ([f32; 4], usize))>> = const { std::cell::RefCell::new(None) };
                            }
                            let (b, columns) = MTEXT_FRAME_BOUNDS.with(|cache| {
                                let key = (tab.id, tab.scene.epochs.geometry_epoch, handle);
                                if let Some((id, revision, h, bounds)) = *cache.borrow() {
                                    if (id, revision, h) == key {
                                        return bounds;
                                    }
                                }
                                let layout = crate::entities::mtext::layout_of(mt, &tab.scene.session.document, false);
                                let bounds = (layout.local_bounds, layout.columns);
                                *cache.borrow_mut() = Some((key.0, key.1, key.2, bounds));
                                bounds
                            });
                            let h = mt.height.abs().max(1e-9);
                            let width = crate::entities::mtext::box_width(mt, columns);
                            use document::entities::AttachmentPoint as A;
                            let anchor = match mt.attachment_point {
                                A::TopCenter | A::MiddleCenter | A::BottomCenter => 0.5,
                                A::TopRight | A::MiddleRight | A::BottomRight => 1.0,
                                _ => 0.0,
                            };
                            let width = width.max(if b[0] <= b[2] { f64::from(b[2] - b[0]) } else { h });
                            let left = -anchor * width;
                            let (mut bottom, mut top) = if b[1] <= b[3] {
                                (f64::from(b[1]).min(0.0), f64::from(b[3]).max(0.0))
                            } else { (-h, 0.0) };
                            if let Some(height) = mt.rectangle_height.filter(|height| *height > 0.0) {
                                let vertical = match mt.attachment_point {
                                    A::MiddleLeft | A::MiddleCenter | A::MiddleRight => 0.5,
                                    A::BottomLeft | A::BottomCenter | A::BottomRight => 1.0,
                                    _ => 0.0,
                                };
                                bottom = bottom.min(-(1.0 - vertical) * height);
                                top = top.max(vertical * height);
                            }
                            let [along, up] = crate::entities::mtext_plane::reading_axes(mt);
                            let base = glam::DVec3::new(mt.insertion_point.x, mt.insertion_point.y, mt.insertion_point.z);
                            let corners: Vec<_> = [(left, top), (left + width, top), (left + width, bottom), (left, bottom)]
                                .into_iter().map(|(x,y)| crate::entities::common::square_grip(0,
                                    base + along * x + up * y)).collect();
                            let projected: Vec<_> = project(&corners).into_iter().map(|g| g.1).collect();
                            if projected.len() == 4 {
                                boxes.push(projected);
                            }
                        }
                    }
                    // Zoomed out, a short segment's midpoint grip would cover
                    // its end grips: it is left out, as the pick leaves it.
                    // With no segment-mid grips at all the grid pass is
                    // provably all-false, so skip building it (and the
                    // collected pairs) entirely.
                    let crowded = if screen_grips
                        .iter()
                        .any(|(_, _, mid, shape, _)| {
                            crate::scene::pick::grip::is_segment_mid(*shape, *mid)
                        }) {
                        crate::scene::pick::grip::crowded_segment_mids(
                            &screen_grips
                                .iter()
                                .map(|(_, screen, mid, shape, _)| {
                                    (
                                        (screen.x.is_finite() && screen.y.is_finite())
                                            .then_some(*screen),
                                        crate::scene::pick::grip::is_segment_mid(*shape, *mid),
                                    )
                                })
                                .collect::<Vec<_>>(),
                        )
                    } else {
                        Vec::new()
                    };
                    let mut markers: Vec<crate::ui::overlay::GripMarker> =
                        Vec::with_capacity(screen_grips.len());
                    markers.extend(
                        screen_grips
                            .into_iter()
                        .enumerate()
                        .filter(|(index, (_, screen, _, _, _))| {
                            !crowded.get(*index).copied().unwrap_or(false)
                                && screen.x.is_finite()
                                && screen.y.is_finite()
                                && screen.x >= -bounds.width
                                && screen.x <= bounds.width * 2.0
                                && screen.y >= -bounds.height
                                && screen.y <= bounds.height * 2.0
                        })
                        .map(|(index, (grip_id, screen, _is_midpoint, shape, dir))| {
                            let owner = tab.selected_grip_handles.get(index).copied();
                            let is_hot = owner.is_some_and(|handle| {
                                tab.hot_grips.contains(&(handle, grip_id))
                                    || tab.active_grip.as_ref().is_some_and(|edit| {
                                        edit.targets.iter().any(|target| {
                                            target.handle == handle && target.grip_id == grip_id
                                        })
                                    })
                                    || (Some(handle) == sel_h
                                        && Some(grip_id) == current_vertex_grip)
                            });
                            let is_hovered = owner.is_some_and(|handle| {
                                self.grip_edit.grip_hover.as_ref().is_some_and(|hover| {
                                    hover.handle == handle && hover.grip_id == grip_id
                                }) || (self.grip_edit.grip_held
                                    && tab.active_grip.as_ref().is_some_and(|edit| {
                                        edit.handle == handle && edit.grip_id == grip_id
                                    }))
                            });
                            crate::ui::overlay::GripMarker {
                                pos: screen,
                                shape,
                                is_hot,
                                is_hovered,
                                dir,
                                is_plugin: false,
                                is_authoring: crate::app::block_authoring_edit::is_editor_grip(
                                    grip_id,
                                ),
                                is_dynamic: crate::app::block_actions::is_test_grip(grip_id)
                                    || grip_id == crate::app::visibility::VIS_GRIP_ID,
                                is_filled: grip_id == crate::scene::GROUP_GRIP_ID,
                            }
                        }),
                    );
                    // End and vertex grips draw over midpoint grips.
                    markers.sort_by_key(|m| m.shape != crate::scene::model::object::GripShape::Rectangle);
                    (markers, boxes)
                } else {
                    (vec![], vec![])
                };
            // API v11: plugin-declared custom grips render in the same overlay
            // layer with native grip paint (always-visible display state of a
            // live declaring plugin; hover highlighting through the same
            // pipeline; the dragged grip is hot). Culling is the per-tab
            // uniform grid's view-rect query, not a scan of every grip.
            #[cfg(not(target_arch = "wasm32"))]
            let grips = {
                let mut grips = grips;
                if !tab.plugin_grips.is_empty() {
                    for (candidate, screen) in self.plugin_grips_in_view(i) {
                        grips.push(crate::ui::overlay::GripMarker {
                            pos: screen,
                            shape: candidate.shape,
                            is_hot: tab.active_plugin_grip.as_ref().is_some_and(|active| {
                                active.plugin == candidate.plugin
                                    && active.grip_id == candidate.grip_id
                            }),
                            is_hovered: self.plugins.plugin_grip_hover.as_ref().is_some_and(|hover| {
                                hover.plugin == candidate.plugin
                                    && hover.grip_id == candidate.grip_id
                            }) || (self.grip_edit.grip_held
                                && tab.active_plugin_grip.as_ref().is_some_and(|active| {
                                    active.plugin == candidate.plugin
                                        && active.grip_id == candidate.grip_id
                                })),
                            dir: None,
                            is_plugin: true,
                            is_authoring: false,
                            is_dynamic: false,
                            is_filled: false,
                        });
                    }
                }
                grips
            };
            // The vertex Tab lit, whose object need not be selected: a click
            // there takes it, so it shows as a hot grip.
            let mut grips = grips;
            if let Some(vertex) = self.lit_cycle_vertex(i).filter(|vertex| show_grips && vertex.part.is_none()) {
                grips.push(crate::ui::overlay::GripMarker {
                    pos: vertex.screen,
                    shape: crate::scene::model::object::GripShape::Square,
                    is_hot: true,
                    is_hovered: false,
                    dir: None,
                    is_plugin: false,
                    is_authoring: false,
                    is_dynamic: false,
                    is_filled: false,
                });
            }
            // The picked vertices of solids, meshes and polylines, and the one
            // a held Ctrl shows.
            let marks = if tab.active_grip.is_none() { tab.scene.sub_vertex_marks() } else { Vec::new() };
            if !marks.is_empty() {
                let (vw, vh) = sel_ref.view.vp_size;
                let bounds = tab.scene.active_model_tile_bounds(vw, vh);
                let list: Vec<crate::scene::model::object::GripDef> =
                    marks.iter().map(|(at, _)| crate::entities::common::square_grip(0, *at)).collect();
                let cam = tab.scene.view_state.camera.borrow();
                for (grip, (_, hovered)) in grips_to_screen(&list, &cam, bounds).into_iter().zip(&marks) {
                    grips.push(crate::ui::overlay::GripMarker {
                        pos: grip.1,
                        shape: crate::scene::model::object::GripShape::Square,
                        is_hot: false,
                        is_hovered: *hovered,
                        dir: None,
                        is_plugin: false,
                        is_authoring: false,
                        is_dynamic: false,
                        is_filled: true,
                    });
                }
            }
            // The frame of every selected CV spline and spline-fit 2D or 3D
            // polyline: its frame-vertex grips joined in order.
            let mut framed: Vec<document::Handle> = Vec::new();
            let mut framed_seen: rustc_hash::FxHashSet<document::Handle> =
                rustc_hash::FxHashSet::default();
            for (owner, _, _) in &owned_grips {
                if framed_seen.insert(*owner) {
                    framed.push(*owner);
                }
            }
            // With many framed owners, group grip points by (owner, shape)
            // in one pass instead of rescanning every grip per owner below
            // (the single-spline case keeps the direct scan).
            let mut points_by_owner: rustc_hash::FxHashMap<
                document::Handle,
                (Vec<iced::Point>, Vec<iced::Point>),
            > = rustc_hash::FxHashMap::default();
            if framed.len() > 2 {
                for (owner, pos, shape) in &owned_grips {
                    let entry = points_by_owner.entry(*owner).or_default();
                    match shape {
                        crate::scene::model::object::GripShape::Circle => entry.0.push(*pos),
                        crate::scene::model::object::GripShape::Square => entry.1.push(*pos),
                        _ => {}
                    }
                }
            }
            let control_polygons: Vec<(Vec<iced::Point>, bool, bool)> = framed
                .into_iter()
                .filter_map(|handle| {
                    let (closed, dotted, grip_shape) = match tab.scene.session.document.get_entity(handle) {
                        Some(document::EntityType::Spline(spline))
                            if crate::entities::spline::shows_control_vertices(spline) =>
                        {
                            (
                                spline.flags.closed || spline.flags.periodic,
                                false,
                                crate::scene::model::object::GripShape::Circle,
                            )
                        }
                        Some(document::EntityType::Polyline2D(polyline))
                            if polyline.flags.bits() & 4 != 0 =>
                        {
                            (
                                polyline.is_closed(),
                                true,
                                crate::scene::model::object::GripShape::Square,
                            )
                        }
                        Some(document::EntityType::Polyline3D(polyline))
                            if polyline.smooth_type
                                != document::entities::polyline3d::SmoothSurfaceType::None =>
                        {
                            (
                                polyline.is_closed(),
                                true,
                                crate::scene::model::object::GripShape::Square,
                            )
                        }
                        _ => return None,
                    };
                    let points: Vec<_> =
                        if let Some((circles, squares)) = points_by_owner.get_mut(&handle) {
                            match grip_shape {
                                crate::scene::model::object::GripShape::Circle => {
                                    std::mem::take(circles)
                                }
                                _ => std::mem::take(squares),
                            }
                        } else {
                            owned_grips
                                .iter()
                                .filter(|(owner, _, shape)| {
                                    *owner == handle && *shape == grip_shape
                                })
                                .map(|(_, pos, _)| *pos)
                                .collect()
                        };
                    (points.len() >= 2).then_some((points, closed, dotted))
                })
                .collect();
            let grip_clip = if grips.is_empty() {
                None
            } else {
                let (vw, vh) = sel_ref.view.vp_size;
                Some(
                    tab.scene
                        .viewport_edit_frame((vw, vh))
                        .map(|(_, bounds)| bounds)
                        .unwrap_or_else(|| tab.scene.active_model_tile_bounds(vw, vh)),
                )
            };

            let (vw, vh) = sel_ref.view.vp_size;
            // Active tile rectangle (canvas-offset included) so grid / UCS
            // icon / crosshair project through the active pane's camera at
            // the correct place and scale.
            let vp_bounds = tab.scene.active_model_tile_bounds(vw, vh);

            // The UCS icon shows the active pane's UCS tripod: the model view, or
            // (inside a floating viewport) projected through the viewport camera
            // at the viewport's rect so it tracks the in-viewport UCS.
            // Rotation-only projection (view_proj_rte): the icon shows axis
            // DIRECTIONS only, so the full view_proj's huge UTM translation would
            // cancel catastrophically in f32 and make the tripod jitter.
            let ucs_icons: Vec<crate::ui::overlay::UcsIconParams> =
                if !self.prefs.show_ucs_icon
                    || tab.active_block_edit_session().is_some()
                    || implausible_vp_size((vw, vh), self.win_size)
                {
                    vec![]
                } else if let Some((vp_cam, full)) = tab.scene.viewport_edit_frame((vw, vh)) {
                    let (_, ux, uy, uz) = tab.ucs_xform().axes();
                    let origin_screen = self
                        .prefs.ucs_icon_at_origin
                        .then(|| {
                            vp_cam
                                .project(tab.ucs_origin_world(), full)
                                .map(|p| iced::Point::new(full.x + p.x, full.y + p.y))
                        })
                        .flatten();
                    vec![crate::ui::overlay::UcsIconParams {
                        view_proj: vp_cam.view_proj_rte(full),
                        bounds: full,
                        canvas: (vw, vh),
                        axes: (ux.as_vec3(), uy.as_vec3(), uz.as_vec3()),
                        origin_screen,
                        hover: self.ucs_icon_ui.ucs_icon_hover,
                        selected: self.ucs_icon_ui.ucs_icon_selected,
                    }]
                } else if !is_paper {
                    // One icon per Model pane — each at its own UCS origin, projected
                    // through that pane's camera at its pane rect. Only the active
                    // pane carries the interactive hover / selected grips.
                    let (_, ux, uy, uz) = tab.ucs_xform().axes();
                    let origin_w = tab.ucs_origin_world();
                    let active = tab.scene.view_state.active_model_tile.get();
                    let live = tab.scene.view_state.camera.borrow().clone();
                    tab.scene
                        .view_state.model_tiles
                        .borrow()
                        .iter()
                        .enumerate()
                        .map(|(i, t)| {
                            let b = iced::Rectangle {
                                x: t.rect.x * vw,
                                y: t.rect.y * vh,
                                width: (t.rect.width * vw).max(1.0),
                                height: (t.rect.height * vh).max(1.0),
                            };
                            let cam = if i == active {
                                live.clone()
                            } else {
                                t.camera.clone()
                            };
                            let origin_screen = self
                                .prefs.ucs_icon_at_origin
                                .then(|| {
                                    cam.project(origin_w, b)
                                        .map(|p| iced::Point::new(b.x + p.x, b.y + p.y))
                                })
                                .flatten();
                            crate::ui::overlay::UcsIconParams {
                                view_proj: cam.view_proj_rte(b),
                                bounds: b,
                                canvas: (vw, vh),
                                axes: (ux.as_vec3(), uy.as_vec3(), uz.as_vec3()),
                                origin_screen,
                                hover: i == active && self.ucs_icon_ui.ucs_icon_hover,
                                selected: i == active && self.ucs_icon_ui.ucs_icon_selected,
                            }
                        })
                        .collect()
                } else {
                    vec![]
                };

            // OST tracking points → screen positions, projected relative-to-eye
            // so they stay precise at UTM-scale coordinates (the full
            // view-projection cancels catastrophically in f32). Must project
            // through the active pane's camera at its rect (canvas offset
            // included) — like the grips and UCS icon above — or the marker
            // lands in the wrong place (tiled layout) or off-screen (floating
            // viewport). Without the `ob.x/ob.y` offset it silently vanishes.
            // Shared OTRACK projection basis: the active pane's camera + rect
            // (canvas offset included), matching the grips / UCS icon above.
            let drafting_alignment_active = self.snapper.alignment_active()
                || (tab.active_grip.is_some() && (self.prefs.polar || self.effective_ortho_mode()));

            let pane_proj = || -> (glam::Mat4, glam::DVec3, iced::Rectangle) {
                if let Some((vp_cam, full)) = tab.scene.viewport_edit_frame((vw, vh)) {
                    (vp_cam.view_proj_rte(full), vp_cam.eye(), full)
                } else {
                    let cam = tab.scene.view_state.camera.borrow();
                    (cam.view_proj_rte(vp_bounds), cam.eye(), vp_bounds)
                }
            };
            let otrack_proj = drafting_alignment_active.then(pane_proj);
            let ost_project =
                |w: glam::DVec3, view_rot: glam::Mat4, eye: glam::DVec3, ob: iced::Rectangle| {
                    let ndc = view_rot.project_point3((w - eye).as_vec3());
                    iced::Point::new(
                        ob.x + (ndc.x + 1.0) * 0.5 * ob.width,
                        ob.y + (1.0 - ndc.y) * 0.5 * ob.height,
                    )
                };
            // Project a *ray* using a screen-space baseline long enough to
            // survive f32 pixel rounding. Projecting base + one world unit can
            // produce a subpixel delta at low zoom: normalizing that delta in
            // the overlay magnifies the rounding error into a visibly wandering
            // guide, even when the acquired world-space ray is fixed.
            let ost_project_ray = |origin: glam::DVec3,
                                   dir: glam::DVec3,
                                   view_rot: glam::Mat4,
                                   eye: glam::DVec3,
                                   ob: iced::Rectangle|
             -> Option<(iced::Point, iced::Point)> {
                let b = ost_project(origin, view_rot, eye, ob);
                if !b.x.is_finite() || !b.y.is_finite() {
                    return None;
                }
                let unit = dir.try_normalize()?;
                let mut distance = 1.0_f64;
                for _ in 0..24 {
                    let tip = ost_project(origin + unit * distance, view_rot, eye, ob);
                    let length = (tip.x - b.x).hypot(tip.y - b.y);
                    if length.is_finite() && length >= 64.0 {
                        return Some((b, tip));
                    }
                    distance *= 2.0;
                }
                None
            };
            // Draw the Extension start at the actual acquired *world* point,
            // projected through the same camera/rect as the entity and guides.
            // The snap engine's screen-space base is only pane-local and can
            // differ from the final canvas coordinates used by the overlay.
            // Keep that older value as a fallback for snaps without origin.
            let snap_ext_base = tab
                .snap_result
                .filter(|hit| hit.snap_type == crate::snap::SnapType::Extension)
                .and_then(|hit| hit.extension_origin)
                .and_then(|origin| {
                    let (rot, eye, rect) = otrack_proj?;
                    let pixel = ost_project(origin, rot, eye, rect);
                    (pixel.x.is_finite() && pixel.y.is_finite()).then_some(pixel)
                })
                .or(snap_ext_base);
            // OSNAP Extension is also active with F11 / OTRACK turned off.
            // Give its marker the actual acquired geometric direction instead
            // of reconstructing a new ray from the moving snap cursor.
            let snap_ext_dir: Option<iced::Point> = tab
                .snap_result
                .filter(|hit| hit.snap_type == crate::snap::SnapType::Extension)
                .and_then(|hit| hit.extension_origin.zip(hit.extension_dir))
                .and_then(|(origin, dir)| {
                    let (rot, eye, rect) = otrack_proj?;
                    let (base, tip) = ost_project_ray(origin, dir, rot, eye, rect)?;
                    Some(iced::Point::new(tip.x - base.x, tip.y - base.y))
                });
            let mut ost_points: Vec<crate::ui::overlay::OstTrackPoint> =
                if let Some((view_rot, eye, ob)) = otrack_proj {
                    self.snapper
                        .tracking_points
                        .iter()
                        .enumerate()
                        .filter_map(|(index, &wp)| {
                            let s = ost_project(wp, view_rot, eye, ob);
                            let temporary = self
                                .snapper
                                .tracking_temp
                                .get(index)
                                .copied()
                                .unwrap_or(false);
                            (s.x.is_finite() && s.y.is_finite()).then_some(
                                crate::ui::overlay::OstTrackPoint {
                                    screen: s,
                                    temporary,
                                    evicted: false,
                                },
                            )
                        })
                        .collect()
                } else {
                    vec![]
                };
            // The point evicted by the 7-point cap stays visible briefly so
            // the user can see that an acquisition was dropped.
            if let (Some((view_rot, eye, ob)), Some(wp)) =
                (otrack_proj, self.snapper.tracking_evicted)
            {
                let s = ost_project(wp, view_rot, eye, ob);
                if s.x.is_finite() && s.y.is_finite() {
                    ost_points.push(crate::ui::overlay::OstTrackPoint {
                        screen: s,
                        temporary: false,
                        evicted: true,
                    });
                }
            }
            // The active alignment vector: a dashed guide from the acquired
            // tracking point through the locked cursor, so the user sees the
            // extension / tracking line they are snapped to (#219).
            // An intersection lock is the meeting of two tracking vectors, so
            // both are drawn — one guide alone hides what the point is (#1313).
            let otrack_lines: Vec<(iced::Point, iced::Point)> = match otrack_proj {
                Some((view_rot, eye, ob)) => {
                    self.otrack.otrack_active
                        .into_iter()
                        .chain(self.otrack.otrack_cross)
                        .filter_map(|(base, dir)| {
                            // Draw the acquired geometrical ray, not the line
                            // from its origin to the moving cursor. The latter
                            // rotates slightly as the pointer moves away from
                            // the exact ray, making the Extension guide appear
                            // to slide across its acquired endpoint.
                            ost_project_ray(base, dir, view_rot, eye, ob)
                        })
                        .collect()
                }
                None => vec![],
            };
            // The acquired Parallel-snap reference, marked on its line (#277).
            let parallel_ref_marker: Option<iced::Point> =
                match (otrack_proj, self.snapper.parallel_ref) {
                    (Some((view_rot, eye, ob)), Some((_, pt))) => {
                        let s = ost_project(pt, view_rot, eye, ob);
                        (s.x.is_finite() && s.y.is_finite()).then_some(s)
                    }
                    _ => None,
                };

            // The gaps that kept HATCH from a closed boundary, with the marker
            // of Geometry Cleanup. That one marks nothing while a command runs.
            let gap_marks = self.hatch_gap_marks(i);
            let gap_markers: Vec<crate::ui::overlay::CleanupMarker> = if gap_marks.is_empty() {
                Vec::new()
            } else {
                let (view_rot, eye, ob) = pane_proj();
                gap_marks
                    .into_iter()
                    .map(|(at, active)| (ost_project(at, view_rot, eye, ob), active))
                    .filter(|(pos, _)| ob.contains(*pos))
                    .map(|(pos, active)| crate::ui::overlay::CleanupMarker { pos, active })
                    .collect()
            };

            // The centre of the circle, arc or closed shape last hovered at a
            // point prompt (#311), unless the snap marker already sits on it.
            let centre_cue: Option<iced::Point> = match (otrack_proj, self.snapper.centre_cue) {
                (Some((view_rot, eye, ob)), Some((centre, _))) if tab.active_cmd.is_some() => {
                    let s = ost_project(centre, view_rot, eye, ob);
                    let on_marker = tab.snap_result.is_some_and(|hit| {
                        matches!(
                            hit.snap_type,
                            crate::snap::SnapType::Center | crate::snap::SnapType::GeometricCenter
                        ) && hit.world.distance(centre) < 1e-9
                    });
                    (s.x.is_finite() && s.y.is_finite() && !on_marker).then_some(s)
                }
                _ => None,
            };

            // Model-space pane dividers (none in paper / single-pane layouts).
            let dividers = if !is_paper {
                let (vw, vh) = sel_ref.view.vp_size;
                tab.scene.model_pane_dividers(vw, vh)
            } else {
                vec![]
            };

            // Pane move (drag-to-swap) visuals: source pane rect + the drop
            // target pane under the cursor.
            let (pane_move_rect, pane_drop_rect) = match self.layout_ui.pane_move_from {
                Some(from) if !is_paper => {
                    let (vw, vh) = sel_ref.view.vp_size;
                    let cursor = sel_ref.input.last_move_pos;
                    let tiles = tab.scene.view_state.model_tiles.borrow();
                    let px = |t: &crate::scene::ModelTile| iced::Rectangle {
                        x: t.rect.x * vw,
                        y: t.rect.y * vh,
                        width: t.rect.width * vw,
                        height: t.rect.height * vh,
                    };
                    let src = tiles.get(from).map(px);
                    let drop = cursor.and_then(|c| {
                        tiles.iter().enumerate().find(|(i, t)| {
                            *i != from
                                && c.x >= t.rect.x * vw
                                && c.x < (t.rect.x + t.rect.width) * vw
                                && c.y >= t.rect.y * vh
                                && c.y < (t.rect.y + t.rect.height) * vh
                        })
                    });
                    (src, drop.map(|(_, t)| px(t)))
                }
                _ => (None, None),
            };

            // VPHIGHLIGHT: faint outline of the Model viewport under the
            // pointer (only with several viewports; none while it is away).
            let pane_hover = if is_paper {
                None
            } else {
                self.model_viewport_outline(tab)
            };
            let hover_locked = tab
                .scene
                .highlights.hover_highlight
                .map(|h| tab.scene.is_layer_locked(h))
                .unwrap_or(false);
            // Keep the hollow pickbox at rest. Use the standard LINE/RECTANG
            // dot crosshair only after the first window/crossing corner.
            // No OSNAP or selection behavior changes.
            let selecting_window = tab.active_cmd.is_none()
                && tab.scene.selection.borrow().gesture.box_anchor.is_some();
            let point_cursor = selecting_window
                || tab
                    .active_cmd
                    .as_ref()
                    .is_some_and(|cmd| !cmd.needs_entity_pick() && !cmd.selection_gathering().is_some_and(|cap| cap.is_selection_gathering()));
            let constraint_cursor_badge = if is_paper {
                None
            } else {
                tab.scene.highlights.hover_highlight.and_then(|handle| {
                    tab.scene
                        .parametric_constraint_set(tab.current_parametric_scope())
                        .and_then(|set| {
                            set.constraints_touching(handle)
                                .find(|constraint| {
                                    constraint.kind
                                        == crate::scene::parametric_constraints::ConstraintKind::Concentric
                                })
                                .or_else(|| set.constraints_touching(handle).next())
                        })
                        .map(|constraint| constraint.kind.glyph_symbol().to_string())
                })
            };
            let constraint_glyphs: std::sync::Arc<
                [crate::scene::parametric_constraints::GlyphEntry],
            > = if is_paper {
                std::sync::Arc::from([])
            } else {
                let scope = tab.current_parametric_scope();
                tab.scene.cached_glyph_placements(
                    scope,
                    sel_ref.view.vp_size,
                    self.prefs.show_constraint_values,
                    self.prefs.constraint_bar_display,
                    self.prefs.constraint_bar_mode,
                )
            };
            // Selection stays OUTSIDE the cache (applied post-hoc): a selection
            // change must not invalidate the placement memo.
            let constraint_glyph_selected: std::sync::Arc<[bool]> = constraint_glyphs
                .iter()
                .map(|entry| tab.scene.session.selection_set.selected_constraint == Some(entry.id))
                .collect();
            let authoring_visibility = tab.active_block_edit_session().and_then(|session| {
                let parameter = crate::scene::block_visibility::parameter(
                    &tab.scene.session.document,
                    session.br_handle,
                )?;
                let native_point = crate::scene::block_grips::config::locations(
                    &tab.scene.session.document,
                    session.br_handle,
                    parameter.handle,
                )
                .ok()
                .and_then(|grips| grips.into_iter().next())
                .map(|grip| grip.point)
                .unwrap_or(parameter.def_point);
                let location = glam::DVec3::new(native_point.x, native_point.y, native_point.z);
                let point = tab.scene.view_state.camera.borrow().project(location, vp_bounds)?;
                let point = iced::Point::new(vp_bounds.x + point.x, vp_bounds.y + point.y);
                (point.x.is_finite() && point.y.is_finite()).then(|| {
                    (
                        point,
                        parameter.name.clone(),
                        vp_bounds,
                        tab.selected_authoring == Some(parameter.handle),
                    )
                })
            });
            let authoring_points =
                tab.active_block_edit_session()
                    .map(|session| {
                        crate::scene::block_point_parameter::parameters(
                            &tab.scene.session.document,
                            session.br_handle,
                        )
                        .into_iter()
                        .filter_map(|(handle, parameter)| {
                            let project = |point: document::types::Vector3| {
                                let point = tab.scene.view_state.camera.borrow().project(
                                    glam::DVec3::new(point.x, point.y, point.z),
                                    vp_bounds,
                                )?;
                                (point.x.is_finite() && point.y.is_finite()).then_some(
                                    iced::Point::new(vp_bounds.x + point.x, vp_bounds.y + point.y),
                                )
                            };
                            Some((
                                project(parameter.parameter.definition_point)?,
                                project(parameter.definition_label_point)?,
                                parameter.position_name.clone(),
                                vp_bounds,
                                tab.selected_authoring == Some(handle)
                                    || tab.active_cmd.as_ref().is_some_and(|command| {
                                        command.selection_markers().is_some_and(|c| c.selection_marker_selected(handle))
                                    }),
                            ))
                        })
                        .collect()
                    })
                    .unwrap_or_default();
            let authoring_dimensions = tab
                .active_block_edit_session()
                .map(|session| {
                    let action_handles: std::collections::HashSet<_> =
                        crate::scene::block_actions::actions(
                            &tab.scene.session.document,
                            session.br_handle,
                        )
                        .into_iter()
                        .map(|(handle, _, _, _)| handle)
                        .collect();
                    crate::scene::block_distance_parameter::parameters(
                        &tab.scene.session.document,
                        session.br_handle,
                    )
                    .iter()
                        .map(|p| {
                        (
                                p.handle,
                            crate::scene::block_distance_parameter::graphic(p),
                            p.native.definition_base_point,
                        )
                    })
                    .chain(crate::scene::block_point_parameter::parameters(&tab.scene.session.document, session.br_handle).into_iter().map(|(handle, p)| {
                        (handle, crate::scene::block_distance_parameter::Graphic::default(), p.parameter.definition_point)
                    }))
                    .chain(
                        crate::scene::block_orientation_parameter::parameters(
                            &tab.scene.session.document,
                            session.br_handle,
                        )
                        .iter()
                        .map(|p| {
                            (
                                p.handle,
                                crate::scene::block_orientation_parameter::graphic(p),
                                crate::scene::block_orientation_parameter::marker_tail(p),
                            )
                        }),
                    )
                    .chain(
                        crate::scene::block_basepoint::parameter(
                            &tab.scene.session.document,
                            session.br_handle,
                        )
                        .map(|(handle, p)| (handle, p.parameter.definition_point))
                        .or_else(|| {
                            let name = tab
                                .scene
                                .session.document
                                .block_records
                                .iter()
                                .find(|record| record.handle == session.br_handle)?
                                .name
                                .as_str();
                            Some((
                                session.br_handle,
                                crate::scene::render_graph::block_base_point(
                                    &tab.scene.session.document,
                                    name,
                                ),
                            ))
                        })
                        .map(|(handle, point)| {
                            (
                                handle,
                                crate::scene::block_basepoint::marker_graphic(
                                    &tab.scene.session.document,
                                    session.br_handle,
                                    point,
                                ),
                                point,
                            )
                        }),
                    )
                    .chain(
                        crate::scene::block_lookup::parameters(
                            &tab.scene.session.document,
                            session.br_handle,
                        )
                        .into_iter()
                        .map(|(handle, p)| {
                            let mut g = crate::scene::block_distance_parameter::Graphic::default();
                            g.lookup_grips.push(p.parameter.definition_point);
                            g.labels
                                .push((p.parameter.definition_point, p.lookup_name.clone()));
                            (handle, g, p.parameter.definition_point)
                        }),
                    )
                    .chain(crate::scene::block_authoring::edit::items(&tab.scene.session.document, session.br_handle).into_iter().filter_map(|item| {
                        let native = tab.scene.session.document.objects.get(&item.handle)?;
                        if matches!(native, document::objects::ObjectType::DynamicBlock(object) if matches!(object.data, document::objects::DynamicBlockData::PropertiesTable(_))) {
                            Some((item.handle, item.graphic, item.grips.first()?.1))
                        } else { None }
                    }))
                    .chain(
                        crate::scene::block_actions::actions(
                            &tab.scene.session.document,
                            session.br_handle,
                        )
                        .into_iter()
                        .map(|(handle, action, _, _)| {
                            let mut g = crate::scene::block_distance_parameter::Graphic::default();
                            let frame = crate::scene::block_actions::frame_outline(
                                &tab.scene.session.document,
                                handle,
                            );
                            g.lines.extend(
                                frame
                                    .iter()
                                    .zip(frame.iter().cycle().skip(1))
                                    .take(frame.len())
                                    .map(|(a, b)| [*a, *b]),
                            );
                            if !self.prefs.block_editor.action_bars {
                                g.grips.push((action.display_location, false));
                                g.labels.push((action.display_location, action.element.name.clone()));
                            } else if tab.selected_authoring!=Some(handle) {
                                g.lines.clear();
                            }
                            (handle, g, action.display_location)
                        }),
                    )
                    .filter_map(|(handle, mut graphic, marker_tail)| {
                        let native_grips = crate::scene::block_grips::config::apply_graphic(&tab.scene.session.document, session.br_handle, handle, &mut graphic);
                        let project = |p: document::types::Vector3| {
                            let p = tab
                                .scene
                                .view_state.camera
                                .borrow()
                                .project(glam::DVec3::new(p.x, p.y, p.z), vp_bounds)?;
                            (p.x.is_finite() && p.y.is_finite())
                                .then_some(iced::Point::new(vp_bounds.x + p.x, vp_bounds.y + p.y))
                        };
                        let lines = graphic
                            .lines
                            .into_iter()
                            .map(|[a, b]| Some([project(a)?, project(b)?]))
                            .collect::<Option<Vec<_>>>()?;
                        let labels = graphic
                            .labels
                            .into_iter()
                            .map(|(point, label)| Some((project(point)?, label)))
                            .collect::<Option<Vec<_>>>()?;
                        let grips = graphic
                            .grips
                            .into_iter()
                            .map(|(point, oriented)| {
                                Some((
                                    project(point)?,
                                    if oriented {
                                        let tail = native_grips.as_ref().and_then(|grips| grips.iter().find(|grip| grip.point == point))
                                            .and_then(|grip| grip.direction.map(|direction| point - direction)).unwrap_or(marker_tail);
                                        Some(project(tail)?)
                                    } else {
                                        None
                                    },
                                ))
                            })
                            .collect::<Option<Vec<_>>>()?;
                        Some(crate::ui::overlay::AuthoringDimension {
                            selected: tab.selected_authoring == Some(handle)
                                || tab.active_cmd.as_ref().is_some_and(|command| command.selection_markers().is_some_and(|c| c.selection_marker_selected(handle))),
                            is_action: action_handles.contains(&handle),
                            lines,
                            base_grips: graphic
                                .base_grips
                                .into_iter()
                                .map(project)
                                .collect::<Option<Vec<_>>>()?,
                            lookup_grips: graphic
                                .lookup_grips
                                .into_iter()
                                .map(project)
                                .collect::<Option<Vec<_>>>()?,
                            round_grips: graphic
                                .round_grips
                                .into_iter()
                                .map(project)
                                .collect::<Option<Vec<_>>>()?,
                            dimensions: graphic
                                .dimensions
                                .into_iter()
                                .map(|[a, b]| Some([project(a)?, project(b)?]))
                                .collect::<Option<Vec<_>>>()?,
                            labels,
                            grips,
                            clip: vp_bounds,
                        })
                    })
                    .collect()
                })
                .unwrap_or_default();
            crate::ui::overlay::selection_overlay(
                std::sync::Arc::clone(&tab.scene.selection),
                snap_info,
                snap_ext_base,
                snap_ext_base2,
                snap_ext_dir,
                grips,
                control_polygons,
                grip_rubber,
                group_boxes,
                grip_clip,
                ucs_icons,
                ost_points,
                otrack_lines,
                parallel_ref_marker,
                centre_cue,
                self.geometry_cleanup_markers(i)
                    .into_iter()
                    .map(|(index, pos)| crate::ui::overlay::CleanupMarker {
                        pos,
                        active: self.palettes.geometry_cleanup.menu == Some(index)
                            || self.palettes.geometry_cleanup.picked == Some(index),
                    })
                    .chain(gap_markers)
                    .collect(),
                // ViewCube hover region matches the drawn cube — gone when hidden.
                !is_paper && viewcube_visible,
                dividers,
                pane_move_rect,
                pane_drop_rect,
                pane_hover,
                nav_cursor(tab),
                self.ribbon.open_dropdown.is_some()
                    || (self.mtext_editor.is_some() && tab.active_cmd.is_none()),
                hover_locked,
                crosshair_background(tab, is_paper),
                crate::ui::overlay::CrosshairOptions {
                    viewport: tab.scene.session.active_viewport
                        .and_then(|handle| tab.scene.viewport_screen_region(handle, (vw, vh))),
                    size_percent: self.prefs.cursor_size,
                    pick_box: self.prefs.pick_box,
                    cursor_type: self.prefs.cursor_type,
                    point_mode: point_cursor,
                    color: self.prefs.crosshair_color,
                    isometric: self.prefs.isometric_drafting,
                    iso_plane: self.prefs.iso_plane,
                    snap_angle_deg: self.prefs.snap_angle_deg,
                    ucs_angles: {
                        let (_, ux, uy, uz) = tab.ucs_xform().axes();
                        let axes = (ux.as_vec3(), uy.as_vec3(), uz.as_vec3());
                        if let Some((vp_cam, full)) = tab.scene.viewport_edit_frame((vw, vh)) {
                            crate::ui::overlay::ucs_crosshair_angles(vp_cam.view_proj_rte(full), full, axes)
                        } else if !is_paper {
                            let cam = tab.scene.view_state.camera.borrow();
                            crate::ui::overlay::ucs_crosshair_angles(cam.view_proj_rte(vp_bounds), vp_bounds, axes)
                        } else {
                            None
                        }
                    },
                    pick_pending: self.pending_pick_label().is_some(),
                    matchprop_source_pick: tab
                        .active_cmd
                        .as_ref()
                        .is_some_and(|c| c.name() == "MATCHPROP" && c.needs_entity_pick()),
                    matchprop_pickbox: tab
                        .active_cmd
                        .as_ref()
                        .is_some_and(|c| c.name() == "MATCHPROP"),
                    // A command asking for objects shows the pickbox alone, so
                    // picking reads apart from both idle and point input (#1661).
                    hide_arms: tab
                        .active_cmd
                        .as_ref()
                        .is_some_and(|c| c.needs_entity_pick() || c.selection_gathering().is_some_and(|cap| cap.is_selection_gathering())),
                    // An infinite-line preview runs along the arms; keep them
                    // short so the preview stays visible past them (#1437)
                    // without hiding the cursor itself.
                    short_arms: tab
                        .active_cmd
                        .as_ref()
                        .is_some_and(|c| matches!(c.name(), "XLINE" | "RAY")),
                    snap_color: self.prefs.snap_marker_color,
                    snap_size: self.theme.model_space.snap_marker_size as f32,
                    magnet: self.prefs.autosnap_magnet,
                    aperture: self.snapper.osnap_radius_px,
                },
                // MATCHPROP paints properties onto destinations; it gets the
                // paintbrush cursor instead of the crosshair.
                tab.active_cmd
                    .as_ref()
                    .is_some_and(|c| c.name() == "MATCHPROP"),
                crate::ui::overlay::SelectionVisualOptions {
                    area: self.theme.model_space.selection_area,
                    opacity: self.theme.model_space.selection_opacity,
                    window_color: self.theme.model_space.selection_window_color,
                    crossing_color: self.theme.model_space.selection_crossing_color,
                    highlight_color: self.theme.model_space.selection_highlight_color,
                    grip_size: self.theme.model_space.grip_size as f32,
                    grip_color: self.theme.model_space.grip_color,
                    grip_hot: self.theme.model_space.grip_hot,
                    grip_hover: self.theme.model_space.grip_hover,
                    grip_dynamic: self.prefs.block_editor.dynamic_grip_color,
                    grip_rgb: self.theme.model_space.grip_rgb,
                    grip_hot_rgb: self.theme.model_space.grip_hot_rgb,
                    grip_hover_rgb: self.theme.model_space.grip_hover_rgb,
                },
                constraint_glyphs,
                constraint_glyph_selected,
                self.constraint_ui.constraint_glyph_tooltip
                    .map(|kind| crate::t!(kind.label()).into_owned()),
                constraint_cursor_badge,
                authoring_visibility,
                authoring_points,
                authoring_dimensions,
                crate::ui::overlay::authoring::AuthoringVisualOptions::new(
                    &self.prefs.block_editor,
                    &tab.scene.session.document,
                    crosshair_background(tab, is_paper),
                ),
                self.block_feedback(vp_bounds),
            )
        };

        mark("viewport_mouse");
        let viewport_mouse = mouse_area(container(
            iced::widget::canvas(ViewportPickSurface {
                follow_selection: {
                    let sel = tab.scene.selection.borrow();
                    sel.gesture.box_anchor.is_some() || sel.gesture.poly_active
                },
                paper: is_paper,
            })
            .width(Fill)
            .height(Fill),
        ))
        // Moves come from the canvas (mouse and touch) in event order.
        // Left mouse presses are captured by the canvas with their exact
        // event-time position. MouseArea::on_press has no coordinate, so
        // queued cursor moves could otherwise make quick clicks use a stale
        // snap position. Touch presses still use this fallback.
        .on_press(Message::Viewport(ViewportMsg::LeftPress))
        .on_release(Message::Viewport(ViewportMsg::LeftRelease))
        .on_right_press(Message::Viewport(ViewportMsg::RightPress))
        .on_right_release(Message::Viewport(ViewportMsg::RightRelease))
        .on_middle_press(Message::Viewport(ViewportMsg::MiddlePress))
        .on_middle_release(Message::Viewport(ViewportMsg::MiddleRelease))
        .on_scroll(|v0| Message::Viewport(ViewportMsg::Scroll(v0)))
        .on_exit(Message::Viewport(ViewportMsg::Exit));

        let desk_bg = self.theme.model_space.resolve_desk_bg();
        let desk_color = Color {
            r: desk_bg[0],
            g: desk_bg[1],
            b: desk_bg[2],
            a: desk_bg[3],
        };
        let bg_color = if tab.active_block_edit_session().is_some() {
            Color {
                r: 0.62,
                g: 0.62,
                b: 0.62,
                a: 1.0,
            }
        } else if is_paper {
            desk_color
        } else {
            let c = tab.scene.view_state.bg_color;
            Color {
                r: c[0],
                g: c[1],
                b: c[2],
                a: c[3],
            }
        };

        // Dynamic input overlay — editable boxes near the cursor, one per
        // quantity the active command is asking for (X/Y, or polar
        // distance+angle, or a single distance/angle). TAB moves focus
        // between boxes; typing locks a box to a fixed value while the
        // rest keep tracking the cursor. The field set is maintained in
        // `tab.dyn_fields` by `sync_dyn_fields`.
        let dyn_input_overlay: Option<Element<'_, Message>> =
            if i == self.active_tab && self.dyn_boxes_shown() {
            let w = tab.last_cursor_world;
            let base = tab.dyn_anchor.or(self.point_input.last_point);
            // A single distance field on an acquired tracking ray is measured
            // from the acquired OSNAP/OTRACK point, not from the command's
            // previous point (or from WCS zero before the first pick).
            // Keep typed fields and ordinary polar distance inputs unchanged.
            let tracking_distance = if tab.dyn_fields.len() == 1
                && tab.dyn_fields[0].component == DynComponent::Distance
            {
                self.active_distance_ray(i)
                    .and_then(|(origin, direction)| {
                        let axis = direction.try_normalize()?;
                        Some((w - origin).dot(axis).abs())
                    })
            } else {
                None
            };
            let on_screen = |world| {
                let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
                let (camera, bounds) =
                    tab.scene.viewport_edit_frame((vw, vh)).unwrap_or_else(|| {
                        (
                            tab.scene.view_state.camera.borrow().clone(),
                            tab.scene.active_model_tile_bounds(vw, vh),
                        )
                    });
                camera.project(world, bounds).and_then(|point| {
                    (point.x.is_finite() && point.y.is_finite())
                        .then(|| iced::Point::new(bounds.x + point.x, bounds.y + point.y))
                })
            };
            let label_screen = tab
                .active_cmd
                .as_ref()
                .and_then(|command| command.dynamic_input().and_then(|c| c.dyn_label_point(w)))
                .and_then(on_screen);
            // The length of a stretched arc reads outside its middle.
            let arc_length_screen = self
                .grip_arc_middle(i)
                .and_then(on_screen)
                .zip(tab.last_point_screen)
                .map(|(middle, centre)| {
                    let out = middle - centre;
                    let length = out.x.hypot(out.y).max(1.0);
                    middle + out * (28.0 / length)
                });
            // A command may drive a typed scalar by mouse (e.g. a
            // perpendicular distance to a picked object); show that live
            // value in the box until the user types over it.
            let live = tab
                .active_cmd
                .as_ref()
                .and_then(|c| c.dynamic_input().and_then(|c| c.dyn_live_value(w)))
                .or_else(|| {
                    let grip = tab.active_grip.as_ref()?;
                    let action = grip.mode.menu_action()?;
                    let original = self
                        .grip_edit.grip_originals
                        .iter()
                        .find(|(handle, _)| *handle == grip.handle)
                        .map(|(_, entity)| entity)?;
                    crate::scene::view::dispatch::grip_menu_point_value(
                        original,
                        grip.grip_id,
                        action,
                        w,
                    )
                    // A radius prompt that takes the diameter shows it too.
                    .map(|value| match &self.grip_edit.grip_pending {
                        Some(pending) if pending.diameter => value * 2.0,
                        _ => value,
                    })
                });
            let rectangle_values = tab
                .dyn_rect_frame()
                .map(|(opposite, width_axis, height_axis)| {
                    let delta = w - opposite;
                    (delta.dot(width_axis).abs(), delta.dot(height_axis).abs())
                });
            let rectangle_label_screens = tab
                .dyn_rect_frame()
                .and_then(|(opposite, width_axis, height_axis)| {
                    let delta = w - opposite;
                    let width = delta.dot(width_axis);
                    let height = delta.dot(height_axis);
                    let width_center = opposite + width_axis * (width * 0.5);
                    let height_center =
                        opposite + width_axis * width + height_axis * (height * 0.5);
                    let rectangle_center =
                        opposite + width_axis * (width * 0.5) + height_axis * (height * 0.5);
                    let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
                    let (camera, bounds) =
                        tab.scene.viewport_edit_frame((vw, vh)).unwrap_or_else(|| {
                            (
                                tab.scene.view_state.camera.borrow().clone(),
                                tab.scene.active_model_tile_bounds(vw, vh),
                            )
                        });
                    let project = |point| {
                        camera.project(point, bounds).map(|screen| {
                            iced::Point::new(bounds.x + screen.x, bounds.y + screen.y)
                        })
                    };
                    let center = project(rectangle_center)?;
                    let offset_from_center = |side: iced::Point, pixels: f32| {
                        let dx = side.x - center.x;
                        let dy = side.y - center.y;
                        let length = dx.hypot(dy);
                        if length > 1.0e-3 {
                            iced::Point::new(
                                side.x + dx / length * pixels,
                                side.y + dy / length * pixels,
                            )
                        } else {
                            side
                        }
                    };
                    Some((
                        offset_from_center(project(width_center)?, 14.0),
                        offset_from_center(project(height_center)?, 18.0),
                    ))
                });
            let boxes: Vec<crate::ui::overlay::DynBox> = tab
                .dyn_fields
                .iter()
                .enumerate()
                .filter(|(idx, _)| self.dyn_box_visible(i, *idx))
                .map(|(idx, f)| {
                    let grip_text = self.grip_dimension_text(i, f.role, w);
                    let value = match (&f.buffer, live) {
                        (Some(b), _) => b.clone(),
                        (None, _) if grip_text.is_some() => grip_text.unwrap_or_default(),
                        (None, _) if rectangle_values.is_some() => {
                            let (width, height) = rectangle_values.unwrap();
                            match f.role {
                                crate::command::DynRole::Width => {
                                    crate::entities::common::format_length(width)
                                }
                                crate::command::DynRole::Height => {
                                    crate::entities::common::format_length(height)
                                }
                                _ => String::new(),
                            }
                        }
                        // An angle step with a command-supplied live value
                        // (ARC span / direction) shows it in degrees.
                        (None, Some(lv)) if f.component == DynComponent::Angle => {
                            crate::entities::common::format_angle(lv.to_radians())
                        }
                        (None, Some(lv))
                            if matches!(
                                f.component,
                                DynComponent::Scalar | DynComponent::Distance
                            ) =>
                        {
                            if f.component == DynComponent::Distance {
                                crate::entities::common::format_length(lv)
                            } else {
                                format!("{lv:.4}")
                            }
                        }
                        // The displayed live distance must use the same
                        // acquired tracking origin as the guide and typed
                        // distance placement, not the last picked point.
                        (None, _)
                            if f.component == DynComponent::Distance
                                && tracking_distance.is_some() =>
                        {
                            crate::entities::common::format_length(
                                tracking_distance.unwrap() * f.role.value_scale() as f64,
                            )
                        }
                        _ => dyn_component_value(
                            f,
                            w,
                            base,
                            &tab.ucs_xform(),
                            self.dyn_ui.dyn_user_reshaped,
                            self.dyn_ui.dyn_coord_absolute,
                        ),
                    };
                    crate::ui::overlay::DynBox {
                        label: f.role.label().to_string(),
                        value,
                        active: idx == tab.dyn_active,
                        locked: f.locked(),
                        role: f.role,
                        center: rectangle_label_screens.and_then(|(width, height)| match f.role {
                            crate::command::DynRole::Width => Some(width),
                            crate::command::DynRole::Height => Some(height),
                            _ => None,
                        })
                        .or(arc_length_screen
                            .filter(|_| f.role == crate::command::DynRole::Distance)),
                    }
                })
                .collect();
            let mut prompt = tab
                .active_cmd
                .as_ref()
                .map(|c| match (&self.point_ui.point_name, c.point_field()) {
                    (crate::app::civil::PointName::Asking, Some(_)) => crate::t!("Enter a point name:").into_owned(),
                    _ => crate::t!(c.prompt()).into_owned(),
                })
                .unwrap_or_default();
            // Dynamic input shows only the current prompt, not preceding
            // informational lines that also belong in command-line history.
            prompt = prompt.lines().rev().find(|line| !line.trim().is_empty())
                .unwrap_or("").trim().to_owned();
            prompt = self.prompt_at_cursor(tab, prompt);
            // DYNPROMPT 0 keeps prompts on the command line, unless it is
            // hidden and the crosshairs are the only place left for them.
            let prompt_here = self.prefs.dyn_prompt || self.prefs.command_line_hidden;
            if !prompt_here {
                prompt.clear();
            }
            // What is typed shows here.
            if prompt_here && !self.command_line.input.is_empty() {
                prompt = format!("{prompt} {}", self.command_line.input)
                    .trim_start()
                    .to_owned();
            }

            let tracking_hint = match self.otrack.otrack_kind {
                Some(crate::snap::TrackingKind::Perpendicular) => {
                    Some(crate::tr!("common", "perpendicular"))
                }
                Some(crate::snap::TrackingKind::Extension) => {
                    Some(crate::tr!("common", "extension"))
                }
                Some(crate::snap::TrackingKind::PlusZ) => Some("+Z".to_string()),
                Some(crate::snap::TrackingKind::MinusZ) => Some("-Z".to_string()),
                _ => None,
            };

            Some(crate::ui::overlay::dynamic_input_overlay(
                tab.last_cursor_screen,
                tab.last_point_screen,
                tab.dyn_ref_screen,
                label_screen,
                tab.dyn_guide,
                boxes,
                prompt,
                tracking_hint,
            ))
        } else if self.cursor_prompt_shown() {
            // Dynamic prompts (DYNPROMPT), or the command line hidden
            // (Ctrl+9): a step without value boxes (a keyword, a selection, a
            // name) shows its prompt at the cursor, and what is typed, a
            // command name included, shows there too with its first matches.
            // A system variable waiting for its value (MENUBAR) asks with the
            // line it printed last.
            // A clicked box waiting for its opposite corner asks for it, as
            // the command line does.
            let box_step = self.box_corner_step();
            let prompt = match &tab.active_cmd {
                _ if box_step.is_some() => box_step.as_ref().map(|(text, _)| text.clone()).unwrap_or_default(),
                Some(command) => crate::t!(command.prompt()).into_owned(),
                None if self.pending.pending_setvar.is_some() => {
                    self.command_line.history.last().map(|entry| entry.text.clone()).unwrap_or_default()
                }
                None => String::new(),
            };
            let prompt = prompt
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("")
                .trim()
                .to_owned();
            let prompt = match box_step {
                Some(_) => prompt,
                None => self.prompt_at_cursor(tab, prompt),
            };
            let prompt = format!("{prompt} {}", self.command_line.input).trim().to_owned();
            let inline_suffix = self
                .autocomplete_allowed()
                .then(|| self.command_line.inline_completion())
                .flatten();
            let (suggestions, highlighted) = self.cursor_list_rows();
            (!prompt.is_empty()).then(|| {
                crate::ui::overlay::dynamic_prompt_overlay(
                    tab.last_cursor_screen,
                    prompt,
                    inline_suffix,
                    suggestions,
                    highlighted,
                    command_line_inset_for_tab(self, i),
                )
            })
        } else {
            None
        };

        mark("viewport_stack");
        let mut viewport_stack = if tab.is_start || self.layout_ui.layout_settling {
            // Start tab: only the welcome widget over a flat background.
            // Skip every drawing-only overlay (selection markers, snap info,
            // mouse-area capturing draw clicks, viewcube, nav toolbar, …).
            stack![container(viewport_3d)
                .style(move |_: &Theme| container::Style {
                    background: Some(Background::Color(bg_color)),
                    ..Default::default()
                })
                .width(Fill)
                .height(Fill)]
            .width(Fill)
            .height(Fill)
        } else if thumbnail_capture_clean {
            let capture_bg = if is_paper { desk_color } else { bg_color };
            stack![
                container(Space::new())
                    .style(move |_: &Theme| container::Style {
                        background: Some(Background::Color(capture_bg)),
                        ..Default::default()
                    })
                    .width(Fill)
                    .height(Fill),
                viewport_3d,
            ]
            .width(Fill)
            .height(Fill)
        } else if is_paper {
            // Keep the grid above the opaque GPU sheet and below interaction UI.
            stack![
                container(Space::new())
                    .style(move |_: &Theme| container::Style {
                        background: Some(Background::Color(desk_color)),
                        ..Default::default()
                    })
                    .width(Fill)
                    .height(Fill),
                viewport_3d,
                grid_overlay,
                selection_overlay,
                viewport_mouse,
            ]
            .width(Fill)
            .height(Fill)
        } else {
            stack![
                container(Space::new())
                    .style(move |_: &Theme| container::Style {
                        background: Some(Background::Color(bg_color)),
                        ..Default::default()
                    })
                    .width(Fill)
                    .height(Fill),
                viewport_3d,
                grid_overlay,
                selection_overlay,
            ]
            .width(Fill)
            .height(Fill)
        };

        if !thumbnail_capture_clean && !self.layout_ui.layout_settling {
            if let Some(pivot) = self.spacemouse_pivot_overlay() {
                viewport_stack = viewport_stack.push(pivot);
            }
            // Per-pane input pane_grid goes ABOVE the crosshair overlay so it
            // receives mouse events (the overlay's `Hidden` cursor would otherwise
            // starve any layer beneath it). The controls bar is pushed on top of it.
            if let Some(input) = model_input_layer {
                viewport_stack = viewport_stack.push(input);
            }

            if let Some(notice) = tab.scene.live_map_notice() {
                viewport_stack = viewport_stack.push(super::live_map::notice(notice, command_line_inset_for_tab(self, i)));
            }

            // Model-space render-mode picker, top-left. Sits ABOVE the
            // viewport mouse_area so clicks inside its bounds reach it
            // instead of the shader behind it; `opaque` stops them bubbling
            // further. Outside the chip the Fill container is transparent so
            // viewport drawing / selection is unaffected. In a paper layout
            // the active viewport gets its own picker (below) instead.
            if !is_paper && !tab.is_start && self.prefs.show_viewport_controls {
                let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
                let rect = tab.scene.active_model_tile_bounds(vw, vh);
                // Unified control chip: split buttons + render-mode picker +
                // grid / grid-snap toggles, for the active Model tile.
                let style_name = named_visual_style(&tab.scene, tab.render_mode);
                let bar = viewport_controls(
                    tab.render_mode,
                    self.panels_shown.show_grid,
                    self.snapper.grid_snap(),
                    true,
                    tab.scene.view_state.model_tiles.borrow().len(),
                    self.render_menu.render_mode_menu_open,
                    self.render_menu.render_mode_preview,
                    style_name,
                    (
                        self.theme.model_space.viewport_hover_highlight,
                        self.theme.model_space.viewport_hover_opacity,
                    ),
                );
                // Adaptive: DensitySwap measures the bar's real width every frame
                // (reported into `render_bar_w`, which the ViewCube reads to decide
                // overlap) and swaps it for an empty spacer only when it no longer
                // fits the tile. The fixed-width container bounds that fit decision
                // to the tile, not the whole canvas.
                let adaptive: Element<'_, Message> = DensitySwap::new(vec![
                    iced::widget::opaque(bar),
                    Space::new()
                        .width(iced::Length::Fixed(0.0))
                        .height(iced::Length::Fixed(0.0))
                        .into(),
                ])
                .report_width0(self.render_menu.render_bar_w.clone())
                .report_width0(tab.scene.model_pane_min_reporter())
                .into();
                // Pin the bar to the active model tile's top-left corner so it
                // follows the active panel in a tiled layout.
                // It sits `VP_INSET` in from the tile's corner; the fit
                // decision gets the width left after that inset.
                let bar_layer = iced::widget::pin(
                    container(adaptive)
                        .width(iced::Length::Fixed((rect.width - VP_INSET).max(1.0))),
                )
                .position(iced::Point::new(
                    rect.x.max(0.0) + VP_INSET,
                    rect.y.max(0.0) + VP_INSET,
                ));
                viewport_stack = viewport_stack.push(bar_layer);
            }

            // Active paper-space viewport overlays: a render-mode picker in
            // its top-left corner and a ViewCube hit area in its top-right,
            // both layered ABOVE the viewport mouse_area so they receive
            // clicks (the shader viewport sits below it). Positioned with
            // leading Spaces sized to the viewport's screen rectangle.
            mark("active_vp_rect");
            let active_vp_rect: Option<(document::Handle, iced::Rectangle)> =
                if is_paper && !tab.is_start {
                    tab.scene.session.active_viewport.and_then(|h| {
                        let (cw, ch) = tab.scene.selection.borrow().view.vp_size;
                        tab.scene
                            .viewport_screen_rect(h, (cw, ch))
                            .map(|rect| (h, rect))
                    })
                } else {
                    None
                };
            if let Some((active_vp, rect)) = active_vp_rect {
                // Clip the outline to the visible canvas. Clamping only the origin
                // (max(0.0)) while keeping the full width/height shifted the whole
                // outline inward when the viewport ran off the top/left edge, so
                // its drawn border no longer matched the real viewport — clicks
                // that looked outside landed in (and activated) another viewport.
                let (cw, ch) = tab.scene.selection.borrow().view.vp_size;
                let x = rect.x.max(0.0);
                let y = rect.y.max(0.0);
                let vw = ((rect.x + rect.width).min(cw) - x).max(1.0);
                let vh = ((rect.y + rect.height).min(ch) - y).max(1.0);
                // Highlight the active viewport with a 2-px border so its
                // boundary is always visible over the GPU shader.
                const VP_BORDER: Color = Color {
                    r: 0.18,
                    g: 0.52,
                    b: 0.95,
                    a: 1.0,
                };
                let border_frame = container(
                    Space::new()
                        .width(iced::Length::Fixed(vw))
                        .height(iced::Length::Fixed(vh)),
                )
                .style(move |_: &Theme| container::Style {
                    border: iced::Border {
                        color: VP_BORDER,
                        width: 2.0,
                        radius: 0.0.into(),
                    },
                    ..Default::default()
                });
                let border_layer = iced::widget::pin(border_frame).position(iced::Point::new(x, y));
                viewport_stack = viewport_stack.push(border_layer);

                if self.prefs.show_viewport_controls {
                    let vp_mode = tab
                        .scene
                        .session.active_viewport_render_mode()
                        .unwrap_or(document::entities::ViewportRenderMode::Wireframe2D);
                    // Adaptive (same as model): the picker measures its real width into
                    // `render_bar_w` and swaps to an empty spacer only when the viewport
                    // can't hold it; the ViewCube reads that width to decide overlap.
                    let bar = viewport_controls(
                        vp_mode,
                        self.panels_shown.show_grid,
                        self.snapper.grid_snap(),
                        false,
                        0,
                        self.render_menu.render_mode_menu_open,
                        self.render_menu.render_mode_preview,
                        named_visual_style(&tab.scene, vp_mode),
                        (false, 0),
                    );
                    let adaptive: Element<'_, Message> = DensitySwap::new(vec![
                        iced::widget::opaque(bar),
                        Space::new()
                            .width(iced::Length::Fixed(0.0))
                            .height(iced::Length::Fixed(0.0))
                            .into(),
                    ])
                    .report_width0(self.render_menu.render_bar_w.clone())
                    .into();
                    let picker_layer = iced::widget::pin(
                        container(adaptive)
                            .width(iced::Length::Fixed((rect.width - VP_INSET).max(1.0))),
                    )
                    .position(iced::Point::new(x + VP_INSET, y + VP_INSET));
                    viewport_stack = viewport_stack.push(picker_layer);
                }

                // Hide the ViewCube first — before the render bar — when they collide.
                if viewcube_visible {
                    let cube_x = (rect.x + rect.width - VIEWCUBE_HIT_SIZE - VIEWCUBE_PAD).max(0.0);
                    let cube_y = (rect.y + VIEWCUBE_PAD).max(0.0);

                    let controls = iced::widget::pin(viewcube_nav_controls(Some(active_vp), None))
                        .position(iced::Point::new(cube_x, cube_y));
                    viewport_stack = viewport_stack.push(controls);

                    let ucs_current = tab
                        .active_ucs
                        .as_ref()
                        .map(|u| u.name.clone())
                        .unwrap_or_default();
                    // Epoch-memoised (#34): Arc clone per frame, rebuilt only
                    // after a UCS-table bump.
                    let ucs_names = tab.scene.cached_ucs_names();
                    let picker = iced::widget::pin(iced::widget::opaque(viewcube_ucs_picker(
                        ucs_current,
                        ucs_names,
                    )))
                    .position(iced::Point::new(
                        cube_x + VIEWCUBE_HIT_SIZE * 0.5 - UCS_PICKER_W * 0.5,
                        cube_y + VIEWCUBE_HIT_SIZE + 10.0,
                    ));
                    viewport_stack = viewport_stack.push(picker);
                }
            }

            if viewcube_visible && !is_paper {
                // Place the ViewCube hit area in the active model tile's top-right
                // corner so it tracks the active panel in a tiled layout. The hit
                // test in update.rs already maps clicks through the active tile.
                let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
                let rect = tab.scene.active_model_tile_bounds(vw, vh);
                // A single tile is the whole canvas: the corner widgets are then
                // aligned by the layout, not pinned at a pixel position taken from
                // `vp_size`, which is measured after this view is built and can be
                // a transient value for the frame a dialog closes.
                let whole_canvas = viewcube::tile_is_whole_canvas(rect, (vw, vh));
                let (controls_pad, picker_pad) = viewcube::corner_paddings();
                let cube_x = (rect.x + rect.width - VIEWCUBE_HIT_SIZE - VIEWCUBE_PAD).max(0.0);
                let cube_y = (rect.y + VIEWCUBE_PAD).max(0.0);

                // Cube hit area + nav controls (home / roll / nudge) as one layer.
                if whole_canvas {
                    viewport_stack = viewport_stack.push(viewcube::top_right_layer(
                        viewcube_nav_controls(None, Some(self.plan_lock_on(i))),
                        controls_pad,
                    ));
                } else {
                    let controls =
                        iced::widget::pin(viewcube_nav_controls(None, Some(self.plan_lock_on(i))))
                            .position(iced::Point::new(cube_x, cube_y));
                    viewport_stack = viewport_stack.push(controls);
                }

                // WCS / named-UCS selector under the cube.
                let ucs_current = tab
                    .active_ucs
                    .as_ref()
                    .map(|u| u.name.clone())
                    .unwrap_or_default();
                // Epoch-memoised (#34): Arc clone per frame, rebuilt only
                // after a UCS-table bump.
                let ucs_names = tab.scene.cached_ucs_names();
                let picker = iced::widget::opaque(viewcube_ucs_picker(ucs_current, ucs_names));
                if whole_canvas {
                    viewport_stack =
                        viewport_stack.push(viewcube::top_right_layer(picker, picker_pad));
                } else {
                    viewport_stack =
                        viewport_stack.push(iced::widget::pin(picker).position(iced::Point::new(
                            cube_x + VIEWCUBE_HIT_SIZE * 0.5 - UCS_PICKER_W * 0.5,
                            cube_y + VIEWCUBE_HIT_SIZE + 10.0,
                        )));
                }
            }

            if let Some(dyn_ol) = dyn_input_overlay {
                if !tab.is_start {
                    viewport_stack = viewport_stack.push(dyn_ol);
                }
            }

            // HATCH's settings float at the drawing's top left (HPDLGMODE,
            // or seTtings).
            if self.hatch_panel_visible() {
                if let Some(settings) = self.running_hatch_settings() {
                    let layers = self.hatch_layer_names();
                    let defaults = self.hatch_defaults(&settings);
                    // It fits between its top and the command line.
                    let top = 40.0;
                    let max_height = tab.scene.selection.borrow().view.vp_size.1
                        - top
                        - command_line_inset_for_tab(self, i)
                        - 8.0;
                    // Inherit Properties picks for a new hatch only.
                    let inherit = tab.active_cmd.as_ref().is_some_and(|command| {
                        command.hatch_panel().is_some_and(|c| c.hatch_panel_edit().is_none())
                    });
                    viewport_stack = viewport_stack.push(position_canvas_overlay(
                        iced::Point::new(12.0, top),
                        crate::ui::window::hatch_panel::view(
                            settings,
                            &self.hatch_ui.hatch_drafts,
                            defaults,
                            layers,
                            max_height,
                            inherit,
                        ),
                    ));
                }
            }
            let (vw, vh) = tab.scene.selection.borrow().view.vp_size;
            let bar_bounds = tab.scene.active_model_tile_bounds(vw, vh);
            let bar_color = crate::ui::overlay::authoring::AuthoringVisualOptions::new(
                &self.prefs.block_editor,
                &tab.scene.session.document,
                crosshair_background(tab, is_paper),
            )
            .action;
            for (group, point, offset, width) in self.action_bar_layout(bar_bounds) {
                let bar = crate::ui::window::block_action_bars::view(
                    group,
                    tab.selected_authoring,
                    offset,
                    width,
                    tab.active_cmd.is_none(),
                    bar_color,
                );
                viewport_stack = viewport_stack.push(position_canvas_overlay(point, bar));
            }
            // The Test Block window keeps the definition's current
            // visibility state and lookup row on screen.
            if tab.block_test.is_some() {
                if let Some(widgets) = self.test_block_widgets(i) {
                    let height = test_block_widgets_height(&widgets);
                    if height > 0.0 {
                        let min_x = bar_bounds.x + 4.0;
                        let max_x = (bar_bounds.x + bar_bounds.width - TEST_WIDGET_PANEL_W - 4.0)
                            .max(min_x);
                        let x = (bar_bounds.x + (bar_bounds.width - TEST_WIDGET_PANEL_W) * 0.5)
                            .clamp(min_x, max_x);
                        let y = bar_bounds.y + bar_bounds.height
                            - height
                            - command_line_inset_for_tab(self, i)
                            - 8.0;
                        viewport_stack = viewport_stack.push(position_canvas_overlay(
                            iced::Point::new(x, y),
                            test_block_widgets_panel(&widgets),
                        ));
                    }
                }
            }
            if let Some(popup) = self.grip_edit.grip_popup.as_ref() {
                if !tab.is_start {
                    let labels: Vec<String> = popup
                        .items
                        .iter()
                        .map(|item| {
                            let (mark, raw) = item
                                .label
                                .strip_prefix("✓ ")
                                .map_or(("", item.label), |raw| ("✓ ", raw));
                            format!("{mark}{}", crate::i18n::translate(raw))
                        })
                        .collect();
                    let max_len = labels
                        .iter()
                        .map(|label| label.chars().count())
                        .max()
                        .unwrap_or(8) as f32;
                    let row_w = max_len * 7.0 + 24.0;
                    let mut col = column![].spacing(0).width(iced::Length::Fixed(row_w));
                    for (idx, label) in labels.into_iter().enumerate() {
                        let is_sel = idx == popup.selected;
                        let btn = button(text(label).size(12))
                            .on_press(Message::Grip(GripMsg::MenuPick(idx)))
                            .padding([3, 10])
                            .width(Fill)
                            .style(move |theme: &Theme, status| {
                                let palette = theme.palette();
                                let pair = match (is_sel, status) {
                                    (true, _) => Some(palette.primary.strong),
                                    (_, iced::widget::button::Status::Hovered) => {
                                        Some(palette.background.strong)
                                    }
                                    _ => None,
                                };
                                iced::widget::button::Style {
                                    background: pair.map(|p| Background::Color(p.color)),
                                    border: Border {
                                        color: Color::TRANSPARENT,
                                        width: 0.0,
                                        radius: 0.0.into(),
                                    },
                                    text_color: pair
                                        .map(|p| p.text)
                                        .unwrap_or(palette.background.base.text),
                                    ..Default::default()
                                }
                            });
                        col = col.push(btn);
                    }
                    let menu_panel = container(col).padding(2).style(|theme: &Theme| {
                        let palette = theme.palette();
                        container::Style {
                            background: Some(Background::Color(palette.background.weak.color)),
                            border: Border {
                                color: palette.background.neutral.color,
                                width: 1.0,
                                radius: 3.0.into(),
                            },
                            ..Default::default()
                        }
                    });
                    // Offset the menu by 12 px so the cursor doesn't land on
                    // the first item immediately, matching the right-click
                    // context menu's "panel below the click point" feel.
                    let anchor = iced::Point::new(popup.anchor.x + 12.0, popup.anchor.y + 12.0);
                    viewport_stack =
                        viewport_stack.push(position_canvas_overlay(anchor, menu_panel.into()));
                }
            }

            // Dynamic-block visibility-state dropdown.
            if let Some(popup) = self.block_dialogs.visibility_popup.as_ref() {
                if !tab.is_start {
                    let max_len = popup
                        .items
                        .iter()
                        .map(|s| s.chars().count())
                        .max()
                        .unwrap_or(4) as f32;
                    // +2 chars for the leading "✓ " / "  " marker column.
                    let row_w = (max_len + 2.0) * 7.0 + 24.0;
                    let mut col = column![].spacing(0).width(iced::Length::Fixed(row_w));
                    for (idx, name) in popup.items.iter().enumerate() {
                        let is_cur = popup.current == Some(idx);
                        let mark: Element<'_, Message> = if is_cur {
                            crate::ui::icons::themed_check_cell(true)
                        } else {
                            Space::new().width(11).into()
                        };
                        let btn = button(
                            row![container(mark).width(16), text(name).size(12),]
                                .spacing(2)
                                .align_y(iced::Center),
                        )
                        .on_press(Message::BlockStatePick(BlockStatePickMsg::VisibilityPick(idx)))
                        .padding([3, 10])
                        .width(Fill)
                        .style(move |theme: &Theme, status| {
                            let palette = theme.palette();
                            iced::widget::button::Style {
                                background: matches!(status, iced::widget::button::Status::Hovered)
                                    .then_some(Background::Color(palette.primary.weak.color)),
                                border: Border {
                                    color: Color::TRANSPARENT,
                                    width: 0.0,
                                    radius: 0.0.into(),
                                },
                                text_color: palette.background.base.text,
                                ..Default::default()
                            }
                        });
                        col = col.push(btn);
                    }
                    let panel =
                        container(iced::widget::scrollable(col).height(iced::Length::Shrink))
                            .height(iced::Length::Fit.max(360.0))
                            .padding(2)
                            .style(|theme: &Theme| {
                                let palette = theme.palette();
                                container::Style {
                                    background: Some(Background::Color(
                                        palette.background.weak.color,
                                    )),
                                    border: Border {
                                        color: palette.background.neutral.color,
                                        width: 1.0,
                                        radius: 3.0.into(),
                                    },
                                    ..Default::default()
                                }
                            });
                    let anchor = iced::Point::new(popup.anchor.x + 12.0, popup.anchor.y + 12.0);
                    viewport_stack =
                        viewport_stack.push(position_canvas_overlay(anchor, panel.into()));
                }
            }
            if let Some(popup) = self.table_edit_ui.table_popup.as_ref() {
                if !tab.is_start {
                    let panel = value_list_panel(popup);
                    let (cw, ch) = tab.scene.selection.borrow().view.vp_size;
                    let bounds = tab.scene.active_model_tile_bounds(cw, ch);
                    if let Some(anchor) = self.table_popup_anchor(i, bounds) {
                        viewport_stack = viewport_stack.push(position_canvas_overlay_near_cursor(
                            anchor,
                            command_line_inset_for_tab(self, i),
                            panel,
                        ));
                    }
                }
            }

            // Selection actions: with only PDF underlays or only xrefs
            // selected, their tools take the right edge (over the paper-space
            // tools, which come back when the selection changes).
            // ponytail: one right-edge toolbar at a time; stack them if both
            // are ever needed together.
            let selection_tools = if tab.is_start {
                None
            } else if tab.scene.session.table_cells_handle().is_some() {
                if !self.panels_shown.show_table_cell_panel {
                    None
                } else {
                    let tools = crate::ui::ribbon::table_cell_tools();
                    let align = crate::ui::ribbon::table_cell_alignments();
                    // Rows and columns side by side: above | left,
                    // below | right, delete rows | delete columns.
                    let rows_cols: Vec<_> = [0, 3, 1, 4, 2, 5]
                        .iter()
                        .map(|&i| tools[i].clone())
                        .collect();
                    // Rows and columns, merging and locking, the nine
                    // alignments three to a row, formats, inserts, linked
                    // data and the cell's text, two to a row: a panel in the
                    // hatch panel's style.
                    crate::ui::side_toolbar::view_panel(
                        "Table Cell",
                        &[
                            ("Rows and Columns", &rows_cols[..], 2),
                            ("Merge and Lock", &tools[6..9], 2),
                            ("Alignment", &align[..], 3),
                            ("Format", &tools[9..12], 2),
                            ("Insert", &tools[12..16], 2),
                            ("Data", &tools[16..], 2),
                        ],
                    )
                }
            } else if self.ribbon.xref_context() {
                crate::ui::side_toolbar::view(&crate::ui::ribbon::xref_tools())
            } else if let Some(shown) = self.ribbon.point_cloud_context() {
                crate::ui::side_toolbar::view_with_active(
                    &crate::ui::ribbon::point_cloud_tools(),
                    &move |id| id == "_PCCROPSHOW" && shown,
                )
            } else if let Some(ctx) = self.ribbon.underlay_context() {
                let ctx = ctx.clone();
                crate::ui::side_toolbar::view_with_active(
                    &crate::ui::ribbon::pdf_underlay_tools(ctx.kind),
                    &move |id| match id {
                        "_PDFULMONO" => ctx.monochrome,
                        "_PDFULSHOW" => ctx.shown,
                        "_PDFULSNAP" => ctx.snap,
                        _ => false,
                    },
                )
            } else {
                None
            };
            if let Some(tb) = selection_tools {
                viewport_stack = viewport_stack.push(tb);
            } else if is_paper && !tab.is_start && self.paper_toolbar_shown() {
                if let Some(tb) =
                    crate::ui::side_toolbar::view(&crate::modules::layout::paper_space_tools())
                {
                    viewport_stack = viewport_stack.push(tb);
                }
            }

            // In-place block edit (REFEDIT): right-edge toolbar with Save / Discard
            // so the edit can be finished by clicking. (#136)
            if let (Some(session), false) = (tab.refedit_session.as_ref(), tab.is_start) {
                use crate::modules::draw::modify::refedit::{refedit_set_tools, refedit_tools};
                let set_tools = refedit_set_tools();
                let close_tools = refedit_tools();
                let header = crate::ui::side_toolbar::refedit_header(
                    &session.block_name,
                    refedit_working_set_count(session, tab),
                );
                if let Some(tb) = crate::ui::side_toolbar::view_sections(
                    Some(header),
                    &[&set_tools, &close_tools],
                    &|_| false,
                ) {
                    viewport_stack = viewport_stack.push(tb);
                }
            }

            // BEDIT block editor: right-edge Save Block / Discard toolbar (#261).
            if tab.active_block_edit.is_some() && !tab.is_start {
                if let Some(tb) = crate::ui::side_toolbar::view(
                    &crate::modules::draw::modify::block_edit::block_edit_tools(),
                ) {
                    viewport_stack = viewport_stack.push(tb);
                }
            }

            // Geometry Cleanup review mode: its toolbar over the drawing.
            if self.palettes.geometry_cleanup.review_shown && !tab.is_start {
                viewport_stack = viewport_stack.push(
                    crate::ui::window::geometry_cleanup::review_toolbar(&self.palettes.geometry_cleanup),
                );
            }

            // Count mode: a blue frame round the drawing and the count toolbar.
            if let (Some(mode), false) = (tab.count.as_ref(), tab.is_start) {
                viewport_stack = viewport_stack.push(crate::ui::window::count_palette::border());
                viewport_stack = viewport_stack.push(crate::ui::window::count_palette::toolbar(
                    mode,
                    &tab.scene.session.document,
                ));
            }

            // Reserve the overlaid command line when placing cursor-anchored panels.
            mark("chrome");
            let command_line_inset = command_line_inset_for_tab(self, i);
            if let Some((at, menu)) = self.geometry_cleanup_marker_menu(i) {
                // The menu starts on the marker's corner, so the pointer goes
                // from the marker onto it with no gap between them.
                let reach = crate::ui::window::geometry_cleanup::MARKER_REACH * 0.5;
                viewport_stack = viewport_stack.push(overlay::position_canvas_overlay_clamped(
                    at,
                    command_line_inset,
                    iced::Vector::new(reach, reach),
                    menu,
                ));
            }
            // The conversation of the one selected review note, beside it.
            if let Some((at, card)) = self.review_note_card(i) {
                viewport_stack = viewport_stack.push(overlay::position_canvas_overlay_clamped(
                    at,
                    command_line_inset,
                    iced::Vector::new(6.0, 0.0),
                    card,
                ));
            }
            if i == self.active_tab {
                if let Some((cursor, tip)) = self.hovered_dynamic_grip_tip() {
                    viewport_stack =
                        viewport_stack.push(overlay::grip_tip_overlay(cursor, command_line_inset, tip));
                }
                if !tab.is_start {
                    let (labels, area) = self.measurement_screen_labels(i, command_line_inset);
                    if !labels.is_empty() {
                        let angles = self.measurement_screen_angles(i, command_line_inset);
                        viewport_stack = viewport_stack
                            .push(overlay::measurement_labels_overlay(labels, angles, area));
                    }
                    if let Some(readout) = self.measurement_readout(i) {
                        viewport_stack = viewport_stack.push(overlay::measurement_overlay(
                            readout.anchor,
                            command_line_inset,
                            readout.text,
                        ));
                    }
                }
            }
            // Quick Properties: stay near the selection cursor, flipping around
            // it as needed to remain inside the visible drawing area.
            // Floating (QPLOCATION 1): where it was last dragged.
            // It steps aside once a command runs or something is typed (#2458).
            if i == self.active_tab
                && !tab.is_start
                && tab.active_cmd.is_none()
                && self.command_line.input.is_empty()
            {
                tab.seed_by_layer_color();
                let shown = self.quick_box(i);
                if let Some(panel) = shown.and_then(|shown| tab.properties.box_view(&shown)) {
                    viewport_stack = viewport_stack.push(if self.prefs.quick_properties_float {
                        overlay::position_canvas_overlay_clamped(
                            self.quick_properties_pos,
                            command_line_inset,
                            iced::Vector::ZERO,
                            panel,
                        )
                    } else {
                        overlay::position_box_near_cursor(
                            self.quick_properties_anchor,
                            command_line_inset,
                            f32::from(self.prefs.quick_properties_distance),
                            overlay::Side {
                                left: matches!(self.prefs.quick_properties_quadrant, 1 | 2),
                                above: matches!(self.prefs.quick_properties_quadrant, 0 | 1),
                            },
                            None,
                            Some(self.quick_properties_seen.clone()),
                            panel,
                        )
                    });
                }
                if let Some(tip) = self.rollover_view(i, command_line_inset) {
                    viewport_stack = viewport_stack.push(tip);
                }
            }

            // Shared performance panel: terminal PERF lines plus the current
            // tessellation summary. Copy / Clear mirror the command-history panel.
            if self.status_ui.perf_hud {
                let s = &tab.scene;
                let render_bar_w = f32::from_bits(
                    self.render_menu.render_bar_w.load(std::sync::atomic::Ordering::Relaxed),
                );
                let perf_w = if render_bar_w.is_finite() && render_bar_w > 1.0 {
                    render_bar_w
                } else {
                    320.0
                };
                let summary = format!(
                    "tess {:.1} ms · {} wires · epoch {}",
                    s.tessellation.last_tess_ms.get(),
                    s.tessellation.last_tess_wires.get(),
                    s.epochs.geometry_epoch,
                );
                let trace = crate::perf::snapshot_tail_text(80);
                let trace = if trace.is_empty() {
                    t!("No samples yet").into_owned()
                } else {
                    trace
                };
                let perf_button_style = |theme: &Theme, status: button::Status| {
                    let palette = theme.palette();
                    let pair = if matches!(status, button::Status::Hovered) {
                        palette.background.strong
                    } else {
                        palette.background.weak
                    };
                    button::Style {
                        background: Some(Background::Color(pair.color)),
                        text_color: pair.text,
                        border: Border {
                            color: palette.background.neutral.color,
                            width: 1.0,
                            radius: 3.0.into(),
                        },
                        ..Default::default()
                    }
                };
                let copy_btn = button(
                    row![
                        crate::ui::icons::themed_primary(crate::ui::icons::COPY, 11.0),
                        text(t!("Copy")).size(11),
                    ]
                    .spacing(4)
                    .align_y(iced::Center),
                )
                .on_press(Message::Perf(PerfMsg::Copy))
                .style(perf_button_style)
                .padding([2, 6]);
                let clear_btn = button(
                    row![
                        crate::ui::icons::themed_danger(crate::ui::icons::TRASH, 11.0),
                        text(t!("Clear")).size(11),
                    ]
                    .spacing(4)
                    .align_y(iced::Center),
                )
                .on_press(Message::Perf(PerfMsg::Clear))
                .style(perf_button_style)
                .padding([2, 6]);
                let header = row![
                    text(t!("PERF"))
                        .size(12)
                        .style(|theme: &Theme| iced::widget::text::Style {
                            color: Some(theme.palette().success.base.color),
                        }),
                    Space::new().width(iced::Length::Fill),
                    copy_btn,
                    clear_btn,
                ]
                .spacing(6)
                .align_y(iced::Center);
                let log = scrollable(text(trace).size(11))
                    .height(iced::Length::Fixed(220.0))
                    .width(iced::Length::Fill);
                let panel = container(
                    column![
                        header,
                        text(summary)
                            .size(11)
                            .style(|theme: &Theme| iced::widget::text::Style {
                                color: Some(theme.palette().success.base.color),
                            }),
                        log,
                    ]
                    .spacing(5),
                )
                .width(iced::Length::Fixed(perf_w))
                .padding(6)
                .style(|_: &Theme| container::Style {
                    background: None,
                    border: Border::default(),
                    ..Default::default()
                });
                viewport_stack = viewport_stack.push(position_canvas_overlay(
                    iced::Point::new(12.0, 40.0),
                    panel.into(),
                ));
            }

            if self.selection_ui.selection_cycling > 0 && self.selection_ui.cycle_candidates.is_none() {
                let cursor = {
                    let selection = tab.scene.selection.borrow();
                    (!selection.input.pointer_away)
                        .then_some(selection.input.last_move_pos)
                        .flatten()
                };
                if let Some(point) = cursor.filter(|&cursor| {
                    self.status_ui.cycle_hits.len() >= 2
                        && (self.status_ui.cycle_point == Some((tab.id, cursor))
                            || self.selection_cycle_holds(i, cursor))
                }) {
                    let icon = iced::widget::svg::<Theme>(iced::widget::svg::Handle::from_memory(
                        include_bytes!("../../../assets/icons/status/selcycle.svg").as_slice(),
                    ))
                    .width(14)
                    .height(14);
                    let badge: Element<'_, Message> = iced::widget::pin(icon)
                        .position(iced::Point::new(point.x + 13.0, point.y + 13.0))
                        .into();
                    viewport_stack = viewport_stack.push(badge);
                }
            }
            // Selection-cycling list box: pick among overlapping objects.
            if let Some(cycle) = &self.selection_ui.cycle_candidates {
                if !tab.is_start && cycle.tab_id == tab.id {
                    let items: Vec<crate::ui::popup::cycle_popup::CycleCandidate> = cycle
                        .handles
                        .iter()
                        .filter_map(|&h| {
                            tab.scene.session.document.get_entity(h).map(|e| {
                                let style = crate::scene::view::render::render_style_for_viewport(
                                    &tab.scene.session.document,
                                    e,
                                    None,
                                );
                                crate::ui::popup::cycle_popup::CycleCandidate {
                                    handle: h,
                                    type_name: crate::entities::traits::entity_type_name(e)
                                        .to_string(),
                                    layer: e.common().layer.clone(),
                                    color: style.0,
                                }
                            })
                        })
                        .collect();
                    if !items.is_empty() {
                        viewport_stack = viewport_stack.push(
                            crate::ui::popup::cycle_popup::cycle_popup_overlay(cycle.point, items),
                        );
                    }
                }
            }

            // Right-click context menu. Lives inside the viewport stack so
            // the cursor position (canvas-relative) anchors the menu under
            // the cursor instead of drifting into window-relative space.
            if !tab.is_start {
                let (ctx_pos, highlighted, placed) = {
                    let sel = tab.scene.selection.borrow();
                    (
                        sel.menu.open_at,
                        sel.menu.ui.highlighted,
                        sel.menu.placed.clone(),
                    )
                };
                if let Some(p) = ctx_pos {
                    let menu = self.current_context_menu();
                    viewport_stack = viewport_stack.push(viewport_context_menu_overlay(
                        p,
                        command_line_inset,
                        &menu,
                        highlighted,
                        placed,
                        self.prefs.context_submenus_beside,
                    ));
                }
            }

            // Quad cursor menu — the selection-boundary popup state's quad
            // sibling of the context menu. Its card is pushed after the
            // context-menu panel so, while both would somehow be open, the
            // quad card covers the menu (docs/quad-menu.md §3.5); the push
            // above stays keyed to `open_at` and must not change.
            if !tab.is_start {
                let quad = tab.scene.selection.borrow().menu.quad.clone();
                if let Some(quad) = quad {
                    if self
                        .quad_menu.quad_panels
                        .first()
                        .is_some_and(|panel| !panel.items.is_empty())
                    {
                        viewport_stack = viewport_stack.push(viewport_quad_overlay(
                            &quad,
                            &self.quad_menu.quad_panels,
                            self.prefs.quad_width as usize,
                            command_line_inset,
                        ));
                    }
                }
            }

            // In-place MText editor (toolbar + text area), anchored at the
            // insertion-point click.
            if !tab.is_start {
                let canvas = tab.scene.selection.borrow().view.vp_size;
                // The editor's modal would swallow the clicks of a pick that
                // the Field dialog started from it, so it waits meanwhile.
                if let (Some(ed), Some(cell)) =
                    (self.mtext_editor.as_ref(), self.table_cell_canvas())
                {
                    viewport_stack =
                        viewport_stack.push(overlay::table_cell_editor_overlay(
                            ed,
                            cell,
                            canvas,
                            self.display_options.field_display,
                        ));
                }
                if let Some(ed) = self
                    .mtext_editor
                    .as_ref()
                    .filter(|_| tab.active_cmd.is_none() && self.table_edit_ui.table_cell_editor.is_none())
                {
                    let styles: Vec<String> = tab
                        .scene
                        .session.document
                        .text_styles
                        .iter()
                        // A shape file's style has no name of its own.
                        .filter(|s| !s.is_shape_file && !s.name.is_empty())
                        .map(|s| s.name.clone())
                        .collect();
                    let (camera, bounds) =
                        tab.scene.viewport_edit_frame(canvas).unwrap_or_else(|| {
                            (
                                tab.scene.view_state.camera.borrow().clone(),
                                tab.scene.active_model_tile_bounds(canvas.0, canvas.1),
                            )
                        });
                    let project = |p| {
                        camera
                            .project(p, bounds)
                            .map(|p| iced::Point::new(p.x + bounds.x, p.y + bounds.y))
                    };
                    let frame = (|| {
                        let origin = project(ed.pos)?;
                        let [mut x, mut y] = [
                            project(ed.pos + ed.axes[0])? - origin,
                            project(ed.pos + ed.axes[1])? - origin,
                        ];
                        if (x.x * y.y - x.y * y.x).abs() < 1e-8 {
                            return None;
                        }
                        // Not WYSIWYG (MTEXTFIXED 2): a text too small to read
                        // is shown at a readable size, and level.
                        if !crate::app::mtext_prefs::prefs().wysiwyg {
                            (x, y) = overlay::level_on_screen(x, y);
                            let shown = x.x.hypot(x.y) * ed.text_height() as f32;
                            if shown < overlay::MTEXT_READABLE_BELOW_PX {
                                let k = overlay::MTEXT_READABLE_PX / shown.max(1e-9);
                                x *= k;
                                y *= k;
                            }
                        }
                        let angle = overlay::editor_angle(ed);
                        let (sin, cos) = angle.sin_cos();
                        let width = (ed.frame_width() as f32).max(0.001);
                        let (top, bottom) = ed.frame_extent();
                        let growth = ed.box_growth();
                        let left = if growth == 2.0 {
                            -width * 0.5
                        } else if growth < 0.0 {
                            -width
                        } else {
                            0.0
                        };
                        let point = |u: f32, v: f32| {
                            origin + x * (u * cos - v * sin) + y * (u * sin + v * cos)
                        };
                        Some(crate::app::table_cell_edit::CellCanvas {
                            origin,
                            x,
                            y,
                            height: ed.height_value() as f32,
                            fill: None,
                            corners: [
                                point(left, top),
                                point(left + width, top),
                                point(left + width, bottom),
                                point(left, bottom),
                            ],
                        })
                    })();
                    if let Some(frame) = frame {
                        viewport_stack = viewport_stack
                            .push(overlay::mtext_inplace_overlay(
                                ed,
                                styles,
                                frame,
                                canvas,
                                self.mtext_toolbar_shown(),
                                self.prefs.mtext_toolbar == 1,
                                self.display_options.field_display,
                                command_line_inset,
                            ));
                    } else {
                        viewport_stack = viewport_stack.push(mtext_editor_overlay(
                            ed,
                            styles,
                            self.modal_frame.modal_offset,
                            self.modal_frame.modal_resize,
                            self.modal_frame.modal_content_size,
                            self.display_options.field_display,
                        ));
                    }
                }
                if let Some(ed) = &self.text_inline {
                    viewport_stack = viewport_stack.push(text_inline_overlay(ed, canvas));
                }
            }
        }

        if self.panels_shown.show_node_graph && !tab.is_start {
            let sections = self.graph_all_sections(i);
            viewport_stack = viewport_stack.push(tab.graph.view(
                sections,
                self.prefs.node_graph_links,
                tab.active_cmd.is_some(),
            ));
        }

        viewport_stack
    }

    /// Renders a detached peer drawing window (`Detached::Document(tab_id)`):
    /// single custom-drawn title bar (reusing `ui::title_bar`, matching the main
    /// window's platform button style with a compact Dock-back action) + full CAD
    /// viewport + compact bottom Model/Layout & coordinate bar. Ribbon and dock
    /// palettes remain in the main window and target whichever drawing is active.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn view_detached_document<'a>(
        &'a self,
        window: &'a crate::app::tool_windows::OsWindow,
        tab_id: u64,
    ) -> Option<Element<'a, Message>> {
        use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};
        let idx = self.tabs.iter().position(|t| t.id == tab_id)?;
        let tab = &self.tabs[idx];
        let is_active_target = idx == self.active_tab;

        let viewport_stack = self.build_document_viewport(idx, &|_| {});
        let viewport: Element<'a, Message> = Element::from(viewport_stack)
            .map(move |msg| Message::DocWindow(tab_id, Box::new(msg)));
        let show_cmd_line = !self.main_window_hosts_command_line()
            && is_active_target
            && !self.thumbnail_capture_clean;
        let viewport: Element<'a, Message> = if show_cmd_line {
            self.overlay_command_line(viewport, window.placement.h.max(240.0), 0.0)
        } else {
            viewport
        };

        let header: Element<'a, Message> = if self.draws_title_bar() {
            crate::ui::title_bar::view_document(
                &tab.tab_display_name(),
                tab.dirty,
                is_active_target,
                window.maximized,
                window.title_bar_pressed,
                tab_id,
            )
        } else {
            let mut label = row![].spacing(km::TAB_INNER_GAP).align_y(iced::Center);
            if tab.dirty {
                label = label.push(crate::ui::kit::menu::dot(
                    km::DIRTY_DOT,
                    if is_active_target {
                        chrome::strong
                    } else {
                        chrome::tab_text
                    },
                ));
            }
            label = label.push(
                text(tab.tab_display_name())
                    .size(ui_text::UI)
                    .line_height(ui_text::line())
                    .wrapping(iced::widget::text::Wrapping::None),
            );
            let drag_bar = mouse_area(
                container(label)
                    .width(Fill)
                    .height(iced::Length::Fixed(km::TAB_H))
                    .padding([0, 8])
                    .align_y(iced::Center),
            )
            .on_press(Message::DocWindowBarPress(tab_id))
            .on_double_click(Message::Tab(TabMsg::Reattach {
                tab_id,
                insert_before: None,
            }))
            .interaction(iced::mouse::Interaction::Grab);
            let dock_back_btn = button(
                text(t!("Dock to Main Window"))
                    .size(ui_text::UI)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .on_press(Message::Tab(TabMsg::Reattach {
                tab_id,
                insert_before: None,
            }))
            .padding([2, 8])
            .height(iced::Length::Fixed(km::TAB_H))
            .style(tab_bar_button_style);
            let close_btn = crate::ui::dock::title_button(
                crate::ui::icons::tinted(crate::ui::icons::CLOSE, km::TITLE_ICON, chrome::text),
                Message::Tab(TabMsg::Close(tab_id)),
            );
            container(
                row![drag_bar, dock_back_btn, Space::new().width(4.0), close_btn]
                    .align_y(iced::Center)
                    .width(Fill),
            )
            .width(Fill)
            .height(iced::Length::Fixed(km::TAB_H + 4.0))
            .padding([2, 4])
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(chrome::bar(theme))),
                ..Default::default()
            })
            .into()
        };

        let layout_names = tab.scene.cached_layout_names();
        let current_layout = tab.scene.session.current_layout.as_str();
        let mut layout_row = row![].spacing(2).align_y(iced::Center);
        for name in layout_names.iter() {
            let selected = name == current_layout;
            let label = if name == "Model" {
                t!("Model").into_owned()
            } else {
                name.clone()
            };
            let target_name = name.clone();
            let btn = button(
                text(label)
                    .size(ui_text::UI)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .on_press(Message::DocWindow(
                tab_id,
                Box::new(Message::Layout(crate::ui::messages::LayoutMsg::Switch(target_name))),
            ))
            .padding([2, 8])
            .style(move |theme: &Theme, status| {
                let mut st = tab_bar_button_style(theme, status);
                if selected {
                    st.background = Some(Background::Color(chrome::surface(theme)));
                    st.text_color = chrome::strong(theme);
                }
                st
            });
            layout_row = layout_row.push(btn);
        }

        let coord_world = if tab.editing_model_space() {
            tab.ucs_xform().to_ucs(tab.last_cursor_world)
        } else {
            tab.last_cursor_world
        };
        let coord_text = format!(
            "{:.3}, {:.3}, {:.3}",
            coord_world.x, coord_world.y, coord_world.z
        );
        let active_badge = if is_active_target {
            t!("Active")
        } else {
            t!("Click to activate")
        };

        let footer = container(
            row![
                layout_row,
                Space::new().width(Fill),
                text(active_badge).size(ui_text::UI),
                Space::new().width(12.0),
                text(coord_text).size(ui_text::UI),
            ]
            .align_y(iced::Center)
            .width(Fill),
        )
        .width(Fill)
        .height(iced::Length::Fixed(24.0))
        .padding([2, 8])
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::strip(theme))),
            text_color: Some(chrome::tab_text(theme)),
            ..Default::default()
        });

        let base: Element<'a, Message> = column![header, viewport, footer]
            .width(Fill)
            .height(Fill)
            .into();
        let base = self.wrap_command_line_drag(base);

        let top = if let Some(drop_ol) = self.file_drop_overlay_for(window.id) {
            stack![base, drop_ol].width(Fill).height(Fill).into()
        } else {
            base
        };
        let frameless = crate::ui::title_bar::frameless();
        let line = if frameless && !window.maximized {
            crate::ui::icons::hairline_at(window.scale)
        } else {
            0.0
        };
        let active = self.windows.focused_window == Some(window.id);
        let outlined = crate::ui::title_bar::window_outline(top, line, active);
        let framed = crate::ui::title_bar::with_resize_edges_by(
            outlined,
            frameless && !window.maximized,
            move |dir| {
                Message::DocWindowTitleBar(tab_id, crate::ui::title_bar::TitleBarMsg::Resize(dir))
            },
        );
        Some(framed)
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
            self.recent_line_limit(band),
            allow_autocomplete && !suggest_below,
            inline_allowed,
            dyn_capturing,
            &self.command_line_ui.history_content,
            &self.command_line_ui.recent_contents,
            host_height,
            self.control.enabled,
            self.control_busy(),
            self.pending_pick_label().is_some(),
            self.panels_shown.show_node_graph,
            suggest_below,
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

    /// The primary window: viewport, ribbon, tab bar, status bar. Split out of
    /// `view` so the single-window web build can render it directly, bypassing
    /// the multi-window id dispatch above (the web build has no extra windows).
    pub fn view_main(&self) -> Element<'_, Message> {
        let view_t0 = crate::perf::enabled().then(iced::time::Instant::now);
        let view_marks: std::cell::RefCell<Vec<(&'static str, f64)>> =
            std::cell::RefCell::new(Vec::with_capacity(8));
        let mark = |name: &'static str| {
            if let Some(t0) = view_t0 {
                view_marks
                    .borrow_mut()
                    .push((name, t0.elapsed().as_secs_f64() * 1000.0));
            }
        };

        let main_idx = self.main_window_tab_index();
        let viewport_stack = self.build_document_viewport(main_idx, &mark);

        // Ribbon, dock panels, title bar and status bar always track `active_tab`
        // (whether docked in the main window or focused in a detached drawing window).
        let tab = &self.tabs[self.active_tab];
        let is_paper = tab.scene.session.current_layout != "Model";
        let thumbnail_capture_clean = self.thumbnail_capture_clean;

        // Docked pallets: each edge's icon strip and shown group (see
        // `app::dock`).
        let left_edge = self.build_edge_stack(crate::app::config::DockSide::Left, tab);
        let right_edge = self.build_edge_stack(crate::app::config::DockSide::Right, tab);

        // The workspace row is: left edge stack, viewport, right edge stack.
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        if let Some(e) = left_edge {
            parts.push(e);
        }
        let viewport: Element<'_, Message> =
            crate::ui::wrap_bar::PosReport::new(VIEWPORT_CAPTURE_BOUNDS_ID, viewport_stack).into();
        #[cfg(not(target_arch = "wasm32"))]
        let viewport: Element<'_, Message> = if main_idx != self.active_tab {
            let main_tab_id = self.tabs[main_idx].id;
            viewport.map(move |msg| Message::DocWindow(main_tab_id, Box::new(msg)))
        } else {
            viewport
        };
        // The drawing tabs sit over the drawing, between the docks, unless
        // they are set to run across the window above the palettes.
        let center: Element<'_, Message> = if self.doc_tabs_in_center() {
            column![
                doc_tab_bar(
                    &self.tabs,
                    main_idx,
                    self.doc_tabs_ui.hovered_doc_tab,
                    self.doc_tabs_ui.doc_tab_menu,
                    self.doc_tabs_ui.file_tabs_above_docks,
                    #[cfg(not(target_arch = "wasm32"))]
                    &self.windows.detached_tabs,
                    #[cfg(not(target_arch = "wasm32"))]
                    self.windows.tab_bar_drop_hover,
                ),
                viewport
            ]
            .width(Fill)
            .height(Fill)
            .into()
        } else {
            viewport
        };
        // Under a pallet docked along the bottom the command bar has a band
        // of its own below the drawing (`command_line_band`); one prompt
        // line floats over the drawing's bottom. When a detached tab owns the
        // command line, the main window renders neither the overlay nor its band.
        let show_cmd_line = !thumbnail_capture_clean && self.main_window_hosts_command_line();
        let band = if show_cmd_line && tab.dock_inset.is_some_and(|d| d.2 > 0.0) {
            self.command_line_band()
        } else {
            0.0
        };
        let center: Element<'_, Message> = if show_cmd_line {
            self.overlay_command_line(center, self.win_size.1, band)
        } else {
            center
        };
        // The docked toolbars have bands of their own round the drawing
        // area, inside the docked pallets.
        parts.push(self.with_toolbar_bands(center));
        if let Some(e) = right_edge {
            parts.push(e);
        }
        let center_stack: Element<'_, Message> = row(parts).width(Fill).height(Fill).into();
        // A pallet docked along the bottom (the Traverse Editor) takes its
        // height from the drawing: the drawing ends above it.
        let bottom = tab.dock_inset.map_or(0.0, |d| d.2) - band;
        let center_stack: Element<'_, Message> = if bottom > 0.0 {
            iced::widget::column![center_stack, iced::widget::Space::new().width(Fill).height(bottom)].width(Fill).height(Fill).into()
        } else {
            center_stack
        };
        // Floating pallets draw over the command line, so the bottom rows of
        // a tall one (Layer Manager with many layers) are not hidden by it.
        let center_stack = self.dock_overlay(center_stack, tab);

        let center_stack = self.wrap_command_line_drag(center_stack);

        // A plugin's greyed tools belong to the drawing it greyed them in.
        crate::ui::ribbon::set_disabled_tools(&self.tabs[self.active_tab].plugin_disabled_tools);
        // Stage S07: the declared commands' buttons follow the same
        // drawing's selection — the refresh rebuilds the whole disabled
        // set (greyed tools included), so the ribbon never shows a stale
        // selection state.
        #[cfg(not(target_arch = "wasm32"))]
        crate::plugin::bindings::refresh_declared_command_tools(self);
        self.ribbon.set_qat_lists(self.qat_app_lists());
        let main_ui = container({
            // Clean-screen mode drops the ribbon for a full-canvas view; the
            // menu bar and status bar stay so commands remain reachable and
            // the mode can be toggled back off.
            let mut col = column![];
            // The pull-down menus go in the title bar when the user put them
            // there and they fit; otherwise they keep a row of their own.
            let menus_in_title = self.prefs.show_menu_bar
                && self.prefs.menu_bar_position == crate::app::settings::MenuBarPosition::TitleBar
                && self.ribbon.menus_fit_title_bar(
                    self.prefs.ribbon_closed || self.clean_screen_saved.clean_screen,
                    self.tabs[self.active_tab].is_start,
                );
            // The app's own title bar heads the window, also on a clean
            // screen: it is the only way left to move or close it.
            if self.draws_title_bar() {
                let tab = &self.tabs[self.active_tab];
                col = col.push(crate::ui::title_bar::view(
                    self.ribbon.title_bar_start(
                        self.prefs.ribbon_closed || self.clean_screen_saved.clean_screen,
                        tab.is_start,
                        tab.history.undo_stack.len(),
                        tab.history.redo_stack.len(),
                        menus_in_title
                            .then(|| crate::ui::menu_bar::view_inline(self.menu_context())),
                    ),
                    &tab.tab_display_name(),
                    tab.dirty,
                    self.ribbon.title_bar_search(),
                    self.ribbon.interface_settings_button(),
                    self.ribbon.title_bar_room(),
                    self.windows.main_maximized,
                    self.windows.title_bar_pressed,
                ));
            }
            let tabs_above_ribbon =
                self.panels_shown.show_file_tabs && self.doc_tabs_ui.file_tabs_above_ribbon;
            if tabs_above_ribbon {
                col = col.push(doc_tab_bar(
                    &self.tabs,
                    main_idx,
                    self.doc_tabs_ui.hovered_doc_tab,
                    self.doc_tabs_ui.doc_tab_menu,
                    true,
                    #[cfg(not(target_arch = "wasm32"))]
                    &self.windows.detached_tabs,
                    #[cfg(not(target_arch = "wasm32"))]
                    self.windows.tab_bar_drop_hover,
                ));
            }
            if self.clean_screen_saved.clean_screen {
                // Clean screen keeps the menu row, led by the compact logo;
                // under the app's title bar, which holds both, it is alone.
                if menus_in_title {
                    // They went in the title bar.
                } else if self.prefs.show_menu_bar && self.draws_title_bar() {
                    col = col.push(crate::ui::menu_bar::view(self.menu_context()));
                } else if self.prefs.show_menu_bar {
                    col = col.push(
                        row![
                            container(self.ribbon.logo_button(false)).padding([0, 6]),
                            self.ribbon
                                .with_search_box(crate::ui::menu_bar::view(self.menu_context())),
                        ]
                        .align_y(iced::Center),
                    );
                }
            } else {
                col = col.push(
                    self.ribbon.view(
                        (self.prefs.show_menu_bar && !menus_in_title)
                            .then(|| crate::ui::menu_bar::view(self.menu_context())),
                        self.prefs.ribbon_closed,
                        is_paper,
                        self.tabs[self.active_tab].is_start,
                        self.tabs[self.active_tab].history.undo_stack.len(),
                        self.tabs[self.active_tab].history.redo_stack.len(),
                        self.panels_shown.show_block_palette,
                        self.block_visibility_context(),
                    ),
                );
            }
            // Split the `chrome` bucket so live `view-detail` traces show
            // ribbon vs status-bar construction separately (both gated on
            // PERF; zero cost otherwise).
            mark("ribbon");
            // The ribbon's own 1 px bottom line runs across the docks too.
            if self.panels_shown.show_file_tabs
                && self.doc_tabs_ui.file_tabs_above_docks
                && !tabs_above_ribbon
            {
                col = col.push(doc_tab_bar(
                    &self.tabs,
                    main_idx,
                    self.doc_tabs_ui.hovered_doc_tab,
                    self.doc_tabs_ui.doc_tab_menu,
                    self.doc_tabs_ui.file_tabs_above_docks,
                    #[cfg(not(target_arch = "wasm32"))]
                    &self.windows.detached_tabs,
                    #[cfg(not(target_arch = "wasm32"))]
                    self.windows.tab_bar_drop_hover,
                ));
            }
            let col = col.push(center_stack);
            // STATUSBAR 0 hides the status bar.
            let col = if self.prefs.status_bar_hidden {
                col
            } else {
                col.push({
                    let is_model = tab.scene.session.current_layout == "Model";
                    let scale_pill_enabled = is_model
                        || tab.scene.session.active_viewport.is_some()
                        || tab.scene.session.has_selected_viewport();
                    // The cursor is tracked in local render space; re-add the
                    // model-space world offset so the readout shows true
                    // drawing coordinates (paper space carries no offset), then
                    // report it in the active UCS — the readout follows the
                    // user's coordinate system, not raw WCS (no-op without UCS).
                    let to_readout = |p: glam::DVec3| {
                        // The readout follows the active pane's UCS — model space
                        // or inside a floating viewport (no-op without a UCS).
                        if tab.editing_model_space() {
                            tab.ucs_xform().to_ucs(p)
                        } else {
                            p
                        }
                    };
                    let cursor_coord = to_readout(tab.last_cursor_world);
                    // The last picked point (same UCS as the cursor) drives the
                    // static ($COORDS 0) and polar ($COORDS 2) readouts.
                    let last_coord = self.point_input.last_point.map(to_readout);
                    let coords_mode = tab.scene.session.document.header.coords_mode;
                    let picking = tab.active_cmd.is_some();
                    // Cached Arcs are moved (refcount bump only), never deep-cloned:
                    // `StatusBar::view` / `StatusMenuData` take ownership of the
                    // `Arc`s and borrow them internally. `current_layout` is the
                    // one true borrow — it anchors to `tab`, which outlives the
                    // call — because a call-site slice over an `Arc` temporary
                    // cannot outlive this block (E0515).
                    let layout_names = tab.scene.cached_layout_names();
                    let scale_list = tab.scene.cached_scale_picker_list();
                    let selection_types = tab.scene.entity_type_names_in_layout();
                    let current_scale_name = tab.scene.displayed_annotation_scale_name();
                    let block_tabs: Vec<String> = tab
                        .block_edits
                        .iter()
                        .map(|session| session.block_name.clone())
                        .collect();
                    let active_block = tab
                        .active_block_edit_session()
                        .map(|session| session.block_name.clone());
                    // The coordinate readout formats through the same helper
                    // the properties panel uses, so it has to see the drawing's
                    // linear-unit settings. Properties happens to set this on
                    // every refresh; the status bar redraws on its own schedule
                    // and cannot rely on that having happened.
                    crate::entities::common::set_unit_context(
                        crate::entities::common::UnitContext::from_header(
                            &tab.scene.session.document.header,
                        ),
                    );
                    // The style the visual style pill shows: the one the view
                    // is drawn with, an entered layout viewport's own or the tab's.
                    let status_render_mode = if tab.scene.session.current_layout != "Model" {
                        tab.scene
                            .session
                            .active_viewport_render_mode()
                            .unwrap_or(tab.render_mode)
                    } else {
                        tab.render_mode
                    };
                    let status_menu_data = crate::ui::statusbar::StatusMenuData {
                        layout_names: Arc::clone(&layout_names),
                        polar_custom_input: &self.status_ui.polar_custom_input,
                        viewport_scale_input: &self.status_ui.viewport_scale_input,
                        scale_is_model: is_model,
                        current_scale_name,
                        scale_list,
                        has_selection: !tab.scene.session.selection_set.selected.is_empty(),
                        selection_types,
                        selection_filter: &tab.scene.session.selection_set.selection_filter,
                        sub_object_picks: self.prefs.sub_modes(),
                        tooltip_hidden: self.status_ui.status_menu_tooltip_hidden,
                        workspaces: &self.ribbon.workspaces,
                        current_workspace: &self.ribbon.current_workspace,
                        menu_max_height: self.win_size.1
                            - 5.0 * crate::ui::statusbar::ROW_HEIGHT,
                    };
                    self.status_bar.view(
                        &self.snapper,
                        crate::ui::statusbar::StatusBarLayoutState {
                            layouts: layout_names,
                            block_tabs,
                            current_layout: &tab.scene.session.current_layout,
                            active_block,
                            is_start: tab.is_start,
                            rename_state: self.layout_ui.layout_rename_state.as_ref(),
                            viewport_scale: tab.scene.first_viewport_scale(),
                            viewport_count: tab.scene.viewport_count(),
                            in_mspace: tab.scene.session.active_viewport.is_some(),
                            show_layout_tabs: self.panels_shown.show_layout_tabs,
                            layout_tabs_one_row: self.panels_shown.layout_tabs_one_row,
                            last_layout: tab.last_layout.as_deref(),
                            annotation_scale: tab.scene.display_settings.annotation_scale,
                            scale_pill_enabled,
                            annotation_all_visible: tab.scene.annotation_all_visible(),
                            annotation_auto_add: self.anno_scale.annotation_auto_scale > 0,
                            viewport_scale_synced: tab.scene.viewport_annotation_scale_synced(),
                            viewport_locked: tab.scene.viewports_display_locked(),
                            lineweight_display: tab.scene.session.document.header.lineweight_display,
                            constraint_status: tab
                                .active_block_edit_session()
                                .map(|_| tab.scene.block_edit.block_constraint_status_mode),
                            geo_system: tab
                                .scene
                                .geo_data()
                                .map(crate::entities::object_data::geo_system_label),
                            plugin_busy: self.plugin_busy(),
                            jobs_busy: crate::app::background_jobs::global()
                                .view_at(iced::time::Instant::now())
                                .map(|jobs| crate::ui::statusbar::JobsBusy {
                                    labels: jobs.labels,
                                    percent: jobs.percent,
                                }),
                            plugin_status: tab.plugin_status.values().map(String::as_str).collect(),
                        },
                        crate::ui::statusbar::StatusBarModes {
                            grid: self.panels_shown.show_grid,
                            grid_snap: self.snapper.grid_snap(),
                            ortho_mode: self.effective_ortho_mode(),
                            polar_mode: self.prefs.polar,
                            polar_increment_deg: self.prefs.polar_increment_deg,
                            dyn_input: self.prefs.dyn_input,
                            otrack: self.snapper.otrack_enabled,
                            dynamic_ucs: self.prefs.dynamic_ucs,
                            isometric_drafting: self.prefs.isometric_drafting,
                            iso_plane: self.prefs.iso_plane,
                            clean_screen: self.clean_screen_saved.clean_screen,
                            linear_format: tab.scene.session.document.header.linear_unit_format,
                            isolation_active: tab.scene.has_hidden_objects(),
                            transparency_display: tab.scene.display_settings.transparency_display,
                            quick_properties: self.prefs.quick_properties,
                            rollover_tips: self.prefs.rollover_tips,
                            selection_filter_active: tab.scene.session.selection_filter_active(),
                            selection_cycling: self.selection_ui.selection_cycling > 0,
                            toolbars_locked: self.prefs.lockui > 0,
                            lasso: self.prefs.pick_auto & 4 != 0,
                            render_mode: status_render_mode,
                            render_style_name: named_visual_style(&tab.scene, status_render_mode),
                            view_direction: (tab.scene.session.current_layout == "Model"
                                || tab.scene.session.active_viewport.is_some())
                            .then(|| {
                                crate::ui::popup::view_direction_popup::label_for(
                                    tab.scene.active_gaze_dir(),
                                )
                            }),
                        },
                        crate::ui::statusbar::StatusBarReadout {
                            cursor_world: cursor_coord,
                            coords_mode,
                            last_point: last_coord,
                            picking,
                            modemacro: if self.status_ui.modemacro.is_empty() {
                                String::new()
                            } else {
                                self.diesel(&self.status_ui.modemacro)
                            },
                        },
                        &self.status_ui.statusbar_config,
                        status_menu_data,
                        tab.scene
                            .parametric_constraint_set(tab.current_parametric_scope())
                            .and_then(|s| s.dof),
                        tab.scene
                            .parametric_constraint_set(tab.current_parametric_scope())
                            .map(|s| s.conflicts.len())
                            .unwrap_or(0),
                        &self.gpu.gpu_status,
                        (self.space_mouse.spacemouse.visible()
                            || self.prefs.spacemouse.mode
                                != crate::input::spacemouse::NavigationMode::default())
                        .then(|| {
                            crate::ui::statusbar::spacemouse::view(
                                self.prefs.spacemouse,
                                self.space_mouse.spacemouse.status(),
                                self.space_mouse.spacemouse_paused,
                                self.spacemouse_label(),
                                self.spacemouse_mode(),
                                self.spacemouse_sheet(),
                                self.plan_locked(self.active_tab),
                            )
                        }),
                    )
                })
            };
            col.width(Fill).height(Fill)
        })
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.base.color)),
            ..Default::default()
        })
        .width(Fill)
        .height(Fill);
        mark("statusbar");

        // History labels are built only when their dropdown is actually open;
        // otherwise an empty slice short-circuits the overlay gate
        // (`dropdown_overlay` returns `None` for empty labels anyway).
        let open_dropdown = self.ribbon.open_dropdown.as_deref();
        let open_history = open_dropdown.map(crate::ui::ribbon::history_base);
        let undo_labels: Vec<String> = if open_history == Some(crate::ui::ribbon::UNDO_HISTORY_ID)
        {
            let i = self.active_tab;
            history_dropdown_labels(&self.tabs[i].history.undo_stack, self.open_command_run(i))
        } else {
            Vec::new()
        };
        let redo_labels: Vec<String> = if open_history == Some(crate::ui::ribbon::REDO_HISTORY_ID)
        {
            let i = self.active_tab;
            history_dropdown_labels(&self.tabs[i].history.redo_stack, self.open_command_run(i))
        } else {
            Vec::new()
        };
        let dropdown_layer: Element<'_, Message> = if self.block_gallery_open() {
            self.ribbon.place_dropdown(
                open_dropdown.unwrap_or(crate::modules::insert::insert_block::GALLERY_ID),
                crate::ui::window::block_palette::gallery(&self.block_dialogs.block_palette),
                crate::ui::window::block_palette::GALLERY_W,
                self.win_size.0,
            )
        } else if self.interface_settings_open() {
            self.ribbon.place_popover(
                crate::ui::interface_settings::INTERFACE_SETTINGS_ID,
                crate::ui::interface_settings::view(
                    &self.interface_settings,
                    &self.interface_snapshot(),
                ),
                self.win_size.0,
            )
        } else {
            self.ribbon
                .dropdown_overlay(
                    &undo_labels,
                    &redo_labels,
                    self.win_size,
                    self.tabs[self.active_tab].is_start,
                    &self.tabs[self.active_tab].recent_colors,
                    if self.prefs.app_menu_recent {
                        &self.recent.recent_files
                    } else {
                        &[]
                    },
                    self.recent.recent_pinned,
                    &self.open_drawing_names(),
                )
                .or_else(|| {
                    // The Start tab has no drawing for the toolbar.
                    if self.tabs[self.active_tab].is_start {
                        return None;
                    }
                    self.ribbon.qat_customize_overlay(
                        self.win_size,
                        self.prefs.show_menu_bar,
                        self.prefs.ribbon_closed,
                    )
                })
                .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into())
        };

        let open_progress_layer: Element<'_, Message> = if let Some(p) = self
            .file_jobs.opening
            .as_ref()
            .filter(|progress| progress.recovery_error.is_none())
        {
            crate::ui::window::open_progress::view(p, iced::time::Instant::now())
        } else {
            iced::widget::Space::new().width(0).height(0).into()
        };

        // A save the user asked for shows while it writes (#5320).
        #[cfg(not(target_arch = "wasm32"))]
        let saving_layer: Element<'_, Message> = match self.manual_saves_running() {
            names if names.is_empty() => iced::widget::Space::new().width(0).height(0).into(),
            names => crate::ui::window::open_progress::saving_view(&names, iced::time::Instant::now()),
        };
        #[cfg(target_arch = "wasm32")]
        let saving_layer: Element<'_, Message> = iced::widget::Space::new().width(0).height(0).into();

        // A minimized ribbon's popup lies over the drawing, under dropdowns.
        let ribbon_popup_layer: Element<'_, Message> = if self.clean_screen_saved.clean_screen || self.prefs.ribbon_closed {
            None
        } else {
            self.ribbon.minimized_popup(
                is_paper,
                self.tabs[self.active_tab].is_start,
                self.panels_shown.show_block_palette,
                self.block_visibility_context(),
                self.win_size,
            )
        }
        .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into());

        // Floating ribbon panels lie over the drawing and the palettes, under
        // the ribbon's popups and menus. With the ribbon closed they stay:
        // they are the classic toolbars then.
        let floating_layer: Element<'_, Message> =
            if self.clean_screen_saved.clean_screen || self.tabs[self.active_tab].is_start {
                None
            } else {
                self.ribbon.floating_layer(self.panels_shown.show_block_palette)
            }
            .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into());

        // Pinned slide-outs hang under their panels, over the drawing.
        let pinned_layer: Element<'_, Message> = if self.clean_screen_saved.clean_screen || self.prefs.ribbon_closed {
            None
        } else {
            self.ribbon
                .pinned_slide_outs(self.tabs[self.active_tab].is_start, self.win_size)
        }
        .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into());

        let search_layer: Element<'_, Message> = self
            .ribbon
            .search_layer()
            .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into());

        let ribbon_menu_layer: Element<'_, Message> = self
            .ribbon
            .menu_overlay(self.win_size, self.prefs.show_menu_bar, self.prefs.ribbon_closed)
            .unwrap_or_else(|| iced::widget::Space::new().width(0).height(0).into());

        // Key tips: the hint bar under the dropdowns, the codes above all.
        let (keytip_bar, keytip_layer): (Element<'_, Message>, Element<'_, Message>) =
            self.ribbon.keytip_layers().unwrap_or_else(|| {
                (
                    iced::widget::Space::new().width(0).height(0).into(),
                    iced::widget::Space::new().width(0).height(0).into(),
                )
            });

        let doc_tab_layouts_layer = self.doc_tab_layouts_layer();
        let doc_tab_menu_layer = self.doc_tab_menu_layer();
        let toolbar_float_layer = self.toolbar_float_layer();
        let composed = stack![
            main_ui,
            floating_layer,
            toolbar_float_layer,
            pinned_layer,
            ribbon_popup_layer,
            keytip_bar,
            doc_tab_layouts_layer,
            doc_tab_menu_layer,
            dropdown_layer,
            search_layer,
            ribbon_menu_layer,
            saving_layer,
            open_progress_layer,
            keytip_layer,
        ];

        // If the Plot Style editor was launched from PLOT, keep the Plot dialog
        // rendered underneath as its blocked parent.
        let modal_underlay: Element<'_, Message> = if self.active_modal
            == Some(super::ModalKind::Plotstyle)
        {
            if let Some((plot_offset, plot_resize)) = self.plot_style_panel.plotstyle_parent_plot_geometry.as_ref() {
                let plot_content = self.plot_modal_content(*plot_resize);

                crate::ui::modal::modal(
                    composed,
                    crate::tr!("modal", "plot"),
                    plot_content,
                    Message::CloseModal,
                    *plot_offset,
                    crate::ui::modal::ModalOptions::STANDARD,
                )
            } else {
                iced::widget::stack![composed].into()
            }
        } else {
            // A stack here and below, as `modal` makes one: a dialog that
            // opens or closes then keeps the state of all that lies under it.
            iced::widget::stack![composed].into()
        };

        // Open tool dialogs float over the drawing without blocking it; a
        // modal dialog below then covers them too.
        let modal_underlay = self.with_tool_windows(modal_underlay);

        // ── In-canvas modal dialogs (Plan B) ───────────────────────────────
        // Former pop-up windows render as overlays here, so they work on both
        // the native (single main window) and web builds.
        // A dialog in a window of its own is drawn there, also while it is
        // the active modal (the colour picker it opened holds it).
        let in_own_window = self.active_modal.is_some_and(|kind| {
            self.tool_ui.tool_windows
                .iter()
                .any(|tool| tool.kind == kind && !tool.in_canvas())
        });
        // A dialog's backdrop covers the title bar (see `with_window_frame`).
        // So does the shade of a plugin dialog that blocks the window.
        let mut covered = self.plugin_dialog_blocks();
        let base: Element<'_, Message> = match self.modal_content().filter(|_| !in_own_window) {
            Some(content) => {
                covered = true;
                let modal_options = if cfg!(target_arch = "wasm32")
                    && matches!(self.active_modal, Some(super::ModalKind::PluginManager))
                {
                    crate::ui::modal::ModalOptions::NOTICE
                } else if self.active_modal == Some(super::ModalKind::Cui) {
                    // Customize is a kit window, as its Manage dialog is.
                    crate::ui::modal::ModalOptions::KIT
                } else {
                    crate::ui::modal::ModalOptions::STANDARD
                };
                // The id scopes Tab to this dialog (see `dialog_focus_step`).
                let content = match self.active_modal {
                    Some(kind) => crate::app::tool_windows::focus_scope(kind, content),
                    None => content,
                };
                crate::ui::modal::modal(
                    modal_underlay,
                    self.modal_title(),
                    content,
                    Message::CloseModal,
                    self.modal_frame.modal_offset,
                    modal_options,
                )
            }
            None => iced::widget::stack![modal_underlay].into(),
        };
        // Shared CAD colour picker. Indexed ACI colours use OpenCADStudio's own
        // dialog; True Color keeps the existing iced_aw gradient picker.
        // Which part of the widget tree the frame went into. Reported as a
        // breakdown rather than one number, because a first switch to a paper
        // layout spends seconds here and `view` alone cannot say where.
        if let Some(t0) = view_t0 {
            mark("end");
            let total = t0.elapsed().as_secs_f64() * 1000.0;
            if total >= 1.0 {
                let marks = view_marks.borrow();
                // A mark opens a section; the following mark closes it, so a
                // section's cost is the gap to its successor. The first mark
                // is preceded by the preamble, reported as `head`.
                let mut detail = String::new();
                if let Some((_, first)) = marks.first() {
                    let _ =
                        std::fmt::Write::write_fmt(&mut detail, format_args!(" head={first:.1}"));
                }
                for pair in marks.windows(2) {
                    let _ = std::fmt::Write::write_fmt(
                        &mut detail,
                        format_args!(" {}={:.1}", pair[0].0, pair[1].1 - pair[0].1),
                    );
                }
                crate::perf_record!("[perf] view-detail total={total:.1}ms{detail}");
            }
        }

        let top: Element<'_, Message> = if let Some(picker) = self.colors.color_picker.as_ref() {
            // While the eyedropper is picking, the panel steps aside so the
            // whole window can be sampled.
            if let Some(eyedropper) = picker.eyedropper_view() {
                return iced::widget::stack![base, eyedropper].into();
            }
            if in_own_window {
                iced::widget::stack![base].into()
            } else {
                covered = true;
                crate::ui::modal::modal(
                    base,
                    t!("Select Color"),
                    picker.view(),
                    Message::ColorWindow(ColorWindowMsg::CloseColorPicker),
                    self.modal_frame.modal_offset,
                    crate::ui::modal::ModalOptions::NOTICE,
                )
            }
        } else {
            iced::widget::stack![base].into()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let top = if self.windows.file_drop_hover_window.is_some()
            && self.windows.file_drop_hover_window == self.windows.main_window
        {
            iced::widget::stack![top, file_drop_overlay()].into()
        } else {
            iced::widget::stack![top].into()
        };
        self.with_window_frame(top, covered)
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

    pub fn subscription(&self) -> Subscription<Message> {
        use iced::event;
        // Only request per-frame ticks while something on screen is animating
        // (currently just the open-progress indicator). Without this gate the
        // app burned 2-3% CPU continuously redrawing an unchanged view.
        // See #18.
        #[cfg(not(target_arch = "wasm32"))]
        let saving = self.tabs.iter().any(|tab| self.manual_save_running(tab.id));
        #[cfg(target_arch = "wasm32")]
        let saving = false;
        let needs_frames = saving
            || self
                .file_jobs
                .opening
                .as_ref()
                .is_some_and(|progress| progress.recovery_error.is_none());
        let frames = if needs_frames {
            crate::app::tool_windows::main_window_frames().map(Message::Tick)
        } else {
            Subscription::none()
        };
        // A history line above the command line shows whole until its fade
        // time is up and then goes: one wake just after that moment redraws
        // it. Asking for every frame of the wait kept a core busy for
        // COMMANDLINEFADETIME after each command, a layout switch or an open.
        // The wait is rounded up to whole 100 ms, so the timer is not made
        // anew on every message (the web's is an interval of its own). The
        // suggestions still follow a pause in the typing frame by frame.
        let history_tick = if self.input_search_pending() {
            crate::app::tool_windows::main_window_frames().map(Message::Tick)
        } else if let Some(left) = self.command_line.next_history_expiry() {
            let steps = u64::try_from(left.as_millis() / 100).unwrap_or(u64::MAX - 1) + 1;
            every(std::time::Duration::from_millis(steps.saturating_mul(100)))
                .map(|_| Message::Tick(iced::time::Instant::now()))
        } else {
            Subscription::none()
        };
        // While the cursor sits over a grip, request animation frames
        // so the multi-functional popup opens even when the user keeps
        // the mouse perfectly still — `ViewportMove` alone would never
        // fire again. Auto-stops once the hover clears or the popup is
        // already open.
        // Resume scene construction after the notice redraw.
        let layout_settle = if self.layout_ui.layout_settling {
            crate::app::tool_windows::main_window_frames().map(|_| Message::Layout(LayoutMsg::Settled))
        } else {
            Subscription::none()
        };
        let grip_dwell = if self.grip_edit.grip_hover.is_some() && self.grip_edit.grip_popup.is_none() {
            crate::app::tool_windows::main_window_frames().map(|_| Message::Grip(GripMsg::DwellTick))
        } else {
            Subscription::none()
        };
        // While a rollover pick is queued, drive ticks so it fires the
        // moment the cursor has been still for the dwell window — without
        // this `ViewportMove` alone never re-fires once the user stops.
        let hover_dwell = if self.hover_dwell_needs_frame() {
            crate::app::tool_windows::main_window_frames().map(|_| Message::FramePulse(FramePulseMsg::HoverDwellTick))
        } else {
            Subscription::none()
        };
        // A withheld move may be the last one: the pointer can stop, and then
        // no further move arrives to answer it. Drive frames until it is.
        let move_coalesce = if self.pointer_pulses.move_owed.is_some() {
            crate::app::tool_windows::main_window_frames().map(|_| Message::FramePulse(FramePulseMsg::MoveCoalesceTick))
        } else {
            Subscription::none()
        };
        let box_preview = if self.pointer_pulses.box_preview_pending.is_some() {
            crate::app::tool_windows::main_window_frames().map(|_| Message::FramePulse(FramePulseMsg::BoxPreviewTick))
        } else {
            Subscription::none()
        };
        // A plugin command waits for one frame that names it (#3650); a
        // window that draws none must not hold it. After such a window the
        // first frame it draws again makes the next command wait again.
        let plugin_frame_drawn = if self.plugins.plugin_frame.is_some() || self.plugins.plugin_frame_stalled {
            crate::app::tool_windows::main_window_frames().map(|_| Message::Plugin(PluginMsg::FrameDrawn))
        } else {
            Subscription::none()
        };
        let plugin_frame = if self.plugins.plugin_frame.is_some() {
            every(crate::app::plugin_frame::FRAME_TIMEOUT)
                .map(|_| Message::Plugin(PluginMsg::FrameTimeout))
        } else if self.plugin_running() {
            // A command beside the window wakes it whenever its plugin sends
            // something; the interval checks its deadline when it is silent.
            every(crate::app::plugin_run::CHECK_EVERY).map(|_| Message::Plugin(PluginMsg::RunWake))
        } else {
            Subscription::none()
        };
        // The same for the plugins that were asked for their title blocks.
        #[cfg(not(target_arch = "wasm32"))]
        let sheet_setups = if self.sheet_setups_asked() {
            every(crate::app::plugin_run::CHECK_EVERY)
                .map(|_| Message::Plugin(PluginMsg::SheetSetupsWake))
        } else {
            Subscription::none()
        };
        #[cfg(target_arch = "wasm32")]
        let sheet_setups = Subscription::none();
        // Background jobs show a status-bar pill once they have run a while;
        // nothing else redraws a quiet window, so wake it until they end.
        let jobs_pulse = if crate::app::background_jobs::global().any_running() {
            every(crate::app::background_jobs::PULSE_EVERY)
                .map(|_| Message::Background(BackgroundMsg::JobsPulse))
        } else {
            Subscription::none()
        };
        let live_map_look = self.live_map_look();
        // A deferred Properties rebuild (huge selection commit) runs on the
        // next frame instead of blocking the click that committed it.
        let properties_refresh = if self.pointer_pulses.properties_refresh_pending.is_some() {
            crate::app::tool_windows::main_window_frames().map(|_| Message::FramePulse(FramePulseMsg::PropertiesRefreshTick))
        } else {
            Subscription::none()
        };
        let qselect_input = if self.dialogs.qselect_input_pending {
            crate::app::tool_windows::main_window_frames()
                .map(|_| Message::FramePulse(FramePulseMsg::QSelectInputTick))
        } else {
            Subscription::none()
        };
        let snap_dwell = if self.grip_otrack_deadline().is_some() {
            every(std::time::Duration::from_millis(50)).map(|_| Message::Snap(SnapMsg::DwellTick))
        } else if self
            .snap_ui.snap_dwell
            .as_ref()
            .is_some_and(|dwell| !dwell.snap_resolved || dwell.preview_dirty)
        {
            crate::app::tool_windows::main_window_frames().map(|_| Message::Snap(SnapMsg::DwellTick))
        } else {
            Subscription::none()
        };
        // Interaction LOD: while the view is (or just was) navigating, keep
        // requesting frames a little past the settle point. Panning itself is
        // driven by input events, but once the cursor stops no event would fire
        // the one full-quality frame that re-renders hatches — this tick does,
        // then the scene-render cache holds it and the subscription auto-stops.
        // Underlay rasters follow the zoom once it settles; tick until then.
        let nav_settle = if self.tabs[self.active_tab].scene.underlay_resolution_stale()
            || self.tabs[self.active_tab].scene.reseed_waits()
        {
            // A still view requests no frames; a timer lets the rasters catch up.
            every(std::time::Duration::from_millis(50))
                .map(|_| Message::Tick(iced::time::Instant::now()))
        } else if self.tabs[self.active_tab].scene.is_settling() {
            crate::app::tool_windows::main_window_frames().map(Message::Tick)
        } else if crate::scene::pipeline::wire_lod::levels_pending()
            || crate::scene::pipeline::silhouettes_pending()
            || self.tabs[self.active_tab].scene.walks_pending()
            || self.tabs[self.active_tab].scene.geometry_settling()
        {
            // A level of detail built off the render path lands while the
            // view is still: a frame draws it.
            every(std::time::Duration::from_millis(50))
                .map(|_| Message::Tick(iced::time::Instant::now()))
        } else {
            Subscription::none()
        };
        // Graphics verdict: a device appears inside the first frame and a
        // dropped scene shows up as draws without one, but neither arrives
        // as a message. Tick until the verdict is in — one frame on a
        // working GPU, two seconds of them on none — then stop. The Start page draws no
        // viewport, so there is nothing to learn there.
        let gpu_probe = if matches!(self.gpu.gpu_status, crate::scene::pipeline::GpuStatus::Unknown)
            && !self.tabs[self.active_tab].is_start
        {
            crate::app::tool_windows::main_window_frames().map(Message::Tick)
        } else {
            Subscription::none()
        };
        // A compositor that delivers no frame (an occluded or throttled
        // window) must not hold the save: a timer goes ahead without it.
        let thumbnail_capture = if self.thumbnail_capture_clean {
            Subscription::batch([
                crate::app::tool_windows::main_window_frames()
                    .map(|_| Message::ThumbnailCapture(ThumbnailCaptureMsg::Frame)),
                every(std::time::Duration::from_millis(300))
                    .map(|_| Message::ThumbnailCapture(ThumbnailCaptureMsg::Frame)),
            ])
        } else {
            Subscription::none()
        };
        // C11: park a `capture` request until the window draws another frame;
        // a timer fallback prevents a request from hanging when no redraw is
        // pending.
        let capture_frame = if self.control.capture_frame_pending {
            Subscription::batch([
                crate::app::tool_windows::main_window_frames()
                    .map(|_| Message::Control(ControlMsg::CaptureFrame { redrew: true })),
                every(std::time::Duration::from_millis(50))
                    .map(|_| Message::Control(ControlMsg::CaptureFrame { redrew: false })),
            ])
        } else {
            Subscription::none()
        };
        // Expire the QuickCalc status message ("Copied 870").
        // Open or close a ribbon popup or slide-out after its delay.
        let ribbon_minimize = if self.ribbon.wants_tick() {
            every(std::time::Duration::from_millis(50)).map(|_| Message::Ribbon(RibbonMsg::Tick))
        } else {
            Subscription::none()
        };
        // A held flyout button opens its list after a moment.
        let flyout_hold = if self.toolbars_ui.hold.is_some() {
            every(std::time::Duration::from_millis(50))
                .map(|_| Message::Toolbars(crate::ui::toolbars::Msg::FlyoutTick))
        } else {
            Subscription::none()
        };
        // Turns the Plugin Manager's spinners while a download or a release
        // check runs.
        let plugin_spinner = if self.plugins.plugin_installing.is_empty()
            && self.plugins.plugin_releases_loading.is_empty()
        {
            Subscription::none()
        } else {
            every(std::time::Duration::from_millis(50)).map(|_| Message::Noop)
        };
        // Attached references changed on disk are reported (XREFNOTIFY).
        let xref_notify = if self.prefs.xref_notify > 0
            && self.tabs.iter().any(|tab| !tab.xref_stat_cache.0.is_empty())
        {
            every(std::time::Duration::from_secs(
                u64::from(self.prefs.xref_notify_minutes.max(1)) * 60,
            ))
            .map(|_| Message::Background(BackgroundMsg::XrefNotifyPoll))
        } else {
            Subscription::none()
        };
        // Embedded documents open in their own program are looked at for a save.
        let ole_edits = if self.ole_edits.is_empty() {
            Subscription::none()
        } else {
            every(std::time::Duration::from_secs(1)).map(|_| Message::Background(BackgroundMsg::OleEditPoll))
        };
        let quick_calc_flash = if self.palettes.quick_calc.flash.is_some() {
            every(crate::ui::window::quick_calc::QuickCalcPalette::flash_interval())
                .map(|_| {
                    Message::QuickCalc(crate::ui::window::quick_calc::QuickCalcMsg::FlashExpired)
                })
        } else {
            Subscription::none()
        };
        // Drain the Assistant's connection while it is open or working.
        let assistant_poll = match self.palettes.assistant.poll_interval() {
            Some(period) => every(period).map(|_| {
                Message::Assistant(crate::ui::window::assistant::AssistantMsg::Poll)
            }),
            None => Subscription::none(),
        };
        // Blink the MText preview caret while the editor is open.
        let caret_blink = if self.mtext_editor.is_some() {
            every(std::time::Duration::from_millis(530))
                .map(|_| Message::MText(MTextMsg::CaretBlink))
        } else {
            Subscription::none()
        };
        // Web: poll for per-script fonts that a drawing's text needs but hasn't
        // fetched yet. Cheap — `PollWebFonts` is a no-op when nothing is
        // pending. Native has system fonts, so no polling. (#141)
        #[cfg(target_arch = "wasm32")]
        let web_fonts =
            every(std::time::Duration::from_millis(300)).map(|_| Message::Platform(PlatformMsg::PollWebFonts));
        #[cfg(not(target_arch = "wasm32"))]
        let web_fonts = Subscription::none();
        // Periodic autosave (SAVETIME): a `.sv$` recovery copy beside the file
        // on native, an OPFS snapshot on web. SAVETIME is the interval in
        // minutes; 0 disables it. The web build checks the deadline from the
        // `PollWebFonts` tick instead: a long `time::every` there stalls every
        // other timer for its whole period (#1775).
        let autosave = if self.prefs.savetime_min > 0 && cfg!(not(target_arch = "wasm32")) {
            every(std::time::Duration::from_secs(
                self.prefs.savetime_min as u64 * 60,
            ))
            .map(|_| Message::AutoSave)
        } else {
            Subscription::none()
        };
        // Drawings handed over by a second launch (single instance) on desktop,
        // or by Android ACTION_VIEW / ACTION_SEND intents on Android.
        #[cfg(all(not(target_arch = "wasm32"), not(target_os = "android")))]
        let single_instance = crate::io::single_instance::subscribe().map(|v0| Message::FileOpen(FileOpenMsg::OpenExternal(v0)));
        #[cfg(target_os = "android")]
        let single_instance = Subscription::run(android_open_worker).map(|v0| Message::FileOpen(FileOpenMsg::OpenExternal(v0)));
        #[cfg(target_arch = "wasm32")]
        let single_instance = Subscription::none();
        // An iced message redraws the window even if the queue was empty, so
        // idle V4 runners only send a drain message when their reader or
        // output pump signals.
        #[cfg(not(target_arch = "wasm32"))]
        let plugin_drain = if crate::plugin::external::with_manager(|mgr| !mgr.ids().is_empty()) {
            if self.plugins.plugin_restart_pending
                || crate::plugin::external::with_manager(|mgr| mgr.has_legacy_runners())
            {
                // Wait for dialogs/commands to finish before a language
                // restart, and keep checking liveness for legacy runners.
                let interval = if self.plugins.plugin_dialog_state.is_some() {
                    std::time::Duration::from_millis(25)
                } else {
                    std::time::Duration::from_millis(100)
                };
                every(interval).map(|_| Message::Platform(PlatformMsg::DrainPluginRequests))
            } else {
                Subscription::run(crate::app::plugin_work::turns)
                    .map(|()| Message::Platform(PlatformMsg::DrainPluginRequests))
            }
        } else {
            Subscription::none()
        };
        #[cfg(target_arch = "wasm32")]
        let plugin_drain = Subscription::none();
        // While a sheet set is open: it reloads when its .dst changes on disk,
        // and its sheets' .dwl lock files follow the open tabs.
        #[cfg(not(target_arch = "wasm32"))]
        let sheet_set_poll = if self.sheet_sets.sheet_set.sets.is_empty() {
            Subscription::none()
        } else {
            every(std::time::Duration::from_secs(1))
                .map(|_| Message::SheetSet(crate::ui::window::sheet_set::SheetSetMsg::Poll))
        };
        #[cfg(target_arch = "wasm32")]
        let sheet_set_poll = Subscription::none();
        let hatch_pattern_keys = if self.tabs[self.active_tab]
            .properties
            .hatch_pattern_picker_open
            || self.palettes.graphic_attributes.hatch_editor.is_some()
        {
            event::listen_with(hatch_pattern_key_event)
        } else if self.rollover_picks_pattern() {
            event::listen_with(|event, status, window| match hatch_pattern_key_event(event, status, window)? {
                Message::Prop(msg) => Some(Message::Rollover(crate::ui::properties::RolloverMsg::Row(msg))),
                other => Some(other),
            })
        } else {
            Subscription::none()
        };
        // While a shortcut-editor Key cell is armed for capture, a dedicated
        // listener records the pressed combination and swallows every other
        // key so captured shortcuts do not run in the drawing.
        let keyboard_events = if self.shortcut_editor.shortcut_capture_row.is_some() {
            event::listen_with(shortcut_capture_key_event)
        } else {
            event::listen_with(window_event)
        };
        // While a column divider is dragged, a release anywhere ends it: the
        // capture layers only hear a release over their own window, and one
        // past the edge of a pallet's window of its own left the column
        // following the pointer until the next click.
        let column_drag_release = if matches!(
            self.dock_ui.dock_drag,
            Some(
                crate::ui::dock::DockDrag::LayerColumn(_)
                    | crate::ui::dock::DockDrag::WalkColumn(_)
            )
        ) {
            event::listen_with(|event, _, _| {
                use iced::mouse::{Button, Event as Mouse};
                match event {
                    iced::Event::Mouse(Mouse::ButtonReleased(Button::Left)) => {
                        Some(Message::Dock(crate::ui::dock::DockMsg::DragRelease))
                    }
                    _ => None,
                }
            })
        } else {
            Subscription::none()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let control = iced::Subscription::batch([
            super::control::subscribe().map(|v0| Message::Control(ControlMsg::Request(v0))),
            // Loopback REST channel when launched with files + --http.
            super::control::http_bridge::subscribe().map(|v0| Message::Control(ControlMsg::Request(v0))),
        ]);
        #[cfg(target_arch = "wasm32")]
        let control = every(std::time::Duration::from_millis(50))
            .map(|_| Message::Platform(PlatformMsg::PollWebControl));
        // The ends of the point cloud reads that the drawing starts (the
        // web build reads in place).
        #[cfg(not(target_arch = "wasm32"))]
        let point_cloud_reads = Subscription::run(crate::scene::model::point_cloud::read_results)
            .map(|v0| Message::Background(BackgroundMsg::PointCloudRead(v0)));
        #[cfg(target_arch = "wasm32")]
        let point_cloud_reads = Subscription::none();
        crate::input::activation::watch_presses();
        iced::Subscription::batch([
            if self.space_mouse.spacemouse.moving() && self.space_mouse.spacemouse_focused && !self.space_mouse.spacemouse_paused {
                crate::app::tool_windows::main_window_frames().map(|v0| Message::SpaceMouse(SpaceMouseMsg::Frame(v0)))
            } else {
                Subscription::none()
            },
            self.space_mouse.spacemouse
                .subscription()
                .map(|_| Message::SpaceMouse(SpaceMouseMsg::Wake)),
            crate::input::trackpad::subscription().map(|v0| Message::Gesture(GestureMsg::TrackpadPinch(v0))),
            event::listen_with(|event, _, id| match event {
                iced::Event::Touch(touch) => Some(Message::Gesture(GestureMsg::Touch(touch))),
                iced::Event::Window(window::Event::Focused) => {
                    Some(Message::SpaceMouse(SpaceMouseMsg::Focus(id, true)))
                }
                iced::Event::Window(window::Event::Unfocused) => {
                    Some(Message::SpaceMouse(SpaceMouseMsg::Focus(id, false)))
                }
                _ => None,
            }),
            control,
            column_drag_release,
            point_cloud_reads,
            frames,
            history_tick,
            layout_settle,
            grip_dwell,
            hover_dwell,
            snap_dwell,
            move_coalesce,
            box_preview,
            plugin_frame_drawn,
            sheet_setups,
            plugin_frame,
            jobs_pulse,
            live_map_look,
            properties_refresh,
            qselect_input,
            nav_settle,
            gpu_probe,
            thumbnail_capture,
            capture_frame,
            caret_blink,
            quick_calc_flash,
            assistant_poll,
            ribbon_minimize,
            flyout_hold,
            plugin_spinner,
            ole_edits,
            xref_notify,
            web_fonts,
            autosave,
            plugin_drain,
            sheet_set_poll,
            single_instance,
            hatch_pattern_keys,
            keyboard_events,
            ui_font_changes(),
            terminate_requests(),
        ])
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

// ── Document tab bar ───────────────────────────────────────────────────────

/// Right-click actions for a drawing tab. `ContextMenu` owns opening,
/// cursor-relative placement, boundary clamping, and dismissal.
fn doc_tab_context_menu(
    tab_idx: usize,
    tab_id: u64,
    has_current_path: bool,
    has_other_drawings: bool,
) -> Element<'static, Message> {
    use crate::ui::kit::menu::Item;
    let mut items = vec![
        #[cfg(not(target_arch = "wasm32"))]
        Item::new(t!("Move to New Window"), Message::Tab(TabMsg::Detach(tab_id))),
        #[cfg(not(target_arch = "wasm32"))]
        Item::Separator,
        Item::new(t!("Save All"), Message::DocTab(DocTabMsg::SaveAll)),
        Item::new(t!("Close All"), Message::DocTab(DocTabMsg::CloseAll)),
        Item::new(
            t!("Close All Other Drawings"),
            Message::DocTab(DocTabMsg::CloseOthers(tab_idx)),
        )
        .enabled(has_other_drawings),
    ];
    let _ = tab_id;
    if cfg!(not(target_arch = "wasm32")) {
        items.push(Item::Separator);
        items.push(
            Item::new(
                t!("Copy Full File Path"),
                Message::DocTab(DocTabMsg::CopyFullPath(tab_idx)),
            )
            .enabled(has_current_path),
        );
        items.push(
            Item::new(
                t!("Open File Location"),
                Message::DocTab(DocTabMsg::OpenFileLocation(tab_idx)),
            )
            .enabled(has_current_path),
        );
    }
    crate::ui::kit::menu::view(items)
}

impl OpenCADStudio {
    /// The open drawings, as the Window menu lists them: tab index and name.
    fn open_drawings(&self) -> Vec<(usize, String)> {
        self.tabs
            .iter()
            .enumerate()
            .filter(|(_, tab)| !tab.is_start)
            .map(|(index, tab)| (index, tab.tab_display_name()))
            .collect()
    }

    /// What the menu bar shows: the open drawings, the command aliases, and
    /// whether the Start tab is on show.
    fn menu_context(&self) -> crate::ui::menu_bar::MenuContext<'_> {
        crate::ui::menu_bar::MenuContext {
            drawings: self.open_drawings(),
            aliases: &self.command_line.command_aliases,
            is_start: self.tabs[self.active_tab].is_start,
            shown_toolbars: self.shown_toolbar_aliases(),
            set: &self.ribbon.menu_set,
            diesel: self.menu_diesel(),
            room: self.win_size.1,
            open: self.menus.menu_bar_open,
            marks: self.ribbon.menu_marks(),
            state: self.menu_state(),
        }
    }

    /// The toolbars on show in the current workspace (aliases).
    pub(in crate::app) fn shown_toolbar_aliases(&self) -> Vec<String> {
        self.toolbar_layout()
            .shown
            .iter()
            .map(|(alias, _)| alias.clone())
            .collect()
    }
}

/// The ☰ menu of the drawing-tab bar (also the bar's right-click menu):
/// Start, the open drawings (a check on the current one, a dot on unsaved
/// ones), then New, Open, Save All and Close All.
fn doc_tab_menu_items(
    tabs: &[DocumentTab],
    active_tab: usize,
    above_docks: bool,
) -> Vec<crate::ui::kit::menu::Item> {
    use crate::ui::kit::menu::{Item, Mark};
    let mut items = Vec::new();
    if let Some(start) = tabs.iter().position(|tab| tab.is_start) {
        items.push(
            Item::new(t!("Start"), Message::DocTab(DocTabMsg::Menu(false, Some(start))))
                .mark(Mark::Check(start == active_tab)),
        );
    }
    let drawings: Vec<_> = tabs
        .iter()
        .enumerate()
        .filter(|(_, tab)| !tab.is_start)
        .collect();
    if !drawings.is_empty() {
        items.push(Item::Separator);
    }
    for (idx, tab) in drawings {
        items.push(
            Item::new(
                tab.tab_display_name(),
                Message::DocTab(DocTabMsg::Menu(false, Some(idx))),
            )
            .mark(Mark::Check(idx == active_tab))
            .dirty(tab.dirty),
        );
    }
    items.push(Item::Separator);
    items.push(Item::new(t!("New"), Message::Tab(TabMsg::New)));
    items.push(Item::new(t!("Open"), Message::FileOpen(FileOpenMsg::OpenFile)));
    items.push(Item::new(t!("Save All"), Message::DocTab(DocTabMsg::SaveAll)));
    items.push(Item::new(t!("Close All"), Message::DocTab(DocTabMsg::CloseAll)));
    items.push(Item::Separator);
    items.push(
        Item::new(
            crate::tr!("doc-tabs", "above-palettes"),
            Message::Chrome(ChromeMsg::DocTabsAboveDocks(!above_docks)),
        )
        .mark(Mark::Check(above_docks)),
    );
    items
}

/// The layouts of drawing `idx` shown under its hovered tab: Model and its
/// paper layouts, a check on the current one; a pick switches drawing and
/// layout.
impl OpenCADStudio {
    /// The open ☰ menu of the drawing-tab bar: under the bar (and its line),
    /// its right edge on the ☰ button's, kept inside the window. A press
    /// anywhere else closes it and still reaches what is under it.
    fn doc_tab_menu_layer(&self) -> Element<'_, Message> {
        use crate::ui::style::kit_metrics as km;
        let layer = self.doc_tabs_ui.doc_tab_menu.then_some(()).and_then(|()| {
            let bounds = crate::ui::wrap_bar::dropdown_bounds(DOC_TAB_MENU_ID)?;
            let items = doc_tab_menu_items(&self.tabs, self.active_tab, self.doc_tabs_ui.file_tabs_above_docks);
            let width = crate::ui::kit::menu::width(&items);
            let x = (bounds.x + bounds.width - width)
                .min(self.win_size.0 - width)
                .max(0.0);
            let y = bounds.y + km::TAB_H + km::TAB_LINE;
            let menu = container(crate::ui::kit::menu::view(items))
                .padding(iced::Padding::ZERO.top(y).left(x))
                .width(Fill)
                .height(Fill);
            let close = crate::ui::kit::press_first(
                Space::new().width(Fill).height(Fill),
                iced::mouse::Button::Left,
                Message::DocTab(DocTabMsg::Menu(false, None)),
            );
            Some(stack![close, menu].into())
        });
        layer.unwrap_or_else(|| Space::new().width(0).height(0).into())
    }

    /// The open layouts list of a drawing tab: under the tab bar (and its
    /// line), from the tab's left edge, kept inside the window. A press
    /// anywhere else closes it and still reaches what is under it, so a
    /// press on another tab switches to it at once.
    fn doc_tab_layouts_layer(&self) -> Element<'_, Message> {
        use crate::ui::style::kit_metrics as km;
        let layer = self.doc_tabs_ui.doc_tab_layouts.and_then(|idx| {
            let tab = self.tabs.get(idx)?;
            let bounds = crate::ui::wrap_bar::doc_tab_on_screen(idx)?;
            let items = doc_tab_layout_items(tab, idx, idx == self.active_tab);
            let width = crate::ui::kit::menu::width(&items);
            let x = bounds.x.min(self.win_size.0 - width).max(0.0);
            let y = bounds.y + km::TAB_H + km::TAB_LINE;
            let menu = container(crate::ui::kit::menu::view(items))
                .padding(iced::Padding::ZERO.top(y).left(x))
                .width(Fill)
                .height(Fill);
            let close = crate::ui::kit::press_first(
                Space::new().width(Fill).height(Fill),
                iced::mouse::Button::Left,
                Message::DocTab(DocTabMsg::LayoutsClose),
            );
            Some(stack![close, menu].into())
        });
        layer.unwrap_or_else(|| Space::new().width(0).height(0).into())
    }
}

/// Translucent border and hint banner shown while an external file is dragged over a window.
#[cfg(not(target_arch = "wasm32"))]
fn file_drop_overlay<'a>() -> Element<'a, Message> {
    let badge = container(text(t!("Drop file to open or insert")).size(16))
        .padding([12, 22])
        .style(|theme: &Theme| {
            let p = theme.palette();
            container::Style {
                background: Some(Background::Color(Color {
                    a: 0.94,
                    ..p.background.weak.color
                })),
                text_color: Some(p.background.weak.text),
                border: iced::Border {
                    color: p.primary.strong.color,
                    width: 2.0,
                    radius: 8.0.into(),
                },
                ..Default::default()
            }
        });
    container(badge)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .style(|theme: &Theme| {
            let accent = theme.palette().primary.strong.color;
            container::Style {
                background: Some(Background::Color(Color { a: 0.14, ..accent })),
                border: iced::Border {
                    color: accent,
                    width: 3.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

/// Where the drawing-tab bar's ☰ button reports its bounds, so its menu
/// opens under it.
const DOC_TAB_MENU_ID: &str = "DOC_TAB_MENU";

fn doc_tab_layout_items(
    tab: &DocumentTab,
    idx: usize,
    active: bool,
) -> Vec<crate::ui::kit::menu::Item> {
    use crate::ui::kit::menu::{Item, Mark};
    tab.scene
        .cached_layout_names()
        .iter()
        .map(|name| {
            let label = if name == "Model" {
                t!("Model").into_owned()
            } else {
                name.clone()
            };
            Item::new(label, Message::DocTab(DocTabMsg::Layout(idx, name.clone())))
                .mark(Mark::Check(active && *name == tab.scene.session.current_layout))
        })
        .collect()
}


/// A flat square button of the tab bar (+, ☰, a tab's ×): lit by
/// `chrome::hover` while hovered.
fn tab_bar_button_style(theme: &Theme, status: button::Status) -> button::Style {
    use crate::ui::style::chrome;
    button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| Background::Color(chrome::hover(theme))),
        text_color: chrome::text(theme),
        ..Default::default()
    }
}

const DOC_TABS_SCROLL_ID: &str = "DOC_TABS_SCROLL";

/// The widget id of the tab of the drawing `tab_id`.
pub(in crate::app) fn doc_tab_id(tab_id: u64) -> iced::advanced::widget::Id {
    format!("DOC_TAB_OF:{tab_id}").into()
}

/// Scrolls the drawing tabs until that of the drawing `tab_id` is in view
/// (#6154).
pub(in crate::app) fn show_doc_tab<T: 'static>(tab_id: u64) -> impl iced::advanced::widget::Operation<T> {
    crate::ui::show_in_strip::show_in_strip(DOC_TABS_SCROLL_ID.into(), doc_tab_id(tab_id))
}

/// The drawing-tab bar (variant C of the prototype): 24 px on `strip`,
/// tabs filling it — the inactive ones `tab_inactive`, the active one
/// `surface` joined to the 2 px `surface` line under the bar —
/// 1 px apart, a + after the last tab and a ☰ menu at the far right. A tab
/// shows its whole file name, a dot before it while unsaved, and always
/// the palette's close button. The Start
/// page is a home tab at the left and in the ☰ menu, which a right-click on the empty bar opens at
/// the pointer too; it also sets whether the bar runs above the palettes
/// or (by default) between them. Resting on a tab lists its drawing's
/// layouts. Tabs
/// keep their drag-to-reorder; the row wraps only when the tabs overflow.
pub(super) fn doc_tab_bar<'a>(
    tabs: &'a [DocumentTab],
    active_tab: usize,
    hovered_tab: Option<usize>,
    menu_open: bool,
    above_docks: bool,
    #[cfg(not(target_arch = "wasm32"))]
    detached_tabs: &'a std::collections::HashMap<u64, crate::app::tool_windows::WindowPlacement>,
    #[cfg(not(target_arch = "wasm32"))]
    drop_hover: Option<Option<usize>>,
) -> Element<'a, Message> {
    use crate::ui::kit::menu;
    use crate::ui::style::{chrome, kit_metrics as km, text as ui_text};
    let mut items: Vec<Element<'_, Message>> = Vec::new();
    let is_detached = |tab_id: u64| -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            detached_tabs.contains_key(&tab_id)
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = tab_id;
            false
        }
    };
    let drag_targets: std::sync::Arc<[usize]> = tabs
        .iter()
        .enumerate()
        .filter_map(|(idx, tab)| (!tab.is_start && !is_detached(tab.id)).then_some(idx))
        .collect::<Vec<_>>()
        .into();

    // Start: a home tab pinned at the left, one click away (#3171).
    if let Some(start) = tabs.iter().position(|tab| tab.is_start) {
        let is_active = start == active_tab;
        let home: fn(&Theme) -> Color = if is_active {
            chrome::strong
        } else {
            chrome::tab_text
        };
        let start_btn = button(
            container(crate::ui::icons::tinted(
                crate::ui::icons::HOME,
                km::TITLE_ICON,
                home,
            ))
            .center(Fill),
        )
        .on_press(Message::Tab(TabMsg::Switch(start)))
        .width(iced::Length::Fixed(km::TAB_BUTTON_W))
        .height(iced::Length::Fixed(km::TAB_H))
        .padding(0)
        .style(move |theme: &Theme, status| {
            let mut style = tab_bar_button_style(theme, status);
            if is_active {
                style.background = Some(Background::Color(chrome::surface(theme)));
            }
            style
        });
        items.push(start_btn.into());
    }

    for (idx, tab) in tabs.iter().enumerate() {
        if tab.is_start || is_detached(tab.id) {
            continue;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if drop_hover == Some(Some(idx)) {
            items.push(
                container(Space::new().width(3.0).height(km::TAB_H))
                    .style(|theme: &Theme| container::Style {
                        background: Some(Background::Color(
                            theme.palette().primary.strong.color,
                        )),
                        ..Default::default()
                    })
                    .into(),
            );
        }
        let is_active = idx == active_tab;
        let is_hovered = hovered_tab == Some(idx);
        let tab_text: fn(&Theme) -> Color = if is_active {
            chrome::strong
        } else {
            chrome::tab_text
        };
        // The whole file name, always: no shortening, so no tooltip either.
        let name = tab.tab_display_name();
        let mut title = row![].spacing(km::TAB_INNER_GAP).align_y(iced::Center);
        if tab.dirty {
            title = title.push(menu::dot(km::DIRTY_DOT, tab_text));
        }
        title = title.push(
            text(name)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .wrapping(iced::widget::text::Wrapping::None),
        );
        // The row fills the tab's height so the name sits centred in it.
        let title_btn = button(title.height(Fill))
            .on_press(Message::Tab(TabMsg::Switch(idx)))
            .height(Fill)
            .padding(iced::Padding::ZERO.left(km::TAB_PAD_X))
            .style(move |theme: &Theme, _status| button::Style {
                text_color: tab_text(theme),
                ..Default::default()
            });
        let title_btn: Element<'_, Message> =
            crate::ui::wrap_bar::ReorderTab::document(idx, drag_targets.clone(), title_btn).into();
        let close: fn(&Theme) -> Color = if is_active {
            chrome::text
        } else {
            chrome::muted
        };
        // The same close button as a palette's title bar.
        let close_btn = crate::ui::dock::title_button(
            crate::ui::icons::tinted(crate::ui::icons::CLOSE, km::TITLE_ICON, close),
            Message::Tab(TabMsg::Close(tab.id)),
        );
        let tab_container = container(
            row![
                title_btn,
                Space::new().width(km::TAB_INNER_GAP),
                close_btn,
                Space::new().width(km::TOOL_GAP)
            ]
            .height(Fill)
            .align_y(iced::Center),
        )
        .height(iced::Length::Fixed(km::TAB_H))
        .style(move |theme: &Theme| container::Style {
            background: Some(Background::Color(if is_active {
                chrome::surface(theme)
            } else if is_hovered {
                chrome::open_panel(theme)
            } else {
                chrome::tab_inactive(theme)
            })),
            ..Default::default()
        });

        let has_current_path = tab.current_path.is_some();
        let has_other_drawings = tabs.iter().filter(|t| !t.is_start).count() > 1;
        let tab_id = tab.id;
        // Resting on the tab lists its layouts, in a layer of its own
        // under the bar (`doc_tab_layouts_layer`). The tab shows the whole
        // file name, so it carries no tooltip.
        let tab_element: Element<'_, Message> = crate::ui::wrap_bar::PosReport::owned(
            format!("DOC_TAB:{idx}"),
            ContextMenu::new(tab_container, move || {
                doc_tab_context_menu(idx, tab_id, has_current_path, has_other_drawings)
            }),
        )
        .into();
        let tab_element = mouse_area(tab_element)
            .on_enter(Message::DocTab(DocTabMsg::Hover(Some(idx))))
            .on_exit(Message::DocTab(DocTabMsg::Hover(None)))
            // A middle click closes the tab, as in a browser.
            .on_middle_press(Message::Tab(TabMsg::Close(tab.id)));
        items.push(container(tab_element).id(doc_tab_id(tab.id)).into());
    }

    #[cfg(not(target_arch = "wasm32"))]
    if drop_hover == Some(None) {
        items.push(
            container(Space::new().width(3.0).height(km::TAB_H))
                .style(|theme: &Theme| container::Style {
                    background: Some(Background::Color(
                        theme.palette().primary.strong.color,
                    )),
                    ..Default::default()
                })
                .into(),
        );
    }

    let new_btn = button(
        container(crate::ui::icons::tinted(
            crate::ui::icons::PLUS,
            km::STRIP_PLUS_ICON,
            chrome::tab_text,
        ))
        .center(Fill),
    )
    .on_press(Message::Tab(TabMsg::New))
    .width(iced::Length::Fixed(km::TAB_BUTTON_W))
    .height(iced::Length::Fixed(km::TAB_H))
    .padding(0)
    .style(tab_bar_button_style);
    items.push(new_btn.into());

    let menu_btn = button(
        container(crate::ui::icons::tinted(
            crate::ui::icons::MENU,
            km::TITLE_ICON,
            chrome::tab_text,
        ))
        .center(Fill),
    )
    .on_press(Message::DocTab(DocTabMsg::Menu(!menu_open, None)))
    .width(iced::Length::Fixed(km::TAB_BUTTON_W))
    .height(iced::Length::Fixed(km::TAB_H))
    .padding(0)
    .style(tab_bar_button_style);
    // Its menu is a layer of its own under the bar (`doc_tab_menu_layer`),
    // placed from where the button is drawn.
    let menu_btn = crate::ui::wrap_bar::PosReport::new(DOC_TAB_MENU_ID, menu_btn);

    let tabs_row = Row::with_children(items)
        .spacing(km::TAB_GAP)
        .align_y(iced::Center);
    let bar = if above_docks {
        // Across the window: the tabs wrap onto more lines when they
        // overflow (the docks start under the bar, whatever its height).
        // The empty part of the bar, after the tabs, opens the same menu at
        // the pointer; it fills what is left of the row.
        let empty = ContextMenu::new(
            container(Space::new())
                .width(Fill)
                .height(iced::Length::Fixed(km::TAB_H)),
            move || menu::view(doc_tab_menu_items(tabs, active_tab, above_docks)),
        );
        row![
            tabs_row.wrap().vertical_spacing(km::TAB_GAP),
            empty,
            menu_btn
        ]
        .align_y(iced::alignment::Vertical::Top)
    } else {
        // Between the docks: one line, its height part of the docks'
        // workspace (`dock_workspace_size`). Tabs past the end scroll
        // sideways and are all listed in the ☰ menu; switching to one
        // brings it into view (`show_doc_tab`). A right-click on the
        // bar outside a tab opens that menu at the pointer.
        // The bar's menu lies under the tabs: a right-click on a tab is taken
        // by the tab and opens only the tab's own menu.
        let empty = ContextMenu::new(
            container(Space::new())
                .width(Fill)
                .height(iced::Length::Fixed(km::TAB_H)),
            move || menu::view(doc_tab_menu_items(tabs, active_tab, above_docks)),
        );
        let tabs_row = crate::ui::wrap_bar::PosReport::scrolled(
            crate::ui::wrap_bar::DOC_TABS_SCROLLED_ID,
            tabs_row,
        );
        let strip = scrollable(tabs_row)
            .id(DOC_TABS_SCROLL_ID)
            .direction(iced::widget::scrollable::Direction::Horizontal(
                iced::widget::scrollable::Scrollbar::new()
                    .width(0.0)
                    .scroller_width(0.0),
            ))
            .width(Fill)
            .height(iced::Length::Fixed(km::TAB_H));
        row![stack![empty, strip], menu_btn].align_y(iced::alignment::Vertical::Top)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let dropping_here = drop_hover.is_some();
    #[cfg(target_arch = "wasm32")]
    let dropping_here = false;
    column![
        container(bar)
            .width(Fill)
            .style(move |theme: &Theme| container::Style {
                background: Some(Background::Color(if dropping_here {
                    chrome::open_panel(theme)
                } else {
                    chrome::strip(theme)
                })),
                ..Default::default()
            }),
        container(Space::new().width(Fill).height(km::TAB_LINE)).style(move |theme: &Theme| {
            container::Style {
                background: Some(Background::Color(if dropping_here {
                    theme.palette().primary.strong.color
                } else {
                    chrome::surface(theme)
                })),
                ..Default::default()
            }
        }),
    ]
    .into()
}

// ── Layout context-menu overlay ────────────────────────────────────────────

// ── Canvas-relative overlay positioning ────────────────────────────────────

/// Wraps `panel` in a column+row of `Space` widgets so it sits at
/// canvas-relative coordinates `(anchor.x, anchor.y)`. `panel` is wrapped
/// in `iced::widget::opaque` so mouse events on the panel itself do not
/// fall through to the viewport mouse area underneath; outside-click
/// dismissal is the caller's responsibility (handled via `ViewportLeftPress`
/// in `update.rs`, identical to how the multi-functional grip popup is
/// dismissed). Pushed into `viewport_stack` so the anchor is interpreted
/// in canvas-relative space, not window-relative.
// ── Start / Welcome page ──────────────────────────────────────────────────
//
// Renders in place of the model-space viewport when the active tab is the
// fixed Start tab (`DocumentTab::is_start`). English-only by design — this
// is the public welcome screen and stays consistent across locales.
//
fn start_muted_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(crate::ui::style::readable::muted_text(theme)),
    }
}

fn start_primary_style(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(crate::ui::style::chrome::accent(theme)),
    }
}

/// Transparent input layer for one Model pane: a `mouse_area` filling the pane
/// that emits pane-tagged viewport events (`idx` = the pane's tile index). The
/// handlers offset the pane-local point to canvas coords and focus the pane.
fn pane_mouse_area<'a>(idx: usize) -> Element<'a, Message> {
    mouse_area(container(
        iced::widget::canvas(PaneDragSurface(idx))
            .width(Fill)
            .height(Fill),
    ))
    .on_press(Message::Pane(PaneMsg::Press(idx)))
    .on_release(Message::Pane(PaneMsg::Release(idx)))
    .on_right_press(Message::Pane(PaneMsg::RightPress(idx)))
    .on_right_release(Message::Pane(PaneMsg::RightRelease(idx)))
    .on_middle_press(Message::Pane(PaneMsg::MiddlePress(idx)))
    .on_middle_release(Message::Pane(PaneMsg::MiddleRelease(idx)))
    .on_scroll(move |d| Message::Pane(PaneMsg::Scroll(idx, d)))
    .on_exit(Message::Viewport(ViewportMsg::Exit))
    .into()
}

const START_ACTION_RADIUS: f32 = crate::ui::style::start_metrics::ACTION_RADIUS;

fn start_action_shape(mut style: button::Style) -> button::Style {
    style.border.radius = START_ACTION_RADIUS.into();
    style
}

pub(super) fn start_page_view<'a>(
    patrons: &'a [(String, i64)],
    videos: &'a [crate::videos::VideoEntry],
    videos_loading: bool,
    video_thumbs: &'a std::collections::HashMap<String, iced::widget::image::Handle>,
    discussions: &'a [crate::discussions::DiscussionEntry],
    discussions_loading: bool,
    recents: &'a [std::path::PathBuf],
    pinned: usize,
    thumbs: &'a std::collections::HashMap<std::path::PathBuf, Option<iced::widget::image::Handle>>,
    recent_limit: usize,
    recent_limit_input: &'a str,
    recent_view: super::RecentView,
    action_width_out: std::sync::Arc<std::sync::atomic::AtomicU32>,
    active: super::StartSection,
    templates: Option<&'a [std::path::PathBuf]>,
    shown: StartPanels,
) -> Element<'a, Message> {
    responsive(move |size| {
        start_page_content(
            patrons,
            videos,
            videos_loading,
            video_thumbs,
            discussions,
            discussions_loading,
            recents,
            pinned,
            thumbs,
            recent_limit,
            recent_limit_input,
            recent_view,
            size.width,
            action_width_out.clone(),
            active,
            templates,
            shown,
        )
    })
    .into()
}

/// The Start page panels Options turns on or off, and where Recent Documents
/// sits.
#[derive(Clone, Copy)]
pub(super) struct StartPanels {
    pub recent: bool,
    /// Recent Documents in the middle, as wide as the page allows.
    pub recent_centre: bool,
    pub tutorials: bool,
    pub discussions: bool,
}

fn start_page_content<'a>(
    patrons: &'a [(String, i64)],
    videos: &'a [crate::videos::VideoEntry],
    videos_loading: bool,
    video_thumbs: &'a std::collections::HashMap<String, iced::widget::image::Handle>,
    discussions: &'a [crate::discussions::DiscussionEntry],
    discussions_loading: bool,
    recents: &'a [std::path::PathBuf],
    pinned: usize,
    thumbs: &'a std::collections::HashMap<std::path::PathBuf, Option<iced::widget::image::Handle>>,
    recent_limit: usize,
    recent_limit_input: &'a str,
    recent_view: super::RecentView,
    avail_w: f32,
    action_width_out: std::sync::Arc<std::sync::atomic::AtomicU32>,
    active: super::StartSection,
    templates: Option<&'a [std::path::PathBuf]>,
    shown: StartPanels,
) -> Element<'a, Message> {
    let show_recent = shown.recent;
    // With Recent Documents in the middle, the left column is as narrow as
    // the Supporters column (#4919), so the headline steps down to fit it.
    let headline = text("Open CAD Studio")
        .size(if show_recent && shown.recent_centre {
            crate::ui::style::start_metrics::HEADLINE * 0.75
        } else {
            crate::ui::style::start_metrics::HEADLINE
        })
        .style(start_primary_style);
    // In that narrow column the buttons stack, one full-width button per
    // row (#4919); elsewhere they flow in rows at their own width.
    let stacked = show_recent && shown.recent_centre;
    let fill = if stacked { Fill } else { iced::Length::Shrink };
    let label_text = move |label: String| {
        text(label)
            .size(crate::ui::style::start_metrics::ACTION_TEXT)
            .width(fill)
            .align_x(iced::alignment::Horizontal::Center)
    };

    // Plain outlined button (Open / New / Help / Contribute).
    let outline_btn = |label: String, msg: Message| {
        button(label_text(label))
            .on_press(msg)
            .width(fill)
            .padding(crate::ui::style::start_metrics::ACTION_PAD)
            .style(move |theme: &Theme, status| {
                let pair = match status {
                    button::Status::Hovered => iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::hover(theme),
                        crate::ui::style::chrome::strong(theme),
                    ),
                    _ => iced::theme::palette::Pair::new(
                        crate::ui::style::chrome::panel(theme),
                        crate::ui::style::chrome::text(theme),
                    ),
                };
                start_action_shape(button::Style {
                    background: Some(Background::Color(pair.color)),
                    text_color: pair.text,
                    border: Border {
                        color: crate::ui::style::chrome::border(theme),
                        width: crate::ui::style::kit_metrics::line(),
                        ..Default::default()
                    },
                    ..Default::default()
                })
            })
    };

    // Donate — the prominent call-to-action, using the theme's danger role.
    let donate_btn = {
        button(
            container(
                row![
                    crate::ui::icons::themed_danger_text(crate::ui::icons::HEART, 14.0),
                    text(crate::tr!("start", "donate"))
                        .size(crate::ui::style::start_metrics::ACTION_TEXT),
                ]
                .spacing(5)
                .align_y(iced::Center),
            )
            .center_x(fill),
        )
        .width(fill)
        .on_press(Message::Ribbon(RibbonMsg::ToolClick {
            tool_id: "DONATE".to_string(),
            event: crate::modules::ModuleEvent::Command("DONATE".to_string()),
        }))
        .padding(crate::ui::style::start_metrics::ACTION_PAD)
        .style(|theme: &Theme, status| start_action_shape(button::danger(theme, status)))
    };

    // A row of buttons: stacked in the narrow column, else flowing.
    let flow = |items: Vec<Element<'a, Message>>, row_h: f32| -> Element<'a, Message> {
        if stacked {
            column(items)
                .spacing(crate::ui::style::start_metrics::GAP)
                .padding([0.0, 16.0])
                .width(Fill)
                .into()
        } else {
            WrapFlow::new(items)
                .spacing_x(crate::ui::style::start_metrics::ACTION_GAP)
                .row_h(row_h)
                .report_natural_width(action_width_out.clone())
                .into()
        }
    };
    let primary_row = flow(vec![
        outline_btn(crate::tr!("start", "new-drawing"), Message::Tab(TabMsg::New)).into(),
        // The templates beside the default one, then Browse (NEW asks for a
        // .dwt, .dwg or .dxf); straight to NEW when there is no such folder.
        {
            let head = outline_btn(
                crate::tr!("start", "new-from-template"),
                Message::StartPage(StartPageMsg::StartTemplates(templates.is_none())),
            );
            match templates {
                Some(templates) => {
                    let mut list = column![].spacing(1);
                    for path in templates {
                        // A plain drawing keeps its extension: it can have
                        // the name of a template beside it.
                        let template = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("dwt"));
                        let name = if template { path.file_stem() } else { path.file_name() }
                            .map(|name| name.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        list = list.push(
                            button(text(name).size(crate::ui::style::text::UI_TITLE))
                                .on_press(Message::DocumentFile(DocumentFileMsg::NewFromTemplate(Some(path.clone()))))
                                .style(crate::ui::kit::dropdown_row_style)
                                .padding(crate::ui::style::start_metrics::ROW_PAD)
                                .width(Fill),
                        );
                    }
                    list = list.push(
                        button(text(crate::t!("Browse...")).size(crate::ui::style::text::UI_TITLE))
                            .on_press(Message::Ribbon(RibbonMsg::ToolClick {
                                tool_id: "NEW".to_string(),
                                event: crate::modules::ModuleEvent::Command("NEW".to_string()),
                            }))
                            .style(crate::ui::kit::dropdown_row_style)
                            .padding(crate::ui::style::start_metrics::ROW_PAD)
                            .width(Fill),
                    );
                    let height = ((templates.len() + 1) as f32
                        * crate::ui::style::start_metrics::TEMPLATE_ROW_H)
                        .min(360.0);
                    let popup = container(scrollable(list).height(height))
                        .style(crate::ui::kit::menu::frame_style)
                        .padding(2);
                    crate::ui::drop_down_fit::drop_down_fit(
                        iced_aw::DropDown::new(head, popup, true)
                            .width(iced::Length::Fixed(
                                crate::ui::style::start_metrics::TEMPLATE_LIST_W,
                            ))
                            .alignment(iced_aw::drop_down::Alignment::Bottom)
                            .offset(2.0)
                            .on_dismiss(Message::StartPage(StartPageMsg::StartTemplates(false))),
                    )
                }
                None => head.into(),
            }
        },
        outline_btn(crate::tr!("start", "open-file"), Message::FileOpen(FileOpenMsg::OpenFile)).into(),
        donate_btn.into(),
    ], 48.0);

    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut secondary_items: Vec<Element<'a, Message>> = vec![
        outline_btn(
            crate::tr!("start", "send-feedback"),
            Message::Ribbon(RibbonMsg::ToolClick {
                tool_id: "REPORT".to_string(),
                event: crate::modules::ModuleEvent::Command("REPORT".to_string()),
            }),
        )
        .into(),
        outline_btn(crate::tr!("action", "options"), Message::Options(OptionsMsg::Open)).into(),
    ];
    secondary_items
        .push(outline_btn(crate::tr!("action", "plugins"), Message::Plugin(PluginMsg::ManagerOpen)).into());
    // The web build is already in the browser, so only the desktop offers a
    // link to the web version.
    #[cfg(not(target_arch = "wasm32"))]
    {
        // Filled with the active theme's primary colour.
        secondary_items.push(
            button(label_text(crate::t!("OCS Web").to_string()))
                .width(fill)
                .on_press(Message::Ribbon(RibbonMsg::ToolClick {
                    tool_id: "WEBVERSION".to_string(),
                    event: crate::modules::ModuleEvent::Command("WEBVERSION".to_string()),
                }))
                .padding(crate::ui::style::start_metrics::ACTION_PAD)
                .style(|theme: &Theme, status| start_action_shape(button::primary(theme, status)))
                .into(),
        );
    }
    #[cfg(target_arch = "wasm32")]
    secondary_items.push(
        button(label_text(crate::t!("OCS Desktop").to_string()))
            .width(fill)
            .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(
                "https://github.com/HakanSeven12/OpenCADStudio/releases/latest".to_string(),
            )))
            .padding(crate::ui::style::start_metrics::ACTION_PAD)
            .style(|theme: &Theme, status| start_action_shape(button::primary(theme, status)))
            .into(),
    );
    let secondary_row = flow(secondary_items, 44.0);

    let reddit_btn = button(
        container(
            row![
                iced::widget::svg(iced::widget::svg::Handle::from_memory(include_bytes!(
                    "../../../assets/icons/reddit.svg"
                )))
                .width(crate::ui::style::start_metrics::ACTION_ICON)
                .height(crate::ui::style::start_metrics::ACTION_ICON),
                text("r/OpenCADStudio").size(crate::ui::style::start_metrics::ACTION_TEXT),
            ]
            .spacing(7)
            .align_y(iced::Center),
        )
        .center_x(fill),
    )
    .width(fill)
    .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(
        "https://www.reddit.com/r/OpenCADStudio/".to_string(),
    )))
    .padding(crate::ui::style::start_metrics::ACTION_PAD)
    .style(|theme: &Theme, status| {
        let pair = match status {
            button::Status::Hovered => iced::theme::palette::Pair::new(
                crate::ui::style::chrome::hover(theme),
                crate::ui::style::chrome::strong(theme),
            ),
            _ => iced::theme::palette::Pair::new(
                crate::ui::style::chrome::panel(theme),
                crate::ui::style::chrome::text(theme),
            ),
        };
        start_action_shape(button::Style {
            background: Some(Background::Color(pair.color)),
            text_color: pair.text,
            border: Border {
                color: Color::from_rgb8(255, 69, 0),
                width: crate::ui::style::kit_metrics::line(),
                ..Default::default()
            },
            ..Default::default()
        })
    });

    let sponsors = column![
        text(crate::tr!("start", "sponsors")).size(crate::ui::style::start_metrics::SECTION_TITLE),
        mouse_area(
            container(
                iced::widget::svg(iced::widget::svg::Handle::from_memory(include_bytes!(
                    "../../../assets/sponsors/openaec-logo-dark-on-light.svg"
                )))
                .width(Fill)
                .height(iced::Length::Fixed(
                    crate::ui::style::start_metrics::SPONSOR_H
                ))
                .content_fit(iced::ContentFit::Contain),
            )
            .width(Fill.max(300.0)),
        )
        .interaction(iced::mouse::Interaction::Pointer)
        .on_press(Message::FileOpen(FileOpenMsg::OpenUrl("https://open-aec.com/".to_string()))),
    ]
    .spacing(crate::ui::style::start_metrics::GAP_L)
    .align_x(iced::alignment::Horizontal::Center)
    .padding([0.0, if stacked { 16.0 } else { 0.0 }])
    .width(Fill);

    let content = column![
        Space::new().height(iced::Length::Fixed(28.0)),
        container(headline).center_x(Fill),
        Space::new().height(iced::Length::Fixed(22.0)),
        container(primary_row).center_x(Fill),
        Space::new().height(iced::Length::Fixed(crate::ui::style::start_metrics::GAP_L)),
        container(secondary_row).center_x(Fill),
        Space::new().height(iced::Length::Fixed(crate::ui::style::start_metrics::GAP_L)),
        container(reddit_btn)
            .center_x(Fill)
            .padding([0.0, if stacked { 16.0 } else { 0.0 }]),
        Space::new().height(iced::Length::Fixed(20.0)),
        sponsors,
        Space::new().height(iced::Length::Fixed(52.0)),
    ]
    .spacing(0)
    .width(Fill);

    // Collapse side panels one at a time as width shrinks: Tutorials first,
    // then Discussions, Supporters, and Recent Documents last. Without room
    // for Recent Documents the page turns into tabs (`compact`).
    let panel_w = 280.0f32;
    const VIDEO_PANEL_PADDING: f32 = 16.0;
    const VIDEO_SCROLL_GUTTER: f32 = 14.0;
    let measured_action_w =
        f32::from_bits(action_width_out.load(std::sync::atomic::Ordering::Relaxed));
    let avail = (avail_w - 16.0).max(0.0); // minus the page's l/r padding
    // Recent Documents in the middle wants room for more than one column.
    let centre = show_recent && shown.recent_centre;
    // Beside it, New/Open is a column as wide as the Supporters one, its
    // buttons wrapping (#4919).
    let welcome_wide_min = if centre {
        panel_w
    } else {
        measured_action_w.max(360.0)
    };
    let recent_min_w = if centre { panel_w * 2.0 } else { panel_w };
    let panel_widths = [recent_min_w, panel_w, panel_w, panel_w];
    // A panel hidden in Options takes no room.
    let mut panel_visible = [show_recent, shown.tutorials, shown.discussions, true];
    let required_width = |visible: &[bool; 4]| {
        let visible_panels = visible.iter().filter(|&&shown| shown).count();
        welcome_wide_min
            + panel_widths
                .iter()
                .zip(visible)
                .filter_map(|(width, shown)| shown.then_some(*width))
                .sum::<f32>()
            + visible_panels as f32 * 16.0
    };
    // Re-measure after every collapse. There are no independent breakpoints:
    // the available width and the panels' preferred widths decide the state.
    for panel in [1usize, 2, 3, 0] {
        if required_width(&panel_visible) <= avail {
            break;
        }
        panel_visible[panel] = false;
    }
    let compact = show_recent && !panel_visible[0];
    // Side panels keep their width beside the page; on a tab they fill it.
    let side_w = if compact {
        iced::Length::Fill
    } else {
        iced::Length::Fixed(panel_w)
    };

    let recent = show_recent.then(|| {
        recent_files_panel(
            recents,
            pinned,
            thumbs,
            recent_limit,
            recent_limit_input,
            recent_view,
            if compact || centre {
                iced::Length::Fill
            } else {
                iced::Length::Fixed(panel_w)
            },
        )
    });
    // With Recent Documents in the middle, New/Open is a narrow column.
    // Scrolls when a small screen or a large UI scale leaves it too short
    // (#5312).
    let welcome = container(scrollable(content).height(Fill))
        .width(if centre && !compact {
            iced::Length::Fixed(welcome_wide_min)
        } else {
            Fill
        })
        .height(Fill);

    // Tutorial-videos rail: the official playlist, fetched at boot (cached on
    // disk) — thumbnail card + title per video, click opens the browser.
    let videos_panel: Element<'a, Message> = {
        // Derive the 16:9 cover box from the actual shared list width so the
        // whole thumbnail remains visible when that width changes.
        let thumb_h = (panel_w - VIDEO_PANEL_PADDING * 2.0 - VIDEO_SCROLL_GUTTER) * 9.0 / 16.0;
        let mut list = column![text(crate::tr!("start", "tutorials"))
            .size(crate::ui::style::start_metrics::SECTION_TITLE)]
        .spacing(crate::ui::style::start_metrics::GAP_L)
        .width(Fill)
        // Keep the scrollbar off the thumbnails.
        .padding(iced::Padding {
            right: VIDEO_SCROLL_GUTTER,
            ..iced::Padding::ZERO
        });
        for v in videos {
            let mut card = column![]
                .spacing(crate::ui::style::start_metrics::GAP)
                .width(Fill);
            if let Some(handle) = video_thumbs.get(&v.id) {
                card = card.push(
                    container(
                        iced::widget::image(handle.clone())
                            .width(Fill)
                            .height(iced::Length::Fixed(thumb_h))
                            .content_fit(iced::ContentFit::Contain),
                    )
                    .width(Fill)
                    .height(iced::Length::Fixed(thumb_h))
                    .style(|theme: &Theme| container::Style {
                        border: Border {
                            color: crate::ui::style::chrome::border(theme),
                            width: crate::ui::style::kit_metrics::line(),
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    })
                    .clip(true),
                );
            }
            card = card.push(
                text(v.title.clone())
                    .size(crate::ui::style::text::UI_LARGE)
                    .style(start_muted_style),
            );
            list = list.push(
                mouse_area(card)
                    .interaction(iced::mouse::Interaction::Pointer)
                    .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(crate::videos::watch_url(&v.id)))),
            );
        }
        if videos.is_empty() {
            let note = if videos_loading {
                crate::tr!("start", "loading-videos")
            } else {
                crate::tr!("start", "videos-online")
            };
            list = list.push(
                text(note)
                    .size(crate::ui::style::text::UI_LARGE)
                    .style(start_muted_style),
            );
        }
        let playlist_btn = mouse_area(
            container(
                text(crate::tr!("start", "open-playlist")).size(crate::ui::style::text::UI_LARGE),
            )
            .padding(crate::ui::style::start_metrics::TAB_PAD)
            .width(Fill)
            .center_x(Fill)
            .style(|theme: &Theme| {
                let pair = theme.palette().danger.base;
                container::Style {
                    background: Some(Background::Color(pair.color)),
                    border: Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: 6.0.into(),
                    },
                    text_color: Some(pair.text),
                    ..Default::default()
                }
            }),
        )
        .interaction(iced::mouse::Interaction::Pointer)
        .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(crate::videos::PLAYLIST_URL.to_string())));
        container(column![
            iced::widget::scrollable(list).height(Fill),
            Space::new().height(iced::Length::Fixed(
                crate::ui::style::start_metrics::SECTION_GAP
            )),
            playlist_btn,
        ])
        .width(side_w)
        .height(Fill)
        .padding(VIDEO_PANEL_PADDING)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(crate::ui::style::chrome::panel(theme))),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 8.0.into(),
            },
            ..Default::default()
        })
        .into()
    };

    // GitHub Discussions rail. Native builds refresh from GitHub's public feed;
    // web builds read the CI-generated snapshot. Both sources mark pinned
    // discussions and sort them before the rest of the list.
    let discussions_panel: Element<'a, Message> = {
        let mut list = column![text(crate::tr!("start", "discussions"))
            .size(crate::ui::style::start_metrics::SECTION_TITLE)]
        .spacing(crate::ui::style::start_metrics::GAP_M)
        .width(Fill);
        for discussion in discussions {
            let mut meta = iced::widget::row![text(format!("#{}", discussion.number))
                .size(crate::ui::style::text::UI_SMALL)
                .style(start_muted_style),]
            .spacing(crate::ui::style::start_metrics::GAP)
            .align_y(iced::Center);
            if discussion.pinned {
                meta = meta.push(
                    text(crate::tr!("start", "pinned"))
                        .size(crate::ui::style::text::UI_SMALL)
                        .style(start_primary_style),
                );
            }
            if !discussion.author.is_empty() {
                meta = meta.push(
                    text(format!("@{}", discussion.author))
                        .size(crate::ui::style::text::UI_SMALL)
                        .style(start_muted_style),
                );
            }
            let card = container(
                column![
                    text(discussion.title.clone()).size(crate::ui::style::text::UI_LARGE),
                    meta,
                ]
                .spacing(crate::ui::style::start_metrics::GAP_S),
            )
            .padding([8, 10])
            .width(Fill)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(
                    crate::ui::style::chrome::page(theme).scale_alpha(0.42),
                )),
                border: Border {
                    color: crate::ui::style::chrome::border(theme),
                    width: crate::ui::style::kit_metrics::line(),
                    radius: 6.0.into(),
                },
                ..Default::default()
            });
            list = list.push(
                mouse_area(card)
                    .interaction(iced::mouse::Interaction::Pointer)
                    .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(discussion.url.clone()))),
            );
        }
        if discussions.is_empty() {
            let note = if discussions_loading {
                crate::tr!("start", "loading-discussions")
            } else {
                crate::tr!("start", "discussions-online")
            };
            list = list.push(
                text(note)
                    .size(crate::ui::style::text::UI_LARGE)
                    .style(start_muted_style),
            );
        }
        let open_btn = mouse_area(
            container(
                text(crate::tr!("start", "open-discussions"))
                    .size(crate::ui::style::text::UI_LARGE),
            )
            .padding(crate::ui::style::start_metrics::TAB_PAD)
            .width(Fill)
            .center_x(Fill)
            .style(|theme: &Theme| {
                let pair = iced::theme::palette::Pair::new(
                    crate::ui::style::chrome::accent(theme),
                    crate::ui::style::chrome::on_accent(theme),
                );
                container::Style {
                    background: Some(Background::Color(pair.color)),
                    border: Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: 6.0.into(),
                    },
                    text_color: Some(pair.text),
                    ..Default::default()
                }
            }),
        )
        .interaction(iced::mouse::Interaction::Pointer)
        .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(
            crate::discussions::DISCUSSIONS_URL.to_string(),
        )));
        container(column![
            iced::widget::scrollable(list).height(Fill),
            Space::new().height(iced::Length::Fixed(
                crate::ui::style::start_metrics::SECTION_GAP
            )),
            open_btn,
        ])
        .width(side_w)
        .height(Fill)
        .padding(crate::ui::style::start_metrics::CARD_PAD)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(crate::ui::style::chrome::panel(theme))),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 8.0.into(),
            },
            ..Default::default()
        })
        .into()
    };

    // Right rail: Patreon supporters, fetched at boot. When the list is empty
    // (no token configured / offline) only the "Support on Patreon" button
    // shows, so the rail always invites support.
    let supporters: Element<'a, Message> = {
        let mut list = column![
            text(crate::tr!("start", "supporters"))
                .size(crate::ui::style::start_metrics::SECTION_TITLE),
            Space::new().height(iced::Length::Fixed(
                crate::ui::style::start_metrics::SECTION_GAP
            )),
        ]
        .spacing(crate::ui::style::start_metrics::GAP)
        .padding(iced::Padding {
            right: 12.0,
            ..iced::Padding::ZERO
        })
        .width(Fill);
        for (name, cents) in patrons {
            // Patreon payments are normalized to USD cents while the list is
            // generated; hand-maintained entries use USD cents as well.
            let amount = format!("${:.2}", *cents as f64 / 100.0);
            list = list.push(
                iced::widget::row![
                    text(name)
                        .size(crate::ui::style::text::UI_LARGE)
                        .style(start_muted_style)
                        .width(Fill),
                    text(amount)
                        .size(crate::ui::style::text::UI_LARGE)
                        .style(start_muted_style),
                ]
                .spacing(crate::ui::style::start_metrics::GAP),
            );
        }
        let support_btn = mouse_area(
            container(
                iced::widget::row![
                    crate::ui::icons::themed_danger_text(crate::ui::icons::HEART, 13.0),
                    text(crate::tr!("start", "support-on-patreon"))
                        .size(crate::ui::style::text::UI_LARGE),
                ]
                .spacing(crate::ui::style::start_metrics::GAP)
                .align_y(iced::Center),
            )
            .padding(crate::ui::style::start_metrics::TAB_PAD)
            .width(Fill)
            .center_x(Fill)
            .style(|theme: &Theme| {
                let pair = theme.palette().danger.base;
                container::Style {
                    background: Some(Background::Color(pair.color)),
                    border: Border {
                        color: Color::TRANSPARENT,
                        width: 0.0,
                        radius: 6.0.into(),
                    },
                    text_color: Some(pair.text),
                    ..Default::default()
                }
            }),
        )
        .interaction(iced::mouse::Interaction::Pointer)
        .on_press(Message::FileOpen(FileOpenMsg::OpenUrl(
            "https://patreon.com/HakanSeven12".to_string(),
        )));
        container(column![
            iced::widget::scrollable(list).height(Fill),
            Space::new().height(iced::Length::Fixed(
                crate::ui::style::start_metrics::SECTION_GAP
            )),
            support_btn,
        ])
        .width(side_w)
        .height(Fill)
        .padding(crate::ui::style::start_metrics::PANEL_PAD)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(crate::ui::style::chrome::panel(theme))),
            border: Border {
                color: crate::ui::style::chrome::border(theme),
                width: crate::ui::style::kit_metrics::line(),
                radius: 8.0.into(),
            },
            ..Default::default()
        })
        .into()
    };

    let body: Element<'a, Message> = if !compact {
        // The panels side by side: Recent Documents first, or after New/Open
        // when it sits in the middle.
        let welcome: Element<'a, Message> = welcome.into();
        let (first, second) = if centre {
            (Some(welcome), recent)
        } else {
            (recent, Some(welcome))
        };
        let row = first
            .into_iter()
            .chain(panel_visible[1].then_some(videos_panel))
            .chain(second)
            .chain(panel_visible[2].then_some(discussions_panel))
            .chain(panel_visible[3].then_some(supporters));
        iced::widget::Row::with_children(row)
            .spacing(crate::ui::style::start_metrics::GAP_XL)
            .height(Fill)
            .into()
    } else {
        let tab_btn = |label: String, section: super::StartSection| {
            let is_active = active == section;
            button(text(label).size(crate::ui::style::start_metrics::ACTION_TEXT))
                .on_press(Message::StartPage(StartPageMsg::StartSectionSelect(section)))
                .padding([8, 18])
                .style(move |theme: &Theme, status| {
                    let pair = match (is_active, status) {
                        (true, _) => Some(iced::theme::palette::Pair::new(
                            crate::ui::style::chrome::lit(theme),
                            crate::ui::style::chrome::strong(theme),
                        )),
                        (false, button::Status::Hovered) => {
                            Some(iced::theme::palette::Pair::new(
                                crate::ui::style::chrome::hover(theme),
                                crate::ui::style::chrome::strong(theme),
                            ))
                        }
                        _ => None,
                    };
                    button::Style {
                        background: pair.map(|p| Background::Color(p.color)),
                        text_color: pair
                            .map(|p| p.text)
                            .unwrap_or(crate::ui::style::readable::muted_text(theme)),
                        border: Border {
                            color: if is_active {
                                crate::ui::style::chrome::accent(theme)
                            } else {
                                Color::TRANSPARENT
                            },
                            width: if is_active { 1.0 } else { 0.0 },
                            radius: 6.0.into(),
                        },
                        ..Default::default()
                    }
                })
        };
        let recent_tab = recent.is_some().then(|| {
            tab_btn(
                crate::tr!("start", "recent-files"),
                super::StartSection::Recent,
            )
            .into()
        });
        // Panels hidden in Options have no tab.
        let videos_tab = shown.tutorials.then(|| {
            tab_btn(crate::tr!("start", "videos"), super::StartSection::Videos).into()
        });
        let discussions_tab = shown.discussions.then(|| {
            tab_btn(
                crate::tr!("start", "discussions"),
                super::StartSection::Discussions,
            )
            .into()
        });
        let tab_bar = Row::with_children(
            recent_tab
                .into_iter()
                .chain(videos_tab)
                .chain([
                    tab_btn(crate::tr!("start", "welcome"), super::StartSection::Welcome).into(),
                ])
                .chain(discussions_tab)
                .chain([tab_btn(
                    crate::tr!("start", "supporters"),
                    super::StartSection::Supporters,
                )
                .into()]),
        )
        .spacing(crate::ui::style::start_metrics::GAP)
        .align_y(iced::Center)
        .wrap()
        .vertical_spacing(0.0);
        let section_body: Element<'a, Message> = match (active, recent) {
            (super::StartSection::Recent, Some(recent)) => container(recent)
                .width(Fill)
                .height(Fill)
                .center_x(Fill)
                .into(),
            (super::StartSection::Recent, None) => welcome.into(),
            (super::StartSection::Videos, _) if !shown.tutorials => welcome.into(),
            (super::StartSection::Discussions, _) if !shown.discussions => welcome.into(),
            (super::StartSection::Videos, _) => container(videos_panel)
                .width(Fill)
                .height(Fill)
                .center_x(Fill)
                .into(),
            (super::StartSection::Welcome, _) => welcome.into(),
            (super::StartSection::Discussions, _) => container(discussions_panel)
                .width(Fill)
                .height(Fill)
                .center_x(Fill)
                .into(),
            (super::StartSection::Supporters, _) => container(supporters)
                .width(Fill)
                .height(Fill)
                .center_x(Fill)
                .into(),
        };
        column![
            container(tab_bar).center_x(Fill),
            Space::new().height(iced::Length::Fixed(
                crate::ui::style::start_metrics::SECTION_GAP
            )),
            section_body,
        ]
        .width(Fill)
        .height(Fill)
        .into()
    };

    container(body)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(crate::ui::style::chrome::page(theme))),
            ..Default::default()
        })
        .padding(iced::Padding {
            top: 16.0,
            right: 8.0,
            bottom: 16.0,
            left: 8.0,
        })
        .width(Fill)
        .height(Fill)
        .into()
}

// ── Recent Documents panel (Start tab left rail) ──────────────────────────
//
// Slots into the same `row![properties_el, viewport_stack]` position the
// Properties panel normally occupies, but only when the active tab is the
// Start tab. The list is restored from disk at boot and re-saved on every
// open — entries persist across sessions.
/// Recent files as tiles: small thumbnails wrapping across the panel, or one
/// large preview per row. A tile opens its file; the list view keeps the
/// remove buttons.
/// The pin toggle of a recent document: a filled pin while it is pinned.
fn recent_pin_button<'a>(path: &std::path::Path, pinned: bool) -> Element<'a, Message> {
    let icon = if pinned {
        crate::ui::icons::PIN_ACTIVE
    } else {
        crate::ui::icons::PIN
    };
    let tip = if pinned {
        crate::tr!("start", "unpin")
    } else {
        crate::tr!("start", "pin")
    };
    iced::widget::tooltip(
        button(crate::ui::icons::themed_secondary(icon, 12.0))
            .on_press(Message::Recent(RecentMsg::TogglePin(path.to_path_buf())))
            .padding([4, 6])
            .style(|theme: &Theme, status| button::Style {
                background: matches!(status, button::Status::Hovered)
                    .then_some(Background::Color(crate::ui::style::chrome::hover(theme))),
                text_color: crate::ui::style::chrome::text(theme),
                border: Border {
                    radius: 3.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
        container(text(tip).size(crate::ui::style::text::UI))
            .padding(crate::ui::style::start_metrics::CHIP_PAD)
            .style(container::rounded_box),
        iced::widget::tooltip::Position::Bottom,
    )
    .into()
}

/// Right-click actions for a recent file (#5357): open it, pin or unpin
/// it, take it off the list, or take every file that is not pinned off it
/// (the files themselves stay on disk).
fn recent_context_menu(
    path: std::path::PathBuf,
    pinned: bool,
    any_unpinned: bool,
) -> Element<'static, Message> {
    use crate::ui::kit::menu::Item;
    let pin = if pinned {
        crate::tr!("start", "unpin")
    } else {
        crate::tr!("start", "pin")
    };
    crate::ui::kit::menu::view(vec![
        Item::new(t!("Open"), Message::FileOpen(FileOpenMsg::OpenRecent(path.clone()))),
        Item::new(pin, Message::Recent(RecentMsg::TogglePin(path.clone()))),
        Item::Separator,
        Item::new(t!("Remove from List"), Message::Recent(RecentMsg::Remove(path))),
        Item::new(
            crate::tr!("start", "clear-unpinned"),
            Message::Recent(RecentMsg::ClearUnpinned),
        )
        .enabled(any_unpinned),
    ])
}

/// The line between the pinned recent files and the others, when there are
/// both.
fn recent_pinned_rule<'a>() -> Element<'a, Message> {
    container(iced::widget::Space::new())
        .width(Fill)
        .height(crate::ui::style::kit_metrics::line())
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(crate::ui::style::chrome::border(theme))),
            ..Default::default()
        })
        .into()
}

/// Takes one file off the recent list.
fn recent_remove_button<'a>(path: &std::path::Path) -> Element<'a, Message> {
    button(crate::ui::icons::themed_secondary(crate::ui::icons::CLOSE, 11.0))
        .on_press(Message::Recent(RecentMsg::Remove(path.to_path_buf())))
        .padding([4, 8])
        .style(|theme: &Theme, status| {
            let palette = theme.palette();
            button::Style {
                background: matches!(status, button::Status::Hovered)
                    .then_some(Background::Color(palette.danger.weak.color)),
                text_color: crate::ui::style::readable::muted_text(theme),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 3.0.into(),
                },
                ..Default::default()
            }
        })
        .into()
}

/// The width of a tile in the Icons view: its name, cut in the middle, with
/// the pin and remove buttons at its right.
const ICON_TILE_W: f32 = 176.0;
/// A large-preview tile: as wide as a side panel's content, so the side
/// panel shows one per row and the middle a grid (#4919).
const PREVIEW_TILE_W: f32 = 228.0;

fn recent_tiles<'a>(
    recents: &'a [std::path::PathBuf],
    pinned: usize,
    thumbs: &'a std::collections::HashMap<std::path::PathBuf, Option<iced::widget::image::Handle>>,
    large: bool,
) -> iced::widget::Column<'a, Message> {
    let (thumb_w, thumb_h, tile_w) = if large {
        (
            Fill,
            iced::Length::Fixed(crate::ui::style::start_metrics::TILE_PREVIEW_H),
            iced::Length::Fixed(PREVIEW_TILE_W),
        )
    } else {
        (
            iced::Length::Fixed(crate::ui::style::start_metrics::SMALL_TILE_W),
            iced::Length::Fixed(crate::ui::style::start_metrics::SMALL_TILE_H),
            iced::Length::Fixed(ICON_TILE_W),
        )
    };
    let tile = |(i, path): (usize, &'a std::path::PathBuf)| -> Element<'a, Message> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let picture: Element<'a, Message> = match thumbs.get(path).and_then(|o| o.as_ref()) {
            // Rounded inside the frame's corners (#4886).
            Some(h) => iced::widget::image(h.clone())
                .content_fit(iced::ContentFit::Contain)
                .border_radius(3.0)
                .width(Fill)
                .height(Fill)
                .into(),
            // No preview yet: the document icon over a badge naming the
            // file type, in the theme's colours; the preview replaces it
            // once it loads.
            None => {
                let kind = path
                    .extension()
                    .map(|e| e.to_string_lossy().to_uppercase())
                    .unwrap_or_default();
                let icon = crate::ui::icons::themed_secondary(crate::ui::icons::DOC, if large { 44.0 } else { 24.0 });
                if kind.is_empty() {
                    icon
                } else {
                    let badge = container(text(kind).size(crate::ui::style::text::UI_SMALL))
                        .padding([1.0, 6.0])
                        .style(|theme: &Theme| container::Style {
                            background: Some(Background::Color(crate::ui::style::chrome::surface(theme))),
                            text_color: Some(crate::ui::style::chrome::text(theme)),
                            border: Border {
                                color: crate::ui::style::chrome::border(theme),
                                width: crate::ui::style::kit_metrics::line(),
                                radius: 3.0.into(),
                            },
                            ..Default::default()
                        });
                    column![icon, badge]
                        .spacing(crate::ui::style::start_metrics::GAP_XS)
                        .align_x(iced::Center)
                        .into()
                }
            }
        };
        // The padding keeps the picture inside the frame's border line, which
        // a full-size thumbnail otherwise covers (#4886).
        let picture = container(picture)
            .padding(crate::ui::style::kit_metrics::line() + 1.0)
            .width(thumb_w)
            .height(thumb_h)
            .center_x(thumb_w)
            .center_y(thumb_h)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(crate::ui::style::chrome::page(theme))),
                border: Border {
                    color: crate::ui::style::chrome::border(theme),
                    width: crate::ui::style::kit_metrics::line(),
                    radius: 4.0.into(),
                },
                ..Default::default()
            });
        let mut label = column![row![
            crate::ui::kit::one_line_middle(text(name))
                .size(crate::ui::style::text::UI_LARGE)
                .width(Fill),
            recent_pin_button(path, i < pinned),
            recent_remove_button(path),
        ]
        .spacing(crate::ui::style::start_metrics::GAP_XS)
        .align_y(iced::Center)];
        if large {
            let dir = path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            label = label.push(
                text(crate::ui::text_util::elide(&dir, 36))
                    .size(crate::ui::style::text::UI_SMALL)
                    .style(start_muted_style),
            );
        }
        let card = button(
            column![
                picture,
                label.spacing(crate::ui::style::start_metrics::GAP_XS)
            ]
            .spacing(crate::ui::style::start_metrics::GAP_S),
        )
        .on_press(Message::FileOpen(FileOpenMsg::OpenRecent(path.clone())))
        .padding(6)
        .width(tile_w)
        .style(|theme: &Theme, status| button::Style {
            background: matches!(status, button::Status::Hovered)
                .then_some(Background::Color(crate::ui::style::chrome::hover(theme))),
            text_color: crate::ui::style::chrome::text(theme),
            border: Border {
                radius: 4.0.into(),
                ..Default::default()
            },
            ..Default::default()
        });
        let menu_path = path.clone();
        ContextMenu::new(card, move || {
            recent_context_menu(menu_path.clone(), i < pinned, recents.len() > pinned)
        }).into()
    };
    let gap = if large {
        crate::ui::style::start_metrics::GAP
    } else {
        crate::ui::style::start_metrics::GAP_S
    };
    let mut tiles: Vec<_> = recents.iter().enumerate().map(tile).collect();
    let others = tiles.split_off(pinned.min(tiles.len()));
    let mut parts = column![].spacing(gap).width(Fill);
    let both = !tiles.is_empty() && !others.is_empty();
    if !tiles.is_empty() {
        parts = parts.push(iced::widget::Row::with_children(tiles).spacing(gap).wrap());
    }
    if both {
        parts = parts.push(recent_pinned_rule());
    }
    if !others.is_empty() {
        parts = parts.push(iced::widget::Row::with_children(others).spacing(gap).wrap());
    }
    parts
}

pub(super) fn recent_files_panel<'a>(
    recents: &'a [std::path::PathBuf],
    pinned: usize,
    thumbs: &'a std::collections::HashMap<std::path::PathBuf, Option<iced::widget::image::Handle>>,
    limit: usize,
    limit_input: &'a str,
    view: super::RecentView,
    width: iced::Length,
) -> Element<'a, Message> {
    use super::RecentView;
    // Title mirrors the Supporters rail: size 15 in the bright text colour,
    // followed by a 12px gap before the content. The view-mode toggles sit
    // on the title's right.
    let mode_button = |icon: &'static [u8], mode: RecentView, tip: String| {
        let active = view == mode;
        iced::widget::tooltip(
            button(crate::ui::icons::themed(icon, 13.0))
                .on_press(Message::StartPage(StartPageMsg::View(mode)))
                .padding([3, 5])
                .style(move |theme: &Theme, status| {
                    let background = if active {
                        Some(crate::ui::style::chrome::lit(theme))
                    } else {
                        matches!(status, button::Status::Hovered)
                            .then_some(crate::ui::style::chrome::hover(theme))
                    };
                    button::Style {
                        background: background.map(Background::Color),
                        text_color: crate::ui::style::chrome::text(theme),
                        border: Border {
                            radius: 3.0.into(),
                            ..Default::default()
                        },
                        ..Default::default()
                    }
                }),
            container(text(tip).size(crate::ui::style::text::UI))
                .padding(crate::ui::style::start_metrics::CHIP_PAD)
                .style(container::rounded_box),
            iced::widget::tooltip::Position::Bottom,
        )
    };
    let title = row![
        text(crate::tr!("start", "recent-documents"))
            .size(crate::ui::style::start_metrics::SECTION_TITLE)
            .width(Fill),
        mode_button(
            crate::ui::icons::MENU,
            RecentView::List,
            crate::tr!("start", "view-list"),
        ),
        mode_button(
            crate::ui::icons::GRID,
            RecentView::Icons,
            crate::tr!("start", "view-icons"),
        ),
        mode_button(
            crate::ui::icons::PREVIEW,
            RecentView::Preview,
            crate::tr!("start", "view-preview"),
        ),
        iced::widget::tooltip(
            button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 13.0))
                .on_press_maybe(
                    (recents.len() > pinned).then_some(Message::Recent(RecentMsg::ClearUnpinned)),
                )
                .padding([3, 5])
                .style(|theme: &Theme, status| button::Style {
                    background: matches!(status, button::Status::Hovered)
                        .then_some(Background::Color(crate::ui::style::chrome::hover(theme))),
                    text_color: crate::ui::style::chrome::text(theme),
                    border: Border {
                        radius: 3.0.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                }),
            container(text(crate::tr!("start", "clear-unpinned")).size(crate::ui::style::text::UI))
                .padding(crate::ui::style::start_metrics::CHIP_PAD)
                .style(container::rounded_box),
            iced::widget::tooltip::Position::Bottom,
        ),
    ]
    .spacing(crate::ui::style::start_metrics::GAP_XS)
    .align_y(iced::Center);

    let body: Element<'a, Message> = if recents.is_empty() {
        container(
            text(crate::tr!("start", "no-recent-files"))
                .size(crate::ui::style::text::UI_LARGE)
                .style(start_muted_style),
        )
        .height(Fill)
        .into()
    } else if view != RecentView::List {
        iced::widget::scrollable(
            recent_tiles(recents, pinned, thumbs, view == RecentView::Preview).padding(iced::Padding {
                right: 12.0,
                ..iced::Padding::ZERO
            }),
        )
        .width(Fill)
        .height(Fill)
        .into()
    } else {
        // Right padding reserves a gutter for the scrollbar so it doesn't sit on
        // top of the row's ✕ remove button.
        let mut col = column![].spacing(0).padding(iced::Padding {
            right: 12.0,
            ..iced::Padding::ZERO
        });
        for (i, path) in recents.iter().enumerate() {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            let dir = path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            // Browsers intentionally do not reveal the source folder selected
            // by the user. The reusable copy lives in origin-private browser
            // storage, which is the truthful web equivalent of native's parent
            // directory line.
            #[cfg(target_arch = "wasm32")]
            let dir = if dir.is_empty() {
                crate::tr!("start", "browser-storage")
            } else {
                dir
            };

            // Text only, from the left edge: the Preview view shows the
            // thumbnails. Name and folder stay on one line, cut in the middle
            // to the row's width, so they never run under the pin and remove
            // buttons.
            let path_for_open = path.clone();
            let open_btn = button(
                column![
                    crate::ui::kit::one_line_middle(text(name))
                        .size(crate::ui::style::text::UI_LARGE)
                        .width(Fill),
                    crate::ui::kit::one_line_middle(text(dir))
                        .size(crate::ui::style::text::UI_SMALL)
                        .style(start_muted_style)
                        .width(Fill),
                ]
                .spacing(crate::ui::style::start_metrics::GAP_XS),
            )
            .on_press(Message::FileOpen(FileOpenMsg::OpenRecent(path_for_open)))
            .padding([6, 12])
            .width(Fill)
            .style(move |theme: &Theme, status| button::Style {
                background: matches!(status, button::Status::Hovered)
                    .then_some(Background::Color(crate::ui::style::chrome::hover(theme))),
                text_color: crate::ui::style::chrome::text(theme),
                border: Border {
                    color: Color::TRANSPARENT,
                    width: 0.0,
                    radius: 0.0.into(),
                },
                ..Default::default()
            });

            let menu_path = path.clone();
            let is_pinned = i < pinned;
            if i == pinned && pinned > 0 {
                col = col.push(recent_pinned_rule());
            }
            col = col.push(ContextMenu::new(
                row![open_btn, recent_pin_button(path, is_pinned), recent_remove_button(path)]
                    .spacing(0)
                    .align_y(iced::Center),
                move || recent_context_menu(menu_path.clone(), is_pinned, recents.len() > pinned),
            ));
        }
        iced::widget::scrollable(col).height(Fill).into()
    };

    // Footer: how many recent files to keep — [-] [editable count] [+] with the
    // max shown. The count box takes keyboard input (applied on Enter); the
    // update handler clamps to [MIN, MAX] and persists (see `set_recent_limit`),
    // so an over-max entry snaps to the max.
    const STEP: usize = 5;
    let step_style = |theme: &Theme, status: button::Status| button::Style {
        background: matches!(status, button::Status::Hovered)
            .then_some(Background::Color(crate::ui::style::chrome::hover(theme))),
        text_color: crate::ui::style::chrome::text(theme),
        border: Border {
            color: crate::ui::style::chrome::border(theme),
            width: crate::ui::style::kit_metrics::line(),
            radius: 4.0.into(),
        },
        ..Default::default()
    };
    // +/- step from whatever is currently shown in the box (mid-edit included).
    let shown = limit_input.parse::<usize>().unwrap_or(limit);
    let count_box = iced::widget::text_input("", limit_input)
        .on_input(|v0| Message::Recent(RecentMsg::LimitInput(v0)))
        .on_submit(Message::StartPage(StartPageMsg::Limit(shown)))
        .size(crate::ui::style::text::UI_TITLE)
        .padding(crate::ui::style::start_metrics::CHIP_PAD)
        .width(iced::Length::Fixed(
            crate::ui::style::start_metrics::THUMB_W,
        ));
    let limit_row = row![
        text(crate::tr!("start", "keep-recent-files"))
            .size(crate::ui::style::text::UI)
            .style(start_muted_style)
            .width(Fill),
        button(crate::ui::icons::themed(crate::ui::icons::MINUS, 11.0))
            .on_press(Message::StartPage(StartPageMsg::Limit(shown.saturating_sub(STEP))))
            .padding(crate::ui::style::start_metrics::BADGE_PAD)
            .style(step_style),
        count_box,
        button(crate::ui::icons::themed(crate::ui::icons::PLUS, 11.0))
            .on_press(Message::StartPage(StartPageMsg::Limit(shown.saturating_add(STEP))))
            .padding(crate::ui::style::start_metrics::BADGE_PAD)
            .style(step_style),
        text(format!("/ {}", super::recent::RECENT_MAX))
            .size(crate::ui::style::text::UI)
            .style(start_muted_style),
    ]
    .spacing(crate::ui::style::start_metrics::GAP)
    .align_y(iced::Center);

    container(
        column![
            title,
            Space::new().height(iced::Length::Fixed(
                crate::ui::style::start_metrics::SECTION_GAP
            )),
            body,
            Space::new().height(iced::Length::Fixed(
                crate::ui::style::start_metrics::SECTION_GAP
            )),
            limit_row,
        ]
        .width(Fill),
    )
    .width(width)
    .height(Fill)
    .padding(crate::ui::style::start_metrics::PANEL_PAD)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(crate::ui::style::chrome::panel(theme))),
        border: Border {
            color: crate::ui::style::chrome::border(theme),
            width: crate::ui::style::kit_metrics::line(),
            radius: 8.0.into(),
        },
        ..Default::default()
    })
    .into()
}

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
mod tests {
    use super::*;

    /// One frame after a dialog closes the measured viewport can be a stale
    /// sliver; the corner-anchored UCS icon would then sit at the top-left.
    #[test]
    fn a_sliver_viewport_in_a_large_window_is_implausible_for_the_ucs_icon() {
        let win = (1600.0, 900.0);
        assert!(implausible_vp_size((1600.0, 40.0), win));
        assert!(implausible_vp_size((30.0, 860.0), win));
        assert!(!implausible_vp_size((1600.0, 860.0), win));
        // A genuinely small window keeps its icon.
        assert!(!implausible_vp_size((200.0, 80.0), (300.0, 300.0)));
    }

    #[test]
    fn the_recent_file_menu_clears_the_files_that_are_not_pinned() {
        let _one = crate::headless_ui_lock();
        for any_unpinned in [true, false] {
            let mut ui = iced_test::simulator(recent_context_menu("a.dwg".into(), true, any_unpinned));
            ui.click("Clear unpinned documents").expect("the row is shown");
            let cleared = ui
                .into_messages()
                .any(|m| matches!(m, Message::Recent(RecentMsg::ClearUnpinned)));
            assert_eq!(cleared, any_unpinned);
        }
    }

    /// A two-value list is a few characters wide, however large the canvas it
    /// is painted over, and a longer line is what widens it — not the viewport.
    #[test]
    fn the_value_list_width_follows_the_lines_it_shows() {
        let narrow = super::table_popup_width("Distance1", &["5.0000".into(), "25.0000".into()]);
        assert!(
            narrow < 120.0,
            "a short list is not sized to the canvas: {narrow}"
        );
        let wide =
            super::table_popup_width("Distance1", &["5.0000, 25.0000, 45.0000, 65.0000".into()]);
        assert!(
            wide > narrow * 2.0,
            "a longer line widens the list: {narrow} → {wide}"
        );
        let headered = super::table_popup_width(
            "Distance1, Distance2, Distance3, Distance4",
            &["5.0".into()],
        );
        assert!(
            headered > narrow,
            "the header is one of the lines it shows: {narrow} → {headered}"
        );
    }

    /// The panel that actually paints for an open value list — heading, rows
    /// and the chosen row's mark — takes the side of its grip that has room for
    /// it and stays between the top of the canvas and the command line. A list
    /// too tall for that band scrolls inside it instead of growing past both
    /// edges, so its painted rectangle is the safe band at most.
    #[test]
    fn the_open_value_list_paints_beside_its_grip_inside_the_canvas() {
        let short = crate::app::visibility::TablePopup {
            insert_handle: document::Handle::new(1),
            header: "Distance1".into(),
            rows: vec!["5.0000".into(), "25.0000".into()],
            current: Some(1),
            lookup: false,
        };
        let tall = crate::app::visibility::TablePopup {
            insert_handle: document::Handle::new(1),
            header: "Distance1, Distance2".into(),
            rows: (0..40)
                .map(|row| format!("{row}: 5.0000, 25.0000"))
                .collect(),
            current: Some(7),
            lookup: false,
        };
        for (popup, anchor, on_the_right) in [
            (&short, iced::Point::new(60.0, 300.0), true),
            (&short, iced::Point::new(760.0, 300.0), false),
            (&tall, iced::Point::new(60.0, 300.0), true),
            (&tall, iced::Point::new(760.0, 300.0), false),
        ] {
            let mut ui = iced_test::simulator::Simulator::with_size(
                Default::default(),
                iced::Size::new(800.0, 600.0),
                super::position_canvas_overlay_near_cursor(
                    anchor,
                    90.0,
                    super::value_list_panel(popup),
                ),
            );
            let bounds = ui
                .find(iced::widget::Id::new("value-list"))
                .expect("the open value list is painted")
                .visible_bounds()
                .expect("the open value list is visible");
            let width = super::table_popup_width(&popup.header, &popup.rows) + 4.0;
            assert_eq!(
                bounds.width, width,
                "the panel is as wide as its own lines, not the canvas: {bounds:?}"
            );
            let expected_x = if on_the_right {
                anchor.x + 12.0
            } else {
                anchor.x - 12.0 - width
            };
            assert_eq!(
                bounds.x, expected_x,
                "the list takes the side of the grip that has room for it: {bounds:?}"
            );
            assert!(
                bounds.y >= 4.0 && bounds.y + bounds.height <= 506.0,
                "the list stays between the top edge and the command line: {bounds:?}"
            );
        }
    }

    /// The visibility dropdown draws its entries in one left-aligned column,
    /// with a fixed leading slot for the tick of the state in use.
    #[test]
    fn visibility_popup_left_aligns_its_state_entries() {
        use iced_test::core::widget;
        use iced_test::runtime::user_interface::{Cache, UserInterface};
        use iced_test::Selector;

        let mut app = crate::app::OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.block_dialogs.visibility_popup = Some(crate::app::visibility::VisibilityPopup {
            insert_handle: document::Handle::new(1),
            anchor: iced::Point::new(400.0, 300.0),
            items: vec!["VisibilityState0".into(), "WindowHidden".into()],
            current: Some(1),
        });

        let mut renderer = iced_test::futures::futures::executor::block_on(
            <iced::Renderer as iced_test::core::renderer::Headless>::new(
                iced_test::core::renderer::Settings::default(),
                std::env::var("ICED_TEST_BACKEND").ok().as_deref(),
            ),
        )
        .expect("headless renderer");
        let mut ui = UserInterface::build(
            app.view_main(),
            iced::Size::new(1600.0, 900.0),
            Cache::default(),
            &mut renderer,
        );
        let mut left = Vec::new();
        for label in ["VisibilityState0", "WindowHidden"] {
            let mut find = Selector::find(label);
            ui.operate(&renderer, &mut widget::operation::black_box(&mut find));
            let widget::operation::Outcome::Some(Some(target)) = widget::Operation::finish(&find)
            else {
                panic!("{label} is not drawn");
            };
            left.push(target.visible_bounds().expect("the entry is visible").x);
        }
        assert!(
            (left[0] - left[1]).abs() < 0.5,
            "entries of different lengths start on one column, not centred: {left:?}"
        );
    }

    #[test]
    fn rapid_drawing_batched_pointer_events_keep_the_position_before_each_press() {
        use iced::mouse::{Button, Cursor, Event as Mouse};
        use iced::widget::canvas::Program;
        let bounds = iced::Rectangle {
            x: 100.0,
            y: 50.0,
            width: 800.0,
            height: 600.0,
        };
        // iced supplies this final position for EVERY event in the batch.
        let final_cursor = Cursor::Available(iced::Point::new(800.0, 500.0));
        let surface = ViewportPickSurface { follow_selection: false, paper: false };
        let mut viewport = ViewportPointerState::default();
        let mut pane = ViewportPointerState::default();
        for position in [
            iced::Point::new(150.0, 100.0),
            iced::Point::new(250.0, 200.0),
        ] {
            let event = iced::Event::Mouse(Mouse::CursorMoved { position });
            let expected = iced::Point::new(position.x - bounds.x, position.y - bounds.y);
            let (motion, _, _) = surface
                .update(&mut viewport, &event, bounds, final_cursor)
                .unwrap()
                .into_inner();
            assert!(matches!(motion, Some(Message::Viewport(ViewportMsg::Move(p))) if p == expected));
            let (motion, _, _) = PaneDragSurface(2)
                .update(&mut pane, &event, bounds, final_cursor)
                .unwrap()
                .into_inner();
            assert!(matches!(motion, Some(Message::Pane(PaneMsg::Move(2, p))) if p == expected));
            let press = iced::Event::Mouse(Mouse::ButtonPressed(Button::Left));
            let (pick, _, status) = surface
                .update(&mut viewport, &press, bounds, final_cursor)
                .unwrap()
                .into_inner();
            assert!(matches!(pick, Some(Message::Viewport(ViewportMsg::LeftPressAt(p))) if p == expected));
            assert_eq!(status, iced::event::Status::Captured);
            let sheet = ViewportPickSurface { paper: true, ..surface };
            let (pick, _, status) = sheet.update(&mut viewport, &press, bounds, final_cursor)
                .unwrap()
                .into_inner();
            assert!(matches!(pick, Some(Message::Viewport(ViewportMsg::LayoutPressAt {
                position: local, window_position, ..
            })) if local == expected && window_position == position));
            assert_eq!(status, iced::event::Status::Captured);
            let (pick, _, status) = PaneDragSurface(2)
                .update(&mut pane, &press, bounds, final_cursor)
                .unwrap()
                .into_inner();
            assert!(matches!(pick, Some(Message::Pane(PaneMsg::PressAt(2, p))) if p == expected));
            assert_eq!(status, iced::event::Status::Captured);
        }
        // Menus above the viewport must still suppress underlying picks.
        let press = iced::Event::Mouse(Mouse::ButtonPressed(Button::Left));
        for hidden in [
            Cursor::Unavailable,
            Cursor::Levitating(iced::Point::new(250.0, 200.0)),
        ] {
            assert!(surface
                .update(&mut viewport, &press, bounds, hidden)
                .is_none());
            assert!(PaneDragSurface(2)
                .update(&mut pane, &press, bounds, hidden)
                .is_none());
        }
    }

    #[test]
    fn the_click_that_activates_the_application_does_nothing_in_the_drawing() {
        use crate::input::activation::record_press;
        use iced::mouse::{Button, Cursor, Event as Mouse};
        use iced::widget::canvas::Program;
        let bounds = iced::Rectangle::new(iced::Point::ORIGIN, iced::Size::new(800.0, 600.0));
        let over = Cursor::Available(iced::Point::new(150.0, 100.0));
        let outside = Cursor::Available(iced::Point::new(900.0, 100.0));
        let press = iced::Event::Mouse(Mouse::ButtonPressed(Button::Left));
        let release = iced::Event::Mouse(Mouse::ButtonReleased(Button::Left));

        fn check(
            surface: &impl Program<Message, State = ViewportPointerState>,
            bounds: iced::Rectangle,
            steps: &[(&iced::Event, Cursor, bool, bool, bool)],
        ) {
            let mut state = ViewportPointerState::default();
            for (step, (event, cursor, activated, publishes, captures)) in steps.iter().enumerate()
            {
                record_press(*activated);
                let (message, status) = surface
                    .update(&mut state, event, bounds, *cursor)
                    .map(|action| {
                        let (message, _, status) = action.into_inner();
                        (message, status)
                    })
                    .unwrap_or((None, iced::event::Status::Ignored));
                assert_eq!(message.is_some(), *publishes, "step {step} publishes");
                assert_eq!(
                    status == iced::event::Status::Captured,
                    *captures,
                    "step {step} captures"
                );
            }
        }
        let steps = [
            // The release goes with its press: alone it would still place a
            // hot grip. Both are captured, so the area around hears neither.
            (&press, over, true, false, true),
            (&release, over, true, false, true),
            // The next click works as usual.
            (&press, over, false, true, true),
            (&release, over, false, false, false),
            // Released past the edge, the click leaves nothing behind.
            (&press, over, true, false, true),
            (&release, outside, true, false, false),
            (&press, over, false, true, true),
            (&release, outside, false, true, false),
            // A button beside the drawing still takes the activating click.
            (&press, outside, true, false, false),
            (&release, over, true, false, false),
        ];
        check(&ViewportPickSurface { follow_selection: false, paper: false }, bounds, &steps);
        check(&PaneDragSurface(2), bounds, &steps);
        record_press(false);
    }

    #[test]
    fn crosshair_background_paper_space() {
        let tab = crate::app::tab_document::DocumentTab::new_drawing(1);
        let bg = crosshair_background(&tab, true);
        assert_eq!(bg, tab.scene.view_state.paper_bg_color);
        assert!(crate::ui::style::common::canvas_is_light(bg));
    }

    #[test]
    fn refedit_previews_follow_the_selected_level_and_count_follows_edits() {
        use crate::ui::window::refedit_dialog::RefEditDialogMsg;
        use document::entities::{Insert, Line};
        use document::types::Vector3;
        use document::EntityType;

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        let line = || EntityType::Line(Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0)));
        let insert = |name| EntityType::Insert(Box::new(Insert::new(name, Vector3::ZERO)));
        scene.define_block_raw("Inner", Vector3::ZERO, vec![line()]);
        scene.define_block_raw("Outer", Vector3::ZERO, vec![insert("Inner")]);
        let top = scene.add_entity(insert("Outer"));
        let _ = app.dispatch_command(&format!("REFEDIT_PICKED:0:{}:0:0:0", top.value()));
        let dialog = app.dialogs.refedit_dialog.as_ref().unwrap();
        assert_eq!(dialog.level, 1);
        assert!(dialog.levels[0].preview.wires().is_none());
        assert!(dialog.levels[1].preview.wires().is_some());
        let _ = app.update_refedit_dialog(RefEditDialogMsg::Level(0));
        let dialog = app.dialogs.refedit_dialog.as_ref().unwrap();
        assert!(dialog.levels[0].preview.wires().is_some());
        let _ = app.update_refedit_dialog(RefEditDialogMsg::Nested(false));
        let _ = app.update_refedit_dialog(RefEditDialogMsg::Ok);

        let tab = &mut app.tabs[i];
        let count = |tab: &DocumentTab| {
            refedit_working_set_count(tab.refedit_session.as_ref().unwrap(), tab)
        };
        assert_eq!(count(tab), 1);
        assert_eq!(count(tab), 1);
        let extra = tab.scene.add_entity(line());
        assert_eq!(count(tab), 2);
        tab.scene.erase_entities(&[extra]);
        assert_eq!(count(tab), 1);
    }

    /// The [+] step on the keep-recent-files box is built eagerly from an
    /// uncapped user string (`RecentLimitInput` keeps every ASCII digit):
    /// `18446744073709551615` parses to `usize::MAX`, and the plain
    /// `shown + STEP` overflowed while the *widget was constructed* —
    /// i.e. during `view()`, before any click. The [−] button next to it
    /// already used `saturating_sub`.
    #[test]
    fn recent_limit_plus_step_survives_an_overflowing_input() {
        let _ = start_page_content(
            &[],
            &[],
            false,
            &std::collections::HashMap::new(),
            &[],
            false,
            &[],
            0,
            &std::collections::HashMap::new(),
            50,
            "18446744073709551615",
            super::super::RecentView::default(),
            800.0,
            std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0)),
            super::super::StartSection::default(),
            None,
            StartPanels {
                recent: true,
                recent_centre: false,
                tutorials: true,
                discussions: true,
            },
        );
    }
}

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

static KEYPAD_DECIMAL_POINT: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(true);

/// Whether the numeric keypad's decimal key always types a decimal point
/// (`true`) or the character the keyboard layout gives it.
pub fn keypad_decimal_point() -> bool {
    KEYPAD_DECIMAL_POINT.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_keypad_decimal_point(on: bool) {
    KEYPAD_DECIMAL_POINT.store(on, std::sync::atomic::Ordering::Relaxed);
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
