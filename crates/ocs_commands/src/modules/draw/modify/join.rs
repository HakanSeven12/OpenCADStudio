// JOIN command — stitch Lines and Arcs that touch end-to-end into one
// entity. Segments join wherever their endpoints meet; the angle between
// them is irrelevant (a broken polyline rejoins fine).
//
// Result:
//   collinear straight run → single Line
//   planar chain           → LwPolyline (arcs carried as bulges)
//   chain with varying Z   → Polyline3D (straight segments only)
//   chain with a 3D polyline → Polyline3D (straight segments only)
//   arcs of one ellipse    → one elliptical arc, or the whole ellipse
//
// Workflow: select objects then press Enter to join.

use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use glam::DVec3;

use super::corner_plane::{laid_flat, side_plane};
use crate::command::{CadCommand, CmdResult};
use crate::t;
use crate::command::result::DocumentEdit;

// ── Command ────────────────────────────────────────────────────────────────

pub struct JoinCommand {
    source: Option<(Handle, EntityType)>,
    picked: Option<EntityType>,
    handles: Vec<Handle>,
    /// The objects of the selection gathered so far.
    entities: Vec<(Handle, EntityType)>,
    /// One unsupported object was the whole selection: ask for a supported
    /// source instead.
    needs_supported: bool,
}
impl Default for JoinCommand {
    fn default() -> Self {
        Self::new()
    }
}

impl JoinCommand {
    pub fn new() -> Self {
        Self {
            source: None,
            picked: None,
            handles: Vec::new(),
            entities: Vec::new(),
            needs_supported: false,
        }
    }
    pub fn with_source(mut self, handle: Handle, entity: EntityType) -> Self {
        self.picked = Some(entity);
        self.on_entity_pick(handle, DVec3::ZERO);
        self
    }
    fn has_arc_source(&self) -> bool {
        matches!(&self.source, Some((_, EntityType::Arc(_) | EntityType::Ellipse(_))))
    }
}

/// Whether an ellipse runs all the way round.
fn is_whole(ellipse: &document::entities::Ellipse) -> bool {
    let span = (ellipse.end_parameter - ellipse.start_parameter).abs();
    span < 1e-12 || span >= std::f64::consts::TAU - 1e-6
}

/// The span of two arcs of one ellipse joined, in the parameters of the
/// first. The second may measure from the other end of the major axis.
fn joined_ellipse_span(
    source: &document::entities::Ellipse,
    other: &document::entities::Ellipse,
) -> Option<[f64; 2]> {
    if is_whole(source) || is_whole(other) {
        return None;
    }
    let vector = |v: &Vector3| DVec3::new(v.x, v.y, v.z);
    let (major, other_major) = (vector(&source.major_axis), vector(&other.major_axis));
    let radius = major.length();
    let turn = if major.dot(other_major) < 0.0 {
        std::f64::consts::PI
    } else {
        0.0
    };
    let same_axis = major.distance(if turn > 0.0 { -other_major } else { other_major });
    let minor_gap = (source.minor_axis_ratio - other.minor_axis_ratio).abs() * radius;
    if same_axis > JOIN_EPS || minor_gap > JOIN_EPS {
        return None;
    }
    let data = |e: &document::entities::Ellipse, turn: f64| {
        (
            [e.center.x, e.center.y, e.center.z],
            [e.normal.x, e.normal.y, e.normal.z],
            radius,
            [e.start_parameter + turn, e.end_parameter + turn],
        )
    };
    ocs_geom::space::source_join::join_cocircular_arcs(data(source, 0.0), data(other, turn), JOIN_EPS)
}

/// An object JOIN can start from.
fn joinable_source(entity: &EntityType) -> bool {
    match entity {
        EntityType::Line(_) | EntityType::Arc(_) => true,
        EntityType::Ellipse(e) => !is_whole(e),
        EntityType::LwPolyline(p) => !p.is_closed,
        EntityType::Polyline2D(p) => !p.is_closed(),
        EntityType::Polyline3D(p) => !p.is_closed() && !p.flags.spline_fit,
        EntityType::Spline(p) => !p.flags.closed && !p.flags.periodic,
        _ => false,
    }
}

impl CadCommand for JoinCommand {
    fn name(&self) -> &'static str {
        "JOIN"
    }
    fn prompt(&self) -> String {
        match self.source.as_ref().map(|(_, entity)| entity) {
            None if self.needs_supported => t!(
                "JOIN  Line, open polyline, arc, elliptical arc, or open spline expected.  Select a supported object:"
            )
            .into_owned(),
            None if self.handles.is_empty() => {
                t!("JOIN  Select source object or multiple objects to join at once:").into_owned()
            }
            None => t!("JOIN  Select objects to join:").into_owned(),
            Some(EntityType::Arc(_) | EntityType::Ellipse(_)) => t!("JOIN  Select arcs to join to source or [cLose]:").into_owned(),
            Some(EntityType::Line(_)) => t!("JOIN  Select lines to join to source:").into_owned(),
            Some(_) => t!("JOIN  Select objects to join to source:").into_owned(),
        }
    }
    fn options(&self) -> Vec<crate::command::CmdOption> {
        if matches!(&self.source, Some((_, EntityType::Arc(_) | EntityType::Ellipse(_)))) {
            vec![crate::command::CmdOption::new("Close", "L")]
        } else {
            Vec::new()
        }
    }
    fn wants_text_input(&self) -> bool {
        self.has_arc_source()
    }
    fn point_step_accepts_keywords(&self) -> bool {
        self.has_arc_source()
    }
    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        if matches!(text.trim().to_ascii_uppercase().as_str(), "L" | "CLOSE") {
            if let Some((handle, EntityType::Arc(arc))) = &self.source {
                let mut circle = document::entities::Circle::new();
                circle.common = arc.common.clone();
                circle.common.handle = Handle::NULL;
                circle.center = arc.center;
                circle.normal = arc.normal;
                circle.radius = arc.radius;
                circle.thickness = arc.thickness;
                return Some(CmdResult::Edit(DocumentEdit::ReplaceMany(
                    vec![(*handle, vec![EntityType::Circle(circle)])],
                    Vec::new(),
                )));
            }
            if let Some((handle, EntityType::Ellipse(arc))) = &self.source {
                let mut ellipse = arc.clone();
                ellipse.common.handle = Handle::NULL;
                ellipse.start_parameter = 0.0;
                ellipse.end_parameter = std::f64::consts::TAU;
                return Some(CmdResult::Edit(DocumentEdit::ReplaceMany(
                    vec![(*handle, vec![EntityType::Ellipse(ellipse)])],
                    Vec::new(),
                )));
            }
        }
        None
    }
    fn on_entity_pick(&mut self, handle: Handle, _: DVec3) -> CmdResult {
        if handle.is_null() {
            return CmdResult::NeedPoint;
        }
        if let Some(entity) = self.picked.take() {
            if joinable_source(&entity) {
                self.source = Some((handle, entity));
            }
        }
        CmdResult::NeedPoint
    }

    fn on_point(&mut self, _: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }
    fn on_enter(&mut self) -> CmdResult {
        let Some((source, _)) = self.source.as_ref() else {
            // Many objects at once are joined together; a lone one becomes
            // the source the rest are then joined to.
            return match self.handles.len() {
                0 => CmdResult::Done,
                1 => {
                    let handle = self.handles[0];
                    let entity = self
                        .entities
                        .iter()
                        .find(|(h, _)| *h == handle)
                        .map(|(_, e)| e.clone());
                    match entity.filter(joinable_source) {
                        Some(entity) => {
                            self.source = Some((handle, entity));
                            self.needs_supported = false;
                        }
                        None => self.needs_supported = true,
                    }
                    self.handles.clear();
                    CmdResult::NeedPoint
                }
                _ => CmdResult::Edit(DocumentEdit::JoinEntities(std::mem::take(&mut self.handles))),
            };
        };
        if self.handles.is_empty() {
            return CmdResult::Cancel;
        }
        CmdResult::Edit(DocumentEdit::JoinToSource {
            source: *source,
            handles: self.handles.clone(),
        })
    }

    fn selection_entities(&self) -> Option<&dyn crate::command::SelectionEntities> {
        Some(self)
    }

    fn selection_entities_mut(&mut self) -> Option<&mut dyn crate::command::SelectionEntities> {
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
}

