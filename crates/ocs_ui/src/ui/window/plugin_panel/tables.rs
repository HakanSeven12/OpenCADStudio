//! The tables of a palette-style dock panel: those the user types in and
//! those whose rows the host serves.

use super::*;
use iced::widget::column;

impl PluginPanelState {
    /// A table the user types in: its title, its header, its rows in a bounded
    /// box, and Add row.
    pub(super) fn palette_table<'a>(
        &'a self,
        id: &'a str,
        table: PaletteTable<'a>,
        is_disabled: bool,
    ) -> Element<'a, Message> {
        let PaletteTable { label, allow_add, .. } = table;
        let panel_id = self.def.id.clone();
        let sort = self.table_sorts.get(id);
        let mut table_col = column![].spacing(km::TOOL_GAP).width(Fill);

        if let Some(lbl) = label {
            table_col = table_col.push(
                text(lbl)
                    .size(ui_text::UI)
                    .line_height(ui_text::line())
                    .font(kit::SEMIBOLD),
            );
        }

        // Table headers, as the kit's column header: surface_raised,
        // semibold titles, 1 px palette-body lines between them.
        let header_row = self.table_header(id, table);

        // Table data rows: plain text until hovered or typed in,
        // 1 px lines between rows and cells.
        let current_rows = self.table_values.get(id);
        let mut rows_list = column![header_row].spacing(km::line()).width(Fill);

        if let Some(rows) = current_rows {
            for r_idx in display_order(rows, sort) {
                rows_list = rows_list.push(self.table_row(id, table, r_idx, &rows[r_idx], is_disabled));
            }
        }

        let grid_container = grid_box(rows_list, current_rows.map_or(0, |rows| rows.len()));

        table_col = table_col.push(grid_container);

        if allow_add {
            let pid = panel_id.clone();
            let tid = id.to_string();
            table_col = table_col.push(
                row![
                    Space::new().width(Fill),
                    kit::text_button(
                        crate::t!("Add row").into_owned(),
                        (!is_disabled).then(|| Message::PluginPanel(PluginPanelMsg::TableAddRow(pid, tid))),
                        false,
                    )
                ]
                .width(Fill),
            );
        }

        table_col.into()
    }

    /// The titles of a table's columns, sorting it where the plugin lets them.
    fn table_header<'a>(&'a self, id: &'a str, table: PaletteTable<'a>) -> Row<'a, Message> {
        let PaletteTable { headers, allow_delete, .. } = table;
        let panel_id = self.def.id.clone();
        let sort = self.table_sorts.get(id);
        let widths = self.def.column_widths.get(id);
        let can_sort = self.def.sortable_tables.iter().any(|t| t == id);
        let mut header_row = row![]
            .spacing(km::line())
            .align_y(iced::Alignment::Center)
            .width(Fill);
        for (c_idx, h) in headers.iter().enumerate() {
            let title = text(h)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .font(kit::SEMIBOLD)
                .wrapping(iced::widget::text::Wrapping::None);
            let header = container(header_title(title.into(), sort, c_idx))
                .padding([0.0, km::CELL_PAD_X])
                .height(Length::Fixed(km::ROW_H))
                .align_y(iced::Alignment::Center)
                .width(column_width(widths, c_idx))
                .clip(true)
                .style(|theme: &Theme| container::Style {
                    background: Some(iced::Background::Color(chrome::surface_raised(
                        theme,
                    ))),
                    ..Default::default()
                });
            let on_sort =
                can_sort.then(|| sort_message(Some(panel_id.as_str()), id, c_idx));
            header_row = header_row.push(crate::ui::kit::tooltip(
                sortable(header.into(), on_sort),
                h.as_str(),
                crate::ui::kit::TipPosition::Bottom,
            ));
        }
        if allow_delete {
            header_row = header_row.push(
                container(Space::new().width(km::BAR_BUTTON).height(km::ROW_H)).style(
                    |theme: &Theme| container::Style {
                        background: Some(iced::Background::Color(chrome::surface_raised(
                            theme,
                        ))),
                        ..Default::default()
                    },
                ),
            );
        }
        header_row
    }

    /// A row of a table: its cells, and the button that removes it.
    fn table_row<'a>(
        &'a self,
        id: &'a str,
        table: PaletteTable<'a>,
        r_idx: usize,
        row_cells: &'a [String],
        is_disabled: bool,
    ) -> MouseArea<'a, Message> {
        let PaletteTable { kinds, allow_delete, .. } = table;
        let panel_id = self.def.id.clone();
        let widths = self.def.column_widths.get(id);
        let mut r_widget = row![]
            .spacing(km::line())
            .align_y(iced::Alignment::Center)
            .width(Fill);
        for (c_idx, cell_text) in row_cells.iter().enumerate() {
            let pid = panel_id.clone();
            let tid = id.to_string();
            let mut ti = text_input("", cell_text.as_str())
                .style(cell_field_style)
                .padding(kit::FIELD_PAD)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .width(Fill);
            let change = move |val| {
                Message::PluginPanel(PluginPanelMsg::TableCellChange(
                    pid.clone(),
                    tid.clone(),
                    r_idx,
                    c_idx,
                    val,
                ))
            };
            if !is_disabled {
                ti = ti.on_input(change.clone()).on_submit(enter_stays());
            }
            let cell = typed_table_cell(
                kinds.get(c_idx),
                cell_text,
                kit::undoing(ti, cell_text, (!is_disabled).then(|| change.clone())),
                is_disabled,
                ui_text::UI,
                change,
                Message::PluginPanel(PluginPanelMsg::TableFillColumn(
                    panel_id.clone(),
                    id.to_string(),
                    r_idx,
                    c_idx,
                )),
            );
            r_widget = r_widget.push(body_cell(cell, column_width(widths, c_idx)));
        }
        if allow_delete {
            let pid = panel_id.clone();
            let tid = id.to_string();
            let del_btn = button(
                container(crate::ui::icons::tinted(
                    crate::ui::icons::CLOSE,
                    km::BAR_ICON,
                    chrome::text,
                ))
                .center(Fill),
            )
            .on_press_maybe(
                (!is_disabled)
                    .then(|| Message::PluginPanel(PluginPanelMsg::TableRemoveRow(pid, tid, r_idx))),
            )
            .width(Length::Fixed(km::BAR_BUTTON))
            .height(Length::Fixed(km::ROW_H))
            .padding(0)
            .style(kit::flat_button_style(false));
            r_widget = r_widget.push(body_cell(del_btn, Length::Shrink));
        }
        mouse_area(r_widget).on_press(Message::PluginPanel(PluginPanelMsg::TableRowClick(
            panel_id.clone(),
            id.to_string(),
            r_idx,
        )))
    }
}

