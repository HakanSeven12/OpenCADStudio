//! Command-alias editor — an in-canvas modal (Plan B) for adding, remapping and
//! removing command-line aliases (the `ocad.pgp` table). Opened by ALIASEDIT.
//! Rows are `(alias, command)`; edits are buffered in `alias_editor_rows` and
//! committed to the alias table on Apply. Mirrors the shortcut editor:
//! transient draft row with explicit accept, duplicate/unknown validation,
//! reset-to-defaults with confirmation, apply-and-exit, alias count, and an
//! unsaved-changes guard on close.

use crate::ui::message::Message;
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::editor_table::{EDITOR_TABLE_GUTTER, danger_input_style, danger_text_style};
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Background, Element, Length, Theme};
use crate::ui::messages::ShortcutsPanelMsg;

/// Which column of an alias row a text edit targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AliasField {
    #[default]
    Alias,
    Command,
}

/// Build the alias editor content. `rows` is the live working buffer.
/// The search box, focused when the editor opens.
pub const SEARCH_ID: &str = "alias-editor-search";

pub fn view_window<'a>(
    rows: &'a [(String, String)],
    filter: &str,
    import_report: &'a str,
    pending_add: bool,
    reset_confirm: bool,
    duplicate_aliases: &rustc_hash::FxHashSet<String>,
    duplicate_conflicts: &[(String, String)],
    unknown_commands: &rustc_hash::FxHashSet<String>,
    close_confirm: bool,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let title = text(t!("Command Aliases")).size(15);
    let hint = text(t!(
        "Click + Add alias, type the alias and command, accept the row, then Apply. Esc cancels the pending row."
    ))
    .size(11)
    .style(muted_style);

    // Right gutter reserved so the scrollbar has its own lane and never sits on
    // top of the row delete (✕) buttons. Applied to both the header and the
    // scrollable rows so the columns stay aligned.
    let gutter = iced::Padding {
        top: 0.0,
        right: EDITOR_TABLE_GUTTER,
        bottom: 0.0,
        left: 0.0,
    };

    let head = container(
        row![
            container(text(t!("Alias")).size(11).style(muted_style)).width(Length::Fixed(120.0)),
            container(text(t!("Command")).size(11).style(muted_style)).width(sizing.width),
            Space::new().width(Length::Fixed(62.0)),
        ]
        .spacing(8),
    )
    .padding(gutter);

    // Filters by alias or command; the draft row always stays.
    let search = row![
        crate::ui::kit::search_field(t!("Search…").as_ref(), filter, |v| Message::Alias(AliasMsg::EditorFilter(v)))
            .id(iced::widget::Id::new(SEARCH_ID))
            .style(text_input::default),
        button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 12.0))
            .on_press_maybe((!filter.is_empty()).then(|| Message::Alias(AliasMsg::EditorFilter(String::new()))))
            .padding([2, 6])
            .style(button::text),
    ]
    .spacing(4)
    .align_y(iced::Center);

    let mut list = column![].spacing(3);
    for idx in super::shortcuts::visible_rows(rows, filter, pending_add) {
        let (alias, cmd) = &rows[idx];
        let alias_key = alias.trim().to_uppercase();
        let duplicate = !alias_key.is_empty() && duplicate_aliases.contains(alias_key.as_str());
        let alias_box = text_input(t!("alias").as_ref(), alias)
            .on_input(move |v| Message::Alias(AliasMsg::EditorInput {
                idx,
                field: AliasField::Alias,
                value: v,
            }))
            .size(13)
            .padding([3, 6])
            .width(Length::Fixed(120.0));
        let alias_box = if duplicate {
            alias_box.style(danger_input_style)
        } else {
            alias_box
        };
        let unknown_command = !cmd.trim().is_empty() && unknown_commands.contains(cmd.trim());
        let cmd_box = text_input(t!("command").as_ref(), cmd)
            .on_input(move |v| Message::Alias(AliasMsg::EditorInput {
                idx,
                field: AliasField::Command,
                value: v,
            }))
            .size(13)
            .padding([3, 6])
            .width(sizing.width);
        let cmd_box = if unknown_command {
            cmd_box.style(danger_input_style)
        } else {
            cmd_box
        };
        // Draft rows get a check (finish the addition, without applying) and
        // a cancel ✕; committed rows get the trash bin.
        let remove = if pending_add && idx == 0 {
            let done_ok = !alias.trim().is_empty()
                && !cmd.trim().is_empty()
                && !duplicate
                && !unknown_commands.contains(cmd.trim());
            row![
                button(crate::ui::icons::themed_success_text(
                    crate::ui::icons::CHECK,
                    12.0,
                ))
                .on_press_maybe(done_ok.then_some(Message::Alias(AliasMsg::EditorDraftAccept)))
                .padding([2, 6])
                .style(button::success),
                button(crate::ui::icons::themed_danger_text(
                    crate::ui::icons::CLOSE,
                    12.0,
                ))
                .on_press(Message::Alias(AliasMsg::EditorDraftCancel))
                .padding([2, 6])
                .style(button::danger),
            ]
            .spacing(4)
            .align_y(iced::Center)
        } else {
            row![
                button(crate::ui::icons::themed_danger_text(
                    crate::ui::icons::TRASH,
                    12.0,
                ))
                .on_press(Message::Alias(AliasMsg::EditorRemove(idx)))
                .padding([2, 6])
                .style(button::danger)
            ]
            .align_y(iced::Center)
        };
        list = list.push(
            row![alias_box, cmd_box, remove]
                .spacing(8)
                .align_y(iced::Center),
        );
    }

    // While a draft row is pending, the add button doubles as the visible
    // cancel affordance (Esc works too).
    let add = if pending_add {
        button(text(t!("Cancel add (Esc)")).size(12))
            .on_press(Message::Alias(AliasMsg::EditorDraftCancel))
            .padding([4, 10])
            .style(button::danger)
    } else {
        button(text(t!("+ Add alias")).size(12))
            .on_press(Message::Alias(AliasMsg::EditorAdd))
            .padding([4, 10])
            .style(button::secondary)
    };
    // The reset confirmation replaces the alias count so the warning
    // gets the whole left side of the bar.
    let stats = if reset_confirm {
        row![Space::new().width(Length::Fixed(0.0))]
    } else {
        row![
            text(format!("{}: {}", t!("Number of aliases"), rows.len()))
                .size(12)
                .style(muted_style)
        ]
    };
    // Reset asks for confirmation in place: the add/reset buttons are
    // replaced by the question with Yes / No.
    let (reset_area, add_area) = if reset_confirm {
        (
            row![
                text(t!(
                    "Are you sure you want to reset? You will lose all your current aliases!"
                ))
                .size(12)
                .style(danger_text_style),
                button(text(t!("Yes, reset")).size(12))
                    .on_press(Message::Alias(AliasMsg::EditorResetConfirm))
                    .padding([4, 10])
                    .style(button::danger),
                button(text(t!("No")).size(12))
                    .on_press(crate::ui::style::form::on_escape_first(Message::Alias(
                        AliasMsg::EditorResetDeny
                    )))
                    .padding([4, 10])
                    .style(button::secondary),
            ]
            .spacing(8)
            .align_y(iced::Center),
            row![Space::new().width(Length::Fixed(0.0))],
        )
    } else {
        (
            row![
                button(text(t!("Reset to default")).size(12))
                    .on_press(Message::Alias(AliasMsg::EditorResetAsk))
                    .padding([4, 10])
                    .style(button::secondary),
                button(text(t!("Export...")).size(12))
                    .on_press(Message::ShortcutsPanel(ShortcutsPanelMsg::KeyListExport(true)))
                    .padding([4, 10])
                    .style(button::secondary),
            ]
            .spacing(8)
            .align_y(iced::Center),
            row![
                add,
                button(text(t!("Import PGP…")).size(12))
                    .on_press_maybe((!pending_add).then_some(Message::Alias(AliasMsg::EditorImport)))
                    .padding([4, 10])
                    .style(button::secondary)
            ]
            .spacing(8),
        )
    };
    // Apply — primary action; commits the rows to ocad.pgp and stays open.
    let apply = button(text(t!("Apply")).size(12))
        .on_press(Message::Alias(AliasMsg::EditorApply))
        .padding([4, 16])
        .style(button::primary);
    // The reset confirmation takes over the whole action bar, and the default
    // button with it: Enter must not apply while the question is open.
    let apply_area = if reset_confirm {
        row![Space::new().width(Length::Fixed(0.0))]
    } else {
        let apply_exit = button(text(t!("Apply & Exit")).size(12))
            .on_press(crate::ui::style::form::on_enter(Message::Alias(
                AliasMsg::EditorApplyExit,
            )))
            .padding([4, 16])
            .style(button::primary);
        row![apply, apply_exit].spacing(8).align_y(iced::Center)
    };

    // Persistent validation warnings: shown until every conflicting alias is
    // resolved (edited or a row removed) and every command is runnable.
    let mut conflict_banner = column![].spacing(2);
    for (alias, command) in duplicate_conflicts {
        conflict_banner = conflict_banner.push(
            text(crate::tf!(
                "Alias already used for command: {} → {}",
                alias,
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

    let content = container(
        column![
            title,
            hint,
            text(import_report).size(11).style(muted_style),
            search,
            head,
            scrollable(container(list).padding(gutter)).height(sizing.height),
            Space::new().height(6),
            scrollable(conflict_banner).height(Length::Fit.max(72)),
            Space::new().height(4),
            row![add_area, reset_area,].spacing(8).align_y(iced::Center),
            row![stats, Space::new().width(Length::Fill), apply_area]
                .spacing(8)
                .align_y(iced::Center),
        ]
        .spacing(6)
        .width(sizing.width)
        .height(sizing.height),
    )
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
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
    .on_press(Message::Alias(AliasMsg::EditorCloseKeep))
    .interaction(iced::mouse::Interaction::Idle);
    let panel = container(
        column![
            text(t!("Unsaved changes will be discarded.")).size(14),
            Space::new().height(10),
            row![
                button(text(t!("Discard & close")).size(12))
                    .on_press(Message::Alias(AliasMsg::EditorCloseDiscard))
                    .padding([4, 12])
                    .style(button::danger),
                button(text(t!("Keep editing")).size(12))
                    .on_press(crate::ui::style::form::on_enter(Message::Alias(
                        AliasMsg::EditorCloseKeep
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

/// The command alias editor: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum AliasMsg {
    // ── Command Alias Editor (ALIASEDIT) ────────────────────────────────
    /// Open the command-alias editor modal, seeding rows from the alias table.
    EditorOpen,
    /// Save the alias table to a PGP file the user picks.
    EditorExport,
    /// Where the table was written, or why not (none when cancelled).
    EditorExported(Option<Result<String, String>>),
    /// Pick an AutoCAD/OpenCAD PGP file, then merge supported aliases for review.
    EditorImport,
    EditorImported(Option<Result<Vec<u8>, String>>),
    /// Search text: shows only the rows whose alias or command contains it.
    EditorFilter(String),
    /// Sort the rows A to Z by this column (a column header was clicked).
    EditorSort(AliasField),
    /// Live edit of the alias or command in row `idx`.
    EditorInput {
        idx: usize,
        field: AliasField,
        value: String,
    },
    /// Append a blank alias row.
    EditorAdd,
    /// Remove alias row `idx`.
    EditorRemove(usize),
    /// Commit the edited rows to the alias table (Apply button); stays open.
    EditorApply,
    /// Apply the working rows and close the dialog.
    EditorApplyExit,
    /// The check button on a draft row: finish the addition without applying.
    EditorDraftAccept,
    /// Cancel a pending draft row (Esc / Cancel add).
    EditorDraftCancel,
    /// Show the "Reset to default" confirmation.
    EditorResetAsk,
    /// Reset aliases to the shipped defaults.
    EditorResetConfirm,
    /// Hide the reset confirmation without resetting.
    EditorResetDeny,
    /// Discard un-applied rows and close the editor.
    EditorCloseDiscard,
    /// Keep editing: hide the discard confirmation.
    EditorCloseKeep,
}

/// The command alias editor.
#[derive(Debug, Clone, Default)]
pub struct AliasEditor {
    /// Working buffer for the ALIASEDIT modal: `(alias, command)` rows being
    /// edited. Seeded from `command_aliases` on open, committed back on close.
    pub alias_editor_rows: Vec<(String, String)>,
    /// True while a freshly added (top) row is an unfinished draft: it exists
    /// only until its alias and command are filled (accept) or it is cancelled
    /// (Esc / ✕ / dialog close), so the list never keeps an empty row.
    /// Mirrors `shortcut_pending_add`.
    pub alias_pending_add: bool,
    /// True while the "Reset to default" confirmation is showing.
    pub alias_reset_confirm: bool,
    /// True while the "unsaved changes will be discarded" confirmation
    /// overlays the editor: the user tried to close with un-applied rows.
    pub alias_close_confirm: bool,
    /// Summary of the most recent PGP import; never activates the working rows.
    pub alias_import_report: String,
    /// Search text; filters the displayed rows only.
    pub alias_filter: String,
    /// The column the rows are sorted by, A to Z.
    pub alias_sort: AliasField,
}


/// What an alias editor message asks of the application around the editor.
#[derive(Debug, Clone)]
pub enum AliasEffect {
    None,
    /// Seed the rows from the alias table and show the editor.
    Open,
    /// Pick a PGP or Excel file to import.
    PickImport,
    /// Pick a file and write the alias table to it.
    Export,
    /// The export finished: the path, or why it failed.
    Exported(Option<Result<String, String>>),
    /// The picked file's bytes, or why they could not be read.
    Imported(Option<Result<Vec<u8>, String>>),
    /// Finish the draft row.
    FinishDraft,
    /// Commit the rows to the alias table; `close` also closes the editor.
    Apply { close: bool },
    /// Put the default aliases back.
    ResetToDefaults,
    /// Close the editor without applying.
    Close,
}

impl AliasEditor {
    /// Sort the rows A to Z by `alias_sort`, the other column breaking ties.
    /// A draft row stays on top.
    pub fn sort_rows(&mut self) {
        let skip = usize::from(self.alias_pending_add).min(self.alias_editor_rows.len());
        let by_command = self.alias_sort == AliasField::Command;
        self.alias_editor_rows[skip..].sort_by(|a, b| {
            if by_command {
                (&a.1, &a.0).cmp(&(&b.1, &b.0))
            } else {
                a.cmp(b)
            }
        });
    }

    /// Apply `msg` to the editor's working rows and confirmations; returns
    /// what the application has to do around them.
    pub fn update(&mut self, msg: AliasMsg) -> AliasEffect {
        match msg {
            AliasMsg::EditorOpen => AliasEffect::Open,
            AliasMsg::EditorExport => AliasEffect::Export,
            AliasMsg::EditorExported(result) => AliasEffect::Exported(result),
            AliasMsg::EditorInput { idx, field, value } => {
                // Aliases and commands are stored uppercase; uppercasing as the
                // user types keeps display and the committed table consistent.
                let value = value.to_uppercase();
                if let Some(row) = self.alias_editor_rows.get_mut(idx) {
                    match field {
                        AliasField::Alias => row.0 = value,
                        AliasField::Command => row.1 = value,
                    }
                }
                // Typing never finishes the addition — only the draft row's
                // check button does, so no half-visible "ghost" row appears.
                AliasEffect::None
            }
            AliasMsg::EditorFilter(value) => {
                self.alias_filter = value;
                AliasEffect::None
            }
            AliasMsg::EditorSort(field) => {
                self.alias_sort = field;
                self.sort_rows();
                AliasEffect::None
            }
            AliasMsg::EditorImport => AliasEffect::PickImport,
            AliasMsg::EditorImported(result) => AliasEffect::Imported(result),
            AliasMsg::EditorAdd => {
                // One draft at a time, at the top of the list so it is visible
                // without scrolling.
                if !self.alias_pending_add {
                    self.alias_editor_rows.insert(0, (String::new(), String::new()));
                    self.alias_pending_add = true;
                }
                AliasEffect::None
            }
            AliasMsg::EditorDraftAccept => AliasEffect::FinishDraft,
            AliasMsg::EditorDraftCancel => {
                // Esc backs out and abandons an unfinished draft.
                if self.alias_pending_add && !self.alias_editor_rows.is_empty() {
                    self.alias_editor_rows.remove(0);
                    self.alias_pending_add = false;
                }
                AliasEffect::None
            }
            AliasMsg::EditorRemove(idx) => {
                if idx < self.alias_editor_rows.len() {
                    self.alias_editor_rows.remove(idx);
                }
                if idx == 0 {
                    // Removing the draft row is the ✕ cancel path.
                    self.alias_pending_add = false;
                }
                AliasEffect::None
            }
            AliasMsg::EditorApply => AliasEffect::Apply { close: false },
            AliasMsg::EditorApplyExit => AliasEffect::Apply { close: true },
            AliasMsg::EditorResetAsk => {
                self.alias_reset_confirm = true;
                AliasEffect::None
            }
            AliasMsg::EditorResetDeny => {
                self.alias_reset_confirm = false;
                AliasEffect::None
            }
            AliasMsg::EditorResetConfirm => AliasEffect::ResetToDefaults,
            AliasMsg::EditorCloseDiscard => {
                self.alias_close_confirm = false;
                AliasEffect::Close
            }
            AliasMsg::EditorCloseKeep => {
                self.alias_close_confirm = false;
                AliasEffect::None
            }
        }
    }
}

/// What the Command aliases page of Customize User Interface shows.
pub struct AliasView<'a> {
    pub rows: &'a [(String, String)],
    pub filter: &'a str,
    pub pending_add: bool,
    pub reset_confirm: bool,
    /// Aliases two rows claim.
    pub duplicate_aliases: rustc_hash::FxHashSet<String>,
    /// Commands nothing answers to.
    pub unknown_commands: rustc_hash::FxHashSet<String>,
    /// What the last import did.
    pub import_report: &'a str,
    /// The rows differ from the aliases in use.
    pub dirty: bool,
    /// The column the rows are sorted by.
    pub sort: AliasField,
}

/// A column header: a click sorts the rows by it; the sorted one has an arrow.
fn sort_head<'a>(label: String, field: AliasField, sorted: AliasField) -> Element<'a, Message> {
    use crate::ui::style::panel_look as pl;
    let mut content = row![text(label).size(13).color(pl::MUTED())]
        .spacing(4)
        .align_y(iced::Center);
    if field == sorted {
        content = content.push(crate::ui::icons::themed_arrow_up(10.0));
    }
    button(content)
        .on_press(Message::Alias(AliasMsg::EditorSort(field)))
        .padding(0)
        .style(|_: &Theme, _| button::Style::default())
        .into()
}

/// Rows of `rows` the search `filter` keeps (alias or command contains it);
/// the row being added always stays.
pub fn page_rows(rows: &[(String, String)], filter: &str, pending_add: bool) -> Vec<usize> {
    let q = filter.trim().to_uppercase();
    (0..rows.len())
        .filter(|&i| {
            let (alias, command) = &rows[i];
            q.is_empty() || (pending_add && i == 0) || alias.contains(&q) || command.contains(&q)
        })
        .collect()
}

/// Width of the Command aliases page's search box.
const PAGE_SEARCH: f32 = 260.0;

/// The Command aliases page: a search with the page's buttons, then one
/// row per alias (alias › command, a note when the alias is used twice or
/// the command is unknown, a delete button), and the count.
pub fn page<'a>(view: &AliasView<'a>) -> Element<'a, Message> {
    use crate::ui::style::panel_look as pl;
    let am = Message::Alias;
    let shown = page_rows(view.rows, view.filter, view.pending_add);
    let list: Element<'a, Message> = if shown.is_empty() {
        pl::empty(t!("No alias matches the search.").into_owned())
    } else {
        let rows = shown.iter().copied().fold(column![].spacing(2), |col, idx| {
            let (alias, command) = &view.rows[idx];
            let twice = !alias.trim().is_empty() && view.duplicate_aliases.contains(alias.trim());
            let unknown =
                !command.trim().is_empty() && view.unknown_commands.contains(command.trim());
            let note: Element<'a, Message> = if twice {
                text(t!("Used twice").into_owned()).size(11).color(pl::DANGER()).into()
            } else if unknown {
                text(t!("Unknown command").into_owned()).size(11).color(pl::WARN()).into()
            } else {
                Space::new().into()
            };
            col.push(
                container(
                    row![
                        pl::input(t!("Alias").as_ref(), alias, move |value| {
                            Message::Alias(AliasMsg::EditorInput {
                                idx,
                                field: AliasField::Alias,
                                value,
                            })
                        })
                        .width(Length::Fixed(140.0)),
                        pl::ui_icon(pl::art::CHEVRON_RIGHT, 14.0, pl::FAINT()),
                        pl::input(t!("Command").as_ref(), command, move |value| {
                            Message::Alias(AliasMsg::EditorInput {
                                idx,
                                field: AliasField::Command,
                                value,
                            })
                        })
                        .width(Length::Fill),
                        container(note).width(Length::Fixed(110.0)),
                        pl::icon_button(
                            pl::art::TRASH,
                            t!("Remove alias").into_owned(),
                            Some(am(AliasMsg::EditorRemove(idx))),
                        ),
                    ]
                    .spacing(10)
                    .align_y(iced::Center),
                )
                .padding([3, 10]),
            )
        });
        pl::list_well(rows)
    };
    // Two groups, one line; in a narrow window the second moves below the
    // first instead of squeezing its buttons.
    let find = row![
        container(pl::search(
            &crate::tr!("ribbon-customize", "aliases-search"),
            view.filter,
            |typed| Message::Alias(AliasMsg::EditorFilter(typed)),
        ))
        .width(Length::Fixed(PAGE_SEARCH)),
        pl::tool_button(
            pl::art::PLUS,
            crate::tr!("ribbon-customize", "add-alias"),
            (!view.pending_add).then_some(am(AliasMsg::EditorAdd)),
            false,
        ),
    ]
    .spacing(8)
    .align_y(iced::Center);
    let files = row![
        pl::tool_button(
            pl::art::DOWNLOAD,
            t!("Import PGP…").into_owned(),
            Some(am(AliasMsg::EditorImport)),
            false,
        ),
        pl::tool_button(
            pl::art::UPLOAD,
            t!("Export PGP…").into_owned(),
            Some(am(AliasMsg::EditorExport)),
            false,
        ),
        pl::tool_button(
            pl::art::TRASH,
            t!("Reset to defaults").into_owned(),
            Some(am(AliasMsg::EditorResetAsk)),
            true,
        ),
    ]
    .spacing(8)
    .align_y(iced::Center);
    let tools = row![find, files].spacing(8).align_y(iced::Center).wrap().vertical_spacing(8);
    let head = row![
        container(sort_head(t!("Alias").into_owned(), AliasField::Alias, view.sort))
            .width(Length::Fixed(164.0)),
        sort_head(t!("Command").into_owned(), AliasField::Command, view.sort),
    ]
    .padding([0, 10]);
    let count = view.rows.iter().filter(|(a, c)| !a.trim().is_empty() && !c.trim().is_empty()).count();
    let mut status = row![text(crate::tf!("{} aliases", count).into_owned()).size(12).color(pl::MUTED())]
        .spacing(16);
    if !view.import_report.is_empty() {
        status = status.push(text(view.import_report).size(12).color(pl::MUTED()));
    }
    column![tools, head, list, status]
        .spacing(10)
        .height(Length::Fill)
        .into()
}

/// The "Reset to defaults" question of the page, while it is asked.
pub fn reset_popup<'a>(view: &AliasView<'a>) -> Option<Element<'a, Message>> {
    use crate::ui::style::panel_look as pl;
    view.reset_confirm.then(|| {
        pl::confirm(
            pl::art::TRASH,
            t!("Reset to defaults").into_owned(),
            crate::tr!("ribbon-customize", "aliases-reset-ask"),
            t!("Cancel").into_owned(),
            (
                t!("Cancel").into_owned(),
                Message::Alias(AliasMsg::EditorResetDeny),
            ),
            (
                t!("Reset").into_owned(),
                Message::Alias(AliasMsg::EditorResetConfirm),
            ),
        )
    })
}

#[cfg(test)]
mod page_tests {
    use super::page_rows;

    fn rows() -> Vec<(String, String)> {
        [("", ""), ("C", "CIRCLE"), ("CO", "COPY"), ("L", "LINE")]
            .iter()
            .map(|(a, c)| (a.to_string(), c.to_string()))
            .collect()
    }

    /// At the window's least width every button of the page is whole: one
    /// line high, inside the page, and the command box has room to type in.
    #[test]
    fn the_page_fits_the_least_window() {
        use super::*;
        use crate::ui::window::ribbon_customize::LEAST_WIDTH;
        let _guard = crate::ui::headless_ui_lock();
        let rows = rows();
        // The page list and the page's padding take the rest of the window.
        let least = LEAST_WIDTH - crate::ui::style::panel_look::RAIL_W - 56.0;
        for width in [least, 824.0, 1400.0] {
            let view = AliasView {
                rows: &rows,
                filter: "",
                pending_add: false,
                reset_confirm: false,
                duplicate_aliases: Default::default(),
                unknown_commands: Default::default(),
                import_report: "",
                dirty: false,
                sort: AliasField::Alias,
            };
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(width, 400.0),
                page(&view),
            );
            let mut label = |name: &str| ui.find(name).expect(name).bounds();
            let add = label(crate::tr!("ribbon-customize", "add-alias").as_str());
            let buttons = [
                label(&t!("Import PGP…")),
                label(&t!("Export PGP…")),
                label(&t!("Reset to defaults")),
            ];
            for button in buttons.iter().chain([&add]) {
                assert!(button.height < 24.0, "wrapped at {width}: {button:?}");
                assert!(button.x + button.width <= width - 10.0, "cut at {width}: {button:?}");
            }
            for pair in buttons.windows(2) {
                assert!(pair[0].x + pair[0].width < pair[1].x);
                assert!((pair[0].y - pair[1].y).abs() < 1.0);
            }
            // One line where there is room, two in the least window.
            assert_eq!(buttons[0].y > add.y + 20.0, width < 700.0, "{width}");
        }
    }

    /// The search keeps rows whose alias or command contains it, in any
    /// case; the row being added stays whatever is typed.
    #[test]
    fn the_search_keeps_matching_rows_and_the_new_one() {
        assert_eq!(page_rows(&rows(), "", false), vec![0, 1, 2, 3]);
        assert_eq!(page_rows(&rows(), "co", false), vec![2]);
        assert_eq!(page_rows(&rows(), "co", true), vec![0, 2]);
        assert_eq!(page_rows(&rows(), "line", false), vec![3]);
    }
}
