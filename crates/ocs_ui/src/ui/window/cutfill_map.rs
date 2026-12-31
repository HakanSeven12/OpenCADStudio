//! The CUTFILLMAP panel: the two surfaces and the colours on the left, the
//! contour lines and labels on the right. Apply makes the map (again) and
//! keeps the panel open. What it makes is the command line it stands for, so
//! both say and refuse the same.

use std::sync::Arc;

use crate::modules::civil::cutfill_map::{parse, Mark, Measured, Request, Scheme, NAME};
use crate::t;
use crate::ui::message::Message;
use crate::ui::style::common::muted_style;
use crate::ui::style::form::{dialog_button, dialog_button_styled_opt, form_radio};
use document::Handle;
use iced::widget::{button, checkbox, column, pick_list, row, text, text_input};
use iced::{Element, Fill};

/// Above this many labels the panel says so before they are made.
pub const MANY_LABELS: usize = 2_000;

/// Where the difference labels go.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Labels {
    #[default]
    None,
    Grid,
    Alignment,
}

/// The two surfaces and the boundary a difference was worked out for.
pub type MeasuredFor = (String, String, Option<Handle>);

/// The fields as typed. The differences (milling depth, tolerance, limits and
/// contour values) are typed in the display units; every other distance in
/// drawing units.
#[derive(Clone, Debug)]
pub struct State {
    /// The drawing's surfaces and alignments by name.
    pub surfaces: Vec<String>,
    pub alignments: Vec<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    /// The handle of the closed boundary; none: the whole overlap.
    pub boundary: Option<u64>,
    pub name: String,
    pub shift: String,
    /// The tolerance up (above the zero), and both ways when `same_both`.
    pub tolerance: String,
    pub tolerance_down: String,
    pub same_both: bool,
    /// Flat colour bands rather than the fade.
    pub stepped: bool,
    pub step: String,
    pub limits: String,
    pub colors: Scheme,
    /// Used when `same_for_fill` is off; empty: one band.
    pub fill_limits: String,
    /// The limits are for both sides.
    pub same_for_fill: bool,
    /// The side gets no color.
    pub cut_plain: bool,
    pub fill_plain: bool,
    pub red_high: bool,
    pub contour_every: String,
    pub contour_values: String,
    pub labels: Labels,
    pub grid: String,
    pub rotation: String,
    pub alignment: Option<String>,
    pub chainage: String,
    pub offsets: String,
    pub offset_every: String,
    pub width: String,
    pub start: String,
    pub end: String,
    pub millimetres: bool,
    /// Metres per drawing unit.
    pub metres_per_unit: f64,
    pub decimals: String,
    pub plus: bool,
    pub levels: bool,
    pub mark: Mark,
    pub height: String,
    pub map_colour: bool,
    pub legend: bool,
    pub csv: String,
    /// The difference of the surfaces (and boundary) it was worked out for,
    /// kept so that the count follows the typing.
    pub measured: Option<(MeasuredFor, Arc<Measured>)>,
    /// How many labels the fields would give.
    pub count: Option<Result<usize, String>>,
    /// What the last Apply made, or why it made nothing.
    pub said: Option<Result<String, String>>,
}

