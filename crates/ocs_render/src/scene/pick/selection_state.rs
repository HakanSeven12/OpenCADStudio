use iced::time::Instant;
use iced::Point;

/// Mouse / selection interaction state for the viewport.
///
/// Split (#32) into five sub-structs by family so a per-frame clone can copy
/// only the family it needs and gesture clears touch one family at a time.
/// The `RefCell` around this struct (`Scene::selection`) is untouched.
#[derive(Clone, Default)]
pub struct SelectionState {
    pub view: SelectionView,
    pub gesture: SelectionGesture,
    pub input: SelectionInput,
    pub menu: SelectionMenu,
    pub orbit: SelectionOrbit,
}

/// View-dependent snapshot: the canvas size selection geometry is expressed in.
#[derive(Clone, Default)]
pub struct SelectionView {
    pub vp_size: (f32, f32),
}

/// One box-or-lasso gesture: anchor/current corners, crossing sense, and the
/// in-progress polygon. Cleared together by [`SelectionGesture::clear_left`].
#[derive(Clone, Default)]
pub struct SelectionGesture {
    pub box_anchor: Option<Point>,
    /// World point under the box-selection anchor, so the anchor can be
    /// re-projected to screen when the camera zooms/pans mid-drag instead of
    /// staying frozen at its original pixel (which selected the wrong area).
    /// (#234)
    pub box_anchor_world: Option<glam::DVec3>,
    pub box_current: Option<Point>,
    pub box_crossing: bool,
    /// Set when a Window / Crossing selection keyword fixed the sense of the
    /// box being drawn. Dragging normally decides it from the direction the
    /// corner travels, which would immediately overwrite what the user just
    /// asked for, so that derivation stands down while this holds.
    pub box_crossing_locked: bool,
    /// A preview-only selection marquee `(anchor, current, crossing)` in canvas
    /// pixels, drawn identically to a real box-selection (green crossing fill /
    /// blue window fill) but with NO hit-test behaviour. Commands that pick a
    /// window by point (STRETCH's crossing window) set this so the region reads
    /// like a normal selection instead of a bare outline. (#291)
    pub preview_box: Option<(Point, Point, bool)>,
    pub poly_active: bool,
    pub poly_points: Vec<Point>,
    /// World point under each of `poly_points`, so a lasso drawn while the
    /// view zooms or pans stays on the drawing (#4860). Empty when they were
    /// not recorded; then the lasso is left where it is on screen.
    pub poly_points_world: Vec<glam::DVec3>,
    pub poly_crossing: bool,
    pub poly_fence: bool,
}

impl SelectionGesture {
    pub fn lasso_path(&self, cursor: Point) -> Vec<Point> {
        let mut points = self.poly_points.clone();
        if points.last() != Some(&cursor) {
            points.push(cursor);
        }
        points
    }

    pub fn cycle_lasso(&mut self) {
        (self.poly_crossing, self.poly_fence) = match (self.poly_crossing, self.poly_fence) {
            (_, true) => (true, false),
            (true, false) => (false, false),
            (false, false) => (false, true),
        };
    }

    /// End the in-progress box/lasso gesture (left-button release path).
    pub fn clear_left(&mut self) {
        self.box_anchor = None;
        self.box_anchor_world = None;
        self.box_current = None;
        self.box_crossing = false;
        self.box_crossing_locked = false;
        self.poly_active = false;
        self.poly_points.clear();
        self.poly_points_world.clear();
        self.poly_crossing = false;
        self.poly_fence = false;
    }
}

