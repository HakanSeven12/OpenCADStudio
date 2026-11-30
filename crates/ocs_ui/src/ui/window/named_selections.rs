//! The Selection Sets palette (NAMEDSELOPEN): the selection sets saved by
//! name in the drawing, with their counts. Each change it makes is a
//! `NAMEDSEL` step; `app::commands::named_selections_palette` handles it.

use document::Handle;
use iced::widget::{checkbox, column, container, row, text_input, Space};
use iced::{Element, Fill, Length};

use crate::ui::dock::PanelId;
use crate::ui::kit;
use crate::ui::message::Message;
use crate::ui::style::kit_metrics as km;

/// One set as the palette lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SetRow {
    pub name: String,
    pub members: usize,
    /// Members that a pick cannot reach now: erased, in another space,
    /// hidden, or locked while PICKLOCKED is off.
    pub out_of_reach: usize,
}

/// What the rows were built from. The rows are built again only when it
/// changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RowsKey {
    pub tab: u64,
    pub sets_epoch: u64,
    pub geometry_epoch: u64,
    /// A hash of each layer's name and its off, frozen and locked flags.
    pub layers: u64,
    pub space: Handle,
    pub pick_locked: bool,
}

/// What the palette sends.
#[derive(Debug, Clone)]
pub enum NamedSelectionsMsg {
    /// A click on a row; `add` with Shift adds the set to the selection.
    Pick {
        name: String,
        add: bool,
    },
    SaveStart,
    SaveName(String),
    SaveSubmit,
    SaveCancel,
    Add,
    Remove,
    RenameStart,
    RenameName(String),
    RenameSubmit,
    RenameCancel,
    Delete,
    Hide,
    Isolate,
    /// Show the picked set's members again that HIDEOBJECTS hid.
    Unhide,
    /// End the isolation of the picked set (UNISOLATEOBJECTS).
    Unisolate,
    /// The "Show hidden and locked" check box.
    ShowHidden(bool),
    /// The list was scrolled: its offset and its viewport height.
    Scrolled {
        offset: f32,
        height: f32,
    },
}

#[derive(Debug, Default)]
pub struct NamedSelectionsPalette {
    pub show: bool,
    /// "Show hidden and locked": the picked set's hidden members show and
    /// its locked members can be edited. Off each time the palette opens.
    pub show_hidden: bool,
    /// Whether the picked set is hidden or isolated now: Hide and Isolate
    /// read Unhide and Unisolate.
    pub picked_visibility: crate::scene::NamedSelectionVisibility,
    /// The name of the set the user picked.
    pub picked: Option<String>,
    /// The name typed in the Save box, while it is open.
    pub save_name: Option<String>,
    /// The new name typed in the Rename box of the picked set, while it is
    /// open.
    pub rename: Option<String>,
    /// The list's scroll offset and viewport height, as last reported.
    pub scroll: (f32, f32),
    rows: Vec<SetRow>,
    key: Option<RowsKey>,
}

impl NamedSelectionsPalette {
    pub fn rows(&self) -> &[SetRow] {
        &self.rows
    }

    pub fn key(&self) -> Option<RowsKey> {
        self.key
    }

    /// Close the Save and Rename boxes.
    pub fn close_boxes(&mut self) {
        self.save_name = None;
        self.rename = None;
    }

    /// Keep rows built from `key`, and drop the pick when its set is gone.
    pub fn set_rows(&mut self, key: RowsKey, rows: Vec<SetRow>) {
        if self.key.is_some_and(|old| old.tab != key.tab) {
            // Another drawing: the pick and the boxes were for the last one.
            self.picked = None;
            self.show_hidden = false;
            self.close_boxes();
        }
        let gone = self
            .picked
            .as_ref()
            .is_some_and(|picked| !rows.iter().any(|row| row.name.eq_ignore_ascii_case(picked)));
        if gone {
            self.picked = None;
            self.rename = None;
        }
        self.rows = rows;
        self.key = Some(key);
    }
}

/// The viewport height assumed until the list first reports its own.
const UNKNOWN_HEIGHT: f32 = 1600.0;