/// A table as its control describes it.
#[derive(Clone, Copy)]
pub(super) struct PaletteTable<'a> {
    pub(super) label: Option<&'a String>,
    pub(super) headers: &'a [String],
    pub(super) kinds: &'a [TableColumnKind],
    pub(super) allow_add: bool,
    pub(super) allow_delete: bool,
}

/// The rows of a table in the box they scroll in.
fn grid_box<'a>(rows_list: Column<'a, Message>, row_count: usize) -> Container<'a, Message> {
    // A long table scrolls inside a bounded box: laid out at full
    // height, a 1000-row result table made every repaint allocate a
    // full-content buffer and ran the machine out of memory.
    let grid_height = if row_count > TABLE_SHRINK_ROWS {
        Length::Fixed(TABLE_MAX_HEIGHT_PX)
    } else {
        Length::Shrink
    };
    container(
        scrollable(rows_list)
            .direction(scrollable::Direction::Vertical(
                scrollable::Scrollbar::new()
                    .width(km::SCROLLBAR_W)
                    .scroller_width(km::SCROLL_THUMB_W),
            ))
            .style(kit::scroll_style)
            .height(grid_height)
            .width(Fill),
    )
    .padding(km::line())
    .style(|theme: &Theme| container::Style {
        background: Some(iced::Background::Color(chrome::surface_raised(theme))),
        ..Default::default()
    })
    .width(Fill)
}

/// The empty projection a host-paged table renders from before its first
/// page is served: one shared, never-mutated default.
fn empty_host_table_view() -> &'static HostTableViewState {
    static EMPTY: std::sync::OnceLock<HostTableViewState> = std::sync::OnceLock::new();
    EMPTY.get_or_init(HostTableViewState::default)
}

/// What a value cell of a host-paged table shows: the text typed in the
/// cell while there is one, else the value the host served for it. A commit
/// reads the typed text only, so an untouched cell commits nothing.
pub(super) fn cell_shown(drafts: &HashMap<String, String>, draft_key: &str, served: &str) -> String {
    drafts
        .get(draft_key)
        .cloned()
        .unwrap_or_else(|| served.to_owned())
}

