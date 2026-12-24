//! Dialogs used by the Annotate tab's table and drawing-data tools.
//!
//! The working state lives outside the drawing until the user presses OK or
//! Finish.  That keeps Cancel lossless and lets the wizard validate one page
//! before advancing to the next.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fmt;

use document::types::Handle;
use iced::widget::{
    Space, button, checkbox, column, container, pick_list, row, scrollable, text, text_input,
};
use iced::{Border, Element, Fill, Length, Theme};

use crate::ui::message::Message;
use crate::t;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt, form_radio};
use crate::ui::messages::TableMsg;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableSource {
    #[default]
    Empty,
    DataLink,
    DataExtraction,
}

impl fmt::Display for TableSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Empty => t!("Empty table").into_owned(),
            Self::DataLink => t!("Data link").into_owned(),
            Self::DataExtraction => t!("Data extraction").into_owned(),
        };
        f.write_str(&label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TableInsertion {
    #[default]
    Point,
    Window,
}

impl fmt::Display for TableInsertion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Point => t!("Specify insertion point").into_owned(),
            Self::Window => t!("Specify window").into_owned(),
        };
        f.write_str(&label)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DataLinkChoice {
    pub handle: Handle,
    pub name: String,
    pub path: String,
    /// What the link takes from its source (sheet, range…).
    pub details: String,
    pub valid: bool,
}

impl fmt::Display for DataLinkChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.valid {
            write!(f, "🔗 {}", self.name)
        } else {
            write!(f, "⚠ {}", self.name)
        }
    }
}

#[derive(Debug, Clone)]
pub struct TableInsertState {
    pub styles: Vec<String>,
    pub style: String,
    pub source: TableSource,
    pub links: Vec<DataLinkChoice>,
    pub link: Option<DataLinkChoice>,
    pub insertion: TableInsertion,
    pub columns: String,
    pub data_rows: String,
    pub column_width: String,
    /// Row height, in lines of the row's text.
    pub row_height: String,
    /// Window insertion keeps the column count (else the column width).
    pub columns_fixed: bool,
    /// Window insertion keeps the data row count (else the row height).
    pub rows_fixed: bool,
    pub preview: bool,
    pub first_row_style: String,
    pub second_row_style: String,
    pub other_row_style: String,
    /// The selected table style's own cell styles, offered for the rows.
    pub cell_styles: Vec<String>,
    /// The selected style's starting table: its first column width and
    /// first row height (lines), shown fixed; rows and columns are added
    /// to it.
    pub template: Option<(String, String)>,
    pub extra_columns: String,
    pub extra_rows: String,
    /// What the placed table keeps from the starting table.
    pub template_options: crate::modules::annotate::table_cmd::TemplateOptions,
    pub error: String,
}

