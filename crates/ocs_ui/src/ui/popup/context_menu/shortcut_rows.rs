//! A right-click menu of the customization file as the rows it shows now.
//!
//! The file's menu holds ordinary command items. Each item's macro gives
//! the row its action: `;` is Enter, `^C` Cancel, `^C^C;` Repeat (named
//! after the last command), `U` Undo (named after what it undoes), a grip
//! mode on a hot grip that mode, a snap macro that snap, and anything else
//! runs as typed. The parts that change from moment to moment are added at
//! fixed places, as they are not in the file: after the menu's first
//! separator the running command's keywords, Recent Input and Snap
//! Overrides (Command), or the selection's object menu and a picked
//! constraint's row (Default, Edit); Recent Input follows Repeat, and the
//! saved selection filters follow `FILTER`. A row that cannot run now is
//! greyed.
//!
//! In a workspace of a partial file that file's menu shows; in one of OCS,
//! OCS's menu with the rows of the loaded files it lacks and that run
//! ([`CuiFile::shortcut_menus_in`]).

use super::{
    command_icon, recent_input_submenu, tidy_separators, GripMenuCmd, MenuAction, MenuContext,
    MenuIcon, MenuItem, MenuRow, SubmenuId, RECENT_LIMIT,
};
use crate::command::CmdOption;
use crate::scene::pick::grip::GripEditMode;
use crate::snap::SnapType;
use crate::t;
use crate::ui::cui::{self, shortcut, CuiFile, Menu, Tool};

/// The menu of the customization file `ctx` shows.
pub fn alias_for(ctx: &MenuContext) -> &'static str {
    match ctx {
        MenuContext::Command { .. } => shortcut::COMMAND,
        MenuContext::Idle { has_selection, .. } if *has_selection => shortcut::EDIT,
        MenuContext::Idle { .. } => shortcut::DEFAULT,
        MenuContext::Grip(_) => shortcut::GRIPS,
        MenuContext::Snap => shortcut::SNAP,
    }
}

/// The rows of `cui`'s menu for `ctx`, with the submenu `open` expanded.
/// `known` answers whether a command line starts something OCS has,
/// `diesel` works out a label's DIESEL, and `group` is the partial file the
/// workspace in use comes from.
pub fn rows(
    cui: &CuiFile,
    ctx: &MenuContext,
    known: &dyn Fn(&str) -> bool,
    diesel: &dyn Fn(&str) -> String,
    open: Option<SubmenuId>,
    group: Option<&str>,
) -> Vec<MenuRow> {
    let (menus, more) = cui.shortcut_menus_in(alias_for(ctx), group);
    if menus.is_empty() && more.is_empty() {
        return Vec::new();
    }
    // The menus shown whole, one after the other.
    let items = joined(&menus);
    let build = Build {
        cui,
        ctx,
        known,
        diesel,
        open,
        group,
    };
    let mut rows = Vec::new();
    let mut live_added = false;
    let mut subs = 0u16;
    for item in items {
        match item {
            cui::MenuItem::Separator => {
                rows.push(MenuRow::Separator);
                if !live_added {
                    live_added = true;
                    build.live(&mut rows);
                }
            }
            cui::MenuItem::Item(tool) => build.item_rows(tool, &mut rows),
            cui::MenuItem::Sub(sub) => {
                rows.push(build.submenu(sub, subs));
                subs += 1;
            }
            cui::MenuItem::Kept(_) => {}
        }
    }
    if !live_added {
        rows.push(MenuRow::Separator);
        build.live(&mut rows);
    }
    build.missing_rows(&more, &mut subs, &mut rows);
    tidy_separators(rows)
}

struct Build<'a> {
    cui: &'a CuiFile,
    ctx: &'a MenuContext,
    known: &'a dyn Fn(&str) -> bool,
    diesel: &'a dyn Fn(&str) -> String,
    open: Option<SubmenuId>,
    /// The partial file the workspace in use comes from.
    group: Option<&'a str>,
}

