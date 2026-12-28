//! Editable keyboard shortcut table opened by CUI / SHORTCUTS.

use crate::ui::message::Message;
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::editor_table::{danger_input_style, danger_text_style};
use crate::ui::style::form::{dialog_button, hdivider};
use crate::ui::style::{chrome, kit_metrics as km};
use iced::widget::{Space, button, column, container, row, text, text_input};
use iced::{Background, Border, Element, Length, Theme};
use crate::ui::messages::ShortcutsPanelMsg;

#[derive(Clone, Copy, Debug)]
pub enum ShortcutField {
    Key,
    Command,
}

/// Narrowest suggestion list; a longer command name widens it.
const SUGGESTION_LIST_MIN_WIDTH: f32 = 220.0;

/// Width of the Key column; the header and every row share it.
const KEY_WIDTH: f32 = 180.0;

/// Width of the actions column (trash, or check and cancel on a draft row).
const ACTIONS_WIDTH: f32 = 60.0;

/// Natural height of the framed list. The dialog is measured at this height
/// and keeps it: filtering never moves the buttons under the list. Resizing
/// the window grows the list.
const LIST_HEIGHT: f32 = 340.0;

/// A muted line centred in an empty list.
fn empty_note<'a>(note: String) -> Element<'a, Message> {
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

/// Widget id of row `idx`'s Command box, so picking a suggestion can put the
/// caret after the picked name instead of where the typed prefix ended.
pub fn command_input_id(idx: usize) -> iced::widget::Id {
    iced::widget::Id::from(format!("shortcut-command-{idx}"))
}

/// Commands to offer for the text typed in a Command box: the command
/// line's own autocomplete list (names that start with the text first, then
/// names that contain it; an alias offers the command it stands for). Empty
/// when the text already is the only command it could become.
pub fn suggestions(
    typed: &str,
    names: &[&str],
    dynamic: &[String],
    aliases: &rustc_hash::FxHashMap<String, String>,
) -> Vec<String> {
    let found = crate::ui::command_line::ranked_matches(typed, names, dynamic, aliases);
    match found.as_slice() {
        [only] if only.eq_ignore_ascii_case(typed.trim()) => Vec::new(),
        _ => found,
    }
}

/// Indices of the rows a search query keeps visible. The match is a
/// case-insensitive substring of the key or the command; an empty query keeps
/// every row. The unfinished draft row (index 0 while `pending_add`) is always
/// kept so adding stays possible while a filter is typed. Only the display is
/// filtered: the rows themselves, and so what Apply saves, are untouched.
pub fn visible_rows(rows: &[(String, String)], query: &str, pending_add: bool) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    rows.iter()
        .enumerate()
        .filter(|(idx, (key, command))| {
            q.is_empty()
                || (pending_add && *idx == 0)
                || key.to_lowercase().contains(&q)
                || command.to_lowercase().contains(&q)
        })
        .map(|(idx, _)| idx)
        .collect()
}

/// Width of the dialog: wide enough for the footer (counter, Reset, Export,
/// Import, Apply, Apply & Exit) in one row.
pub const SHORTCUTS_WIDTH: f32 = 900.0;

