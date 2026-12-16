//! The Point Group Properties window CREATEPOINTGROUP opens: the group's
//! name, styles, the groups and rules it takes its points from, a custom
//! query, what it overrides in its points, its point list and summary. OK
//! (or Apply) writes the group.

use crate::modules::civil::point_group_query as pq;
use iced::widget::{Space, button, checkbox, column, container, pick_list, row, scrollable, text, text_input};
use iced::{Element, Fill, Length, Theme};

use crate::ui::message::Message;
use crate::modules::civil::point_group_query::{Attr, Joint, Op, Point, Query, Row, Rules};
use crate::t;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, field_style};
use crate::ui::window::pdf_dialogs::{card, well_style};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PgTab {
    Information,
    PointGroups,
    RawDesc,
    Include,
    Exclude,
    QueryBuilder,
    Overrides,
    PointList,
    Summary,
}

impl PgTab {
    pub const ALL: [PgTab; 9] = [
        PgTab::Information,
        PgTab::PointGroups,
        PgTab::RawDesc,
        PgTab::Include,
        PgTab::Exclude,
        PgTab::QueryBuilder,
        PgTab::Overrides,
        PgTab::PointList,
        PgTab::Summary,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PgTab::Information => "Information",
            PgTab::PointGroups => "Point Groups",
            PgTab::RawDesc => "Raw Desc Matching",
            PgTab::Include => "Include",
            PgTab::Exclude => "Exclude",
            PgTab::QueryBuilder => "Query Builder",
            PgTab::Overrides => "Overrides",
            PgTab::PointList => "Point List",
            PgTab::Summary => "Summary",
        }
    }

    /// The tab a script names: its label in lower case, spaces as `_`.
    pub fn of(name: &str) -> Option<PgTab> {
        PgTab::ALL.into_iter().find(|t| t.label().to_lowercase().replace(' ', "_") == name)
    }
}

/// Another point group of the drawing, listed on Point Groups.
#[derive(Debug, Clone)]
pub struct GroupRow {
    pub name: String,
    pub description: String,
    pub numbers: Vec<u32>,
    pub picked: bool,
}

/// The window's state.
#[derive(Debug, Clone)]
pub struct PointGroupWindow {
    pub tab: PgTab,
    pub name: String,
    pub description: String,
    pub point_styles: Vec<(String, u64)>,
    pub label_styles: Vec<(String, u64)>,
    pub point_style: usize,
    pub label_style: usize,
    /// A style was picked: the group gets the styles picked (otherwise
    /// the drawing's defaults the codec gives it).
    pub styles_picked: bool,
    pub groups: Vec<GroupRow>,
    pub include: Rules,
    pub include_all: bool,
    pub exclude: Rules,
    pub case_sensitive: bool,
    pub modify_query: bool,
    pub rows: Vec<Row>,
    pub row: Option<usize>,
    /// Up and Down in the Query Builder's rows.
    pub row_keys: crate::ui::list_keys::ListKeys,
    /// Overrides: raw description, elevation (each with its value), point
    /// style, point label style.
    pub override_raw: (bool, String),
    pub override_elevation: (bool, String),
    pub override_style: bool,
    pub override_label: bool,
    pub points: Vec<Point>,
    pub list: PointListView,
    pub error: Option<String>,
    /// The group Apply wrote; OK and a later Apply rewrite it.
    pub written: Option<document::Handle>,
    /// Raw Desc Matching: the codes of the drawing's description keys
    /// (code, format, ticked).
    pub codes: Vec<(String, String, bool)>,
    /// Object locked: the window's other fields are off and the group's
    /// name and description stay as last written (`applied`).
    pub locked: bool,
    pub applied: (String, String),
    /// The drawing's coordinate unit mark (`m`, `'` or none).
    pub unit: &'static str,
    /// The group edited keeps its name, description and query
    /// (`_All Points`, or a query the window cannot read): its styles,
    /// overrides and lock still change (measured on `_All Points`).
    pub fixed: bool,
    /// The group's stored members, which a fixed group lists.
    pub stored: Vec<u32>,
}

impl PointGroupWindow {
    /// Whether the name, description and query fields are off.
    pub fn frozen(&self) -> bool {
        self.locked || self.fixed
    }

    /// The query the window describes, with the groups picked on Point
    /// Groups taken in.
    /// The points the window lists: a fixed group's stored members,
    /// otherwise its query's.
    pub fn members(&self) -> Vec<u32> {
        if self.fixed {
            return self.stored.clone();
        }
        self.query().ok().and_then(|q| q.members(&self.points).ok()).unwrap_or_default()
    }

    pub fn query(&self) -> Result<Query, (Attr, crate::modules::civil::point_group_query::Bad)> {
        use crate::modules::civil::point_group_query::rules_terms;
        Ok(Query {
            include_all: self.include_all,
            include: rules_terms(&self.include)?,
            exclude: rules_terms(&self.exclude)?,
            custom: self.modify_query.then(|| self.rows.clone()),
            case_sensitive: self.case_sensitive,
            groups: self.groups.iter().filter(|g| g.picked).map(|g| (g.name.clone(), g.numbers.clone())).collect(),
        })
    }
}

