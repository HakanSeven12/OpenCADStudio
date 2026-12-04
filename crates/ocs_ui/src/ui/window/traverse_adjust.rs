//! The Traverse Adjustment window (TRAVERSEADJUSTMENT): a traverse file,
//! where it starts, ends and closes, its closure as input and after each
//! adjustment method, the adjusted sides, and the method applied to the
//! drawing. Its COGO Adjustment Settings pick the methods shown, their
//! colours and how arcs are adjusted.

use iced::widget::{button, column, container, pick_list, row, scrollable, text, text_input, Space};
use iced::{Background, Border, Color, Element, Fill, Length, Theme};

use crate::modules::civil::traverse::{self as trv, Adjustment, CurveMode, Method};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{button_style, dialog_button, field_style};
use crate::ui::window::pdf_dialogs::{card, chip, well_style};

/// The methods' settings (COGO Adjustment Settings).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdjustSettings {
    /// Shown in the window, by `Method::ALL` order.
    pub include: [bool; 4],
    /// The method "Adjustment to apply" starts on.
    pub default: Method,
    pub colors: [[u8; 3]; 4],
    pub angular_color: [u8; 3],
    pub curves: CurveMode,
}

impl Default for AdjustSettings {
    fn default() -> Self {
        Self {
            include: [true; 4],
            default: Method::Compass,
            colors: Method::ALL.map(|m| m.color()),
            angular_color: trv::ANGULAR_COLOR,
            curves: CurveMode::AcrossChord,
        }
    }
}

impl AdjustSettings {
    pub fn methods(&self) -> Vec<Method> {
        Method::ALL.into_iter().zip(self.include).filter(|(_, on)| *on).map(|(m, _)| m).collect()
    }
    pub fn color(&self, m: Option<Method>) -> [u8; 3] {
        match m {
            Some(m) => self.colors[Method::ALL.iter().position(|x| *x == m).unwrap_or(0)],
            None => self.angular_color,
        }
    }
}

/// Which point a "…" button picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointField {
    Start,
    End,
    Closure,
}

/// The window's state.
#[derive(Debug, Clone)]
pub struct AdjustWindow {
    pub source: String,
    pub start: String,
    pub end: String,
    pub closure: String,
    pub observed: String,
    pub closure_direction: String,
    pub angular: bool,
    pub apply: Method,
    pub settings: AdjustSettings,
    pub result: Option<Adjustment>,
    /// The traverse's Point rows (side, name, location).
    pub points: Vec<(usize, String, [f64; 2])>,
    pub metric: bool,
    pub error: Option<String>,
    pub report_menu: bool,
    pub selected: Option<usize>,
    /// The start, end and closure points last accepted.
    pub accepted: [String; 3],
    /// The Point rows' descriptions, as `points`.
    pub descriptions: Vec<String>,
}

#[derive(Debug, Clone)]
pub enum AdjustMsg {
    Select,
    Start(String),
    End(String),
    Closure(String),
    /// A point field typed and left: the adjustment runs again.
    Commit(PointField),
    Pick(PointField),
    /// The observed and closure direction fields (open when the point of
    /// closure is a coordinate, measured), typed or picked.
    Observed(String),
    ClosureDirection(String),
    CommitDirections,
    /// `true`: the observed direction.
    PickDirection(bool),
    Angular(bool),
    Apply(Method),
    Settings,
    ReportMenu,
    Report { all: bool },
    ApplyAdjustment,
    Done,
    Help,
    SelectRow(usize),
    SourcePath(std::path::PathBuf),
    ReportPath(std::path::PathBuf, bool),
    ApplyPath(std::path::PathBuf),
    Nothing,
}

#[derive(Debug, Clone)]
pub enum AdjustSettingsMsg {
    Include(usize, bool),
    Default(usize),
    Color(usize, [u8; 3]),
    AngularColor([u8; 3]),
    Curves(CurveMode),
    ColorMenu(Option<usize>),
    Ok,
    Apply,
    Help,
}

/// COGO Adjustment Settings' state; `menu` is the colour list open (4 for
/// the angular balance).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AdjustSettingsWindow {
    pub settings: AdjustSettings,
    pub menu: Option<usize>,
}

const PICK_POINT: &[u8] = include_bytes!("../../../../../assets/icons/ui/pick_point.svg");

fn msg(m: AdjustMsg) -> Message {
    Message::TraverseAdjust(m)
}