/// The rows built above and below the viewport, so that a short scroll does
/// not show a gap before the list catches up.
const SPARE_ROWS: usize = 10;

/// The rows of a list of `count` rows to build for a viewport `height` tall,
/// scrolled `offset` down. An offset past the end shows the end.
pub fn shown_rows(count: usize, offset: f32, height: f32) -> std::ops::Range<usize> {
    let height = f64::from(if height > 0.0 { height } else { UNKNOWN_HEIGHT });
    let row = f64::from(km::ROW_H);
    let total = count as f64 * row;
    let offset = f64::from(offset).clamp(0.0, (total - height).max(0.0));
    let first = ((offset / row).floor() as usize).saturating_sub(SPARE_ROWS);
    let last = (((offset + height) / row).ceil() as usize + SPARE_ROWS).min(count);
    first.min(last)..last
}

fn msg(message: NamedSelectionsMsg) -> Message {
    Message::NamedSelections(message)
}

/// The palette: its buttons, the Save box, and the list of sets.
pub fn view<'a>(
    palette: &'a NamedSelectionsPalette,
    width: f32,
    chrome: crate::ui::dock::Chrome,
) -> Element<'a, Message> {
    let title_bar = crate::ui::dock::title_bar(
        PanelId::NamedSelections,
        crate::t!("Selection Sets").into_owned(),
        chrome,
    );
    let picked = palette.picked.is_some();
    let needs_pick = |message: NamedSelectionsMsg| picked.then(|| msg(message));
    let first = row![
        kit::text_button(
            crate::t!("Save…").into_owned(),
            Some(msg(NamedSelectionsMsg::SaveStart)),
            false,
        ),
        kit::text_button(
            crate::t!("Add").into_owned(),
            needs_pick(NamedSelectionsMsg::Add),
            false
        ),
        kit::text_button(
            crate::t!("Remove").into_owned(),
            needs_pick(NamedSelectionsMsg::Remove),
            false,
        ),
        kit::text_button(
            crate::t!("Rename").into_owned(),
            needs_pick(NamedSelectionsMsg::RenameStart),
            false,
        ),
        Space::new().width(Fill),
    ]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center);
    // A hidden set reads Unhide, an isolated one Unisolate.
    let hidden = palette.picked_visibility == crate::scene::NamedSelectionVisibility::Hidden;
    let isolated = palette.picked_visibility == crate::scene::NamedSelectionVisibility::Isolated;
    let hide_button = if hidden {
        kit::text_button(
            crate::t!("Unhide").into_owned(),
            needs_pick(NamedSelectionsMsg::Unhide),
            false,
        )
    } else {
        kit::text_button(
            crate::t!("Hide").into_owned(),
            needs_pick(NamedSelectionsMsg::Hide),
            false,
        )
    };
    let isolate_button = if isolated {
        kit::text_button(
            crate::t!("Unisolate").into_owned(),
            needs_pick(NamedSelectionsMsg::Unisolate),
            false,
        )
    } else {
        kit::text_button(
            crate::t!("Isolate").into_owned(),
            needs_pick(NamedSelectionsMsg::Isolate),
            false,
        )
    };
    let second = row![
        kit::text_button(
            crate::t!("Delete").into_owned(),
            needs_pick(NamedSelectionsMsg::Delete),
            false,
        ),
        hide_button,
        isolate_button,
        Space::new().width(Fill),
    ]
    .spacing(km::TOOL_GAP)
    .align_y(iced::Center);
    let show_hidden = checkbox(palette.show_hidden)
        .label(crate::t!("Show hidden and locked").into_owned())
        .on_toggle(|on| msg(NamedSelectionsMsg::ShowHidden(on)))
        .size(13)
        .text_size(11);
    let mut body = column![kit::band(
        column![first, second, show_hidden].spacing(km::TOOL_GAP)
    )];
    if let Some(name) = &palette.save_name {
        body = body.push(kit::band(
            row![
                text_input(crate::t!("Name of the new set").as_ref(), name)
                    .on_input(|text| msg(NamedSelectionsMsg::SaveName(text)))
                    .on_submit(msg(NamedSelectionsMsg::SaveSubmit))
                    .size(11)
                    .width(Fill),
                kit::text_button(
                    crate::t!("Save").into_owned(),
                    Some(msg(NamedSelectionsMsg::SaveSubmit)),
                    true,
                ),
                kit::text_button(
                    crate::t!("Cancel").into_owned(),
                    Some(msg(NamedSelectionsMsg::SaveCancel)),
                    false,
                ),
            ]
            .spacing(km::TOOL_GAP)
            .align_y(iced::Center),
        ));
    }
    if let (Some(new), true) = (&palette.rename, palette.picked.is_some()) {
        body = body.push(kit::band(
            row![
                text_input(crate::t!("New name").as_ref(), new)
                    .on_input(|text| msg(NamedSelectionsMsg::RenameName(text)))
                    .on_submit(msg(NamedSelectionsMsg::RenameSubmit))
                    .size(11)
                    .width(Fill),
                kit::text_button(
                    crate::t!("Rename").into_owned(),
                    Some(msg(NamedSelectionsMsg::RenameSubmit)),
                    true,
                ),
                kit::text_button(
                    crate::t!("Cancel").into_owned(),
                    Some(msg(NamedSelectionsMsg::RenameCancel)),
                    false,
                ),
            ]
            .spacing(km::TOOL_GAP)
            .align_y(iced::Center),
        ));
    }
    if palette.rows.is_empty() {
        body = body.push(kit::empty_state(crate::t!(
            "No selection sets. Select objects and click Save…"
        )));
        return kit::palette(title_bar, body, width);
    }
    let list = list_view(palette);
    let list = kit::scroll_area_reporting(list, |viewport| {
        msg(NamedSelectionsMsg::Scrolled {
            offset: viewport.absolute_offset().y,
            height: viewport.bounds().height,
        })
    });
    body = body.push(container(list).height(Fill));
    if let Some(set) = palette
        .picked
        .as_ref()
        .and_then(|picked| {
            palette
                .rows
                .iter()
                .find(|row| row.name.eq_ignore_ascii_case(picked))
        })
        .filter(|set| set.out_of_reach > 0)
    {
        body = body.push(kit::band(kit::value_text(
            crate::tf!(
                "{} of {} members cannot be picked now",
                set.out_of_reach,
                set.members
            )
            .into_owned(),
            true,
        )));
    }
    kit::palette(title_bar, body, width)
}

