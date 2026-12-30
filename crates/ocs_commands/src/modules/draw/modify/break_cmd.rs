// BREAK command — remove a portion of a line, a ray, a curve or a polyline.
//
// Workflow:
//   1. Click to select the entity AND set the first break point.
//   2. Click a second break point.
//   The segment between the two points (going CCW for arcs/circles) is removed.
//
//   BREAK @ (at-sign as second point) → Break at a single point (splits without gap).

use crate::modules::draw::modify::spline_ops::{open_curve, open_piece};
use crate::t;
use document::entities::{
    Arc as ArcEnt, Ellipse as EllipseEnt, Line as LineEnt, LwPolyline, Ray as RayEnt,
    Spline as SplineEnt, XLine as XLineEnt,
};
use document::types::Vector3;
use document::{EntityType, Handle};
use glam::DVec3;
use ocs_geom::space::NurbsCurve3;

use crate::command::{CadCommand, CmdResult};
use crate::scene::model::wire_model::WireModel;
use crate::command::result::DocumentEdit;

// ── Ribbon definition ──────────────────────────────────────────────────────

// ── Geometry ───────────────────────────────────────────────────────────────

/// Whether [`break_entity`] can cut this kind of object.
fn is_breakable(entity: &EntityType) -> bool {
    if let EntityType::Polyline3D(p) = entity {
        // The vertices of a smoothed one also hold its control frame.
        return p.vertices.len() > 1
            && !p.flags.spline_fit
            && !p.flags.is_3d_mesh
            && !p.flags.is_polyface_mesh;
    }
    matches!(
        entity,
        EntityType::Line(_)
            | EntityType::Ray(_)
            | EntityType::XLine(_)
            | EntityType::Arc(_)
            | EntityType::Circle(_)
            | EntityType::LwPolyline(_)
            | EntityType::Ellipse(_)
            | EntityType::Spline(_)
    )
}

/// Whether the object is a full circle or ellipse: cut at one point it would
/// be an arc whose ends meet, which cannot be told from the whole.
fn is_full_conic(entity: &EntityType) -> bool {
    match entity {
        EntityType::Circle(_) => true,
        EntityType::Ellipse(e) => {
            (e.end_parameter - e.start_parameter).abs() >= std::f64::consts::TAU - 1e-9
        }
        _ => false,
    }
}

/// Break `entity` between world-space points `p1` and `p2`, `up` being the
/// height axis of the UCS they were given in.
/// Returns the replacement entities (empty vec means "erase, no replacement").
pub fn break_entity(
    entity: &EntityType,
    p1: DVec3,
    p2: DVec3,
    up: DVec3,
) -> Option<Vec<EntityType>> {
    match entity {
        EntityType::Line(line) => Some(break_line(line, p1, p2, up)),
        EntityType::Ray(ray) => Some(break_ray(ray, p1, p2, up)),
        EntityType::XLine(line) => Some(break_xline(line, p1, p2, up)),
        EntityType::Arc(arc) => Some(break_arc(arc, p1, p2)),
        EntityType::Circle(c) => Some(break_circle(c, p1, p2)),
        EntityType::LwPolyline(p) => Some(break_lwpolyline(p, p1, p2)),
        EntityType::Ellipse(e) => Some(break_ellipse(e, p1, p2)),
        EntityType::Spline(s) => Some(break_spline(s, p1, p2, up)),
        EntityType::Polyline3D(p) if is_breakable(entity) => Some(break_polyline3d(p, p1, p2, up)),
        _ => None,
    }
}

/// How far along `dir` from `start` the point lies, 1 being the end of `dir`,
/// and its distance from there. A point beside a sloping line stands for the
/// place it covers when looking along `up`: the line's own height is not known
/// to whoever clicks or types it. One on the line is taken as it is.
fn along_straight(start: DVec3, dir: DVec3, point: DVec3, up: DVec3) -> (f64, f64) {
    let nearest = |dir: DVec3, to: DVec3| {
        let t = to.dot(dir) / dir.length_squared();
        (t, (dir * t - to).length())
    };
    let to = point - start;
    let spatial = nearest(dir, to);
    let flat = dir.reject_from(up);
    let on_it = spatial.1 <= 1e-9 * (1.0 + start.abs().max_element() + dir.length());
    if on_it || flat.length_squared() <= 1e-18 * dir.length_squared() {
        return spatial;
    }
    nearest(flat, to.reject_from(up))
}

/// A line that takes over the properties of `common`.
fn line_from(common: &document::entities::EntityCommon, start: DVec3, end: DVec3) -> EntityType {
    let mut line = LineEnt::from_points(vec3_to_v3(start), vec3_to_v3(end));
    line.common = common.clone();
    line.common.handle = Handle::NULL;
    EntityType::Line(line)
}

