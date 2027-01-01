// TABLE command — create a styled empty table.
//
// Title/header rows come from the selected table style and are not counted as
// data rows. The command remembers its previous settings and supports either a
// fixed insertion point or a two-corner sizing window.

use document::entities::table::{CellRange, CellStyle, CellStylePropertyFlags};
use document::entities::TableBuilder;
use document::types::Vector3;
use document::EntityType;
use glam::DVec3;
use std::sync::Mutex;

use crate::command::{CadCommand, CmdResult, InputKind, WorkingPlane};
use crate::scene::model::wire_model::WireModel;
use crate::t;
pub use crate::entities::table::{table_cell_at, TableCellHit};
use crate::command::result::HostRequest;
use crate::command::result::DocumentEdit;

/// Table settings TABLE and -TABLE share and remember: the dialog's column
/// and row settings, its insertion behaviour and its window choices.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct TableDefaults {
    pub columns: usize,
    pub data_rows: usize,
    /// Column width; 0 until chosen, then the drawing's default (`cell_width`).
    pub column_width: f64,
    /// Minimum row height, in lines of the row's text.
    pub row_lines: usize,
    pub window: bool,
    /// Window mode keeps the column count (else the column width).
    pub columns_fixed: bool,
    /// Window mode keeps the data row count (else the row height).
    pub rows_fixed: bool,
}

impl Default for TableDefaults {
    fn default() -> Self {
        Self {
            columns: 5,
            data_rows: 1,
            column_width: 0.0,
            row_lines: 1,
            window: false,
            columns_fixed: true,
            rows_fixed: true,
        }
    }
}

impl TableDefaults {
    /// The column width, 2.5 units (63.5 in a metric drawing) until one is set.
    pub fn cell_width(&self, metric: bool) -> f64 {
        if self.column_width > 0.0 {
            self.column_width
        } else if metric {
            63.5
        } else {
            2.5
        }
    }
}

ocs_base::per_thread! {

    static SESSION: Mutex<TableDefaults> = Mutex::new(TableDefaults {
    columns: 5,
    data_rows: 1,
    column_width: 0.0,
    row_lines: 1,
    window: false,
    columns_fixed: true,
    rows_fixed: true,
});

}

pub fn session() -> std::sync::MutexGuard<'static, TableDefaults> {
    SESSION.with(|value| *value).lock().unwrap_or_else(|e| e.into_inner())
}

/// Row heights of a table: a row is `lines` lines of its text — four thirds
/// of the text height each — plus the style's top and bottom margins.
pub fn row_heights(
    style: Option<&document::objects::TableStyle>,
    title: bool,
    header: bool,
    data_rows: usize,
    lines: usize,
) -> Vec<f64> {
    row_heights_for(
        style,
        ["Title", "Header", "Data"],
        title,
        header,
        data_rows,
        lines,
    )
}

/// Rows of `table` that are one merged cell across every column.
fn spanning_rows(table: &document::entities::Table) -> Vec<usize> {
    let columns = table.columns.len();
    if columns < 2 {
        return Vec::new();
    }
    let mut rows = Vec::new();
    for range in &table.merged_ranges {
        if range.left_col == 0 && range.right_col + 1 >= columns {
            rows.extend(range.top_row..=range.bottom_row);
        }
    }
    rows
}

/// Row heights of a table whose first, second and other rows take the
/// named cell styles (`Title`, `Header`, `Data` or a user cell style): each
/// row is `lines` lines of its cell style's text plus its top and bottom
/// margins.
pub fn row_heights_for(
    style: Option<&document::objects::TableStyle>,
    names: [&str; 3],
    title: bool,
    header: bool,
    data_rows: usize,
    lines: usize,
) -> Vec<f64> {
    let row_height = |slot: usize| {
        let (text, margin) = match style {
            None => ([0.25, 0.18, 0.18][slot], 0.06),
            Some(s) => match s.cell_style(&cell_style_name(names[slot])) {
                Some(cell) => (
                    cell.cell_style.content_format.text_height,
                    cell.cell_style
                        .margins()
                        .map_or(s.vertical_margin, |(_, v)| v),
                ),
                None => (
                    [
                        s.title_row_style.text_height,
                        s.header_row_style.text_height,
                        s.data_row_style.text_height,
                    ][slot],
                    s.vertical_margin,
                ),
            },
        };
        text * 4.0 / 3.0 * lines.max(1) as f64 + 2.0 * margin
    };
    let mut rows = Vec::with_capacity(data_rows + 2);
    if title {
        rows.push(row_height(0));
    }
    if header {
        rows.push(row_height(1));
    }
    rows.extend(std::iter::repeat_n(row_height(2), data_rows));
    rows
}

/// The cell style a row style name picks: `Title`, `Header` and `Data` are
/// the title, header and data cell styles; others are user cell styles.
pub fn cell_style_name(name: &str) -> String {
    if name.eq_ignore_ascii_case("Title") {
        document::objects::TITLE_CELL_STYLE.to_string()
    } else if name.eq_ignore_ascii_case("Header") {
        document::objects::HEADER_CELL_STYLE.to_string()
    } else if name.eq_ignore_ascii_case("Data") {
        document::objects::DATA_CELL_STYLE.to_string()
    } else {
        name.to_string()
    }
}

/// The named table styles -TABLE's Style option may pick.
#[derive(Clone)]
pub struct StyleChoice {
    pub name: String,
    pub handle: document::Handle,
    pub style: document::objects::TableStyle,
    /// The style's starting table, if it has one.
    pub template: Option<document::entities::Table>,
}

/// What a table made from a style's starting table takes from it (the
/// -TABLE Style option's insert options; remembered for the session).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TemplateOptions {
    pub label_text: bool,
    pub data_text: bool,
    pub formulas: bool,
    pub fields: bool,
    pub data_links: bool,
    pub blocks: bool,
    pub cell_style_overrides: bool,
}

impl Default for TemplateOptions {
    fn default() -> Self {
        Self {
            label_text: true,
            data_text: false,
            formulas: false,
            fields: false,
            data_links: false,
            blocks: false,
            cell_style_overrides: true,
        }
    }
}

ocs_base::per_thread! {

    static TEMPLATE_OPTIONS: Mutex<TemplateOptions> = Mutex::new(TemplateOptions {
    label_text: true,
    data_text: false,
    formulas: false,
    fields: false,
    data_links: false,
    blocks: false,
    cell_style_overrides: true,
});

}

pub fn template_options() -> std::sync::MutexGuard<'static, TemplateOptions> {
    TEMPLATE_OPTIONS.with(|value| *value).lock().unwrap_or_else(|e| e.into_inner())
}

/// The insert options in prompt order: keyword, option word, question
/// subject.
const TEMPLATE_OPTION_KEYS: [(&str, &str, &str); 7] = [
    ("L", "LABEL", "label text"),
    ("D", "DATA", "data text"),
    ("F", "FORMULAS", "formulas"),
    ("I", "FIELDS", "fields"),
    ("N", "LINKS", "data links"),
    ("B", "BLOCKS", "blocks"),
    ("O", "OVERRIDES", "cell style overrides"),
];

fn template_option(options: &mut TemplateOptions, index: usize) -> &mut bool {
    match index {
        0 => &mut options.label_text,
        1 => &mut options.data_text,
        2 => &mut options.formulas,
        3 => &mut options.fields,
        4 => &mut options.data_links,
        5 => &mut options.blocks,
        _ => &mut options.cell_style_overrides,
    }
}

/// An empty, unmerged cell with the cell style of `cell`.
fn blank_cell_like(
    cell: &document::entities::table::TableCell,
) -> document::entities::table::TableCell {
    let mut blank = document::entities::table::TableCell::new();
    blank.style_id = cell.style_id;
    blank.style = cell.style.clone();
    blank
}