impl Build<'_> {
    /// What changes from moment to moment, after the first separator.
    fn live(&self, rows: &mut Vec<MenuRow>) {
        match self.ctx {
            MenuContext::Command {
                options,
                has_point_step,
                recent_inputs,
            } => {
                for opt in options.iter().filter(|o| !o.keyword.is_empty()) {
                    // The menu responds to one letter. Keep the command's full
                    // keyword for dispatch, not as a second, untranslated label.
                    let mnemonic = super::mnemonic_for(&opt.keyword);
                    let mut item =
                        MenuItem::new(opt.label.clone(), MenuAction::Option(opt.keyword.clone()));
                    if let Some(key) = mnemonic {
                        item = item.hint(key.to_string()).mnemonic(Some(key));
                    }
                    rows.push(MenuRow::Item(item));
                }
                rows.push(MenuRow::Separator);
                rows.push(recent_input_submenu(
                    recent_inputs
                        .iter()
                        .take(RECENT_LIMIT)
                        .map(|tok| MenuItem::new(tok.clone(), MenuAction::FeedInput(tok.clone())))
                        .collect(),
                    self.open,
                ));
                if *has_point_step {
                    let (own, more) = self.cui.shortcut_menus_in(shortcut::SNAP, self.group);
                    let items = own
                        .first()
                        .or(more.first())
                        .map(|snap| self.flat_items(snap))
                        .unwrap_or_default();
                    rows.push(MenuRow::Submenu {
                        mnemonic: None,
                        id: SubmenuId::SnapOverrides,
                        label: t!("Snap Overrides").into_owned(),
                        icon: None,
                        items,
                        open: self.open == Some(SubmenuId::SnapOverrides),
                    });
                }
                rows.push(MenuRow::Separator);
            }
            MenuContext::Idle {
                has_selection,
                object_menus,
                selected_constraint,
                ..
            } => {
                if *has_selection {
                    // The first kind with a menu shown whole, else the first
                    // a loaded file has rows for.
                    let kinds: Vec<_> = object_menus
                        .iter()
                        .map(|a| self.cui.shortcut_menus_in(a, self.group))
                        .collect();
                    let (objects, more) = kinds
                        .iter()
                        .find(|(own, _)| !own.is_empty())
                        .or_else(|| kinds.iter().find(|(_, more)| !more.is_empty()))
                        .cloned()
                        .unwrap_or_default();
                    if !objects.is_empty() || !more.is_empty() {
                        // Their rows with their separators (a submenu in
                        // one shows its items in line), one after the other.
                        for item in joined(&objects) {
                            match item {
                                cui::MenuItem::Item(tool) => {
                                    rows.extend(self.item(tool).map(MenuRow::Item))
                                }
                                cui::MenuItem::Sub(sub) => {
                                    rows.extend(self.flat_items(sub).into_iter().map(MenuRow::Item))
                                }
                                cui::MenuItem::Separator => rows.push(MenuRow::Separator),
                                cui::MenuItem::Kept(_) => {}
                            }
                        }
                        for item in joined(&more) {
                            match item {
                                cui::MenuItem::Item(tool) => {
                                    self.missing(self.item(tool), rows);
                                }
                                cui::MenuItem::Sub(sub) => {
                                    for item in self.flat_items(sub) {
                                        self.missing(Some(item), rows);
                                    }
                                }
                                cui::MenuItem::Separator => rows.push(MenuRow::Separator),
                                cui::MenuItem::Kept(_) => {}
                            }
                        }
                        rows.push(MenuRow::Separator);
                    }
                } else if let Some(id) = selected_constraint {
                    // A picked constraint pill: none of the entity rows apply.
                    rows.push(MenuRow::Item(MenuItem::new(
                        t!("Delete").into_owned(),
                        MenuAction::ConstraintDelete(*id),
                    )));
                    rows.push(MenuRow::Separator);
                }
            }
            MenuContext::Grip(_) | MenuContext::Snap => {}
        }
    }

    /// The rows of loaded files' `menus` that `rows` lacks and that run,
    /// after it. `subs` counts the submenus.
    fn missing_rows(&self, menus: &[&Menu], subs: &mut u16, rows: &mut Vec<MenuRow>) {
        if menus.is_empty() {
            return;
        }
        rows.push(MenuRow::Separator);
        for item in joined(menus) {
            match item {
                cui::MenuItem::Item(tool) => self.missing(self.item(tool), rows),
                cui::MenuItem::Sub(sub) => {
                    let label = self.label_of(&sub.title).text;
                    let have = rows.iter().any(|row| {
                        matches!(row, MenuRow::Submenu { label: l, .. } if same_label(l, &label))
                    });
                    if have {
                        continue;
                    }
                    let mut row = self.submenu(sub, *subs);
                    if let MenuRow::Submenu { items, .. } = &mut row {
                        items.retain(|item| self.starts(item) && !holds(rows, item));
                        if items.is_empty() {
                            continue;
                        }
                    }
                    *subs += 1;
                    rows.push(row);
                }
                cui::MenuItem::Separator => rows.push(MenuRow::Separator),
                cui::MenuItem::Kept(_) => {}
            }
        }
    }

    /// Add `item` when it starts something and `rows` has no such row.
    fn missing(&self, item: Option<MenuItem>, rows: &mut Vec<MenuRow>) {
        if let Some(item) = item.filter(|item| self.starts(item) && !holds(rows, item)) {
            rows.push(MenuRow::Item(item));
        }
    }

    /// Whether OCS has what `item` runs (it can be greyed for now).
    fn starts(&self, item: &MenuItem) -> bool {
        match &item.action {
            MenuAction::Command(line) | MenuAction::MenuLine(line) => (self.known)(line),
            _ => true,
        }
    }

    /// A menu's items as rows of a submenu (one level: deeper submenus and
    /// separators are left out).
    fn flat_items(&self, menu: &Menu) -> Vec<MenuItem> {
        menu.items
            .iter()
            .filter_map(|item| match item {
                cui::MenuItem::Item(tool) => self.item(tool),
                _ => None,
            })
            .collect()
    }

    /// A tool's row, and what follows it: Recent Input after Repeat, the
    /// saved filters after Filter.
    fn item_rows(&self, tool: &Tool, rows: &mut Vec<MenuRow>) {
        let macro_ = tool.command.trim().to_ascii_uppercase();
        if let Some(item) = self.item(tool) {
            rows.push(MenuRow::Item(item));
        }
        let MenuContext::Idle {
            recent_cmds,
            saved_filters,
            ..
        } = self.ctx
        else {
            return;
        };
        if macro_ == "^C^C;" {
            rows.push(recent_input_submenu(
                recent_cmds
                    .iter()
                    .take(RECENT_LIMIT)
                    .map(|c| {
                        MenuItem::new(command_label(c), MenuAction::Command(c.to_uppercase()))
                            .command_icon(c)
                            .mnemonic(super::mnemonic_for(c))
                    })
                    .collect(),
                self.open,
            ));
        }
        if macro_ == "FILTER" && !saved_filters.is_empty() {
            rows.push(MenuRow::Submenu {
                mnemonic: None,
                id: SubmenuId::SavedFilters,
                label: t!("Apply saved filter").into_owned(),
                icon: None,
                items: saved_filters
                    .iter()
                    .map(|name| {
                        let line = format!("FILTER {name}");
                        MenuItem::new(name.clone(), MenuAction::Command(line.clone()))
                            .command_icon(&line)
                    })
                    .collect(),
                open: self.open == Some(SubmenuId::SavedFilters),
            });
        }
    }

    /// A submenu of the file's menu, the `n`th.
    fn submenu(&self, sub: &Menu, n: u16) -> MenuRow {
        let (id, icon) = match sub.alias.as_str() {
            "mnClipboard" => (SubmenuId::Clipboard, None),
            "mnDrawOrder" => (SubmenuId::DrawOrder, command_icon("DRAWORDER_FRONT")),
            "mnIsolate" => (
                SubmenuId::Isolate,
                Some(MenuIcon::Chrome(crate::ui::icons::ST_ISOLATE)),
            ),
            _ => (SubmenuId::Cui(n), None),
        };
        let label = self.label_of(&sub.title);
        // One without items is greyed.
        let items = if label.greyed {
            Vec::new()
        } else {
            self.flat_items(sub)
        };
        MenuRow::Submenu {
            id,
            label: label.text,
            mnemonic: label.letter,
            icon,
            items,
            open: self.open == Some(id),
        }
    }

    /// A tool's row now, or none (Repeat before any command ran).
    fn item(&self, tool: &Tool) -> Option<MenuItem> {
        let plain = plain_macro(&tool.command);
        let macro_ = plain.as_deref().unwrap_or(tool.command.trim());
        let upper = macro_.to_ascii_uppercase();
        let shown = self.label_of(&crate::ui::cui::tool_title(tool));
        let (mut label, mnemonic) = (shown.text, shown.letter);
        if label.trim().is_empty() {
            // A label that is all DIESEL: the command's name.
            if let Some(command) = self.cui.command(&tool.cmd) {
                label = self.label_of(&command.name).text;
            }
        }
        let grip = match self.ctx {
            MenuContext::Grip(grip) => Some(grip),
            _ => None,
        };
        let idle = match self.ctx {
            MenuContext::Idle {
                has_selection,
                clipboard_nonempty,
                isolation_active,
                single_block,
                undo_label,
                redo_label,
                props_open,
                recent_cmds,
                ..
            } => Some((
                *has_selection,
                *clipboard_nonempty,
                *isolation_active,
                *single_block,
                undo_label.as_deref(),
                redo_label.as_deref(),
                *props_open,
                recent_cmds.first(),
            )),
            _ => None,
        };
        let row = |action: MenuAction| MenuItem::new(label.clone(), action).mnemonic(mnemonic);
        let item = match upper.as_str() {
            ";" => {
                let hint = match self.ctx {
                    MenuContext::Command { options, .. } => enter_hint(options),
                    _ => "⏎".to_string(),
                };
                row(MenuAction::Enter).hint(hint).default()
            }
            "^C" => row(MenuAction::Cancel).hint("Esc"),
            "^C^C;" => {
                let last = idle?.7?;
                MenuItem::new(
                    t!("Repeat %{last}", last = command_label(last)).into_owned(),
                    MenuAction::Command(last.to_uppercase()),
                )
                .mnemonic(mnemonic)
                .command_icon(last)
                .default()
            }
            "U" | "_U" | "UNDO" if grip.is_some() => {
                let moved = grip.is_some_and(|g| g.moved);
                grip_row(row(MenuAction::Grip(GripMenuCmd::Undo)), "").enabled(moved)
            }
            "U" | "_U" | "UNDO" => {
                let undo = idle.and_then(|i| i.4);
                let label = match undo {
                    Some(what) => t!("Undo %{label}", label = command_label(what)).into_owned(),
                    None => label.clone(),
                };
                MenuItem::new(label, MenuAction::Undo)
                    .mnemonic(mnemonic)
                    .icon(MenuIcon::Chrome(crate::ui::icons::undo_icon()))
                    .hint("Ctrl+Z")
                    .enabled(idle.is_none() || undo.is_some())
            }
            "REDO" => {
                let redo = idle.and_then(|i| i.5);
                let label = match redo {
                    Some(what) => t!("Redo %{label}", label = command_label(what)).into_owned(),
                    None => label.clone(),
                };
                MenuItem::new(label, MenuAction::Redo)
                    .mnemonic(mnemonic)
                    .icon(MenuIcon::Chrome(crate::ui::icons::redo_icon()))
                    .hint("Ctrl+Y")
                    .enabled(idle.is_none() || redo.is_some())
            }
            _ if grip.is_some() && grip_cmd(&upper).is_some() => {
                let (cmd, icon) = grip_cmd(&upper)?;
                let g = grip?;
                let item = grip_row(row(MenuAction::Grip(cmd)), icon);
                match cmd {
                    GripMenuCmd::Stretch => item.checked(matches!(g.mode, GripEditMode::Stretch)),
                    GripMenuCmd::CopyToggle => item.checked(g.copy_on),
                    GripMenuCmd::Exit => item.hint("Esc"),
                    _ => item,
                }
            }
            "ERASE" if idle.is_some_and(|i| i.0) => {
                row(MenuAction::DeleteSelected).command_icon("ERASE")
            }
            "SELECTSIMILAR" => row(MenuAction::SelectSimilar),
            "INVERTSELECTION" => row(MenuAction::InvertSelection),
            "DESELECT" => row(MenuAction::DeselectAll),
            "QSELECT" => row(MenuAction::QuickSelect),
            "PROPERTIES" => row(MenuAction::Properties)
                .command_icon("PROPERTIES")
                .checked(idle.is_some_and(|i| i.6)),
            "OPTIONS" => row(MenuAction::Options).command_icon("OPTIONS"),
            "DRAWORDER A" => row(MenuAction::DrawOrderPickRef(true)),
            "DRAWORDER U" => row(MenuAction::DrawOrderPickRef(false)),
            "_M2P" | "_MTP" | "M2P" | "MTP" => row(MenuAction::Mtp).icon(MenuIcon::Mtp),
            "_FROM" | "FROM" => row(MenuAction::From)
                .icon(MenuIcon::Chrome(crate::ui::icons::from_icon()))
                .mnemonic(mnemonic.or(Some('F'))),
            "_NON" | "_NONE" => row(MenuAction::SnapOverrideNone),
            _ if snap_of(&upper).is_some() => {
                let snap = snap_of(&upper)?;
                // The letter each snap has always had on this menu.
                row(MenuAction::SnapOverride(snap))
                    .icon(MenuIcon::Snap(snap))
                    .mnemonic(mnemonic.or(crate::snap::override_menu_key(snap)))
            }
            "PAN" | "'PAN" => row(MenuAction::Command(macro_.to_string()))
                .icon(MenuIcon::Chrome(crate::ui::icons::pan_icon())),
            "ZOOM DYNAMIC" | "'ZOOM DYNAMIC" => row(MenuAction::Command(macro_.to_string()))
                .icon(MenuIcon::Chrome(crate::ui::icons::zoom_icon())),
            _ => {
                let action = if macro_.contains(['^', ';', '\n']) {
                    MenuAction::MenuLine(macro_.to_string())
                } else {
                    MenuAction::Command(macro_.to_string())
                };
                let verb = verb_of(macro_);
                let mut item = row(action)
                    .command_icon(&verb)
                    .enabled((self.known)(macro_));
                if let Some((selection, clipboard, isolated, block, ..)) = idle {
                    let enabled =
                        item.enabled && applies_now(&verb, selection, clipboard, isolated, block);
                    item = item.enabled(enabled);
                }
                item
            }
        };
        let (ticked, enabled) = (item.checked || shown.ticked, item.enabled && !shown.greyed);
        Some(item.checked(ticked).enabled(enabled))
    }

    /// Label `title` as it shows now, translated.
    fn label_of(&self, title: &str) -> Label {
        let value = title.contains("$(").then(|| (self.diesel)(title));
        let (title, ticked, greyed) = crate::ui::menu_bar::marks_of(title, value);
        let text = menu_title(&cui::command::plain_name(&title));
        Label {
            letter: crate::ui::menu_bar::access_letter(&cui::xml::without_key(&title), &text),
            text,
            ticked,
            greyed,
        }
    }
}

