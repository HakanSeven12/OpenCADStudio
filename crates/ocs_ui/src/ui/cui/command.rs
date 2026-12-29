//! The command list: each command defined once (its name, macro, help and
//! pictures), and the buttons and menu items that refer to it by id.
//!
//! A place ([`Tool`]) keeps only what belongs to it: its id, the command's
//! id (`cmd`), its own label and a menu item's shortcut text. After the
//! files are merged, [`resolve`] fills each place's title, macro, help and
//! pictures from its command, so what draws a tool needs no lookup.
//!
//! A tool written out whole (an older file, or one an edit just made) is
//! taken into the list by [`adopt`]: it refers to a command with the same
//! macro whose help and pictures agree, or to a new one.

use std::collections::HashMap;

use super::ribbon::{PanelItem, PanelRow};
use super::{CuiFile, Image, MenuItem, Tool, ToolbarItem};

/// One command of the list.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandDef {
    /// Stable once written; made from the macro (`zoom_e`).
    pub id: String,
    /// The name buttons show as their tip and menus as their label.
    pub name: String,
    /// The command line or macro, e.g. `LINE` or `^C^C_ZOOM _E`.
    pub macro_: String,
    /// The status-bar help line.
    pub help: String,
    pub small: Option<Image>,
    pub large: Option<Image>,
    /// The command group it is filed under in the Command List (the file's
    /// `MacroGroup`).
    pub group: String,
    /// The name typed at the command line to run it (the file's
    /// `CLICommand`), when it is not the command its macro starts: a
    /// command of the user's own. Empty for most.
    pub cli: String,
}

impl CommandDef {
    /// Its name as shown, translated: see [`super::title_or_name`].
    pub fn shown_name(&self) -> String {
        let name = super::title_or_name(&self.name, &self.id, &self.macro_);
        crate::ui::toolbars::button::title(&name)
    }

    /// The command a whole tool describes, under `id`.
    pub fn of(tool: &Tool, id: String) -> CommandDef {
        CommandDef {
            id,
            name: plain_name(&tool.title),
            macro_: tool.command.trim().to_string(),
            help: tool.help.clone(),
            small: tool.small.clone(),
            large: tool.large.clone(),
            group: String::new(),
            cli: String::new(),
        }
    }

    /// The picture it shows: its own, else that of the command it starts.
    pub fn picture(&self) -> Option<&'static [u8]> {
        super::tool_icon(&Tool {
            command: self.macro_.clone(),
            small: self.small.as_ref().or(self.large.as_ref()).cloned(),
            ..Tool::default()
        })
    }

    /// The name typed to run it, when it has one of its own
    /// ([`Self::cli`]), in capitals.
    pub fn typed_name(&self) -> Option<String> {
        let name = self.cli.trim().to_ascii_uppercase();
        (!name.is_empty() && name != super::xml::cli_command(&self.macro_)).then_some(name)
    }
}

impl CuiFile {
    pub fn command(&self, id: &str) -> Option<&CommandDef> {
        self.commands.iter().find(|c| c.id.eq_ignore_ascii_case(id))
    }
}