/// A table that holds `cells`, a data row for each row of them: the columns
/// and row heights TABLE gives a new table of `style`, every row in the Data
/// cell style — cells that come from somewhere else bring no title or
/// header of their own.
pub fn data_table(
    style: Option<&StyleChoice>,
    cells: &[Vec<String>],
    column_width: f64,
) -> document::entities::Table {
    let columns = cells.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let heights = row_heights_for(
        style.map(|choice| &choice.style),
        ["Data"; 3],
        false,
        false,
        cells.len().max(1),
        1,
    );
    let mut table = TableBuilder::new(heights.len(), columns).build();
    for column in &mut table.columns {
        column.width = column_width;
    }
    table.table_style_handle = style.map(|choice| choice.handle);
    let data = style.and_then(|choice| {
        choice
            .style
            .cell_style(&cell_style_name("Data"))
            .map(|cell| cell.id)
    });
    for (row, height) in table.rows.iter_mut().zip(&heights) {
        row.height = *height;
        match (data, style) {
            // The row names its cell style; the style draws it.
            (Some(id), _) => {
                row.style_id = id;
                row.style = None;
            }
            (None, Some(choice)) => row.style = Some(selected_row_style(&choice.style, "Data")),
            (None, None) => {}
        }
    }
    for (row, texts) in cells.iter().enumerate() {
        for (column, text) in texts.iter().enumerate() {
            table.set_cell_text(row, column, text);
        }
    }
    table
}

/// A table made from a style's starting table: its rows, columns, merges
/// and sizes, the cell contents `options` keep, and `extra_rows` /
/// `extra_columns` more rows and columns like its last ones.
pub fn table_from_template(
    template: &document::entities::Table,
    style: &document::objects::TableStyle,
    style_handle: document::Handle,
    options: TemplateOptions,
    extra_rows: usize,
    extra_columns: usize,
) -> document::entities::Table {
    use document::entities::table::TableCellContentType;
    let mut table = template.clone();
    table.common = document::entities::EntityCommon::default();
    table.table_style_handle = Some(style_handle);
    table.block_record_handle = None;
    table.block_name.clear();
    let class_of = |id: i32| {
        style
            .cell_style_by_id(id)
            .map_or(document::objects::CELL_CLASS_DATA, |cell| cell.style_type)
    };
    for row in &mut table.rows {
        let row_class = class_of(row.style_id);
        if !options.cell_style_overrides {
            row.style = None;
        }
        for cell in &mut row.cells {
            let class = if cell.style_id != 0 {
                class_of(cell.style_id)
            } else {
                row_class
            };
            let keep_text = if class == document::objects::CELL_CLASS_LABEL {
                options.label_text
            } else {
                options.data_text
            };
            cell.contents.retain(|content| match content.content_type {
                TableCellContentType::Block => options.blocks,
                _ if content.field_handle.is_some() => options.fields,
                _ if content.value.text.trim_start().starts_with('=') => options.formulas,
                _ => keep_text,
            });
            if !options.data_links {
                cell.data_link_handle = None;
            }
            if !options.cell_style_overrides {
                cell.style = None;
            }
        }
    }
    if !options.cell_style_overrides {
        for column in &mut table.columns {
            column.style = None;
        }
    }
    crate::entities::table::detach_fields(&mut table);
    let old_columns = table.columns.len();
    if extra_columns > 0 {
        if let Some(last) = table.columns.last().cloned() {
            table
                .columns
                .extend(std::iter::repeat_n(last, extra_columns));
        }
        let new_last = table.columns.len().saturating_sub(1);
        for row in &mut table.rows {
            if let Some(last) = row.cells.last() {
                let blank = blank_cell_like(last);
                row.cells.extend(std::iter::repeat_n(blank, extra_columns));
            }
        }
        // A range across the whole width (the title) keeps spanning it.
        for range in &mut table.merged_ranges {
            if range.left_col == 0 && range.right_col + 1 == old_columns {
                range.right_col = new_last;
            }
        }
    }
    if extra_rows > 0 {
        if let Some(last) = table.rows.last().cloned() {
            let mut blank = last;
            blank.cells = blank.cells.iter().map(blank_cell_like).collect();
            table.rows.extend(std::iter::repeat_n(blank, extra_rows));
        }
    }
    // The cells take the merged ranges again (extended ones included).
    let ranges = std::mem::take(&mut table.merged_ranges);
    for range in ranges {
        table.merge_cells(range);
    }
    table
}

#[derive(Clone, Copy, PartialEq)]
enum Step {
    Columns,
    Rows,
    Insertion,
    FirstCorner,
    SecondCorner(DVec3),
    StyleName {
        window: bool,
    },
    Width {
        window: bool,
    },
    Height {
        window: bool,
    },
    LinkName,
    /// "from Style": place the style's starting table.
    FromStyle,
    FromStyleName,
    FromStyleRows,
    FromStyleColumns,
    FromStyleOptions,
    /// The Yes/No question of an insert option (index into the options).
    FromStyleOption(usize),
}

pub struct TableCommand {
    step: Step,
    /// "-TABLE" asks for everything on the command line; "TABLE" places the
    /// table the dialog set up.
    command: &'static str,
    style: Option<StyleChoice>,
    styles: Vec<StyleChoice>,
    links: Vec<(String, document::Handle)>,
    /// None: Auto (window mode fills the window with it).
    columns: Option<usize>,
    data_rows: Option<usize>,
    cell_width: f64,
    row_lines: usize,
    /// Cell style names of the first, second and other rows.
    row_cell_styles: [String; 3],
    preview_enabled: bool,
    plane: WorkingPlane,
    /// "from Style": the style whose starting table is placed, and the rows
    /// and columns added to it.
    template_style: Option<StyleChoice>,
    extra_rows: usize,
    extra_columns: usize,
}

fn cell_style_from_row(style: &document::objects::RowCellStyle) -> CellStyle {
    let mut result = CellStyle::new();
    result.property_flags = CellStylePropertyFlags::DATA_TYPE
        | CellStylePropertyFlags::DATA_FORMAT
        | CellStylePropertyFlags::ALIGNMENT
        | CellStylePropertyFlags::CONTENT_COLOR
        | CellStylePropertyFlags::TEXT_STYLE
        | CellStylePropertyFlags::TEXT_HEIGHT
        | CellStylePropertyFlags::BACKGROUND_COLOR;
    result.content_color = style.text_color;
    result.text_style_handle = style.text_style_handle;
    result.text_style_name = style.text_style_name.clone();
    result.text_height = style.text_height;
    result.alignment = style.alignment as i32;
    result.background_color = style.fill_color;
    result.fill_enabled = style.fill_enabled;
    result.value_data_type = style.data_type;
    result.value_unit_type = style.unit_type;
    result.value_format = style.format_string.clone();
    result
}

pub fn selected_row_style(
    table_style: &document::objects::TableStyle,
    name: &str,
) -> CellStyle {
    let style = if name.eq_ignore_ascii_case("Title") {
        &table_style.title_row_style
    } else if name.eq_ignore_ascii_case("Header") {
        &table_style.header_row_style
    } else {
        &table_style.data_row_style
    };
    cell_style_from_row(style)
}

/// A whole number the column and row prompts accept.
enum Count {
    Value(usize),
    NotPositive,
    Invalid,
}

fn parse_count(input: &str) -> Count {
    use crate::entities::entry::{parse_entry, EntryKind};
    match parse_entry(input, EntryKind::Count) {
        Ok(value) if value > 0.0 => Count::Value(value as usize),
        Ok(_) => Count::NotPositive,
        Err(_) => Count::Invalid,
    }
}

/// `input` is a non-empty prefix of the keyword `word`.
fn keyword(input: &str, word: &str) -> bool {
    !input.is_empty() && word.starts_with(&input.to_ascii_uppercase())
}

/// A wrong answer: the message is shown and the prompt asked again.
fn error(message: &str) -> Option<CmdResult> {
    Some(CmdResult::ReportError(t!(message).into_owned()))
}

