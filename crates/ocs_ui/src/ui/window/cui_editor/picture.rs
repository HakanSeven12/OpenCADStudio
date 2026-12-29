//! "Tool image": a command's picture, from the "…" by its Image property.
//! A built-in icon (searched for in a grid), a picture file (one, or a
//! small and a large one), 1 to 3 letters, or none (then its command's
//! icon shows, if it has one).

use iced::widget::{button, column, container, row, scrollable, text, text_input, Space};
use iced::{Background, Border, Element, Length, Theme};

use super::look;
use super::{msg, Msg};
use crate::ui::cui::{abbrev, Image};
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;
use crate::ui::style::panel_look as pl;
use crate::ui::style::panel_look::input_style as field_style;
use crate::ui::style::text as ui_text;

/// The window's width, the height of the page under the switch (four
/// full rows of the grid, with room under the last names), and the grid.
const PICTURE_W: f32 = 640.0;
const BODY_H: f32 = 314.0;
const CELL_H: f32 = 60.0;
const CELL_ICON: f32 = 32.0;
const CELL_RADIUS: f32 = 6.0;
const COLUMNS: usize = 5;
/// The room between the grid's cells, and round the grid in its box.
const GRID_GAP: f32 = 2.0;
/// A file row's field: its folder icon and rounding.
const FIELD_ICON: f32 = 14.0;
const FIELD_RADIUS: f32 = 6.0;
pub const PIC_GRID_ID: &str = "cui-picture-grid";

/// What the picture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PicKind {
    Builtin,
    File,
    Text,
    None,
}

/// The window's working copy, for command `id`.
#[derive(Clone, Debug, PartialEq)]
pub struct PicDraft {
    pub id: String,
    pub kind: PicKind,
    /// The built-in icon picked (its name).
    pub builtin: Option<String>,
    pub search: String,
    /// A small and a large picture file (else one for both).
    pub two: bool,
    pub small: String,
    pub large: String,
    pub text: String,
    /// Opened from Add tool: OK and Cancel go back to it, OK with the
    /// pictures in its Image field(s).
    pub back: Option<Box<super::Dialog>>,
    /// Opened for a split button's own picture: panel alias, row path and
    /// place in the row. OK gives the split its picture, not a command.
    pub split: Option<(String, Vec<usize>, usize)>,
    /// The icon the command shows without a picture of its own (its
    /// ribbon icon): picked when the window opens, and OK with it still
    /// picked gives the command no picture of its own.
    pub fallback: Option<String>,
    /// Why the last picture file picked was refused, shown on the
    /// picture page until another one is taken.
    pub refused: Option<String>,
}

/// An edit of the window.
#[derive(Clone, Debug, PartialEq)]
pub enum PicEdit {
    Kind(PicKind),
    Pick(String),
    Search(String),
    Two(bool),
    Text(String),
    /// "…" by a file: pick the small or the `large` one.
    Browse(bool),
    Ok,
    Cancel,
}

impl PicDraft {
    /// The window for command `id`, showing its `small` and `large`
    /// pictures; without either, its `fallback` icon (the one it shows
    /// anyway) is picked.
    pub fn of(
        id: &str,
        small: Option<&Image>,
        large: Option<&Image>,
        fallback: Option<&str>,
    ) -> PicDraft {
        let mut draft = PicDraft {
            id: id.to_string(),
            kind: PicKind::None,
            builtin: None,
            search: String::new(),
            two: false,
            small: String::new(),
            large: String::new(),
            text: String::new(),
            back: None,
            split: None,
            fallback: None,
            refused: None,
        };
        match small.or(large) {
            Some(Image::Builtin(name)) => {
                draft.kind = PicKind::Builtin;
                draft.builtin = Some(
                    crate::ui::icons::icon_path(name)
                        .unwrap_or(name)
                        .to_string(),
                );
            }
            Some(Image::File(file)) => {
                draft.kind = PicKind::File;
                draft.small = file.clone();
                if let Some(Image::File(big)) = large {
                    draft.two = big != file;
                    draft.large = big.clone();
                }
            }
            Some(Image::Text(letters)) => {
                draft.kind = PicKind::Text;
                draft.text = letters.clone();
            }
            Some(Image::Glyph(glyph)) => {
                draft.kind = PicKind::Text;
                draft.text = glyph.clone();
            }
            None => {
                if let Some(name) = fallback {
                    draft.kind = PicKind::Builtin;
                    draft.builtin = Some(name.to_string());
                    draft.fallback = Some(name.to_string());
                }
            }
        }
        draft
    }

