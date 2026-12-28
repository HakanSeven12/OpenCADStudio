//! Customize User Interface (CUI): the user's own ribbon panels, shown on
//! the My Tools tab, and the way to the keyboard shortcuts. Panels are made,
//! named, ordered and deleted on the left; the selected panel's commands are
//! added (by name or alias), ordered and removed on the right. The same two
//! sides edit the user's own commands ([`super::user_command_editor`]).
//! Every change shows on the ribbon at once.

use crate::ui::list_keys::{ListKeys, ListView};
use crate::ui::message::Message;
use crate::ui::ribbon::CustomPanel;
use crate::ui::user_commands::{self, UserCommand, valid_name};
use std::collections::BTreeMap;
use super::{cui_look as t, user_command_editor as own, user_command_import as import};
use iced::widget::{Space, column, container, row, text};
use iced::{Alignment, Element, Length};

#[derive(Debug, Clone, Default)]
pub struct State {
    pub selected: Option<usize>,
    /// The picked row of the selected panel's command list.
    pub command: Option<usize>,
    /// The command being typed for the selected panel.
    pub draft: String,
    /// The suggestion list was closed (Esc, a click outside) for the text
    /// typed so far; typing opens it again.
    pub suggestions_hidden: bool,
    /// The user's own commands.
    pub own: own::State,
    /// A file whose commands the user looks at before they are taken.
    pub review: Option<import::Review>,
    /// The export or import chooser, while it is open.
    pub transfer: Option<super::cui_transfer::Transfer>,
    /// The Keyboard shortcuts page shows.
    pub keys: bool,
    /// The shortcut editor's rows were taken from the shortcuts in use.
    pub keys_loaded: bool,
    /// The picked row of the Keyboard shortcuts page.
    pub keys_selected: Option<usize>,
    /// Deleting this waits for a yes in a popup.
    pub ask_delete: Option<Doomed>,
    /// The first command the panel preview shows when they do not all fit.
    pub preview_offset: usize,
    /// The Command aliases page shows.
    pub aliases: bool,
    /// The alias editor's rows were taken from the aliases in use.
    pub aliases_loaded: bool,
    /// Up and Down in each of the window's lists, by [`List`].
    pub list_keys: [ListKeys; 4],
}

/// The lists of the window a click picks a row in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum List {
    Panels,
    /// The commands of the selected panel.
    PanelCommands,
    MyCommands,
    Shortcuts,
}

impl List {
    /// The id of the list, to scroll it to the row an arrow key reaches.
    pub fn id(self) -> &'static str {
        match self {
            List::Panels | List::MyCommands => LIST_ID,
            List::PanelCommands => "ribbon-customize-panel-commands",
            List::Shortcuts => super::shortcuts::PAGE_LIST_ID,
        }
    }
}

impl State {
    pub fn keys_mut(&mut self, list: List) -> &mut ListKeys {
        &mut self.list_keys[list as usize]
    }

    /// The list of the page shown that has Up and Down. None while a popup is
    /// over the window.
    pub fn keys_list(&self) -> Option<List> {
        if self.transfer.is_some() || self.review.is_some() || self.ask_delete.is_some() {
            return None;
        }
        let on_page: &[List] = match Page::of(self) {
            Page::Panels => &[List::Panels, List::PanelCommands],
            Page::Commands => &[List::MyCommands],
            Page::Shortcuts => &[List::Shortcuts],
            Page::Aliases => &[],
        };
        on_page
            .iter()
            .copied()
            .find(|list| self.list_keys[*list as usize].active)
    }

    pub fn keys_off(&mut self) {
        self.list_keys
            .iter_mut()
            .for_each(|keys| keys.active = false);
    }

    /// A click on a row gives its list Up and Down; typing in a field, or
    /// going to another page, takes them back.
    pub fn follow_keys(&mut self, msg: &Msg) {
        let list = match msg {
            Msg::Select(_) => List::Panels,
            Msg::SelectCommand(_) => List::PanelCommands,
            Msg::Own(own::Msg::Select(_)) => List::MyCommands,
            Msg::SelectKey(_) => List::Shortcuts,
            Msg::Title(_)
            | Msg::Draft(_)
            | Msg::Own(
                own::Msg::Filter(_)
                | own::Msg::Name(_)
                | own::Msg::Label(_)
                | own::Msg::Tooltip(_)
                | own::Msg::Sequence(_)
                | own::Msg::Show(_),
            )
            | Msg::EditCommand(_)
            | Msg::Shortcuts
            | Msg::Aliases => return self.keys_off(),
            _ => return,
        };
        self.keys_off();
        self.keys_mut(list).active = true;
    }
}

