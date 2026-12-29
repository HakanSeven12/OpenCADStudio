//! Viewport right-click context menu — the *model*.
//!
//! `build_context_menu` is a pure function from the app's current state
//! (`MenuContext`) to the rows the menu shows (`ContextMenu`). It knows nothing
//! about iced: the view renders the rows, and the keyboard handler in `update`
//! walks the same rows to resolve Up/Down/Enter/mnemonic picks, so what the
//! user sees and what a keypress selects can never diverge.
//!
//! The layout covers the shortcut menus of commercial solutions, which the user base already
//! knows: while a command runs the menu offers Enter / Cancel / the command's
//! own keyword options (with the keyword shown as a hint, so the menu also
//! teaches the typed shortcut); when idle it offers Repeat / Recent Input /
//! Clipboard / Undo-Redo / Isolate / Pan-Zoom / selection tools; during a grip
//! edit it offers the grip modes.

use crate::command::CmdOption;
use crate::scene::parametric_constraints::ConstraintId;
use crate::scene::pick::grip::GripEditMode;
use crate::snap::SnapType;
use crate::t;
pub use crate::scene::pick::selection_state::SubmenuId;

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
    Plugin { plugin: String, entry: String },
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
        icon: Option<MenuIcon>,
        items: Vec<MenuItem>,
        open: bool,
    },
}

/// The ribbon icon of the command a menu line starts (`DRAWORDER F` has
/// DRAWORDER's).
fn command_icon(command: &str) -> Option<MenuIcon> {
    crate::modules::registry::command_icon(command.split_whitespace().next()?).map(MenuIcon::Tool)
}

