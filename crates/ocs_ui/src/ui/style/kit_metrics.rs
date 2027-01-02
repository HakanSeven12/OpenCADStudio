//! Measurements of the palette area, from the prototype board "palettes up
//! to the ribbon": the palette strip, the palette title bar and splitter,
//! the Properties grid and the drawing-tab bar. Logical pixels, whole
//! numbers. Code in those areas refers to these names, not to numbers.
//!
//! Colours live in [`super::chrome`] (`surface`, `surface_raised`,
//! `strip`, `edge`, ...), text sizes in [`super::text`].

/// A 1 px line: edges, grid lines, dividers. For sizes that count a line
/// in; a line as drawn is [`line`].
pub const LINE: f32 = 1.0;
/// The outline round what is picked in a preview, and its corners.
pub const PICK_OUTLINE: f32 = 2.0;
pub const PICK_RADIUS: f32 = 3.0;

/// A drawn line (an edge, a grid line, a border, a divider): one physical
/// pixel at any scale, as the ribbon's hairlines, so it stays thin at
/// 125 % and 150 % instead of covering one or two pixels.
pub fn line() -> f32 {
    crate::ui::icons::hairline()
}

/// How far the line under a menu row's letter is below the middle of the
/// row, as a part of the text size: just under the baseline.
pub const UNDERLINE_BELOW: f32 = 0.45;

/// A dashed outline's dashes and the gaps between them (a drop spot).
pub const DASH: f32 = 4.0;
pub const DASH_GAP: f32 = 3.0;

// ── Palette strip ─────────────────────────────────────────────────────────

/// The light part of the strip, where the icons and names are centred.
pub const STRIP_BODY_W: f32 = 30.0;
/// The whole strip: its light part plus the 1 px `edge` line.
pub const STRIP_W: f32 = STRIP_BODY_W + LINE;
/// Height of one icon cell.
pub const STRIP_CELL_H: f32 = 28.0;
/// Size of a strip icon.
pub const STRIP_ICON: f32 = 20.0;
/// Room above a group's first cell and below its last one; part of those
/// cells (hover and hit areas run over it).
pub const STRIP_GROUP_PAD: f32 = 2.0;
/// Size of the + icon in the strip.
pub const STRIP_PLUS_ICON: f32 = 14.0;
/// Height of the + cell under the groups.
pub const STRIP_PLUS_H: f32 = STRIP_CELL_H;
/// Room before and after a vertical name in a strip cell.
pub const STRIP_NAME_PAD: f32 = 8.0;
/// Gap between an icon and its name above it.
pub const STRIP_NAME_GAP: f32 = 4.0;

// ── Floating palette ──────────────────────────────────────────────────────

/// Width of a floating palette's vertical title bar.
pub const FLOAT_BAR_W: f32 = 22.0;
/// Size of the icons on that bar (its palette's icon, close, pin).
pub const FLOAT_ICON: f32 = 16.0;

// ── Palette title bar and splitter ────────────────────────────────────────

/// Height of a palette's title bar.
pub const TITLE_H: f32 = 23.0;
/// Top of the title's 16 px line box in the bar, so its capitals are
/// centred on the bar (and on its buttons).
pub const TITLE_TEXT_TOP: f32 = 4.0;
/// Left padding of the title text.
pub const TITLE_PAD_X: f32 = 8.0;
/// Size of a title-bar button (☰, pin, detach, close).
pub const TITLE_BUTTON: f32 = 19.0;
/// Icon size inside a title-bar button.
pub const TITLE_ICON: f32 = 14.0;
/// Height of the splitter between stacked palettes.
pub const SPLITTER_H: f32 = 7.0;
/// Grip dots on the splitter: count, size and gap.
pub const SPLITTER_DOTS: usize = 5;
pub const SPLITTER_DOT: f32 = 2.0;
pub const SPLITTER_DOT_GAP: f32 = 2.0;

// ── Properties grid ───────────────────────────────────────────────────────

