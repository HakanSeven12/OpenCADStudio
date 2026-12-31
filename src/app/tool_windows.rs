//! Tool dialogs that stay open beside the drawing, and windows of their own.
//!
//! Every dialog is a *tool*: it opens as a frame over the drawing that lets
//! the drawing, the command line and other dialogs work while it is open, and
//! on the desktop it — or any dock pallet — can move into a window of its
//! own, onto another monitor. The web build has one canvas, so there tools and
//! pallets stay frames inside it.
//!
//! Dialog code keys everything on `active_modal` (the one dialog its messages
//! and its close path work on). A tool keeps that code as it is: while one of
//! its own messages runs it is swapped in as the active modal, and once the
//! update is over it is parked again (`settle_tool_windows`). A tool that is
//! no longer the active modal after its message was closed or replaced.

use super::{Message, ModalKind, OpenCADStudio};
#[cfg(not(target_arch = "wasm32"))]
use iced::widget::{container, row};
use iced::widget::{mouse_area, Space};
use iced::{Element, Fill, Point, Size, Task, Vector};
#[cfg(not(target_arch = "wasm32"))]
pub use crate::ui::dock::WindowPlacement;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::window::shortcuts::ShortcutMsg;
#[cfg(test)]
use crate::ui::window::plot::PlotMsg;
#[cfg(test)]
use crate::ui::window::layer_state_manager::LayerStateMsg;
#[cfg(test)]
use crate::ui::window::layers::LayerMsg;
use crate::ui::ribbon::RibbonMsg;
pub use crate::ui::messages::ToolScope;
use crate::ui::messages::ViewportMsg;
use crate::ui::messages::PaneMsg;
use crate::ui::messages::ModalMsg;
use crate::ui::messages::UpdateMsg;
use crate::ui::command_line::CommandLineMsg;
use crate::ui::messages::ToolWindowFrameMsg;
#[cfg(not(target_arch = "wasm32"))]
use crate::ui::messages::ColorWindowMsg;

/// One open tool dialog.
#[derive(Debug, Clone)]
pub(crate) struct ToolWindow {
    pub kind: ModalKind,
    /// The drawing it opened on (the tab id).
    pub tab: Option<u64>,
    /// Shift from the centre of the drawing area, as a modal's.
    pub offset: Vector,
    /// Growth past the dialog's natural size (the resize grip).
    pub resize: Vector,
    /// The content's measured size, for clamping and its own window's size.
    pub content_size: Option<Size>,
    /// Desktop: shown in a window of its own (`Some` once it is open).
    #[cfg(not(target_arch = "wasm32"))]
    pub window: Option<iced::window::Id>,
    /// Desktop: asked to go into (or reopen in) a window of its own.
    #[cfg(not(target_arch = "wasm32"))]
    pub wants_window: bool,
    /// Desktop: the window it was opened from, which gets the focus back.
    #[cfg(not(target_arch = "wasm32"))]
    pub opener: Option<iced::window::Id>,
    /// Desktop: the size its window of its own had before a page shown over
    /// the dialog grew it (see [`OpenCADStudio::fit_tool_window_page`]).
    pub page_restore: Option<Size>,
    /// Desktop: its content changed size (a section opened or shut); its
    /// window is measured again and fitted to it.
    pub refit: bool,
}

impl ToolWindow {
    pub(crate) fn in_canvas(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.window.is_none() && !self.wants_window
        }
        #[cfg(target_arch = "wasm32")]
        {
            true
        }
    }
}

/// The sides that `side` moves: east, west, south, north.
fn resize_sides(side: iced::window::Direction) -> (bool, bool, bool, bool) {
    use iced::window::Direction as D;
    (
        matches!(side, D::East | D::NorthEast | D::SouthEast),
        matches!(side, D::West | D::NorthWest | D::SouthWest),
        matches!(side, D::South | D::SouthEast | D::SouthWest),
        matches!(side, D::North | D::NorthEast | D::NorthWest),
    )
}

/// A tool frame being dragged or resized.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ToolDrag {
    pub kind: ModalKind,
    /// The side being dragged; none while the frame is moved.
    pub resizing: Option<iced::window::Direction>,
    pub last: Option<Point>,
}

/// What a window of its own shows.
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Detached {
    Tool(ModalKind),
    Panel(crate::ui::dock::PanelId),
    /// A drawing tab detached into its own top-level peer window (stable `DocumentTab.id`).
    Document(u64),
}

/// A window of its own (desktop).
#[cfg(not(target_arch = "wasm32"))]
#[derive(Debug, Clone, Copy)]
pub(crate) struct OsWindow {
    pub id: iced::window::Id,
    pub content: Detached,
    pub placement: WindowPlacement,
    /// The scale of the screen the window is on.
    pub scale: f32,
    /// Opened at a guessed scale; moved to its place once its own is known.
    pub placing: bool,
    /// The window a dialog was opened from.
    pub opener: Option<iced::window::Id>,
    /// An auto-hiding pallet's window folded down to its title bar while
    /// the pointer is away (`placement` keeps its full size).
    pub folded: bool,
    /// Counts the pointer entering and leaving this window, so only the
    /// latest one's timer folds or unfolds it.
    pub fold_gen: u64,
    /// Detached document window: whether the OS window is currently maximized.
    pub maximized: bool,
    /// Detached document window: whether its custom title bar is pressed.
    pub title_bar_pressed: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl OsWindow {
    fn new(
        id: iced::window::Id,
        content: Detached,
        placement: WindowPlacement,
        opener: Option<iced::window::Id>,
    ) -> Self {
        Self {
            id,
            content,
            placement,
            scale: crate::ui::icons::scale_factor(),
            placing: placement.x.is_finite() && placement.y.is_finite(),
            opener,
            folded: false,
            fold_gen: 0,
            maximized: false,
            title_bar_pressed: false,
        }
    }
}

/// The key a tool dialog's placement is remembered under.
#[cfg(not(target_arch = "wasm32"))]
fn tool_key(kind: ModalKind) -> String {
    format!("{kind:?}")
}

/// The key a pallet's window placement is remembered under, beside the
/// dialogs' ones.
#[cfg(not(target_arch = "wasm32"))]
fn pallet_key(id: crate::ui::dock::PanelId) -> String {
    format!("pallet:{id:?}")
}

/// Frame padding and title bar around a dialog's content, as `modal` draws it.
const FRAME_W: f32 = 20.0;
const FRAME_H: f32 = 50.0;
/// How far each further tool opens from the last, so none hides another.
const CASCADE: f32 = 28.0;

#[cfg(not(target_arch = "wasm32"))]
static MAIN_WINDOW: std::sync::Mutex<Option<iced::window::Id>> = std::sync::Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
static DOC_WINDOWS: std::sync::Mutex<Vec<iced::window::Id>> = std::sync::Mutex::new(Vec::new());

/// Desktop: remember the main window so the event subscription can tell its
/// keys from those typed into a window of its own.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn set_main_window(id: iced::window::Id) {
    if let Ok(mut main) = MAIN_WINDOW.lock() {
        *main = Some(id);
    }
}