/// What a delete popup asks about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doomed {
    /// The selected panel.
    Panel,
    /// The picked one of the user's commands.
    Command,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Select(usize),
    /// Slide the panel preview one command left (-1) or right (1).
    PreviewShift(i32),
    /// Show the Command aliases page.
    Aliases,
    NewPanel,
    /// Ask before deleting the selected panel or the picked command.
    AskDelete(Doomed),
    /// The delete popup was answered no.
    KeepIt,
    DeletePanel,
    /// Move the selected panel up (`true`) or down.
    MovePanel(bool),
    Title(String),
    Draft(String),
    AddCommand,
    /// A suggestion row was clicked: its command goes through `AddCommand`.
    PickSuggestion(String),
    SelectCommand(usize),
    /// A list of the window scrolled.
    ListScrolled(List, ListView),
    /// Remove the picked command.
    RemoveCommand,
    /// Move the picked command up (`true`) or down.
    MoveCommand(bool),
    /// Close the suggestion list without picking.
    HideSuggestions,
    Shortcuts,
    /// Pick row `n` of the Keyboard shortcuts page.
    SelectKey(usize),
    /// Open the user's command `name` on the My commands page.
    EditCommand(String),
    /// An edit of the user's own commands.
    Own(own::Msg),
    /// An answer about the file being imported.
    Review(import::Msg),
    /// A choice in the export or import chooser.
    Transfer(super::cui_transfer::Msg),
    /// Pick a file and write the user's panels and commands to it.
    Export,
    /// Pick a file whose panels replace the user's and whose commands are
    /// added to them.
    Import,
    /// The export finished: the file written, or why it failed. `None`
    /// when the picker was dismissed.
    Exported(Option<Result<String, String>>),
    /// The import picker finished: the file's text, or why it failed to
    /// read. `None` when the picker was dismissed.
    Imported(Option<Result<String, String>>),
}

/// Marker of an exported panels file, so another JSON file is not taken
/// for one.
const FILE_MARK: &str = "opencad-ribbon-panels";
/// Version 2 added the commands and their pictures, version 3 the keyboard
/// shortcuts and the command aliases.
const FILE_VERSION: u32 = 3;

#[derive(Clone, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct PanelsFile {
    format: String,
    version: u32,
    pub panels: Vec<CustomPanel>,
    /// The user's own commands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub commands: Vec<UserCommand>,
    /// The commands' pictures: file name, and bytes in base64.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub icons: BTreeMap<String, String>,
    /// Keyboard shortcuts: key, and the command it runs.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub shortcuts: BTreeMap<String, String>,
    /// Command aliases: alias, and the command it stands for.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub aliases: BTreeMap<String, String>,
}

/// The text of a panels file: the user's panels and commands, in their
/// order. Without commands it is a version 1 file, which older builds read.
pub fn panels_to_string(panels: &[CustomPanel], commands: &[UserCommand]) -> String {
    file_to_string(panels, commands, &BTreeMap::new(), &BTreeMap::new(), true)
}