#[derive(Debug, Clone)]
pub enum PointGroupMsg {
    Tab(PgTab),
    Name(String),
    Description(String),
    PointStyle(String),
    LabelStyle(String),
    Locked(bool),
    /// A Raw Desc Matching code ticked or unticked.
    RawCode(usize, bool),
    Group(usize, bool),
    /// Include (false) or Exclude (true) rule `index` turned on or off.
    Rule(bool, usize, bool),
    RuleText(bool, usize, String),
    /// A script's rule: on, with this text.
    SetRule(bool, usize, String),
    IncludeAll(bool),
    /// "Selection Set in Drawing >>" of Include or Exclude.
    Pick(bool),
    CaseSensitive(bool),
    ModifyQuery(bool),
    InsertRow,
    DeleteRow,
    SelectRow(usize),
    /// The Query Builder's rows scrolled.
    RowsScrolled(crate::ui::list_keys::ListView),
    RowJoint(usize, Joint),
    RowOpen(usize, u8),
    RowAttr(usize, Attr),
    RowOp(usize, Op),
    RowValue(usize, String),
    RowClose(usize, u8),
    Reset,
    Override(usize, bool),
    OverrideText(usize, String),
    ListFilter(String),
    ListSort(ListCol),
    ListSwitch(ListSwitch),
    ListPick(u32),
    /// The Point List scrolled.
    ListScrolled(crate::ui::list_keys::ListView),
    /// Select the point (or, with none, the listed points) in the drawing.
    ListShow(Option<u32>),
    DismissError,
    Apply,
    Ok,
    Help,
}

fn msg(m: PointGroupMsg) -> Message {
    Message::PointGroup(m)
}

/// The id of the Query Builder's rows, to scroll them to the row an arrow
/// key reaches.
pub fn rows_id() -> iced::widget::Id {
    iced::widget::Id::new("point-group-query-rows")
}

/// The id of the Point List, to scroll it to the point an arrow key reaches.
pub fn point_list_id() -> iced::widget::Id {
    iced::widget::Id::new("point-group-points")
}

/// A list that tells where it is scrolled.
fn list_scroll<'a>(
    list: iced::widget::Column<'a, Message>,
    id: iced::widget::Id,
    on: fn(crate::ui::list_keys::ListView) -> PointGroupMsg,
) -> iced::widget::Scrollable<'a, Message> {
    scrollable(list)
        .id(id)
        .on_scroll(move |viewport| msg(on(crate::ui::list_keys::ListView::from_viewport(viewport))))
}

fn small(s: impl Into<String>) -> iced::widget::Text<'static> {
    text(s.into()).size(11)
}

fn field<'a>(value: &'a str, enabled: bool, on: impl Fn(String) -> Message + 'a) -> Element<'a, Message> {
    let mut input = text_input("", value).size(11).padding([4, 8]).width(Fill).style(field_style);
    if enabled {
        input = input.on_input(on);
    }
    input.into()
}

/// One "With … matching" row: its switch and its text.
fn rule_row<'a>(label: String, rule: &'a crate::modules::civil::point_group_query::Rule, enabled: bool, exclude: bool, index: usize) -> Element<'a, Message> {
    let mut check = checkbox(rule.on).label(label).size(14).text_size(11).width(Length::Fixed(210.0));
    if enabled {
        check = check.on_toggle(move |v| msg(PointGroupMsg::Rule(exclude, index, v)));
    }
    row![check, field(&rule.text, enabled && rule.on, move |s| msg(PointGroupMsg::RuleText(exclude, index, s)))]
        .spacing(8)
        .align_y(iced::Center)
        .into()
}

/// Width of a Query Builder row's parenthesis columns.
const PARENS_W: f32 = 52.0;

/// A Query Builder row's parentheses: none up to `MAX_PARENS` of `mark`.
fn parens<'a>(count: u8, mark: char, on: impl Fn(u8) -> Message + 'a) -> Element<'a, Message> {
    use crate::modules::civil::point_group_query::MAX_PARENS;
    let label = |n: u8| mark.to_string().repeat(n.into());
    let options: Vec<String> = (0..=MAX_PARENS).map(label).collect();
    pick_list(Some(label(count)), options, |s: &String| s.clone())
        .on_select(move |s: String| on(s.chars().count() as u8))
        .text_size(11)
        .padding([3, 6])
        .width(Length::Fixed(PARENS_W))
        .into()
}