impl Default for TableInsertState {
    fn default() -> Self {
        Self {
            styles: vec!["Standard".into()],
            style: "Standard".into(),
            source: TableSource::Empty,
            links: Vec::new(),
            link: None,
            insertion: TableInsertion::Point,
            columns: "5".into(),
            data_rows: "1".into(),
            column_width: "63.5".into(),
            row_height: "1".into(),
            columns_fixed: true,
            rows_fixed: true,
            preview: true,
            first_row_style: "Title".into(),
            second_row_style: "Header".into(),
            other_row_style: "Data".into(),
            cell_styles: Vec::new(),
            template: None,
            extra_columns: "0".into(),
            extra_rows: "0".into(),
            template_options: Default::default(),
            error: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum TableInsertField {
    Style(String),
    Source(TableSource),
    Link(DataLinkChoice),
    Insertion(TableInsertion),
    Columns(String),
    DataRows(String),
    ColumnWidth(String),
    RowHeight(String),
    ColumnsFixed(bool),
    RowsFixed(bool),
    Preview(bool),
    FirstRowStyle(String),
    SecondRowStyle(String),
    OtherRowStyle(String),
    ExtraColumns(String),
    ExtraRows(String),
    /// One of the starting table options (prompt order) and its new state.
    TemplateOption(usize, bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkPathType {
    #[default]
    Full,
    Relative,
    FileName,
}

impl fmt::Display for LinkPathType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Full => t!("Full path").into_owned(),
            Self::Relative => t!("Relative path").into_owned(),
            Self::FileName => t!("No path").into_owned(),
        };
        f.write_str(&label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LinkRange {
    #[default]
    EntireSheet,
    NamedRange,
    CellRange,
}

impl fmt::Display for LinkRange {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::EntireSheet => t!("Entire sheet").into_owned(),
            Self::NamedRange => t!("Named range").into_owned(),
            Self::CellRange => t!("Cell range").into_owned(),
        };
        f.write_str(&label)
    }
}

#[derive(Debug, Clone)]
pub struct DataLinkManagerState {
    pub links: Vec<DataLinkChoice>,
    pub selected: Option<DataLinkChoice>,
    pub editing: bool,
    pub editing_handle: Option<Handle>,
    pub name: String,
    pub path: String,
    pub path_type: LinkPathType,
    pub range_kind: LinkRange,
    pub range: String,
    pub sheets: Vec<String>,
    pub sheet: String,
    pub named_ranges: Vec<String>,
    pub allow_write: bool,
    pub use_source_formatting: bool,
    pub update_source_formatting: bool,
    pub insert_table: bool,
    pub more_options: bool,
    pub preview: Vec<Vec<String>>,
    pub status: String,
}

impl Default for DataLinkManagerState {
    fn default() -> Self {
        Self {
            links: Vec::new(),
            selected: None,
            editing: false,
            editing_handle: None,
            name: String::new(),
            path: String::new(),
            path_type: LinkPathType::Full,
            range_kind: LinkRange::EntireSheet,
            range: String::new(),
            sheets: Vec::new(),
            sheet: String::new(),
            named_ranges: Vec::new(),
            allow_write: false,
            use_source_formatting: true,
            update_source_formatting: true,
            insert_table: false,
            more_options: false,
            preview: Vec::new(),
            status: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
pub enum DataLinkField {
    Name(String),
    Path(String),
    PathType(LinkPathType),
    RangeKind(LinkRange),
    Range(String),
    Sheet(String),
    AllowWrite(bool),
    UseSourceFormatting(bool),
    UpdateSourceFormatting(bool),
    InsertTable(bool),
    MoreOptions(bool),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtractionPage {
    #[default]
    Begin,
    Source,
    Objects,
    Properties,
    Refine,
    Output,
    TableStyle,
    Finish,
}

impl ExtractionPage {
    pub const fn number(self) -> usize {
        match self {
            Self::Begin => 1,
            Self::Source => 2,
            Self::Objects => 3,
            Self::Properties => 4,
            Self::Refine => 5,
            Self::Output => 6,
            Self::TableStyle => 7,
            Self::Finish => 8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtractionBegin {
    #[default]
    New,
    Template,
    Edit,
}

impl fmt::Display for ExtractionBegin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::New => t!("Create a new data extraction").into_owned(),
            Self::Template => t!("Use a previous extraction as a template").into_owned(),
            Self::Edit => t!("Edit an existing data extraction").into_owned(),
        };
        f.write_str(&label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ExtractionSource {
    #[default]
    CurrentDrawing,
    CurrentSelection,
    DrawingsAndFolders,
}

impl fmt::Display for ExtractionSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::CurrentDrawing => t!("Current drawing").into_owned(),
            Self::CurrentSelection => t!("Selected objects in current drawing").into_owned(),
            Self::DrawingsAndFolders => t!("Drawings / folders").into_owned(),
        };
        f.write_str(&label)
    }
}

#[derive(Debug, Clone)]
pub struct ExtractionObject {
    pub name: String,
    pub checked: bool,
    pub count: usize,
    /// A block reference, listed by its block name.
    pub block: bool,
    /// What the object offers: `(key, display name, category)`.
    pub properties: Vec<(String, String, String)>,
}

#[derive(Debug, Clone)]
pub struct ExtractionProperty {
    pub key: String,
    pub name: String,
    pub category: String,
    pub checked: bool,
}

#[derive(Debug, Clone)]
pub struct DataExtractionState {
    pub page: ExtractionPage,
    pub begin: ExtractionBegin,
    pub settings_path: String,
    pub source: ExtractionSource,
    pub include_current: bool,
    pub include_subfolders: bool,
    pub source_files: Vec<String>,
    pub selection_handles: Vec<Handle>,
    pub objects: Vec<ExtractionObject>,
    /// Object list filters: every type, or blocks / non-blocks only.
    pub display_all_types: bool,
    pub blocks_only: bool,
    pub attributed_blocks_only: bool,
    pub in_use_only: bool,
    pub properties: Vec<ExtractionProperty>,
    pub categories: BTreeSet<String>,
    /// Categories the user filtered out of the property list.
    pub hidden_categories: BTreeSet<String>,
    pub combine_identical: bool,
    pub show_count: bool,
    pub show_name: bool,
    pub preview: Vec<Vec<String>>,
    pub output_table: bool,
    pub output_file: bool,
    pub output_path: String,
    pub table_styles: Vec<String>,
    pub table_style: String,
    pub table_title: String,
    pub title_cell_style: String,
    pub header_cell_style: String,
    pub data_cell_style: String,
    pub property_headers: bool,
    /// Object names and property keys a loaded settings file chose; they
    /// decide what starts checked once the objects are listed.
    pub saved_objects: Option<BTreeSet<String>>,
    pub saved_properties: Option<BTreeSet<String>>,
    pub error: String,
}

impl Default for DataExtractionState {
    fn default() -> Self {
        Self {
            page: ExtractionPage::Begin,
            begin: ExtractionBegin::New,
            settings_path: String::new(),
            source: ExtractionSource::DrawingsAndFolders,
            include_current: true,
            include_subfolders: true,
            source_files: Vec::new(),
            selection_handles: Vec::new(),
            objects: Vec::new(),
            display_all_types: true,
            blocks_only: false,
            attributed_blocks_only: false,
            in_use_only: true,
            properties: Vec::new(),
            categories: BTreeSet::new(),
            hidden_categories: BTreeSet::new(),
            combine_identical: true,
            show_count: true,
            show_name: true,
            preview: Vec::new(),
            output_table: false,
            output_file: false,
            output_path: String::new(),
            table_styles: vec!["Standard".into()],
            table_style: "Standard".into(),
            table_title: String::new(),
            title_cell_style: "Title".into(),
            header_cell_style: "Header".into(),
            data_cell_style: "Data".into(),
            property_headers: true,
            saved_objects: None,
            saved_properties: None,
            error: String::new(),
        }
    }
}

impl DataExtractionState {
    /// Whether an object passes the object page's display options.
    pub fn shows_object(&self, object: &ExtractionObject) -> bool {
        if self.display_all_types {
            return !self.attributed_blocks_only || object.block;
        }
        object.block == self.blocks_only && (!self.attributed_blocks_only || object.block)
    }
}

#[derive(Debug, Clone)]
pub enum DataExtractionField {
    Begin(ExtractionBegin),
    SettingsPath(String),
    Source(ExtractionSource),
    IncludeCurrent(bool),
    IncludeSubfolders(bool),
    Object(usize, bool),
    Property(usize, bool),
    Category(String, bool),
    CombineIdentical(bool),
    ShowCount(bool),
    ShowName(bool),
    OutputTable(bool),
    OutputFile(bool),
    OutputPath(String),
    TableStyle(String),
    TableTitle(String),
    DisplayAllTypes(bool),
    BlocksOnly(bool),
    AttributedBlocksOnly(bool),
    InUseOnly(bool),
    TitleCellStyle(String),
    HeaderCellStyle(String),
    DataCellStyle(String),
    PropertyHeaders(bool),
}

fn muted(theme: &Theme) -> iced::widget::text::Style {
    iced::widget::text::Style {
        color: Some(crate::ui::style::readable::muted_text(theme)),
    }
}

fn group<'a>(title: impl Into<String>, body: Element<'a, Message>) -> Element<'a, Message> {
    container(column![text(title.into()).size(11).style(muted), body].spacing(7))
        .padding(9)
        .width(Fill)
        .style(|theme: &Theme| container::Style {
            border: Border {
                width: 1.0,
                radius: 4.0.into(),
                color: theme.palette().background.strong.color,
            },
            ..Default::default()
        })
        .into()
}

/// [`labeled_input`] for a whole number: the box shows the check of the
/// shared number field.
fn labeled_count<'a>(
    label: impl Into<String>,
    value: &'a str,
    msg: fn(String) -> Message,
) -> Element<'a, Message> {
    row![
        text(label.into()).size(11).style(muted).width(118),
        crate::ui::style::panel_look::number_checked(
            text_input("", value)
                .on_input(msg)
                .padding([4, 7])
                .size(12)
                .width(Fill),
            value,
            crate::entities::entry::EntryKind::Count,
            text_input::default,
        )
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

fn labeled_input<'a>(
    label: impl Into<String>,
    value: &'a str,
    msg: fn(String) -> Message,
) -> Element<'a, Message> {
    row![
        text(label.into()).size(11).style(muted).width(118),
        text_input("", value)
            .on_input(msg)
            .padding([4, 7])
            .size(12)
            .width(Fill)
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

fn cell_style_picker<'a>(
    label: impl Into<String>,
    selected: &'a str,
    msg: fn(String) -> Message,
) -> Element<'a, Message> {
    cell_style_picker_from(label, selected, Vec::new(), msg)
}

/// The cell style a row takes: Title, Header, Data or one of `extra` (the
/// table style's own cell styles).
fn cell_style_picker_from<'a>(
    label: impl Into<String>,
    selected: &'a str,
    extra: Vec<String>,
    msg: fn(String) -> Message,
) -> Element<'a, Message> {
    let mut options = vec![
        "Title".to_string(),
        "Header".to_string(),
        "Data".to_string(),
    ];
    options.extend(extra);
    row![
        text(label.into()).size(11).style(muted).width(118),
        pick_list(Some(selected.to_string()), options, |value| value.clone(),)
            .on_select(msg)
            .padding([3, 6])
            .text_size(12)
            .width(Fill),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

fn radio_button<'a>(
    selected: bool,
    label: impl Into<String>,
    msg: Message,
) -> Element<'a, Message> {
    form_radio(label, true, selected.then_some(true), move |_| msg.clone()).into()
}

fn preview_grid<'a>(rows: &'a [Vec<String>]) -> Element<'a, Message> {
    if rows.is_empty() {
        return text(t!("No preview available."))
            .size(11)
            .style(muted)
            .into();
    }
    let lines = rows
        .iter()
        .take(8)
        .map(|row| row.join("  |  "))
        .collect::<Vec<_>>()
        .join("\n");
    container(text(lines).size(11))
        .padding(6)
        .width(Fill)
        .into()
}

/// Most columns and rows the dialog's sample draws; more are shown as "…".
const PREVIEW_MAX_COLUMNS: usize = 8;
const PREVIEW_MAX_ROWS: usize = 10;

/// One row of the Insert Table sample.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PreviewRow {
    label: String,
    /// The row is one merged cell across the table (the title row).
    spans_all_columns: bool,
    /// The row takes the header style: it shows the sample's headings.
    header: bool,
}

/// What the Insert Table sample draws: the columns and rows the typed
/// counts and row styles will give the table.
#[derive(Debug, Clone, PartialEq, Eq)]
struct PreviewLayout {
    columns: usize,
    /// More columns than drawn: the last drawn column shows "…".
    more_columns: bool,
    rows: Vec<PreviewRow>,
}

/// A count typed in the dialog; anything unusable counts as one.
fn preview_count(text: &str) -> usize {
    crate::entities::common::parse_typed_count(text)
        .and_then(|n| usize::try_from(n).ok())
        .filter(|n| *n > 0)
        .unwrap_or(1)
}

