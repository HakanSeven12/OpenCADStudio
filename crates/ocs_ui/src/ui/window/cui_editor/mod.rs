//! The Customize window (CUI), laid out as the Options window: its pages
//! in a rail on the left, grouped (Interface, Input), with "Customization
//! files" and "Manage changes" at its foot; on the right the page's title,
//! a preview of the picked toolbar, ribbon tab or panel or the Quick Access
//! Toolbar as the app draws it, and under it three columns: the page's
//! tree with its buttons, the picked element's properties in cards, and
//! the Command List to drag tools from. Cancel, Apply and OK at the foot.
//! A right-click in the tree offers what can be added or removed there. Changes are made on a
//! working copy shown in the window: Apply (and OK) put them in effect and
//! keep them in the user's customization file; Cancel, ✕ or Esc with
//! changes not applied asks whether to apply them first.

pub mod context_menu;
mod dialog;
pub mod import_view;
pub mod keys;
mod layout;
pub mod lisp;
pub use layout::view_window;
mod look;
pub mod mouse;
pub mod object_props;
pub mod pick;
pub mod picture;
mod props;
pub mod ribbon;
pub mod tools;
pub mod tree;
pub use tree::control_name;
pub use tree::flyout_fold_key;
mod tree_menu;
mod tree_search;
pub mod workspaces;

use std::collections::BTreeSet;

use iced::widget::{container, row, text};
use iced::{Element, Length};

use crate::ui::cui::partial_move::What;
use crate::ui::cui::{ControlKind, CuiFile, ToolbarPos};
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::text as ui_text;

/// The tree's top nodes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Node {
    #[default]
    Toolbars,
    Menus,
    Qat,
    ShortcutMenus,
    RibbonTabs,
    RibbonPanels,
    Workspaces,
    /// What the mouse buttons run.
    MouseButtons,
    /// What a double-click on an object runs.
    DoubleClick,
    /// The properties shown of each kind of object.
    ObjectProps,
    /// The keys that run commands.
    Keyboard,
    /// The short names typed for commands.
    Aliases,
    /// The LISP files of the customization files.
    Lisp,
}

impl Node {
    pub const ALL: [Node; 13] = [
        Node::Toolbars,
        Node::Menus,
        Node::Qat,
        Node::ShortcutMenus,
        Node::RibbonTabs,
        Node::RibbonPanels,
        Node::Workspaces,
        Node::MouseButtons,
        Node::DoubleClick,
        Node::ObjectProps,
        Node::Keyboard,
        Node::Aliases,
        Node::Lisp,
    ];

    /// The page's name in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Node::Toolbars => "toolbars",
            Node::Menus => "menus",
            Node::Qat => "qat",
            Node::ShortcutMenus => "shortcut-menus",
            Node::RibbonTabs => "ribbon-tabs",
            Node::RibbonPanels => "ribbon-panels",
            Node::Workspaces => "workspaces",
            Node::MouseButtons => "mouse-buttons",
            Node::DoubleClick => "double-click",
            Node::ObjectProps => "properties",
            Node::Keyboard => "keyboard",
            Node::Aliases => "aliases",
            Node::Lisp => "lisp",
        }
    }

    /// The page named `key` in the settings.
    pub fn from_key(key: &str) -> Option<Node> {
        Node::ALL.into_iter().find(|node| node.key() == key)
    }

    pub fn label(self) -> String {
        match self {
            Node::Toolbars => crate::tr!("cui", "node-toolbars"),
            Node::Menus => crate::tr!("cui", "node-menus"),
            Node::Qat => crate::tr!("cui", "node-qat"),
            Node::ShortcutMenus => crate::tr!("cui", "node-shortcut-menus"),
            Node::RibbonTabs => crate::tr!("cui", "node-ribbon-tabs"),
            Node::RibbonPanels => crate::tr!("cui", "node-ribbon-panels"),
            Node::Workspaces => crate::tr!("cui", "node-workspaces"),
            Node::MouseButtons => crate::tr!("cui", "node-mouse-buttons"),
            Node::DoubleClick => crate::tr!("cui", "node-double-click"),
            Node::ObjectProps => crate::tr!("cui", "tab-properties"),
            Node::Keyboard => crate::tr!("ribbon-customize", "shortcuts"),
            Node::Aliases => crate::tr!("ribbon-customize", "aliases"),
            Node::Lisp => crate::tr!("cui", "tab-lisp"),
        }
    }
}

impl Node {
    /// The page the node is shown on.
    pub fn tab(self) -> Tab {
        match self {
            Node::Menus => Tab::Menus,
            Node::ShortcutMenus => Tab::ShortcutMenus,
            Node::Toolbars => Tab::Toolbars,
            Node::Qat => Tab::Qat,
            Node::RibbonTabs | Node::RibbonPanels => Tab::Ribbon,
            Node::Workspaces => Tab::Workspaces,
            Node::MouseButtons | Node::DoubleClick => Tab::Mouse,
            Node::ObjectProps => Tab::Properties,
            Node::Keyboard => Tab::Keyboard,
            Node::Aliases => Tab::Aliases,
            Node::Lisp => Tab::Lisp,
        }
    }
}

/// The window's pages, in the column on its left. Quad is not customized
/// here yet, so it is left out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Workspaces,
    Ribbon,
    Toolbars,
    Qat,
    Menus,
    ShortcutMenus,
    Mouse,
    Keyboard,
    Aliases,
    Properties,
    Lisp,
}

impl Tab {
    pub const ALL: [Tab; 11] = [
        Tab::Workspaces,
        Tab::Ribbon,
        Tab::Toolbars,
        Tab::Qat,
        Tab::Menus,
        Tab::ShortcutMenus,
        Tab::Mouse,
        Tab::Keyboard,
        Tab::Aliases,
        Tab::Properties,
        Tab::Lisp,
    ];

    pub fn label(self) -> String {
        match self {
            Tab::Menus => crate::tr!("cui", "node-menus"),
            Tab::ShortcutMenus => crate::tr!("cui", "node-shortcut-menus"),
            Tab::Toolbars => crate::tr!("cui", "node-toolbars"),
            Tab::Qat => crate::tr!("cui", "node-qat"),
            Tab::Ribbon => crate::tr!("cui", "tab-ribbon"),
            Tab::Workspaces => crate::tr!("cui", "node-workspaces"),
            Tab::Mouse => crate::tr!("cui", "tab-mouse"),
            Tab::Properties => crate::tr!("cui", "tab-properties"),
            Tab::Keyboard => crate::tr!("ribbon-customize", "shortcuts"),
            Tab::Aliases => crate::tr!("ribbon-customize", "aliases"),
            Tab::Lisp => crate::tr!("cui", "tab-lisp"),
        }
    }

