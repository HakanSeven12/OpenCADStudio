//! The Traverse Adjustment window (TRAVERSEADJUSTMENT): a traverse file,
//! where it starts, ends and closes, its closure as input and after each
//! adjustment method, the adjusted sides, and the method applied to the
//! drawing. Its COGO Adjustment Settings pick the methods shown, their
//! colours and how arcs are adjusted.

use iced::widget::{button, column, container, row, scrollable, text, text_input, Space};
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
    pub extend_tangents: bool,
}

impl Default for AdjustSettings {
    fn default() -> Self {
        Self {
            include: [true; 4],
            default: Method::Compass,
            colors: Method::ALL.map(|m| m.color()),
            angular_color: trv::ANGULAR_COLOR,
            curves: CurveMode::AcrossChord,
            extend_tangents: true,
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
    /// The sides table shows every method (otherwise the input and the
    /// method to apply).
    pub all_methods: bool,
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
    AllMethods(bool),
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
    ExtendTangents(bool),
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
const CURVE_CHORD: &[u8] = include_bytes!("../../../../../assets/icons/civil/traverse/curve_chord.svg");
const CURVE_PI: &[u8] = include_bytes!("../../../../../assets/icons/civil/traverse/curve_pi.svg");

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

/// A field's style, faded while it cannot be typed into.
fn dimmed_field_style(th: &Theme, status: text_input::Status) -> text_input::Style {
    let mut s = field_style(th, status);
    if matches!(status, text_input::Status::Disabled) {
        s.value = s.value.scale_alpha(0.4);
        s.background = match s.background {
            Background::Color(c) => Background::Color(c.scale_alpha(0.5)),
            b => b,
        };
    }
    s
}

fn point_field<'a>(label: String, value: &'a str, f: PointField, on: fn(String) -> AdjustMsg, enabled: bool) -> Element<'a, Message> {
    let mut input = text_input("", value).size(11).padding([4, 8]).width(Fill).style(dimmed_field_style);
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
    let mut input = text_input("", value).size(11).padding([4, 8]).width(Fill).style(dimmed_field_style);
    if enabled {
        let on = if observed { AdjustMsg::Observed } else { AdjustMsg::ClosureDirection };
        input = input.on_input(move |v| msg(on(v))).on_submit(msg(AdjustMsg::CommitDirections));
    }
    let pick = button(small("...")).on_press_maybe(enabled.then(|| msg(AdjustMsg::PickDirection(observed)))).style(button_style(false)).padding([4, 7]);
    column![small(label).style(muted_style), row![input, pick].spacing(4).align_y(iced::Center)].spacing(3).width(Fill).into()
}

fn summary_cells(s: &trv::Summary, metric: bool) -> [String; 6] {
    trv::summary_texts(s, metric)
}

/// The sides table's columns.
const TABLE_COLS: [(&str, f32, bool); 8] = [
    ("Side", 90.0, false),
    ("Method", 110.0, false),
    ("Bearing", 120.0, false),
    ("Northing", 100.0, true),
    ("Easting", 100.0, true),
    ("Distance", 86.0, true),
    ("ΔX", 82.0, true),
    ("ΔY", 82.0, true),
];

/// The colour of the input rows (a neutral grey).
const INPUT_COLOR: [u8; 3] = [150, 150, 150];

fn head<'a>(s: &'static str) -> Element<'a, Message> {
    text(t!(s).into_owned()).size(10.5).style(|th: &Theme| iced::widget::text::Style { color: Some(crate::ui::style::chrome::accent(th)) }).into()
}

/// A raised card of the window.
fn panel<'a>(content: impl Into<Element<'a, Message>>) -> container::Container<'a, Message> {
    container(content).padding([8, 10]).style(|th: &Theme| container::Style {
        background: Some(Background::Color(crate::ui::style::chrome::surface_raised(th))),
        border: Border { radius: 6.0.into(), ..Default::default() },
        ..Default::default()
    })
}

