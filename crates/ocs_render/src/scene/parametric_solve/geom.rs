//! The kernel geometry of the entities and points a constraint names.

use super::*;

/// One referenced entity's geometry, registered into an `ocs_constraints::System`'s
/// parameter store.
#[derive(Clone)]
pub(super) enum EntityGeom {
    Point(GPoint),
    /// A text insertion point plus its displayed baseline direction. The
    /// second point is a solver guide only; write-back converts it to the
    /// entity's rotation/alignment fields.
    TextLine(GLine),
    Line(GLine),
    Ray(GLine),
    XLine(GLine),
    Polyline {
        points: Rc<Vec<GPoint>>,
        straight: Rc<Vec<bool>>,
        arcs: Rc<Vec<Option<PolylineArc>>>,
        closed: bool,
    },
    Circle(GCircle),
    /// Full `geo::Arc` — center/radius (via `.circle`), `start_angle`/
    /// `end_angle`, and real `start`/`end` points kept consistent with
    /// those by the arc-rules `CurveValue` constraints `solve_scope` adds
    /// for every registered arc. See this module's doc comment.
    Arc(GArc),
    /// See `register_entity` for the entity-to-kernel parametrization.
    Ellipse(GEllipse),
    Spline {
        curve: GBSpline,
        control_z: Rc<Vec<f64>>,
    },
}

#[derive(Clone, Copy)]
pub(super) struct PolylineArc {
    pub(super) arc: GArc,
    pub(super) sweep: f64,
}

impl EntityGeom {
    /// The `ocs_constraints::geo::Point` for a marker on this entity — `None` for
    /// a marker this entity type/value doesn't support (see
    /// `parametric_constraints::resolve_point` for the same convention on the
    /// read side).
    pub(super) fn point_for_marker(&self, marker: i32) -> Option<GPoint> {
        match (self, marker) {
            (EntityGeom::Point(point), 0) => Some(*point),
            (EntityGeom::TextLine(line), 0) => Some(line.p1),
            (EntityGeom::Line(l), 0) => Some(l.p1),
            (EntityGeom::Line(l), 1) => Some(l.p2),
            (EntityGeom::Ray(l), 0) => Some(l.p1),
            (EntityGeom::Polyline { points, closed, .. }, marker) if marker >= 0 => {
                // The closing segment's end marker (one past the last vertex)
                // is vertex 0 on a closed polyline, as in `line_segment`.
                let index = marker as usize;
                let index = if *closed && index == points.len() && !points.is_empty() {
                    0
                } else {
                    index
                };
                points.get(index).copied()
            }
            (EntityGeom::Circle(c), -3) => Some(c.center),
            (EntityGeom::Arc(a), 0) => Some(a.start),
            (EntityGeom::Arc(a), 1) => Some(a.end),
            (EntityGeom::Arc(a), -3) => Some(a.circle.center),
            (EntityGeom::Ellipse(e), -3) => Some(e.center),
            (EntityGeom::Spline { curve, .. }, 0) if !curve.periodic => Some(curve.start),
            (EntityGeom::Spline { curve, .. }, 1) if !curve.periodic => Some(curve.end),
            _ => None,
        }
    }

    pub(super) fn line_segment(&self, index: usize) -> Option<GLine> {
        let EntityGeom::Polyline {
            points,
            straight,
            closed,
            ..
        } = self
        else {
            return None;
        };
        if !straight.get(index).copied().unwrap_or(false) {
            return None;
        }
        let p1 = *points.get(index)?;
        let p2 = if index + 1 < points.len() {
            points[index + 1]
        } else if *closed {
            *points.first()?
        } else {
            return None;
        };
        Some(GLine { p1, p2 })
    }

    pub(super) fn arc_segment(&self, index: usize) -> Option<PolylineArc> {
        let EntityGeom::Polyline { arcs, .. } = self else {
            return None;
        };
        arcs.get(index).copied().flatten()
    }
}