impl crate::command::SelectionGathering for JoinCommand {
    // Both the first prompt (one source or many objects at once) and the
    // source's own prompt gather a selection.
    fn is_selection_gathering(&self) -> bool {
        true
    }
    fn on_selection_complete(&mut self, handles: Vec<Handle>) -> CmdResult {
        if self.needs_supported {
            // The asked-for supported object becomes the source.
            if let Some((handle, entity)) = self.entities.iter().find(|(_, e)| joinable_source(e)) {
                self.source = Some((*handle, entity.clone()));
                self.needs_supported = false;
                self.handles.clear();
            }
            return CmdResult::NeedPoint;
        }
        self.handles = handles
            .into_iter()
            .filter(|handle| {
                self.source
                    .as_ref()
                    .is_none_or(|(source, _)| handle != source)
            })
            .collect();
        CmdResult::NeedPoint
    }
}

impl crate::command::PickInjection for JoinCommand {
    fn inject_before_entity_pick(&self) -> bool {
        true
    }
    fn inject_picked_entity(&mut self, entity: EntityType) {
        self.picked = Some(entity);
    }
}

impl crate::command::SelectionEntities for JoinCommand {
    fn needs_selection_entities(&self) -> bool {
        true
    }
    fn inject_selection_entities(&mut self, entities: Vec<crate::command::SelectionEntity>) {
        self.entities = entities.into_iter().map(|e| (e.handle, e.entity)).collect();
    }
}

/// Join compatible candidates while preserving the source identity and style.
pub fn join_to_source(
    source: &EntityType,
    candidates: &[(Handle, &EntityType)],
) -> Option<(EntityType, Vec<Handle>)> {
    let mut result = source.clone();
    let mut consumed = Vec::new();
    loop {
        let mut progress = false;
        for (handle, candidate) in candidates {
            if consumed.contains(handle) {
                continue;
            }
            let next = match (&result, *candidate) {
                (EntityType::Line(a), EntityType::Line(b)) => {
                    let point = |p: &Vector3| [p.x, p.y, p.z];
                    ocs_geom::space::source_join::join_collinear_lines(
                        [point(&a.start), point(&a.end)],
                        [point(&b.start), point(&b.end)],
                        JOIN_EPS,
                    )
                    .map(|span| {
                        let mut line = a.clone();
                        line.start = Vector3::new(span[0][0], span[0][1], span[0][2]);
                        line.end = Vector3::new(span[1][0], span[1][1], span[1][2]);
                        EntityType::Line(line)
                    })
                }
                (EntityType::Arc(a), EntityType::Arc(b)) => {
                    let data = |a: &document::entities::Arc| {
                        (
                            [a.center.x, a.center.y, a.center.z],
                            [a.normal.x, a.normal.y, a.normal.z],
                            a.radius,
                            [a.start_angle, a.end_angle],
                        )
                    };
                    ocs_geom::space::source_join::join_cocircular_arcs(data(a), data(b), JOIN_EPS)
                        .map(|span| {
                            // Compare the unwrapped end directly. Subtracting the
                            // start can round a complete turn down to a partial arc.
                            if span[1] >= span[0] + std::f64::consts::TAU {
                                let mut circle = document::entities::Circle::new();
                                circle.common = a.common.clone();
                                circle.center = a.center;
                                circle.normal = a.normal;
                                circle.radius = a.radius;
                                circle.thickness = a.thickness;
                                EntityType::Circle(circle)
                            } else {
                                let mut arc = a.clone();
                                arc.start_angle = span[0];
                                arc.end_angle = span[1].rem_euclid(std::f64::consts::TAU);
                                EntityType::Arc(arc)
                            }
                        })
                }
                (EntityType::Ellipse(a), EntityType::Ellipse(b)) => {
                    joined_ellipse_span(a, b).map(|span| {
                        let mut arc = a.clone();
                        if span[1] >= span[0] + std::f64::consts::TAU {
                            arc.start_parameter = 0.0;
                            arc.end_parameter = std::f64::consts::TAU;
                        } else {
                            arc.start_parameter = span[0];
                            arc.end_parameter = span[1].rem_euclid(std::f64::consts::TAU);
                        }
                        EntityType::Ellipse(arc)
                    })
                }
                (EntityType::Spline(source), candidate) => {
                    let curve = |s: &document::entities::Spline| {
                        if s.flags.closed || s.flags.periodic {
                            return None;
                        }
                        if s.control_points.is_empty() && s.fit_points.len() >= 2 {
                            use ocs_geom::space::{NurbsCurve3, Parameterization};
                            let points: Vec<_> = s
                                .fit_points
                                .iter()
                                .map(|point| [point.x, point.y, point.z])
                                .collect();
                            let parameterization = match s.knot_parameterization {
                                1 => Parameterization::Centripetal,
                                2 => Parameterization::Uniform,
                                _ => Parameterization::Chord,
                            };
                            let tangent = |point: &Vector3| {
                                (point.x != 0.0 || point.y != 0.0 || point.z != 0.0)
                                    .then_some([point.x, point.y, point.z])
                            };
                            return NurbsCurve3::interpolate_fit(
                                &points,
                                tangent(&s.begin_tangent),
                                tangent(&s.end_tangent),
                                parameterization,
                            )?
                            .compact_knots(s.control_tolerance.max(1e-9));
                        }
                        let weights = if s.weights.is_empty() {
                            vec![1.0; s.control_points.len()]
                        } else {
                            s.weights.clone()
                        };
                        ocs_geom::space::NurbsCurve3::new_strict(
                            s.degree as usize,
                            s.control_points.iter().map(|p| [p.x, p.y, p.z]).collect(),
                            s.knots.clone(),
                            weights,
                        )
                    };
                    curve(source).and_then(|a| {
                        let b = match candidate {
                            EntityType::Spline(s) => curve(s),
                            EntityType::Line(line) => ocs_geom::space::source_join::line_as_nurbs(
                                [
                                    [line.start.x, line.start.y, line.start.z],
                                    [line.end.x, line.end.y, line.end.z],
                                ],
                                a.degree(),
                            ),
                            _ => None,
                        }?;
                        let joined =
                            ocs_geom::space::source_join::join_nurbs_curves(&a, &b, JOIN_EPS)?;
                        let mut spline = source.clone();
                        spline.degree = joined.degree() as i32;
                        spline.control_points = joined
                            .control_points()
                            .iter()
                            .map(|p| Vector3::new(p[0], p[1], p[2]))
                            .collect();
                        spline.knots = joined.knots().to_vec();
                        spline.weights = joined.weights().to_vec();
                        spline.fit_points.clear();
                        spline.flags.rational = joined.is_rational();
                        spline.dwg_flags1 &= !1;
                        spline.dxf_flags &= !(32 | 1024);
                        spline.flags.planar =
                            ocs_geom::space::are_coplanar(joined.control_points(), &[]);
                        spline.begin_tangent = Vector3::new(0.0, 0.0, 0.0);
                        spline.end_tangent = Vector3::new(0.0, 0.0, 0.0);
                        Some(EntityType::Spline(spline))
                    })
                }
                // Joining a 3D polyline would turn the source into one.
                (
                    EntityType::LwPolyline(_) | EntityType::Polyline2D(_),
                    EntityType::Polyline3D(_),
                ) => None,
                (
                    EntityType::LwPolyline(_)
                    | EntityType::Polyline2D(_)
                    | EntityType::Polyline3D(_),
                    _,
                ) => {
                    join_entities(&[(result.common().handle, &result), (*handle, *candidate)])
                        .and_then(|(_, mut entities)| {
                            let entity = entities.pop()?;
                            if matches!(&entity, EntityType::Line(_)) {
                                super::pedit::convert_to_polyline(&entity)
                            } else {
                                Some(entity)
                            }
                        })
                }
                _ => None,
            };
            if let Some(mut entity) = next {
                *entity.common_mut() = source.common().clone();
                result = entity;
                consumed.push(*handle);
                progress = true;
            }
        }
        if !progress {
            break;
        }
    }
    (!consumed.is_empty()).then_some((result, consumed))
}

