// Shapes dropdown — Rectangle and Polygon creation methods.
//
// Rectangle:
//   RECT     — Two Corners (axis-aligned)
//   RECT_ROT — Rotated (corner + adjacent corner + height)
//   RECT_CEN — Center Point + corner
//
// Polygon (regular N-gon, sides typed in command line):
//   POLY   — Inscribed in circle   (vertices ON the circle)
//   POLY_C — Circumscribed about circle (edges tangent to circle)
//   POLY_E — Edge (pick two endpoints of one edge)

use crate::modules::draw::draw::arc::line_wire as wire_seg;
use crate::t;
use document::entities::LwVertex;
use document::types::Vector2;
use document::{EntityType, LwPolyline};
use ocs_geom::geom2d::{
    arc_span, fillet_between_rays, Curve as KernelCurve, Frame as KernelFrame,
    Polyline as KernelPolyline, PolylineVertex as KernelVertex, Ray as KernelRay,
    Transform as KernelTransform, Vec2 as KernelVec2,
};

use crate::command::{CadCommand, CmdResult, WorkingPlane};
use crate::modules::draw::defaults;
use crate::modules::IconKind;
use crate::scene::model::wire_model::WireModel;
use glam::DVec3;
use crate::command::result::DocumentEdit;

/// Four corners of a box centred at `c` with half-extents taken from `corner`,
/// axis-aligned in the active UCS (`ucs` = UCS→wire affine, identity = world).
fn ucs_box_around_center(c: DVec3, corner: DVec3, plane: WorkingPlane) -> [DVec3; 4] {
    let d = plane.vector_to_local(corner - c);
    let rx = plane.x * d.x.abs();
    let ry = plane.y * d.y.abs();
    [c - rx - ry, c + rx - ry, c + rx + ry, c - rx + ry]
}

const TAU: f64 = std::f64::consts::TAU;
const PI: f64 = std::f64::consts::PI;

// ── Icons ──────────────────────────────────────────────────────────────────

const ICON_RECT: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/shapes/rect.svg"));
const ICON_RECT_ROT: IconKind = IconKind::Svg(include_bytes!(
    "../../../../../../assets/icons/shapes/rect_rot.svg"
));
const ICON_RECT_CEN: IconKind = IconKind::Svg(include_bytes!(
    "../../../../../../assets/icons/shapes/rect_cen.svg"
));
const ICON_POLY_I: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/shapes/poly_i.svg"));
const ICON_POLY_C: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/shapes/poly_c.svg"));
const ICON_POLY_E: IconKind =
    IconKind::Svg(include_bytes!("../../../../../../assets/icons/shapes/poly_e.svg"));

// ── Dropdown metadata ──────────────────────────────────────────────────────

pub const DROPDOWN_ID: &str = "SHAPES";

pub const DROPDOWN_ITEMS: &[(&str, &str, IconKind)] = &[
    ("RECT", "Rectangle - Two Corners", ICON_RECT),
    ("RECT_ROT", "Rectangle - Rotated", ICON_RECT_ROT),
    ("RECT_CEN", "Rectangle - Center", ICON_RECT_CEN),
    ("POLY", "Polygon - Inscribed", ICON_POLY_I),
    ("POLY_C", "Polygon - Circumscribed", ICON_POLY_C),
    ("POLY_E", "Polygon - Edge", ICON_POLY_E),
];

// ── Shared geometry helpers ────────────────────────────────────────────────

fn make_pline(points: &[DVec3], plane: WorkingPlane) -> EntityType {
    let local: Vec<DVec3> = points.iter().map(|point| plane.to_local(*point)).collect();
    let elevation = local.first().map_or(0.0, |point| point.z);
    plane.place_entity(EntityType::LwPolyline(LwPolyline {
        vertices: local
            .iter()
            .map(|point| LwVertex::new(Vector2::new(point.x, point.y)))
            .collect(),
        elevation,
        is_closed: true,
        ..Default::default()
    }))
}

#[derive(Clone, Copy)]
struct RectStyle {
    chamfer_first: f64,
    chamfer_second: f64,
    fillet_radius: f64,
    width: f64,
    thickness: f64,
}

fn rectangle_corners(
    first: DVec3,
    cursor: DVec3,
    plane: WorkingPlane,
    rotation_deg: f64,
    fixed_dimensions: Option<(f64, f64)>,
) -> Option<[DVec3; 4]> {
    let first_local = plane.to_local(first);
    let cursor_local = plane.to_local(cursor);
    if !rotation_deg.is_finite() || !first_local.is_finite() || !cursor_local.is_finite() {
        return None;
    }
    let rotation = KernelTransform::rotation(rotation_deg.to_radians());
    let axis_x = KernelVec2::from(rotation.apply_vector([1.0, 0.0]));
    let axis_y = KernelVec2::from(rotation.apply_vector([0.0, 1.0]));
    let first_2d = KernelVec2::new(first_local.x, first_local.y);
    let delta = KernelVec2::new(
        cursor_local.x - first_local.x,
        cursor_local.y - first_local.y,
    );
    let raw_width = delta.dot(axis_x);
    let raw_height = delta.dot(axis_y);
    let (width, height) = fixed_dimensions.map_or((raw_width, raw_height), |(w, h)| {
        (w.copysign(raw_width), h.copysign(raw_height))
    });
    if !width.is_finite() || !height.is_finite() || width.abs() <= 1.0e-9 || height.abs() <= 1.0e-9
    {
        return None;
    }
    let local = [
        first_2d,
        first_2d + axis_x * width,
        first_2d + axis_x * width + axis_y * height,
        first_2d + axis_y * height,
    ];
    Some(local.map(|point| plane.to_world(DVec3::new(point.x, point.y, first_local.z))))
}