fn rules_view<'a>(state: &'a PointGroupWindow, exclude: bool) -> Element<'a, Message> {
    let rules = if exclude { &state.exclude } else { &state.include };
    let enabled = !state.frozen() && !state.modify_query && (exclude || !state.include_all);
    let labels = [
        t!("With numbers matching:"),
        t!("With elevations matching:"),
        t!("With names matching:"),
        t!("With raw descriptions matching:"),
        t!("With full descriptions matching:"),
    ];
    let mut col = column![].spacing(8);
    for (index, label) in labels.into_iter().enumerate() {
        col = col.push(rule_row(label.into_owned(), &rules.0[index], enabled, exclude, index));
        if index == 0 {
            col = col.push(
                row![
                    Space::new().width(Length::Fixed(218.0)),
                    button(small(t!("Selection Set in Drawing >>")))
                        .on_press_maybe((enabled && rules.0[0].on).then(|| msg(PointGroupMsg::Pick(exclude))))
                        .style(button_style(false))
                        .padding([4, 10]),
                    // Project points: only for a drawing in a data project,
                    // which OpenCAD Studio does not open (off in every
                    // drawing measured).
                    button(small(t!("Project Points in Window >>"))).style(button_style(false)).padding([4, 10]),
                ]
                .spacing(8),
            );
        }
    }
    if !exclude {
        let mut all = checkbox(state.include_all).label(t!("Include all points")).size(14).text_size(11);
        if !state.modify_query && !state.frozen() {
            all = all.on_toggle(|v| msg(PointGroupMsg::IncludeAll(v)));
        }
        col = col.push(Space::new().height(8)).push(all);
    }
    card(if exclude { t!("Exclude points") } else { t!("Include points") }.into_owned(), col).into()
}

fn style_pick<'a>(label: String, styles: &'a [(String, u64)], current: usize, on: fn(String) -> PointGroupMsg) -> Element<'a, Message> {
    let names: Vec<String> = styles.iter().map(|s| s.0.clone()).collect();
    row![
        small(label).style(muted_style).width(Length::Fixed(110.0)),
        pick_list(styles.get(current).map(|s| s.0.clone()), names, |n: &String| n.clone())
            .on_select(move |n| msg(on(n)))
            .text_size(11)
            .padding([4, 8])
            .width(Fill),
    ]
    .spacing(8)
    .align_y(iced::Center)
    .into()
}

fn query_builder<'a>(state: &'a PointGroupWindow) -> Element<'a, Message> {
    let on = state.modify_query && !state.frozen();
    let free = !state.frozen();
    let mut head = column![
        checkbox(state.case_sensitive).label(t!("Use case-sensitive matching")).size(14).text_size(11).on_toggle_maybe(free.then_some(|v| msg(PointGroupMsg::CaseSensitive(v)))),
        checkbox(state.modify_query).label(t!("Modify query")).size(14).text_size(11).on_toggle_maybe(free.then_some(|v| msg(PointGroupMsg::ModifyQuery(v)))),
    ]
    .spacing(6);
    let header = row![
        small(t!("Set Operator")).style(muted_style).width(Length::Fixed(90.0)),
        small("(").style(muted_style).width(Length::Fixed(PARENS_W)),
        small(t!("Property")).style(muted_style).width(Length::Fixed(150.0)),
        small(t!("Operator")).style(muted_style).width(Length::Fixed(70.0)),
        small(t!("Value")).style(muted_style).width(Fill),
        small(")").style(muted_style).width(Length::Fixed(PARENS_W)),
    ]
    .spacing(6);
    let mut list = column![header].spacing(4);
    for (k, r) in state.rows.iter().enumerate() {
        let joints: Vec<String> = Joint::ALL.iter().map(|j| j.label().to_string()).collect();
        let attrs: Vec<String> = Attr::ALL.iter().map(|a| t!(a.label()).into_owned()).collect();
        let ops: Vec<String> = Op::ALL.iter().map(|o| o.label().to_string()).collect();
        let selected = state.row == Some(k);
        let line = row![
            pick_list(Some(r.joint.label().to_string()), joints, |s: &String| s.clone())
                .on_select(move |s| msg(PointGroupMsg::RowJoint(k, Joint::ALL.into_iter().find(|j| j.label() == s).unwrap_or(Joint::None))))
                .text_size(11)
                .padding([3, 6])
                .width(Length::Fixed(90.0)),
            parens(r.open, '(', move |n| msg(PointGroupMsg::RowOpen(k, n))),
            pick_list(Some(t!(r.attr.label()).into_owned()), attrs, |s: &String| s.clone())
                .on_select(move |s| msg(PointGroupMsg::RowAttr(k, Attr::ALL.into_iter().find(|a| t!(a.label()) == s.as_str()).unwrap_or(Attr::Name))))
                .text_size(11)
                .padding([3, 6])
                .width(Length::Fixed(150.0)),
            pick_list(Some(r.op.label().to_string()), ops, |s: &String| s.clone())
                .on_select(move |s| msg(PointGroupMsg::RowOp(k, Op::ALL.into_iter().find(|o| o.label() == s).unwrap_or(Op::Eq))))
                .text_size(11)
                .padding([3, 6])
                .width(Length::Fixed(70.0)),
            field(&r.value, true, move |s| msg(PointGroupMsg::RowValue(k, s))),
            parens(r.close, ')', move |n| msg(PointGroupMsg::RowClose(k, n))),
        ]
        .spacing(6)
        .align_y(iced::Center);
        list = list.push(
            button(line)
                .on_press(msg(PointGroupMsg::SelectRow(k)))
                .style(button_style(selected))
                .padding([2, 4])
                .width(Fill),
        );
    }
    let body: Element<'a, Message> = if state.modify_query {
        column![
            list_scroll(list, rows_id(), PointGroupMsg::RowsScrolled).height(Length::Fixed(200.0)),
            row![
                button(small(t!("Insert Row"))).on_press_maybe(on.then(|| msg(PointGroupMsg::InsertRow))).style(button_style(false)).padding([4, 10]),
                button(small(t!("Delete Row")))
                    .on_press_maybe(state.row.filter(|_| on).map(|_| msg(PointGroupMsg::DeleteRow)))
                    .style(button_style(false))
                    .padding([4, 10]),
                Space::new().width(Fill),
                button(small(t!("Reset"))).on_press_maybe(on.then(|| msg(PointGroupMsg::Reset))).style(button_style(false)).padding([4, 10]),
            ]
            .spacing(6),
        ]
        .spacing(8)
        .into()
    } else {
        // Off: the rows the Include and Exclude tabs make, read only.
        let statement = state.query().map(|q| q.statement()).unwrap_or_default();
        container(small(statement)).padding(8).width(Fill).height(Length::Fixed(200.0)).style(well_style).into()
    };
    head = head.push(body);
    card(t!("Query Builder").into_owned(), head).into()
}