    /// The line under the page's title.
    pub fn hint(self) -> String {
        match self {
            Tab::Menus => crate::tr!("cui", "page-menus-hint"),
            Tab::ShortcutMenus => crate::tr!("cui", "page-shortcut-menus-hint"),
            Tab::Toolbars => crate::tr!("cui", "page-toolbars-hint"),
            Tab::Qat => crate::tr!("cui", "page-qat-hint"),
            Tab::Ribbon => crate::tr!("cui", "page-ribbon-hint"),
            Tab::Workspaces => crate::tr!("cui", "page-workspaces-hint"),
            Tab::Mouse => crate::tr!("cui", "page-mouse-hint"),
            Tab::Properties => crate::tr!("cui", "page-properties-hint"),
            Tab::Keyboard => crate::tr!("ribbon-customize", "keys-hint"),
            Tab::Aliases => crate::tr!("ribbon-customize", "aliases-hint"),
            Tab::Lisp => crate::tr!("cui", "page-lisp-hint"),
        }
    }

    /// The page's picture in the column on the left.
    pub fn icon(self) -> &'static [u8] {
        use crate::ui::window::cui_look::art;
        match self {
            Tab::Workspaces => art::LAYOUT,
            Tab::Ribbon => art::PANELS,
            Tab::Toolbars => art::TOOLBAR,
            Tab::Qat => art::ZAP,
            Tab::Menus => art::MENU,
            Tab::ShortcutMenus => art::POINTER,
            Tab::Mouse => art::MOUSE,
            Tab::Properties => art::SLIDERS,
            Tab::Keyboard => art::KEYBOARD,
            Tab::Aliases => art::ALIAS,
            Tab::Lisp => art::LISP,
        }
    }

    /// The tree's nodes on the page, the first one picked when it opens.
    pub fn nodes(self) -> &'static [Node] {
        match self {
            Tab::Menus => &[Node::Menus],
            Tab::ShortcutMenus => &[Node::ShortcutMenus],
            Tab::Toolbars => &[Node::Toolbars],
            Tab::Qat => &[Node::Qat],
            Tab::Ribbon => &[Node::RibbonTabs, Node::RibbonPanels],
            Tab::Workspaces => &[Node::Workspaces],
            Tab::Mouse => &[Node::MouseButtons, Node::DoubleClick],
            Tab::Properties => &[Node::ObjectProps],
            Tab::Keyboard => &[Node::Keyboard],
            Tab::Aliases => &[Node::Aliases],
            Tab::Lisp => &[Node::Lisp],
        }
    }

    /// Where the wiki tells about the page: one of its `Customize-` pages,
    /// at a heading when it has more subjects, or the page of a command.
    fn help(self) -> &'static str {
        match self {
            Tab::Workspaces => "Customize-Workspaces",
            Tab::Ribbon => "Customize-Ribbon",
            Tab::Toolbars => "Customize-Toolbars-and-Menus#toolbars",
            Tab::Qat => "Customize-Toolbars-and-Menus#quick-access-toolbar",
            Tab::Menus => "Customize-Toolbars-and-Menus#menus",
            Tab::ShortcutMenus => "Customize-Mouse-and-Shortcut-Menus#shortcut-menus",
            Tab::Mouse => "Customize-Mouse-and-Shortcut-Menus#mouse",
            Tab::Properties => "Customize-Properties",
            Tab::Lisp => "Customize-LISP",
            Tab::Keyboard => "SHORTCUTS",
            Tab::Aliases => "ALIASEDIT",
        }
    }
}

/// The tree row a right-click menu is open on.
#[derive(Clone, Debug, PartialEq)]
pub enum TreeTarget {
    /// The customization group at the tree's root.
    Group,
    /// A loaded partial file's group, by its name.
    Partial(String),
    Toolbar(String),
    ToolbarItem(String, usize),
    Menu(crate::ui::cui::edit::MenuPath),
    QatItem(usize),
    /// A ribbon tab of the user's.
    RibbonTab(String),
    /// The `usize`th panel on a tab.
    RibbonTabPanel(String, usize),
    /// A panel of the customization.
    RibbonPanel(String),
    /// A state some tabs show for (text being edited), by its rule's key.
    TabRule(String),
    /// The `usize`th tab shown for a state.
    TabRuleTab(String, usize),
    /// A part of a panel of the user's.
    PanelPart(String, crate::ui::cui::ribbon::Part),
    /// The Workspaces node.
    WsRoot,
    /// A node of the Ribbon or Mouse page, of the main group (`None`) or a
    /// partial file's.
    RibbonNode(Node, Option<String>),
    /// The General (`true`) or Objects row of the Shortcut Menus page, of
    /// the main group (`None`) or a partial file's.
    ShortcutKind(Option<String>, bool),
    /// A kind of object, or a group of them, of the Properties page.
    ObjectKind(String),
    /// Entry `n` of the switch list: a workspace or a separator.
    WsEntry(usize),
    /// A list of workspace `name`.
    WsNode(String, crate::ui::cui::edit_workspace::WsList),
    /// A side of the Palettes list of workspace `name`.
    WsSide(String, crate::ui::cui::edit_workspace::PaletteSide),
    /// Entry `n` of a list of workspace `name`.
    WsItem(String, crate::ui::cui::edit_workspace::WsList, usize),
    /// What a double-click on an object of that kind runs, with the group
    /// of the partial file it is from in front (see `mouse`).
    DoubleClick(String),
    /// What button `.1` of mouse button group `.0` runs, likewise.
    MouseButton(String, usize),
    /// A file of the Command List: the main file (`None`) or a loaded
    /// partial file, by its group.
    FileGroup(Option<String>),
    /// A toolbox of the Command List, by its resolved name.
    Toolbox(String),
    /// A tool of the Command List, by its command id.
    Tool(String),
    /// A plugin's tool there.
    PluginTool(Box<ToolDraft>),
    /// Row `n` of the Keyboard shortcuts page's working rows.
    Key(usize),
    /// The row of that page with this key.
    KeyNamed(String),
    /// That page's group of built-in keys.
    BuiltInKeys,
    /// A LISP file of the LISP page, and a command it defines.
    LispFile(crate::ui::cui::lisp::Source),
    LispCommand(crate::ui::cui::lisp::Source, String),
    /// One of a list to pick from in the right column, or a control of the
    /// Command List (see `pick`).
    Listed(pick::Of, String),
}