/// Endpoint-match tolerance (model units). Absorbs float noise, including
/// the few 1e-6 left by GIS exports at large projected coordinates, while
/// staying far below any gap drawn on purpose.
const JOIN_EPS: f64 = 1e-4;

/// One directed segment of the join chain. `bulge` is the LwPolyline bulge
/// for the arc from `a` to `b` (0 for a straight line); it is only
/// meaningful when the whole chain turns out planar in XY.
#[derive(Clone)]
struct Seg {
    a: DVec3,
    b: DVec3,
    bulge: f64,
    widths: Option<(f64, f64)>,
}

impl Seg {
    fn flip(&mut self) {
        std::mem::swap(&mut self.a, &mut self.b);
        self.bulge = -self.bulge;
        self.widths = self.widths.map(|(start, end)| (end, start));
    }
}

fn v3(p: DVec3) -> Vector3 {
    Vector3::new(p.x, p.y, p.z)
}

fn extrusion(entity: &EntityType) -> Option<(f64, DVec3)> {
    if matches!(entity, EntityType::Polyline3D(_)) {
        return Some((0.0, DVec3::Z));
    }
    let mut thickness = crate::scene::view::dispatch::entity_thickness(entity)?;
    let normal = match entity {
        EntityType::Arc(entity) => &entity.normal,
        EntityType::Line(entity) => &entity.normal,
        EntityType::LwPolyline(entity) => &entity.normal,
        EntityType::Polyline2D(entity) => &entity.normal,
        _ => return None,
    };
    let normal = DVec3::new(normal.x, normal.y, normal.z);
    if thickness == 0.0 {
        return Some((0.0, normal.try_normalize().unwrap_or(DVec3::Z)));
    }
    let length = normal.length();
    let normal = normal.try_normalize()?;
    thickness *= length;
    (thickness.is_finite() && normal.is_finite()).then_some((thickness, normal))
}

/// Build the chain segments for one entity, or `None` for an entity type
/// JOIN can't carry (which aborts the whole join). Lines and arcs contribute
/// one segment; an OPEN polyline contributes one per span (bulges kept), so
/// polylines merge with their neighbours too — the PEDIT Join set always
/// contains the target polyline (#263). A closed polyline can't be joined.
fn segs_of(e: &EntityType) -> Option<Vec<Seg>> {
    match e {
        EntityType::Line(l) => Some(vec![Seg {
            a: DVec3::new(l.start.x, l.start.y, l.start.z),
            b: DVec3::new(l.end.x, l.end.y, l.end.z),
            bulge: 0.0,
            widths: None,
        }]),
        EntityType::Arc(arc) => {
            // On a side plane it has no bulge; `join_on_side_planes` lays it flat.
            if arc.normal.x.abs() > 1e-6 || arc.normal.y.abs() > 1e-6 || arc.normal.z == 0.0 {
                return None;
            }
            // Facing down, X runs the other way and so does the sweep.
            let side = arc.normal.z.signum();
            let r = arc.radius;
            let at = |angle: f64| {
                DVec3::new(
                    side * (arc.center.x + r * angle.cos()),
                    arc.center.y + r * angle.sin(),
                    side * arc.center.z,
                )
            };
            let swept = (arc.end_angle - arc.start_angle).rem_euclid(std::f64::consts::TAU);
            Some(vec![Seg {
                a: at(arc.start_angle),
                b: at(arc.end_angle),
                bulge: side * (swept / 4.0).tan(),
                widths: None,
            }])
        }
        EntityType::LwPolyline(p) => {
            let p = crate::entities::curve::lwpolyline_world_xy(p)?;
            if p.is_closed || p.vertices.len() < 2 {
                return None;
            }
            let z = p.elevation;
            Some(
                p.vertices
                    .windows(2)
                    .map(|w| Seg {
                        a: DVec3::new(w[0].location.x, w[0].location.y, z),
                        b: DVec3::new(w[1].location.x, w[1].location.y, z),
                        bulge: w[0].bulge,
                        widths: Some(if p.constant_width != 0.0 {
                            (p.constant_width, p.constant_width)
                        } else {
                            (w[0].start_width, w[0].end_width)
                        }),
                    })
                    .collect(),
            )
        }
        EntityType::Polyline2D(p) => {
            if p.is_closed() || p.vertices.len() < 2 {
                return None;
            }
            let normal = DVec3::new(p.normal.x, p.normal.y, p.normal.z).try_normalize()?;
            if normal.x.abs() > 1e-12 || normal.y.abs() > 1e-12 {
                return None;
            }
            let ocs_geom::geom2d::Curve::Polyline(curve) =
                crate::entities::curve::entity_curve_xy(&EntityType::Polyline2D(p.clone()))?
            else {
                return None;
            };
            let z = crate::entities::curve::ocs_plane(p.normal, p.elevation).origin[2];
            Some(
                curve
                    .vertices
                    .windows(2)
                    .enumerate()
                    .map(|(index, w)| Seg {
                        a: DVec3::new(w[0].position[0], w[0].position[1], z),
                        b: DVec3::new(w[1].position[0], w[1].position[1], z),
                        bulge: w[0].bulge,
                        widths: Some((
                            if p.vertices[index].start_width == 0.0 {
                                p.start_width
                            } else {
                                p.vertices[index].start_width
                            },
                            if p.vertices[index].end_width == 0.0 {
                                p.end_width
                            } else {
                                p.vertices[index].end_width
                            },
                        )),
                    })
                    .collect(),
            )
        }
        EntityType::Polyline3D(p) => {
            if p.is_closed() || p.flags.spline_fit || p.vertices.len() < 2 {
                return None;
            }
            let point = |v: &document::entities::Vertex3DPolyline| {
                DVec3::new(v.position.x, v.position.y, v.position.z)
            };
            Some(
                p.vertices
                    .windows(2)
                    .map(|w| Seg {
                        a: point(&w[0]),
                        b: point(&w[1]),
                        bulge: 0.0,
                        widths: None,
                    })
                    .collect(),
            )
        }
        _ => None,
    }
}