    /// The window for a new tool's `small` and `large` pictures (as
    /// typed), going back to `back` after.
    pub fn for_new_tool(small: &str, large: &str, back: super::Dialog) -> PicDraft {
        let small = Image::from_attr(small.trim());
        let large = Image::from_attr(large.trim());
        let mut draft = PicDraft::of("", small.as_ref(), large.as_ref(), None);
        draft.back = Some(Box::new(back));
        draft
    }

    /// Apply every edit but Browse and OK (the caller's).
    pub fn apply(&mut self, edit: PicEdit) {
        match edit {
            PicEdit::Kind(kind) => self.kind = kind,
            PicEdit::Pick(name) => self.builtin = Some(name),
            PicEdit::Search(text) => self.search = text,
            PicEdit::Two(on) => self.two = on,
            PicEdit::Text(text) => self.text = abbrev::clean(&text),
            PicEdit::Browse(_) | PicEdit::Ok | PicEdit::Cancel => {}
        }
    }

    /// A picture file was picked (kept as `file`) for the small or the
    /// `large` one; in one-file mode it is both.
    pub fn take_file(&mut self, large: bool, file: String) {
        self.refused = None;
        if large && self.two {
            self.large = file;
        } else {
            self.small = file;
        }
    }

    /// The small and large pictures OK gives; `None` when not ready (a
    /// file or letters missing).
    pub fn images(&self) -> Option<(Option<Image>, Option<Image>)> {
        match self.kind {
            PicKind::Builtin => {
                if self.builtin.is_some() && self.builtin == self.fallback {
                    return Some((None, None));
                }
                let name = crate::ui::icons::short_icon_name(self.builtin.as_deref()?);
                let image = Image::Builtin(name.to_string());
                Some((Some(image.clone()), Some(image)))
            }
            PicKind::File => {
                let two = self.two;
                if self.small.is_empty() || (two && self.large.is_empty()) {
                    return None;
                }
                let large = if two { &self.large } else { &self.small };
                Some((
                    Some(Image::File(self.small.clone())),
                    Some(Image::File(large.clone())),
                ))
            }
            PicKind::Text => {
                if self.text.is_empty() {
                    return None;
                }
                let image = Image::Text(self.text.clone());
                Some((Some(image.clone()), Some(image)))
            }
            PicKind::None => Some((None, None)),
        }
    }
}

fn edit(e: PicEdit) -> Message {
    msg(Msg::Pic(e))
}

/// The built-in icons whose name has `search` in it, A to Z: all of
/// them, so the picked one is in its place.
pub fn found(search: &str) -> Vec<&'static str> {
    let needle = search.trim().to_lowercase();
    crate::ui::icons::ICON_NAMES
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| needle.is_empty() || name.to_lowercase().contains(&needle))
        .collect()
}

/// The window: the kinds as a switch under the title, then the kind's
/// page, one height for all four.
pub fn view<'a>(draft: &PicDraft) -> Element<'a, Message> {
    let kinds = [
        (PicKind::Builtin, "pic-builtin"),
        (PicKind::File, "pic-file"),
        (PicKind::Text, "pic-text"),
        (PicKind::None, "pic-none"),
    ];
    let active = kinds
        .iter()
        .position(|(kind, _)| *kind == draft.kind)
        .unwrap_or(0);
    let switch = pl::segmented(
        kinds
            .iter()
            .map(|(kind, key)| {
                (
                    crate::i18n::loader().get_attr("cui", key),
                    edit(PicEdit::Kind(*kind)),
                )
            })
            .collect(),
        active,
    );
    let body = match draft.kind {
        PicKind::Builtin => builtin_view(draft),
        PicKind::File => file_view(draft),
        PicKind::Text => text_view(draft),
        PicKind::None => note(crate::tr!("cui", "pic-none-hint"), false),
    };
    let ready = draft.images().is_some();
    look::popover(
        crate::tr!("cui", "pic-title"),
        edit(PicEdit::Cancel),
        column![
            switch,
            container(body)
                .width(Length::Fill)
                .height(Length::Fixed(BODY_H))
                .align_y(iced::Top),
        ]
        .spacing(12),
        Some(look::footer(vec![
            look::btn_if(crate::tr!("cui", "ok"), edit(PicEdit::Ok), ready),
            look::btn(crate::tr!("cui", "cancel"), edit(PicEdit::Cancel)),
        ])),
        PICTURE_W,
    )
}

/// One line of muted text (red for what went wrong), outside a surface.
fn note<'a>(line: String, wrong: bool) -> Element<'a, Message> {
    text(line)
        .size(12)
        .color(if wrong { pl::DANGER() } else { pl::MUTED() })
        .into()
}