/// A tool as the "Add tool" dialog and a drag from the Command List
/// carry it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolDraft {
    pub title: String,
    pub help: String,
    pub command: String,
    /// The small picture, as typed; and the large one, empty when it is
    /// the small one.
    pub small: String,
    pub large: String,
}

impl ToolDraft {
    /// Its title as shown, translated.
    pub fn shown_title(&self) -> String {
        let title = crate::ui::cui::title_or_name(&self.title, "", &self.command);
        crate::ui::toolbars::button::title(&title)
    }

    pub fn of(tool: &crate::ui::cui::Tool) -> ToolDraft {
        ToolDraft::with_pictures(
            tool.title.clone(),
            tool.help.clone(),
            tool.command.clone(),
            tool.small.as_ref(),
            tool.large.as_ref(),
        )
    }

    /// A draft with `small` and `large` pictures (the large one kept only
    /// when it differs).
    pub fn with_pictures(
        title: String,
        help: String,
        command: String,
        small: Option<&crate::ui::cui::Image>,
        large: Option<&crate::ui::cui::Image>,
    ) -> ToolDraft {
        let attr = |image: Option<&crate::ui::cui::Image>| {
            image
                .map(crate::ui::cui::Image::to_attr)
                .unwrap_or_default()
        };
        let (small, large) = (attr(small), attr(large));
        let large = if large == small { String::new() } else { large };
        ToolDraft {
            title,
            help,
            command,
            small,
            large,
        }
    }

    /// The tool it makes, without an id.
    pub fn tool(&self) -> crate::ui::cui::Tool {
        use crate::ui::cui::{Image, Tool};
        Tool {
            title: self.title.clone(),
            help: self.help.clone(),
            command: self.command.trim().to_string(),
            small: Image::from_attr(&self.small),
            large: Image::from_attr(self.large_or_small()),
            ..Tool::default()
        }
    }

    /// The large picture as typed: the small one unless it has its own.
    pub fn large_or_small(&self) -> &str {
        if self.large.trim().is_empty() {
            &self.small
        } else {
            &self.large
        }
    }

    /// Whether it has two different pictures.
    pub fn two_pictures(&self) -> bool {
        self.large_or_small().trim() != self.small.trim()
    }
}

/// What is being dragged in the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Drag {
    /// An available tool, into the tree.
    Tool(ToolDraft),
    /// A row of the tree, to another place in it.
    Row(TreeTarget),
    /// A control of the Command List, onto a toolbar, the Quick Access
    /// Toolbar or a ribbon panel.
    Control(crate::ui::cui::ControlKind),
    /// A row of the right column's list (a panel, a toolbar), by its id.
    Item(pick::Of, String),
}

/// What a title dialog names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TitleFor {
    /// A new toolbar, in the user's file (`None`) or the partial file of
    /// that group.
    Toolbar(Option<String>),
    /// A new menu, likewise.
    Menu(Option<String>),
    Submenu,
    /// A new workspace, at that place in the switch list (the end when
    /// `None`).
    Workspace(Option<usize>),
    /// A new menu, toolbar or ribbon tab, put in list `which` of
    /// `workspace` at that place (the end when `None`).
    InWorkspace {
        workspace: String,
        which: crate::ui::cui::edit_workspace::WsList,
        at: Option<usize>,
    },
    /// A new toolbox of the Command List, in the main file (`None`)
    /// or the partial file of that group.
    Toolbox(Option<String>),
    /// The copy of workspace `from` in the partial file of `group`, with
    /// the titles of what goes along.
    WorkspaceCopy {
        from: String,
        group: String,
        along: Vec<String>,
    },
}

/// "Manage your customizations…": the changes unchecked (put back on OK),
/// the one whose properties show, and whether changes of only a toolbar's
/// place are listed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Manage {
    pub unchecked: BTreeSet<crate::ui::cui::changes::Part>,
    pub picked: Option<crate::ui::cui::changes::Part>,
    pub positional: bool,
    /// The headings and elements of the list folded shut.
    pub closed: BTreeSet<String>,
}

/// A small dialog over the window.
#[derive(Clone, Debug, PartialEq)]
pub enum Dialog {
    /// "Add toolbar", "Add menu", "Add submenu": a title.
    Title(TitleFor, String),
    /// "Add tool": an available tool (`create` off), shown
    /// greyed in the fields with the `toolbox` it comes from, or a new one
    /// typed into them.
    Tool {
        create: bool,
        picked: Option<ToolDraft>,
        toolbox: String,
        draft: ToolDraft,
        /// It takes the place of the picked row's ("Replace command").
        replace: bool,
    },
    /// The same window for a row of the Mouse page: what a double-click or
    /// a mouse button runs.
    Mouse {
        place: mouse::Place,
        create: bool,
        picked: Option<ToolDraft>,
        draft: ToolDraft,
    },
    /// "Manage your customizations…": the partial files, and the user's
    /// own changes.
    Manage,
    /// The window closed (Cancel, ✕ or Esc) with edits not applied: apply
    /// them, drop them, or go back to the window.
    ConfirmClose,
    /// "Add tool": a tool for toolbox `into` (resolved name), at place
    /// `at` there (the end when `None`): a copy of an available tool
    /// (`create` off, the `picked` one) or a new one typed into `draft`,
    /// in the same window as [`Dialog::Tool`].
    NewTool {
        into: String,
        at: Option<usize>,
        create: bool,
        picked: Option<ToolDraft>,
        draft: ToolDraft,
    },
    /// A message with OK: its heading and text (an edit that was refused).
    Notice(String, String),
    /// Delete the empty toolbox (resolved name)?
    ConfirmToolbox(String),
    /// Delete the unused tool (command id)?
    ConfirmTool(String),
    /// Delete toolbar `.0`, which flyout buttons in the toolbars `.1` open?
    ConfirmToolbar(String, Vec<String>),
    /// "New shortcut menu…" or "Edit menu aliases": a right-click
    /// menu's aliases.
    ContextMenu(Box<context_menu::CtxDraft>),
    /// "Tool Image": a command's picture.
    Picture(Box<picture::PicDraft>),
    /// "Add panel…", "Add toolbar…" and the like: a list to pick one from,
    /// and the id of the one picked.
    Pick(pick::PickInto, Option<String>),
    /// Delete switch-list entry `n` (a workspace)?
    ConfirmWorkspace(usize),
    /// "Import customizations": what another file holds, to pick from.
    Import(Box<import_view::ImportState>),
    /// Save partial file: the file of group `.0` at `.1` changed since OCS
    /// read or wrote it. Overwrite it, save elsewhere, or not at all?
    PartialChanged(String, String, Then),
    /// The partial file of group `.0` has changes that are not in its file,
    /// and `.1` would lose them: save them first, or not?
    UnsavedPartial(String, Then),
    /// Load the LISP files of [`lisp::View::asking`]?
    LispConsent,
    /// Save partial file as…: the file of group `.0` goes to `.1`. Copy its
    /// LISP files `.3` there too?
    CopyLisp(String, String, Then, Vec<crate::ui::cui::lisp::Source>),
}