/// Break a ray: a line up to the first point and a ray from the second.
fn break_ray(ray: &RayEnt, p1: DVec3, p2: DVec3, up: DVec3) -> Vec<EntityType> {
    let base = DVec3::new(ray.base_point.x, ray.base_point.y, ray.base_point.z);
    let dir = DVec3::new(ray.direction.x, ray.direction.y, ray.direction.z);
    if dir.length_squared() < 1e-24 {
        return vec![EntityType::Ray(ray.clone())];
    }
    let (t1, _) = along_straight(base, dir, p1, up);
    let (t2, _) = along_straight(base, dir, p2, up);
    let (near, far) = (t1.min(t2).max(0.0), t1.max(t2).max(0.0));
    let mut result = Vec::new();
    if (dir * near).length() > 1e-6 {
        result.push(line_from(&ray.common, base, base + dir * near));
    }
    let mut rest = ray.clone();
    rest.common.handle = Handle::NULL;
    rest.base_point = vec3_to_v3(base + dir * far);
    result.push(EntityType::Ray(rest));
    result
}

/// Break a construction line: two rays that point away from each other.
fn break_xline(line: &XLineEnt, p1: DVec3, p2: DVec3, up: DVec3) -> Vec<EntityType> {
    let base = DVec3::new(line.base_point.x, line.base_point.y, line.base_point.z);
    let dir = DVec3::new(line.direction.x, line.direction.y, line.direction.z);
    if dir.length_squared() < 1e-24 {
        return vec![EntityType::XLine(line.clone())];
    }
    let (t1, _) = along_straight(base, dir, p1, up);
    let (t2, _) = along_straight(base, dir, p2, up);
    [(t1.min(t2), -dir), (t1.max(t2), dir)]
        .into_iter()
        .map(|(t, dir_out)| {
            let mut ray = RayEnt::new(vec3_to_v3(base + dir * t), vec3_to_v3(dir_out));
            ray.common = line.common.clone();
            ray.common.handle = Handle::NULL;
            EntityType::Ray(ray)
        })
        .collect()
}

fn break_line(line: &LineEnt, p1: DVec3, p2: DVec3, up: DVec3) -> Vec<EntityType> {
    let s = DVec3::new(line.start.x, line.start.y, line.start.z);
    let e = DVec3::new(line.end.x, line.end.y, line.end.z);
    let dir = e - s;
    let len2 = dir.length_squared();
    if len2 < 1e-12 {
        return vec![];
    }
    let (t1, _) = along_straight(s, dir, p1, up);
    let (t2, _) = along_straight(s, dir, p2, up);
    let (ta, tb) = if t1 <= t2 { (t1, t2) } else { (t2, t1) };
    let ta = ta.clamp(0.0, 1.0);
    let tb = tb.clamp(0.0, 1.0);

    // Single-point break (ta ≈ tb): split into two coincident-endpoint lines
    let pa = world_to_dxf(s + dir * ta);
    let pb = world_to_dxf(s + dir * tb);
    let start = world_to_dxf(s);
    let end = world_to_dxf(e);

    let mut result = Vec::new();
    // First segment: start → pa
    if (pa - start).length() > 1e-6 {
        let mut ent = line.clone();
        ent.common.handle = Handle::NULL;
        ent.start = vec3_to_v3(start);
        ent.end = vec3_to_v3(pa);
        result.push(EntityType::Line(ent));
    }
    // Second segment: pb → end
    if (end - pb).length() > 1e-6 {
        let mut ent = line.clone();
        ent.common.handle = Handle::NULL;
        ent.start = vec3_to_v3(pb);
        ent.end = vec3_to_v3(end);
        result.push(EntityType::Line(ent));
    }
    result
}