/// Whether `id` is the main window (or no main window is known yet). Keys
/// typed in a window of its own stay with that window's widgets: they do not
/// reach the command line or the drawing's shortcuts.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn is_main_window(id: iced::window::Id) -> bool {
    MAIN_WINDOW
        .lock()
        .map(|main| main.is_none_or(|main| main == id))
        .unwrap_or(true)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn register_document_window(id: iced::window::Id) {
    if let Ok(mut docs) = DOC_WINDOWS.lock() {
        if !docs.contains(&id) {
            docs.push(id);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn unregister_document_window(id: iced::window::Id) {
    if let Ok(mut docs) = DOC_WINDOWS.lock() {
        docs.retain(|&w| w != id);
    }
}

/// Whether `id` is a detached peer drawing window.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn is_document_window(id: iced::window::Id) -> bool {
    DOC_WINDOWS
        .lock()
        .map(|docs| docs.contains(&id))
        .unwrap_or(false)
}

/// The redraws of the main window or any detached document window, for the
/// subscriptions that tick until the drawing has drawn something.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn main_window_frames() -> iced::Subscription<iced::time::Instant> {
    iced::event::listen_raw(|event, _status, id| match event {
        iced::Event::Window(iced::window::Event::RedrawRequested(at))
            if is_main_window(id) || is_document_window(id) =>
        {
            Some(at)
        }
        _ => None,
    })
}

/// The web build has one window.
#[cfg(target_arch = "wasm32")]
pub(crate) fn main_window_frames() -> iced::Subscription<iced::time::Instant> {
    iced::window::frames()
}

impl OpenCADStudio {
    /// Size tool `kind`'s window of its own for the page shown in it: a page
    /// over the dialog that needs more room (`Some`, its content size)
    /// grows the window and keeps the size it had; the dialog's own page
    /// again (`None`) takes the window back to that size. A window already
    /// big enough is left as it is.
    pub(crate) fn fit_tool_window_page(&mut self, kind: ModalKind, page: Option<Size>) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(tool) = self.tool_ui.tool_windows.iter_mut().find(|tool| tool.kind == kind) else { return Task::none() };
            let Some(window) = self.windows.os_windows.iter_mut().find(|window| window.content == Detached::Tool(kind)) else { return Task::none() };
            let current = Size::new(window.placement.w, window.placement.h);
            let target = match page {
                Some(content) => {
                    let frame = window_frame(kind);
                    let grown = Size::new(current.width.max(content.width + frame), current.height.max(content.height + frame));
                    if grown == current {
                        return Task::none();
                    }
                    tool.page_restore.get_or_insert(current);
                    grown
                }
                None => match tool.page_restore.take() {
                    Some(size) => size,
                    None => return Task::none(),
                },
            };
            window.placement.w = target.width;
            window.placement.h = target.height;
            let resized = iced::window::resize(window.id, target);
            // A window low on the screen must not grow behind the taskbar.
            #[cfg(target_os = "windows")]
            let resized = resized.chain(iced::window::run(window.id, fit_dialog_to_work_area).discard());
            return resized;
        }
        #[allow(unreachable_code)]
        {
            let _ = (kind, page);
            Task::none()
        }
    }

    /// The Select Color panel is drawn over the dialog that opened it, inside
    /// that dialog's window: a smaller window grows for as long as it is open.
    fn fit_color_picker_window(&mut self) -> Task<Message> {
        let shown = self.active_modal.filter(|_| self.colors.color_picker.is_some());
        let before = std::mem::replace(&mut self.colors.color_picker_window, shown);
        if before == shown {
            return Task::none();
        }
        let back = before.map_or_else(Task::none, |kind| self.fit_tool_window_page(kind, None));
        let grown = shown.map_or_else(Task::none, |kind| {
            self.fit_tool_window_page(kind, Some(crate::ui::color_select::PICKER_SIZE))
        });
        back.chain(grown)
    }

    /// Fit tool `kind`'s window of its own to its content again, which
    /// changed size (a section opened or shut, a page switched): it is
    /// measured off screen first (see [`Self::with_tool_windows`]). On the
    /// web the dialog sizes itself.
    pub(crate) fn refit_tool_window(&mut self, kind: ModalKind) {
        if let Some(tool) = self.tool_ui.tool_windows.iter_mut().find(|tool| tool.kind == kind) {
            tool.refit = true;
        }
    }

    /// The measurement [`Self::refit_tool_window`] asked for: the window
    /// takes the content's size.
    pub(crate) fn on_tool_window_fitted(&mut self, kind: ModalKind, size: Size) -> Task<Message> {
        if !(size.width.is_finite() && size.height.is_finite() && size.width > 0.0 && size.height > 0.0) {
            return Task::none();
        }
        let Some(tool) = self.tool_ui.tool_windows.iter_mut().find(|tool| tool.kind == kind) else { return Task::none() };
        if !std::mem::take(&mut tool.refit) {
            return Task::none();
        }
        tool.content_size = Some(size);
        tool.resize = Vector::ZERO;
        if self.active_modal == Some(kind) {
            self.modal_frame.modal_content_size = Some(size);
            self.modal_frame.modal_resize = Vector::ZERO;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(window) = self.windows.os_windows.iter_mut().find(|window| window.content == Detached::Tool(kind)) else { return Task::none() };
            let frame = window_frame(kind);
            // Content that fills all it is given measures the main window:
            // the window stays just inside it, as one that opens does.
            let (main_w, main_h) = self.win_size;
            let cap = |v: f32, main: f32| if main <= 0.0 || v < main { v } else { main * 0.95 };
            let target = Size::new(cap(size.width.ceil() + frame, main_w), cap(size.height.ceil() + frame, main_h));
            window.placement.w = target.width;
            window.placement.h = target.height;
            let resized = iced::window::resize(window.id, target);
            // A window low on the screen must not grow behind the taskbar.
            #[cfg(target_os = "windows")]
            let resized = resized.chain(iced::window::run(window.id, fit_dialog_to_work_area).discard());
            return resized;
        }
        #[allow(unreachable_code)]
        Task::none()
    }

    /// How many desktop windows tools and pallets have open (none on the
    /// web, which has no `os_windows`).
    fn os_window_count(&self) -> usize {
        #[cfg(not(target_arch = "wasm32"))]
        return self.windows.os_windows.len();
        #[cfg(target_arch = "wasm32")]
        0
    }

    /// The update iced runs: one message, then open tools parked again.
    pub fn update_root(&mut self, msg: Message) -> Task<Message> {
        let msg = self.route_tool_keyboard(msg);
        let front = |app: &Self| app.tabs.get(app.active_tab).map(|tab| tab.id);
        let front_before = front(self);
        let layout_before = self.layout_tab_in_row();
        let blocked_before = self.plugin_dialog_blocks();
        let windows_before = (
            self.tool_ui.tool_windows.len(),
            self.os_window_count(),
            self.active_modal.is_some(),
        );
        // A wasm build aborts on a panic, so there is nothing to catch.
        #[cfg(not(target_arch = "wasm32"))]
        let task = self.update_guarded(msg);
        #[cfg(target_arch = "wasm32")]
        let task = self.update(msg);
        if let Some(text) = crate::scene::view::draw_guard::take_notice() {
            self.command_line.push_error(
                crate::tf!(
                    "Internal error while drawing: {}. Save your work under a new name.",
                    text
                )
                .as_ref(),
            );
        }
        let task = Task::batch([task, self.traverse_sync_tab()]);
        self.traverse_sync_cover();
        self.design_center_sync_tabs();
        let settled = self.settle_tool_windows();
        #[cfg(not(target_arch = "wasm32"))]
        let settled = if self.present_next_docx_drop() || self.present_next_spreadsheet_drop() {
            Task::batch([settled, self.settle_tool_windows()])
        } else {
            settled
        };
        // The Quick Access User Interface menu shows these as switches.
        self.ribbon.command_line_hidden = self.prefs.command_line_hidden;
        self.ribbon.status_bar_hidden = self.prefs.status_bar_hidden;
        let windows_after = (
            self.tool_ui.tool_windows.len(),
            self.os_window_count(),
            self.active_modal.is_some(),
        );
        if windows_after.0 < windows_before.0
            || windows_after.1 < windows_before.1
            || (windows_before.2 && !windows_after.2)
        {
            crate::ui::overlay::note_window_close();
        }
        // Here and not in `update`: a request over the bridge waits for the
        // tasks its messages return, and this one is for the window alone.
        let front_after = front(self);
        let shown = match front_after {
            Some(id) if front_after != front_before => {
                iced::advanced::widget::operate(crate::app::view::show_doc_tab(id))
            }
            _ => Task::none(),
        };
        self.note_last_layout();
        let shown_layout = match self.layout_tab_in_row() {
            Some(key) if layout_before.as_ref() != Some(&key) => {
                iced::advanced::widget::operate(crate::ui::statusbar::show_layout_tab(key.1))
            }
            _ => Task::none(),
        };
        // A field of the main window must not go on typing under the shade.
        let released = if self.plugin_dialog_blocks() && !blocked_before {
            self.unfocus_widgets()
        } else {
            Task::none()
        };
        Task::batch([task, settled, shown, shown_layout, released])
    }

    /// Keep which layout was current last, for when Model is.
    pub(in crate::app) fn note_last_layout(&mut self) {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            let current = &tab.scene.session.current_layout;
            if current != "Model" && tab.last_layout.as_ref() != Some(current) {
                tab.last_layout = Some(current.clone());
            }
        }
    }

    /// The drawing in front and the tab its one row of layout tabs has to
    /// show: that of the block edited, of the current layout, or of the last
    /// one while Model is current. `None` when the tabs wrap.
    fn layout_tab_in_row(&self) -> Option<(u64, String)> {
        use crate::ui::statusbar::{BLOCK_TAB_KEY, LAYOUT_TAB_KEY};
        let shown = &self.panels_shown;
        let tab = self.tabs.get(self.active_tab)?;
        if !shown.layout_tabs_one_row || !shown.show_layout_tabs || tab.is_start {
            return None;
        }
        let current = &tab.scene.session.current_layout;
        let key = match tab.active_block_edit_session() {
            Some(session) => format!("{BLOCK_TAB_KEY}:{}", session.block_name),
            None if current == "Model" => {
                format!("{LAYOUT_TAB_KEY}:{}", tab.last_layout.as_ref()?)
            }
            None => format!("{LAYOUT_TAB_KEY}:{current}"),
        };
        Some((tab.id, key))
    }

    /// Whether the active modal may park: the colour picker is drawn over
    /// the dialog it was opened from and answers into it, so while it is up
    /// that dialog stays modal.
    fn tool_parkable(&self) -> bool {
        self.colors.color_picker.is_none()
    }

    /// Tools whose window follows a dialog state of their own (FILTER,
    /// Quick Select, Import layers): it opens when the state does and goes
    /// with it, however the dialog was opened or closed (a Cancel, a step
    /// aside to pick in the drawing, a parked command coming back).
    const STATE_TOOLS: [ModalKind; 3] = [
        ModalKind::Filter,
        ModalKind::QuickSelect,
        ModalKind::LayerImport,
    ];

    fn state_tool_alive(&self, kind: ModalKind) -> bool {
        match kind {
            ModalKind::Filter => self.dialogs.filter_dialog.is_some(),
            ModalKind::QuickSelect => self.dialogs.qselect.is_some(),
            ModalKind::LayerImport => self.layer_manager.layer_import.is_some(),
            _ => true,
        }
    }

    fn sync_state_tools(&mut self) {
        if self
            .active_modal
            .is_some_and(|kind| !self.state_tool_alive(kind))
        {
            self.active_modal = None;
        }
        let alive = Self::STATE_TOOLS.map(|kind| self.state_tool_alive(kind));
        self.tool_ui.tool_windows.retain(|tool| {
            Self::STATE_TOOLS
                .iter()
                .position(|kind| *kind == tool.kind)
                .is_none_or(|at| alive[at])
        });
        for kind in Self::STATE_TOOLS {
            if self.state_tool_alive(kind)
                && self.active_modal != Some(kind)
                && !self.tool_open(kind)
            {
                if self.active_modal.is_some() {
                    if !self.tool_parkable() {
                        continue;
                    }
                    self.park_active_tool();
                }
                self.active_modal = Some(kind);
                self.park_active_tool();
            }
        }
    }

    /// Whether a tool dialog of `kind` is open, active or parked.
    pub(crate) fn tool_open(&self, kind: ModalKind) -> bool {
        self.tool_ui.tool_windows.iter().any(|tool| tool.kind == kind)
    }

    /// Whether `kind` is Options and just opened another dialog (Plugins,
    /// Units, …): it stays open behind that one instead of giving way to it.
    fn options_waits(&self, kind: ModalKind) -> bool {
        kind == ModalKind::Options
            && self.active_modal.is_some()
            && self.active_modal == self.options_dialog.options_child
    }

    /// Make parked tool `kind` the active modal for the message about to run.
    /// Refused while a modal dialog (one that is not a tool) is up.
    pub(crate) fn enter_tool(&mut self, kind: ModalKind) -> bool {
        // A tool swapped in earlier in this update and closed since is gone.
        if let Some(focus) = self.tool_ui.tool_focus {
            if self.active_modal != Some(focus) {
                if !self.options_waits(focus) {
                    self.tool_ui.tool_windows.retain(|tool| tool.kind != focus);
                }
                self.tool_ui.tool_focus = None;
            }
        }
        match self.active_modal {
            Some(active) if active == kind => return true,
            Some(active) if !self.tool_open(active) && !self.tool_parkable() => return false,
            Some(_) => self.park_active_tool(),
            None => {}
        }
        // Swapping in keeps the stacking order: only a press raises a tool.
        let Some(tool) = self.tool_ui.tool_windows.iter().find(|tool| tool.kind == kind) else {
            return false;
        };
        self.modal_frame.modal_offset = tool.offset;
        self.modal_frame.modal_resize = tool.resize;
        self.modal_frame.modal_content_size = tool.content_size;
        self.modal_frame.modal_drag_last = None;
        self.modal_frame.modal_dragging = false;
        self.modal_frame.modal_resizing = false;
        self.active_modal = Some(kind);
        self.tool_ui.tool_focus = Some(kind);
        true
    }

    /// Park the active modal, a tool, keeping its frame where it is.
    fn park_active_tool(&mut self) {
        let Some(kind) = self.active_modal else {
            return;
        };
        let geometry = (
            self.modal_frame.modal_offset,
            self.modal_frame.modal_resize,
            self.modal_frame.modal_content_size,
        );
        let cascade = self
            .tool_ui.tool_windows
            .iter()
            .filter(|tool| tool.in_canvas())
            .count() as f32;
        match self.tool_ui.tool_windows.iter().position(|tool| tool.kind == kind) {
            // Swapped in for a message: it stays where it was moved to.
            Some(index) if self.tool_ui.tool_focus == Some(kind) => {
                let tool = &mut self.tool_ui.tool_windows[index];
                (tool.offset, tool.resize, tool.content_size) = geometry;
            }
            // Opened again while open: it comes to the front where it is,
            // its own window too (it may be behind the main window).
            Some(index) => {
                let tool = self.tool_ui.tool_windows.remove(index);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.tool_ui.tool_window_to_raise = tool.window;
                    if let Some(id) = tool.window {
                        self.follow_opener(id);
                    }
                }
                self.tool_ui.tool_windows.push(tool);
                self.windows.keyboard_tool = Some(kind);
            }
            None => {
                // A new tool: cascade it from the ones already open. The
                // frame's geometry is not its own: it is that of the dialog
                // it was opened from (swapped in for the message), so it is
                // measured afresh and opens at its own size, not that one's.
                let offset = Vector::new(CASCADE * cascade, CASCADE * cascade);
                // Desktop: a dialog opens in a window of its own. Android has
                // one window, so there it stays a frame in it.
                #[cfg(not(target_arch = "wasm32"))]
                let wants_window =
                    self.windows.main_window.is_some() && !cfg!(target_os = "android");
                #[cfg(not(target_arch = "wasm32"))]
                let opener = self.dialog_opener();
                // A dialog that just opened has the keyboard, as a modal had.
                self.windows.keyboard_tool = Some(kind);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    self.windows.opening_tool = wants_window.then_some(kind);
                }
                let tab = self.tabs.get(self.active_tab).map(|tab| tab.id);
                self.tool_ui.tool_windows.push(ToolWindow {
                    kind,
                    tab,
                    offset,
                    resize: Vector::ZERO,
                    content_size: None,
                    #[cfg(not(target_arch = "wasm32"))]
                    window: None,
                    #[cfg(not(target_arch = "wasm32"))]
                    wants_window,
                    #[cfg(not(target_arch = "wasm32"))]
                    opener,
                    page_restore: None,
                    refit: false,
                });
            }
        }
        self.active_modal = None;
        self.modal_frame.modal_offset = Vector::ZERO;
        self.modal_frame.modal_resize = Vector::ZERO;
        self.modal_frame.modal_content_size = None;
        self.modal_frame.modal_drag_last = None;
        self.modal_frame.modal_dragging = false;
        self.modal_frame.modal_resizing = false;
    }

    /// After every update: a tool swapped in and no longer active was closed
    /// (or replaced by the dialog it opened); a tool left active parks. On
    /// the desktop the windows of their own follow what is open.
    pub(crate) fn settle_tool_windows(&mut self) -> Task<Message> {
        if let Some(kind) = self.tool_ui.tool_focus {
            if self.active_modal != Some(kind) {
                if !self.options_waits(kind) {
                    self.tool_ui.tool_windows.retain(|tool| tool.kind != kind);
                }
                self.tool_ui.tool_focus = None;
            }
        }
        // However the drawing changed (a switch, a close, a discard), tools
        // working on the one that went close with it.
        let tab = self.tabs.get(self.active_tab).map(|tab| tab.id);
        if self
            .tool_ui.tool_windows
            .iter()
            .any(|tool| tool.kind.tool_scope() == ToolScope::Document && tool.tab != tab)
        {
            self.close_document_tools(tab);
        }
        self.sync_state_tools();
        // A plugin command that another command replaced takes its dialog along.
        if self.plugin_dialog_lost_its_command() && self.focus_dialog(ModalKind::PluginDialog) {
            self.close_active_modal();
            self.tool_ui.tool_windows.retain(|tool| tool.kind != ModalKind::PluginDialog);
        }
        if self.active_modal.is_some() && self.tool_parkable() {
            self.park_active_tool();
        }
        self.tool_ui.tool_focus = None;
        if self.windows.keyboard_tool.is_some_and(|kind| {
            !self
                .tool_ui.tool_windows
                .iter()
                .any(|tool| tool.kind == kind && tool.in_canvas())
        }) {
            self.windows.keyboard_tool = None;
        }
        if self.windows.opening_tool.is_some_and(|kind| !self.tool_open(kind)) {
            self.windows.opening_tool = None;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            // The window whose raw pointer feeds a drag: written only when
            // it changes, which is rare.
            // A drag that ended without a release (its pallet closed) leaves
            // nothing to undo behind.
            if self.dock_ui.dock_drag.is_none() {
                self.dock_ui.dock_tear_undo = None;
            }
            let feed = self.dock_pointer_feed();
            if feed != self.windows.pointer_feed {
                self.windows.pointer_feed = feed;
                set_pointer_feed(feed);
            }
            let reconciled = self.reconcile_os_windows().chain(self.fit_color_picker_window());
            match self.tool_ui.tool_window_to_raise.take() {
                Some(id) => {
                    let opener = self.windows.os_windows.iter().find(|w| w.id == id);
                    let owner = self.owner_of(opener.and_then(|w| w.opener));
                    let forward = own_window(id, owner).chain(come_forward(id));
                    Task::batch([reconciled, forward])
                }
                None => reconciled,
            }
        }
        #[cfg(target_arch = "wasm32")]
        {
            Task::none()
        }
    }

    /// A message from tool `kind`'s frame or window: it runs with the tool as
    /// the active modal. Ignored while a modal dialog is up — that dialog
    /// blocks the drawing and every tool until it is answered.
    pub(crate) fn on_tool_window_msg(&mut self, kind: ModalKind, inner: Message) -> Task<Message> {
        if !self.enter_tool(kind) {
            return Task::none();
        }
        // What the message starts (a file read, a save, a pick) answers to
        // the same dialog, as it did while that dialog was modal.
        self.update(inner).map(move |msg| match msg {
            // Some jobs (IFC file reads and previews) already address their
            // own tool, since they can also start outside its window. Wrapping
            // that route again would add one nested update and task stream
            // for every successive frame of a continuous drag.
            Message::ToolWindowTask(target, _) if target == kind => msg,
            _ => Message::ToolWindowTask(kind, Box::new(msg)),
        })
    }

    /// The answer of a task tool `kind` started: it runs with the tool swapped
    /// in while it is still open, and as a plain message once it is not.
    pub(crate) fn on_tool_window_task(&mut self, kind: ModalKind, inner: Message) -> Task<Message> {
        // The end of an update's download needs no window, and must not be
        // lost to a modal dialog opened while it ran.
        let own_window = !matches!(inner, Message::Update(UpdateMsg::Installed(_)));
        if own_window && self.tool_open(kind) {
            self.on_tool_window_msg(kind, inner)
        } else {
            self.update(inner)
        }
    }

    /// Keys while a dialog has the keyboard go to it, as they went to a modal
    /// dialog: Esc closes it, Enter answers it, the rest stay out of the
    /// command line. A press on the drawing, a pane, the ribbon or into the
    /// command line gives the keyboard back to the drawing.
    fn route_tool_keyboard(&mut self, msg: Message) -> Message {
        if matches!(
            super::update::unwrap_doc_window(&msg),
            Message::Viewport(ViewportMsg::LeftPress)
                | Message::Viewport(ViewportMsg::LeftPressAt(_))
                | Message::Viewport(ViewportMsg::LayoutPressAt { .. })
                | Message::Viewport(ViewportMsg::RightPress)
                | Message::Viewport(ViewportMsg::MiddlePress)
                | Message::Pane(PaneMsg::Clicked(_))
                | Message::Pane(PaneMsg::Press(_))
                | Message::Pane(PaneMsg::PressAt(..))
                | Message::Pane(PaneMsg::RightPress(_))
                | Message::Pane(PaneMsg::MiddlePress(_))
                | Message::Ribbon(RibbonMsg::ToolClick { .. })
                | Message::CommandInput(_)
        ) {
            self.windows.keyboard_tool = None;
            self.windows.opening_tool = None;
            self.windows.keyboard_panel = None;
        }
        // A window manager can take a second to give a new window the focus.
        // Esc closes the dialog; the rest is dropped, Enter too: it would
        // answer with the values as they were, without what was just typed.
        if let Some(kind) = self.windows.opening_tool.filter(|_| self.active_modal.is_none()) {
            let key = super::update::unwrap_doc_window(&msg);
            if matches!(key, Message::CommandLine(CommandLineMsg::Escape)) {
                return Message::ToolWindow(kind, Box::new(Message::CommandLine(CommandLineMsg::Escape)));
            }
            if super::update::is_modal_blocked_key_msg(key) {
                return Message::Noop;
            }
        }
        // A plugin dialog that blocks this window has the keyboard until
        // another dialog takes it.
        let blocking = self.plugin_dialog_blocks();
        if blocking
            && matches!(
                super::update::unwrap_doc_window(&msg),
                Message::CommandLine(CommandLineMsg::Submit)
                    | Message::Ribbon(RibbonMsg::KeyTip(
                        crate::ui::ribbon::KeyTipInput::AltTap
                            | crate::ui::ribbon::KeyTipInput::Open { .. }
                    ))
            )
        {
            return Message::Noop;
        }
        match self.windows.keyboard_tool.or(blocking.then_some(ModalKind::PluginDialog)) {
            Some(kind)
                if self.active_modal.is_none()
                    && (matches!(msg, Message::CommandLine(CommandLineMsg::Escape))
                        || super::update::is_modal_blocked_key_msg(&msg)) =>
            {
                Message::ToolWindow(kind, Box::new(msg))
            }
            _ => msg,
        }
    }

    /// Automation: drive dialog `kind` whether it is the modal one or an open
    /// tool (which becomes the active modal for this request).
    pub(crate) fn focus_dialog(&mut self, kind: ModalKind) -> bool {
        self.active_modal == Some(kind) || (self.tool_open(kind) && self.enter_tool(kind))
    }

    /// A manager pallet called up the way a dialog is (its command, a ribbon
    /// button, a menu entry): it opens where it was last, docked, floating
    /// or in a window of its own. The first time it floats over the middle
    /// of the drawing, as a dialog would. A window of its own is the user's
    /// choice: a drag past the main window's edge.
    pub(crate) fn float_on_first_open(&mut self, id: crate::ui::dock::PanelId) {
        if self.dock_panel_wanted(id) || self.dock_ui.dock.is_placed(id) || self.dock_ui.dock.is_separate(id) {
            return;
        }
        self.float_pallet_centred(id);
    }

    /// Unfold and focus the pallet's own window, if it has one.
    pub(crate) fn raise_pallet_window(
        &mut self,
        id: crate::ui::dock::PanelId,
    ) -> Option<Task<Message>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let window = self
                .windows
                .os_windows
                .iter_mut()
                .find(|window| window.content == Detached::Panel(id))?;
            // A pending auto-hide from before the command must not fold it again.
            window.fold_gen = window.fold_gen.wrapping_add(1);
            let window_id = window.id;
            Some(
                self.fold_pallet_window(window_id, false)
                    .chain(come_forward(window_id)),
            )
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = id;
            None
        }
    }

    /// Float pallet `id` over the middle of the drawing (where it floated
    /// last, when it did), out of the dock.
    pub(crate) fn float_pallet_centred(&mut self, id: crate::ui::dock::PanelId) {
        if self.dock_ui.dock.float_rect(id).is_none() {
            let (ww, wh) = self.dock_workspace_size();
            let (w, h) = self.dock_float_size(id);
            let (x, y) = (((ww - w) * 0.5).max(0.0), ((wh - h) * 0.5).max(0.0));
            self.dock_ui.dock
                .float(crate::ui::dock::FloatPanel::new(id, x, y, w, h));
            self.save_config();
        }
        self.dock_ui.dock.raise_float(id);
    }

    /// Whether dialog `kind` is up, the active modal or an open tool.
    pub(crate) fn dialog_open(&self, kind: ModalKind) -> bool {
        self.active_modal == Some(kind) || self.tool_open(kind)
    }

    /// The drawing changed: tools working on it close, as their modal forms
    /// did when the drawing could not change under them. Those opened on
    /// tab `keep` stay.
    pub(crate) fn close_document_tools(&mut self, keep: Option<u64>) {
        let kinds: Vec<ModalKind> = self
            .tool_ui.tool_windows
            .iter()
            .filter(|tool| tool.kind.tool_scope() == ToolScope::Document && tool.tab != keep)
            .map(|tool| tool.kind)
            .collect();
        for kind in kinds {
            // A dialog of the same kind that the drawing now shown has just
            // opened (a second drawing's missing-fonts prompt) is active but
            // not the parked tool: drop only the stale tool and leave it up.
            let fresh = self.active_modal == Some(kind) && self.tool_ui.tool_focus != Some(kind);
            if !fresh && self.enter_tool(kind) {
                self.close_active_modal();
                if self.active_modal == Some(kind) {
                    self.active_modal = None;
                }
                self.tool_ui.tool_focus = None;
            }
            self.tool_ui.tool_windows.retain(|tool| tool.kind != kind);
        }
    }

    /// Whether dialog `kind` is the active window: its own window has the
    /// focus, or it is over the drawing, has the keyboard, and (desktop) the
    /// main window has the focus.
    pub(crate) fn tool_active(&self, kind: ModalKind) -> bool {
        // Customize with a dialog of its own open: that dialog is active.
        if kind == ModalKind::Cui
            && self.cui_editor.as_ref().is_some_and(|state| state.dialog.is_some())
        {
            return false;
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(focused) = self.windows.focused_window else {
                return false;
            };
            let mut tools = self.tool_ui.tool_windows.iter();
            if let Some(own) = tools.find(|tool| tool.kind == kind).and_then(|tool| tool.window) {
                return focused == own;
            }
            if self.windows.main_window != Some(focused) {
                return false;
            }
        }
        self.windows.keyboard_tool == Some(kind)
    }

    pub(crate) fn on_tool_grab(
        &mut self,
        kind: ModalKind,
        resizing: Option<iced::window::Direction>,
    ) -> Task<Message> {
        if self
            .active_modal
            .is_some_and(|active| !self.tool_open(active))
        {
            return Task::none();
        }
        if let Some(index) = self.tool_ui.tool_windows.iter().position(|tool| tool.kind == kind) {
            let tool = self.tool_ui.tool_windows.remove(index);
            self.tool_ui.tool_windows.push(tool);
        }
        self.tool_ui.tool_drag = Some(ToolDrag {
            kind,
            resizing,
            last: None,
        });
        Task::none()
    }

    pub(crate) fn on_tool_drag_move(&mut self, point: Point) -> Task<Message> {
        let Some(drag) = self.tool_ui.tool_drag.as_mut() else {
            return Task::none();
        };
        let last = drag.last.replace(point);
        let (kind, resizing) = (drag.kind, drag.resizing);
        let Some(last) = last else {
            return Task::none();
        };
        let (dx, dy) = (point.x - last.x, point.y - last.y);
        let (ww, wh) = self.win_size;
        let Some(tool) = self.tool_ui.tool_windows.iter_mut().find(|tool| tool.kind == kind) else {
            return Task::none();
        };
        if let Some(side) = resizing {
            // The natural size is the floor, and the centre moves half the
            // growth, toward the side dragged, so the opposite side stays.
            let (east, west, south, north) = resize_sides(side);
            let sx = if east { 1.0 } else if west { -1.0 } else { 0.0 };
            let sy = if south { 1.0 } else if north { -1.0 } else { 0.0 };
            let nx = (tool.resize.x + sx * dx).max(0.0);
            let ny = (tool.resize.y + sy * dy).max(0.0);
            tool.offset.x += sx * (nx - tool.resize.x) * 0.5;
            tool.offset.y += sy * (ny - tool.resize.y) * 0.5;
            tool.resize = Vector::new(nx, ny);
        } else {
            tool.offset.x += dx;
            tool.offset.y += dy;
            if let Some(size) = tool.content_size {
                let max_x = ((ww - size.width - FRAME_W) * 0.5).max(0.0);
                let max_y = ((wh - size.height - FRAME_H) * 0.5).max(0.0);
                tool.offset.x = tool.offset.x.clamp(-max_x, max_x);
                tool.offset.y = tool.offset.y.clamp(-max_y, max_y);
            }
        }
        Task::none()
    }

    pub(crate) fn on_tool_drag_release(&mut self) -> Task<Message> {
        self.tool_ui.tool_drag = None;
        Task::none()
    }

    /// The open tools' frames over `base`, back to front, plus the pointer
    /// capture of a drag. Tools in a window of their own are drawn there.
    pub(crate) fn with_tool_windows<'a>(
        &'a self,
        base: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let mut layers: Vec<Element<'a, Message>> = vec![base];
        let blocking = self.plugin_dialog_blocks();
        for tool in &self.tool_ui.tool_windows {
            let kind = tool.kind;
            // The shade of a blocking dialog lies right under it, over the
            // drawing and the dialogs that were open before.
            if blocking && kind == ModalKind::PluginDialog {
                layers.push(crate::ui::modal::shade(raise_plugin_dialog()));
            }
            if !tool.in_canvas() {
                continue;
            }
            let Some(content) = self.modal_content_for(kind, tool.resize) else {
                continue;
            };
            let content = focus_scope(
                kind,
                content.map(move |msg| Message::ToolWindow(kind, Box::new(msg))),
            );
            layers.push(crate::ui::modal::tool_frame(
                self.modal_title_for(kind),
                content,
                tool.offset,
                crate::ui::modal::ToolFrameMessages {
                    close: Message::ToolWindow(kind, Box::new(Message::CloseModal)),
                    grab: Message::ToolWindowFrame(ToolWindowFrameMsg::Grab(kind)),
                    resize: Box::new(move |side| {
                        Message::ToolWindowFrame(ToolWindowFrameMsg::ResizeGrab(kind, side))
                    }),
                    raise: Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(kind)),
                    measured: Box::new(move |size| {
                        Message::ToolWindow(kind, Box::new(Message::Modal(ModalMsg::ContentResized(size))))
                    }),
                },
                // Customize is a kit window, as its Manage dialog is.
                kind == ModalKind::Cui,
                self.tool_active(kind),
            ));
        }
        // Customize's own dialog over the whole window, past its edges.
        if self.tool_ui.tool_windows.iter().any(|tool| tool.kind == ModalKind::Cui && tool.in_canvas()) {
            if let Some(dialog) = self
                .cui_ctx()
                .and_then(crate::ui::window::cui_editor::dialog_view)
            {
                layers.push(dialog.map(|msg| Message::ToolWindow(ModalKind::Cui, Box::new(msg))));
            }
        }
        // Measure off screen before opening a detached tool. Keep measuring
        // Save As as the selected format, translations and review change.
        // Its own window would constrain the measurement to its old height.
        #[cfg(not(target_arch = "wasm32"))]
        for tool in self.tool_ui.tool_windows.iter().filter(|tool| {
            tool.wants_window && (tool.kind == ModalKind::SaveDialog
                || (tool.window.is_none() && tool.content_size.is_none()))
        }) {
            let kind = tool.kind;
            let Some(content) = self.modal_content_for(kind, Vector::ZERO) else {
                continue;
            };
            let (ww, wh) = self.win_size;
            let measured = iced::widget::sensor(
                content.map(move |msg| Message::ToolWindow(kind, Box::new(msg))),
            )
            .on_resize(move |size| {
                Message::ToolWindow(kind, Box::new(Message::Modal(ModalMsg::ContentResized(size))))
            });
            layers.push(
                // Laid out in the window's size, drawn past its corner.
                iced::widget::pin(iced::widget::pin(measured).width(ww).height(wh))
                    .x(-(ww + 1000.0))
                    .y(-(wh + 1000.0))
                    .into(),
            );
        }
        // A dialog whose content changed size is laid out again off screen,
        // so its window can be fitted to it.
        #[cfg(not(target_arch = "wasm32"))]
        for tool in self.tool_ui.tool_windows.iter().filter(|tool| tool.refit && tool.window.is_some()) {
            let kind = tool.kind;
            let Some(content) = self.modal_content_for(kind, Vector::ZERO) else {
                continue;
            };
            let (ww, wh) = self.win_size;
            let measured = iced::widget::sensor(content.map(move |msg| Message::ToolWindow(kind, Box::new(msg))))
                .on_resize(move |size| Message::ToolWindowFrame(ToolWindowFrameMsg::Fitted(kind, size)));
            layers.push(iced::widget::pin(iced::widget::pin(measured).width(ww).height(wh)).x(-(ww + 1000.0)).y(-(wh + 1000.0)).into());
        }
        if let Some(drag) = self.tool_ui.tool_drag {
            layers.push(
                mouse_area(Space::new().width(Fill).height(Fill))
                    .on_move(|v0| Message::ToolWindowFrame(ToolWindowFrameMsg::DragMove(v0)))
                    .on_release(Message::ToolWindowFrame(ToolWindowFrameMsg::DragRelease))
                    .interaction(match drag.resizing.map(resize_sides) {
                        None => iced::mouse::Interaction::Grabbing,
                        Some((true, _, true, _) | (_, true, _, true)) => {
                            iced::mouse::Interaction::ResizingDiagonallyDown
                        }
                        Some((true, _, _, true) | (_, true, true, _)) => {
                            iced::mouse::Interaction::ResizingDiagonallyUp
                        }
                        Some((true, _, _, _) | (_, true, _, _)) => {
                            iced::mouse::Interaction::ResizingHorizontally
                        }
                        Some(_) => iced::mouse::Interaction::ResizingVertically,
                    })
                    .into(),
            );
        }
        // Also a stack without any dialog, so one that opens or closes leaves
        // the scroll positions of the window under it alone.
        iced::widget::Stack::with_children(layers)
            .width(Fill)
            .height(Fill)
            .into()
    }

    /// Bring tool `kind`'s window of its own to the front and give it the
    /// focus. `None` when it has no such window.
    pub(crate) fn raise_tool_window(&self, kind: ModalKind) -> Option<Task<Message>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.windows.os_windows
                .iter()
                .find(|window| window.content == Detached::Tool(kind))
                .map(|window| come_forward(window.id))
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = kind;
            None
        }
    }

    /// Raise tool `kind` to the front.
    pub(crate) fn raise_tool(&mut self, kind: ModalKind) -> Task<Message> {
        if let Some(index) = self.tool_ui.tool_windows.iter().position(|tool| tool.kind == kind) {
            let tool = self.tool_ui.tool_windows.remove(index);
            self.tool_ui.tool_windows.push(tool);
        }
        self.raise_tool_window(kind).unwrap_or_else(Task::none)
    }
}