/// Join `entities` end-to-end: into one entity when they form a single
/// chain, otherwise chain by chain, leaving alone what joins nothing (a
/// closed polyline, a lone object, a branching set). Lines and arcs left
/// over then join across gaps: collinear lines into one line, arcs on the
/// same circle into one arc. Returns `(joined_handles, results)`, or `None`
/// when nothing joined. A result carries the handle of the first object of
/// its chain, which lives on as the result; the other handles go.
pub fn join_entities(entities: &[(Handle, &EntityType)]) -> Option<(Vec<Handle>, Vec<EntityType>)> {
    let (mut removed, mut merged) = join_on_side_planes(entities);
    let level: Vec<(Handle, &EntityType)> = entities
        .iter()
        .filter(|(handle, _)| !removed.contains(handle))
        .copied()
        .collect();
    if let Some((gone, made)) = join_touching(&level) {
        removed.extend(gone);
        merged.extend(made);
    }
    let mut rest: Vec<(Handle, &EntityType)> = entities
        .iter()
        .filter(|(handle, entity)| {
            !removed.contains(handle)
                && matches!(
                    entity,
                    EntityType::Line(_) | EntityType::Arc(_) | EntityType::Ellipse(_)
                )
        })
        .copied()
        .collect();
    while !rest.is_empty() {
        let (handle, source) = rest.remove(0);
        if let Some((joined, consumed)) = join_to_source(source, &rest) {
            rest.retain(|(handle, _)| !consumed.contains(handle));
            removed.push(handle);
            removed.extend(consumed);
            merged.push(joined);
        }
    }
    (!removed.is_empty()).then_some((removed, merged))
}

/// Join what touches in the plane of a curve that is not level. The chains
/// are built in plan, so the objects of that plane are laid flat for it and
/// the result is put back.
fn join_on_side_planes(entities: &[(Handle, &EntityType)]) -> (Vec<Handle>, Vec<EntityType>) {
    let (mut removed, mut merged) = (Vec::new(), Vec::new());
    let mut seen: Vec<Handle> = Vec::new();
    for (handle, entity) in entities {
        if seen.contains(handle) || removed.contains(handle) {
            continue;
        }
        let Some(frame) = side_plane(entity) else {
            continue;
        };
        let flat: Vec<(Handle, EntityType)> = entities
            .iter()
            .filter(|(handle, _)| !removed.contains(handle))
            .filter_map(|(handle, entity)| {
                Some((*handle, laid_flat(&frame, &[*entity])?.pop()?))
            })
            .collect();
        seen.extend(flat.iter().map(|(handle, _)| *handle));
        let pairs: Vec<(Handle, &EntityType)> = flat.iter().map(|(h, e)| (*h, e)).collect();
        if let Some((gone, mut made)) = join_touching(&pairs) {
            frame.entities_out(&mut made);
            removed.extend(gone);
            merged.extend(made);
        }
    }
    (removed, merged)
}

/// Why [`join_entities`] joined nothing, for the command-line error.
pub fn join_failure_reason(entities: &[(Handle, &EntityType)]) -> std::borrow::Cow<'static, str> {
    let ends: Option<Vec<Vec<DVec3>>> = entities
        .iter()
        .map(|(_, entity)| endpoints(entity))
        .collect();
    let Some(ends) = ends else {
        return crate::t!("JOIN: an object can't be joined (closed, tilted or unsupported type).");
    };
    let touch = ends.iter().enumerate().any(|(a, pa)| {
        ends[a + 1..].iter().any(|pb| {
            pa.iter()
                .any(|p| pb.iter().any(|q| p.distance(*q) <= JOIN_EPS))
        })
    });
    if touch {
        crate::t!("JOIN: the objects branch or leave one plane, so they don't form one chain.")
    } else {
        crate::t!("JOIN: the objects don't touch; only collinear lines or arcs of one circle join across a gap.")
    }
}

fn endpoints(entity: &EntityType) -> Option<Vec<DVec3>> {
    segs_of(entity).map(|segs| segs.iter().flat_map(|seg| [seg.a, seg.b]).collect())
}

fn join_touching(entities: &[(Handle, &EntityType)]) -> Option<(Vec<Handle>, Vec<EntityType>)> {
    if let Some(joined) = join_chain(entities, true) {
        return Some(joined);
    }
    let ends: Vec<Option<Vec<DVec3>>> = entities
        .iter()
        .map(|(_, entity)| endpoints(entity))
        .collect();
    fn root(group: &mut [usize], mut index: usize) -> usize {
        while group[index] != index {
            group[index] = group[group[index]];
            index = group[index];
        }
        index
    }
    // ponytail: all-pairs endpoint test, a spatial grid if huge selections drag.
    let mut group: Vec<usize> = (0..entities.len()).collect();
    for a in 0..entities.len() {
        for b in a + 1..entities.len() {
            let (Some(pa), Some(pb)) = (&ends[a], &ends[b]) else {
                continue;
            };
            if pa
                .iter()
                .any(|p| pb.iter().any(|q| p.distance(*q) <= JOIN_EPS))
            {
                let (ra, rb) = (root(&mut group, a), root(&mut group, b));
                group[ra] = rb;
            }
        }
    }
    let mut chains: std::collections::BTreeMap<usize, Vec<(Handle, &EntityType)>> =
        Default::default();
    for (index, entity) in entities.iter().enumerate() {
        if ends[index].is_some() {
            chains
                .entry(root(&mut group, index))
                .or_default()
                .push(*entity);
        }
    }
    let (mut removed, mut merged) = (Vec::new(), Vec::new());
    for chain in chains.values().filter(|chain| chain.len() < entities.len()) {
        if let Some((gone, made)) = join_chain(chain, false) {
            removed.extend(gone);
            merged.extend(made);
        }
    }
    (!removed.is_empty()).then_some((removed, merged))
}