/// A title as a command's name: without a key written behind it and the menu's `&` (a doubled `&&`
/// stays one `&`).
pub fn plain_name(title: &str) -> String {
    let title = super::xml::without_key(title);
    let mut out = String::new();
    let mut chars = title.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            if chars.peek() == Some(&'&') {
                out.push('&');
                chars.next();
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// A new command id made from `macro_`, not one `taken` answers for:
/// `^C^C_ZOOM _E` gives `zoom_e`, then `zoom_e_2`.
pub fn id_for(macro_: &str, taken: impl Fn(&str) -> bool) -> String {
    super::ids::new_command_id(super::xml::without_cancels(macro_), taken)
}

/// Every place of `file`, in file order: the toolbars, the Quick Access
/// Toolbar, the ribbon panels, then the menus.
pub fn for_each_tool(file: &mut CuiFile, f: &mut dyn FnMut(&mut Tool)) {
    fn items(items: &mut [ToolbarItem], f: &mut dyn FnMut(&mut Tool)) {
        for item in items {
            if let ToolbarItem::Tool(tool) = item {
                f(tool);
            }
        }
    }
    fn rows(list: &mut [PanelRow], f: &mut dyn FnMut(&mut Tool)) {
        for row in list {
            for item in &mut row.items {
                match item {
                    PanelItem::Button { tool, .. } => f(tool),
                    PanelItem::Split(split) => split.tools.iter_mut().for_each(&mut *f),
                    PanelItem::SubPanel(sub) => rows(sub, f),
                    PanelItem::Control { .. }
                    | PanelItem::Separator
                    | PanelItem::Spacer
                    | PanelItem::Kept(_) => {}
                }
            }
        }
    }
    fn menu(items: &mut [MenuItem], f: &mut dyn FnMut(&mut Tool)) {
        for item in items {
            match item {
                MenuItem::Item(tool) => f(tool),
                MenuItem::Sub(sub) => menu(&mut sub.items, f),
                MenuItem::Separator | MenuItem::Kept(_) => {}
            }
        }
    }
    for toolbar in &mut file.toolbars {
        items(&mut toolbar.items, f);
    }
    if let Some(qat) = &mut file.qat {
        items(&mut qat.items, f);
    }
    for panel in &mut file.ribbon_panels {
        rows(&mut panel.rows, f);
    }
    for m in file.menus.iter_mut().chain(file.shortcut_menus.iter_mut()) {
        menu(&mut m.items, f);
    }
}

/// Fill every place of `file` from the command it refers to: its title
/// (its own label, else the command's name), macro, help and pictures. A
/// place whose command is missing shows its command id.
pub fn resolve(file: &mut CuiFile) {
    resolve_with(file, &[]);
}

/// [`resolve`] with `base`'s commands under `file`'s own.
fn resolve_with(file: &mut CuiFile, base: &[CommandDef]) {
    let own = std::mem::take(&mut file.commands);
    let by_id: HashMap<String, &CommandDef> = base
        .iter()
        .chain(&own)
        .map(|c| (c.id.to_ascii_lowercase(), c))
        .collect();
    for_each_tool(file, &mut |tool| {
        if tool.cmd.is_empty() {
            return;
        }
        match by_id.get(&tool.cmd.to_ascii_lowercase()) {
            Some(command) => fill(tool, command),
            None => {
                tool.title = if tool.label.is_empty() {
                    tool.cmd.clone()
                } else {
                    tool.label.clone()
                };
            }
        }
    });
    file.commands = own;
}

/// `tool` as `command` shows it.
pub fn fill(tool: &mut Tool, command: &CommandDef) {
    tool.title = if tool.label.is_empty() {
        command.name.clone()
    } else {
        tool.label.clone()
    };
    tool.command = command.macro_.clone();
    tool.help = command.help.clone();
    tool.small = command.small.clone();
    tool.large = command.large.clone();
}

/// A place taken into the list as a command of its own because its help or
/// picture differs from the command with its macro.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    /// The place's title.
    pub title: String,
    /// The macro the two commands share.
    pub macro_: String,
    /// The id of the command made for it.
    pub id: String,
}

/// Whether two macros run the same: as written (ignoring case), or as the
/// command line they stand for (`LINE` and `^C^C_LINE`).
pub fn same_macro(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
        || matches!(
            (super::xml::macro_as_line(a), super::xml::macro_as_line(b)),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(&b)
        )
}

/// Whether `tool`'s help and pictures agree with `command`'s: the same, or
/// left empty (then it shows the command's).
pub(super) fn agrees(tool: &Tool, command: &CommandDef) -> bool {
    let image = |own: &Option<Image>, theirs: &Option<Image>| own.is_none() || own == theirs;
    same_macro(&tool.command, &command.macro_)
        && (tool.help.is_empty() || tool.help == command.help)
        && image(&tool.small, &command.small)
        && image(&tool.large, &command.large)
}

/// Take every whole tool of `file` into the list: it refers to a command of
/// `base` (the files `file` lies on top of) or of `file` itself with the
/// same macro whose help and pictures agree, else to a new command of
/// `file`'s. A title other than the command's name stays the place's own
/// label. Answers the places that got a command of their own although one
/// with their macro was there.
pub fn adopt(file: &mut CuiFile, base: &[CommandDef]) -> Vec<Kept> {
    let mut own = std::mem::take(&mut file.commands);
    let mut kept = Vec::new();
    // Commands made here, by macro, to fill in a picture a later place
    // has and the first one lacked.
    let made_from = own.len();
    for_each_tool(file, &mut |tool| {
        if !tool.cmd.is_empty() {
            return;
        }
        let found = own
            .iter()
            .position(|c| agrees(tool, c))
            .map(|i| (true, i))
            .or_else(|| {
                base.iter()
                    .position(|c| agrees(tool, c))
                    .map(|i| (false, i))
            });
        // A command made in this pass takes a picture or help a later
        // place adds: the first place had none, so nothing differs.
        let found = found.or_else(|| {
            own.iter()
                .enumerate()
                .skip(made_from)
                .find(|(_, c)| {
                    same_macro(&tool.command, &c.macro_)
                        && (tool.help.is_empty() || c.help.is_empty() || tool.help == c.help)
                        && (tool.small.is_none() || c.small.is_none() || tool.small == c.small)
                        && (tool.large.is_none() || c.large.is_none() || tool.large == c.large)
                })
                .map(|(i, _)| (true, i))
        });
        let command = match found {
            Some((true, i)) => {
                let c = &mut own[i];
                if i >= made_from {
                    if c.help.is_empty() {
                        c.help = tool.help.clone();
                    }
                    if c.small.is_none() {
                        c.small = tool.small.clone();
                    }
                    if c.large.is_none() {
                        c.large = tool.large.clone();
                    }
                }
                c.clone()
            }
            Some((false, i)) => base[i].clone(),
            None => {
                let shares = own
                    .iter()
                    .chain(base)
                    .any(|c| same_macro(&tool.command, &c.macro_));
                let id = id_for(&tool.command, |id| {
                    own.iter()
                        .chain(base)
                        .any(|c| c.id.eq_ignore_ascii_case(id))
                });
                let made = CommandDef::of(tool, id);
                if shares {
                    kept.push(Kept {
                        title: plain_name(&tool.title),
                        macro_: made.macro_.clone(),
                        id: made.id.clone(),
                    });
                }
                own.push(made.clone());
                made
            }
        };
        tool.cmd = command.id.clone();
        tool.label = if tool.title == command.name || tool.title.is_empty() {
            String::new()
        } else {
            tool.title.clone()
        };
    });
    file.commands = own;
    resolve_with(file, base);
    kept
}

/// What kind of place uses a command.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Toolbar,
    Qat,
    RibbonPanel,
    Menu,
    ShortcutMenu,
    DoubleClick,
    MouseButton,
}