/// A press on what a blocking plugin dialog covers brings the dialog forward.
fn raise_plugin_dialog() -> Message {
    Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(ModalKind::PluginDialog))
}

/// `content` of dialog `kind` in a container with the dialog's focus id, so
/// Tab steps through its text fields (see `ui::modal::dialog_focus_step`).
pub(crate) fn focus_scope<'a>(
    kind: ModalKind,
    content: Element<'a, Message>,
) -> Element<'a, Message> {
    iced::widget::container(content)
        .id(crate::ui::modal::dialog_focus_id(kind))
        .into()
}

// ── Windows of their own (desktop) ──────────────────────────────────────────

#[cfg(not(target_arch = "wasm32"))]
impl OpenCADStudio {
    /// The window of its own a dialog opening now was opened from. The main
    /// window counts as none: nothing can come between it and its dialog.
    fn dialog_opener(&self) -> Option<iced::window::Id> {
        let focused = self.windows.focused_window?;
        let window = self.windows.os_windows.iter().find(|w| w.id == focused)?;
        match window.content {
            // A dialog that gave way to this one (Layer States to its
            // editor): the new one returns to where that one would have.
            Detached::Tool(kind) if !self.tool_open(kind) => window.opener,
            _ => Some(focused),
        }
    }

    /// Dialog window `id`, open already, was opened again: from now on it is
    /// of the window that was done from.
    fn follow_opener(&mut self, id: iced::window::Id) {
        let opener = self.dialog_opener();
        // From the window itself, or from one that came from it: a window is
        // never in front of what it stands on.
        let mut above = opener;
        for _ in 0..=self.windows.os_windows.len() {
            if above == Some(id) {
                return;
            }
            let of = self.windows.os_windows.iter().find(|w| Some(w.id) == above);
            above = of.and_then(|w| w.opener);
        }
        if let Some(window) = self.windows.os_windows.iter_mut().find(|w| w.id == id) {
            window.opener = opener;
        }
    }

