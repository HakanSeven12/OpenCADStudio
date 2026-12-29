//! Sizes of the toolbars (docked bands and floating frames), in logical
//! pixels at 100 % scale. The colours are in `chrome`.

use crate::ui::cui::ButtonSize;

/// The square a tool button takes at each button size, its icon inside.
pub fn button(size: ButtonSize) -> f32 {
    icon(size) + 2.0 * BUTTON_PAD
}

/// The icon drawn on a tool button: 16, 24 or 32 px.
pub fn icon(size: ButtonSize) -> f32 {
    match size {
        ButtonSize::Small => 16.0,
        ButtonSize::Large => 24.0,
        ButtonSize::ExtraLarge => 32.0,
    }
}

/// Room around the icon inside a tool button.
pub const BUTTON_PAD: f32 = 3.0;
/// Gap between two buttons in a row.
pub const BUTTON_GAP: f32 = 0.0;
/// A separator's width across a row (or height down a column).
pub const SEPARATOR: f32 = 7.0;
/// A control (layer, colour, style list) laid out in a row.
pub const CONTROL_W: f32 = 150.0;
/// The Undo and Redo split buttons with their lists.
pub const HISTORY_CONTROL_W: f32 = 34.0;
/// The Layer control, which shows the layer's state icons too.
pub const LAYER_CONTROL_W: f32 = super::ribbon_metrics::LAYER_LIST_W;

/// The dotted grip of a docked toolbar, across its run.
pub const GRIP: f32 = 8.0;
/// Room around a docked toolbar's buttons, across its run.
pub const DOCK_PAD: f32 = 2.0;
/// Gap between two docked toolbars in a row.
pub const DOCK_GAP: f32 = 2.0;

/// A docked row's thickness at a button size: the buttons and the room
/// around them.
pub fn row_thickness(size: ButtonSize) -> f32 {
    button(size) + 2.0 * DOCK_PAD
}

/// The floating frame's grip strip on the left, and its close strip on the
/// right, with the × drawn this big.
pub const FLOAT_GRIP_W: f32 = 10.0;
pub const FLOAT_CLOSE_W: f32 = 10.0;
pub const FLOAT_CLOSE_ICON: f32 = 8.0;
/// The floating frame's border.
pub const FLOAT_BORDER: f32 = 1.0;
/// The line between a floating toolbar's grip or close strip and its
/// buttons, as between a floating palette's title bar and its content.
pub const FLOAT_LINE: f32 = 1.0;
/// A floating toolbar's drop shadow, as a floating palette's.
pub const FLOAT_SHADOW_ALPHA: f32 = 0.35;
pub const FLOAT_SHADOW_Y: f32 = 4.0;
pub const FLOAT_SHADOW_BLUR: f32 = 14.0;
/// How close a floating toolbar's edge comes to another's before it snaps.
pub const FLOAT_SNAP: f32 = 8.0;
/// How much of a floating toolbar stays on screen when the window shrinks.
pub const FLOAT_KEEP: f32 = 24.0;

/// How far inside the drawing area a drag still docks at an edge.
pub const DROP_MARGIN: f32 = 24.0;
/// How long a press on a flyout button lasts before its list opens, ms.
pub const FLYOUT_HOLD_MS: u64 = 350;
/// How long the pointer rests on a toolbar button before its tip shows,
/// ms: well past a flyout's hold, so the tip never covers its list.
pub const TIP_DELAY_MS: u64 = 1000;
/// The flyout's corner mark: a triangle this many px on a side, the same
/// at every button size, this far in from the button's corner.
pub const FLYOUT_MARK: f32 = 5.0;
pub const FLYOUT_MARK_INSET: f32 = 1.0;
/// The band along a floating toolbar's right and bottom edges that reshapes
/// it.
pub const FLOAT_RESIZE: f32 = 4.0;
