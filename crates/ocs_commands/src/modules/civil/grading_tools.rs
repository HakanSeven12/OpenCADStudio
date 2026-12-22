//! The command line of the Grading Creation Tools: the criteria a grading
//! is made with, Create Grading's prompts (measured; Copy Create Grading's
//! and Edit Grading's too), Create Infill's, Create Transition's, the
//! prompts for a point in a grading and the windows' picks in the drawing. What needs the
//! drawing (the footprint's check, the grading itself) is handed back to
//! the application with a dispatch line.

use super::typed::{factor, length};
use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::modules::draw::draw::centerline::is_typed_point;
use glam::DVec3;

inventory::submit!(crate::command::CommandRegistration {
    names: &[
        "CREATEGRADINGGROUP",
        "AECCCREATEGRADINGGROUP",
        "GRADINGTOOLS",
        "AECCGRADINGTOOLS",
        "CREATEGRADING",
        "AECCCREATEGRADING",
        "CREATEGRADINGINFILL",
        "AECCCREATEGRADINGINFILL",
        "DELETEGRADING",
        "AECCDELETEGRADING",
        "GRADINGVOLUMETOOLS",
        "AECCGRADINGVOLUMETOOLS",
        "EDITGRADING",
        "AECCEDITGRADING",
        "GRADINGEDITOR",
        "AECCGRADINGEDITOR",
        "GRADINGELEVEDITOR",
        "AECCGRADINGELEVEDITOR",
        "GRADINGPROPERTIES",
        "AECCGRADINGPROPS",
        "GRADINGGROUPPROPERTIES",
        "AECCGRADINGGROUPPROPS",
        "CHANGEGRADINGGROUP",
        "AECCCHANGEGRADINGGROUP",
        "AECCDELETEGRADINGS",
    ]
});

/// The footprint picked: `<handle hex>`.
pub const GRADING_FEATURE: &str = "_GRADING_FEATURE";
/// The side picked: `<footprint hex> <x> <y>`.
pub const GRADING_SIDE: &str = "_GRADING_SIDE";
/// A start (`S`) or end (`E`) point picked: `<S|E> <footprint hex> <side x>
/// <side y> <start station> <x> <y>`.
pub const GRADING_STATION: &str = "_GRADING_STATION";
/// Every answer given: `<footprint hex> <side x> <side y> <value> <cut>
/// <fill> <slope> <grades> <M|-> W | S <from> <to>` (slopes as run over
/// rise; grades: `1` where cut, fill, the one slope show as a grade; `M`:
/// the criteria line is still to show).
pub const GRADING_CREATE: &str = "_GRADING_CREATE";
/// Edit Grading's values: `<grading hex> <value> <cut> <fill> <slope> <grades>`.
pub const GRADING_EDIT: &str = "_GRADING_EDIT";
/// A point of Create Infill: `<x> <y>`.
pub const GRADING_INFILL: &str = "_GRADING_INFILL";
/// A point in a grading (see [`GradingAtCommand`]).
pub const GRADING_AT: &str = "_GRADING_AT";
/// Create Transition's answers (see [`GradingTransitionCommand`]).
pub const GRADING_TRANSITION: &str = "_GRADING_TRANSITION";
/// A window's pick in the drawing: `<what> [<handle hex>]` (no handle:
/// Enter or Esc, back to the window unchanged).
pub const GRADING_PICK: &str = "_GRADING_PICK";
/// A button of the Grading Creation Tools or Grading Volume Tools: `<id>`.
pub const GRADING_BUTTON: &str = "_GRADINGTOOLS_BUTTON";

/// What a criteria grades to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CriteriaTarget {
    Distance,
    Elevation,
    RelativeElevation,
    Surface,
}

impl CriteriaTarget {
    pub fn label(self) -> &'static str {
        match self {
            CriteriaTarget::Distance => "Distance",
            CriteriaTarget::Elevation => "Elevation",
            CriteriaTarget::RelativeElevation => "Relative Elevation",
            CriteriaTarget::Surface => "Surface",
        }
    }

    /// Cut and fill slopes (surface, elevation) or one slope.
    pub fn cut_fill(self) -> bool {
        matches!(self, CriteriaTarget::Surface | CriteriaTarget::Elevation)
    }
}