/// Where in it the command is: the first of its buttons or items there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PlaceAt {
    /// Item `.1` of the toolbar with alias `.0`.
    Toolbar(String, usize),
    Qat(usize),
    /// In the panel with alias `.0`: item `.2` of the row at path `.1`,
    /// and entry `.3` of it when it is a split button.
    Panel(String, Vec<usize>, usize, Option<usize>),
    /// The item at path `.1` in the menu (or shortcut menu) with alias `.0`.
    Menu(String, Vec<usize>),
    /// The double-click action for that kind of object.
    DoubleClick(String),
    /// Button `.1` of the mouse button group with alias `.0`.
    MouseButton(String, usize),
}

/// A place that uses a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Place {
    pub kind: PlaceKind,
    pub title: String,
    pub at: PlaceAt,
}

/// Where a command is used: once per toolbar, panel or menu that has it,
/// and for each double-click action and mouse button.
pub fn uses_of(file: &CuiFile, id: &str) -> Vec<Place> {
    let mut out = Vec::new();
    let uses = |tool: &Tool| tool.cmd.eq_ignore_ascii_case(id);
    let title = crate::ui::toolbars::button::title;
    for toolbar in &file.toolbars {
        let first = toolbar
            .items
            .iter()
            .position(|item| matches!(item, ToolbarItem::Tool(tool) if uses(tool)));
        if let Some(index) = first {
            out.push(Place {
                kind: PlaceKind::Toolbar,
                title: title(&toolbar.title),
                at: PlaceAt::Toolbar(toolbar.alias.clone(), index),
            });
        }
    }
    if let Some(qat) = &file.qat {
        let first = qat
            .items
            .iter()
            .position(|i| matches!(i, ToolbarItem::Tool(t) if uses(t)));
        if let Some(index) = first {
            out.push(Place {
                kind: PlaceKind::Qat,
                title: crate::tr!("cui", "node-qat"),
                at: PlaceAt::Qat(index),
            });
        }
    }
    /// The row path, item and split entry of the first use in `rows`,
    /// whose paths start with `prefix` and count from `first`.
    fn in_rows(
        rows: &[PanelRow],
        prefix: &[usize],
        first: usize,
        uses: &dyn Fn(&Tool) -> bool,
    ) -> Option<(Vec<usize>, usize, Option<usize>)> {
        for (offset, row) in rows.iter().enumerate() {
            let mut path = prefix.to_vec();
            path.push(first + offset);
            for (index, item) in row.items.iter().enumerate() {
                let found = match item {
                    PanelItem::Button { tool, .. } if uses(tool) => {
                        Some((path.clone(), index, None))
                    }
                    PanelItem::Split(split) => split
                        .entries()
                        .iter()
                        .position(|e| matches!(e, super::ribbon::SplitEntry::Tool(t) if uses(t)))
                        .map(|entry| (path.clone(), index, Some(entry))),
                    PanelItem::SubPanel(sub) => {
                        let mut inner = path.clone();
                        inner.push(index);
                        in_rows(sub, &inner, 0, uses)
                    }
                    _ => None,
                };
                if found.is_some() {
                    return found;
                }
            }
        }
        None
    }
    for panel in &file.ribbon_panels {
        if let Some((path, index, entry)) = in_rows(&panel.rows, &[], 0, &uses) {
            out.push(Place {
                kind: PlaceKind::RibbonPanel,
                title: title(panel.tree_title()),
                at: PlaceAt::Panel(panel.alias.clone(), path, index, entry),
            });
        }
    }
    fn in_menu(items: &[MenuItem], uses: &dyn Fn(&Tool) -> bool) -> Option<Vec<usize>> {
        items
            .iter()
            .enumerate()
            .find_map(|(index, item)| match item {
                MenuItem::Item(tool) if uses(tool) => Some(vec![index]),
                MenuItem::Sub(sub) => in_menu(&sub.items, uses).map(|mut path| {
                    path.insert(0, index);
                    path
                }),
                _ => None,
            })
    }
    let menus = file.menus.iter().map(|m| (m, PlaceKind::Menu));
    let shortcut = file
        .shortcut_menus
        .iter()
        .map(|m| (m, PlaceKind::ShortcutMenu));
    for (menu, kind) in menus.chain(shortcut) {
        if let Some(path) = in_menu(&menu.items, &uses) {
            out.push(Place {
                kind,
                title: crate::ui::menu_bar::shown_title(&menu.title),
                at: PlaceAt::Menu(menu.alias.clone(), path),
            });
        }
    }
    mouse_uses(&file.double_clicks, &file.mouse_buttons, id, &mut out);
    out
}

