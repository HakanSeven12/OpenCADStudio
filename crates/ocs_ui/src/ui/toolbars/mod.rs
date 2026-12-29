//! Toolbars: rows of tool buttons from the customization file, docked at
//! the window's sides or floating over the drawing.

pub mod band;
pub mod button;
pub mod controls;
pub mod floating;
pub mod layout;
pub mod menu;

#[cfg(test)]
mod tests;

use iced::{Point, Vector};

pub use layout::{DropTarget, Placement, Side, ToolbarLayout};

/// The edge of a floating toolbar that reshapes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Edge {
    Right,
    Bottom,
}

/// What happens to the toolbars.
#[derive(Clone, Debug)]
pub enum Msg {
    /// A press on a floating toolbar: it comes to the top.
    Raise(String),
    /// Its × was pressed: it hides.
    Close(String),
    /// Its right or bottom edge is taken to reshape it.
    ResizeStart(String, Edge),
    /// Its grip is taken to move it.
    DragStart(String),
    /// The pointer moved while a toolbar is moved or reshaped (window
    /// coordinates).
    PointerMove(Point),
    /// The pointer was let go: the move or reshape ends there.
    PointerUp,
    /// Esc: the move ends where it started.
    Cancel,
    /// A flyout button was pressed: held long enough, its list opens; let
    /// go sooner, its face runs.
    FlyoutPress(FlyoutKey, FlyoutFace),
    /// The pointer was let go over a flyout button.
    FlyoutRelease,
    /// The pointer left a flyout button: a press on it no longer counts,
    /// as on any button, so letting go elsewhere opens nothing.
    FlyoutLeave,
    /// Time passes while a flyout button is held.
    FlyoutTick,
    /// The flyout's corner mark was pressed: its list opens at once.
    FlyoutOpen(FlyoutKey),
    /// A tool was picked from an open flyout: it runs and becomes the face.
    FlyoutPick(FlyoutKey, FlyoutFace),
    /// The open flyout closes (a press elsewhere, Esc).
    FlyoutClose,
    /// A toolbar's own list control opens or closes (its id).
    ListToggle(String),
    /// The open list closes.
    ListClose,
    /// An option of a list was picked: its command runs.
    ListPick(String),
    /// A right-click on a toolbar (its alias) or an empty band, at a point.
    MenuOpen(Option<String>, Point),
    /// The right-click menu's submenu at a level opens (its row's index),
    /// or none there; those below it close.
    MenuAt(usize, Option<usize>),
    /// The right-click menu closes.
    MenuClose,
    /// Show or hide a toolbar (from the menu's list).
    ToggleShown(String),
    /// Toolbar size: Small, Large or Extra large.
    SetButtonSize(crate::ui::cui::ButtonSize),
    /// Lock or unlock docked (1) or floating (4) toolbars.
    ToggleLock(i16),
    /// The status bar's lock was pressed: LOCKUI goes to 0.
    Unlock,
    /// Reset toolbars: the workspace's toolbars go back where the
    /// customization file puts them, and no ribbon panel floats.
    Reset,
    /// Customize…: the customization window, on a toolbar.
    Customize(Option<String>),
    /// A palette from the menu's list: it opens, or closes when open.
    TogglePanel(crate::ui::dock::PanelId),
    /// Show or hide the menu bar, or the status bar.
    ToggleMenuBar,
    ToggleStatusBar,
    /// A workspace from the menu's list becomes current.
    Workspace(String),
    /// A command line from the menu (Clean Screen).
    Run(String),
}

/// The right-click menu: where it opened, on which toolbar, and the open
/// submenu.
#[derive(Clone, Debug, PartialEq)]
pub struct ToolbarMenu {
    pub at: Point,
    pub toolbar: Option<String>,
    /// The open submenus, level by level: each the index of its row.
    pub open: Vec<usize>,
}

/// A flyout button: the toolbar it is on and the flyout's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlyoutKey {
    pub toolbar: String,
    pub flyout: String,
}

