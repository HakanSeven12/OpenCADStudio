//! The rows the Properties palette shows for a table or its picked cells.

use super::*;
use crate::entities::common::edit_prop as edit;
use document::entities::table::{
    BreakOptionFlags, CellEdgeFlags, CellStateFlags, CellStyle, CellStylePropertyFlags as P,
};
use document::types::Color;

/// The cells a picked range holds, each merged block once (by its top left
/// cell), as (row, column).
pub(super) fn range_owner_cells(
    table: &Table,
    range: (usize, usize, usize, usize),
) -> Vec<(usize, usize)> {
    if table.rows.is_empty() || table.columns.is_empty() {
        return Vec::new();
    }
    let (r0, c0, r1, c1) = widen_to_merged(table, range);
    let (r1, c1) = (
        r1.min(table.rows.len() - 1),
        c1.min(table.columns.len() - 1),
    );
    let mut owners = Vec::new();
    for row in r0..=r1 {
        for column in c0..=c1 {
            let (o0, oc, _, _) = widen_to_merged(table, (row, column, row, column));
            if (o0, oc) == (row, column) {
                owners.push((row, column));
            }
        }
    }
    owners
}

/// A row's value when the picked cells disagree on it.
fn varies_value(value: &PropValue) -> PropValue {
    const VARIES: &str = crate::entities::common::VARIES_LABEL;
    match value {
        PropValue::EditText(_) => PropValue::EditText(VARIES.into()),
        PropValue::EditNumber(_, kind) => PropValue::EditNumber(VARIES.into(), *kind),
        PropValue::PlainText(_) => PropValue::PlainText(VARIES.into()),
        PropValue::ReadOnly(_) => PropValue::ReadOnly(VARIES.into()),
        PropValue::Choice { options, .. } => PropValue::Choice {
            selected: VARIES.into(),
            options: options.clone(),
        },
        PropValue::ColorChoice(_) => PropValue::ColorVaries,
        PropValue::FieldLwChoice { field, .. } => PropValue::FieldLwVaries { field },
        PropValue::BoolToggle { .. } => PropValue::ReadOnly(VARIES.into()),
        other => other.clone(),
    }
}

/// The panel rows of a picked range of two or more cells: each cell's own
/// rows, a row kept as is where all agree, else *VARIES*. None for a single
/// cell (a merged block counts as one) or no range.
fn range_cell_properties(table: &Table, text_style_names: &[String]) -> Option<Vec<PropSection>> {
    let range = prop_cell_range()?;
    let owners = range_owner_cells(table, range);
    if owners.len() < 2 {
        return None;
    }
    let columns = table.columns.len();
    let saved_cell = prop_current_cell();
    let mut merged: Option<Vec<PropSection>> = None;
    for (row, column) in owners {
        set_prop_cell_range(Some((row, column, row, column)));
        set_prop_current_cell(row * columns + column);
        let sections = table.geometry_properties(text_style_names);
        match merged.as_mut() {
            None => merged = Some(sections),
            Some(acc) => {
                for section in acc.iter_mut() {
                    let Some(other) = sections.iter().find(|s| s.title == section.title) else {
                        continue;
                    };
                    for prop in section.props.iter_mut() {
                        let differs = other
                            .props
                            .iter()
                            .find(|o| o.field == prop.field)
                            .is_some_and(|o| o.value != prop.value);
                        if differs {
                            prop.value = varies_value(&prop.value);
                        }
                    }
                }
            }
        }
    }
    set_prop_cell_range(Some(range));
    set_prop_current_cell(saved_cell);
    merged
}

fn toggle(label: &str, field: &'static str, value: bool, enabled: bool) -> Property {
    Property {
        label: label.into(),
        field,
        value: if enabled {
            PropValue::BoolToggle { field, value }
        } else {
            PropValue::ReadOnly(if value { t!("Yes") } else { t!("No") }.into_owned())
        },
    }
}

fn choice(
    label: &str,
    field: &'static str,
    selected: String,
    options: Vec<String>,
    enabled: bool,
) -> Property {
    Property {
        label: label.into(),
        field,
        value: if enabled {
            PropValue::Choice { selected, options }
        } else {
            PropValue::ReadOnly(selected)
        },
    }
}

fn number(label: &str, field: &'static str, value: f64, enabled: bool) -> Property {
    if enabled {
        edit(label, field, value)
    } else {
        ro(label, field, crate::entities::common::format_length(value))
    }
}

