//! "Import customizations": what another customization file holds, each
//! ticked to copy into the user's own.

use std::collections::BTreeSet;

use iced::widget::{checkbox, column, container, scrollable, text};
use iced::{Element, Length};

use super::dialog::category_name;
use super::{look, msg, Ctx, Msg};
use crate::ui::cui::changes::Category;
use crate::ui::cui::import::{Clash, Entry, Incoming, Item, Mine, State};
use crate::ui::cui::CuiFile;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::chrome;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;
use crate::ui::style::text as ui_text;

const WIDTH: f32 = 560.0;
const LIST_H: f32 = 360.0;
/// A file with more commands than this has them folded shut and unticked at
/// first: those the ticked items use come along anyway.
const MANY_COMMANDS: usize = 50;

/// The file picked to import from, and what is ticked in it.
#[derive(Clone, Debug, PartialEq)]
pub struct ImportState {
    pub path: String,
    pub incoming: Incoming,
    /// Its rows, grouped as listed.
    pub entries: Vec<Entry>,
    pub ticked: BTreeSet<Item>,
    /// The headings folded shut.
    pub closed: BTreeSet<Heading>,
    pub clash: Clash,
    /// Partial files it was made with that are not loaded here.
    pub missing: Vec<String>,
}

/// What rows are grouped under; `None`: the command aliases.
pub type Heading = Option<Category>;

/// A change in the dialog.
#[derive(Clone, Debug)]
pub enum ImportEdit {
    Tick(Item, bool),
    /// Every row under a heading.
    TickAll(Heading, bool),
    Fold(Heading),
    Clash(Clash),
}

fn heading_of(item: &Item) -> Heading {
    match item {
        Item::Part(part) => Some(part.category()),
        Item::Shortcuts => Some(Category::Keys),
        Item::Aliases => None,
    }
}

impl ImportState {
    /// What is not the same here is ticked. Of another program's file with
    /// workspaces only those are: each brings what it shows.
    pub fn new(path: String, incoming: Incoming, mine: &Mine, partials: &[CuiFile]) -> Self {
        let entries = incoming.entries(mine);
        let of = |heading| {
            entries
                .iter()
                .filter(move |e| heading_of(&e.item) == Some(heading))
        };
        let only_workspaces = !incoming.exported && of(Category::Workspaces).next().is_some();
        let many = of(Category::Commands).count() > MANY_COMMANDS;
        let ticked = entries
            .iter()
            .filter(|e| {
                let heading = heading_of(&e.item);
                e.state != State::Same
                    && (!only_workspaces || heading == Some(Category::Workspaces))
                    && (incoming.exported || !many || heading != Some(Category::Commands))
            })
            .map(|e| e.item.clone())
            .collect();
        ImportState {
            closed: many
                .then_some(Some(Category::Commands))
                .into_iter()
                .collect(),
            clash: if incoming.exported {
                Clash::Replace
            } else {
                Clash::KeepBoth
            },
            missing: incoming.missing_partials(partials),
            path,
            incoming,
            entries,
            ticked,
        }
    }

    pub fn edit(&mut self, edit: ImportEdit) {
        match edit {
            ImportEdit::Tick(item, true) => {
                self.ticked.insert(item);
            }
            ImportEdit::Tick(item, false) => {
                self.ticked.remove(&item);
            }
            ImportEdit::TickAll(heading, on) => {
                let items = self.entries.iter().map(|e| &e.item);
                for item in items.filter(|item| heading_of(item) == heading) {
                    if on {
                        self.ticked.insert(item.clone());
                    } else {
                        self.ticked.remove(item);
                    }
                }
            }
            ImportEdit::Fold(heading) => {
                if !self.closed.remove(&heading) {
                    self.closed.insert(heading);
                }
            }
            ImportEdit::Clash(clash) => self.clash = clash,
        }
    }

    /// Whether something ticked is here too, but not the same.
    fn clashes(&self) -> bool {
        self.entries
            .iter()
            .any(|e| e.state == State::Differs && self.ticked.contains(&e.item))
    }
}

fn edit(edit: ImportEdit) -> Message {
    msg(Msg::Import(edit))
}

/// A line of explanation; a `warning` in its colour.
fn note<'a>(label: String, warning: bool) -> Element<'a, Message> {
    text(label)
        .size(ui_text::UI)
        .style(move |theme: &iced::Theme| text::Style {
            color: Some(if warning {
                chrome::warning(theme)
            } else {
                pl::MUTED()
            }),
        })
        .into()
}