fn small(s: impl Into<String>) -> iced::widget::Text<'static> {
    text(s.into()).size(11)
}

fn rgb(c: [u8; 3]) -> Color {
    Color::from_rgb8(c[0], c[1], c[2])
}

/// A swatch `c`, `w` by `h`.
fn swatch<'a>(c: [u8; 3], w: f32, h: f32) -> Element<'a, Message> {
    container(Space::new().width(w).height(h))
        .style(move |th: &Theme| container::Style {
            background: Some(Background::Color(rgb(c))),
            border: Border { color: crate::ui::style::chrome::border(th), width: 1.0, radius: 2.0.into() },
            ..Default::default()
        })
        .into()
}

fn point_field<'a>(label: String, value: &'a str, f: PointField, on: fn(String) -> AdjustMsg, enabled: bool) -> Element<'a, Message> {
    let mut input = text_input("", value).size(11).padding([4, 8]).width(Fill).style(field_style);
    if enabled {
        input = input.on_input(move |v| msg(on(v))).on_submit(msg(AdjustMsg::Commit(f)));
    }
    let pick = button(container(crate::ui::icons::semantic(PICK_POINT, 14.0)).center(Length::Fixed(22.0)))
        .on_press_maybe(enabled.then(|| msg(AdjustMsg::Pick(f))))
        .style(button_style(false))
        .padding(2);
    column![small(label).style(muted_style), row![input, pick].spacing(4).align_y(iced::Center)].spacing(3).width(Fill).into()
}

fn direction_field<'a>(label: String, value: &'a str, observed: bool, enabled: bool) -> Element<'a, Message> {
    let mut input = text_input("", value).size(11).padding([4, 8]).width(Fill).style(field_style);
    if enabled {
        let on = if observed { AdjustMsg::Observed } else { AdjustMsg::ClosureDirection };
        input = input.on_input(move |v| msg(on(v))).on_submit(msg(AdjustMsg::CommitDirections));
    }
    let pick = button(small("...")).on_press_maybe(enabled.then(|| msg(AdjustMsg::PickDirection(observed)))).style(button_style(false)).padding([4, 7]);
    column![small(label).style(muted_style), row![input, pick].spacing(4).align_y(iced::Center)].spacing(3).width(Fill).into()
}

/// The text of a summary or table value.
fn fmt_len(v: f64, unit: &str, places: usize) -> String {
    format!("{v:.places$}{unit}")
}

fn summary_cells(s: &trv::Summary, metric: bool) -> [String; 6] {
    let (u, a) = trv::units(metric);
    [
        trv::precision_text(s.precision),
        fmt_len(s.error, u, 3),
        if s.error > 0.0 { trv::bearing_text(s.error_direction) } else { "S".into() },
        format!("{:.4} (d)", s.misclosure),
        trv::area_text(s.area, a),
        fmt_len(s.perimeter, u, 3),
    ]
}

fn colored_row<'a>(cells: Vec<(String, f32, bool)>, color: Option<[u8; 3]>, selected: bool, press: Option<Message>) -> Element<'a, Message> {
    let mut r = row![].spacing(0);
    for (v, w, right) in cells {
        let t = text(v).size(11);
        let t = if color.is_some() { t.color(Color::from_rgb8(24, 24, 24)) } else { t };
        let c = container(t).width(Length::Fixed(w)).padding([3, 6]);
        r = r.push(if right { c.align_x(iced::alignment::Horizontal::Right) } else { c });
    }
    let body = container(r).style(move |th: &Theme| container::Style {
        background: color
            .map(|c| Background::Color(rgb(c)))
            .or(selected.then(|| Background::Color(crate::ui::style::chrome::row_selected(th)))),
        ..Default::default()
    });
    match press {
        Some(m) => iced::widget::mouse_area(body).on_press(m).into(),
        None => body.into(),
    }
}

fn head_row<'a>(cells: &[(&'static str, f32)]) -> Element<'a, Message> {
    let mut r = row![];
    for (v, w) in cells {
        r = r.push(container(small(t!(*v).into_owned()).style(muted_style)).width(Length::Fixed(*w)).padding([3, 6]));
    }
    container(r)
        .style(|th: &Theme| container::Style { background: Some(Background::Color(crate::ui::style::chrome::surface_raised(th))), ..Default::default() })
        .into()
}