fn text(label: &str, field: &'static str, value: String, enabled: bool) -> Property {
    Property {
        label: label.into(),
        field,
        value: if enabled {
            PropValue::PlainText(value)
        } else {
            PropValue::ReadOnly(value)
        },
    }
}

fn color(label: &str, field: &'static str, value: Color, enabled: bool) -> Property {
    Property {
        label: label.into(),
        field,
        value: if enabled {
            PropValue::ColorChoice(value)
        } else {
            PropValue::ReadOnly(match value {
                Color::None => "None".to_string(),
                Color::ByLayer => "ByLayer".to_string(),
                Color::ByBlock => "ByBlock".to_string(),
                Color::Index(index) => index.to_string(),
                Color::Rgb { r, g, b } => format!("{r},{g},{b}"),
            })
        },
    }
}

const ALIGNMENTS: [&str; 9] = [
    "Top Left",
    "Top Center",
    "Top Right",
    "Middle Left",
    "Middle Center",
    "Middle Right",
    "Bottom Left",
    "Bottom Center",
    "Bottom Right",
];

fn alignment_names() -> Vec<String> {
    ALIGNMENTS.iter().map(|name| name.to_string()).collect()
}

const ROLES: [&str; 3] = ["Title", "Header", "Data"];

fn role_names() -> Vec<String> {
    ROLES.iter().map(|name| name.to_string()).collect()
}

fn role_name(kind: u8) -> String {
    ROLES[kind.min(2) as usize].to_string()
}

/// The name of the row role a style id stands for (1 to 3).
fn explicit_role(id: i32) -> Option<String> {
    (1..=3).contains(&id).then(|| role_name((id - 1) as u8))
}

/// The colour names of the panel, with `current` when it is none of them.
fn named_colors(current: String) -> Vec<String> {
    let mut options: Vec<String> = CELL_COLOR_NAMES
        .iter()
        .map(|name| name.to_string())
        .collect();
    if !options.contains(&current) {
        options.push(current);
    }
    options
}

/// The current cell and what its rows show.
struct CellRows<'a> {
    table: &'a Table,
    text_style_names: &'a [String],
    cell_count: usize,
    cell_index: usize,
    cell_row: usize,
    cell_column: usize,
    table_row: Option<&'a document::entities::table::TableRow>,
    cell: Option<&'a document::entities::table::TableCell>,
    content_editable: bool,
    format_editable: bool,
    immutable_lock: bool,
    /// The table's margins, for a cell without its own.
    horizontal_margin: f64,
    vertical_margin: f64,
}

impl<'a> CellRows<'a> {
    fn of(table: &'a Table, text_style_names: &'a [String]) -> Self {
        let columns = table.columns.len();
        let cell_count = table.rows.len().saturating_mul(columns);
        let cell_index = prop_current_cell().min(cell_count.saturating_sub(1));
        let cell_row = cell_index.checked_div(columns).unwrap_or(0);
        let cell_column = cell_index.checked_rem(columns).unwrap_or(0);
        let cell = table.cell(cell_row, cell_column);
        let state = cell.map(|cell| cell.state).unwrap_or_default();
        let legacy = table.legacy_style_override.as_ref();
        Self {
            table,
            text_style_names,
            cell_count,
            cell_index,
            cell_row,
            cell_column,
            table_row: table.rows.get(cell_row),
            cell,
            content_editable: !state
                .intersects(CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY),
            format_editable: !state
                .intersects(CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY),
            immutable_lock: state
                .intersects(CellStateFlags::CONTENT_READ_ONLY | CellStateFlags::FORMAT_READ_ONLY),
            horizontal_margin: legacy
                .and_then(|style| style.horizontal_cell_margin)
                .or_else(|| table.base_style.as_ref().map(|style| style.margin_left))
                .unwrap_or(0.06),
            vertical_margin: legacy
                .and_then(|style| style.vertical_cell_margin)
                .or_else(|| table.base_style.as_ref().map(|style| style.margin_top))
                .unwrap_or(0.06),
        }
    }