/// The place on the chain nearest to `point`: segment index plus fraction. A
/// point beside the chain is measured looking along `up`, as on a line, and by
/// its height on a segment that runs along `up`.
fn nearest_on_chain(chain: &[DVec3], point: DVec3, up: DVec3) -> f64 {
    let nearest = |flat: bool| {
        let seen = |v: DVec3| if flat { v.reject_from(up) } else { v };
        let mut best = (f64::INFINITY, 0.0);
        for (index, pair) in chain.windows(2).enumerate() {
            let mut along = seen(pair[1] - pair[0]);
            let mut to = seen(point - pair[0]);
            if along.length_squared() <= 1e-18 * (pair[1] - pair[0]).length_squared() {
                (along, to) = (pair[1] - pair[0], point - pair[0]);
            }
            let length2 = along.length_squared();
            let t = if length2 > 0.0 {
                (to.dot(along) / length2).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let distance = (along * t - to).length();
            if distance < best.0 {
                best = (distance, index as f64 + t);
            }
        }
        best
    };
    let spatial = nearest(false);
    let size = chain.iter().fold(1.0f64, |size, v| size.max(v.abs().max_element()));
    if spatial.0 <= 1e-9 * size {
        spatial.1
    } else {
        nearest(true).1
    }
}

/// Break a 3D polyline. An open one keeps what lies outside the two points; a
/// closed one keeps the way round from the second point to the first, or two
/// pieces that meet at its start when both points are the same.
fn break_polyline3d(
    p: &document::entities::Polyline3D,
    p1: DVec3,
    p2: DVec3,
    up: DVec3,
) -> Vec<EntityType> {
    let mut chain: Vec<DVec3> = p
        .vertices
        .iter()
        .map(|v| DVec3::new(v.position.x, v.position.y, v.position.z))
        .collect();
    if p.flags.closed {
        chain.push(chain[0]);
    }
    let end = (chain.len() - 1) as f64;
    let (a, b) = (nearest_on_chain(&chain, p1, up), nearest_on_chain(&chain, p2, up));
    let at = |t: f64| {
        let index = (t.floor() as usize).min(chain.len() - 2);
        chain[index].lerp(chain[index + 1], t - index as f64)
    };
    // The points between two places, both included, without doubled ones.
    let stretch = |from: f64, to: f64| {
        let inner = (0..chain.len()).filter(|i| (*i as f64) > from && (*i as f64) < to);
        let mut points = vec![at(from)];
        points.extend(inner.map(|i| chain[i]));
        points.push(at(to));
        points.dedup_by(|a, b| a.distance(*b) <= 1e-9);
        points
    };
    let same = at(a).distance(at(b)) <= 1e-9;
    let pieces = if p.flags.closed && !same {
        if a < b {
            let mut round = stretch(b, end);
            round.extend(stretch(0.0, a));
            round.dedup_by(|a, b| a.distance(*b) <= 1e-9);
            vec![round]
        } else {
            vec![stretch(b, a)]
        }
    } else {
        vec![stretch(0.0, a.min(b)), stretch(a.max(b), end)]
    };
    pieces
        .into_iter()
        .filter(|points| points.len() > 1)
        .map(|points| {
            let mut piece = p.clone();
            piece.common.handle = Handle::NULL;
            piece.flags.closed = false;
            piece.vertices = points
                .into_iter()
                .map(|point| {
                    let mut vertex = p.vertices[0].clone();
                    vertex.handle = Handle::NULL;
                    vertex.position = vec3_to_v3(point);
                    vertex
                })
                .collect();
            EntityType::Polyline3D(Box::new(piece))
        })
        .collect()
}

fn picked_spans(curve: &ocs_geom::space::PlanarCurve, p1: DVec3, p2: DVec3) -> Option<Vec<[f64; 2]>> {
    let first = curve.plane.project(p1.to_array())?;
    let second = curve.plane.project(p2.to_array())?;
    let a = ocs_geom::geom2d::closest_point(&curve.curve, first).t;
    let b = ocs_geom::geom2d::closest_point(&curve.curve, second).t;
    ocs_geom::geom2d::break_spans(&curve.curve, a, b, ocs_geom::geom2d::Tolerance::new(1e-9))
}

fn break_arc(arc: &ArcEnt, p1: DVec3, p2: DVec3) -> Vec<EntityType> {
    let curve = crate::entities::curve::arc_curve(arc);
    let Some(spans) = picked_spans(&curve, p1, p2) else {
        return vec![EntityType::Arc(arc.clone())];
    };
    let ocs_geom::geom2d::Curve::Arc(geometry) = &curve.curve else {
        unreachable!()
    };
    spans
        .into_iter()
        .map(|[from, to]| {
            let mut result = arc.clone();
            result.common.handle = Handle::NULL;
            result.start_angle =
                (geometry.start_angle + from * geometry.sweep()).rem_euclid(std::f64::consts::TAU);
            result.end_angle =
                (geometry.start_angle + to * geometry.sweep()).rem_euclid(std::f64::consts::TAU);
            EntityType::Arc(result)
        })
        .collect()
}

fn break_circle(circle: &document::entities::Circle, p1: DVec3, p2: DVec3) -> Vec<EntityType> {
    let curve = crate::entities::curve::circle_curve(circle);
    let Some(spans) = picked_spans(&curve, p1, p2) else {
        return vec![EntityType::Circle(circle.clone())];
    };
    spans
        .into_iter()
        .map(|[from, to]| {
            let mut arc = ArcEnt::new();
            arc.common = circle.common.clone();
            arc.common.handle = Handle::NULL;
            arc.center = circle.center;
            arc.radius = circle.radius;
            arc.thickness = circle.thickness;
            arc.normal = circle.normal;
            arc.start_angle = from * std::f64::consts::TAU;
            arc.end_angle = (to * std::f64::consts::TAU).rem_euclid(std::f64::consts::TAU);
            EntityType::Arc(arc)
        })
        .collect()
}
fn break_lwpolyline(p: &LwPolyline, p1: DVec3, p2: DVec3) -> Vec<EntityType> {
    let unchanged = || vec![EntityType::LwPolyline(p.clone())];
    let Some(curve) = crate::entities::curve::lwpolyline_curve(p) else {
        return unchanged();
    };
    let Some(spans) = picked_spans(&curve, p1, p2) else {
        return unchanged();
    };
    let ocs_geom::geom2d::Curve::Polyline(geometry) = &curve.curve else {
        unreachable!()
    };
    let mut result = Vec::with_capacity(spans.len());
    for [from, to] in spans {
        let Some(range) = geometry.ranged(from, to) else {
            return unchanged();
        };
        let mut fragment = p.clone();
        fragment.common.handle = Handle::NULL;
        fragment.is_closed = false;
        fragment.vertices.clear();
        for (index, vertex) in range.polyline.vertices.iter().enumerate() {
            // The final vertex has no outgoing segment. Keep its source metadata
            // when it is an original endpoint, otherwise the preceding segment's.
            let segment = &range.segments[index.min(range.segments.len() - 1)];
            let last = index == range.segments.len();
            let source = if last && segment.to == 1.0 {
                (segment.source_index + 1) % p.vertices.len()
            } else {
                segment.source_index
            };
            let mut output = p.vertices[source];
            output.location.x = vertex.position[0];
            output.location.y = vertex.position[1];
            if !last || segment.to != 1.0 {
                let original = &p.vertices[segment.source_index];
                let widths = segment.interpolate(original.start_width, original.end_width);
                output.start_width = widths[0];
                output.end_width = widths[1];
                output.bulge = if last {
                    range.polyline.vertices[index - 1].bulge
                } else {
                    vertex.bulge
                };
            }
            fragment.vertices.push(output);
        }
        result.push(EntityType::LwPolyline(fragment));
    }
    result
}
fn break_ellipse(ell: &EllipseEnt, p1: DVec3, p2: DVec3) -> Vec<EntityType> {
    let Some(curve) = crate::entities::curve::ellipse_curve(ell) else {
        return vec![EntityType::Ellipse(Box::new(ell.clone()))];
    };
    let Some(spans) = picked_spans(&curve, p1, p2) else {
        return vec![EntityType::Ellipse(Box::new(ell.clone()))];
    };
    let ocs_geom::geom2d::Curve::Ellipse(geometry) = &curve.curve else {
        unreachable!()
    };
    spans
        .into_iter()
        .map(|[from, to]| {
            let mut result = ell.clone();
            result.common.handle = Handle::NULL;
            result.start_parameter = geometry.start_parameter + from * geometry.sweep();
            result.end_parameter = geometry.start_parameter + to * geometry.sweep();
            EntityType::Ellipse(Box::new(result))
        })
        .collect()
}
fn world_to_dxf(v: DVec3) -> DVec3 {
    // World = DXF (identity).
    DVec3::new(v.x, v.y, v.z)
}

fn vec3_to_v3(v: DVec3) -> Vector3 {
    Vector3::new(v.x, v.y, v.z)
}

/// Break a spline: what lies outside the two points stays, or two pieces that
/// meet when both points are the same. A point beside the spline is measured
/// looking along `up`, as on a line.
fn break_spline(spl: &SplineEnt, p1: DVec3, p2: DVec3, up: DVec3) -> Vec<EntityType> {
    let whole = || vec![EntityType::Spline(Box::new(spl.clone()))];
    let Some(curve) = open_curve(spl) else {
        return whole();
    };
    let (start, end) = curve.domain();
    let (t1, t2) = (nearest_on_curve(&curve, p1, up), nearest_on_curve(&curve, p2, up));
    let (from, to) = (t1.min(t2), t1.max(t2));
    let mut result = Vec::new();
    if from - start > 1e-9 {
        result.extend(curve.split_at(from).map(|(left, _)| left));
    }
    if end - to > 1e-9 {
        result.extend(curve.split_at(to).map(|(_, right)| right));
    }
    // Broken at one of its ends, nothing comes off.
    if to - from < 1e-9 && result.len() < 2 {
        return whole();
    }
    result
        .iter()
        .map(|piece| EntityType::Spline(Box::new(open_piece(piece, spl))))
        .collect()
}

/// The knot value of the place on `curve` that `point` stands for: the point
/// itself when it lies on the curve, else the place it covers along `up`.
fn nearest_on_curve(curve: &NurbsCurve3, point: DVec3, up: DVec3) -> f64 {
    let t = curve.parameter_at(point.to_array());
    let gap = DVec3::from_array(curve.point_at_knot(t)).distance(point);
    let points = || curve.control_points().iter().map(|p| DVec3::from_array(*p));
    let size = points().fold(1.0f64, |size, p| size.max(p.abs().max_element()));
    if gap <= 1e-6 * size {
        return t;
    }
    NurbsCurve3::new(
        curve.degree(),
        points().map(|p| p.reject_from(up).to_array()).collect(),
        curve.knots().to_vec(),
        Some(curve.weights().to_vec()),
    )
    .map_or(t, |flat| flat.parameter_at(point.reject_from(up).to_array()))
}

// ── CadCommand (simplified — break logic via CmdResult::Edit(DocumentEdit::BreakEntity)) ───────

/// Thin wrapper for commands.rs to register the break command using the
/// BreakEntity CmdResult variant added below.
pub struct BreakInteractiveCommand {
    target: Option<Handle>,
    p1: Option<DVec3>,
    /// The object about to be picked cannot be broken.
    unsuitable: bool,
}

impl Default for BreakInteractiveCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl BreakInteractiveCommand {
    pub fn new() -> Self {
        Self {
            target: None,
            p1: None,
            unsuitable: false,
        }
    }
}

impl CadCommand for BreakInteractiveCommand {
    fn name(&self) -> &'static str {
        "BREAK"
    }

    fn prompt(&self) -> String {
        if self.target.is_none() {
            crate::t!("BREAK  Select object:").into_owned()
        } else if self.p1.is_none() {
            crate::t!("BREAK  Specify first break point:").into_owned()
        } else {
            crate::t!("BREAK  Specify second break point or [First point]:").into_owned()
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.target.is_none()
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        if self.target.is_some() && self.p1.is_some() {
            vec![crate::command::CmdOption::new("First point", "F")]
        } else {
            Vec::new()
        }
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let handle = self.target?;
        match text.trim().to_ascii_uppercase().as_str() {
            "F" | "FIRST" => {
                self.p1 = None;
                Some(CmdResult::NeedPoint)
            }
            "@" => self.p1.map(|point| CmdResult::Edit(DocumentEdit::BreakEntity {
                handle,
                p1: point,
                p2: point,
            })),
            _ => None,
        }
    }

    fn on_entity_pick(&mut self, handle: Handle, pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::ReportMeasurement(t!("No object found").into_owned());
        }
        if std::mem::take(&mut self.unsuitable) {
            return CmdResult::ReportError(
                t!("Select a line, an arc, a circle, a curve or a polyline.").into_owned(),
            );
        }
        self.target = Some(handle);
        self.p1 = Some(pt);
        CmdResult::NeedPoint
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        let handle = match self.target {
            Some(h) => h,
            None => return CmdResult::Cancel,
        };
        let p1 = match self.p1 {
            Some(p) => p,
            None => {
                self.p1 = Some(pt);
                return CmdResult::NeedPoint;
            }
        };
        CmdResult::Edit(DocumentEdit::BreakEntity { handle, p1, p2: pt })
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_mouse_move(&mut self, _pt: DVec3) -> Option<WireModel> {
        None
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }
}

impl crate::command::PickInjection for BreakInteractiveCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.target.is_none()
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.unsuitable = !is_breakable(&entity);
    }
}