/// The text of a file with all of it: without shortcuts and aliases it is a
/// version 2 file (version 1 without commands), which older builds read.
/// Without `pictures` the commands go without theirs.
pub fn file_to_string(
    panels: &[CustomPanel],
    commands: &[UserCommand],
    shortcuts: &BTreeMap<String, String>,
    aliases: &BTreeMap<String, String>,
    pictures: bool,
) -> String {
    let mut commands = commands.to_vec();
    if !pictures {
        commands.iter_mut().for_each(|command| command.icon = None);
    }
    let version = if !shortcuts.is_empty() || !aliases.is_empty() {
        FILE_VERSION
    } else if !commands.is_empty() {
        2
    } else {
        1
    };
    let file = PanelsFile {
        format: FILE_MARK.to_owned(),
        version,
        panels: panels.to_vec(),
        icons: import::pictures(&commands),
        commands,
        shortcuts: shortcuts.clone(),
        aliases: aliases.clone(),
    };
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

/// What a panels file's text has. A panel's command this build does not know is
/// kept as written (like one typed in the dialog); empty commands are
/// dropped, and so is one of the user's commands with a name that cannot be
/// typed or that came before. Anything that is not a panels file of this or an older version
/// is an error and nothing is returned.
pub fn panels_from_str(text: &str) -> Result<PanelsFile, String> {
    let mut file: PanelsFile = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if file.format != FILE_MARK {
        return Err(format!("not a panels file: format \"{}\"", file.format));
    }
    if file.version == 0 || file.version > FILE_VERSION {
        return Err(format!("unsupported panels file version {}", file.version));
    }
    for panel in &mut file.panels {
        for command in &mut panel.commands {
            *command = command.trim().to_owned();
        }
        panel.commands.retain(|command| !command.is_empty());
    }
    let mut names = std::collections::HashSet::new();
    file.commands.retain_mut(|command| {
        command.name = command.name.trim().to_uppercase();
        valid_name(&command.name) && names.insert(command.name.clone())
    });
    // A key or an alias that cannot be typed, or one without a command, is
    // dropped.
    file.shortcuts = std::mem::take(&mut file.shortcuts)
        .into_iter()
        .map(|(key, command)| {
            (
                super::shortcuts::normalize_key(&key),
                command.trim().to_uppercase(),
            )
        })
        .filter(|(key, command)| !key.is_empty() && !command.is_empty())
        .collect();
    file.aliases = std::mem::take(&mut file.aliases)
        .into_iter()
        .map(|(alias, command)| (alias.trim().to_uppercase(), command.trim().to_uppercase()))
        .filter(|(alias, command)| {
            !alias.is_empty() && !command.is_empty() && !alias.chars().any(char::is_whitespace)
        })
        .collect();
    Ok(file)
}

fn msg(m: Msg) -> Message {
    Message::RibbonCustomize(m)
}

/// Most suggestion rows shown under the add box.
const SUGGESTION_ROWS: usize = 6;

/// Size of the window: the page list, a list column and an editor.
pub const DIALOG_WIDTH: f32 = 1100.0;
pub const DIALOG_HEIGHT: f32 = 760.0;
/// The smallest its own window gets: every page still shows its fields and
/// buttons whole.
pub const LEAST_WIDTH: f32 = 880.0;
pub const LEAST_HEIGHT: f32 = 600.0;

fn on_list_scroll(list: List) -> impl Fn(iced::widget::scrollable::Viewport) -> Message {
    move |viewport| msg(Msg::ListScrolled(list, ListView::from_viewport(viewport)))
}

/// The framed list on the left.
pub const LIST_ID: &str = "ribbon-customize-list";

/// The name and picture a command has on the ribbon: the user's own, a
/// built-in one's, or its name on a plain list picture.
fn command_face<'a>(command: &str, size: f32) -> (String, Element<'a, Message>) {
    use crate::modules::IconKind;
    use crate::ui::icons;
    if let Some((label, art)) = crate::ui::user_commands::face(command) {
        return (label, icons::tool(art, size));
    }
    let known = crate::modules::registry::ribbon_commands();
    let verb = command
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    match known
        .get(&command.to_ascii_uppercase())
        .or_else(|| known.get(&verb))
    {
        Some((label, IconKind::Svg(art))) => (crate::t!(label).into_owned(), icons::tool(art, size)),
        Some((label, IconKind::Glyph(glyph))) => (
            crate::t!(label).into_owned(),
            text(*glyph).size(size * 0.7).into(),
        ),
        None => (command.to_string(), icons::tool(icons::LIST, size)),
    }
}

/// "My command" or "Built-in".
fn kind_tag(commands: &[UserCommand], name: &str) -> String {
    if user_commands::find(commands, name).is_some() {
        crate::tr!("ribbon-customize", "my-command")
    } else {
        crate::tr!("ribbon-customize", "built-in")
    }
}

/// The left column of a page: its name with "+ New", an optional search,
/// the list and the buttons under it.
pub(super) fn side_list<'a>(
    title: String,
    new: (String, Message),
    search: Option<Element<'a, Message>>,
    (rows, list): (Element<'a, Message>, List),
    tools: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut col = column![
        row![
            t::label(title),
            Space::new().width(Length::Fill),
            t::tool_button(t::art::PLUS, new.0, Some(new.1), false)
        ]
        .align_y(Alignment::Center),
    ]
    .spacing(10)
    .width(Length::Fixed(t::LIST_W));
    if let Some(s) = search {
        col = col.push(s);
    }
    col.push(t::list_well_id(rows, list.id(), on_list_scroll(list)))
        .push(row![].extend(tools).spacing(4))
        .into()
}