impl Default for State {
    fn default() -> State {
        let empty = String::new;
        State {
            surfaces: Vec::new(),
            alignments: Vec::new(),
            from: None,
            to: None,
            boundary: None,
            name: empty(),
            shift: empty(),
            tolerance: empty(),
            tolerance_down: empty(),
            same_both: true,
            stepped: false,
            step: empty(),
            limits: empty(),
            colors: Scheme::RedBlue,
            fill_limits: empty(),
            same_for_fill: true,
            cut_plain: false,
            fill_plain: false,
            red_high: false,
            contour_every: empty(),
            contour_values: empty(),
            labels: Labels::None,
            grid: empty(),
            rotation: empty(),
            alignment: None,
            chainage: empty(),
            offsets: empty(),
            offset_every: empty(),
            width: empty(),
            start: empty(),
            end: empty(),
            millimetres: false,
            metres_per_unit: 1.0,
            decimals: empty(),
            plus: true,
            levels: false,
            mark: Mark::Cross,
            height: empty(),
            map_colour: false,
            legend: true,
            csv: empty(),
            measured: None,
            count: None,
            said: None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum CutFillMsg {
    From(String),
    To(String),
    Swap,
    PickBoundary,
    ClearBoundary,
    Name(String),
    Shift(String),
    Tolerance(String),
    ToleranceDown(String),
    SameBoth(bool),
    Stepped(bool),
    Step(String),
    Limits(String),
    FillLimits(String),
    SameForFill(bool),
    CutPlain(bool),
    FillPlain(bool),
    RedHigh(bool),
    Colors(Scheme),
    ContourEvery(String),
    ContourValues(String),
    Labels(Labels),
    Grid(String),
    Rotation(String),
    Alignment(String),
    Chainage(String),
    Offsets(String),
    OffsetEvery(String),
    Width(String),
    Start(String),
    End(String),
    Millimetres(bool),
    Decimals(String),
    Plus(bool),
    ShowLevels(bool),
    Mark(Mark),
    Height(String),
    MapColour(bool),
    Legend(bool),
    Csv(String),
    Apply,
}

impl State {
    /// Applies a field's change.
    pub fn update(&mut self, msg: CutFillMsg) {
        use CutFillMsg as M;
        self.said = None;
        match msg {
            M::From(v) => self.from = Some(v),
            M::To(v) => self.to = Some(v),
            M::Swap => std::mem::swap(&mut self.from, &mut self.to),
            M::ClearBoundary => self.boundary = None,
            M::Name(v) => self.name = v,
            M::Shift(v) => self.shift = v,
            M::Tolerance(v) => self.tolerance = v,
            M::ToleranceDown(v) => self.tolerance_down = v,
            M::SameBoth(v) => self.same_both = v,
            M::Stepped(v) => self.stepped = v,
            M::Step(v) => self.step = v,
            M::Limits(v) => self.limits = v,
            M::FillLimits(v) => self.fill_limits = v,
            M::SameForFill(v) => self.same_for_fill = v,
            M::CutPlain(v) => self.cut_plain = v,
            M::FillPlain(v) => self.fill_plain = v,
            M::RedHigh(v) => self.red_high = v,
            M::Colors(v) => self.colors = v,
            M::ContourEvery(v) => self.contour_every = v,
            M::ContourValues(v) => self.contour_values = v,
            M::Labels(v) => self.labels = v,
            M::Grid(v) => self.grid = v,
            M::Rotation(v) => self.rotation = v,
            M::Alignment(v) => self.alignment = Some(v),
            M::Chainage(v) => self.chainage = v,
            M::Offsets(v) => self.offsets = v,
            M::OffsetEvery(v) => self.offset_every = v,
            M::Width(v) => self.width = v,
            M::Start(v) => self.start = v,
            M::End(v) => self.end = v,
            M::Millimetres(v) => self.set_millimetres(v),
            M::Decimals(v) => self.decimals = v,
            M::Plus(v) => self.plus = v,
            M::ShowLevels(v) => self.levels = v,
            M::Mark(v) => self.mark = v,
            M::Height(v) => self.height = v,
            M::MapColour(v) => self.map_colour = v,
            M::Legend(v) => self.legend = v,
            M::Csv(v) => self.csv = v,
            M::PickBoundary | M::Apply => {}
        }
    }

    /// Changes the display units; what is typed as a difference stays the
    /// same length.
    fn set_millimetres(&mut self, millimetres: bool) {
        if millimetres == self.millimetres {
            return;
        }
        self.millimetres = millimetres;
        let factor = if millimetres { 1000.0 } else { 0.001 };
        for field in [&mut self.shift, &mut self.tolerance, &mut self.tolerance_down, &mut self.step, &mut self.limits, &mut self.fill_limits, &mut self.contour_every, &mut self.contour_values] {
            *field = scaled(field, factor, ", ");
        }
    }

    /// Whether color limits are typed; they win over the step.
    fn listed(&self) -> bool {
        !list_parts(&self.limits).is_empty() || (!self.same_for_fill && !list_parts(&self.fill_limits).is_empty())
    }

    /// The command line the fields stand for.
    pub fn command_line(&self) -> Result<String, String> {
        let (Some(from), Some(to)) = (&self.from, &self.to) else {
            return Err(t!("Choose the two surfaces.").into_owned());
        };
        let mut line = NAME.to_string();
        let mut add = |key: &str, value: &str| {
            let value = value.trim();
            if !value.is_empty() {
                line.push_str(&format!(" {key} \"{value}\""));
            }
        };
        let yes = |v: bool| if v { "YES" } else { "NO" };
        add("FROM", from);
        add("TO", to);
        add("NAME", &self.name);
        if let Some(h) = self.boundary {
            add("BOUNDARY", &format!("{h:X}"));
        }
        // Lists may be typed with spaces between the numbers.
        let list = |v: &str| list_parts(v).join(",");
        // The command takes drawing units.
        let factor = if self.millimetres { 0.001 } else { 1.0 } / self.metres_per_unit;
        let difference = |v: &str| scaled(v, factor, ",");
        add("SHIFT", &difference(&self.shift));
        if self.same_both {
            add("TOLERANCE", &difference(&self.tolerance));
        } else if !(self.tolerance.trim().is_empty() && self.tolerance_down.trim().is_empty()) {
            let or_zero = |v: &str| if v.trim().is_empty() { "0".to_string() } else { difference(v) };
            add("TOLERANCE", &format!("{},{}", or_zero(&self.tolerance), or_zero(&self.tolerance_down)));
        }
        if self.stepped {
            if self.listed() {
                if self.same_for_fill {
                    add("LIMITS", &difference(&self.limits));
                } else {
                    add("CUTLIMITS", &difference(&self.limits));
                    add("FILLLIMITS", &difference(&self.fill_limits));
                }
            } else if self.step.trim().is_empty() {
                return Err(t!("Give the step or the color limits.").into_owned());
            } else {
                add("STEP", &difference(&self.step));
            }
        }
        if self.colors == Scheme::RedBlue {
            add("REDHIGH", yes(self.red_high));
        } else {
            add("COLORS", self.colors.keyword());
        }
        match (self.cut_plain, self.fill_plain) {
            (true, true) => add("UNCOLOURED", "BOTH"),
            (true, false) => add("UNCOLOURED", "CUT"),
            (false, true) => add("UNCOLOURED", "FILL"),
            (false, false) => {}
        }
        add("CONTOUREVERY", &difference(&self.contour_every));
        add("CONTOURS", &difference(&self.contour_values));
        match self.labels {
            Labels::None => {}
            Labels::Grid => {
                if self.grid.trim().is_empty() {
                    return Err(t!("Give the grid spacing.").into_owned());
                }
                add("GRID", &list(&self.grid));
                add("ROTATION", &self.rotation);
            }
            Labels::Alignment => {
                let Some(alignment) = &self.alignment else {
                    return Err(t!("Choose the alignment.").into_owned());
                };
                add("ALIGNMENT", alignment);
                add("CHAINAGE", &self.chainage);
                add("OFFSETS", &list(&self.offsets));
                add("OFFSETEVERY", &self.offset_every);
                add("WIDTH", &self.width);
                add("START", &self.start);
                add("END", &self.end);
            }
        }
        add("UNIT", if self.millimetres { "MM" } else { "M" });
        add("DECIMALS", &self.decimals);
        add("PLUS", yes(self.plus));
        add("LEVELS", yes(self.levels));
        add("MARK", self.mark.keyword());
        add("HEIGHT", &self.height);
        add("LABELCOLOUR", if self.map_colour { "MAP" } else { "LAYER" });
        add("LEGEND", yes(self.legend));
        add("CSV", &self.csv);
        Ok(line)
    }

    pub fn request(&self) -> Result<Request, String> {
        parse(&self.command_line()?)
    }
}

/// The items of a list typed with commas or spaces.
fn list_parts(text: &str) -> Vec<&str> {
    text.split([',', ' ']).filter(|p| !p.is_empty()).collect()
}

/// The numbers of `text` (with commas or spaces between them) times `factor`,
/// joined by `between`. Text that is not all numbers, or has nothing to
/// change, stays as typed for the command to judge.
fn scaled(text: &str, factor: f64, between: &str) -> String {
    let parts = list_parts(text);
    let numbers: Option<Vec<f64>> = parts.iter().map(|p| p.parse::<f64>().ok().filter(|v| v.is_finite())).collect();
    match numbers {
        // Twelve figures: 0.05 is 50, not 50.000000000000007.
        // A typed plus is kept: it says which side was meant.
        Some(numbers) if factor != 1.0 => numbers
            .iter()
            .zip(&parts)
            .map(|(v, typed)| format!("{}{}", if typed.starts_with('+') { "+" } else { "" }, format!("{:.11e}", v * factor).parse::<f64>().unwrap_or(v * factor)))
            .collect::<Vec<_>>()
            .join(between),
        _ => parts.join(between),
    }
}

fn msg(m: CutFillMsg) -> Message {
    Message::CutFillMap(m)
}

pub(super) fn scheme_name(scheme: Scheme) -> std::borrow::Cow<'static, str> {
    match scheme {
        Scheme::RedBlue => t!("Red and blue"),
        Scheme::MountainDepth => t!("Mountain and depth"),
        Scheme::BlueYellow => t!("Blue and yellow (color-blind)"),
    }
}

fn mark_name(mark: Mark) -> std::borrow::Cow<'static, str> {
    match mark {
        Mark::Cross => t!("Cross"),
        Mark::Tick => t!("Tick"),
        Mark::Dot => t!("Dot"),
        Mark::None => t!("None"),
    }
}

pub fn view_window(state: &State, sizing: crate::ui::modal::ModalSizing) -> Element<'_, Message> {
    use CutFillMsg as M;
    let unit = if state.millimetres { "mm" } else { "m" };
    // A field typed in the display units says which.
    let difference = |name: &'static str, placeholder: &str, value: &str, on: fn(String) -> CutFillMsg| {
        let name = t!(name);
        let name = match name.strip_suffix(')') {
            Some(open) => format!("{open}, {unit})"),
            None => format!("{name} ({unit})"),
        };
        row![text(name).size(12).width(130), field(placeholder, value, on)].spacing(8).align_y(iced::Center)
    };
    // A color field, greyed out while the colors fade.
    let color = |name: &'static str, placeholder: &str, value: &str, on: fn(String) -> CutFillMsg| {
        let input = text_input(placeholder, value).on_input_maybe(state.stepped.then_some(move |v| msg(on(v)))).padding([4, 8]).size(12).width(220);
        row![text(format!("{} ({unit})", t!(name))).size(12).width(130), input].spacing(8).align_y(iced::Center)
    };
    // The tolerance down opens only when it is its own.
    let tolerance_down = {
        let input = text_input("", &state.tolerance_down).on_input_maybe((!state.same_both).then_some(|v| msg(M::ToleranceDown(v)))).padding([4, 8]).size(12).width(220);
        row![text(format!("{} ({unit})", t!("Tolerance down"))).size(12).width(130), input].spacing(8).align_y(iced::Center)
    };
    // The fill limits open only when they are their own.
    let fill_limits = {
        let open = state.stepped && !state.same_for_fill;
        let input = text_input("", &state.fill_limits).on_input_maybe(open.then_some(|v| msg(M::FillLimits(v)))).padding([4, 8]).size(12).width(220);
        row![text(format!("{} ({unit})", t!("Fill limits"))).size(12).width(130), input].spacing(8).align_y(iced::Center)
    };
    let bands_note = match (state.stepped, state.listed() && !state.step.trim().is_empty()) {
        (false, _) => t!("The colors fade from zero to the largest difference."),
        (true, false) => t!("One color for each band, counted from zero. Give the step or the limits."),
        (true, true) => t!("The typed limits are used, not the step."),
    };
    // Greyed out text where the colors have no red to place.
    let red_is: Element<'_, Message> = if state.colors == Scheme::RedBlue {
        row![
            label("Red is"),
            form_radio(t!("Low (cut)"), false, Some(state.red_high), |v| msg(M::RedHigh(v))),
            form_radio(t!("High (fill)"), true, Some(state.red_high), |v| msg(M::RedHigh(v))),
        ]
        .spacing(8)
        .align_y(iced::Center)
        .into()
    } else {
        let low = if state.red_high { t!("High (fill)") } else { t!("Low (cut)") };
        row![text(t!("Red is")).size(12).width(130).style(muted_style), text(low).size(11).style(muted_style)].spacing(8).align_y(iced::Center).into()
    };
    let units = row![
        label("Display units"),
        form_radio(t!("Metres"), false, Some(state.millimetres), |v| msg(M::Millimetres(v))),
        form_radio(t!("Millimetres"), true, Some(state.millimetres), |v| msg(M::Millimetres(v))),
        text(t!("Decimals")).size(12),
        field(if state.millimetres { "0" } else { "3" }, &state.decimals, M::Decimals).width(60),
    ]
    .spacing(8)
    .align_y(iced::Center);

    let mut left = column![
        row![label("From (initial)"), list(&state.from, &state.surfaces, M::From)].spacing(8).align_y(iced::Center),
        row![label("To (final)"), list(&state.to, &state.surfaces, M::To)].spacing(8).align_y(iced::Center),
        row![small("Swap", M::Swap)],
        note(t!("Positive means the final surface is above the initial one: fill.")),
        row![
            label("Boundary"),
            text(match state.boundary {
                Some(_) => t!("1 selected"),
                None => t!("The whole overlap"),
            })
            .size(12),
            small("Pick on screen", M::PickBoundary),
            small("Clear", M::ClearBoundary),
        ]
        .spacing(8)
        .align_y(iced::Center),
        line("Name", "", &state.name, M::Name),
        difference("Milling depth", "", &state.shift, M::Shift),
        row![
            label("Colors"),
            pick_list(Some(state.colors), Scheme::ALL.to_vec(), |s: &Scheme| scheme_name(*s).into_owned()).on_select(|s| msg(M::Colors(s))).text_size(12).width(220),
        ]
        .spacing(8)
        .align_y(iced::Center),
        difference("Tolerance up", "", &state.tolerance, M::Tolerance),
        tolerance_down,
        tick(state.same_both, "Same both ways", M::SameBoth),
        tick(state.stepped, "Stepped colors", M::Stepped),
        color("Step every", if state.millimetres { "100" } else { "0.1" }, &state.step, M::Step),
        color("Cut limits", if state.millimetres { "20, 50, 200" } else { "0.02, 0.05, 0.2" }, &state.limits, M::Limits),
        tick(state.same_for_fill, "Same for fill", M::SameForFill),
        fill_limits,
        note(t!("Any values will do, uneven ones too, for example 20, 50, 200.")),
        note(bands_note),
        row![label("Leave uncolored"), tick(state.cut_plain, "Cut side", M::CutPlain), tick(state.fill_plain, "Fill side", M::FillPlain)].spacing(8).align_y(iced::Center),
        red_is,
        difference("Contour every", "", &state.contour_every, M::ContourEvery),
        difference("Contours at", "", &state.contour_values, M::ContourValues),
        note(t!("The zero line is always drawn.")),
        tick(state.legend, "Legend with areas and volumes", M::Legend),
    ]
    .spacing(6);
    let _ = &mut left;

    let right = label_settings(state);

    let request = state.request();
    let mut page = column![units, row![left, right].spacing(24)].spacing(8);
    match (&state.said, &request) {
        (Some(Ok(done)), _) => page = page.push(text(done.clone()).size(11).width(Fill)),
        (Some(Err(e)), _) => page = page.push(text(e.clone()).size(11).style(text::danger).width(Fill)),
        (None, Err(missing)) => page = page.push(note(missing.clone().into())),
        _ => {}
    }
    page.push(
        row![
            dialog_button(t!("Close"), Message::CloseModal, false),
            dialog_button_styled_opt(
                t!("Apply"),
                crate::ui::style::form::on_enter_maybe(request.is_ok().then_some(msg(M::Apply))),
                button::primary
            ),
        ]
        .spacing(8)
        .align_y(iced::Center),
    )
    .padding(12)
    .width(sizing.width)
    .height(sizing.height)
    .into()
}