/// A slope projection: run over rise (2.00:1 is 2) shown as a slope or as
/// a grade, each with its lock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Slope {
    pub ratio: f64,
    pub grade: bool,
    pub format_locked: bool,
    pub value_locked: bool,
}

impl Slope {
    pub const BASIC: Slope = Slope { ratio: 2.0, grade: false, format_locked: false, value_locked: false };

    /// "Slope" or "Grade".
    pub fn format(self) -> &'static str {
        if self.grade { "Grade" } else { "Slope" }
    }

    /// As the criteria shows it: "2.00:1" or "50.00%".
    pub fn text(self) -> String {
        match self.grade {
            true => format!("{:.2}%", 100.0 / self.ratio),
            false => format!("{:.2}:1", self.ratio),
        }
    }

    /// The run over rise a typed slope ("2:1", "2") or grade ("50", "50%")
    /// gives; `None` unless it is more than 0 (other than 0 when `signed`:
    /// a down slope).
    pub fn read(text: &str, grade: bool, signed: bool) -> Option<f64> {
        let t = text.trim();
        let ratio = match grade {
            true => 100.0 / factor(t.trim_end_matches('%').trim())?,
            false => match t.split_once(':') {
                Some((run, rise)) => factor(run.trim())? / factor(rise.trim())?,
                None => factor(t)?,
            },
        };
        (ratio.is_finite() && (ratio > 0.0 || signed && ratio < 0.0)).then_some(ratio)
    }
}

/// How the corners where projections overlap inside a turn are solved.
pub const OVERLAPS: [&str; 3] = ["Use Average Slope", "Hold Grade as Minimum", "Hold Grade as Maximum"];

/// A grading criteria: what it grades to and how, each value with its
/// lock, and its information.
#[derive(Debug, Clone, PartialEq)]
pub struct Criteria {
    pub name: String,
    pub description: String,
    pub target: CriteriaTarget,
    /// The distance, elevation or relative elevation (drawing units).
    pub value: f64,
    pub value_locked: bool,
    /// The one slope of a distance or relative elevation.
    pub slope: Slope,
    pub cut: Slope,
    pub fill: Slope,
    /// Surface: the cut is searched first.
    pub cut_first: bool,
    pub search_locked: bool,
    /// An index of [`OVERLAPS`].
    pub overlap: usize,
    pub overlap_locked: bool,
    pub created_by: String,
    pub created: String,
    pub modified_by: String,
    pub modified: String,
    /// The drawing's criteria record it was read from.
    pub record: Option<u64>,
}

impl Criteria {
    /// A criteria of the built-in Basic Set (measured metric values).
    pub fn basic(name: &str, target: CriteriaTarget, value: f64) -> Self {
        Criteria {
            name: name.to_string(),
            description: String::new(),
            target,
            value,
            value_locked: false,
            slope: Slope::BASIC,
            cut: Slope::BASIC,
            fill: Slope::BASIC,
            cut_first: true,
            search_locked: false,
            overlap: 0,
            overlap_locked: false,
            created_by: String::new(),
            created: String::new(),
            modified_by: String::new(),
            modified: String::new(),
            record: None,
        }
    }

    /// The criteria set the drawing gets when it keeps none: Basic Set.
    pub fn basic_set() -> Vec<Criteria> {
        vec![
            Criteria::basic("Grade to Distance", CriteriaTarget::Distance, 1.0),
            Criteria::basic("Grade to Elevation", CriteriaTarget::Elevation, 0.0),
            Criteria::basic("Grade to Relative Elevation", CriteriaTarget::RelativeElevation, 1.0),
            Criteria::basic("Grade to Surface", CriteriaTarget::Surface, 0.0),
        ]
    }
}

/// Which slope a prompt asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Which {
    One,
    Cut,
    Fill,
}

/// One of the criteria's prompts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ask {
    Value,
    Format(Which),
    Slope(Which),
}

/// Where Create Grading stands.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Step {
    Feature,
    Side,
    Whole,
    Start,
    /// The station of the start point picked (`self.start`).
    StartStation,
    End,
    /// The station of the end point picked (`self.end`).
    EndStation,
    Length,
    Values,
}

/// What the prompts make: a grading, a copy of one (its values, no
/// prompts), or new values for grading `<handle>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Create,
    Copy,
    Edit(u64),
    /// Create Transition from the side on: values at a start point, then
    /// (`true` once the start's are given, the start not in a grading) at
    /// an end point.
    Points(bool),
}

