//! The customization file: toolbars, the menu bar, the Quick Access
//! Toolbar, the shortcut-menu edits and the workspaces, in one model.
//!
//! A [`CuiFile`] is one `.cui` file. The shipped main file is read-only;
//! the user's edits and any partial files are read on top of it. The file
//! only holds definitions and the *default* placement of each toolbar;
//! where a toolbar actually sits is kept per workspace in the settings.

pub mod abbrev;
pub mod changes;
pub mod command;
pub mod cuix;
pub mod duplicate;
pub mod edit;
pub mod edit_command;
pub mod edit_ribbon;
pub mod edit_toolbox;
pub mod edit_workspace;
pub mod ids;
pub mod legacy_panels;
pub mod import;
pub mod lisp;
pub mod merge;
pub mod mouse;
pub mod object_props;
pub mod rename;
pub mod replace;
pub mod palette_layout;
pub mod partial;
pub mod partial_move;
pub mod partial_tools;
pub mod qat;
pub mod ribbon;
pub mod share;
pub mod shortcut;
pub mod store;
pub mod workspace;
pub mod xml;

pub use workspace::{PanelState, SwitchItem, Tristate, WsListEntry, WsPanel, WsRef, WsStack};

#[cfg(test)]
mod asset_tests;
#[cfg(test)]
mod tests;

use crate::ui::ribbon::QatPosition;

/// What happened to the customization files.
#[derive(Clone, Debug)]
pub enum Msg {
    /// CUILOAD read a partial file: its path, what it held, and the print
    /// of its bytes (see [`merge::print_of`]).
    Loaded(String, Box<Result<(CuiFile, String), String>>),
    /// Import… or CUIIMPORT read a file: its path and what it held.
    ImportRead(String, Result<Box<import::Incoming>, String>),
    /// Export… picked where the user's customizations go.
    ExportTo(String),
    /// The LISP files of the customization files were read, and the list of
    /// those APPLOAD loads.
    LispRead(Vec<(lisp::Source, lisp::Read)>, Vec<String>),
    /// The LISP files of the partial file of this group were copied beside
    /// this path, where it is saved now; then what follows.
    LispCopied(
        String,
        String,
        crate::ui::window::cui_editor::Then,
        Vec<lisp::Copied>,
    ),
    /// Load the LISP files that were asked about, or not.
    LispAnswer(bool),
    /// Something in the Customize window.
    Editor(Box<crate::ui::window::cui_editor::Msg>),
}

/// The shipped customization file's text.
pub const MAIN_CUI: &str = include_str!("../../../../../assets/cui/main.cui");

/// The shipped customization file: the default toolbars, the menu bar,
/// the Quick Access Toolbar and the workspaces. Read-only; the user's
/// edits are read on top of it.
pub fn main_cui() -> &'static CuiFile {
    static MAIN: std::sync::OnceLock<CuiFile> = std::sync::OnceLock::new();
    MAIN.get_or_init(|| match xml::read(MAIN_CUI) {
        Ok(mut file) => {
            // The file holds its command list; a tool written out whole
            // (none, the asset tests check) would still be taken in.
            command::adopt(&mut file, &[]);
            file
        }
        Err(err) => {
            // The asset tests keep this from happening; an empty file keeps
            // the app usable if it ever does.
            log::error!("the shipped customization file is broken: {err}");
            CuiFile::default()
        }
    })
}

/// The picture a tool shows at `size` px: its own, else its command's
/// ribbon icon.
pub fn tool_icon(tool: &Tool) -> Option<&'static [u8]> {
    match &tool.small {
        // A name OCS has no picture for (a file from another program)
        // shows its command's.
        Some(Image::Builtin(name)) => {
            crate::ui::icons::builtin_icon(name).or_else(|| command_icon(&tool.command))
        }
        Some(Image::File(file)) => crate::ui::user_commands::art_for_picture(file),
        Some(Image::Text(text)) => abbrev::picture(text),
        Some(Image::Glyph(_)) => None,
        None => command_icon(&tool.command),
    }
}

/// The title `tool` shows, untranslated: see [`title_or_name`].
pub fn tool_title(tool: &Tool) -> std::borrow::Cow<'_, str> {
    title_or_name(&tool.title, &tool.cmd, &tool.command)
}

/// `title` of command `id`, which runs `macro_`. One without a title, or
/// with its bare command line for one (added on the ribbon or the Quick
/// Access Toolbar), shows the name the command has: a shipped one, or a
/// loaded plugin's. Without a name it shows its command line, never
/// nothing.
pub fn title_or_name<'t>(title: &'t str, id: &str, macro_: &str) -> std::borrow::Cow<'t, str> {
    use std::borrow::Cow;
    let bare = title.trim();
    // Most have a title: nothing is looked up for those.
    if !bare.is_empty() && !bare.eq_ignore_ascii_case(xml::plain_line(macro_)) {
        return Cow::Borrowed(title);
    }
    let line = xml::shown_line(macro_);
    let shipped = !bare.is_empty() && main_cui().command(id).is_some_and(|c| c.name == title);
    if shipped || line.is_empty() {
        return Cow::Borrowed(title);
    }
    let verb = crate::ui::ribbon::command_verb(macro_);
    crate::ui::command_table::command_name(&line)
        .or_else(|| crate::ui::command_table::command_name(verb))
        .map_or_else(
            || {
                if bare.is_empty() {
                    Cow::Owned(line)
                } else {
                    Cow::Borrowed(title)
                }
            },
            Cow::Owned,
        )
}