/// A command's picture in a list: the user's own, a built-in one's, or the
/// image mark.
fn list_picture<'a>(command: &str, size: f32) -> Element<'a, Message> {
    if user_commands::face(command).is_some() {
        return t::picture(user_commands::picture_of(command, size), size);
    }
    let known = crate::modules::registry::ribbon_commands();
    let verb = command
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_ascii_uppercase();
    match known
        .get(&command.to_ascii_uppercase())
        .or_else(|| known.get(&verb))
    {
        Some(_) => command_face(command, size).1,
        None => t::picture(None, size),
    }
}

/// The Ribbon panels page.
fn panels_page<'a>(
    state: &State,
    suggestions: &[String],
    panels: &[CustomPanel],
    own_commands: &[UserCommand],
) -> Element<'a, Message> {
    let selected = state.selected.filter(|index| *index < panels.len());
    let list = panels
        .iter()
        .enumerate()
        .fold(column![].spacing(2), |col, (i, p)| {
            col.push(t::list_item(
                None,
                p.title.clone(),
                None,
                Some(p.commands.len().to_string()),
                selected == Some(i),
                msg(Msg::Select(i)),
            ))
        });
    let left = side_list(
        crate::tr!("ribbon-customize", "panels"),
        (crate::tr!("ribbon-customize", "new"), msg(Msg::NewPanel)),
        None,
        (list.into(), List::Panels),
        vec![
            t::icon_button(
                t::art::UP,
                crate::tr!("ribbon-customize", "move-up"),
                selected
                    .filter(|i| *i > 0)
                    .map(|_| msg(Msg::MovePanel(true))),
            ),
            t::icon_button(
                t::art::DOWN,
                crate::tr!("ribbon-customize", "move-down"),
                selected
                    .filter(|i| i + 1 < panels.len())
                    .map(|_| msg(Msg::MovePanel(false))),
            ),
            t::tool_button(
                t::art::TRASH,
                crate::tr!("ribbon-customize", "delete"),
                selected.map(|_| msg(Msg::AskDelete(Doomed::Panel))),
                true,
            ),
        ],
    );

    let detail: Element<'a, Message> = match selected.and_then(|i| panels.get(i)) {
        None => t::empty(crate::tr!("ribbon-customize", "pick-panel")),
        Some(panel) => {
            let shown: Vec<String> = panel.commands.clone();
            let preview = t::ribbon_preview(
                &panel.title,
                panel
                    .commands
                    .iter()
                    .map(|c| command_face(c, 28.0).0)
                    .collect(),
                move |i| {
                    let c = &shown[i];
                    if user_commands::face(c).is_some() {
                        user_commands::picture_of(c, 28.0)
                    } else {
                        Some(list_picture(c, 28.0))
                    }
                },
                crate::tr!("ribbon-customize", "preview-empty"),
                state.preview_offset,
                |step| msg(Msg::PreviewShift(step)),
            );
            let count = panel.commands.len();
            let picked = state.command.filter(|i| *i < count);
            let rows = panel
                .commands
                .iter()
                .enumerate()
                .fold(column![].spacing(2), |col, (i, c)| {
                    let mine = user_commands::find(own_commands, c);
                    col.push(t::list_item(
                        Some(list_picture(c, 18.0)),
                        c.clone(),
                        mine.map(|m| m.label.clone()),
                        Some(kind_tag(own_commands, c)),
                        picked == Some(i),
                        msg(Msg::SelectCommand(i)),
                    ))
                });
            // The user's own commands come first.
            let mut offered: Vec<&String> =
                if state.suggestions_hidden || state.draft.trim().is_empty() {
                    Vec::new()
                } else {
                    suggestions.iter().collect()
                };
            offered.sort_by_key(|name| user_commands::find(own_commands, name).is_none());
            let mut add = column![
                row![
                    t::input(
                        &crate::tr!("ribbon-customize", "command-placeholder"),
                        &state.draft,
                        |typed| msg(Msg::Draft(typed)),
                    )
                    .on_submit(msg(Msg::AddCommand)),
                    t::secondary_button(
                        crate::tr!("ribbon-customize", "add"),
                        Some(msg(Msg::AddCommand))
                    ),
                ]
                .spacing(8)
                .align_y(Alignment::Center)
            ]
            .spacing(4);
            if !offered.is_empty() {
                let list = offered.into_iter().fold(column![].spacing(1), |col, n| {
                    col.push(t::list_item(
                        Some(list_picture(n, 16.0)),
                        n.clone(),
                        None,
                        Some(kind_tag(own_commands, n)),
                        false,
                        msg(Msg::PickSuggestion(n.clone())),
                    ))
                });
                add = add.push(container(list).padding(4).style(t::well_style));
            }
            let picked_mine = picked
                .and_then(|i| panel.commands.get(i))
                .and_then(|name| user_commands::find(own_commands, name))
                .map(|command| command.name.clone());
            let commands: Element<'a, Message> = if count == 0 {
                t::empty(crate::tr!("ribbon-customize", "no-commands"))
            } else {
                t::list_well_id(
                    rows,
                    List::PanelCommands.id(),
                    on_list_scroll(List::PanelCommands),
                )
            };
            column![
                t::field(
                    crate::tr!("ribbon-customize", "title"),
                    None,
                    t::input("", &panel.title, |title| msg(Msg::Title(title)))
                ),
                t::field(
                    crate::tr!("ribbon-customize", "preview"),
                    Some(crate::tr!("ribbon-customize", "preview-help")),
                    preview
                ),
                t::field(
                    crate::tr!("ribbon-customize", "add-command"),
                    Some(crate::tr!("ribbon-customize", "add-help")),
                    add
                ),
                t::label(crate::tr!("ribbon-customize", "on-panel")),
                commands,
                row![
                    Space::new().width(Length::Fill),
                    t::tool_button(
                        t::art::EDIT,
                        crate::tr!("ribbon-customize", "edit"),
                        picked_mine.map(|name| msg(Msg::EditCommand(name))),
                        false
                    ),
                    t::icon_button(
                        t::art::UP,
                        crate::tr!("ribbon-customize", "move-up"),
                        picked
                            .filter(|i| *i > 0)
                            .map(|_| msg(Msg::MoveCommand(true)))
                    ),
                    t::icon_button(
                        t::art::DOWN,
                        crate::tr!("ribbon-customize", "move-down"),
                        picked
                            .filter(|i| i + 1 < count)
                            .map(|_| msg(Msg::MoveCommand(false)))
                    ),
                    t::tool_button(
                        t::art::TRASH,
                        crate::tr!("ribbon-customize", "remove"),
                        picked.map(|_| msg(Msg::RemoveCommand)),
                        true
                    ),
                ]
                .spacing(2),
            ]
            .spacing(10)
            .into()
        }
    };
    row![
        left,
        container(detail).width(Length::Fill).height(Length::Fill)
    ]
    .spacing(24)
    .into()
}