/// The sample for the dialog's state. A new table has the first row, the
/// second row, then `data_rows` rows of the other-row style, like the table
/// the command places.
fn insert_table_preview_layout(state: &TableInsertState) -> PreviewLayout {
    let columns = preview_count(&state.columns);
    let data_rows = preview_count(&state.data_rows);
    let label = |name: &str| -> String {
        if name.eq_ignore_ascii_case("Title") {
            t!("Title").into_owned()
        } else if name.eq_ignore_ascii_case("Header") {
            t!("Header").into_owned()
        } else if name.eq_ignore_ascii_case("Data") {
            t!("Data").into_owned()
        } else {
            name.to_string()
        }
    };
    let row = |name: &str| PreviewRow {
        label: label(name),
        spans_all_columns: name.eq_ignore_ascii_case("Title"),
        header: name.eq_ignore_ascii_case("Header"),
    };
    let mut rows = vec![row(&state.first_row_style), row(&state.second_row_style)];
    rows.extend(std::iter::repeat_n(
        row(&state.other_row_style),
        data_rows.min(PREVIEW_MAX_ROWS),
    ));
    if data_rows.saturating_add(2) > PREVIEW_MAX_ROWS {
        rows.truncate(PREVIEW_MAX_ROWS);
        if let Some(last) = rows.last_mut() {
            *last = PreviewRow {
                label: "\u{2026}".into(),
                spans_all_columns: false,
                header: false,
            };
        }
    }
    PreviewLayout {
        columns: columns.min(PREVIEW_MAX_COLUMNS),
        more_columns: columns > PREVIEW_MAX_COLUMNS,
        rows,
    }
}

/// The Insert Table dialog's sample of the table to be placed: the sample
/// parts list in the typed columns and rows, each row's cell style named in
/// a margin on its left.
struct InsertTablePreview {
    layout: PreviewLayout,
}

impl iced::widget::canvas::Program<Message> for InsertTablePreview {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &iced::Renderer,
        theme: &Theme,
        bounds: iced::Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<iced::widget::canvas::Geometry> {
        use iced::Point;
        use iced::widget::canvas::{Frame, Path, Stroke, Text};
        use crate::ui::style::tablestyle::{sample_data, sample_header, sample_title};
        let mut frame = Frame::new(renderer, bounds.size());
        let ink = theme.palette().background.base.text;
        frame.fill(
            &Path::rectangle(Point::ORIGIN, bounds.size()),
            theme.palette().background.weak.color,
        );
        // The margin holding each row's cell style name.
        const GUTTER: f32 = 96.0;
        let (left, top) = (GUTTER, 8.0);
        let (width, height) = (bounds.width - GUTTER - 12.0, bounds.height - 16.0);
        let rows = self.layout.rows.len().max(1);
        let columns = self.layout.columns.max(1);
        let row_h = height / rows as f32;
        let col_w = width / columns as f32;
        let stroke = Stroke::default()
            .with_color(ink.scale_alpha(0.8))
            .with_width(1.0);
        for k in 0..=rows {
            let y = top + k as f32 * row_h;
            frame.stroke(
                &Path::line(Point::new(left, y), Point::new(left + width, y)),
                stroke,
            );
        }
        for (r, row) in self.layout.rows.iter().enumerate() {
            let y0 = top + r as f32 * row_h;
            for k in 0..=columns {
                // A merged row has no inner column lines.
                if row.spans_all_columns && k != 0 && k != columns {
                    continue;
                }
                let x = left + k as f32 * col_w;
                frame.stroke(
                    &Path::line(Point::new(x, y0), Point::new(x, y0 + row_h)),
                    stroke,
                );
            }
        }
        let label = |frame: &mut Frame,
                     content: String,
                     x: f32,
                     y: f32,
                     size: f32,
                     color: iced::Color,
                     align_x: iced::advanced::text::Alignment| {
            frame.fill_text(Text {
                content,
                position: crate::ui::style::text::snap_point(Point::new(x, y)),
                color,
                size: iced::Pixels(size),
                align_x,
                align_y: iced::alignment::Vertical::Center,
                ..Default::default()
            });
        };
        let centre = iced::advanced::text::Alignment::Center;
        let tag = theme.palette().primary.base.color;
        let mut data_row = 0;
        for (r, row) in self.layout.rows.iter().enumerate() {
            let y = top + (r as f32 + 0.5) * row_h;
            label(
                &mut frame,
                row.label.clone(),
                left - 6.0,
                y,
                10.0,
                tag,
                iced::advanced::text::Alignment::Right,
            );
            if row.spans_all_columns {
                label(&mut frame, sample_title(), left + width / 2.0, y, 13.0, ink, centre);
                continue;
            }
            for column in 0..columns {
                let content = if self.layout.more_columns && column + 1 == columns
                    || row.label == "\u{2026}"
                {
                    "\u{2026}".to_string()
                } else if row.header {
                    sample_header(column)
                } else {
                    sample_data(data_row, column)
                };
                label(
                    &mut frame,
                    content,
                    left + (column as f32 + 0.5) * col_w,
                    y,
                    11.0,
                    ink,
                    centre,
                );
            }
            if !row.header {
                data_row += 1;
            }
        }
        vec![frame.into_geometry()]
    }
}

/// One of a set of exclusive choices drawn as an on/off switch: turning a
/// switch on picks its choice; the picked one stays on.
fn switch_choice<'a>(
    selected: bool,
    label: impl Into<String>,
    msg: Message,
) -> Element<'a, Message> {
    switch_choice_opt(selected, label, Some(msg))
}

/// `switch_choice` that may be unavailable (`None`: shown disabled).
fn switch_choice_opt<'a>(
    selected: bool,
    label: impl Into<String>,
    msg: Option<Message>,
) -> Element<'a, Message> {
    let mut switch = crate::ui::style::settings::switch(selected);
    if let Some(msg) = msg.clone() {
        switch = switch.on_toggle(move |_| msg.clone());
    }
    let label = text(label.into()).size(11);
    let label: Element<'a, Message> = if msg.is_some() {
        label.into()
    } else {
        label.style(muted).into()
    };
    row![switch, label].spacing(8).align_y(iced::Center).into()
}