/// `Tangent`/`Normal` only ever care about "a whole circle-shaped curve" or
/// "a whole line" — an `Arc` collapses to its `.circle` here exactly like
/// `whole_circle` does, so those two constraints' own inline matches don't
/// need every Circle/Arc combination spelled out separately.
pub(super) enum CircleOrLine {
    Circle(GCircle),
    Line(GLine),
    Ellipse(GEllipse),
    Other,
}

pub(super) fn as_circle_or_line(g: EntityGeom, reference: ParametricRef) -> CircleOrLine {
    match g {
        EntityGeom::Circle(c) => CircleOrLine::Circle(c),
        EntityGeom::Arc(a) => CircleOrLine::Circle(a.circle),
        EntityGeom::TextLine(l)
        | EntityGeom::Line(l)
        | EntityGeom::Ray(l)
        | EntityGeom::XLine(l) => CircleOrLine::Line(l),
        EntityGeom::Ellipse(ellipse) => CircleOrLine::Ellipse(ellipse),
        EntityGeom::Point(_) => CircleOrLine::Other,
        EntityGeom::Spline { .. } => CircleOrLine::Other,
        EntityGeom::Polyline { .. } => reference
            .segment_index()
            .and_then(|index| {
                g.line_segment(index).map(CircleOrLine::Line).or_else(|| {
                    g.arc_segment(index)
                        .map(|segment| CircleOrLine::Circle(segment.arc.circle))
                })
            })
            .unwrap_or(CircleOrLine::Other),
    }
}

/// Reads `handle`'s live geometry and registers it as fresh, free (never
/// `driven`) parameters in `sys` — every referenced entity is solved for,
/// nothing is a priori fixed; per the 2D kernel, an under-
/// constrained scope simply converges to the nearest configuration to its
/// current one, which is the correct behavior for a persistent system where
/// "what stays put" is a property of how many constraints exist, not a
/// convention about which entity was picked first (contrast the one-shot
/// `constrain::apply_*` commands, which do fix the first-picked entity —
/// they solve exactly one constraint in isolation, so they need that
/// convention; a whole scope's constraint graph does not).
pub(super) fn register_entity(
    document: &document::Document,
    sys: &mut System,
    handle: Handle,
) -> Option<EntityGeom> {
    let entity = document.get_entity(handle)?;
    register_entity_geom(sys, handle, entity)
}

