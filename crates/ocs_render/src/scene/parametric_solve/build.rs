//! The kernel equations of one constraint.

use super::*;

type Equations = Vec<Rc<dyn Constraint>>;

/// What a constraint's equations take besides the geometry it names.
#[derive(Clone, Copy)]
pub(super) struct BuildInputs<'a> {
    pub(super) params: &'a ParameterTable,
    /// The side of the line a tangent circle was on before the edit.
    pub(super) tangent_side: Option<bool>,
    /// The end the two objects of a tangency share.
    pub(super) tangent_point: Option<ParametricRef>,
    /// The geometry before the edit, which a Fixed constraint holds.
    pub(super) originals: Option<&'a HashMap<Handle, std::sync::Arc<EntityType>>>,
}

impl<'a> BuildInputs<'a> {
    pub(super) fn of(params: &'a ParameterTable) -> Self {
        Self { params, tangent_side: None, tangent_point: None, originals: None }
    }
}

fn point_on_line(point: GPoint, line: GLine) -> Equations {
    vec![Rc::new(PointOnLine::new(point, line))]
}

fn same_point(a: GPoint, b: GPoint) -> Equations {
    vec![Rc::new(Equal::new(a.x, b.x, 1.0)), Rc::new(Equal::new(a.y, b.y, 1.0))]
}

/// The turn from the first line to the second that `degrees` in `sector` means.
fn sector_angle(degrees: f64, sector: u8) -> f64 {
    let angle = degrees.to_radians();
    match sector {
        angle_sector::ANTIPARALLEL_CLOCKWISE => std::f64::consts::PI - angle,
        angle_sector::PARALLEL_CLOCKWISE => -angle,
        angle_sector::ANTIPARALLEL_COUNTERCLOCKWISE => std::f64::consts::PI + angle,
        _ => angle,
    }
}