pub fn table_insert_view<'a>(
    state: &'a TableInsertState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'a, Message> {
    let style = pick_list(Some(state.style.clone()), state.styles.clone(), |value| {
        value.clone()
    })
    .on_select(|v0| Message::Table(TableMsg::InsertStyle(v0)))
    .padding([3, 6])
    .text_size(12)
    .width(Fill);
    let source = column![
        switch_choice(
            state.source == TableSource::Empty,
            if state.template.is_some() {
                t!("Start from table style")
            } else {
                t!("Start from empty table")
            },
            Message::Table(TableMsg::InsertField(TableInsertField::Source(TableSource::Empty)))
        ),
        switch_choice(
            state.source == TableSource::DataLink,
            t!("Start from data link"),
            Message::Table(TableMsg::InsertField(TableInsertField::Source(TableSource::DataLink)))
        ),
        switch_choice(
            state.source == TableSource::DataExtraction,
            t!("Start from data extraction"),
            Message::Table(TableMsg::InsertField(TableInsertField::Source(TableSource::DataExtraction)))
        ),
    ]
    .spacing(5);
    let link_picker: Element<'_, Message> = if state.source == TableSource::DataLink {
        row![
            text(t!("Data link")).size(11).style(muted).width(118),
            pick_list(state.link.clone(), state.links.clone(), |value| value
                .to_string())
            .on_select(|value| Message::Table(TableMsg::InsertField(TableInsertField::Link(value))))
            .padding([3, 6])
            .text_size(12)
            .width(Fill),
            button(text(t!("Manage…")).size(11))
                .on_press(Message::DataLink(DataLinkMsg::ManagerOpen))
                .padding([4, 8]),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    } else {
        Space::new().height(0).into()
    };
    let insertion = column![
        switch_choice(
            state.insertion == TableInsertion::Point,
            t!("Specify insertion point"),
            Message::Table(TableMsg::InsertField(TableInsertField::Insertion(TableInsertion::Point)))
        ),
        switch_choice_opt(
            state.insertion == TableInsertion::Window,
            t!("Specify window"),
            // A starting table keeps its own sizes: no window (the switch
            // shows disabled).
            (!(state.template.is_some() && state.source == TableSource::Empty)).then(|| {
                Message::Table(TableMsg::InsertField(TableInsertField::Insertion(TableInsertion::Window)))
            }),
        ),
    ]
    .spacing(5);
    // In window mode one value of each pair comes from the window ("Auto");
    // the switch marks the one kept.
    let window = state.insertion == TableInsertion::Window;
    let setting = |label: Cow<'static, str>,
                   value: &'a str,
                   kept: bool,
                   keep: Message,
                   suffix: Option<Cow<'static, str>>,
                   kind: crate::entities::entry::EntryKind,
                   msg: fn(String) -> Message|
     -> Element<'a, Message> {
        let input: Element<'a, Message> = if window && !kept {
            text_input("", &t!("Auto"))
                .padding([4, 7])
                .size(12)
                .width(Fill)
                .into()
        } else {
            // The column width is a length; the others are whole numbers.
            crate::ui::style::panel_look::number_checked(
                text_input("", value)
                    .on_input(msg)
                    .padding([4, 7])
                    .size(12)
                    .width(Fill),
                value,
                kind,
                text_input::default,
            )
        };
        let mut line = row![].spacing(6).align_y(iced::Center);
        if window {
            line = line.push(
                crate::ui::style::settings::switch(kept).on_toggle(move |_| keep.clone()),
            );
        }
        line = line
            .push(text(label).size(11).style(muted).width(92))
            .push(input);
        if let Some(suffix) = suffix {
            line = line.push(text(suffix).size(11).style(muted));
        }
        line.into()
    };
    let settings = column![
        setting(
            t!("Columns"),
            &state.columns,
            state.columns_fixed,
            Message::Table(TableMsg::InsertField(TableInsertField::ColumnsFixed(true))),
            None,
            crate::entities::entry::EntryKind::Count,
            |v| Message::Table(TableMsg::InsertField(TableInsertField::Columns(v)))
        ),
        setting(
            t!("Column width"),
            &state.column_width,
            !state.columns_fixed,
            Message::Table(TableMsg::InsertField(TableInsertField::ColumnsFixed(false))),
            None,
            crate::entities::entry::LENGTH,
            |v| Message::Table(TableMsg::InsertField(TableInsertField::ColumnWidth(v)))
        ),
        setting(
            t!("Data rows"),
            &state.data_rows,
            state.rows_fixed,
            Message::Table(TableMsg::InsertField(TableInsertField::RowsFixed(true))),
            None,
            crate::entities::entry::EntryKind::Count,
            |v| Message::Table(TableMsg::InsertField(TableInsertField::DataRows(v)))
        ),
        setting(
            t!("Row height"),
            &state.row_height,
            !state.rows_fixed,
            Message::Table(TableMsg::InsertField(TableInsertField::RowsFixed(false))),
            Some(t!("Line(s)")),
            crate::entities::entry::EntryKind::Count,
            |v| Message::Table(TableMsg::InsertField(TableInsertField::RowHeight(v)))
        ),
    ]
    .spacing(5);
    let cell_styles = column![
        cell_style_picker_from(
            t!("First row"),
            &state.first_row_style,
            state.cell_styles.clone(),
            |v| { Message::Table(TableMsg::InsertField(TableInsertField::FirstRowStyle(v))) }
        ),
        cell_style_picker_from(
            t!("Second row"),
            &state.second_row_style,
            state.cell_styles.clone(),
            |v| { Message::Table(TableMsg::InsertField(TableInsertField::SecondRowStyle(v))) }
        ),
        cell_style_picker_from(
            t!("All other rows"),
            &state.other_row_style,
            state.cell_styles.clone(),
            |v| { Message::Table(TableMsg::InsertField(TableInsertField::OtherRowStyle(v))) }
        ),
    ]
    .spacing(5);
    // Left: what the table starts from and its sample; right: how it is
    // placed and sized, and the row styles.
    let preview: Element<'a, Message> = if state.preview {
        iced::widget::canvas(InsertTablePreview {
            layout: insert_table_preview_layout(state),
        })
        .width(Fill)
        .height(Fill)
        .into()
    } else {
        Space::new().height(Fill).into()
    };
    let left = column![
        group(
            t!("Table style"),
            row![
                style,
                button(text(t!("Table Style…")).size(11))
                    .on_press(Message::Table(TableMsg::InsertManageStyles))
                    .padding([4, 8]),
            ]
            .spacing(8)
            .align_y(iced::Center)
            .into()
        ),
        group(
            t!("Insert options"),
            column![source, link_picker].spacing(4).into()
        ),
        checkbox(state.preview)
            .label(t!("Preview"))
            .on_toggle(|v| Message::Table(TableMsg::InsertField(TableInsertField::Preview(v))))
            .size(14),
        preview,
    ]
    .spacing(8)
    .width(Fill);
    let right = match (&state.template, state.source) {
        (Some((width, lines)), TableSource::Empty) => {
            let fixed =
                |label: Cow<'static, str>, value: &str, suffix: Option<Cow<'static, str>>| {
                    let mut line = row![
                        text(label).size(11).style(muted).width(118),
                        text(value.to_string()).size(12).style(muted).width(Fill),
                    ]
                    .spacing(6)
                    .align_y(iced::Center);
                    if let Some(suffix) = suffix {
                        line = line.push(text(suffix).size(11).style(muted));
                    }
                    Element::from(line)
                };
            let sizes = column![
                labeled_count(t!("Additional columns"), &state.extra_columns, |v| {
                    Message::Table(TableMsg::InsertField(TableInsertField::ExtraColumns(v)))
                }),
                fixed(t!("Column width"), width, None),
                labeled_count(t!("Additional rows"), &state.extra_rows, |v| {
                    Message::Table(TableMsg::InsertField(TableInsertField::ExtraRows(v)))
                }),
                fixed(t!("Row height"), lines, Some(t!("Line(s)"))),
            ]
            .spacing(5);
            let o = state.template_options;
            let option = |label: Cow<'static, str>, index: usize, on: bool| {
                Element::from(
                    checkbox(on)
                        .label(label)
                        .on_toggle(move |v| {
                            Message::Table(TableMsg::InsertField(TableInsertField::TemplateOption(index, v)))
                        })
                        .size(14)
                        .text_size(12),
                )
            };
            let options = column![
                text(t!("Keep from the starting table:"))
                    .size(11)
                    .style(muted),
                row![
                    column![
                        option(t!("Label cell text"), 0, o.label_text),
                        option(t!("Data cell text"), 1, o.data_text),
                        option(t!("Blocks"), 5, o.blocks),
                        option(t!("Cell style overrides"), 6, o.cell_style_overrides),
                    ]
                    .spacing(4)
                    .width(Fill),
                    column![
                        option(t!("Data links"), 4, o.data_links),
                        option(t!("Fields"), 3, o.fields),
                        option(t!("Formulas"), 2, o.formulas),
                    ]
                    .spacing(4)
                    .width(Fill),
                ]
                .spacing(8),
            ]
            .spacing(6);
            column![
                group(t!("Insertion behavior"), insertion.into()),
                group(t!("Column & row settings"), sizes.into()),
                group(t!("Starting table"), options.into()),
            ]
        }
        _ => column![
            group(t!("Insertion behavior"), insertion.into()),
            group(t!("Column & row settings"), settings.into()),
            group(t!("Set cell styles"), cell_styles.into()),
        ],
    }
    .spacing(8)
    .width(Fill);
    column![
        row![left, right].spacing(10).height(Fill),
        text(&state.error).size(11),
        row![
            Space::new().width(Fill),
            dialog_button(t!("Cancel"), Message::CloseModal, false),
            dialog_button(t!("OK"), Message::Table(TableMsg::InsertApply), true),
        ]
        .spacing(8),
    ]
    .spacing(8)
    .padding(10)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

