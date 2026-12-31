//! The entities a solve reads, registered in one kernel system, and the points
//! and lines their references name.

use super::*;

/// A kernel system over the entities of a document, which it takes in the first
/// time a reference names them.
pub(super) struct Sketch<'d> {
    pub(super) document: &'d document::Document,
    pub(super) sys: System,
    pub(super) cache: HashMap<Handle, EntityGeom>,
}

impl<'d> Sketch<'d> {
    pub(super) fn new(document: &'d document::Document) -> Self {
        Self { document, sys: System::new(), cache: HashMap::new() }
    }

    pub(super) fn add(&mut self, constraint: impl Constraint + 'static) {
        self.sys.add_constraint(Rc::new(constraint));
    }

    pub(super) fn driven_point(&mut self, x: f64, y: f64) -> GPoint {
        GPoint::new(self.sys.add_param(x, true), self.sys.add_param(y, true))
    }

    /// The two components of `line` as the parameters stand now.
    pub(super) fn span(&self, line: GLine) -> [f64; 2] {
        let store = self.sys.store();
        [
            store.get(line.p2.x) - store.get(line.p1.x),
            store.get(line.p2.y) - store.get(line.p1.y),
        ]
    }

    pub(super) fn length(&self, line: GLine) -> f64 {
        let [dx, dy] = self.span(line);
        (dx * dx + dy * dy).sqrt()
    }

    /// Resolves one [`ParametricRef`] against the entity-geometry cache, registering
    /// the entity on first use. `None` if the handle is dangling, isn't a
    /// supported entity type, or (for a point ref) uses a marker that entity
    /// type doesn't support.
    pub(super) fn geometry(&mut self, r: ParametricRef) -> Option<EntityGeom> {
        if let Some(geometry) = self.cache.get(&r.entity) {
            return Some(geometry.clone());
        }
        let geometry = register_entity(self.document, &mut self.sys, r.entity)?;
        self.cache.insert(r.entity, geometry.clone());
        Some(geometry)
    }

    /// Resolves a point reference and installs the kernel equations for standard
    /// implicit midpoints. Endpoint and center markers reuse entity parameters;
    /// midpoint markers are derived parameters so moving either parent geometry
    /// or another constrained object recomputes them in the same solve.
    pub(super) fn point(&mut self, reference: ParametricRef) -> Option<GPoint> {
        let marker = reference.marker?;
        let geometry = self.geometry(reference)?;
        if let Some(point) = geometry.point_for_marker(marker) {
            return Some(point);
        }
        if let Some(segment) = reference
            .segment_center_index()
            .and_then(|index| geometry.arc_segment(index))
        {
            return Some(segment.arc.circle.center);
        }

        let midpoint_line = reference
            .segment_midpoint_index()
            .and_then(|index| geometry.line_segment(index))
            .or_else(|| {
                (marker == -2)
                    .then_some(&geometry)
                    .and_then(|geometry| match geometry {
                        EntityGeom::Line(line) => Some(*line),
                        _ => None,
                    })
            });
        if let Some(line) = midpoint_line {
            return Some(self.middle_of_line(line));
        }
        if let Some(segment) = reference
            .segment_midpoint_index()
            .and_then(|index| geometry.arc_segment(index))
        {
            return Some(self.middle_of_segment(segment.arc));
        }
        if marker != -2 {
            return None;
        }

        match geometry {
            EntityGeom::Arc(arc) => Some(self.middle_of_arc(arc)),
            EntityGeom::Ellipse(ellipse) => self.middle_of_ellipse(reference.entity, ellipse),
            EntityGeom::Spline { curve, .. } if !curve.periodic => {
                Some(self.middle_of_spline(curve))
            }
            _ => None,
        }
    }

    /// Hold `middle` at the mean of `ends`.
    fn halve(&mut self, middle: ParamId, ends: [ParamId; 2]) {
        self.add(CenterOfGravity::new(middle, ends.to_vec(), vec![0.5, 0.5]));
    }

