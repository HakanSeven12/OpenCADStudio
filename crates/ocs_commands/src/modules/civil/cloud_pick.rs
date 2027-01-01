//! What Create Surface from Point Cloud takes its points from: a point
//! cloud, or the points of the drawing's clouds in a window, a polygon or
//! a closed polyline (measured prompts and messages).

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind};
use crate::modules::draw::draw::centerline::is_typed_point;
use document::entities::ExtendedEntityData;
use document::{EntityType, Handle};
use glam::DVec3;

/// Hands the pick back: `cloud <hex handle>`, or
/// `<Window|Polygon|Object> x1 y1 x2 y2 …` (the area's outline), after
/// `add` when it adds to the open window; alone, the command ends without a
/// surface; `back` (`back cancel`) returns to the window.
pub const CLOUD_AREA_PICKED: &str = "_PCSURFACE_AREA";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Cloud,
    Window,
    Polygon,
    Polyline,
}

/// "Select a point cloud or [Window/polyGon/polyLIne]:".
pub struct PointCloudAreaCommand {
    mode: Mode,
    points: Vec<DVec3>,
    /// The drawing's clouds and their placed plan extents (min x, min y,
    /// max x, max y): a pick inside one takes it.
    clouds: Vec<(Handle, [f64; 4])>,
    picked: Option<EntityType>,
    /// An open polyline was picked: the prompt asks for a closed one and
    /// every refusal repeats why (measured).
    not_closed: bool,
    /// Adding to the open window: a cloud (`true`) or an area.
    adding: Option<bool>,
    /// Picking a cloud for the point cloud list (`list <hex>` back).
    for_list: bool,
}

impl PointCloudAreaCommand {
    pub fn new(clouds: Vec<(Handle, [f64; 4])>) -> Self {
        PointCloudAreaCommand { mode: Mode::Cloud, points: Vec::new(), clouds, picked: None, not_closed: false, adding: None, for_list: false }
    }

    /// The window's add buttons: a cloud, or an area starting with a window
    /// (measured prompts).
    pub fn adding(clouds: Vec<(Handle, [f64; 4])>, cloud: bool) -> Self {
        let mode = if cloud { Mode::Cloud } else { Mode::Window };
        PointCloudAreaCommand { mode, adding: Some(cloud), ..Self::new(clouds) }
    }

    /// The point cloud list's pick in the drawing: "Select Point Cloud: ".
    pub fn for_list(clouds: Vec<(Handle, [f64; 4])>) -> Self {
        PointCloudAreaCommand { adding: Some(true), for_list: true, ..Self::new(clouds) }
    }

    fn prefix(&self) -> String {
        match self.adding {
            Some(_) => format!("{CLOUD_AREA_PICKED} add"),
            None => CLOUD_AREA_PICKED.to_string(),
        }
    }

    fn cloud(&self, handle: Handle) -> CmdResult {
        if self.for_list {
            return CmdResult::Dispatch(format!("{CLOUD_AREA_PICKED} list {:X}", handle.value()));
        }
        CmdResult::Dispatch(format!("{} cloud {:X}", self.prefix(), handle.value()))
    }

    fn outline(&self, kind: &str, points: &[[f64; 2]]) -> CmdResult {
        let mut s = format!("{} {kind}", self.prefix());
        for p in points {
            s.push_str(&format!(" {} {}", p[0], p[1]));
        }
        CmdResult::Dispatch(s)
    }

    /// Adding a cloud: no keywords, Enter offers the list.
    fn adds_cloud(&self) -> bool {
        self.adding == Some(true)
    }

    fn refuse(&self, why: String) -> CmdResult {
        match self.not_closed {
            true => CmdResult::ReportError(format!("{why}\n{}", crate::t!("The selected polyline is not closed."))),
            false => CmdResult::ReportError(why),
        }
    }

