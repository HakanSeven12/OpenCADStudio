//! The pick of a target: its centre on one cloud, then its known coordinates.

use document::Handle;
use glam::DVec3;

use crate::command::{CadCommand, CmdResult, PointPickContext, ScenePlacement};
use crate::modules::draw::draw::centerline::is_typed_point;
use crate::modules::insert::pc_extract::{surface_hit, Clouds};
use crate::scene::WireModel;

/// The command that opens the window.
pub const NAME: &str = "POINTCLOUDADJUST";

/// Hands a target back to the window: `<hex handle> x y z X Y Z`, where it
/// lies and where it belongs.
pub const PICKED: &str = "_POINTCLOUDADJUST_PICKED";

/// Asks for a target of one cloud.
pub struct TargetPick {
    cloud: Handle,
    name: String,
    clouds: Clouds,
    context: Option<PointPickContext>,
    at: Option<DVec3>,
    /// What the window shows in the drawing, kept while this asks.
    marks: Vec<WireModel>,
}

impl TargetPick {
    pub fn new(cloud: Handle, name: String, clouds: Clouds, marks: Vec<WireModel>) -> Self {
        Self { cloud, name, clouds, context: None, at: None, marks }
    }

    fn done(&self, at: DVec3, known: DVec3) -> CmdResult {
        let numbers = [at.x, at.y, at.z, known.x, known.y, known.z].map(|v| v.to_string()).join(" ");
        CmdResult::Dispatch(format!("{PICKED} {:X} {numbers}", self.cloud.value()))
    }
}

impl CadCommand for TargetPick {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        match self.at {
            None => crate::tr!("cloud-adjust", "pick-target", name = self.name.clone()),
            Some(_) => crate::tr!("cloud-adjust", "pick-known"),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if let Some(at) = self.at {
            return self.done(at, pt);
        }
        match self.context.as_ref().and_then(|context| surface_hit(&self.clouds, context, pt)) {
            Some((at, _)) => {
                self.at = Some(at);
                CmdResult::NeedPoint
            }
            None => CmdResult::ReportError(crate::tr!("cloud-align", "no-point-there")),
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if !is_typed_point(text) || text.contains('@') {
            return None;
        }
        let (typed, _) = crate::entities::coord_parse::parse_coord(text)?;
        Some(match self.at {
            Some(at) => self.done(at, typed),
            None => {
                self.at = Some(typed);
                CmdResult::NeedPoint
            }
        })
    }

    fn on_preview_wires(&mut self, _pt: DVec3) -> Vec<WireModel> {
        self.marks.clone()
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn scene_placement(&self) -> Option<&dyn ScenePlacement> {
        Some(self)
    }

    fn scene_placement_mut(&mut self) -> Option<&mut dyn ScenePlacement> {
        Some(self)
    }
}

impl ScenePlacement for TargetPick {
    fn wants_point_pick_context(&self) -> bool {
        // the known place is a point of the drawing, not of the cloud
        self.at.is_none()
    }

    fn set_point_pick_context(&mut self, context: Option<PointPickContext>) {
        self.context = context;
    }
}
