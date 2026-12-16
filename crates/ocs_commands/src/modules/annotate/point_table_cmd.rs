// ADDPOINTTABLE — a table of point coordinates: one row per COGO point,
// POINT object or polyline vertex of the selection (every COGO point and
// POINT of the drawing when nothing is selected), with the columns Point
// Number, Easting, Northing, Elevation and Description.
//
// Workflow:
//   1. Select objects (Enter: all points of the drawing)
//   2. Specify the table's insertion point
//
// ADDPARCELTABLE's window takes its parcels picked here (handed back as
// `_PARCELTABLEPICKED h1,h2,…`) and its table's upper left corner
// (`_PARCELTABLEPLACE x,y,z`).

use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult};

pub struct PointTableCommand {
    handles: Vec<Handle>,
    gathering: bool,
    parcels: bool,
}

impl PointTableCommand {
    pub fn with_selection(handles: Vec<Handle>) -> Self {
        let gathering = handles.is_empty();
        Self { handles, gathering, parcels: false }
    }

    /// ADDPARCELTABLE's pick: the selection is parcels.
    pub fn parcels(handles: Vec<Handle>) -> Self {
        Self { parcels: true, ..Self::with_selection(handles) }
    }

    /// ADDPARCELTABLE's table corner.
    pub fn parcel_corner() -> Self {
        Self { handles: Vec::new(), gathering: false, parcels: true }
    }

    fn picked(&self) -> CmdResult {
        let handles: Vec<String> = self.handles.iter().map(|h| format!("{:X}", h.value())).collect();
        CmdResult::Dispatch(format!("_PARCELTABLEPICKED {}", handles.join(",")))
    }
}

impl CadCommand for PointTableCommand {
    fn name(&self) -> &'static str {
        if self.parcels {
            "ADDPARCELTABLE"
        } else {
            "ADDPOINTTABLE"
        }
    }

    fn prompt(&self) -> String {
        match (self.gathering, self.parcels) {
            (true, false) => "ADDPOINTTABLE  Select points or polylines <all points>:".into(),
            (true, true) => "ADDPARCELTABLE  Select parcels:".into(),
            (false, true) => "ADDPARCELTABLE  Select upper left corner:".into(),
            (false, false) => "ADDPOINTTABLE  Specify insertion point for the table:".into(),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.gathering || !pt.is_finite() {
            return CmdResult::NeedPoint;
        }
        if self.parcels {
            return CmdResult::Dispatch(format!("_PARCELTABLEPLACE {:?},{:?},{:?}", pt.x, pt.y, pt.z));
        }
        let handles: Vec<String> = self.handles.iter().map(|h| format!("{:X}", h.value())).collect();
        CmdResult::Dispatch(format!("_POINTTABLEPLACE {:?},{:?},{:?} {}", pt.x, pt.y, pt.z, handles.join(",")))
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.gathering {
            if self.parcels {
                return self.picked();
            }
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
        if self.parcels {
            return self.picked();
        }
        CmdResult::NeedPoint
    }
}

inventory::submit!(crate::command::CommandRegistration { names: &["ADDPOINTTABLE", "ADDPARCELTABLE"] }); // PointTableCommand