    fn middle_of_line(&mut self, line: GLine) -> GPoint {
        let (x1, y1, x2, y2) = {
            let store = self.sys.store();
            (
                store.get(line.p1.x),
                store.get(line.p1.y),
                store.get(line.p2.x),
                store.get(line.p2.y),
            )
        };
        let point = GPoint::new(
            self.sys.add_param((x1 + x2) * 0.5, false),
            self.sys.add_param((y1 + y2) * 0.5, false),
        );
        self.halve(point.x, [line.p1.x, line.p2.x]);
        self.halve(point.y, [line.p1.y, line.p2.y]);
        point
    }

    /// A free point seeded where `curve` stands at the parameter `at`.
    fn point_seeded_on(&mut self, curve: &dyn ocs_constraints::geo::Curve, at: f64) -> GPoint {
        let value = curve.value(self.sys.store(), at, 0.0, None);
        GPoint::new(self.sys.add_param(value.x, false), self.sys.add_param(value.y, false))
    }

    fn tie_to_curve(
        &mut self,
        point: GPoint,
        curve: Rc<dyn ocs_constraints::geo::Curve>,
        parameter: ParamId,
    ) {
        self.add(CurveValue::new(point, point.x, curve.clone(), parameter));
        self.add(CurveValue::new(point, point.y, curve, parameter));
    }

    fn middle_of_segment(&mut self, arc: GArc) -> GPoint {
        let (start, end) = {
            let store = self.sys.store();
            (store.get(arc.start_angle), store.get(arc.end_angle))
        };
        let parameter_value = (start + end) * 0.5;
        let parameter = self.sys.add_param(parameter_value, false);
        self.halve(parameter, [arc.start_angle, arc.end_angle]);
        let point = self.point_seeded_on(&arc, parameter_value);
        self.tie_to_curve(point, Rc::new(arc), parameter);
        point
    }

    fn middle_of_arc(&mut self, arc: GArc) -> GPoint {
        let (start, end) = {
            let store = self.sys.store();
            (store.get(arc.start_angle), store.get(arc.end_angle))
        };
        let parameter_value = if end < start {
            (start + end + std::f64::consts::TAU) * 0.5
        } else {
            (start + end) * 0.5
        };
        let end_parameter = if end < start {
            let adjusted = self.sys.add_param(end + std::f64::consts::TAU, false);
            let turn = self.sys.add_param(std::f64::consts::TAU, true);
            self.add(Difference::new(arc.end_angle, adjusted, turn));
            adjusted
        } else {
            arc.end_angle
        };
        let parameter = self.sys.add_param(parameter_value, false);
        self.halve(parameter, [arc.start_angle, end_parameter]);
        let point = self.point_seeded_on(&arc, parameter_value);
        self.tie_to_curve(point, Rc::new(arc), parameter);
        point
    }

    fn middle_of_ellipse(&mut self, handle: Handle, ellipse: GEllipse) -> Option<GPoint> {
        let EntityType::Ellipse(source) = self.document.get_entity(handle)? else {
            return None;
        };
        if source.is_full() {
            return None;
        }
        let parameter_value = (source.start_parameter + source.end_parameter) * 0.5;
        let point = self.point_seeded_on(&ellipse, parameter_value);
        let parameter = self.sys.add_param(parameter_value, true);
        self.tie_to_curve(point, Rc::new(ellipse), parameter);
        Some(point)
    }

    fn middle_of_spline(&mut self, curve: GBSpline) -> GPoint {
        let from = curve.knots[curve.degree];
        let to = curve.knots[curve.poles.len()];
        let parameter_value = (from + to) * 0.5;
        let point = self.point_seeded_on(&curve, parameter_value);
        let parameter = self.sys.add_param(parameter_value, true);
        self.add(PointOnBSpline::new(point.x, parameter, SplineCoord::X, curve.clone()));
        self.add(PointOnBSpline::new(point.y, parameter, SplineCoord::Y, curve));
        point
    }

