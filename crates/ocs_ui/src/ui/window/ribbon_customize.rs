//! Customize User Interface (CUI): the user's own ribbon panels, shown on
//! the My Tools tab, and the way to the keyboard shortcuts. Panels are made,
//! named, ordered and deleted on the left; the selected panel's commands are
//! added (by name or alias), ordered and removed on the right. The same two
//! sides edit the user's own commands ([`super::user_command_editor`]).
//! Every change shows on the ribbon at once.

use crate::ui::message::Message;
use crate::ui::kit;
use crate::ui::ribbon::CustomPanel;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, hdivider};
use crate::ui::style::{chrome, kit_metrics as km};
use crate::ui::user_commands::{UserCommand, valid_name};
use std::collections::BTreeMap;
use super::{user_command_editor as own, user_command_import as import};
use iced::widget::{Space, column, container, row, text, text_input};
use iced::{Background, Border, Element, Length, Theme};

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
}

#[derive(Debug, Clone)]
pub enum Msg {
    Select(usize),
    NewPanel,
    DeletePanel,
    /// Move the selected panel up (`true`) or down.
    MovePanel(bool),
    Title(String),
    Draft(String),
    AddCommand,
    /// A suggestion row was clicked: its command goes through `AddCommand`.
    PickSuggestion(String),
    SelectCommand(usize),
    /// Remove the picked command.
    RemoveCommand,
    /// Move the picked command up (`true`) or down.
    MoveCommand(bool),
    /// Close the suggestion list without picking.
    HideSuggestions,
    Shortcuts,
    /// An edit of the user's own commands.
    Own(own::Msg),
    /// An answer about the file being imported.
    Review(import::Msg),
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
/// Version 2 added the commands and their pictures.
const FILE_VERSION: u32 = 2;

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
}

/// The text of a panels file: the user's panels and commands, in their
/// order. Without commands it is a version 1 file, which older builds read.
pub fn panels_to_string(panels: &[CustomPanel], commands: &[UserCommand]) -> String {
    let file = PanelsFile {
        format: FILE_MARK.to_owned(),
        version: if commands.is_empty() { 1 } else { FILE_VERSION },
        panels: panels.to_vec(),
        commands: commands.to_vec(),
        icons: import::pictures(commands),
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
    Ok(file)
}

fn msg(m: Msg) -> Message {
    Message::RibbonCustomize(m)
}

/// Most suggestion rows shown under the add box.
const SUGGESTION_ROWS: usize = 6;

/// Width of the dialog: wide enough for the footer's four buttons in one row.
pub const DIALOG_WIDTH: f32 = 760.0;

/// Width of the panel list on the left.
const PANELS_WIDTH: f32 = 210.0;

/// The framed list on the left.
pub const LIST_ID: &str = "ribbon-customize-list";

/// Natural height of the two framed lists. The dialog is measured once at
/// this height and keeps its size: adding, removing or filtering rows never
/// moves the buttons under the lists. Resizing the window grows the lists.
const LIST_HEIGHT: f32 = 260.0;

/// The list height for this layout pass: fixed while the dialog measures
/// itself, the room left over once its frame is set.
fn list_height(sizing: &crate::ui::modal::ModalSizing) -> Length {
    if sizing.height == Length::Fill {
        Length::Fill
    } else {
        Length::Fixed(LIST_HEIGHT)
    }
}

/// A framed, inset area (the panel list, the command list).
pub(super) fn well<'a>(content: impl Into<Element<'a, Message>>, height: Length) -> Element<'a, Message> {
    container(content)
        .width(Length::Fill)
        .height(height)
        .padding(1)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::surface(theme))),
            border: Border {
                color: chrome::border(theme),
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        })
        .into()
}

/// A muted line centred in an empty list.
pub(super) fn empty_note<'a>(note: String) -> Element<'a, Message> {
    container(
        text(note)
            .size(12)
            .style(muted_style)
            .align_x(iced::alignment::Horizontal::Center),
    )
    .padding(16)
    .center(Length::Fill)
    .into()
}

/// An icon button of a list toolbar; `None` greys it out.
pub(super) fn tool<'a>(art: &'static [u8], tip: String, m: Option<Msg>) -> Element<'a, Message> {
    let icon = if m.is_some() {
        kit::tool_icon(art)
    } else {
        crate::ui::icons::themed_disabled(art, km::ROW_ICON)
    };
    kit::tool_button(icon, tip, m.map(msg), false)
}

