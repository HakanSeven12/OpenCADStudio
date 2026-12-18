//! The command line of the Grading Creation Tools: the criteria a grading
//! is made with, Create Grading's prompts (measured), Create Infill's,
//! Delete Grading's and the windows' picks in the drawing. What needs the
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
        "GRADINGEDITOR",
        "GRADINGELEVEDITOR",
        "GRADINGPROPERTIES",
    ]
});

/// The footprint picked: `<handle hex>`.
pub const GRADING_FEATURE: &str = "_GRADING_FEATURE";
/// Every answer given: `<footprint hex> <side x> <side y> <value> <cut>
/// <fill> <slope> <M|-> W | P <x0> <y0> <x1> <y1> | L <x0> <y0> <length>`
/// (slopes as run over rise; `M`: the criteria line is still to show).
pub const GRADING_CREATE: &str = "_GRADING_CREATE";
/// A point of Create Infill: `<x> <y>`.
pub const GRADING_INFILL: &str = "_GRADING_INFILL";
/// A point of Delete Grading: `<x> <y>`.
pub const GRADING_DELETE: &str = "_GRADING_DELETE";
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
    /// gives; `None` unless it is more than 0.
    pub fn read(text: &str, grade: bool) -> Option<f64> {
        let t = text.trim();
        let ratio = match grade {
            true => 100.0 / factor(t.trim_end_matches('%').trim())?,
            false => match t.split_once(':') {
                Some((run, rise)) => factor(run.trim())? / factor(rise.trim())?,
                None => factor(t)?,
            },
        };
        (ratio.is_finite() && ratio > 0.0).then_some(ratio)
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
    End,
    Length,
    Values,
}

/// Create Grading: "Select the feature:", the side, the range, then the
/// criteria's values not locked (measured prompts).
pub struct CreateGradingCommand {
    criteria: Criteria,
    /// The drawing's precision and unit mark ("1.000m").
    precision: usize,
    unit: &'static str,
    step: Step,
    footprint: u64,
    side: DVec3,
    start: DVec3,
    range: String,
    asks: Vec<Ask>,
    at: usize,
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
        CreateGradingCommand { criteria, precision, unit, step: Step::Feature, footprint: 0, side: DVec3::ZERO, start: DVec3::ZERO, range: String::new(), asks, at: 0 }
    }

    /// At "Select the grading side:" for the footprint the application
    /// checked.
    pub fn with_footprint(mut self, footprint: u64) -> Self {
        self.footprint = footprint;
        self.step = Step::Side;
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
    /// the grading, when every value is locked).
    fn ranged(&mut self, range: String) -> CmdResult {
        self.range = range;
        self.step = Step::Values;
        self.at = 0;
        match self.asks.is_empty() {
            true => self.done(true),
            false => CmdResult::ReportMessage(crate::tf!("Grading Criteria:  {}", self.criteria.name).into_owned()),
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
        CmdResult::Dispatch(format!(
            "{GRADING_CREATE} {:X} {} {} {} {} {} {} {} {}",
            self.footprint,
            self.side.x,
            self.side.y,
            c.value,
            c.cut.ratio,
            c.fill.ratio,
            c.slope.ratio,
            if message { "M" } else { "-" },
            self.range
        ))
    }

    fn invalid() -> CmdResult {
        CmdResult::ReportErrorAndMeasurement(crate::t!("*Invalid selection*").into_owned(), crate::t!("Expects a point or Last/FIlter").into_owned())
    }
}

impl CadCommand for CreateGradingCommand {
    fn name(&self) -> &'static str {
        "CREATEGRADING"
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Feature => crate::t!("Select the feature:").into_owned(),
            Step::Side => crate::t!("Select the grading side:").into_owned(),
            Step::Whole => crate::t!("Apply to entire length? [Yes/No] <Yes>:").into_owned(),
            Step::Start => crate::t!("Select the start point:").into_owned(),
            Step::End => crate::t!("Specify point or [Length]:").into_owned(),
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
            Step::End if coordinate => None,
            Step::End => match typed.as_str() {
                "L" | "LENGTH" => {
                    self.step = Step::Length;
                    Some(CmdResult::NeedPoint)
                }
                _ => Some(CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())),
            },
            Step::Length => match length(&typed).filter(|v| *v > 0.0) {
                Some(l) => Some(self.ranged(format!("L {} {} {l}", self.start.x, self.start.y))),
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
                        match Slope::read(&typed, grade) {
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
            Step::Side => {
                self.side = pt;
                self.step = Step::Whole;
                CmdResult::NeedPoint
            }
            Step::Start => {
                self.start = pt;
                self.step = Step::End;
                CmdResult::NeedPoint
            }
            Step::End => self.ranged(format!("P {} {} {} {}", self.start.x, self.start.y, pt.x, pt.y)),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            // Measured: Enter at "Select the feature:" asks again.
            Step::Feature => CmdResult::NeedPoint,
            Step::Whole => self.ranged("W".into()),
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

/// Delete Grading: "Select a point in the grading or [Site]:", each point
/// handed on.
#[derive(Default)]
pub struct GradingDeleteCommand;

impl CadCommand for GradingDeleteCommand {
    fn name(&self) -> &'static str {
        "DELETEGRADING"
    }

    fn prompt(&self) -> String {
        crate::t!("Select a point in the grading or [Site]:").into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        vec![CmdOption::new("Site", "S")]
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim().to_ascii_uppercase();
        match typed.as_str() {
            "" => None,
            "S" | "SITE" => Some(CmdResult::ReportError(crate::tf!("{}: not yet implemented.", crate::t!("Site")).into_owned())),
            _ if is_typed_point(&typed) => None,
            _ => Some(CmdResult::ReportError(crate::t!("Point or option keyword required.").into_owned())),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        CmdResult::Dispatch(format!("{GRADING_DELETE} {} {}", pt.x, pt.y))
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Done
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
            _ => crate::t!("Select a grading:"),
        }
        .into_owned()
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, handle: document::Handle, _pt: DVec3) -> CmdResult {
        CmdResult::Dispatch(format!("{GRADING_PICK} {} {:X}", self.what, handle.value()))
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{GRADING_PICK} {}", self.what))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{GRADING_PICK} {}", self.what))
    }
}