impl Dialog {
    /// The heading of the wiki that tells about it, if one does.
    fn help(&self) -> Option<&'static str> {
        Some(match self {
            Dialog::Tool { .. } | Dialog::NewTool { .. } => "Customize-Commands#add-a-tool",
            // The page tells about it.
            Dialog::Mouse {
                place: mouse::Place::Key(_),
                ..
            } => return None,
            Dialog::Mouse { .. } => "Customize-Mouse-and-Shortcut-Menus#mouse",
            Dialog::Manage => "Customize-Files#manage-changes",
            Dialog::Import(_) => "Customize-Files#customization-files",
            Dialog::ContextMenu(_) => "Customize-Mouse-and-Shortcut-Menus#shortcut-menus",
            Dialog::LispConsent | Dialog::CopyLisp(..) => "Customize-LISP",
            _ => return None,
        })
    }
}

/// The wiki's page and heading of what is open in the window: its dialog,
/// else its page.
pub fn help_of(state: &State) -> &'static str {
    let dialog = state.dialog.as_ref().and_then(Dialog::help);
    dialog.unwrap_or_else(|| state.node.tab().help())
}

/// A partial file as it was read: from where, what it holds, and the print
/// of its bytes.
#[derive(Clone, Debug, PartialEq)]
pub struct LoadedFile {
    pub path: String,
    pub file: crate::ui::cui::CuiFile,
    pub print: String,
}

/// What follows once a partial file is saved, or its changes given up.
#[derive(Clone, Debug, PartialEq)]
pub enum Then {
    /// Nothing.
    Stay,
    /// It is unloaded, and then the partial files of these groups.
    Unload(Vec<String>),
    /// This file takes its place.
    Load(Box<LoadedFile>),
}

/// A field of the "Add tool" dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolField {
    Title,
    Help,
    Command,
    /// The small and large picture at once.
    Image,
    SmallImage,
    LargeImage,
}

/// The working copy the window edits: the customization, and the toolbar
/// layouts and button sizes per workspace (an edit can change them too: a
/// renamed toolbar, a workspace showing or sizing its toolbars).
#[derive(Clone, Debug, Default)]
pub struct Draft {
    pub cui: crate::ui::cui::merge::Cui,
    pub layouts: std::collections::BTreeMap<String, crate::ui::toolbars::ToolbarLayout>,
    pub sizes: std::collections::BTreeMap<String, u8>,
}