/// Raw button/pointer state: press positions, drag flags, orbit pivot input.
#[derive(Clone, Default)]
pub struct SelectionInput {
    pub last_move_pos: Option<Point>,
    /// The pointer left the viewport (or an overlay above it took the
    /// pointer). `last_move_pos` is kept for keyboard-driven input, but the
    /// cursor glyphs are not drawn at that stale spot.
    pub pointer_away: bool,
    pub left_down: bool,
    pub left_press_pos: Option<Point>,
    pub left_press_time: Option<Instant>,
    pub left_dragging: bool,
    /// The first press already armed a click-click window.
    pub click_window_first_press: bool,
    pub area_drag_blocked: bool,
    pub right_down: bool,
    pub right_press_pos: Option<Point>,
    pub right_press_time: Option<Instant>,
    pub right_dragging: bool,
    pub right_last_pos: Option<Point>,
    /// While a command is active, a right-click acts as Enter; the *next*
    /// consecutive right-click opens the context menu instead. This tracks
    /// whether the previous right-click already fired Enter. Reset by any
    /// other interaction (left-click pick, a new command) and on viewport exit.
    pub right_click_entered: bool,
    pub middle_down: bool,
    pub middle_last_pos: Option<Point>,
    pub middle_last_press_time: Option<Instant>,
    /// Where that press was: a second press only makes a double click
    /// where the first one was, not after a pan stroke has moved away.
    pub middle_last_press_pos: Option<Point>,
    /// Where a middle drag that is panning started; Shift pressed during
    /// that pan locks it to one axis instead of orbiting (#2155).
    pub middle_pan_from: Option<Point>,
    /// Which way a ZOOM Dynamic drag is currently zooming: `true` while it is
    /// zooming out. Only the magnifier cursor reads it. The sign is latched
    /// rather than taken from the live `dy` so that the sub-pixel jitter of a
    /// slow drag cannot strobe the `+` / `−` glyph.
    pub zoom_dir_out: bool,
}

impl SelectionInput {
    /// Release the left button (click-commit path).
    pub fn clear_left_buttons(&mut self) {
        self.left_down = false;
        self.left_press_pos = None;
        self.left_press_time = None;
        self.left_dragging = false;
        self.click_window_first_press = false;
        self.area_drag_blocked = false;
    }
}

/// Right-click context-menu state.
#[derive(Clone, Default)]
pub struct SelectionMenu {
    /// Canvas position the right-click context menu is anchored at while it
    /// is open. `None` = closed. Its rows are rebuilt from app state every
    /// frame (`ui::popup::context_menu::build_context_menu`).
    pub open_at: Option<Point>,
    /// Transient UI state of the open context menu (expanded submenu,
    /// keyboard highlight). Reset every time the menu opens.
    pub ui: ContextMenuUi,
    /// Open quad cursor menu (docs/quad-menu.md §3.1). `None` = closed, so
    /// `Option` mirrors `open_at`'s discipline: the transient popup state
    /// belongs to the selection boundary, and [`SelectionMenu::open`] /
    /// [`SelectionMenu::close`] reset it exactly like the context-menu state.
    pub quad: Option<QuadUi>,
    /// The open menu is the Object Snap menu (Shift+right-click).
    pub snap: bool,
    /// The open menu asks what to do with a selection dropped by a
    /// right-button drag.
    pub drop: bool,
    /// Where the open menu was first fitted on screen. Later layouts keep it
    /// there instead of fitting it again, so the menu does not move under the
    /// pointer when the command line's notifications fade or a submenu opens.
    pub placed: MenuPlacement,
}

/// The top-left corner an open popup was first fitted at; shared between the
/// menu state and the overlay that lays the popup out.
#[derive(Clone, Default)]
pub struct MenuPlacement(std::sync::Arc<std::sync::Mutex<Option<Point>>>);

impl MenuPlacement {
    pub fn get(&self) -> Option<Point> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn set(&self, at: Option<Point>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = at;
    }
}

impl SelectionMenu {
    /// Open the context menu at `at`, discarding the previous menu's
    /// expanded-submenu / highlight state. The two cursor-anchored menus are
    /// mutually exclusive: opening the context menu closes the quad.
    pub fn open(&mut self, at: Point) {
        self.open_at = Some(at);
        self.ui = ContextMenuUi::default();
        self.quad = None;
        self.snap = false;
        self.drop = false;
        self.placed.set(None);
    }