/// The ribbon icon of the command a macro starts; else the picture of
/// the shipped file's first command that starts the same command (a
/// partial file's tool with a picture OCS doesn't have).
pub fn command_icon(macro_: &str) -> Option<&'static [u8]> {
    let verb = xml::macro_command(macro_)?;
    let verb = verb.trim_start_matches('\'');
    crate::ui::command_table::command_icon(verb).or_else(|| main_picture(verb))
}

/// The command a macro's first entry starts: its first word
/// (`SOLIDEDIT FACE EXTRUDE` → `SOLIDEDIT`).
fn first_word(entry: &str) -> &str {
    entry.split_whitespace().next().unwrap_or_default()
}

/// The picture of the shipped file's first command (in file order) that
/// starts command `verb` (its first word) and has a picture of its own.
fn main_picture(verb: &str) -> Option<&'static [u8]> {
    static PICTURES: std::sync::OnceLock<rustc_hash::FxHashMap<String, &'static [u8]>> =
        std::sync::OnceLock::new();
    PICTURES
        .get_or_init(|| {
            let mut map = rustc_hash::FxHashMap::default();
            for command in &main_cui().commands {
                let Some(verb) = xml::macro_command(&command.macro_) else {
                    continue;
                };
                let verb = first_word(verb.trim_start_matches('\'')).to_string();
                if map.contains_key(&verb) {
                    continue;
                }
                let picture = [&command.small, &command.large]
                    .into_iter()
                    .flatten()
                    .find_map(Image::picture);
                if let Some(picture) = picture {
                    map.insert(verb, picture);
                }
            }
            map
        })
        .get(first_word(verb))
        .copied()
}

/// One customization file: a named group of toolbars, menus and the rest.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CuiFile {
    /// The group's name. A partial file's aliases are prefixed with it.
    pub group: String,
    /// The command list the buttons and menu items refer to.
    pub commands: Vec<command::CommandDef>,
    /// The toolboxes (command groups) in order, empty ones too, each with
    /// the order of its tools. Which toolbox a command is in is its
    /// `group`; this keeps the order and the toolboxes without tools.
    pub toolboxes: Vec<Toolbox>,
    pub toolbars: Vec<Toolbar>,
    /// The pull-down menus, in menu-bar order.
    pub menus: Vec<Menu>,
    /// The right-click menus, by their fixed aliases (see [`shortcut`]):
    /// never on the menu bar.
    pub shortcut_menus: Vec<Menu>,
    pub qat: Option<QatDef>,
    pub workspaces: Vec<Workspace>,
    /// The switch list: the workspaces in order, with separators and
    /// whether each shows. `None` when the file has none (its workspaces in
    /// file order, all shown); a user's list replaces the ones below it.
    pub workspace_list: Option<Vec<WsListEntry>>,
    /// The workspace IDs there were when `workspace_list` was last
    /// written: one the list leaves out that is not among them came later,
    /// and is added (see `merge`). Empty: none kept.
    pub workspace_known: Vec<String>,
    /// The ribbon tabs that come with OCS and those of the plugins, by id,
    /// in tab-row order. Not read or written: set by the app, for the merge and the edits.
    pub shipped_tabs: Vec<String>,
    /// The ribbon tabs each workspace that comes with OCS lists, by the
    /// workspace's id. Not read or written: set by the merge, for the edits.
    pub shipped_lists: Vec<(String, Vec<WsRef>)>,
    /// The user's own ribbon panels.
    pub ribbon_panels: Vec<ribbon::RibbonPanelDef>,
    /// The user's own ribbon tabs, in tab-row order.
    pub ribbon_tabs: Vec<ribbon::RibbonTabDef>,
    /// The tabs shown only while something happens: text being edited,
    /// table cells picked, a block in the block editor.
    pub tab_rules: Vec<ribbon::TabRule>,
    /// The keyboard shortcuts of commands (`AcceleratorRoot`), the ones
    /// for every platform; those for one platform stay in `extra`.
    pub accelerators: Vec<Accelerator>,
    /// What a double-click on an object runs, by kind of object.
    pub double_clicks: Vec<mouse::DoubleClick>,
    /// What the mouse buttons run, by the keys held with them.
    pub mouse_buttons: Vec<mouse::ButtonGroup>,
    /// The properties Quick Properties and the tooltip show, by kind of
    /// object.
    pub object_props: Vec<object_props::ObjectProps>,
    /// The LISP files that load with it.
    pub lisp_files: Vec<lisp::LispFile>,
    /// Elements this version does not know, kept as their source text so a
    /// file from a later version survives a save.
    pub extra: Vec<String>,
}

/// A keyboard shortcut of a command: what it runs, and its key as menus
/// show it (`Ctrl+Shift+S`, `F1`). An empty key, in the user's file only,
/// takes away the keys the files below give that command.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Accelerator {
    pub key: String,
    pub command: String,
}

