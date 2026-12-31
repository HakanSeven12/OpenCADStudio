//! What a plugin's update shows without changing a value (API v103): the
//! fields marked as wrong or missing, the list rows brought into view and, from
//! API v119, those in italics.

use iced::widget::{Id, container, text_input};

use super::*;

/// The marks of one dialog or panel, by control id.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Marks {
    invalid: HashSet<String>,
    /// The list rows in italics, by row id.
    italic: HashSet<String>,
    /// The row last brought into view in each list.
    rows: HashMap<String, usize>,
    /// The lists that still have to scroll there.
    to_scroll: Vec<String>,
}

fn list_id(owner: &str, list: &str) -> Id {
    Id::from(format!("plugin-list-{owner}-{list}"))
}

fn row_id(owner: &str, list: &str) -> Id {
    Id::from(format!("plugin-list-row-{owner}-{list}"))
}

impl Marks {
    /// The marks a dialog or panel opens with.
    pub fn new(italic_rows: &[String]) -> Self {
        Self {
            italic: italic_rows.iter().cloned().collect(),
            ..Self::default()
        }
    }

    /// Takes the marks out of a plugin's value update.
    pub fn take_updates(&mut self, values: &mut HashMap<String, DialogValue>) {
        values.retain(|key, value| {
            match value {
                DialogValue::Invalid(true) => {
                    let id = key.strip_suffix(":invalid").unwrap_or(key);
                    self.invalid.insert(id.to_string());
                }
                DialogValue::Invalid(false) => {
                    self.invalid.remove(key.strip_suffix(":invalid").unwrap_or(key));
                }
                DialogValue::ScrollToRow(row) => {
                    let id = key.strip_suffix(":scroll").unwrap_or(key).to_string();
                    self.rows.insert(id.clone(), *row);
                    self.to_scroll.push(id);
                }
                DialogValue::RowItalic(on) => {
                    let id = key.strip_suffix(":italic").unwrap_or(key);
                    if *on {
                        self.italic.insert(id.to_string());
                    } else {
                        self.italic.remove(id);
                    }
                }
                _ => return true,
            }
            false
        });
    }

    pub fn is_invalid(&self, id: &str) -> bool {
        self.invalid.contains(id)
    }

    pub fn is_italic(&self, row_id: &str) -> bool {
        self.italic.contains(row_id)
    }

    /// Scrolls the lists of `owner` (a panel's id, empty for the dialog) that
    /// were asked to since the last call.
    pub fn scroll_lists<T: Send + 'static>(&mut self, owner: &str) -> iced::Task<T> {
        iced::Task::batch(self.to_scroll.drain(..).map(|list| {
            crate::ui::list_keys::show_item(list_id(owner, &list), row_id(owner, &list))
        }))
    }

    /// Row `index` of `list`, findable when it is the one to show.
    pub(crate) fn row<'a>(
        &self,
        owner: &str,
        list: &str,
        index: usize,
        row: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        if self.rows.get(list) != Some(&index) {
            return row.into();
        }
        container(row).id(row_id(owner, list)).width(Fill).into()
    }

    /// The scroll area of `list` around its `rows`.
    pub(crate) fn list<'a>(
        owner: &str,
        list: &str,
        rows: impl Into<Element<'a, Message>>,
    ) -> iced::widget::Scrollable<'a, Message> {
        scrollable(rows).id(list_id(owner, list))
    }
}

/// The edge of a field drawn red while it is `invalid`. Only the colours
/// change, so a field keeps the focus while its mark comes and goes.
pub(crate) fn mark_edge(theme: &Theme, border: &mut iced::Border, invalid: bool) {
    if invalid {
        border.color = crate::ui::style::chrome::danger(theme);
        border.width = border.width.max(1.0);
    }
}

/// The text field style `base` with the edge of an `invalid` field.
pub(crate) fn marked_input(
    base: fn(&Theme, text_input::Status) -> text_input::Style,
    invalid: bool,
) -> impl Fn(&Theme, text_input::Status) -> text_input::Style + 'static {
    move |theme, status| {
        let mut style = base(theme, status);
        mark_edge(theme, &mut style.border, invalid);
        style
    }
}

/// The dropdown style `base` with the edge of an `invalid` field.
pub(crate) fn marked_pick_list(
    base: fn(&Theme, iced::widget::pick_list::Status) -> iced::widget::pick_list::Style,
    invalid: bool,
) -> impl Fn(&Theme, iced::widget::pick_list::Status) -> iced::widget::pick_list::Style + 'static {
    move |theme, status| {
        let mut style = base(theme, status);
        mark_edge(theme, &mut style.border, invalid);
        style
    }
}