/// A station as the prompts show it: "0+040.00m" (thousands with metres,
/// hundreds otherwise).
pub fn station_text(s: f64, unit: &str) -> String {
    let base: i64 = if unit == "m" { 1000 } else { 100 };
    let total = (s.abs() * 100.0).round() as i64;
    let sign = if s < 0.0 && total > 0 { "-" } else { "" };
    let width = if base == 1000 { 3 } else { 2 };
    format!("{sign}{}+{:0width$}.{:02}{unit}", total / (base * 100), (total % (base * 100)) / 100, total % 100)
}

/// A typed station: "40", "0+040" or "0+040.00m".
pub fn read_station(text: &str, unit: &str) -> Option<f64> {
    let t = text.trim().trim_end_matches(unit).trim();
    // The typed text and its unit come upper-cased.
    let base = if unit.eq_ignore_ascii_case("m") { 1000.0 } else { 100.0 };
    let v = match t.split_once('+') {
        Some((a, b)) => factor(a.trim())? * base + factor(b.trim())?,
        None => factor(t)?,
    };
    v.is_finite().then_some(v)
}

/// Create Grading: "Select the feature:", the side, the range, then the
/// criteria's values not locked (measured prompts); also Copy Create
/// Grading (no values asked) and Edit Grading (only the values).
pub struct CreateGradingCommand {
    criteria: Criteria,
    /// The drawing's precision and unit mark ("1.000m").
    precision: usize,
    unit: &'static str,
    mode: Mode,
    step: Step,
    footprint: u64,
    side: DVec3,
    start: f64,
    end: f64,
    range: String,
    asks: Vec<Ask>,
    at: usize,
    /// Create Transition's end: a grading ends before the start, one
    /// starts after it (its Previous and Next options).
    previous: bool,
    following: bool,
}

impl CreateGradingCommand {
    /// At "Select the feature:".
    pub fn new(criteria: Criteria, precision: usize, unit: &'static str) -> Self {
        let t = criteria.target;
        let mut asks = Vec::new();
        if t != CriteriaTarget::Surface && !criteria.value_locked {
            asks.push(Ask::Value);
        }
        let slopes: &[(Which, Slope)] = match t.cut_fill() {
            true => &[(Which::Cut, criteria.cut), (Which::Fill, criteria.fill)],
            false => &[(Which::One, criteria.slope)],
        };
        for (which, s) in slopes {
            if !s.format_locked {
                asks.push(Ask::Format(*which));
            }
            if !s.value_locked {
                asks.push(Ask::Slope(*which));
            }
        }
        CreateGradingCommand { criteria, precision, unit, mode: Mode::Create, step: Step::Feature, footprint: 0, side: DVec3::ZERO, start: 0.0, end: 0.0, range: String::new(), asks, at: 0, previous: false, following: false }
    }

    /// Copy Create Grading: `criteria` holds the source's values, none is asked.
    pub fn copying(mut self) -> Self {
        self.mode = Mode::Copy;
        self.asks.clear();
        self
    }

    /// Edit Grading of grading `grading`, `criteria` holding its values:
    /// at its first value.
    pub fn editing(mut self, grading: u64) -> Self {
        self.mode = Mode::Edit(grading);
        self.step = Step::Values;
        self
    }

    /// At "Select the grading side:" for the footprint the application
    /// checked.
    pub fn with_footprint(mut self, footprint: u64) -> Self {
        self.footprint = footprint;
        self.step = Step::Side;
        self
    }

    /// The side picked at `side`; `graded`: a grading runs on it already, so
    /// the range is asked at once (measured: no "Apply to entire length?").
    pub fn at_side(mut self, side: DVec3, graded: bool) -> Self {
        self.side = side;
        self.step = if graded { Step::Start } else { Step::Whole };
        self
    }

    /// The start point picked at `station`: "Station <…>:".
    pub fn at_start(mut self, station: f64) -> Self {
        self.start = station;
        self.step = Step::StartStation;
        self
    }

    /// Create Transition's prompts from the side on.
    pub fn transition(mut self) -> Self {
        self.mode = Mode::Points(false);
        self
    }

    /// Create Transition past its start (its end's prompts), with the
    /// gradings before and after the start.
    pub fn ended(mut self, start: f64, previous: bool, following: bool) -> Self {
        self.mode = Mode::Points(true);
        self.start = start;
        (self.previous, self.following) = (previous, following);
        self
    }