/// The double-click actions and mouse buttons that run a command.
fn mouse_uses(
    double_clicks: &[super::mouse::DoubleClick],
    groups: &[super::mouse::ButtonGroup],
    id: &str,
    out: &mut Vec<Place>,
) {
    use super::mouse;
    for action in double_clicks {
        if action.command.eq_ignore_ascii_case(id) {
            out.push(Place {
                kind: PlaceKind::DoubleClick,
                title: action.title(),
                at: PlaceAt::DoubleClick(action.kind.clone()),
            });
        }
    }
    for group in groups {
        for button in mouse::BUTTONS {
            let runs = |slot: &mouse::ButtonSlot| slot.command.eq_ignore_ascii_case(id);
            if group.slot(button).is_some_and(runs) {
                out.push(Place {
                    kind: PlaceKind::MouseButton,
                    title: format!(
                        "{}: {}",
                        mouse::group_title(&group.alias),
                        mouse::button_title(button)
                    ),
                    at: PlaceAt::MouseButton(group.alias.clone(), button),
                });
            }
        }
    }
}

/// The names of the double-click actions and mouse buttons of `file` that
/// run command `id`, by the name the file gives it: they are not in effect
/// while another file's go first, and still need it.
pub fn mouse_places(file: &CuiFile, id: &str) -> Vec<String> {
    let mut out = Vec::new();
    mouse_uses(&file.double_clicks, &file.mouse_buttons, id, &mut out);
    out.into_iter().map(|place| place.title).collect()
}

