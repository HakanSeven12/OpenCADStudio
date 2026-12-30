// POWERDIM — dimensions made and toleranced in one command. It is DIM (see
// `dim_cmd`) with what this file adds: the dimension shows before the object
// is picked, its line locks at even distances, and once placed it takes a
// fit, a tolerance, a prefix or a suffix.
//
// `PowerDimCommand` is its uPdate option: it gives selected dimensions an ISO
// 286 fit, a hole or shaft tolerance zone (H7, g6 …) whose deviations are
// worked out from each dimension's own size, shown as the zone, the
// deviations, both, or the limit sizes; or a fit pair (H7/g6). Clear takes
// the fit off again.

use document::entities::Dimension;
use document::{EntityType, Handle};
use glam::DVec3;

use super::iso_fit::{self, Display, Zone};
use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, DimensionEditOperation, InputKind};
use crate::{t, tf};

/// What every tool of POWERDIM's ribbon tab (`rtPowerDim` in the
/// customization file) starts with; the rest answers the running command.
pub const VERB: &str = "_POWERDIMTAB";

/// What a dimension's text says of its tolerance.
#[derive(Clone, Debug, PartialEq)]
pub enum Tolerance {
    /// Nothing but the measured value.
    None,
    /// The text the dimension had when it was picked.
    Kept(String),
    /// A zone (`H7`), its deviations worked out from the size.
    Fit(Zone, Display),
    /// A fit pair (`H7/g6`), written as it is.
    Pair(Zone, Zone),
    /// `±0.1`: the number as typed.
    Symmetric(String),
    /// `+0.2/-0.1`: the two numbers as typed, with their signs.
    Deviations(String, String),
}

impl Tolerance {
    /// Reads what is typed for a tolerance: `H7`, `H7/g6`, `±0.1` (also
    /// `+-0.1`, `+/-0.1`, `%%p0.1`) or `+0.2/-0.1`. `None` for anything else,
    /// a plain number included.
    pub fn parse(text: &str, display: Display) -> Option<Self> {
        let text = text.trim();
        let number = |typed: &str| typed.parse::<f64>().ok().filter(|value| value.is_finite());
        for sign in ["±", "+/-", "+-", "%%p", "%%P"] {
            if let Some(typed) = text.strip_prefix(sign) {
                let typed = typed.trim();
                return number(typed)
                    .filter(|value| *value > 0.0 && !typed.starts_with('+'))
                    .map(|_| Self::Symmetric(typed.to_string()));
            }
        }
        if let Some((first, second)) = text.split_once('/') {
            let (first, second) = (first.trim(), second.trim());
            if let (Some(hole), Some(shaft)) = (Zone::parse(first), Zone::parse(second)) {
                return Some(Self::Pair(hole, shaft));
            }
            if ![first, second].iter().any(|typed| typed.starts_with(['+', '-'])) {
                return None;
            }
            let (a, b) = (number(first)?, number(second)?);
            let signed = |typed: &str, value: f64| {
                if value == 0.0 {
                    "0".to_string()
                } else if value > 0.0 && !typed.starts_with('+') {
                    format!("+{typed}")
                } else {
                    typed.to_string()
                }
            };
            let (first, second) = (signed(first, a), signed(second, b));
            // The upper deviation stands on top, whichever was typed first.
            return Some(if a >= b {
                Self::Deviations(first, second)
            } else {
                Self::Deviations(second, first)
            });
        }
        Zone::parse(text).map(|zone| Self::Fit(zone, display))
    }
}

/// The text of a dimension: its value and tolerance between a prefix and a
/// suffix.
#[derive(Clone, Debug, PartialEq)]
pub struct PowerText {
    pub prefix: String,
    pub suffix: String,
    pub tolerance: Tolerance,
}

impl PowerText {
    pub fn new(tolerance: Tolerance) -> Self {
        Self { prefix: String::new(), suffix: String::new(), tolerance }
    }

