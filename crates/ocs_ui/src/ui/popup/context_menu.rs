//! Viewport right-click context menu — the *model*.
//!
//! `build_context_menu` is a pure function from the app's current state
//! (`MenuContext`) and the customization file's right-click menus to the
//! rows the menu shows (`ContextMenu`). It knows nothing about iced: the
//! view renders the rows, and the keyboard handler in `update` walks the
//! same rows to resolve Up/Down/Enter/mnemonic picks, so what the user sees
//! and what a keypress selects can never diverge.
//!
//! Which menu shows, and how a file's items become rows with what changes
//! from moment to moment added (the command's keywords, Recent Input,
//! Repeat's last command, …), is in `shortcut_rows`. An earlier version's
//! changes to the idle menu (`MenuCustomization`) are still read, and
//! carried over into the file's menus (`cui::shortcut::migrate`).

use crate::command::CmdOption;
use crate::scene::parametric_constraints::ConstraintId;
use crate::scene::pick::grip::GripEditMode;
pub use crate::scene::pick::selection_state::SubmenuId;
use crate::snap::SnapType;
use crate::t;

mod shortcut_rows;
pub use shortcut_rows::alias_for;

/// Fixed row height used by the renderer, so `ContextMenu::default_row_y`
/// (which anchors the default row under the cursor) agrees with the layout.
pub const MENU_ROW_H: f32 = crate::ui::style::kit_metrics::MENU_ITEM_H;
/// Height of a separator row (1 px line plus its vertical padding).
pub const MENU_SEP_H: f32 = crate::ui::style::kit_metrics::MENU_SEPARATOR_H;
/// Vertical padding inside the menu panel above the first row.
pub const MENU_PAD_TOP: f32 = crate::ui::style::kit_metrics::MENU_PAD_Y;
/// The row layout the renderer uses, for sizing the menu to its widest row:
/// side padding, icon gutter, gap after it, indent of a submenu's items,
/// least gap before a hint or check, and the check and caret.
const ROW_PAD_LEFT: f32 = crate::ui::style::kit_metrics::TOOL_GAP;
const ROW_PAD_RIGHT: f32 = crate::ui::style::kit_metrics::MENU_PAD_X;
const GUTTER_W: f32 = 18.0;
const GUTTER_GAP: f32 = 4.0;
const CHILD_INDENT: f32 = 14.0;
const END_GAP: f32 = 16.0;
const CHECK_W: f32 = 10.0;
const CARET_W: f32 = 9.0;
/// How many recent entries the Recent Input / Repeat lists show.
pub const RECENT_LIMIT: usize = 10;
/// Longest recalled entry the menu shows, in characters. A script or plugin
/// can dispatch a whole expression, and the menu is as wide as its widest
/// entry, closed submenus included.
const RECENT_LABEL_MAX: usize = 40;

/// A recalled command or token as the menu shows it: its first line, cut to
/// `RECENT_LABEL_MAX` characters with an ellipsis. The action keeps it whole.
fn recent_label(entry: &str) -> String {
    let line = entry.lines().next().unwrap_or("").trim_end();
    let more = line.len() < entry.trim_end().len();
    let mut out: String = line.chars().take(RECENT_LABEL_MAX).collect();
    if more || line.chars().count() > RECENT_LABEL_MAX {
        out.push('…');
    }
    out
}

/// Glyph drawn in a row's icon gutter (commercial solutions show one for object snaps
/// and the navigation rows).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuIcon {
    Snap(SnapType),
    Mtp,
    /// Monochrome interface glyph, drawn in the text colour.
    Chrome(&'static [u8]),
    /// A command's ribbon icon, drawn in its own colours.
    Tool(&'static [u8]),
}

/// What a grip-menu row does (the grip-mode shortcut menu of commercial solutions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GripMenuCmd {
    Stretch,
    Move,
    Rotate,
    Scale,
    Mirror,
    BasePoint,
    CopyToggle,
    Undo,
    Exit,
}

/// Everything a menu row can do. Translated into the app's existing messages
/// by `OpenCADStudio::on_context_menu_pick`, so a row does exactly what the
/// equivalent typed input / shortcut does.
#[derive(Clone, Debug, PartialEq)]
pub enum MenuAction {
    /// Enter — finish / accept the current step (`CommandFinalize`).
    Enter,
    /// Escape — cancel the running command (`CommandEscape`).
    Cancel,
    /// Feed a command option keyword (`CommandOptionPick`). Empty = Enter.
    Option(String),
    /// Re-feed a recent typed token (point, distance, keyword) to the
    /// running command.
    FeedInput(String),
    /// Run a command line string (`Message::Command`).
    Command(String),
    /// Run a menu-bar line (`Message::MenuCommand`).
    MenuLine(String),
    /// One-shot "Mid Between 2 Points" snap override.
    Mtp,
    /// One-shot base point and offset modifier.
    From,
    /// One-shot object snap override for the next pick.
    SnapOverride(SnapType),
    /// Next pick ignores object snaps.
    SnapOverrideNone,
    DeleteSelected,
    SelectSimilar,
    InvertSelection,
    DeselectAll,
    QuickSelect,
    Properties,
    Options,
    Undo,
    Redo,
    DrawOrderPickRef(bool),
    ConstraintDelete(ConstraintId),
    Grip(GripMenuCmd),
    /// Expand / collapse an accordion submenu (never "picked" as a command).
    ToggleSubmenu(SubmenuId),
    /// Edit this menu in place: hide rows, add commands.
    Customize,
    /// A selection dropped by a right-button drag: move it, copy it, or
    /// paste it as a block at the drop point.
    DropMove,
    DropCopy,
    DropBlock,
    /// A plugin's own entry (plugin API v53): hand the pick of `entry` with
    /// the selection to plugin `plugin`.
    Plugin {
        plugin: String,
        entry: String,
    },
}

