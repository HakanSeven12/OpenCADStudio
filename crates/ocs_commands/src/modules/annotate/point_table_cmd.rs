// ADDPOINTTABLE — a table of point coordinates: one row per COGO point,
// POINT object or polyline vertex of the selection (every COGO point and
// POINT of the drawing when nothing is selected), with the columns Point
// Number, Easting, Northing, Elevation and Description.
//
// Workflow:
//   1. Select objects (Enter: all points of the drawing)
//   2. Specify the table's insertion point

use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult};

pub struct PointTableCommand {
    handles: Vec<Handle>,
    gathering: bool,
}

impl PointTableCommand {
    pub fn with_selection(handles: Vec<Handle>) -> Self {
        let gathering = handles.is_empty();
        Self { handles, gathering }
    }
}

impl CadCommand for PointTableCommand {
    fn name(&self) -> &'static str {
        "ADDPOINTTABLE"
    }

    fn prompt(&self) -> String {
        if self.gathering {
            "ADDPOINTTABLE  Select points or polylines <all points>:".into()
        } else {
            "ADDPOINTTABLE  Specify insertion point for the table:".into()
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.gathering || !pt.is_finite() {
            return CmdResult::NeedPoint;
        }
        let handles: Vec<String> = self.handles.iter().map(|h| format!("{:X}", h.value())).collect();
        CmdResult::Dispatch(format!(
            "_POINTTABLEPLACE {:?},{:?},{:?} {}",
            pt.x,
            pt.y,
            pt.z,
            handles.join(",")
        ))
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.gathering {
            self.gathering = false;
            return CmdResult::NeedPoint;
        }
        CmdResult::Cancel
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }
}

impl crate::command::SelectionGathering for PointTableCommand {
    fn is_selection_gathering(&self) -> bool {
        self.gathering
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        self.handles = handles;
        CmdResult::NeedPoint
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["ADDPOINTTABLE"] }); // PointTableCommand