/// Height of a property row.
pub const ROW_H: f32 = 18.0;
/// Room above a category bar, parting it from the rows before.
pub const CATEGORY_GAP: f32 = 3.0;
/// Height of a category bar.
pub const CATEGORY_H: f32 = 18.0;
/// Fixed width of the name column (the value column takes the rest).
pub const NAME_COL_W: f32 = 118.0;
/// Most width of a name column made to fit its names (a property box).
pub const NAME_COL_MOST_W: f32 = 240.0;
/// Least and most width of a value column made to fit its values.
pub const VALUE_COL_LEAST_W: f32 = 60.0;
pub const VALUE_COL_MOST_W: f32 = 280.0;
/// Indent before the name (no grid lines in it).
pub const INDENT: f32 = 14.0;
/// Inset of the grid from the palette's left edge (aligned with the object
/// list box above it).
pub const GRID_INSET_L: f32 = 8.0;
/// Inset of the grid from the palette's right edge, the scrollbar gutter
/// included, whether or not the scrollbar shows.
pub const GRID_INSET_R: f32 = 10.0;
/// Width of the scrollbar gutter.
pub const SCROLLBAR_W: f32 = 10.0;
/// Gap between a list's rows and a scroll bar that sits beside them
/// (`panel_look::side_bar`): the room the Customize columns leave right
/// of the bar, so it sits in the middle.
pub const SCROLL_SIDE_GAP: f32 = CUI_COLUMN_PAD[1];
/// Width of the scrollbar thumb, centred in the gutter.
pub const SCROLL_THUMB_W: f32 = 6.0;
/// Horizontal padding of text in a grid cell.
pub const CELL_PAD_X: f32 = 4.0;
/// Size of the category caret.
pub const CARET: f32 = 10.0;
/// Gap between controls at the top of a palette (object list, toolbar).
pub const TOOL_GAP: f32 = 4.0;
/// A tooltip's padding, vertical and horizontal: just enough to keep the
/// text off its border (a tooltip lines up with nothing, so no indent).
pub const TIP_PAD: [f32; 2] = [2.0, 5.0];
/// Room above a palette's first band, under its title bar: as wide as the
/// left inset.
pub const TOP_INSET: f32 = GRID_INSET_L;
/// Height of the object list combo and the toolbar buttons above the grid.
pub const TOOL_H: f32 = 22.0;
/// Icon size in a toolbar button and in a list or tree row.
pub const ROW_ICON: f32 = 16.0;
/// Side of a small square button on a category bar (fold all, add, ...).
pub const BAR_BUTTON: f32 = 18.0;
/// Icon size in such a button.
pub const BAR_ICON: f32 = 12.0;
/// Room above and under the text of a row with a line of detail.
pub const ROW_AIR: f32 = 5.0;
/// Height of a row that heads a group of rows.
pub const GROUP_ROW_H: f32 = 30.0;
/// Side of the flat icon button at the end of a list row.
pub const ROW_ACTION: f32 = 32.0;
/// Size of a check box in a row.
pub const CHECK: f32 = 14.0;

// ── Drawing-tab bar ───────────────────────────────────────────────────────

/// Height of a tab (it fills the bar above the line).
pub const TAB_H: f32 = 23.0;
/// The `surface` line under the tabs, joined to the active tab.
pub const TAB_LINE: f32 = 2.0;
/// The tab bar: 23 px of tabs and the 2 px line under them.
pub const TAB_BAR_H: f32 = TAB_H + TAB_LINE;
/// Gap between tabs.
pub const TAB_GAP: f32 = 1.0;
/// Horizontal padding inside a tab.
pub const TAB_PAD_X: f32 = 10.0;
/// Gap between a tab's dirty dot, name and ×.
pub const TAB_INNER_GAP: f32 = 6.0;
/// The line a docked palette's resize band shows under the pointer.
pub const DIVIDER_LINE: f32 = 2.0;
/// Size of the dirty dot.
pub const DIRTY_DOT: f32 = 6.0;
/// Width of the + and ☰ buttons in the tab bar.
pub const TAB_BUTTON_W: f32 = 24.0;
/// Delay before the layouts list of a hovered tab opens, in milliseconds.
pub const TAB_HOVER_MS: u64 = 350;

// ── Menus (☰ menu, tab hover list, strip right-click menu) ───────────────

/// Height of a menu item.
pub const MENU_ITEM_H: f32 = 22.0;
/// Width of the check-mark column of a menu.
pub const MENU_CHECK_W: f32 = 20.0;
/// Horizontal padding of a menu item after the check column.
pub const MENU_PAD_X: f32 = 10.0;
/// Vertical padding of a menu frame: none, so the first and last items'
/// highlights run up to the frame.
pub const MENU_PAD_Y: f32 = 0.0;
/// Height of a separator (a 1 px line in it).
pub const MENU_SEPARATOR_H: f32 = 7.0;
/// Width of a menu.
pub const MENU_W: f32 = 220.0;