pub fn data_link_view(
    state: &DataLinkManagerState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'_, Message> {
    let mut links = column![text(t!("Excel Links")).size(11).style(muted)].spacing(2);
    links = links.push(
        button(text(t!("Create a new Excel Data Link")).size(12))
            .on_press(Message::DataLink(DataLinkMsg::New))
            .padding([5, 7])
            .style(button::text)
            .width(Fill),
    );
    for link in &state.links {
        let selected = state
            .selected
            .as_ref()
            .is_some_and(|v| v.handle == link.handle);
        let label = if selected {
            format!("● {link}")
        } else {
            format!("  {link}")
        };
        links = links.push(
            button(text(label).size(12))
                .on_press(Message::DataLink(DataLinkMsg::Select(link.handle)))
                .padding([5, 7])
                .style(button::text)
                .width(Fill),
        );
    }
    let tree = container(scrollable(links).height(Fill))
        .padding(6)
        .width(Length::Fixed(220.0))
        .height(Fill);
    let right: Element<'_, Message> = if state.editing {
        let mut editor = column![
            labeled_input(t!("Data link name"), &state.name, |v| {
                Message::DataLink(DataLinkMsg::Field(DataLinkField::Name(v)))
            }),
            row![
                text(t!("File")).size(11).style(muted).width(118),
                text_input("", &state.path)
                    .on_input(|v| Message::DataLink(DataLinkMsg::Field(DataLinkField::Path(v))))
                    .padding([4, 7])
                    .size(12)
                    .width(Fill),
                button(text("…"))
                    .on_press(Message::DataLink(DataLinkMsg::Browse))
                    .padding([4, 9])
            ]
            .spacing(6)
            .align_y(iced::Center),
            row![
                text(t!("Path type")).size(11).style(muted).width(118),
                pick_list(
                    Some(state.path_type),
                    vec![
                        LinkPathType::Full,
                        LinkPathType::Relative,
                        LinkPathType::FileName
                    ],
                    |value| value.to_string()
                )
                .on_select(|value| Message::DataLink(DataLinkMsg::Field(DataLinkField::PathType(value))))
                .width(Fill)
                .padding([3, 6])
            ]
            .spacing(8),
            row![
                text(t!("Link option")).size(11).style(muted).width(118),
                pick_list(
                    Some(state.range_kind),
                    vec![
                        LinkRange::EntireSheet,
                        LinkRange::NamedRange,
                        LinkRange::CellRange
                    ],
                    |value| value.to_string()
                )
                .on_select(|value| Message::DataLink(DataLinkMsg::Field(DataLinkField::RangeKind(value))))
                .width(Fill)
                .padding([3, 6])
            ]
            .spacing(8),
        ]
        .spacing(6);
        if !state.sheets.is_empty() && state.range_kind != LinkRange::NamedRange {
            editor = editor.push(
                row![
                    text(t!("Sheet")).size(11).style(muted).width(118),
                    pick_list(Some(state.sheet.clone()), state.sheets.clone(), |value| {
                        value.clone()
                    })
                    .on_select(|value| Message::DataLink(DataLinkMsg::Field(DataLinkField::Sheet(value))))
                    .width(Fill)
                    .padding([3, 6]),
                ]
                .spacing(8),
            );
        }
        if state.range_kind == LinkRange::NamedRange && !state.named_ranges.is_empty() {
            editor = editor.push(
                row![
                    text(t!("Named range")).size(11).style(muted).width(118),
                    pick_list(
                        Some(state.range.clone()),
                        state.named_ranges.clone(),
                        |value| value.clone()
                    )
                    .on_select(|value| Message::DataLink(DataLinkMsg::Field(DataLinkField::Range(value))))
                    .width(Fill)
                    .padding([3, 6]),
                ]
                .spacing(8),
            );
        } else if state.range_kind != LinkRange::EntireSheet {
            editor = editor.push(labeled_input(t!("Range"), &state.range, |v| {
                Message::DataLink(DataLinkMsg::Field(DataLinkField::Range(v)))
            }));
        }
        editor = editor.push(
            checkbox(state.more_options)
                .label(t!("More options"))
                .on_toggle(|v| Message::DataLink(DataLinkMsg::Field(DataLinkField::MoreOptions(v))))
                .size(14),
        );
        if state.more_options {
            editor = editor
                .push(
                    checkbox(state.allow_write)
                        .label(t!("Allow writing to source file"))
                        .on_toggle(|v| Message::DataLink(DataLinkMsg::Field(DataLinkField::AllowWrite(v))))
                        .size(14),
                )
                .push(
                    checkbox(state.use_source_formatting)
                        .label(t!("Use source formatting"))
                        .on_toggle(|v| {
                            Message::DataLink(DataLinkMsg::Field(DataLinkField::UseSourceFormatting(v)))
                        })
                        .size(14),
                )
                .push(
                    checkbox(state.update_source_formatting)
                        .label(t!("Keep table updated to source formatting"))
                        .on_toggle(|v| {
                            Message::DataLink(DataLinkMsg::Field(DataLinkField::UpdateSourceFormatting(v)))
                        })
                        .size(14),
                );
        }
        editor = editor.push(
            checkbox(state.insert_table)
                .label(t!("Insert table after saving link"))
                .on_toggle(|v| Message::DataLink(DataLinkMsg::Field(DataLinkField::InsertTable(v))))
                .size(14),
        );
        group(t!("Link settings"), editor.into())
    } else if let Some(link) = &state.selected {
        column![
            group(
                t!("Details"),
                column![
                    text(format!("{} {}", t!("Link name:"), link.name)).size(11),
                    text(format!("{} {}", t!("File name:"), link.path)).size(11),
                    text(format!("{} {}", t!("Link details:"), link.details)).size(11),
                    text(if link.valid {
                        t!("Status: Linked")
                    } else {
                        t!("Status: Source not found")
                    })
                    .size(11)
                ]
                .spacing(5)
                .into()
            ),
            group(t!("Preview"), preview_grid(&state.preview)),
        ]
        .spacing(8)
        .into()
    } else {
        group(
            t!("Details"),
            text(t!("Select a data link or create a new one."))
                .size(11)
                .style(muted)
                .into(),
        )
    };
    let actions = if state.editing {
        row![
            Space::new().width(Fill),
            dialog_button(t!("Cancel"), Message::DataLink(DataLinkMsg::EditCancel), false),
            dialog_button(t!("OK"), Message::DataLink(DataLinkMsg::Save), true),
        ]
        .spacing(8)
    } else {
        let enabled = state.selected.is_some();
        let edit = dialog_button_styled_opt(
            t!("Edit"),
            enabled.then_some(Message::DataLink(DataLinkMsg::Edit)),
            button::secondary,
        );
        let delete = dialog_button_styled_opt(
            t!("Delete"),
            enabled.then_some(Message::DataLink(DataLinkMsg::Delete)),
            button::secondary,
        );
        let insert = dialog_button_styled_opt(
            t!("Insert Table"),
            crate::ui::style::form::on_enter_maybe(
                enabled.then_some(Message::DataLink(DataLinkMsg::Insert)),
            ),
            button::primary,
        );
        let close = dialog_button(t!("Close"), Message::DataLink(DataLinkMsg::Close), false);
        row![edit, delete, Space::new().width(Fill), insert, close].spacing(8)
    };
    column![
        row![tree, container(right).width(Fill).height(Fill)]
            .spacing(8)
            .height(Fill),
        text(&state.status).size(11),
        actions
    ]
    .spacing(7)
    .padding(10)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

fn wizard_nav(state: &DataExtractionState) -> iced::widget::Row<'_, Message> {
    let back = dialog_button_styled_opt(
        t!("Back"),
        (state.page != ExtractionPage::Begin).then_some(Message::DataExtraction(DataExtractionMsg::Back)),
        button::secondary,
    );
    let cancel = dialog_button(t!("Cancel"), Message::CloseModal, false);
    let next = dialog_button_styled_opt(
        if state.page == ExtractionPage::Finish {
            t!("Finish")
        } else {
            t!("Next")
        },
        crate::ui::style::form::on_enter_maybe(state.error.is_empty().then_some(
            if state.page == ExtractionPage::Finish {
                Message::DataExtraction(DataExtractionMsg::Finish)
            } else {
                Message::DataExtraction(DataExtractionMsg::Next)
            },
        )),
        button::primary,
    );
    row![Space::new().width(Fill), back, cancel, next].spacing(8)
}