fn rectangle_polyline(
    corners: [DVec3; 4],
    plane: WorkingPlane,
    style: RectStyle,
) -> Option<(KernelPolyline, f64)> {
    if !style.chamfer_first.is_finite()
        || !style.chamfer_second.is_finite()
        || !style.fillet_radius.is_finite()
        || !style.width.is_finite()
        || !style.thickness.is_finite()
        || style.chamfer_first < 0.0
        || style.chamfer_second < 0.0
        || style.fillet_radius < 0.0
        || style.width < 0.0
    {
        return None;
    }
    let local = corners.map(|point| plane.to_local(point));
    let elevation = local[0].z;
    let frame_points = local.map(|point| [point.x, point.y, 0.0]);
    let frame = KernelFrame::around(frame_points.iter());
    let points = frame_points.map(|point| {
        let lifted = frame.lift(point);
        KernelVec2::new(lifted[0], lifted[1])
    });
    let use_fillet = style.fillet_radius > 1.0e-9;
    let use_chamfer =
        !use_fillet && (style.chamfer_first > 1.0e-9 || style.chamfer_second > 1.0e-9);
    if !use_fillet && !use_chamfer {
        return Some((
            KernelPolyline {
                vertices: local
                    .iter()
                    .map(|point| KernelVertex::straight([point.x, point.y]))
                    .collect(),
                closed: true,
            },
            elevation,
        ));
    }

    let mut trims = Vec::with_capacity(4);
    for index in 0..4 {
        let corner = points[index];
        let previous = points[(index + 3) % 4];
        let next = points[(index + 1) % 4];
        let incoming = (previous - corner).normalize()?;
        let outgoing = (next - corner).normalize()?;
        let (incoming_point, outgoing_point, bulge) = if use_fillet {
            let fillet = fillet_between_rays(
                corner.to_array(),
                incoming.to_array(),
                outgoing.to_array(),
                style.fillet_radius,
            )?;
            let sweep = arc_span(fillet.start_angle, fillet.end_angle);
            (
                KernelVec2::from(fillet.tangent1),
                KernelVec2::from(fillet.tangent2),
                (sweep * 0.25).tan().copysign(-incoming.cross(outgoing)),
            )
        } else {
            let incoming_ray = KernelCurve::Ray(KernelRay {
                origin: corner.to_array(),
                direction: incoming.to_array(),
            });
            let outgoing_ray = KernelCurve::Ray(KernelRay {
                origin: corner.to_array(),
                direction: outgoing.to_array(),
            });
            let incoming_point = incoming_ray.point_at(style.chamfer_first);
            let outgoing_point = outgoing_ray.point_at(style.chamfer_second);
            (
                KernelVec2::from(incoming_point),
                KernelVec2::from(outgoing_point),
                0.0,
            )
        };
        let incoming_distance = corner.distance(incoming_point);
        let outgoing_distance = corner.distance(outgoing_point);
        if !incoming_point.x.is_finite()
            || !incoming_point.y.is_finite()
            || !outgoing_point.x.is_finite()
            || !outgoing_point.y.is_finite()
            || !incoming_distance.is_finite()
            || !outgoing_distance.is_finite()
            || !bulge.is_finite()
        {
            return None;
        }
        trims.push((
            incoming_point,
            outgoing_point,
            incoming_distance,
            outgoing_distance,
            bulge,
        ));
    }
    for index in 0..4 {
        let next = (index + 1) % 4;
        let side_length = points[index].distance(points[next]);
        let used = trims[index].3 + trims[next].2;
        if used + side_length * 1.0e-9 >= side_length {
            return None;
        }
    }

    let mut vertices = Vec::with_capacity(8);
    for (incoming_point, outgoing_point, _, _, bulge) in trims {
        let incoming = frame.lower([incoming_point.x, incoming_point.y, 0.0]);
        let outgoing = frame.lower([outgoing_point.x, outgoing_point.y, 0.0]);
        vertices.push(KernelVertex::curved([incoming[0], incoming[1]], bulge));
        vertices.push(KernelVertex::straight([outgoing[0], outgoing[1]]));
    }
    Some((
        KernelPolyline {
            vertices,
            closed: true,
        },
        elevation,
    ))
}

fn make_rect_pline(
    corners: [DVec3; 4],
    plane: WorkingPlane,
    style: RectStyle,
) -> Option<EntityType> {
    let (geometry, elevation) = rectangle_polyline(corners, plane, style)?;
    let polyline = LwPolyline {
        vertices: geometry
            .vertices
            .iter()
            .map(|point| {
                let mut vertex = LwVertex::new(Vector2::new(point.position[0], point.position[1]));
                vertex.bulge = point.bulge;
                vertex
            })
            .collect(),
        elevation,
        is_closed: true,
        constant_width: style.width,
        thickness: style.thickness,
        ..Default::default()
    };
    Some(plane.place_entity(EntityType::LwPolyline(polyline)))
}

fn rectangle_wire(corners: [DVec3; 4], plane: WorkingPlane, style: RectStyle) -> Option<WireModel> {
    let (polyline, elevation) = rectangle_polyline(corners, plane, style)?;
    let mut points = KernelCurve::Polyline(polyline).tessellate(8.0);
    if points.len() > 1 && points.first() == points.last() {
        points.pop();
    }
    let points = points
        .into_iter()
        .map(|point| {
            let world = plane.to_world(DVec3::new(point[0], point[1], elevation));
            [world.x, world.y, world.z]
        })
        .collect();
    Some(wire_loop(points))
}

fn wire_loop(pts: Vec<[f64; 3]>) -> WireModel {
    let mut p = pts;
    if let Some(&first) = p.first() {
        p.push(first);
    }
    WireModel::solid_f64("rubber_band".into(), p, WireModel::CYAN, false)
}

// ── Polygon geometry ───────────────────────────────────────────────────────

/// A typed number of polygon sides: a whole number from 3 to 1024, read as a
/// count, so arithmetic works (`2*4`) and `6.5` is refused.
fn polygon_sides(text: &str) -> Option<u32> {
    use crate::entities::entry::{parse_entry, EntryKind};
    parse_entry(text, EntryKind::Count)
        .ok()
        .filter(|n| (3.0..=1024.0).contains(n))
        .map(|n| n as u32)
}

fn poly_verts(
    center: DVec3,
    vertex_r: f64,
    sides: u32,
    start_angle: f64,
    plane: WorkingPlane,
) -> Vec<DVec3> {
    (0..sides)
        .map(|i| {
            let a = start_angle + (i as f64) * TAU / sides as f64;
            center + plane.x * (vertex_r * a.cos()) + plane.y * (vertex_r * a.sin())
        })
        .collect()
}

fn poly_wire(
    center: DVec3,
    vertex_r: f64,
    sides: u32,
    start_angle: f64,
    plane: WorkingPlane,
) -> WireModel {
    let pts: Vec<[f64; 3]> = poly_verts(center, vertex_r, sides, start_angle, plane)
        .into_iter()
        .map(|point| [point.x, point.y, point.z])
        .collect();
    wire_loop(pts)
}

fn angle_xy(from: DVec3, to: DVec3, plane: WorkingPlane) -> f64 {
    plane.angle(from, to).unwrap_or(0.0)
}

fn plane_distance(from: DVec3, to: DVec3, plane: WorkingPlane) -> f64 {
    let delta = plane.vector_to_local(to - from);
    delta.x.hypot(delta.y)
}

// ── Command: Rectangle — Two Corners  (RECT) ──────────────────────────────

#[derive(Clone, Copy)]
enum RectStep {
    FirstCorner,
    Opposite,
    ChamferFirst,
    ChamferSecond,
    Elevation,
    Fillet,
    Thickness,
    Width,
    Rotation,
    /// Rotation's Pick points: the first point, then the second.
    RotationPick(Option<DVec3>),
    AreaValue,
    AreaBasis(f64),
    AreaDimension {
        area: f64,
        by_length: bool,
    },
    DimensionsLength,
    DimensionsWidth(f64),
    PlaceSized {
        width: f64,
        height: f64,
    },
}

pub struct RectCommand {
    step: RectStep,
    first: Option<DVec3>,
    plane: WorkingPlane,
    chamfer_first: f64,
    chamfer_second: f64,
    fillet_radius: f64,
    elevation: f64,
    thickness: f64,
    width: f64,
    rotation_deg: f64,
    /// Signed width/height of the last opposite-corner preview, kept so the
    /// Rotation steps can show the rectangle turning.
    last_size: Option<(f64, f64)>,
    /// HATCH's Rectangle: its prompts, and no Thickness or Width.
    hatch: bool,
}

impl Default for RectCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl RectCommand {
    /// The rectangle HATCH draws as a boundary, with the same modes.
    pub fn for_hatch() -> Self {
        Self {
            hatch: true,
            ..Self::new()
        }
    }