/// One selectable row.
#[derive(Clone, Debug, PartialEq)]
pub struct MenuItem {
    pub label: String,
    /// Right-aligned keyword hint, e.g. `"C"` for Close, `"⏎"` for the Enter
    /// row. Teaches the typed shortcut without cluttering the label.
    pub hint: Option<String>,
    /// Uppercase letter that picks this row from the keyboard while the menu
    /// is open. Derived from the option keyword's first character.
    pub mnemonic: Option<char>,
    pub action: MenuAction,
    /// The row Enter picks when nothing is highlighted; rendered bold and
    /// anchored under the cursor when the menu opens.
    pub default: bool,
    pub enabled: bool,
    /// Rendered with a leading check mark (toggle / current-state rows).
    pub checked: bool,
    /// Glyph in the icon gutter.
    pub icon: Option<MenuIcon>,
}

impl MenuItem {
    fn new(label: impl Into<String>, action: MenuAction) -> Self {
        Self {
            label: label.into(),
            hint: None,
            mnemonic: None,
            action,
            default: false,
            enabled: true,
            checked: false,
            icon: None,
        }
    }

    fn icon(mut self, icon: MenuIcon) -> Self {
        self.icon = Some(icon);
        self
    }

    /// The command's ribbon icon, when the ribbon has one.
    fn command_icon(mut self, command: &str) -> Self {
        self.icon = command_icon(command);
        self
    }

    fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    fn mnemonic(mut self, ch: Option<char>) -> Self {
        self.mnemonic = ch;
        self
    }

    fn default(mut self) -> Self {
        self.default = true;
        self
    }

    fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    fn checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuRow {
    Item(MenuItem),
    Separator,
    Submenu {
        id: SubmenuId,
        label: String,
        /// The letter that opens it; `None`: its label's first.
        mnemonic: Option<char>,
        icon: Option<MenuIcon>,
        items: Vec<MenuItem>,
        open: bool,
    },
}

/// The ribbon icon of the command a menu line starts (`DRAWORDER F` has
/// DRAWORDER's).
fn command_icon(command: &str) -> Option<MenuIcon> {
    crate::ui::command_table::command_icon(command).map(MenuIcon::Tool)
}

/// A keyboard-navigable row in display order: either an item or a submenu
/// header. Separators and the children of collapsed submenus are skipped.
#[derive(Clone, Debug, PartialEq)]
pub struct Selectable {
    pub action: MenuAction,
    pub mnemonic: Option<char>,
    pub enabled: bool,
    /// `Some(id)` for a submenu header row.
    pub header: Option<SubmenuId>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ContextMenu {
    pub rows: Vec<MenuRow>,
    pub width: f32,
}

impl ContextMenu {
    /// Keyboard-navigable rows in display order. The index into this list is
    /// the highlight index kept in `ContextMenuUi::highlighted`.
    pub fn selectable(&self) -> Vec<Selectable> {
        let mut out = Vec::new();
        for row in &self.rows {
            match row {
                MenuRow::Item(item) => out.push(Selectable {
                    action: item.action.clone(),
                    mnemonic: item.mnemonic,
                    enabled: item.enabled,
                    header: None,
                }),
                MenuRow::Separator => {}
                MenuRow::Submenu {
                    id,
                    items,
                    open,
                    label,
                    mnemonic,
                    ..
                } => {
                    out.push(Selectable {
                        action: MenuAction::ToggleSubmenu(*id),
                        mnemonic: header_letter(label, *mnemonic),
                        enabled: !items.is_empty(),
                        header: Some(*id),
                    });
                    if *open {
                        for item in items {
                            out.push(Selectable {
                                action: item.action.clone(),
                                mnemonic: item.mnemonic,
                                enabled: item.enabled,
                                header: None,
                            });
                        }
                    }
                }
            }
        }
        out
    }

    /// Index (into `selectable()`) of the default row, else the first row.
    pub fn default_index(&self) -> usize {
        let mut idx = 0;
        for row in &self.rows {
            match row {
                MenuRow::Item(item) => {
                    if item.default {
                        return idx;
                    }
                    idx += 1;
                }
                MenuRow::Separator => {}
                MenuRow::Submenu { items, open, .. } => {
                    idx += 1;
                    if *open {
                        for item in items {
                            if item.default {
                                return idx;
                            }
                            idx += 1;
                        }
                    }
                }
            }
        }
        0
    }

    /// The enabled row whose mnemonic is `ch`, searching forward from (and
    /// excluding) `from` and wrapping, so repeated presses cycle through rows
    /// sharing a letter (PLINE's CEnter / CLose both answer to `C`).
    pub fn find_mnemonic(&self, ch: char, from: Option<usize>) -> Option<usize> {
        let ch = ch.to_uppercase().next().unwrap_or(ch);
        let rows = self.selectable();
        if rows.is_empty() {
            return None;
        }
        let start = from.map_or(0, |f| (f + 1) % rows.len());
        (0..rows.len())
            .map(|k| (start + k) % rows.len())
            .find(|&i| rows[i].enabled && rows[i].mnemonic == Some(ch))
    }

