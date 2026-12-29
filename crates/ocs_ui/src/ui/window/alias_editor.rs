//! The Command aliases page of Customize User Interface (ALIASEDIT): add,
//! change and remove command-line aliases (the `ocad.pgp` table). Rows are
//! `(alias, command)` in `alias_editor_rows`.

use crate::ui::message::Message;
use crate::t;
use iced::widget::{Space, button, column, container, row, text};
use iced::{Element, Length, Theme};

/// Which column of an alias row a text edit targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AliasField {
    #[default]
    Alias,
    Command,
}

/// The command alias editor: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum AliasMsg {
    // ── Command Alias Editor (ALIASEDIT) ────────────────────────────────
    /// Open the Command aliases page.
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
    /// Cancel a pending draft row (Esc).
    EditorDraftCancel,
    /// Show the "Reset to default" confirmation.
    EditorResetAsk,
    /// Reset aliases to the shipped defaults.
    EditorResetConfirm,
    /// Hide the reset confirmation without resetting.
    EditorResetDeny,
}

/// The command alias editor.
#[derive(Debug, Clone, Default)]
pub struct AliasEditor {
    /// Working buffer for the ALIASEDIT modal: `(alias, command)` rows being
    /// edited. Seeded from `command_aliases` on open, committed on Apply.
    pub alias_editor_rows: Vec<(String, String)>,
    /// The aliases as the page read them: what the rows changed waits for
    /// Apply.
    pub alias_rows_base: std::collections::BTreeMap<String, String>,
    /// True while a freshly added (top) row is an unfinished draft: it exists
    /// only until its alias and command are filled (accept) or it is cancelled
    /// (Esc / ✕ / dialog close), so the list never keeps an empty row.
    /// Mirrors `shortcut_pending_add`.
    pub alias_pending_add: bool,
    /// True while the "Reset to default" confirmation is showing.
    pub alias_reset_confirm: bool,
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
    /// Show the page.
    Open,
    /// Pick a PGP or Excel file to import.
    PickImport,
    /// Pick a file and write the alias table to it.
    Export,
    /// The export finished: the path, or why it failed.
    Exported(Option<Result<String, String>>),
    /// The picked file's bytes, or why they could not be read.
    Imported(Option<Result<Vec<u8>, String>>),
    /// Put the default aliases back.
    ResetToDefaults,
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
            AliasMsg::EditorResetAsk => {
                self.alias_reset_confirm = true;
                AliasEffect::None
            }
            AliasMsg::EditorResetDeny => {
                self.alias_reset_confirm = false;
                AliasEffect::None
            }
            AliasMsg::EditorResetConfirm => AliasEffect::ResetToDefaults,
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
    /// Those aliases with the command that has each.
    pub duplicate_conflicts: Vec<(String, String)>,
    /// Commands nothing answers to.
    pub unknown_commands: rustc_hash::FxHashSet<String>,
    /// What the last import did.
    pub import_report: &'a str,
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
        let rows = shown.iter().copied().enumerate().fold(column![], |col, (nth, idx)| {
            let col = if nth > 0 { col.push(pl::card_divider()) } else { col };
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
        pl::card_list(rows)
    };
    let tools = vec![
        pl::icon_button(
            pl::art::PLUS,
            crate::tr!("ribbon-customize", "add-alias"),
            (!view.pending_add).then_some(am(AliasMsg::EditorAdd)),
        ),
        pl::icon_button(
            pl::art::DOWNLOAD,
            t!("Import PGP…").into_owned(),
            Some(am(AliasMsg::EditorImport)),
        ),
        pl::icon_button(
            pl::art::UPLOAD,
            t!("Export PGP…").into_owned(),
            Some(am(AliasMsg::EditorExport)),
        ),
        pl::icon_button_tinted(
            pl::art::ROTATE,
            t!("Reset to defaults").into_owned(),
            Some(am(AliasMsg::EditorResetAsk)),
            pl::DANGER(),
        ),
    ];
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
    // Which command an alias used twice already runs.
    let mut foot = column![].spacing(2);
    for (alias, command) in &view.duplicate_conflicts {
        foot = foot.push(
            text(crate::tf!("Alias already used for command: {} → {}", alias, command))
                .size(12)
                .color(pl::DANGER()),
        );
    }
    let foot = foot.push(status);
    pl::page_card(
        crate::tr!("ribbon-customize", "aliases"),
        tools,
        pl::search_row(
            &crate::tr!("ribbon-customize", "aliases-search"),
            view.filter,
            |typed| Message::Alias(AliasMsg::EditorFilter(typed)),
            None,
        ),
        head.into(),
        list,
        foot.into(),
    )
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