    /// The window a dialog opened from `opener` stands in front of. Windows
    /// closes an owned window with its owner, so there it is always the main
    /// window; the dialog is raised over its opener instead.
    fn owner_of(&self, opener: Option<iced::window::Id>) -> Option<iced::window::Id> {
        let there = |id: &iced::window::Id| self.windows.os_windows.iter().any(|w| w.id == *id);
        opener
            .filter(|_| !cfg!(target_os = "windows"))
            .filter(there)
            .or(self.windows.main_window)
    }

    /// The windows `closing` go: a dialog opened from one of them stays, in
    /// front of what that one was in front of.
    fn hand_over_dialogs(&mut self, closing: &[OsWindow]) -> Task<Message> {
        let mut left = Vec::new();
        for gone in closing {
            for window in &mut self.windows.os_windows {
                if window.opener == Some(gone.id) {
                    window.opener = gone.opener;
                    left.push((window.id, gone.opener));
                }
            }
        }
        Task::batch(
            left.into_iter()
                .map(|(id, opener)| own_window(id, self.owner_of(opener))),
        )
    }

    /// Dialog window `window` is closing: the focus goes back to the window
    /// it was opened from. A dialog closed while the user works elsewhere
    /// takes nothing with it.
    fn focus_opener(&self, window: &OsWindow) -> Task<Message> {
        match window.opener {
            Some(opener)
                if self.windows.focused_window == Some(window.id)
                    && self.windows.os_windows.iter().any(|w| w.id == opener) =>
            {
                iced::window::gain_focus(opener)
            }
            _ => Task::none(),
        }
    }

    /// Move dock pallet `id` into a window of its own.
    pub(crate) fn detach_panel(&mut self, id: crate::ui::dock::PanelId) -> Task<Message> {
        // Android has one window: the pallet stays in it.
        if cfg!(target_os = "android") {
            return Task::none();
        }
        // A pallet floating short in the main window still opens a window
        // tall enough to work in.
        let (w, h) = self
            .dock_ui.dock
            .float_rect(id)
            .map(|f| (f.w, f.h))
            .unwrap_or_else(|| self.dock_float_size(id));
        let h = h.max(PALLET_WINDOW_MIN_H);
        let placement = self
            .dock_ui.dock
            .detached
            .get(&id)
            .copied()
            .filter(WindowPlacement::is_usable)
            .or_else(|| {
                self.dock_ui.dock
                    .tool_windows
                    .get(&pallet_key(id))
                    .copied()
                    .filter(WindowPlacement::is_usable)
            })
            .unwrap_or(WindowPlacement {
                x: f32::NAN,
                y: f32::NAN,
                w: w + crate::ui::dock::DOCK_FLOAT_BAR_W,
                h,
            });
        self.dock_ui.dock.separate(id, placement);
        self.dock_ui.dock_float_menu = None;
        self.save_config();
        Task::none()
    }

    /// Dock pallet `id` dragged out past the main window's edge: it opens
    /// in a window of its own with its top-left corner at `at` (physical
    /// px), at the size it last had as a window. The drag goes on: the
    /// window gets the focus once it is released.
    pub(crate) fn detach_panel_at(&mut self, id: crate::ui::dock::PanelId, at: Point) {
        let _ = self.detach_panel(id);
        if let Some(placement) = self.dock_ui.dock.detached.get_mut(&id) {
            placement.x = at.x;
            placement.y = at.y;
        }
    }

    /// A double-click on a pallet window's title bar, or its menu's Float in
    /// main window: it floats over the middle of the main window again.
    pub(crate) fn return_os_window(&mut self, id: iced::window::Id) -> Task<Message> {
        let Some(window) = self
            .windows.os_windows
            .iter()
            .find(|window| window.id == id)
            .copied()
        else {
            return Task::none();
        };
        let Detached::Panel(panel) = window.content else {
            if let Detached::Document(tab_id) = window.content {
                return self.reattach_tab(tab_id, None);
            }
            return Task::none();
        };
        self.dock_ui.dock.detached.remove(&panel);
        self.dock_ui.dock_drag = None;
        self.dock_ui.dock_window_menu = None;
        let (ww, wh) = self.dock_workspace_size();
        let (w, h) = pallet_size_in_main(window.placement);
        let (x, y) = (((ww - w) * 0.5).max(0.0), ((wh - h) * 0.5).max(0.0));
        self.dock_ui.dock
            .float(crate::ui::dock::FloatPanel::new(panel, x, y, w, h));
        self.dock_ui.dock.raise_float(panel);
        self.windows.os_windows.retain(|window| window.id != id);
        let dialogs = self.hand_over_dialogs(&[window]);
        self.save_config();
        Task::batch([iced::window::close(id), dialogs, self.focus_main_window()])
    }

    /// Give the main window the focus (a pallet came back into it).
    pub(crate) fn focus_main_window(&self) -> Task<Message> {
        self.windows.main_window
            .map(iced::window::gain_focus)
            .unwrap_or_else(Task::none)
    }

    /// The window manager's close button on a window of its own: a tool
    /// closes (its next open comes back in a window), a pallet hides.
    pub(crate) fn os_window_close_requested(&mut self, id: iced::window::Id) -> Task<Message> {
        let Some(window) = self
            .windows.os_windows
            .iter()
            .find(|window| window.id == id)
            .copied()
        else {
            return iced::window::close(id);
        };
        let task = match window.content {
            Detached::Tool(kind) => {
                // A modal dialog is up: that one is answered first.
                if !self.enter_tool(kind) && self.tool_open(kind) {
                    return Task::none();
                }
                let task = self.update(Message::CloseModal);
                // It asks something first (changes not applied): its window
                // stays as it is.
                if self.active_modal == Some(kind) {
                    return task;
                }
                task
            }
            Detached::Panel(panel) => self.dock_set_open(panel, false),
            Detached::Document(tab_id) => {
                // Closing a detached document window runs the normal tab-close
                // flow (which prompts to save if dirty). `reconcile_os_windows`
                // closes the OS window once the tab is actually removed.
                return self.update(Message::Tab(crate::ui::messages::TabMsg::Close(tab_id)));
            }
        };
        let back = self.focus_opener(&window);
        self.windows.os_windows.retain(|window| window.id != id);
        let dialogs = self.hand_over_dialogs(&[window]);
        self.save_config();
        Task::batch([task, iced::window::close(id), dialogs, back])
    }

    /// Esc or Enter in a window of its own: its dialog answers it, as it
    /// answered them while modal.
    pub(crate) fn os_window_key(&mut self, id: iced::window::Id, key: String) -> Task<Message> {
        match window_content(&self.windows.os_windows, id) {
            // A dialog's window takes its own keys only: Ctrl+A or F2 there
            // must not reach the drawing's shortcuts.
            Some(Detached::Tool(_)) if matches!(key.as_str(), "CTRL+A" | "F2") => Task::none(),
            Some(Detached::Tool(kind)) => {
                self.on_tool_window_msg(kind, Message::Shortcut(ShortcutMsg::Pressed(key)))
            }
            // Esc while the pallet's window is dragged by its title bar puts
            // the window back where the drag began.
            Some(Detached::Panel(_))
                if key == "ESCAPE"
                    && self.dock_ui.dock_drag.and_then(|drag| drag.own_window()) == Some(id) =>
            {
                self.dock_drag_cancel()
            }
            // No drawing takes Tab in a pallet's own window: it always steps
            // through the pallet's fields.
            Some(Detached::Panel(panel)) if matches!(key.as_str(), "TAB" | "SHIFT+TAB") => {
                let forward = key == "TAB";
                if panel == crate::ui::dock::PanelId::Properties {
                    if let Some(task) = self.prop_tab(forward) {
                        return task;
                    }
                }
                self.panel_focus_step(panel, forward)
            }
            Some(Detached::Panel(crate::ui::dock::PanelId::ExternalReferences)) => {
                let arrow = match key.as_str() {
                    "ARROWUP" => self.xref_manager_arrow(crate::ui::messages::ArrowKey::Up),
                    "ARROWDOWN" => self.xref_manager_arrow(crate::ui::messages::ArrowKey::Down),
                    _ => None,
                };
                arrow
                    .or_else(|| self.xref_manager_key(&key))
                    .unwrap_or_else(Task::none)
            }
            // The Files palette in a window of its own: Up and Down in its
            // list, as when it is docked.
            Some(Detached::Panel(crate::ui::dock::PanelId::Files)) => {
                let direction = match key.as_str() {
                    "ARROWUP" => crate::ui::messages::ArrowKey::Up,
                    "ARROWDOWN" => crate::ui::messages::ArrowKey::Down,
                    _ => return Task::none(),
                };
                self.files_palette_arrow(direction)
                    .unwrap_or_else(Task::none)
            }
            // The other panels with a list: Up and Down in it, as docked.
            Some(Detached::Panel(
                panel @ (crate::ui::dock::PanelId::SheetSetManager
                | crate::ui::dock::PanelId::PointCloudManager
                | crate::ui::dock::PanelId::GeometryCleanup
                | crate::ui::dock::PanelId::TraverseEditor
                | crate::ui::dock::PanelId::DesignCenter),
            )) => {
                let direction = match key.as_str() {
                    "ARROWUP" => crate::ui::messages::ArrowKey::Up,
                    "ARROWDOWN" => crate::ui::messages::ArrowKey::Down,
                    _ => return Task::none(),
                };
                self.panel_list_arrow(panel, direction)
                    .unwrap_or_else(Task::none)
            }
            // The Layer manager in a window of its own: its rows' keys, as
            // when it is docked.
            Some(Detached::Panel(crate::ui::dock::PanelId::Layers)) => match key.as_str() {
                "ARROWUP" | "ARROWDOWN" | "SHIFT+ARROWUP" | "SHIFT+ARROWDOWN" => {
                    self.layer_manager_arrow(key.ends_with("DOWN"), key.starts_with("SHIFT"))
                        .unwrap_or_else(Task::none)
                }
                _ => {
                    if key == "ESCAPE" && self.cancel_layer_manager_edit() {
                        return Task::none();
                    }
                    self.layer_manager_key(&key).unwrap_or_else(Task::none)
                }
            },
            _ => Task::none(),
        }
    }