const SUMMARY_COLS: [(&str, f32); 7] = [
    ("Name", 100.0),
    ("Precision", 120.0),
    ("Error Distance", 104.0),
    ("Error Direction", 128.0),
    ("Angular Misclosure", 132.0),
    ("Area", 130.0),
    ("Perimeter", 100.0),
];

const TABLE_COLS: [(&str, f32); 12] = [
    ("Side", 70.0),
    ("Method", 78.0),
    ("Occupied Point", 160.0),
    ("Ending Point", 160.0),
    ("Northing", 92.0),
    ("Easting", 92.0),
    ("Bearing", 110.0),
    ("Distance", 82.0),
    ("ΔX", 82.0),
    ("ΔY", 82.0),
    ("ΔAngle", 92.0),
    ("ΔDistance", 82.0),
];

pub fn view(state: &AdjustWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let (u, _) = trv::units(state.metric);
    let source = column![
        small(t!("Traverse source").into_owned()).style(muted_style),
        row![
            text_input("", &state.source).size(11).padding([4, 8]).width(Fill).style(field_style),
            button(small(t!("Select...").into_owned())).on_press(msg(AdjustMsg::Select)).style(button_style(false)).padding([5, 12]),
        ]
        .spacing(6)
        .align_y(iced::Center),
    ]
    .spacing(3);
    let has = !state.source.is_empty();
    let points = row![
        point_field(t!("Start point").into_owned(), &state.start, PointField::Start, AdjustMsg::Start, has),
        point_field(t!("End point").into_owned(), &state.end, PointField::End, AdjustMsg::End, has),
        point_field(t!("Point of closure").into_owned(), &state.closure, PointField::Closure, AdjustMsg::Closure, has),
    ]
    .spacing(10);
    let directions = has && trv::parse_xy(&state.closure).is_some();
    let angular = row![
        chip(t!("Angular balance").into_owned(), state.angular, msg(AdjustMsg::Angular(!state.angular))),
        Space::new().width(12),
        direction_field(t!("Observed direction").into_owned(), &state.observed, true, directions),
        direction_field(t!("Closure direction").into_owned(), &state.closure_direction, false, directions),
    ]
    .spacing(10)
    .align_y(iced::Bottom);
    let traverse = card(t!("Traverse").into_owned(), column![source, points, angular].spacing(8));

    let mut summary = column![head_row(&SUMMARY_COLS)];
    let mut table = column![head_row(&TABLE_COLS)];
    if let Some(a) = &state.result {
        for r in a.all() {
            let color = r.method.map(|m| state.settings.color(Some(m))).or((r.name == "Angular").then_some(state.settings.angular_color));
            let c = summary_cells(&r.summary, state.metric);
            let mut cells = vec![(t!(r.name.as_str()).into_owned(), SUMMARY_COLS[0].1, false)];
            for (k, v) in c.into_iter().enumerate() {
                cells.push((v, SUMMARY_COLS[k + 1].1, true));
            }
            summary = summary.push(colored_row(cells, color, false, None));
        }
        let xy = |p: [f64; 2]| format!("{:.4}{u},{:.4}{u}", p[0], p[1]);
        for (k, r) in a.table(&state.points).into_iter().enumerate() {
            let color = match r.method.as_str() {
                "Input" => None,
                "Angular" => Some(state.settings.angular_color),
                name => Method::ALL.into_iter().find(|m| m.name() == name).map(|m| state.settings.color(Some(m))),
            };
            let side = r.side.map(|(n, kind)| format!("{n} {}", t!(kind.name()))).unwrap_or_default();
            let (dx, dy, da, dd) = r.deltas.map_or((String::new(), String::new(), String::new(), String::new()), |(d, a, l)| {
                (fmt_len(d[0], u, 4), fmt_len(d[1], u, 4), format!("{a:.4} (d)"), fmt_len(l, u, 3))
            });
            let cells = vec![
                (side, TABLE_COLS[0].1, false),
                (t!(r.method.as_str()).into_owned(), TABLE_COLS[1].1, false),
                (r.occupied.map(xy).unwrap_or_default(), TABLE_COLS[2].1, false),
                (xy(r.end), TABLE_COLS[3].1, false),
                (fmt_len(r.end[1], u, 4), TABLE_COLS[4].1, true),
                (fmt_len(r.end[0], u, 4), TABLE_COLS[5].1, true),
                (r.bearing.unwrap_or_default(), TABLE_COLS[6].1, false),
                (r.distance.map(|d| fmt_len(d, u, 3)).unwrap_or_default(), TABLE_COLS[7].1, true),
                (dx, TABLE_COLS[8].1, true),
                (dy, TABLE_COLS[9].1, true),
                (da, TABLE_COLS[10].1, true),
                (dd, TABLE_COLS[11].1, true),
            ];
            table = table.push(colored_row(cells, color, state.selected == Some(k), Some(msg(AdjustMsg::SelectRow(k)))));
        }
    }
    let summary = card(
        t!("Closure summary").into_owned(),
        container(scrollable(scrollable(summary).height(Length::Fixed(150.0))).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new()))).width(Fill).style(well_style),
    );
    let methods = card(
        t!("Available adjustment methods").into_owned(),
        container(scrollable(scrollable(table).height(Length::Fixed(200.0))).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new()))).width(Fill).style(well_style),
    );
    let shown: Vec<String> = state.settings.methods().iter().map(|m| t!(m.name()).into_owned()).collect();
    let apply_pick = pick_list(Some(t!(state.apply.name()).into_owned()), shown, |s: &String| s.clone())
        .on_select(|s: String| msg(AdjustMsg::Apply(Method::ALL.into_iter().find(|m| t!(m.name()) == s.as_str()).unwrap_or(Method::Compass))))
        .text_size(11)
        .padding([4, 8])
        .width(Length::Fixed(160.0));
    let report_face = button(row![small(t!("Generate Report").into_owned()), crate::ui::icons::tinted(crate::ui::icons::TRI_DOWN, 8.0, crate::ui::style::chrome::muted)].spacing(6).align_y(iced::Center))
        .on_press_maybe(state.result.is_some().then(|| msg(AdjustMsg::ReportMenu)))
        .style(button_style(state.report_menu))
        .padding([5, 12]);
    let report: Element<'_, Message> = if state.report_menu {
        let items = vec![
            crate::ui::kit::menu::Item::new(t!("Current Adjustment to Apply").into_owned(), msg(AdjustMsg::Report { all: false })),
            crate::ui::kit::menu::Item::new(t!("All Displayed Adjustment Methods").into_owned(), msg(AdjustMsg::Report { all: true })),
        ];
        let w = crate::ui::kit::menu::width(&items);
        iced_aw::DropDown::new(report_face, crate::ui::kit::menu::view(items), true)
            .width(Length::Fixed(w))
            .height(Length::Shrink)
            .alignment(iced_aw::drop_down::Alignment::Top)
            .on_dismiss(msg(AdjustMsg::ReportMenu))
            .into()
    } else {
        report_face.into()
    };
    let mut col = column![traverse, summary, methods].spacing(10);
    if let Some(e) = &state.error {
        col = col.push(
            container(text(e.as_str()).size(11.5))
                .padding([6, 10])
                .width(Fill)
                .style(|th: &Theme| container::Style { background: Some(Background::Color(th.palette().danger.base.color.scale_alpha(0.18))), border: Border { radius: 4.0.into(), ..Default::default() }, ..Default::default() }),
        );
    }
    let footer = row![
        button(text("?").size(12)).on_press(msg(AdjustMsg::Help)).style(button_style(false)).padding([5, 11]),
        button(small(t!("Settings...").into_owned())).on_press(msg(AdjustMsg::Settings)).style(button_style(false)).padding([5, 12]),
        Space::new().width(Fill),
        small(t!("Adjustment to apply").into_owned()).style(muted_style),
        apply_pick,
        report,
        button(small(t!("Apply Adjustment").into_owned())).on_press_maybe(state.result.is_some().then(|| msg(AdjustMsg::ApplyAdjustment))).style(button_style(false)).padding([5, 12]),
        dialog_button(t!("Done"), msg(AdjustMsg::Done), true),
    ]
    .spacing(6)
    .align_y(iced::Center);
    col.push(footer).padding([10, 12]).width(sizing.width).into()
}