pub fn view_window<'a>(
    rows: &'a [(String, String)],
    filter: &str,
    capture_row: Option<usize>,
    suggest_row: Option<usize>,
    suggestions: &[String],
    pending_add: bool,
    reset_confirm: bool,
    duplicate_keys: &rustc_hash::FxHashSet<String>,
    duplicate_conflicts: &[(String, String)],
    unknown_commands: &rustc_hash::FxHashSet<String>,
    close_confirm: bool,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let title = text(t!("Keyboard Shortcuts")).size(15);
    let hint = text(t!(
        "Click + Add, press a key combination, type the command, then Apply. Esc cancels the pending row."
    ))
    .size(11)
    .style(muted_style);
    // The header lines up with the rows below: same side insets as the
    // scroll area, plus the room its scroll bar takes.
    let head = container(
        row![
            container(text(t!("Key")).size(12).style(muted_style)).width(Length::Fixed(KEY_WIDTH)),
            container(text(t!("Command")).size(12).style(muted_style)).width(Length::Fill),
            Space::new().width(Length::Fixed(km::TOOL_H)),
        ]
        .spacing(8),
    )
    .padding(iced::Padding {
        top: 6.0,
        right: km::GRID_INSET_R + km::SCROLLBAR_W,
        bottom: 6.0,
        left: km::GRID_INSET_L,
    });

    let shown = visible_rows(rows, filter, pending_add);
    let shown_empty = shown.is_empty();
    let mut list = column![].spacing(3);
    for idx in shown {
        let (key, command) = &rows[idx];
        // Key cell: click to arm capture, then press the combination. The
        // armed cell shows what is expected and highlights until a key
        // arrives; clicking it again cancels. A key that already exists in
        // another row is shown red. Manual key entry is available via
        // SHORTCUTS SET.
        let armed = capture_row == Some(idx);
        let duplicate = !key.is_empty() && duplicate_keys.contains(key.as_str());
        let key_label = if armed {
            t!("Press a key combination...").into_owned()
        } else if key.is_empty() {
            t!("Click, then press keys...").into_owned()
        } else {
            key.clone()
        };
        let key_box = if armed {
            button(text(key_label).size(13))
                .on_press(Message::Shortcut(ShortcutMsg::CaptureClear))
                .padding([3, 6])
                .width(Length::Fixed(KEY_WIDTH))
                .style(button::primary)
        } else if duplicate {
            // The whole field turns red, not just the text.
            button(text(key_label).size(13))
                .on_press(Message::Shortcut(ShortcutMsg::CaptureStart(idx)))
                .padding([3, 6])
                .width(Length::Fixed(KEY_WIDTH))
                .style(button::danger)
        } else {
            button(text(key_label).size(13).style(muted_style))
                .on_press(Message::Shortcut(ShortcutMsg::CaptureStart(idx)))
                .padding([3, 6])
                .width(Length::Fixed(KEY_WIDTH))
                .style(button::secondary)
        };
        let unknown_command = !command.is_empty() && unknown_commands.contains(command.trim());
        let command_box = text_input(t!("command").as_ref(), command)
            .id(command_input_id(idx))
            .on_input(move |value| Message::Shortcut(ShortcutMsg::EditorInput {
                idx,
                field: ShortcutField::Command,
                value,
            }))
            .size(13)
            .padding([3, 6])
            .width(Length::Fill);
        // An unrunnable command turns the whole field red, mirroring the
        // duplicate key cell.
        let command_box = if unknown_command {
            command_box.style(danger_input_style)
        } else {
            command_box
        };
        // The suggestion list floats under the box, so it moves no row and
        // needs no room in the window. Every row carries the (closed) list:
        // the box keeps its place in the widget tree, and with it its focus
        // and caret, when its list opens.
        let offered: &[String] = if suggest_row == Some(idx) {
            suggestions
        } else {
            &[]
        };
        let options = offered
            .iter()
            .map(|name| {
                crate::ui::kit::dropdown_option(
                    name.clone(),
                    name.clone(),
                    Message::Shortcut(ShortcutMsg::EditorSuggestionPick {
                        idx,
                        command: name.clone(),
                    }),
                    false,
                )
            })
            .collect();
        let command_box = crate::ui::kit::dropdown(
            command_box.into(),
            crate::ui::dropdown_list::DropdownList::new(options)
                .query(command.clone())
                // No row is marked until an arrow key marks one: Enter alone
                // must leave the typed text as it is.
                .select_first_by_default(false)
                .on_escape(Message::Shortcut(ShortcutMsg::EditorSuggestionDismiss)),
            crate::ui::kit::dropdown_width(
                offered.iter().map(String::as_str),
                SUGGESTION_LIST_MIN_WIDTH,
            ),
            Message::Shortcut(ShortcutMsg::EditorSuggestionDismiss),
            !offered.is_empty(),
        );
        // Draft rows get a check (finish the addition, without applying) and
        // a cancel ✕; committed rows get the trash bin.
        let remove = if pending_add && idx == 0 {
            // Done is only clickable for a valid row: key and command filled,
            // key not already used, command actually runnable.
            let done_ok = !key.is_empty()
                && !command.is_empty()
                && !duplicate
                && !unknown_commands.contains(command.trim());
            row![
                button(crate::ui::icons::themed_success_text(
                    crate::ui::icons::CHECK,
                    12.0,
                ))
                .on_press_maybe(done_ok.then_some(Message::Shortcut(ShortcutMsg::EditorDraftAccept)))
                .padding([2, 6])
                .style(button::success),
                button(crate::ui::icons::themed_danger_text(
                    crate::ui::icons::CLOSE,
                    12.0,
                ))
                .on_press(Message::Shortcut(ShortcutMsg::CaptureCancel))
                .padding([2, 6])
                .style(button::danger),
            ]
            .spacing(4)
            .align_y(iced::Center)
        } else {
            // The grey trash of the Customize lists, not a red button.
            row![crate::ui::kit::tool_button(
                crate::ui::kit::tool_icon(crate::ui::icons::TRASH),
                t!("Remove"),
                Some(Message::Shortcut(ShortcutMsg::EditorRemove(idx))),
                false,
            )]
            .align_y(iced::Center)
        };
        list = list.push(
            row![
                key_box,
                command_box,
                // Right-aligned: a lone trash sits by the scroll bar, not
                // in the middle of the column sized for check + cancel.
                container(remove)
                    .width(Length::Fixed(if pending_add && idx == 0 {
                        ACTIONS_WIDTH
                    } else {
                        km::TOOL_H
                    }))
                    .align_x(iced::alignment::Horizontal::Right)
            ]
                .spacing(8)
                .align_y(iced::Center),
        );
    }

    // While a draft row is pending, the add button doubles as the visible
    // cancel affordance (Esc works too).
    let add = if pending_add {
        button(text(t!("Cancel add (Esc)")).size(12))
            .on_press(Message::Shortcut(ShortcutMsg::CaptureCancel))
            .padding([6, 18])
            .style(button::danger)
    } else {
        dialog_button(format!("+ {}", t!("Add")), Message::Shortcut(ShortcutMsg::EditorAdd), false)
    };
    let toolbar = row![
        // Framed like the Command cells below, so it reads as an edit box
        // on the dialog's fill.
        crate::ui::kit::search_field(
            t!("Search…").as_ref(),
            filter,
            |v0| Message::Shortcut(ShortcutMsg::EditorFilter(v0))
        )
        .style(text_input::default),
        add,
    ]
    .spacing(8)
    .align_y(iced::Center);

    // The framed list keeps its height whatever the filter leaves in it, so
    // typing in the search box never moves the buttons below.
    let body: Element<'a, Message> = if shown_empty {
        empty_note(crate::tf!("No shortcut matches \"{}\"", filter).into_owned())
    } else {
        crate::ui::kit::scroll_area(list)
    };
    let fill = sizing.height == Length::Fill;
    let well = container(column![head, hdivider(Length::Fill), body])
        .width(Length::Fill)
        .height(if fill {
            Length::Fill
        } else {
            Length::Fixed(LIST_HEIGHT)
        })
        .padding(1)
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(chrome::surface(theme))),
            border: Border {
                color: chrome::border(theme),
                width: 1.0,
                radius: 3.0.into(),
            },
            ..Default::default()
        });

    // Persistent duplicate warning: shown until every conflicting key is
    // resolved (re-captured, changed, or a row removed). It sits right under
    // the list.
    let mut conflict_banner = column![].spacing(2);
    for (key, command) in duplicate_conflicts {
        conflict_banner = conflict_banner.push(
            text(crate::tf!(
                "Shortcut already used for command: {} → {}",
                key,
                command
            ))
            .size(12)
            .style(danger_text_style),
        );
    }
    for command in unknown_commands {
        conflict_banner = conflict_banner.push(
            text(crate::tf!("Unknown command: {}", command))
                .size(12)
                .style(danger_text_style),
        );
    }

    // Reset asks for confirmation in place: the left group becomes the
    // question with Yes / No, and the Apply buttons step aside.
    let footer: Element<'a, Message> = if reset_confirm {
        row![
            text(t!(
                "Are you sure you want to reset? You will lose all your current shortcuts!"
            ))
            .size(12)
            .style(danger_text_style),
            button(
                text(t!("Yes, reset"))
                    .size(12)
                    .wrapping(iced::widget::text::Wrapping::None)
            )
            .on_press(Message::Shortcut(ShortcutMsg::EditorResetConfirm))
            .padding([6, 18])
            .style(button::danger),
            dialog_button(
                t!("No"),
                crate::ui::style::form::on_escape_first(Message::Shortcut(
                    ShortcutMsg::EditorResetDeny
                )),
                false
            ),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    } else {
        row![
            text(format!("{}: {}", t!("Number of shortcuts"), rows.len()))
                .size(12)
                .wrapping(iced::widget::text::Wrapping::None)
                .style(muted_style),
            dialog_button(
                t!("Reset to default"),
                Message::Shortcut(ShortcutMsg::EditorResetAsk),
                false
            ),
            dialog_button(t!("Export..."), Message::ShortcutsPanel(ShortcutsPanelMsg::KeyListExport(false)), false),
            // Import is greyed out while a draft row is pending.
            dialog_button(t!("Import..."), Message::Shortcut(ShortcutMsg::EditorImport), false)
                .on_press_maybe((!pending_add).then_some(Message::Shortcut(ShortcutMsg::EditorImport))),
            Space::new().width(Length::Fill),
            dialog_button(t!("Apply"), Message::Shortcut(ShortcutMsg::EditorApply), false),
            dialog_button(t!("Apply & Exit"), Message::Shortcut(ShortcutMsg::EditorApplyExit), true),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    };

    let content = container(
        column![
            title,
            hint,
            toolbar,
            well,
            conflict_banner,
            hdivider(Length::Fill),
            footer,
        ]
        .spacing(12)
        .width(Length::Fill)
        .height(if fill { Length::Fill } else { Length::Shrink }),
    )
    .padding(16)
    .width(if sizing.width == Length::Fill {
        Length::Fill
    } else {
        Length::Fixed(SHORTCUTS_WIDTH)
    })
    .height(if fill { Length::Fill } else { Length::Shrink })
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.base.color)),
        ..Default::default()
    });

    // Unsaved-changes guard: closing with un-applied rows stacks a dimmed
    // shield and a confirmation panel on top of the editor.
    if !close_confirm {
        return content.into();
    }
    let shield = iced::widget::mouse_area(
        container(Space::new())
            .width(Length::Fill)
            .height(Length::Fill)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(
                    theme.palette().background.strongest.color.scale_alpha(0.55),
                )),
                ..Default::default()
            }),
    )
    .on_press(Message::Shortcut(ShortcutMsg::EditorCloseKeep))
    .interaction(iced::mouse::Interaction::Idle);
    let panel = container(
        column![
            text(t!("Unsaved changes will be discarded.")).size(14),
            Space::new().height(10),
            row![
                button(text(t!("Discard & close")).size(12))
                    .on_press(Message::Shortcut(ShortcutMsg::EditorCloseDiscard))
                    .padding([4, 12])
                    .style(button::danger),
                button(text(t!("Keep editing")).size(12))
                    .on_press(crate::ui::style::form::on_enter(Message::Shortcut(
                        ShortcutMsg::EditorCloseKeep
                    )))
                    .padding([4, 12])
                    .style(button::secondary),
            ]
            .spacing(8),
        ]
        .spacing(4),
    )
    .padding(16)
    .width(Length::Fixed(320.0))
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(theme.palette().background.base.color)),
        border: iced::Border {
            color: theme.palette().background.neutral.color,
            width: 1.0,
            radius: 6.0.into(),
        },
        ..Default::default()
    });
    let centered = container(panel)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(iced::alignment::Horizontal::Center)
        .align_y(iced::alignment::Vertical::Center);
    iced::widget::stack![content, iced::widget::opaque(shield), centered].into()
}