/// A host-paged table (api v51, S08): the header row, the host-served rows
/// of the bounded window, and the fetch status. The host writes the
/// projection; this view only reads it. The key column renders as the row's
/// activation affordance (a double click activates the row); every other
/// cell is a field whose Enter commits — a directly bound column is written
/// by the host, another column reaches the panel's owner as a `table_edit`
/// action. A draft never commits by itself: leaving the cell drops it.
/// Shared by the palette-style panel view and the form-style renderer.
pub(crate) fn host_paged_table_body<'a>(
    panel_id: &str,
    id: &str,
    label: Option<&'a String>,
    columns: &'a [ocs_plugin_api::dialog::HostTableColumn],
    key_column: &str,
    tree: bool,
    state: Option<&'a HostTableViewState>,
) -> Element<'a, Message> {
    let state = state.unwrap_or_else(|| empty_host_table_view());
    let mut table_col = column![].spacing(km::TOOL_GAP).width(Fill);

    if let Some(lbl) = label {
        table_col = table_col.push(
            text(lbl)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .font(kit::SEMIBOLD),
        );
    }

    // Header row, like the static table tier's.
    let header_row = host_table_header(columns, tree);

    // The served rows: the key cell is the activation affordance, the
    // other cells are fields that commit on Enter.
    let mut rows_list = column![header_row].spacing(km::line()).width(Fill);
    for (r_idx, served) in state.rows.iter().enumerate() {
        let mut r_widget = row![]
            .spacing(km::line())
            .align_y(iced::Alignment::Center)
            .width(Fill);
        if tree {
            let affordance = expand_button(
                panel_id,
                id,
                r_idx,
                served,
                state.expanded.contains(&served.key),
            );
            r_widget = r_widget.push(body_cell(affordance, Length::Shrink));
        }
        let indent = Padding {
            left: indent_value(served.depth),
            ..Padding::ZERO
        };
        for (c_idx, column) in columns.iter().enumerate() {
            let cell_text = served.cells.get(c_idx).map(String::as_str).unwrap_or("");
            let pid = panel_id.to_string();
            let tid = id.to_string();
            let cell: Element<'a, Message> = if column.id == key_column {
                button(
                    container(
                        text(cell_text)
                            .size(ui_text::UI)
                            .line_height(ui_text::line())
                            .wrapping(iced::widget::text::Wrapping::None),
                    )
                    .padding([0.0, km::CELL_PAD_X])
                    .center_y(Length::Fixed(km::ROW_H))
                    .width(Fill),
                )
                .on_press(Message::PluginPanel(PluginPanelMsg::HostTableRowClick(
                    pid, tid, r_idx,
                )))
                .width(Fill)
                .height(Length::Fixed(km::ROW_H))
                .padding(0)
                .style(kit::flat_button_style(false))
                .into()
            } else {
                let draft_key = format!("{r_idx}:{c_idx}");
                let draft = cell_shown(&state.drafts, &draft_key, cell_text);
                let (pid_input, tid_input) = (pid.clone(), tid.clone());
                let (pid_submit, tid_submit) = (pid, tid);
                let on_input = move |val| {
                    Message::PluginPanel(PluginPanelMsg::HostTableCellDraft(
                        pid_input.clone(),
                        tid_input.clone(),
                        r_idx,
                        c_idx,
                        val,
                    ))
                };
                let field = text_input("", draft.as_str())
                    .style(cell_field_style)
                    .padding(kit::FIELD_PAD)
                    .size(ui_text::UI)
                    .line_height(ui_text::line())
                    .width(Fill)
                    .on_input(on_input.clone())
                    .on_submit(Message::PluginPanel(PluginPanelMsg::HostTableCellCommit(
                        pid_submit, tid_submit, r_idx, c_idx,
                    )));
                kit::undoing(field, draft.as_str(), Some(on_input))
            };
            r_widget = r_widget.push(container(cell).padding(indent).width(Fill));
        }
        rows_list = rows_list.push(r_widget);
    }

    let row_count = state.rows.len();
    let grid_container = grid_box(rows_list, row_count);

    table_col = table_col.push(grid_container);

    // The fetch status: what the last page fetch answered, the served
    // window against the true total, and the next page when one exists.
    if let Some(status) = &state.status {
        table_col = table_col.push(
            text(status)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .style(move |theme: &Theme| iced::widget::text::Style {
                    color: Some(chrome::muted(theme)),
                })
                .wrapping(iced::widget::text::Wrapping::Word),
        );
    }
    let total_suffix = state.total.map_or_else(String::new, |total| {
        format!(" of {total}")
    });
    if row_count > 0 || state.total.is_some() {
        table_col = table_col.push(
            text(format!("{row_count}{total_suffix} rows"))
                .size(ui_text::UI)
                .line_height(ui_text::line()),
        );
    }
    if !state.complete {
        let pid = panel_id.to_string();
        let tid = id.to_string();
        table_col = table_col.push(
            row![
                Space::new().width(Fill),
                kit::text_button(
                    crate::t!("Show more").into_owned(),
                    Some(Message::PluginPanel(PluginPanelMsg::HostTableFetchNext(
                        pid, tid
                    ))),
                    false,
                )
            ]
            .width(Fill),
        );
    }

    table_col.into()
}