impl crate::command::EntityPickOptions for BreakInteractiveCommand {
    fn typed_point_picks_entity(&self) -> bool {
        true
    }
}

// ── BREAKATPOINT (BAP) — split at a single point, no gap ──────────────────

pub struct BreakAtPointCommand {
    target: Option<Handle>,
    /// The object about to be picked cannot be broken.
    unsuitable: bool,
    /// The object about to be picked is a full circle or ellipse.
    full_conic: bool,
}

impl Default for BreakAtPointCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl BreakAtPointCommand {
    pub fn new() -> Self {
        Self {
            target: None,
            unsuitable: false,
            full_conic: false,
        }
    }
}

impl CadCommand for BreakAtPointCommand {
    fn name(&self) -> &'static str {
        "BREAKATPOINT"
    }

    fn prompt(&self) -> String {
        if self.target.is_none() {
            t!("BREAKATPOINT  Select object:").into_owned()
        } else {
            t!("BREAKATPOINT  Specify break point:").into_owned()
        }
    }

    fn needs_entity_pick(&self) -> bool {
        self.target.is_none()
    }

    fn on_entity_pick(&mut self, handle: Handle, _pt: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::ReportMeasurement(t!("No object found").into_owned());
        }
        if std::mem::take(&mut self.unsuitable) {
            return CmdResult::ReportError(
                t!("Select a line, an arc, a circle, a curve or a polyline.").into_owned(),
            );
        }
        if std::mem::take(&mut self.full_conic) {
            return CmdResult::ReportError(
                t!("A full circle or ellipse cannot be broken at one point.").into_owned(),
            );
        }
        self.target = Some(handle);
        CmdResult::NeedPoint
    }

    fn on_point(&mut self, pt: DVec3) -> CmdResult {
        match self.target {
            Some(handle) => CmdResult::Edit(DocumentEdit::BreakEntity {
                handle,
                p1: pt,
                p2: pt,
            }),
            None => CmdResult::Cancel,
        }
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn pick_injection(&self) -> Option<&dyn crate::command::PickInjection> {
        Some(self)
    }

    fn pick_injection_mut(&mut self) -> Option<&mut dyn crate::command::PickInjection> {
        Some(self)
    }

    fn entity_pick_options(&self) -> Option<&dyn crate::command::EntityPickOptions> {
        Some(self)
    }

    fn entity_pick_options_mut(&mut self) -> Option<&mut dyn crate::command::EntityPickOptions> {
        Some(self)
    }
}