/// What the Keyboard shortcuts page of Customize User Interface shows: the
/// editor's working rows and what the application found out about them.
pub struct KeysView<'a> {
    pub rows: &'a [(String, String)],
    pub filter: &'a str,
    pub capture_row: Option<usize>,
    pub suggest_row: Option<usize>,
    pub suggestions: Vec<String>,
    pub pending_add: bool,
    pub reset_confirm: bool,
    pub duplicate_keys: rustc_hash::FxHashSet<String>,
    pub duplicate_conflicts: Vec<(String, String)>,
    pub unknown_commands: rustc_hash::FxHashSet<String>,
    /// The row the user picked (for Remove).
    pub selected: Option<usize>,
    /// The rows differ from the shortcuts in use.
    pub dirty: bool,
}

/// The shares of the page's width its Key, Command and Does columns take, so
/// a wider window spreads the table instead of leaving it on the left.
const PAGE_COLUMNS: [Length; 3] = [
    Length::FillPortion(4),
    Length::FillPortion(5),
    Length::FillPortion(6),
];

/// Width of the list of commands offered under a row.
const PAGE_SUGGESTIONS: f32 = 440.0;

/// The id of the page's list, to scroll it to the row an arrow key reaches.
pub const PAGE_LIST_ID: &str = "shortcuts-page-list";