/// Join all `entities` end-to-end into a single entity. Segments join
/// wherever their endpoints touch — the angle between them is irrelevant.
/// A collinear straight run collapses to one `Line`; a planar chain
/// becomes an `LwPolyline` (arcs kept as bulges); a chain with varying Z
/// becomes a `Polyline3D` (straight segments only), as does one that holds a
/// 3D polyline. `None` when the
/// selection isn't a single connected chain or holds an unsupported entity.
/// `whole` is false for one chain of a larger selection: the reference then
/// converts even a collinear run to a polyline.
fn join_chain(
    entities: &[(Handle, &EntityType)],
    whole: bool,
) -> Option<(Vec<Handle>, Vec<EntityType>)> {
    if entities.len() < 2 {
        return None;
    }

    let mut segs = Vec::with_capacity(entities.len());
    for (_, e) in entities {
        segs.extend(segs_of(e)?);
    }
    let handles: Vec<Handle> = entities.iter().map(|(h, _)| *h).collect();
    let common = entities[0].1.common().clone();
    let (thickness, normal) = extrusion(entities[0].1)?;

    let (mut chain, closed) = stitch(segs)?;
    // Newly appended line/arc spans inherit the adjoining polyline width.
    let mut width = chain
        .iter()
        .find_map(|segment| segment.widths.map(|pair| pair.0))
        .unwrap_or(0.0);
    for segment in &mut chain {
        if let Some((_, end)) = segment.widths {
            width = end;
        } else {
            segment.widths = Some((width, width));
        }
    }

    // Ordered vertices, each tagged with the bulge of the segment that
    // starts there. A closed chain reuses the first vertex as the wrap
    // point, so it gets exactly one vertex per segment.
    let mut verts: Vec<(DVec3, f64)> = chain.iter().map(|s| (s.a, s.bulge)).collect();
    if !closed {
        verts.push((chain.last().unwrap().b, 0.0));
    }

    let has_arc = chain.iter().any(|s| s.bulge.abs() > 1e-12);
    let z0 = verts[0].0.z;
    let planar = verts.iter().all(|(p, _)| (p.z - z0).abs() <= JOIN_EPS);

    // A 3D polyline in the chain makes the result one, level or not.
    let in_space = entities
        .iter()
        .any(|(_, entity)| matches!(entity, EntityType::Polyline3D(_)));

    // An open run of collinear straight segments collapses back to one Line.
    if whole
        && !in_space
        && !closed
        && !has_arc
        && chain
            .iter()
            .all(|segment| segment.widths == Some((0.0, 0.0)))
        && !matches!(
            entities[0].1,
            EntityType::LwPolyline(_) | EntityType::Polyline2D(_)
        )
        && is_collinear(&verts)
    {
        let mut line = document::entities::Line::new();
        line.common = common;
        line.common.handle = handles[0];
        line.start = v3(verts.first().unwrap().0);
        line.end = v3(verts.last().unwrap().0);
        line.normal = v3(normal);
        line.thickness = thickness;
        return Some((handles, vec![EntityType::Line(line)]));
    }

    if planar && !in_space {
        if thickness != 0.0 && normal.x.hypot(normal.y) > 1e-9 {
            return None;
        }
        let flipped = thickness != 0.0 && normal.z < 0.0;
        let lw_verts: Vec<document::entities::LwVertex> = verts
            .iter()
            .enumerate()
            .map(|(index, (p, bulge))| {
                let mut v = document::entities::LwVertex::new(Vector2::new(
                    if flipped { -p.x } else { p.x },
                    p.y,
                ));
                v.bulge = if flipped { -*bulge } else { *bulge };
                let (start, end) = chain
                    .get(index)
                    .and_then(|segment| segment.widths)
                    .unwrap_or_else(|| {
                        let width = chain
                            .last()
                            .and_then(|segment| segment.widths)
                            .map_or(0.0, |pair| pair.1);
                        (width, width)
                    });
                v.start_width = start;
                v.end_width = end;
                v
            })
            .collect();
        let mut pl = document::entities::LwPolyline::new();
        pl.common = common;
        pl.common.handle = handles[0];
        pl.vertices = lw_verts;
        pl.is_closed = closed;
        pl.elevation = if flipped { -z0 } else { z0 };
        pl.thickness = thickness;
        if flipped {
            pl.normal = Vector3::new(0.0, 0.0, -1.0);
        }
        if let EntityType::Polyline2D(source) = entities[0].1 {
            let mut polyline = source.clone();
            let input = crate::entities::curve::ocs_plane(pl.normal, pl.elevation);
            let output = crate::entities::curve::ocs_plane(source.normal, source.elevation);
            polyline.vertices = pl
                .vertices
                .iter()
                .map(|vertex| {
                    let point =
                        output.project(input.point_at([vertex.location.x, vertex.location.y]))?;
                    let mut result = document::entities::polyline::Vertex2D::new(Vector3::new(
                        point[0],
                        point[1],
                        source.elevation,
                    ));
                    result.bulge = if ocs_geom::space::Vec3::from(input.normal()?)
                        .dot(ocs_geom::space::Vec3::from(output.normal()?))
                        < 0.0
                    {
                        -vertex.bulge
                    } else {
                        vertex.bulge
                    };
                    result.start_width = vertex.start_width;
                    result.end_width = vertex.end_width;
                    Some(result)
                })
                .collect::<Option<Vec<_>>>()?;
            polyline.start_width = 0.0;
            polyline.end_width = 0.0;
            polyline.flags.set_closed(pl.is_closed);
            return Some((handles, vec![EntityType::Polyline2D(polyline)]));
        }
        if let EntityType::LwPolyline(source) = entities[0].1 {
            pl.plinegen = source.plinegen;
            if source.constant_width != 0.0
                && pl.vertices.iter().all(|vertex| {
                    vertex.start_width == source.constant_width
                        && vertex.end_width == source.constant_width
                })
            {
                pl.constant_width = source.constant_width;
            }
        }
        return Some((handles, vec![EntityType::LwPolyline(pl)]));
    }

    // A 3D polyline carries no bulge, so a curved segment can't
    // be represented — refuse rather than silently flatten it.
    if has_arc {
        return None;
    }
    if thickness != 0.0 {
        return None;
    }
    let mut pl = document::entities::Polyline3D::new();
    pl.common = common;
    pl.common.handle = handles[0];
    pl.vertices = verts
        .iter()
        .map(|(p, _)| document::entities::Vertex3DPolyline::new(v3(*p)))
        .collect();
    if closed {
        pl.close();
    }
    Some((handles, vec![EntityType::Polyline3D(Box::new(pl))]))
}

