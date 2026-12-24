//! KEYNOTE: the ribbon button of the Keynotes palette, and the step that
//! asks where a legend goes. The host does the rest
//! (`app::commands::keynotes`).

use glam::DVec3;

use crate::command::{CadCommand, CmdResult};
use crate::modules::{IconKind, ModuleEvent, ToolDef};

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../assets/icons/keynote.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "KEYNOTE",
        label: "Keynotes",
        icon: ICON,
        event: ModuleEvent::Command("KEYNOTE".to_string()),
    }
}

/// Asks for the upper left corner of a legend.
pub struct KeynoteLegendCommand;

impl CadCommand for KeynoteLegendCommand {
    fn name(&self) -> &'static str {
        "KEYNOTE"
    }

    fn prompt(&self) -> String {
        crate::t!("KEYNOTE  Specify insertion point for the legend:").into_owned()
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if !pt.is_finite() {
            return CmdResult::NeedPoint;
        }
        CmdResult::Dispatch(format!("KEYNOTE LEGENDAT {:?},{:?},{:?}", pt.x, pt.y, pt.z))
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["KEYNOTE"] });