    /// `Current rectangle modes:` while a chamfer, fillet or elevation is set.
    pub fn modes_line(&self) -> Option<String> {
        let length = crate::entities::prompt_values::length;
        let mut modes = Vec::new();
        if self.fillet_radius > 0.0 {
            modes.push(format!("Fillet={}", length(self.fillet_radius)));
        } else if self.chamfer_first > 0.0 || self.chamfer_second > 0.0 {
            modes.push(format!(
                "Chamfer={} x {}",
                length(self.chamfer_first),
                length(self.chamfer_second)
            ));
        }
        if self.elevation != 0.0 {
            modes.push(format!("Elevation={}", length(self.elevation)));
        }
        (!modes.is_empty()).then(|| {
            crate::tr!(
                "hatch-cmd",
                "rect-modes",
                modes = format!("{}  ", modes.join("  "))
            )
        })
    }

    /// The prompt of the current step as HATCH asks it.
    pub fn hatch_prompt(&self) -> String {
        let length = crate::entities::prompt_values::length;
        match self.step {
            RectStep::FirstCorner => crate::tr!("hatch-cmd", "rect-first"),
            RectStep::Opposite | RectStep::PlaceSized { .. } => {
                crate::tr!("hatch-cmd", "rect-other")
            }
            RectStep::ChamferFirst => crate::tr!(
                "hatch-cmd",
                "rect-chamfer-first",
                value = length(self.chamfer_first)
            ),
            RectStep::ChamferSecond => crate::tr!(
                "hatch-cmd",
                "rect-chamfer-second",
                value = length(self.chamfer_second)
            ),
            RectStep::Elevation => crate::tr!(
                "hatch-cmd",
                "rect-elevation",
                value = length(self.elevation)
            ),
            RectStep::Fillet => crate::tr!(
                "hatch-cmd",
                "rect-fillet",
                value = length(self.fillet_radius)
            ),
            RectStep::Thickness | RectStep::Width => self.prompt(),
            RectStep::Rotation => crate::tr!(
                "hatch-cmd",
                "rect-rotation",
                value = crate::entities::prompt_values::direction(self.rotation_deg.to_radians())
            ),
            RectStep::RotationPick(None) => crate::tr!("hatch-cmd", "first-point"),
            RectStep::RotationPick(Some(_)) => crate::tr!("hatch-cmd", "second-point"),
            RectStep::AreaValue => crate::tr!(
                "hatch-cmd",
                "rect-area",
                value = crate::entities::prompt_values::area_value(defaults::get_rect_area())
            ),
            RectStep::AreaBasis(_) => crate::tr!("hatch-cmd", "rect-area-basis"),
            RectStep::AreaDimension {
                by_length: true, ..
            } => crate::tr!(
                "hatch-cmd",
                "rect-area-length",
                value = length(defaults::get_rect_length())
            ),
            RectStep::AreaDimension {
                by_length: false, ..
            } => crate::tr!(
                "hatch-cmd",
                "rect-area-width",
                value = length(defaults::get_rect_side())
            ),
            RectStep::DimensionsLength => crate::tr!(
                "hatch-cmd",
                "rect-length",
                value = length(defaults::get_rect_length())
            ),
            RectStep::DimensionsWidth(_) => crate::tr!(
                "hatch-cmd",
                "rect-width",
                value = length(defaults::get_rect_side())
            ),
        }
    }

    /// The rectangle of `area` (plus what its chamfers or fillets cut off)
    /// that is `value` long or wide, drawn from the first corner along the
    /// rotated axes.
    fn area_dimension(&mut self, area: f64, by_length: bool, value: f64) -> Option<CmdResult> {
        let cut = if self.fillet_radius > 0.0 {
            (4.0 - PI) * self.fillet_radius * self.fillet_radius
        } else {
            2.0 * self.chamfer_first * self.chamfer_second
        };
        let other = (area + cut) / value;
        let (width, height) = if by_length {
            (value, other)
        } else {
            (other, value)
        };
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return None;
        }
        defaults::set_rect_length(width);
        defaults::set_rect_side(height);
        let first = self.first?;
        let rotation = KernelTransform::rotation(self.rotation_deg.to_radians());
        let [ax, ay] = rotation.apply_vector([width, 0.0]);
        let [bx, by] = rotation.apply_vector([0.0, height]);
        let mut local = self.plane.to_local(first);
        local.x += ax + bx;
        local.y += ay + by;
        Some(self.finish(self.plane.to_world(local), Some((width, height))))
    }

    pub fn new() -> Self {
        Self {
            step: RectStep::FirstCorner,
            first: None,
            plane: WorkingPlane::default(),
            chamfer_first: defaults::get_rect_chamfer1().max(0.0),
            chamfer_second: defaults::get_rect_chamfer2().max(0.0),
            fillet_radius: defaults::get_rect_fillet().max(0.0),
            elevation: defaults::get_rect_elevation(),
            thickness: defaults::get_rect_thickness(),
            width: defaults::get_rect_width().max(0.0),
            rotation_deg: defaults::get_rect_rotation(),
            last_size: None,
            hatch: false,
        }
    }

    /// The last previewed rectangle turned to `rotation_deg`.
    fn rotated_preview(&self, rotation_deg: f64) -> Option<WireModel> {
        let (first, (width, height)) = (self.first?, self.last_size?);
        let rotation = KernelTransform::rotation(rotation_deg.to_radians());
        let [dx, dy] = rotation.apply_vector([width, height]);
        let cursor = first + self.plane.vector_to_world(DVec3::new(dx, dy, 0.0));
        let corners = rectangle_corners(first, cursor, self.plane, rotation_deg, None)?;
        rectangle_wire(corners, self.plane, self.style())
    }

    fn style(&self) -> RectStyle {
        RectStyle {
            chamfer_first: self.chamfer_first,
            chamfer_second: self.chamfer_second,
            fillet_radius: self.fillet_radius,
            width: self.width,
            thickness: self.thickness,
        }
    }

    fn finish(&self, cursor: DVec3, fixed_dimensions: Option<(f64, f64)>) -> CmdResult {
        let Some(first) = self.first else {
            return CmdResult::NeedPoint;
        };
        let Some(corners) = rectangle_corners(
            first,
            cursor,
            self.plane,
            self.rotation_deg,
            fixed_dimensions,
        ) else {
            return CmdResult::NeedPoint;
        };
        make_rect_pline(corners, self.plane, self.style())
            .map(|v0| CmdResult::Edit(DocumentEdit::CommitAndExit(v0)))
            .unwrap_or(CmdResult::NeedPoint)
    }
}

