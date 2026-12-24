// POWERDIM — give dimensions an ISO 286 fit: a hole or shaft tolerance zone
// (H7, g6 …) whose deviations are worked out from each dimension's own size,
// shown as the zone, the deviations, both, or the limit sizes; or a fit pair
// (H7/g6). Clear takes the fit off again.

use document::Handle;
use glam::DVec3;

use super::iso_fit::{Display, Zone};
use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, DimensionEditOperation, InputKind};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::{t, tf};

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/power_dimension.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "POWERDIM",
        label: "ISO Fit",
        icon: ICON,
        event: ModuleEvent::Command("POWERDIM".to_string()),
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
        // A fit pair names both zones; the dimension shows the pair.
        if let Some((hole, shaft)) = text.split_once('/') {
            let (hole, shaft) = (Zone::parse(hole)?, Zone::parse(shaft)?);
            return Some(Self::edit(
                std::mem::take(handles),
                DimensionEditOperation::NewText(format!("<>{hole}/{shaft}")),
            ));
        }
        let zone = Zone::parse(text)?;
        self.step = Step::Display(std::mem::take(handles), zone);
        Some(CmdResult::NeedPoint)
    }

    fn display(&mut self, display: Display) -> CmdResult {
        match std::mem::replace(&mut self.step, Step::Select) {
            Step::Display(handles, zone) => Self::edit(handles, DimensionEditOperation::Fit(zone, display)),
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

inventory::submit!(crate::command::CommandStart::new(
    &["POWERDIM"],
    || Box::new(PowerDimCommand::new("H7".to_string()))
));
