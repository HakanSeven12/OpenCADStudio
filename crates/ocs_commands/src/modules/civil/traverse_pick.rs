//! The picks the Traverse Editor and Traverse Adjustment step aside for: a
//! point (a COGO point gives its number, anywhere else its location) and
//! the polyline "Load from entity" reads.

use super::typed::{degrees, whole};
use crate::command::{CadCommand, CmdResult, InputKind};
use crate::modules::draw::draw::centerline::is_typed_point;
use document::{EntityType, Handle};
use glam::DVec3;

/// Hands a picked point back: `<target> <number>` or `<target> <x>,<y>`;
/// `<target>` alone, nothing was picked.
pub const POINT_PICKED: &str = "_TRAVERSE_POINT";
/// Hands the picked polyline (hex) back; alone, nothing was picked.
pub const POLYLINE_PICKED: &str = "_TRAVERSE_POLYLINE";

/// A COGO point's number.
pub fn cogo_number(entity: &EntityType) -> Option<u32> {
    match entity {
        EntityType::Extended(x) => match &x.data {
            document::entities::ExtendedEntityData::Civil(a) if a.dxf_name == "AECC_COGO_POINT" => a.cogo_point_number(),
            _ => None,
        },
        _ => None,
    }
}

/// "Select a point:" (an editor row, `target` = `row:<k>`) or "Pick a
/// location for the start point" (`target` = `start|end|closure`).
pub struct PointPick {
    pub target: String,
    pub prompt: String,
    picked: Option<Option<u32>>,
}

impl PointPick {
    pub fn new(target: impl Into<String>, prompt: impl Into<String>) -> Self {
        Self { target: target.into(), prompt: prompt.into(), picked: None }
    }

    fn back(&self, value: String) -> CmdResult {
        CmdResult::Dispatch(format!("{POINT_PICKED} {} {value}", self.target))
    }
}

impl CadCommand for PointPick {
    fn name(&self) -> &'static str {
        "TRAVERSEEDITOR"
    }

    fn prompt(&self) -> String {
        self.prompt.clone()
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_entity_pick(&mut self, _handle: Handle, pt: DVec3) -> CmdResult {
        match self.picked.take().flatten() {
            Some(n) => self.back(n.to_string()),
            None => self.on_point(pt),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.back(format!("{},{}", pt.x, pt.y))
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{POINT_PICKED} {}", self.target))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{POINT_PICKED} {}", self.target))
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for PointPick {
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(cogo_number(&entity));
    }
}

/// "Select a polyline:" of "Load from entity".
#[derive(Default)]
pub struct PolylinePick {
    picked: Option<bool>,
}

impl CadCommand for PolylinePick {
    fn name(&self) -> &'static str {
        "TRAVERSEEDITOR"
    }

    fn prompt(&self) -> String {
        crate::t!("Select a polyline:").into_owned()
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim();
        let coordinate = is_typed_point(typed);
        if typed.is_empty() || coordinate {
            return None;
        }
        Some(CmdResult::ReportError(format!("{}\n{}", crate::t!("*Invalid selection*"), crate::t!("Expects a point or Last"))))
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        match self.picked.take() {
            Some(true) => CmdResult::Dispatch(format!("{POLYLINE_PICKED} {:X}", handle.value())),
            _ => CmdResult::ReportError(crate::t!("Please select a polyline").into_owned()),
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::ReportError(crate::t!("Nothing Selected.").into_owned())
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch(POLYLINE_PICKED.into())
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(POLYLINE_PICKED.into())
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }
}

impl crate::command::PickInjection for PolylinePick {
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(matches!(entity, EntityType::LwPolyline(_)));
    }
}

/// Hands Renumber Points' number back: `<row> <number>`; `<row>` alone,
/// cancelled.
pub const RENUMBER_PICKED: &str = "_TRAVERSE_RENUMBER";

/// "First point number <n>:" of the row menu's Renumber Points (measured:
/// the default is the selected row's point number).
pub struct RenumberPrompt {
    pub row: usize,
    pub default: u32,
}