    /// The text override of `dimension`: `Some(None)` where the measured
    /// value stands alone, `None` where the fit has no value for its size or
    /// it measures no length.
    pub fn override_of(&self, dimension: &Dimension) -> Option<Option<String>> {
        let value = match &self.tolerance {
            Tolerance::None => "<>".to_string(),
            Tolerance::Kept(text) => text.clone(),
            Tolerance::Pair(hole, shaft) => format!("<>{hole}/{shaft}"),
            Tolerance::Symmetric(value) => format!("<>%%p{value}"),
            Tolerance::Deviations(upper, lower) => format!("<>{{\\H0.7x;\\S{upper}^{lower};}}"),
            Tolerance::Fit(zone, display) => {
                let symbol = match dimension {
                    Dimension::Linear(_) | Dimension::Aligned(_) => "",
                    Dimension::Diameter(_) => "%%c",
                    Dimension::Radius(_) => "R",
                    _ => return None,
                };
                let text = iso_fit::dimension_text(zone, *display, dimension.measurement())?;
                // The limit sizes stand in for the value and its symbol.
                match display {
                    Display::Limits => format!("{symbol}{text}"),
                    _ => text,
                }
            }
        };
        let text = format!("{}{value}{}", self.prefix, self.suffix);
        Some((text != "<>").then_some(text))
    }
}

/// The axis, normal and dimension-line point of a linear or aligned
/// dimension.
pub fn spacing_axis(dimension: &Dimension) -> Option<([f64; 3], [f64; 3], [f64; 3])> {
    let array = |p: &document::types::Vector3| [p.x, p.y, p.z];
    match dimension {
        Dimension::Linear(d) => Some((
            [d.rotation.cos(), d.rotation.sin(), 0.0],
            array(&d.base.normal),
            array(&d.definition_point),
        )),
        Dimension::Aligned(d) => Some((
            array(&(d.second_point - d.first_point)),
            array(&d.base.normal),
            array(&d.definition_point),
        )),
        _ => None,
    }
}

/// Where a linear or aligned dimension's line lies.
#[derive(Clone, Copy, Debug)]
pub struct DimensionLine {
    axis: DVec3,
    perpendicular: DVec3,
    line: DVec3,
    ends: [DVec3; 2],
}

impl DimensionLine {
    pub fn of(dimension: &Dimension) -> Option<Self> {
        let (axis, normal, line) = spacing_axis(dimension)?;
        let (first, second) = match dimension {
            Dimension::Linear(d) => (d.first_point, d.second_point),
            Dimension::Aligned(d) => (d.first_point, d.second_point),
            _ => return None,
        };
        let point = |p: document::types::Vector3| DVec3::new(p.x, p.y, p.z);
        let axis = DVec3::from_array(axis).try_normalize()?;
        Some(Self {
            axis,
            perpendicular: DVec3::from_array(normal).cross(axis).try_normalize()?,
            line: DVec3::from_array(line),
            ends: [point(first), point(second)],
        })
    }

    /// How far the line has to move, across itself, to stand `step` (or a
    /// multiple of it) off what it measures, or in line with or one step off
    /// one of `others`; `None` where none of those is near.
    pub fn lock(&self, others: &[DimensionLine], step: f64) -> Option<f64> {
        if step.is_nan() || step <= 0.0 {
            return None;
        }
        let across = |p: DVec3| (p - self.line).dot(self.perpendicular);
        let along = |p: DVec3| (p - self.line).dot(self.axis);
        let span = |ends: [DVec3; 2]| {
            let (a, b) = (along(ends[0]), along(ends[1]));
            (a.min(b), a.max(b))
        };
        let mut offsets = Vec::new();
        // Off the nearer of the two points measured, outside them.
        let (a, b) = (across(self.ends[0]), across(self.ends[1]));
        if a.signum() == b.signum() {
            let near = if a.abs() < b.abs() { a } else { b };
            let steps = (near.abs() / step).round().max(1.0);
            offsets.push(near - near.signum() * steps * step);
        }
        let (low, high) = span(self.ends);
        let reach = (high - low).max(step * 5.0);
        for other in others {
            if other.axis.cross(self.axis).length() > 1.0e-9 {
                continue;
            }
            let (a, b) = span(other.ends);
            if a > high + reach || b < low - reach {
                continue;
            }
            let line = across(other.line);
            offsets.extend([line, line - step, line + step]);
        }
        offsets
            .into_iter()
            .min_by(|a, b| a.abs().total_cmp(&b.abs()))
            .filter(|offset| offset.abs() <= step * 0.3)
    }

