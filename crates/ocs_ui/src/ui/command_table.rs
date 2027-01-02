//! The command table: the name and picture of every command OCS knows, by
//! its upper-case command line (`LINE`, `ZOOM EXTENTS`), read from the
//! shipped customization file (`main.cui`).
//!
//! The menus, the command line (its suggestions and whether a word is a
//! command), the search, the right-click menus, the dock, the node graph
//! and the Quick Access Toolbar show a command outside the ribbon with
//! the name and picture it has here.
//!
//! What goes in, first come first kept unless said otherwise:
//! 1. the ribbon's own tabs in `main.cui`, button by button: a button's
//!    command line wins over an earlier one, its first word and its own id
//!    are kept as first given;
//! 2. the slide-out tools of those panels;
//! 3. every other command of `main.cui` with a picture, by the command its
//!    macro starts (`^C^C_LAYER` is `LAYER`);
//! 4. the system variables, with the `VAR` badge;
//! 5. the default command aliases (`assets/ocad.pgp`), as the command they
//!    stand for, also when that is an alias itself.
//!
//! A `-` form shows the picture of its command (see [`command_icon`]).
//!
//! A name or picture the user gave a command comes before the table's
//! ([`command_name`], [`command_icon`]); the commands and lists on the
//! ribbon tabs of loaded plugins come after it ([`publish_loaded`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::OnceLock;

use crate::modules::{CadModule, IconKind, ModuleEvent, RibbonGroup, RibbonItem, ToolDef};
use crate::ui::cui::ribbon::{PanelItem, PanelRow};
use crate::ui::cui::{main_cui, CuiFile, Image};
use crate::ui::ribbon::native::keep;

/// A command's name and picture.
pub type Entry = (&'static str, IconKind);

/// Name and picture of every command OCS knows, keyed by its upper-case
/// command line (see the module notes).
pub fn ribbon_commands() -> &'static HashMap<String, Entry> {
    static COMMANDS: OnceLock<HashMap<String, Entry>> = OnceLock::new();
    COMMANDS.get_or_init(|| build(main_cui()))
}

thread_local! {
    /// Name and picture of what the tabs of the loaded plugins offer, by
    /// upper-case command line or list id. The window is drawn and the tabs
    /// change on one thread.
    static LOADED: RefCell<HashMap<String, Entry>> = RefCell::default();
    /// The ids in there that stand for a list, not for a command.
    static LISTS: RefCell<std::collections::HashSet<String>> = RefCell::default();
}

/// Make the commands and lists on the ribbon tabs `modules` known: every
/// place that shows a command by its line gives them the name and picture
/// they have there. Again whenever plugins come or go.
pub fn publish_loaded(modules: &[Box<dyn CadModule>]) {
    let mut out = HashMap::new();
    let mut lists = std::collections::HashSet::new();
    for group in modules.iter().flat_map(|module| module.ribbon_groups()) {
        add_group(&mut out, group);
        // A list goes by its own text, not its first tool's.
        for item in &group.tools {
            if let Some((id, face)) = crate::ui::ribbon::locate::list_face(item) {
                let id = id.to_ascii_uppercase();
                if out.insert(id.clone(), face).is_none() {
                    lists.insert(id);
                }
            }
        }
    }
    LOADED.set(out);
    LISTS.set(lists);
}

/// Whether `line` is a list on a loaded plugin's tab as a whole: a place to
/// put on a toolbar, which runs nothing by itself.
pub fn is_loaded_list(line: &str) -> bool {
    LISTS.with_borrow(|lists| {
        let key = crate::ui::cui::xml::plain_line(line.trim().trim_start_matches('\''));
        !lists.is_empty() && lists.contains(&key.to_ascii_uppercase())
    })
}

/// Make command line `line` of a loaded plugin known as `title`, until the
/// next [`publish_loaded`]: one its tabs have no button for.
pub fn publish_command(line: &str, title: &str) {
    LOADED.with_borrow_mut(|loaded| {
        loaded
            .entry(line.to_ascii_uppercase())
            .or_insert_with(|| (keep(title), IconKind::Glyph("")));
    });
}

/// What a loaded plugin's tab has for the command line or list id `line`.
fn loaded(line: &str) -> Option<Entry> {
    LOADED.with_borrow(|loaded| {
        if loaded.is_empty() {
            return None;
        }
        let key = crate::ui::cui::xml::plain_line(line.trim().trim_start_matches('\''));
        loaded.get(&key.to_ascii_uppercase()).copied()
    })
}