/// The Keyboard shortcuts page: a search, the keys as caps with their
/// command and what it does, and the editor's buttons under the list.
/// `does` tells what a command does; `select` picks a row; `on_scroll` takes
/// where the list is scrolled.
pub fn page<'a>(
    view: &KeysView<'a>,
    does: &dyn Fn(&str) -> String,
    select: impl Fn(usize) -> Message,
    on_scroll: impl Fn(iced::widget::scrollable::Viewport) -> Message + 'a,
) -> Element<'a, Message> {
    use crate::ui::style::panel_look as pl;
    let sm = Message::Shortcut;
    let head = row![
        container(pl::label(crate::tr!("ribbon-customize", "key"))).width(PAGE_COLUMNS[0]),
        container(pl::label(crate::tr!("ribbon-customize", "command"))).width(PAGE_COLUMNS[1]),
        container(pl::label(crate::tr!("ribbon-customize", "does"))).width(PAGE_COLUMNS[2]),
    ]
    // The rows' insets, and on the right the room of their scroll bar.
    .padding(iced::Padding {
        left: 14.0,
        right: 26.0,
        ..iced::Padding::ZERO
    });

    let shown = visible_rows(view.rows, view.filter, view.pending_add);
    let list: Element<'a, Message> = if shown.is_empty() && !view.rows.is_empty() {
        pl::empty(crate::tf!("No shortcut matches \"{}\"", view.filter).into_owned())
    } else {
        let mut list = column![].spacing(2);
        for idx in shown {
            let (key, command) = &view.rows[idx];
            let armed = view.capture_row == Some(idx);
            let duplicate = !key.is_empty() && view.duplicate_keys.contains(key.as_str());
            let caps: Element<'a, Message> = if armed {
                text(t!("Press a key combination...").into_owned())
                    .size(12)
                    .color(pl::ACCENT())
                    .into()
            } else if key.is_empty() {
                text(t!("Click, then press keys...").into_owned())
                    .size(12)
                    .color(pl::FAINT())
                    .into()
            } else {
                pl::keycaps(key)
            };
            // The caps are the button that arms the capture; clicking an
            // armed one cancels it.
            let key_cell = button(caps)
                .padding(0)
                .on_press(sm(if armed {
                    ShortcutMsg::CaptureClear
                } else {
                    ShortcutMsg::CaptureStart(idx)
                }))
                .style(move |_: &Theme, _status| button::Style {
                    background: None,
                    text_color: if duplicate { pl::DANGER() } else { pl::TEXT() },
                    border: Border {
                        color: if duplicate {
                            pl::DANGER()
                        } else {
                            iced::Color::TRANSPARENT
                        },
                        width: if duplicate { 1.0 } else { 0.0 },
                        radius: 4.0.into(),
                    },
                    ..Default::default()
                });
            let unknown = !command.is_empty() && view.unknown_commands.contains(command.trim());
            // The command reads as plain text until it is clicked into.
            let command_box = text_input(t!("command").as_ref(), command)
                .id(command_input_id(idx))
                .on_input(move |value| {
                    Message::Shortcut(ShortcutMsg::EditorInput {
                        idx,
                        field: ShortcutField::Command,
                        value,
                    })
                })
                .size(13)
                .padding(0)
                .width(Length::Fill)
                .style(move |theme: &Theme, status| {
                    let mut style = pl::input_style(theme, status);
                    let focused = matches!(status, text_input::Status::Focused { .. });
                    style.border.width = 0.0;
                    style.background = Background::Color(iced::Color::TRANSPARENT);
                    if unknown {
                        style.value = pl::DANGER();
                    } else if focused {
                        style.value = pl::ACCENT();
                    }
                    style
                });
            let draft = view.pending_add && idx == 0;
            // The draft's buttons sit inside the last column: its row keeps
            // the columns of the others.
            let mut last = row![
                container(text(does(command)).size(13).color(pl::MUTED()))
                    .width(Length::Fill)
                    .clip(true),
            ]
            .width(PAGE_COLUMNS[2])
            .align_y(iced::Center);
            if draft {
                let done_ok = !key.is_empty() && !command.is_empty() && !duplicate && !unknown;
                last = last
                    .push(pl::icon_button(
                        pl::art::CHECK,
                        t!("Done").into_owned(),
                        done_ok.then_some(sm(ShortcutMsg::EditorDraftAccept)),
                    ))
                    .push(pl::icon_button(
                        pl::art::CLOSE,
                        t!("Cancel").into_owned(),
                        Some(sm(ShortcutMsg::CaptureCancel)),
                    ));
            }
            let cells = row![
                container(key_cell).width(PAGE_COLUMNS[0]).clip(true),
                container(command_box)
                    .width(PAGE_COLUMNS[1])
                    .padding(iced::Padding::ZERO.right(12)),
                last,
            ]
            .align_y(iced::Center);
            let picked = view.selected == Some(idx) || draft;
            list = list.push(
                button(cells)
                    .width(Length::Fill)
                    .padding([6, 10])
                    .on_press(select(idx))
                    .style(move |_, st| pl::row_style(picked, st)),
            );
            if view.suggest_row == Some(idx) && !view.suggestions.is_empty() {
                let offered = view.suggestions.iter().take(6).fold(
                    column![].spacing(1),
                    |col, name| {
                        col.push(pl::list_item(
                            None,
                            name.clone(),
                            None,
                            Some(does(name)),
                            false,
                            sm(ShortcutMsg::EditorSuggestionPick {
                                idx,
                                command: name.clone(),
                            }),
                        ))
                    },
                );
                list = list.push(
                    container(offered)
                        .padding(4)
                        .width(Length::Fixed(PAGE_SUGGESTIONS))
                        .style(pl::well_style),
                );
            }
        }
        pl::list_well_id(list, PAGE_LIST_ID, on_scroll)
    };

    let mut problems = column![].spacing(2);
    for (key, command) in &view.duplicate_conflicts {
        problems = problems.push(
            text(crate::tf!("Shortcut already used for command: {} → {}", key, command))
                .size(12)
                .color(pl::DANGER()),
        );
    }
    for command in &view.unknown_commands {
        problems = problems.push(
            text(crate::tf!("Unknown command: {}", command))
                .size(12)
                .color(pl::DANGER()),
        );
    }

    let picked = view
        .selected
        .filter(|idx| *idx < view.rows.len() && !view.pending_add);
    let tools = row![
        pl::tool_button(
            pl::art::PLUS,
            crate::tr!("ribbon-customize", "new"),
            (!view.pending_add).then_some(sm(ShortcutMsg::EditorAdd)),
            false,
        ),
        pl::tool_button(
            pl::art::TRASH,
            crate::tr!("ribbon-customize", "remove"),
            picked.map(|idx| sm(ShortcutMsg::EditorRemove(idx))),
            true,
        ),
        Space::new().width(Length::Fill),
        pl::tool_button(
            pl::art::ROTATE,
            t!("Reset to default").into_owned(),
            Some(sm(ShortcutMsg::EditorResetAsk)),
            false,
        ),
    ]
    .spacing(4)
    .align_y(iced::Center);

    column![
        pl::search(
            &crate::tr!("ribbon-customize", "keys-search"),
            view.filter,
            move |typed| Message::Shortcut(ShortcutMsg::EditorFilter(typed)),
        ),
        head,
        list,
        problems,
        tools,
    ]
    .spacing(10)
    .height(Length::Fill)
    .into()
}