pub fn data_extraction_view(
    state: &DataExtractionState,
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'_, Message> {
    let add_folder = button(text(t!("Add folder…")).size(12)).padding([5, 10]);
    #[cfg(not(target_arch = "wasm32"))]
    let add_folder = add_folder.on_press(Message::DataExtraction(DataExtractionMsg::AddFolder));
    // The web has no folder picker and no directory to walk, so the button
    // stays disabled there — with a tooltip that says why and what to do.
    #[cfg(target_arch = "wasm32")]
    let add_folder = iced::widget::tooltip(
        add_folder,
        container(
            text(t!(
                "Adding folders is not available in the browser. Add drawing files instead."
            ))
            .size(11),
        )
        .padding([3, 6])
        .style(container::bordered_box),
        iced::widget::tooltip::Position::Top,
    )
    .gap(4);

    let body: Element<'_, Message> = match state.page {
        ExtractionPage::Begin => group(
            t!("Begin"),
            column![
                radio_button(
                    state.begin == ExtractionBegin::New,
                    t!("Create a new data extraction"),
                    Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::Begin(ExtractionBegin::New)))
                ),
                radio_button(
                    state.begin == ExtractionBegin::Template,
                    t!("Use a previous extraction as a template (.dxex)"),
                    Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::Begin(
                        ExtractionBegin::Template
                    )))
                ),
                radio_button(
                    state.begin == ExtractionBegin::Edit,
                    t!("Edit an existing data extraction"),
                    Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::Begin(ExtractionBegin::Edit)))
                ),
                row![
                    text(t!("Extraction settings"))
                        .size(11)
                        .style(muted)
                        .width(118),
                    text_input("", &state.settings_path)
                        .on_input(|v| Message::DataExtraction(DataExtractionMsg::Field(
                            DataExtractionField::SettingsPath(v)
                        )))
                        .padding([4, 7])
                        .size(12)
                        .width(Fill),
                    button(text("…"))
                        .on_press(Message::DataExtraction(DataExtractionMsg::BrowseSettings))
                        .padding([4, 9])
                ]
                .spacing(6)
                .align_y(iced::Center),
            ]
            .spacing(5)
            .into(),
        ),
        ExtractionPage::Source => group(
            t!("Define data source"),
            column![
                radio_button(
                    state.source != ExtractionSource::CurrentSelection,
                    t!("Drawings/Sheet set"),
                    Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::Source(
                        ExtractionSource::DrawingsAndFolders
                    )))
                ),
                row![
                    Space::new().width(22),
                    checkbox(state.include_current)
                        .label(t!("Include current drawing"))
                        .on_toggle(|v| Message::DataExtraction(DataExtractionMsg::Field(
                            DataExtractionField::IncludeCurrent(v)
                        )))
                        .size(14),
                ],
                radio_button(
                    state.source == ExtractionSource::CurrentSelection,
                    t!("Select objects in the current drawing"),
                    Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::Source(
                        ExtractionSource::CurrentSelection
                    )))
                ),
                text(t!("Drawing files and folders:")).size(11).style(muted),
                container(scrollable(
                    text(if state.source_files.is_empty() {
                        t!("Only the current drawing.").into_owned()
                    } else {
                        state.source_files.join("\n")
                    })
                    .size(11)
                ))
                .padding(6)
                .height(Length::Fixed(110.0))
                .width(Fill)
                .style(|theme: &Theme| container::Style {
                    border: Border {
                        width: 1.0,
                        radius: 4.0.into(),
                        color: theme.palette().background.strong.color,
                    },
                    ..Default::default()
                }),
                row![
                    button(text(t!("Add drawings…")).size(12))
                        .on_press(Message::DataExtraction(DataExtractionMsg::AddDrawings))
                        .padding([5, 10]),
                    add_folder,
                    button(text(t!("Remove all")).size(12))
                        .on_press(Message::DataExtraction(DataExtractionMsg::ClearSources))
                        .padding([5, 10]),
                    checkbox(state.include_subfolders)
                        .label(t!("Include subfolders"))
                        .on_toggle(|v| Message::DataExtraction(DataExtractionMsg::Field(
                            DataExtractionField::IncludeSubfolders(v)
                        )))
                        .size(14),
                ]
                .spacing(6)
                .align_y(iced::Center),
            ]
            .spacing(6)
            .into(),
        ),
        ExtractionPage::Objects => {
            let header = row![
                Space::new().width(22),
                text(t!("Object")).size(11).style(muted).width(Fill),
                text(t!("Display Name")).size(11).style(muted).width(Fill),
                text(t!("Type")).size(11).style(muted).width(110),
            ]
            .spacing(6);
            let mut list = column![].spacing(3);
            for (i, item) in state.objects.iter().enumerate() {
                if !state.shows_object(item) {
                    continue;
                }
                list = list.push(
                    row![
                        checkbox(item.checked)
                            .on_toggle(move |v| {
                                Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::Object(i, v)))
                            })
                            .size(14),
                        text(format!("{}  ({})", item.name, item.count))
                            .size(12)
                            .width(Fill),
                        text(item.name.as_str()).size(12).width(Fill),
                        text(if item.block {
                            t!("Block")
                        } else {
                            t!("Non-block")
                        })
                        .size(12)
                        .width(110),
                    ]
                    .spacing(6)
                    .align_y(iced::Center),
                );
            }
            let options = row![
                column![
                    checkbox(state.display_all_types)
                        .label(t!("Display all object types"))
                        .on_toggle(|v| Message::DataExtraction(DataExtractionMsg::Field(
                            DataExtractionField::DisplayAllTypes(v)
                        )))
                        .size(14),
                    row![
                        Space::new().width(22),
                        form_radio(
                            t!("Display blocks only"),
                            true,
                            Some(state.blocks_only),
                            |value| Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::BlocksOnly(value))),
                        ),
                    ],
                    row![
                        Space::new().width(22),
                        form_radio(
                            t!("Display non-blocks only"),
                            false,
                            Some(state.blocks_only),
                            |value| Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::BlocksOnly(value))),
                        ),
                    ],
                ]
                .spacing(3)
                .width(Fill),
                column![
                    checkbox(state.attributed_blocks_only)
                        .label(t!("Display blocks with attributes only"))
                        .on_toggle(|v| Message::DataExtraction(DataExtractionMsg::Field(
                            DataExtractionField::AttributedBlocksOnly(v)
                        )))
                        .size(14),
                    checkbox(state.in_use_only)
                        .label(t!("Display objects currently in-use only"))
                        .on_toggle(|v| Message::DataExtraction(DataExtractionMsg::Field(
                            DataExtractionField::InUseOnly(v)
                        )))
                        .size(14),
                ]
                .spacing(3)
                .width(Fill),
            ]
            .spacing(10);
            column![
                group(
                    t!("Select the objects to extract data from"),
                    column![header, scrollable(list).height(Fill)].spacing(4).into()
                ),
                group(t!("Display options"), options.into()),
            ]
            .spacing(8)
            .into()
        }
        ExtractionPage::Properties => {
            let header = row![
                Space::new().width(22),
                text(t!("Property")).size(11).style(muted).width(Fill),
                text(t!("Display Name")).size(11).style(muted).width(Fill),
                text(t!("Category")).size(11).style(muted).width(130),
            ]
            .spacing(6);
            let mut order: Vec<usize> = (0..state.properties.len())
                .filter(|&i| state.categories.contains(&state.properties[i].category))
                .collect();
            order.sort_by_key(|&i| state.properties[i].name.to_ascii_lowercase());
            let mut list = column![].spacing(3);
            for i in order {
                let item = &state.properties[i];
                list = list.push(
                    row![
                        checkbox(item.checked)
                            .on_toggle(move |v| {
                                Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::Property(i, v)))
                            })
                            .size(14),
                        text(item.name.as_str()).size(12).width(Fill),
                        text(item.name.as_str()).size(12).width(Fill),
                        text(item.category.as_str()).size(12).width(130),
                    ]
                    .spacing(6)
                    .align_y(iced::Center),
                );
            }
            let all_categories: BTreeSet<&str> = state
                .properties
                .iter()
                .map(|value| value.category.as_str())
                .collect();
            let mut filter = column![].spacing(3);
            for category in all_categories {
                let key = category.to_string();
                filter = filter.push(
                    checkbox(state.categories.contains(category))
                        .label(category)
                        .on_toggle(move |v| {
                            Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::Category(
                                key.clone(),
                                v,
                            )))
                        })
                        .size(14),
                );
            }
            row![
                group(
                    t!("Properties"),
                    column![header, scrollable(list).height(Fill)].spacing(4).into()
                ),
                container(group(t!("Category filter"), scrollable(filter).into()))
                    .width(Length::Fixed(190.0)),
            ]
            .spacing(8)
            .into()
        }
        ExtractionPage::Refine => group(
            t!("Refine data"),
            column![
                row![
                    checkbox(state.combine_identical)
                        .label(t!("Combine identical rows"))
                        .on_toggle(|v| Message::DataExtraction(DataExtractionMsg::Field(
                            DataExtractionField::CombineIdentical(v)
                        )))
                        .size(14),
                    checkbox(state.show_count)
                        .label(t!("Show count column"))
                        .on_toggle(|v| Message::DataExtraction(DataExtractionMsg::Field(
                            DataExtractionField::ShowCount(v)
                        )))
                        .size(14),
                    checkbox(state.show_name)
                        .label(t!("Show name column"))
                        .on_toggle(
                            |v| Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::ShowName(v)))
                        )
                        .size(14)
                ]
                .spacing(12),
                scrollable(preview_grid(&state.preview)).height(Fill),
            ]
            .spacing(8)
            .into(),
        ),
        ExtractionPage::Output => group(
            t!("Choose output"),
            column![
                checkbox(state.output_table)
                    .label(t!("Insert data extraction table into drawing"))
                    .on_toggle(
                        |v| Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::OutputTable(v)))
                    )
                    .size(14),
                checkbox(state.output_file)
                    .label(t!("Output data to external file (.xlsx .csv .txt)"))
                    .on_toggle(|v| Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::OutputFile(v))))
                    .size(14),
                row![
                    text(t!("Output file")).size(11).style(muted).width(118),
                    text_input("", &state.output_path)
                        .on_input(|v| Message::DataExtraction(DataExtractionMsg::Field(
                            DataExtractionField::OutputPath(v)
                        )))
                        .padding([4, 7])
                        .size(12)
                        .width(Fill),
                    button(text("…"))
                        .on_press(Message::DataExtraction(DataExtractionMsg::BrowseOutput))
                        .padding([4, 9])
                ]
                .spacing(6)
                .align_y(iced::Center),
            ]
            .spacing(7)
            .into(),
        ),
        ExtractionPage::TableStyle => group(
            t!("Table style"),
            column![
                row![
                    text(t!("Table style")).size(11).style(muted).width(118),
                    pick_list(
                        Some(state.table_style.clone()),
                        state.table_styles.clone(),
                        |value| value.clone()
                    )
                    .on_select(|value| Message::DataExtraction(DataExtractionMsg::Field(
                        DataExtractionField::TableStyle(value)
                    )))
                    .padding([3, 6])
                    .width(Fill)
                ]
                .spacing(8),
                row![
                    text(t!("Title")).size(11).style(muted).width(118),
                    text_input(t!("<Title>").as_ref(), &state.table_title)
                        .on_input(|v| Message::DataExtraction(DataExtractionMsg::Field(
                            DataExtractionField::TableTitle(v)
                        )))
                        .padding([4, 7])
                        .size(12)
                        .width(Fill)
                ]
                .spacing(8)
                .align_y(iced::Center),
                cell_style_picker(t!("Title cell style"), &state.title_cell_style, |v| {
                    Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::TitleCellStyle(v)))
                }),
                cell_style_picker(t!("Header cell style"), &state.header_cell_style, |v| {
                    Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::HeaderCellStyle(v)))
                }),
                cell_style_picker(t!("Data cell style"), &state.data_cell_style, |v| {
                    Message::DataExtraction(DataExtractionMsg::Field(DataExtractionField::DataCellStyle(v)))
                }),
                checkbox(state.property_headers)
                    .label(t!("Use property names as additional column headers"))
                    .on_toggle(|v| Message::DataExtraction(DataExtractionMsg::Field(
                        DataExtractionField::PropertyHeaders(v)
                    )))
                    .size(14),
                preview_grid(&state.preview),
            ]
            .spacing(7)
            .into(),
        ),
        ExtractionPage::Finish => group(
            t!("Finish"),
            column![
                text(t!("Any external files to create will be created when clicking Finish."))
                    .size(12),
                text(t!(
                    "If you chose to insert a table, you will be prompted for an insertion point after you click Finish."
                ))
                .size(12),
                text(format!(
                    "{}: {}",
                    t!("Rows"),
                    state.preview.len().saturating_sub(1)
                ))
                .size(11),
                text(format!(
                    "{}: {}{}",
                    t!("Output"),
                    if state.output_table {
                        t!("Drawing table")
                    } else {
                        "".into()
                    },
                    if state.output_file {
                        format!("  {}", t!("External file"))
                    } else {
                        String::new()
                    }
                ))
                .size(11)
            ]
            .spacing(7)
            .into(),
        ),
    };
    column![
        text(format!(
            "{}  {}/8",
            t!("Data Extraction"),
            state.page.number()
        ))
        .size(13),
        container(body).height(Fill).width(Fill),
        text(&state.error).size(11),
        wizard_nav(state),
    ]
    .spacing(8)
    .padding(10)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