impl Sketch<'_> {
    /// Builds the kernel equations for one constraint. Unsupported references or
    /// invalid dimensional targets produce no equations.
    pub(super) fn equations(&mut self, c: &ParametricConstraint, inputs: &BuildInputs) -> Equations {
        if !c.enabled || !refs_share_supported_plane(self.document, &c.refs) {
            return Vec::new();
        }
        match c.kind {
            // `Coincident`/`Concentric`/`CenterPoint` all solve identically — two
            // points (an endpoint, a circle's center via the existing `-3` marker,
            // or a plain point) held equal on both axes. Only the DWG-native class
            // name and the UI entry point that produces their `refs` differ.
            ConstraintKind::Coincident | ConstraintKind::Concentric | ConstraintKind::CenterPoint => {
                self.points_equal(&c.refs)
            }
            ConstraintKind::Horizontal | ConstraintKind::Vertical => self.along_axis(c),
            ConstraintKind::Parallel => self.parallel(&c.refs),
            ConstraintKind::Perpendicular => self.perpendicular(&c.refs),
            ConstraintKind::Equal => self.equal(&c.refs),
            ConstraintKind::EqualDistance => self.equal_distance(&c.refs),
            ConstraintKind::Colinear => self.colinear(&c.refs),
            ConstraintKind::Midpoint => self.midpoint(&c.refs),
            ConstraintKind::PointOnCurve => self.point_on_curve(&c.refs),
            ConstraintKind::Symmetric => self.symmetric(&c.refs),
            ConstraintKind::Fixed => self.fixed(&c.refs, inputs.originals),
            ConstraintKind::Distance => self.distance(c, inputs),
            ConstraintKind::DistanceDirected => self.distance_directed(c, inputs),
            ConstraintKind::Angle => self.angle(c, inputs),
            ConstraintKind::Angle3Point => self.angle_at_vertex(c, inputs),
            ConstraintKind::Radius => self.radius(c, inputs, 1.0),
            // Same math as `Radius`, just `radius = target / 2` instead of
            // `radius = target` — `Equal`'s `ratio` param already supports
            // this, matching how the native format stores Diameter as the same
            // `ACRADIUSDIAMETERCONSTRAINT` class with a different mode byte
            // rather than a distinct one (`dwg_native_constraints.rs`).
            ConstraintKind::Diameter => self.radius(c, inputs, 0.5),
            // X-only/Y-only distance between two points. Positive standard
            // dimension values are magnitudes, so retain the geometry's current
            // orientation; an explicitly negative command value remains signed.
            ConstraintKind::DistanceX => self.distance_along(c, inputs, |point| point.x),
            ConstraintKind::DistanceY => self.distance_along(c, inputs, |point| point.y),
            ConstraintKind::Tangent => self.tangent(c, inputs),
            // Smooth edits the endpoint controls through opencadkernel's spatial
            // NURBS operation after the ordinary 2D system has settled.
            ConstraintKind::Smooth => Vec::new(),
            ConstraintKind::RigidSet => self.rigid_set(c),
            ConstraintKind::Normal => self.normal(&c.refs),
        }
    }

    fn point_on_bounded_arc(&mut self, point: GPoint, arc: GArc) -> Equations {
        let initial = BoundedArcValue::initial_parameter(self.sys.store(), point, arc);
        let parameter = self.sys.add_param(initial, false);
        vec![
            Rc::new(BoundedArcValue::new(point, point.x, arc, parameter)),
            Rc::new(BoundedArcValue::new(point, point.y, arc, parameter)),
        ]
    }

    fn points_equal(&mut self, refs: &[ParametricRef]) -> Equations {
        let [a, b] = refs else { return Vec::new() };
        let (Some(pa), Some(pb)) = (self.point(*a), self.point(*b)) else {
            return Vec::new();
        };
        same_point(pa, pb)
    }

    fn along_axis(&mut self, c: &ParametricConstraint) -> Equations {
        let fallback = if c.kind == ConstraintKind::Vertical {
            Vector3::UNIT_Y
        } else {
            Vector3::UNIT_X
        };
        let direction = c.axis_direction.unwrap_or(fallback);
        let length = direction.x.hypot(direction.y);
        let (dx, dy) = if length > 1.0e-12 {
            (direction.x / length, direction.y / length)
        } else {
            (fallback.x, fallback.y)
        };
        let datum = GLine {
            p1: self.driven_point(0.0, 0.0),
            p2: self.driven_point(dx, dy),
        };
        match c.refs.as_slice() {
            [reference] => self
                .directional_line(*reference)
                .map(|(line, minor_axis)| {
                    if minor_axis {
                        vec![
                            Rc::new(PerpendicularConstraint::new(self.sys.store(), line, datum))
                                as Rc<dyn Constraint>,
                        ]
                    } else {
                        vec![Rc::new(ParallelConstraint::new(self.sys.store(), line, datum))
                            as Rc<dyn Constraint>]
                    }
                })
                .unwrap_or_default(),
            [a, b] => match (self.point(*a), self.point(*b)) {
                (Some(a), Some(b)) => vec![Rc::new(ParallelConstraint::new(
                    self.sys.store(),
                    GLine { p1: a, p2: b },
                    datum,
                ))],
                _ => Vec::new(),
            },
            _ => Vec::new(),
        }
    }

    fn parallel(&mut self, refs: &[ParametricRef]) -> Equations {
        let [a, b] = refs else {
            return Vec::new();
        };
        let (Some(fixed), Some(moving)) = (self.whole_line(*a), self.whole_line(*b)) else {
            return Vec::new();
        };
        vec![Rc::new(ParallelConstraint::new(self.sys.store(), moving, fixed))]
    }

    fn perpendicular(&mut self, refs: &[ParametricRef]) -> Equations {
        let [a, b] = refs else {
            return Vec::new();
        };
        let (Some((fixed, fixed_minor)), Some((moving, moving_minor))) = (self.directional_line(*a), self.directional_line(*b)) else {
            return Vec::new();
        };
        if fixed_minor ^ moving_minor {
            vec![Rc::new(ParallelConstraint::new(self.sys.store(), moving, fixed))]
        } else {
            vec![Rc::new(PerpendicularConstraint::new(
                self.sys.store(),
                moving,
                fixed,
            ))]
        }
    }

    fn equal(&mut self, refs: &[ParametricRef]) -> Equations {
        let [a, b] = refs else {
            return Vec::new();
        };
        if let (Some(la), Some(lb)) = (self.bounded_line(*a), self.bounded_line(*b)) {
            return vec![Rc::new(EqualLineLength::new(lb, la))];
        }
        if let (Some(EntityGeom::Ellipse(a)), Some(EntityGeom::Ellipse(b))) = (self.geometry(*a), self.geometry(*b)) {
            return vec![Rc::new(EqualMajorAxesConic::new(
                GConic::Ellipse(a),
                GConic::Ellipse(b),
            ))];
        }
        let (Some(ca), Some(cb)) = (self.whole_circle(*a), self.whole_circle(*b)) else {
            return Vec::new();
        };
        vec![Rc::new(Equal::new(cb.rad, ca.rad, 1.0))]
    }

    fn equal_distance(&mut self, refs: &[ParametricRef]) -> Equations {
        let [a, b, c2, d] = refs else {
            return Vec::new();
        };
        let (Some(pa), Some(pb), Some(pc), Some(pd)) = (
            self.point(*a),
            self.point(*b),
            self.point(*c2),
            self.point(*d),
        ) else {
            return Vec::new();
        };
        vec![Rc::new(EqualLineLength::new(
            GLine { p1: pc, p2: pd },
            GLine { p1: pa, p2: pb },
        ))]
    }

    fn colinear(&mut self, refs: &[ParametricRef]) -> Equations {
        let [a, b] = refs else {
            return Vec::new();
        };
        let (Some(onto), Some(moving)) = (self.whole_line(*a), self.whole_line(*b)) else {
            return Vec::new();
        };
        // Pinning both of `moving`'s endpoints onto `onto`'s infinite
        // line forces the two to coincide (as long as `moving`'s own
        // two points stay distinct) — no dedicated "colinear" primitive
        // needed, `PointOnLine` applied twice does it.
        vec![
            Rc::new(PointOnLine::new(moving.p1, onto)),
            Rc::new(PointOnLine::new(moving.p2, onto)),
        ]
    }

    fn midpoint(&mut self, refs: &[ParametricRef]) -> Equations {
        let [a, b] = refs else {
            return Vec::new();
        };
        let (Some(p), Some(l)) = (self.point(*a), self.bounded_line(*b)) else {
            return Vec::new();
        };
        vec![
            Rc::new(CenterOfGravity::new(
                p.x,
                vec![l.p1.x, l.p2.x],
                vec![0.5, 0.5],
            )),
            Rc::new(CenterOfGravity::new(
                p.y,
                vec![l.p1.y, l.p2.y],
                vec![0.5, 0.5],
            )),
        ]
    }

    fn point_on_curve(&mut self, refs: &[ParametricRef]) -> Equations {
        let [a, b] = refs else {
            return Vec::new();
        };
        let (Some(p), Some(geom)) = (self.point(*a), self.geometry(*b)) else {
            return Vec::new();
        };
        match geom {
            EntityGeom::TextLine(l)
            | EntityGeom::Line(l)
            | EntityGeom::Ray(l)
            | EntityGeom::XLine(l) => point_on_line(p, l),
            EntityGeom::Circle(circ) => {
                let zero = self.sys.add_param(0.0, true);
                vec![Rc::new(P2CDistance::new(circ, p, zero))]
            }
            EntityGeom::Arc(a) => self.point_on_bounded_arc(p, a),
            EntityGeom::Ellipse(ellipse) => {
                vec![Rc::new(PointOnEllipse::new(p, ellipse))]
            }
            EntityGeom::Spline { curve, .. } => self.point_on_spline(p, b.entity, curve),
            EntityGeom::Polyline { .. } => b
                .segment_index()
                .and_then(|index| {
                    geom.line_segment(index)
                        .map(|line| point_on_line(p, line))
                        .or_else(|| {
                            geom.arc_segment(index)
                                .map(|segment| self.point_on_bounded_arc(p, segment.arc))
                        })
                })
                .unwrap_or_default(),
            EntityGeom::Point(_) => Vec::new(),
        }
    }

    fn point_on_spline(&mut self, p: GPoint, handle: Handle, curve: GBSpline) -> Equations {
        let (x, y) = {
            let store = self.sys.store();
            (store.get(p.x), store.get(p.y))
        };
        let Some(EntityType::Spline(source)) = self.document.get_entity(handle) else {
            return Vec::new();
        };
        let Some(source_curve) = crate::entities::spline::nurbs3(source) else {
            return Vec::new();
        };
        let Some(z) = source_curve.control_points().first().map(|point| point[2]) else {
            return Vec::new();
        };
        let parameter = self.sys.add_param(source_curve.parameter_at([x, y, z]), false);
        vec![
            Rc::new(PointOnBSpline::new(
                p.x,
                parameter,
                SplineCoord::X,
                curve.clone(),
            )),
            Rc::new(PointOnBSpline::new(p.y, parameter, SplineCoord::Y, curve)),
        ]
    }

    /// The connecting direction is held perpendicular to the axis as a
    /// projection onto the axis direction being zero: a polynomial
    /// residual the solver can follow from any start. The angle form
    /// (`Perpendicular`) locks its turn side at construction and stalls
    /// when the pair has to swing through the axis direction — a point
    /// starting far from its mirror image never arrived.
    fn across_axis(&mut self, pa: GPoint, pb: GPoint, mirror: GLine) -> Rc<dyn Constraint> {
        let zero = self.sys.add_param(0.0, true);
        Rc::new(ProjectedDistanceAlongLine::new(pa, pb, zero, mirror, false))
    }

    fn symmetric(&mut self, refs: &[ParametricRef]) -> Equations {
        let [a, b, m] = refs else {
            return Vec::new();
        };
        let Some(mirror) = self.whole_line(*m) else {
            return Vec::new();
        };
        if let (Some(pa), Some(pb)) = (self.point(*a), self.point(*b)) {
            let pair = GLine { p1: pa, p2: pb };
            return vec![
                Rc::new(MidpointOnLine::new(pair, mirror)),
                self.across_axis(pa, pb, mirror),
            ];
        }
        let (Some(first), Some(second)) = (self.geometry(*a), self.geometry(*b)) else {
            return Vec::new();
        };
        match (as_circle_or_line(first, *a), as_circle_or_line(second, *b)) {
            (CircleOrLine::Line(first), CircleOrLine::Line(second)) => {
                vec![Rc::new(SymmetricLineDirections::new(
                    self.sys.store(),
                    first,
                    second,
                    mirror,
                ))]
            }
            (CircleOrLine::Circle(first), CircleOrLine::Circle(second)) => {
                let centers = GLine {
                    p1: first.center,
                    p2: second.center,
                };
                vec![
                    Rc::new(MidpointOnLine::new(centers, mirror)),
                    self.across_axis(first.center, second.center, mirror),
                    Rc::new(Equal::new(second.rad, first.rad, 1.0)),
                ]
            }
            (CircleOrLine::Ellipse(first), CircleOrLine::Ellipse(second)) => {
                self.symmetric_ellipses(first, second, mirror)
            }
            _ => Vec::new(),
        }
    }

    fn symmetric_ellipses(&mut self, first: GEllipse, second: GEllipse, mirror: GLine) -> Equations {
        let centers = GLine {
            p1: first.center,
            p2: second.center,
        };
        let first_axis = GLine {
            p1: first.center,
            p2: first.focus1,
        };
        let second_axis = GLine {
            p1: second.center,
            p2: second.focus1,
        };
        vec![
            Rc::new(MidpointOnLine::new(centers, mirror)),
            self.across_axis(first.center, second.center, mirror),
            Rc::new(SymmetricLineDirections::new(
                self.sys.store(),
                first_axis,
                second_axis,
                mirror,
            )),
            Rc::new(EqualMajorAxesConic::new(
                GConic::Ellipse(first),
                GConic::Ellipse(second),
            )),
            Rc::new(Equal::new(second.radmin, first.radmin, 1.0)),
        ]
    }

    fn fixed(
        &mut self,
        refs: &[ParametricRef],
        originals: Option<&HashMap<Handle, std::sync::Arc<EntityType>>>,
    ) -> Equations {
        let Some(r) = refs.first() else {
            return Vec::new();
        };
        let pinned = self.fixed_pin_params(*r);
        // A persistent Fixed holds the *pre-edit* geometry: after MOVE /
        // STRETCH / a grip drag the entity in `document` is already
        // displaced, so the target comes from the caller's retained
        // original when there is one — the entity's own live values
        // otherwise (a freshly applied Fixed pins where it stands).
        let mut targets: Option<Vec<f64>> = None;
        if let Some(original) = originals.and_then(|originals| originals.get(&r.entity)) {
            if let Some(geometry) = register_entity_geom(&mut self.sys, r.entity, original.as_ref()) {
                let own = std::mem::replace(
                    &mut self.cache,
                    HashMap::from([(r.entity, geometry)]),
                );
                let params = self.fixed_pin_params(*r);
                self.cache = own;
                if params.len() == pinned.len() {
                    let store = self.sys.store();
                    targets = Some(params.iter().map(|param| store.get(*param)).collect());
                }
            }
        }
        let targets = targets.unwrap_or_else(|| {
            let store = self.sys.store();
            pinned.iter().map(|param| store.get(*param)).collect()
        });
        pinned
            .into_iter()
            .zip(targets)
            .map(|(param, value)| {
                Rc::new(Equal::new(param, self.sys.add_param(value, true), 1.0))
                    as Rc<dyn Constraint>
            })
            .collect()
    }

    fn distance(&mut self, c: &ParametricConstraint, inputs: &BuildInputs) -> Equations {
        let [a, b] = c.refs.as_slice() else {
            return Vec::new();
        };
        let (Some(pa), Some(pb)) = (self.point(*a), self.point(*b)) else {
            return Vec::new();
        };
        let Some(resolved) = resolved_target(inputs.params, c) else {
            return Vec::new();
        };
        // A zero distance folds the points together; the distance
        // residual has no gradient there, the coordinate equalities do.
        if resolved.abs() <= f64::EPSILON {
            return same_point(pa, pb);
        }
        let target = self.sys.add_param(resolved, true);
        vec![Rc::new(P2PDistance::new(pa, pb, target))]
    }

    fn distance_directed(&mut self, c: &ParametricConstraint, inputs: &BuildInputs) -> Equations {
        let Some((&a, rest)) = c.refs.split_first() else {
            return Vec::new();
        };
        let Some((&b, direction_ref)) = rest.split_first() else {
            return Vec::new();
        };
        let (Some(pa), Some(pb)) = (self.point(a), self.point(b)) else {
            return Vec::new();
        };
        let Some(resolved) = resolved_target(inputs.params, c) else {
            return Vec::new();
        };
        if matches!(
            c.distance_direction_type,
            distance_direction_type::PARALLEL_TO_LINE
                | distance_direction_type::PERPENDICULAR_TO_LINE
        ) {
            if let Some(line) = direction_ref.first().and_then(|reference| {
                // A text baseline or an ellipse axis directs the
                // distance the same way a line does.
                self.whole_line(*reference)
                    .or_else(|| self.directional_line(*reference).map(|(line, _)| line))
            }) {
                let current = {
                    let store = self.sys.store();
                    let delta = [
                        store.get(pb.x) - store.get(pa.x),
                        store.get(pb.y) - store.get(pa.y),
                    ];
                    let axis = [
                        store.get(line.p2.x) - store.get(line.p1.x),
                        store.get(line.p2.y) - store.get(line.p1.y),
                    ];
                    let length = axis[0].hypot(axis[1]);
                    if length <= f64::EPSILON {
                        0.0
                    } else if c.distance_direction_type
                        == distance_direction_type::PERPENDICULAR_TO_LINE
                    {
                        delta[0] * (-axis[1] / length) + delta[1] * (axis[0] / length)
                    } else {
                        delta[0] * (axis[0] / length) + delta[1] * (axis[1] / length)
                    }
                };
                let target = self.sys.add_param(oriented_distance(resolved, current), true);
                return vec![Rc::new(ProjectedDistanceAlongLine::new(
                    pa,
                    pb,
                    target,
                    line,
                    c.distance_direction_type == distance_direction_type::PERPENDICULAR_TO_LINE,
                ))];
            }
        }
        let Some(direction) = c.distance_direction else {
            return Vec::new();
        };
        let current = {
            let store = self.sys.store();
            let length = direction.x.hypot(direction.y);
            if length <= f64::EPSILON {
                0.0
            } else {
                (store.get(pb.x) - store.get(pa.x)) * direction.x / length
                    + (store.get(pb.y) - store.get(pa.y)) * direction.y / length
            }
        };
        let target = self.sys.add_param(oriented_distance(resolved, current), true);
        ProjectedDistance::new(pa, pb, target, [direction.x, direction.y])
            .map(|constraint| vec![Rc::new(constraint) as Rc<dyn Constraint>])
            .unwrap_or_default()
    }

    fn angle(&mut self, c: &ParametricConstraint, inputs: &BuildInputs) -> Equations {
        let [a, b] = c.refs.as_slice() else {
            return Vec::new();
        };
        let (Some(fixed), Some(moving)) = (self.whole_line(*a), self.whole_line(*b)) else {
            return Vec::new();
        };
        let Some(resolved) = resolved_target(inputs.params, c) else {
            return Vec::new();
        };
        let angle = self.sys.add_param(sector_angle(resolved, c.angle_sector), true);
        vec![Rc::new(L2LAngle::new(fixed, moving, angle))]
    }

    fn angle_at_vertex(&mut self, c: &ParametricConstraint, inputs: &BuildInputs) -> Equations {
        let [a, vertex, b] = c.refs.as_slice() else {
            return Vec::new();
        };
        let (Some(a), Some(vertex), Some(b)) = (
            self.point(*a),
            self.point(*vertex),
            self.point(*b),
        ) else {
            return Vec::new();
        };
        let Some(resolved) = resolved_target(inputs.params, c) else {
            return Vec::new();
        };
        let angle = self.sys.add_param(sector_angle(resolved, c.angle_sector), true);
        vec![Rc::new(L2LAngle::new(
            GLine { p1: vertex, p2: a },
            GLine { p1: vertex, p2: b },
            angle,
        ))]
    }

    /// Hold the radius of a circle at `ratio` times the value of `c`.
    fn radius(&mut self, c: &ParametricConstraint, inputs: &BuildInputs, ratio: f64) -> Equations {
        let Some(r) = c.refs.first() else {
            return Vec::new();
        };
        let Some(circle) = self.whole_circle(*r) else {
            return Vec::new();
        };
        let Some(resolved) = resolved_target(inputs.params, c) else {
            return Vec::new();
        };
        let target = self.sys.add_param(resolved, true);
        vec![Rc::new(Equal::new(circle.rad, target, ratio))]
    }

    fn distance_along(
        &mut self,
        c: &ParametricConstraint,
        inputs: &BuildInputs,
        coordinate: fn(GPoint) -> ParamId,
    ) -> Equations {
        let [a, b] = c.refs.as_slice() else {
            return Vec::new();
        };
        let (Some(pa), Some(pb)) = (self.point(*a), self.point(*b)) else {
            return Vec::new();
        };
        let Some(resolved) = resolved_target(inputs.params, c) else {
            return Vec::new();
        };
        let current = {
            let store = self.sys.store();
            store.get(coordinate(pb)) - store.get(coordinate(pa))
        };
        let target = self.sys.add_param(oriented_distance(resolved, current), true);
        vec![Rc::new(Difference::new(coordinate(pa), coordinate(pb), target))]
    }

    fn tangent(&mut self, c: &ParametricConstraint, inputs: &BuildInputs) -> Equations {
        let [a, b] = c.refs.as_slice() else {
            return Vec::new();
        };
        let (Some(ga), Some(gb)) = (self.geometry(*a), self.geometry(*b)) else {
            return Vec::new();
        };
        // An `Arc`'s `.circle` behaves identically to a plain `Circle`
        // for tangency math — normalize both refs down first so the
        // match below doesn't need every Circle/Arc combination
        // written out separately.
        match (as_circle_or_line(ga, *a), as_circle_or_line(gb, *b)) {
            (CircleOrLine::Circle(c1), CircleOrLine::Circle(c2)) => {
                self.circles_tangent(c1, c2)
            }
            (CircleOrLine::Circle(circ), CircleOrLine::Line(line))
            | (CircleOrLine::Line(line), CircleOrLine::Circle(circ)) => {
                self.circle_tangent_to_line(circ, line, inputs)
            }
            (CircleOrLine::Ellipse(ellipse), CircleOrLine::Line(line))
            | (CircleOrLine::Line(line), CircleOrLine::Ellipse(ellipse)) => {
                vec![Rc::new(TangentEllipseLine::new(line, ellipse))]
            }
            _ => Vec::new(),
        }
    }

    fn circles_tangent(&self, c1: GCircle, c2: GCircle) -> Equations {
        let store = self.sys.store();
        let (x1, y1, r1) = (
            store.get(c1.center.x),
            store.get(c1.center.y),
            store.get(c1.rad),
        );
        let (x2, y2, r2) = (
            store.get(c2.center.x),
            store.get(c2.center.y),
            store.get(c2.rad),
        );
        let center_dist = ((x1 - x2).powi(2) + (y1 - y2).powi(2)).sqrt();
        // One circle already sits inside the other's span, rather
        // than the two side by side — pick internal tangency so
        // the first solve doesn't have to cross the singularity
        // between the two tangency configurations.
        let internal = center_dist < (r1 - r2).abs();
        vec![Rc::new(TangentCircumf::new(
            c1.center, c2.center, c1.rad, c2.rad, internal,
        ))]
    }

    fn circle_tangent_to_line(
        &mut self,
        circ: GCircle,
        line: GLine,
        inputs: &BuildInputs,
    ) -> Equations {
        if let Some(point) = inputs.tangent_point.and_then(|reference| self.point(reference)) {
            // At a coincident endpoint, constrain the tangent direction
            // directly; a circle-to-line distance has a singular derivative.
            let radius = GLine {
                p1: circ.center,
                p2: point,
            };
            return vec![Rc::new(PerpendicularConstraint::new(
                self.sys.store(),
                line,
                radius,
            ))];
        }
        let store = self.sys.store();
        let (cx, cy) = (store.get(circ.center.x), store.get(circ.center.y));
        let (x1, y1) = (store.get(line.p1.x), store.get(line.p1.y));
        let (x2, y2) = (store.get(line.p2.x), store.get(line.p2.y));
        // Signed area of (p2-p1) × (center-p1) — same formula
        // `C2LDistance::signed_value` itself uses — so `ccw`'s
        // sign matches whichever side the circle already sits on.
        let area = (x2 - x1) * (cy - y1) - (y2 - y1) * (cx - x1);
        let ccw = inputs.tangent_side.unwrap_or(area >= 0.0);
        // A driven, fixed zero: with `internal: false` this makes
        // `C2LDistance`'s target exactly the circle's own radius
        // (see its `error_grad`), i.e. plain tangency rather than
        // an offset distance.
        let zero = self.sys.add_param(0.0, true);
        vec![Rc::new(C2LDistance::new(circ, line, zero, ccw, false))]
    }

    fn rigid_set(&mut self, c: &ParametricConstraint) -> Equations {
        let points: Vec<_> = c
            .rigid_points
            .iter()
            .filter_map(|(reference, original)| {
                self.point(*reference).map(|point| (point, *original))
            })
            .collect();
        let Some(second) = (1..points.len()).find(|&index| {
            let delta = points[index].1 - points[0].1;
            delta.x * delta.x + delta.y * delta.y > 1.0e-18
        }) else {
            return Vec::new();
        };
        let mut pairs = vec![(0, second)];
        for index in 1..points.len() {
            if index == second {
                continue;
            }
            pairs.push((0, index));
            pairs.push((second, index));
        }
        pairs
            .into_iter()
            .map(|(a, b)| {
                let delta = points[b].1 - points[a].1;
                let target =
                    self.sys.add_param((delta.x * delta.x + delta.y * delta.y).sqrt(), true);
                Rc::new(P2PDistance::new(points[a].0, points[b].0, target))
                    as Rc<dyn Constraint>
            })
            .collect()
    }

    /// A circle's radius is always normal to its own tangent, so
    /// "line normal to circle/arc" reduces to "line passes through the
    /// circle's center" — the same `PointOnLine` primitive
    /// `PointOnCurve` already uses for a point-on-line case.
    fn normal(&mut self, refs: &[ParametricRef]) -> Equations {
        let [a, b] = refs else {
            return Vec::new();
        };
        let (Some(ga), Some(gb)) = (self.geometry(*a), self.geometry(*b)) else {
            return Vec::new();
        };
        match (as_circle_or_line(ga, *a), as_circle_or_line(gb, *b)) {
            (CircleOrLine::Circle(circ), CircleOrLine::Line(line))
            | (CircleOrLine::Line(line), CircleOrLine::Circle(circ)) => {
                vec![Rc::new(PointOnLine::new(circ.center, line))]
            }
            // Line-Line has no meaning here (that's `Perpendicular`);
            // Circle-Circle "normal" (orthogonal circles) needs a
            // different, not-yet-implemented relation.
            _ => Vec::new(),
        }
    }
}