/// The swatches a method's colour is picked from.
pub const PALETTE: [[u8; 3]; 32] = [
    [192, 255, 255], [255, 128, 128], [255, 255, 192], [128, 255, 128], [192, 192, 255], [255, 192, 255], [255, 224, 192], [224, 224, 224],
    [0, 255, 255], [255, 0, 0], [255, 255, 0], [0, 255, 0], [0, 0, 255], [255, 0, 255], [255, 128, 0], [255, 255, 255],
    [0, 128, 128], [128, 0, 0], [128, 128, 0], [0, 128, 0], [0, 0, 128], [128, 0, 128], [128, 64, 0], [128, 128, 128],
    [64, 192, 192], [192, 64, 64], [192, 192, 64], [64, 192, 64], [64, 64, 192], [192, 64, 192], [192, 128, 64], [64, 64, 64],
];

fn color_picker<'a>(state: &AdjustSettingsWindow, which: usize, current: [u8; 3]) -> Element<'a, Message> {
    let m = |x: AdjustSettingsMsg| Message::TraverseAdjustSettings(x);
    let open = state.menu == Some(which);
    let face = button(row![swatch(current, 34.0, 12.0), crate::ui::icons::tinted(crate::ui::icons::TRI_DOWN, 8.0, crate::ui::style::chrome::muted)].spacing(6).align_y(iced::Center))
        .on_press(m(AdjustSettingsMsg::ColorMenu(if open { None } else { Some(which) })))
        .style(button_style(open))
        .padding([3, 8]);
    if !open {
        return face.into();
    }
    let mut grid = column![].spacing(3);
    for chunk in PALETTE.chunks(8) {
        let mut r = row![].spacing(3);
        for c in chunk {
            let c = *c;
            let pick = if which == 4 { AdjustSettingsMsg::AngularColor(c) } else { AdjustSettingsMsg::Color(which, c) };
            r = r.push(button(swatch(c, 14.0, 14.0)).on_press(m(pick)).style(button_style(c == current)).padding(1));
        }
        grid = grid.push(r);
    }
    let popup = container(grid).padding(6).style(crate::ui::kit::menu::frame_style);
    iced_aw::DropDown::new(face, popup, true).width(Length::Shrink).height(Length::Shrink).on_dismiss(m(AdjustSettingsMsg::ColorMenu(None))).into()
}