    /// The cell, row or column override that sets `property`.
    fn style_for(&self, property: P) -> Option<&'a CellStyle> {
        let (row, cell) = self.table_row.zip(self.cell)?;
        style_for_property(self.table, row, self.cell_column, cell, property)
    }

    /// The override that sets the border of `edge`.
    fn border(&self, edge: CellEdgeFlags) -> Option<&'a CellStyle> {
        let (row, cell) = self.table_row.zip(self.cell)?;
        style_for_border(self.table, row, self.cell_column, cell, edge)
    }

    /// The height the cell's text is drawn at (content format, inline
    /// whole-text height, then the style chain), not just the style's.
    fn shown_text_height(&self) -> f64 {
        self.table_row
            .zip(self.cell)
            .and_then(|(row, cell)| {
                shown_cell_text_height(self.table, row, self.cell_column, cell, None)
            })
            .unwrap_or(0.18)
    }

    fn alignment(&self) -> &'static str {
        let alignment = self.style_for(P::ALIGNMENT).map_or(5, |style| style.alignment);
        usize::try_from(alignment)
            .ok()
            .and_then(|number| number.checked_sub(1))
            .and_then(|index| ALIGNMENTS.get(index).copied())
            .unwrap_or("Middle Center")
    }

    /// The text turn in degrees.
    fn rotation(&self) -> f64 {
        self.style_for(P::ROTATION)
            .map(|style| style.rotation)
            .or_else(|| self.cell.map(|cell| cell.rotation))
            .unwrap_or(0.0)
            .to_degrees()
    }

    /// The text style's name and the names to choose from.
    fn text_style(&self) -> (String, Vec<String>) {
        let text_style = self
            .style_for(P::TEXT_STYLE)
            .map(|style| style.text_style_name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Standard".to_string());
        let mut available_text_styles = self.text_style_names.to_vec();
        if !available_text_styles
            .iter()
            .any(|name| name.eq_ignore_ascii_case(&text_style))
        {
            available_text_styles.insert(0, text_style.clone());
        }
        (text_style, available_text_styles)
    }

    fn cell_type_name(&self) -> &'static str {
        match self.cell.map(|cell| cell.cell_type) {
            Some(document::entities::table::CellType::Block) => "Block",
            _ => "Text",
        }
    }

    fn locking(&self) -> &'static str {
        match (!self.content_editable, !self.format_editable) {
            (false, false) => "Unlocked",
            (true, false) => "Content locked",
            (false, true) => "Format locked",
            (true, true) => "Content and format locked",
        }
    }

    /// The type of the cell's value.
    fn data_type(&self) -> &'static str {
        use document::entities::table::CellValueType;
        self.cell
            .and_then(|cell| cell.contents.first())
            .map(|content| match content.value.value_type {
                CellValueType::Long => "Integer",
                CellValueType::Double => "Decimal",
                CellValueType::Date => "Date",
                CellValueType::Point2D => "Point 2D",
                CellValueType::Point3D => "Point 3D",
                CellValueType::Handle => "Handle",
                _ => "Text",
            })
            .unwrap_or("Text")
    }

    /// Where the cell's format comes from.
    fn style_source(&self) -> &'static str {
        let column = self.table.columns.get(self.cell_column);
        if self.cell.and_then(|cell| cell.style.as_ref()).is_some() {
            "Cell override"
        } else if self.table_row.and_then(|row| row.style.as_ref()).is_some() {
            "Row override"
        } else if column.and_then(|column| column.style.as_ref()).is_some() {
            "Column override"
        } else {
            "Table style"
        }
    }

    /// The rows of the picked cells, the first picked cell's values standing
    /// for all.
    fn picked_cell(&self, range: (usize, usize, usize, usize)) -> PropSection {
        let table = self.table;
        let (r0, c0, r1, c1) = widen_to_merged(table, range);
        let span_width: f64 = table.columns[c0..=c1.min(table.columns.len() - 1)]
            .iter()
            .map(|column| column.width)
            .sum();
        let span_height: f64 = table.rows[r0..=r1.min(table.rows.len() - 1)]
            .iter()
            .map(|row| row.height)
            .sum();
        let mut cell_styles = vec!["By Row/Column".to_string()];
        cell_styles.extend(role_names());
        let mut column_styles = vec!["(none)".to_string()];
        column_styles.extend(role_names());
        let fill_name = match self.style_for(P::BACKGROUND_COLOR) {
            Some(style) if style.fill_enabled => cell_color_name(style.background_color),
            _ => "None".to_string(),
        };
        let mut fill_options = vec!["None".to_string()];
        fill_options.extend(
            named_colors(fill_name.clone())
                .into_iter()
                .filter(|o| o != "None"),
        );
        let mut props = vec![
            choice(
                t!("Cell style").as_ref(),
                "tbl_cell_style_name",
                self.cell.and_then(|cell| explicit_role(cell.style_id))
                    .unwrap_or_else(|| "By Row/Column".to_string()),
                cell_styles,
                self.format_editable,
            ),
            choice(
                t!("Row style").as_ref(),
                "tbl_cell_row_style",
                role_name(row_role_kind(self.table, false, false, r0)),
                role_names(),
                true,
            ),
            choice(
                t!("Column style").as_ref(),
                "tbl_cell_column_style",
                self.table
                    .columns
                    .get(c0)
                    .and_then(|column| explicit_role(column.style_id))
                    .unwrap_or_else(|| "(none)".to_string()),
                column_styles,
                true,
            ),
            number(
                t!("Cell width").as_ref(),
                "tbl_cell_width",
                span_width,
                true,
            ),
            number(
                t!("Cell height").as_ref(),
                "tbl_cell_height",
                span_height,
                true,
            ),
            choice(
                t!("Alignment").as_ref(),
                "tbl_cell_alignment",
                self.alignment().to_string(),
                alignment_names(),
                self.format_editable,
            ),
            choice(
                t!("Background fill").as_ref(),
                "tbl_cell_bg",
                fill_name,
                fill_options,
                self.format_editable,
            ),
        ];
        props.extend(self.picked_border_rows());
        PropSection {
            title: t!("Cell").into_owned(),
            props,
        }
    }

    /// The borders, margins and lock of the picked cells.
    fn picked_border_rows(&self) -> Vec<Property> {
        let border = self.border(CellEdgeFlags::TOP);
        let border_color = border.map_or(Color::ByBlock, |s| s.top_border.color);
        let border_lw = border.map_or(document::types::LineWeight::ByBlock, |s| {
            s.top_border.line_weight
        });
        let linked = self
            .cell
            .is_some_and(|cell| cell.has_linked_data || cell.data_link_handle.is_some());
        vec![
            choice(
                t!("Border color").as_ref(),
                "tbl_cell_border_color",
                cell_color_name(border_color),
                named_colors(cell_color_name(border_color)),
                self.format_editable,
            ),
            Property {
                label: t!("Border lineweight").into_owned(),
                field: "tbl_cell_border_lw",
                value: if self.format_editable {
                    PropValue::FieldLwChoice {
                        field: "tbl_cell_border_lw",
                        value: border_lw,
                    }
                } else {
                    PropValue::ReadOnly(format!("{border_lw:?}"))
                },
            },
            choice(
                t!("Border linetype").as_ref(),
                "tbl_cell_border_lt",
                "ByBlock".to_string(),
                vec!["ByBlock".into(), "ByLayer".into(), "Continuous".into()],
                self.format_editable,
            ),
            number(
                t!("Horizontal cell margin").as_ref(),
                "tbl_cell_hmargin",
                self.style_for(P::MARGIN_LEFT)
                    .map(|style| style.margin_left)
                    .unwrap_or(self.horizontal_margin),
                self.format_editable,
            ),
            number(
                t!("Vertical cell margin").as_ref(),
                "tbl_cell_vmargin",
                self.style_for(P::MARGIN_TOP)
                    .map(|style| style.margin_top)
                    .unwrap_or(self.vertical_margin),
                self.format_editable,
            ),
            choice(
                t!("Cell locking").as_ref(),
                "tbl_cell_lock",
                self.locking().to_string(),
                vec![
                    "Unlocked".into(),
                    "Content locked".into(),
                    "Format locked".into(),
                    "Content and format locked".into(),
                ],
                !self.immutable_lock,
            ),
            ro(
                t!("Cell data link").as_ref(),
                "tbl_cell_link",
                if linked { "Linked" } else { "Not linked" },
            ),
        ]
    }

    /// What the picked cells hold and how it is written.
    fn picked_content(&self) -> PropSection {
        let (text_style, available_text_styles) = self.text_style();
        let category = self
            .table_row
            .zip(self.cell)
            .and_then(|(row, cell)| cell_value_type(row, self.cell_column, self.table, cell))
            .map(|(data_type, unit_type)| cell_data_category(data_type, unit_type))
            .unwrap_or("General");
        PropSection {
            title: t!("Content").into_owned(),
            props: vec![
                ro(
                    t!("Cell type").as_ref(),
                    "tbl_cell_type",
                    self.cell_type_name(),
                ),
                text(
                    t!("Contents").as_ref(),
                    "tbl_cell_text",
                    self.cell.map(|cell| cell.text_value().to_string())
                        .unwrap_or_default(),
                    self.content_editable,
                ),
                choice(
                    t!("Text style").as_ref(),
                    "tbl_cell_text_style",
                    text_style,
                    available_text_styles,
                    self.format_editable,
                ),
                number(
                    t!("Text height").as_ref(),
                    "tbl_cell_text_height",
                    self.shown_text_height(),
                    self.format_editable,
                ),
                choice(
                    t!("Text rotation").as_ref(),
                    "tbl_cell_rotation",
                    format!("{:.0}", self.rotation()),
                    vec!["0".into(), "90".into(), "180".into(), "270".into()],
                    self.format_editable,
                ),
                color(
                    t!("Text color").as_ref(),
                    "tbl_cell_content_color",
                    self.style_for(P::CONTENT_COLOR)
                        .map(|style| style.content_color)
                        .unwrap_or(document::types::Color::ByBlock),
                    self.format_editable,
                ),
                choice(
                    t!("Data type").as_ref(),
                    "tbl_cell_data_category",
                    category.to_string(),
                    CELL_DATA_CATEGORIES
                        .iter()
                        .map(|(name, _, _)| name.to_string())
                        .collect(),
                    self.format_editable,
                ),
                text(
                    t!("Additional format").as_ref(),
                    "tbl_cell_format",
                    self.table_row
                        .zip(self.cell)
                        .map(|(row, cell)| cell_value_picture(row, self.cell_column, self.table, cell))
                        .unwrap_or_default(),
                    self.format_editable,
                ),
            ],
        }
    }

    /// The rows of the cell the table's stepper stands on.
    fn current_cell(&self) -> PropSection {
        let mut props = self.current_format_rows();
        props.extend([
            number(
                t!("Left margin").as_ref(),
                "tbl_cell_margin_left",
                self.style_for(P::MARGIN_LEFT)
                    .map(|style| style.margin_left)
                    .unwrap_or(self.horizontal_margin),
                self.format_editable,
            ),
            number(
                t!("Top margin").as_ref(),
                "tbl_cell_margin_top",
                self.style_for(P::MARGIN_TOP)
                    .map(|style| style.margin_top)
                    .unwrap_or(self.vertical_margin),
                self.format_editable,
            ),
            number(
                t!("Right margin").as_ref(),
                "tbl_cell_margin_right",
                self.style_for(P::MARGIN_RIGHT)
                    .map(|style| style.margin_right)
                    .unwrap_or(self.horizontal_margin),
                self.format_editable,
            ),
            number(
                t!("Bottom margin").as_ref(),
                "tbl_cell_margin_bottom",
                self.style_for(P::MARGIN_BOTTOM)
                    .map(|style| style.margin_bottom)
                    .unwrap_or(self.vertical_margin),
                self.format_editable,
            ),
        ]);
        let visible = |edge, border: fn(&CellStyle) -> &document::entities::table::CellBorder| {
            self.border(edge)
                .is_none_or(|style| !border(style).invisible)
        };
        let locked = !self.content_editable || !self.format_editable;
        props.extend([
            toggle(
                t!("Top border").as_ref(),
                "tbl_cell_border_top",
                visible(CellEdgeFlags::TOP, |style| &style.top_border),
                self.format_editable,
            ),
            toggle(
                t!("Right border").as_ref(),
                "tbl_cell_border_right",
                visible(CellEdgeFlags::RIGHT, |style| &style.right_border),
                self.format_editable,
            ),
            toggle(
                t!("Bottom border").as_ref(),
                "tbl_cell_border_bottom",
                visible(CellEdgeFlags::BOTTOM, |style| &style.bottom_border),
                self.format_editable,
            ),
            toggle(
                t!("Left border").as_ref(),
                "tbl_cell_border_left",
                visible(CellEdgeFlags::LEFT, |style| &style.left_border),
                self.format_editable,
            ),
            toggle(
                t!("Locked").as_ref(),
                "tbl_cell_locked",
                locked,
                !self.immutable_lock,
            ),
        ]);
        PropSection {
            title: t!("Cell").into_owned(),
            props,
        }
    }

    /// Which cell it is, what it holds and how that is written.
    fn current_format_rows(&self) -> Vec<Property> {
        let (text_style, available_text_styles) = self.text_style();
        vec![
            Property {
                label: t!("Current cell").into_owned(),
                field: "tbl_current_cell",
                value: PropValue::Stepper {
                    field: "tbl_current_cell",
                    display: format!(
                        "{},{}  ({} / {})",
                        self.cell_row,
                        self.cell_column,
                        self.cell_index.saturating_add(1),
                        self.cell_count
                    ),
                },
            },
            ro(t!("Row").as_ref(), "tbl_cell_row", self.cell_row.to_string()),
            ro(
                t!("Column").as_ref(),
                "tbl_cell_column",
                self.cell_column.to_string(),
            ),
            ro(t!("Cell style").as_ref(), "tbl_cell_style", self.style_source()),
            choice(
                t!("Cell type").as_ref(),
                "tbl_cell_type",
                self.cell_type_name().to_string(),
                vec!["Text".into(), "Block".into()],
                self.content_editable,
            ),
            text(
                t!("Contents").as_ref(),
                "tbl_cell_text",
                self.cell.map(|cell| cell.text_value().to_string())
                    .unwrap_or_default(),
                self.content_editable,
            ),
            choice(
                t!("Alignment").as_ref(),
                "tbl_cell_alignment",
                self.alignment().to_string(),
                alignment_names(),
                self.format_editable,
            ),
            choice(
                t!("Text style").as_ref(),
                "tbl_cell_text_style",
                text_style,
                available_text_styles,
                self.format_editable,
            ),
            choice(
                t!("Text rotation").as_ref(),
                "tbl_cell_rotation",
                format!("{:.0}", self.rotation()),
                vec!["0".into(), "90".into(), "180".into(), "270".into()],
                self.format_editable,
            ),
            number(
                t!("Text height").as_ref(),
                "tbl_cell_text_height",
                self.shown_text_height(),
                self.format_editable,
            ),
            color(
                t!("Content color").as_ref(),
                "tbl_cell_content_color",
                self.style_for(P::CONTENT_COLOR)
                    .map(|style| style.content_color)
                    .unwrap_or(document::types::Color::ByBlock),
                self.format_editable,
            ),
            color(
                t!("Background color").as_ref(),
                "tbl_cell_background_color",
                self.style_for(P::BACKGROUND_COLOR)
                    .map(|style| style.background_color)
                    .unwrap_or(document::types::Color::ByBlock),
                self.format_editable,
            ),
            choice(
                t!("Data type").as_ref(),
                "tbl_cell_data_type",
                self.data_type().to_string(),
                vec![
                    "Text".into(),
                    "Integer".into(),
                    "Decimal".into(),
                    "Date".into(),
                    "Point 2D".into(),
                    "Point 3D".into(),
                    "Handle".into(),
                ],
                self.format_editable,
            ),
            text(
                t!("Data format").as_ref(),
                "tbl_cell_format",
                self.style_for(P::DATA_FORMAT)
                    .map(|style| style.value_format.clone())
                    .unwrap_or_default(),
                self.format_editable,
            ),
            toggle(
                t!("Background fill").as_ref(),
                "tbl_cell_fill",
                self.style_for(P::BACKGROUND_COLOR)
                    .is_some_and(|style| style.fill_enabled),
                self.format_editable,
            ),
        ]
    }
}