/// The titles of a host-paged table's columns, after the room of the button
/// that shows a row's children.
fn host_table_header<'a>(
    columns: &'a [ocs_plugin_api::dialog::HostTableColumn],
    tree: bool,
) -> Row<'a, Message> {
    let mut header_row = row![]
        .spacing(km::line())
        .align_y(iced::Alignment::Center)
        .width(Fill);
    if tree {
        header_row = header_row.push(container(Space::new().width(km::BAR_BUTTON)).height(km::ROW_H));
    }
    for column in columns {
        header_row = header_row.push(
            container(
                text(&column.label)
                    .size(ui_text::UI)
                    .line_height(ui_text::line())
                    .font(kit::SEMIBOLD)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .padding([0.0, km::CELL_PAD_X])
            .height(Length::Fixed(km::ROW_H))
            .align_y(iced::Alignment::Center)
            .width(Fill)
            .clip(true)
            .style(|theme: &Theme| container::Style {
                background: Some(iced::Background::Color(chrome::surface_raised(theme))),
                ..Default::default()
            }),
        );
    }
    header_row
}

/// The button that shows or hides a row's children; a blank one where there
/// are none.
fn expand_button<'a>(
    panel_id: &str,
    id: &str,
    r_idx: usize,
    served: &HostTableRowView,
    expanded: bool,
) -> Button<'a, Message> {
    let pid = panel_id.to_string();
    let tid = id.to_string();
    if served.expandable || expanded {
        button(
            container(text(if expanded { "▾" } else { "▸" }).size(ui_text::UI))
                .center(Fill),
        )
        .on_press_maybe(served.expandable.then(|| {
            Message::PluginPanel(PluginPanelMsg::HostTableExpand(
                pid, tid, r_idx,
            ))
        }))
        .width(Length::Fixed(km::BAR_BUTTON))
        .height(Length::Fixed(km::ROW_H))
        .padding(0)
        .style(kit::flat_button_style(false))
    } else {
        button(container(Space::new().width(Fill)))
            .width(Length::Fixed(km::BAR_BUTTON))
            .height(Length::Fixed(km::ROW_H))
            .padding(0)
            .style(kit::flat_button_style(false))
    }
}

fn indent_value(depth: u8) -> f32 {
    km::CELL_PAD_X * f32::from(depth) * 1.5
}

/// The direct-edit fields of api v51, under the table they belong to: the
/// field-level reasons of the op the last cell commit ran, then its
/// summary's key figures. Empty lists render nothing.
pub(super) fn host_edit_fields_view<'a>(
    cell_errors: &'a [ocs_plugin_api::dialog::PanelCellError],
    kpis: &'a [ocs_plugin_api::dialog::PanelKpi],
) -> Element<'a, Message> {
    let mut col = column![].spacing(km::line()).width(Fill);
    for error in cell_errors {
        let where_text = if error.path.is_empty() {
            String::new()
        } else {
            format!("{}: ", error.path)
        };
        col = col.push(
            text(format!("{where_text}{} ({})", error.message, error.code))
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .style(|theme: &Theme| iced::widget::text::Style {
                    color: Some(chrome::danger(theme)),
                })
                .wrapping(iced::widget::text::Wrapping::Word),
        );
    }
    if !kpis.is_empty() {
        let figures = kpis
            .iter()
            .map(|kpi| format!("{}: {}", kpi.label, kpi.value))
            .collect::<Vec<_>>()
            .join("   ");
        col = col.push(
            text(figures)
                .size(ui_text::UI)
                .line_height(ui_text::line())
                .font(kit::SEMIBOLD)
                .wrapping(iced::widget::text::Wrapping::Word),
        );
    }
    col.into()
}

/// A table cell on the surface, one row high.
fn body_cell<'a>(content: impl Into<Element<'a, Message>>, width: Length) -> Element<'a, Message> {
    container(content)
        .height(Length::Fixed(km::ROW_H))
        .width(width)
        .style(|theme: &Theme| container::Style {
            background: Some(iced::Background::Color(chrome::surface(theme))),
            ..Default::default()
        })
        .into()
}

/// A table cell's field: plain text until hovered or typed in.
fn cell_field_style(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = kit::field_style(theme, status);
    if matches!(
        status,
        text_input::Status::Active | text_input::Status::Disabled
    ) {
        style.background = iced::Background::Color(iced::Color::TRANSPARENT);
        style.border.color = iced::Color::TRANSPARENT;
    }
    style
}