/// A row's label.
struct Label {
    text: String,
    /// The one after its `&`, while the text has it.
    letter: Option<char>,
    /// What its DIESEL says: a tick, greyed out.
    ticked: bool,
    greyed: bool,
}

/// The command line a macro that cancels (or runs transparently) and types
/// a command and its answers stands for (`^C^C_OFFSET` → `OFFSET`,
/// `'_ZOOM;_DYNAMIC` → `'ZOOM DYNAMIC`); the rows know it so. Point input
/// such as `_endp` keeps its own form, and a macro with pauses, LISP or
/// spaces inside an answer runs whole as a macro (`None`).
fn plain_macro(command: &str) -> Option<String> {
    if cui::xml::has_other_name(command) {
        return cui::xml::macro_as_line(command);
    }
    // A command and its answers as words (`^C^C_DRAWORDER F`).
    let line = cui::xml::plain_line(command);
    if command.trim_start().starts_with('^')
        && !line.is_empty()
        && line
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'))
    {
        return Some(line.to_ascii_uppercase());
    }
    match command.trim() {
        ";" | "^C" | "^C^C;" => None,
        command if command.starts_with(['^', '*', '\'']) => cui::xml::macro_rows(command)
            .filter(|run| {
                run.rows
                    .iter()
                    .all(|row| !row.contains(char::is_whitespace))
            })
            .and_then(|_| cui::xml::macro_as_line(command)),
        _ => None,
    }
}