impl FlyoutKey {
    /// The id the button reports its bounds under.
    pub fn bounds_id(&self) -> String {
        format!("flyout:{}:{}", self.toolbar, self.flyout)
    }
}

/// The tool a flyout runs: its id and command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FlyoutFace {
    pub id: String,
    pub command: String,
}

/// A flyout button being held.
#[derive(Clone, Debug)]
pub struct FlyoutHold {
    pub key: FlyoutKey,
    pub face: FlyoutFace,
    pub since: iced::time::Instant,
}

/// A toolbar being moved or reshaped.
#[derive(Clone, Debug, PartialEq)]
pub enum Gesture {
    Resize {
        alias: String,
        edge: Edge,
    },
    Drag {
        alias: String,
        /// Where the pointer holds the toolbar, from its corner; known at
        /// the first move.
        grab: Option<Vector>,
        /// Where it was before the drag, to go back on Esc.
        from: Option<Placement>,
        /// The other toolbars as they were, without this one: each move
        /// places it among them afresh.
        base: Option<ToolbarLayout>,
        /// Where it would land if let go now.
        target: Option<DropTarget>,
        /// The pointer, last seen.
        at: Option<Point>,
        /// The rows each side had when the drag started (by
        /// `Side::index`): the bands keep that depth until it ends.
        held_rows: [usize; 4],
    },
}

/// The id the area holding the toolbar bands reports its bounds under.
pub const AREA_ID: &str = "toolbar-area";

impl Gesture {
    /// The rows each side keeps while a toolbar is dragged (none else).
    pub fn held_rows(&self) -> [usize; 4] {
        match self {
            Gesture::Drag { held_rows, .. } => *held_rows,
            Gesture::Resize { .. } => [0; 4],
        }
    }

    /// The side a dragged toolbar would dock at, if any.
    pub fn dock_side(&self) -> Option<Side> {
        match self {
            Gesture::Drag {
                target: Some(DropTarget::Row { side, .. } | DropTarget::NewRow { side, .. }),
                ..
            } => Some(*side),
            _ => None,
        }
    }
}

/// The toolbars' own state, outside the settings.
#[derive(Clone, Debug, Default)]
pub struct ToolbarsUi {
    pub gesture: Option<Gesture>,
    /// A flyout button held down.
    pub hold: Option<FlyoutHold>,
    /// The flyout whose list is open.
    pub open_flyout: Option<FlyoutKey>,
    /// The toolbar list control that is open, by id.
    pub open_list: Option<String>,
    /// The right-click menu, when open.
    pub menu: Option<ToolbarMenu>,
}

/// Whether LOCKUI keeps a toolbar from moving: bit 1 for docked toolbars,
/// bit 4 for floating ones; a negative value suspends the lock, and Ctrl
/// overrides it.
pub fn locked(lockui: i16, docked: bool, ctrl: bool) -> bool {
    let bit = if docked { 1 } else { 4 };
    !ctrl && lockui > 0 && lockui & bit != 0
}

impl ToolbarsUi {
    /// What a press on a flyout button does: remember it, to open the list
    /// once it is held long enough.
    pub fn flyout_press(&mut self, key: FlyoutKey, face: FlyoutFace, now: iced::time::Instant) {
        self.open_flyout = None;
        self.hold = Some(FlyoutHold {
            key,
            face,
            since: now,
        });
    }

    /// Time passes: a press held long enough opens its flyout.
    pub fn flyout_tick(&mut self, now: iced::time::Instant) {
        let held = self.hold.as_ref().is_some_and(|hold| {
            now.duration_since(hold.since)
                >= std::time::Duration::from_millis(
                    crate::ui::style::toolbar_metrics::FLYOUT_HOLD_MS,
                )
        });
        if held {
            self.open_flyout = self.hold.take().map(|hold| hold.key);
        }
    }

    /// The pointer was let go: the face to run, when the press was short.
    pub fn flyout_release(&mut self) -> Option<FlyoutFace> {
        self.hold.take().map(|hold| hold.face)
    }

    /// The pointer left the held button: the press is dropped.
    pub fn flyout_leave(&mut self) {
        self.hold = None;
    }
}
