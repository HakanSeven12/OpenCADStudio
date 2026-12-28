//! The picks of the Align Point Cloud window: the same corner on a fixed
//! cloud and on the cloud to move, and where a scanner stood.

use glam::DVec3;

use crate::command::{CadCommand, CmdResult, InputKind, PointPickContext, ScenePlacement};
use crate::modules::draw::draw::centerline::is_typed_point;
use crate::modules::insert::pc_extract::{surface_hit, Clouds};
use crate::scene::WireModel;

/// The command that opens the window.
pub const NAME: &str = "POINTCLOUDALIGN";

/// Hands the picks back to the window: `fixed x y z`, `moving x y z`, or
/// `scanner <hex handle> x y z`.
pub const PICKED: &str = "_POINTCLOUDALIGN_PICKED";

/// Which cloud a pick is asked on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Fixed,
    Moving,
}

/// Picks one half of a pair, on the points of the clouds of its side.
pub struct AlignPick {
    side: Side,
    number: usize,
    clouds: Clouds,
    context: Option<PointPickContext>,
    /// What was picked so far, drawn while the next point is asked for.
    marks: Vec<WireModel>,
}

impl AlignPick {
    /// The pick of `side` for pair `number`, counted from 1.
    pub fn new(side: Side, number: usize, clouds: Clouds, marks: Vec<WireModel>) -> Self {
        Self { side, number, clouds, context: None, marks }
    }
}

fn picked(word: &str, p: DVec3) -> CmdResult {
    CmdResult::Dispatch(format!("{PICKED} {word} {} {} {}", p.x, p.y, p.z))
}

impl CadCommand for AlignPick {
    fn name(&self) -> &'static str {
        NAME
    }

    fn prompt(&self) -> String {
        match self.side {
            Side::Fixed => crate::tr!("cloud-align", "pick-fixed", number = self.number as i64),
            Side::Moving => crate::tr!("cloud-align", "pick-moving", number = self.number as i64),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let hit = self.context.as_ref().and_then(|context| surface_hit(&self.clouds, context, pt));
        match hit {
            Some((at, _)) => picked(if self.side == Side::Fixed { "fixed" } else { "moving" }, at),
            None => CmdResult::ReportError(crate::tr!("cloud-align", "no-point-there")),
        }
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

impl ScenePlacement for AlignPick {
    fn wants_point_pick_context(&self) -> bool {
        true
    }

    fn set_point_pick_context(&mut self, context: Option<PointPickContext>) {
        self.context = context;
    }
}

/// Asks where the scanner of a cloud stood: a point, on the cloud where one
/// is under the cursor, and the height of the scanner above it.
pub struct ScannerPick {
    /// The command that asks, and the one that takes the answer.
    name: &'static str,
    picked: &'static str,
    cloud: document::Handle,
    clouds: Clouds,
    context: Option<PointPickContext>,
    ground: Option<DVec3>,
}

impl ScannerPick {
    pub fn new(name: &'static str, picked: &'static str, cloud: document::Handle, clouds: Clouds) -> Self {
        Self { name, picked, cloud, clouds, context: None, ground: None }
    }
}

impl CadCommand for ScannerPick {
    fn name(&self) -> &'static str {
        self.name
    }

    fn prompt(&self) -> String {
        match self.ground {
            None => crate::tr!("cloud-align", "pick-scanner"),
            Some(_) => crate::tr!("cloud-align", "scanner-height"),
        }
    }

    fn input_kind(&self) -> InputKind {
        if self.ground.is_some() { InputKind::SingleToken } else { InputKind::Point }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        if self.ground.is_none() {
            let hit = self.context.as_ref().and_then(|context| surface_hit(&self.clouds, context, pt));
            self.ground = Some(hit.map_or(pt, |(at, _)| at));
        }
        CmdResult::NeedPoint
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let Some(ground) = self.ground else {
            // A typed place is the scanner itself, not a point under it.
            if !is_typed_point(text) || text.contains('@') {
                return None;
            }
            let (at, _) = crate::entities::coord_parse::parse_coord(text)?;
            return Some(self.done(at, 0.0));
        };
        Some(match crate::entities::common::parse_typed_length(text) {
            Some(height) => self.done(ground, height),
            None => CmdResult::ReportError("Requires numeric value.".to_string()),
        })
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.ground {
            Some(ground) => self.done(ground, 0.0),
            None => CmdResult::Cancel,
        }
    }

    fn scene_placement(&self) -> Option<&dyn ScenePlacement> {
        Some(self)
    }

    fn scene_placement_mut(&mut self) -> Option<&mut dyn ScenePlacement> {
        Some(self)
    }
}

impl ScannerPick {
    fn done(&self, ground: DVec3, height: f64) -> CmdResult {
        let at = ground + DVec3::Z * height;
        CmdResult::Dispatch(format!("{} scanner {:X} {} {} {}", self.picked, self.cloud.value(), at.x, at.y, at.z))
    }
}

impl ScenePlacement for ScannerPick {
    fn wants_point_pick_context(&self) -> bool {
        true
    }

    fn set_point_pick_context(&mut self, context: Option<PointPickContext>) {
        self.context = context;
    }
}
