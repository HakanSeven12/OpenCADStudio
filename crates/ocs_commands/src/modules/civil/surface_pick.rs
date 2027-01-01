//! The crop area Create Cropped Surface steps aside for: a window, a
//! polygon or a closed polyline.

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, SelectionEntity};
use document::{EntityType, Handle};
use glam::DVec3;

/// Hands the crop area back to the Create Cropped Surface window:
/// `<Window|Polygon|Object> x1 y1 x2 y2 …` (the outline's vertices);
/// alone, the window comes back unchanged.
pub const CROP_AREA_PICKED: &str = "_CROPSURFACE_AREA";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Window,
    Polygon,
    Object,
}

/// "Select first corner or [Object/Polygon]:" of Create Cropped Surface.
pub struct CropAreaCommand {
    mode: Mode,
    points: Vec<DVec3>,
    /// The closed outlines picked with Object, and whether the point in the
    /// area is asked for (measured: "Select objects:", then the point).
    outlines: Vec<Vec<[f64; 2]>>,
    in_point: bool,
}

impl Default for CropAreaCommand {
    fn default() -> Self {
        CropAreaCommand { mode: Mode::Window, points: Vec::new(), outlines: Vec::new(), in_point: false }
    }
}

fn outline(kind: &str, points: &[[f64; 2]]) -> CmdResult {
    let mut s = format!("{CROP_AREA_PICKED} {kind}");
    for p in points {
        s.push_str(&format!(" {} {}", p[0], p[1]));
    }
    CmdResult::Dispatch(s)
}

/// The vertices of a closed polyline, `None` for anything else.
pub(crate) fn closed_outline(entity: &EntityType) -> Option<Vec<[f64; 2]>> {
    match entity {
        EntityType::LwPolyline(p) if p.is_closed && p.vertices.len() >= 3 => Some(p.vertices.iter().map(|v| [v.location.x, v.location.y]).collect()),
        EntityType::Polyline3D(p) if p.is_closed() && p.vertices.len() >= 3 => Some(p.vertices.iter().map(|v| [v.position.x, v.position.y]).collect()),
        EntityType::Polyline2D(p) if p.is_closed() && p.vertices.len() >= 3 => Some(p.vertices.iter().map(|v| [v.location.x, v.location.y]).collect()),
        _ => None,
    }
}

/// Whether `p` lies inside the outline (even-odd).
pub fn inside(o: &[[f64; 2]], p: [f64; 2]) -> bool {
    let mut c = false;
    for k in 0..o.len() {
        let (a, b) = (o[k], o[(k + 1) % o.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
            c = !c;
        }
    }
    c
}

impl CadCommand for CropAreaCommand {
    fn name(&self) -> &'static str {
        "CREATECROPSURFACE"
    }

    fn prompt(&self) -> String {
        match (self.mode, self.points.len()) {
            (Mode::Window, 0) => crate::t!("Select first corner or [Object/Polygon]:"),
            (Mode::Window, _) => crate::t!("Select the second corner:"),
            (Mode::Polygon, 0) => crate::t!("Specify first polygon point:"),
            (Mode::Polygon, _) => crate::t!("Specify next polygon point or [Undo]:"),
            (Mode::Object, _) if self.in_point => crate::t!("Select point in the area to crop:"),
            (Mode::Object, _) => crate::t!("Select objects:"),
        }
        .into_owned()
    }

    fn options(&self) -> Vec<CmdOption> {
        match (self.mode, self.points.len()) {
            (Mode::Window, 0) => vec![CmdOption::new("Object", "O"), CmdOption::new("Polygon", "P")],
            (Mode::Polygon, 1..) => vec![CmdOption::new("Undo", "U")],
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        InputKind::Point
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.mode == Mode::Polygon && !self.points.is_empty() && matches!(text.trim().to_ascii_uppercase().as_str(), "U" | "UNDO") {
            self.points.pop();
            return Some(CmdResult::NeedPoint);
        }
        if self.mode != Mode::Window || !self.points.is_empty() {
            return None;
        }
        match text.trim().to_ascii_uppercase().as_str() {
            "O" | "OBJECT" => self.mode = Mode::Object,
            "P" | "POLYGON" => self.mode = Mode::Polygon,
            _ => return None,
        }
        Some(CmdResult::NeedPoint)
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.mode {
            Mode::Window => match self.points.first().copied() {
                None => {
                    self.points.push(pt);
                    CmdResult::NeedPoint
                }
                Some(a) => outline("Window", &[[a.x, a.y], [pt.x, a.y], [pt.x, pt.y], [a.x, pt.y]]),
            },
            Mode::Polygon => {
                self.points.push(pt);
                CmdResult::NeedPoint
            }
            // The smallest picked outline around the point.
            Mode::Object => {
                let area = |o: &Vec<[f64; 2]>| (0..o.len()).map(|k| o[k][0] * o[(k + 1) % o.len()][1] - o[(k + 1) % o.len()][0] * o[k][1]).sum::<f64>().abs();
                match self.outlines.iter().filter(|o| inside(o, [pt.x, pt.y])).min_by(|a, b| area(a).total_cmp(&area(b))) {
                    Some(o) => outline("Object", o),
                    None => CmdResult::NeedPoint,
                }
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.mode {
            Mode::Polygon if self.points.len() >= 3 => outline("Polygon", &self.points.iter().map(|p| [p.x, p.y]).collect::<Vec<_>>()),
            Mode::Object if !self.in_point && !self.outlines.is_empty() => {
                self.in_point = true;
                CmdResult::NeedPoint
            }
            _ => CmdResult::Dispatch(CROP_AREA_PICKED.into()),
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Dispatch(format!("{CROP_AREA_PICKED} cancel"))
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_gathering(&self) -> Option<&dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn selection_gathering_mut(&mut self) -> Option<&mut dyn crate::command::SelectionGathering> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        Some(self)
    }
}

impl crate::command::PointStepDetails for CropAreaCommand {
    fn picks_rectangle_corner(&self) -> bool {
        matches!(self.mode, Mode::Window) && !self.points.is_empty()
    }
}

impl crate::command::SelectionGathering for CropAreaCommand {
    // Object: a full object selection (picks, windows, Last, ...) until
    // Enter; only closed outlines bound an area.
    fn is_selection_gathering(&self) -> bool {
        self.mode == Mode::Object && !self.in_point
    }
    fn on_selection_complete(&mut self, _handles: Vec<Handle>) -> CmdResult {
        CmdResult::NeedPoint
    }
}

impl crate::command::SelectionEntities for CropAreaCommand {
    fn inject_selection_entities(&mut self, entities: Vec<SelectionEntity>) {
        self.outlines = entities.iter().filter_map(|e| closed_outline(&e.entity)).collect();
    }
}