/// The built-in icons in a grid with their names, the search as the
/// box's top row, as in the Command List.
fn builtin_view<'a>(draft: &PicDraft) -> Element<'a, Message> {
    let names = found(&draft.search);
    let picked = draft.builtin.as_deref();
    let mut grid = column![].spacing(GRID_GAP);
    for line in names.chunks(COLUMNS) {
        let mut cells: Vec<Element<'a, Message>> = line
            .iter()
            .map(|name| cell(name, picked == Some(*name)))
            .collect();
        // A short last row keeps the columns' widths.
        while cells.len() < COLUMNS {
            cells.push(Space::new().width(Length::Fill).into());
        }
        grid = grid.push(row(cells).spacing(GRID_GAP));
    }
    look::search_list(
        &draft.search,
        |s| edit(PicEdit::Search(s)),
        scrollable(container(grid).padding(GRID_GAP)).id(iced::widget::Id::new(PIC_GRID_ID)),
    )
    .into()
}

/// A built-in icon's cell: the icon over its name; the picked one lit.
fn cell<'a>(name: &'static str, on: bool) -> Element<'a, Message> {
    let picture = crate::ui::icons::builtin_icon(name)
        .unwrap_or_else(crate::ui::toolbars::button::placeholder_icon);
    let leaf = name.rsplit('/').next().unwrap_or(name);
    let tile = button(
        column![
            crate::ui::icons::tool(picture, CELL_ICON),
            kit::one_line_middle(text(leaf.to_string()))
                .size(ui_text::UI)
                .width(Length::Fill)
                .center(),
        ]
        .align_x(iced::Center)
        .spacing(2),
    )
    .on_press(edit(PicEdit::Pick(name.to_string())))
    .width(Length::Fill)
    .height(Length::Fixed(CELL_H))
    .padding(1)
    .style(move |_: &Theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let fill = if on {
            Some(pl::SELECTED())
        } else if hovered {
            Some(pl::HOVER())
        } else {
            None
        };
        button::Style {
            background: fill.map(Background::Color),
            text_color: pl::TEXT(),
            border: Border {
                color: if on {
                    pl::ACCENT()
                } else {
                    iced::Color::TRANSPARENT
                },
                width: km::line(),
                radius: CELL_RADIUS.into(),
            },
            ..Default::default()
        }
    });
    // The picked one is found to scroll it into view.
    let mut tile = container(tile).width(Length::Fill);
    if on {
        tile = tile.id(kit::picked_row_id());
    }
    tile.into()
}

/// One picture file for both sizes, or a small and a large one, as rows
/// of one surface; what went wrong in a line under it.
fn file_view<'a>(draft: &PicDraft) -> Element<'a, Message> {
    let files = pl::segmented(
        vec![
            (crate::tr!("cui", "pic-one"), edit(PicEdit::Two(false))),
            (crate::tr!("cui", "pic-two"), edit(PicEdit::Two(true))),
        ],
        usize::from(draft.two),
    );
    let mut rows = vec![(crate::tr!("cui", "pic-files"), files)];
    if draft.two {
        rows.push((
            crate::tr!("cui", "pic-small-row"),
            file_row(&draft.small, false),
        ));
        rows.push((
            crate::tr!("cui", "pic-large-row"),
            file_row(&draft.large, true),
        ));
    } else {
        rows.push((
            crate::tr!("cui", "pic-picture"),
            file_row(&draft.small, false),
        ));
    }
    let mut parts = vec![look::form_surface(rows)];
    if let Some(why) = draft.refused.clone() {
        parts.push(note(why, true));
    }
    if cfg!(target_arch = "wasm32") {
        parts.push(note(crate::tr!("cui", "pic-no-files"), true));
    }
    column(parts).spacing(8).into()
}

/// A picture file's row: its path in a field with a folder, and
/// "Choose…" to pick one.
fn file_row<'a>(file: &str, large: bool) -> Element<'a, Message> {
    let field = container(
        row![
            pl::ui_icon(pl::art::FOLDER, FIELD_ICON, pl::MUTED()),
            kit::one_line_middle(text(file.to_string()))
                .size(13)
                .color(pl::TEXT())
                .width(Length::Fill),
        ]
        .spacing(6)
        .align_y(iced::Center),
    )
    .padding([5, 8])
    .width(Length::Fill)
    .style(|_: &Theme| container::Style {
        border: pl::border(pl::BORDER(), FIELD_RADIUS),
        ..pl::fill(pl::FIELD())
    });
    let mut line = row![field].spacing(6).align_y(iced::Center);
    if !cfg!(target_arch = "wasm32") {
        line = line.push(look::button(
            crate::tr!("cui", "pic-choose"),
            edit(PicEdit::Browse(large)),
        ));
    }
    line.into()
}