/// A toolbox: a group of commands in the Command List (the file's
/// `MacroGroup`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Toolbox {
    /// Its name; empty for the commands filed under none (Custom).
    pub name: String,
    /// Its commands' IDs in order. In the user's file it may name commands
    /// of the files below it (written as `OcsOrder`).
    pub order: Vec<String>,
    /// In the user's file: the name of the toolbox below it this one
    /// renames (`OcsWas`).
    pub was: String,
    /// In the user's file: the toolbox below it of this name is removed
    /// (`OcsDeleted`).
    pub deleted: bool,
}

/// Toolboxes in order, each with the places of its tools in the file's
/// `commands` (see [`CuiFile::toolbox_index`]).
pub type ToolboxIndex = Vec<(String, Vec<usize>)>;

impl CuiFile {
    /// The keys of command `id`, as menus show them, in file order.
    pub fn keys_of(&self, id: &str) -> Vec<&str> {
        self.accelerators
            .iter()
            .filter(|a| !a.key.is_empty() && a.command.eq_ignore_ascii_case(id))
            .map(|a| a.key.as_str())
            .collect()
    }

    /// The toolbox named `name` (any case).
    pub fn toolbox(&self, name: &str) -> Option<&Toolbox> {
        self.toolboxes
            .iter()
            .find(|t| t.name.trim().eq_ignore_ascii_case(name.trim()))
    }

    /// The commands of toolbox `name`, in its order: those its order lists
    /// first, then the others filed under it in file order.
    pub fn toolbox_tools(&self, name: &str) -> Vec<&command::CommandDef> {
        let mut tools: Vec<usize> = (0..self.commands.len())
            .filter(|i| {
                let group = &self.commands[*i].group;
                group.trim().eq_ignore_ascii_case(name.trim())
            })
            .collect();
        self.sort_tools(name, &mut tools);
        tools.into_iter().map(|i| &self.commands[i]).collect()
    }

    /// Every toolbox in order (see [`Self::toolbox_names`]) with the places
    /// of its tools (see [`Self::toolbox_tools`]) in `commands`, in one pass
    /// over the commands. For the files in effect it is kept: see
    /// [`merge::Cui::toolboxes`].
    pub fn toolbox_index(&self) -> ToolboxIndex {
        let mut at: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut out: ToolboxIndex = Vec::new();
        for toolbox in self.toolboxes.iter().filter(|t| !t.deleted) {
            let name = toolbox.name.trim();
            if let std::collections::hash_map::Entry::Vacant(slot) =
                at.entry(name.to_ascii_lowercase())
            {
                slot.insert(out.len());
                out.push((name.to_string(), Vec::new()));
            }
        }
        for (place, command) in self.commands.iter().enumerate() {
            let group = command.group.trim();
            let index = *at.entry(group.to_ascii_lowercase()).or_insert_with(|| {
                out.push((group.to_string(), Vec::new()));
                out.len() - 1
            });
            out[index].1.push(place);
        }
        for (name, tools) in &mut out {
            self.sort_tools(name, tools);
        }
        out
    }

    /// `tools` (places in `commands`) of toolbox `name` in its order, the
    /// others after them as they were.
    fn sort_tools(&self, name: &str, tools: &mut [usize]) {
        let order: &[String] = self.toolbox(name).map_or(&[], |t| t.order.as_slice());
        if order.is_empty() {
            return;
        }
        let rank: std::collections::HashMap<String, usize> = order
            .iter()
            .enumerate()
            .rev()
            .map(|(i, id)| (id.to_ascii_lowercase(), i))
            .collect();
        tools.sort_by_cached_key(|i| {
            rank.get(&self.commands[*i].id.to_ascii_lowercase())
                .copied()
                .unwrap_or(order.len())
        });
    }

    /// The toolbox names in order: those listed, then any group a command
    /// is filed under that none lists.
    pub fn toolbox_names(&self) -> Vec<String> {
        self.toolbox_index()
            .into_iter()
            .map(|(name, _)| name)
            .collect()
    }

    /// The toolbar with alias `alias`, else the one with that ID.
    pub fn toolbar(&self, alias: &str) -> Option<&Toolbar> {
        self.toolbars
            .iter()
            .find(|t| t.alias.eq_ignore_ascii_case(alias))
            .or_else(|| {
                self.toolbars
                    .iter()
                    .find(|t| !t.uid.is_empty() && t.uid.eq_ignore_ascii_case(alias))
            })
    }

    pub fn menu(&self, alias: &str) -> Option<&Menu> {
        self.menus
            .iter()
            .find(|m| m.alias.eq_ignore_ascii_case(alias))
    }

    /// The right-click menu known as `alias`, else the first that shows
    /// for it (one with an ID of its own).
    pub fn shortcut_menu(&self, alias: &str) -> Option<&Menu> {
        self.shortcut_menus
            .iter()
            .find(|m| m.alias.eq_ignore_ascii_case(alias))
            .or_else(|| self.shortcut_menus.iter().find(|m| m.answers_to(alias)))
    }

    /// The right-click menus that show for `alias`, in their order.
    pub fn shortcut_menus_for(&self, alias: &str) -> Vec<&Menu> {
        self.shortcut_menus
            .iter()
            .filter(|m| !m.deleted && m.answers_to(alias))
            .collect()
    }

