use crate::ui::message::Message;
use crate::scene::block_properties_table::{Column, TableView};
use document::Handle;
use iced::{
    Element, Fill,
    widget::{Space, button, column, container, pick_list, row, scrollable, text, text_input},
};
use crate::ui::messages::BlockWindowsMsg;

#[derive(Debug, Clone)]
pub enum Action {
    Property(usize),
    AddProperty,
    RemoveProperty(usize),
    Cell(usize, usize, String),
    AddRow,
    DeleteRow(usize),
    Apply,
    MustMatch(bool),
    /// `OK` refused the table; leave without applying anything.
    DiscardClose,
    /// Stay in the dialog and keep the work.
    KeepEditing,
}

pub struct State {
    pub document: u64,
    pub definition: Handle,
    pub epoch: u64,
    pub original: Option<TableView>,
    pub must_match: bool,
    pub columns: Vec<Column>,
    pub properties: Vec<Column>,
    pub selected_property: Option<usize>,
    pub rows: Vec<Vec<String>>,
    pub error: Option<String>,
    pub notice: Option<String>,
    /// `OK` refused the table and the dialog now offers to discard and close.
    pub confirm_close: bool,
}

/// How a cell of `column` reads: a distance or a position is a length in
/// the drawing's unit; the angle is held and shown in radians, so it reads
/// a plain number with arithmetic; a flip state is a whole number.
pub fn column_kind(column: &Column) -> crate::entities::entry::EntryKind {
    match column.connection_name.to_ascii_lowercase().as_str() {
        "updateddistance" | "updatedx" | "updatedy" | "updatedbase" | "updatedbasex"
        | "updatedbasey" | "updatedend" | "updatedendx" | "updatedendy" => {
            crate::entities::entry::LENGTH
        }
        "updatedflip" => crate::entities::entry::EntryKind::Count,
        _ => crate::entities::entry::EntryKind::Scalar,
    }
}

/// A typed cell of `column`, read as [`column_kind`] says.
pub fn read_cell(column: &Column, text: &str) -> Option<f64> {
    crate::entities::entry::parse_entry(text, column_kind(column))
        .ok()
        .filter(|value| value.is_finite())
}

impl State {
    pub fn edit(&mut self, action: Action) {
        self.error = None;
        self.notice = None;
        self.confirm_close = false;
        match action {
            Action::Property(index) if index < self.properties.len() => {
                self.selected_property = Some(index);
                return;
            }
            _ => {}
        }
        match action {
            Action::AddProperty => {
                let Some(property) = self.selected_property.and_then(|i| self.properties.get(i))
                else {
                    return;
                };
                if self.columns.len() >= 64
                    || self.columns.iter().any(|c| {
                        c.node_id == property.node_id
                            && c.connection_name == property.connection_name
                    })
                {
                    return;
                }
                for row in &mut self.rows {
                    row.push("0".into());
                }
                self.columns.push(property.clone());
                self.selected_property = None;
            }
            Action::RemoveProperty(index) if index < self.columns.len() => {
                self.columns.remove(index);
                for row in &mut self.rows {
                    if index < row.len() {
                        row.remove(index);
                    }
                }
            }
            Action::Cell(row, col, value)
                if row < self.rows.len()
                    && col < self.columns.len()
                    && col < self.rows[row].len() =>
            {
                self.rows[row][col] = value;
            }
            Action::AddRow if !self.columns.is_empty() && self.rows.len() < 1000 => {
                self.rows.push(vec!["0".into(); self.columns.len()]);
            }
            Action::MustMatch(value) => self.must_match = value,
            Action::DeleteRow(row) if row < self.rows.len() => {
                self.rows.remove(row);
            }
            _ => {}
        }
    }
}

