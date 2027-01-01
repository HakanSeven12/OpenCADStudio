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

pub use crate::command::dimension_text::{spacing_axis, DimensionLine, PowerText, Tolerance};
use crate::command::iso_fit::{Display, Zone};
use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, DimensionEditOperation, InputKind};
use crate::{t, tf};

/// What every tool of POWERDIM's ribbon tab (`rtPowerDim` in the
/// customization file) starts with; the rest answers the running command.
pub const VERB: &str = "_POWERDIMTAB";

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
