// XCLIP — clip block references (and drawing references) to a boundary.
//
//   Select objects:                          (block references only;
//                                             "N was ineligible for clipping.")
//   Enter clipping option
//   [ON/OFF/Clipdepth/Delete/generate Polyline/New boundary] <New>:
//   Delete old boundary(s)? [Yes/No] <Yes>:  (New, when one exists)
//   Outside mode - Objects outside boundary will be hidden.
//   Specify clipping boundary or select invert option:
//   [Select polyline/Polygonal/Rectangular/Invert clip] <Rectangular>:
//   Specify first corner: / Specify opposite corner:
//   Specify first point: / Specify next point or [Undo]:
//   Specify front clip point or [Distance/Remove]:
//
// CLIP asks for one object: a block reference continues as XCLIP, a PDF
// underlay as PDFCLIP, a raster image as IMAGECLIP, a layout viewport as
// VPCLIP, anything else is "*Invalid selection*".

use document::types::Handle;
use document::EntityType;
use glam::DVec3;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, WorkingPlane};
use crate::modules::insert::pdf_clip::{lwpolyline_world_points, PdfClipCommand};
use crate::modules::layout::mview::MviewCommand;
use crate::scene::model::wire_model::WireModel;
pub use crate::command::requests::{ClipPlane, XclipAction};
use crate::command::result::DocumentEdit;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Select,
    Option,
    DeleteOld,
    Mode,
    RectFirst,
    RectSecond,
    PolyPoints,
    Polyline,
    Front,
    FrontDistance,
    Back,
    BackDistance,
}

const OPTION: &str =
    "Enter clipping option\n[ON/OFF/Clipdepth/Delete/generate Polyline/New boundary] <New>:";
const OUTSIDE: &str = "Outside mode - Objects outside boundary will be hidden.";
const INSIDE: &str = "Inside mode - Objects inside boundary will be hidden.";
const BOUNDARY: &str = "Specify clipping boundary or select invert option:";

pub struct XclipCommand {
    step: Step,
    inserts: Vec<Handle>,
    /// Some chosen reference already has a clip boundary.
    clipped: bool,
    inverted: bool,
    points: Vec<DVec3>,
    picked: Option<EntityType>,
    /// The front plane answered, or `None` for Remove.
    front: Option<ClipPlane>,
    /// The plane a new boundary is drawn on.
    plane: WorkingPlane,
}

pub const DEPTH_REJECTED: &str =
    "Error: Front clipping plane behind back clipping plane.  Clipdepth not applied.";

impl Default for XclipCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl XclipCommand {
    pub fn new() -> Self {
        Self {
            step: Step::Select,
            inserts: Vec::new(),
            clipped: false,
            inverted: false,
            points: Vec::new(),
            picked: None,
            front: None,
            plane: WorkingPlane::default(),
        }
    }

    /// The references chosen before the command (or by CLIP), with whether
    /// any of them is clipped already: straight to the option prompt.
    pub fn for_inserts(inserts: Vec<Handle>, clipped: bool) -> Self {
        Self {
            step: Step::Option,
            inserts,
            clipped,
            ..Self::new()
        }
    }

    /// A new boundary for block references already chosen (the External
    /// Reference tab's Create Clipping Boundary): the New boundary branch at
    /// once. Returns the command and the result of its first step.
    pub fn start_new_boundary(inserts: Vec<Handle>, clipped: bool) -> (Self, CmdResult) {
        let mut command = Self::for_inserts(inserts, clipped);
        let first = command.option("N");
        (command, first)
    }

    fn act(&self, action: XclipAction) -> CmdResult {
        CmdResult::Edit(DocumentEdit::XClip {
            inserts: self.inserts.clone(),
            action,
        })
    }

    fn enter_mode(&mut self) -> CmdResult {
        self.step = Step::Mode;
        let mode = if self.inverted { INSIDE } else { OUTSIDE };
        CmdResult::ReportMeasurement(format!("{mode}\n{BOUNDARY}"))
    }

    fn new_boundary(&self, world: Vec<DVec3>) -> CmdResult {
        self.boundary_on(self.plane, world)
    }