/// `register_entity` for an entity value that isn't the document's — the
/// retained pre-edit original a persistent `Fixed` pins to.
pub(super) fn register_entity_geom(
    sys: &mut System,
    handle: Handle,
    entity: &EntityType,
) -> Option<EntityGeom> {
    match entity {
        EntityType::Point(point) => Some(EntityGeom::Point(GPoint::new(
            sys.add_param(point.location.x, false),
            sys.add_param(point.location.y, false),
        ))),
        EntityType::Insert(insert) => Some(EntityGeom::Point(GPoint::new(
            sys.add_param(insert.insert_point.x, false),
            sys.add_param(insert.insert_point.y, false),
        ))),
        EntityType::Text(_) | EntityType::MText(_) => {
            let reference = ParametricRef::text_baseline(handle);
            let [start, end] =
                crate::scene::parametric_constraints::directional_axis_endpoints(entity, reference)?;
            Some(EntityGeom::TextLine(GLine {
                p1: GPoint::new(sys.add_param(start.x, false), sys.add_param(start.y, false)),
                p2: GPoint::new(sys.add_param(end.x, false), sys.add_param(end.y, false)),
            }))
        }
        EntityType::AttributeDefinition(attribute) => Some(EntityGeom::Point(GPoint::new(
            sys.add_param(attribute.insertion_point.x, false),
            sys.add_param(attribute.insertion_point.y, false),
        ))),
        EntityType::AttributeEntity(attribute) => Some(EntityGeom::Point(GPoint::new(
            sys.add_param(attribute.insertion_point.x, false),
            sys.add_param(attribute.insertion_point.y, false),
        ))),
        EntityType::Table(table) => Some(EntityGeom::Point(GPoint::new(
            sys.add_param(table.insertion_point.x, false),
            sys.add_param(table.insertion_point.y, false),
        ))),
        EntityType::LwPolyline(polyline) => {
            let bulges: Vec<_> = polyline.vertices.iter().map(|vertex| vertex.bulge).collect();
            register_polyline(sys, entity, &bulges, polyline.is_closed)
        }
        EntityType::Polyline2D(polyline) => {
            let bulges: Vec<_> = polyline.vertices.iter().map(|vertex| vertex.bulge).collect();
            register_polyline(sys, entity, &bulges, polyline.is_closed())
        }
        EntityType::Line(l) => {
            let p1 = GPoint::new(
                sys.add_param(l.start.x, false),
                sys.add_param(l.start.y, false),
            );
            let p2 = GPoint::new(sys.add_param(l.end.x, false), sys.add_param(l.end.y, false));
            Some(EntityGeom::Line(GLine { p1, p2 }))
        }
        EntityType::Ray(ray) => {
            let p1 = GPoint::new(
                sys.add_param(ray.base_point.x, false),
                sys.add_param(ray.base_point.y, false),
            );
            let through = ray.base_point + ray.direction;
            let p2 = GPoint::new(
                sys.add_param(through.x, false),
                sys.add_param(through.y, false),
            );
            Some(EntityGeom::Ray(GLine { p1, p2 }))
        }
        EntityType::XLine(line) => {
            let p1 = GPoint::new(
                sys.add_param(line.base_point.x, false),
                sys.add_param(line.base_point.y, false),
            );
            let through = line.base_point + line.direction;
            let p2 = GPoint::new(
                sys.add_param(through.x, false),
                sys.add_param(through.y, false),
            );
            Some(EntityGeom::XLine(GLine { p1, p2 }))
        }
        EntityType::Circle(c) => {
            let center = GPoint::new(
                sys.add_param(c.center.x, false),
                sys.add_param(c.center.y, false),
            );
            let rad = sys.add_param(c.radius, false);
            Some(EntityGeom::Circle(GCircle { center, rad }))
        }
        EntityType::Arc(arc) => Some(register_arc(sys, arc)),
        EntityType::Ellipse(ellipse) => Some(register_ellipse(sys, ellipse)),
        EntityType::Spline(spline) => register_spline(sys, spline),
        _ => None,
    }
}

fn register_polyline(
    sys: &mut System,
    entity: &EntityType,
    bulges: &[f64],
    closed: bool,
) -> Option<EntityGeom> {
    let source = crate::scene::dimension_assoc::source_points(entity);
    let points: Vec<_> = source
        .iter()
        .map(|point| {
            GPoint::new(sys.add_param(point.x, false), sys.add_param(point.y, false))
        })
        .collect();
    let arcs = (0..bulges.len())
        .map(|index| {
            let next = if index + 1 < source.len() {
                index + 1
            } else if closed {
                0
            } else {
                return None;
            };
            let bulge = bulges[index];
            let shape = ocs_geom::geom2d::BulgeArc::from_bulge(
                [source[index].x, source[index].y],
                [source[next].x, source[next].y],
                bulge,
            )?;
            Some(PolylineArc {
                arc: GArc {
                    circle: GCircle {
                        center: GPoint::new(
                            sys.add_param(shape.center[0], false),
                            sys.add_param(shape.center[1], false),
                        ),
                        rad: sys.add_param(shape.radius, false),
                    },
                    start: points[index],
                    end: points[next],
                    start_angle: sys.add_param(shape.start_angle, false),
                    end_angle: sys.add_param(shape.start_angle + shape.sweep, false),
                },
                sweep: shape.sweep,
            })
        })
        .collect();
    Some(EntityGeom::Polyline {
        points: Rc::new(points),
        straight: Rc::new(bulges.iter().map(|bulge| bulge.abs() <= 1e-9).collect()),
        arcs: Rc::new(arcs),
        closed,
    })
}