/// Whether a loaded plugin's tab offers the command line or list `line`.
pub fn is_loaded(line: &str) -> bool {
    loaded(line).is_some()
}

/// The picture of a command line, for surfaces that show the command
/// outside the ribbon. A leading `'` (transparent use) or `-` (command-line
/// variant) is ignored when looking up the base command's picture. The
/// user's own picture of the command comes first.
pub fn command_icon(command: &str) -> Option<&'static [u8]> {
    crate::ui::user_commands::own_face(command)
        .and_then(|own| own.icon)
        .or_else(|| shipped_icon(command))
        .or_else(|| match loaded(command)?.1 {
            IconKind::Svg(bytes) => Some(bytes),
            IconKind::Glyph(_) => None,
        })
}

/// [`command_icon`] for the 3D mouse, which gets an icon's own art and not a
/// picture from a file: the shipped one stands in for it.
pub fn driver_icon(command: &str) -> Option<&'static [u8]> {
    command_icon(command)
        .filter(|bytes| !crate::ui::user_commands::is_own_art(bytes))
        .or_else(|| shipped_icon(command))
}

/// The name of a command line, untranslated: the user's, else the table's,
/// else a loaded plugin's.
pub fn command_name(command: &str) -> Option<String> {
    let key = command.trim().trim_start_matches('\'').to_ascii_uppercase();
    crate::ui::user_commands::own_face(&key)
        .and_then(|own| own.name)
        .or_else(|| ribbon_commands().get(&key).map(|(name, _)| name.to_string()))
        .or_else(|| loaded(&key).map(|(name, _)| name.replace('\n', " ")))
        .filter(|name| !name.trim().is_empty())
}

fn shipped_icon(command: &str) -> Option<&'static [u8]> {
    let key = crate::ui::cui::xml::plain_line(command.trim().trim_start_matches('\''))
        .to_ascii_uppercase();
    let commands = ribbon_commands();
    let entry = commands
        .get(&key)
        .or_else(|| key.strip_prefix('-').and_then(|base| commands.get(base)))?;
    match entry.1 {
        IconKind::Svg(bytes) => Some(bytes),
        IconKind::Glyph(_) => None,
    }
}

/// The first word of an upper-case command line, when it has more.
fn verb_of(upper: &str) -> Option<&str> {
    upper
        .split([';', ' '])
        .next()
        .filter(|verb| !verb.is_empty() && *verb != upper)
}

/// A ribbon button: its command line wins, its first word and id are
/// kept as first given.
fn add_line(out: &mut HashMap<String, Entry>, command: &str, entry: Entry) {
    let upper = command.to_ascii_uppercase();
    if let Some(verb) = verb_of(&upper) {
        out.entry(verb.to_string()).or_insert(entry);
    }
    out.insert(upper, entry);
}

fn add_tool(out: &mut HashMap<String, Entry>, tool: &ToolDef) {
    if let ModuleEvent::Command(command) = &tool.event {
        add_line(out, command, (tool.label, tool.icon));
    }
    if !tool.id.is_empty() {
        out.entry(tool.id.to_ascii_uppercase())
            .or_insert((tool.label, tool.icon));
    }
}

fn add_group(out: &mut HashMap<String, Entry>, group: &RibbonGroup) {
    for item in &group.tools {
        match item {
            RibbonItem::Tool(tool)
            | RibbonItem::LabeledTool(tool)
            | RibbonItem::LargeTool(tool)
            | RibbonItem::MediumTool { tool, .. } => add_tool(out, tool),
            RibbonItem::Dropdown {
                id,
                default,
                icon,
                items,
            }
            | RibbonItem::LabeledDropdown {
                id,
                default,
                icon,
                items,
                ..
            }
            | RibbonItem::LargeDropdown {
                id,
                default,
                icon,
                items,
                ..
            }
            | RibbonItem::MediumDropdown {
                id,
                default,
                icon,
                items,
                ..
            } => {
                for (command, label, icon) in items {
                    add_line(out, command, (*label, *icon));
                }
                if !id.is_empty() {
                    let label = items.first().map_or(*default, |(_, label, _)| *label);
                    out.entry(id.to_ascii_uppercase()).or_insert((label, *icon));
                }
            }
            RibbonItem::ToolGrid { columns }
            | RibbonItem::StyleComboGroup { rows: columns, .. } => {
                for tool in columns.iter().flatten() {
                    add_tool(out, tool);
                }
            }
            RibbonItem::LayerComboGroup { row2, row3 } => {
                for tool in row2.iter().chain(row3) {
                    add_tool(out, tool);
                }
            }
            RibbonItem::PropertiesGroup { match_prop } => add_tool(out, match_prop),
        }
    }
}