impl CadCommand for RectCommand {
    fn name(&self) -> &'static str {
        "RECT"
    }
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }
    fn prompt(&self) -> String {
        match self.step {
            RectStep::FirstCorner => crate::t!("RECT  Specify first corner:").into_owned(),
            RectStep::Opposite => crate::t!("RECT  Specify opposite corner:").into_owned(),
            RectStep::ChamferFirst => crate::tf!(
                "RECT  Specify first chamfer distance <{}>:",
                crate::entities::prompt_values::length(self.chamfer_first)
            )
            .into_owned(),
            RectStep::ChamferSecond => crate::tf!(
                "RECT  Specify second chamfer distance <{}>:",
                crate::entities::prompt_values::length(self.chamfer_second)
            )
            .into_owned(),
            RectStep::Elevation => crate::tf!(
                "RECT  Specify elevation <{}>:",
                crate::entities::prompt_values::length(self.elevation)
            )
            .into_owned(),
            RectStep::Fillet => crate::tf!(
                "RECT  Specify fillet radius <{}>:",
                crate::entities::prompt_values::length(self.fillet_radius)
            )
            .into_owned(),
            RectStep::Thickness => crate::tf!(
                "RECT  Specify thickness <{}>:",
                crate::entities::prompt_values::length(self.thickness)
            )
            .into_owned(),
            RectStep::Width => crate::tf!(
                "RECT  Specify width <{}>:",
                crate::entities::prompt_values::length(self.width)
            )
            .into_owned(),
            RectStep::Rotation => crate::tf!(
                "RECT  Specify rotation angle <{}>:",
                crate::entities::prompt_values::direction(self.rotation_deg.to_radians())
            )
            .into_owned(),
            RectStep::RotationPick(None) => crate::t!("RECT  Specify first point:").into_owned(),
            RectStep::RotationPick(Some(_)) => {
                crate::t!("RECT  Specify second point:").into_owned()
            }
            RectStep::AreaValue => crate::t!("RECT  Specify rectangle area:").into_owned(),
            RectStep::AreaBasis(_) => {
                crate::t!("RECT  Calculate dimensions based on [Length / Width] <Length>:")
                    .into_owned()
            }
            RectStep::AreaDimension {
                by_length: true, ..
            } => crate::t!("RECT  Specify rectangle length:").into_owned(),
            RectStep::AreaDimension {
                by_length: false, ..
            } => crate::t!("RECT  Specify rectangle width:").into_owned(),
            RectStep::DimensionsLength => crate::t!("RECT  Specify rectangle length:").into_owned(),
            RectStep::DimensionsWidth(_) => {
                crate::t!("RECT  Specify rectangle width:").into_owned()
            }
            RectStep::PlaceSized { .. } => {
                crate::t!("RECT  Specify orientation from the first corner:").into_owned()
            }
        }
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        match self.step {
            RectStep::FirstCorner if self.hatch => vec![
                CmdOption::new("Chamfer", "CHAMFER"),
                CmdOption::new("Elevation", "ELEVATION"),
                CmdOption::new("Fillet", "FILLET"),
            ],
            RectStep::Rotation => vec![CmdOption::new("Pick points", "P")],
            RectStep::FirstCorner => vec![
                CmdOption::new("Chamfer", "CHAMFER"),
                CmdOption::new("Elevation", "ELEVATION"),
                CmdOption::new("Fillet", "FILLET"),
                CmdOption::new("Thickness", "THICKNESS"),
                CmdOption::new("Width", "WIDTH"),
            ],
            RectStep::Opposite => vec![
                CmdOption::new("Area", "AREA"),
                CmdOption::new("Dimensions", "DIMENSIONS"),
                CmdOption::new("Rotation", "ROTATION"),
            ],
            RectStep::AreaBasis(_) => vec![
                CmdOption::new("Length", "LENGTH"),
                CmdOption::new("Width", "WIDTH"),
            ],
            _ => vec![],
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        matches!(self.step, RectStep::FirstCorner | RectStep::Opposite)
    }

    fn wants_text_input(&self) -> bool {
        !matches!(self.step, RectStep::PlaceSized { .. })
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let upper = text.trim().to_uppercase();
        match self.step {
            RectStep::FirstCorner => {
                return match upper.as_str() {
                    "C" | "CHAMFER" => {
                        self.step = RectStep::ChamferFirst;
                        Some(CmdResult::NeedPoint)
                    }
                    "E" | "ELEVATION" => {
                        self.step = RectStep::Elevation;
                        Some(CmdResult::NeedPoint)
                    }
                    "F" | "FILLET" => {
                        self.step = RectStep::Fillet;
                        Some(CmdResult::NeedPoint)
                    }
                    "T" | "THICKNESS" | "W" | "WIDTH" if self.hatch => None,
                    "T" | "THICKNESS" => {
                        self.step = RectStep::Thickness;
                        Some(CmdResult::NeedPoint)
                    }
                    "W" | "WIDTH" => {
                        self.step = RectStep::Width;
                        Some(CmdResult::NeedPoint)
                    }
                    _ => None,
                };
            }
            RectStep::Opposite => {
                return match upper.as_str() {
                    "A" | "AREA" => {
                        self.step = RectStep::AreaValue;
                        Some(CmdResult::NeedPoint)
                    }
                    "D" | "DIMENSIONS" => {
                        self.step = RectStep::DimensionsLength;
                        Some(CmdResult::NeedPoint)
                    }
                    "R" | "ROTATION" => {
                        self.step = RectStep::Rotation;
                        Some(CmdResult::NeedPoint)
                    }
                    _ => None,
                };
            }
            RectStep::AreaBasis(area) => {
                return match upper.as_str() {
                    "L" | "LENGTH" => {
                        self.step = RectStep::AreaDimension {
                            area,
                            by_length: true,
                        };
                        Some(CmdResult::NeedPoint)
                    }
                    "W" | "WIDTH" => {
                        self.step = RectStep::AreaDimension {
                            area,
                            by_length: false,
                        };
                        Some(CmdResult::NeedPoint)
                    }
                    _ => None,
                };
            }
            _ => {}
        }

        if matches!(self.step, RectStep::RotationPick(_)) {
            return None;
        }
        if matches!(self.step, RectStep::Rotation) {
            if matches!(upper.as_str(), "P" | "PICK") {
                self.step = RectStep::RotationPick(None);
                return Some(CmdResult::NeedPoint);
            }
            let angle = crate::entities::common::parse_typed_direction(text)?;
            if !angle.is_finite() {
                return None;
            }
            self.rotation_deg = angle.to_degrees();
            defaults::set_rect_rotation(self.rotation_deg);
            self.step = RectStep::Opposite;
            return Some(CmdResult::NeedPoint);
        }
        let value = if matches!(self.step, RectStep::AreaValue) {
            text.trim().replace(',', ".").parse().ok()?
        } else {
            crate::entities::common::parse_typed_length(text)?
        };
        if !value.is_finite() {
            return None;
        }
        match self.step {
            RectStep::ChamferFirst if value >= 0.0 => {
                self.chamfer_first = value;
                defaults::set_rect_chamfer1(value);
                self.step = RectStep::ChamferSecond;
            }
            RectStep::ChamferSecond if value >= 0.0 => {
                self.chamfer_second = value;
                self.fillet_radius = 0.0;
                defaults::set_rect_chamfer2(value);
                defaults::set_rect_fillet(0.0);
                self.step = RectStep::FirstCorner;
            }
            RectStep::Elevation => {
                self.elevation = value;
                defaults::set_rect_elevation(value);
                self.step = RectStep::FirstCorner;
            }
            RectStep::Fillet if value >= 0.0 => {
                self.fillet_radius = value;
                self.chamfer_first = 0.0;
                self.chamfer_second = 0.0;
                defaults::set_rect_fillet(value);
                defaults::set_rect_chamfer1(0.0);
                defaults::set_rect_chamfer2(0.0);
                self.step = RectStep::FirstCorner;
            }
            RectStep::Thickness => {
                self.thickness = value;
                defaults::set_rect_thickness(value);
                self.step = RectStep::FirstCorner;
            }
            RectStep::Width if value >= 0.0 => {
                self.width = value;
                defaults::set_rect_width(value);
                self.step = RectStep::FirstCorner;
            }
            RectStep::AreaValue if value > 0.0 => {
                defaults::set_rect_area(value);
                self.step = RectStep::AreaBasis(value);
            }
            RectStep::AreaDimension { area, by_length } if value > 0.0 => {
                return self.area_dimension(area, by_length, value);
            }
            RectStep::DimensionsLength if value > 0.0 => {
                defaults::set_rect_length(value);
                self.step = RectStep::DimensionsWidth(value);
            }
            RectStep::DimensionsWidth(length) if value > 0.0 => {
                defaults::set_rect_side(value);
                self.step = RectStep::PlaceSized {
                    width: length,
                    height: value,
                };
            }
            RectStep::ChamferFirst
            | RectStep::ChamferSecond
            | RectStep::Fillet
            | RectStep::Width => {
                return crate::command::refuse_value("Value must be positive.");
            }
            RectStep::AreaValue
            | RectStep::AreaDimension { .. }
            | RectStep::DimensionsLength
            | RectStep::DimensionsWidth(_) => {
                return crate::command::refuse_value("Value must be positive and nonzero.");
            }
            _ => return None,
        }
        Some(CmdResult::NeedPoint)
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            RectStep::FirstCorner => {
                let mut local = self.plane.to_local(pt);
                // The Elevation option goes before the point's own height, which
                // is typed or comes from ELEVATION.
                if self.elevation != 0.0 {
                    local.z = self.elevation;
                }
                self.first = Some(self.plane.to_world(local));
                self.step = RectStep::Opposite;
                CmdResult::NeedPoint
            }
            RectStep::Opposite => self.finish(pt, None),
            RectStep::PlaceSized { width, height } => self.finish(pt, Some((width, height))),
            RectStep::Rotation => {
                let Some(first) = self.first else {
                    return CmdResult::NeedPoint;
                };
                let delta = self.plane.vector_to_local(pt - first);
                if delta.x.hypot(delta.y) <= 1.0e-9 {
                    return CmdResult::NeedPoint;
                }
                self.rotation_deg = delta.y.atan2(delta.x).to_degrees();
                defaults::set_rect_rotation(self.rotation_deg);
                self.step = RectStep::Opposite;
                CmdResult::NeedPoint
            }
            RectStep::RotationPick(None) => {
                self.step = RectStep::RotationPick(Some(pt));
                CmdResult::NeedPoint
            }
            RectStep::RotationPick(Some(from)) => {
                let delta = self.plane.vector_to_local(pt - from);
                if delta.x.hypot(delta.y) <= 1.0e-9 {
                    return CmdResult::NeedPoint;
                }
                self.rotation_deg = delta.y.atan2(delta.x).to_degrees();
                defaults::set_rect_rotation(self.rotation_deg);
                self.step = RectStep::Opposite;
                CmdResult::NeedPoint
            }
            _ => CmdResult::NeedPoint,
        }
    }
    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            RectStep::FirstCorner => CmdResult::Cancel,
            RectStep::ChamferFirst => {
                self.step = RectStep::ChamferSecond;
                CmdResult::NeedPoint
            }
            RectStep::ChamferSecond => {
                self.fillet_radius = 0.0;
                defaults::set_rect_fillet(0.0);
                self.step = RectStep::FirstCorner;
                CmdResult::NeedPoint
            }
            RectStep::Elevation | RectStep::Fillet | RectStep::Thickness | RectStep::Width => {
                self.step = RectStep::FirstCorner;
                CmdResult::NeedPoint
            }
            RectStep::Rotation => {
                self.step = RectStep::Opposite;
                CmdResult::NeedPoint
            }
            RectStep::AreaBasis(area) => {
                self.step = RectStep::AreaDimension {
                    area,
                    by_length: true,
                };
                CmdResult::NeedPoint
            }
            // Enter takes the value shown in angle brackets.
            RectStep::AreaValue => {
                self.step = RectStep::AreaBasis(defaults::get_rect_area());
                CmdResult::NeedPoint
            }
            RectStep::AreaDimension { area, by_length } => {
                let value = if by_length {
                    defaults::get_rect_length()
                } else {
                    defaults::get_rect_side()
                };
                self.area_dimension(area, by_length, value)
                    .unwrap_or(CmdResult::NeedPoint)
            }
            RectStep::DimensionsLength => {
                self.step = RectStep::DimensionsWidth(defaults::get_rect_length());
                CmdResult::NeedPoint
            }
            RectStep::DimensionsWidth(length) => {
                self.step = RectStep::PlaceSized {
                    width: length,
                    height: defaults::get_rect_side(),
                };
                CmdResult::NeedPoint
            }
            _ => CmdResult::NeedPoint,
        }
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let first = self.first?;
        let fixed_dimensions = match self.step {
            RectStep::PlaceSized { width, height } => Some((width, height)),
            RectStep::Opposite => None,
            _ => return None,
        };
        let corners =
            rectangle_corners(first, pt, self.plane, self.rotation_deg, fixed_dimensions)?;
        if fixed_dimensions.is_none() {
            let rotation = KernelTransform::rotation(-self.rotation_deg.to_radians());
            let delta = self.plane.vector_to_local(pt - first);
            let [width, height] = rotation.apply_vector([delta.x, delta.y]);
            self.last_size = Some((width, height));
        }
        rectangle_wire(corners, self.plane, self.style())
    }
    fn on_preview_wires(&mut self, pt: DVec3) -> Vec<WireModel> {
        let from = match self.step {
            RectStep::Rotation => self.first,
            RectStep::RotationPick(from) => from,
            _ => return self.on_mouse_move(pt).into_iter().collect(),
        };
        let Some(from) = from else {
            return self.rotated_preview(self.rotation_deg).into_iter().collect();
        };
        let delta = self.plane.vector_to_local(pt - from);
        let angle = if delta.x.hypot(delta.y) > 1.0e-9 {
            delta.y.atan2(delta.x).to_degrees()
        } else {
            self.rotation_deg
        };
        self.rotated_preview(angle)
            .into_iter()
            .chain(std::iter::once(wire_seg(from, pt)))
            .collect()
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for RectCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        match self.step {
            RectStep::Rotation => crate::command::DynField::Angle,
            RectStep::RotationPick(_) => crate::command::DynField::Point,
            RectStep::ChamferFirst
            | RectStep::ChamferSecond
            | RectStep::Elevation
            | RectStep::Fillet
            | RectStep::Thickness
            | RectStep::Width
            | RectStep::AreaValue
            | RectStep::AreaBasis(_)
            | RectStep::AreaDimension { .. }
            | RectStep::DimensionsLength
            | RectStep::DimensionsWidth(_) => crate::command::DynField::Scalar,
            _ => crate::command::DynField::Point,
        }
    }
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        if !matches!(self.step, RectStep::Opposite) {
            return None;
        }
        // A rotated rectangle hands its width direction as the reference, so
        // W/H measure along its own sides.
        let rotated = self.rotation_deg.abs() > 1.0e-9;
        let rotation = self.rotation_deg.to_radians();
        let width_dir = DVec3::new(rotation.cos(), rotation.sin(), 0.0);
        self.first.map(|first| DynSpec {
            anchor: DynAnchor::Point(first),
            fields: vec![
                DynFieldSpec::new(DynRole::Width),
                DynFieldSpec::new(DynRole::Height),
            ],
            guide: DynGuide::RectSides,
            ref_point: rotated.then(|| first + self.plane.vector_to_world(width_dir)),
        })
    }
}