impl CadCommand for RenumberPrompt {
    fn name(&self) -> &'static str {
        "TRAVERSEEDITOR"
    }

    fn prompt(&self) -> String {
        format!("{} <{}>:", crate::t!("First point number"), self.default)
    }

    fn input_kind(&self) -> InputKind {
        InputKind::SingleToken
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        match whole(text).and_then(|n| u32::try_from(n).ok()) {
            Some(n) if n > 0 => Some(CmdResult::Dispatch(format!(
                "{RENUMBER_PICKED} {} {n}",
                self.row
            ))),
            _ => Some(CmdResult::ReportError(
                crate::t!("Requires a positive integer.").into_owned(),
            )),
        }
    }

    fn on_point(&mut self, _pt: DVec3) -> CmdResult {
        CmdResult::ReportError(crate::t!("Requires a positive integer.").into_owned())
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{RENUMBER_PICKED} {} {}", self.row, self.default))
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{RENUMBER_PICKED} {}", self.row))
    }
}

/// Hands a direction back: `<target> <degrees>` (math, from east
/// counterclockwise); `<target>` alone, nothing was picked.
pub const DIRECTION_PICKED: &str = "_TRAVERSE_DIRECTION";

/// "Pick a direction:" of the adjustment window's observed and closure
/// direction: an angle typed in degrees, or two points.
pub struct DirectionPick {
    pub target: String,
    first: Option<DVec3>,
}

impl DirectionPick {
    pub fn new(target: impl Into<String>) -> Self {
        Self { target: target.into(), first: None }
    }

    fn back(&self, degrees: Option<f64>) -> CmdResult {
        match degrees {
            Some(d) => CmdResult::Dispatch(format!("{DIRECTION_PICKED} {} {d}", self.target)),
            None => CmdResult::Dispatch(format!("{DIRECTION_PICKED} {}", self.target)),
        }
    }
}

impl CadCommand for DirectionPick {
    fn name(&self) -> &'static str {
        "TRAVERSEADJUSTMENT"
    }

    fn prompt(&self) -> String {
        match self.first {
            None => crate::t!("Pick a direction:").into_owned(),
            Some(_) => crate::t!("Specify second point:").into_owned(),
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim();
        // A typed point first: with a decimal comma `10,20` also reads as
        // one number, and at a pick it is the point.
        let coordinate = is_typed_point(typed);
        if self.first.is_none() && !coordinate {
            if let Some(d) = degrees(typed) {
                return Some(self.back(Some(d)));
            }
        }
        if typed.is_empty() || coordinate {
            return None;
        }
        Some(CmdResult::ReportError(crate::t!("Requires valid numeric angle or second point.").into_owned()))
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.first.take() {
            None => {
                self.first = Some(pt);
                CmdResult::NeedPoint
            }
            Some(a) => self.back(Some((pt.y - a.y).atan2(pt.x - a.x).to_degrees())),
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        self.back(None)
    }

    fn on_escape(&mut self) -> CmdResult {
        self.back(None)
    }
}

#[cfg(test)]
mod typed_unit_tests {
    use super::*;

    fn dispatched(r: Option<CmdResult>) -> String {
        match r {
            Some(CmdResult::Dispatch(s)) => s,
            _ => panic!("nothing handed back"),
        }
    }

    #[test]
    fn a_renumber_takes_arithmetic_and_refuses_a_fraction() {
        let mut c = RenumberPrompt { row: 3, default: 1 };
        assert_eq!(
            dispatched(c.on_text_input("=2*3")),
            format!("{RENUMBER_PICKED} 3 6")
        );
        assert!(matches!(
            c.on_text_input("2.5"),
            Some(CmdResult::ReportError(_))
        ));
    }

    #[test]
    fn a_typed_direction_is_in_degrees_unless_it_names_a_unit() {
        let read = |text: &str| -> f64 {
            let s = dispatched(DirectionPick::new("obs").on_text_input(text));
            s.rsplit(' ').next().unwrap().parse().unwrap()
        };
        assert_eq!(read("=90/2"), 45.0);
        assert!((read("100g") - 90.0).abs() < 1e-9);
    }
}