/// A coloured dot before a method's name.
fn dot<'a>(c: [u8; 3]) -> Element<'a, Message> {
    container(Space::new().width(8).height(8))
        .style(move |_: &Theme| container::Style { background: Some(Background::Color(rgb(c))), border: Border { radius: 4.0.into(), ..Default::default() }, ..Default::default() })
        .into()
}

/// A result that cannot be applied (input, angular balance): a thin box
/// with the colour down its left edge, its precision and error.
fn info_box<'a>(name: String, line: String, c: [u8; 3]) -> Element<'a, Message> {
    row![
        container(Space::new().width(3).height(Fill)).style(move |_: &Theme| container::Style { background: Some(Background::Color(rgb(c))), ..Default::default() }),
        column![text(name).size(11.5).font(bold()), small(line).style(muted_style)].spacing(2).padding([5, 8]),
    ]
    .height(Length::Shrink)
    .into()
}

fn bold() -> iced::Font {
    iced::Font { weight: iced::font::Weight::Bold, ..iced::Font::default() }
}

/// A method that can be applied: its colour along the top edge, the
/// precision large, the error and the angular misclosure and area below.
/// The chosen one is lit and ticked; a press chooses it.
fn method_card<'a>(m: Method, s: &trv::Summary, c: [u8; 3], chosen: bool, metric: bool) -> Element<'a, Message> {
    let [p, e, d, _, area, _] = summary_cells(s, metric);
    let ang = format!("{:.4}°", s.misclosure);
    let name = if chosen { format!("{} ✓", t!(m.name())) } else { t!(m.name()).into_owned() };
    let body = column![
        text(name).size(11.5).font(bold()),
        text(p).size(15),
        small(crate::tf!("Error {}", format!("{e} · {d}")).into_owned()).style(muted_style),
        small(crate::tf!("Angular {} · Area {}", ang, area).into_owned()).style(muted_style),
    ]
    .spacing(3);
    let card = column![
        container(Space::new().width(Fill).height(3)).style(move |_: &Theme| container::Style { background: Some(Background::Color(rgb(c))), ..Default::default() }),
        container(body).padding([6, 10]),
    ];
    button(card)
        .on_press(msg(AdjustMsg::Apply(m)))
        .padding(0)
        .width(Fill)
        .style(move |th: &Theme, status| {
            let p = crate::ui::style::chrome::accent(th);
            let hover = matches!(status, iced::widget::button::Status::Hovered);
            iced::widget::button::Style {
                background: Some(Background::Color(if chosen {
                    Color { a: 0.12, ..p }
                } else if hover {
                    crate::ui::style::chrome::row_selected(th)
                } else {
                    crate::ui::style::chrome::surface_raised(th)
                })),
                text_color: crate::ui::style::chrome::text(th),
                border: Border { color: if chosen { p } else { Color::TRANSPARENT }, width: if chosen { 1.5 } else { 0.0 }, radius: 6.0.into() },
                ..Default::default()
            }
        })
        .into()
}