// ── Command: Rectangle — Rotated  (RECT_ROT) ──────────────────────────────
//   Step 0: pick corner A
//   Step 1: pick adjacent corner B  (defines one edge direction + length)
//   Step 2: pick height point  (perpendicular offset from the A-B edge)

pub struct RectRotCommand {
    step: u8,
    a: DVec3,
    b: DVec3,
    plane: WorkingPlane,
}

impl Default for RectRotCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl RectRotCommand {
    pub fn new() -> Self {
        Self {
            step: 0,
            a: DVec3::ZERO,
            b: DVec3::ZERO,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for RectRotCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "RECT_ROT"
    }
    fn prompt(&self) -> String {
        match self.step {
            0 => crate::t!("RECT ROT  Specify first corner:").into_owned(),
            1 => crate::t!("RECT ROT  Specify adjacent corner (defines edge direction):")
                .into_owned(),
            _ => crate::t!("RECT ROT  Specify height (perpendicular pick):").into_owned(),
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            0 => {
                self.a = pt;
                self.step = 1;
                CmdResult::NeedPoint
            }
            1 => {
                if plane_distance(self.a, pt, self.plane) <= 1.0e-9 {
                    return CmdResult::NeedPoint;
                }
                self.b = pt;
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => {
                let (a, b, pt) = (
                    self.plane.to_local(self.a),
                    self.plane.to_local(self.b),
                    self.plane.to_local(pt),
                );
                let dir = (b - a).normalize_or_zero();
                let perp = DVec3::new(-dir.y, dir.x, 0.0);
                let h = (pt - b).dot(perp); // signed height
                if h.abs() <= 1.0e-9 {
                    return CmdResult::NeedPoint;
                }
                let c = b + perp * h;
                let d = a + perp * h;
                let corners = [a, b, c, d].map(|point| self.plane.to_world(point));
                CmdResult::Edit(DocumentEdit::CommitAndExit(make_pline(&corners, self.plane)))
            }
        }
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        match self.step {
            1 => Some(wire_seg(self.a, pt)),
            2 => {
                let (a, b, pt) = (
                    self.plane.to_local(self.a),
                    self.plane.to_local(self.b),
                    self.plane.to_local(pt),
                );
                let dir = (b - a).normalize_or_zero();
                let perp = DVec3::new(-dir.y, dir.x, 0.0);
                let h = (pt - b).dot(perp);
                let c = b + perp * h;
                let d = a + perp * h;
                let points = [a, b, c, d].map(|point| self.plane.to_world(point));
                Some(wire_loop(
                    points.into_iter().map(|p| [p.x, p.y, p.z]).collect(),
                ))
            }
            _ => None,
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for RectRotCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Step 0: corner A (point). Step 1: adjacent corner — the base edge,
        // needs direction + length (legacy polar). Step 2: height — measured
        // square to the fixed base edge A→B, so show the perpendicular drop
        // and take the perpendicular distance (no angle).
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.b),
            fields: vec![DynFieldSpec::new(DynRole::Distance)],
            guide: DynGuide::PerpDim,
            ref_point: Some(self.a),
        })
    }
    fn dyn_live_value(&self, cursor: DVec3) -> Option<f64> {
        // Live height = perpendicular distance from the cursor to the base edge.
        (self.step == 2).then(|| {
            let dir = self
                .plane
                .vector_to_local(self.b - self.a)
                .normalize_or_zero();
            let perp = DVec3::new(-dir.y, dir.x, 0.0);
            self.plane.vector_to_local(cursor - self.b).dot(perp).abs()
        })
    }
}

