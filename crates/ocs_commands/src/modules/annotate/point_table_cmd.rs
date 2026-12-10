// ADDPOINTTABLE — a table of point coordinates: one row per COGO point,
// POINT object or polyline vertex of the selection (every COGO point and
// POINT of the drawing when nothing is selected), with the columns Point
// Number, Easting, Northing, Elevation and Description.
//
// Workflow:
//   1. Select objects (Enter: all points of the drawing)
//   2. Specify the table's insertion point
//
// ADDPARCELTABLE takes the same two steps over parcels: one row per parcel
// with its name, area, perimeter and the COGO point numbers at its corners.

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

    /// ADDPARCELTABLE: the selection is parcels.
    pub fn parcels(handles: Vec<Handle>) -> Self {
        Self { parcels: true, ..Self::with_selection(handles) }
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
            (true, true) => "ADDPARCELTABLE  Select parcels <all parcels>:".into(),
            (false, _) => format!("{}  Specify insertion point for the table:", self.name()),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.gathering || !pt.is_finite() {
            return CmdResult::NeedPoint;
        }
        let handles: Vec<String> = self.handles.iter().map(|h| format!("{:X}", h.value())).collect();
        CmdResult::Dispatch(format!(
            "{} {:?},{:?},{:?} {}",
            if self.parcels { "_PARCELTABLEPLACE" } else { "_POINTTABLEPLACE" },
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

inventory::submit!(crate::command::CommandRegistration { names: &["ADDPOINTTABLE", "ADDPARCELTABLE"] }); // PointTableCommand