/// The window's own state.
#[derive(Clone, Debug, Default)]
pub struct State {
    pub node: Node,
    /// Imported keys of the settings and command aliases, for Apply to put
    /// in effect: one with an empty command is taken out.
    pub import_keys: std::collections::BTreeMap<String, String>,
    pub import_aliases: std::collections::BTreeMap<String, String>,
    /// "Manage your customizations…": what is unchecked and picked there.
    pub manage: Manage,
    /// The window's working copy. Its edits show in the window only; Apply
    /// and OK put them in effect; closed without, they are dropped. Taken out while an
    /// edit runs on it (see `drafting`).
    pub draft: Option<Draft>,
    /// An edit is running on the working copy, swapped in for the
    /// customization in effect: nothing is shown or written meanwhile.
    pub drafting: bool,
    /// The right-click menu: its row, and where (inside the window).
    pub tree_menu: Option<TreeTarget>,
    /// Its list of partial files is open (see [`Msg::PartialMenu`]).
    pub partial_menu: bool,
    /// The menu of [`Msg::AddMenu`] is open.
    pub add_menu: bool,
    pub menu_at: Option<iced::Point>,
    /// It opened from the row's ⋯ button: `menu_at` is its top right corner.
    pub menu_below: bool,
    /// The Customization files button's top left corner in the window, as
    /// its last press showed it: the files menu opens above it.
    pub files_at: Option<iced::Point>,
    /// The window's size, for keeping the menu inside it.
    pub area: iced::Size,
    /// The open dialog.
    pub dialog: Option<Dialog>,
    /// How far the dialog was moved from the middle by its head, and while
    /// it is moved, where the pointer last was (none before it moves).
    pub dialog_at: iced::Vector,
    pub dialog_grab: Option<Option<iced::Point>>,
    /// Toolboxes folded open in the Command List.
    pub open_toolboxes: BTreeSet<String>,
    /// The command picked in the Command List; its properties show until
    /// a row of the tree is picked.
    pub command_pick: Option<String>,
    /// The command of the row picked in the tree, lit in the
    /// Command List while nothing there is picked.
    pub command_shown: Option<String>,
    /// The file or toolbox picked in the Command List; its properties
    /// show until another row is picked.
    pub tools_pick: Option<TreeTarget>,
    /// The picked toolbox's name as typed, before Enter.
    pub toolbox_draft: Option<String>,
    /// Where the Command List is scrolled to and how high its visible part
    /// is: only the rows there are built.
    pub list_view: (f32, f32),
    /// The same of the page's tree; no height before it is known, and then
    /// every row is built.
    pub tree_view: (f32, f32),
    /// Said once, at the top of the window: the tools of a file read that
    /// got a command of their own.
    pub note: Option<String>,
    /// The picked toolbar (alias).
    pub toolbar: Option<String>,
    /// The picked item of that toolbar.
    pub item: Option<usize>,
    /// Toolbars folded open in the tree.
    pub open: BTreeSet<String>,
    /// The alias as typed, applied on Enter.
    pub alias_draft: Option<String>,
    /// The command a new tool runs, as typed.
    pub command_draft: String,
    /// The title of a new toolbar, as typed.
    pub toolbar_draft: String,
    /// What the last edit could not do.
    pub error: Option<String>,
    /// The open list (position, control kind, flyout target, File menu).
    pub list: Option<&'static str>,
    /// What is searched for above each page's tree, as typed; the keys and
    /// the aliases keep theirs with their rows.
    pub tree_search: Vec<(Tab, String)>,
    /// The command search.
    pub search: String,
    /// The row picked in the right column's list where it is not the
    /// Command List, by its id, and that list's search.
    pub item_pick: Option<String>,
    pub item_search: String,
    /// The search in a dialog's list of tools (Add tool), apart from the
    /// window's.
    pub dialog_search: String,
    /// How far the list of [`Dialog::Pick`] is scrolled.
    pub dialog_scroll: f32,
    /// What is being dragged: an available tool, or a tree row.
    pub drag: Option<Drag>,
    /// Where the pointer first moved in the drag, and where it is now
    /// (inside the window): a dragged tool's preview follows it.
    pub drag_at: Option<(iced::Point, iced::Point)>,
    /// The picked menu entry (Menus).
    pub menu: Option<crate::ui::cui::edit::MenuPath>,
    /// Menus and submenus folded open, by their alias.
    pub open_menus: BTreeSet<String>,
    /// The picked QAT item.
    pub qat_item: Option<usize>,
    /// The picked row on the Workspaces page.
    pub ws_pick: Option<TreeTarget>,
    /// The picked row on the Mouse page.
    pub mouse_pick: Option<TreeTarget>,
    /// The picked row on the LISP page.
    pub lisp_pick: Option<TreeTarget>,
    /// Workspaces and their lists folded open (see `workspaces::fold_key`).
    pub open_ws: BTreeSet<String>,
    /// A Workspaces property as typed, before Enter.
    pub ws_draft: Option<(workspaces::WsField, String)>,
    /// The description or help text the properties show, in the editor
    /// that is as high as it (see `props::long_field`).
    pub long_text: iced::widget::text_editor::Content,
    /// A row's own press is on its way: it is in view.
    pub row_pressed: bool,
    /// Where the next On Switch tool goes: workspace, place (the end when
    /// `None`).
    pub ws_tool_at: Option<(String, Option<usize>)>,
    /// The title a new menu or submenu gets, as typed.
    pub menu_draft: String,
    /// The picked row on the Ribbon tab.
    pub ribbon_pick: Option<TreeTarget>,
    /// Ribbon tabs and panels folded open (see `ribbon::panel_key`).
    pub open_ribbon: BTreeSet<String>,
    /// The panel opened from a tab: the preview goes back to the tab while
    /// that panel is picked.
    pub ribbon_back: Option<ribbon::Back>,
    /// What Copy put aside on the Ribbon tab.
    pub ribbon_clip: Option<ribbon::RibbonClip>,
    /// A Ribbon tab property as typed, before Enter.
    pub ribbon_draft: Option<(ribbon::Field, String)>,
    /// What the tool dialog opened from the Ribbon tab adds the tool as.
    pub ribbon_add: Option<ribbon::AddKind>,
    /// The Keyboard Shortcuts rows were taken from the keys in use; they
    /// are kept as they were left until the window closes.
    pub keys_loaded: bool,
    /// What the customization files say about keys, looked up once per
    /// change.
    pub key_commands: std::cell::RefCell<std::rc::Rc<super::shortcuts::KeyCommands>>,
    /// The Command Aliases rows were taken from the aliases in use.
    pub aliases_loaded: bool,
    /// The tree's groups (the main file and each partial file) and the
    /// Ribbon's Tabs and Panels folded shut (see `tree::fold_key`).
    pub folded: BTreeSet<String>,
    /// The list Up and Down step through: the one last clicked in, until
    /// something else is clicked or typed.
    pub list_keys: Option<KeyList>,
    /// The rows of the tree and of the Command List as last shown, for
    /// Up and Down (see `kit::Guides::keyed`).
    pub key_rows: std::cell::RefCell<[kit::Guides; 2]>,
    /// The Properties page: the picked kind of object.
    pub object_props: object_props::PropsPage,
    /// The Mouse page's lists, worked out once per change.
    pub mouse_lists: std::cell::RefCell<mouse::Lists>,
    /// The lists to pick from, worked out once per change.
    pub item_lists: std::cell::RefCell<pick::Lists>,
}

/// The lists of the window that Up and Down step through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyList {
    /// The tree of customizations on the left.
    Tree,
    /// The Command List.
    Commands,
}

impl State {
    /// Whether what was pressed is being dragged: the pointer moved far
    /// enough. Until then letting go is a click, and drops nothing.
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
            && self
                .drag_at
                .is_some_and(|(from, at)| from.distance(at) >= DRAG_SLOP)
    }

    /// The rows of `list` as last shown.
    pub fn key_rows(&self, list: KeyList) -> kit::Guides {
        let slot = match list {
            KeyList::Tree => 0,
            KeyList::Commands => 1,
        };
        self.key_rows.borrow()[slot].clone()
    }
}

/// A press in `list`: it sends `press` and gives `list` the arrow keys.
pub fn keyed(list: KeyList, press: Message) -> Message {
    msg(Msg::Keyed(list, Box::new(press)))
}