/// The "Reset to default" question of the page, while it is asked.
pub fn reset_popup<'a>(view: &KeysView<'a>) -> Option<Element<'a, Message>> {
    use crate::ui::style::panel_look as pl;
    view.reset_confirm.then(|| {
        pl::confirm(
            pl::art::ROTATE,
            t!("Reset to default").into_owned(),
            crate::tr!("ribbon-customize", "keys-reset-ask"),
            t!("Cancel").into_owned(),
            (
                t!("Cancel").into_owned(),
                Message::Shortcut(ShortcutMsg::EditorResetDeny),
            ),
            (
                t!("Reset").into_owned(),
                Message::Shortcut(ShortcutMsg::EditorResetConfirm),
            ),
        )
    })
}

#[derive(Debug, Clone)]
pub enum ShortcutMsg {
    EditorInput {
        idx: usize,
        field: ShortcutField,
        value: String,
    },
    /// A row of a Command box's suggestion list was picked: the command
    /// replaces the typed text of row `idx`.
    EditorSuggestionPick {
        idx: usize,
        command: String,
    },
    /// Close the suggestion list (Esc, or a click outside it).
    EditorSuggestionDismiss,
    EditorFilter(String),
    EditorAdd,
    EditorRemove(usize),
    EditorApply,
    /// Apply the working rows and close the dialog.
    EditorApplyExit,
    /// The check button on a draft row: finish the addition without applying.
    EditorDraftAccept,
    /// Pick an xlsx/csv/txt shortcut file and merge it into the editor rows.
    EditorImport,
    /// The picked file's bytes, or the read error (none when cancelled).
    EditorImported(Option<Result<Vec<u8>, String>>),
    /// Show the "Reset to default" confirmation.
    EditorResetAsk,
    /// Reset bindings and rows to the shipped defaults.
    EditorResetConfirm,
    /// Hide the reset confirmation without resetting.
    EditorResetDeny,
    /// Discard un-applied rows and close the editor.
    EditorCloseDiscard,
    /// Keep editing: hide the discard confirmation.
    EditorCloseKeep,
    /// The user clicked a row's Key cell: arm capture for that row.
    CaptureStart(usize),
    /// A key combination was pressed while a row's Key cell was armed.
    CaptureKey(String),
    /// Disarm capture without filling the row.
    CaptureClear,
    /// Cancel capture (Esc): also discards an unfinished draft row.
    CaptureCancel,
    /// Canonical key emitted by the global keyboard subscription.
    Pressed(String),
}