    /// At "Select the end point or [...]:".
    pub fn at_end_point(mut self) -> Self {
        self.step = Step::End;
        self
    }

    /// Create Transition's end options: Criteria, Next and Previous when a
    /// grading starts after the start and one ends before it, Both with
    /// both, Length (measured).
    fn end_options(&self) -> Vec<(&'static str, &'static str)> {
        let mut o = vec![("Criteria", "C")];
        if self.following {
            o.push(("Next", "N"));
        }
        if self.previous {
            o.push(("Previous", "P"));
        }
        if self.previous && self.following {
            o.push(("Both", "B"));
        }
        o.push(("Length", "L"));
        o
    }

    /// The end point picked at `station`, after the start at `start`.
    pub fn at_end(mut self, start: f64, station: f64) -> Self {
        self.start = start;
        self.end = station;
        self.step = Step::EndStation;
        self
    }

    fn length_text(&self, v: f64) -> String {
        format!("{v:.prec$}{}", self.unit, prec = self.precision)
    }

    fn slope_mut(&mut self, which: Which) -> &mut Slope {
        match which {
            Which::One => &mut self.criteria.slope,
            Which::Cut => &mut self.criteria.cut,
            Which::Fill => &mut self.criteria.fill,
        }
    }

    fn slope_of(&self, which: Which) -> Slope {
        match which {
            Which::One => self.criteria.slope,
            Which::Cut => self.criteria.cut,
            Which::Fill => self.criteria.fill,
        }
    }

    /// The range is given: the criteria's line, then its first prompt (or
    /// the grading, when every value is locked or copied).
    fn ranged(&mut self, range: String) -> CmdResult {
        self.range = range;
        self.step = Step::Values;
        self.at = 0;
        match (self.asks.is_empty(), self.mode) {
            // Measured: Create Transition shows the criteria's line once, at the side.
            (false, Mode::Points(_)) => CmdResult::NeedPoint,
            (true, Mode::Copy) => self.done(false),
            (true, _) => self.done(true),
            (false, _) => CmdResult::ReportMessage(crate::tf!("Grading Criteria:  {}", self.criteria.name).into_owned()),
        }
    }

    /// The next prompt, or the grading after the last.
    fn next(&mut self) -> CmdResult {
        self.at += 1;
        match self.at < self.asks.len() {
            true => CmdResult::NeedPoint,
            false => self.done(false),
        }
    }

    fn done(&self, message: bool) -> CmdResult {
        let c = &self.criteria;
        let grades = format!("{}{}{}", u8::from(c.cut.grade), u8::from(c.fill.grade), u8::from(c.slope.grade));
        let values = format!("{} {} {} {} {grades}", c.value, c.cut.ratio, c.fill.ratio, c.slope.ratio);
        CmdResult::Dispatch(match self.mode {
            Mode::Edit(grading) => format!("{GRADING_EDIT} {grading:X} {values}"),
            _ => format!(
                "{GRADING_CREATE} {:X} {} {} {values} {} {}",
                self.footprint,
                self.side.x,
                self.side.y,
                if message { "M" } else { "-" },
                self.range
            ),
        })
    }

    /// The pick hands the footprint, side and the point to the
    /// application, which answers with the station.
    fn station_of(&self, which: &str, pt: DVec3) -> CmdResult {
        CmdResult::Dispatch(format!("{GRADING_STATION} {which} {:X} {} {} {} {} {}", self.footprint, self.side.x, self.side.y, self.start, pt.x, pt.y))
    }

    /// Create Transition's values after the start station (`P0
    /// <station>`; after the end station, `S <start> <end>`).
    fn transition_values(&mut self) -> CmdResult {
        self.ranged(format!("P0 {}", self.start))
    }

    fn invalid() -> CmdResult {
        CmdResult::ReportErrorAndMeasurement(crate::t!("*Invalid selection*").into_owned(), crate::t!("Expects a point or Last/FIlter").into_owned())
    }
}