fn overrides<'a>(state: &'a PointGroupWindow) -> Element<'a, Message> {
    let style = state.point_styles.get(state.point_style).map(|s| s.0.clone()).unwrap_or_default();
    let label = state.label_styles.get(state.label_style).map(|s| s.0.clone()).unwrap_or_default();
    let free = !state.locked;
    let line = |index: usize, name: String, on: bool, value: Element<'a, Message>| -> Element<'a, Message> {
        row![
            checkbox(on).label(name).size(14).text_size(11).on_toggle_maybe(free.then_some(move |v| msg(PointGroupMsg::Override(index, v)))).width(Length::Fixed(200.0)),
            value,
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    };
    card(
        t!("Overrides").into_owned(),
        column![
            line(0, t!("Raw Description").into_owned(), state.override_raw.0, field(&state.override_raw.1, free && state.override_raw.0, |s| msg(PointGroupMsg::OverrideText(0, s)))),
            line(1, t!("Point Elevation").into_owned(), state.override_elevation.0, field(&state.override_elevation.1, free && state.override_elevation.0, |s| msg(PointGroupMsg::OverrideText(1, s)))),
            line(2, t!("Style").into_owned(), state.override_style, small(style).into()),
            line(3, t!("Point Label Style").into_owned(), state.override_label, small(label).into()),
        ]
        .spacing(8),
    )
    .into()
}

/// A column of the Point List.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListCol {
    Number,
    Easting,
    Northing,
    Elevation,
    Name,
    Raw,
    Full,
    Format,
    GridEasting,
    GridNorthing,
    Longitude,
    Latitude,
    ScaleFactor,
    Convergence,
    Style,
    LabelStyle,
    Layer,
    Project,
    XyScale,
    ZScale,
    MarkerRotation,
    LabelRotation,
}