impl TableCommand {
    fn new(
        command: &'static str,
        style: Option<StyleChoice>,
        defaults: TableDefaults,
        metric: bool,
    ) -> Self {
        Self {
            step: Step::Columns,
            command,
            row_cell_styles: ["Title", "Header", "Data"].map(str::to_string),
            style,
            styles: Vec::new(),
            links: Vec::new(),
            columns: Some(defaults.columns.max(1)),
            data_rows: Some(defaults.data_rows.max(1)),
            cell_width: defaults.cell_width(metric),
            row_lines: defaults.row_lines.max(1),
            preview_enabled: true,
            plane: WorkingPlane::default(),
            template_style: None,
            extra_rows: 0,
            extra_columns: 0,
        }
    }

    /// TABLE's "From a table style": place the style's starting table.
    pub fn from_style(style: StyleChoice, extra_rows: usize, extra_columns: usize) -> Self {
        let mut command = Self::new("TABLE", Some(style.clone()), TableDefaults::default(), true);
        command.template_style = Some(style);
        command.extra_rows = extra_rows;
        command.extra_columns = extra_columns;
        command.step = Step::FromStyle;
        command
    }

    /// The table "from Style" places at `point`.
    fn template_table(&self, point: DVec3) -> Option<EntityType> {
        let choice = self.template_style.as_ref()?;
        let template = choice.template.as_ref()?;
        let mut table = table_from_template(
            template,
            &choice.style,
            choice.handle,
            *template_options(),
            self.extra_rows,
            self.extra_columns,
        );
        let point = self.plane.to_local(point);
        table.insertion_point = Vector3::new(point.x, point.y, point.z);
        Some(self.plane.place_entity(EntityType::Table(Box::new(table))))
    }

    /// The styles whose starting table "from Style" can place.
    fn template_styles(&self) -> impl Iterator<Item = &StyleChoice> {
        self.styles
            .iter()
            .filter(|choice| choice.template.is_some())
    }

    /// -TABLE: every setting on the command line, starting from the ones
    /// TABLE and -TABLE last used.
    pub fn command_line(
        style: Option<StyleChoice>,
        styles: Vec<StyleChoice>,
        links: Vec<(String, document::Handle)>,
        metric: bool,
    ) -> Self {
        let defaults = *session();
        let mut command = Self::new("-TABLE", style, defaults, metric);
        command.styles = styles;
        command.links = links;
        command
    }

    /// The line -TABLE starts with.
    pub fn status_line(&self) -> String {
        t!(
            "Current table style: %{style}  Cell width: %{width}  Cell height: %{lines} line(s)",
            style = self.style.as_ref().map_or("Standard", |s| s.name.as_str()),
            width = crate::entities::common::format_length(self.cell_width),
            lines = self.row_lines
        )
        .into_owned()
    }

    /// TABLE: place the table the Insert Table dialog set up. In window
    /// mode a count left out (`None`) comes from the window.
    #[allow(clippy::too_many_arguments)]
    pub fn configured(
        style: Option<StyleChoice>,
        columns: Option<usize>,
        data_rows: Option<usize>,
        column_width: f64,
        row_lines: usize,
        window: bool,
        preview_enabled: bool,
        row_style_names: [&str; 3],
    ) -> Self {
        let mut command = Self::new("TABLE", style, TableDefaults::default(), true);
        command.columns = columns;
        command.data_rows = data_rows;
        command.cell_width = column_width;
        command.row_lines = row_lines.max(1);
        command.preview_enabled = preview_enabled;
        command.row_cell_styles = row_style_names.map(str::to_string);
        command.step = if window {
            Step::FirstCorner
        } else {
            Step::Insertion
        };
        command
    }

    fn row_names(&self) -> [&str; 3] {
        [
            self.row_cell_styles[0].as_str(),
            self.row_cell_styles[1].as_str(),
            self.row_cell_styles[2].as_str(),
        ]
    }

    fn dash(&self) -> bool {
        self.command == "-TABLE"
    }

    /// A new table always starts with its title and header rows; the
    /// style's legacy suppress flags do not take them away.
    fn title_header(&self) -> (bool, bool) {
        (true, true)
    }

    /// Column widths, row heights and the insertion point (plane
    /// coordinates) of the table placed at `first`, or in the window from
    /// `first` to `second`. The window's first corner is the insertion
    /// point whichever way the window runs.
    fn layout(&self, first: DVec3, second: Option<DVec3>) -> (DVec3, Vec<f64>, Vec<f64>) {
        let first = self.plane.to_local(first);
        let (title, header) = self.title_header();
        let style = self.style.as_ref().map(|choice| &choice.style);
        let Some(second) = second else {
            let widths = vec![self.cell_width; self.columns.unwrap_or(1)];
            let heights = row_heights_for(
                style,
                self.row_names(),
                title,
                header,
                self.data_rows.unwrap_or(1),
                self.row_lines,
            );
            return (first, widths, heights);
        };
        let second = self.plane.to_local(second);
        let (width, height) = ((second.x - first.x).abs(), (second.y - first.y).abs());
        let widths = match self.columns {
            Some(count) if width > 1.0e-9 => vec![width / count as f64; count],
            Some(count) => vec![self.cell_width; count],
            None => {
                let count = ((width / self.cell_width + 1.0e-9).floor() as usize).max(1);
                vec![self.cell_width; count]
            }
        };
        let heights = match self.data_rows {
            // A fixed row count fills the window: one-line rows share what
            // is left of its height.
            Some(count) => {
                let mut rows = row_heights_for(style, self.row_names(), title, header, count, 1);
                let spare = (height - rows.iter().sum::<f64>()) / rows.len() as f64;
                if spare > 0.0 {
                    rows.iter_mut().for_each(|row| *row += spare);
                }
                rows
            }
            // Else as many data rows as fit, at least one.
            None => {
                let one =
                    row_heights_for(style, self.row_names(), title, header, 1, self.row_lines);
                let data = *one.last().unwrap_or(&1.0);
                let labels: f64 = one[..one.len() - 1].iter().sum();
                let count = ((height - labels) / data + 1.0e-9).floor().max(1.0) as usize;
                row_heights_for(
                    style,
                    self.row_names(),
                    title,
                    header,
                    count,
                    self.row_lines,
                )
            }
        };
        (first, widths, heights)
    }

    fn build_table(&self, first: DVec3, second: Option<DVec3>) -> EntityType {
        let (point, widths, heights) = self.layout(first, second);
        let mut table = TableBuilder::new(heights.len(), widths.len())
            .at(Vector3::new(point.x, point.y, point.z))
            .build();
        for (column, width) in table.columns.iter_mut().zip(&widths) {
            column.width = *width;
        }
        for (row, height) in table.rows.iter_mut().zip(&heights) {
            row.height = *height;
        }
        table.table_style_handle = self.style.as_ref().map(|choice| choice.handle);
        let names = &self.row_cell_styles;
        let mut merged_rows = Vec::new();
        match self.style.as_ref().map(|choice| &choice.style) {
            // Rows name their cell style; the style draws them, so later
            // edits of the style reach the table.
            Some(style) if !style.modern_overrides.is_empty() => {
                for (row_index, row) in table.rows.iter_mut().enumerate() {
                    let name = cell_style_name(&names[row_index.min(2)]);
                    if let Some(cell) = style.cell_style(&name) {
                        row.style_id = cell.id;
                        row.style = None;
                        if cell.cell_style.merge_all() {
                            merged_rows.push(row_index);
                        }
                    }
                }
            }
            Some(style) => {
                for (row_index, row) in table.rows.iter_mut().enumerate() {
                    row.style = Some(selected_row_style(style, &names[row_index.min(2)]));
                }
                // The title spans the table, as the title cell style merges
                // its row.
                if self.title_header().0 {
                    merged_rows.push(0);
                }
            }
            None => {
                if self.title_header().0 {
                    merged_rows.push(0);
                }
            }
        }
        // "Merge cells on row/column creation": the row's cells merge.
        if widths.len() > 1 {
            for row in merged_rows {
                table.merge_cells(CellRange::new(row, 0, row, widths.len() - 1));
            }
        }
        self.plane.place_entity(EntityType::Table(Box::new(table)))
    }