fn panels_column<'a>(
    state: &State,
    panels: &[CustomPanel],
    commands: &[UserCommand],
    taken: &[Option<String>],
    height: Length,
) -> Element<'a, Message> {
    // What is made sits in the list's own header, with + next to the name of
    // the list it adds to; ordering and deleting act on the picked row, under
    // it.
    let shows_own = state.own.shown;
    let header = row![
        container(kit::tabs(
            vec![
                (
                    crate::tr!("ribbon-customize", "panels"),
                    msg(Msg::Own(own::Msg::Show(false))),
                ),
                (
                    crate::tr!("user-commands", "list"),
                    msg(Msg::Own(own::Msg::Show(true))),
                ),
            ],
            shows_own as usize,
        ))
        .width(Length::Fill),
        if shows_own {
            tool(
                crate::ui::icons::PLUS,
                crate::tr!("user-commands", "new"),
                Some(Msg::Own(own::Msg::New)),
            )
        } else {
            tool(
                crate::ui::icons::PLUS,
                crate::tr!("ribbon-customize", "new-panel"),
                Some(Msg::NewPanel),
            )
        },
    ]
    .spacing(4)
    .align_y(iced::Center);
    let (list, toolbar) = if shows_own {
        (
            own::list(&state.own, commands, taken),
            own::toolbar(&state.own, commands.len()),
        )
    } else {
        panel_list(state, panels)
    };
    column![header, container(well(list, height)).id(LIST_ID), toolbar]
        .spacing(6)
        .width(Length::Fixed(PANELS_WIDTH))
        .into()
}

/// The panels and the buttons under them.
fn panel_list<'a>(
    state: &State,
    panels: &[CustomPanel],
) -> (Element<'a, Message>, Element<'a, Message>) {
    let selected = state.selected.filter(|index| *index < panels.len());
    let list: Element<'a, Message> = if panels.is_empty() {
        empty_note(crate::tr!("ribbon-customize", "no-panels").to_string())
    } else {
        let mut rows = column![];
        for (index, panel) in panels.iter().enumerate() {
            rows = rows.push(
                kit::list_row(vec![(
                    kit::text_cell(panel.title.clone(), false),
                    Length::Fill,
                )])
                .selected(selected == Some(index))
                .on_press(msg(Msg::Select(index)))
                .view(),
            );
        }
        kit::scroll_area(container(rows).padding(iced::Padding::ZERO.top(2.0)))
    };
    let toolbar = row![
        Space::new().width(Length::Fill),
        tool(
            crate::ui::icons::TRI_UP,
            crate::tr!("ribbon-customize", "move-up").to_string(),
            selected.filter(|index| *index > 0).map(|_| Msg::MovePanel(true)),
        ),
        tool(
            crate::ui::icons::TRI_DOWN,
            crate::tr!("ribbon-customize", "move-down").to_string(),
            selected
                .filter(|index| index + 1 < panels.len())
                .map(|_| Msg::MovePanel(false)),
        ),
        tool(
            crate::ui::icons::TRASH,
            crate::tr!("ribbon-customize", "delete-panel").to_string(),
            selected.map(|_| Msg::DeletePanel),
        ),
    ]
    .spacing(2)
    .align_y(iced::Center);
    (list, toolbar.into())
}

fn panel_editor<'a>(
    state: &State,
    suggestions: &[String],
    panel: &CustomPanel,
    height: Length,
) -> Element<'a, Message> {
    let count = panel.commands.len();
    let picked = state.command.filter(|index| *index < count);
    let commands: Element<'a, Message> = if count == 0 {
        empty_note(crate::tr!("ribbon-customize", "no-commands").to_string())
    } else {
        let mut rows = column![];
        for (index, command) in panel.commands.iter().enumerate() {
            rows = rows.push(
                kit::list_row(vec![(kit::text_cell(command.clone(), false), Length::Fill)])
                    .selected(picked == Some(index))
                    .on_press(msg(Msg::SelectCommand(index)))
                    .view(),
            );
        }
        kit::scroll_area(container(rows).padding(iced::Padding::ZERO.top(2.0)))
    };
    // Ordering and removing act on the picked row, under the list, the same
    // as the panel list's.
    let toolbar = row![
        Space::new().width(Length::Fill),
        tool(
            crate::ui::icons::TRI_UP,
            crate::tr!("ribbon-customize", "move-up").to_string(),
            picked.filter(|index| *index > 0).map(|_| Msg::MoveCommand(true)),
        ),
        tool(
            crate::ui::icons::TRI_DOWN,
            crate::tr!("ribbon-customize", "move-down").to_string(),
            picked
                .filter(|index| index + 1 < count)
                .map(|_| Msg::MoveCommand(false)),
        ),
        tool(
            crate::ui::icons::TRASH,
            crate::tr!("ribbon-customize", "remove-command").to_string(),
            picked.map(|_| Msg::RemoveCommand),
        ),
    ]
    .spacing(2)
    .align_y(iced::Center);

    // The suggestions float under the add box: they move nothing and need
    // no room of their own.
    let offered: &[String] = if state.suggestions_hidden || state.draft.trim().is_empty() {
        &[]
    } else {
        suggestions
    };
    let options = offered
        .iter()
        .map(|name| {
            kit::dropdown_option(
                name.clone(),
                name.clone(),
                msg(Msg::PickSuggestion(name.clone())),
                false,
            )
        })
        .collect();
    let input = text_input(
        &crate::tr!("ribbon-customize", "command-placeholder"),
        &state.draft,
    )
    .on_input(|typed| msg(Msg::Draft(typed)))
    .on_submit(msg(Msg::AddCommand))
    .size(12)
    .padding([4, 8])
    .width(Length::Fill);
    let input = kit::dropdown(
        input.into(),
        crate::ui::dropdown_list::DropdownList::new(options)
            .query(state.draft.clone())
            .select_first_by_default(false)
            .on_escape(msg(Msg::HideSuggestions)),
        kit::dropdown_width(offered.iter().map(String::as_str), 240.0),
        msg(Msg::HideSuggestions),
        !offered.is_empty(),
    );
    let add = dialog_button(
        crate::tr!("ribbon-customize", "add"),
        msg(Msg::AddCommand),
        false,
    );

    column![
        container(
            text(crate::tr!("ribbon-customize", "title"))
                .size(12)
                .style(muted_style)
        )
        .height(Length::Fixed(km::TOOL_H))
        .align_y(iced::Center),
        text_input("", &panel.title)
            .on_input(|title| msg(Msg::Title(title)))
            .size(13)
            .padding([4, 8]),
        Space::new().height(4),
        text(crate::tr!("ribbon-customize", "commands"))
            .size(12)
            .style(muted_style),
        // The add box sits above the list: its suggestions float over the
        // list, never over the dialog's footer.
        row![input, add].spacing(6).align_y(iced::Center),
        well(commands, height),
        toolbar,
    ]
    .spacing(6)
    .width(Length::Fill)
    .into()
}