    /// The right-click menus for `alias` in a workspace of partial file
    /// `group` (`None`: of OCS or the user): the menus it shows, and those
    /// it takes only the missing rows of. A workspace of a partial file
    /// shows that file's menu alone, or OCS's when the file has none; one of
    /// OCS shows OCS's and the user's, then what the partial files add.
    pub fn shortcut_menus_in(&self, alias: &str, group: Option<&str>) -> (Vec<&Menu>, Vec<&Menu>) {
        let (of_files, own): (Vec<&Menu>, Vec<&Menu>) = self
            .shortcut_menus_for(alias)
            .into_iter()
            .partition(|m| m.alias.contains(':'));
        let Some(group) = group else {
            return (own, of_files);
        };
        let its: Vec<&Menu> = of_files
            .into_iter()
            .filter(|m| merge::without_group(group, &m.alias).is_some())
            .collect();
        (if its.is_empty() { own } else { its }, Vec::new())
    }

    pub fn ribbon_panel(&self, alias: &str) -> Option<&ribbon::RibbonPanelDef> {
        self.ribbon_panels
            .iter()
            .find(|p| p.alias.eq_ignore_ascii_case(alias))
    }

    pub fn ribbon_tab(&self, alias: &str) -> Option<&ribbon::RibbonTabDef> {
        self.ribbon_tabs
            .iter()
            .find(|t| t.alias.eq_ignore_ascii_case(alias))
    }

    pub fn workspace(&self, name: &str) -> Option<&Workspace> {
        self.workspaces
            .iter()
            .find(|w| w.name.eq_ignore_ascii_case(name))
    }

    /// The switch list: its own, or the workspaces in order, all shown.
    pub fn switch_list(&self) -> Vec<WsListEntry> {
        match &self.workspace_list {
            Some(list) => list.clone(),
            None => self
                .workspaces
                .iter()
                .map(|w| WsListEntry::workspace(w.name.clone()))
                .collect(),
        }
    }

    /// What the switch lists show, in order: the workspaces whose Display
    /// is on, and the separators between them (never two in a row, none
    /// first or last).
    pub fn switch_items(&self) -> Vec<SwitchItem> {
        let mut out: Vec<SwitchItem> = Vec::new();
        for entry in self.switch_list().iter().filter(|e| e.display) {
            if entry.is_separator() {
                if out.last().is_some_and(|l| !l.is_separator()) {
                    out.push(SwitchItem::default());
                }
                continue;
            }
            let Some(workspace) = self.workspace(&entry.name) else {
                continue;
            };
            out.push(SwitchItem {
                name: workspace.name.clone(),
                title: workspace_title(&workspace.name),
                description: workspace_description(workspace),
            });
        }
        if out.last().is_some_and(SwitchItem::is_separator) {
            out.pop();
        }
        out
    }

    /// The workspace with ID `id`.
    pub fn workspace_by_id(&self, id: &str) -> Option<&Workspace> {
        self.workspaces
            .iter()
            .find(|w| w.uid().eq_ignore_ascii_case(id))
    }

    /// The workspace used when none is current: the one marked default,
    /// else the first.
    pub fn default_workspace(&self) -> Option<&Workspace> {
        self.workspaces
            .iter()
            .find(|w| w.default)
            .or_else(|| self.workspaces.first())
    }
}

/// Where a toolbar sits by default, or where a workspace puts it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ToolbarPos {
    #[default]
    Floating,
    Top,
    Left,
    Bottom,
    Right,
}

impl ToolbarPos {
    pub const ALL: [ToolbarPos; 5] = [
        ToolbarPos::Floating,
        ToolbarPos::Top,
        ToolbarPos::Left,
        ToolbarPos::Bottom,
        ToolbarPos::Right,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ToolbarPos::Floating => "floating",
            ToolbarPos::Top => "top",
            ToolbarPos::Left => "left",
            ToolbarPos::Bottom => "bottom",
            ToolbarPos::Right => "right",
        }
    }

    pub fn from_key(key: &str) -> Option<ToolbarPos> {
        Self::ALL
            .into_iter()
            .find(|pos| pos.key().eq_ignore_ascii_case(key.trim()))
    }
}

/// A toolbar definition.
#[derive(Clone, Debug, PartialEq)]
pub struct Toolbar {
    /// The name it is found by (`TOOLBAR <alias>`, flyout targets, the
    /// toolbar places a workspace keeps).
    pub alias: String,
    /// Its ID in the file (`tbDraw`): workspaces may refer to it by that.
    /// Empty when the file has none; the alias is written then.
    pub uid: String,
    /// The shown name. A shipped title is translated by its English
    /// text; a user's title is shown as typed.
    pub title: String,
    /// Default placement the first time a workspace shows it.
    pub pos: ToolbarPos,
    /// Whether a workspace that does not list it shows it by default.
    pub display: bool,
    /// Rows when floating by default.
    pub rows: u8,
    pub x: f32,
    pub y: f32,
    pub items: Vec<ToolbarItem>,
    pub extra: Vec<String>,
    /// A toolbar of the main file the user's file takes out.
    pub deleted: bool,
}