    /// Vertical offset from the panel's top edge to the top of the default
    /// row, using the renderer's fixed row metrics.
    pub fn default_row_y(&self) -> f32 {
        // The rows start inside the panel's border.
        let first = MENU_PAD_TOP + crate::ui::style::kit_metrics::LINE;
        let mut y = first;
        for row in &self.rows {
            match row {
                MenuRow::Item(item) => {
                    if item.default {
                        return y;
                    }
                    y += MENU_ROW_H;
                }
                MenuRow::Separator => y += MENU_SEP_H,
                MenuRow::Submenu { items, open, .. } => {
                    y += MENU_ROW_H;
                    if *open {
                        for item in items {
                            if item.default {
                                return y;
                            }
                            y += MENU_ROW_H;
                        }
                    }
                }
            }
        }
        first
    }

    /// Top of the open submenu's own row, from the panel's top edge, when
    /// its entries open beside the menu: where its flyout starts. `None`
    /// while no submenu with entries is open.
    pub fn open_submenu_row_y(&self) -> Option<f32> {
        let mut y = MENU_PAD_TOP + crate::ui::style::kit_metrics::LINE;
        for row in &self.rows {
            match row {
                MenuRow::Item(_) => y += MENU_ROW_H,
                MenuRow::Separator => y += MENU_SEP_H,
                MenuRow::Submenu {
                    open: true, items, ..
                } if !items.is_empty() => return Some(y),
                MenuRow::Submenu { open, items, .. } => {
                    y += MENU_ROW_H;
                    if *open {
                        y += items.len() as f32 * MENU_ROW_H;
                    }
                }
            }
        }
        None
    }

    /// Total panel height (rows plus the panel's vertical padding and its
    /// border, which the rows stay inside).
    pub fn height(&self) -> f32 {
        let mut h = MENU_PAD_TOP * 2.0 + 2.0 * crate::ui::style::kit_metrics::LINE;
        for row in &self.rows {
            match row {
                MenuRow::Item(_) => h += MENU_ROW_H,
                MenuRow::Separator => h += MENU_SEP_H,
                MenuRow::Submenu { items, open, .. } => {
                    h += MENU_ROW_H;
                    if *open {
                        h += items.len() as f32 * MENU_ROW_H;
                    }
                }
            }
        }
        h
    }