/// What happens in the window.
#[derive(Clone, Debug)]
pub enum Msg {
    /// A press on a row of `list`, which then takes Up and Down.
    Keyed(KeyList, Box<Message>),
    /// Typing in the description or help text; changed, it goes on as the
    /// second makes of it.
    LongText(iced::widget::text_editor::Action, fn(String) -> Msg),
    Node(Node),
    Tab(Tab),
    /// Fold a group of the tree, or the Ribbon's Tabs or Panels, open or
    /// shut (see `tree::fold_key`).
    FoldTree(String),
    /// Open the page of a toolbar, menu or ribbon tab with it picked (a
    /// double-click on it in a workspace).
    Reveal(TreeTarget),
    /// Open the panel at that place on a ribbon tab under Panels; the
    /// preview then has the way back to the tab.
    OpenTabPanel(String, usize),
    /// Back to the tab it was opened from.
    BackToTab,
    /// A right-click on a tree row: it is picked and its menu opens.
    TreeMenu(TreeTarget),
    /// A press on a tree row's ⋯ button: as a right-click on the row, the
    /// menu under the button, whose bottom right corner is this far from
    /// the pointer.
    MoreMenu(TreeTarget, iced::Vector),
    /// The + above the tree: the menu of what can be added to the picked row; on
    /// the Properties page, its Copy.
    AddMenu,
    /// Where the last press was, and the window's size.
    PressAt(iced::Point, iced::Size),
    /// A press on the Customization files button, this far into it (after
    /// the window's [`Msg::PressAt`] for the same press).
    FilesAt(iced::Point),
    MenuClose,
    /// Open a dialog, or close the one open.
    Dialog(Option<Dialog>),
    DialogTitle(String),
    DialogCreate(bool),
    /// An available tool picked in the "Add tool" dialog, and its toolbox.
    DialogPick(ToolDraft, String),
    /// A row picked in the list of [`Dialog::Pick`], by its id.
    DialogPicked(String),
    /// That list was scrolled this far.
    DialogScroll(f32),
    /// A press on the dialog's head, the pointer moving and let go: the
    /// dialog moves with it.
    DialogGrab,
    DialogMove(iced::Point),
    DialogDrop,
    DialogField(ToolField, String),
    DialogOk,
    /// File ▸ Create new partial customization file…
    NewPartial,
    /// Manage: keep a change (`true`) or put it back on OK.
    ManageCheck(crate::ui::cui::changes::Part, bool),
    /// Manage: show a change's properties.
    ManagePick(crate::ui::cui::changes::Part),
    /// Manage: list changes of only where a toolbar starts out too.
    ManagePositional(bool),
    /// Manage: fold a heading or an element open or shut.
    ManageFold(String),
    /// Manage: Retain customizations (`true`, all checked) or Revert to
    /// defaults (all unchecked).
    ManageAll(bool),
    /// Manage: OK, every unchecked change is put back.
    ManageOk,
    /// Unload a partial file (Manage).
    UnloadPartial(String),
    /// Save partial file: to the file it came from.
    SavePartial(String),
    /// Save partial file as…
    SavePartialAs(String),
    /// Put a partial file back as the file it came from holds it, and that
    /// file read again: its group, its path, and what is in it or why it
    /// cannot be read.
    RevertPartial(String),
    PartialReread(String, String, Result<Box<LoadedFile>, String>),
    /// Save partial file as… picked where the file of group `.0` goes.
    SavePartialTo(String, String, Then),
    /// The list of partial files an element can go to, beside its menu.
    PartialMenu,
    /// Move or copy an element into the partial file of that group.
    ToPartial(What, String),
    /// The same into a new partial file: it asks where, and then
    /// [`Msg::ToMadePartial`] loads the file and puts the element in it.
    ToNewPartial(What),
    ToMadePartial(What, Box<LoadedFile>),
    /// A new partial file could not be written: its group, its path and why.
    PartialUnwritten(String, String, String),
    /// The answer to [`Dialog::PartialChanged`] (`Some(true)` overwrites,
    /// `Some(false)` saves elsewhere) or [`Dialog::UnsavedPartial`]
    /// (`Some(true)` saves, `Some(false)` does not); `None` goes back.
    PartialAnswer(Option<bool>),
    /// The "…" by the main file: show it in its folder.
    ShowFile,
    FoldToolbox(String),
    /// An available tool was pressed: it may be dragged into the tree.
    DragTool(ToolDraft),
    /// An available control was pressed: it may be dragged into the tree.
    DragControl(crate::ui::cui::ControlKind),
    /// An available tool was double-clicked: it goes after the picked row.
    AddTool(ToolDraft),
    /// A row of the right column's list was pressed: it is picked, and may
    /// be dragged into the tree.
    PickItem(pick::Of, String),
    /// It was double-clicked: it goes into the picked row's list.
    AddItem(pick::Of, String),
    /// The search of that list, as typed.
    ItemSearch(String),
    /// OK: apply the changes and close; Apply: apply them and stay.
    Ok,
    Apply,
    /// Cancel, and the window's ✕ or Esc: close it, asking first when
    /// there are edits not applied.
    Cancel,
    Close,
    /// The answer to "Apply the changes?": apply them and close (`Some(true)`),
    /// drop them and close (`Some(false)`), or go back to the window (`None`).
    CloseAnswer(Option<bool>),
    SelectToolbar(String),
    SelectItem(String, usize),
    Fold(String),
    AppendToolbar,
    AppendTool,
    /// A flyout that opens the toolbar of that alias.
    AppendFlyout(String),
    AppendControl(ControlKind),
    AppendSeparator,
    Delete,
    /// A copy of the picked toolbar or menu.
    Duplicate,
    /// A copy of a command of the Command List, by its id.
    DuplicateTool(String),
    /// A copy of a row of the right column's list, by its id.
    DuplicateListed(pick::Of, String),
    /// Move the picked item up (`true`) or down.
    Move(bool),
    /// Drop the user's changes to the picked toolbar.
    Revert,
    // Toolbar properties.
    Title(String),
    AliasDraft(String),
    AliasCommit,
    Position(ToolbarPos),
    Display(bool),
    Rows(String),
    X(String),
    Y(String),
    // A command's properties (its name, macro, help and pictures: the
    // messages below) and a place's own.
    /// A menu item's own label.
    Label(String),
    /// Pick a command of the Command List (none: the tree's pick again).
    PickCommand(Option<String>),
    /// Pick a file or toolbox of the Command List.
    PickTools(TreeTarget),
    /// Rename the toolbox (resolved name) to the name typed.
    RenameToolbox(String, String),
    /// The picked toolbox's name as typed.
    ToolboxDraft(String),
    /// The Command List scrolled: its offset and visible height.
    ListScroll(f32, f32),
    /// The page's tree scrolled, to this offset.
    TreeScroll(f32),
    /// Typing in the search above the page's tree.
    TreeSearch(String),
    /// The visible height of the page's tree.
    TreeHeight(f32),
    /// Put the shipped command back.
    RevertCommand(String),
    /// Ask for a new toolbox's name, for the main file (`None`) or the
    /// partial file of that group.
    AppendToolbox(Option<String>),
    /// Ask for a new tool for the toolbox (resolved name), at that place
    /// (the end when `None`).
    NewToolIn(String, Option<usize>),
    /// Delete the toolbox: asks when it is empty, else says why not.
    DeleteToolbox(String),
    /// Delete the tool (command id): asks when nothing uses it, else says
    /// why not.
    DeleteTool(String),
    /// The answer to a delete question: yes or no.
    DeleteAnswer(bool),
    /// An edit of "New shortcut menu…" / "Edit menu aliases".
    Ctx(context_menu::CtxEdit),
    /// An edit of "Tool Image".
    Pic(picture::PicEdit),
    /// "…" by Add tool's Image: Tool Image for the new tool's picture.
    ToolImage,
    // Tool, flyout and control properties.
    ToolTitle(String),
    Help(String),
    Command(String),
    /// A command's small and large picture at once.
    Image(String),
    SmallImage(String),
    LargeImage(String),
    /// Pick row `n` of the Keyboard Shortcuts.
    SelectKey(usize),
    /// Pick a key of a plugin there: the plugin's id, and the key.
    SelectPluginKey(String, String),
    /// A change to those rows, or to what they show.
    Key(super::shortcuts::ShortcutMsg),
    /// The picture file picked for command `id` (its bytes), or why it
    /// could not be read; `None` when none was picked.
    PicturePicked(String, bool, Option<Result<Vec<u8>, String>>),
    FlyoutTarget(String),
    OwnIcon(bool),
    Control(ControlKind),
    /// The picked toolbar control's width, as typed.
    ControlWidth(String),
    /// Open one of the lists, or close the one open.
    List(Option<&'static str>),
    /// File ▸ Load partial customization file…
    LoadPartial,
    /// File ▸ Export…: the user's own customizations to a file.
    Export,
    /// File ▸ Import…: customizations from another file.
    PickImport,
    /// A change in the import dialog.
    Import(import_view::ImportEdit),
    /// An edit on the Ribbon tab.
    Ribbon(ribbon::RibbonEdit),
    /// The command search, as typed.
    Search(String),
    /// A dialog's tool search, as typed.
    DialogSearch(String),
    /// Let go over a tree row: a dragged tool goes there (after an item, at
    /// the end of a toolbar or into a submenu), a dragged row takes its
    /// place.
    DropOn(TreeTarget),
    /// Let go anywhere else.
    DragEnd,
    /// The pointer moved while something is dragged.
    DragMove(iced::Point),
    // Menus.
    SelectMenu(crate::ui::cui::edit::MenuPath),
    FoldMenu(String),
    AppendMenu,
    AppendSubmenu,
    AppendMenuSeparator,
    MenuTitle(String),
    // Quick Access Toolbar.
    SelectQat(usize),
    /// An edit on the Workspaces page.
    Ws(workspaces::WsEdit),
    /// An edit on the Mouse page.
    Mouse(mouse::MouseEdit),
    /// An edit on the Properties page.
    ObjectProps(object_props::PropsEdit),
    /// An edit on the LISP page.
    Lisp(lisp::LispEdit),
    /// ? : the wiki at the page or dialog shown.
    ShowHelp,
}

fn msg(m: Msg) -> Message {
    Message::Cui(crate::ui::cui::Msg::Editor(Box::new(m)))
}

/// The window's size before it is resized: the three columns need the
/// width.
pub const WIDTH: f32 = 1280.0;
pub const HEIGHT: f32 = 780.0;
/// The smallest its own window gets: every page still shows its fields and
/// buttons whole.
pub const LEAST_WIDTH: f32 = 880.0;
pub const LEAST_HEIGHT: f32 = 600.0;
/// How far the pointer moves before a dragged tool's preview shows, and
/// how far from the pointer it is drawn.
const DRAG_SLOP: f32 = 6.0;
const PREVIEW_OFFSET: f32 = 12.0;

impl Ctx<'_> {
    /// How much shallower the page's rows sit: a page of one kind of
    /// element shows no row for that kind, its elements right under the
    /// group.
    pub fn indent(&self, depth: u16) -> u16 {
        let single = self.state.node.tab().nodes().len() == 1;
        depth.saturating_sub(u16::from(single))
    }
}