/// The notice DATAEXTRACTION shows on a drawing that was never saved.
pub fn data_extraction_unsaved_view(
    sizing: crate::ui::modal::ModalSizing,
) -> Element<'static, Message> {
    let amber = iced::Color::from_rgb8(0xE0, 0x9A, 0x2B);
    let badge = container(crate::ui::icons::tinted(
        crate::ui::icons::WARNING,
        18.0,
        move |_: &Theme| amber,
    ))
    .width(34)
    .height(34)
    .center_x(34)
    .center_y(34)
    .style(move |_: &Theme| container::Style {
        background: Some(iced::Background::Color(amber.scale_alpha(0.15))),
        border: Border {
            radius: 17.0.into(),
            ..Default::default()
        },
        ..Default::default()
    });
    column![
        row![
            badge,
            column![
                text(t!("Save the drawing first"))
                    .size(13)
                    .font(iced::Font {
                        weight: iced::font::Weight::Bold,
                        ..iced::Font::DEFAULT
                    }),
                text(t!(
                    "You must save the drawing before continuing with data extraction."
                ))
                .size(11)
                .style(muted),
            ]
            .spacing(6),
        ]
        .spacing(12),
        iced::widget::rule::horizontal(1),
        row![
            Space::new().width(Fill),
            dialog_button(t!("Cancel"), Message::CloseModal, false),
            dialog_button(t!("Save"), Message::DataExtraction(DataExtractionMsg::SaveDrawing), true),
        ]
        .spacing(8),
    ]
    .spacing(12)
    .padding([12, 14])
    .width(sizing.width)
    .into()
}

/// A DATALINK read in progress: the tab it was started for, that
/// document's generation, the command line that started it, and the file.
#[derive(Debug, Clone)]
pub struct DataLinkRead {
    pub tab_id: u64,
    pub generation: u64,
    pub cmd: String,
    pub path: String,
}

/// The text of a CSV file read by DATALINK, and the path the link stores
/// (the full path when it can be found).
#[derive(Debug, Clone)]
pub struct DataLinkCsv {
    pub text: String,
    pub link_path: String,
}

