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

/// A tool frame being dragged or resized.
#[derive(Debug, Clone, Copy)]
pub(crate) struct ToolDrag {
    pub kind: ModalKind,
    pub resizing: bool,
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
            return iced::window::resize(window.id, target);
        }
        #[allow(unreachable_code)]
        {
            let _ = (kind, page);
            Task::none()
        }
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
            let target = Size::new(size.width.ceil() + frame, size.height.ceil() + frame);
            window.placement.w = target.width;
            window.placement.h = target.height;
            return iced::window::resize(window.id, target);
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
        self.ribbon.set_qat_layer_width(self.prefs.qat_layer_width);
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
        Task::batch([task, settled, shown])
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

    /// Make parked tool `kind` the active modal for the message about to run.
    /// Refused while a modal dialog (one that is not a tool) is up.
    pub(crate) fn enter_tool(&mut self, kind: ModalKind) -> bool {
        // A tool swapped in earlier in this update and closed since is gone.
        if let Some(focus) = self.tool_ui.tool_focus {
            if self.active_modal != Some(focus) {
                self.tool_ui.tool_windows.retain(|tool| tool.kind != focus);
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
                // Desktop: a dialog opens in a window of its own. Android
                // has one window, so there it stays a frame in it.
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
                self.tool_ui.tool_windows.retain(|tool| tool.kind != kind);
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
            let reconciled = self.reconcile_os_windows();
            match self.tool_ui.tool_window_to_raise.take() {
                Some(id) => Task::batch([reconciled, iced::window::gain_focus(id)]),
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
        match self.windows.keyboard_tool {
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

    /// Bring pallet `id`'s window of its own to the front and give it the
    /// focus. `None` when it has no such window.
    pub(crate) fn raise_pallet_window(
        &self,
        id: crate::ui::dock::PanelId,
    ) -> Option<Task<Message>> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            self.windows.os_windows
                .iter()
                .find(|window| window.content == Detached::Panel(id))
                .map(|window| iced::window::gain_focus(window.id))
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

    pub(crate) fn on_tool_grab(&mut self, kind: ModalKind, resizing: bool) -> Task<Message> {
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
        if resizing {
            // Same rule as a modal's grip: the natural size is the floor, and
            // the centre moves half the growth so the top-left corner stays.
            let nx = (tool.resize.x + dx).max(0.0);
            let ny = (tool.resize.y + dy).max(0.0);
            tool.offset.x += (nx - tool.resize.x) * 0.5;
            tool.offset.y += (ny - tool.resize.y) * 0.5;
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
        for tool in self.tool_ui.tool_windows.iter().filter(|tool| tool.in_canvas()) {
            let kind = tool.kind;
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
                    resize: Message::ToolWindowFrame(ToolWindowFrameMsg::ResizeGrab(kind)),
                    raise: Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(kind)),
                    measured: Box::new(move |size| {
                        Message::ToolWindow(kind, Box::new(Message::Modal(ModalMsg::ContentResized(size))))
                    }),
                },
            ));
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
                    .interaction(if drag.resizing {
                        iced::mouse::Interaction::ResizingDiagonallyDown
                    } else {
                        iced::mouse::Interaction::Grabbing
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
                .map(|window| iced::window::gain_focus(window.id))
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
        Task::none()
    }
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
        self.save_config();
        Task::batch([iced::window::close(id), self.focus_main_window()])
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
                if self.enter_tool(kind) {
                    self.update(Message::CloseModal)
                } else {
                    Task::none()
                }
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
        self.save_config();
        Task::batch([task, iced::window::close(id), back])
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
    pub(crate) fn os_window_closed(&mut self, id: iced::window::Id) {
        unregister_document_window(id);
        let closed_doc = self
            .windows
            .os_windows
            .iter()
            .find(|window| window.id == id)
            .and_then(|window| match window.content {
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
                        // Laid out to fill whatever it gets: no bigger than
                        // most of the main window, so its frame and the
                        // taskbar leave it whole on a small screen (#4766).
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
            let own = own_window(id, self.windows.main_window)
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
                let content = crate::ui::title_bar::window_outline(content, line);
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
                return self.view_detached_document(window, tab_id);
            }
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
    kind == ModalKind::RibbonCustomize
}

/// The smallest a dialog's own window can be made. One that opens at its
/// content's size (`placement`) cannot be made smaller, so its buttons are
/// never clipped (#3241); one that fills its window stops where its pages
/// would lose fields and buttons.
#[cfg(not(target_arch = "wasm32"))]
fn least_window_size(kind: ModalKind, placement: WindowPlacement) -> Size {
    use crate::ui::window::ribbon_customize as customize;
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
        ModalKind::RibbonCustomize | ModalKind::Options | ModalKind::FindReplace => 0.0,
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
fn on_a_screen(placement: WindowPlacement) -> bool {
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
fn on_a_screen(_placement: WindowPlacement) -> bool {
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
pub(in crate::app) mod tests {
    use crate::ui::messages::PanelsMsg;
    use crate::ui::messages::TabMsg;
    use super::*;
    use crate::ui::messages::SpaceMouseMsg;
    use crate::ui::messages::OsWindowMsg;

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
        let prompt = WindowPlacement { x: f32::NAN, y: f32::NAN, w: 400.0, h: 200.0 };
        // Main window on a second monitor to the right, 1600 x 900 logical, scale 1.5.
        let placed = centred_over_main(prompt, Some(Point::new(1920.0, 0.0)), (1600.0, 900.0), 1.5);
        assert_eq!((placed.x, placed.y), ((1920.0 + 600.0) * 1.5, 350.0 * 1.5));
        assert_eq!((placed.w, placed.h), (400.0, 200.0));
        let unknown = centred_over_main(prompt, None, (1600.0, 900.0), 1.5);
        assert!(unknown.x.is_nan() && unknown.y.is_nan());
    }

    /// The Customize window stops where its pages still fit; a question
    /// keeps the size of its content and other dialogs the general floor.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn the_customize_window_has_a_least_size_of_its_own() {
        use crate::ui::window::ribbon_customize as customize;
        let small = WindowPlacement { x: 0.0, y: 0.0, w: 600.0, h: 90.0 };
        assert_eq!(
            least_window_size(ModalKind::RibbonCustomize, small),
            Size::new(customize::LEAST_WIDTH, customize::LEAST_HEIGHT)
        );
        let question = ModalKind::TraverseNotice;
        assert!(question.fixed_size());
        assert_eq!(least_window_size(question, small), Size::new(600.0, 90.0));
        assert_eq!(least_window_size(ModalKind::PlanSheets, small), LEAST_WINDOW);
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
        assert!(app.tool_open(ModalKind::QuickSelect), "no Quick Select window");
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
        let state = app.block_dialogs.block_definition.as_ref().expect("still open");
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
        let _ = app.update_root(Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(ModalKind::BlockDefinition)));
        key(&mut app, Key::Named(Named::Escape), "");
        assert!(app
            .block_dialogs.block_definition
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
        assert!(matches!(escape(), Some(Message::OsWindow(OsWindowMsg::Key(window, key)))
            if window == id && key == "ESCAPE"));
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
            if let Some(message) = crate::app::view::window_event_with_context(
                event,
                Status::Ignored,
                window.id,
                false,
            ) {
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
                assert!(!opening_targets.contains(&main), "opening must not race dialog focus");
            }
            let target = if native {
                dialog_window(&mut app, ModalKind::Unsaved).id
            } else {
                main
            };
            let send_n = |app: &mut OpenCADStudio| {
                let key = Key::Character("n".into());
                let event = iced::Event::Keyboard(Event::KeyPressed {
                    key: key.clone(), modified_key: key,
                    physical_key: Physical::Unidentified(NativeCode::Unidentified),
                    location: Location::Standard, modifiers: Modifiers::empty(),
                    text: Some("n".into()), repeat: false,
                });
                let message = crate::app::view::window_event_with_context(
                    event, Status::Ignored, target, target == main,
                ).expect("key reaches listener");
                focus_targets(app.update_root(message))
            };
            let targets = send_n(&mut app);
            assert!(!app.tabs.iter().any(|tab| tab.id == first));
            assert!(app.tabs.iter().any(|tab| tab.id == second));
            if !queued {
                assert!(!app.tool_open(ModalKind::Unsaved));
                let targets = focus_targets(app.update_root(Message::Tab(TabMsg::Close(second))));
                if native {
                    assert!(!targets.contains(&main), "second independent close must not race focus");
                }
            }
            assert!(app.tool_open(ModalKind::Unsaved));
            if native {
                if queued {
                    assert!(!targets.contains(&main), "must not focus command window while the next prompt opens");
                }
                let new_target = dialog_window(&mut app, ModalKind::Unsaved).id;
                let event = iced::Event::Keyboard(Event::KeyPressed {
                    key: Key::Character("n".into()), modified_key: Key::Character("n".into()),
                    physical_key: Physical::Unidentified(NativeCode::Unidentified),
                    location: Location::Standard, modifiers: Modifiers::empty(),
                    text: Some("n".into()), repeat: false,
                });
                let message = crate::app::view::window_event_with_context(
                    event, Status::Ignored, new_target, false,
                ).expect("key reaches next dialog");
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
                    let _ = app.update_root(Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(ModalKind::Unsaved)));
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
    fn save_dialog_detached_format_menu_and_review_fit_the_opened_window() {
        use crate::ui::messages::SaveMsg;
        use iced::{mouse, Event};
        fn capture(ui: &mut iced_test::Simulator<'_, Message>, name: &str) {
            if let Some(dir) = std::env::var_os("OCS_SAVE_DIALOG_CAPTURES") {
                assert!(ui.snapshot(&iced::Theme::Dark).unwrap()
                    .matches_image(std::path::PathBuf::from(dir).join(format!("{name}.png"))).unwrap());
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
                iced::Settings::default(), app.win_size,
                app.with_tool_windows(Space::new().width(Fill).height(Fill).into()),
            );
            main.snapshot(&iced::Theme::Dark).unwrap();
            let measured = main.into_messages().find(|m| matches!(m, Message::ToolWindow(
                ModalKind::SaveDialog, inner
            ) if matches!(**inner, Message::Modal(ModalMsg::ContentResized(_))))).unwrap();
            let _ = app.update_root(measured);
        }
        measure(&mut app);
        let window = app.windows.os_windows.iter().find(|w| w.content == Detached::Tool(kind)).copied().unwrap();
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(), (window.placement.w, window.placement.h),
            app.os_window_view(window.id).unwrap(),
        );
        assert!(window.placement.h <= 185.0, "oversized DWG dialog: {:?}", window.placement.h);
        capture(&mut ui, "dwg");
        fn select_oldest(app: &mut OpenCADStudio, window: OsWindow, family: &str) {
            let mut list = iced_test::Simulator::with_size(
                iced::Settings::default(), (window.placement.w, window.placement.h),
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
        let _ = app.update_root(send(SaveMsg::DialogPreviewReady(request,
            Ok((1..=90).map(|i| format!("Diagnostic {i}")).collect()))));
        let mut compact = None;
        for expanded in [false, true, false] {
            if app.save_dialog.preview.expanded != expanded {
                let _ = app.update_root(send(SaveMsg::DialogToggleWarnings));
            }
            measure(&mut app);
            let placement = app.windows.os_windows.iter().find(|w| w.id == window.id).unwrap().placement;
            if expanded {
                assert!(placement.h > compact.unwrap() + 100.0);
            } else {
                assert!(placement.h < 330.0);
                assert_eq!(placement.h, *compact.get_or_insert(placement.h));
            }
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(), (placement.w, placement.h),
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
                assert!(visible.width >= bounds.width - 0.1 && visible.height >= bounds.height - 0.1,
                    "{label} clipped from {bounds:?} to {visible:?}");
            }
            let footer = ui.find(save.as_ref()).unwrap().bounds();
            if expanded {
                let first = ui.find("• Diagnostic 1").unwrap().visible_bounds().unwrap();
                assert!(ui.find("• Diagnostic 90").unwrap().visible_bounds().is_none());
                ui.point_at(first.center());
                ui.simulate([Event::Mouse(mouse::Event::WheelScrolled {
                    delta: mouse::ScrollDelta::Lines { x: 0.0, y: -1000.0 },
                })]);
                assert!(ui.find("• Diagnostic 90").unwrap().visible_bounds().is_some());
                capture(&mut ui, "scrolled");
                assert_eq!(ui.find(save.as_ref()).unwrap().bounds(), footer);
            }
            ui.click(save.as_ref()).unwrap();
            assert!(ui.into_messages().any(|m| matches!(m, Message::ToolWindow(_, inner)
                if matches!(*inner, Message::Save(SaveMsg::DialogConfirm)))));
        }
        let _ = app.update_root(send(SaveMsg::DialogFormatChanged("DXF 2013".into())));
        measure(&mut app);
        let dxf = app.windows.os_windows.iter().find(|w| w.id == window.id).unwrap();
        assert_eq!(dxf.placement.h, window.placement.h);
        let dxf = *dxf;
        select_oldest(&mut app, dxf, "DXF");
        let _ = app.update_root(send(SaveMsg::DialogFormatChanged("DWG 2018".into())));
        measure(&mut app);
        select_oldest(&mut app, window, "DWG");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_dialog_opens_in_a_window_of_its_own() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.windows.main_window = Some(iced::window::Id::unique());
        let measured = Message::ToolWindow(
            ModalKind::About,
            Box::new(Message::Modal(ModalMsg::ContentResized(Size::new(400.0, 300.0)))),
        );
        // On the desktop a dialog opens in a window of its own, once its
        // content was laid out off screen, at the size it needs.
        app.active_modal = Some(ModalKind::About);
        let _ = app.update_root(Message::Noop);
        assert!(app.windows.os_windows.is_empty(), "waits for its size");
        assert!(!app.tool_ui.tool_windows[0].in_canvas());
        let _ = app.update_root(measured.clone());
        let window = app.windows.os_windows.first().copied().expect("its own window");
        assert_eq!(window.content, Detached::Tool(ModalKind::About));
        assert_eq!((window.placement.w, window.placement.h), (428.0, 328.0));
        let tool = app
            .tool_ui.tool_windows
            .iter()
            .find(|t| t.kind == ModalKind::About)
            .unwrap();
        assert!(tool.window == Some(window.id) && !tool.in_canvas());
        // A dialog's window is only the dialog: no pallet title bar to dock
        // it with.
        let view = app.os_window_view(window.id).unwrap();
        let mut ui = iced_test::simulator::Simulator::with_size(
            iced::Settings::default(),
            (428.0, 328.0),
            view,
        );
        assert!(ui
            .find(iced::widget::Id::new(
                crate::app::dock::PALLET_WINDOW_BAR_ID
            ))
            .is_err());
        drop(ui);
        // Esc in its window closes it, as it closed the modal.
        let _ = app.update_root(Message::OsWindow(OsWindowMsg::Key(window.id, "ESCAPE".into())));
        assert!(!app.tool_open(ModalKind::About));
        assert!(app.windows.os_windows.is_empty());
        // Closed from the window manager, the dialog closes with its window.
        app.active_modal = Some(ModalKind::About);
        let _ = app.update_root(Message::Noop);
        let _ = app.update_root(measured.clone());
        let window = app
            .windows.os_windows
            .first()
            .copied()
            .expect("its own window again");
        let _ = app.update_root(Message::Window(crate::ui::messages::WindowMsg::CloseRequested(window.id)));
        assert!(app.windows.os_windows.is_empty());
        assert!(!app.tool_open(ModalKind::About));
        // Moved onto a second monitor (right of a 1920 px one) and resized,
        // closed, reopened: it comes back there, at that size.
        app.active_modal = Some(ModalKind::About);
        let _ = app.update_root(Message::Noop);
        let _ = app.update_root(measured.clone());
        let window = app.windows.os_windows[0];
        let _ = app.update_root(Message::OsWindow(OsWindowMsg::Moved(window.id, Point::new(2400.0, 120.0))));
        let _ = app.update_root(Message::OsWindow(OsWindowMsg::Resized(window.id, 700.0, 500.0)));
        let _ = app.update_root(Message::Window(crate::ui::messages::WindowMsg::CloseRequested(window.id)));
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
        assert!(!app.windows.os_windows[0].placing, "moved to its place once");
        let _ = app.update_root(Message::OsWindow(OsWindowMsg::Moved(window.id, Point::new(1600.0, 80.0))));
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
        app.dock_ui.dock.dock(PanelId::Layers, DockSide::Right, usize::MAX);
        app.float_pallet_centred(PanelId::Layers);
        assert!(app.dock_ui.dock.float_rect(PanelId::Layers).is_some());
        assert!(app.dock_ui.dock.location(PanelId::Layers).is_none());
        let _ = app.update_root(Message::Dock(DockMsg::EdgeMenuToggle(
            DockSide::Left,
            PanelId::Layers,
        )));
        assert_eq!(
            app.dock_ui.dock.location(PanelId::Layers).map(|(side, _)| side),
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
            .windows.os_windows
            .iter()
            .find(|window| window.content == Detached::Panel(PanelId::Layers))
            .expect("the manager's window")
            .id;
        focus(&mut app, manager);
        (app, manager)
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
            Box::new(Message::Modal(ModalMsg::ContentResized(Size::new(400.0, 300.0)))),
        ));
        let window = app
            .windows.os_windows
            .iter()
            .find(|window| window.content == Detached::Tool(kind))
            .copied()
            .expect("the dialog's window");
        focus(app, window.id);
        window
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn open_layer_states_from_manager(app: &mut OpenCADStudio) -> Vec<iced::window::Id> {
        let (mut targets, messages) = drain(app.update_root(Message::Layer(LayerMsg::MoreRun(Box::new(
            Message::Command("LAYERSTATE".into()),
        )))));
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
            |app, id| app.update_root(Message::Window(crate::ui::messages::WindowMsg::CloseRequested(id))),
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

    /// No focus goes to an opener that has gone, nor away from where the
    /// user is working.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_closing_dialog_only_returns_the_focus_when_it_can() {
        // The manager closed first.
        let (mut app, manager) = app_with_layer_manager_window();
        let _ = open_layer_states_from_manager(&mut app);
        let dialog = dialog_window(&mut app, ModalKind::LayerStateManager);
        let _ = app.update_root(Message::Window(crate::ui::messages::WindowMsg::CloseRequested(manager)));
        let closed = app.update_root(Message::Window(crate::ui::messages::WindowMsg::CloseRequested(dialog.id)));
        assert!(focus_targets(closed).is_empty());
        // The user moved on to the main window.
        let (mut app, _) = app_with_layer_manager_window();
        let _ = open_layer_states_from_manager(&mut app);
        let dialog = dialog_window(&mut app, ModalKind::LayerStateManager);
        let main = app.windows.main_window.expect("main window");
        let _ = app.update_root(Message::SpaceMouse(SpaceMouseMsg::Focus(dialog.id, false)));
        focus(&mut app, main);
        let closed = app.update_root(Message::Window(crate::ui::messages::WindowMsg::CloseRequested(dialog.id)));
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
        let closed = app.update_root(Message::Window(crate::ui::messages::WindowMsg::CloseRequested(dialog.id)));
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
            app.windows.os_windows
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
        let _ = app.update_root(Message::Window(crate::ui::messages::WindowMsg::CloseRequested(id)));
        assert!(!app.dock_panel_wanted(PanelId::Layers));
        let _ = app.update_root(Message::Dock(DockMsg::EdgeMenuToggle(
            DockSide::Right,
            PanelId::Layers,
        )));
        assert!(!app.dock_ui.dock.is_separate(PanelId::Layers) && !in_window(&app));
        assert_eq!(
            app.dock_ui.dock.location(PanelId::Layers).map(|(side, _)| side),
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
        assert!(app.dock_ui.dock.float_rect(id).is_some(), "floats the first time");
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
            app.dock_ui.dock.is_separate(PanelId::QuickCalc) && !app.dock_ui.dock.is_placed(PanelId::QuickCalc)
        );
        let window = app.windows.os_windows.first().copied().expect("its own window");
        assert_eq!(window.content, Detached::Panel(PanelId::QuickCalc));
        // Closed from the window manager it hides, and stays a window.
        let _ = app.update_root(Message::Window(crate::ui::messages::WindowMsg::CloseRequested(window.id)));
        assert!(app.windows.os_windows.is_empty() && !app.dock_panel_wanted(PanelId::QuickCalc));
        assert!(app.dock_ui.dock.is_separate(PanelId::QuickCalc));
        // Opened again (QUICKCALC), it comes back in its own window.
        let _ = app.update_root(Message::Dock(DockMsg::Close(PanelId::QuickCalc)));
        let _ = app.dock_set_open(PanelId::QuickCalc, true);
        let _ = app.update_root(Message::Noop);
        let window = app
            .windows.os_windows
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
        assert!(!app.tool_open(ModalKind::Plot), "Export PDF reached the dialog");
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
            app.command_line.history_plain_text().contains("missing.ctb"),
            "the command line says which table was missing"
        );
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
            Box::new(Message::Modal(ModalMsg::ContentResized(Size::new(300.0, 200.0)))),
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
        let _ = app.update_root(Message::ToolWindowFrame(ToolWindowFrameMsg::Raise(ModalKind::About)));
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

        let _ = app.update_root(Message::DocumentFile(DocumentFileMsg::FileHovered(doc_win.id)));
        assert!(app.file_drop_overlay_for(doc_win.id).is_some());
        assert!(app.file_drop_overlay_for(main_id).is_none());
        let _ = app.update_root(Message::DocumentFile(DocumentFileMsg::FilesHoveredLeft(doc_win.id)));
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
        assert!(app.view_detached_document(&updated_win, second_id).is_some());
        app.prefs.command_line_hidden = true;
        let _ = app.view_main();
        assert!(app.view_detached_document(&updated_win, second_id).is_some());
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
        assert!(app.view_detached_document(&updated_win, second_id).is_some());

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
}