/// `taken`: for each of `commands`, what else answers to its name.
pub fn view_window<'a>(
    state: &'a State,
    suggestions: &[String],
    panels: &[CustomPanel],
    commands: &'a [UserCommand],
    taken: &[Option<String>],
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let height = list_height(&sizing);
    let fill = sizing.height == Length::Fill;
    let width = if sizing.width == Length::Fill {
        Length::Fill
    } else {
        Length::Fixed(DIALOG_WIDTH)
    };
    if let Some(review) = &state.review {
        return container(import::view(review, height))
            .padding(16)
            .width(width)
            .into();
    }
    let panel = state.selected.and_then(|index| panels.get(index));
    let command = state.own.selected.and_then(|index| commands.get(index));
    let right: Element<'a, Message> = match panel {
        _ if state.own.shown => match command {
            Some(command) => {
                let taken = state.own.selected.and_then(|index| taken.get(index)?.clone());
                own::editor(&state.own, command, taken, height)
            }
            None => own::nothing_picked(height),
        },
        Some(panel) => panel_editor(state, suggestions, panel, height),
        // Without a panel the right side keeps a frame, so the dialog does
        // not change shape when one is picked.
        None => column![
            container(
                text(crate::tr!("ribbon-customize", "commands"))
                    .size(12)
                    .style(muted_style)
            )
            .height(Length::Fixed(km::TOOL_H))
            .align_y(iced::Center),
            well(
                empty_note(crate::tr!("ribbon-customize", "pick-panel").to_string()),
                height
            ),
        ]
        .spacing(6)
        .width(Length::Fill)
        .into(),
    };

    let footer = row![
        dialog_button(
            crate::tr!("ribbon-customize", "shortcuts"),
            msg(Msg::Shortcuts),
            false
        ),
        dialog_button(
            crate::tr!("ribbon-customize", "export"),
            msg(Msg::Export),
            false
        ),
        dialog_button(
            crate::tr!("ribbon-customize", "import"),
            msg(Msg::Import),
            false
        ),
        Space::new().width(Length::Fill),
        dialog_button(
            crate::tr!("ribbon-customize", "close"),
            Message::CloseModal,
            true
        ),
    ]
    .spacing(8)
    .align_y(iced::Center);

    column![
        text(if state.own.shown {
            crate::tr!("user-commands", "hint")
        } else {
            crate::tr!("ribbon-customize", "hint")
        })
            .size(12)
            .style(muted_style),
        row![panels_column(state, panels, commands, taken, height), right]
            .spacing(16)
            .height(if fill { Length::Fill } else { Length::Shrink }),
        hdivider(Length::Fill),
        footer,
    ]
    .spacing(12)
    .padding(16)
    .width(width)
    .into()
}

/// Command names to offer for the typed text: the command line's own
/// autocomplete ranking (prefix matches first, then substring matches; an
/// alias offers the command it stands for), cut to a few rows.
pub fn suggestions(
    typed: &str,
    dynamic: &[String],
    aliases: &rustc_hash::FxHashMap<String, String>,
) -> Vec<String> {
    let mut found = crate::ui::command_line::ranked_matches(typed, dynamic, aliases);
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