/// The table and its place, as the reference palette lists them: the
/// row and column counts are read-only, the size and flow editable.
fn table_sections(table: &Table) -> Vec<PropSection> {
    let table_flow_up = table
        .legacy_style_override
        .as_ref()
        .and_then(|style| style.flow_direction)
        .map(|flow| flow != 0)
        .unwrap_or_else(|| {
            table.base_style.as_ref().is_some_and(|style| {
                style
                    .property_flags
                    .contains(P::FLOW_DIRECTION_BOTTOM_TO_TOP)
            })
        });
    vec![
        PropSection {
            title: t!("Table").into_owned(),
            props: vec![
                ro(t!("Table style").as_ref(), "tbl_style_handle", "Standard"),
                ro(t!("Rows").as_ref(), "tbl_rows", table.rows.len().to_string()),
                ro(
                    t!("Columns").as_ref(),
                    "tbl_cols",
                    table.columns.len().to_string(),
                ),
                choice(
                    t!("Direction").as_ref(),
                    "tbl_flow_direction",
                    if table_flow_up { "Up" } else { "Down" }.to_string(),
                    vec!["Down".into(), "Up".into()],
                    true,
                ),
                edit(t!("Table width").as_ref(), "tbl_width", table.total_width()),
                edit(
                    t!("Table height").as_ref(),
                    "tbl_height",
                    table.total_height(),
                ),
            ],
        },
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                edit(
                    t!("Position X").as_ref(),
                    "tbl_insert_x",
                    table.insertion_point.x,
                ),
                edit(
                    t!("Position Y").as_ref(),
                    "tbl_insert_y",
                    table.insertion_point.y,
                ),
                edit(
                    t!("Position Z").as_ref(),
                    "tbl_insert_z",
                    table.insertion_point.z,
                ),
            ],
        },
    ]
}