impl Default for Toolbar {
    fn default() -> Self {
        Toolbar {
            alias: String::new(),
            uid: String::new(),
            title: String::new(),
            pos: ToolbarPos::Floating,
            display: false,
            rows: 1,
            x: 0.0,
            y: 0.0,
            items: Vec::new(),
            extra: Vec::new(),
            deleted: false,
        }
    }
}

impl Toolbar {
    /// A toolbar holding a control keeps to one row.
    pub fn has_control(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, ToolbarItem::Control(..)))
    }
}

/// One item of a toolbar or of the Quick Access Toolbar.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolbarItem {
    Tool(Tool),
    /// A button that opens another toolbar as a strip of tools.
    Flyout(Flyout),
    Separator,
    /// A control, and its width in pixels on a toolbar (`Width`); `None`:
    /// its own width.
    Control(ControlKind, Option<u16>),
    /// An element of the file OCS does not know, as its source text: shown
    /// as nothing and written back where it was.
    Kept(String),
}

/// A command button (or a menu item).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tool {
    /// Stable across edits; generated once.
    pub id: String,
    /// The id of the command in the list it refers to; empty for a tool
    /// still written out whole (an older file, or one an edit just made,
    /// until it is taken into the list).
    pub cmd: String,
    /// Its own text, shown instead of the command's name (a menu item's
    /// `&` letter, a ribbon button's text). Empty: the command's name.
    pub label: String,
    /// Tooltip and menu label: its label, else its command's name. The
    /// title, help, command and pictures below are filled from the command.
    pub title: String,
    /// The status-bar help line.
    pub help: String,
    /// The command line or macro, e.g. `LINE` or `^C^C_ZOOM _E`.
    pub command: String,
    pub small: Option<Image>,
    pub large: Option<Image>,
    /// A ribbon button's KeyTip; empty: made from its title.
    pub keytip: String,
    /// A ribbon button's own id, when it is not its command line (the
    /// ribbon's `ZOOM_EXT` runs `ZOOM EXTENTS`): what lights it, its key
    /// tip and its place in searches go by. Empty: its command line.
    pub ribbon_id: String,
    /// A ribbon toggle button's state: a DIESEL expression; the button is
    /// lit while it gives `!.`. `None`: a plain button.
    pub toggle: Option<String>,
}

/// A flyout button.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Flyout {
    /// Stable across edits: the key of the last tool picked from it.
    pub id: String,
    pub title: String,
    /// Alias of the toolbar whose tools it lists.
    pub target: String,
    /// Its own face. `None` shows the last tool picked (else the first).
    pub own_icon: Option<Image>,
}

/// A button's picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Image {
    /// A name in the app's icon set, e.g. `draw/line`.
    Builtin(String),
    /// An SVG or PNG file.
    File(String),
    /// 1 to 3 letters drawn as the picture, `(LOL)` in the file.
    Text(String),
    /// Characters drawn as text, as they are (`½`, `•`, `1.`), `glyph:½`
    /// in the file: the ribbon's own text pictures.
    Glyph(String),
}

impl Image {
    const FILE_PREFIX: &'static str = "file:";
    const GLYPH_PREFIX: &'static str = "glyph:";

    /// The attribute text: a builtin name, or `file:` and a path.
    pub fn to_attr(&self) -> String {
        match self {
            Image::Builtin(name) => name.clone(),
            Image::File(path) => format!("{}{path}", Self::FILE_PREFIX),
            Image::Text(text) => format!("({text})"),
            Image::Glyph(text) => format!("{}{text}", Self::GLYPH_PREFIX),
        }
    }

    /// Its picture: a built-in icon, a picture file the user gave, or the
    /// letters drawn.
    pub fn picture(&self) -> Option<&'static [u8]> {
        match self {
            Image::Builtin(name) => crate::ui::icons::builtin_icon(name),
            Image::File(file) => crate::ui::user_commands::art_for_picture(file),
            Image::Text(text) => abbrev::picture(text),
            Image::Glyph(_) => None,
        }
    }

    pub fn from_attr(text: &str) -> Option<Image> {
        if let Some(glyph) = text.trim_start().strip_prefix(Self::GLYPH_PREFIX) {
            return Some(Image::Glyph(glyph.to_string()));
        }
        let text = text.trim();
        if text.is_empty() {
            None
        } else if let Some(path) = text.strip_prefix(Self::FILE_PREFIX) {
            Some(Image::File(path.to_string()))
        } else if let Some(letters) = text
            .strip_prefix('(')
            .and_then(|t| t.strip_suffix(')'))
            .map(abbrev::clean)
            .filter(|l| !l.is_empty())
        {
            Some(Image::Text(letters))
        } else {
            Some(Image::Builtin(text.to_string()))
        }
    }
}

/// The controls a toolbar can hold: a list or a picker of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlKind {
    Layer,
    Color,
    Linetype,
    Lineweight,
    PlotStyle,
    TextStyle,
    DimStyle,
    TableStyle,
    MleaderStyle,
    VisualStyle,
    NamedView,
    Ucs,
    Workspace,
    ViewportScale,
    UndoList,
    RedoList,
    /// The Quick Access Toolbar's own controls.
    SwitchWindows,
    UserInterface,
    DimLayer,
    MleaderLayer,
    CenterLayer,
    /// The block editor's visibility states: the whole Visibility panel.
    VisibilityState,
    /// The text editor's style gallery and text height box.
    TextStyleGallery,
    /// The text editor's font, colour and layer lists.
    TextFormatLists,
    /// The text editor's oblique angle, tracking and width factor boxes.
    TextFormat,
    /// The xref fading switch and amount.
    XrefFade,
    /// The layer new text goes on (TEXTLAYER).
    TextLayer,
    /// A box whose text opens Find and Replace.
    TextFind,
    /// The height new text takes (TEXTSIZE).
    TextHeight,
    /// The transparency of the selected objects, or of new ones.
    Transparency,
}