    /// The mode a keyword switches to from where the command stands.
    fn keyword(&self, typed: &str) -> Option<Mode> {
        let mode = match typed {
            "P" | "POINT" | "POINTCLOUD" => Mode::Cloud,
            "W" | "WINDOW" => Mode::Window,
            "G" | "POLYGON" => Mode::Polygon,
            "LI" | "POLYLINE" => Mode::Polyline,
            _ => return None,
        };
        // Offered only at a first prompt, never the one it already is.
        let first = self.points.is_empty() && !self.not_closed && !self.adds_cloud();
        (first && mode != self.mode).then_some(mode)
    }
}

fn is_cloud(entity: &EntityType) -> bool {
    matches!(entity, EntityType::Extended(x) if matches!(&x.data, ExtendedEntityData::PointCloudEx(_)))
}

fn is_polyline(entity: &EntityType) -> bool {
    matches!(entity, EntityType::LwPolyline(_) | EntityType::Polyline2D(_) | EntityType::Polyline3D(_))
}

impl CadCommand for PointCloudAreaCommand {
    fn name(&self) -> &'static str {
        "SURFACEFROMPOINTCLOUD"
    }

    fn prompt(&self) -> String {
        match (self.mode, self.points.len()) {
            (Mode::Cloud, _) if self.for_list => crate::t!("Select Point Cloud:"),
            (Mode::Cloud, _) if self.adds_cloud() => crate::t!("Select point cloud in drawing <or press Enter to select from list>:"),
            (Mode::Cloud, _) => crate::t!("Select a point cloud or [Window/polyGon/polyLIne]:"),
            (Mode::Window, 0) => crate::t!("Specify first corner point or [Point cloud/polyGon/polyLine]:"),
            (Mode::Window, _) => crate::t!("Specify other corner point:"),
            (Mode::Polygon, 0) => crate::t!("Specify first polygon point or [Point cloud/Window/polyLine]:"),
            (Mode::Polygon, 1 | 2) => crate::t!("Specify next polygon point or [Undo]:"),
            (Mode::Polygon, _) => crate::t!("Specify next polygon point or [Undo/Close]:"),
            (Mode::Polyline, _) if self.not_closed => crate::t!("Select a closed polyline:"),
            (Mode::Polyline, _) => crate::t!("Select closed polyline or [Point cloud/Window/polyGon]:"),
        }
        .into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        let o = |label: &str, key: &str| CmdOption::new(label, key);
        match (self.mode, self.points.len()) {
            (Mode::Cloud, _) if self.adds_cloud() => Vec::new(),
            (Mode::Cloud, _) => vec![o("Window", "W"), o("polyGon", "G"), o("polyLIne", "LI")],
            (Mode::Window, 0) => vec![o("Point cloud", "P"), o("polyGon", "G"), o("polyLine", "LI")],
            (Mode::Polygon, 0) => vec![o("Point cloud", "P"), o("Window", "W"), o("polyLine", "LI")],
            (Mode::Polygon, 1 | 2) => vec![o("Undo", "U")],
            (Mode::Polygon, _) => vec![o("Undo", "U"), o("Close", "C")],
            (Mode::Polyline, _) if self.not_closed => Vec::new(),
            (Mode::Polyline, _) => vec![o("Point cloud", "P"), o("Window", "W"), o("polyGon", "G")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn needs_entity_pick(&self) -> bool {
        matches!(self.mode, Mode::Cloud | Mode::Polyline)
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let typed = text.trim().to_ascii_uppercase().replace(' ', "");
        let coordinate = is_typed_point(text);
        if typed.is_empty() || coordinate {
            return None;
        }
        if let Some(mode) = self.keyword(&typed) {
            self.mode = mode;
            return Some(CmdResult::NeedPoint);
        }
        match (self.mode, typed.as_str()) {
            (Mode::Polygon, "U" | "UNDO") if !self.points.is_empty() => {
                self.points.pop();
                Some(CmdResult::NeedPoint)
            }
            (Mode::Polygon, "C" | "CLOSE") if self.points.len() >= 3 => Some(self.on_enter()),
            (Mode::Cloud, _) if self.adds_cloud() => Some(CmdResult::ReportError(format!("{}\n{}", crate::t!("*Invalid selection*"), crate::t!("Expects a point or Last")))),
            (Mode::Cloud, _) => Some(CmdResult::ReportError(format!("{}\n{}", crate::t!("*Invalid selection*"), crate::t!("Expects a point or Last/Window/polyGon")))),
            (Mode::Polyline, _) => Some(self.refuse(format!("{}\n{}", crate::t!("*Invalid selection*"), crate::t!("Expects a point or Last")))),
            _ => None,
        }
    }

    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        let picked = self.picked.take();
        match self.mode {
            Mode::Cloud => match picked {
                Some(e) if is_cloud(&e) => self.cloud(handle),
                Some(_) => CmdResult::ReportError(crate::t!("Selected entity must be of type: ACDBPOINTCLOUDEX").into_owned()),
                // Inside a cloud's extents the cloud is picked (measured).
                None => match self.clouds.iter().find(|(_, b)| (b[0]..=b[2]).contains(&pt.x) && (b[1]..=b[3]).contains(&pt.y)) {
                    Some((h, _)) => self.cloud(*h),
                    None => CmdResult::ReportError(crate::t!("Nothing selected.").into_owned()),
                },
            },
            _ => match picked {
                None => self.refuse(crate::t!("Nothing selected.").into_owned()),
                Some(e) => match crate::modules::civil::surface_pick::closed_outline(&e) {
                    Some(o) => self.outline("Object", &o),
                    None if is_polyline(&e) => {
                        self.not_closed = true;
                        CmdResult::ReportError(crate::t!("The selected polyline is not closed.").into_owned())
                    }
                    None => self.refuse(crate::t!("Selected entity must be of type: Polyline, Polyline (3D), Polyline (2D)").into_owned()),
                },
            },
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.mode {
            Mode::Cloud | Mode::Polyline => self.on_entity_pick(Handle::NULL, pt),
            Mode::Window => match self.points.first().copied() {
                None => {
                    self.points.push(pt);
                    CmdResult::NeedPoint
                }
                Some(a) => self.outline("Window", &[[a.x, a.y], [pt.x, a.y], [pt.x, pt.y], [a.x, pt.y]]),
            },
            Mode::Polygon => {
                self.points.push(pt);
                CmdResult::NeedPoint
            }
        }
    }

    /// Measured: Enter takes a polygon of three points or more; anywhere
    /// else it ends the command without a surface. Adding, it goes back to
    /// the window; a cloud's Enter takes the drawing's one cloud or opens
    /// the list of several.
    fn on_enter(&mut self) -> CmdResult {
        match self.mode {
            Mode::Polygon if self.points.len() >= 3 => self.outline("Polygon", &self.points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()),
            Mode::Cloud if self.for_list => CmdResult::Dispatch(format!("{CLOUD_AREA_PICKED} list")),
            Mode::Cloud if self.adds_cloud() && self.clouds.len() == 1 => self.cloud(self.clouds[0].0),
            Mode::Cloud if self.adds_cloud() => CmdResult::Dispatch(format!("{CLOUD_AREA_PICKED} list")),
            _ if self.adding.is_some() => CmdResult::Dispatch(format!("{CLOUD_AREA_PICKED} back")),
            _ => CmdResult::Done,
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        match self.adding {
            Some(_) if self.for_list => CmdResult::Dispatch(format!("{CLOUD_AREA_PICKED} list")),
            Some(_) => CmdResult::Dispatch(format!("{CLOUD_AREA_PICKED} back cancel")),
            None => CmdResult::Cancel,
        }
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for PointCloudAreaCommand {
    fn picks_rectangle_corner(&self) -> bool {
        matches!(self.mode, Mode::Window) && !self.points.is_empty()
    }
}

impl crate::command::PickInjection for PointCloudAreaCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.needs_entity_pick()
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

// Last takes the drawing's last object, held to what the prompt asks for.
impl crate::command::EntityPickOptions for PointCloudAreaCommand {
    fn entity_pick_accepts_last(&self) -> bool {
        true
    }
}