// ── Command: Rectangle — Center  (RECT_CEN) ───────────────────────────────
//   Step 0: pick center
//   Step 1: pick any corner  (half-width = |cx|, half-height = |cy|)

pub struct RectCenCommand {
    center: Option<DVec3>,
    plane: WorkingPlane,
}

impl Default for RectCenCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl RectCenCommand {
    pub fn new() -> Self {
        Self {
            center: None,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for RectCenCommand {
    fn name(&self) -> &'static str {
        "RECT_CEN"
    }
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }
    fn prompt(&self) -> String {
        if self.center.is_none() {
            t!("RECT CEN  Specify center point:").into_owned()
        } else {
            t!("RECT CEN  Specify corner point:").into_owned()
        }
    }
    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.center {
            None => {
                self.center = Some(pt);
                CmdResult::NeedPoint
            }
            Some(c) => {
                let delta = self.plane.vector_to_local(pt - c);
                if delta.x.abs() <= 1.0e-9 || delta.y.abs() <= 1.0e-9 {
                    return CmdResult::NeedPoint;
                }
                let q = ucs_box_around_center(c, pt, self.plane);
                CmdResult::Edit(DocumentEdit::CommitAndExit(make_pline(&q, self.plane)))
            }
        }
    }
    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        let c = self.center?;
        let q = ucs_box_around_center(c, pt, self.plane);
        Some(wire_loop(vec![
            [q[0].x, q[0].y, q[0].z],
            [q[1].x, q[1].y, q[1].z],
            [q[2].x, q[2].y, q[2].z],
            [q[3].x, q[3].y, q[3].z],
        ]))
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for RectCenCommand {
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Corner from the centre gives the half-width / half-height; show them
        // on dotted axis legs out of the centre.
        self.center.map(|c| DynSpec {
            anchor: DynAnchor::Point(c),
            fields: vec![
                DynFieldSpec::new(DynRole::Width),
                DynFieldSpec::new(DynRole::Height),
            ],
            guide: DynGuide::AxisDelta,
            ref_point: None,
        })
    }
}

// ── Command: Polygon — Inscribed  (POLY) ──────────────────────────────────
//   Type number of sides (default 6) → pick center → pick vertex
//   Vertices lie ON the circle of the picked radius.

pub struct PolyCommand {
    sides: u32,
    /// 0 sides, 1 centre (or Edge), 2 inscribed/circumscribed, 3 radius.
    step: u8,
    center: DVec3,
    circumscribed: bool,
    plane: WorkingPlane,
}