/// Says what a command does.
pub type Describe<'a> = Box<dyn Fn(&str) -> String + 'a>;

/// The keys of a command, by its id.
pub type KeysOf<'a> = Box<dyn Fn(&str) -> Vec<String> + 'a>;

/// What the window reads.
pub struct Ctx<'a> {
    pub state: &'a State,
    /// The customization in effect.
    pub cui: &'a CuiFile,
    /// Its toolboxes, each with the places of its tools in `cui.commands`.
    pub boxes: &'a [(String, Vec<usize>)],
    /// The shipped file, to tell shipped toolbars from the user's.
    pub main: &'a CuiFile,
    /// The user's file: what was changed.
    pub user: &'a CuiFile,
    /// The files the Command List comes from (see `tools::sources`).
    pub toolboxes: Vec<&'a CuiFile>,
    /// The loaded partial files' groups.
    pub partials: Vec<String>,
    /// The files as loaded, for where a partial file came from and whether
    /// it has changes that are not in that file.
    pub loaded: &'a crate::ui::cui::merge::Cui,
    /// Where the user's file is kept.
    pub main_file: String,
    /// The user's changes, while "Manage your customizations…" is open.
    pub changes: Vec<crate::ui::cui::changes::Change>,
    /// MBUTTONPAN: the middle button pans, and runs no command.
    pub mbutton_pan: bool,
    /// The workspace in use.
    pub current_workspace: String,
    /// The working copy differs from what is in effect: Apply is lit.
    pub changed: bool,
    /// Whether the window is the active one (its footer is lit as its head).
    pub active: bool,
    /// The ribbon, which draws the panel preview and lists the panels that
    /// come with OCS.
    pub ribbon: Option<&'a crate::ui::ribbon::Ribbon>,
    /// What the toolbar preview is drawn with, as the toolbars on screen.
    pub toolbar_look: Option<ToolbarLook<'a>>,
    /// The commands of the shipped and partial files: a command among them
    /// is reverted, not deleted.
    pub base: &'a [crate::ui::cui::command::CommandDef],
    /// The shipped and partial files merged, without the user's: what a
    /// toolbar or menu reverts to.
    pub below_user: &'a CuiFile,
    /// The customization in effect, without the window's edits: a value
    /// that differs from it is shown bold.
    pub applied: &'a CuiFile,
    /// What is known of the LISP files, the commands loaded in a drawing,
    /// and whether the plugin that runs them is there.
    pub lisp: &'a lisp::View,
    pub lisp_commands: &'a [String],
    pub lisp_plugin: bool,
    /// The Keyboard Shortcuts rows, on that tab.
    pub keys: Option<super::shortcuts::KeysView<'a>>,
    /// The Command Aliases rows, on that tab.
    pub aliases: Option<super::alias_editor::AliasView<'a>>,
    /// The keys of a command, by its id, as the keys page has them now.
    pub keys_of: Option<KeysOf<'a>>,
    /// The lines of the tree being built: [`Ctx::new_tree`] starts a tree's
    /// own.
    pub guides: std::cell::RefCell<kit::Guides>,
}