    /// A window of its own went away (closed by us or by the system).
    pub(crate) fn os_window_closed(&mut self, id: iced::window::Id) -> Task<Message> {
        unregister_document_window(id);
        let window = self.windows.os_windows.iter().find(|w| w.id == id).copied();
        let closed_doc = window.and_then(|window| match window.content {
            Detached::Document(tab_id) => Some(tab_id),
            _ => None,
        });
        self.windows.os_windows.retain(|window| window.id != id);
        if let Some(tab_id) = closed_doc {
            self.windows.detached_tabs.remove(&tab_id);
        }
        for tool in &mut self.tool_ui.tool_windows {
            if tool.window == Some(id) {
                tool.window = None;
            }
        }
        self.hand_over_dialogs(window.as_slice())
    }

    pub(crate) fn os_window_resized(&mut self, id: iced::window::Id, w: f32, h: f32) {
        if let Some(window) = self.windows.os_windows.iter_mut().find(|window| window.id == id) {
            // Folded down to its title bar, a pallet's window keeps its size:
            // it opens at that size again. A pallet's window is never
            // narrower than the least width otherwise, so a late report of
            // the fold is no size either.
            if matches!(window.content, Detached::Panel(_))
                && (window.folded || w < WindowPlacement::MIN_W - 0.5)
            {
                return;
            }
            // Minimizing reports the smallest size: the window keeps the
            // size it had.
            let candidate = WindowPlacement { w, h, ..window.placement };
            if !candidate.is_usable() {
                return;
            }
            window.placement.w = w;
            window.placement.h = h;
            let placement = window.placement;
            // A page shown over a dialog sizes the window for itself: the
            // dialog keeps remembering its own size.
            if self.tool_ui.tool_windows.iter().any(|tool| tool.window == Some(id) && tool.page_restore.is_some()) {
                return;
            }
            self.remember_placement(window_content(&self.windows.os_windows, id), placement);
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn resize_save_dialog(&mut self, measured: Size) -> Task<Message> {
        let kind = ModalKind::SaveDialog;
        let Some(window) = self.windows.os_windows.iter_mut()
            .find(|window| window.content == Detached::Tool(kind)) else {
            return Task::none();
        };
        let height = (measured.height.ceil() + window_frame(kind)).max(160.0);
        if (window.placement.h - height).abs() < 0.75 {
            return Task::none();
        }
        window.placement.h = height;
        let min = Size::new(measured.width.ceil() + window_frame(kind), height);
        // Windows retains the original minimum even after a format change.
        iced::window::set_min_size(window.id, Some(min))
            .chain(iced::window::resize(window.id, Size::new(window.placement.w.max(min.width), height)))
    }

    pub(crate) fn os_window_moved(&mut self, id: iced::window::Id, at: Point) {
        // A pallet window the system moves during its drag (Windows).
        self.dock_window_os_moved(id, at);
        if self.windows.main_window == Some(id) {
            // Minimizing parks the window off screen: keep where it was.
            if at.x > -10000.0 && at.y > -10000.0 {
                *MAIN_WINDOW_AT.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
                self.windows.main_window_at = Some(at);
            }
            return;
        }
        if let Some(window) = self.windows.os_windows.iter_mut().find(|window| window.id == id) {
            if window.placing {
                // The window's own move to its place is still to come.
                return;
            }
            // Minimizing parks the window off screen: its place stays.
            let candidate = WindowPlacement {
                x: at.x * window.scale,
                y: at.y * window.scale,
                ..window.placement
            };
            if !candidate.is_usable() {
                return;
            }
            window.placement.x = candidate.x;
            window.placement.y = candidate.y;
            let placement = window.placement;
            self.remember_placement(window_content(&self.windows.os_windows, id), placement);
        }
    }

    /// A window of its own learned the scale of its screen. A window opened at
    /// a remembered place is moved there now: the place is in physical pixels,
    /// and only the window's own scale turns it into the logical position
    /// the system expects (#2621).
    pub(crate) fn os_window_scale(&mut self, id: iced::window::Id, scale: f32) -> Task<Message> {
        let Some(window) = self.windows.os_windows.iter_mut().find(|window| window.id == id) else {
            return Task::none();
        };
        if !(scale.is_finite() && scale > 0.0) {
            return Task::none();
        }
        window.scale = scale;
        if !std::mem::take(&mut window.placing) {
            return Task::none();
        }
        let at = Point::new(window.placement.x / scale, window.placement.y / scale);
        #[cfg(target_os = "windows")]
        if matches!(window.content, Detached::Tool(kind) if !kind.fixed_size()) {
            // A disconnected screen already caused open_window to centre the
            // dialog. Do not send it back to the missing screen here.
            let place = if on_a_screen(window.placement) {
                iced::window::move_to(id, at)
            } else {
                Task::none()
            };
            return place.chain(iced::window::run(id, fit_dialog_to_work_area).discard());
        }
        iced::window::move_to(id, at)
    }

    pub(crate) fn remember_placement(
        &mut self,
        content: Option<Detached>,
        placement: WindowPlacement,
    ) {
        // A minimized window's rectangle is not where it was.
        if !placement.is_usable() {
            return;
        }
        match content {
            Some(Detached::Tool(kind)) => {
                self.dock_ui.dock.tool_windows.insert(tool_key(kind), placement);
            }
            Some(Detached::Panel(panel)) => {
                self.dock_ui.dock.detached.insert(panel, placement);
                // Kept after it comes back, for the next time it is called
                // up as a window.
                self.dock_ui.dock.tool_windows.insert(pallet_key(panel), placement);
            }
            Some(Detached::Document(tab_id)) => {
                if let Some(slot) = self.windows.detached_tabs.get_mut(&tab_id) {
                    *slot = placement;
                }
            }
            None => {}
        }
    }

    /// Open the windows that should be up and close the ones that should not:
    /// a tool asked into a window, a detached pallet that is open; a window
    /// whose tool closed or whose pallet hid or came back into the dock.
    pub(crate) fn reconcile_os_windows(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        // Clean up detached entries for tabs that were closed.
        self.windows
            .detached_tabs
            .retain(|&tab_id, _| self.tabs.iter().any(|tab| tab.id == tab_id && !tab.is_start));
        // Close what lost its reason to be open.
        let stale: Vec<iced::window::Id> = self
            .windows.os_windows
            .iter()
            .filter(|window| match window.content {
                Detached::Tool(kind) => !self
                    .tool_ui.tool_windows
                    .iter()
                    .any(|tool| tool.kind == kind && tool.wants_window),
                Detached::Panel(panel) => {
                    !self.dock_ui.dock.detached.contains_key(&panel) || !self.dock_panel_wanted(panel)
                }
                Detached::Document(tab_id) => {
                    !self.windows.detached_tabs.contains_key(&tab_id)
                        || !self.tabs.iter().any(|tab| tab.id == tab_id)
                }
            })
            .map(|window| window.id)
            .collect();
        let closing: Vec<OsWindow> = self
            .windows.os_windows
            .iter()
            .filter(|window| stale.contains(&window.id))
            .copied()
            .collect();
        for id in stale {
            unregister_document_window(id);
            self.windows.os_windows.retain(|window| window.id != id);
            for tool in &mut self.tool_ui.tool_windows {
                if tool.window == Some(id) {
                    tool.window = None;
                }
            }
            tasks.push(iced::window::close(id));
        }
        tasks.push(self.hand_over_dialogs(&closing));
        // Once all have gone: an opener closing too gets no focus.
        for window in &closing {
            tasks.push(self.focus_opener(window));
        }
        if self.windows.main_window.is_none() {
            return Task::batch(tasks);
        }
        // Open what should be up.
        // A dialog's window opens once its content was measured (off screen,
        // see `with_tool_windows`), at the size it needs.
        type ToWindow = (ModalKind, Size, Vector, Option<iced::window::Id>);
        let tools: Vec<ToWindow> = self
            .tool_ui.tool_windows
            .iter()
            .filter(|tool| tool.wants_window && tool.window.is_none())
            .filter_map(|tool| Some((tool.kind, tool.content_size?, tool.resize, tool.opener)))
            .collect();
        // A dialog's window is never as big as the main window: content that
        // fills what it is given measures the whole main window, and a window
        // that size comes up maximized (#2917), which is then remembered.
        let (main_w, main_h) = self.win_size;
        let known = main_w > 0.0 && main_h > 0.0;
        let fits = |w: f32, h: f32| !known || (w < main_w && h < main_h);
        for (kind, size, resize, opener) in tools {
            // Whole pixels and a little slack: text laid out a fraction
            // narrower than measured wraps a line lower.
            let frame = window_frame(kind);
            let natural_w = size.width.ceil() + frame;
            let natural_h = size.height.ceil() + frame;
            let placement = self
                .dock_ui.dock
                .tool_windows
                .get(&tool_key(kind))
                .copied()
                .filter(|placement| placement.is_usable())
                // A remembered size never makes the dialog smaller than its
                // content needs: one saved before the dialog grew would hide
                // what the dialog has added since (its buttons, a full page).
                // The text editor's windows share one key, and so do all plugin
                // dialogs, so a remembered size belongs to whichever of them was
                // last open (a small dialog opened at a large one's size): they
                // keep only its place. Create Feature Lines is one window for
                // three forms of different sizes (drawn, from objects, from an
                // alignment): each opens at its own size, in the same place;
                // so do the Grading menu's windows, which share one key too.
                .map(|placement| {
                    let shared = kind == ModalKind::MTextDialog
                        || kind == ModalKind::PluginDialog
                        || kind == ModalKind::FeatureLineCreate
                        || kind == ModalKind::Grading
                        || kind.fixed_size();
                    let (w, h) = if shared {
                        (natural_w, natural_h)
                    } else if fills_its_window(kind) {
                        (placement.w, placement.h)
                    } else {
                        (placement.w.max(natural_w), placement.h.max(natural_h))
                    };
                    WindowPlacement { w, h, ..placement }
                })
                // A remembered size as big as the main window or bigger
                // shrinks to just inside it instead of being dropped, which
                // brought a dialog the user had enlarged back at its
                // smallest (#4034).
                .map(|placement| {
                    let cap = |v: f32, main: f32| if !known || v < main { v } else { main * 0.95 };
                    WindowPlacement {
                        w: cap(placement.w, main_w),
                        h: cap(placement.h, main_h),
                        ..placement
                    }
                })
                .unwrap_or_else(|| {
                    let resize = if kind.fixed_size() { Vector::ZERO } else { resize };
                    let w = natural_w + resize.x;
                    let h = natural_h + resize.y;
                    let (w, h) = if fills_its_window(kind) && known {
                        // Laid out to fill whatever it gets: first at the
                        // size it was made for, no bigger than most of the
                        // main window, so its frame and the taskbar leave it
                        // whole on a small screen (#4766).
                        let (w, h) =
                            opening_size(kind).map_or((w, h), |(ow, oh)| (w.max(ow), h.max(oh)));
                        (w.min(main_w * 0.85), h.min(main_h * 0.85))
                    } else if fits(w, h) {
                        (w, h)
                    } else {
                        let cap = |v: f32, main: f32| if v < main { v } else { main * 0.8 };
                        (cap(w, main_w), cap(h, main_h))
                    };
                    WindowPlacement {
                        x: f32::NAN,
                        y: f32::NAN,
                        w,
                        h,
                    }
                });
            // A size remembered from before the least size grows to it.
            let least = least_window_size(kind, placement);
            let placement = WindowPlacement {
                w: placement.w.max(least.width),
                h: placement.h.max(least.height),
                ..placement
            };
            // A dialog without a place of its own, and every prompt (save on
            // exit and the like), comes up over the main window.
            let placement =
                if kind.fixed_size() || !placement.x.is_finite() || !placement.y.is_finite() {
                    centred_over_main(
                        placement,
                        *MAIN_WINDOW_AT.lock().unwrap_or_else(|e| e.into_inner()),
                        self.win_size,
                        crate::ui::icons::scale_factor(),
                    )
                } else {
                    placement
                };
            // A dialog opened from another dialog's window comes up in front
            // of it, not behind the window that was clicked (#2750).
            let (id, open) = open_window(
                placement,
                self.modal_title_for(kind),
                true,
                least,
                false,
                kind != ModalKind::TraverseNotice,
            );
            if let Some(tool) = self.tool_ui.tool_windows.iter_mut().find(|tool| tool.kind == kind) {
                tool.window = Some(id);
            }
            self.windows.os_windows
                .push(OsWindow::new(id, Detached::Tool(kind), placement, opener));
            // Restack once it is open: a window manager that keeps the focus
            // on the window clicked (a pallet's, #4248) maps the dialog under
            // it and sends no focus change that would restack them.
            // Then in front of everything: a dialog opened from another
            // dialog came up behind it (Options' Command Aliases, 1158e), and
            // one opened as a status-bar menu closed left the main window
            // behind other apps (Drafting Settings, Drawing Units).
            let own = own_window(id, self.owner_of(opener))
                .chain(float_os_windows(&self.windows.os_windows, true, Some(id)))
                .chain(bring_forward(self.windows.main_window, id));
            tasks.push(if kind.message_box() { open.chain(own).chain(close_button_only(id)) } else { open.chain(own) });
        }
        let panels: Vec<(crate::ui::dock::PanelId, WindowPlacement)> = self
            .dock_ui.dock
            .detached
            .iter()
            .filter(|(panel, _)| {
                self.dock_panel_wanted(**panel)
                    && !self
                        .windows.os_windows
                        .iter()
                        .any(|window| window.content == Detached::Panel(**panel))
            })
            .map(|(panel, placement)| (*panel, *placement))
            .collect();
        for (panel, mut placement) in panels {
            // A pallet saved minimized opens centred at a workable size.
            if !placement.is_usable() {
                let (w, h) = self.dock_float_size(panel);
                placement = WindowPlacement {
                    x: f32::NAN,
                    y: f32::NAN,
                    w: w + crate::ui::dock::DOCK_FLOAT_BAR_W,
                    h: h.max(PALLET_WINDOW_MIN_H),
                };
            }
            let (id, open) = open_window(placement, panel.title().to_string(), false, LEAST_WINDOW, true, true);
            self.windows.os_windows
                .push(OsWindow::new(id, Detached::Panel(panel), placement, None));
            tasks.push(
                open.chain(own_window(id, self.windows.main_window))
                    .chain(hide_titlebar_buttons(id)),
            );
        }
        // Detached drawing tabs: opened as independent top-level peer windows
        // (Level::Normal, unparented, reusing the single custom title bar).
        let docs: Vec<(u64, WindowPlacement, String)> = self
            .windows
            .detached_tabs
            .iter()
            .filter_map(|(&tab_id, &placement)| {
                let already_open = self
                    .windows
                    .os_windows
                    .iter()
                    .any(|w| w.content == Detached::Document(tab_id));
                if already_open {
                    return None;
                }
                let tab = self.tabs.iter().find(|t| t.id == tab_id && !t.is_start)?;
                let title = if tab.dirty {
                    format!("● {} — OpenCADStudio", tab.tab_display_name())
                } else {
                    format!("{} — OpenCADStudio", tab.tab_display_name())
                };
                Some((tab_id, placement, title))
            })
            .collect();
        for (tab_id, mut placement, title) in docs {
            if !placement.is_usable() {
                placement = WindowPlacement {
                    x: f32::NAN,
                    y: f32::NAN,
                    w: 1080.0,
                    h: 720.0,
                };
            }
            let (id, open) = open_document_window(placement, title);
            register_document_window(id);
            self.windows
                .os_windows
                .push(OsWindow::new(id, Detached::Document(tab_id), placement, None));
            tasks.push(open);
        }
        Task::batch(tasks)
    }

    /// The title of window `id`.
    pub(crate) fn os_window_title(&self, id: iced::window::Id) -> Option<String> {
        let window = self.windows.os_windows.iter().find(|window| window.id == id)?;
        Some(match window.content {
            Detached::Tool(kind) => self.modal_title_for(kind),
            Detached::Panel(panel) => crate::t!(panel.title()).into_owned(),
            Detached::Document(tab_id) => self
                .tabs
                .iter()
                .find(|tab| tab.id == tab_id)
                .map(|tab| {
                    if tab.dirty {
                        format!("● {} — OpenCADStudio", tab.tab_display_name())
                    } else {
                        format!("{} — OpenCADStudio", tab.tab_display_name())
                    }
                })
                .unwrap_or_else(|| "OpenCADStudio".to_string()),
        })
    }

    /// What window `id` shows; `None` for the main window. It is built,
    /// laid out and drawn for the screen it is on, whose scale may not be the
    /// main window's: its 1 px lines are one pixel of that screen.
    pub(crate) fn os_window_view(&self, id: iced::window::Id) -> Option<Element<'_, Message>> {
        let window = self.windows.os_windows.iter().find(|window| window.id == id)?;
        crate::ui::icons::with_window_scale(Some(window.scale), || self.os_window_content(window))
            .map(|content| crate::ui::screen_scale::on_screen(window.scale, content))
    }

    /// `body` under the shade of a blocking plugin dialog, when one is open.
    fn shaded_by_plugin_dialog<'a>(&self, body: Element<'a, Message>) -> Element<'a, Message> {
        let mut layers = vec![body];
        if self.plugin_dialog_blocks() {
            layers.push(crate::ui::modal::shade(raise_plugin_dialog()));
        }
        iced::widget::Stack::with_children(layers).width(Fill).height(Fill).into()
    }

    fn os_window_content<'a>(&'a self, window: &'a OsWindow) -> Option<Element<'a, Message>> {
        let id = window.id;
        let body: Element<'_, Message> = match window.content {
            Detached::Tool(kind) => {
                let tool = self.tool_ui.tool_windows.iter().find(|tool| tool.kind == kind)?;
                // The dialog grows with its window, past its natural size.
                let natural = tool.content_size.unwrap_or(Size::ZERO);
                let frame = window_frame(kind);
                let extra = Vector::new(
                    (window.placement.w - natural.width.ceil() - frame).max(0.0),
                    (window.placement.h - natural.height.ceil() - frame).max(0.0),
                );
                let content = self.modal_content_for(kind, extra)?;
                let content = focus_scope(
                    kind,
                    content.map(move |msg| Message::ToolWindow(kind, Box::new(msg))),
                );
                let body: Element<'_, Message> = container(content)
                    .padding(if frame > 0.0 { WINDOW_PAD } else { 0.0 })
                    .center_x(Fill)
                    .into();
                // Customize's own dialog (Add tool, a title, Manage) over its
                // window; always a stack, so the tree keeps its scroll as one
                // opens.
                let body: Element<'_, Message> = if kind == ModalKind::Cui {
                    let dialog = self
                        .cui_ctx()
                        .and_then(crate::ui::window::cui_editor::dialog_view)
                        .map(|dialog| {
                            dialog.map(|msg| Message::ToolWindow(ModalKind::Cui, Box::new(msg)))
                        })
                        .unwrap_or_else(|| Space::new().width(0).height(0).into());
                    iced::widget::Stack::with_children([body, dialog]).width(Fill).height(Fill).into()
                } else {
                    body
                };
                // The colour picker a dialog opened is drawn over that dialog.
                match self.colors.color_picker.as_ref() {
                    Some(picker)
                        if self.active_modal == Some(kind)
                            && picker.eyedropper_view().is_none() =>
                    {
                        crate::ui::modal::modal(
                            body,
                            crate::t!("Select Color"),
                            picker.view(),
                            Message::ColorWindow(ColorWindowMsg::CloseColorPicker),
                            Vector::ZERO,
                            crate::ui::modal::ModalOptions::NOTICE,
                        )
                    }
                    _ => body,
                }
            }
            Detached::Panel(panel) => {
                let tab = self.tabs.get(self.active_tab)?;
                // The same vertical title bar as a pallet floating in the
                // main window: drag it back in, double-click or right-click.
                let bar = self.pallet_window_bar(id, panel);
                let content: Element<'_, Message> = if window.folded {
                    bar
                } else {
                    // The pallet lays out to the width the window really
                    // gives it: the remembered placement can be wider than
                    // the window (#3019), which hid the table's last columns
                    // with no scroll.
                    let body = iced::widget::responsive(move |size| {
                        // PERF: what a pallet window's rebuild costs (every
                        // update rebuilds every window, pointer moves included).
                        let started = crate::perf::enabled().then(iced::time::Instant::now);
                        let body = self.panel_body(panel, size.width, true, tab);
                        crate::perf_record!(
                            "[perf] os-panel {:?} build={:.2}ms",
                            panel,
                            crate::perf::elapsed_ms(started)
                        );
                        body
                    });
                    row![bar, body].into()
                };
                let content = self.os_window_drag_capture(id, content);
                // Without a system frame, the main window's outline.
                let line = if pallet_window_frameless() {
                    crate::ui::style::kit_metrics::line()
                } else {
                    0.0
                };
                let active = self.windows.focused_window == Some(id);
                let content = crate::ui::title_bar::window_outline(content, line, active);
                // Without a system frame the window's edges are the app's;
                // folded down to its title bar it is not resized.
                let content = crate::ui::title_bar::with_resize_edges_by(
                    content,
                    pallet_window_frameless() && !window.folded,
                    move |dir| Message::Dock(crate::ui::dock::DockMsg::WindowResize(id, dir)),
                );
                // Its title-bar menu over a click catcher; always a stack,
                // so the bar keeps its state (a double-click) as it opens.
                let menu = self
                    .pallet_window_menu(id, panel, window.placement)
                    .unwrap_or_else(|| Space::new().width(0).height(0).into());
                iced::widget::Stack::with_children([content, menu])
                    .width(Fill)
                    .height(Fill)
                    .into()
            }
            Detached::Document(tab_id) => {
                return self
                    .view_detached_document(window, tab_id)
                    .map(|document| self.shaded_by_plugin_dialog(document));
            }
        };
        // A pallet or a drawing in a window of its own waits with the main one.
        // Always a stack, so the scroll positions stay.
        let body: Element<'_, Message> = if matches!(window.content, Detached::Panel(_)) {
            self.shaded_by_plugin_dialog(body)
        } else {
            body
        };
        // A pallet's window on the pallet surface, as a pallet floating in
        // the main window; a dialog's window as before.
        let pallet = matches!(window.content, Detached::Panel(_));
        Some(
            container(body)
                .width(Fill)
                .height(Fill)
                .style(move |theme: &iced::Theme| container::Style {
                    background: Some(iced::Background::Color(if pallet {
                        crate::ui::style::chrome::surface(theme)
                    } else {
                        theme.palette().background.base.color
                    })),
                    ..Default::default()
                })
                .into(),
        )
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl OpenCADStudio {
    /// A pallet's window takes the pointer while one of its column dividers
    /// (the Layer Manager's, Layer Walk's, the External References') is
    /// dragged, as the main window's workspace does for a docked pallet.
    /// Without it the drag only followed the pointer once it was over the
    /// drawing, in the main window's coordinates. Always a mouse area, even
    /// with no drag: iced keeps the pallet's widget state only while the
    /// tree keeps its shape.
    fn os_window_drag_capture<'a>(
        &self,
        window: iced::window::Id,
        body: Element<'a, Message>,
    ) -> Element<'a, Message> {
        use crate::ui::dock::{DockDrag, DockMsg};
        let columns = matches!(
            self.dock_ui.dock_drag,
            Some(DockDrag::LayerColumn(_) | DockDrag::WalkColumn(_))
        );
        let xref = self.xref_ui.xref_col_drag.is_some() || self.xref_ui.xref_split_drag;
        let mut capture = mouse_area(body);
        if columns {
            capture = capture
                .on_move(move |p| Message::Dock(DockMsg::DragMoveIn(window, p)))
                .interaction(iced::mouse::Interaction::ResizingHorizontally);
        }
        if columns || xref {
            capture = capture.on_release(Message::Dock(DockMsg::DragRelease));
        }
        capture.into()
    }
}