/// How the table is broken into fragments.
fn break_section(table: &Table) -> PropSection {
    let break_height = table
        .break_data
        .first()
        .map(|data| data.height)
        .unwrap_or(0.0);
    let breaks_enabled = table.break_options.contains(BreakOptionFlags::ENABLE_BREAKS);
    let manual_positions = table
        .break_options
        .contains(BreakOptionFlags::ALLOW_MANUAL_POSITIONS);
    let manual_heights = table
        .break_options
        .contains(BreakOptionFlags::ALLOW_MANUAL_HEIGHTS);
    PropSection {
        title: t!("Table Breaks").into_owned(),
        props: vec![
            toggle(
                t!("Enabled").as_ref(),
                "tbl_break_enabled",
                breaks_enabled,
                true,
            ),
            choice(
                t!("Direction").as_ref(),
                "tbl_break_direction",
                match table.break_flow_direction {
                    document::entities::table::BreakFlowDirection::Right => "Right",
                    document::entities::table::BreakFlowDirection::Left => "Left",
                    document::entities::table::BreakFlowDirection::Vertical => "Down",
                }
                .to_string(),
                vec!["Right".into(), "Left".into(), "Down".into()],
                breaks_enabled && !manual_positions,
            ),
            toggle(
                t!("Repeat top labels").as_ref(),
                "tbl_break_repeat_top",
                table.break_options
                    .contains(BreakOptionFlags::REPEAT_TOP_LABELS),
                breaks_enabled,
            ),
            toggle(
                t!("Repeat bottom labels").as_ref(),
                "tbl_break_repeat_bottom",
                table.break_options
                    .contains(BreakOptionFlags::REPEAT_BOTTOM_LABELS),
                breaks_enabled,
            ),
            toggle(
                t!("Manual positions").as_ref(),
                "tbl_break_manual_positions",
                manual_positions,
                breaks_enabled,
            ),
            toggle(
                t!("Manual heights").as_ref(),
                "tbl_break_manual_heights",
                manual_heights,
                breaks_enabled,
            ),
            number(
                t!("Break height").as_ref(),
                "tbl_break_height",
                break_height,
                breaks_enabled && !manual_heights,
            ),
            number(
                t!("Spacing").as_ref(),
                "tbl_break_spacing",
                table.break_spacing,
                breaks_enabled && !manual_positions,
            ),
        ],
    }
}

impl PropertyEditable for Table {
    fn geometry_properties(&self, text_style_names: &[String]) -> Vec<PropSection> {
        // Several picked cells: each row lists its value when every picked
        // cell has the same one, else *VARIES* (one cell's values used to
        // stand for all, and width/height showed the whole span).
        if let Some(merged) = range_cell_properties(self, text_style_names) {
            return merged;
        }
        let rows = CellRows::of(self, text_style_names);
        // Picked cells: the panel lists only the cells (as the reference
        // palette does), the first picked cell's values standing for all.
        if let Some(range) = prop_cell_range() {
            return vec![rows.picked_cell(range), rows.picked_content()];
        }
        let mut sections = table_sections(self);
        if prop_current_cell_active() {
            sections.push(rows.current_cell());
        }
        sections.push(break_section(self));
        sections
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        super::panel_edit::apply(self, field, value);
    }
}