/// Stitch directed segments into a single chain by matching endpoints,
/// flipping each segment so the chain runs head-to-tail. Returns the
/// ordered chain and whether it closes on itself, or `None` when the
/// segments don't form one connected path (a gap or a branch).
fn stitch(mut segs: Vec<Seg>) -> Option<(Vec<Seg>, bool)> {
    let mut chain = vec![segs.remove(0)];

    // Grow off the tail.
    loop {
        let end = chain.last().unwrap().b;
        let Some(idx) = segs
            .iter()
            .position(|s| s.a.distance(end) <= JOIN_EPS || s.b.distance(end) <= JOIN_EPS)
        else {
            break;
        };
        let mut s = segs.remove(idx);
        if s.a.distance(end) > JOIN_EPS {
            s.flip();
        }
        chain.push(s);
    }

    // Grow off the head.
    loop {
        let start = chain.first().unwrap().a;
        let Some(idx) = segs
            .iter()
            .position(|s| s.a.distance(start) <= JOIN_EPS || s.b.distance(start) <= JOIN_EPS)
        else {
            break;
        };
        let mut s = segs.remove(idx);
        if s.b.distance(start) > JOIN_EPS {
            s.flip();
        }
        chain.insert(0, s);
    }

    if !segs.is_empty() {
        return None; // disconnected or branched selection
    }
    let closed =
        chain.len() >= 2 && chain.first().unwrap().a.distance(chain.last().unwrap().b) <= JOIN_EPS;
    Some((chain, closed))
}

#[cfg(test)]
mod join_tests {
    use super::*;
    use document::entities::{Line as LineEnt, LwVertex};
    use document::Handle;

    fn line(x0: f64, y0: f64, x1: f64, y1: f64, thickness: f64) -> EntityType {
        let mut l = LineEnt::new();
        l.start = Vector3::new(x0, y0, 0.0);
        l.end = Vector3::new(x1, y1, 0.0);
        l.thickness = thickness;
        EntityType::Line(l)
    }

    fn lw_2pts(p0: (f64, f64), p1: (f64, f64), thickness: f64) -> EntityType {
        let mut pl = document::entities::LwPolyline::new();
        pl.vertices = vec![
            LwVertex::new(Vector2::new(p0.0, p0.1)),
            LwVertex::new(Vector2::new(p1.0, p1.1)),
        ];
        pl.thickness = thickness;
        EntityType::LwPolyline(pl)
    }

    // JOIN rebuilds the result entity; thickness must follow the chain's first
    // entity (the same source `common` comes from), not reset to 0 (#916).
    #[test]
    fn join_keeps_source_thickness() {
        let h1 = Handle::new(1);
        let h2 = Handle::new(2);
        let mut e1 = lw_2pts((0.0, 0.0), (10.0, 0.0), 2.5);
        let EntityType::LwPolyline(source) = &mut e1 else {
            unreachable!();
        };
        source.normal = Vector3::new(0.0, 0.0, -1.0);
        // The -Z normal maps the source endpoint to world X=-10.
        let e2 = line(-10.0, 0.0, -10.0, 10.0, 0.0);
        let (removed, out) = join_entities(&[(h1, &e1), (h2, &e2)]).expect("chain joins");
        assert_eq!(removed.len(), 2);
        let Some(EntityType::LwPolyline(pl)) = out.first() else {
            panic!("expected joined lwpolyline");
        };
        assert!(
            (pl.thickness - 2.5).abs() < 1e-12,
            "joined polyline must keep source thickness, got {}",
            pl.thickness
        );
        assert_eq!(pl.normal, Vector3::new(0.0, 0.0, -1.0));
    }

    // A collinear straight run collapses to a single Line; its thickness must
    // come from the first source entity too, not default to 0.
    #[test]
    fn collinear_join_keeps_thickness() {
        let h1 = Handle::new(1);
        let h2 = Handle::new(2);
        let e1 = line(0.0, 0.0, 5.0, 0.0, 1.25);
        let e2 = line(5.0, 0.0, 10.0, 0.0, 0.0);
        let (_, out) = join_entities(&[(h1, &e1), (h2, &e2)]).expect("chain joins");
        let Some(EntityType::Line(l)) = out.first() else {
            panic!("expected collapsed line");
        };
        assert!(
            (l.thickness - 1.25).abs() < 1e-12,
            "collapsed line must keep source thickness, got {}",
            l.thickness
        );
    }

    // Several separate squares of lines join square by square (#1765).
    #[test]
    fn separate_chains_join_one_by_one() {
        let square = |o: f64, size: f64| {
            [
                line(o, o, o + size, o, 0.0),
                line(o + size, o, o + size, o + size, 0.0),
                line(o + size, o + size, o, o + size, 0.0),
                line(o, o + size, o, o, 0.0),
            ]
        };
        let lines: Vec<EntityType> = square(0.0, 10.0)
            .into_iter()
            .chain(square(2.0, 6.0))
            .collect();
        let lone = line(50.0, 0.0, 60.0, 0.0, 0.0);
        let mut pairs: Vec<(Handle, &EntityType)> = lines
            .iter()
            .enumerate()
            .map(|(index, entity)| (Handle::new(index as u64 + 1), entity))
            .collect();
        pairs.push((Handle::new(99), &lone));
        let (removed, out) = join_entities(&pairs).expect("both squares join");
        assert_eq!(removed.len(), 8);
        assert!(!removed.contains(&Handle::new(99)));
        assert_eq!(out.len(), 2);
        assert!(out
            .iter()
            .all(|entity| matches!(entity, EntityType::LwPolyline(pl) if pl.is_closed)));
    }

    // Collinear lines with a gap join into one line spanning it (#2017).
    #[test]
    fn collinear_lines_join_across_a_gap() {
        let (e1, e2) = (
            line(0.0, 0.0, 4.0, 0.0, 0.0),
            line(7.0, 0.0, 10.0, 0.0, 0.0),
        );
        let pairs = [(Handle::new(1), &e1), (Handle::new(2), &e2)];
        let (removed, out) = join_entities(&pairs).expect("gap joins");
        assert_eq!(removed.len(), 2);
        let [EntityType::Line(l)] = out.as_slice() else {
            panic!("expected one line");
        };
        assert_eq!((l.start.x, l.end.x), (0.0, 10.0));
        let skew = line(7.0, 1.0, 10.0, 2.0, 0.0);
        assert!(join_entities(&[(Handle::new(1), &e1), (Handle::new(2), &skew)]).is_none());
    }

    #[test]
    fn source_join_consumes_only_compatible_lines_and_keeps_direction() {
        let source_handle = Handle::new(11);
        let rejected_handle = Handle::new(12);
        let joined_handle = Handle::new(13);
        let mut source = line(5.0, 0.0, 1.0, 0.0, 2.0);
        source.common_mut().handle = source_handle;
        let rejected = line(1.0, 0.0, 1.0, 2.0, 0.0);
        let joined = line(8.0, 0.0, 6.0, 0.0, 0.0);
        let (result, consumed) = join_to_source(
            &source,
            &[(rejected_handle, &rejected), (joined_handle, &joined)],
        )
        .unwrap();
        assert_eq!(consumed, vec![joined_handle]);
        let EntityType::Line(result) = result else {
            panic!("expected a line");
        };
        assert_eq!(result.common.handle, source_handle);
        assert_eq!(result.start, Vector3::new(8.0, 0.0, 0.0));
        assert_eq!(result.end, Vector3::new(1.0, 0.0, 0.0));
        assert_eq!(result.thickness, 2.0);
    }