    /// As wide as the widest row, with its hint or check (a submenu's
    /// items count even while it is closed, so opening it keeps the width).
    fn fit_width(&self) -> f32 {
        use crate::ui::style::text_metrics::width;
        let item_w = |item: &MenuItem, indent: f32| {
            let mut end = 0.0;
            if let Some(hint) = &item.hint {
                end += GUTTER_GAP + width(hint, crate::ui::style::text::UI, false);
            }
            if item.checked {
                end += GUTTER_GAP + CHECK_W;
            }
            if end > 0.0 {
                end += END_GAP - GUTTER_GAP;
            }
            indent + width(&item.label, crate::ui::style::text::UI, item.default) + end
        };
        let widest = self
            .rows
            .iter()
            .map(|row| match row {
                MenuRow::Item(item) => item_w(item, 0.0),
                MenuRow::Separator => 0.0,
                MenuRow::Submenu { label, items, .. } => {
                    items.iter().map(|item| item_w(item, CHILD_INDENT)).fold(
                        width(label, crate::ui::style::text::UI, false) + END_GAP + CARET_W,
                        f32::max,
                    )
                }
            })
            .fold(0.0, f32::max);
        // The panel's border on both sides.
        ROW_PAD_LEFT + GUTTER_W + GUTTER_GAP + widest + ROW_PAD_RIGHT + 2.0
    }
}

/// State of a grip edit the menu was opened over.
#[derive(Clone, Debug, PartialEq)]
pub struct GripMenuContext {
    pub mode: GripEditMode,
    pub copy_on: bool,
    /// The grip has been dragged away from its origin (Undo snaps it back).
    pub moved: bool,
}

/// Inputs the builder needs, gathered by `OpenCADStudio::context_menu_context`.
#[derive(Clone, Debug)]
pub enum MenuContext {
    /// A command is running: its current step's options.
    Command {
        options: Vec<CmdOption>,
        /// The step takes a point pick (the M2P override applies).
        has_point_step: bool,
        /// Recently typed tokens (newest first) for the Recent Input submenu.
        recent_inputs: Vec<String>,
    },
    /// Nothing running.
    Idle {
        has_selection: bool,
        /// The object menus the selection may add to the Edit menu, the
        /// first the customization has: `OBJECTS_<kind>` for several
        /// objects of one kind, then `OBJECT_<kind>`.
        object_menus: Vec<String>,
        /// Exactly one block reference is selected; `Some(true)` when it is
        /// a dynamic block (Reset Block applies).
        single_block: Option<bool>,
        /// That block reference is an external reference: its xref rows
        /// are offered instead of the block ones.
        single_xref: bool,
        /// Exactly one OLE object carrying an extractable document or table is selected.
        single_ole: bool,
        selected_constraint: Option<ConstraintId>,
        isolation_active: bool,
        /// Recently run commands, newest first.
        recent_cmds: Vec<String>,
        clipboard_nonempty: bool,
        undo_label: Option<String>,
        redo_label: Option<String>,
        props_open: bool,
        /// The drawing's saved selection filters, by name.
        saved_filters: Vec<String>,
    },
    /// A grip is hot / being dragged.
    Grip(GripMenuContext),
    /// The Object Snap menu (Shift+right-click).
    Snap,
}

/// The Customize row the menus with nothing running end with: it opens the
/// Customize window on the menu.
pub fn customize_row() -> MenuRow {
    MenuRow::Item(
        MenuItem::new(
            crate::tr!("context-menu", "customize"),
            MenuAction::Customize,
        )
        .icon(MenuIcon::Chrome(crate::ui::icons::GEAR)),
    )
}

/// The rows of the right-click menu `cui` holds for `ctx`, with
/// `open_submenu` expanded. `known` answers whether a command line starts
/// something OCS has (a row whose command it lacks is greyed), `diesel`
/// works out a label's DIESEL, and `group` is the partial file the workspace
/// in use comes from.
pub fn build_context_menu(
    cui: &crate::ui::cui::CuiFile,
    ctx: &MenuContext,
    known: &dyn Fn(&str) -> bool,
    diesel: &dyn Fn(&str) -> String,
    open_submenu: Option<SubmenuId>,
    group: Option<&str>,
) -> ContextMenu {
    let mut rows = shortcut_rows::rows(cui, ctx, known, diesel, open_submenu, group);
    // The menus whose rows have no keywords of their own: each row's first
    // letter picks it (shared letters cycle).
    if matches!(ctx, MenuContext::Idle { .. } | MenuContext::Snap) {
        give_mnemonics(&mut rows);
    }
    // An option of the running command has its letter to itself.
    if let MenuContext::Command { options, .. } = ctx {
        let taken: Vec<char> = options
            .iter()
            .filter_map(|option| mnemonic_for(&option.keyword))
            .collect();
        for row in &mut rows {
            let letter = match row {
                MenuRow::Item(item) if !matches!(item.action, MenuAction::Option(_)) => {
                    &mut item.mnemonic
                }
                _ => continue,
            };
            *letter = letter.filter(|c| !taken.contains(c));
        }
    }
    ContextMenu::from_rows(rows)
}

/// The letter that opens submenu `label`: its own, else its first.
pub fn header_letter(label: &str, own: Option<char>) -> Option<char> {
    own.or_else(|| {
        label
            .chars()
            .find(|c| c.is_alphanumeric())
            .and_then(|c| c.to_uppercase().next())
    })
}

/// Where in `label` the `letter` that picks its row is underlined: at the
/// start of a word if it can be.
pub fn letter_at(label: &str, letter: Option<char>) -> Option<usize> {
    let letter = letter?;
    let is_it = |c: char| c.to_uppercase().next() == Some(letter);
    let mut before = ' ';
    let mut first = None;
    for (at, c) in label.char_indices() {
        if is_it(c) {
            if !before.is_alphanumeric() {
                return Some(at);
            }
            first = first.or(Some(at));
        }
        before = c;
    }
    first
}

impl ContextMenu {
    /// A menu of `rows`, as wide as they need.
    pub fn from_rows(rows: Vec<MenuRow>) -> Self {
        let mut menu = ContextMenu { rows, width: 0.0 };
        menu.width = menu.fit_width();
        menu
    }
}

/// Rows without a letter take the first letter of their label, so every row
/// of a menu can be picked from the keyboard (shared letters cycle).
pub fn give_mnemonics(rows: &mut [MenuRow]) {
    let first = |label: &str| {
        label
            .chars()
            .find(|c| c.is_alphanumeric())
            .map(|c| c.to_uppercase().next().unwrap_or(c))
    };
    for row in rows {
        match row {
            MenuRow::Item(item) if item.mnemonic.is_none() => item.mnemonic = first(&item.label),
            MenuRow::Submenu { items, .. } => {
                for item in items.iter_mut().filter(|item| item.mnemonic.is_none()) {
                    item.mnemonic = first(&item.label);
                }
            }
            _ => {}
        }
    }
}

/// Keyboard letter for an option keyword: its first ASCII alphanumeric.
fn mnemonic_for(keyword: &str) -> Option<char> {
    keyword
        .chars()
        .find(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
}

/// Recent Input ▸ — always listed (commercial solutions keep the entry even when there
/// is nothing to recall yet; it is simply disabled then).
fn recent_input_submenu(mut items: Vec<MenuItem>, open_submenu: Option<SubmenuId>) -> MenuRow {
    for item in &mut items {
        item.label = recent_label(&item.label);
    }
    MenuRow::Submenu {
        id: SubmenuId::RecentInput,
        label: t!("Recent Input").into_owned(),
        mnemonic: None,
        icon: Some(MenuIcon::Tool(include_bytes!(
            "../../../../../assets/icons/recent_input.svg"
        ))),
        items,
        open: open_submenu == Some(SubmenuId::RecentInput),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Labels are translated at build time, so expectations go through the
    /// same catalog (tests run under whatever UI language the host has).
    fn tl(source: &str) -> String {
        t!(source).into_owned()
    }

    /// The shipped menu for `ctx`, every command known.
    fn build(ctx: &MenuContext, open: Option<SubmenuId>) -> ContextMenu {
        build_context_menu(
            crate::ui::cui::main_cui(),
            ctx,
            &|_| true,
            &str::to_string,
            open,
            None,
        )
    }

    fn labels(menu: &ContextMenu) -> Vec<String> {
        let mut out = Vec::new();
        for row in &menu.rows {
            match row {
                MenuRow::Item(item) => out.push(item.label.clone()),
                MenuRow::Separator => out.push("---".into()),
                MenuRow::Submenu {
                    label, items, open, ..
                } => {
                    out.push(format!("{label} >"));
                    if *open {
                        out.extend(items.iter().map(|i| format!("  {}", i.label)));
                    }
                }
            }
        }
        out
    }

    fn actions(menu: &ContextMenu) -> Vec<MenuAction> {
        menu.selectable().into_iter().map(|s| s.action).collect()
    }

    fn item_at(menu: &ContextMenu, idx: usize) -> &MenuItem {
        match &menu.rows[idx] {
            MenuRow::Item(item) => item,
            other => panic!("expected item at {idx}, got {other:?}"),
        }
    }

    fn line_ctx() -> MenuContext {
        MenuContext::Command {
            options: vec![CmdOption::new("Close", "C"), CmdOption::new("Undo", "U")],
            has_point_step: true,
            recent_inputs: Vec::new(),
        }
    }

    #[test]
    fn command_menu_lists_options_with_hints() {
        let menu = build(&line_ctx(), None);
        // Enter / Cancel, the keywords, then the recall / snap helpers and
        // the navigation rows.
        assert_eq!(
            labels(&menu),
            vec![
                crate::tr!("context-menu", "enter"),
                tl("Cancel"),
                "---".into(),
                tl("Close"),
                tl("Undo"),
                "---".into(),
                format!("{} >", tl("Recent Input")),
                format!("{} >", tl("Snap Overrides")),
                "---".into(),
                tl("Pan"),
                tl("Zoom"),
            ]
        );
        let close = item_at(&menu, 3);
        assert_eq!(close.hint.as_deref(), Some("C"));
        assert_eq!(close.mnemonic, Some('C'));
        assert_eq!(close.action, MenuAction::Option("C".into()));
        assert!(item_at(&menu, 0).default);
        assert_eq!(menu.default_index(), 0);
        // As wide as its widest row with that row's hint.
        assert!(menu.width > 0.0 && menu.width == menu.fit_width());
    }

    #[test]
    fn enter_option_becomes_default_row() {
        let ctx = MenuContext::Command {
            options: vec![CmdOption::new("Arc", "A"), CmdOption::enter("Done")],
            has_point_step: false,
            recent_inputs: Vec::new(),
        };
        let menu = build(&ctx, None);
        // The finish option is the Enter row itself — listed once, as "Enter".
        let done = item_at(&menu, 0);
        assert_eq!(done.label, crate::tr!("context-menu", "enter"));
        assert!(done.default);
        assert_eq!(done.action, MenuAction::Enter);
        assert_eq!(done.hint.as_deref(), Some("⏎"));
        assert_eq!(
            actions(&menu)[..4],
            [
                MenuAction::Enter,
                MenuAction::Cancel,
                MenuAction::Option("A".into()),
                MenuAction::ToggleSubmenu(SubmenuId::RecentInput),
            ]
        );
        // A default value shows on the Enter row as its hint (OFFSET <dist>).
        let ctx = MenuContext::Command {
            options: vec![CmdOption::enter("<0.5000>")],
            has_point_step: false,
            recent_inputs: Vec::new(),
        };
        let menu = build(&ctx, None);
        assert_eq!(item_at(&menu, 0).hint.as_deref(), Some("<0.5000>"));
    }

    #[test]
    fn command_menu_without_options_has_only_enter_cancel() {
        let ctx = MenuContext::Command {
            options: Vec::new(),
            has_point_step: false,
            recent_inputs: Vec::new(),
        };
        let menu = build(&ctx, None);
        assert_eq!(
            actions(&menu),
            vec![
                MenuAction::Enter,
                MenuAction::Cancel,
                MenuAction::ToggleSubmenu(SubmenuId::RecentInput),
                MenuAction::Command("'PAN".into()),
                MenuAction::Command("'ZOOM DYNAMIC".into()),
            ]
        );
        // Nothing to recall yet: the Recent Input header is disabled.
        assert!(!menu.selectable()[2].enabled);
    }

    #[test]
    fn recent_input_submenu_lists_tokens_when_open() {
        let ctx = MenuContext::Command {
            options: Vec::new(),
            has_point_step: false,
            recent_inputs: vec!["10,20".into(), "C".into()],
        };
        let closed = build(&ctx, None);
        assert_eq!(
            actions(&closed)[..3],
            [
                MenuAction::Enter,
                MenuAction::Cancel,
                MenuAction::ToggleSubmenu(SubmenuId::RecentInput)
            ]
        );
        assert!(closed.selectable()[2].enabled);
        let open = build(&ctx, Some(SubmenuId::RecentInput));
        assert_eq!(
            actions(&open)[..5],
            [
                MenuAction::Enter,
                MenuAction::Cancel,
                MenuAction::ToggleSubmenu(SubmenuId::RecentInput),
                MenuAction::FeedInput("10,20".into()),
                MenuAction::FeedInput("C".into()),
            ]
        );
    }

    #[test]
    fn snap_overrides_submenu_lists_every_object_snap() {
        let ctx = MenuContext::Command {
            options: Vec::new(),
            has_point_step: true,
            recent_inputs: Vec::new(),
        };
        let menu = build(&ctx, Some(SubmenuId::SnapOverrides));
        let acts = actions(&menu);
        assert!(acts.contains(&MenuAction::Mtp));
        assert!(acts.contains(&MenuAction::From));
        for &(t, _, _) in crate::snap::ALL_SNAP_MODES {
            assert!(acts.contains(&MenuAction::SnapOverride(t)), "missing {t:?}");
        }
        assert!(acts.contains(&MenuAction::SnapOverrideNone));
        assert!(acts.contains(&MenuAction::Command("OSNAP".into())));
        // An entity-pick step offers no snap overrides.
        let ctx = MenuContext::Command {
            options: Vec::new(),
            has_point_step: false,
            recent_inputs: Vec::new(),
        };
        let menu = build(&ctx, None);
        assert!(!actions(&menu).contains(&MenuAction::ToggleSubmenu(SubmenuId::SnapOverrides)));
    }

    fn idle_ctx(has_selection: bool) -> MenuContext {
        MenuContext::Idle {
            has_selection,
            object_menus: Vec::new(),
            single_block: None,
            single_xref: false,
            single_ole: false,
            selected_constraint: None,
            isolation_active: false,
            recent_cmds: vec!["LINE".into(), "CIRCLE".into()],
            clipboard_nonempty: false,
            undo_label: Some("LINE".into()),
            redo_label: None,
            props_open: false,
            saved_filters: Vec::new(),
        }
    }

    #[test]
    fn a_long_recalled_command_does_not_widen_the_menu() {
        let short = build(&idle_ctx(false), None).width;
        let long = "(command \"_.-INSERT\" \"BLOCK_A\" ".repeat(20) + "\n(princ)";
        let mut ctx = idle_ctx(false);
        if let MenuContext::Idle { recent_cmds: r, .. } = &mut ctx {
            r.insert(1, long.clone());
        }
        let menu = build(&ctx, Some(SubmenuId::RecentInput));
        assert!(menu.width < short * 1.5, "{} vs {short}", menu.width);
        let entry = menu
            .rows
            .iter()
            .find_map(|r| match r {
                MenuRow::Submenu {
                    id: SubmenuId::RecentInput,
                    items,
                    ..
                } => items.get(1).cloned(),
                _ => None,
            })
            .unwrap();
        assert!(entry.label.chars().count() <= RECENT_LABEL_MAX + 1 && entry.label.ends_with('…'));
        assert_eq!(entry.action, MenuAction::Command(long.to_uppercase()));
    }

    #[test]
    fn idle_menu_without_selection_has_repeat_default() {
        let menu = build(&idle_ctx(false), None);
        let first = item_at(&menu, 0);
        assert_eq!(first.action, MenuAction::Command("LINE".into()));
        assert!(first.default);
        assert_eq!(menu.default_index(), 0);
        let acts = actions(&menu);
        assert!(acts.contains(&MenuAction::Command("PAN".into())));
        assert!(acts.contains(&MenuAction::Options));
        assert!(!acts.contains(&MenuAction::DeleteSelected));
        assert!(!acts.contains(&MenuAction::DeselectAll));
    }

    #[test]
    fn a_single_selected_hatch_offers_edit_hatch_first() {
        let mut ctx = idle_ctx(true);
        let MenuContext::Idle { object_menus, .. } = &mut ctx else {
            unreachable!()
        };
        *object_menus = vec!["OBJECT_HATCH".into()];
        let acts = actions(&build(&ctx, None));
        let edit = acts
            .iter()
            .position(|a| *a == MenuAction::Command("HATCHEDIT".into()))
            .expect("Edit Hatch offered");
        let erase = acts
            .iter()
            .position(|a| *a == MenuAction::DeleteSelected)
            .unwrap();
        assert!(edit < erase, "Edit Hatch leads the selection block");
        assert_eq!(
            acts[edit + 1],
            MenuAction::Command("HATCHGENERATEBOUNDARY".into()),
            "its boundary comes right after"
        );

        let other = actions(&build(&idle_ctx(true), None));
        assert!(!other.contains(&MenuAction::Command("HATCHEDIT".into())));
        assert!(!other.contains(&MenuAction::Command("HATCHGENERATEBOUNDARY".into())));
    }

    #[test]
    fn selection_menu_lists_modify_actions() {
        let menu = build(&idle_ctx(true), Some(SubmenuId::DrawOrder));
        let acts = actions(&menu);
        for want in [
            MenuAction::DeleteSelected,
            MenuAction::Command("MOVE".into()),
            MenuAction::Command("COPY".into()),
            MenuAction::Command("SCALE".into()),
            MenuAction::Command("ROTATE".into()),
            MenuAction::Command("MIRROR".into()),
            MenuAction::ToggleSubmenu(SubmenuId::DrawOrder),
            MenuAction::Command("DRAWORDER F".into()),
            MenuAction::DrawOrderPickRef(false),
            MenuAction::SelectSimilar,
            MenuAction::DeselectAll,
        ] {
            assert!(acts.contains(&want), "missing {want:?} in {acts:?}");
        }
    }

    #[test]
    fn clipboard_rows_disabled_when_empty() {
        let menu = build(&idle_ctx(false), Some(SubmenuId::Clipboard));
        let sel = menu.selectable();
        let paste = sel
            .iter()
            .find(|s| s.action == MenuAction::Command("PASTECLIP".into()))
            .expect("paste row");
        assert!(!paste.enabled);
        let cut = sel
            .iter()
            .find(|s| s.action == MenuAction::Command("CUTCLIP".into()))
            .expect("cut row");
        assert!(!cut.enabled);
    }

    #[test]
    fn cut_with_base_point_row_needs_a_selection() {
        for has_selection in [false, true] {
            let menu = build(&idle_ctx(has_selection), Some(SubmenuId::Clipboard));
            let row = menu
                .selectable()
                .into_iter()
                .find(|s| s.action == MenuAction::Command("CUTBASE".into()))
                .expect("cut with base point row");
            assert_eq!(row.enabled, has_selection);
        }
    }

    #[test]
    fn undo_row_uses_history_label() {
        let menu = build(&idle_ctx(false), None);
        let rows = labels(&menu);
        let line = tl("Line");
        let label = if line == "Line" { "LINE" } else { &line };
        let undo = t!("Undo %{label}", label = label).into_owned();
        assert!(rows.contains(&undo), "{rows:?}");
        let sel = menu.selectable();
        let redo = sel
            .iter()
            .find(|s| s.action == MenuAction::Redo)
            .expect("redo row");
        assert!(!redo.enabled);
        let undo = sel
            .iter()
            .find(|s| s.action == MenuAction::Undo)
            .expect("undo row");
        assert!(undo.enabled);
    }

    #[test]
    fn block_context_menu_keeps_command_tokens_separate_from_labels() {
        let mut ctx = idle_ctx(true);
        let MenuContext::Idle {
            recent_cmds,
            undo_label,
            redo_label,
            ..
        } = &mut ctx
        else {
            unreachable!()
        };
        *recent_cmds = vec!["-BEDIT".into(), "BPARAMETER".into(), "MY_MACRO_6234".into()];
        *undo_label = Some("Edit block OCS_REF".into());
        *redo_label = Some("BPARAMETER".into());
        let menu = build(&ctx, Some(SubmenuId::RecentInput));
        let MenuRow::Submenu { items, .. } = &menu.rows[1] else {
            panic!()
        };
        for (i, verb, title) in [
            (0, "-BEDIT", "Block Editor"),
            (1, "BPARAMETER", "Parameter"),
        ] {
            let name = tl(title);
            assert_eq!(items[i].label, if name == title { verb } else { &name });
            assert_eq!(items[i].action, MenuAction::Command(verb.into()));
            assert_eq!(items[i].mnemonic, Some('B'));
        }
        assert_eq!(items[2].label, "MY_MACRO_6234");
        assert_eq!(
            item_at(&menu, 0).label,
            t!("Repeat %{last}", last = items[0].label.clone())
        );
        assert!(
            labels(&menu).contains(&t!("Undo %{label}", label = "Edit block OCS_REF").into_owned())
        );
        assert!(labels(&menu)
            .contains(&t!("Redo %{label}", label = items[1].label.clone()).into_owned()));
    }

    #[test]
    fn block_option_shows_the_menu_key_and_sends_the_full_keyword() {
        let ctx = MenuContext::Command {
            options: vec![CmdOption::new("Reposition", "Reposition")],
            has_point_step: false,
            recent_inputs: vec!["LINE".into()],
        };
        let menu = build(&ctx, Some(SubmenuId::RecentInput));
        let option = item_at(&menu, 3);
        assert_eq!(option.label, tl("Reposition"));
        assert_eq!(option.hint.as_deref(), Some("R"));
        assert_eq!(option.mnemonic, Some('R'));
        assert_eq!(option.action, MenuAction::Option("Reposition".into()));
        // During a command, recalled inputs are data, even if a token is a command name.
        assert!(labels(&menu).contains(&"  LINE".to_string()));
        assert!(actions(&menu).contains(&MenuAction::FeedInput("LINE".into())));
    }

    #[test]
    fn selectable_skips_separators_and_closed_submenus() {
        let menu = build(&idle_ctx(false), None);
        let sel = menu.selectable();
        assert!(sel
            .iter()
            .all(|s| s.action != MenuAction::Command("PASTECLIP".into())));
        assert!(sel.iter().any(|s| s.header == Some(SubmenuId::Clipboard)));
        let open = build(&idle_ctx(false), Some(SubmenuId::Clipboard));
        assert!(open
            .selectable()
            .iter()
            .any(|s| s.action == MenuAction::Command("PASTECLIP".into())));
    }

    #[test]
    fn find_mnemonic_cycles_duplicates() {
        let ctx = MenuContext::Command {
            options: vec![
                CmdOption::new("Angle", "A"),
                CmdOption::new("CEnter", "CE"),
                CmdOption::new("CLose", "CL"),
            ],
            has_point_step: false,
            recent_inputs: Vec::new(),
        };
        let menu = build(&ctx, None);
        // rows: Enter(0) Cancel(1) Angle(2) CEnter(3) CLose(4) …
        assert_eq!(menu.find_mnemonic('c', None), Some(3));
        assert_eq!(menu.find_mnemonic('C', Some(3)), Some(4));
        assert_eq!(menu.find_mnemonic('C', Some(4)), Some(3));
        assert_eq!(menu.find_mnemonic('7', None), None);
    }

    #[test]
    fn default_row_y_accounts_for_separators() {
        let menu = build(&line_ctx(), None);
        assert_eq!(
            menu.default_row_y(),
            MENU_PAD_TOP + crate::ui::style::kit_metrics::LINE
        );
        let menu = build(&idle_ctx(false), None);
        assert_eq!(
            menu.default_row_y(),
            MENU_PAD_TOP + crate::ui::style::kit_metrics::LINE
        );
        // 12 items (Filter... among them) + 3 submenu headers + 6
        // separators, plus panel padding. No saved filters: no submenu.
        let expected = MENU_PAD_TOP * 2.0
            + 2.0 * crate::ui::style::kit_metrics::LINE
            + 15.0 * MENU_ROW_H
            + 6.0 * MENU_SEP_H;
        assert_eq!(menu.height(), expected);
    }

    #[test]
    fn grip_menu_marks_current_mode() {
        let menu = build(
            &MenuContext::Grip(GripMenuContext {
                mode: GripEditMode::Stretch,
                copy_on: true,
                moved: false,
            }),
            None,
        );
        assert_eq!(item_at(&menu, 0).action, MenuAction::Enter);
        assert!(item_at(&menu, 2).checked);
        let sel = menu.selectable();
        let stretch = sel
            .iter()
            .position(|s| s.action == MenuAction::Grip(GripMenuCmd::Stretch))
            .unwrap();
        assert_eq!(stretch, 1);
        let undo = sel
            .iter()
            .find(|s| s.action == MenuAction::Grip(GripMenuCmd::Undo))
            .unwrap();
        assert!(!undo.enabled);
    }

    /// The selection's object menu leads the Edit menu; a row whose
    /// command OCS lacks is greyed; several objects of one kind take the
    /// plural menu.
    #[test]
    fn object_menus_join_the_edit_menu() {
        let mut ctx = idle_ctx(true);
        let MenuContext::Idle { object_menus, .. } = &mut ctx else {
            unreachable!()
        };
        *object_menus = vec!["OBJECT_LWPOLYLINE".into()];
        let known = |line: &str| !line.to_ascii_uppercase().contains("PEDIT");
        let menu = build_context_menu(
            crate::ui::cui::main_cui(),
            &ctx,
            &known,
            &str::to_string,
            None,
            None,
        );
        let sel = menu.selectable();
        let edit = sel
            .iter()
            .position(|s| s.action == MenuAction::Command("PEDIT".into()))
            .expect("Edit Polyline");
        let erase = sel
            .iter()
            .position(|s| s.action == MenuAction::DeleteSelected)
            .unwrap();
        assert!(edit < erase);
        assert!(!sel[edit].enabled);

        let MenuContext::Idle { object_menus, .. } = &mut ctx else {
            unreachable!()
        };
        *object_menus = vec!["OBJECTS_DIMENSION".into(), "OBJECT_DIMENSION".into()];
        let acts = actions(&build(&ctx, None));
        assert!(acts.contains(&MenuAction::Command("DIMDISASSOCIATE".into())));
    }

    /// A loaded file's Default menu: alone in its own workspaces; in OCS's
    /// only its rows OCS's menu lacks and that run.
    #[test]
    fn a_loaded_menu_shows_nothing_twice() {
        use crate::ui::cui::{main_cui, merge::Cui, CuiFile, Menu, MenuItem as Entry, Tool};
        let row = |title: &str, command: &str| {
            Entry::Item(Tool {
                title: title.into(),
                command: command.into(),
                ..Tool::default()
            })
        };
        let file = CuiFile {
            group: "ET".into(),
            shortcut_menus: vec![Menu {
                alias: "cmTheirs".into(),
                title: "Theirs".into(),
                aliases: vec!["CMDEFAULT".into()],
                items: vec![
                    row("P&an", "'_pan"),
                    row("&Options...", "^C^C_options"),
                    row("Wheel", "'_nosuchwheel"),
                    row("Draw a circle", "^C^C_circle"),
                ],
                ..Menu::default()
            }],
            ..CuiFile::default()
        };
        let cui = Cui::new(main_cui().clone(), vec![file], CuiFile::default());
        let known = |line: &str| !line.to_ascii_uppercase().contains("NOSUCH");
        let labels = |group: Option<&str>| -> Vec<String> {
            build_context_menu(
                cui.resolved(),
                &idle_ctx(false),
                &known,
                &str::to_string,
                None,
                group,
            )
            .rows
            .into_iter()
            .filter_map(|row| match row {
                MenuRow::Item(item) => Some(item.label),
                _ => None,
            })
            .collect()
        };
        let mut both: Vec<String> = build(&idle_ctx(false), None)
            .rows
            .into_iter()
            .filter_map(|row| match row {
                MenuRow::Item(item) => Some(item.label),
                _ => None,
            })
            .collect();
        both.push("Draw a circle".into());
        assert_eq!(labels(None), both);
        assert_eq!(labels(Some("ET")).len(), 4);
    }
}

/// The changes an earlier version kept in its settings for the menu shown
/// with no command running: read, and carried over once.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MenuCustomization {
    /// Keys of the rows taken out (a row's command, else its action; see
    /// `cui::shortcut::legacy_key`).
    pub hidden: Vec<String>,
    /// Commands added, as (label, command line), shown after Recent Input.
    pub custom: Vec<(String, String)>,
}

/// The command a user's entry carries when it is a separator line.
pub const MENU_SEPARATOR: &str = "--";

/// The group of plugin entries the idle menu ends with: a separator, then
/// one row per `(plugin id, entry id, label)`. Empty for no entries.
pub fn plugin_rows(entries: Vec<(String, String, String)>) -> Vec<MenuRow> {
    if entries.is_empty() {
        return Vec::new();
    }
    std::iter::once(MenuRow::Separator)
        .chain(entries.into_iter().map(|(plugin, entry, label)| {
            MenuRow::Item(MenuItem::new(label, MenuAction::Plugin { plugin, entry }))
        }))
        .collect()
}

/// The menu a selection dropped by a right-button drag opens.
pub fn drop_rows() -> Vec<MenuRow> {
    let mut rows = vec![
        MenuRow::Item(
            MenuItem::new(t!("Move Here").into_owned(), MenuAction::DropMove)
                .command_icon("MOVE")
                .default(),
        ),
        MenuRow::Item(
            MenuItem::new(t!("Copy Here").into_owned(), MenuAction::DropCopy).command_icon("COPY"),
        ),
        MenuRow::Item(
            MenuItem::new(t!("Paste as Block").into_owned(), MenuAction::DropBlock)
                .command_icon("PASTEBLOCK"),
        ),
        MenuRow::Separator,
        MenuRow::Item(MenuItem::new(t!("Cancel").into_owned(), MenuAction::Cancel).hint("Esc")),
    ];
    give_mnemonics(&mut rows);
    rows
}

/// No separator leads, ends or doubles up.
fn tidy_separators(rows: Vec<MenuRow>) -> Vec<MenuRow> {
    let mut tidy: Vec<MenuRow> = Vec::with_capacity(rows.len());
    for row in rows {
        let separator = matches!(row, MenuRow::Separator);
        if separator
            && tidy
                .last()
                .is_none_or(|last| matches!(last, MenuRow::Separator))
        {
            continue;
        }
        tidy.push(row);
    }
    if matches!(tidy.last(), Some(MenuRow::Separator)) {
        tidy.pop();
    }
    tidy
}
