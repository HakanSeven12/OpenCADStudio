// WIPEOUT command — draw a polygonal mask or derive one from a closed polyline.

use crate::t;
use document::entities::{Wipeout, WipeoutClipType};
use document::types::{Vector2, Vector3};
use document::{Document, EntityType, Handle};
use glam::DVec3;
use ocs_geom::geom2d::{polygon_frame, Tolerance};
use ocs_geom::space::Plane;

use crate::command::{CadCommand, CmdOption, CmdResult, InputKind, WorkingPlane};
use crate::modules::{IconKind, ModuleEvent, ToolDef};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::DocumentEdit;

pub const ICON: IconKind = IconKind::Svg(include_bytes!("../../../../../../assets/icons/wipeout.svg"));

pub fn tool() -> ToolDef {
    ToolDef {
        id: "WIPEOUT",
        label: "Wipeout",
        icon: ICON,
        event: ModuleEvent::Command("WIPEOUT".to_string()),
    }
}

pub struct WipeoutCommand {
    mode: WipeoutMode,
    first: Option<DVec3>,
    points: Vec<DVec3>,
    plane: WorkingPlane,
    selected_polyline: Option<Handle>,
    frame_mode: i16,
    picked_entity: Option<EntityType>,
}

#[derive(Clone, Copy, PartialEq)]
enum WipeoutMode {
    Draw,
    Polyline,
    Rectangular,
    Frames,
    ErasePolyline,
}

impl WipeoutCommand {
    pub fn new_polygonal(frame_mode: i16) -> Self {
        Self {
            mode: WipeoutMode::Draw,
            first: None,
            points: Vec::new(),
            plane: WorkingPlane::default(),
            selected_polyline: None,
            frame_mode: frame_mode.clamp(0, 2),
            picked_entity: None,
        }
    }

    pub fn new_polyline() -> Self {
        Self {
            mode: WipeoutMode::Polyline,
            first: None,
            points: Vec::new(),
            plane: WorkingPlane::default(),
            selected_polyline: None,
            frame_mode: 1,
            picked_entity: None,
        }
    }

    /// Kept for the legacy `WIPEOUT RECTANGULAR` command-line form.
    pub fn new_rectangular() -> Self {
        Self {
            mode: WipeoutMode::Rectangular,
            first: None,
            points: Vec::new(),
            plane: WorkingPlane::default(),
            selected_polyline: None,
            frame_mode: 1,
            picked_entity: None,
        }
    }

    fn finish_draw(&self) -> CmdResult {
        let local: Vec<[f64; 2]> = self
            .points
            .iter()
            .map(|point| {
                let point = self.plane.to_local(*point);
                [point.x, point.y]
            })
            .collect();
        let plane = Plane::from_axes(
            self.plane.origin.to_array(),
            self.plane.x.to_array(),
            self.plane.y.to_array(),
        );
        match make_poly_wipeout(&local, plane) {
            Some(entity) => CmdResult::Edit(DocumentEdit::CommitAndExit(entity)),
            None => CmdResult::NeedPoint,
        }
    }

    /// Undo takes back the last two points once there are three or more
    /// (the reference does; its prompt then reads as for two fewer), and
    /// the second point when there are two.
    fn undo_point(&mut self) -> CmdResult {
        let count = if self.points.len() >= 3 { 2 } else { 1 };
        let keep = self.points.len().saturating_sub(count).max(1);
        self.points.truncate(keep);
        CmdResult::NeedPoint
    }
}