/// Whether the idle menu's `verb` applies now: a clipboard command needs a
/// selection or something to paste, and so on.
fn applies_now(
    verb: &str,
    selection: bool,
    clipboard: bool,
    isolated: bool,
    block: Option<bool>,
) -> bool {
    match verb {
        "CUTCLIP" | "COPYCLIP" | "COPYBASE" | "CUTBASE" | "ISOLATEOBJECTS" | "HIDEOBJECTS" => {
            selection
        }
        "PASTECLIP" | "PASTEBLOCK" | "PASTEORIG" => clipboard,
        "UNISOLATEOBJECTS" => isolated,
        "RESETBLOCK" => block == Some(true),
        _ => true,
    }
}

/// A grip row's icon: its command's, when it has one.
fn grip_row(item: MenuItem, icon: &str) -> MenuItem {
    if icon.is_empty() {
        item
    } else {
        item.command_icon(icon)
    }
}

/// The grip mode a grip-menu macro names, and the command whose icon it
/// shows.
fn grip_cmd(upper: &str) -> Option<(GripMenuCmd, &'static str)> {
    Some(match upper.trim_start_matches('_') {
        "STRETCH" => (GripMenuCmd::Stretch, "STRETCH"),
        "MOVE" => (GripMenuCmd::Move, "MOVE"),
        "ROTATE" => (GripMenuCmd::Rotate, "ROTATE"),
        "SCALE" => (GripMenuCmd::Scale, "SCALE"),
        "MIRROR" => (GripMenuCmd::Mirror, "MIRROR"),
        "BASE" => (GripMenuCmd::BasePoint, ""),
        "COPY" => (GripMenuCmd::CopyToggle, "COPY"),
        "EXIT" => (GripMenuCmd::Exit, ""),
        _ => return None,
    })
}