// ── Menus in a window's look (the Customize window's) ────────────────────

/// Height of an item.
pub const MENU_ITEM_H_WINDOW: f32 = 28.0;
/// Height of a group caption ("MAIN FILE").
pub const MENU_HEADING_H_WINDOW: f32 = 24.0;
/// Height of a separator (a 1 px line in it).
pub const MENU_SEPARATOR_H_WINDOW: f32 = 9.0;
/// How far a separator's line stays from the rows' edges.
pub const MENU_SEP_INSET: f32 = 6.0;
/// The frame's padding round its rows.
pub const MENU_PAD_WINDOW: f32 = 4.0;
/// Rounding of the frame and of a lit row.
pub const MENU_RADIUS_WINDOW: f32 = 8.0;
pub const MENU_ROW_RADIUS: f32 = 5.0;
/// A row's room before its icon column and after its label.
pub const MENU_ROW_PAD_L: f32 = 8.0;
pub const MENU_ROW_PAD_R: f32 = 12.0;
/// The icon column (icons and ticks) and the gap after it.
pub const MENU_ICON_COL: f32 = 16.0;
pub const MENU_ICON_GAP: f32 = 8.0;
/// The narrowest a menu in a window's look gets.
pub const MENU_MIN_W_WINDOW: f32 = 140.0;
/// A dropdown option's side padding, and the frame's padding around a
/// dropdown list.
pub const DROPDOWN_ITEM_PAD_X: f32 = 6.0;
pub const DROPDOWN_PAD: f32 = LINE;

// Relations the sizes keep, checked when the crate compiles.
const _: () = {
    assert!(STRIP_ICON < STRIP_CELL_H);
    assert!(TITLE_BUTTON <= TITLE_H);
    assert!(SCROLL_THUMB_W < SCROLLBAR_W);
};

// ── Windows: popovers and dialogs (`kit::form`, mockup B) ─────────────────