    fn remember(&self) {
        let mut saved = session();
        if let Some(columns) = self.columns {
            saved.columns = columns;
        }
        if let Some(rows) = self.data_rows {
            saved.data_rows = rows;
        }
        saved.column_width = self.cell_width;
        saved.row_lines = self.row_lines;
    }

    fn place(&mut self, first: DVec3, second: Option<DVec3>) -> CmdResult {
        if self.dash() {
            self.remember();
        }
        // The table is placed and the command ends; a double click or
        // TABLEDIT edits a cell when the user wants to.
        CmdResult::Edit(DocumentEdit::CommitAndExit(self.build_table(first, second)))
    }

    fn preview_grid(&self, first: DVec3, second: Option<DVec3>) -> WireModel {
        // The ghost is the table the click would place, so it cannot differ
        // from the result in columns, rows or merged rows.
        let EntityType::Table(table) = self.build_table(first, second) else {
            return WireModel::default();
        };
        let point = DVec3::new(
            table.insertion_point.x,
            table.insertion_point.y,
            table.insertion_point.z,
        );
        let widths: Vec<f64> = table.columns.iter().map(|c| c.width).collect();
        let heights: Vec<f64> = table.rows.iter().map(|r| r.height).collect();
        self.grid_wire(point, &widths, &heights, &spanning_rows(&table))
    }