/// The object snap a snap macro (`_ENDP`, `_MID`, …) names.
fn snap_of(upper: &str) -> Option<SnapType> {
    let name = upper.strip_prefix('_')?;
    Some(match name {
        "ENDP" | "END" => SnapType::Endpoint,
        "MID" => SnapType::Midpoint,
        "INT" => SnapType::Intersection,
        "APPINT" | "APP" => SnapType::ApparentIntersection,
        "EXT" => SnapType::Extension,
        "CEN" => SnapType::Center,
        "GCEN" => SnapType::GeometricCenter,
        "QUA" => SnapType::Quadrant,
        "TAN" => SnapType::Tangent,
        "PER" => SnapType::Perpendicular,
        "PAR" => SnapType::Parallel,
        "NOD" => SnapType::Node,
        "INS" => SnapType::Insertion,
        "NEA" => SnapType::Nearest,
        _ => return None,
    })
}

/// The items of `menus`, one menu after the other, a separator between.
fn joined<'m>(menus: &[&'m cui::Menu]) -> Vec<&'m cui::MenuItem> {
    let mut items: Vec<&cui::MenuItem> = Vec::new();
    for (n, menu) in menus.iter().enumerate() {
        if n > 0 {
            items.push(&cui::MenuItem::Separator);
        }
        items.extend(&menu.items);
    }
    items
}