/// A context-menu row's own icon, for a row no ribbon command stands for.
macro_rules! menu_art {
    ($file:literal) => {
        MenuIcon::Tool(include_bytes!(concat!("../../../../../assets/icons/", $file)))
    };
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
                    ..
                } => {
                    out.push(Selectable {
                        action: MenuAction::ToggleSubmenu(*id),
                        mnemonic: label
                            .chars()
                            .find(|c| c.is_alphanumeric())
                            .and_then(|c| c.to_uppercase().next()),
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
                MenuRow::Submenu { open: true, items, .. } if !items.is_empty() => return Some(y),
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
        /// Exactly one hatch is selected: its edit row is offered.
        single_hatch: bool,
        /// Exactly one multileader is selected: its leader rows are offered.
        single_mleader: bool,
        /// Exactly one block reference is selected: its block rows are
        /// offered; `Some(true)` when it is a dynamic block (Reset Block).
        single_block: Option<bool>,
        /// That block reference is an external reference: its xref rows
        /// are offered instead of the block ones.
        single_xref: bool,
        /// Exactly one OLE object carrying an extractable document or table is selected.
        single_ole: bool,
        /// A keynote legend is the only object selected.
        keynote_legend: bool,
        /// Exactly one composite surface is selected: its edit row is offered.
        single_composite: bool,
        /// Exactly one layout viewport is selected, or a table or balloon of
        /// its parts: the rows listing its parts are offered.
        single_viewport: bool,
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
}

/// Build the menu rows for `ctx`, with `open_submenu` expanded.
pub fn build_context_menu(ctx: &MenuContext, open_submenu: Option<SubmenuId>) -> ContextMenu {
    let rows = match ctx {
        MenuContext::Command {
            options,
            has_point_step,
            recent_inputs,
        } => command_rows(options, *has_point_step, recent_inputs, open_submenu),
        MenuContext::Idle {
            has_selection,
            single_hatch,
            single_mleader,
            single_block,
            single_xref,
            single_ole,
            keynote_legend,
            single_composite,
            single_viewport,
            selected_constraint,
            isolation_active,
            recent_cmds,
            clipboard_nonempty,
            undo_label,
            redo_label,
            props_open,
            saved_filters,
        } => idle_rows(
            *has_selection,
            *single_hatch,
            *single_mleader,
            *single_block,
            *single_xref,
            *single_ole,
            *keynote_legend,
            *single_composite,
            *single_viewport,
            *selected_constraint,
            *isolation_active,
            recent_cmds,
            *clipboard_nonempty,
            undo_label.as_deref(),
            redo_label.as_deref(),
            *props_open,
            saved_filters,
            open_submenu,
        ),
        MenuContext::Grip(grip) => grip_rows(grip),
    };
    let idle = matches!(ctx, MenuContext::Idle { .. });
    let mut rows = rows;
    if idle {
        give_mnemonics(&mut rows);
    }
    ContextMenu::from_rows(rows)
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

/// A row that runs a menu-bar line; `None` greys it out.
pub fn menu_line_item(
    label: String,
    line: Option<String>,
    hint: String,
    icon: Option<&'static [u8]>,
) -> MenuItem {
    let enabled = line.is_some();
    let mut item =
        MenuItem::new(label, MenuAction::MenuLine(line.unwrap_or_default())).enabled(enabled);
    if !hint.is_empty() {
        item = item.hint(hint);
    }
    item.icon = icon.map(MenuIcon::Tool);
    item
}

/// Keyboard letter for an option keyword: its first ASCII alphanumeric.
fn mnemonic_for(keyword: &str) -> Option<char> {
    keyword
        .chars()
        .find(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_uppercase())
}

fn command_rows(
    options: &[CmdOption],
    has_point_step: bool,
    recent_inputs: &[String],
    open_submenu: Option<SubmenuId>,
) -> Vec<MenuRow> {
    let mut rows = Vec::new();
    // Ordered by how often a drafter reaches for each row: Enter / Cancel
    // under the pointer, the command's own keywords right below them (the
    // choices that change from step to step), then the recall and snap
    // helpers, and the transparent navigation commands last.
    //
    // A command may name its own finish action (PLINE "Done", OFFSET's
    // "<0.5000>" default). That row *is* Enter: it is not listed twice, and
    // a default value is shown as the Enter row's hint.
    let finish = options.iter().find(|o| o.keyword.is_empty());
    let enter_hint = match finish {
        Some(o) if o.label.starts_with('<') => o.label.clone(),
        _ => "⏎".to_string(),
    };
    rows.push(MenuRow::Item(
        MenuItem::new(t!("Enter").into_owned(), MenuAction::Enter)
            .hint(enter_hint)
            .default(),
    ));
    rows.push(MenuRow::Item(
        MenuItem::new(t!("Cancel").into_owned(), MenuAction::Cancel).hint("Esc"),
    ));

    let keyword_opts: Vec<&CmdOption> = options.iter().filter(|o| !o.keyword.is_empty()).collect();
    if !keyword_opts.is_empty() {
        rows.push(MenuRow::Separator);
        for opt in keyword_opts {
            rows.push(MenuRow::Item(
                MenuItem::new(opt.label.clone(), MenuAction::Option(opt.keyword.clone()))
                    .hint(opt.keyword.clone())
                    .mnemonic(mnemonic_for(&opt.keyword)),
            ));
        }
    }

    rows.push(MenuRow::Separator);
    rows.push(recent_input_submenu(
        recent_inputs
            .iter()
            .take(RECENT_LIMIT)
            .map(|tok| MenuItem::new(tok.clone(), MenuAction::FeedInput(tok.clone())))
            .collect(),
        open_submenu,
    ));
    if has_point_step {
        rows.push(MenuRow::Submenu {
            id: SubmenuId::SnapOverrides,
            label: t!("Snap Overrides").into_owned(),
            icon: command_icon("OSNAP"),
            items: snap_override_items(),
            open: open_submenu == Some(SubmenuId::SnapOverrides),
        });
    }

    rows.push(MenuRow::Separator);
    rows.extend(navigation_rows(true));
    rows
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
        icon: Some(menu_art!("recent_input.svg")),
        items,
        open: open_submenu == Some(SubmenuId::RecentInput),
    }
}

/// Snap Overrides ▸: one-shot object snaps for the next pick, in the
/// grouping (M2P / FROM, then the edge snaps, the curve snaps, the relation snaps,
/// None) plus the settings dialog.
fn snap_override_items() -> Vec<MenuItem> {
    let snap = |label: &str, t: SnapType| {
        MenuItem::new(t!(label).into_owned(), MenuAction::SnapOverride(t)).icon(MenuIcon::Snap(t))
    };
    vec![
        MenuItem::new(t!("Mid Between 2 Points").into_owned(), MenuAction::Mtp).icon(MenuIcon::Mtp),
        MenuItem::new(t!("From").into_owned(), MenuAction::From)
            .icon(MenuIcon::Chrome(crate::ui::icons::from_icon())),
        snap("Endpoint", SnapType::Endpoint),
        snap("Midpoint", SnapType::Midpoint),
        snap("Intersection", SnapType::Intersection),
        snap("Apparent Intersection", SnapType::ApparentIntersection),
        snap("Extension", SnapType::Extension),
        snap("Center", SnapType::Center),
        snap("Geometric Center", SnapType::GeometricCenter),
        snap("Quadrant", SnapType::Quadrant),
        snap("Tangent", SnapType::Tangent),
        snap("Perpendicular", SnapType::Perpendicular),
        snap("Parallel", SnapType::Parallel),
        snap("Node", SnapType::Node),
        snap("Insertion", SnapType::Insertion),
        snap("Nearest", SnapType::Nearest),
        MenuItem::new(t!("None").into_owned(), MenuAction::SnapOverrideNone),
        MenuItem::new(
            t!("Osnap Settings...").into_owned(),
            MenuAction::Command("OSNAP".to_string()),
        ),
    ]
}

/// Pan / Zoom rows. While a command runs they execute transparently (the
/// `'` prefix, as in commercial solutions) so the command resumes afterwards.
fn navigation_rows(transparent: bool) -> Vec<MenuRow> {
    let prefix = if transparent { "'" } else { "" };
    vec![
        MenuRow::Item(
            MenuItem::new(
                t!("Pan").into_owned(),
                MenuAction::Command(format!("{prefix}PAN")),
            )
            .icon(MenuIcon::Chrome(crate::ui::icons::pan_icon())),
        ),
        MenuRow::Item(
            MenuItem::new(
                t!("Zoom").into_owned(),
                MenuAction::Command(format!("{prefix}ZOOM DYNAMIC")),
            )
            .icon(MenuIcon::Chrome(crate::ui::icons::zoom_icon())),
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
fn idle_rows(
    has_selection: bool,
    single_hatch: bool,
    single_mleader: bool,
    single_block: Option<bool>,
    single_xref: bool,
    single_ole: bool,
    keynote_legend: bool,
    single_composite: bool,
    single_viewport: bool,
    selected_constraint: Option<ConstraintId>,
    isolation_active: bool,
    recent_cmds: &[String],
    clipboard_nonempty: bool,
    undo_label: Option<&str>,
    redo_label: Option<&str>,
    props_open: bool,
    saved_filters: &[String],
    open_submenu: Option<SubmenuId>,
) -> Vec<MenuRow> {
    let cmd = |label: String, name: &str| {
        MenuItem::new(label, MenuAction::Command(name.to_string())).command_icon(name)
    };
    let mut rows = Vec::new();

    // ── Repeat / Recent Input ──────────────────────────────────────────
    if let Some(last) = recent_cmds.first() {
        rows.push(MenuRow::Item(
            MenuItem::new(
                t!("Repeat %{last}", last = recent_label(last)).into_owned(),
                MenuAction::Command(last.to_uppercase()),
            )
            .command_icon(last)
            .default(),
        ));
    }
    rows.push(recent_input_submenu(
        recent_cmds
            .iter()
            .take(RECENT_LIMIT)
            .map(|c| {
                MenuItem::new(c.clone(), MenuAction::Command(c.to_uppercase())).command_icon(c)
            })
            .collect(),
        open_submenu,
    ));
    rows.push(MenuRow::Separator);

    // ── Clipboard ──────────────────────────────────────────────────────
    rows.push(MenuRow::Submenu {
        id: SubmenuId::Clipboard,
        label: t!("Clipboard").into_owned(),
        icon: command_icon("PASTECLIP"),
        items: vec![
            cmd(t!("Cut").into_owned(), "CUTCLIP").enabled(has_selection),
            cmd(t!("Copy").into_owned(), "COPYCLIP").enabled(has_selection),
            cmd(t!("Copy with Base Point").into_owned(), "COPYBASE").enabled(has_selection),
            cmd(t!("Cut with Base Point").into_owned(), "CUTBASE").enabled(has_selection),
            cmd(t!("Paste").into_owned(), "PASTECLIP").enabled(clipboard_nonempty),
            cmd(t!("Paste as Block").into_owned(), "PASTEBLOCK").enabled(clipboard_nonempty),
            cmd(
                t!("Paste to Original Coordinates").into_owned(),
                "PASTEORIG",
            )
            .enabled(clipboard_nonempty),
        ],
        open: open_submenu == Some(SubmenuId::Clipboard),
    });
    rows.push(MenuRow::Separator);

    // ── Undo / Redo ────────────────────────────────────────────────────
    let undo = match undo_label {
        Some(label) => t!("Undo %{label}", label = label.to_string()).into_owned(),
        None => t!("Undo").into_owned(),
    };
    let redo = match redo_label {
        Some(label) => t!("Redo %{label}", label = label.to_string()).into_owned(),
        None => t!("Redo").into_owned(),
    };
    rows.push(MenuRow::Item(
        MenuItem::new(undo, MenuAction::Undo)
            .icon(MenuIcon::Chrome(crate::ui::icons::undo_icon()))
            .hint("Ctrl+Z")
            .enabled(undo_label.is_some()),
    ));
    rows.push(MenuRow::Item(
        MenuItem::new(redo, MenuAction::Redo)
            .icon(MenuIcon::Chrome(crate::ui::icons::redo_icon()))
            .hint("Ctrl+Y")
            .enabled(redo_label.is_some()),
    ));
    rows.push(MenuRow::Separator);

    // ── Selection edit block (the "Edit" shortcut menu of commercial solutions) ──
    if has_selection {
        // An object-specific edit leads the block, as commercial solutions
        // list "Hatch Edit..." first for a selected hatch.
        if single_hatch {
            rows.push(MenuRow::Item(cmd(
                t!("Edit Hatch").into_owned(),
                "HATCHEDIT",
            )));
            rows.push(MenuRow::Item(cmd(
                t!("Generate Hatch Boundary").into_owned(),
                "HATCHGENERATEBOUNDARY",
            )));
        }
        if single_mleader {
            rows.push(MenuRow::Item(cmd(
                t!("Add Leader").into_owned(),
                "AIMLEADEREDITADD",
            )));
            rows.push(MenuRow::Item(cmd(
                t!("Remove Leader").into_owned(),
                "AIMLEADEREDITREMOVE",
            )));
        }
        if single_block.is_some() && single_xref {
            rows.push(MenuRow::Item(cmd(
                t!("Edit Xref In-place").into_owned(),
                "REFEDIT",
            )));
            rows.push(MenuRow::Item(cmd(t!("Open Xref").into_owned(), "XOPEN")));
        } else if let Some(dynamic) = single_block {
            rows.push(MenuRow::Item(cmd(
                t!("Block Editor").into_owned(),
                "BEDIT",
            )));
            rows.push(MenuRow::Item(cmd(
                t!("Edit Block In-place").into_owned(),
                "REFEDIT",
            )));
            if dynamic {
                rows.push(MenuRow::Item(cmd(
                    t!("Reset Block").into_owned(),
                    "RESETBLOCK",
                )));
            }
        }
        if single_ole {
            #[cfg(not(target_arch = "wasm32"))]
            rows.push(MenuRow::Item(cmd(
                crate::tr!("ole-props", "ctx-open"),
                "OLEOPEN",
            )));
            rows.push(MenuRow::Item(cmd(
                crate::tr!("ole-props", "ctx-export"),
                "OLEEXPORT",
            )));
            rows.push(MenuRow::Item(cmd(
                crate::tr!("ole-props", "ctx-to-table"),
                "OLETOTABLE",
            )));
        }
        if keynote_legend {
            rows.push(MenuRow::Item(cmd(
                t!("Update Legend").into_owned(),
                "KEYNOTE UPDATE",
            )));
        }
        if single_composite {
            rows.push(MenuRow::Item(cmd(
                t!("Edit Composite Surface...").into_owned(),
                "CREATECOMPOSITESURFACE",
            )));
        }
        if single_viewport {
            rows.push(MenuRow::Item(cmd(
                t!("View Title").into_owned(),
                "VIEWTITLE",
            )));
            rows.push(MenuRow::Item(cmd(t!("Scale Bar").into_owned(), "SCALEBAR")));
            rows.push(MenuRow::Item(cmd(t!("Parts List").into_owned(), "PARTSLIST")));
            rows.push(MenuRow::Item(cmd(t!("Auto Balloon").into_owned(), "AUTOBALLOON")));
            rows.push(MenuRow::Item(cmd(t!("Edit Parts List").into_owned(), "PARTSLISTEDIT")));
        }
        rows.push(MenuRow::Item(
            MenuItem::new(t!("Erase").into_owned(), MenuAction::DeleteSelected)
                .command_icon("ERASE"),
        ));
        rows.push(MenuRow::Item(cmd(t!("Move").into_owned(), "MOVE")));
        rows.push(MenuRow::Item(cmd(
            t!("Copy Selection").into_owned(),
            "COPY",
        )));
        rows.push(MenuRow::Item(cmd(t!("Scale").into_owned(), "SCALE")));
        rows.push(MenuRow::Item(cmd(t!("Rotate").into_owned(), "ROTATE")));
        rows.push(MenuRow::Item(cmd(t!("Mirror").into_owned(), "MIRROR")));
        rows.push(MenuRow::Submenu {
            id: SubmenuId::DrawOrder,
            label: t!("Draw Order").into_owned(),
            icon: command_icon("DRAWORDER_FRONT"),
            items: vec![
                cmd(t!("Bring to Front").into_owned(), "DRAWORDER F"),
                cmd(t!("Send to Back").into_owned(), "DRAWORDER B")
                    .icon(menu_art!("modify_draworder_back.svg")),
                MenuItem::new(
                    t!("Bring Above Object").into_owned(),
                    MenuAction::DrawOrderPickRef(true),
                )
                .icon(menu_art!("modify_draworder_above.svg")),
                MenuItem::new(
                    t!("Send Under Object").into_owned(),
                    MenuAction::DrawOrderPickRef(false),
                )
                .icon(menu_art!("modify_draworder_under.svg")),
            ],
            open: open_submenu == Some(SubmenuId::DrawOrder),
        });
        rows.push(MenuRow::Separator);
    } else if let Some(id) = selected_constraint {
        // A selected constraint-glyph pill gets a minimal edit block — none
        // of the entity actions above apply to it.
        rows.push(MenuRow::Item(MenuItem::new(
            t!("Delete").into_owned(),
            MenuAction::ConstraintDelete(id),
        )));
        rows.push(MenuRow::Separator);
    }

    // ── Isolate ────────────────────────────────────────────────────────
    rows.push(MenuRow::Submenu {
        id: SubmenuId::Isolate,
        label: t!("Isolate").into_owned(),
        icon: Some(MenuIcon::Chrome(crate::ui::icons::ST_ISOLATE)),
        items: vec![
            cmd(t!("Isolate Objects").into_owned(), "ISOLATEOBJECTS").enabled(has_selection),
            cmd(t!("Hide Objects").into_owned(), "HIDEOBJECTS").enabled(has_selection),
            cmd(t!("End Object Isolation").into_owned(), "UNISOLATEOBJECTS")
                .enabled(isolation_active),
        ],
        open: open_submenu == Some(SubmenuId::Isolate),
    });
    rows.push(MenuRow::Separator);

    // ── Navigation ─────────────────────────────────────────────────────
    rows.extend(navigation_rows(false));
    // The edit menu is long already; Zoom Extents stays on the idle menu
    // (and on the middle button's double-click), as in commercial solutions.
    if !has_selection {
        rows.push(MenuRow::Item(cmd(
            t!("Zoom Extents").into_owned(),
            "ZOOM EXTENTS",
        )));
    }
    rows.push(MenuRow::Separator);

    // ── Selection tools ────────────────────────────────────────────────
    if has_selection {
        rows.push(MenuRow::Item(
            MenuItem::new(t!("Select Similar").into_owned(), MenuAction::SelectSimilar)
                .icon(menu_art!("select_similar.svg")),
        ));
        rows.push(MenuRow::Item(
            MenuItem::new(t!("Invert Selection").into_owned(), MenuAction::InvertSelection)
                .icon(menu_art!("select_invert.svg")),
        ));
        rows.push(MenuRow::Item(
            MenuItem::new(t!("Deselect All").into_owned(), MenuAction::DeselectAll)
                .icon(menu_art!("select_none.svg")),
        ));
    }
    if !has_selection {
        rows.push(MenuRow::Item(cmd(
            t!("Select All").into_owned(),
            "SELECTALL",
        )));
    }
    rows.push(MenuRow::Item(
        MenuItem::new(t!("Quick Select...").into_owned(), MenuAction::QuickSelect)
            .command_icon("QSELECT"),
    ));
    rows.push(MenuRow::Item(cmd(t!("Filter...").into_owned(), "FILTER")));
    // The drawing's saved filters open below the row, in the menu (#2611):
    // one click applies one, no dialog.
    if !saved_filters.is_empty() {
        rows.push(MenuRow::Submenu {
            id: SubmenuId::SavedFilters,
            label: t!("Apply saved filter").into_owned(),
            icon: command_icon("FILTER"),
            items: saved_filters
                .iter()
                .map(|name| cmd(name.clone(), &format!("FILTER {name}")))
                .collect(),
            open: open_submenu == Some(SubmenuId::SavedFilters),
        });
    }
    // Count the selected objects, or start a count.
    rows.push(MenuRow::Item(if has_selection {
        cmd(t!("Count Selection").into_owned(), "COUNT _C")
    } else {
        cmd(t!("Count").into_owned(), "COUNT")
    }));
    rows.push(MenuRow::Separator);

    // ── Panels ─────────────────────────────────────────────────────────
    rows.push(MenuRow::Item(
        MenuItem::new(t!("Properties").into_owned(), MenuAction::Properties)
            .command_icon("PROPERTIES")
            .checked(props_open),
    ));
    rows.push(MenuRow::Item(
        MenuItem::new(t!("Options...").into_owned(), MenuAction::Options).command_icon("OPTIONS"),
    ));
    rows
}

fn grip_rows(grip: &GripMenuContext) -> Vec<MenuRow> {
    let g = |label: String, cmd: GripMenuCmd| {
        let command = match cmd {
            GripMenuCmd::Stretch => "STRETCH",
            GripMenuCmd::Move => "MOVE",
            GripMenuCmd::Rotate => "ROTATE",
            GripMenuCmd::Scale => "SCALE",
            GripMenuCmd::Mirror => "MIRROR",
            GripMenuCmd::CopyToggle => "COPY",
            GripMenuCmd::BasePoint | GripMenuCmd::Undo | GripMenuCmd::Exit => "",
        };
        MenuItem::new(label, MenuAction::Grip(cmd)).command_icon(command)
    };
    vec![
        MenuRow::Item(
            MenuItem::new(t!("Enter").into_owned(), MenuAction::Enter)
                .hint("⏎")
                .default(),
        ),
        MenuRow::Separator,
        MenuRow::Item(
            g(t!("Stretch").into_owned(), GripMenuCmd::Stretch)
                .checked(matches!(grip.mode, GripEditMode::Stretch)),
        ),
        MenuRow::Item(g(t!("Move").into_owned(), GripMenuCmd::Move)),
        MenuRow::Item(g(t!("Rotate").into_owned(), GripMenuCmd::Rotate)),
        MenuRow::Item(g(t!("Scale").into_owned(), GripMenuCmd::Scale)),
        MenuRow::Item(g(t!("Mirror").into_owned(), GripMenuCmd::Mirror)),
        MenuRow::Separator,
        MenuRow::Item(g(t!("Base Point").into_owned(), GripMenuCmd::BasePoint)),
        MenuRow::Item(g(t!("Copy").into_owned(), GripMenuCmd::CopyToggle).checked(grip.copy_on)),
        MenuRow::Item(g(t!("Undo").into_owned(), GripMenuCmd::Undo).enabled(grip.moved)),
        MenuRow::Separator,
        MenuRow::Item(g(t!("Exit").into_owned(), GripMenuCmd::Exit).hint("Esc")),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Labels are translated at build time, so expectations go through the
    /// same catalog (tests run under whatever UI language the host has).
    fn tl(source: &str) -> String {
        t!(source).into_owned()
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
        let menu = build_context_menu(&line_ctx(), None);
        // Enter / Cancel, the keywords, then the recall / snap helpers and
        // the navigation rows.
        assert_eq!(
            labels(&menu),
            vec![
                tl("Enter"),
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
        let menu = build_context_menu(&ctx, None);
        // The finish option is the Enter row itself — listed once, as "Enter".
        let done = item_at(&menu, 0);
        assert_eq!(done.label, tl("Enter"));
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
        let menu = build_context_menu(&ctx, None);
        assert_eq!(item_at(&menu, 0).hint.as_deref(), Some("<0.5000>"));
    }

    #[test]
    fn command_menu_without_options_has_only_enter_cancel() {
        let ctx = MenuContext::Command {
            options: Vec::new(),
            has_point_step: false,
            recent_inputs: Vec::new(),
        };
        let menu = build_context_menu(&ctx, None);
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
        let closed = build_context_menu(&ctx, None);
        assert_eq!(
            actions(&closed)[..3],
            [
                MenuAction::Enter,
                MenuAction::Cancel,
                MenuAction::ToggleSubmenu(SubmenuId::RecentInput)
            ]
        );
        assert!(closed.selectable()[2].enabled);
        let open = build_context_menu(&ctx, Some(SubmenuId::RecentInput));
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
        let menu = build_context_menu(&ctx, Some(SubmenuId::SnapOverrides));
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
        let menu = build_context_menu(&ctx, None);
        assert!(!actions(&menu).contains(&MenuAction::ToggleSubmenu(SubmenuId::SnapOverrides)));
    }

    fn idle_ctx(has_selection: bool) -> MenuContext {
        MenuContext::Idle {
            has_selection,
            single_hatch: false,
            single_mleader: false,
            single_block: None,
            single_xref: false,
            single_ole: false,
            keynote_legend: false,
            single_composite: false,
            single_viewport: false,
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
        let short = build_context_menu(&idle_ctx(false), None).width;
        let long = "(command \"_.-INSERT\" \"BLOCK_A\" ".repeat(20) + "\n(princ)";
        let mut ctx = idle_ctx(false);
        if let MenuContext::Idle { recent_cmds: r, .. } = &mut ctx {
            r.insert(1, long.clone());
        }
        let menu = build_context_menu(&ctx, Some(SubmenuId::RecentInput));
        assert!(menu.width < short * 1.5, "{} vs {short}", menu.width);
        let entry = menu
            .rows
            .iter()
            .find_map(|r| match r {
                MenuRow::Submenu { id: SubmenuId::RecentInput, items, .. } => items.get(1).cloned(),
                _ => None,
            })
            .unwrap();
        assert!(entry.label.chars().count() <= RECENT_LABEL_MAX + 1 && entry.label.ends_with('…'));
        assert_eq!(entry.action, MenuAction::Command(long.to_uppercase()));
    }

    #[test]
    fn idle_menu_without_selection_has_repeat_default() {
        let menu = build_context_menu(&idle_ctx(false), None);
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
        let MenuContext::Idle { single_hatch, .. } = &mut ctx else {
            unreachable!()
        };
        *single_hatch = true;
        let acts = actions(&build_context_menu(&ctx, None));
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

        let other = actions(&build_context_menu(&idle_ctx(true), None));
        assert!(!other.contains(&MenuAction::Command("HATCHEDIT".into())));
        assert!(!other.contains(&MenuAction::Command("HATCHGENERATEBOUNDARY".into())));
    }

    #[test]
    fn selection_menu_lists_modify_actions() {
        let menu = build_context_menu(&idle_ctx(true), Some(SubmenuId::DrawOrder));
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
        let menu = build_context_menu(&idle_ctx(false), Some(SubmenuId::Clipboard));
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
            let menu = build_context_menu(&idle_ctx(has_selection), Some(SubmenuId::Clipboard));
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
        let menu = build_context_menu(&idle_ctx(false), None);
        let rows = labels(&menu);
        let undo = t!("Undo %{label}", label = "LINE").into_owned();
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
    fn selectable_skips_separators_and_closed_submenus() {
        let menu = build_context_menu(&idle_ctx(false), None);
        let sel = menu.selectable();
        assert!(sel
            .iter()
            .all(|s| s.action != MenuAction::Command("PASTECLIP".into())));
        assert!(sel.iter().any(|s| s.header == Some(SubmenuId::Clipboard)));
        let open = build_context_menu(&idle_ctx(false), Some(SubmenuId::Clipboard));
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
        let menu = build_context_menu(&ctx, None);
        // rows: Enter(0) Cancel(1) Angle(2) CEnter(3) CLose(4) …
        assert_eq!(menu.find_mnemonic('c', None), Some(3));
        assert_eq!(menu.find_mnemonic('C', Some(3)), Some(4));
        assert_eq!(menu.find_mnemonic('C', Some(4)), Some(3));
        assert_eq!(menu.find_mnemonic('Z', None), None);
    }

    #[test]
    fn default_row_y_accounts_for_separators() {
        let menu = build_context_menu(&line_ctx(), None);
        assert_eq!(
            menu.default_row_y(),
            MENU_PAD_TOP + crate::ui::style::kit_metrics::LINE
        );
        let menu = build_context_menu(&idle_ctx(false), None);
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
        let menu = build_context_menu(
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
}

/// The user's changes to the shortcut menu shown with no command running.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct MenuCustomization {
    /// Keys of the rows taken out (see `row_key`).
    pub hidden: Vec<String>,
    /// Commands added, as (label, command line), shown after Recent Input.
    pub custom: Vec<(String, String)>,
}

/// A stable name for a row, whatever the language: its command, else its
/// action.
pub fn row_key(row: &MenuRow) -> Option<String> {
    match row {
        MenuRow::Item(item) => Some(match &item.action {
            MenuAction::Command(command) => command.to_uppercase(),
            action => format!("{action:?}"),
        }),
        MenuRow::Submenu { id, .. } => Some(format!("{id:?}")),
        MenuRow::Separator => None,
    }
}

fn item_key(item: &MenuItem) -> String {
    row_key(&MenuRow::Item(item.clone())).unwrap_or_default()
}

/// The command a user's entry carries when it is a separator line.
pub const MENU_SEPARATOR: &str = "--";

/// The command a user's entry carries when it starts a named group: the
/// entries after it, up to the next line or group, open from a submenu
/// with the entry's label (#2619).
pub const MENU_GROUP: &str = ">";

/// The commands the user added, as rows: shown in the idle menu and alone
/// by POPMENU. `open` is the submenu open now, for the user's groups.
pub fn user_rows(custom: &MenuCustomization, open: Option<SubmenuId>) -> Vec<MenuRow> {
    let mut out: Vec<MenuRow> = Vec::new();
    // The index in `out` of the group the next commands go into.
    let mut group: Option<usize> = None;
    for (index, (label, command)) in custom.custom.iter().enumerate() {
        if command == MENU_SEPARATOR {
            group = None;
            out.push(MenuRow::Separator);
        } else if command == MENU_GROUP {
            let id = SubmenuId::UserGroup(index as u16);
            group = Some(out.len());
            out.push(MenuRow::Submenu {
                id,
                label: label.clone(),
                icon: None,
                items: Vec::new(),
                open: open == Some(id),
            });
        } else {
            let item = MenuItem::new(label.clone(), MenuAction::Command(command.clone()))
                .command_icon(command);
            match group.and_then(|at| out.get_mut(at)) {
                Some(MenuRow::Submenu { items, .. }) => items.push(item),
                _ => out.push(MenuRow::Item(item)),
            }
        }
    }
    out
}

/// The ribbon icon of a user's entry, none for a line or a group.
pub fn user_entry_icon(command: &str) -> Option<MenuIcon> {
    if command == MENU_SEPARATOR || command == MENU_GROUP {
        return None;
    }
    command_icon(command)
}

/// Up to `limit` ribbon commands matching what is typed in the editor's add
/// field, as (command, label), best first: by the command name exactly, by
/// the label exactly, by the start of either, by the start of a word of the
/// label, then anywhere in either; at each step a match on the command name
/// before one on the label only, then the shorter command. One row per label,
/// so `LINE` shows and its alias `L` does not.
pub fn command_suggestions(query: &str, limit: usize) -> Vec<(String, String)> {
    let query = query.trim().to_lowercase();
    if query.is_empty() || query == MENU_SEPARATOR || query.starts_with(MENU_GROUP) {
        return Vec::new();
    }
    let rank = |command: &str, label: &str| -> Option<(u8, bool)> {
        let command = command.to_lowercase();
        let label = label.to_lowercase();
        let by_label = !command.contains(&query);
        if command == query {
            Some((0, false))
        } else if label == query {
            Some((1, by_label))
        } else if command.starts_with(&query) || label.starts_with(&query) {
            Some((2, !command.starts_with(&query)))
        } else if label.split_whitespace().any(|word| word.starts_with(&query)) {
            Some((3, by_label))
        } else if command.contains(&query) || label.contains(&query) {
            Some((4, by_label))
        } else {
            None
        }
    };
    let mut hits: Vec<((u8, bool), usize, String, String)> =
        crate::modules::registry::ribbon_commands()
            .iter()
            .filter_map(|(command, (label, _))| {
                let label = t!(*label).into_owned();
                rank(command, &label).map(|r| (r, command.len(), command.clone(), label))
            })
            .collect();
    hits.sort();
    let mut seen = std::collections::HashSet::new();
    hits.into_iter()
        .filter(|(_, _, _, label)| seen.insert(label.clone()))
        .take(limit)
        .map(|(_, _, command, label)| (command, label))
        .collect()
}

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
        MenuRow::Item(MenuItem::new(t!("Move Here").into_owned(), MenuAction::DropMove).command_icon("MOVE").default()),
        MenuRow::Item(MenuItem::new(t!("Copy Here").into_owned(), MenuAction::DropCopy).command_icon("COPY")),
        MenuRow::Item(MenuItem::new(t!("Paste as Block").into_owned(), MenuAction::DropBlock).command_icon("PASTEBLOCK")),
        MenuRow::Separator,
        MenuRow::Item(MenuItem::new(t!("Cancel").into_owned(), MenuAction::Cancel).hint("Esc")),
    ];
    give_mnemonics(&mut rows);
    rows
}

/// The idle menu as the user arranged it: hidden rows gone, then their own
/// commands, then Customize at the end (#2619). `open` is the submenu open
/// now, for the user's groups.
pub fn customize_rows(
    rows: Vec<MenuRow>,
    custom: &MenuCustomization,
    open: Option<SubmenuId>,
) -> Vec<MenuRow> {
    // The default row (Repeat) always stays.
    let hidden = |key: &str| custom.hidden.iter().any(|h| h == key);
    let mut out: Vec<MenuRow> = Vec::new();
    for row in rows {
        let row = match row {
            MenuRow::Item(item) if !item.default && hidden(&item_key(&item)) => continue,
            MenuRow::Submenu {
                id,
                label,
                icon,
                items,
                open,
            } => {
                if hidden(&format!("{id:?}")) {
                    continue;
                }
                let items: Vec<MenuItem> = if id == SubmenuId::RecentInput {
                    items
                } else {
                    items
                        .into_iter()
                        .filter(|item| !hidden(&item_key(item)))
                        .collect()
                };
                MenuRow::Submenu {
                    id,
                    label,
                    icon,
                    items,
                    open,
                }
            }
            row => row,
        };
        out.push(row);
    }
    out.push(MenuRow::Separator);
    out.extend(user_rows(custom, open));
    out.push(MenuRow::Separator);
    out.push(MenuRow::Item(
        MenuItem::new(
            crate::tr!("context-menu", "customize"),
            MenuAction::Customize,
        )
        .icon(MenuIcon::Chrome(crate::ui::icons::GEAR)),
    ));
    // No separator leads, ends or doubles up once rows are gone.
    let mut tidy: Vec<MenuRow> = Vec::with_capacity(out.len());
    for row in out {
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
    tidy
}

/// Width of the menu's editor: as wide as its widest row, as the menu is.
/// Every row it lists, a submenu's entries too, is laid out as a top-level
/// menu row with the check mark at the end; the user's commands add their command name and the up / down /
/// remove buttons; the add row needs room for its placeholder and the Add
/// button.
pub fn editor_width(rows: &[MenuRow], custom: &MenuCustomization) -> f32 {
    use crate::ui::style::kit_metrics as km;
    use crate::ui::style::text::UI;
    use crate::ui::style::text_metrics::width;
    let text_w = |text: &str| width(text, UI, false);
    let tick = |text: &str| text_w(text) + END_GAP + CHECK_W;
    let mut widest = 0.0f32;
    for row in rows {
        match row {
            // Repeat is not listed: it always stays.
            MenuRow::Item(item) if item.default => {}
            MenuRow::Item(item) => widest = widest.max(tick(&item.label)),
            MenuRow::Submenu {
                id, label, items, ..
            } => {
                widest = widest.max(tick(label));
                if *id != SubmenuId::RecentInput {
                    for item in items {
                        widest = widest.max(tick(&item.label));
                    }
                }
            }
            MenuRow::Separator => {}
        }
    }
    for (label, command) in &custom.custom {
        let mut row = text_w(label) + END_GAP + 3.0 * km::BAR_BUTTON;
        if command != MENU_SEPARATOR {
            row += text_w(command) + GUTTER_GAP;
        }
        widest = widest.max(row);
    }
    for heading in [
        crate::tr!("context-menu", "editor-title"),
        crate::tr!("context-menu", "my-commands"),
    ] {
        widest = widest.max(text_w(&heading));
    }
    let rows_w = ROW_PAD_LEFT + GUTTER_W + GUTTER_GAP + widest + ROW_PAD_RIGHT;
    let field = crate::ui::kit::BOX_PAD;
    let add_w = ROW_PAD_LEFT
        + field.left
        + text_w(&crate::tr!("context-menu", "command-placeholder"))
        + field.right
        + 2.0 * km::LINE
        + GUTTER_GAP
        + 2.0 * km::MENU_PAD_X
        + text_w(&crate::tr!("context-menu", "add"))
        + ROW_PAD_RIGHT;
    // The panel's border on both sides.
    rows_w.max(add_w) + 2.0 * km::LINE
}

#[cfg(test)]
mod customization_tests {
    use super::*;

    fn idle() -> MenuContext {
        MenuContext::Idle {
            has_selection: true,
            single_hatch: false,
            single_mleader: false,
            single_block: None,
            single_xref: false,
            single_ole: false,
            keynote_legend: false,
            single_composite: false,
            single_viewport: false,
            selected_constraint: None,
            isolation_active: false,
            recent_cmds: vec!["LINE".into()],
            clipboard_nonempty: true,
            undo_label: None,
            redo_label: None,
            props_open: false,
            saved_filters: Vec::new(),
        }
    }

    fn keys(rows: &[MenuRow]) -> Vec<String> {
        let mut out = Vec::new();
        for row in rows {
            out.extend(row_key(row));
            if let MenuRow::Submenu { items, .. } = row {
                out.extend(items.iter().map(item_key));
            }
        }
        out
    }

    /// #2619: hidden rows go; the user's own commands come last, just
    /// above Customize.
    #[test]
    fn hidden_rows_go_and_own_commands_come_last() {
        let rows = build_context_menu(&idle(), None).rows;
        assert!(keys(&rows).contains(&"COPYCLIP".to_string()));
        let custom = MenuCustomization {
            hidden: vec!["Undo".into(), "COPYCLIP".into()],
            custom: vec![("Offset".into(), "OFFSET".into())],
        };
        let rows = customize_rows(rows, &custom, None);
        let shown = keys(&rows);
        assert!(!shown.contains(&"Undo".to_string()) && !shown.contains(&"COPYCLIP".to_string()));
        assert!(shown.contains(&"Redo".to_string()));
        let n = rows.len();
        assert!(
            matches!(&rows[n - 3], MenuRow::Item(item) if item.action == MenuAction::Command("OFFSET".into()))
        );
        assert!(matches!(rows[n - 2], MenuRow::Separator));
        assert!(
            matches!(rows.last(), Some(MenuRow::Item(item)) if item.action == MenuAction::Customize)
        );
        assert!(!rows
            .windows(2)
            .any(|pair| matches!(pair, [MenuRow::Separator, MenuRow::Separator])));
    }

    /// #2619: a ">" entry starts a named group: the commands after it, up
    /// to the next line, open from a submenu with its name; it opens when
    /// it is the submenu open now.
    #[test]
    fn a_group_entry_gathers_the_commands_after_it() {
        let custom = MenuCustomization {
            hidden: Vec::new(),
            custom: vec![
                ("Edit".into(), MENU_GROUP.into()),
                ("Offset".into(), "OFFSET".into()),
                ("Trim".into(), "TRIM".into()),
                ("──────".into(), MENU_SEPARATOR.into()),
                ("Line".into(), "LINE".into()),
            ],
        };
        let rows = user_rows(&custom, None);
        assert_eq!(rows.len(), 3);
        match &rows[0] {
            MenuRow::Submenu {
                id,
                label,
                items,
                open,
                ..
            } => {
                assert_eq!(*id, SubmenuId::UserGroup(0));
                assert_eq!(label, "Edit");
                assert!(!open);
                let commands: Vec<_> = items.iter().map(|item| item.action.clone()).collect();
                assert_eq!(
                    commands,
                    vec![
                        MenuAction::Command("OFFSET".into()),
                        MenuAction::Command("TRIM".into())
                    ]
                );
            }
            row => panic!("expected the group, got {row:?}"),
        }
        assert!(matches!(rows[1], MenuRow::Separator));
        assert!(
            matches!(&rows[2], MenuRow::Item(item) if item.action == MenuAction::Command("LINE".into()))
        );
        let rows = user_rows(&custom, Some(SubmenuId::UserGroup(0)));
        assert!(matches!(&rows[0], MenuRow::Submenu { open: true, .. }));
    }

    /// #2619: the add field suggests ribbon commands as it is typed, the
    /// command typed in full first.
    #[test]
    fn the_add_field_suggests_commands() {
        let first = |query: &str| command_suggestions(query, 8).first().map(|(c, _)| c.clone());
        assert_eq!(first("line").as_deref(), Some("LINE"));
        // The full name, not the alias that shares its label.
        assert_eq!(first("lin").as_deref(), Some("LINE"));
        assert_eq!(first("cir").as_deref(), Some("CIRCLE"));
        let hits = command_suggestions("line", 8);
        assert!(hits.len() <= 8);
        assert!(command_suggestions("", 8).is_empty());
        assert!(command_suggestions("--", 8).is_empty());
        assert!(command_suggestions(">Edit", 8).is_empty());
    }

    /// #2619: the editor is as wide as its widest row, each listed row (a
    /// submenu's entries too, not indented) with its check mark at the end;
    /// hiding rows does not narrow it, since they stay listed.
    #[test]
    fn the_editor_fits_its_widest_row() {
        use crate::ui::style::text::UI;
        use crate::ui::style::text_metrics::width;
        let rows = build_context_menu(&idle(), None).rows;
        let plain = MenuCustomization::default();
        let w = editor_width(&rows, &plain);
        let room = |label: &str| {
            ROW_PAD_LEFT + GUTTER_W + GUTTER_GAP + width(label, UI, false) + CHECK_W + ROW_PAD_RIGHT
        };
        for row in &rows {
            match row {
                MenuRow::Item(item) if !item.default => assert!(w >= room(&item.label)),
                MenuRow::Submenu {
                    id, label, items, ..
                } => {
                    assert!(w >= room(label));
                    if *id != SubmenuId::RecentInput {
                        for item in items {
                            assert!(w >= room(&item.label), "{}", item.label);
                        }
                    }
                }
                _ => {}
            }
        }
        let hidden = MenuCustomization {
            hidden: keys(&rows),
            custom: Vec::new(),
        };
        assert_eq!(editor_width(&rows, &hidden), w);
        let long = MenuCustomization {
            hidden: Vec::new(),
            custom: vec![(
                "A command with a very long name indeed".into(),
                "ACOMMANDWITHAVERYLONGNAME".into(),
            )],
        };
        assert!(editor_width(&rows, &long) > w);
    }

    /// #2619: a "--" entry draws a separator between the user's commands.
    #[test]
    fn a_separator_entry_splits_the_users_commands() {
        let rows = build_context_menu(&idle(), None).rows;
        let custom = MenuCustomization {
            hidden: Vec::new(),
            custom: vec![
                ("Offset".into(), "OFFSET".into()),
                ("──────".into(), MENU_SEPARATOR.into()),
                ("Trim".into(), "TRIM".into()),
            ],
        };
        let rows = customize_rows(rows, &custom, None);
        let at = rows
            .iter()
            .position(|row| matches!(row, MenuRow::Item(item) if item.action == MenuAction::Command("OFFSET".into())))
            .unwrap();
        assert!(matches!(rows[at + 1], MenuRow::Separator));
        assert!(
            matches!(&rows[at + 2], MenuRow::Item(item) if item.action == MenuAction::Command("TRIM".into()))
        );
    }
}