/// How an item compares with what is here, at the end of its row.
fn state_text<'a>(state: State) -> Element<'a, Message> {
    let label = match state {
        State::New => crate::tr!("cui", "import-new"),
        State::Same => crate::tr!("cui", "import-same"),
        State::Differs => crate::tr!("cui", "import-differs"),
    };
    text(label)
        .size(ui_text::UI)
        .style(move |theme: &iced::Theme| text::Style {
            color: Some(match state {
                State::Differs => chrome::accent(theme),
                State::New | State::Same => pl::MUTED(),
            }),
        })
        .into()
}

fn rows<'a>(ctx: &Ctx<'a>, import: &ImportState) -> Vec<Element<'a, Message>> {
    let mut out = Vec::new();
    for group in import
        .entries
        .chunk_by(|a, b| heading_of(&a.item) == heading_of(&b.item))
    {
        let heading = heading_of(&group[0].item);
        let title = match heading {
            Some(category) => category_name(category),
            None => crate::tr!("ribbon-customize", "aliases"),
        };
        let count: usize = group.iter().map(|e| e.count).sum();
        let title = format!("{title} ({count})");
        // The shortcuts and the aliases are one row, their heading.
        if let [Entry {
            item: item @ (Item::Shortcuts | Item::Aliases),
            state,
            ..
        }] = group
        {
            out.push(
                item_row(ctx, title, item, *state, import)
                    .caret_room()
                    .view(),
            );
            continue;
        }
        let open = !import.closed.contains(&heading);
        let all = group.iter().all(|e| import.ticked.contains(&e.item));
        out.push(
            ctx.row(title)
                .icon(
                    checkbox(all)
                        .on_toggle(move |on| edit(ImportEdit::TickAll(heading, on)))
                        .size(km::FORM_CHECK),
                )
                .fold(open, edit(ImportEdit::Fold(heading)))
                .view(),
        );
        if open {
            out.extend(group.iter().map(|entry| {
                let title = if entry.title.is_empty() {
                    heading.map(category_name).unwrap_or_default()
                } else {
                    entry.title.clone()
                };
                item_row(ctx, title, &entry.item, entry.state, import)
                    .depth(1)
                    .caret_room()
                    .view()
            }));
        }
    }
    out
}

fn item_row<'a>(
    ctx: &Ctx<'a>,
    title: String,
    item: &Item,
    state: State,
    import: &ImportState,
) -> kit::TreeRow<'a> {
    let on = import.ticked.contains(item);
    let ticked = item.clone();
    ctx.row(title)
        .icon(
            checkbox(on)
                .on_toggle(move |on| edit(ImportEdit::Tick(ticked.clone(), on)))
                .size(km::FORM_CHECK),
        )
        .trailing(state_text(state))
        .on_press(edit(ImportEdit::Tick(item.clone(), !on)))
}

pub(super) fn view<'a>(ctx: &Ctx<'a>, import: &ImportState) -> Element<'a, Message> {
    ctx.new_tree();
    let close = msg(Msg::Dialog(None));
    let name = import.path.rsplit(['/', '\\']).next().unwrap_or_default();
    let mut body = column![
        text(name.to_string()).size(ui_text::UI),
        note(crate::tr!("cui", "import-intro"), false),
        container(
            scrollable(container(column(rows(ctx, import))).padding(iced::Padding {
                right: 10.0,
                ..iced::Padding::ZERO
            }))
            .direction(scrollable::Direction::Vertical(pl::thin_bar()))
            .style(pl::scroll_style),
        )
        .width(Length::Fill)
        .height(Length::Fixed(LIST_H))
        .padding(4)
        .style(pl::well_style),
    ]
    .spacing(km::FORM_BUTTON_GAP);
    if !import.missing.is_empty() {
        body = body.push(note(
            crate::tr!("cui", "import-partials", groups = import.missing.join(", ")),
            true,
        ));
    }
    if import.clashes() {
        let choices = [
            (Clash::Replace, crate::tr!("cui", "import-replace")),
            (Clash::KeepBoth, crate::tr!("cui", "import-keep")),
        ];
        let active = choices.iter().position(|(c, _)| *c == import.clash);
        body = body
            .push(note(crate::tr!("cui", "import-clash"), false))
            .push(pl::segmented(
                choices
                    .into_iter()
                    .map(|(clash, label)| (label, edit(ImportEdit::Clash(clash))))
                    .collect(),
                active.unwrap_or(0),
            ));
    }
    look::popover(
        crate::tr!("cui", "import-title"),
        close.clone(),
        body,
        Some(look::footer(vec![
            look::btn_if(
                crate::tr!("cui", "import-do"),
                msg(Msg::DialogOk),
                !import.ticked.is_empty(),
            ),
            look::btn(crate::tr!("cui", "cancel"), close),
        ])),
        WIDTH,
    )
}