/// Whether `rows` or one of their submenus has the row `item`: by its label
/// or by what it runs. What was typed before (Recent Input) does not count.
fn holds(rows: &[MenuRow], item: &MenuItem) -> bool {
    let same = |have: &MenuItem| {
        same_label(&have.label, &item.label)
            || match (line_of(&have.action), line_of(&item.action)) {
                (Some(a), Some(b)) => a == b,
                (None, None) => have.action == item.action,
                _ => false,
            }
    };
    rows.iter().any(|row| match row {
        MenuRow::Item(have) => same(have),
        MenuRow::Submenu {
            id: SubmenuId::RecentInput | SubmenuId::SavedFilters,
            ..
        } => false,
        MenuRow::Submenu { items, .. } => items.iter().any(same),
        _ => false,
    })
}

/// Whether two labels read the same, but for their case and the dots of a
/// dialog (`Quick Select…`).
fn same_label(a: &str, b: &str) -> bool {
    let plain = |label: &str| {
        label
            .trim_end_matches(['.', '…', ' '])
            .trim_start()
            .to_lowercase()
    };
    plain(a) == plain(b)
}

/// The command line `action` runs, without the marks that change nothing
/// in it (`'_ZOOM _E` → `ZOOM E`).
fn line_of(action: &MenuAction) -> Option<String> {
    let (MenuAction::Command(line) | MenuAction::MenuLine(line)) = action else {
        return None;
    };
    let words: Vec<String> = cui::xml::without_cancels(line)
        .split([' ', ';', '\n'])
        .map(|word| {
            word.trim_start_matches(['\'', '_', '.'])
                .to_ascii_uppercase()
        })
        .filter(|word| !word.is_empty())
        .collect();
    Some(words.join(" "))
}