impl crate::command::PickInjection for BreakAtPointCommand {
    fn inject_before_entity_pick(&self) -> bool {
        self.target.is_none()
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.unsuitable = !is_breakable(&entity);
        self.full_conic = is_full_conic(&entity);
    }
}

impl crate::command::EntityPickOptions for BreakAtPointCommand {
    fn typed_point_picks_entity(&self) -> bool {
        true
    }
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration {
    names: &["BREAKATPOINT"]
}); // BreakAtPointCommand
inventory::submit!(crate::command::CommandRegistration { names: &["BREAK"] }); // BreakInteractiveCommand

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::LwVertex;
    use document::types::Vector2;

    #[test]
    fn a_3d_polyline_is_broken_like_a_flat_one() {
        let corners = [[0.0, 0.0, 0.0], [10.0, 0.0, 5.0], [10.0, 10.0, 5.0], [0.0, 10.0, 0.0]];
        let mut polyline = document::entities::Polyline3D::from_points(
            corners.iter().map(|c| Vector3::new(c[0], c[1], c[2])).collect(),
        );
        let cut = |p: &document::entities::Polyline3D, a: DVec3, b: DVec3| -> Vec<Vec<[f64; 3]>> {
            break_entity(&EntityType::Polyline3D(Box::new(p.clone())), a, b, DVec3::Z)
                .expect("3D polylines break")
                .into_iter()
                .map(|piece| {
                    let EntityType::Polyline3D(piece) = piece else { panic!("another kind") };
                    assert!(!piece.flags.closed);
                    let tidy = |v: f64| (v * 1e6).round() / 1e6;
                    piece
                        .vertices
                        .iter()
                        .map(|v| [tidy(v.position.x), tidy(v.position.y), tidy(v.position.z)])
                        .collect()
                })
                .collect()
        };
        let low = DVec3::new(4.0, 0.0, 2.0);
        let side = DVec3::new(10.0, 5.0, 5.0);
        let before = vec![corners[0], [4.0, 0.0, 2.0]];
        let after = vec![[10.0, 5.0, 5.0], corners[2], corners[3]];
        // Either order, and one point only.
        assert_eq!(cut(&polyline, low, side), vec![before.clone(), after.clone()]);
        assert_eq!(cut(&polyline, side, low), vec![before.clone(), after.clone()]);
        assert_eq!(
            cut(&polyline, side, side),
            vec![vec![corners[0], corners[1], [10.0, 5.0, 5.0]], after.clone()]
        );
        // Off the end: the rest goes.
        assert_eq!(cut(&polyline, low, DVec3::new(-5.0, 10.0, 0.0)), vec![before.clone()]);

        polyline.flags.closed = true;
        assert_eq!(
            cut(&polyline, low, side),
            vec![vec![[10.0, 5.0, 5.0], corners[2], corners[3], corners[0], [4.0, 0.0, 2.0]]]
        );
        assert_eq!(
            cut(&polyline, side, low),
            vec![vec![[4.0, 0.0, 2.0], corners[1], [10.0, 5.0, 5.0]]]
        );
    }

    /// The ends of each piece; a ray gives its base and its direction.
    fn ends(pieces: Option<Vec<EntityType>>) -> Vec<(&'static str, [f64; 3], [f64; 3])> {
        let tidy = |v: Vector3| [v.x, v.y, v.z].map(|c| (c * 1e6).round() / 1e6 + 0.0);
        pieces
            .expect("it breaks")
            .into_iter()
            .map(|piece| match piece {
                EntityType::Line(l) => ("line", tidy(l.start), tidy(l.end)),
                EntityType::Ray(r) => ("ray", tidy(r.base_point), tidy(r.direction)),
                EntityType::Polyline3D(p) => (
                    "polyline",
                    tidy(p.vertices[0].position),
                    tidy(p.vertices[p.vertices.len() - 1].position),
                ),
                _ => panic!("another kind"),
            })
            .collect()
    }

    #[test]
    fn rays_and_construction_lines_break() {
        let at = |x: f64| DVec3::new(x, 0.0, 0.0);
        let mut ray = RayEnt::new(Vector3::new(1.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0));
        ray.common.layer = "Axis".into();
        let ray = EntityType::Ray(ray);
        let cut = |e: &EntityType, a: f64, b: f64| ends(break_entity(e, at(a), at(b), DVec3::Z));
        let out = [1.0, 0.0, 0.0];
        let back = [-1.0, 0.0, 0.0];
        let rest = |x: f64| ("ray", [x, 0.0, 0.0], out);
        let start = |x: f64| ("line", [1.0, 0.0, 0.0], [x, 0.0, 0.0]);
        assert_eq!(cut(&ray, 4.0, 6.0), vec![start(4.0), rest(6.0)]);
        assert_eq!(cut(&ray, 6.0, 4.0), vec![start(4.0), rest(6.0)]);
        assert_eq!(cut(&ray, 4.0, 4.0), vec![start(4.0), rest(4.0)]);
        // From behind its start: only the far part stays.
        assert_eq!(cut(&ray, -3.0, 6.0), vec![rest(6.0)]);
        let pieces = break_entity(&ray, at(4.0), at(6.0), DVec3::Z).unwrap();
        assert!(pieces.iter().all(|p| p.common().layer == "Axis" && p.common().handle.is_null()));

        let line = EntityType::XLine(XLineEnt::new(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        ));
        assert_eq!(cut(&line, 6.0, -4.0), vec![("ray", [-4.0, 0.0, 0.0], back), rest(6.0)]);
        assert_eq!(cut(&line, 2.0, 2.0), vec![("ray", [2.0, 0.0, 0.0], back), rest(2.0)]);
        assert!(is_breakable(&ray) && is_breakable(&line));
    }

    #[test]
    fn a_point_given_in_plan_breaks_a_sloping_object_above_it() {
        let (low, high) = (Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 10.0));
        let line = EntityType::Line(LineEnt::from_points(low, high));
        let polyline = EntityType::Polyline3D(Box::new(
            document::entities::Polyline3D::from_points(vec![low, high]),
        ));
        for (entity, kind) in [(&line, "line"), (&polyline, "polyline")] {
            let wanted = vec![
                (kind, [0.0; 3], [4.0, 0.0, 4.0]),
                (kind, [6.0, 0.0, 6.0], [10.0, 0.0, 10.0]),
            ];
            let cut = |a: [f64; 3], b: [f64; 3], up: DVec3| {
                ends(break_entity(entity, DVec3::from(a), DVec3::from(b), up))
            };
            assert_eq!(cut([4.0, 0.0, 0.0], [6.0, 0.0, 0.0], DVec3::Z), wanted);
            // Snapped points lie on it, whatever the UCS.
            assert_eq!(cut([4.0, 0.0, 4.0], [6.0, 0.0, 6.0], DVec3::X), wanted);
            // In a UCS seen from the side its own height axis counts.
            assert_eq!(cut([0.0, 0.0, 4.0], [0.0, 0.0, 6.0], DVec3::X), wanted);
        }
        // An upright line is a point in plan: the height decides.
        let upright = EntityType::Line(LineEnt::from_points(low, Vector3::new(0.0, 0.0, 10.0)));
        let cut = break_entity(&upright, DVec3::new(0.1, 0.0, 4.0), DVec3::Z * 6.0, DVec3::Z);
        assert_eq!(
            ends(cut),
            vec![
                ("line", [0.0; 3], [0.0, 0.0, 4.0]),
                ("line", [0.0, 0.0, 6.0], [0.0, 0.0, 10.0]),
            ]
        );
        // So does it on an upright polyline.
        let top = Vector3::new(0.0, 0.0, 10.0);
        let upright = EntityType::Polyline3D(Box::new(
            document::entities::Polyline3D::from_points(vec![low, top]),
        ));
        let cut = break_entity(&upright, DVec3::new(0.1, 0.0, 4.0), DVec3::Z * 6.0, DVec3::Z);
        assert_eq!(
            ends(cut),
            vec![
                ("polyline", [0.0; 3], [0.0, 0.0, 4.0]),
                ("polyline", [0.0, 0.0, 6.0], [0.0, 0.0, 10.0]),
            ]
        );
    }

    #[test]
    fn a_spline_on_a_side_plane_breaks_where_it_is_picked() {
        // The same curve on the floor and on the wall at Y = 0, folding back
        // on itself in plan there.
        let corners = [[0.0, 0.0], [30.0, 10.0], [-20.0, 20.0], [10.0, 30.0]];
        let spline = |wall: bool| {
            let mut spline = SplineEnt::new();
            spline.degree = 3;
            spline.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
            spline.control_points = corners
                .iter()
                .map(|&[x, y]| if wall { Vector3::new(x, 0.0, y) } else { Vector3::new(x, y, 0.0) })
                .collect();
            EntityType::Spline(Box::new(spline))
        };
        let ends = |pieces: Option<Vec<EntityType>>| -> Vec<[DVec3; 2]> {
            pieces
                .expect("it breaks")
                .iter()
                .map(|piece| {
                    let EntityType::Spline(piece) = piece else { panic!("a spline") };
                    let curve = open_curve(piece).unwrap();
                    [0.0, 1.0].map(|t| DVec3::from_array(curve.point_at(t)))
                })
                .collect()
        };
        let EntityType::Spline(source) = spline(true) else { unreachable!() };
        let on = |t: f64| DVec3::from_array(open_curve(&source).unwrap().point_at(t));
        let floor = |p: DVec3| DVec3::new(p.x, p.z, 0.0);
        for (a, b) in [(0.2_f64, 0.7_f64), (0.7, 0.2), (0.4, 0.4)] {
            let wanted = [[on(0.0), on(a.min(b))], [on(a.max(b)), on(1.0)]];
            let wall = ends(break_entity(&spline(true), on(a), on(b), DVec3::NEG_Y));
            let level = ends(break_entity(&spline(false), floor(on(a)), floor(on(b)), DVec3::Z));
            assert_eq!((wall.len(), level.len()), (2, 2));
            for ((wanted, wall), level) in wanted.iter().zip(wall).zip(level) {
                for side in 0..2 {
                    assert!(wall[side].distance(wanted[side]) < 1e-5, "{wall:?} {wanted:?}");
                    assert!(level[side].distance(floor(wanted[side])) < 1e-5, "{level:?}");
                }
            }
        }
        // A point in front of the wall stands for the place behind it.
        let near = on(0.4) + DVec3::new(0.0, -50.0, 0.0);
        let cut = ends(break_entity(&spline(true), near, near, DVec3::NEG_Y));
        assert!(cut[0][1].distance(on(0.4)) < 1e-5, "{cut:?}");
    }

    #[test]
    fn a_full_circle_is_refused_at_one_point() {
        let mut command = BreakAtPointCommand::new();
        let circle = EntityType::Circle(document::entities::Circle::new());
        let pick = |command: &mut BreakAtPointCommand, entity: EntityType| {
            crate::command::PickInjection::inject_picked_entity(command, entity);
            command.on_entity_pick(Handle::new(7), DVec3::X)
        };
        assert!(matches!(pick(&mut command, circle), CmdResult::ReportError(text) if text.contains("one point")));
        assert!(command.needs_entity_pick());
        assert!(matches!(
            pick(&mut command, EntityType::Arc(ArcEnt::new())),
            CmdResult::NeedPoint
        ));
    }

    #[test]
    fn first_option_replaces_the_selection_point_and_at_reuses_it() {
        let handle = Handle::new(7);
        let mut command = BreakInteractiveCommand::new();
        assert!(matches!(
            command.on_entity_pick(handle, DVec3::new(1.0, 2.0, 0.0)),
            CmdResult::NeedPoint
        ));
        assert_eq!(command.options().len(), 1);
        assert!(matches!(
            command.on_text_input("F"),
            Some(CmdResult::NeedPoint)
        ));

        let replacement = DVec3::new(3.0, 4.0, 0.0);
        assert!(matches!(
            command.on_point(replacement),
            CmdResult::NeedPoint
        ));
        assert!(matches!(
            command.on_text_input("@"),
            Some(CmdResult::Edit(DocumentEdit::BreakEntity { handle: result, p1, p2 }))
                if result == handle && p1 == replacement && p2 == replacement
        ));
    }

    #[test]
    fn curved_polyline_break_preserves_partial_bulges_widths_and_plane() {
        let mut polyline = LwPolyline::new();
        polyline.normal = Vector3::new(0.0, 1.0, 0.0);
        polyline.elevation = 5.0;
        let mut first_vertex = LwVertex::new(Vector2::new(0.0, 0.0));
        first_vertex.bulge = 1.0;
        first_vertex.start_width = 2.0;
        first_vertex.end_width = 4.0;
        polyline.vertices = vec![first_vertex, LwVertex::from_coords(10.0, 0.0)];
        let curve = crate::entities::curve::lwpolyline_curve(&polyline).unwrap();
        let first = DVec3::from_array(curve.point_at(0.25));
        let second = DVec3::from_array(curve.point_at(0.75));

        let fragments = break_lwpolyline(&polyline, first, second);
        assert_eq!(fragments.len(), 2);
        let EntityType::LwPolyline(before) = &fragments[0] else {
            panic!("expected polyline")
        };
        let EntityType::LwPolyline(after) = &fragments[1] else {
            panic!("expected polyline")
        };
        assert_eq!(before.normal, polyline.normal);
        assert_eq!(before.elevation, polyline.elevation);
        assert!((before.vertices[0].start_width - 2.0).abs() < 1e-12);
        assert!((before.vertices[0].end_width - 2.5).abs() < 1e-12);
        assert!((after.vertices[0].start_width - 3.5).abs() < 1e-12);
        assert!((after.vertices[0].end_width - 4.0).abs() < 1e-12);
        let expected_bulge = (std::f64::consts::PI / 16.0).tan();
        assert!((before.vertices[0].bulge - expected_bulge).abs() < 1e-12);
        assert!((after.vertices[0].bulge - expected_bulge).abs() < 1e-12);
    }
}

inventory::submit!(crate::command::CommandStart::new(&["BREAK"], || Box::new(
    BreakInteractiveCommand::new()
)));

inventory::submit!(crate::command::CommandStart::new(&["BREAKATPOINT"], || {
    Box::new(BreakAtPointCommand::new())
}));