/// The letters typed, with what they may be under the field.
fn text_view<'a>(draft: &PicDraft) -> Element<'a, Message> {
    let field = column![
        text_input("", &draft.text)
            .on_input(|t| edit(PicEdit::Text(t)))
            .size(13)
            .padding([5, 8])
            .style(field_style),
        text(crate::tr!("cui", "pic-text-hint"))
            .size(12)
            .color(pl::MUTED()),
    ]
    .spacing(4);
    look::form_surface(vec![(crate::tr!("cui", "pic-text-row"), field.into())])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The window opens on the command's picture, and OK gives the small
    /// and large pictures of the kind chosen; a file or letters missing
    /// hold OK back.
    #[test]
    fn the_kind_chosen_gives_both_pictures() {
        let small = Image::File("a.png".into());
        let large = Image::File("b.png".into());
        let mut draft = PicDraft::of("cmd", Some(&small), Some(&large), None);
        assert_eq!((draft.kind, draft.two), (PicKind::File, true));
        assert_eq!(draft.images(), Some((Some(small.clone()), Some(large))));
        draft.apply(PicEdit::Two(false));
        assert_eq!(draft.images(), Some((Some(small.clone()), Some(small))));
        draft.apply(PicEdit::Kind(PicKind::Text));
        assert_eq!(draft.images(), None);
        draft.apply(PicEdit::Text("lol!".into()));
        assert_eq!(draft.text, "LOL");
        let lol = Image::Text("LOL".into());
        assert_eq!(draft.images(), Some((Some(lol.clone()), Some(lol))));
        draft.apply(PicEdit::Kind(PicKind::Builtin));
        assert_eq!(draft.images(), None);
        draft.apply(PicEdit::Pick("draw/line".into()));
        assert!(matches!(draft.images(), Some((Some(Image::Builtin(_)), _))));
        draft.apply(PicEdit::Kind(PicKind::None));
        assert_eq!(draft.images(), Some((None, None)));
        // Was `a_picked_file_goes_to_its_size`.
        {
            let mut draft = PicDraft::of("cmd", None, None, None);
            draft.take_file(true, "x.png".into());
            assert_eq!((draft.small.as_str(), draft.large.as_str()), ("x.png", ""));
            draft.apply(PicEdit::Two(true));
            draft.take_file(true, "y.png".into());
            assert_eq!(draft.large, "y.png");
        }
    }

    /// A command without a picture of its own opens on the icon it shows
    /// anyway, picked and in the grid; OK with it
    /// still picked leaves the command without a picture of its own, and
    /// another icon picked replaces it.
    /// A picked icon is kept by its file name alone when that finds it,
    /// and opens picked again from that name.
    #[test]
    fn a_picked_icon_is_kept_without_its_folder() {
        let mut draft = PicDraft::of("cmd", None, None, None);
        draft.kind = PicKind::Builtin;
        draft.apply(PicEdit::Pick("ui/folder_open".into()));
        let short = Image::Builtin("folder_open".into());
        assert_eq!(
            draft.images(),
            Some((Some(short.clone()), Some(short.clone())))
        );
        let again = PicDraft::of("cmd", Some(&short), Some(&short), None);
        assert_eq!(again.builtin.as_deref(), Some("ui/folder_open"));
    }

    #[test]
    fn a_command_without_a_picture_opens_on_its_own_icon() {
        let last = crate::ui::icons::ICON_NAMES.last().unwrap().0;
        let mut draft = PicDraft::of("cmd", None, None, Some(last));
        assert_eq!(draft.kind, PicKind::Builtin);
        assert_eq!(draft.builtin.as_deref(), Some(last));
        assert!(found("").contains(&last));
        assert_eq!(draft.images(), Some((None, None)));
        draft.apply(PicEdit::Pick("draw/line".into()));
        let line = Image::Builtin("draw/line".into());
        assert_eq!(draft.images(), Some((Some(line.clone()), Some(line))));
        // A picture of its own wins over the fallback.
        let own = Image::Builtin("draw/circle".into());
        let draft = PicDraft::of("cmd", Some(&own), Some(&own), Some(last));
        assert_eq!(draft.builtin.as_deref(), Some("draw/circle"));
        assert_eq!(draft.images(), Some((Some(own.clone()), Some(own))));
    }
}