    #[test]
    fn source_join_elevates_splines_and_clears_fit_representation() {
        let source_handle = Handle::new(21);
        let candidate_handle = Handle::new(22);
        let mut source = document::entities::Spline::new();
        source.common.handle = source_handle;
        source.degree = 1;
        source.control_points = vec![Vector3::new(0.0, 0.0, 0.0), Vector3::new(1.0, 0.0, 0.0)];
        source.knots = vec![0.0, 0.0, 1.0, 1.0];
        source.fit_points = vec![Vector3::new(0.0, 0.0, 0.0)];
        source.dwg_flags1 = 1;
        source.dxf_flags = 32 | 1024;
        let mut candidate = document::entities::Spline::new();
        candidate.degree = 3;
        candidate.control_points = vec![
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::new(1.3, 0.2, 0.0),
            Vector3::new(1.7, 0.8, 0.0),
            Vector3::new(2.0, 1.0, 0.0),
        ];
        candidate.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let candidate_entity = EntityType::Spline(Box::new(candidate));
        let (result, consumed) = join_to_source(
            &EntityType::Spline(Box::new(source)),
            &[(candidate_handle, &candidate_entity)],
        )
        .unwrap();
        assert_eq!(consumed, vec![candidate_handle]);
        let EntityType::Spline(result) = result else {
            panic!("expected a spline");
        };
        assert_eq!(result.common.handle, source_handle);
        assert_eq!(result.degree, 3);
        assert!(result.fit_points.is_empty());
        assert_eq!(result.dwg_flags1 & 1, 0);
        assert_eq!(result.dxf_flags & (32 | 1024), 0);
        assert!(result.flags.planar);
    }

    #[test]
    fn rejoining_a_broken_survey_arc_keeps_the_open_span_in_both_pick_orders() {
        use super::super::break_cmd::break_entity;

        let mut arc = document::entities::Arc::new();
        arc.center = Vector3::new(6_517_637.1566, 6_568_363.3497, 0.0);
        arc.radius = 0.53;
        arc.start_angle = 198_f64.to_radians();
        arc.end_angle = 105_f64.to_radians();
        let point = DVec3::new(arc.center.x + arc.radius, arc.center.y, 0.0);
        let parts = break_entity(&EntityType::Arc(arc.clone()), point, point, DVec3::Z).unwrap();
        assert_eq!(parts.len(), 2);

        for (first, second) in [(0, 1), (1, 0)] {
            let handle = Handle::new(42);
            let (joined, consumed) =
                join_to_source(&parts[first], &[(handle, &parts[second])]).unwrap();
            assert_eq!(consumed, vec![handle]);
            let EntityType::Arc(result) = joined else {
                panic!("rejoining the two pieces must leave the original gap open");
            };
            assert_eq!(result.center, arc.center);
            assert_eq!(result.radius, arc.radius);
            assert!((result.start_angle - arc.start_angle).abs() < 1e-12);
            assert!((result.end_angle - arc.end_angle).abs() < 1e-12);
        }
    }

    /// A quarter arc from (10, 0) to (0, 10) and a line on from there to
    /// (-5, 10), both in the plane of `normal`.
    fn arc_and_line(normal: Vector3) -> (EntityType, EntityType) {
        let mut arc = document::entities::Arc::new();
        arc.radius = 10.0;
        arc.end_angle = std::f64::consts::FRAC_PI_2;
        arc.normal = normal;
        let plane = crate::entities::curve::ocs_plane(normal, 0.0);
        let at = |x, y| {
            let [x, y, z] = plane.point_at([x, y]);
            Vector3::new(x, y, z)
        };
        let line = document::entities::Line::from_points(at(0.0, 10.0), at(-5.0, 10.0));
        (EntityType::Arc(arc), EntityType::Line(line))
    }

    #[test]
    fn an_arc_and_a_line_join_whichever_way_their_plane_faces() {
        for normal in [
            Vector3::new(0.0, 0.0, 1.0),
            Vector3::new(0.0, 0.0, -1.0),
            Vector3::new(0.0, -1.0, 0.0),
            Vector3::new(0.6, 0.0, 0.8),
        ] {
            let (arc, line) = arc_and_line(normal);
            let (gone, made) =
                join_entities(&[(Handle::new(5), &arc), (Handle::new(6), &line)]).expect("joins");
            assert_eq!((gone.len(), made.len()), (2, 1), "{normal:?}");
            let joined = crate::entities::curve::entity_curve(&made[0]).expect("a curve");
            let plane = crate::entities::curve::ocs_plane(normal, 0.0);
            let half = 10.0 * std::f64::consts::FRAC_1_SQRT_2;
            // The start, the middle of the arc, the corner and the end.
            for at in [[10.0, 0.0], [half, half], [0.0, 10.0], [-5.0, 10.0]] {
                let point = plane.point_at(at);
                let t = joined.parameter_at(point).expect("near it");
                let gap = DVec3::from_array(joined.point_at(t)).distance(DVec3::from_array(point));
                assert!(gap < 1e-6, "{normal:?} {at:?}: {gap}");
            }
        }
    }

    #[test]
    fn objects_of_two_planes_do_not_join() {
        let (arc, _) = arc_and_line(Vector3::new(0.0, -1.0, 0.0));
        let away = EntityType::Line(document::entities::Line::from_points(
            Vector3::new(0.0, 0.0, 10.0),
            Vector3::new(0.0, 5.0, 10.0),
        ));
        assert!(join_entities(&[(Handle::new(5), &arc), (Handle::new(6), &away)]).is_none());
    }

    #[test]
    fn complementary_arcs_make_a_circle_in_either_order() {
        let arc = |start, end| {
            let mut a = document::entities::Arc::new();
            a.radius = 0.4;
            a.start_angle = start;
            a.end_angle = end;
            EntityType::Arc(a)
        };
        let (a, b) = (arc(2.1, 4.7), arc(4.7, 2.1));
        for (source, other) in [(&a, &b), (&b, &a)] {
            let (joined, _) = join_to_source(source, &[(Handle::new(8), other)]).unwrap();
            assert!(matches!(joined, EntityType::Circle(c) if c.radius == 0.4));
        }
    }

    /// An arc of an ellipse with half axes 20 and 5, measured from the other
    /// end of its major axis when `turned`.
    fn elliptical_arc(start: f64, end: f64, turned: bool) -> EntityType {
        let mut arc = document::entities::Ellipse::new();
        arc.center = Vector3::new(3.0, 4.0, 5.0);
        arc.minor_axis_ratio = 0.25;
        let (axis, turn) = if turned { (-20.0, std::f64::consts::PI) } else { (20.0, 0.0) };
        arc.major_axis = Vector3::new(axis, 0.0, 0.0);
        arc.start_parameter = start + turn;
        arc.end_parameter = end + turn;
        EntityType::Ellipse(Box::new(arc))
    }