    /// Whether `other` runs the same way.
    pub fn runs_along(&self, other: &DimensionLine) -> bool {
        self.axis.cross(other.axis).length() <= 1.0e-9
    }

    /// `point` moved by `offset` across the line.
    pub fn moved(&self, point: DVec3, offset: f64) -> DVec3 {
        point + self.perpendicular * offset
    }
}

/// The prompt a typed prefix or suffix answers.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Affix {
    Prefix,
    Suffix,
}

/// What POWERDIM adds to a running DIM.
pub struct Power {
    /// The distance the dimension line locks at: the drawing's DIMDLI.
    pub(super) step: f64,
    /// The lines of the dimensions already in the space.
    pub(super) lines: Vec<DimensionLine>,
    /// The object under the cursor at a prompt that picks one.
    pub(super) hover: Option<(Handle, EntityType, DVec3)>,
    /// The cursor the last preview was drawn for: a click there locks as the
    /// preview did, a typed point is taken as it is.
    pub(super) cursor: std::cell::Cell<Option<DVec3>>,
    /// The dimension being toleranced, and its text.
    pub(super) edited: Option<(Handle, PowerText)>,
    pub(super) display: Display,
    pub(super) affix: Option<Affix>,
    /// Enter was given: the prompt takes objects only.
    pub(super) select_only: bool,
    /// The Chamfer option: the chamfer's line, once it is picked.
    pub(super) chamfer: Option<Option<(Handle, DVec3, DVec3)>>,
}

impl Power {
    pub fn new(step: f64, lines: Vec<DimensionLine>) -> Self {
        Self {
            step,
            lines,
            hover: None,
            cursor: std::cell::Cell::new(None),
            edited: None,
            display: Display::Both,
            affix: None,
            select_only: false,
            chamfer: None,
        }
    }

    pub(super) fn prompt(&self) -> String {
        match (self.affix, &self.chamfer) {
            (Some(Affix::Prefix), _) => crate::tr!("power-dim", "prefix"),
            (Some(Affix::Suffix), _) => crate::tr!("power-dim", "suffix"),
            (_, Some(None)) => crate::tr!("power-dim", "chamfer-line"),
            (_, Some(Some(_))) => crate::tr!("power-dim", "chamfer-side"),
            _ if self.edited.is_some() => crate::tr!("power-dim", "tolerance"),
            _ if self.select_only => crate::tr!("power-dim", "select"),
            _ => crate::tr!("power-dim", "main"),
        }
    }

    pub(super) fn options(&self) -> Vec<CmdOption> {
        if self.affix.is_some() || self.chamfer.is_some() {
            return Vec::new();
        }
        if self.edited.is_some() {
            return vec![
                CmdOption::new("Zone", "ZONE"),
                CmdOption::new("Deviations", "DEVIATIONS"),
                CmdOption::new("Both", "BOTH"),
                CmdOption::new("Limits", "LIMITS"),
                CmdOption::new("Prefix", "PREFIX"),
                CmdOption::new("Suffix", "SUFFIX"),
                CmdOption::new("Clear", "CLEAR"),
            ];
        }
        if self.select_only {
            return Vec::new();
        }
        vec![
            CmdOption::new("Angular", "ANGULAR"),
            CmdOption::new("Baseline", "BASELINE"),
            CmdOption::new("Chain", "CHAIN"),
            CmdOption::new("cHamfer", "CHAMFER"),
            CmdOption::new("Ordinate", "ORDINATE"),
            CmdOption::new("aliGn", "ALIGN"),
            CmdOption::new("Distribute", "DISTRIBUTE"),
            CmdOption::new("Layer", "LAYER"),
            CmdOption::new("uPdate", "UPDATE"),
            CmdOption::new("Undo", "UNDO"),
        ]
    }