pub fn view(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let send = |a| Message::BlockWindows(BlockWindowsMsg::PropertiesTable(a));
    let cols = state.columns.len();
    let rows = state.rows.len();
    let mut headings = row![text(" ").width(28)].spacing(6);
    for (index, column_binding) in state.columns.iter().enumerate() {
        let mut header = column![text(column_binding.display_name.clone()).size(13)];
        header = header.push(
            button(text(crate::t!("Remove").into_owned()).size(11))
                .on_press(send(Action::RemoveProperty(index))),
        );
        headings = headings.push(container(header.spacing(4)).width(160));
    }
    let mut grid = column![headings].spacing(7);
    for (row_index, row_values) in state.rows.iter().enumerate() {
        let mut cells = row![text((row_index + 1).to_string()).width(28)].spacing(6);
        for col_index in 0..cols {
            let value = row_values.get(col_index).map_or("", String::as_str);
            let input = text_input("", value)
                .on_input(move |v| send(Action::Cell(row_index, col_index, v)))
                .width(160);
            // Each cell shows the check of the shared number field, read
            // as its column's kind.
            cells = cells.push(match state.columns.get(col_index) {
                Some(column) => crate::ui::style::panel_look::number_checked(
                    input,
                    value,
                    column_kind(column),
                    crate::ui::style::form::field_style,
                ),
                None => input.style(crate::ui::style::form::field_style).into(),
            });
        }
        cells = cells.push(
            button(text(crate::t!("Delete").into_owned()))
                .on_press(send(Action::DeleteRow(row_index))),
        );
        grid = grid.push(cells);
    }
    let available = state
        .properties
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            !state
                .columns
                .iter()
                .any(|c| c.node_id == p.node_id && c.connection_name == p.connection_name)
        })
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    let main = container(
        column![
            row![
                pick_list(state.selected_property, available, |i: &usize| state
                    .properties[*i]
                    .display_name
                    .clone())
                .on_select(move |i| send(Action::Property(i)))
                .placeholder(crate::t!("Choose input property").into_owned())
                .width(Fill),
                button(text(crate::t!("Add Property").into_owned()))
                    .on_press_maybe(state.selected_property.map(|_| send(Action::AddProperty)))
            ]
            .spacing(8),
            text(
                crate::t!("Bind Linear or Polar parameters. Existing table columns are retained.")
                    .into_owned()
            )
            .size(12),
            scrollable(grid)
                .direction(scrollable::Direction::Both {
                    vertical: Default::default(),
                    horizontal: Default::default()
                })
                .height(Fill)
                .width(Fill),
            row![
                button(text(crate::t!("Add Row").into_owned()))
                    .on_press_maybe((cols > 0 && rows < 1000).then_some(send(Action::AddRow))),
                Space::new().width(Fill)
            ]
            .spacing(8),
            iced::widget::checkbox(state.must_match)
                .label(crate::t!("Block properties must match a row in the table").into_owned())
                .on_toggle(move |value| send(Action::MustMatch(value))),
            text(state.error.clone().unwrap_or_default())
                .size(12)
                .style(text::danger),
            text(state.notice.clone().unwrap_or_default()).size(12),
            row![
                Space::new().width(Fill),
                button(text(crate::t!("OK").into_owned()))
                    .on_press(crate::ui::style::form::on_enter(send(Action::Apply)))
                    .style(button::primary),
                button(text(crate::t!("Cancel").into_owned())).on_press(Message::CloseModal)
            ]
            .spacing(8),
        ]
        .spacing(12),
    )
    .padding(16)
    .width(sizing.width)
    .height(sizing.height);
    if !state.confirm_close {
        return main.into();
    }
    crate::ui::modal::discard_guard(
        main,
        Message::BlockWindows(BlockWindowsMsg::PropertiesTable(Action::DiscardClose)),
        Message::BlockWindows(BlockWindowsMsg::PropertiesTable(Action::KeepEditing)),
    )
}

#[cfg(test)]
mod typed_unit_tests {
    use super::read_cell;
    use crate::entities::common::{set_unit_context, unit_context, UnitContext};
    use crate::scene::block_properties_table::Column;

    fn column(name: &str) -> Column {
        Column {
            handle: document::Handle::NULL,
            node_id: 1,
            connection_name: name.into(),
            display_name: name.into(),
            type_code: 0,
        }
    }

    #[test]
    fn a_cell_reads_as_its_column() {
        let saved = unit_context();
        set_unit_context(UnitContext {
            insunits: 4,
            ..saved
        });
        let distance = read_cell(&column("UpdatedDistance"), "2cm");
        let angle = read_cell(&column("UpdatedAngle"), "=1/2");
        let angle_unit = read_cell(&column("UpdatedAngle"), "2cm");
        let flip = read_cell(&column("UpdatedFlip"), "0.5");
        set_unit_context(saved);
        assert_eq!(distance, Some(20.0));
        // The angle is held in radians: a plain number stays radians.
        assert_eq!(angle, Some(0.5));
        assert_eq!(angle_unit, None);
        assert_eq!(flip, None, "a flip state is 0 or 1");
    }
}