fn register_arc(sys: &mut System, a: &document::entities::Arc) -> EntityGeom {
    // Full registration: center/radius, both angles, and real
    // start/end points seeded from document's own `start_point`/
    // `end_point` (already consistent with center/radius/angle at
    // registration time) — `solve_scope` adds the arc-rules
    // constraints that keep them that way under solving. See this
    // module's doc comment.
    let center = GPoint::new(
        sys.add_param(a.center.x, false),
        sys.add_param(a.center.y, false),
    );
    let rad = sys.add_param(a.radius, false);
    let start_angle = sys.add_param(a.start_angle, false);
    let end_angle = sys.add_param(
        a.start_angle + (a.end_angle - a.start_angle).rem_euclid(std::f64::consts::TAU),
        false,
    );
    let start_seed = a.start_point();
    let end_seed = a.end_point();
    let start = GPoint::new(
        sys.add_param(start_seed.x, false),
        sys.add_param(start_seed.y, false),
    );
    let end = GPoint::new(
        sys.add_param(end_seed.x, false),
        sys.add_param(end_seed.y, false),
    );
    EntityGeom::Arc(GArc {
        circle: GCircle { center, rad },
        start,
        end,
        start_angle,
        end_angle,
    })
}

fn register_ellipse(sys: &mut System, el: &document::entities::Ellipse) -> EntityGeom {
    // document's `Ellipse` is center + major-axis vector (its length
    // is the major radius) + minor/major ratio; `ocs_constraints::geo::
    // Ellipse` is center + one focus + minor radius. Converting:
    // minor_radius = major_radius * ratio, then the focus distance
    // c follows from a² = b² + c² (standard ellipse identity), and
    // focus1 sits `c` along the major-axis direction from center.
    let major_radius = el.major_axis.length();
    let minor_radius = major_radius * el.minor_axis_ratio;
    let focus_dist = (major_radius * major_radius - minor_radius * minor_radius)
        .max(0.0)
        .sqrt();
    // Direction is meaningless once major_radius is ~0 (a
    // degenerate point-ellipse) — arbitrarily fall back to +X
    // rather than dividing by ~0 in `normalize`.
    let unit_major = if major_radius > 1e-9 {
        el.major_axis.normalize()
    } else {
        document::types::Vector3::UNIT_X
    };
    let focus1_point = el.center + unit_major * focus_dist;
    let center = GPoint::new(
        sys.add_param(el.center.x, false),
        sys.add_param(el.center.y, false),
    );
    let focus1 = GPoint::new(
        sys.add_param(focus1_point.x, false),
        sys.add_param(focus1_point.y, false),
    );
    let radmin = sys.add_param(minor_radius, false);
    EntityGeom::Ellipse(GEllipse {
        center,
        focus1,
        radmin,
    })
}

fn register_spline(sys: &mut System, spline: &document::entities::Spline) -> Option<EntityGeom> {
    let source = crate::entities::spline::nurbs3(spline)?;
    let poles: Vec<_> = source
        .control_points()
        .iter()
        .map(|point| {
            GPoint::new(
                sys.add_param(point[0], false),
                sys.add_param(point[1], false),
            )
        })
        .collect();
    let start = *poles.first()?;
    let end = *poles.last()?;
    let weights = source
        .weights()
        .iter()
        .map(|weight| sys.add_param(*weight, true))
        .collect();
    Some(EntityGeom::Spline {
        curve: GBSpline {
            poles,
            weights,
            knots: source.knots().to_vec(),
            start,
            end,
            degree: source.degree(),
            periodic: source.periodicity(),
        },
        control_z: Rc::new(
            source
                .control_points()
                .iter()
                .map(|point| point[2])
                .collect(),
        ),
    })
}