pub fn view_settings(state: &AdjustSettingsWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let m = |x: AdjustSettingsMsg| Message::TraverseAdjustSettings(x);
    let s = state.settings;
    let mut list = column![head_row(&[("Include", 70.0), ("Default", 70.0), ("Method", 140.0), ("Color", 120.0)])].spacing(2);
    for (k, method) in Method::ALL.into_iter().enumerate() {
        let include = container(iced::widget::checkbox(s.include[k]).size(14).on_toggle(move |v| m(AdjustSettingsMsg::Include(k, v)))).width(Length::Fixed(70.0)).padding([2, 6]);
        let default = container(iced::widget::radio("", k, (s.default == method).then_some(k), move |v| m(AdjustSettingsMsg::Default(v))).size(13)).width(Length::Fixed(70.0)).padding([2, 6]);
        list = list.push(row![include, default, container(small(t!(method.name()).into_owned())).width(Length::Fixed(140.0)).padding([2, 6]), color_picker(state, k, s.colors[k])].align_y(iced::Center));
    }
    let angular = row![small(t!("Angular balance").into_owned()).width(Length::Fixed(140.0)), color_picker(state, 4, s.angular_color)].spacing(10).align_y(iced::Center);
    let methods = card(t!("Adjustment methods").into_owned(), column![container(list).style(well_style).width(Fill), angular].spacing(8));
    let curves = card(
        t!("Adjust curves").into_owned(),
        column![
            row![
                chip(t!("Across chord").into_owned(), s.curves == CurveMode::AcrossChord, m(AdjustSettingsMsg::Curves(CurveMode::AcrossChord))),
                chip(t!("At PI").into_owned(), s.curves == CurveMode::AtPi, m(AdjustSettingsMsg::Curves(CurveMode::AtPi))),
            ]
            .spacing(6),
            crate::ui::kit::form::check(t!("Extend tangents to PI").into_owned(), true, None),
        ]
        .spacing(6),
    );
    let footer = row![
        button(text("?").size(12)).on_press(m(AdjustSettingsMsg::Help)).style(button_style(false)).padding([5, 11]),
        Space::new().width(Fill),
        dialog_button(t!("Cancel"), Message::CloseModal, false),
        dialog_button(t!("Apply"), m(AdjustSettingsMsg::Apply), false),
        dialog_button(t!("OK"), m(AdjustSettingsMsg::Ok), true),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![methods, curves, footer].spacing(10).padding([10, 12]).width(sizing.width).into()
}