impl ListCol {
    fn title(self) -> &'static str {
        match self {
            ListCol::Number => "Point Number",
            ListCol::Easting => "Easting",
            ListCol::Northing => "Northing",
            ListCol::Elevation => "Point Elevation",
            ListCol::Name => "Name",
            ListCol::Raw => "Raw Description",
            ListCol::Full => "Full Description",
            ListCol::Format => "Description Format",
            ListCol::GridEasting => "Grid Easting",
            ListCol::GridNorthing => "Grid Northing",
            ListCol::Longitude => "Longitude",
            ListCol::Latitude => "Latitude",
            ListCol::ScaleFactor => "Scale Factor",
            ListCol::Convergence => "Convergence",
            ListCol::Style => "Style",
            ListCol::LabelStyle => "Point Label Style",
            ListCol::Layer => "Point Layer",
            ListCol::Project => "Project Version",
            ListCol::XyScale => "X-Y Scale",
            ListCol::ZScale => "Z Scale",
            ListCol::MarkerRotation => "Marker Rotation",
            ListCol::LabelRotation => "Label Rotation",
        }
    }

    /// The column a script names: its title in lower case, spaces as `_`.
    pub fn of(name: &str) -> Option<ListCol> {
        use ListCol::*;
        [Number, Easting, Northing, Elevation, Name, Raw, Full, Format, GridEasting, GridNorthing, Longitude, Latitude, ScaleFactor, Convergence, Style, LabelStyle, Layer, Project, XyScale, ZScale, MarkerRotation, LabelRotation]
            .into_iter()
            .find(|c| c.title().to_lowercase().replace(' ', "_") == name)
    }

    fn width(self) -> f32 {
        match self {
            ListCol::Number => 100.0,
            ListCol::Name => 70.0,
            ListCol::Raw | ListCol::Full | ListCol::Format => 100.0,
            ListCol::GridEasting | ListCol::GridNorthing | ListCol::Longitude | ListCol::Latitude => 110.0,
            ListCol::Style | ListCol::LabelStyle | ListCol::Layer | ListCol::Project => 100.0,
            _ => 90.0,
        }
    }

    fn numeric(self) -> bool {
        !matches!(
            self,
            ListCol::Name | ListCol::Raw | ListCol::Full | ListCol::Format | ListCol::Style | ListCol::LabelStyle | ListCol::Layer | ListCol::Project
        )
    }

    /// The cell of point `p`, coordinates with the drawing's unit mark
    /// (measured: `140.0000m`, elevation `5.000m`). The full description
    /// is the raw one in its description key's format; grid coordinates
    /// are empty without a coordinate system (measured), as are the
    /// latitude (`N40° 39' 27.90"`), longitude (`E27° 00' 51.19"`), scale
    /// factor (`1.000`) and convergence (`0° 00' 33.35"`). Style and label
    /// style are the point's own (empty when it draws with its group's);
    /// the project version is empty outside a data project.
    pub fn cell(self, p: &Point, unit: &str) -> String {
        use crate::modules::civil::point_geodetic::{dms, hemisphere};
        let grid = |k: usize| p.geo.map(|g| format!("{:.4}{unit}", g.grid[k])).unwrap_or_default();
        match self {
            ListCol::Number => p.number.to_string(),
            ListCol::Easting => format!("{:.4}{unit}", p.position[0]),
            ListCol::Northing => format!("{:.4}{unit}", p.position[1]),
            ListCol::GridEasting => grid(0),
            ListCol::GridNorthing => grid(1),
            ListCol::Elevation => {
                if p.has_elevation() {
                    format!("{:.3}{unit}", p.position[2])
                } else {
                    String::new()
                }
            }
            ListCol::Name => p.name.clone().unwrap_or_default(),
            ListCol::Raw => p.raw.clone().unwrap_or_default(),
            ListCol::Full => p.full.clone().unwrap_or_default(),
            ListCol::Format => p.format.clone().unwrap_or_default(),
            ListCol::Longitude => p.geo.map(|g| hemisphere(g.longitude, 'E', 'W')).unwrap_or_default(),
            ListCol::Latitude => p.geo.map(|g| hemisphere(g.latitude, 'N', 'S')).unwrap_or_default(),
            ListCol::ScaleFactor => p.geo.map(|g| format!("{:.3}", g.scale)).unwrap_or_default(),
            ListCol::Convergence => p.geo.map(|g| dms(g.convergence, 2)).unwrap_or_default(),
            ListCol::Style => p.style.clone(),
            ListCol::LabelStyle => p.label.clone(),
            ListCol::Layer => p.layer.clone(),
            ListCol::Project => String::new(),
            // Empty at the default (scale 1, rotation 0); rotations in
            // degrees as `30.0000 (d)` (measured).
            ListCol::XyScale => p.overrides.xy_scale.map(|v| format!("{v:.3}")).unwrap_or_default(),
            ListCol::ZScale => p.overrides.z_scale.map(|v| format!("{v:.3}")).unwrap_or_default(),
            ListCol::MarkerRotation => p.overrides.rotation.map(degrees).unwrap_or_default(),
            ListCol::LabelRotation => p.overrides.label_rotation.map(degrees).unwrap_or_default(),
        }
    }

    fn key(self, p: &Point) -> f64 {
        match self {
            ListCol::Number => p.number as f64,
            ListCol::Easting => p.position[0],
            ListCol::Northing => p.position[1],
            ListCol::GridEasting => p.geo.map_or(f64::NEG_INFINITY, |g| g.grid[0]),
            ListCol::GridNorthing => p.geo.map_or(f64::NEG_INFINITY, |g| g.grid[1]),
            ListCol::Longitude => p.geo.map_or(f64::NEG_INFINITY, |g| g.longitude),
            ListCol::Latitude => p.geo.map_or(f64::NEG_INFINITY, |g| g.latitude),
            ListCol::ScaleFactor => p.geo.map_or(f64::NEG_INFINITY, |g| g.scale),
            ListCol::Convergence => p.geo.map_or(f64::NEG_INFINITY, |g| g.convergence),
            ListCol::XyScale => p.overrides.xy_scale.unwrap_or(1.0),
            ListCol::ZScale => p.overrides.z_scale.unwrap_or(1.0),
            ListCol::MarkerRotation => p.overrides.rotation.unwrap_or(0.0),
            ListCol::LabelRotation => p.overrides.label_rotation.unwrap_or(0.0),
            _ => p.position[2],
        }
    }
}