impl CadCommand for WipeoutCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "WIPEOUT"
    }

    fn prompt(&self) -> String {
        match self.mode {
            WipeoutMode::Draw if self.points.is_empty() => {
                t!("WIPEOUT  Specify first point or [Frames/Polyline] <Polyline>:").into_owned()
            }
            WipeoutMode::Draw if self.points.len() == 1 => {
                t!("WIPEOUT  Specify next point:").into_owned()
            }
            WipeoutMode::Draw if self.points.len() == 2 => {
                t!("WIPEOUT  Specify next point or [Undo]:").into_owned()
            }
            WipeoutMode::Draw => t!("WIPEOUT  Specify next point or [Close/Undo]:").into_owned(),
            WipeoutMode::Polyline => crate::tr!("wipeout-cmd", "select-polyline"),
            WipeoutMode::Rectangular if self.first.is_none() => {
                t!("WIPEOUT Rectangular  Specify first corner:").into_owned()
            }
            WipeoutMode::Rectangular => {
                t!("WIPEOUT Rectangular  Specify opposite corner:").into_owned()
            }
            WipeoutMode::Frames => crate::tr!(
                "wipeout-cmd",
                "frames",
                current = match self.frame_mode {
                    0 => crate::tr!("wipeout-cmd", "frame-off"),
                    2 => crate::tr!("wipeout-cmd", "frame-display"),
                    _ => crate::tr!("wipeout-cmd", "frame-on"),
                }
            ),
            WipeoutMode::ErasePolyline => crate::tr!("wipeout-cmd", "erase-polyline"),
        }
    }

    fn options(&self) -> Vec<CmdOption> {
        match self.mode {
            WipeoutMode::Draw if self.points.is_empty() => {
                vec![
                    CmdOption::new(t!("Frames").as_ref(), "F"),
                    CmdOption::new(t!("Polyline").as_ref(), "P"),
                ]
            }
            WipeoutMode::Draw if self.points.len() == 1 => Vec::new(),
            WipeoutMode::Draw if self.points.len() == 2 => {
                vec![CmdOption::new(t!("Undo").as_ref(), "U")]
            }
            WipeoutMode::Draw => vec![
                CmdOption::new(t!("Close").as_ref(), "C"),
                CmdOption::new(t!("Undo").as_ref(), "U"),
            ],
            WipeoutMode::Frames => vec![
                CmdOption::new(t!("On").as_ref(), "ON"),
                CmdOption::new(t!("Off").as_ref(), "OFF"),
                CmdOption::new(t!("Display but not plot").as_ref(), "D"),
            ],
            WipeoutMode::ErasePolyline => vec![
                CmdOption::new(t!("Yes").as_ref(), "Y"),
                CmdOption::new(t!("No").as_ref(), "N"),
            ],
            _ => Vec::new(),
        }
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        match self.mode {
            WipeoutMode::Draw => {
                if let Some(first) = self.points.first() {
                    let first = self.plane.to_local(*first);
                    let point = self.plane.to_local(point);
                    let distance = ocs_geom::geom2d::Vec2::new(point.x, point.y)
                        .distance(ocs_geom::geom2d::Vec2::new(first.x, first.y));
                    if self.points.len() >= 3 && distance <= Tolerance::default().linear() {
                        return self.finish_draw();
                    }
                }
                self.points.push(point);
                CmdResult::NeedPoint
            }
            WipeoutMode::Rectangular => {
                if let Some(first) = self.first {
                    let first = self.plane.to_local(first);
                    let point = self.plane.to_local(point);
                    let plane = Plane::from_axes(
                        self.plane.origin.to_array(),
                        self.plane.x.to_array(),
                        self.plane.y.to_array(),
                    );
                    make_rect_wipeout(first, point, plane)
                        .map_or(CmdResult::NeedPoint, |v0| CmdResult::Edit(DocumentEdit::CommitAndExit(v0)))
                } else {
                    self.first = Some(point);
                    CmdResult::NeedPoint
                }
            }
            WipeoutMode::Polyline | WipeoutMode::Frames | WipeoutMode::ErasePolyline => {
                CmdResult::NeedPoint
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.mode {
            WipeoutMode::Draw if self.points.is_empty() => {
                self.mode = WipeoutMode::Polyline;
                CmdResult::NeedPoint
            }
            WipeoutMode::Draw if self.points.len() >= 3 => self.finish_draw(),
            // One point: Enter is no answer to "Specify next point:".
            WipeoutMode::Draw if self.points.len() == 1 => {
                CmdResult::ReportError(crate::tr!("wipeout-cmd", "point-or-keyword"))
            }
            WipeoutMode::Draw => CmdResult::NeedPoint,
            // Enter keeps the frame mode.
            WipeoutMode::Frames => CmdResult::Cancel,
            WipeoutMode::ErasePolyline => self.finish_polyline(false),
            _ => CmdResult::Cancel,
        }
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn needs_entity_pick(&self) -> bool {
        self.mode == WipeoutMode::Polyline
    }

    fn on_entity_pick(&mut self, handle: Handle, _point: DVec3) -> CmdResult {
        let Some(entity) = self
            .picked_entity
            .take()
            .filter(|e| e.common().handle == handle)
        else {
            return CmdResult::NeedPoint;
        };
        // Only a polyline is taken; anything else is asked for again. A
        // polyline that is open or has arcs ends the command.
        if !matches!(
            entity,
            EntityType::LwPolyline(_) | EntityType::Polyline2D(_)
        ) {
            return CmdResult::NeedPoint;
        }
        if !straight_and_closed(&entity) || wipeout_from_polyline(&entity).is_none() {
            return CmdResult::Measurement(crate::tr!("wipeout-cmd", "polyline-invalid"));
        }
        if handle.is_null() {
            CmdResult::NeedPoint
        } else {
            self.selected_polyline = Some(handle);
            self.mode = WipeoutMode::ErasePolyline;
            CmdResult::NeedPoint
        }
    }

    fn wants_text_input(&self) -> bool {
        matches!(
            self.mode,
            WipeoutMode::Draw | WipeoutMode::Frames | WipeoutMode::ErasePolyline
        )
    }

    fn input_kind(&self) -> InputKind {
        match self.mode {
            WipeoutMode::Frames | WipeoutMode::ErasePolyline => InputKind::SingleToken,
            WipeoutMode::Draw | WipeoutMode::Polyline | WipeoutMode::Rectangular => {
                InputKind::Point
            }
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(
            self.mode,
            WipeoutMode::Draw | WipeoutMode::Frames | WipeoutMode::ErasePolyline
        )
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let text = text.trim().to_ascii_uppercase();
        match self.mode {
            WipeoutMode::Draw => match text.trim_start_matches('_') {
                "F" | "FRAMES" if self.points.is_empty() => {
                    self.mode = WipeoutMode::Frames;
                    Some(CmdResult::NeedPoint)
                }
                "P" | "POLYLINE" if self.points.is_empty() => {
                    self.mode = WipeoutMode::Polyline;
                    Some(CmdResult::NeedPoint)
                }
                "U" | "UNDO" if self.points.len() >= 2 => Some(self.undo_point()),
                "C" | "CLOSE" if self.points.len() >= 3 => Some(self.finish_draw()),
                // A word that is not an option of this prompt.
                word if word
                    .trim_start_matches('_')
                    .starts_with(|c: char| c.is_ascii_alphabetic()) =>
                {
                    Some(CmdResult::ReportError(crate::tr!(
                        "wipeout-cmd",
                        "point-or-keyword"
                    )))
                }
                _ => None,
            },
            WipeoutMode::Frames => match text.trim_start_matches('_') {
                "OFF" | "OF" => Some(CmdResult::Dispatch("_WIPEOUT_FRAMES 0".into())),
                "ON" => Some(CmdResult::Dispatch("_WIPEOUT_FRAMES 1".into())),
                "D" | "DI" | "DISPLAY" | "DISPLAYBUTNOTPLOT" => {
                    Some(CmdResult::Dispatch("_WIPEOUT_FRAMES 2".into()))
                }
                _ => Some(CmdResult::ReportError(crate::tr!("wipeout-cmd", "keyword"))),
            },
            WipeoutMode::ErasePolyline => match text.trim_start_matches('_') {
                "Y" | "YES" => Some(self.finish_polyline(true)),
                "N" | "NO" => Some(self.finish_polyline(false)),
                _ => Some(CmdResult::ReportError(crate::tr!("wipeout-cmd", "keyword"))),
            },
            _ => None,
        }
    }

    fn on_undo_step(&mut self) -> Option<CmdResult> {
        if self.mode == WipeoutMode::Draw && self.points.len() >= 2 {
            Some(self.undo_point())
        } else {
            None
        }
    }

    fn on_mouse_move(&mut self, point: DVec3) -> Option<WireModel> {
        match self.mode {
            WipeoutMode::Draw => {
                let first = *self.points.first()?;
                let mut preview = self.points.clone();
                preview.push(point);
                preview.push(first);
                let mut wire = WireModel::solid_f64(
                    "wipeout_preview".into(),
                    preview
                        .iter()
                        .map(|point| [point.x, point.y, point.z])
                        .collect(),
                    WireModel::CYAN,
                    false,
                );
                wire.set_fixed_screen_width(2.0);
                Some(wire)
            }
            WipeoutMode::Rectangular => {
                let first = self.first?;
                let corners = {
                    let first_local = self.plane.to_local(first);
                    let point_local = self.plane.to_local(point);
                    [
                        first_local,
                        DVec3::new(point_local.x, first_local.y, first_local.z),
                        DVec3::new(point_local.x, point_local.y, first_local.z),
                        DVec3::new(first_local.x, point_local.y, first_local.z),
                        first_local,
                    ]
                    .map(|corner| self.plane.to_world(corner))
                };
                let mut wire = WireModel::solid_f64(
                    "wipeout_preview".into(),
                    corners.iter().map(|p| [p.x, p.y, p.z]).collect(),
                    WireModel::CYAN,
                    false,
                );
                wire.set_fixed_screen_width(2.0);
                Some(wire)
            }
            WipeoutMode::Polyline | WipeoutMode::Frames | WipeoutMode::ErasePolyline => None,
        }
    }

    fn drag_selection(&self) -> Option<&dyn crate::command::DragSelection> {
        Some(self)
    }

    fn drag_selection_mut(&mut self) -> Option<&mut dyn crate::command::DragSelection> {
        Some(self)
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
}

impl crate::command::PickInjection for WipeoutCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.mode == WipeoutMode::Polyline
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked_entity = Some(entity);
    }
}

impl crate::command::EntityPickOptions for WipeoutCommand {
    /// A typed point at "Select a closed polyline" picks what lies there.
    fn typed_point_picks_entity(&self) -> bool {
        self.mode == WipeoutMode::Polyline
    }
}

impl crate::command::DragSelection for WipeoutCommand {
    fn window_corner_pick(&self) -> bool {
        self.mode == WipeoutMode::Rectangular
    }
    fn window_first_corner(&self) -> Option<DVec3> {
        (self.mode == WipeoutMode::Rectangular)
            .then_some(self.first)
            .flatten()
    }
}

impl WipeoutCommand {
    fn finish_polyline(&self, erase_source: bool) -> CmdResult {
        self.selected_polyline
            .map_or(CmdResult::Cancel, |handle| CmdResult::Edit(DocumentEdit::WipeoutFromPolyline {
                handle,
                erase_source,
            }))
    }
}

/// A polyline of straight segments that closes (explicitly or by its flag).
fn straight_and_closed(entity: &EntityType) -> bool {
    match entity {
        EntityType::LwPolyline(polyline) => {
            let points: Vec<[f64; 2]> = polyline
                .vertices
                .iter()
                .map(|vertex| [vertex.location.x, vertex.location.y])
                .collect();
            let count = if polyline.is_closed {
                points.len()
            } else {
                points.len().saturating_sub(1)
            };
            (polyline.is_closed || explicitly_closed(&points))
                && polyline.vertices[..count]
                    .iter()
                    .all(|vertex| vertex.bulge.abs() < 1.0e-12)
        }
        EntityType::Polyline2D(polyline) => {
            let points: Vec<[f64; 2]> = polyline
                .vertices
                .iter()
                .map(|vertex| [vertex.location.x, vertex.location.y])
                .collect();
            let count = if polyline.is_closed() {
                points.len()
            } else {
                points.len().saturating_sub(1)
            };
            (polyline.is_closed() || explicitly_closed(&points))
                && polyline.vertices[..count]
                    .iter()
                    .all(|vertex| vertex.bulge.abs() < 1.0e-12)
        }
        _ => false,
    }
}

pub fn wipeout_frame_mode(document: &Document) -> i16 {
    crate::scene::frame::mode(document, crate::scene::frame::FrameKind::Wipeout, crate::scene::frame::DEFAULT_PROFILE_IMAGE_FRAME)
}

fn vector(value: [f64; 3]) -> Vector3 {
    Vector3::new(value[0], value[1], value[2])
}

fn make_rect_wipeout(first: DVec3, second: DVec3, plane: Plane) -> Option<EntityType> {
    plane.normal()?;
    let points = [
        [first.x, first.y],
        [second.x, first.y],
        [second.x, second.y],
        [first.x, second.y],
    ];
    let frame = polygon_frame(&points, Tolerance::default())?;
    let mut wipeout = Wipeout::new();
    wipeout.insertion_point = vector(plane.point_at(frame.origin));
    wipeout.u_vector = vector(plane.x_axis) * frame.size[0];
    wipeout.v_vector = vector(plane.y_axis) * frame.size[1];
    Some(EntityType::Wipeout(Box::new(wipeout)))
}

/// A wipeout over the polygon `points` of `plane`; `None` for one that has no
/// area or crosses itself.
pub fn make_poly_wipeout(points: &[[f64; 2]], plane: Plane) -> Option<EntityType> {
    plane.normal()?;
    let frame = polygon_frame(points, Tolerance::default())?;
    let extent = frame.size[0].max(frame.size[1]);
    let mut wipeout = Wipeout::new();
    wipeout.insertion_point = vector(plane.point_at(frame.origin));
    wipeout.u_vector = vector(plane.x_axis) * extent;
    wipeout.v_vector = vector(plane.y_axis) * extent;
    wipeout.size = Vector2::new(1.0, 1.0);
    wipeout.clip_type = WipeoutClipType::Polygonal;
    wipeout.clip_boundary_vertices = frame
        .points
        .iter()
        .map(|point| {
            Vector2::new(
                (point[0] - frame.origin[0]) / extent - 0.5,
                0.5 - (point[1] - frame.origin[1]) / extent,
            )
        })
        .collect();
    wipeout.clipping_enabled = true;
    Some(EntityType::Wipeout(Box::new(wipeout)))
}

fn explicitly_closed(points: &[[f64; 2]]) -> bool {
    points.len() >= 4
        && ocs_geom::geom2d::Vec2::from(points[0])
            .distance(ocs_geom::geom2d::Vec2::from(*points.last().unwrap()))
            <= Tolerance::default().linear()
}

/// The largest turn between boundary points along an arc. A wipeout stores
/// a polygon, so circles and arc segments are drawn as fine polygons.
const ARC_STEP: f64 = std::f64::consts::PI / 36.0;

/// The polygon of a closed run of `(point, bulge)` vertices, arc segments
/// sampled at [`ARC_STEP`].
fn bulged_polygon(vertices: &[([f64; 2], f64)]) -> Vec<[f64; 2]> {
    let mut points = Vec::new();
    for (index, &(point, bulge)) in vertices.iter().enumerate() {
        points.push(point);
        let next = vertices[(index + 1) % vertices.len()].0;
        if let Some(arc) = crate::entities::common::BulgeArc::from_bulge(point, next, bulge) {
            let samples = arc.tessellate_angle(ARC_STEP);
            points.extend_from_slice(&samples[1..samples.len() - 1]);
        }
    }
    points
}

/// Build a wipeout boundary from a picked circle or closed polyline without
/// consuming the source entity. Widened polylines do not qualify.
pub fn wipeout_from_polyline(entity: &EntityType) -> Option<EntityType> {
    fn from_ocs(points: &[[f64; 2]], normal: Vector3, elevation: f64) -> Option<EntityType> {
        make_poly_wipeout(points, crate::entities::curve::ocs_plane(normal, elevation))
    }
    // An explicitly repeated closing vertex is the same corner twice.
    fn closed_run(mut vertices: Vec<([f64; 2], f64)>, closed: bool) -> Option<Vec<[f64; 2]>> {
        let points: Vec<[f64; 2]> = vertices.iter().map(|(point, _)| *point).collect();
        if explicitly_closed(&points) {
            vertices.pop();
        } else if !closed {
            return None;
        }
        Some(bulged_polygon(&vertices))
    }

    match entity {
        EntityType::LwPolyline(polyline) => {
            if polyline.constant_width != 0.0
                || polyline
                    .vertices
                    .iter()
                    .any(|vertex| vertex.start_width != 0.0 || vertex.end_width != 0.0)
            {
                return None;
            }
            let vertices = polyline
                .vertices
                .iter()
                .map(|vertex| ([vertex.location.x, vertex.location.y], vertex.bulge))
                .collect();
            let points = closed_run(vertices, polyline.is_closed)?;
            from_ocs(&points, polyline.normal, polyline.elevation)
        }
        EntityType::Polyline2D(polyline) => {
            if polyline.start_width != 0.0
                || polyline.end_width != 0.0
                || polyline
                    .vertices
                    .iter()
                    .any(|vertex| vertex.start_width != 0.0 || vertex.end_width != 0.0)
            {
                return None;
            }
            let vertices = polyline
                .vertices
                .iter()
                .map(|vertex| ([vertex.location.x, vertex.location.y], vertex.bulge))
                .collect();
            let points = closed_run(vertices, polyline.is_closed())?;
            from_ocs(&points, polyline.normal, polyline.elevation)
        }
        EntityType::Circle(circle) if circle.radius > 0.0 => {
            let steps = (std::f64::consts::TAU / ARC_STEP).round() as usize;
            let points: Vec<[f64; 2]> = (0..steps)
                .map(|step| {
                    let angle = std::f64::consts::TAU * step as f64 / steps as f64;
                    [
                        circle.center.x + circle.radius * angle.cos(),
                        circle.center.y + circle.radius * angle.sin(),
                    ]
                })
                .collect();
            from_ocs(&points, circle.normal, circle.center.z)
        }
        _ => None,
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["WIPEOUT"]
});

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::LwPolyline;

    #[test]
    fn command_undo_never_removes_the_first_point() {
        let mut command = WipeoutCommand::new_polygonal(1);
        assert!(matches!(
            command.on_point(DVec3::ZERO),
            CmdResult::NeedPoint
        ));
        assert!(command.on_undo_step().is_none());

        assert!(matches!(command.on_point(DVec3::X), CmdResult::NeedPoint));
        assert!(matches!(command.on_undo_step(), Some(CmdResult::NeedPoint)));
        assert_eq!(command.points, vec![DVec3::ZERO]);
    }

    #[test]
    fn wide_polyline_is_not_accepted_as_a_wipeout_boundary() {
        let mut polyline = LwPolyline::from_points(vec![
            Vector2::new(0.0, 0.0),
            Vector2::new(2.0, 0.0),
            Vector2::new(0.0, 2.0),
        ]);
        polyline.is_closed = true;
        polyline.constant_width = 1.0;
        assert!(wipeout_from_polyline(&EntityType::LwPolyline(polyline)).is_none());
    }
}