/// The rows in view, with spacers for the rows above and below them, so
/// that the list is as tall as all its rows.
pub fn list_view(palette: &NamedSelectionsPalette) -> Element<'_, Message> {
    let (offset, height) = palette.scroll;
    let shown = shown_rows(palette.rows.len(), offset, height);
    let mut list = column![];
    if shown.start > 0 {
        list = list.push(Space::new().height(shown.start as f32 * km::ROW_H));
    }
    for set in &palette.rows[shown.clone()] {
        list = list.push(row_view(palette, set));
    }
    let after = palette.rows.len() - shown.end;
    if after > 0 {
        list = list.push(Space::new().height(after as f32 * km::ROW_H));
    }
    list.into()
}

/// One row: the name and the member counts.
fn row_view<'a>(palette: &'a NamedSelectionsPalette, set: &'a SetRow) -> Element<'a, Message> {
    let picked = palette
        .picked
        .as_ref()
        .is_some_and(|picked| picked.eq_ignore_ascii_case(&set.name));
    let name = kit::name_text(set.name.clone());
    let count = if set.out_of_reach > 0 {
        format!("{} ({})", set.members, set.out_of_reach)
    } else {
        set.members.to_string()
    };
    kit::list_row(vec![
        (name, Length::Fill),
        (kit::value_text(count, false), Length::Shrink),
    ])
    .selected(picked)
    .on_press(msg(NamedSelectionsMsg::Pick {
        name: set.name.clone(),
        add: false,
    }))
    .on_double_click(msg(NamedSelectionsMsg::RenameStart))
    .view()
}