/// How the Point List shows the group's points.
#[derive(Debug, Clone)]
pub struct PointListView {
    pub filter: String,
    pub sort: ListCol,
    pub descending: bool,
    pub grid: bool,
    pub full: bool,
    pub name: bool,
    pub raw: bool,
    /// Style, label style, layer and project version.
    pub styles: bool,
    /// The column switches are open under the toolbar.
    pub columns_open: bool,
    pub picked: Option<u32>,
    /// Up and Down in the list.
    pub list_keys: crate::ui::list_keys::ListKeys,
}

impl Default for PointListView {
    fn default() -> Self {
        PointListView {
            filter: String::new(),
            sort: ListCol::Number,
            descending: false,
            grid: false,
            full: true,
            name: true,
            raw: true,
            styles: false,
            columns_open: false,
            picked: None,
            list_keys: Default::default(),
        }
    }
}

impl PointListView {
    pub fn columns(&self) -> Vec<ListCol> {
        let mut c = vec![ListCol::Number, ListCol::Easting, ListCol::Northing, ListCol::Elevation];
        let optional = [
            (self.name, ListCol::Name),
            (self.raw, ListCol::Raw),
            (self.full, ListCol::Full),
            (self.full, ListCol::Format),
            (self.grid, ListCol::GridEasting),
            (self.grid, ListCol::GridNorthing),
            (self.grid, ListCol::Longitude),
            (self.grid, ListCol::Latitude),
            (self.grid, ListCol::ScaleFactor),
            (self.grid, ListCol::Convergence),
            (self.styles, ListCol::Style),
            (self.styles, ListCol::LabelStyle),
            (self.styles, ListCol::Layer),
            (self.styles, ListCol::Project),
            (self.styles, ListCol::XyScale),
            (self.styles, ListCol::ZScale),
            (self.styles, ListCol::MarkerRotation),
            (self.styles, ListCol::LabelRotation),
        ];
        c.extend(optional.into_iter().filter(|o| o.0).map(|o| o.1));
        c
    }

    /// The listed points: the group's, filtered by number, name or raw
    /// description and sorted by the sort column.
    pub fn rows<'p>(&self, points: &'p [Point], members: &[u32]) -> Vec<&'p Point> {
        let needle = self.filter.trim().to_lowercase();
        let mut rows: Vec<&Point> = points
            .iter()
            .filter(|p| members.contains(&p.number))
            .filter(|p| {
                needle.is_empty() || [ListCol::Number, ListCol::Name, ListCol::Raw].iter().any(|c| c.cell(p, "").to_lowercase().contains(&needle))
            })
            .collect();
        let col = self.sort;
        if col.numeric() {
            rows.sort_by(|a, b| col.key(a).total_cmp(&col.key(b)));
        } else {
            rows.sort_by_key(|p| col.cell(p, "").to_lowercase());
        }
        if self.descending {
            rows.reverse();
        }
        rows
    }
}

/// A switch of the Point List toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListSwitch {
    Grid,
    Full,
    Name,
    Raw,
    Styles,
    Columns,
}