    /// The outline grid of a table at `point` (world); the `merged` rows are
    /// one cell across the table, so no column line crosses them.
    fn grid_wire(
        &self,
        point: DVec3,
        widths: &[f64],
        heights: &[f64],
        merged: &[usize],
    ) -> WireModel {
        let point = self.plane.to_local(point);
        let width: f64 = widths.iter().sum();
        let height: f64 = heights.iter().sum();
        let world = |x: f64, y: f64| {
            self.plane
                .to_world(point + DVec3::new(x, y, 0.0))
                .as_vec3()
                .to_array()
        };
        let mut points = Vec::with_capacity((widths.len() + heights.len() + 2) * 3);
        let mut x = 0.0;
        for (index, column) in std::iter::once(0.0)
            .chain(widths.iter().copied())
            .enumerate()
        {
            x += column;
            let inner = index > 0 && index < widths.len();
            if !inner {
                points.push(world(x, 0.0));
                points.push(world(x, -height));
                points.push([f32::NAN; 3]); // each line on its own
                continue;
            }
            // An inner line runs through the rows that are not merged.
            let mut y = 0.0;
            let mut start: Option<f64> = None;
            for (row, row_height) in heights.iter().enumerate() {
                if merged.contains(&row) {
                    if let Some(from) = start.take() {
                        points.push(world(x, from));
                        points.push(world(x, y));
                        points.push([f32::NAN; 3]);
                    }
                } else if start.is_none() {
                    start = Some(y);
                }
                y -= row_height;
            }
            if let Some(from) = start {
                points.push(world(x, from));
                points.push(world(x, y));
                points.push([f32::NAN; 3]);
            }
        }
        let mut y = 0.0;
        for row in std::iter::once(0.0).chain(heights.iter().copied()) {
            y -= row;
            points.push(world(0.0, y));
            points.push(world(width, y));
            points.push([f32::NAN; 3]);
        }
        WireModel {
            name: "table_preview".into(),
            color: WireModel::CYAN,
            line_weight_px: 1.0,
            aabb: WireModel::UNBOUNDED_AABB,
            plinegen: true,
            display_visible: true,
            plot_visible: true,
            geom: std::sync::Arc::new(crate::scene::WireGeom {
                points: points.into(),
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    /// The answer to the number of columns or data rows.
    fn on_count_text(&mut self, input: &str) -> Option<CmdResult> {
        let columns = self.step == Step::Columns;
        let value = if input.is_empty() {
            Some(if columns {
                self.columns.unwrap_or(1)
            } else {
                session().data_rows
            })
        } else if keyword(input, "AUTO") {
            None
        } else if columns && keyword(input, "STYLE") {
            // The current style's starting table, else the first
            // style that has one.
            let current = self
                .style
                .as_ref()
                .filter(|choice| choice.template.is_some())
                .cloned()
                .or_else(|| self.template_styles().next().cloned());
            let Some(choice) = current else {
                return Some(CmdResult::Measurement(
                    t!("There are no table styles containing tables.  Add a table to a table style by using the TABLESTYLE command.").into_owned(),
                ));
            };
            self.template_style = Some(choice);
            self.step = Step::FromStyle;
            return Some(CmdResult::NeedPoint);
        } else if columns && keyword(input, "LINK") {
            if self.links.is_empty() {
                return Some(CmdResult::Measurement(format!(
                    "{}\n{}",
                    t!("No data links exist in the current drawing."),
                    t!("To create a data link use the DATALINK command.")
                )));
            }
            self.step = Step::LinkName;
            return Some(CmdResult::NeedPoint);
        } else {
            match parse_count(input) {
                Count::Value(value) => Some(value),
                Count::NotPositive => return error("Value must be positive and nonzero."),
                Count::Invalid => {
                    return error("Requires a positive nonzero integer or option keyword.")
                }
            }
        };
        if columns {
            self.columns = value;
            self.step = Step::Rows;
        } else {
            self.data_rows = value;
            self.step = self.after_counts();
        }
        Some(CmdResult::NeedPoint)
    }

    /// The answer to one of the prompts of a table made from its style's
    /// starting table.
    fn on_template_text(&mut self, input: &str) -> Option<CmdResult> {
        match self.step {
            Step::FromStyle => {
                if keyword(input, "STYLE") {
                    self.step = Step::FromStyleName;
                } else if keyword(input, "ROWS") {
                    self.step = Step::FromStyleRows;
                } else if keyword(input, "COLUMNS") {
                    self.step = Step::FromStyleColumns;
                } else if keyword(input, "OPTIONS") {
                    self.step = Step::FromStyleOptions;
                } else {
                    return error("Point or option keyword required.");
                }
            }
            Step::FromStyleName => {
                if input == "?" {
                    let names: Vec<&str> = self
                        .template_styles()
                        .map(|choice| choice.name.as_str())
                        .collect();
                    return Some(CmdResult::ReportMeasurement(format!(
                        "{}\n-----------------\n{}",
                        t!("Table Style Name"),
                        names.join("\n")
                    )));
                }
                if !input.is_empty() {
                    let Some(choice) = self
                        .template_styles()
                        .find(|choice| choice.name.eq_ignore_ascii_case(input))
                        .cloned()
                    else {
                        return error("Table style does not contain a table.");
                    };
                    self.template_style = Some(choice);
                }
                self.step = Step::FromStyle;
            }
            Step::FromStyleRows | Step::FromStyleColumns => {
                if !input.is_empty() {
                    let value = match parse_count(input) {
                        Count::Value(value) => value,
                        Count::NotPositive => return error("Value must be positive and nonzero."),
                        Count::Invalid => return error("Requires a positive nonzero integer."),
                    };
                    if self.step == Step::FromStyleRows {
                        self.extra_rows = value;
                    } else {
                        self.extra_columns = value;
                    }
                }
                self.step = Step::FromStyle;
            }
            Step::FromStyleOptions => {
                if input.is_empty() {
                    self.step = Step::FromStyle;
                    return Some(CmdResult::NeedPoint);
                }
                let upper = input.to_ascii_uppercase();
                let picked = TEMPLATE_OPTION_KEYS.iter().position(|(key, word, _)| {
                    upper == *key || (upper.len() > 1 && word.starts_with(&upper))
                });
                match picked {
                    Some(index) => self.step = Step::FromStyleOption(index),
                    None => return error("Invalid option keyword."),
                }
            }
            Step::FromStyleOption(index) => {
                let value = if input.is_empty() {
                    None
                } else if keyword(input, "YES") {
                    Some(true)
                } else if keyword(input, "NO") {
                    Some(false)
                } else {
                    return error("Invalid option keyword.");
                };
                if let Some(value) = value {
                    *template_option(&mut template_options(), index) = value;
                }
                self.step = Step::FromStyleOptions;
            }
            _ => return None,
        }
        Some(CmdResult::NeedPoint)
    }

    /// Back to where the Style, Width or Height option was chosen.
    fn back(window: bool) -> Step {
        if window {
            Step::FirstCorner
        } else {
            Step::Insertion
        }
    }

    fn after_counts(&self) -> Step {
        if self.columns.is_some() && self.data_rows.is_some() {
            Step::Insertion
        } else {
            Step::FirstCorner
        }
    }

    /// The options the current placement prompt offers ("" for none).
    fn placement_options(&self) -> &'static str {
        if !self.dash() {
            return "";
        }
        match (self.step, self.columns, self.data_rows) {
            (Step::Insertion, ..) => "Style/Width/Height",
            (_, None, Some(_)) => "Style/Width",
            (_, Some(_), None) => "Style/Height",
            _ => "",
        }
    }
}

impl CadCommand for TableCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        self.command
    }

    fn prompt(&self) -> String {
        let n = self.command;
        match self.step {
            Step::Columns => t!(
                "%{n}  Enter number of columns or [Auto/from Style/data Link] <%{cols}>:",
                n = n,
                cols = self.columns.unwrap_or(1)
            )
            .into_owned(),
            Step::Rows => t!(
                "%{n}  Enter number of rows or [Auto] <%{rows}>:",
                n = n,
                rows = session().data_rows
            )
            .into_owned(),
            Step::Insertion | Step::FirstCorner => {
                let options = self.placement_options();
                match (self.step == Step::Insertion, options.is_empty()) {
                    (true, true) => t!("%{n}  Specify insertion point:", n = n).into_owned(),
                    (true, false) => t!(
                        "%{n}  Specify insertion point or [%{options}]:",
                        n = n,
                        options = options
                    )
                    .into_owned(),
                    (false, true) => t!("%{n}  Specify first corner:", n = n).into_owned(),
                    (false, false) => t!(
                        "%{n}  Specify first corner or [%{options}]:",
                        n = n,
                        options = options
                    )
                    .into_owned(),
                }
            }
            Step::SecondCorner(_) => t!("%{n}  Specify second corner:", n = n).into_owned(),
            Step::StyleName { .. } => t!(
                "%{n}  Enter table style name <%{style}>:",
                n = n,
                style = self.style.as_ref().map_or("Standard", |s| s.name.as_str())
            )
            .into_owned(),
            Step::Width { .. } => t!(
                "%{n}  Enter cell width <%{width}>:",
                n = n,
                width = crate::entities::prompt_values::length(self.cell_width)
            )
            .into_owned(),
            Step::Height { .. } => t!(
                "%{n}  Enter minimum cell height <%{lines} line>:",
                n = n,
                lines = self.row_lines
            )
            .into_owned(),
            Step::LinkName => {
                t!("%{n}  Enter the name of a data link or [?]:", n = n).into_owned()
            }
            Step::FromStyle => t!(
                "%{n}  Specify insertion point or [Style/Rows/Columns/Options]:",
                n = n
            )
            .into_owned(),
            Step::FromStyleName => t!(
                "%{n}  Enter the name of a table style or [?] <%{style}>:",
                n = n,
                style = self
                    .template_style
                    .as_ref()
                    .map_or("Standard", |s| s.name.as_str())
            )
            .into_owned(),
            Step::FromStyleRows => t!(
                "%{n}  Enter number of additional rows <%{rows}>:",
                n = n,
                rows = self.extra_rows
            )
            .into_owned(),
            Step::FromStyleColumns => t!(
                "%{n}  Enter number of additional columns <%{columns}>:",
                n = n,
                columns = self.extra_columns
            )
            .into_owned(),
            Step::FromStyleOptions => t!(
                "%{n}  Enter an insert option [Label text/Data text/Formulas/fIelds/data liNks/Blocks/cell style Overrides] <exit>:",
                n = n
            )
            .into_owned(),
            Step::FromStyleOption(index) => {
                let on = *template_option(&mut template_options(), index);
                t!(
                    "%{n}  Include %{what} in inserted table? [Yes/No] <%{current}>:",
                    n = n,
                    what = t!(TEMPLATE_OPTION_KEYS[index].2),
                    current = if on { t!("Yes") } else { t!("No") }
                )
                .into_owned()
            }
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Insertion | Step::FirstCorner | Step::SecondCorner(_) | Step::FromStyle => {
                InputKind::Point
            }
            Step::StyleName { .. } | Step::LinkName | Step::FromStyleName => InputKind::FreeText,
            _ => InputKind::SingleToken,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let input = text.trim();
        match self.step {
            Step::Columns | Step::Rows => return self.on_count_text(input),
            Step::Insertion | Step::FirstCorner => {
                let window = self.step == Step::FirstCorner;
                let options = self.placement_options();
                let offered = |word: &str| options.split('/').any(|o| o == word);
                if offered("Style") && keyword(input, "STYLE") {
                    self.step = Step::StyleName { window };
                } else if offered("Width") && keyword(input, "WIDTH") {
                    self.step = Step::Width { window };
                } else if offered("Height") && keyword(input, "HEIGHT") {
                    self.step = Step::Height { window };
                } else if options.is_empty() {
                    return error("Invalid point.");
                } else {
                    return error("Point or option keyword required.");
                }
            }
            Step::SecondCorner(_) => return error("Invalid point."),
            Step::StyleName { window } => {
                self.step = Self::back(window);
                if !input.is_empty() {
                    let Some(choice) = self
                        .styles
                        .iter()
                        .find(|choice| choice.name.eq_ignore_ascii_case(input))
                        .cloned()
                    else {
                        return error("Invalid table style name.");
                    };
                    self.style = Some(choice);
                }
            }
            Step::Width { window } => {
                if !input.is_empty() {
                    match crate::entities::common::parse_typed_length(input) {
                        Some(value) if value > 0.0 => self.cell_width = value,
                        Some(_) => return error("Value must be positive and nonzero."),
                        None => return error("Requires numeric distance or two points."),
                    }
                }
                self.step = Self::back(window);
            }
            Step::Height { window } => {
                if !input.is_empty() {
                    match parse_count(input) {
                        Count::Value(value) => self.row_lines = value,
                        Count::NotPositive => return error("Value must be positive and nonzero."),
                        Count::Invalid => return error("Requires a positive nonzero integer."),
                    }
                }
                self.step = Self::back(window);
            }
            Step::FromStyle
            | Step::FromStyleName
            | Step::FromStyleRows
            | Step::FromStyleColumns
            | Step::FromStyleOptions
            | Step::FromStyleOption(_) => return self.on_template_text(input),
            Step::LinkName => {
                if input == "?" {
                    let names: Vec<&str> =
                        self.links.iter().map(|(name, _)| name.as_str()).collect();
                    return Some(CmdResult::ReportMeasurement(format!(
                        "{}\n---------------\n{}",
                        t!("Data Link Name"),
                        names.join("\n")
                    )));
                }
                let Some((_, handle)) = self
                    .links
                    .iter()
                    .find(|(name, _)| !input.is_empty() && name.eq_ignore_ascii_case(input))
                else {
                    return error("Data link not found.");
                };
                let style = self
                    .style
                    .as_ref()
                    .map_or_else(|| "Standard".to_string(), |s| s.name.clone());
                return Some(CmdResult::Dispatch(format!(
                    "-TABLE _LINK {:X} {}",
                    handle.value(),
                    style
                )));
            }
        }
        Some(CmdResult::NeedPoint)
    }

    fn on_enter(&mut self) -> CmdResult {
        self.on_text_input("").unwrap_or(CmdResult::Cancel)
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        match self.step {
            Step::Insertion => self.place(point, None),
            Step::FirstCorner => {
                self.step = Step::SecondCorner(point);
                CmdResult::NeedPoint
            }
            Step::SecondCorner(first) => self.place(first, Some(point)),
            Step::FromStyle => match self.template_table(point) {
                Some(table) => CmdResult::Edit(DocumentEdit::CommitAndExit(table)),
                None => CmdResult::NeedPoint,
            },
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_mouse_move(&mut self, point: DVec3) -> Option<WireModel> {
        if !self.preview_enabled {
            return None;
        }
        match self.step {
            Step::FromStyle => {
                let EntityType::Table(table) = self.template_table(point)? else {
                    return None;
                };
                let widths: Vec<f64> = table.columns.iter().map(|c| c.width).collect();
                let heights: Vec<f64> = table.rows.iter().map(|r| r.height).collect();
                Some(self.grid_wire(point, &widths, &heights, &spanning_rows(&table)))
            }
            Step::Insertion => Some(self.preview_grid(point, None)),
            Step::SecondCorner(first) => Some(self.preview_grid(first, Some(point))),
            _ => None,
        }
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for TableCommand {
    fn picks_rectangle_corner(&self) -> bool {
        matches!(self.step, Step::SecondCorner(_))
    }
}

/// The Table Style editor's "select table to start from": one object is
/// picked and handed back to the window (none when the pick is ended).
pub struct TableTemplatePickCommand;

impl CadCommand for TableTemplatePickCommand {
    fn name(&self) -> &'static str {
        "TABLESTYLE"
    }

    fn prompt(&self) -> String {
        t!("Select a table:").into_owned()
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: document::Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        CmdResult::Request(HostRequest::TableTemplatePick(Some(handle)))
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Request(HostRequest::TableTemplatePick(None))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Request(HostRequest::TableTemplatePick(None))
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }
}

impl crate::command::EntityPickOptions for TableTemplatePickCommand {
    fn entity_pick_highlights_hover(&self) -> bool {
        true
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["TABLE", "-TABLE"]
});

/// Outcome of launching the table cell editor for a pick (double-click or
/// TABLEDIT). Distinguishes "cell found but locked" — the caller should
/// stop, the indicator is armed — from "nothing to edit" — the caller may
/// fall through to other handlers or re-prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TableCellEditStart {
    /// Cell editor launched.
    Started,
    /// Cell resolved but content-locked/read-only: indicator armed, no
    /// editor.
    LockedCell,
    /// Not a table, or the pick missed the grid.
    NoCell,
}

/// TABLEDIT — edit a table cell's text by picking it. The pick only
/// collects (table, point); the host resolves the cell and launches
/// `TableCellEditCommand`, so the command-first flow and the double-click
/// shortcut share one resolver and one editor setup.
pub struct TableditCommand;

impl TableditCommand {
    pub fn new() -> Self {
        Self
    }
}

impl Default for TableditCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl CadCommand for TableditCommand {
    fn name(&self) -> &'static str {
        "TABLEDIT"
    }

    fn prompt(&self) -> String {
        t!("TABLEDIT  Select a table cell:").into_owned()
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        CmdResult::Request(HostRequest::EditTableCell {
            handle: document::Handle::NULL,
            point,
        })
    }

    // A bare Enter at the pick prompt ends the command (AutoCAD leaves the
    // select-until-valid loop on Enter).
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["TABLEDIT", "-TABLEDIT"]
});

pub struct TableCellEditCommand {
    handle: document::Handle,
    table: document::entities::Table,
    row: usize,
    column: usize,
}

impl TableCellEditCommand {
    pub fn new(
        handle: document::Handle,
        table: &document::entities::Table,
        row: usize,
        column: usize,
    ) -> Self {
        Self {
            handle,
            table: table.clone(),
            row,
            column,
        }
    }

    /// The cell takes the given data type and picture with the text put
    /// in, in the same undo step.
    pub fn with_value_type(mut self, data_type: i32, unit_type: i32, picture: &str) -> Self {
        self.set_value_type(data_type, unit_type, picture);
        self
    }

    fn set_value_type(&mut self, data_type: i32, unit_type: i32, picture: &str) {
        use crate::entities::table::{cell_data_category, cell_data_kind, CELL_DATA_CATEGORIES};
        use document::entities::table::CellStylePropertyFlags as P;
        // A cell whose type turns into a number aligns Top Right, whatever
        // its table style's alignment (measured with Top Center, Middle
        // Left, Bottom Center, Top Left, Middle Right, Bottom Left); an
        // alignment set on the cell itself stays.
        let before = cell_data_kind(&self.table, self.row, self.column)
            .map(|(kind, _)| CELL_DATA_CATEGORIES[kind].0);
        let after = cell_data_category(data_type, unit_type);
        let own_alignment = self
            .table
            .rows
            .get(self.row)
            .and_then(|row| row.cells.get(self.column))
            .and_then(|cell| cell.style.as_ref())
            .is_some_and(|style| style.sets(P::ALIGNMENT));
        let right = (before != Some(after)
            && !own_alignment
            && matches!(
                after,
                "Whole Number" | "Decimal Number" | "Currency" | "Percentage"
            ))
        .then_some(3);
        if let Some(cell) = self.table.cell_mut(self.row, self.column) {
            if let Some(alignment) = right {
                let style = cell.style.get_or_insert_with(Default::default);
                style.alignment = alignment;
                style.property_flags.insert(P::ALIGNMENT);
            }
            let bits = (P::DATA_TYPE | P::DATA_FORMAT).bits() as i32;
            for content in &mut cell.contents {
                content.format_property_flags &= !bits;
                content.format_override_flags &= !bits;
            }
            let style = cell.style.get_or_insert_with(Default::default);
            style.value_data_type = data_type;
            style.value_unit_type = unit_type;
            style.value_format = picture.to_string();
            style.property_flags.insert(P::DATA_TYPE | P::DATA_FORMAT);
        }
    }
}

impl CadCommand for TableCellEditCommand {

    fn name(&self) -> &'static str {
        "TABLE CELL"
    }

    fn prompt(&self) -> String {
        let current = self
            .table
            .cell_text(self.row, self.column)
            .unwrap_or("")
            .replace("\\P", "/n");
        t!(
            "TABLE CELL  Enter text for [%{row},%{column}] <%{current}>:",
            row = self.row,
            column = self.column,
            current = current
        )
        .into_owned()
    }

    // Cell content is free-form prose ("Foo Bar"): Space must type a
    // literal space instead of submitting, Enter finishes, and
    // /n or \n inserts a line break.
    fn input_kind(&self) -> InputKind {
        InputKind::FreeText
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        use document::entities::table::{CellStateFlags, CellStylePropertyFlags};
        // A colour over a whole formula is the cell's text colour: the
        // formula stays a formula instead of becoming coloured text.
        let (text, formula_color) = match crate::entities::table::whole_text_formula_color(text) {
            Some((formula, color)) => (formula, Some(color)),
            None => (text, None),
        };
        // Typed text sets a General cell's type, or a number cell's picture.
        if let Some((data_type, unit_type, picture)) =
            crate::entities::table::typed_entry_type(&self.table, self.row, self.column, text)
        {
            self.set_value_type(data_type, unit_type, &picture);
        }
        let cell = self.table.cell_mut(self.row, self.column)?;
        if cell
            .state
            .intersects(CellStateFlags::CONTENT_LOCKED | CellStateFlags::CONTENT_READ_ONLY)
        {
            return Some(CmdResult::Cancel);
        }
        let formatted = text
            .replace("/n", "\\P")
            .replace("\\n", "\\P")
            .replace('\n', "\\P");
        // A value typed over a formula replaces the field but keeps the
        // content's own format (text height, style, color): `set_text` keeps
        // a Value content's format and starts a bare one for anything else.
        if let Some(content) = cell.contents.first_mut().filter(|c| {
            c.content_type == document::entities::table::TableCellContentType::Field
        }) {
            content.content_type = document::entities::table::TableCellContentType::Value;
            content.field_handle = None;
        }
        cell.set_text(&formatted);
        if let Some(color) = formula_color.filter(|_| {
            !cell
                .state
                .intersects(CellStateFlags::FORMAT_LOCKED | CellStateFlags::FORMAT_READ_ONLY)
        }) {
            let style = cell.style.get_or_insert_with(Default::default);
            style.content_color = color;
            style
                .property_flags
                .insert(CellStylePropertyFlags::CONTENT_COLOR);
        }
        self.table.block_record_handle = None;
        Some(CmdResult::Edit(DocumentEdit::ReplaceMany(
            vec![(
                self.handle,
                vec![EntityType::Table(Box::new(self.table.clone()))],
            )],
            Vec::new(),
        )))
    }

    // Bare Enter (empty buffer) ends the edit *without* writing — the
    // host routes an empty submit here instead of on_text_input(""), so
    // pressing Enter on an untouched cell keeps its current content.
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Done
    }

