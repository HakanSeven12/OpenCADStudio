// Point tool — ribbon definition + interactive command.
//
// Command:  POINT (PO)
//   POINT commits one entity and exits. MULTIPOINT stays active.

use crate::t;
use document::types::Vector3;
use document::{EntityType, Point as CadPoint};

use crate::command::{CadCommand, CmdResult};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use glam::DVec3;
use crate::command::result::DocumentEdit;

#[allow(dead_code)]
pub fn tool() -> ToolDef {
    ToolDef {
        id: "POINT",
        label: "Point",
        icon: IconKind::Svg(include_bytes!("../../../../../../assets/icons/point.svg")),
        event: ModuleEvent::Command("POINT".to_string()),
    }
}

pub struct PointCommand {
    multiple: bool,
}

impl Default for PointCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl PointCommand {
    pub fn new() -> Self {
        Self { multiple: false }
    }

    pub fn multiple() -> Self {
        Self { multiple: true }
    }
}

impl CadCommand for PointCommand {
    fn name(&self) -> &'static str {
        if self.multiple {
            "MULTIPOINT"
        } else {
            "POINT"
        }
    }
    fn prompt(&self) -> String {
        crate::t!("POINT  Specify point:").into_owned()
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        if self.multiple {
            use crate::command::CmdOption;
            vec![CmdOption::enter(t!("Done").as_ref())]
        } else {
            Vec::new()
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let p = CadPoint {
            location: Vector3::new(pt.x, pt.y, pt.z),
            ..Default::default()
        };
        if self.multiple {
            CmdResult::Edit(DocumentEdit::CommitEntity(EntityType::Point(p)))
        } else {
            CmdResult::Edit(DocumentEdit::CommitAndExit(EntityType::Point(p)))
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_mouse_move(&mut self, _pt: DVec3) -> Option<WireModel> {
        None
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["POINT", "MULTIPOINT"]
}); // PointCommand
    // Point display style system variables + dialog.
inventory::submit!(crate::command::CommandRegistration {
    names: &["PDMODE", "PDSIZE", "DDPTYPE", "PTYPE"]
});