impl ControlKind {
    pub const ALL: [ControlKind; 30] = [
        ControlKind::Layer,
        ControlKind::Color,
        ControlKind::Linetype,
        ControlKind::Lineweight,
        ControlKind::PlotStyle,
        ControlKind::TextStyle,
        ControlKind::DimStyle,
        ControlKind::TableStyle,
        ControlKind::MleaderStyle,
        ControlKind::VisualStyle,
        ControlKind::NamedView,
        ControlKind::Ucs,
        ControlKind::Workspace,
        ControlKind::ViewportScale,
        ControlKind::UndoList,
        ControlKind::RedoList,
        ControlKind::SwitchWindows,
        ControlKind::UserInterface,
        ControlKind::DimLayer,
        ControlKind::MleaderLayer,
        ControlKind::CenterLayer,
        ControlKind::VisibilityState,
        ControlKind::TextStyleGallery,
        ControlKind::TextFormatLists,
        ControlKind::TextFormat,
        ControlKind::XrefFade,
        ControlKind::TextLayer,
        ControlKind::TextFind,
        ControlKind::TextHeight,
        ControlKind::Transparency,
    ];

    pub fn key(self) -> &'static str {
        match self {
            ControlKind::Layer => "layer",
            ControlKind::Color => "color",
            ControlKind::Linetype => "linetype",
            ControlKind::Lineweight => "lineweight",
            ControlKind::PlotStyle => "plot-style",
            ControlKind::TextStyle => "text-style",
            ControlKind::DimStyle => "dim-style",
            ControlKind::TableStyle => "table-style",
            ControlKind::MleaderStyle => "mleader-style",
            ControlKind::VisualStyle => "visual-style",
            ControlKind::NamedView => "named-view",
            ControlKind::Ucs => "ucs",
            ControlKind::Workspace => "workspace",
            ControlKind::ViewportScale => "viewport-scale",
            ControlKind::UndoList => "undo-list",
            ControlKind::RedoList => "redo-list",
            ControlKind::SwitchWindows => "switch-windows",
            ControlKind::UserInterface => "user-interface",
            ControlKind::DimLayer => "dim-layer",
            ControlKind::MleaderLayer => "mleader-layer",
            ControlKind::CenterLayer => "center-layer",
            ControlKind::VisibilityState => "visibility-state",
            ControlKind::TextStyleGallery => "text-style-gallery",
            ControlKind::TextFormatLists => "text-format-lists",
            ControlKind::TextFormat => "text-format",
            ControlKind::XrefFade => "xref-fade",
            ControlKind::TextLayer => "text-layer",
            ControlKind::TextFind => "text-find",
            ControlKind::TextHeight => "text-height",
            ControlKind::Transparency => "transparency",
        }
    }

    /// Whether the control works only on its own contextual tab (the text
    /// editor's and the block editor's) or has no toolbar list, so only a
    /// ribbon panel takes it.
    pub fn ribbon_only(self) -> bool {
        matches!(
            self,
            ControlKind::TextStyleGallery
                | ControlKind::TextFormatLists
                | ControlKind::TextFormat
                | ControlKind::VisibilityState
                | ControlKind::Transparency
        )
    }

    /// Whether the control belongs to the Quick Access Toolbar only.
    pub fn qat_only(self) -> bool {
        matches!(
            self,
            ControlKind::SwitchWindows | ControlKind::UserInterface
        )
    }

    /// Whether a ribbon panel takes the control: all but the Quick Access
    /// Toolbar's User Interface menu.
    pub fn on_ribbon(self) -> bool {
        self != ControlKind::UserInterface
    }

    pub fn from_key(key: &str) -> Option<ControlKind> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.key().eq_ignore_ascii_case(key.trim()))
    }
}

/// A pull-down menu or a submenu.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Menu {
    pub alias: String,
    /// The label, with `&` before the mnemonic letter.
    pub title: String,
    /// Filled in at run time instead of from `items`: `toolbars` lists the
    /// toolbars. Empty for an ordinary menu.
    pub generated: String,
    pub items: Vec<MenuItem>,
    pub extra: Vec<String>,
    /// A menu of the main or a partial file the user's file takes out.
    pub deleted: bool,
    /// A right-click menu's aliases, when it has more than one or an ID of
    /// its own (then `alias` is that ID): every alias it shows for, in
    /// order, typed ones too. Empty: `alias` alone.
    pub aliases: Vec<String>,
}

impl Menu {
    /// The aliases a right-click menu shows for.
    pub fn answers(&self) -> Vec<&str> {
        if self.aliases.is_empty() {
            vec![self.alias.as_str()]
        } else {
            self.aliases.iter().map(String::as_str).collect()
        }
    }