    /// Close the context menu (no-op when it is not open). A disruptive
    /// transition that dismisses the menu also dismisses an open quad: both
    /// are transient cursor popups of the same owner.
    pub fn close(&mut self) {
        self.open_at = None;
        self.ui = ContextMenuUi::default();
        self.quad = None;
        self.snap = false;
        self.drop = false;
        self.placed.set(None);
    }
}

/// Orbit-drag state.
#[derive(Clone, Default)]
pub struct SelectionOrbit {
    /// World point the current orbit drag revolves around (selection or model
    /// centre), captured when the drag starts so it stays fixed for the whole
    /// gesture. `None` when no orbit is in progress. (#229)
    pub pivot: Option<glam::DVec3>,
}

/// Transient state of the open right-click context menu.
#[derive(Clone, Default)]
pub struct ContextMenuUi {
    /// The accordion submenu currently expanded (at most one).
    pub open_submenu: Option<SubmenuId>,
    /// Keyboard highlight as an index into `ContextMenu::selectable()`.
    /// `None` until an arrow key / mnemonic is pressed, so a mouse user is
    /// never shown a highlighted row that is not under the pointer.
    pub highlighted: Option<usize>,
}

impl SelectionState {
    /// End every left-button selection gesture without disturbing the previous
    /// completed-window record or command-owned preview marquee. Grip editing
    /// owns the left button while engaged and calls this before/after placement
    /// so a small pointer move cannot also arm a box or lasso selection. A
    /// PERF trace names the caller that ended a drag the user did not end
    /// themselves (#3339).
    #[track_caller]
    pub fn clear_left_selection_gesture(&mut self) {
        if crate::perf::enabled() && self.gesture.box_anchor.is_some() {
            crate::perf_record_diagnostic!(
                "[perf] gesture-clear {} anchor={:?} left_down={} pointer_away={}",
                std::panic::Location::caller(),
                self.gesture.box_anchor,
                self.input.left_down,
                self.input.pointer_away,
            );
        }
        self.input.clear_left_buttons();
        self.gesture.clear_left();
    }
}

/// Transient quad window state next to the context-menu state in
/// `SelectionMenu` (the "selection boundary owns transient popup state"
/// convention).
#[derive(Debug, Clone)]
pub struct QuadUi {
    /// Screen position the quad is anchored at (cursor position).
    pub anchor: Point,
    pub mode: QuadMode,
    /// Collapsed = single default icon; expanded = the panel grid with tabs.
    pub expanded: bool,
    /// Index into the open quad's panel list — over ALL panels, primary =
    /// `0` (tabs carry their real panel index); a collapsed quad keeps `0`.
    pub active_tab: usize,
}

impl QuadUi {
    /// Open the quad collapsed at `anchor` for `mode`.
    pub fn open(anchor: Point, mode: QuadMode) -> Self {
        Self {
            anchor,
            mode,
            expanded: false,
            active_tab: 0,
        }
    }
}

/// Which cursor situation the quad was opened for (docs/quad-menu.md §1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuadMode {
    /// Dwell on a hovered entity (quad-on-hover flag).
    Hover,
    /// A selection set exists (quad-on-select flag).
    Selection,
    /// Nothing under the cursor: creation / recent quad.
    NoSelection,
}

/// Identifies an inline-expanding (accordion) submenu. Only one is open at a
/// time; the open one is tracked in `SelectionMenu::ui`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubmenuId {
    RecentInput,
    Clipboard,
    DrawOrder,
    Isolate,
    SnapOverrides,
    SavedFilters,
    /// A submenu of a menu-bar menu opened from the keyboard.
    MenuBar(u16),
    /// A submenu of a right-click menu of the customization file, by its
    /// place among the menu's submenus.
    Cui(u16),
}