fn point_list<'a>(state: &'a PointGroupWindow) -> Element<'a, Message> {
    use crate::ui::kit::{column as list_column, column_header, list_row, number_cell, search_field, text_cell};
    use crate::ui::window::pdf_dialogs::chip;
    let view = &state.list;
    let members = state.members();
    let rows = view.rows(&state.points, &members);
    let cols = view.columns();
    let switch = |s: ListSwitch| msg(PointGroupMsg::ListSwitch(s));
    let tools = row![
        container(search_field(t!("Search number, name or description").as_ref(), &view.filter, |s| msg(PointGroupMsg::ListFilter(s))))
            .width(Length::Fixed(230.0)),
        small(t!("%{n} points", n = rows.len())).style(muted_style),
        Space::new().width(Fill),
        chip(t!("Grid coordinates").into_owned(), view.grid, switch(ListSwitch::Grid)),
        chip(t!("Full Description").into_owned(), view.full, switch(ListSwitch::Full)),
        chip(t!("Columns").into_owned(), view.columns_open, switch(ListSwitch::Columns)),
        button(text(t!("Show in drawing")).size(11)).on_press(msg(PointGroupMsg::ListShow(None))).style(button_style(false)).padding([4, 10]),
    ]
    .spacing(6)
    .align_y(iced::Center);
    let mut body = column![tools].spacing(6);
    if view.columns_open {
        body = body.push(
            row![
                small(t!("Columns:")).style(muted_style),
                chip(t!("Name").into_owned(), view.name, switch(ListSwitch::Name)),
                chip(t!("Raw Description").into_owned(), view.raw, switch(ListSwitch::Raw)),
                chip(t!("Style").into_owned(), view.styles, switch(ListSwitch::Styles)),
            ]
            .spacing(6)
            .align_y(iced::Center),
        );
    }
    let header = column_header(
        cols.iter()
            .map(|c| {
                let mut h = list_column(t!(c.title()).into_owned(), Length::Fixed(c.width())).on_press(msg(PointGroupMsg::ListSort(*c)));
                if c.numeric() {
                    h = h.end();
                }
                if *c == view.sort {
                    h = h.sorted(view.descending);
                }
                h
            })
            .collect(),
    );
    let mut list = column![];
    for p in &rows {
        let cells = cols
            .iter()
            .map(|c| {
                let v = c.cell(p, state.unit);
                let cell = if c.numeric() { number_cell(v) } else { text_cell(v, false) };
                (cell, Length::Fixed(c.width()))
            })
            .collect();
        list = list.push(
            list_row(cells)
                .selected(view.picked == Some(p.number))
                .on_press(msg(PointGroupMsg::ListPick(p.number)))
                .on_double_click(msg(PointGroupMsg::ListShow(Some(p.number))))
                .view(),
        );
    }
    // Columns past the window's width scroll sideways; the header moves
    // with them.
    let total: f32 = cols.iter().map(|c| c.width()).sum::<f32>() + 16.0;
    let list = list_scroll(list, point_list_id(), PointGroupMsg::ListScrolled).height(Fill);
    let content = column![header, list]
        .width(Length::Fixed(total))
        .height(Fill);
    let wide = scrollable(content)
        .direction(iced::widget::scrollable::Direction::Horizontal(
            iced::widget::scrollable::Scrollbar::default(),
        ))
        .height(Fill);
    let table = container(wide).height(Fill).width(Fill).style(well_style);
    let note = small(t!("Click a title to sort; double-click a row to select its point in the drawing.")).style(muted_style);
    card(t!("Point List").into_owned(), body.push(table).push(note)).into()
}

fn summary<'a>(state: &'a PointGroupWindow) -> Element<'a, Message> {
    let query = state.query().ok();
    let count = state.members().len();
    let style = state.point_styles.get(state.point_style).map(|s| s.0.clone()).unwrap_or_default();
    let label = state.label_styles.get(state.label_style).map(|s| s.0.clone()).unwrap_or_default();
    let yes = |b: bool| if b { t!("True") } else { t!("False") }.into_owned();
    let pairs = [
        (t!("Name").into_owned(), state.name.clone()),
        (t!("Description").into_owned(), state.description.clone()),
        (t!("Number of points").into_owned(), count.to_string()),
        (t!("Point Label Style").into_owned(), label),
        (t!("Style").into_owned(), style),
        (t!("Point Label Style Overridden").into_owned(), yes(state.override_label)),
        (t!("Point Style Overridden").into_owned(), yes(state.override_style)),
        (t!("Raw Description Overridden").into_owned(), yes(state.override_raw.0)),
        (t!("Elevation Overridden").into_owned(), yes(state.override_elevation.0)),
    ];
    let mut col = column![].spacing(4);
    for (k, v) in pairs {
        col = col.push(row![small(k).style(muted_style).width(Length::Fixed(220.0)), small(v)].spacing(8));
    }
    let statement = query.map(|q| q.statement()).unwrap_or_default();
    column![
        card(t!("Summary").into_owned(), col),
        card(t!("Query Statement:").into_owned(), container(small(statement)).padding(8).width(Fill).height(Length::Fixed(70.0)).style(well_style)),
    ]
    .spacing(10)
    .into()
}