/// Whether a pallet's window opens without a system frame, with the app's
/// title bar and edges: everywhere but macOS. There it keeps its frame for
/// the system's resizing, as the main window does, but hides the frame's
/// title and buttons and draws under its title bar (`open_window`,
/// `hide_titlebar_buttons`): it looks the same.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pallet_window_frameless() -> bool {
    !cfg!(target_os = "macos")
}

/// Whether dragging a pallet's window by its title bar can dock it: the
/// app must place the windows itself and know where they are on the screen.
/// Native Wayland tells no window where it is; there the compositor moves
/// the window instead (Dock left / right and Float in main window still
/// work).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn can_drag_dock() -> bool {
    !crate::sys::winit_uses_wayland()
}

/// The size a pallet coming back from its window floats at in the main
/// window: the window less its title bar.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pallet_size_in_main(placement: WindowPlacement) -> (f32, f32) {
    (
        (placement.w - crate::ui::dock::DOCK_FLOAT_BAR_W).max(crate::ui::dock::DOCK_MIN_W),
        placement.h.max(crate::ui::dock::FLOAT_MIN_H),
    )
}

/// The window whose raw pointer motion and release reach the dock as
/// `DockMsg::WindowPointer` / `WindowRelease` (a pallet's window while it is
/// dragged by its title bar). While the button is held the system keeps
/// sending a window its pointer even outside it, which a mouse area does
/// not pass on.
#[cfg(not(target_arch = "wasm32"))]
static POINTER_FEED: std::sync::Mutex<Option<iced::window::Id>> = std::sync::Mutex::new(None);

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn set_pointer_feed(id: Option<iced::window::Id>) {
    *POINTER_FEED.lock().unwrap_or_else(|e| e.into_inner()) = id;
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pointer_feed() -> Option<iced::window::Id> {
    *POINTER_FEED.lock().unwrap_or_else(|e| e.into_inner())
}

/// The least height a pallet's window opens at.
#[cfg(not(target_arch = "wasm32"))]
const PALLET_WINDOW_MIN_H: f32 = 420.0;

/// Padding around a dialog in a window of its own.
#[cfg(not(target_arch = "wasm32"))]
const WINDOW_PAD: f32 = 10.0;

/// Room a dialog's window gets past its measured content.
#[cfg(not(target_arch = "wasm32"))]
const WINDOW_SLACK: f32 = 8.0;

/// A dialog whose page fills whatever window it gets (its lists scroll, its
/// footer stays whole when narrow): its window keeps the size the user left
/// it at, even below the size it measures at (#4766).
#[cfg(not(target_arch = "wasm32"))]
fn fills_its_window(kind: ModalKind) -> bool {
    kind == ModalKind::Cui
}

/// The size a dialog that fills its window opens at the first time, when
/// its content measures smaller: Customize at the size it was made for.
#[cfg(not(target_arch = "wasm32"))]
fn opening_size(kind: ModalKind) -> Option<(f32, f32)> {
    use crate::ui::window::cui_editor::{HEIGHT, WIDTH};
    (kind == ModalKind::Cui).then_some((WIDTH, HEIGHT))
}

/// The smallest a dialog's own window can be made. One that opens at its
/// content's size (`placement`) cannot be made smaller, so its buttons are
/// never clipped (#3241); one that fills its window stops where its pages
/// would lose fields and buttons.
#[cfg(not(target_arch = "wasm32"))]
fn least_window_size(kind: ModalKind, placement: WindowPlacement) -> Size {
    use crate::ui::window::cui_editor as customize;
    if kind.fixed_size() {
        // A question is as tall as its content: no floor that leaves an
        // empty band under its buttons.
        Size::new(placement.w.max(240.0), placement.h.max(80.0))
    } else if fills_its_window(kind) {
        Size::new(customize::LEAST_WIDTH, customize::LEAST_HEIGHT)
    } else {
        LEAST_WINDOW
    }
}

/// The least size of a window with no larger one of its own.
#[cfg(not(target_arch = "wasm32"))]
const LEAST_WINDOW: Size = Size::new(240.0, 160.0);

/// What a dialog's window adds around its content: padding and slack, or
/// nothing for the dialogs that draw their own edge to edge (Customize User
/// Interface, Options, and Find and Replace fill their window).
#[cfg(not(target_arch = "wasm32"))]
fn window_frame(kind: ModalKind) -> f32 {
    match kind {
        ModalKind::Options | ModalKind::Cui | ModalKind::FindReplace => 0.0,
        _ => 2.0 * WINDOW_PAD + WINDOW_SLACK,
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn window_content(windows: &[OsWindow], id: iced::window::Id) -> Option<Detached> {
    windows
        .iter()
        .find(|window| window.id == id)
        .map(|window| window.content)
}

/// Keep the windows of their own above the main window while the app has the
/// focus, the way owned windows behave: a click on the drawing no longer
/// sends an open dialog behind it. Back to normal once another app is in
/// front, so they do not float over it.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn float_os_windows(
    windows: &[OsWindow],
    app_focused: bool,
    focused: Option<iced::window::Id>,
) -> Task<Message> {
    // Owned by the main window there (`own_window`): Windows and Wayland
    // (`xdg_toplevel.set_parent`) keep them above it, and a level change would
    // raise them over other apps and over a file dialog they opened (#3443).
    if cfg!(target_os = "windows") || crate::sys::winit_uses_wayland() {
        return Task::none();
    }
    let level = if app_focused {
        iced::window::Level::AlwaysOnTop
    } else {
        iced::window::Level::Normal
    };
    // Setting a level raises the window, so the order is the stacking order:
    // one after the other (a batch runs them in any order), openers before
    // the dialogs they opened (the order they were opened in), the focused
    // window last. Otherwise a dialog opened from Options could end up
    // behind it (#3170). Dialogs stay above pallets: a window manager that
    // keeps the focus on the pallet a dialog was opened from (the Layer
    // manager's colour picker, #4248) must not raise the pallet over it.
    let mut order: Vec<_> = windows
        .iter()
        // Detached drawing windows are normal peer windows, never forced AlwaysOnTop.
        .filter(|window| !matches!(window.content, Detached::Document(_)))
        .map(|window| {
            let dialog = matches!(window.content, Detached::Tool(_));
            ((dialog, Some(window.id) == focused), window.id)
        })
        .collect();
    order.sort_by_key(|(key, _)| *key);
    order.into_iter().fold(Task::none(), |task, (_, id)| {
        task.chain(iced::window::set_level(id, level))
    })
}

/// Where the main window was last moved to (logical, its top-left corner).
#[cfg(not(target_arch = "wasm32"))]
static MAIN_WINDOW_AT: std::sync::Mutex<Option<Point>> = std::sync::Mutex::new(None);

/// `placement` centred over the main window (`at` = its logical top-left
/// corner, `main` = its logical size, `scale` = its scale factor), so a
/// dialog comes up on the monitor the app is on, not on the primary one
/// (`Position::Centered`). Unchanged while the main window's place is unknown.
#[cfg(not(target_arch = "wasm32"))]
fn centred_over_main(
    placement: WindowPlacement,
    at: Option<Point>,
    main: (f32, f32),
    scale: f32,
) -> WindowPlacement {
    match at {
        Some(at) if main.0 > 0.0 && main.1 > 0.0 => WindowPlacement {
            x: (at.x + ((main.0 - placement.w) / 2.0).max(0.0)) * scale,
            y: (at.y + ((main.1 - placement.h) / 2.0).max(0.0)) * scale,
            ..placement
        },
        _ => placement,
    }
}

/// Make window `id` an owned window of `owner` (Windows): it stays above
/// its owner, goes behind other apps with it and leaves the taskbar to it.
#[cfg(target_os = "windows")]
fn own_window(id: iced::window::Id, owner: Option<iced::window::Id>) -> Task<Message> {
    use iced::window::raw_window_handle::RawWindowHandle;

    fn hwnd(window: &dyn iced::window::Window) -> Option<isize> {
        match window.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }
    let Some(owner) = owner else {
        return Task::none();
    };
    iced::window::run(owner, hwnd)
        .then(move |owner| {
            iced::window::run(id, move |window| {
                if let (Some(owner), Some(own)) = (owner, hwnd(window)) {
                    // SAFETY: both handles are live windows of this process.
                    unsafe {
                        windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                            own as _,
                            windows_sys::Win32::UI::WindowsAndMessaging::GWLP_HWNDPARENT,
                            owner,
                        );
                    }
                }
            })
        })
        .discard()
}

/// Bring window `id`, open already, to the front with the focus.
#[cfg(not(target_arch = "wasm32"))]
fn come_forward(id: iced::window::Id) -> Task<Message> {
    come_forward_on(id, crate::sys::winit_uses_wayland())
}

/// On Wayland winit's `focus_window` does nothing: a window that is open
/// already stayed behind the one it was asked for from (Plugins behind
/// Options). Its attention request asks the compositor to activate the
/// window, which puts it in front where the compositor allows that.
#[cfg(not(target_arch = "wasm32"))]
fn come_forward_on(id: iced::window::Id, wayland: bool) -> Task<Message> {
    let focus = iced::window::gain_focus(id);
    if !wayland {
        return focus;
    }
    let attention = iced::window::UserAttention::Informational;
    focus.chain(iced::window::request_user_attention(id, Some(attention)))
}

/// Brings the app forward with dialog `id` on top (Windows): the main
/// window is restored if it was minimised and put above other apps, then
/// the dialog, which it owns, is raised and focused.
#[cfg(target_os = "windows")]
fn bring_forward(main: Option<iced::window::Id>, id: iced::window::Id) -> Task<Message> {
    use iced::window::raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;
    fn raise(window: &dyn iced::window::Window, restore: bool) {
        let Ok(handle) = window.window_handle() else { return };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
        let hwnd = handle.hwnd.get() as _;
        // SAFETY: `hwnd` is a live window of this process.
        unsafe {
            if restore && wm::IsIconic(hwnd) != 0 {
                wm::ShowWindow(hwnd, wm::SW_RESTORE);
            }
            wm::SetWindowPos(
                hwnd,
                wm::HWND_TOP,
                0,
                0,
                0,
                0,
                wm::SWP_NOMOVE | wm::SWP_NOSIZE | wm::SWP_SHOWWINDOW,
            );
            if !restore {
                wm::SetForegroundWindow(hwnd);
            }
        }
    }
    let main = match main {
        Some(main) => iced::window::run(main, |window| raise(window, true)).discard(),
        None => Task::none(),
    };
    main.chain(iced::window::run(id, |window| raise(window, false)).discard())
        .chain(iced::window::gain_focus(id))
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
fn bring_forward(_: Option<iced::window::Id>, id: iced::window::Id) -> Task<Message> {
    iced::window::gain_focus(id)
}

/// A message box's frame keeps only its close button (Windows): no
/// minimize or maximize, as the system's message boxes.
#[cfg(target_os = "windows")]
fn close_button_only(id: iced::window::Id) -> Task<Message> {
    use iced::window::raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;
    iced::window::run(id, |window| {
        let Ok(handle) = window.window_handle() else { return };
        let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
        let hwnd = handle.hwnd.get() as _;
        // SAFETY: `hwnd` is a live window of this process.
        unsafe {
            let style = wm::GetWindowLongPtrW(hwnd, wm::GWL_STYLE);
            wm::SetWindowLongPtrW(hwnd, wm::GWL_STYLE, style & !((wm::WS_MINIMIZEBOX | wm::WS_MAXIMIZEBOX) as isize));
            wm::SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                wm::SWP_NOMOVE | wm::SWP_NOSIZE | wm::SWP_NOZORDER | wm::SWP_NOACTIVATE | wm::SWP_FRAMECHANGED,
            );
        }
    })
    .discard()
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
fn close_button_only(_id: iced::window::Id) -> Task<Message> {
    Task::none()
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
fn own_window(id: iced::window::Id, owner: Option<iced::window::Id>) -> Task<Message> {
    if crate::sys::winit_uses_wayland() {
        iced::window::set_parent(id, owner)
    } else {
        Task::none()
    }
}

/// macOS: hide the close, minimize and zoom buttons of pallet window `id`.
/// Its own title bar has a close button, and the system's would sit over
/// it. (winit can do this at creation, `with_titlebar_buttons_hidden`, but
/// iced's settings do not pass it on.)
#[cfg(target_os = "macos")]
fn hide_titlebar_buttons(id: iced::window::Id) -> Task<Message> {
    use iced::window::raw_window_handle::RawWindowHandle;
    use objc2_app_kit::{NSView, NSWindowButton};
    iced::window::run(id, |window| {
        let Ok(handle) = window.window_handle() else {
            return;
        };
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return;
        };
        // SAFETY: the handle's view is this live window's content view, and
        // window tasks run on the main thread.
        let view: &NSView = unsafe { handle.ns_view.cast::<NSView>().as_ref() };
        let Some(ns_window) = view.window() else {
            return;
        };
        for button in [
            NSWindowButton::NSWindowCloseButton,
            NSWindowButton::NSWindowMiniaturizeButton,
            NSWindowButton::NSWindowZoomButton,
        ] {
            if let Some(button) = ns_window.standardWindowButton(button) {
                button.setHidden(true);
            }
        }
    })
    .discard()
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "macos")))]
fn hide_titlebar_buttons(_id: iced::window::Id) -> Task<Message> {
    Task::none()
}