    /// A dimension was picked: its text is what is changed next.
    pub(super) fn edit(&mut self, handle: Handle, dimension: &Dimension) {
        let base = dimension.base();
        let text = base.user_text.clone().filter(|text| !text.is_empty());
        let tolerance = text.map_or(Tolerance::None, Tolerance::Kept);
        self.edited = Some((handle, PowerText::new(tolerance)));
    }

    /// The edited dimension's text as it now is, for the drawing.
    fn write(&self) -> Option<CmdResult> {
        let (handle, text) = self.edited.clone()?;
        Some(CmdResult::Edit(DocumentEdit::EditDimensions {
            handles: vec![handle],
            operation: DimensionEditOperation::Text(text),
        }))
    }

    /// The typed prefix or suffix.
    pub(super) fn take_affix(&mut self, typed: &str) -> Option<CmdResult> {
        let affix = self.affix.take()?;
        let (_, text) = self.edited.as_mut()?;
        match affix {
            Affix::Prefix => text.prefix = typed.to_string(),
            Affix::Suffix => text.suffix = typed.to_string(),
        }
        self.write()
    }

    /// What is typed while a dimension is being toleranced; `None` for what
    /// is no tolerance and none of its options.
    pub(super) fn take_tolerance(&mut self, typed: &str) -> Option<CmdResult> {
        let (_, text) = self.edited.as_mut()?;
        if let Some(tolerance) = Tolerance::parse(typed, self.display) {
            text.tolerance = tolerance;
            return self.write();
        }
        let display = match typed.trim().trim_start_matches(['_', '.']).to_ascii_uppercase().as_str() {
            "Z" | "ZONE" => Display::Zone,
            "D" | "DEVIATIONS" => Display::Deviations,
            "B" | "BOTH" => Display::Both,
            "L" | "LIMITS" => Display::Limits,
            "P" | "PREFIX" => {
                self.affix = Some(Affix::Prefix);
                return Some(CmdResult::NeedPoint);
            }
            "S" | "SUFFIX" => {
                self.affix = Some(Affix::Suffix);
                return Some(CmdResult::NeedPoint);
            }
            "C" | "CLEAR" => {
                *text = PowerText::new(Tolerance::None);
                return self.write();
            }
            _ => return None,
        };
        // How zones show, for this dimension and the next ones.
        self.display = display;
        match &mut text.tolerance {
            Tolerance::Fit(_, shown) => {
                *shown = display;
                self.write()
            }
            _ => Some(CmdResult::NeedPoint),
        }
    }
}

enum Step {
    Select,
    Fit(Vec<Handle>),
    Display(Vec<Handle>, Zone),
}

pub struct PowerDimCommand {
    step: Step,
    /// The zone Enter takes at the Fit prompt.
    default: String,
}

impl PowerDimCommand {
    pub fn new(default: String) -> Self {
        Self { step: Step::Select, default }
    }

    /// For the dimensions selected when POWERDIM started.
    pub fn for_dimensions(handles: Vec<Handle>, default: String) -> Self {
        Self { step: Step::Fit(handles), default }
    }

    fn edit(handles: Vec<Handle>, operation: DimensionEditOperation) -> CmdResult {
        CmdResult::Edit(DocumentEdit::EditDimensions { handles, operation })
    }

    fn fit(&mut self, text: &str) -> Option<CmdResult> {
        let Step::Fit(handles) = &mut self.step else {
            return None;
        };
        let text = if text.is_empty() { self.default.as_str() } else { text };
        if text.eq_ignore_ascii_case("C") || text.eq_ignore_ascii_case("CLEAR") {
            return Some(Self::edit(std::mem::take(handles), DimensionEditOperation::NewText(String::new())));
        }
        match Tolerance::parse(text, Display::Both)? {
            Tolerance::Fit(zone, _) => {
                self.step = Step::Display(std::mem::take(handles), zone);
                Some(CmdResult::NeedPoint)
            }
            other => Some(Self::edit(
                std::mem::take(handles),
                DimensionEditOperation::Text(PowerText::new(other)),
            )),
        }
    }