/// The pages of the window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Panels,
    Commands,
    Shortcuts,
    Aliases,
}

impl Page {
    const ALL: [Page; 4] = [Page::Panels, Page::Commands, Page::Shortcuts, Page::Aliases];
    fn of(state: &State) -> Page {
        if state.aliases {
            Page::Aliases
        } else if state.keys {
            Page::Shortcuts
        } else if state.own.shown {
            Page::Commands
        } else {
            Page::Panels
        }
    }
    fn title(self) -> String {
        match self {
            Page::Panels => crate::tr!("ribbon-customize", "ribbon-panels"),
            Page::Commands => crate::tr!("user-commands", "list"),
            Page::Shortcuts => crate::tr!("ribbon-customize", "shortcuts"),
            Page::Aliases => crate::tr!("ribbon-customize", "aliases"),
        }
    }
    fn icon(self) -> &'static [u8] {
        match self {
            Page::Panels => t::art::PANELS,
            Page::Commands => t::art::TERMINAL,
            Page::Shortcuts => t::art::KEYBOARD,
            Page::Aliases => t::art::ALIAS,
        }
    }
    fn hint(self) -> String {
        match self {
            Page::Panels => crate::tr!("ribbon-customize", "hint"),
            Page::Commands => crate::tr!("user-commands", "hint"),
            Page::Shortcuts => crate::tr!("ribbon-customize", "keys-hint"),
            Page::Aliases => crate::tr!("ribbon-customize", "aliases-hint"),
        }
    }
    fn open(self) -> Message {
        match self {
            Page::Panels => msg(Msg::Own(own::Msg::Show(false))),
            Page::Commands => msg(Msg::Own(own::Msg::Show(true))),
            Page::Shortcuts => msg(Msg::Shortcuts),
            Page::Aliases => msg(Msg::Aliases),
        }
    }
}