pub fn view(state: &AdjustWindow, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    let (u, _) = trv::units(state.metric);
    let has = !state.source.is_empty();
    let source_name = std::path::Path::new(&state.source).file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let source = column![
        small(t!("Source").into_owned()).style(muted_style),
        row![
            text_input("", &source_name).size(11).padding([4, 8]).width(Fill).style(field_style),
            button(small("...")).on_press(msg(AdjustMsg::Select)).style(button_style(false)).padding([4, 9]),
        ]
        .spacing(6)
        .align_y(iced::Center),
    ]
    .spacing(3);
    // Each may be coordinates ("1285.3553m,985.3553m"): a row each, room
    // for one.
    let points = column![
        point_field(t!("Start").into_owned(), &state.start, PointField::Start, AdjustMsg::Start, has),
        point_field(t!("End").into_owned(), &state.end, PointField::End, AdjustMsg::End, has),
        point_field(t!("Closure").into_owned(), &state.closure, PointField::Closure, AdjustMsg::Closure, has),
    ]
    .spacing(6);
    // Measured: the directions open when the point of closure is another
    // point than the start (a point number or a coordinate), with or
    // without angular balance.
    let at = |s: &str| trv::parse_xy(s).or_else(|| state.points.iter().find(|p| p.1.eq_ignore_ascii_case(s.trim())).map(|p| p.2));
    let directions = has
        && match (at(&state.closure), at(&state.start)) {
            (Some(c), Some(s)) => (c[0] - s[0]).hypot(c[1] - s[1]) > 1e-9,
            (Some(_), None) => true,
            _ => false,
        };
    let angular = row![
        text(t!("Angular balance").into_owned()).size(11.5).width(Fill),
        iced::widget::toggler(state.angular).on_toggle(|v| msg(AdjustMsg::Angular(v))).size(16.0),
    ]
    .align_y(iced::Center);
    let directions = row![
        direction_field(t!("Observed direction").into_owned(), &state.observed, true, directions),
        direction_field(t!("Closure direction").into_owned(), &state.closure_direction, false, directions),
    ]
    .spacing(6);
    let traverse = panel(column![head("TRAVERSE"), source, points, angular, directions].spacing(8)).width(Length::Fixed(300.0));

    // The results: input (and angular balance) as notes, the methods as cards.
    let mut infos = column![].spacing(6).width(Length::Fixed(170.0));
    let mut cards = row![].spacing(8);
    let mut table = column![].spacing(0);
    let mut heading = String::new();
    if let Some(a) = &state.result {
        for r in a.all() {
            let s = &r.summary;
            let [p, e, _, _, _, _] = summary_cells(s, state.metric);
            let ang = format!("{:.4}°", s.misclosure);
            match r.method {
                None if r.name == "Angular" => {
                    infos = infos.push(info_box(t!("Angular").into_owned(), crate::tf!("{} · angular {}", p, ang).into_owned(), state.settings.angular_color));
                }
                None => infos = infos.push(info_box(t!(r.name.as_str()).into_owned(), crate::tf!("{} · error {}", p, e).into_owned(), INPUT_COLOR)),
                Some(m) => cards = cards.push(method_card(m, s, state.settings.color(Some(m)), m == state.apply, state.metric)),
            }
        }
        heading = if state.all_methods {
            t!("SIDES — ALL METHODS").into_owned()
        } else {
            t!(format!("SIDES — INPUT AND {}", state.apply.name().to_uppercase()).as_str()).into_owned()
        };
        table = results_table(state, a, table);
    }
    let _ = u;
    let methods = column![small(t!("Choose the method to apply").into_owned()).style(muted_style), row![infos, cards].spacing(8)].spacing(5);
    let sides = panel(
        column![
            row![text(heading).size(10.5).style(|th: &Theme| iced::widget::text::Style { color: Some(crate::ui::style::chrome::accent(th)) }).width(Fill), chip(t!("Show all methods").into_owned(), state.all_methods, msg(AdjustMsg::AllMethods(!state.all_methods)))]
                .align_y(iced::Center),
            scrollable(scrollable(table).height(Length::Fixed(220.0))).direction(scrollable::Direction::Horizontal(scrollable::Scrollbar::new())),
        ]
        .spacing(6),
    )
    .width(Fill);
    let right = column![methods, sides].spacing(10).width(Fill);
    let mut col = column![row![traverse, right].spacing(10)].spacing(10);
    if let Some(e) = &state.error {
        col = col.push(
            container(text(e.as_str()).size(11.5))
                .padding([6, 10])
                .width(Fill)
                .style(|th: &Theme| container::Style { background: Some(Background::Color(th.palette().danger.base.color.scale_alpha(0.18))), border: Border { radius: 4.0.into(), ..Default::default() }, ..Default::default() }),
        );
    }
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
    let apply = t!(format!("Apply {}", state.apply.name()).as_str()).into_owned();
    let footer = row![
        button(text("?").size(12)).on_press(msg(AdjustMsg::Help)).style(button_style(false)).padding([5, 11]),
        button(small(t!("Settings").into_owned())).on_press(msg(AdjustMsg::Settings)).style(button_style(false)).padding([5, 12]),
        Space::new().width(Fill),
        report,
        button(small(apply)).on_press_maybe(state.result.is_some().then(|| msg(AdjustMsg::ApplyAdjustment))).style(button_style(false)).padding([5, 12]),
        dialog_button(t!("Done"), msg(AdjustMsg::Done), true),
    ]
    .spacing(6)
    .align_y(iced::Center);
    column![scrollable(col).height(sizing.height), footer].spacing(10).padding([10, 12]).width(sizing.width).height(sizing.height).into()
}