    fn host_display(&self) -> Option<&dyn crate::command::HostDisplay> {
        Some(self)
    }
}

impl crate::command::HostDisplay for TableCellEditCommand {
    fn table_cell(&self) -> Option<(document::Handle, usize, usize)> {
        Some((self.handle, self.row, self.column))
    }
}

#[cfg(test)]
mod tabledit_tests {
    //! `table_cell_at` is the one resolver shared by the double-click
    //! shortcut and the TABLEDIT pick, so its grid math is pinned here.
    //! `Table::new` seeds 2.5-unit columns and 0.25-unit rows with the
    //! default orientation (horizontal +X, flow down).
    use super::{table_cell_at, TableCellEditCommand, TableCellHit, TableCommand, TableditCommand};
    use crate::command::{CadCommand, CmdResult};
    use document::entities::table::CellStateFlags;
    use document::entities::Table;
    use document::types::Vector3;
    use glam::DVec3;
    use crate::scene::model::wire_model::WireModel;
    use document::EntityType;

    fn table_2x2() -> Table {
        Table::new(Vector3::new(0.0, 0.0, 0.0), 2, 2)
    }

    #[test]
    fn resolves_row_and_column_from_point() {
        let table = table_2x2();
        // Centers of the four cells.
        assert_eq!(
            table_cell_at(&table, None, DVec3::new(1.25, -0.125, 0.0)),
            Some(TableCellHit {
                row: 0,
                column: 0,
                locked: false
            })
        );
        assert_eq!(
            table_cell_at(&table, None, DVec3::new(3.75, -0.125, 0.0)),
            Some(TableCellHit {
                row: 0,
                column: 1,
                locked: false
            })
        );
        assert_eq!(
            table_cell_at(&table, None, DVec3::new(1.25, -0.375, 0.0)),
            Some(TableCellHit {
                row: 1,
                column: 0,
                locked: false
            })
        );
    }