fn picture(image: Option<&Image>) -> Option<IconKind> {
    match image? {
        Image::Glyph(text) => Some(IconKind::Glyph(keep(text))),
        image => image.picture().map(IconKind::Svg),
    }
}

/// The ids of the commands the ribbon panels of `file` use.
fn ribbon_command_ids(file: &CuiFile) -> std::collections::HashSet<&str> {
    fn rows<'a>(list: &'a [PanelRow], out: &mut std::collections::HashSet<&'a str>) {
        for row in list {
            for item in &row.items {
                match item {
                    PanelItem::Button { tool, .. } => {
                        out.insert(tool.cmd.as_str());
                    }
                    PanelItem::Split(split) => {
                        out.extend(split.tools.iter().map(|t| t.cmd.as_str()))
                    }
                    PanelItem::SubPanel(sub) => rows(sub, out),
                    _ => {}
                }
            }
        }
    }
    let mut out = std::collections::HashSet::new();
    for panel in &file.ribbon_panels {
        rows(&panel.rows, &mut out);
    }
    out
}

/// The upper-case command line a macro types (`^C^C_LAYER` → `LAYER`,
/// `ZOOM EXTENTS`), when it is only words; a transparent or command-line
/// form, or a macro with Enters, pauses or codes in it, gives none.
fn command_line_of(macro_: &str) -> Option<String> {
    let line = crate::ui::cui::xml::plain_line(macro_);
    let words = line
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '_' | '-'));
    (words && !line.is_empty() && !line.starts_with('-')).then(|| line.to_ascii_uppercase())
}

/// The table `file` (the shipped customization file) gives; its ribbon
/// panels are read as converted once (`native::shipped`).
fn build(file: &CuiFile) -> HashMap<String, Entry> {
    let mut out = HashMap::new();
    let shipped = crate::ui::ribbon::native::shipped();
    for panel in shipped {
        add_group(&mut out, &panel.native.group);
    }
    let from_tabs: std::collections::HashSet<String> = out.keys().cloned().collect();
    let slide_outs = shipped
        .iter()
        .filter_map(|panel| panel.native.extras.as_ref());
    for extras in slide_outs {
        for tool in extras.tools() {
            for &(command, label, icon) in tool.list() {
                if let IconKind::Svg(_) = icon {
                    out.entry(command.to_string()).or_insert((label, icon));
                }
            }
            if let IconKind::Svg(_) = tool.tool.icon {
                out.entry(tool.command().to_string())
                    .or_insert((tool.tool.label, tool.tool.icon));
            }
        }
    }
    let on_ribbon = ribbon_command_ids(file);
    for command in &file.commands {
        let Some(icon) = picture(command.small.as_ref()) else {
            continue;
        };
        let Some(line) = command_line_of(&command.macro_) else {
            continue;
        };
        // A command a shipped panel's button already gave keeps that; one
        // on a panel drawn from the CUI comes from the file.
        if on_ribbon.contains(command.id.as_str()) && out.contains_key(&line) {
            continue;
        }
        // A button's name stays; the command's picture wins.
        let name = match out.get(&line) {
            Some(known) if from_tabs.contains(&line) => known.0,
            _ => keep(&command.name),
        };
        out.insert(line, (name, icon));
    }
    for sysvar in crate::modules::registry::system_variables() {
        out.entry(sysvar.to_string()).or_insert((
            "System Variable",
            IconKind::Svg(crate::modules::registry::SYSVAR_ICON),
        ));
    }
    // Twice: an alias of an alias gets its picture the second time.
    let aliases = crate::command::aliases::default_alias_rows();
    for _ in 0..2 {
        for (alias, target) in &aliases {
            if let Some(entry) = out.get(target).copied() {
                out.entry(alias.clone()).or_insert(entry);
            }
        }
    }
    out
}

#[cfg(test)]
#[path = "command_table_tests.rs"]
mod tests;