/// `taken`: for each of `commands`, what else answers to its name. `keys`:
/// the Keyboard shortcuts page's rows, with what each command does.
#[allow(clippy::too_many_arguments)]
pub fn view_window<'a>(
    state: &'a State,
    suggestions: &[String],
    panels: &[CustomPanel],
    commands: &'a [UserCommand],
    taken: &[Option<String>],
    keys: Option<&super::shortcuts::KeysView<'a>>,
    aliases: Option<&super::alias_editor::AliasView<'a>>,
    does: &dyn Fn(&str) -> String,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let fill = sizing.height == Length::Fill;
    let page = Page::of(state);
    let nav = Page::ALL
        .iter()
        .map(|p| t::nav_item(p.icon(), p.title(), *p == page, p.open()))
        .collect();
    let sidebar = t::rail(&crate::tr!("ribbon-customize", "customize"), None, nav);

    let body: Element<'a, Message> = match page {
        Page::Panels => panels_page(state, suggestions, panels, commands),
        Page::Commands => {
            let command = state.own.selected.and_then(|index| commands.get(index));
            let right = match command {
                Some(command) => {
                    let taken = state.own.selected.and_then(|index| taken.get(index)?.clone());
                    own::editor(&state.own, command, taken, panels)
                }
                None => own::nothing_picked(),
            };
            row![
                own::list(&state.own, commands, taken),
                container(right).width(Length::Fill).height(Length::Fill)
            ]
            .spacing(24)
            .into()
        }
        Page::Shortcuts => match keys {
            Some(keys) => super::shortcuts::page(
                keys,
                does,
                |n| msg(Msg::SelectKey(n)),
                on_list_scroll(List::Shortcuts),
            ),
            None => t::empty(""),
        },
        Page::Aliases => match aliases {
            Some(aliases) => super::alias_editor::page(aliases),
            None => t::empty(""),
        },
    };
    let content = column![
        t::page_header(page.title(), page.hint()),
        container(body).height(Length::Fill),
    ]
    .spacing(18)
    .padding(iced::Padding {
        top: 18.0,
        bottom: 8.0,
        left: 28.0,
        right: 28.0,
    });

    let keys_dirty = keys.is_some_and(|keys| keys.dirty);
    let aliases_dirty = aliases.is_some_and(|aliases| aliases.dirty);
    let saved: Element<'a, Message> = if keys_dirty {
        text(crate::tr!("ribbon-customize", "keys-unsaved"))
            .size(12)
            .color(t::WARN())
            .into()
    } else if aliases_dirty {
        text(crate::tr!("ribbon-customize", "aliases-unsaved"))
            .size(12)
            .color(t::WARN())
            .into()
    } else {
        t::saved(crate::tr!("ribbon-customize", "saved"))
    };
    let footer = container(
        row![
            t::tool_button(
                t::art::UPLOAD,
                crate::tr!("ribbon-customize", "export"),
                Some(msg(Msg::Export)),
                false
            ),
            t::tool_button(
                t::art::DOWNLOAD,
                crate::tr!("ribbon-customize", "import"),
                Some(msg(Msg::Import)),
                false
            ),
            // The note takes what is left and is cut first in a narrow
            // window, so the buttons always stay whole.
            container(saved)
                .width(Length::Fill)
                .align_x(Alignment::End)
                .clip(true),
            t::primary_button(
                crate::tr!("ribbon-customize", "close"),
                Some(crate::ui::style::form::on_enter(Message::CloseModal))
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    )
    .padding([12, 28]);

    let (width, height) = if fill {
        (Length::Fill, Length::Fill)
    } else {
        (
            Length::Fixed(DIALOG_WIDTH),
            Length::Fixed(DIALOG_HEIGHT),
        )
    };
    let base: Element<'a, Message> = container(row![
        sidebar,
        column![container(content).height(Length::Fill), footer]
    ])
    .width(width)
    .height(height)
    .style(t::window)
    .into();
    // A popup covers Close: without a default button of its own, Enter does
    // nothing.
    if state.transfer.is_some() || state.review.is_some() {
        crate::ui::style::form::on_enter_maybe(None);
    }
    let popup: Option<Element<'a, Message>> = if let Some(transfer) = &state.transfer {
        Some(super::cui_transfer::view(transfer, Length::Fill))
    } else if let Some(review) = &state.review {
        Some(t::popup(
            container(import::view(review, Length::Fill))
                .width(Length::Fixed(640.0))
                .height(Length::Fixed(600.0))
                .padding(22)
                .style(t::popup_style),
        ))
    } else if let Some(doomed) = state.ask_delete {
        Some(delete_popup(state, panels, doomed))
    } else {
        keys.and_then(super::shortcuts::reset_popup)
            .or_else(|| aliases.and_then(super::alias_editor::reset_popup))
    };
    match popup {
        Some(popup) => iced::widget::stack![base, popup].into(),
        None => base,
    }
}