pub fn view<'a>(state: &'a PointGroupWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'a, Message> {
    let tabs = crate::ui::kit::tabs(PgTab::ALL.iter().map(|t| (t!(t.label()).into_owned(), msg(PointGroupMsg::Tab(*t)))).collect(), PgTab::ALL.iter().position(|t| *t == state.tab).unwrap_or(0));
    let body: Element<'a, Message> = match state.tab {
        PgTab::Information => column![
            card(
                t!("Information").into_owned(),
                column![
                    row![small(t!("Name:")).style(muted_style).width(Length::Fixed(110.0)), field(&state.name, !state.frozen(), |s| msg(PointGroupMsg::Name(s)))].spacing(8).align_y(iced::Center),
                    row![small(t!("Description:")).style(muted_style).width(Length::Fixed(110.0)), field(&state.description, !state.frozen(), |s| msg(PointGroupMsg::Description(s)))].spacing(8).align_y(iced::Center),
                    checkbox(state.locked).label(t!("Object locked")).size(14).text_size(11).on_toggle(|v| msg(PointGroupMsg::Locked(v))),
                ]
                .spacing(8),
            ),
            card(
                t!("Default styles").into_owned(),
                column![
                    style_pick(t!("Point style:").into_owned(), &state.point_styles, state.point_style, PointGroupMsg::PointStyle),
                    style_pick(t!("Point label style:").into_owned(), &state.label_styles, state.label_style, PointGroupMsg::LabelStyle),
                ]
                .spacing(8),
            ),
        ]
        .spacing(10)
        .into(),
        PgTab::PointGroups => {
            let mut list = column![].spacing(4);
            for (k, g) in state.groups.iter().enumerate() {
                let mut c = checkbox(g.picked).label(g.name.clone()).size(14).text_size(11).width(Length::Fixed(260.0));
                if !state.modify_query && !state.frozen() {
                    c = c.on_toggle(move |v| msg(PointGroupMsg::Group(k, v)));
                }
                list = list.push(row![c, small(g.description.clone()).style(muted_style)].spacing(8));
            }
            card(t!("Point Groups").into_owned(), scrollable(list).height(Length::Fixed(310.0))).into()
        }
        PgTab::RawDesc => {
            // A ticked code joins the Include raw description rule.
            let free = !state.frozen() && !state.modify_query;
            let mut list = column![].spacing(4);
            for (k, (code, format, on)) in state.codes.iter().enumerate() {
                let mut c = checkbox(*on).label(code.clone()).size(14).text_size(11).width(Length::Fixed(260.0));
                if free {
                    c = c.on_toggle(move |v| msg(PointGroupMsg::RawCode(k, v)));
                }
                list = list.push(row![c, small(format.clone())].spacing(8).align_y(iced::Center));
            }
            let body: Element<'a, Message> = if state.codes.is_empty() {
                small(t!("The drawing has no description keys.")).style(muted_style).into()
            } else {
                scrollable(list).height(Length::Fixed(290.0)).into()
            };
            card(
                t!("Raw Desc Matching").into_owned(),
                column![row![small(t!("Code")).style(muted_style).width(Length::Fixed(260.0)), small(t!("Format")).style(muted_style)].spacing(8), body].spacing(6),
            )
            .into()
        }
        PgTab::Include => rules_view(state, false),
        PgTab::Exclude => rules_view(state, true),
        PgTab::QueryBuilder => query_builder(state),
        PgTab::Overrides => overrides(state),
        PgTab::PointList => point_list(state),
        PgTab::Summary => summary(state),
    };
    // Every tab takes the same room, so the window keeps its size.
    let body = container(body).height(Length::Fixed(370.0));
    let mut col = column![tabs, body]
    .spacing(10);
    if let Some(error) = &state.error {
        col = col.push(
            container(
                row![
                    small(error.clone()),
                    Space::new().width(Fill),
                    button(crate::ui::icons::themed(crate::ui::icons::CLOSE, 10.0)).on_press(msg(PointGroupMsg::DismissError)).style(button_style(false)).padding([1, 6]),
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .padding([6, 10])
            .width(Fill)
            .style(|theme: &Theme| container::Style {
                background: Some(iced::Background::Color(theme.palette().danger.base.color.scale_alpha(0.18))),
                border: iced::Border { radius: 4.0.into(), ..Default::default() },
                ..Default::default()
            }),
        );
    }
    col = col.push(
        row![
            button(text("?").size(12)).on_press(msg(PointGroupMsg::Help)).style(button_style(false)).padding([5, 11]),
            Space::new().width(Fill),
            dialog_button(t!("Cancel"), Message::CloseModal, false),
            dialog_button(t!("Apply"), msg(PointGroupMsg::Apply), false),
            dialog_button(t!("OK"), msg(PointGroupMsg::Ok), true),
        ]
        .spacing(6)
        .align_y(iced::Center),
    );
    col.padding([10, 12]).width(sizing.width).into()
}

/// A rotation in radians as the Point List shows it: `30.0000 (d)`.
fn degrees(radians: f64) -> String {
    format!("{:.4} (d)", radians.to_degrees())
}

impl PointGroupWindow {
    /// The query statement, or the rules' text when they do not read.
    pub fn query_text(&self) -> String {
        match self.query() {
            Ok(q) => q.statement(),
            Err(_) => {
                let mut copy = self.clone();
                for rules in [&mut copy.include, &mut copy.exclude] {
                    for (attr, rule) in pq::Rules::ORDER.iter().zip(rules.0.iter_mut()) {
                        if pq::rule_terms(*attr, &rule.text).is_err() {
                            rule.on = false;
                        }
                    }
                }
                let bad: Vec<String> = [&self.include, &self.exclude]
                    .iter()
                    .flat_map(|r| pq::Rules::ORDER.iter().zip(r.0.iter()).filter(|(a, rule)| rule.on && pq::rule_terms(**a, &rule.text).is_err()).map(|(a, rule)| format!("( {} = {} )", a.label(), rule.text)))
                    .collect();
                bad.join(" ")
            }
        }
    }
}