/// Keep as much of the requested span and position as the work area allows.
/// All coordinates are physical pixels, including the native frame.
#[cfg(any(target_os = "windows", test))]
fn fit_dialog_axis(start: i32, size: i32, low: i32, high: i32) -> (i32, i32) {
    let size = size.min(high - low);
    (start.clamp(low, high - size), size)
}

/// Measure after the move so the frame includes the destination monitor's
/// DPI-dependent borders and caption. A plugin dialog can share its origin
/// with a much shorter one. Capping the outer height gives the scrolling
/// body its available space while leaving the action buttons visible.
#[cfg(target_os = "windows")]
fn fit_dialog_to_work_area(window: &dyn iced::window::Window) {
    use iced::window::raw_window_handle::RawWindowHandle;
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
    use windows_sys::Win32::UI::WindowsAndMessaging as wm;

    let Ok(handle) = window.window_handle() else { return };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else { return };
    let hwnd = handle.hwnd.get() as _;
    let mut rect = RECT::default();
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: hwnd belongs to this live window, and the query buffers are
    // valid for each synchronous call.
    unsafe {
        if wm::GetWindowRect(hwnd, &mut rect) == 0 || wm::IsIconic(hwnd) != 0 || wm::IsZoomed(hwnd) != 0 {
            return;
        }
        // On stacked monitors a taller dialog may extend mostly onto the
        // next screen. Keep it on the one that holds its title bar.
        let top = RECT { bottom: rect.top + 1, ..rect };
        let monitor = MonitorFromRect(&top, MONITOR_DEFAULTTONEAREST);
        if GetMonitorInfoW(monitor, &mut info) == 0 {
            return;
        }
    }
    let work = info.rcWork;
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    let (x, width) = fit_dialog_axis(rect.left, w, work.left, work.right);
    let (y, height) = fit_dialog_axis(rect.top, h, work.top, work.bottom);
    if (x, y, width, height) != (rect.left, rect.top, w, h) {
        // SAFETY: reposition only this window, preserving focus and stacking.
        unsafe {
            wm::SetWindowPos(
                hwnd, std::ptr::null_mut(), x, y, width, height,
                wm::SWP_NOACTIVATE | wm::SWP_NOZORDER,
            );
        }
    }
}

/// Whether some screen still shows the top of a window placed at
/// `placement`: one left on a screen since disconnected opens centred
/// instead of out of reach (#4863). Elsewhere the window manager keeps a
/// window on a screen itself.
#[cfg(target_os = "windows")]
pub(super) fn on_a_screen(placement: WindowPlacement) -> bool {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{MonitorFromRect, MONITOR_DEFAULTTONULL};
    let scale = crate::ui::icons::scale_factor();
    // The title bar's strip, in physical pixels like the placement.
    let rect = RECT {
        left: placement.x as i32,
        top: placement.y as i32,
        right: (placement.x + placement.w.max(240.0) * scale) as i32,
        bottom: (placement.y + 32.0 * scale) as i32,
    };
    // SAFETY: a plain query with a rectangle on the stack.
    !unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) }.is_null()
}

#[cfg(all(not(target_arch = "wasm32"), not(target_os = "windows")))]
pub(super) fn on_a_screen(_placement: WindowPlacement) -> bool {
    true
}

/// Open a window of its own at `placement` (centred when it has no place).
#[cfg(not(target_arch = "wasm32"))]
fn open_window(
    placement: WindowPlacement,
    _title: String,
    focus: bool,
    least: Size,
    own_title_bar: bool,
    resizable: bool,
) -> (iced::window::Id, Task<Message>) {
    // The main window's scale is the best guess before the window exists;
    // `os_window_scale` puts it right once it knows its own.
    let position = if placement.x.is_finite() && placement.y.is_finite() && on_a_screen(placement) {
        let scale = crate::ui::icons::scale_factor();
        iced::window::Position::Specific(Point::new(placement.x / scale, placement.y / scale))
    } else {
        iced::window::Position::Centered
    };
    let (id, open) = iced::window::open(iced::window::Settings {
        size: Size::new(placement.w.max(least.width), placement.h.max(least.height)),
        position,
        // Not a fixed size: where a question's content measured short of what
        // it draws, making it larger keeps its buttons reachable (#3557).
        min_size: Some(least),
        resizable,
        // A pallet's window draws its own title bar (see
        // `pallet_window_frameless`).
        decorations: !(own_title_bar && pallet_window_frameless()),
        exit_on_close_request: false,
        // Opened from the app, which has the focus: above the main window.
        // Windows and Wayland: an owned/parented window instead (`own_window`).
        level: if cfg!(target_os = "windows") || crate::sys::winit_uses_wayland() {
            iced::window::Level::Normal
        } else {
            iced::window::Level::AlwaysOnTop
        },
        icon: super::helpers::build_window_icon()
            .and_then(|rgba| iced::window::icon::from_rgba(rgba, 32, 32).ok()),
        // The same app id as the main window: the dock groups them and shows
        // the app's icon.
        #[cfg(target_os = "linux")]
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: crate::io::file_association::APP_ID.to_string(),
            ..Default::default()
        },
        // macOS: the pallet's own title bar where the frame's was, as the
        // main window draws its own (its buttons go in `hide_titlebar_buttons`).
        #[cfg(target_os = "macos")]
        platform_specific: iced::window::settings::PlatformSpecific {
            title_hidden: own_title_bar,
            titlebar_transparent: own_title_bar,
            fullsize_content_view: own_title_bar,
        },
        ..iced::window::Settings::default()
    });
    let open = if focus {
        open.then(iced::window::gain_focus)
    } else {
        open.map(|_| Message::Noop)
    };
    (id, open)
}