fn label<'a>(s: &'static str) -> iced::widget::Text<'a> {
    text(t!(s)).size(12).width(130)
}

fn field<'a>(placeholder: &str, value: &str, on: fn(String) -> CutFillMsg) -> iced::widget::TextInput<'a, Message> {
    text_input(placeholder, value).on_input(move |v| msg(on(v))).padding([4, 8]).size(12).width(220)
}

fn line<'a>(name: &'static str, placeholder: &str, value: &str, on: fn(String) -> CutFillMsg) -> Element<'a, Message> {
    row![label(name), field(placeholder, value, on)].spacing(8).align_y(iced::Center).into()
}

fn list<'a>(chosen: &Option<String>, names: &[String], on: fn(String) -> CutFillMsg) -> Element<'a, Message> {
    pick_list(chosen.clone(), names.to_vec(), |s: &String| s.clone()).on_select(move |s| msg(on(s))).text_size(12).width(220).into()
}

fn tick<'a>(on: bool, name: &'static str, make: fn(bool) -> CutFillMsg) -> Element<'a, Message> {
    checkbox(on).label(t!(name)).on_toggle(move |v| msg(make(v))).size(15).text_size(12).into()
}

fn small<'a>(name: &'static str, m: CutFillMsg) -> Element<'a, Message> {
    button(text(t!(name)).size(11)).on_press(msg(m)).padding([4, 10]).style(crate::ui::style::form::button_style(false)).into()
}