    #[test]
    fn misses_outside_the_grid() {
        let table = table_2x2();
        // Before the insertion point, beyond the last column/row, and a
        // point in the plane's empty space all miss.
        assert_eq!(
            table_cell_at(&table, None, DVec3::new(-0.1, -0.1, 0.0)),
            None
        );
        assert_eq!(
            table_cell_at(&table, None, DVec3::new(6.0, -0.1, 0.0)),
            None
        );
        assert_eq!(
            table_cell_at(&table, None, DVec3::new(1.0, -9.0, 0.0)),
            None
        );
        assert_eq!(table_cell_at(&table, None, DVec3::new(1.0, 1.0, 0.0)), None);
    }

    #[test]
    fn reports_locked_cells() {
        let mut table = table_2x2();
        if let Some(cell) = table.cell_mut(0, 1) {
            cell.state |= CellStateFlags::CONTENT_LOCKED;
        }
        let hit = table_cell_at(&table, None, DVec3::new(3.75, -0.125, 0.0))
            .expect("locked cell still resolves");
        assert!(hit.locked);
        // Its neighbour stays editable through the same pick path.
        assert!(
            !table_cell_at(&table, None, DVec3::new(1.25, -0.125, 0.0))
                .expect("neighbour resolves")
                .locked
        );
    }

    #[test]
    fn table_preview_draws_only_the_grid_lines() {
        let names = ["Title", "Header", "Data"];
        let cmd = TableCommand::configured(None, Some(3), Some(2), 2.5, 1, false, true, names);
        let wire = cmd.preview_grid(DVec3::ZERO, None);
        // Every line is two points closed by a break: no line joins the next.
        assert_eq!(wire.points.len() % 3, 0);
        for line in wire.points.chunks(3) {
            assert!(line[0][0].is_finite() && line[1][0].is_finite());
            assert!(line[2][0].is_nan(), "lines must not join: {line:?}");
            assert!(
                line[0][0] == line[1][0] || line[0][1] == line[1][1],
                "diagonal {line:?}"
            );
        }
    }

    #[test]
    fn table_preview_shows_the_title_row_as_one_cell() {
        let names = ["Title", "Header", "Data"];
        let cmd = TableCommand::configured(None, Some(3), Some(2), 2.5, 1, false, true, names);
        assert!(cmd.title_header().0, "a new table starts with a title row");
        let wire = cmd.preview_grid(DVec3::ZERO, None);
        let verticals: Vec<_> = wire
            .points
            .chunks(3)
            .filter(|l| l[0][0] == l[1][0])
            .collect();
        let (left, right) = (verticals[0][0][0], verticals[verticals.len() - 1][0][0]);
        assert_eq!(verticals.len(), 4, "3 columns: 4 vertical lines");
        for line in &verticals {
            let top = line[0][1].max(line[1][1]);
            if line[0][0] == left || line[0][0] == right {
                assert_eq!(top, 0.0, "the outline reaches the top: {line:?}");
            } else {
                assert!(
                    top < 0.0,
                    "an inner column line must stop under the title: {line:?}"
                );
            }
        }
    }

    fn ghost_extents(wire: &WireModel) -> (f32, f32, usize) {
        let pts: Vec<_> = wire.points.iter().filter(|p| p[0].is_finite()).collect();
        let w = pts.iter().map(|p| p[0]).fold(f32::MIN, f32::max)
            - pts.iter().map(|p| p[0]).fold(f32::MAX, f32::min);
        let h = pts.iter().map(|p| p[1]).fold(f32::MIN, f32::max)
            - pts.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
        let mut xs: Vec<f32> = wire
            .points
            .chunks(3)
            .filter(|l| l[0][0] == l[1][0])
            .map(|l| l[0][0])
            .collect();
        xs.sort_by(|a, b| a.total_cmp(b));
        xs.dedup();
        let columns = xs.len() - 1;
        (w, h, columns)
    }

    #[test]
    fn ghost_matches_the_placed_table() {
        let names = ["Data", "Data", "Data"];
        let mut cmd = TableCommand::configured(None, Some(5), Some(1), 2.5, 1, false, true, names);
        let wire = cmd.preview_grid(DVec3::ZERO, None);
        let (w, h, columns) = ghost_extents(&wire);
        let CmdResult::Edit(crate::command::result::DocumentEdit::CommitAndExit(EntityType::Table(t))) = cmd.on_point(DVec3::ZERO) else {
            panic!("expected a table");
        };
        let tw: f64 = t.columns.iter().map(|c| c.width).sum();
        let th: f64 = t.rows.iter().map(|r| r.height).sum();
        assert_eq!(columns, 5);
        assert_eq!(t.column_count(), 5);
        assert!((w as f64 - tw).abs() < 1e-4 && (h as f64 - th).abs() < 1e-4);
        // One horizontal line per row boundary.
        let horizontals = wire
            .points
            .chunks(3)
            .filter(|l| l[0][1] == l[1][1])
            .count();
        assert_eq!(horizontals, t.rows.len() + 1);
    }