impl CadCommand for CreateGradingCommand {
    fn name(&self) -> &'static str {
        match self.mode {
            Mode::Points(_) => "CREATEGRADINGTRANSITION",
            Mode::Create => "CREATEGRADING",
            Mode::Copy => "COPYCREATEGRADING",
            Mode::Edit(_) => "EDITGRADING",
        }
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Feature => crate::t!("Select the feature:").into_owned(),
            Step::Side => crate::t!("Select the grading side:").into_owned(),
            Step::Whole => crate::t!("Apply to entire length? [Yes/No] <Yes>:").into_owned(),
            Step::Start => crate::t!("Select the start point:").into_owned(),
            Step::StartStation => crate::tf!("Station <{}>:", station_text(self.start, self.unit)).into_owned(),
            Step::End if matches!(self.mode, Mode::Points(_)) => {
                let words: Vec<String> = self.end_options().iter().map(|o| crate::t!(o.0).into_owned()).collect();
                crate::tf!("Select the end point or [{}]:", words.join("/")).into_owned()
            }
            Step::End => crate::t!("Specify point or [Length]:").into_owned(),
            Step::EndStation => crate::tf!("Station <{}>:", station_text(self.end, self.unit)).into_owned(),
            Step::Length => crate::t!("Specify length:").into_owned(),
            Step::Values => match self.asks.get(self.at).copied() {
                Some(Ask::Value) => {
                    let v = self.length_text(self.criteria.value);
                    match self.criteria.target {
                        CriteriaTarget::Elevation => crate::tf!("Elevation <{}>:", v),
                        CriteriaTarget::RelativeElevation => crate::tf!("Relative Elevation <{}>:", v),
                        _ => crate::tf!("Specify distance <{}>:", v),
                    }
                    .into_owned()
                }
                Some(Ask::Format(which)) => {
                    let f = crate::t!(self.slope_of(which).format()).into_owned();
                    match which {
                        Which::One => crate::tf!("Format [Grade/Slope] <{}>:", f),
                        Which::Cut => crate::tf!("Cut Format [Grade/Slope] <{}>:", f),
                        Which::Fill => crate::tf!("Fill Format [Grade/Slope] <{}>:", f),
                    }
                    .into_owned()
                }
                Some(Ask::Slope(which)) => {
                    let s = self.slope_of(which);
                    let v = s.text();
                    match (which, s.grade) {
                        (Which::One, false) => crate::tf!("Slope <{}>:", v),
                        (Which::One, true) => crate::tf!("Grade <{}>:", v),
                        (Which::Cut, false) => crate::tf!("Cut Slope <{}>:", v),
                        (Which::Cut, true) => crate::tf!("Cut Grade <{}>:", v),
                        (Which::Fill, false) => crate::tf!("Fill Slope <{}>:", v),
                        (Which::Fill, true) => crate::tf!("Fill Grade <{}>:", v),
                    }
                    .into_owned()
                }
                None => String::new(),
            },
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        let o = |label: &str, key: &str| CmdOption::new(label, key);
        match self.step {
            Step::Whole => vec![o("Yes", "Y"), o("No", "N")],
            Step::End if matches!(self.mode, Mode::Points(_)) => self.end_options().iter().map(|x| o(x.0, x.1)).collect(),
            Step::End => vec![o("Length", "L")],
            Step::Values if matches!(self.asks.get(self.at), Some(Ask::Format(_))) => vec![o("Grade", "G"), o("Slope", "S")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        self.step == Step::Feature
    }

    /// The pick goes to the application, which checks it is a feature line.
    fn on_entity_pick(&mut self, handle: document::Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        CmdResult::Dispatch(format!("{GRADING_FEATURE} {:X}", handle.value()))
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim().to_ascii_uppercase();
        if typed.is_empty() {
            return None;
        }
        let coordinate = is_typed_point(&typed);
        match self.step {
            // A typed point picks the feature line through it (measured).
            Step::Feature if coordinate => Some(CmdResult::Dispatch(format!("{GRADING_FEATURE} @{typed}"))),
            Step::Feature => Some(Self::invalid()),
            Step::Side | Step::Start if coordinate => None,
            Step::Side | Step::Start => Some(CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())),
            Step::Whole => match typed.as_str() {
                "Y" | "YES" => Some(self.ranged("W".into())),
                "N" | "NO" => {
                    self.step = Step::Start;
                    Some(CmdResult::NeedPoint)
                }
                _ => Some(CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned())),
            },
            // A station typed in place of the one picked.
            Step::StartStation | Step::EndStation => match read_station(&typed, &self.unit.to_ascii_uppercase()) {
                Some(s) if self.step == Step::StartStation && matches!(self.mode, Mode::Points(_)) => {
                    self.start = s;
                    Some(self.transition_values())
                }
                Some(s) if self.step == Step::StartStation => {
                    self.start = s;
                    self.step = Step::End;
                    Some(CmdResult::NeedPoint)
                }
                Some(s) => Some(self.ranged(format!("S {} {s}", self.start))),
                None => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
            },
            Step::End if coordinate => None,
            Step::End => match typed.as_str() {
                "L" | "LENGTH" => {
                    self.step = Step::Length;
                    Some(CmdResult::NeedPoint)
                }
                // Measured: Previous runs the piece from the grading before
                // to the start, at once; Next and Both alike.
                "N" | "NEXT" | "P" | "PREVIOUS" | "B" | "BOTH" if matches!(self.mode, Mode::Points(_)) => {
                    let which = &typed[..1];
                    let offered = self.end_options().iter().any(|o| o.1 == which);
                    Some(match offered {
                        true => CmdResult::Dispatch(format!("{GRADING_TRANSITION} TO {which} {:X} {} {}", self.footprint, self.side.x, self.side.y)),
                        false => CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned()),
                    })
                }
                // Measured: Criteria opens Select a Grading Criteria; OK or
                // Cancel tells the criteria and asks the end again, the
                // end's values then the criteria's own prompts.
                "C" | "CRITERIA" if matches!(self.mode, Mode::Points(_)) => {
                    Some(CmdResult::Dispatch(format!("{GRADING_TRANSITION} CR {:X} {} {}", self.footprint, self.side.x, self.side.y)))
                }
                _ => Some(CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())),
            },
            Step::Length => match length(&typed).filter(|v| *v > 0.0) {
                Some(l) => Some(self.ranged(format!("S {} {}", self.start, self.start + l))),
                None => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
            },
            Step::Values => {
                let Some(ask) = self.asks.get(self.at).copied() else { return Some(CmdResult::NeedPoint) };
                match ask {
                    Ask::Value => {
                        let v = length(&typed).filter(|v| v.is_finite() && (self.criteria.target != CriteriaTarget::Distance || *v > 0.0));
                        match v {
                            Some(v) => {
                                self.criteria.value = v;
                                Some(self.next())
                            }
                            None => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
                        }
                    }
                    Ask::Format(which) => {
                        let grade = match typed.as_str() {
                            "G" | "GRADE" => true,
                            "S" | "SLOPE" => false,
                            _ => return Some(CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned())),
                        };
                        self.slope_mut(which).grade = grade;
                        Some(self.next())
                    }
                    Ask::Slope(which) => {
                        let grade = self.slope_of(which).grade;
                        // Measured: the one slope (to a distance or a
                        // relative elevation) takes a down slope too.
                        match Slope::read(&typed, grade, which == Which::One) {
                            Some(r) => {
                                self.slope_mut(which).ratio = r;
                                Some(self.next())
                            }
                            None => Some(CmdResult::ReportError(crate::t!("Invalid input").into_owned())),
                        }
                    }
                }
            }
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            // The application checks whether the side is graded already.
            Step::Side => CmdResult::Dispatch(format!("{GRADING_SIDE} {:X} {} {}", self.footprint, pt.x, pt.y)),
            Step::Start => self.station_of("S", pt),
            Step::End => self.station_of("E", pt),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            // Measured: Enter at "Select the feature:" asks again.
            Step::Feature => CmdResult::NeedPoint,
            Step::Whole => self.ranged("W".into()),
            // Enter takes the station picked.
            Step::StartStation if matches!(self.mode, Mode::Points(_)) => self.transition_values(),
            Step::StartStation => {
                self.step = Step::End;
                CmdResult::NeedPoint
            }
            Step::EndStation => self.ranged(format!("S {} {}", self.start, self.end)),
            // Enter takes the default.
            Step::Values => self.next(),
            _ => CmdResult::Cancel,
        }
    }
}