/// The command a macro starts: its first word, without `^C^C`, `_`, `-`
/// or `'`, in capitals.
fn verb_of(macro_: &str) -> String {
    cui::xml::without_cancels(macro_)
        .trim_start_matches(['_', '\'', '-'])
        .split([' ', ';'])
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase()
}

/// History contains both command tokens and already formatted descriptions.
/// Only look up complete command tokens. Keep expressions, names, and the
/// actual text sent back to the command interpreter intact.
fn command_label(entry: &str) -> String {
    let verb = entry.trim_start_matches(['\'', '_', '.', '-']);
    if verb.is_empty()
        || !verb
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
    {
        return entry.to_owned();
    }
    // A ribbon dropdown may give the bare verb its first tool's name.
    let title = match verb {
        "BPARAMETER" => "Parameter",
        "BACTIONTOOL" => "Action Tool",
        "BCONSTRUCTION" => "Construction Geometry",
        _ => match crate::ui::command_table::ribbon_commands().get(verb) {
            Some(("System Variable", _)) | None => return entry.to_owned(),
            Some((name, _)) => *name,
        },
    };
    let translated = menu_title(title);
    if translated == title {
        entry.to_owned()
    } else {
        translated
    }
}

/// These are actions on the menu, not property names or key caps.
fn menu_title(title: &str) -> String {
    match title {
        "Count" => crate::tr!("context-menu", "count"),
        "Scale" => crate::tr!("context-menu", "scale"),
        "Enter" => crate::tr!("context-menu", "enter"),
        "From" => crate::tr!("context-menu", "from"),
        _ => crate::ui::toolbars::button::title(title),
    }
}

/// The Enter row's hint: a command's default value (OFFSET's `<0.5000>`),
/// else ⏎. A command that names its own finish (PLINE "Done") is that row.
fn enter_hint(options: &[CmdOption]) -> String {
    match options.iter().find(|o| o.keyword.is_empty()) {
        Some(o) if o.label.starts_with('<') => o.label.clone(),
        _ => "⏎".to_string(),
    }
}
