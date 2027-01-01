//! A plugin table's column widths and its display sort (API v63). The sort
//! orders the rows on screen only: each row keeps its index in the rows the
//! plugin sent, so every message and value names it as before.

use std::cmp::Ordering;

use iced::widget::{mouse_area, row};

use super::*;

/// The column and direction (`true` descending) each sorted table shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TableSorts(HashMap<String, (usize, bool)>);

impl TableSorts {
    /// A header click: a new column sorts ascending, the sorted column
    /// turns around.
    pub fn toggle(&mut self, table: &str, column: usize) {
        let descending = match self.0.get(table) {
            Some(&(sorted, descending)) if sorted == column => !descending,
            _ => false,
        };
        self.0.insert(table.to_string(), (column, descending));
    }

    pub fn get(&self, table: &str) -> Option<(usize, bool)> {
        self.0.get(table).copied()
    }
}

/// The indices of `rows` in the order they show: as sent, or by the cells
/// of the sorted column, numbers by value and text ignoring case. Equal
/// cells keep the plugin's order.
pub fn display_order(rows: &[Vec<String>], sort: Option<(usize, bool)>) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    if let Some((column, descending)) = sort {
        let cell = |row: usize| rows[row].get(column).map_or("", String::as_str);
        order.sort_by(|&a, &b| {
            let ordering = compare_cells(cell(a), cell(b));
            if descending {
                ordering.reverse()
            } else {
                ordering
            }
        });
    }
    order
}

fn compare_cells(a: &str, b: &str) -> Ordering {
    match (plugin_number(a), plugin_number(b)) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        _ => a.to_lowercase().cmp(&b.to_lowercase()),
    }
}

/// The width of column `column` from the table's relative `widths`.
pub fn column_width(widths: Option<&Vec<u16>>, column: usize) -> Length {
    let weight = widths.and_then(|w| w.get(column)).copied().unwrap_or(1);
    Length::FillPortion(weight.max(1))
}

/// A header's title, with the host's sort arrow when its column is the
/// sorted one.
pub(crate) fn header_title<'a>(
    title: Element<'a, Message>,
    sort: Option<(usize, bool)>,
    column: usize,
) -> Element<'a, Message> {
    match sort {
        Some((sorted, descending)) if sorted == column => row![
            title,
            crate::ui::icons::themed_arrow_toggle(
                !descending,
                crate::ui::style::kit_metrics::CARET
            )
        ]
        .spacing(4)
        .align_y(iced::Alignment::Center)
        .into(),
        _ => title,
    }
}

/// `header`, sorting its table by its column on a click when `on_sort`.
pub(crate) fn sortable<'a>(
    header: Element<'a, Message>,
    on_sort: Option<Message>,
) -> Element<'a, Message> {
    match on_sort {
        Some(message) => mouse_area(header)
            .on_press(message)
            .interaction(iced::mouse::Interaction::Pointer)
            .into(),
        None => header,
    }
}

/// The message a header click sends in a dialog (`panel_id` `None`) or a
/// panel.
pub(crate) fn sort_message(panel_id: Option<&str>, table: &str, column: usize) -> Message {
    match panel_id {
        Some(p) => Message::PluginPanel(PluginPanelMsg::TableSort(
            p.to_string(),
            table.to_string(),
            column,
        )),
        None => Message::PluginDialog(PluginDialogMsg::TableSort(table.to_string(), column)),
    }
}

/// The column a table is sorted by, and whether upwards.
type ShownSort = Option<(usize, bool)>;

impl<'a> FormControlView<'a> {
    /// The table `id`'s display sort, column widths and header click.
    pub(super) fn table_columns(
        &self,
        id: &str,
    ) -> (
        ShownSort,
        Option<&'a Vec<u16>>,
        impl Fn(usize) -> Option<Message> + use<'a>,
    ) {
        let can_sort = self.sortable_tables.iter().any(|t| t == id);
        let panel = self.panel_id;
        let table = id.to_string();
        let on_sort = move |column| can_sort.then(|| sort_message(panel, &table, column));
        (
            self.table_sorts.get(id),
            self.column_widths.get(id),
            on_sort,
        )
    }
}