/// Canonical form used by the editor, command interface, config and key event
/// resolver. Modifier order is stable so equivalent user input shares one row.
pub fn normalize_key(value: &str) -> String {
    let mut ctrl = false;
    let mut cmd = false;
    let mut alt = false;
    let mut shift = false;
    let mut key = String::new();

    for part in value
        .split('+')
        .map(str::trim)
        .filter(|part| !part.is_empty())
    {
        match part.to_uppercase().as_str() {
            "CTRL" | "CONTROL" => ctrl = true,
            "CMD" | "COMMAND" | "META" | "SUPER" => cmd = true,
            "ALT" | "OPTION" => alt = true,
            "SHIFT" => shift = true,
            "ESC" => key = "ESCAPE".to_string(),
            "RETURN" => key = "ENTER".to_string(),
            "ARROWUP" => key = "UP".to_string(),
            "ARROWDOWN" => key = "DOWN".to_string(),
            "ARROWLEFT" => key = "LEFT".to_string(),
            "ARROWRIGHT" => key = "RIGHT".to_string(),
            other => key = other.to_string(),
        }
    }

    let mut parts = Vec::with_capacity(5);
    if ctrl {
        parts.push("CTRL");
    }
    if cmd {
        parts.push("CMD");
    }
    if alt {
        parts.push("ALT");
    }
    if shift {
        parts.push("SHIFT");
    }
    if !key.is_empty() {
        parts.push(&key);
    }
    parts.join("+")
}


/// The keyboard shortcut editor.
#[derive(Debug, Clone, Default)]
pub struct ShortcutEditor {
    // ── Keyboard Shortcut Editor ──────────────────────────────────────────
    /// Complete editable key → command/action table.
    pub shortcut_bindings: rustc_hash::FxHashMap<String, String>,
    /// Working rows shown by the shortcut editor until Apply is pressed.
    pub shortcut_editor_rows: Vec<(String, String)>,
    /// Search text of the shortcut editor; filters the displayed rows only.
    pub shortcut_filter: String,
    /// Row whose Key cell is armed for capture: the next key combination
    /// pressed anywhere fills that row's key. While set, the keyboard
    /// subscription swallows every key so captured shortcuts do not run in
    /// the drawing.
    pub shortcut_capture_row: Option<usize>,
    /// True while a freshly added (top) row is an unfinished draft: it exists
    /// only until its key and command are filled (success) or it is cancelled
    /// (Esc / ✕ / dialog close), so the list never keeps an empty row.
    pub shortcut_pending_add: bool,
    /// The row whose Command box offers its suggestion list, with the text
    /// the list was opened for. Typing in a Command box sets it; the list
    /// shows only while that row still holds that text, so a row that moved
    /// or changed in any other way never shows a stale list.
    pub shortcut_suggest: Option<(usize, String)>,
    /// True while the "Reset to default" confirmation is showing.
    pub shortcut_reset_confirm: bool,
    /// True while the "unsaved changes will be discarded" confirmation
    /// overlays the editor: the user tried to close with un-applied rows.
    pub shortcut_close_confirm: bool,
}