    #[test]
    fn placing_a_table_ends_without_opening_a_cell() {
        let names = ["Title", "Header", "Data"];
        let mut cmd = TableCommand::configured(None, Some(3), Some(2), 2.5, 1, false, true, names);
        match cmd.on_point(DVec3::new(10.0, 20.0, 0.0)) {
            CmdResult::Edit(crate::command::result::DocumentEdit::CommitAndExit(document::EntityType::Table(t))) => {
                assert_eq!(t.column_count(), 3)
            }
            CmdResult::Edit(crate::command::result::DocumentEdit::CommitAndEditText(_)) => panic!("the new table must not open a cell editor"),
            _ => panic!("expected the table to be committed"),
        }
        // the window (two corners) form too
        let mut cmd = TableCommand::configured(None, Some(3), Some(2), 2.5, 1, true, true, names);
        let _ = cmd.on_point(DVec3::ZERO);
        assert!(matches!(
            cmd.on_point(DVec3::new(9.0, -6.0, 0.0)),
            CmdResult::Edit(crate::command::result::DocumentEdit::CommitAndExit(_))
        ));
    }

    #[test]
    fn tabledit_point_hands_point_to_host() {
        let mut cmd = TableditCommand::new();
        assert!(!cmd.needs_entity_pick());
        match cmd.on_point(DVec3::new(1.0, 2.0, 0.0)) {
            CmdResult::Request(crate::command::result::HostRequest::EditTableCell { handle, point }) => {
                assert_eq!(handle, document::Handle::NULL);
                assert_eq!(point, DVec3::new(1.0, 2.0, 0.0));
            }
            _ => panic!("expected EditTableCell"),
        }
        // A bare Enter at the pick prompt ends the command.
        assert!(matches!(cmd.on_enter(), CmdResult::Cancel));
    }

    #[test]
    fn table_cell_edit_formats_newlines() {
        let table = table_2x2();
        let handle = document::Handle::new(42);
        let mut edit_cmd = TableCellEditCommand::new(handle, &table, 0, 0);
        let result = edit_cmd
            .on_text_input("Line1/nLine2\\nLine3\nLine4")
            .expect("cell edit commits");
        match result {
            CmdResult::Edit(crate::command::result::DocumentEdit::ReplaceMany(repl, _)) => {
                assert_eq!(repl.len(), 1);
                if let document::EntityType::Table(t) = &repl[0].1[0] {
                    assert_eq!(t.cell_text(0, 0).unwrap(), "Line1\\PLine2\\PLine3\\PLine4");
                } else {
                    panic!("expected Table entity");
                }
            }
            _ => panic!("expected ReplaceMany"),
        }
    }

    /// A colour picked for the whole text of a formula cell (the editor
    /// wraps it as `{\C1;=...}`) leaves the formula a formula and becomes
    /// the cell's text colour.
    #[test]
    fn a_colour_on_a_whole_formula_is_the_cells_text_colour() {
        use document::entities::table::CellStylePropertyFlags;
        let handle = document::Handle::new(42);
        for (typed, color) in [
            (
                "{\\C1;=(A1*455)/1000}",
                document::types::Color::from_index(1),
            ),
            ("\\C3;=A1+A2", document::types::Color::from_index(3)),
            (
                // As the editor writes a true colour: red in the low byte.
                "{\\c255;=A1*2}",
                document::types::Color::Rgb { r: 255, g: 0, b: 0 },
            ),
        ] {
            let mut table = table_2x2();
            table.set_cell_text(1, 0, "2");
            let mut edit_cmd = TableCellEditCommand::new(handle, &table, 0, 1);
            let Some(CmdResult::Edit(crate::command::result::DocumentEdit::ReplaceMany(repl, _))) =
                edit_cmd.on_text_input(typed)
            else {
                panic!("expected ReplaceMany");
            };
            let document::EntityType::Table(t) = &repl[0].1[0] else {
                panic!("expected Table entity");
            };
            let formula = typed[typed.find(';').unwrap() + 1..].trim_end_matches('}');
            assert_eq!(t.cell_text(0, 1).unwrap(), formula, "{typed}");
            let style = t.cell(0, 1).unwrap().style.as_ref().expect("a cell style");
            assert!(
                style
                    .property_flags
                    .contains(CellStylePropertyFlags::CONTENT_COLOR),
                "{typed}"
            );
            assert_eq!(style.content_color, color, "{typed}");
        }
        // A colour on part of the text, or on plain text, stays in the text.
        for typed in ["{\\C1;=A1}+2", "{\\C1;abc}", "=A1{\\C1;*2}"] {
            let table = table_2x2();
            let mut edit_cmd = TableCellEditCommand::new(handle, &table, 0, 1);
            let Some(CmdResult::Edit(crate::command::result::DocumentEdit::ReplaceMany(repl, _))) =
                edit_cmd.on_text_input(typed)
            else {
                panic!("expected ReplaceMany");
            };
            let document::EntityType::Table(t) = &repl[0].1[0] else {
                panic!("expected Table entity");
            };
            assert_eq!(t.cell_text(0, 1).unwrap(), typed);
        }
    }

    /// A value typed over a formula keeps the content's own format: a
    /// text height set on the cell must not fall back to the cell style's.
    #[test]
    fn typing_over_a_formula_keeps_the_content_text_height() {
        use document::entities::table::{CellContent, TableCellContentType};
        let mut table = table_2x2();
        let mut content = CellContent::text("");
        content.content_type = TableCellContentType::Field;
        content.field_handle = Some(document::Handle::new(77));
        content.text_height = 0.3;
        content.format_override_flags = 128;
        table.cell_mut(1, 1).unwrap().contents = vec![content];
        let handle = document::Handle::new(42);
        let mut edit_cmd = TableCellEditCommand::new(handle, &table, 1, 1);
        let Some(CmdResult::Edit(crate::command::result::DocumentEdit::ReplaceMany(repl, _))) =
            edit_cmd.on_text_input("9.1")
        else {
            panic!("expected ReplaceMany");
        };
        let document::EntityType::Table(t) = &repl[0].1[0] else {
            panic!("expected Table entity");
        };
        let content = &t.cell(1, 1).unwrap().contents[0];
        assert_eq!(content.content_type, TableCellContentType::Value);
        assert_eq!(content.field_handle, None);
        assert_eq!(content.text_height, 0.3);
        assert_eq!(content.format_override_flags & 128, 128);
        assert_eq!(t.cell_text(1, 1).unwrap(), "9.1");
    }
}

/// Collects table cell picks for a picked-cell tool and hands them to
/// `<name> x y z …` (a host that wants more picks starts it again).
pub struct CellPointsCommand {
    name: &'static str,
    prompts: Vec<&'static str>,
    points: Vec<DVec3>,
}

impl CellPointsCommand {
    pub fn new(name: &'static str, prompts: Vec<&'static str>) -> Self {
        Self {
            name,
            prompts,
            points: Vec::new(),
        }
    }
}

impl CadCommand for CellPointsCommand {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        let prompt = self.prompts[self.points.len().min(self.prompts.len() - 1)];
        t!(prompt).into_owned()
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        self.points.push(point);
        if self.points.len() < self.prompts.len() {
            return CmdResult::NeedPoint;
        }
        let points: Vec<String> = self
            .points
            .iter()
            .map(|p| format!("{} {} {}", p.x, p.y, p.z))
            .collect();
        CmdResult::Dispatch(format!("{} {}", self.name, points.join(" ")))
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    /// TABLE reads its columns and rows as counts.
    #[test]
    fn table_reads_its_counts() {
        assert!(matches!(parse_count("=2*3"), Count::Value(6)));
        assert!(matches!(parse_count("0"), Count::NotPositive));
        assert!(matches!(parse_count("-2"), Count::NotPositive));
        assert!(matches!(parse_count("2.5"), Count::Invalid));
    }
}

#[cfg(test)]
#[path = "table_cmd_prompt_units_tests.rs"]
mod table_cmd_prompt_units_tests;