/// Where a command is used: one name per place, as [`uses_of`] finds them.
pub fn places_of(file: &CuiFile, id: &str) -> Vec<String> {
    uses_of(file, id)
        .into_iter()
        .map(|place| place.title)
        .collect()
}

/// The commands of `file` the user typed a name for or gave a picture of
/// their own, as the command line and the pictures know them
/// ([`crate::ui::user_commands`]). One kept for its picture alone has no
/// name.
pub fn user_commands(file: &CuiFile) -> Vec<crate::ui::user_commands::UserCommand> {
    file.commands
        .iter()
        .filter_map(|c| {
            let name = c
                .typed_name()
                .filter(|name| crate::ui::user_commands::valid_name(name));
            let icon = match c.small.as_ref().or(c.large.as_ref()) {
                Some(Image::File(file)) => Some(file.clone()),
                _ => None,
            };
            if name.is_none() && icon.is_none() {
                return None;
            }
            Some(crate::ui::user_commands::UserCommand {
                name: name.unwrap_or_default(),
                label: plain_name(&c.name),
                tooltip: c.help.clone(),
                sequence: run_text(&c.macro_),
                icon,
            })
        })
        .collect()
}

/// The commands of `file` with a help text of their own: the command line
/// each runs, as its tooltip names it, and the text. The first command with
/// a line gives it, so one the user changed comes before a copy.
pub fn own_help(file: &CuiFile) -> Vec<(String, String)> {
    let mut seen = std::collections::HashSet::new();
    file.commands
        .iter()
        .filter(|c| !c.help.trim().is_empty())
        .map(|c| {
            let line = super::xml::shown_line(&c.macro_);
            (line, c.help.trim().to_string())
        })
        .filter(|(line, _)| !line.is_empty() && seen.insert(line.to_ascii_uppercase()))
        .collect()
}

/// The commands of OCS or a loaded file the user gave another name or
/// picture: the command line each runs, and what changed. The first command
/// with a line gives it.
pub fn own_faces(cui: &super::merge::Cui) -> Vec<(String, crate::ui::user_commands::OwnFace)> {
    let mut seen = std::collections::HashSet::new();
    cui.user()
        .commands
        .iter()
        .filter_map(|c| {
            let below = cui.below_user().command(&c.id)?;
            let name = plain_name(&c.name);
            let name = (!name.is_empty() && name != plain_name(&below.name)).then_some(name);
            let pictures = (&c.small, &c.large);
            let icon = (pictures != (&below.small, &below.large) && pictures != (&None, &None))
                .then(|| c.picture())
                .flatten();
            if name.is_none() && icon.is_none() {
                return None;
            }
            let line = super::xml::shown_line(&c.macro_).to_ascii_uppercase();
            Some((line, crate::ui::user_commands::OwnFace { name, icon }))
        })
        .filter(|(line, _)| !line.is_empty() && seen.insert(line.clone()))
        .collect()
}

/// A macro as the lines a typed name runs: without the `^C^C` that cancels
/// what runs first.
fn run_text(macro_: &str) -> String {
    super::xml::without_cancels(macro_).to_string()
}