    fn boundary_on(&self, plane: WorkingPlane, world: Vec<DVec3>) -> CmdResult {
        let plane = Self::kept_plane(plane);
        self.act(XclipAction::New {
            plane,
            boundary: world.iter().map(|p| plane.to_local(*p).truncate().to_array()).collect(),
            inverted: self.inverted,
        })
    }

    /// The plane a boundary is kept in, which its depths are measured from: `plane`,
    /// however high the points were picked, from its point nearest the origin of the
    /// drawing. On a plan that is the drawing's.
    fn kept_plane(plane: WorkingPlane) -> WorkingPlane {
        let level = plane.x.abs_diff_eq(DVec3::X, 1e-9) && plane.y.abs_diff_eq(DVec3::Y, 1e-9);
        let axes = if level { WorkingPlane::default() } else { plane };
        WorkingPlane { origin: axes.z * plane.origin.dot(axes.z), ..axes }
    }

    fn option(&mut self, text: &str) -> CmdResult {
        let token = text.trim().to_ascii_uppercase();
        let needs_boundary = matches!(
            token.as_str(),
            "ON" | "OFF"
                | "D"
                | "DELETE"
                | "P"
                | "POLYLINE"
                | "GENERATE POLYLINE"
                | "C"
                | "CLIPDEPTH"
        );
        if needs_boundary && !self.clipped {
            return CmdResult::ReportError("No clip boundary found.".to_string());
        }
        match token.as_str() {
            "ON" => self.act(XclipAction::Enable(true)),
            "OFF" => self.act(XclipAction::Enable(false)),
            "D" | "DELETE" => self.act(XclipAction::Delete),
            "P" | "POLYLINE" | "GENERATE POLYLINE" => self.act(XclipAction::Polyline),
            "C" | "CLIPDEPTH" => {
                self.step = Step::Front;
                CmdResult::NeedPoint
            }
            "" | "N" | "NEW" | "NEW BOUNDARY" => {
                if self.clipped {
                    self.step = Step::DeleteOld;
                    CmdResult::NeedPoint
                } else {
                    self.enter_mode()
                }
            }
            _ => CmdResult::ReportError("Invalid option keyword.".to_string()),
        }
    }

    fn mode(&mut self, text: &str) -> CmdResult {
        match text.trim().to_ascii_uppercase().as_str() {
            "" | "R" | "RECTANGULAR" => {
                self.step = Step::RectFirst;
                CmdResult::NeedPoint
            }
            "P" | "POLYGONAL" => {
                self.points.clear();
                self.step = Step::PolyPoints;
                CmdResult::NeedPoint
            }
            "S" | "SELECT" | "SELECT POLYLINE" => {
                self.step = Step::Polyline;
                CmdResult::NeedPoint
            }
            "I" | "INVERT" | "INVERT CLIP" => {
                self.inverted = !self.inverted;
                self.enter_mode()
            }
            _ => CmdResult::ReportError("Invalid option keyword.".to_string()),
        }
    }

    fn depth(&mut self, text: &str) -> CmdResult {
        match (self.step, text.trim().to_ascii_uppercase().as_str()) {
            // Remove clears only the plane being asked; the back one is still asked.
            (Step::Front, "R" | "REMOVE") => {
                self.front = None;
                self.step = Step::Back;
                CmdResult::NeedPoint
            }
            // Back Remove after a front distance: the back plane goes, the
            // front is not applied.
            (Step::Back, "R" | "REMOVE") => self.act(XclipAction::Depth {
                front: self.front.is_none().then_some(None),
                back: Some(None),
                rejected: self.front.is_some(),
            }),
            (Step::Front, "D" | "DISTANCE") => {
                self.step = Step::FrontDistance;
                CmdResult::NeedPoint
            }
            (Step::Back, "D" | "DISTANCE") => {
                self.step = Step::BackDistance;
                CmdResult::NeedPoint
            }
            (Step::FrontDistance | Step::BackDistance, value) => {
                match crate::entities::common::parse_typed_length(value) {
                    Some(d) => self.take_depth(ClipPlane::At(d)),
                    None => CmdResult::ReportError("Requires numeric distance.".to_string()),
                }
            }
            _ => CmdResult::ReportError("Invalid option keyword.".to_string()),
        }
    }