/// Create Infill: "Select an area to infill:", each point handed on.
#[derive(Default)]
pub struct GradingInfillCommand;

impl CadCommand for GradingInfillCommand {
    fn name(&self) -> &'static str {
        "CREATEGRADINGINFILL"
    }

    fn prompt(&self) -> String {
        crate::t!("Select an area to infill:").into_owned()
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        CmdResult::Dispatch(format!("{GRADING_INFILL} {} {}", pt.x, pt.y))
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Done
    }
}

/// What a point in a grading is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AtFor {
    Delete,
    Edit,
    Properties,
    Editor,
    ChangeGroup,
    Copy,
}

impl AtFor {
    pub fn key(self) -> &'static str {
        match self {
            AtFor::Delete => "delete",
            AtFor::Edit => "edit",
            AtFor::Properties => "props",
            AtFor::Editor => "editor",
            AtFor::ChangeGroup => "change",
            AtFor::Copy => "copy",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        [AtFor::Delete, AtFor::Edit, AtFor::Properties, AtFor::Editor, AtFor::ChangeGroup, AtFor::Copy].into_iter().find(|a| a.key() == key)
    }
}

/// "Select a point in the grading or [Site]:" (Delete Grading, Edit
/// Grading, Grading Properties, Grading Editor), "… or [Multiple]:"
/// (Change Grading Group) and "Select a point in the source grading:"
/// (Copy Create Grading); each answer handed on: `<for> <x> <y>`, `<for>
/// SITE`, `<for> END` (Multiple's Enter).
pub struct GradingAtCommand {
    what: AtFor,
    multiple: bool,
}