thread_local! {
    /// The inscribed/circumscribed choice is offered as the default next
    /// time (commands run on the UI thread).
    static POLYGON_CIRCUMSCRIBED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl Default for PolyCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl PolyCommand {
    pub fn new() -> Self {
        Self {
            sides: defaults::get_polygon_sides() as u32,
            step: 0,
            center: DVec3::ZERO,
            circumscribed: POLYGON_CIRCUMSCRIBED.get(),
            plane: WorkingPlane::default(),
        }
    }

    fn choose(&mut self, circumscribed: bool) {
        self.circumscribed = circumscribed;
        POLYGON_CIRCUMSCRIBED.set(circumscribed);
        self.step = 3;
    }

    /// Vertex radius and first-vertex angle for a radius picked at `pt`: a
    /// vertex there when inscribed, an edge midpoint when circumscribed.
    fn picked(&self, pt: DVec3) -> (f64, f64) {
        let r = plane_distance(self.center, pt, self.plane);
        let a = angle_xy(self.center, pt, self.plane);
        if self.circumscribed {
            let half = PI / self.sides as f64;
            (r / half.cos(), a + half)
        } else {
            (r, a)
        }
    }

    /// A typed radius sets the size with the bottom edge level.
    fn typed(&self, r: f64) -> (f64, f64) {
        let half = PI / self.sides as f64;
        let vertex_r = if self.circumscribed {
            r / half.cos()
        } else {
            r
        };
        (vertex_r, -PI / 2.0 + half)
    }
}

impl CadCommand for PolyCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "POLY"
    }

    fn wants_text_input(&self) -> bool {
        matches!(self.step, 0 | 2)
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        use crate::command::CmdOption;
        match self.step {
            1 => vec![CmdOption::new("Edge", "E")],
            2 => vec![
                CmdOption::new("Inscribed in circle", "I"),
                CmdOption::new("Circumscribed about circle", "C"),
            ],
            _ => vec![],
        }
    }

    fn point_step_accepts_keywords(&self) -> bool {
        self.step == 1
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().to_uppercase();
        match self.step {
            0 => {
                // The earlier shortcuts to the variant commands still work.
                match word.as_str() {
                    "C" | "CIRCUMSCRIBED" => return Some(CmdResult::Dispatch("POLY_C".into())),
                    "E" | "EDGE" => return Some(CmdResult::Dispatch("POLY_E".into())),
                    _ => {}
                }
                match polygon_sides(&word) {
                    Some(n) => {
                        self.sides = n;
                        defaults::set_polygon_sides(n as f64);
                        self.step = 1;
                    }
                    _ if word.is_empty() => self.step = 1,
                    _ => return crate::command::refuse_count(3, 1024),
                }
                Some(CmdResult::NeedPoint)
            }
            1 => match word.as_str() {
                "E" | "EDGE" => Some(CmdResult::Dispatch("_POLY_E_EDGE".into())),
                _ => None,
            },
            2 => {
                match word.as_str() {
                    "I" | "INSCRIBED" => self.choose(false),
                    "C" | "CIRCUMSCRIBED" => self.choose(true),
                    "" => self.choose(self.circumscribed),
                    _ => return crate::command::refuse_value("Invalid option keyword."),
                }
                Some(CmdResult::NeedPoint)
            }
            _ => {
                let r = crate::entities::common::parse_typed_length(&word)?;
                if r <= 0.0 {
                    return crate::command::refuse_value("Value must be positive and nonzero.");
                }
                let (vertex_r, start) = self.typed(r);
                let vertices = poly_verts(self.center, vertex_r, self.sides, start, self.plane);
                Some(CmdResult::Edit(DocumentEdit::CommitAndExit(make_pline(&vertices, self.plane))))
            }
        }
    }

    fn prompt(&self) -> String {
        match self.step {
            0 => crate::tf!("POLYGON  Enter number of sides <{}>:", self.sides).into_owned(),
            1 => crate::t!("POLYGON  Specify center of polygon or [Edge]:").into_owned(),
            2 => {
                let default = if self.circumscribed { "C" } else { "I" };
                crate::tf!(
                    "POLYGON  Enter an option [Inscribed in circle/Circumscribed about circle] <{}>:",
                    default
                )
                .into_owned()
            }
            _ => crate::t!("POLYGON  Specify radius of circle:").into_owned(),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            0 | 1 => {
                // A click at the sides prompt keeps the side count.
                self.center = pt;
                self.step = 2;
                CmdResult::NeedPoint
            }
            2 => {
                // A pick here takes the default option as the radius point.
                self.step = 3;
                self.on_point(pt)
            }
            _ => {
                let (vertex_r, start) = self.picked(pt);
                let vertices = poly_verts(self.center, vertex_r, self.sides, start, self.plane);
                CmdResult::Edit(DocumentEdit::CommitAndExit(make_pline(&vertices, self.plane)))
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        match self.step {
            0 => {
                self.step = 1;
                CmdResult::NeedPoint
            }
            2 => {
                self.choose(self.circumscribed);
                CmdResult::NeedPoint
            }
            _ => CmdResult::Cancel,
        }
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        if self.step < 2 {
            return None;
        }
        let (vertex_r, start) = self.picked(pt);
        Some(poly_wire(
            self.center,
            vertex_r,
            self.sides,
            start,
            self.plane,
        ))
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for PolyCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        if matches!(self.step, 0 | 2) {
            crate::command::DynField::Scalar
        } else {
            crate::command::DynField::Point
        }
    }
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Radius from the centre + rotation angle.
        (self.step == 3).then(|| DynSpec {
            anchor: DynAnchor::Point(self.center),
            fields: vec![
                DynFieldSpec::new(DynRole::Radius),
                DynFieldSpec::new(DynRole::Angle),
            ],
            guide: DynGuide::Polar,
            ref_point: None,
        })
    }
}

// ── Command: Polygon — Circumscribed  (POLY_C) ────────────────────────────
//   Type sides → pick center → pick edge-midpoint (on the inscribed circle).
//   vertex_radius = inradius / cos(π/N).

pub struct PolyCCommand {
    sides: u32,
    step: u8,
    center: DVec3,
    plane: WorkingPlane,
}

impl Default for PolyCCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl PolyCCommand {
    pub fn new() -> Self {
        Self {
            sides: defaults::get_polygon_sides() as u32,
            step: 0,
            center: DVec3::ZERO,
            plane: WorkingPlane::default(),
        }
    }
}