    pub(super) fn whole_line(&mut self, r: ParametricRef) -> Option<GLine> {
        let geometry = self.geometry(r)?;
        match geometry {
            EntityGeom::Line(line) | EntityGeom::Ray(line) | EntityGeom::XLine(line) => Some(line),
            EntityGeom::Polyline { .. } => geometry.line_segment(r.segment_index()?),
            _ => None,
        }
    }

    pub(super) fn bounded_line(&mut self, r: ParametricRef) -> Option<GLine> {
        let geometry = self.geometry(r)?;
        match geometry {
            EntityGeom::Line(line) => Some(line),
            EntityGeom::Polyline { .. } => geometry.line_segment(r.segment_index()?),
            _ => None,
        }
    }

    pub(super) fn whole_circle(&mut self, r: ParametricRef) -> Option<GCircle> {
        match self.geometry(r)? {
            EntityGeom::Circle(circ) => Some(circ),
            EntityGeom::Arc(a) => Some(a.circle),
            EntityGeom::Point(_)
            | EntityGeom::TextLine(_)
            | EntityGeom::Line(_)
            | EntityGeom::Ray(_)
            | EntityGeom::XLine(_)
            | EntityGeom::Polyline { .. }
            | EntityGeom::Ellipse(_)
            | EntityGeom::Spline { .. } => None,
        }
    }

    /// A line, or the axis of a text or an ellipse, that gives a direction, and
    /// whether the direction meant is the one across it.
    pub(super) fn directional_line(&mut self, r: ParametricRef) -> Option<(GLine, bool)> {
        let geometry = self.geometry(r)?;
        let minor_axis = matches!(r.directional_axis(), Some(DirectionalAxis::EllipseMinor));
        let line = match geometry {
            EntityGeom::TextLine(line)
                if matches!(r.directional_axis(), Some(DirectionalAxis::TextBaseline)) =>
            {
                line
            }
            EntityGeom::Line(line) | EntityGeom::Ray(line) | EntityGeom::XLine(line)
                if r.marker.is_none() =>
            {
                line
            }
            EntityGeom::Polyline { .. } => geometry.line_segment(r.segment_index()?)?,
            EntityGeom::Ellipse(ellipse)
                if matches!(
                    r.directional_axis(),
                    Some(DirectionalAxis::EllipseMajor | DirectionalAxis::EllipseMinor)
                ) =>
            {
                GLine {
                    p1: ellipse.center,
                    p2: ellipse.focus1,
                }
            }
            _ => return None,
        };
        Some((line, minor_axis))
    }

    /// The kernel parameters a `Fixed` constraint on `r` holds in place: a
    /// polyline segment's endpoints (plus center/radius for an arc segment), one
    /// addressable point, or every intrinsic parameter of a whole entity. Arc
    /// pins its five intrinsic params only — `start`/`end` are already tied to
    /// those by the arc-rules `CurveValue` constraints `solve_scope` adds;
    /// Ellipse likewise pins center + radmin, `focus1` being tied to `center`
    /// by the ellipse-rules `Difference` constraints.
    pub(super) fn fixed_pin_params(&mut self, r: ParametricRef) -> Vec<ParamId> {
        if let Some(index) = r.segment_index() {
            let Some(geometry) = self.geometry(r) else {
                return Vec::new();
            };
            if let Some(line) = geometry.line_segment(index) {
                return vec![line.p1.x, line.p1.y, line.p2.x, line.p2.y];
            }
            return geometry
                .arc_segment(index)
                .map(|segment| {
                    let arc = segment.arc;
                    vec![
                        arc.start.x,
                        arc.start.y,
                        arc.end.x,
                        arc.end.y,
                        arc.circle.center.x,
                        arc.circle.center.y,
                        arc.circle.rad,
                    ]
                })
                .unwrap_or_default();
        }
        if r.marker.is_some() {
            return self
                .point(r)
                .map(|point| vec![point.x, point.y])
                .unwrap_or_default();
        }
        match self.geometry(r) {
            Some(EntityGeom::Point(point)) => vec![point.x, point.y],
            Some(EntityGeom::Polyline { points, .. }) => {
                points.iter().flat_map(|point| [point.x, point.y]).collect()
            }
            Some(EntityGeom::TextLine(line))
            | Some(EntityGeom::Line(line))
            | Some(EntityGeom::Ray(line))
            | Some(EntityGeom::XLine(line)) => vec![line.p1.x, line.p1.y, line.p2.x, line.p2.y],
            Some(EntityGeom::Circle(circle)) => vec![circle.center.x, circle.center.y, circle.rad],
            Some(EntityGeom::Arc(arc)) => vec![
                arc.circle.center.x,
                arc.circle.center.y,
                arc.circle.rad,
                arc.start_angle,
                arc.end_angle,
            ],
            Some(EntityGeom::Ellipse(ellipse)) => {
                vec![ellipse.center.x, ellipse.center.y, ellipse.radmin]
            }
            Some(EntityGeom::Spline { curve, .. }) => curve
                .poles
                .iter()
                .flat_map(|point| [point.x, point.y])
                .collect(),
            None => Vec::new(),
        }
    }

