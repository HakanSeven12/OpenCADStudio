//! Selection-filter status menu — choose which entity types are selectable.
//! A checked row means that type can be picked; unchecking it excludes the
//! type from interactive selection. Above the types are the parts of objects
//! a Ctrl+click picks (SELECTIONMODES). Opened from the FILTER status pill.

use rustc_hash::FxHashSet as HashSet;

use crate::t;
use iced::widget::{button, container, row, text};
use iced::{Background, Element, Fill, Theme};

use crate::ui::message::Message;
use crate::ui::statusbar::status_menu::Entry;
use crate::ui::messages::SelectionMsg;
use crate::ui::messages::StatusBarMsg;
use crate::scene::SubModes;

/// - `types`: entity-type names present in the current layout.
/// - `excluded`: types currently filtered out (unchecked).
/// - `parts`: the parts of objects a Ctrl+click picks.
pub fn menu_entries(types: &[String], excluded: &HashSet<String>, parts: SubModes) -> Vec<Entry<'static>> {
    // "Select All / Clear All" header, mirroring the OSNAP popup: Select All
    // clears every exclusion, Clear All excludes every present type.
    let has_types = !types.is_empty();
    let all_included = excluded.is_empty();
    let all_excluded = has_types && types.iter().all(|t| excluded.contains(t));
    let header = row![
        header_btn(
            "Select All",
            Message::Selection(SelectionMsg::FilterSelectAll),
            has_types && !all_included,
        ),
        header_btn(
            "Clear All",
            Message::Selection(SelectionMsg::FilterClearAll),
            has_types && !all_excluded,
        ),
    ]
    .spacing(1)
    .padding([4u16, 8]);

    let divider = container(iced::widget::Space::new().height(1))
        .style(|theme: &Theme| container::Style {
            background: Some(Background::Color(theme.palette().background.weak.color)),
            ..Default::default()
        })
        .width(Fill)
        .padding([0, 4]);

    let rows: Vec<Entry<'static>> = if types.is_empty() {
        vec![Entry::stay(empty_row())]
    } else {
        types
            .iter()
            .map(|name| {
                let included = !excluded.contains(name);
                Entry::stay(type_row(name.clone(), included))
            })
            .collect()
    };

    let title = container(text(t!("Sub-objects (Ctrl+click)")).size(11).style(|theme: &Theme| text::Style {
        color: Some(crate::ui::style::readable::hint_text(theme)),
    }))
    .padding([4, 10]);
    let mut entries = vec![Entry::stay(title)];
    entries.extend(
        [
            ("Vertices", SubModes::VERTICES),
            ("Segments and edges", SubModes::EDGES),
            ("Faces", SubModes::FACES),
            ("Closed areas", SubModes::BOUNDARIES),
        ]
        .map(|(name, bit)| {
            Entry::stay(check_row(
                t!(name).into_owned(),
                parts.has(bit),
                Message::StatusBar(StatusBarMsg::ToggleSubObjectPicks(bit)),
            ))
        }),
    );
    entries.extend([Entry::stay(divider), Entry::stay(header)]);
    entries.extend(rows);
    entries
}

fn type_row(name: String, included: bool) -> Element<'static, Message> {
    let label = t!(name.as_str()).into_owned();
    check_row(label, included, Message::StatusBar(StatusBarMsg::ToggleSelectionFilterType(name)))
}

fn check_row(label: String, on: bool, message: Message) -> Element<'static, Message> {
    let check = crate::ui::icons::themed_check_cell(on);

    let lbl = text(label).size(11);

    let content = row![check, lbl].spacing(6).align_y(iced::Center);

    button(content)
        .on_press(message)
        .style(button::subtle)
        .width(Fill)
        .padding([4, 10])
        .into()
}

fn empty_row() -> Element<'static, Message> {
    container(
        text(t!("No objects"))
            .size(11)
            .style(|theme: &Theme| text::Style {
                color: Some(crate::ui::style::readable::hint_text(theme)),
            }),
    )
    .padding([4, 10])
    .into()
}

fn header_btn(label: &str, msg: Message, enabled: bool) -> Element<'_, Message> {
    let b = button(text(t!(label)).size(10));
    let b = if enabled { b.on_press(msg) } else { b };
    b.style(button::secondary).padding([3, 8]).into()
}