/// What a shortcut editor message asks of the application around it.
#[derive(Debug, Clone)]
pub enum ShortcutEffect {
    None,
    /// Focus row `idx`'s Command box with the caret at its end.
    FocusCommand(usize),
    /// Close the editor without applying.
    Close,
    /// Commit the rows to the bindings; `close` also closes the editor.
    Apply { close: bool },
    /// Finish the draft row.
    FinishDraft,
    /// Pick a file to import.
    PickImport,
    /// The picked file's bytes, or why they could not be read.
    Imported(Option<Result<Vec<u8>, String>>),
    /// Put the default bindings back.
    ResetToDefaults,
    /// A key combination pressed outside the editor: run its binding.
    Pressed(String),
}

impl ShortcutEditor {
    /// Apply `msg` to the editor's rows, capture and confirmations; returns
    /// what the application has to do around them.
    pub fn update(&mut self, msg: ShortcutMsg) -> ShortcutEffect {
        match msg {
            ShortcutMsg::EditorFilter(value) => {
                self.shortcut_filter = value;
                ShortcutEffect::None
            }
            ShortcutMsg::EditorCloseDiscard => {
                self.shortcut_close_confirm = false;
                ShortcutEffect::Close
            }
            ShortcutMsg::EditorCloseKeep => {
                self.shortcut_close_confirm = false;
                ShortcutEffect::None
            }
            ShortcutMsg::EditorInput { idx, field, value } => {
                if let Some(row) = self.shortcut_editor_rows.get_mut(idx) {
                    match field {
                        ShortcutField::Key => row.0 = value.to_uppercase(),
                        ShortcutField::Command => {
                            row.1 = value.to_uppercase();
                            // Typing opens this row's suggestion list.
                            self.shortcut_suggest = Some((idx, row.1.clone()));
                        }
                    }
                }
                // Typing never finishes the addition — only the draft row's
                // check button does, so no half-visible "ghost" row appears.
                ShortcutEffect::None
            }
            ShortcutMsg::EditorSuggestionPick { idx, command } => {
                if let Some(row) = self.shortcut_editor_rows.get_mut(idx) {
                    row.1 = command;
                }
                self.shortcut_suggest = None;
                ShortcutEffect::FocusCommand(idx)
            }
            ShortcutMsg::EditorSuggestionDismiss => {
                self.shortcut_suggest = None;
                ShortcutEffect::None
            }
            ShortcutMsg::EditorAdd => {
                self.shortcut_suggest = None;
                if !self.shortcut_pending_add {
                    // The draft row goes to the top of the list so it is
                    // visible without scrolling.
                    self.shortcut_editor_rows.insert(0, (String::new(), String::new()));
                    self.shortcut_pending_add = true;
                }
                // Its Key cell is armed (again, for a draft already there).
                self.shortcut_capture_row = Some(0);
                ShortcutEffect::None
            }
            ShortcutMsg::CaptureStart(idx) => {
                // Clicking the armed cell again cancels capture.
                self.shortcut_capture_row = match self.shortcut_capture_row {
                    Some(armed) if armed == idx => None,
                    _ => Some(idx),
                };
                ShortcutEffect::None
            }
            ShortcutMsg::CaptureKey(raw) => {
                if let Some(idx) = self.shortcut_capture_row.take() {
                    let key = normalize_key(&raw);
                    if let Some(row) = self.shortcut_editor_rows.get_mut(idx).filter(|_| !key.is_empty()) {
                        row.0 = key;
                    }
                }
                ShortcutEffect::None
            }
            ShortcutMsg::CaptureClear => {
                self.shortcut_capture_row = None;
                ShortcutEffect::None
            }
            ShortcutMsg::CaptureCancel => {
                // Esc backs out of capture and abandons an unfinished draft.
                self.shortcut_capture_row = None;
                self.shortcut_suggest = None;
                if self.shortcut_pending_add {
                    self.shortcut_editor_rows.remove(0);
                    self.shortcut_pending_add = false;
                }
                ShortcutEffect::None
            }
            ShortcutMsg::EditorRemove(idx) => {
                self.shortcut_suggest = None;
                if idx < self.shortcut_editor_rows.len() {
                    self.shortcut_editor_rows.remove(idx);
                }
                if idx == 0 {
                    // Removing the draft row is the ✕ cancel path.
                    self.shortcut_pending_add = false;
                }
                // Armed indices shift when a row above them disappears.
                self.shortcut_capture_row = match self.shortcut_capture_row {
                    Some(armed) if armed == idx => None,
                    Some(armed) if armed > idx => Some(armed - 1),
                    other => other,
                };
                ShortcutEffect::None
            }
            ShortcutMsg::EditorApply => ShortcutEffect::Apply { close: false },
            ShortcutMsg::EditorApplyExit => ShortcutEffect::Apply { close: true },
            ShortcutMsg::EditorDraftAccept => ShortcutEffect::FinishDraft,
            ShortcutMsg::EditorImport => ShortcutEffect::PickImport,
            ShortcutMsg::EditorImported(result) => ShortcutEffect::Imported(result),
            ShortcutMsg::EditorResetAsk => {
                self.shortcut_reset_confirm = true;
                ShortcutEffect::None
            }
            ShortcutMsg::EditorResetDeny => {
                self.shortcut_reset_confirm = false;
                ShortcutEffect::None
            }
            ShortcutMsg::EditorResetConfirm => ShortcutEffect::ResetToDefaults,
            ShortcutMsg::Pressed(key) => ShortcutEffect::Pressed(key),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::visible_rows;

    fn rows() -> Vec<(String, String)> {
        vec![
            ("CTRL+D".to_owned(), "DIST".to_owned()),
            ("CTRL+SHIFT+L".to_owned(), "LAYER".to_owned()),
            ("F3".to_owned(), "OSNAP".to_owned()),
        ]
    }

    #[test]
    fn empty_query_keeps_all_rows() {
        assert_eq!(visible_rows(&rows(), "", false), vec![0, 1, 2]);
        assert_eq!(visible_rows(&rows(), "  ", false), vec![0, 1, 2]);
    }

    #[test]
    fn query_matches_command_name_case_insensitive() {
        assert_eq!(visible_rows(&rows(), "layer", false), vec![1]);
        assert_eq!(visible_rows(&rows(), "OSN", false), vec![2]);
    }

    #[test]
    fn query_matches_key_text() {
        assert_eq!(visible_rows(&rows(), "ctrl", false), vec![0, 1]);
        assert_eq!(visible_rows(&rows(), "f3", false), vec![2]);
    }

    #[test]
    fn query_matching_nothing_shows_no_rows() {
        assert!(visible_rows(&rows(), "zzz", false).is_empty());
    }

    #[test]
    fn draft_row_stays_visible_and_indices_stay_original() {
        let mut r = rows();
        r.insert(0, (String::new(), String::new()));
        assert_eq!(visible_rows(&r, "osnap", true), vec![0, 3]);
        assert_eq!(visible_rows(&r, "osnap", false), vec![3]);
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    /// A row's Command box reaches the delete icon: it ends where the
    /// actions column starts, less the row spacing.
    #[test]
    fn the_command_box_fills_to_the_delete_icon() {
        let rows = vec![("F2".to_owned(), "CIRCLE".to_owned())];
        let none = rustc_hash::FxHashSet::default();
        let view = view_window(
            &rows,
            "",
            None,
            None,
            &[],
            false,
            false,
            &none,
            &[],
            &none,
            false,
            crate::ui::modal::ModalSizing::FILL,
        );
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(1600.0, 900.0),
            view,
        );
        let command = ui
            .find(command_input_id(0))
            .expect("the Command box")
            .bounds();
        let add = ui.find("+ Add").expect("the Add button").bounds();
        let gap = (add.x + add.width) - (command.x + command.width);
        // The trash is TOOL_H wide, the row spacing 8 and the scroll bar's
        // inset 8: more than that is a Command box that stops short.
        assert!(
            gap <= km::TOOL_H + 16.0,
            "the Command box ends {gap} px before the right edge ({command:?}, {add:?})"
        );
    }

    /// The page's columns grow with the window, the titles stay over them,
    /// and a draft row keeps the columns of the others.
    #[test]
    fn the_page_spreads_its_columns_over_the_width() {
        let _guard = crate::ui::headless_ui_lock();
        let rows = vec![
            ("CTRL+8".to_owned(), "LINE".to_owned()),
            ("CTRL+9".to_owned(), "COMMANDLINETOGGLE".to_owned()),
        ];
        let columns = |width: f32| {
            let view = KeysView {
                rows: &rows,
                filter: "",
                capture_row: None,
                suggest_row: None,
                suggestions: Vec::new(),
                pending_add: true,
                reset_confirm: false,
                duplicate_keys: Default::default(),
                duplicate_conflicts: Vec::new(),
                unknown_commands: Default::default(),
                selected: None,
                dirty: false,
            };
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(width, 600.0),
                page(
                    &view,
                    &|command| format!("does {command}"),
                    |_| Message::Noop,
                    |_| Message::Noop,
                ),
            );
            let title = ui
                .find(crate::tr!("ribbon-customize", "command").as_str())
                .expect("the Command title")
                .bounds();
            let does = ui
                .find("does COMMANDLINETOGGLE")
                .expect("the last column")
                .bounds();
            let boxes = [0, 1].map(|idx| {
                ui.find(command_input_id(idx))
                    .expect("the Command box")
                    .bounds()
            });
            for command in boxes {
                assert!((command.x - title.x).abs() < 1.0, "{title:?} {command:?}");
                assert!(command.x + command.width < does.x);
            }
            assert!((boxes[0].width - boxes[1].width).abs() < 1.0);
            (boxes[1], does.x)
        };
        let (narrow, narrow_does) = columns(700.0);
        let (wide, wide_does) = columns(1400.0);
        assert!(wide.x > 1.8 * narrow.x, "{narrow:?} {wide:?}");
        assert!(wide.width > 1.8 * narrow.width, "{narrow:?} {wide:?}");
        assert!(wide_does > 1.8 * narrow_does);
    }
}