impl CadCommand for PolyCCommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "POLY_C"
    }

    fn wants_text_input(&self) -> bool {
        self.step == 0
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.step != 0 {
            return None;
        }
        if !text.trim().is_empty() {
            let Some(n) = polygon_sides(text) else {
                return crate::command::refuse_count(3, 1024);
            };
            self.sides = n;
            defaults::set_polygon_sides(n as f64);
        }
        self.step = 1;
        Some(CmdResult::NeedPoint)
    }

    fn prompt(&self) -> String {
        match self.step {
            0 => crate::tf!("POLYGON C  Enter number of sides <{}>:", self.sides).into_owned(),
            1 => crate::tf!("POLYGON C  Specify center [{} sides]:", self.sides).into_owned(),
            _ => crate::tf!(
                "POLYGON C  Specify edge-midpoint radius [{} sides circumscribed]:",
                self.sides
            )
            .into_owned(),
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            0 => {
                self.center = pt;
                self.step = 2;
                CmdResult::NeedPoint
            }
            1 => {
                self.center = pt;
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => {
                let inradius = plane_distance(self.center, pt, self.plane);
                let vr = inradius / (PI / self.sides as f64).cos();
                // The picked pt is at the midpoint of an edge; the vertex is
                // offset by half a sector (π/N) from that direction.
                let edge_angle = angle_xy(self.center, pt, self.plane);
                let sa = edge_angle + PI / self.sides as f64;
                let vertices = poly_verts(self.center, vr, self.sides, sa, self.plane);
                CmdResult::Edit(DocumentEdit::CommitAndExit(make_pline(&vertices, self.plane)))
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.step == 0 {
            self.step = 1;
            return CmdResult::NeedPoint;
        }
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        if self.step < 2 {
            return None;
        }
        let inradius = plane_distance(self.center, pt, self.plane);
        let vr = inradius / (PI / self.sides as f64).cos();
        let sa = angle_xy(self.center, pt, self.plane) + PI / self.sides as f64;
        Some(poly_wire(self.center, vr, self.sides, sa, self.plane))
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for PolyCCommand {
    fn dyn_field(&self) -> crate::command::DynField {
        if self.step == 0 {
            crate::command::DynField::Scalar
        } else {
            crate::command::DynField::Point
        }
    }
    fn dyn_spec(&self) -> Option<crate::command::DynSpec> {
        use crate::command::{DynAnchor, DynFieldSpec, DynGuide, DynRole, DynSpec};
        // Edge-midpoint distance (apothem) from the centre + rotation.
        (self.step == 2).then(|| DynSpec {
            anchor: DynAnchor::Point(self.center),
            fields: vec![
                DynFieldSpec::new(DynRole::Radius),
                DynFieldSpec::new(DynRole::Angle),
            ],
            guide: DynGuide::Polar,
            ref_point: None,
        })
    }
}

// ── Command: Polygon — Edge  (POLY_E) ─────────────────────────────────────
//   Type sides → pick edge start A → pick edge end B.
//   Center is computed from the edge and the polygon geometry.

pub struct PolyECommand {
    sides: u32,
    step: u8,
    a: DVec3,
    plane: WorkingPlane,
}

impl Default for PolyECommand {
    fn default() -> Self {
        Self::new()
    }
}

impl PolyECommand {
    pub fn new() -> Self {
        Self {
            sides: defaults::get_polygon_sides() as u32,
            step: 0,
            a: DVec3::ZERO,
            plane: WorkingPlane::default(),
        }
    }

    /// POLYGON's Edge option: the side count is already set, so the first
    /// edge endpoint comes next.
    pub fn at_first_endpoint() -> Self {
        Self {
            step: 1,
            ..Self::new()
        }
    }
}

impl CadCommand for PolyECommand {
    fn set_working_plane(&mut self, plane: WorkingPlane) {
        self.plane = plane;
    }

    fn name(&self) -> &'static str {
        "POLY_E"
    }

    fn wants_text_input(&self) -> bool {
        self.step == 0
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if self.step != 0 {
            return None;
        }
        if !text.trim().is_empty() {
            let Some(n) = polygon_sides(text) else {
                return crate::command::refuse_count(3, 1024);
            };
            self.sides = n;
            defaults::set_polygon_sides(n as f64);
        }
        self.step = 1;
        Some(CmdResult::NeedPoint)
    }

    fn prompt(&self) -> String {
        match self.step {
            0 => {
                let n = self.sides;
                t!("POLYGON E  Enter number of sides <%{n}>:", n = n).into_owned()
            }
            1 => {
                let n = self.sides;
                t!(
                    "POLYGON E  Specify first endpoint of edge [%{n} sides]:",
                    n = n
                )
                .into_owned()
            }
            _ => {
                let n = self.sides;
                t!(
                    "POLYGON E  Specify second endpoint of edge [%{n} sides]:",
                    n = n
                )
                .into_owned()
            }
        }
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.step {
            0 => {
                self.a = pt;
                self.step = 2;
                CmdResult::NeedPoint
            }
            1 => {
                self.a = pt;
                self.step = 2;
                CmdResult::NeedPoint
            }
            _ => {
                if let Some((center, vr, sa)) = edge_poly_params(self.a, pt, self.sides, self.plane)
                {
                    let vertices = poly_verts(center, vr, self.sides, sa, self.plane);
                    CmdResult::Edit(DocumentEdit::CommitAndExit(make_pline(&vertices, self.plane)))
                } else {
                    CmdResult::Cancel
                }
            }
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        if self.step == 0 {
            self.step = 1;
            return CmdResult::NeedPoint;
        }
        CmdResult::Cancel
    }
    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, pt: DVec3) -> Option<WireModel> {
        if self.step < 2 {
            return None;
        }
        if let Some((center, vr, sa)) = edge_poly_params(self.a, pt, self.sides, self.plane) {
            Some(poly_wire(center, vr, self.sides, sa, self.plane))
        } else {
            Some(wire_seg(self.a, pt))
        }
    }

    fn dynamic_input(&self) -> Option<&dyn crate::command::DynamicInput> {
        Some(self)
    }
}

impl crate::command::DynamicInput for PolyECommand {
    fn dyn_field(&self) -> crate::command::DynField {
        if self.step == 0 {
            crate::command::DynField::Scalar
        } else {
            crate::command::DynField::Point
        }
    }
}

/// Compute polygon center, vertex-radius and start-angle from two edge endpoints.
/// The polygon is placed on the left side of A→B (CCW convention).
fn edge_poly_params(
    a: DVec3,
    b: DVec3,
    sides: u32,
    plane: WorkingPlane,
) -> Option<(DVec3, f64, f64)> {
    let (a, b) = (plane.to_local(a), plane.to_local(b));
    let edge_len = a.distance(b);
    if edge_len < 1e-6 {
        return None;
    }
    // vertex_radius = edge_len / (2 * sin(π/N))
    let vr = edge_len / (2.0 * (PI / sides as f64).sin());
    // inradius = vr * cos(π/N) = edge_len / (2 * tan(π/N))
    let inradius = vr * (PI / sides as f64).cos();
    // Center: on the left perpendicular bisector of A→B
    let dir = (b - a) / edge_len;
    let perp = DVec3::new(-dir.y, dir.x, 0.0); // CCW left
    let mid = (a + b) * 0.5;
    let center = mid + perp * inradius;
    // First vertex = A
    let center_world = plane.to_world(center);
    let sa = angle_xy(center_world, plane.to_world(a), plane);
    Some((center_world, vr, sa))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn polygon_variants_share_last_valid_side_count() {
        let mut inscribed = PolyCommand::new();
        let _ = inscribed.on_text_input("7");
        assert_eq!(PolyCCommand::new().sides, 7);
        assert_eq!(PolyECommand::new().sides, 7);

        let mut circumscribed = PolyCCommand::new();
        let _ = circumscribed.on_text_input("8");
        assert_eq!(PolyCommand::new().sides, 8);
        assert_eq!(PolyECommand::new().sides, 8);

        let mut edge = PolyECommand::new();
        let _ = edge.on_text_input("9");
        assert_eq!(PolyCommand::new().sides, 9);
        assert_eq!(PolyCCommand::new().sides, 9);

        let _ = edge.on_text_input("2");
        assert_eq!(PolyCommand::new().sides, 9);
    }

    /// RECT's defaults and its modes line use the drawing's units, not `{:.4}`.
    #[test]
    fn rect_values_show_in_the_drawing_units() {
        use crate::entities::common::{set_unit_context, unit_context, UnitContext};
        let saved = unit_context();
        set_unit_context(UnitContext {
            lunits: 4,
            luprec: 4,
            ..saved
        });
        let rect = RectCommand {
            step: RectStep::Fillet,
            fillet_radius: 9.0,
            elevation: 18.0,
            ..RectCommand::new()
        };
        let prompt = rect.prompt();
        let modes = rect.modes_line();
        set_unit_context(saved);
        assert_eq!(prompt, "RECT  Specify fillet radius <9\">:");
        let modes = modes.expect("a fillet and an elevation are set");
        assert!(modes.contains("Fillet=9\""), "{modes}");
        assert!(modes.contains("Elevation=1'-6\""), "{modes}");
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration { names: &["POLY_C"] }); // PolyCCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["POLY", "POLYGON"]
}); // PolyCommand
inventory::submit!(crate::command::CommandRegistration { names: &["POLY_E"] }); // PolyECommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["RECT_CEN"]
}); // RectCenCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["RECT", "RECTANG"]
}); // RectCommand
inventory::submit!(crate::command::CommandRegistration {
    names: &["RECT_ROT"]
}); // RectRotCommand

inventory::submit!(crate::command::CommandStart::new(
    &["POLY", "POLYGON"],
    || Box::new(PolyCommand::new())
));

inventory::submit!(crate::command::CommandStart::new(&["POLY_C"], || Box::new(
    PolyCCommand::new()
)));