    fn display(&mut self, display: Display) -> CmdResult {
        match std::mem::replace(&mut self.step, Step::Select) {
            Step::Display(handles, zone) => Self::edit(handles, DimensionEditOperation::Text(PowerText::new(Tolerance::Fit(zone, display)))),
            _ => CmdResult::Cancel,
        }
    }
}

impl CadCommand for PowerDimCommand {
    fn name(&self) -> &'static str {
        "POWERDIM"
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Select => t!("POWERDIM  Select dimensions:").into_owned(),
            Step::Fit(_) => tf!("POWERDIM  Enter fit (H7, g6, H7/g6) or [Clear] <{}>:", self.default).into_owned(),
            Step::Display(..) => t!("POWERDIM  Show [Zone/Deviations/Both/Limits] <Both>:").into_owned(),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Fit(_) => vec![CmdOption::new("Clear", "CLEAR")],
            Step::Display(..) => vec![
                CmdOption::new("Zone", "ZONE"),
                CmdOption::new("Deviations", "DEVIATIONS"),
                CmdOption::new("Both", "BOTH"),
                CmdOption::new("Limits", "LIMITS"),
            ],
            Step::Select => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Select => InputKind::Point,
            // A zone's case tells a hole from a shaft.
            Step::Fit(_) => InputKind::FreeText,
            Step::Display(..) => InputKind::SingleToken,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let value = text.trim();
        match self.step {
            Step::Select => None,
            Step::Fit(_) => self.fit(value),
            Step::Display(..) => match value.to_ascii_uppercase().as_str() {
                "Z" | "ZONE" => Some(self.display(Display::Zone)),
                "D" | "DEVIATIONS" => Some(self.display(Display::Deviations)),
                "B" | "BOTH" => Some(self.display(Display::Both)),
                "L" | "LIMITS" => Some(self.display(Display::Limits)),
                _ => None,
            },
        }
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Select => CmdResult::Cancel,
            Step::Fit(_) => self.fit("").unwrap_or(CmdResult::NeedPoint),
            Step::Display(..) => self.display(Display::Both),
        }
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for PowerDimCommand {
    fn is_selection_gathering(&self) -> bool {
        matches!(self.step, Step::Select)
    }
    fn gathers_until_enter(&self) -> bool {
        true
    }

    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if handles.is_empty() {
            return CmdResult::Cancel;
        }
        self.step = Step::Fit(handles);
        CmdResult::NeedPoint
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["POWERDIM"]
});

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_tolerances_are_told_from_other_input() {
        let parse = |text: &str| Tolerance::parse(text, Display::Both);
        let zone = |text: &str| Zone::parse(text).unwrap();
        assert_eq!(parse("H7"), Some(Tolerance::Fit(zone("H7"), Display::Both)));
        assert_eq!(parse("H7/g6"), Some(Tolerance::Pair(zone("H7"), zone("g6"))));
        for typed in ["±0.1", "+-0.1", "+/-0.1", "%%p0.1"] {
            assert_eq!(parse(typed), Some(Tolerance::Symmetric("0.1".into())), "{typed}");
        }
        let two = |a: &str, b: &str| Some(Tolerance::Deviations(a.into(), b.into()));
        assert_eq!(parse("+0.2/-0.1"), two("+0.2", "-0.1"));
        assert_eq!(parse("-0.1/+0.2"), two("+0.2", "-0.1"));
        assert_eq!(parse("0/-0.05"), two("0", "-0.05"));
        for typed in ["12", "1/2", "10,5", "@5<30", "+5", "A", "±x", ""] {
            assert_eq!(parse(typed), None, "{typed}");
        }
    }
}