/// "Delete …?" over the window, for a panel or one of the user's commands.
fn delete_popup<'a>(
    state: &State,
    panels: &[CustomPanel],
    doomed: Doomed,
) -> Element<'a, Message> {
    let (title, body, go) = match doomed {
        Doomed::Panel => {
            let name = state
                .selected
                .and_then(|index| panels.get(index))
                .map(|panel| panel.title.clone())
                .unwrap_or_default();
            (
                crate::tr!("ribbon-customize", "delete-panel-title"),
                crate::tr!("ribbon-customize", "delete-panel-ask", name = name),
                msg(Msg::DeletePanel),
            )
        }
        Doomed::Command => (
            crate::tr!("ribbon-customize", "delete-command-title"),
            crate::tr!("ribbon-customize", "delete-command-ask"),
            msg(Msg::Own(own::Msg::Delete)),
        ),
    };
    t::confirm(
        t::art::TRASH,
        title,
        body,
        crate::tr!("ribbon-customize", "cancel"),
        (crate::tr!("ribbon-customize", "cancel"), msg(Msg::KeepIt)),
        (crate::tr!("ribbon-customize", "delete"), go),
    )
}

/// Command names to offer for the typed text: the command line's own
/// autocomplete ranking (prefix matches first, then substring matches; an
/// alias offers the command it stands for), cut to a few rows.
pub fn suggestions(
    typed: &str,
    names: &[&str],
    dynamic: &[String],
    aliases: &rustc_hash::FxHashMap<String, String>,
) -> Vec<String> {
    let mut found = crate::ui::command_line::ranked_matches(typed, names, dynamic, aliases);
    found.truncate(SUGGESTION_ROWS);
    found
}

#[cfg(test)]
mod file_tests {
    use super::*;

    fn panel(title: &str, commands: &[&str]) -> CustomPanel {
        CustomPanel {
            title: title.to_owned(),
            commands: commands.iter().map(|c| c.to_string()).collect(),
        }
    }

    #[test]
    fn a_panels_file_round_trips() {
        let panels = vec![panel("Mine", &["LINE", "NOSUCHCOMMAND"]), panel("Empty", &[])];
        let read = |panels: &[CustomPanel]| {
            let file = panels_from_str(&panels_to_string(panels, &[])).expect("a panels file");
            assert_eq!((file.version, file.commands.len()), (1, 0));
            file.panels
        };
        assert_eq!(read(&panels), panels);
        assert_eq!(read(&[]), []);
    }

    #[test]
    fn a_malformed_file_is_an_error() {
        for text in [
            "",
            "not json",
            "[]",
            r#"{"panels": []}"#,
            r#"{"format":"other","version":1,"panels":[]}"#,
            r#"{"format":"opencad-ribbon-panels","version":99,"panels":[]}"#,
            r#"{"format":"opencad-ribbon-panels","version":1,"panels":[{"title":5}]}"#,
        ] {
            assert!(panels_from_str(text).is_err(), "{text:?} was accepted");
        }
    }

    #[test]
    fn empty_commands_are_dropped_and_unknown_ones_kept() {
        let text = r#"{"format":"opencad-ribbon-panels","version":1,
            "panels":[{"title":"A","commands":[" LINE ","","FUTURE_CMD"]}]}"#;
        assert_eq!(
            panels_from_str(text).map(|file| file.panels),
            Ok(vec![panel("A", &["LINE", "FUTURE_CMD"])])
        );
    }

    #[test]
    fn a_command_that_cannot_be_typed_is_dropped() {
        let text = r#"{"format":"opencad-ribbon-panels","version":2,"panels":[],
            "commands":[{"name":" mark "},{"name":"MARK"},{"name":"A B"},{"name":""}]}"#;
        let file = panels_from_str(text).expect("a panels file");
        let names: Vec<_> = file.commands.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["MARK"]);
    }
}