    /// The kernel parameters that hold `reference` exactly where it stands.
    pub(super) fn anchor_params(&mut self, reference: ParametricRef) -> Vec<ParamId> {
        if let Some(index) = reference.segment_index() {
            self.geometry(reference)
                .and_then(|geometry| geometry.line_segment(index))
                .map(|line| vec![line.p1.x, line.p1.y, line.p2.x, line.p2.y])
                .unwrap_or_default()
        } else if reference.marker.is_some() {
            self.point(reference)
                .map(|point| vec![point.x, point.y])
                .unwrap_or_default()
        } else {
            match self.geometry(reference) {
                Some(EntityGeom::Point(point)) => vec![point.x, point.y],
                Some(EntityGeom::TextLine(line))
                | Some(EntityGeom::Line(line))
                | Some(EntityGeom::Ray(line))
                | Some(EntityGeom::XLine(line)) => {
                    vec![line.p1.x, line.p1.y, line.p2.x, line.p2.y]
                }
                Some(EntityGeom::Polyline { points, .. }) => {
                    points.iter().flat_map(|point| [point.x, point.y]).collect()
                }
                Some(EntityGeom::Circle(circle)) => {
                    vec![circle.center.x, circle.center.y, circle.rad]
                }
                Some(EntityGeom::Arc(arc)) => vec![
                    arc.circle.center.x,
                    arc.circle.center.y,
                    arc.circle.rad,
                    arc.start_angle,
                    arc.end_angle,
                ],
                Some(EntityGeom::Ellipse(ellipse)) => vec![
                    ellipse.center.x,
                    ellipse.center.y,
                    ellipse.focus1.x,
                    ellipse.focus1.y,
                    ellipse.radmin,
                ],
                Some(EntityGeom::Spline { curve, .. }) => curve
                    .poles
                    .iter()
                    .flat_map(|point| [point.x, point.y])
                    .collect(),
                None => Vec::new(),
            }
        }
    }
}

/// Hold the distance between two points at `length`.
///
/// `P2PDistance` divides by the current distance, so a zero-length segment
/// gives the solver a NaN Jacobian. Keep coincident endpoints together with
/// per-axis differences instead.
pub(super) fn retain_segment_length(
    sys: &mut System,
    line: GLine,
    current_length: f64,
    length: f64,
) {
    let GLine { p1: a, p2: b } = line;
    if current_length > f64::EPSILON && length > f64::EPSILON {
        let target = sys.add_param(length, true);
        sys.add_constraint(Rc::new(P2PDistance::new(a, b, target)));
        return;
    }
    let dx = sys.add_param(0.0, true);
    let dy = sys.add_param(0.0, true);
    sys.add_constraint(Rc::new(Difference::new(a.x, b.x, dx)));
    sys.add_constraint(Rc::new(Difference::new(a.y, b.y, dy)));
}