/// Width of a popover.
/// The height a long list that builds only its rows in view assumes is
/// visible before it has reported its own (the Customize window's Command
/// List).
pub const LIST_FIRST_VIEW_H: f32 = 480.0;
pub const FORM_W: f32 = 290.0;
/// Height of a row, a section bar and a choice field.
pub const FORM_ROW_H: f32 = 18.0;
/// Room above a section bar.
pub const FORM_SECTION_GAP: f32 = 3.0;
/// Room between two rows, so stacked choice fields do not touch.
pub const FORM_ROW_GAP: f32 = 1.0;
/// Room under a section bar, so its first row (a choice field) does not
/// touch it.
pub const FORM_SECTION_GAP_BELOW: f32 = 3.0;
/// Where a row's label (and a section's) starts.
pub const FORM_LABEL_X: f32 = 4.0;
/// Size of a check box.
pub const FORM_CHECK: f32 = 12.0;
/// Gap from a check box to its label.
pub const FORM_CHECK_GAP: f32 = 5.0;
/// Where a label after a check box starts: a hint lines up with it.
pub const FORM_CHECK_LABEL_X: f32 = FORM_LABEL_X + FORM_CHECK + FORM_CHECK_GAP;
/// A popover's title from its left edge.
pub const FORM_TITLE_X: f32 = 8.0;
/// Room after the close button in a popover's head.
pub const FORM_HEAD_PAD_RIGHT: f32 = 2.0;
/// Side of the close button in a popover's head.
pub const FORM_CLOSE: f32 = 19.0;
/// Padding of a popover's body: top, right, bottom, left.
pub const FORM_BODY_PAD_TOP: f32 = 4.0;
pub const FORM_BODY_PAD_RIGHT: f32 = 10.0;
pub const FORM_BODY_PAD_BOTTOM: f32 = 8.0;
pub const FORM_BODY_PAD_LEFT: f32 = 8.0;
/// A popover's drop shadow: offset down, blur and opacity.
pub const FORM_SHADOW_Y: f32 = 3.0;
pub const FORM_SHADOW_BLUR: f32 = 10.0;
pub const FORM_SHADOW_ALPHA: f32 = 0.35;
/// The deeper drop shadow of the active dialog over the drawing.
pub const TOOL_SHADOW_Y: f32 = 8.0;
pub const TOOL_SHADOW_BLUR: f32 = 24.0;
pub const TOOL_SHADOW_ALPHA: f32 = 0.55;
/// Text inset in a choice field, and the size of its caret.
pub const FORM_SELECT_TEXT_X: f32 = 2.0;
pub const FORM_CARET: f32 = 9.0;
/// Choice tiles: height, gap between them, inner padding, room above and
/// below the row, the icon box and its gap to the label.
pub const FORM_TILE_H: f32 = 30.0;
pub const FORM_TILE_GAP: f32 = 4.0;
pub const FORM_TILE_PAD: f32 = 4.0;
/// The same as below them, so the tiles sit midway between the section
/// bar above and the one below.
pub const FORM_TILES_TOP: f32 = 2.0;
pub const FORM_TILES_BOTTOM: f32 = 2.0;
pub const FORM_TILE_ICON_W: f32 = 30.0;
pub const FORM_TILE_ICON_H: f32 = 20.0;
pub const FORM_TILE_ICON_GAP: f32 = 6.0;
/// The chosen tile's accent fill: its opacity on a dark and a light theme.
pub const FORM_TILE_FILL_DARK: f32 = 0.16;
pub const FORM_TILE_FILL_LIGHT: f32 = 0.10;
/// A footer's padding: top and bottom, right, left.
pub const FORM_FOOTER_PAD_Y: f32 = 3.0;
pub const FORM_FOOTER_PAD_RIGHT: f32 = 10.0;
pub const FORM_FOOTER_PAD_LEFT: f32 = 8.0;
/// Room above a text button that follows the rows.
pub const FORM_BUTTON_GAP: f32 = 4.0;
/// A text button: height, side padding and corner radius.
pub const FORM_BUTTON_H: f32 = 22.0;
pub const FORM_BUTTON_PAD_X: f32 = 8.0;
pub const FORM_BUTTON_RADIUS: f32 = 2.0;

/// The Customize window's columns: the tree's and the Command List's
/// widths (the properties take the rest).
pub const CUI_TREE_W: f32 = 290.0;
/// The same of the Keyboard shortcuts page, whose rows start with their
/// keys and which has no Command List, and the room for those keys.
pub const CUI_KEYS_W: f32 = 440.0;
pub const CUI_KEY_W: f32 = 132.0;
pub const CUI_LIST_W: f32 = 270.0;
/// The Properties page: the width of a column of ticks.
pub const PROPS_TICK_W: f32 = 72.0;
/// The room inside each column of the Customize window's surface: left
/// and top, right and bottom.
pub const CUI_COLUMN_PAD: [f32; 2] = [8.0, 6.0];
/// The Customize preview: the room round it for its shadow, and how wide
/// it fades out at its edges.
pub const CUI_SHADOW_ROOM: f32 = 12.0;
pub const CUI_FADE_W: f32 = 72.0;

/// A row of a tree with indent guides: its height and corners, the indent
/// per level and the width of a fold caret's cell.
pub const TREE_ROW_H: f32 = 28.0;
pub const TREE_ROW_RADIUS: f32 = 6.0;
pub const TREE_INDENT: f32 = 16.0;
pub const TREE_CARET_W: f32 = 18.0;
/// The ⋯ button at such a row's end: its side, corners and icon.
pub const MORE_BUTTON: f32 = 22.0;
pub const MORE_RADIUS: f32 = 4.0;
pub const MORE_ICON: f32 = 14.0;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_measurement_is_whole_pixels() {
        for v in [
            STRIP_BODY_W,
            STRIP_W,
            STRIP_CELL_H,
            STRIP_ICON,
            STRIP_GROUP_PAD,
            TITLE_H,
            SPLITTER_H,
            ROW_H,
            CATEGORY_H,
            NAME_COL_W,
            INDENT,
            GRID_INSET_L,
            GRID_INSET_R,
            SCROLLBAR_W,
            SCROLL_THUMB_W,
            TAB_BAR_H,
            TAB_H,
            MENU_ITEM_H,
        ] {
            assert_eq!(v.fract(), 0.0, "{v}");
        }
    }
}