    /// Whether the right-click menu shows for `alias`.
    pub fn answers_to(&self, alias: &str) -> bool {
        self.answers().iter().any(|a| a.eq_ignore_ascii_case(alias))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum MenuItem {
    Item(Tool),
    Sub(Menu),
    Separator,
    /// An element of the file OCS does not know, as its source text: shown
    /// as nothing and written back where it was.
    Kept(String),
}

/// The Quick Access Toolbar's items.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct QatDef {
    pub items: Vec<ToolbarItem>,
}

/// The endings of the customization files OCS reads.
pub const READ_TYPES: &[&str] = &["cui", "cuix", "xml"];

/// The filter name of the dialogs that open a customization file.
pub fn open_filter() -> String {
    crate::tr!("cui", "file-filter", types = "*.cui, *.cuix".to_string())
}

/// The filter name of the dialogs that save one.
pub fn save_filter() -> String {
    crate::tr!("cui", "file-filter", types = "*.cui".to_string())
}

/// The workspace of a new user: the ribbon with every tab.
pub const RIBBON_WORKSPACE: &str = "wsAllTools";
/// Its partner with toolbars.
pub const CLASSIC_WORKSPACE: &str = "wsClassic";
/// The ribbon workspaces that come with OCS, each with the toolbar one the
/// Interface Settings switch to and back from; a toolbar one goes back to
/// the first that names it.
pub const WORKSPACE_PARTNERS: [(&str, &str); 5] = [
    ("wsDraftingAnnotation", CLASSIC_WORKSPACE),
    (RIBBON_WORKSPACE, CLASSIC_WORKSPACE),
    ("ws3dModeling", "ws3dModelingClassic"),
    ("ws3dBasics", "ws3dModelingClassic"),
    ("wsCivil", "wsCivilClassic"),
];

/// A workspace's name as shown: one that comes with OCS, under its name,
/// translated by its ID; any other as it is written.
pub fn workspace_title(name: &str) -> String {
    let id = main_cui()
        .workspaces
        .iter()
        .find(|w| w.name.eq_ignore_ascii_case(name))
        .map(|w| w.uid());
    let shipped = match id {
        Some(RIBBON_WORKSPACE) => Some(crate::tr!("cui", "workspace-all-tools")),
        Some(CLASSIC_WORKSPACE) => Some(crate::tr!("cui", "workspace-classic")),
        Some("ws3dModelingClassic") => Some(crate::tr!("cui", "workspace-3d-modeling-classic")),
        Some("wsCivil") => Some(crate::tr!("cui", "workspace-civil")),
        Some("wsCivilClassic") => Some(crate::tr!("cui", "workspace-civil-classic")),
        _ => None,
    };
    shipped.unwrap_or_else(|| name.to_string())
}

/// A workspace's description as shown: the one that comes with OCS,
/// translated, until the user writes another.
pub fn workspace_description(workspace: &Workspace) -> String {
    let shipped = main_cui()
        .workspace_by_id(workspace.uid())
        .map(|w| w.description.as_str())
        .unwrap_or_default();
    if workspace.description.is_empty() || workspace.description == shipped {
        crate::t!(shipped).into_owned()
    } else {
        workspace.description.clone()
    }
}

/// The tool button size: 16, 24 or 32 px.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ButtonSize {
    #[default]
    Small,
    Large,
    ExtraLarge,
}

impl ButtonSize {
    pub const ALL: [ButtonSize; 3] = [ButtonSize::Small, ButtonSize::Large, ButtonSize::ExtraLarge];

    /// The `TOOLBUTTONSIZE` value.
    pub fn index(self) -> u8 {
        match self {
            ButtonSize::Small => 0,
            ButtonSize::Large => 1,
            ButtonSize::ExtraLarge => 2,
        }
    }

    pub fn from_index(index: i64) -> Option<ButtonSize> {
        Self::ALL
            .into_iter()
            .find(|size| i64::from(size.index()) == index)
    }

    pub fn key(self) -> &'static str {
        match self {
            ButtonSize::Small => "small",
            ButtonSize::Large => "large",
            ButtonSize::ExtraLarge => "extra-large",
        }
    }

    pub fn from_key(key: &str) -> Option<ButtonSize> {
        Self::ALL
            .into_iter()
            .find(|size| size.key().eq_ignore_ascii_case(key.trim()))
    }
}

fn qat_position_key(pos: QatPosition) -> &'static str {
    match pos {
        QatPosition::TitleBar => "title-bar",
        QatPosition::BeforeTabs => "before-tabs",
        QatPosition::BelowRibbon => "below-ribbon",
    }
}

/// What a workspace does with the Quick Access Toolbar.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WsQat {
    /// It stays as it is.
    Keep,
    Hidden,
    /// It shows, there.
    At(QatPosition),
}

impl Default for WsQat {
    fn default() -> Self {
        WsQat::At(QatPosition::default())
    }
}

impl WsQat {
    /// The choices, as the lists show them.
    pub const ALL: [WsQat; 5] = [
        WsQat::Keep,
        WsQat::Hidden,
        WsQat::At(QatPosition::TitleBar),
        WsQat::At(QatPosition::BeforeTabs),
        WsQat::At(QatPosition::BelowRibbon),
    ];