    fn take_depth(&mut self, at: ClipPlane) -> CmdResult {
        match self.step {
            Step::Front | Step::FrontDistance => {
                self.front = Some(at);
                self.step = Step::Back;
                CmdResult::NeedPoint
            }
            _ => self.act(XclipAction::Depth {
                front: Some(self.front),
                back: Some(Some(at)),
                rejected: false,
            }),
        }
    }

    fn rectangle(&self, a: DVec3, b: DVec3) -> Vec<DVec3> {
        let [from, to] = [a, b].map(|p| self.plane.to_local(p));
        let corner = |x, y| self.plane.to_world(DVec3::new(x, y, from.z));
        vec![a, corner(to.x, from.y), b, corner(from.x, to.y)]
    }
}

impl CadCommand for XclipCommand {
    fn name(&self) -> &'static str {
        "XCLIP"
    }

    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn prompt(&self) -> String {
        match self.step {
            Step::Select => "Select objects:".to_string(),
            Step::Option => OPTION.to_string(),
            Step::DeleteOld => "Delete old boundary(s)? [Yes/No] <Yes>:".to_string(),
            Step::Mode => {
                "[Select polyline/Polygonal/Rectangular/Invert clip] <Rectangular>:".to_string()
            }
            Step::RectFirst => "Specify first corner:".to_string(),
            Step::RectSecond => "Specify opposite corner:".to_string(),
            Step::PolyPoints if self.points.is_empty() => "Specify first point:".to_string(),
            Step::PolyPoints => "Specify next point or [Undo]:".to_string(),
            Step::Polyline => "Select polyline:".to_string(),
            Step::Front => "Specify front clip point or [Distance/Remove]:".to_string(),
            Step::Back => "Specify back clip point or [Distance/Remove]:".to_string(),
            Step::FrontDistance | Step::BackDistance => {
                "Specify distance from boundary:".to_string()
            }
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.step {
            Step::Option => vec![
                CmdOption::new("ON", "ON"),
                CmdOption::new("OFF", "OFF"),
                CmdOption::new("Clipdepth", "C"),
                CmdOption::new("Delete", "D"),
                CmdOption::new("generate Polyline", "P"),
                CmdOption::new("New boundary", "N"),
            ],
            Step::DeleteOld => vec![CmdOption::new("Yes", "Y"), CmdOption::new("No", "N")],
            Step::Mode => vec![
                CmdOption::new("Select polyline", "S"),
                CmdOption::new("Polygonal", "P"),
                CmdOption::new("Rectangular", "R"),
                CmdOption::new("Invert clip", "I"),
            ],
            Step::PolyPoints if !self.points.is_empty() => vec![CmdOption::new("Undo", "U")],
            Step::Front | Step::Back => {
                vec![
                    CmdOption::new("Distance", "D"),
                    CmdOption::new("Remove", "R"),
                ]
            }
            _ => Vec::new(),
        }
    }

    fn input_kind(&self) -> InputKind {
        match self.step {
            Step::Option | Step::DeleteOld | Step::Mode => InputKind::SingleToken,
            _ => InputKind::Point,
        }
    }

    fn wants_text_input(&self) -> bool {
        self.step != Step::Select
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(
            self.step,
            Step::PolyPoints | Step::Front | Step::Back | Step::FrontDistance | Step::BackDistance
        )
    }

    fn needs_entity_pick(&self) -> bool {
        self.step == Step::Polyline
    }

    fn on_entity_pick(&mut self, _handle: Handle, _pt: DVec3) -> CmdResult {
        match self.picked.take() {
            Some(EntityType::LwPolyline(pl)) if pl.is_closed && pl.vertices.len() >= 3 => {
                // One that lies on another plane than the current keeps its own.
                let normal = DVec3::new(pl.normal.x, pl.normal.y, pl.normal.z).normalize_or(DVec3::Z);
                let here = normal.cross(self.plane.z).length() < 1e-6;
                let plane = if here { self.plane } else { WorkingPlane::of_normal(normal) };
                let points = lwpolyline_world_points(&pl);
                // And it lies as high as it was drawn.
                let origin = points.first().copied().unwrap_or(plane.origin);
                self.boundary_on(WorkingPlane { origin, ..plane }, points)
            }
            _ => CmdResult::ReportError("Invalid object selected.".to_string()),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            Step::RectFirst => {
                self.points = vec![pt];
                self.step = Step::RectSecond;
                CmdResult::NeedPoint
            }
            Step::RectSecond => self.new_boundary(vec![self.points[0], pt]),
            Step::PolyPoints => {
                self.points.push(pt);
                CmdResult::NeedPoint
            }
            // The plane goes through a clip point.
            Step::Front | Step::Back => self.take_depth(ClipPlane::Through(pt)),
            _ => CmdResult::NeedPoint,
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        Some(match self.step {
            Step::Option => self.option(text),
            Step::DeleteOld => match text.trim().to_ascii_uppercase().as_str() {
                "" | "Y" | "YES" => self.enter_mode(),
                "N" | "NO" => CmdResult::Cancel,
                _ => CmdResult::ReportError("Invalid option keyword.".to_string()),
            },
            Step::Mode => self.mode(text),
            Step::PolyPoints => match text.trim().to_ascii_uppercase().as_str() {
                "U" | "UNDO" => {
                    self.points.pop();
                    CmdResult::NeedPoint
                }
                _ => return None,
            },
            Step::Front | Step::Back | Step::FrontDistance | Step::BackDistance => self.depth(text),
            _ => return None,
        })
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            Step::Select if self.inserts.is_empty() => {
                CmdResult::CancelWithMessage("None found.".to_string())
            }
            Step::Select => {
                self.step = Step::Option;
                CmdResult::NeedPoint
            }
            Step::Option => self.option(""),
            Step::DeleteOld => self.enter_mode(),
            Step::Mode => self.mode(""),
            Step::PolyPoints if self.points.len() >= 3 => {
                let points = self.points.clone();
                self.new_boundary(points)
            }
            Step::PolyPoints => CmdResult::NeedPoint,
            _ => CmdResult::Cancel,
        }
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let ring: Vec<DVec3> = match self.step {
            Step::RectSecond => self.rectangle(self.points[0], pt),
            Step::PolyPoints if !self.points.is_empty() => {
                let mut ring = self.points.clone();
                ring.push(pt);
                ring
            }
            _ => return None,
        };
        let mut points: Vec<[f64; 3]> = ring.iter().map(|p| p.to_array()).collect();
        points.push(points[0]);
        Some(WireModel::solid_f64(
            "xclip_boundary".into(),
            points,
            WireModel::CYAN,
            false,
        ))
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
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

impl crate::command::PointStepDetails for XclipCommand {
    fn picks_rectangle_corner(&self) -> bool {
        self.step == Step::RectSecond
    }
}

impl crate::command::SelectionGathering for XclipCommand {
    fn is_selection_gathering(&self) -> bool {
        self.step == Step::Select
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        self.inserts = handles;
        CmdResult::NeedPoint
    }
}

impl crate::command::PickInjection for XclipCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

impl crate::command::SelectionOptions for XclipCommand {
    fn selection_keeps_block_references(&self) -> bool {
        self.step == Step::Select
    }
    fn inject_clipped(&mut self, clipped: &dyn Fn(Handle) -> bool) {
        self.clipped = self.inserts.iter().any(|h| clipped(*h));
    }
}

/// CLIP: one object, then that object's clip command.
pub struct ClipCommand {
    inner: Option<Box<dyn CadCommand>>,
    picked: Option<EntityType>,
}

impl Default for ClipCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipCommand {
    pub fn new() -> Self {
        Self {
            inner: None,
            picked: None,
        }
    }
}

impl CadCommand for ClipCommand {
    fn name(&self) -> &'static str {
        self.inner.as_ref().map_or("CLIP", |c| c.name())
    }
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        if let Some(c) = self.inner.as_mut() {
            c.set_working_plane(plane);
        }
    }
    fn prompt(&self) -> String {
        self.inner
            .as_ref()
            .map_or_else(|| "Select Object to clip:".to_string(), |c| c.prompt())
    }
    fn options(&self) -> Vec<CmdOption> {
        self.inner.as_ref().map_or_else(Vec::new, |c| c.options())
    }
    fn input_kind(&self) -> InputKind {
        self.inner
            .as_ref()
            .map_or(InputKind::Point, |c| c.input_kind())
    }
    fn point_step_accepts_keywords(&self) -> bool {
        self.inner
            .as_ref()
            .is_some_and(|c| c.point_step_accepts_keywords())
    }
    fn needs_entity_pick(&self) -> bool {
        self.inner.as_ref().is_none_or(|c| c.needs_entity_pick())
    }
    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        if let Some(c) = self.inner.as_mut() {
            return c.on_entity_pick(handle, pt);
        }
        match self.picked.take() {
            Some(EntityType::Insert(_)) => {
                self.inner = Some(Box::new(XclipCommand::for_inserts(vec![handle], false)));
                CmdResult::NeedPoint
            }
            Some(EntityType::Underlay(u)) => {
                self.inner = Some(Box::new(PdfClipCommand::for_underlay(handle, *u)));
                CmdResult::NeedPoint
            }
            Some(EntityType::RasterImage(image)) => {
                self.inner = Some(Box::new(PdfClipCommand::for_image(handle, *image)));
                CmdResult::NeedPoint
            }
            // The layout's own paper-space viewport (id 1) is not clippable.
            Some(EntityType::Viewport(vp)) if vp.id != 1 => {
                let clipped = crate::entities::viewport::is_clipped(&vp);
                self.inner = Some(Box::new(MviewCommand::vpclip(handle, clipped)));
                CmdResult::NeedPoint
            }
            _ => CmdResult::ReportError("*Invalid selection*".to_string()),
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        self.inner
            .as_mut()
            .map_or(CmdResult::NeedPoint, |c| c.on_point(pt))
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        self.inner.as_mut().and_then(|c| c.on_text_input(text))
    }
    fn on_enter(&mut self) -> CmdResult {
        // Enter before an object is picked ends CLIP without a message.
        self.inner
            .as_mut()
            .map_or(CmdResult::Measurement(String::new()), |c| c.on_enter())
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        self.inner.as_mut().and_then(|c| c.on_mouse_move(pt))
    }

    fn selection_options(&self) -> Option<&dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn selection_options_mut(&mut self) -> Option<&mut dyn crate::command::SelectionOptions> {
        Some(self)
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn point_step_details(&self) -> Option<&dyn crate::command::PointStepDetails> {
        self.inner.as_ref()?.point_step_details()
    }
}

impl crate::command::PickInjection for ClipCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        match self.inner.as_mut() {
            Some(c) => c.pick_injection_mut().map_or((), |c| c.inject_picked_entity(entity)),
            None => self.picked = Some(entity),
        }
    }
}

impl crate::command::SelectionOptions for ClipCommand {
    fn inject_clipped(&mut self, clipped: &dyn Fn(Handle) -> bool) {
        if let Some(c) = self.inner.as_mut() {
            if let Some(c) = c.selection_options_mut() {
                c.inject_clipped(clipped);
            }
        }
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["XCLIP", "CLIP"]
});

#[cfg(test)]
mod typed_unit_tests {
    use super::*;
    use crate::modules::draw::draw::typed_units_tests::in_units;

    /// XCLIP reads a clipping depth as a length.
    #[test]
    fn xclip_reads_a_depth_with_units() {
        in_units(4, || {
            let mut command = XclipCommand::new();
            command.step = Step::FrontDistance;
            let _ = command.on_text_input("1cm");
            assert_eq!(command.front, Some(ClipPlane::At(10.0)));
        });
    }
}