    #[test]
    fn arcs_of_one_ellipse_join() {
        for turned in [false, true] {
            // Touching, then across a gap.
            for start in [1.5, 2.0] {
                let (a, b) = (elliptical_arc(0.5, 1.5, false), elliptical_arc(start, 3.0, turned));
                let (gone, made) =
                    join_entities(&[(Handle::new(5), &a), (Handle::new(6), &b)]).expect("joins");
                assert_eq!((gone.len(), made.len()), (2, 1));
                let EntityType::Ellipse(joined) = &made[0] else {
                    panic!("expected an elliptical arc");
                };
                assert!((joined.start_parameter - 0.5).abs() < 1e-9);
                assert!((joined.end_parameter - 3.0).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn complementary_arcs_of_an_ellipse_make_it_whole() {
        let (a, b) = (elliptical_arc(1.0, 4.0, false), elliptical_arc(4.0, 1.0, false));
        for (source, other) in [(&a, &b), (&b, &a)] {
            let (joined, _) = join_to_source(source, &[(Handle::new(8), other)]).unwrap();
            assert!(matches!(joined, EntityType::Ellipse(e) if is_whole(&e)));
        }
    }

    #[test]
    fn arcs_of_two_ellipses_stay_apart() {
        let a = elliptical_arc(0.5, 1.5, false);
        let EntityType::Ellipse(other) = elliptical_arc(1.5, 3.0, false) else {
            unreachable!()
        };
        let (mut moved, mut flatter, mut whole) = (other.clone(), other.clone(), other);
        moved.center.x += 1.0;
        flatter.minor_axis_ratio = 0.2;
        whole.start_parameter = 0.0;
        whole.end_parameter = std::f64::consts::TAU;
        for other in [moved, flatter, whole] {
            assert!(join_to_source(&a, &[(Handle::new(8), &EntityType::Ellipse(other))]).is_none());
        }
    }

    #[test]
    fn an_elliptical_arc_source_accepts_the_typed_close_option() {
        let mut command =
            JoinCommand::new().with_source(Handle::new(31), elliptical_arc(0.5, 1.5, false));
        assert!(command.input_kind().wants_text());
        let Some(CmdResult::Edit(DocumentEdit::ReplaceMany(mut replacements, _))) =
            command.on_text_input("Close")
        else {
            panic!("expected the arc to close");
        };
        assert!(matches!(replacements[0].1.pop(), Some(EntityType::Ellipse(e)) if is_whole(&e)));
    }

    #[test]
    fn arc_source_accepts_the_typed_close_option() {
        let handle = Handle::new(31);
        let mut arc = document::entities::Arc::new();
        arc.common.handle = handle;
        arc.center = Vector3::new(2.0, 3.0, 4.0);
        arc.radius = 5.0;
        arc.thickness = 0.75;
        let mut command = JoinCommand::new().with_source(handle, EntityType::Arc(arc));
        assert!(command.input_kind().wants_text());
        assert!(command.point_step_accepts_keywords());
        let Some(CmdResult::Edit(DocumentEdit::ReplaceMany(mut replacements, _))) = command.on_text_input("Close")
        else {
            panic!("expected the arc to close");
        };
        let Some(EntityType::Circle(circle)) = replacements[0].1.pop() else {
            panic!("expected a circle");
        };
        assert_eq!(circle.center, Vector3::new(2.0, 3.0, 4.0));
        assert_eq!(circle.radius, 5.0);
        assert_eq!(circle.thickness, 0.75);
    }
}

/// True when every vertex lies on one straight line (within tolerance).
fn is_collinear(verts: &[(DVec3, f64)]) -> bool {
    if verts.len() < 3 {
        return true;
    }
    let dir = verts[1].0 - verts[0].0;
    if dir.length() < JOIN_EPS {
        return false;
    }
    let dir = dir.normalize();
    verts
        .windows(2)
        .all(|w| (w[1].0 - w[0].0).cross(dir).length() <= 1e-6)
}

// ── Autocomplete registry ─────────────────────────────────
inventory::submit!(crate::command::CommandRegistration { names: &["JOIN"] }); // JoinCommand

#[cfg(test)]
mod space_polyline_tests {
    use super::*;
    use document::entities::{Line, Polyline3D};

    fn space_polyline(handle: u64, points: &[[f64; 3]]) -> EntityType {
        let mut polyline =
            Polyline3D::from_points(points.iter().map(|p| Vector3::new(p[0], p[1], p[2])).collect());
        polyline.common.handle = Handle::new(handle);
        polyline.common.layer = "Pipes".into();
        EntityType::Polyline3D(Box::new(polyline))
    }

    fn line(handle: u64, a: [f64; 3], b: [f64; 3]) -> EntityType {
        let mut line = Line::from_points(
            Vector3::new(a[0], a[1], a[2]),
            Vector3::new(b[0], b[1], b[2]),
        );
        line.common.handle = Handle::new(handle);
        EntityType::Line(line)
    }

    fn points(entity: &EntityType) -> Vec<[f64; 3]> {
        let EntityType::Polyline3D(polyline) = entity else {
            panic!("expected a 3D polyline, got {entity:?}")
        };
        polyline
            .vertices
            .iter()
            .map(|v| [v.position.x, v.position.y, v.position.z])
            .collect()
    }

    #[test]
    fn a_3d_polyline_takes_in_the_lines_that_touch_it() {
        let source = space_polyline(1, &[[0.0, 0.0, 0.0], [10.0, 0.0, 5.0]]);
        let next = line(2, [20.0, 0.0, 5.0], [10.0, 0.0, 5.0]);
        let last = space_polyline(3, &[[20.0, 0.0, 5.0], [20.0, 10.0, 9.0]]);
        let expected = vec![
            [0.0, 0.0, 0.0],
            [10.0, 0.0, 5.0],
            [20.0, 0.0, 5.0],
            [20.0, 10.0, 9.0],
        ];
        let others = [(Handle::new(2), &next), (Handle::new(3), &last)];
        let (joined, used) = join_to_source(&source, &others).expect("joined to the source");
        assert_eq!(used.len(), 2);
        assert_eq!(points(&joined), expected);
        assert_eq!(joined.common().handle, Handle::new(1));
        assert_eq!(joined.common().layer, "Pipes");

        let all = [(Handle::new(1), &source), others[0], others[1]];
        let (_, joined) = join_entities(&all).expect("joined at once");
        assert_eq!(points(&joined[0]), expected);
    }

    /// Level or straight, it is still the 3D polyline it was.
    #[test]
    fn a_level_3d_polyline_stays_one() {
        let source = space_polyline(1, &[[0.0, 0.0, 2.0], [10.0, 0.0, 2.0]]);
        for end in [[20.0, 0.0, 2.0], [10.0, 9.0, 2.0]] {
            let next = line(2, [10.0, 0.0, 2.0], end);
            let (joined, _) = join_to_source(&source, &[(Handle::new(2), &next)]).expect("joined");
            assert_eq!(points(&joined).last(), Some(&end));
        }
    }

    #[test]
    fn a_flat_polyline_does_not_become_a_3d_one() {
        let mut flat = document::LwPolyline::new();
        flat.common.handle = Handle::new(1);
        flat.vertices = [[0.0, 0.0], [10.0, 0.0]]
            .map(|p| document::entities::LwVertex::new(Vector2::new(p[0], p[1])))
            .to_vec();
        let flat = EntityType::LwPolyline(flat);
        let next = space_polyline(2, &[[10.0, 0.0, 0.0], [20.0, 0.0, 5.0]]);
        assert!(join_to_source(&flat, &[(Handle::new(2), &next)]).is_none());
    }
}