    /// The toolbar as `layout` shows it now.
    pub fn of(layout: &crate::ui::ribbon::RibbonLayout) -> WsQat {
        if layout.qat_hidden {
            WsQat::Hidden
        } else {
            WsQat::At(layout.qat_position)
        }
    }

    /// Puts `layout`'s toolbar as this says.
    pub fn apply(self, layout: &mut crate::ui::ribbon::RibbonLayout) {
        match self {
            WsQat::Keep => {}
            WsQat::Hidden => layout.qat_hidden = true,
            WsQat::At(position) => {
                layout.qat_hidden = false;
                layout.qat_position = position;
            }
        }
    }

    /// Its value in the file (`OcsQatPosition`).
    pub fn key(self) -> &'static str {
        match self {
            WsQat::Keep => "keep",
            WsQat::Hidden => "hidden",
            WsQat::At(position) => qat_position_key(position),
        }
    }

    pub fn from_key(key: &str) -> Option<WsQat> {
        Self::ALL
            .into_iter()
            .find(|qat| qat.key().eq_ignore_ascii_case(key.trim()))
    }

    pub fn label(self) -> String {
        match self {
            WsQat::Keep => crate::tr!("cui", "ws-keep"),
            WsQat::Hidden => crate::tr!("cui", "ws-hidden"),
            WsQat::At(position) => crate::ui::interface_settings::qat_position_label(position),
        }
    }
}

/// A workspace: which bars, menus, toolbars, ribbon tabs and panels show,
/// and the commands it runs when switched to.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Workspace {
    /// The shown name, and the one it is found by (`WSCURRENT`).
    pub name: String,
    /// The file's `UID`; the name when empty.
    pub id: String,
    pub description: String,
    /// Used when there is no current workspace yet, and by a reset.
    pub default: bool,
    pub menubar: Tristate,
    pub ribbon: Tristate,
    /// The menus on its menu bar, in order; `None` shows the file's menus.
    pub menus: Option<Vec<WsRef>>,
    pub toolbars: Vec<WorkspaceToolbar>,
    pub qat: WsQat,
    pub button_size: ButtonSize,
    /// The ribbon tabs it shows, by id; `None` shows them all.
    pub ribbon_tabs: Option<Vec<WsRef>>,
    /// The panels it opens, closes or places (the ribbon aside).
    pub panels: Vec<WsPanel>,
    pub stacks: Vec<WsStack>,
    /// Other entries of its panel list, kept as their source text.
    pub kept_panels: Vec<String>,
    /// The commands it runs when switched to, by id.
    pub on_switch: Vec<String>,
    /// The menus there were when `menus` was last written: a menu it
    /// leaves out that is not among them came later, and is added. Empty:
    /// none kept.
    pub known_menus: Vec<String>,
    /// The same for `ribbon_tabs`.
    pub known_tabs: Vec<String>,
    /// Its `ribbon_tabs` are those the workspace comes with, not changed by
    /// the user: the tabs of a later OCS version take their place.
    pub follows_tabs: bool,
    /// Attributes this version does not use, kept for the next save.
    pub attrs: Vec<(String, String)>,
    pub extra: Vec<String>,
}

impl Workspace {
    /// A workspace called `name` with id `id`, showing everything.
    pub fn named(name: impl Into<String>, id: impl Into<String>) -> Workspace {
        Workspace {
            name: name.into(),
            id: id.into(),
            ..Workspace::default()
        }
    }

    /// The file's `UID`.
    pub fn uid(&self) -> &str {
        if self.id.trim().is_empty() {
            &self.name
        } else {
            &self.id
        }
    }

    /// Whether the workspace has ribbon tab `alias` on its ribbon, shown
    /// or hidden (a hidden one can be shown again from the ribbon).
    pub fn lists_ribbon_tab(&self, alias: &str) -> bool {
        self.ribbon_tabs
            .as_ref()
            .is_none_or(|tabs| tabs.iter().any(|t| t.id.eq_ignore_ascii_case(alias)))
    }

    /// The menus its menu bar shows, in order; `None` for all of them.
    pub fn shown_menus(&self) -> Option<Vec<&str>> {
        self.menus.as_ref().map(|menus| {
            menus
                .iter()
                .filter(|m| m.display)
                .map(|m| m.id.as_str())
                .collect()
        })
    }
}

/// A toolbar a workspace shows, and where.
#[derive(Clone, Debug, PartialEq)]
pub struct WorkspaceToolbar {
    pub alias: String,
    /// Whether it shows (an entry that does not is kept, hidden).
    pub display: bool,
    pub pos: ToolbarPos,
    /// Docked: the row on its side (0 at the window edge).
    pub row: u16,
    /// Docked: the distance along the row in px.
    pub offset: f32,
    /// Floating: the top-left corner.
    pub x: f32,
    pub y: f32,
    /// Floating: the buttons per line (0: all in one line).
    pub cols: u16,
}

impl Default for WorkspaceToolbar {
    fn default() -> Self {
        WorkspaceToolbar {
            alias: String::new(),
            display: true,
            pos: ToolbarPos::default(),
            row: 0,
            offset: 0.0,
            x: 0.0,
            y: 0.0,
            cols: 0,
        }
    }
}