/// Every side with the bearing, end point and corrections of each method.
fn results_table<'a>(
    state: &'a AdjustWindow,
    a: &Adjustment,
    mut table: iced::widget::Column<'a, Message>,
) -> iced::widget::Column<'a, Message> {
    let mut hr = row![];
    for (v, w, right) in TABLE_COLS {
        let c = container(small(t!(v).into_owned()).style(muted_style)).width(Length::Fixed(w)).padding([3, 6]);
        hr = hr.push(if right { c.align_x(iced::alignment::Horizontal::Right) } else { c });
    }
    table = table.push(hr);
    let mut label = String::new();
    for (k, r) in a.table(&state.points).into_iter().enumerate() {
        if let Some((n, kind)) = r.side {
            label = format!("{n} {}", trv::leg_name(kind, r.part));
        }
        let (color, keep) = match r.method.as_str() {
            "Input" => (INPUT_COLOR, true),
            "Angular" => (state.settings.angular_color, state.all_methods),
            name => {
                let m = Method::ALL.into_iter().find(|m| m.name() == name);
                (m.map_or(INPUT_COLOR, |m| state.settings.color(Some(m))), state.all_methods || m == Some(state.apply))
            }
        };
        if !keep {
            continue;
        }
        let (dx, dy) = r.deltas.map_or((String::new(), String::new()), |(d, _, _)| (format!("{:.4}", d[0]), format!("{:.4}", d[1])));
        let values = [
            std::mem::take(&mut label),
            String::new(),
            r.bearing.unwrap_or_default(),
            format!("{:.4}", r.end[1]),
            format!("{:.4}", r.end[0]),
            r.distance.map(|d| format!("{d:.3}")).unwrap_or_default(),
            dx,
            dy,
        ];
        let mut cells = row![];
        for (j, (v, (_, w, right))) in values.into_iter().zip(TABLE_COLS).enumerate() {
            let content: Element<'_, Message> = if j == 1 {
                row![dot(color), small(t!(r.method.as_str()).into_owned())].spacing(6).align_y(iced::Center).into()
            } else {
                small(v).into()
            };
            let c = container(content).width(Length::Fixed(w)).padding([4, 6]);
            cells = cells.push(if right { c.align_x(iced::alignment::Horizontal::Right) } else { c });
        }
        let selected = state.selected == Some(k);
        let body = container(cells).style(move |th: &Theme| container::Style {
            background: selected.then(|| Background::Color(crate::ui::style::chrome::row_selected(th))),
            border: Border { color: crate::ui::style::chrome::border(th), width: 0.0, radius: 0.0.into() },
            ..Default::default()
        });
        table = table.push(iced::widget::mouse_area(body).on_press(msg(AdjustMsg::SelectRow(k))));
    }
    table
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
    let accent = |th: &Theme| iced::widget::text::Style { color: Some(th.palette().primary.base.color) };
    let bold = iced::Font { weight: iced::font::Weight::Semibold, ..iced::Font::default() };
    // A row card: the method's colour as a strip at its left.
    let line = |strip: [u8; 3], body: Element<'static, Message>| -> Element<'static, Message> {
        let bar = container(Space::new().width(4).height(Fill)).style(move |_: &Theme| container::Style { background: Some(Background::Color(rgb(strip))), ..Default::default() });
        container(row![bar, container(body).padding([6, 10]).width(Fill)].height(Length::Fixed(38.0)))
            .width(Fill)
            .style(well_style)
            .into()
    };
    let mut methods = column![row![
        text(t!("Adjustment methods").into_owned().to_uppercase()).size(10).style(accent),
        Space::new().width(Fill),
        small(t!("Hidden methods are not shown in the table").into_owned()).style(muted_style),
    ]
    .align_y(iced::Center)]
    .spacing(6);
    for (k, method) in Method::ALL.into_iter().enumerate() {
        let is_default = s.default == method;
        let default: Element<'static, Message> = if is_default {
            chip(t!("★ Default").into_owned(), true, m(AdjustSettingsMsg::Default(k)))
        } else {
            chip(t!("Make default").into_owned(), false, m(AdjustSettingsMsg::Default(k)))
        };
        let body = row![
            iced::widget::toggler(s.include[k]).on_toggle(move |v| m(AdjustSettingsMsg::Include(k, v))).size(16.0),
            text(t!(method.name()).into_owned()).size(12).font(bold),
            Space::new().width(Fill),
            default,
            color_picker(state, k, s.colors[k]),
        ]
        .spacing(10)
        .align_y(iced::Center);
        methods = methods.push(line(s.colors[k], body.into()));
    }
    // The angular balance: a colour only (no switch, no default).
    let angular = row![Space::new().width(Length::Fixed(34.0)), small(t!("Angular balance color").into_owned()), Space::new().width(Fill), color_picker(state, 4, s.angular_color)].spacing(10).align_y(iced::Center);
    methods = methods.push(line(s.angular_color, angular.into()));
    let methods = container(methods).padding([10, 12]).width(Fill).style(crate::ui::window::pdf_dialogs::card_style);
    // A curve choice: its drawing, title and note, framed in the accent
    // while chosen.
    let curve = |mode: CurveMode, icon: &'static [u8], title: &'static str, note: &'static str| -> Element<'static, Message> {
        let on = s.curves == mode;
        let body = column![
            crate::ui::icons::semantic(icon, 48.0),
            text(t!(title).into_owned()).size(12).font(bold),
            small(t!(note).into_owned()).style(muted_style),
        ]
        .spacing(3)
        .align_x(iced::Center)
        .width(Fill);
        button(body)
            .on_press(m(AdjustSettingsMsg::Curves(mode)))
            .padding([8, 10])
            .width(Fill)
            .style(move |th: &Theme, _| {
                let p = th.palette();
                button::Style {
                    background: Some(Background::Color(if on { Color { a: 0.12, ..p.primary.base.color } } else { p.background.base.color })),
                    border: Border { width: 1.0, radius: 6.0.into(), color: if on { p.primary.base.color } else { crate::ui::style::chrome::border(th) } },
                    text_color: p.background.base.text,
                    ..Default::default()
                }
            })
            .into()
    };
    let curves = card(
        t!("Adjust curves").into_owned(),
        column![
            row![
                curve(CurveMode::AcrossChord, CURVE_CHORD, "Across chord", "The chord is adjusted, the arc kept"),
                curve(CurveMode::AtPi, CURVE_PI, "At PI", "The tangents meet at the PI"),
            ]
            .spacing(8),
            // Measured: greyed out while "Across chord" is chosen, open
            // with "At PI".
            {
                let off = s.curves == CurveMode::AcrossChord;
                let on = s.extend_tangents;
                let dim = move |th: &Theme| Color { a: if off { 0.45 } else { 1.0 }, ..crate::ui::style::chrome::muted(th) };
                row![
                    iced::widget::checkbox(on)
                        .on_toggle_maybe(
                            (!off)
                                .then_some(move |v: bool| m(AdjustSettingsMsg::ExtendTangents(v)))
                        )
                        .size(14)
                        .style(move |th: &Theme, _| iced::widget::checkbox::Style {
                            background: Background::Color(Color::TRANSPARENT),
                            icon_color: dim(th),
                            border: Border {
                                width: 1.0,
                                radius: 2.0.into(),
                                color: dim(th)
                            },
                            text_color: None,
                            focus_ring: None,
                        }),
                    text(t!("Extend tangents to PI").into_owned())
                        .size(12)
                        .style(move |th: &Theme| iced::widget::text::Style {
                            color: Some(dim(th))
                        }),
                ]
                .spacing(6)
                .align_y(iced::Center)
            },
        ]
        .spacing(8),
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