impl GradingAtCommand {
    pub fn new(what: AtFor) -> Self {
        GradingAtCommand { what, multiple: false }
    }

    /// Change Grading Group's Multiple: "Select a point in the grading:".
    pub fn multiple(mut self) -> Self {
        self.multiple = true;
        self
    }
}

impl CadCommand for GradingAtCommand {
    fn name(&self) -> &'static str {
        match self.what {
            AtFor::Delete => "DELETEGRADING",
            AtFor::Edit => "EDITGRADING",
            AtFor::Properties => "GRADINGPROPERTIES",
            AtFor::Editor => "GRADINGEDITOR",
            AtFor::ChangeGroup => "CHANGEGRADINGGROUP",
            AtFor::Copy => "COPYCREATEGRADING",
        }
    }

    fn prompt(&self) -> String {
        match (self.what, self.multiple) {
            (AtFor::ChangeGroup, true) => crate::t!("Select a point in the grading:"),
            (AtFor::ChangeGroup, false) => crate::t!("Select a point in the grading or [Multiple]:"),
            (AtFor::Copy, _) => crate::t!("Select a point in the source grading:"),
            _ => crate::t!("Select a point in the grading or [Site]:"),
        }
        .into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        match (self.what, self.multiple) {
            (AtFor::ChangeGroup, false) => vec![CmdOption::new("Multiple", "M")],
            (AtFor::ChangeGroup, true) | (AtFor::Copy, _) => Vec::new(),
            _ => vec![CmdOption::new("Site", "S")],
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim().to_ascii_uppercase();
        let site = !matches!(self.what, AtFor::ChangeGroup | AtFor::Copy);
        match typed.as_str() {
            "" => None,
            "S" | "SITE" if site => Some(CmdResult::Dispatch(format!("{GRADING_AT} {} SITE", self.what.key()))),
            "M" | "MULTIPLE" if self.what == AtFor::ChangeGroup && !self.multiple => {
                self.multiple = true;
                Some(CmdResult::NeedPoint)
            }
            _ if is_typed_point(&typed) => None,
            _ => Some(CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let multiple = if self.multiple { " M" } else { "" };
        CmdResult::Dispatch(format!("{GRADING_AT} {} {} {}{multiple}", self.what.key(), pt.x, pt.y))
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.multiple {
            true => CmdResult::Dispatch(format!("{GRADING_AT} {} END", self.what.key())),
            false => CmdResult::Done,
        }
    }
}

/// Create Transition: "Select the feature:", then "Select a location
/// between two gradings or [Points]:"; each answer handed on (`F <handle
/// hex | @typed point>`, `L <footprint hex> <x> <y>`).
pub struct GradingTransitionCommand {
    footprint: Option<u64>,
}

impl GradingTransitionCommand {
    pub fn new() -> Self {
        GradingTransitionCommand { footprint: None }
    }

    pub fn with_footprint(footprint: u64) -> Self {
        GradingTransitionCommand { footprint: Some(footprint) }
    }
}

impl Default for GradingTransitionCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl CadCommand for GradingTransitionCommand {
    fn name(&self) -> &'static str {
        "CREATEGRADINGTRANSITION"
    }

    fn prompt(&self) -> String {
        match self.footprint {
            None => crate::t!("Select the feature:"),
            Some(_) => crate::t!("Select a location between two gradings or [Points]:"),
        }
        .into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.footprint {
            None => Vec::new(),
            Some(_) => vec![CmdOption::new("Points", "P")],
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        self.footprint.is_none()
    }

    fn on_entity_pick(&mut self, handle: document::Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        CmdResult::Dispatch(format!("{GRADING_TRANSITION} F {:X}", handle.value()))
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim().to_ascii_uppercase();
        match (self.footprint, typed.as_str()) {
            (_, "") => None,
            (None, t) if is_typed_point(t) => Some(CmdResult::Dispatch(format!("{GRADING_TRANSITION} F @{t}"))),
            (None, _) => Some(CreateGradingCommand::invalid()),
            // Measured: the side, then a start and an end with their values.
            (Some(f), "P" | "POINTS") => Some(CmdResult::Dispatch(format!("{GRADING_TRANSITION} P {f:X}"))),
            (Some(_), t) if is_typed_point(t) => None,
            (Some(_), _) => Some(CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.footprint {
            Some(f) => CmdResult::Dispatch(format!("{GRADING_TRANSITION} L {f:X} {} {}", pt.x, pt.y)),
            None => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.footprint {
            // As Create Grading: Enter asks again.
            None => CmdResult::NeedPoint,
            Some(_) => CmdResult::Cancel,
        }
    }
}

/// A window's Pick from Drawing (`site`, `group` or `surface`): the pick
/// goes back to the window.
pub struct GradingPickCommand {
    what: &'static str,
}

impl GradingPickCommand {
    pub fn new(what: &'static str) -> Self {
        GradingPickCommand { what }
    }
}

impl CadCommand for GradingPickCommand {
    fn name(&self) -> &'static str {
        "GRADINGTOOLS"
    }

    fn prompt(&self) -> String {
        match self.what {
            "site" => crate::t!("Select object in site:"),
            "surface" => crate::t!("Select a surface:"),
            // Measured: Create Grading Group's surface style Pick from
            // Drawing.
            "surfstyle" => crate::t!("Select surface:"),
            // Measured: Volume Tools' Selection, a selection set.
            "features" => crate::t!("Select the Grading Features:"),
            // Measured: the Grading Elevation Editor's object.
            "elevations" => crate::t!("Select object:"),
            // Measured: a point in one of the group's gradings.
            "group" => crate::t!("Select a point in the group:"),
            // Measured: a style list's Pick from Drawing (Grading Properties).
            "cutstyle" | "fillstyle" => crate::t!("Select a Grading or [Site]:"),
            // Measured: the Grading Elevation Editor's Insert Elevation
            // Point and Relative to surface pick.
            "elevpoint" => crate::t!("Specify point:"),
            "relsurface" => crate::t!("Select Surface:"),
            _ => crate::t!("Select a grading:"),
        }
        .into_owned()
    }

    fn needs_entity_pick(&self) -> bool {
        !matches!(self.what, "group" | "cutstyle" | "fillstyle" | "elevpoint")
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.what {
            "cutstyle" | "fillstyle" => vec![CmdOption::new("Site", "S")],
            _ => Vec::new(),
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        match (self.what, text.trim().to_ascii_uppercase().as_str()) {
            ("cutstyle" | "fillstyle", "S" | "SITE") => Some(CmdResult::Dispatch(format!("{GRADING_PICK} {} SITE", self.what))),
            _ => None,
        }
    }

    fn on_entity_pick(&mut self, handle: document::Handle, pt: DVec3) -> CmdResult {
        // The elevation editor's line is the one nearest the pick (a
        // grading drawn over it is picked first).
        if self.what == "elevations" {
            return CmdResult::Dispatch(format!("{GRADING_PICK} elevations @ {} {}", pt.x, pt.y));
        }
        CmdResult::Dispatch(format!("{GRADING_PICK} {} {:X}", self.what, handle.value()))
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.what {
            "group" | "elevations" | "cutstyle" | "fillstyle" | "elevpoint" => CmdResult::Dispatch(format!("{GRADING_PICK} {} @ {} {}", self.what, pt.x, pt.y)),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{GRADING_PICK} {}", self.what))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{GRADING_PICK} {}", self.what))
    }
}