impl Ctx<'_> {
    /// Start the lines of a new tree; its rows come from [`Ctx::row`].
    pub fn new_tree(&self) {
        self.guides.replace(kit::Guides::default());
    }

    /// Start the lines of `list`, a tree Up and Down step through.
    pub fn new_keyed_tree(&self, list: KeyList) {
        let guides = kit::Guides::keyed(move |press| keyed(list, press));
        let slot = if list == KeyList::Commands { 1 } else { 0 };
        self.state.key_rows.borrow_mut()[slot] = guides.clone();
        self.guides.replace(guides);
    }

    /// The name of partial file `group` in the lists: marked while it has
    /// changes that are not in the file it came from.
    pub fn partial_name(&self, group: &str) -> String {
        if self.loaded.unsaved(group) {
            format!("{group}  ({})", crate::tr!("cui", "not-in-file"))
        } else {
            group.to_string()
        }
    }

    /// A row of the tree being built, with its lines.
    pub fn row<'r>(&self, label: impl Into<String>) -> kit::TreeRow<'r> {
        kit::tree_row(label).guides(&self.guides.borrow())
    }

    /// The right-click menu of row `target`, opened by its ⋯ button too;
    /// a row with nothing to offer has no button, a right-click picks it.
    pub fn row_menu<'r>(&self, target: TreeTarget) -> kit::RowMenu<'r> {
        let more = tree_menu::has_items(self, &target).then(|| {
            let row = target.clone();
            kit::RowMore {
                tip: |label| crate::tr!("cui", "more-for", name = label.to_string()),
                open: self.state.tree_menu.as_ref() == Some(&target),
                on_press: Box::new(move |to| msg(Msg::MoreMenu(row.clone(), to))),
            }
        });
        kit::RowMenu {
            on_right_press: msg(Msg::TreeMenu(target)),
            more,
        }
    }
}

/// The toolbars' button size, flyout faces and controls, for the toolbar
/// preview.
pub struct ToolbarLook<'a> {
    pub size: crate::ui::cui::ButtonSize,
    /// The tool on each flyout's face, by flyout id.
    pub flyout_last: &'a std::collections::BTreeMap<String, String>,
    /// Draws a toolbar's controls.
    pub controls: Box<crate::ui::toolbars::controls::ControlView<'a>>,
}

/// The widget id of the preview's sideways scroll.
pub const PREVIEW_ID: &str = "cui-preview";

/// The open dialog (Add tool, a title, Manage): over Customize's window of
/// its own, or where Customize is a frame in the main window (Android, the
/// web) over the whole main window, so it can be moved past the frame.
pub fn dialog_view<'a>(ctx: Ctx<'a>) -> Option<Element<'a, Message>> {
    let dialog = ctx.state.dialog.as_ref()?;
    Some(dialog::view(&ctx, dialog))
}

/// What is dragged, a tool, a control or a row of the tree: its picture
/// and title, floating by the pointer once it has moved.
fn drag_preview<'a>(ctx: &Ctx<'_>) -> Option<Element<'a, Message>> {
    let state = ctx.state;
    let (Some(drag), Some((_, at))) = (&state.drag, state.drag_at) else {
        return None;
    };
    if !state.dragging() {
        return None;
    }
    let (picture, title) = match drag {
        Drag::Tool(tool) => (
            Some(crate::ui::icons::tool(
                tools::draft_picture(tool),
                km::ROW_ICON,
            )),
            tool.shown_title(),
        ),
        Drag::Control(kind) => (Some(tree::control_icon()), tree::control_name(*kind)),
        Drag::Row(target) => tree::dragged(ctx, target)?,
        Drag::Item(of, id) => pick::dragged(ctx, *of, id)?,
    };
    let chip = container(
        row![]
            .push(picture)
            .push(text(title).size(ui_text::UI))
            .spacing(km::FORM_BUTTON_GAP)
            .align_y(iced::Center),
    )
    .padding([km::line() * 2.0, km::CELL_PAD_X])
    .style(preview_style);
    Some(
        container(chip)
            .padding(iced::Padding {
                top: at.y + PREVIEW_OFFSET,
                left: at.x + PREVIEW_OFFSET,
                ..iced::Padding::ZERO
            })
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
    )
}

/// The dragged tool's chip: raised, framed.
fn preview_style(theme: &iced::Theme) -> container::Style {
    use crate::ui::style::chrome;
    container::Style {
        background: Some(iced::Background::Color(chrome::surface_raised(theme))),
        text_color: Some(chrome::text(theme)),
        border: iced::Border {
            color: chrome::border(theme),
            width: km::line(),
            radius: km::FORM_BUTTON_RADIUS.into(),
        },
        shadow: iced::Shadow {
            color: iced::Color::BLACK.scale_alpha(km::FORM_SHADOW_ALPHA),
            offset: iced::Vector::new(0.0, km::FORM_SHADOW_Y),
            blur_radius: km::FORM_SHADOW_BLUR,
        },
        ..Default::default()
    }
}

use crate::ui::style::panel_look::well_style;