fn note<'a>(s: std::borrow::Cow<'static, str>) -> iced::widget::Text<'a> {
    text(s).size(11).style(muted_style).width(360)
}

/// The level labels: where they stand and how they look.
fn label_settings(state: &State) -> iced::widget::Column<'_, Message> {
    use CutFillMsg as M;
    let mut right = column![row![
        label("Labels"),
        form_radio(t!("None"), Labels::None, Some(state.labels), |v| msg(M::Labels(v))),
        form_radio(t!("East/North grid"), Labels::Grid, Some(state.labels), |v| msg(M::Labels(v))),
        form_radio(t!("Along an alignment"), Labels::Alignment, Some(state.labels), |v| msg(M::Labels(v))),
    ]
    .spacing(8)
    .align_y(iced::Center)]
    .spacing(6);
    match state.labels {
        Labels::None => {}
        Labels::Grid => {
            right = right.push(line("Spacing", "10 / 10, 5", &state.grid, M::Grid)).push(line("Rotation, degrees", "0", &state.rotation, M::Rotation));
        }
        Labels::Alignment => {
            right = right
                .push(row![label("Alignment"), list(&state.alignment, &state.alignments, M::Alignment)].spacing(8).align_y(iced::Center))
                .push(line("Chainage every", "", &state.chainage, M::Chainage))
                .push(line("Offsets", "-3.5, 0, 3.5", &state.offsets, M::Offsets))
                .push(line("Or offsets every", "", &state.offset_every, M::OffsetEvery))
                .push(line("Out to", "", &state.width, M::Width))
                .push(note(t!("Left offsets are negative.")))
                .push(line("From chainage", "", &state.start, M::Start))
                .push(line("To chainage", "", &state.end, M::End));
        }
    }
    if state.labels != Labels::None {
        right = right
            .push(line("Text height", "", &state.height, M::Height))
            .push(
                row![
                    label("Mark"),
                    pick_list(Some(state.mark), Mark::ALL.to_vec(), |m: &Mark| mark_name(*m).into_owned()).on_select(|m| msg(M::Mark(m))).text_size(12).width(220),
                ]
                .spacing(8)
                .align_y(iced::Center),
            )
            .push(tick(state.plus, "Plus sign for fill", M::Plus))
            .push(tick(state.levels, "Both levels as well", M::ShowLevels))
            .push(tick(state.map_colour, "Labels in the map's colors", M::MapColour))
            .push(note(t!("On a colored surface these take a darker or lighter shade of the band.")))
            .push(line("Table file (.csv)", "", &state.csv, M::Csv));
    }
    let said = |line: String| text(line).size(11).width(360);
    match &state.count {
        Some(Ok(n)) => {
            right = right.push(said(crate::tf!("{} labels.", n).into_owned()));
            if *n > MANY_LABELS {
                right = right.push(said(t!("That is a lot of labels; a wider spacing may read better.").into_owned()).style(text::warning));
            }
        }
        Some(Err(e)) => right = right.push(said(e.clone()).style(text::danger)),
        None => {}
    }
    right
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel() -> State {
        State { surfaces: vec!["Ground".into(), "Design".into()], alignments: vec!["Road".into()], ..State::default() }
    }

    #[test]
    fn the_fields_make_the_command_they_stand_for() {
        let mut s = panel();
        assert!(s.request().is_err());
        s.update(CutFillMsg::From("Ground".into()));
        s.update(CutFillMsg::To("Design".into()));
        let r = s.request().unwrap();
        assert_eq!((r.from.as_str(), r.to.as_str(), r.grid, r.road, r.cut_limits.len()), ("Ground", "Design", None, None, 0));
        s.update(CutFillMsg::Swap);
        assert_eq!(s.request().unwrap().from, "Design");
        s.update(CutFillMsg::Stepped(true));
        assert!(s.request().unwrap_err().contains("step or the color limits"));
        s.update(CutFillMsg::Step("0.1".into()));
        assert_eq!(s.request().unwrap().step, Some(0.1));
        // Typed limits win over the step, and fading uses neither.
        s.update(CutFillMsg::Limits("0.05 0.1".into()));
        let r = s.request().unwrap();
        assert_eq!((r.step, r.cut_limits.len()), (None, 2));
        s.update(CutFillMsg::Stepped(false));
        let r = s.request().unwrap();
        assert_eq!((r.step, r.cut_limits.len(), r.fill_limits.len(), s.limits.as_str()), (None, 0, 0, "0.05 0.1"));
        s.update(CutFillMsg::Stepped(true));
        s.update(CutFillMsg::Labels(Labels::Grid));
        assert!(s.request().is_err(), "no spacing yet");
        s.update(CutFillMsg::Grid("5, 10".into()));
        let r = s.request().unwrap();
        assert_eq!((r.cut_limits, r.fill_limits, r.grid), (vec![0.05, 0.1], vec![0.05, 0.1], Some((5.0, 10.0))));
        s.update(CutFillMsg::Labels(Labels::Alignment));
        s.update(CutFillMsg::Alignment("Road".into()));
        s.update(CutFillMsg::Chainage("20".into()));
        s.update(CutFillMsg::Offsets("-7, -3.5, 0".into()));
        let road = s.request().unwrap().road.unwrap();
        assert_eq!((road.alignment.as_str(), road.spacing), ("Road", 20.0));
        s.update(CutFillMsg::OffsetEvery("2".into()));
        assert!(s.request().is_err(), "a list and a spacing");
    }

    fn typed() -> State {
        let mut s = State { from: Some("Ground".into()), to: Some("Design".into()), ..panel() };
        for msg in [
            CutFillMsg::Stepped(true),
            CutFillMsg::Step("0.2".into()),
            CutFillMsg::Shift("0.05".into()),
            CutFillMsg::Tolerance("0.007".into()),
            CutFillMsg::Limits("0.05, 0.1 0.35".into()),
            CutFillMsg::FillLimits("1.001".into()),
            CutFillMsg::ContourEvery("0.1".into()),
            CutFillMsg::ContourValues("-0.3,0.3".into()),
            CutFillMsg::Labels(Labels::Grid),
            CutFillMsg::Grid("5".into()),
            CutFillMsg::Height("0.5".into()),
        ] {
            s.update(msg);
        }
        s
    }

    fn fields(s: &State) -> [&str; 8] {
        [&s.shift, &s.tolerance, &s.limits, &s.fill_limits, &s.contour_every, &s.contour_values, &s.grid, &s.height].map(String::as_str)
    }

    #[test]
    fn cut_and_fill_have_limits_of_their_own_and_may_be_left_uncolored() {
        let mut s = State { from: Some("Ground".into()), to: Some("Design".into()), ..panel() };
        for msg in [CutFillMsg::Millimetres(true), CutFillMsg::Stepped(true), CutFillMsg::Tolerance("20".into()), CutFillMsg::Limits("-200, -20".into())] {
            s.update(msg);
        }
        let r = s.request().unwrap();
        assert_eq!((r.cut_limits, r.fill_limits), (vec![0.2], vec![0.2]));
        s.update(CutFillMsg::SameForFill(false));
        let r = s.request().unwrap();
        assert_eq!((r.cut_limits, r.fill_limits), (vec![0.2], vec![]));
        s.update(CutFillMsg::Limits("+200".into()));
        assert!(s.request().unwrap_err().contains("Cut limits"));
        s.update(CutFillMsg::Limits("200".into()));
        s.update(CutFillMsg::FillLimits("-50".into()));
        assert!(s.request().unwrap_err().contains("Fill limits"));
        s.update(CutFillMsg::FillLimits("+50".into()));
        assert_eq!(s.request().unwrap().fill_limits, [0.05]);
        s.update(CutFillMsg::FillPlain(true));
        let r = s.request().unwrap();
        assert!(r.fill_plain && !r.cut_plain);
    }

    #[test]
    fn the_tolerance_has_one_value_or_one_up_and_one_down() {
        let mut s = State { from: Some("Ground".into()), to: Some("Design".into()), ..panel() };
        let of = |s: &State| s.request().map(|r| (r.tolerance_up, r.tolerance_down));
        s.update(CutFillMsg::Millimetres(true));
        s.update(CutFillMsg::Tolerance("10".into()));
        s.update(CutFillMsg::ToleranceDown("-20".into()));
        // Ticked, the one value counts both ways.
        assert_eq!(of(&s).unwrap(), (0.01, 0.01));
        s.update(CutFillMsg::SameBoth(false));
        assert_eq!(of(&s).unwrap(), (0.01, 0.02));
        s.update(CutFillMsg::Millimetres(false));
        assert_eq!((s.tolerance.as_str(), s.tolerance_down.as_str()), ("0.01", "-0.02"));
        s.update(CutFillMsg::Millimetres(true));
        assert_eq!((s.tolerance.as_str(), s.tolerance_down.as_str()), ("10", "-20"));
        s.update(CutFillMsg::Tolerance(String::new()));
        assert_eq!(of(&s).unwrap(), (0.0, 0.02));
        s.update(CutFillMsg::Tolerance("-10".into()));
        assert!(of(&s).unwrap_err().contains("tolerance up"));
    }

    #[test]
    fn another_choice_of_colors_leaves_red_is_out() {
        let mut s = State { from: Some("Ground".into()), to: Some("Design".into()), ..panel() };
        assert!(s.command_line().unwrap().contains("REDHIGH") && !s.command_line().unwrap().contains("COLORS"));
        for scheme in [Scheme::MountainDepth, Scheme::BlueYellow] {
            s.update(CutFillMsg::Colors(scheme));
            assert!(!s.command_line().unwrap().contains("REDHIGH"));
            assert_eq!(s.request().unwrap().colors, scheme);
        }
    }

    #[test]
    fn switching_the_display_units_converts_the_typed_differences() {
        let mut s = typed();
        let metres = s.request().unwrap();
        s.update(CutFillMsg::Millimetres(true));
        assert_eq!(fields(&s), ["50", "7", "50, 100, 350", "1001", "100", "-300, 300", "5", "0.5"]);
        assert_eq!(s.step, "200");
        // Choosing the same units again changes nothing.
        s.update(CutFillMsg::Millimetres(true));
        assert_eq!(s.shift, "50");
        // The command keeps drawing units: only UNIT differs.
        assert_eq!(s.request().unwrap(), Request { millimetres: true, ..metres });
        s.update(CutFillMsg::Millimetres(false));
        assert_eq!(fields(&s), ["0.05", "0.007", "0.05, 0.1, 0.35", "1.001", "0.1", "-0.3, 0.3", "5", "0.5"]);
    }

    #[test]
    fn a_difference_is_sent_in_the_units_of_the_drawing() {
        // A drawing in millimetres: 0.05 m and 50 mm are both 50 units.
        let mut s = typed();
        s.metres_per_unit = 0.001;
        for millimetres in [false, true] {
            s.update(CutFillMsg::Millimetres(millimetres));
            let r = s.request().unwrap();
            assert_eq!((r.shift, r.tolerance_down, r.cut_limits, r.contour_every), (50.0, 7.0, vec![50.0, 100.0, 350.0], Some(100.0)));
            assert_eq!((r.grid, r.height), (Some((5.0, 5.0)), Some(0.5)));
        }
        // What is not a number is left for the command to refuse.
        s.update(CutFillMsg::Shift("deep".into()));
        assert!(s.request().unwrap_err().contains("deep"));
    }
}