/// Open an independent peer window for a detached drawing tab.
#[cfg(not(target_arch = "wasm32"))]
fn open_document_window(
    placement: WindowPlacement,
    _title: String,
) -> (iced::window::Id, Task<Message>) {
    let position = if placement.x.is_finite() && placement.y.is_finite() {
        let scale = crate::ui::icons::scale_factor();
        iced::window::Position::Specific(Point::new(placement.x / scale, placement.y / scale))
    } else {
        iced::window::Position::Default
    };
    let (id, open) = iced::window::open(iced::window::Settings {
        size: Size::new(placement.w.max(480.0), placement.h.max(320.0)),
        position,
        min_size: Some(Size::new(480.0, 320.0)),
        resizable: true,
        decorations: !crate::ui::title_bar::frameless(),
        exit_on_close_request: false,
        level: iced::window::Level::Normal,
        icon: super::helpers::build_window_icon()
            .and_then(|rgba| iced::window::icon::from_rgba(rgba, 32, 32).ok()),
        #[cfg(target_os = "linux")]
        platform_specific: iced::window::settings::PlatformSpecific {
            application_id: crate::io::file_association::APP_ID.to_string(),
            ..Default::default()
        },
        #[cfg(target_os = "macos")]
        platform_specific: iced::window::settings::PlatformSpecific {
            title_hidden: crate::ui::title_bar::drawn(),
            titlebar_transparent: crate::ui::title_bar::drawn(),
            fullsize_content_view: crate::ui::title_bar::drawn(),
        },
        ..iced::window::Settings::default()
    });
    let open = open.then(iced::window::gain_focus);
    (id, open)
}

// ── Detached drawing tab management ────────────────────────────────────────

/// MIME type used for Wayland drag-and-drop of detached drawing tabs.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const TAB_DRAG_MIME: &str = "application/x-opencadstudio-tab";

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn encode_tab_drag(tab_id: u64) -> Vec<u8> {
    tab_id.to_le_bytes().to_vec()
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn decode_tab_drag(data: &[u8]) -> Option<u64> {
    data.try_into().ok().map(u64::from_le_bytes)
}

#[cfg(not(target_arch = "wasm32"))]
impl OpenCADStudio {
    pub(crate) fn is_tab_detached(&self, tab_id: u64) -> bool {
        self.windows.detached_tabs.contains_key(&tab_id)
    }

    pub(crate) fn is_tab_detached_idx(&self, idx: usize) -> bool {
        self.tabs
            .get(idx)
            .is_some_and(|tab| self.is_tab_detached(tab.id))
    }

    pub(crate) fn doc_window_id(&self, tab_id: u64) -> Option<iced::window::Id> {
        self.windows
            .os_windows
            .iter()
            .find(|w| w.content == Detached::Document(tab_id))
            .map(|w| w.id)
    }

    pub(crate) fn doc_window_tab_id(&self, id: iced::window::Id) -> Option<u64> {
        self.windows.os_windows.iter().find_map(|w| match w.content {
            Detached::Document(tab_id) if w.id == id => Some(tab_id),
            _ => None,
        })
    }

    /// Index of the tab rendered inside the main window's canvas.
    pub(crate) fn main_window_tab_index(&self) -> usize {
        if !self.is_tab_detached_idx(self.active_tab) {
            return self.active_tab;
        }
        if let Some(id) = self.windows.main_window_tab_id {
            if let Some(idx) = self
                .tabs
                .iter()
                .position(|tab| tab.id == id && !self.is_tab_detached(tab.id))
            {
                return idx;
            }
        }
        if let Some(idx) = self
            .tabs
            .iter()
            .position(|tab| !tab.is_start && !self.is_tab_detached(tab.id))
        {
            return idx;
        }
        if let Some(idx) = self.tabs.iter().position(|tab| tab.is_start) {
            return idx;
        }
        self.active_tab.min(self.tabs.len().saturating_sub(1))
    }

    /// Detaches drawing tab `tab_id` into its own top-level peer OS window.
    pub(crate) fn detach_tab(&mut self, tab_id: u64, at: Option<Point>) -> Task<Message> {
        let Some(idx) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            return Task::none();
        };
        if self.tabs[idx].is_start {
            return Task::none();
        }
        if self.is_tab_detached(tab_id) {
            return self
                .doc_window_id(tab_id)
                .map(iced::window::gain_focus)
                .unwrap_or_else(Task::none);
        }
        let scale = crate::ui::icons::scale_factor();
        let (x, y) = match at {
            Some(p) if p.x.is_finite() && p.y.is_finite() => (p.x * scale, p.y * scale),
            _ => (f32::NAN, f32::NAN),
        };
        let (mw, mh) = self.win_size;
        let w = if mw > 600.0 {
            (mw * 0.72).clamp(640.0, 1400.0)
        } else {
            1080.0
        };
        let h = if mh > 480.0 {
            (mh * 0.78).clamp(480.0, 960.0)
        } else {
            720.0
        };
        self.windows
            .detached_tabs
            .insert(tab_id, WindowPlacement { x, y, w, h });

        if self.windows.main_window_tab_id == Some(tab_id)
            || (self.active_tab == idx && self.windows.main_window_tab_id.is_none())
        {
            let fallback = self
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| !t.is_start && !self.is_tab_detached(t.id))
                .min_by_key(|(i, _)| i.abs_diff(idx))
                .map(|(_, t)| t.id)
                .or_else(|| self.tabs.iter().find(|t| t.is_start).map(|t| t.id));
            self.windows.main_window_tab_id = fallback;
        }
        self.doc_tabs_ui.hovered_doc_tab = None;
        self.doc_tabs_ui.doc_tab_layouts = None;
        let focus_task = self.activate_tab_focus(idx);
        let open_task = self.reconcile_os_windows();
        Task::batch([focus_task, open_task])
    }

    /// Wayland (`xdg-toplevel-drag-v1`): detach drawing tab `tab_id` into its
    /// own peer window and immediately attach that window to a platform drag.
    pub(crate) fn start_wayland_tab_tear_out(
        &mut self,
        tab_id: u64,
        grab_offset: Point,
    ) -> Task<Message> {
        let Some(main_window) = self.windows.main_window else {
            return self.detach_tab(tab_id, None);
        };
        let open_task = self.detach_tab(tab_id, None);
        let Some(doc_win) = self.doc_window_id(tab_id) else {
            return open_task;
        };
        self.windows.wayland_active_drag_tab = Some(tab_id);
        let offset = Vector::new(grab_offset.x.max(24.0), grab_offset.y.clamp(8.0, 24.0));
        open_task.chain(
            iced::window::start_drag(
                main_window,
                iced::window::Drag {
                    mime: TAB_DRAG_MIME.to_string(),
                    data: encode_tab_drag(tab_id),
                    icon: None,
                    toplevel: Some((doc_win, offset)),
                },
            )
            .map(|outcome| Message::Window(crate::ui::messages::WindowMsg::DragFinished(outcome))),
        )
    }

    /// Wayland (`xdg-toplevel-drag-v1`): drag an already-detached drawing
    /// window so moving/snapping AND dropping back onto the main tab bar work
    /// in one gesture.
    pub(crate) fn start_wayland_doc_window_drag(&mut self, tab_id: u64) -> Task<Message> {
        let Some(doc_win) = self.doc_window_id(tab_id) else {
            return Task::none();
        };
        self.windows.wayland_active_drag_tab = Some(tab_id);
        iced::window::start_drag(
            doc_win,
            iced::window::Drag {
                mime: TAB_DRAG_MIME.to_string(),
                data: encode_tab_drag(tab_id),
                icon: None,
                toplevel: Some((doc_win, Vector::new(140.0, 14.0))),
            },
        )
        .map(|outcome| Message::Window(crate::ui::messages::WindowMsg::DragFinished(outcome)))
    }

    /// Hit-tests `pos` (main-window logical coordinates) against the main
    /// window's drawing tab bar. Returns `Some(insert_before)` when inside the
    /// drop zone, or `None` outside.
    pub(crate) fn tab_bar_drop_slot_at(&self, pos: Point) -> Option<Option<usize>> {
        let mut bar_top = f32::INFINITY;
        let mut bar_bottom = f32::NEG_INFINITY;
        let mut tabs_with_bounds: Vec<(usize, iced::Rectangle)> = Vec::new();
        for (idx, tab) in self.tabs.iter().enumerate() {
            if tab.is_start || self.is_tab_detached(tab.id) {
                continue;
            }
            if let Some(b) = crate::ui::wrap_bar::doc_tab_on_screen(idx) {
                bar_top = bar_top.min(b.y);
                bar_bottom = bar_bottom.max(b.y + b.height);
                tabs_with_bounds.push((idx, b));
            }
        }
        if let Some(menu_b) = crate::ui::wrap_bar::dropdown_bounds("DOC_TAB_MENU") {
            bar_top = bar_top.min(menu_b.y);
            bar_bottom = bar_bottom.max(menu_b.y + menu_b.height);
        }
        let in_band = if bar_top.is_finite() && bar_bottom.is_finite() {
            pos.y >= (bar_top - 24.0).max(0.0) && pos.y <= bar_bottom + 42.0
        } else {
            pos.y <= 180.0
        };
        if !in_band {
            return None;
        }
        tabs_with_bounds.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        for (idx, b) in &tabs_with_bounds {
            if pos.x < b.x + b.width * 0.5 {
                return Some(Some(*idx));
            }
        }
        Some(None)
    }

    /// Re-attaches detached drawing tab `tab_id` back into the main window's tab bar.
    pub(crate) fn reattach_tab(
        &mut self,
        tab_id: u64,
        insert_before: Option<usize>,
    ) -> Task<Message> {
        let Some(from_idx) = self.tabs.iter().position(|tab| tab.id == tab_id) else {
            self.windows.detached_tabs.remove(&tab_id);
            return self.reconcile_os_windows();
        };
        self.windows.detached_tabs.remove(&tab_id);
        self.windows.tab_bar_drop_hover = None;
        self.windows.wayland_active_drag_tab = None;
        if let Some(target_idx) = insert_before {
            if target_idx < self.tabs.len()
                && target_idx != from_idx
                && !self.tabs[target_idx].is_start
            {
                let moved = self.tabs.remove(from_idx);
                let insertion = if from_idx < target_idx {
                    target_idx - 1
                } else {
                    target_idx
                };
                self.tabs.insert(insertion.min(self.tabs.len()), moved);
            }
        }
        let new_idx = self
            .tabs
            .iter()
            .position(|tab| tab.id == tab_id)
            .unwrap_or(0);
        self.windows.main_window_tab_id = Some(tab_id);
        let switch = self.update(Message::Tab(crate::ui::messages::TabMsg::Switch(new_idx)));
        let reconcile = self.reconcile_os_windows();
        Task::batch([switch, reconcile, self.focus_main_window()])
    }

    /// Switches `active_tab` to `idx` (syncing Ribbon, Properties, Layers, sysvars)
    /// without altering which tab the main window displays when `idx` is detached.
    pub(crate) fn activate_tab_focus(&mut self, idx: usize) -> Task<Message> {
        if idx >= self.tabs.len() {
            return Task::none();
        }
        if !self.is_tab_detached_idx(self.active_tab) && self.is_tab_detached_idx(idx) {
            self.windows.main_window_tab_id = Some(self.tabs[self.active_tab].id);
        } else if !self.is_tab_detached_idx(idx) {
            self.windows.main_window_tab_id = Some(self.tabs[idx].id);
        }
        if idx == self.active_tab {
            return Task::none();
        }
        self.clear_command_line_drag_state();
        self.update(Message::Tab(crate::ui::messages::TabMsg::Switch(idx)))
    }
}

impl OpenCADStudio {
    /// True when the main window owns the command line overlay (either because
    /// the option to follow detached tabs is off, or because `active_tab` is
    /// hosted in the main window).
    pub(crate) fn main_window_hosts_command_line(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        {
            !self.prefs.command_line_follow_active_tab
                || !self.is_tab_detached_idx(self.active_tab)
        }
        #[cfg(target_arch = "wasm32")]
        {
            true
        }
    }

    /// Tab index of the viewport that currently displays the command line.
    pub(crate) fn command_line_host_tab_index(&self) -> usize {
        if self.main_window_hosts_command_line() {
            self.main_window_tab_index()
        } else {
            self.active_tab
        }
    }

    /// Logical height of the window currently hosting the command line.
    pub(crate) fn active_command_line_host_height(&self) -> f32 {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.main_window_hosts_command_line() {
            if let Some(tab) = self.tabs.get(self.active_tab) {
                if let Some(win) = self
                    .windows
                    .os_windows
                    .iter()
                    .find(|w| w.content == Detached::Document(tab.id))
                {
                    return win.placement.h.max(240.0);
                }
            }
        }
        self.win_size.1
    }

    /// Cancels any in-progress command-line move or resize drag.
    pub(crate) fn clear_command_line_drag_state(&mut self) {
        self.command_line_ui.command_line_moving = false;
        self.command_line_ui.command_line_width_resizing = false;
        self.command_line_ui.command_history_resizing = false;
        self.command_line_ui.command_history_drag_last = None;
    }
}

#[cfg(target_arch = "wasm32")]
impl OpenCADStudio {
    pub(crate) fn main_window_tab_index(&self) -> usize {
        self.active_tab
    }
}

#[cfg(test)]
pub(in crate::app) mod tests;

#[cfg(test)]
mod resize_tests;