#[cfg(test)]
mod insert_table_preview_tests {
    use super::*;

    fn state(columns: &str, data_rows: &str, styles: [&str; 3]) -> TableInsertState {
        TableInsertState {
            columns: columns.into(),
            data_rows: data_rows.into(),
            first_row_style: styles[0].into(),
            second_row_style: styles[1].into(),
            other_row_style: styles[2].into(),
            ..Default::default()
        }
    }

    #[test]
    fn preview_follows_typed_columns_rows_and_styles() {
        let layout = insert_table_preview_layout(&state("5", "1", ["Data", "Data", "Data"]));
        assert_eq!(layout.columns, 5);
        assert!(!layout.more_columns);
        assert_eq!(layout.rows.len(), 3);
        for row in &layout.rows {
            assert_eq!(row.label, t!("Data").into_owned());
            assert!(!row.spans_all_columns);
        }
        let layout = insert_table_preview_layout(&state("2", "4", ["Title", "Header", "Data"]));
        assert_eq!(layout.columns, 2);
        assert_eq!(layout.rows.len(), 6);
    }

    #[test]
    fn default_preview_has_a_merged_title_row() {
        let layout = insert_table_preview_layout(&TableInsertState::default());
        assert_eq!(layout.columns, 5);
        assert_eq!(layout.rows.len(), 3);
        assert!(layout.rows[0].spans_all_columns);
        assert_eq!(layout.rows[0].label, t!("Title").into_owned());
        assert_eq!(layout.rows[1].label, t!("Header").into_owned());
        assert!(!layout.rows[1].spans_all_columns);
        assert_eq!(layout.rows[2].label, t!("Data").into_owned());
    }

    #[test]
    fn huge_counts_are_capped_with_an_ellipsis() {
        let layout = insert_table_preview_layout(&state("50", "200", ["Title", "Header", "Data"]));
        assert_eq!(layout.columns, PREVIEW_MAX_COLUMNS);
        assert!(layout.more_columns);
        assert_eq!(layout.rows.len(), PREVIEW_MAX_ROWS);
        assert_eq!(layout.rows.last().unwrap().label, "\u{2026}");
    }

    #[test]
    fn unusable_counts_never_panic_or_give_no_columns() {
        for text in ["", "abc", "0", "-3"] {
            let layout =
                insert_table_preview_layout(&state(text, text, ["Title", "Header", "Data"]));
            assert!(layout.columns >= 1);
            assert!(layout.rows.len() >= 3);
        }
    }
}

/// The Data Extraction wizard: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum DataExtractionMsg {
    Open,
    Field(DataExtractionField),
    Back,
    Next,
    BrowseSettings,
    BrowseSettingsResult(Option<std::path::PathBuf>),
    AddDrawings,
    /// Picked source drawings — `Err` carries a pick/parse failure (web
    /// parses each file on the worker at pick time).
    AddDrawingsResult(Result<Vec<std::path::PathBuf>, String>),
    AddFolder,
    AddFolderResult(Option<std::path::PathBuf>),
    ClearSources,
    BrowseOutput,
    BrowseOutputResult(Option<std::path::PathBuf>),
    Finish,
    /// Save the never-saved drawing so the extraction can start.
    SaveDrawing,
    SaveDrawingResult(Option<std::path::PathBuf>),
    /// Save the pre-built CSV string to a file chosen by the user.
    Save(String),
    /// Path chosen (or None = cancelled).
    SaveResult(String, Option<std::path::PathBuf>),
    /// The answer to the outdated extraction table window.
    ExtractionOutdated(crate::ui::window::extraction_outdated::OutdatedChoice),
}

/// The Data Link Manager: the messages it sends the application.
#[derive(Debug, Clone)]
pub enum DataLinkMsg {
    /// Web DATALINK: the picked .csv file's name and raw bytes — registered
    /// in the picked-source registry, then fed to the same table-insert path
    /// the native typed-path command uses. `None` = cancelled.
    #[cfg(target_arch = "wasm32")]
    CsvPicked(Option<(String, Vec<u8>)>),
    /// Completion of a DATALINK read off the UI thread: the read (tab,
    /// generation, command line, file), and the file's text or why it
    /// cannot be read.
    CsvRead(
        Box<DataLinkRead>,
        Result<DataLinkCsv, String>,
    ),
    ManagerOpen,
    New,
    Select(document::types::Handle),
    Edit,
    EditCancel,
    Field(DataLinkField),
    Browse,
    BrowseResult(Option<std::path::PathBuf>),
    Save,
    Delete,
    Insert,
    Close,
}

impl DataExtractionState {
    /// A field of the wizard. `default_output` is the file an output to a
    /// file starts with when none is named yet. Answers whether the Refine
    /// page's preview has to be made again.
    pub fn set_field(&mut self, field: DataExtractionField, default_output: Option<String>) -> bool {
        match field {
            DataExtractionField::Begin(value) => self.begin = value,
            DataExtractionField::SettingsPath(value) => self.settings_path = value,
            DataExtractionField::Source(value) => self.source = value,
            DataExtractionField::IncludeCurrent(value) => {
                self.include_current = value
            }
            DataExtractionField::IncludeSubfolders(value) => {
                self.include_subfolders = value
            }
            DataExtractionField::Object(index, value) => {
                if let Some(item) = self.objects.get_mut(index) {
                    item.checked = value;
                }
            }
            DataExtractionField::Property(index, value) => {
                if let Some(item) = self.properties.get_mut(index) {
                    item.checked = value;
                }
            }
            DataExtractionField::Category(category, value) => {
                if value {
                    self.hidden_categories.remove(&category);
                    self.categories.insert(category);
                } else {
                    self
                        .hidden_categories
                        .insert(category.clone());
                    self.categories.remove(&category);
                }
            }
            DataExtractionField::CombineIdentical(value) => {
                self.combine_identical = value
            }
            DataExtractionField::ShowCount(value) => self.show_count = value,
            DataExtractionField::ShowName(value) => self.show_name = value,
            DataExtractionField::OutputTable(value) => self.output_table = value,
            DataExtractionField::OutputFile(value) => {
                self.output_file = value;
                if let Some(path) = default_output.filter(|_| self.output_path.trim().is_empty()) {
                    self.output_path = path;
                }
            }
            DataExtractionField::OutputPath(value) => self.output_path = value,
            DataExtractionField::TableStyle(value) => self.table_style = value,
            DataExtractionField::TableTitle(value) => self.table_title = value,
            DataExtractionField::DisplayAllTypes(value) => {
                self.display_all_types = value
            }
            DataExtractionField::BlocksOnly(value) => self.blocks_only = value,
            DataExtractionField::AttributedBlocksOnly(value) => {
                self.attributed_blocks_only = value
            }
            DataExtractionField::InUseOnly(value) => self.in_use_only = value,
            DataExtractionField::TitleCellStyle(value) => {
                self.title_cell_style = value
            }
            DataExtractionField::HeaderCellStyle(value) => {
                self.header_cell_style = value
            }
            DataExtractionField::DataCellStyle(value) => {
                self.data_cell_style = value
            }
            DataExtractionField::PropertyHeaders(value) => {
                self.property_headers = value
            }
        }
        self.error.clear();
        self.page == ExtractionPage::Refine
    }

    /// Back: the page before this one.
    pub fn back(&mut self) {
        self.page = match self.page {
            ExtractionPage::Begin => ExtractionPage::Begin,
            ExtractionPage::Source => ExtractionPage::Begin,
            ExtractionPage::Objects => ExtractionPage::Source,
            ExtractionPage::Properties => ExtractionPage::Objects,
            ExtractionPage::Refine => ExtractionPage::Properties,
            ExtractionPage::Output => ExtractionPage::Refine,
            ExtractionPage::TableStyle => ExtractionPage::Output,
            ExtractionPage::Finish if self.output_table => {
                ExtractionPage::TableStyle
            }
            ExtractionPage::Finish => ExtractionPage::Output,
        };
        self.error.clear();
    }
}
