//! The node graph of one constraint group: a node per constrained entity and
//! point, and the constraint nodes between them.

use super::*;

/// One entity's constraint-group presence: its geometry node's id, plus
/// whichever `ImplicitPoint` nodes have been created for it so far, keyed
/// by our own `ParametricRef::marker` convention so a second constraint
/// referencing the same point reuses the same node instead of duplicating it.
#[derive(Default)]
pub(super) struct EntityNodes {
    pub(super) geometry_node_id: i32,
    points: FxHashMap<i32, i32>,
    pub(super) segments: FxHashMap<usize, i32>,
    pub(super) axes: FxHashMap<i32, i32>,
}

/// Builds one scope's `Assoc2dConstraintGroup` graph incrementally,
/// allocating node ids and deduplicating geometry/point nodes per entity.
pub(super) struct GroupBuilder<'a> {
    document: &'a Document,
    pub(super) nodes: Vec<AssocConstraintNode>,
    next_node_id: i32,
    pub(super) entities: FxHashMap<Handle, EntityNodes>,
    /// Real entity handles that ended up with a geometry node — what
    /// `AssocGeomDependency` objects get created for, in first-touch order.
    pub(super) referenced_entities: Vec<Handle>,
}

impl<'a> GroupBuilder<'a> {
    pub(super) fn new(document: &'a Document) -> Self {
        Self {
            document,
            nodes: Vec::new(),
            next_node_id: FIRST_NODE_ID,
            entities: FxHashMap::default(),
            referenced_entities: Vec::new(),
        }
    }

    fn alloc_node_id(&mut self) -> i32 {
        let id = self.next_node_id;
        self.next_node_id += 1;
        id
    }

    fn push_node(&mut self, node_id: i32, class_name: &'static str, data: AssocConstraintNodeData) {
        let status = u8::from(matches!(
            &data,
            AssocConstraintNodeData::ImplicitPoint { .. }
                | AssocConstraintNodeData::Point { .. }
                | AssocConstraintNodeData::Line { .. }
                | AssocConstraintNodeData::BoundedLine { .. }
                | AssocConstraintNodeData::Circle { .. }
                | AssocConstraintNodeData::Arc { .. }
                | AssocConstraintNodeData::Ellipse { .. }
                | AssocConstraintNodeData::BoundedEllipse { .. }
                | AssocConstraintNodeData::Spline { .. }
        ));
        self.nodes.push(AssocConstraintNode {
            node_id,
            status,
            connections: Vec::new(),
            class_name: class_name.to_string(),
            registry_flag: false,
            data,
        });
    }

    /// Returns the whole-geometry node for an entity, creating it once. The
    /// `geometry_node_id` of a node is the rigid set it belongs to, 0 for
    /// none: with its own number there the reference application drops the
    /// constraint (#6378).
    fn geometry_node(&mut self, handle: Handle) -> Option<i32> {
        if let Some(existing) = self.entities.get(&handle) {
            if existing.geometry_node_id != 0 {
                return Some(existing.geometry_node_id);
            }
        }
        let entity = self.document.get_entity(handle)?;
        let node_id = self.alloc_node_id();
        if let EntityType::Spline(spline) = entity {
            self.push_spline_node(node_id, handle, spline)?;
        } else {
            let (class_name, data) = geometry_data(entity)?;
            self.push_node(node_id, class_name, data);
        }
        self.entities.entry(handle).or_default().geometry_node_id = node_id;
        if !self.referenced_entities.contains(&handle) {
            self.referenced_entities.push(handle);
        }
        Some(node_id)
    }

    /// Adds the node of a spline with one implicit point per control point,
    /// the first and last of which are its ends.
    fn push_spline_node(
        &mut self,
        node_id: i32,
        handle: Handle,
        spline: &document::entities::Spline,
    ) -> Option<()> {
        let curve = crate::entities::spline::nurbs3(spline)?;
        let weights = curve.weights();
        let rational = spline.flags.rational
            || weights.iter().any(|weight| (*weight - 1.0).abs() > 1.0e-12);
        let control_points: Vec<_> = curve
            .control_points()
            .iter()
            .map(|point| Vector3::new(point[0], point[1], point[2]))
            .collect();
        let mut implicit_point_ids = Vec::with_capacity(control_points.len());
        self.push_node(
            node_id,
            "AcConstrainedSpline",
            AssocConstraintNodeData::Spline {
                geometry_dependency: Handle::NULL,
                geometry_node_id: 0,
                rational,
                periodic: spline.flags.periodic,
                degree: curve.degree() as i32,
                knot_tolerance: spline.knot_tolerance.max(1.0e-10),
                knot_physical_length: curve.knots().len() as i32,
                knot_grow_length: 8,
                knots: curve.knots().to_vec(),
                weight_physical_length: if rational { weights.len() as i32 } else { 0 },
                weight_grow_length: 8,
                weights: if rational {
                    weights.to_vec()
                } else {
                    Vec::new()
                },
                control_point_physical_length: control_points.len() as i32,
                control_point_grow_length: 8,
                control_points,
                implicit_point_ids: Vec::new(),
            },
        );
        for point_index in 0..curve.control_points().len() {
            let point_id = self.alloc_node_id();
            self.push_node(
                point_id,
                "AcConstrainedImplicitPoint",
                AssocConstraintNodeData::ImplicitPoint {
                    geometry_dependency: Handle::NULL,
                    geometry_node_id: 0,
                    point: None,
                    point_type: implicit_point_type::DEFINE,
                    point_index: point_index as i32,
                    curve_id: node_id,
                },
            );
            implicit_point_ids.push(point_id);
        }
        if let Some(AssocConstraintNode {
            data:
                AssocConstraintNodeData::Spline {
                    implicit_point_ids: ids,
                    ..
                },
            ..
        }) = self.nodes.iter_mut().find(|node| node.node_id == node_id)
        {
            *ids = implicit_point_ids.clone();
        }
        let points = &mut self.entities.entry(handle).or_default().points;
        if let Some(first) = implicit_point_ids.first() {
            points.insert(0, *first);
        }
        if let Some(last) = implicit_point_ids.last() {
            points.insert(1, *last);
        }
        Some(())
    }

    /// Returns a derived line node for a text baseline or ellipse axis. These
    /// are real native curve nodes tied to the source entity dependency, so
    /// the selected direction survives save/reopen instead of collapsing to
    /// the entity insertion/center point.
    fn directional_axis_node(&mut self, reference: ParametricRef) -> Option<i32> {
        let marker = reference.marker?;
        reference.directional_axis()?;
        if let Some(node_id) = self
            .entities
            .get(&reference.entity)
            .and_then(|entity| entity.axes.get(&marker))
        {
            return Some(*node_id);
        }
        let entity = self.document.get_entity(reference.entity)?;
        let [start, end] =
            crate::scene::parametric_constraints::directional_axis_endpoints(entity, reference)?;
        let delta = end - start;
        if delta.length_squared() <= 1.0e-24 {
            return None;
        }
        let node_id = self.alloc_node_id();
        self.push_node(
            node_id,
            "AcConstrainedBoundedLine",
            AssocConstraintNodeData::BoundedLine {
                geometry_dependency: Handle::NULL,
                geometry_node_id: 0,
                point: start,
                direction: delta.normalize(),
                is_ray: false,
                start_point: start,
                end_point: end,
            },
        );
        self.entities
            .entry(reference.entity)
            .or_default()
            .axes
            .insert(marker, node_id);
        if !self.referenced_entities.contains(&reference.entity) {
            self.referenced_entities.push(reference.entity);
        }
        Some(node_id)
    }

    /// Returns the point-node id for a line endpoint or curve center,
    /// creating it the first time the marker is referenced.
    fn point_node(&mut self, handle: Handle, marker: i32) -> Option<i32> {
        if let Some(existing) = self
            .entities
            .get(&handle)
            .and_then(|e| e.points.get(&marker))
        {
            return Some(*existing);
        }
        let segment_midpoint = ParametricRef::point(handle, marker).segment_midpoint_index();
        let segment_center = ParametricRef::point(handle, marker).segment_center_index();
        let polyline = matches!(
            self.document.get_entity(handle),
            Some(EntityType::LwPolyline(_) | EntityType::Polyline2D(_))
        );
        let (curve_id, point_type) = if let Some(segment) = segment_center {
            (
                self.segment_node(handle, segment)?,
                implicit_point_type::CENTER,
            )
        } else if let Some(segment) = segment_midpoint {
            (
                self.segment_node(handle, segment)?,
                implicit_point_type::MID,
            )
        } else if polyline && marker >= 0 {
            let entity = self.document.get_entity(handle)?;
            let points = crate::scene::dimension_assoc::source_points(entity);
            let closed = match entity {
                EntityType::LwPolyline(polyline) => polyline.is_closed,
                EntityType::Polyline2D(polyline) => polyline.is_closed(),
                _ => false,
            };
            let vertex = marker as usize;
            if vertex >= points.len() {
                return None;
            }
            let (segment, point_type) = if vertex + 1 < points.len() || closed {
                (vertex, implicit_point_type::START)
            } else {
                (vertex.checked_sub(1)?, implicit_point_type::END)
            };
            (self.segment_node(handle, segment)?, point_type)
        } else {
            let curve_id = self.geometry_node(handle)?;
            if let Some(existing) = self
                .entities
                .get(&handle)
                .and_then(|entity| entity.points.get(&marker))
            {
                return Some(*existing);
            }
            let point_type = match marker {
                0 => implicit_point_type::START,
                1 => implicit_point_type::END,
                -2 => implicit_point_type::MID,
                -3 => implicit_point_type::CENTER,
                _ => return None,
            };
            (curve_id, point_type)
        };
        let node_id = self.alloc_node_id();
        self.push_node(
            node_id,
            "AcConstrainedImplicitPoint",
            AssocConstraintNodeData::ImplicitPoint {
                geometry_dependency: Handle::NULL,
                geometry_node_id: 0,
                point: None,
                point_type,
                point_index: -1,
                curve_id,
            },
        );
        let mut relations = vec![if point_type == implicit_point_type::CENTER {
            "AcCenterPointConstraint"
        } else {
            "AcPointCurveConstraint"
        }];
        if point_type == implicit_point_type::MID {
            relations.push("AcMidPointConstraint");
        }
        for class_name in relations {
            let relation_id = self.alloc_node_id();
            self.push_node(
                relation_id,
                class_name,
                AssocConstraintNodeData::Geometrical {
                    owner_id: 0,
                    is_implied: true,
                    is_active: true,
                },
            );
            self.connect(relation_id, node_id);
            self.connect(relation_id, curve_id);
        }
        self.entities
            .entry(handle)
            .or_default()
            .points
            .insert(marker, node_id);
        Some(node_id)
    }

    /// The node id `ParametricRef` resolves to: a point node for a marked
    /// reference, the whole geometry node otherwise.
    fn ref_node(&mut self, r: ParametricRef) -> Option<i32> {
        if r.directional_axis().is_some() {
            return self.directional_axis_node(r);
        }
        if r.segment_midpoint_index().is_some() {
            return self.point_node(r.entity, r.marker?);
        }
        if r.segment_center_index().is_some() {
            return self.point_node(r.entity, r.marker?);
        }
        if let Some(segment) = r.segment_index() {
            return self.segment_node(r.entity, segment);
        }
        if r.marker == Some(0)
            && matches!(
                self.document.get_entity(r.entity),
                Some(
                    EntityType::Point(_)
                        | EntityType::Insert(_)
                        | EntityType::Text(_)
                        | EntityType::MText(_)
                        | EntityType::AttributeDefinition(_)
                        | EntityType::AttributeEntity(_)
                        | EntityType::Table(_)
                )
            )
        {
            return self.geometry_node(r.entity);
        }
        match r.marker {
            Some(marker) => self.point_node(r.entity, marker),
            None => self.geometry_node(r.entity),
        }
    }

    fn segment_node(&mut self, handle: Handle, index: usize) -> Option<i32> {
        if let Some(node_id) = self
            .entities
            .get(&handle)
            .and_then(|entity| entity.segments.get(&index))
        {
            return Some(*node_id);
        }
        let entity = self.document.get_entity(handle)?;
        let points = crate::scene::dimension_assoc::source_points(entity);
        let (closed, bulge) = match entity {
            EntityType::LwPolyline(polyline) => {
                (polyline.is_closed, polyline.vertices.get(index)?.bulge)
            }
            EntityType::Polyline2D(polyline) => {
                (polyline.is_closed(), polyline.vertices.get(index)?.bulge)
            }
            _ => return None,
        };
        let start = *points.get(index)?;
        let end = if index + 1 < points.len() {
            points[index + 1]
        } else if closed {
            *points.first()?
        } else {
            return None;
        };
        let node_id = self.alloc_node_id();
        if bulge.abs() <= 1e-9 {
            self.push_node(
                node_id,
                "AcConstrainedBoundedLine",
                AssocConstraintNodeData::BoundedLine {
                    geometry_dependency: Handle::NULL,
                    geometry_node_id: 0,
                    point: start,
                    direction: (end - start).normalize(),
                    is_ray: false,
                    start_point: start,
                    end_point: end,
                },
            );
        } else {
            let arc =
                ocs_geom::geom2d::BulgeArc::from_bulge([start.x, start.y], [end.x, end.y], bulge)?;
            self.push_node(
                node_id,
                "AcConstrainedArc",
                AssocConstraintNodeData::Arc {
                    geometry_dependency: Handle::NULL,
                    geometry_node_id: 0,
                    center: Vector3::new(arc.center[0], arc.center[1], start.z),
                    normal: Vector3::UNIT_Z,
                    direction: Vector3::UNIT_X,
                    radius: arc.radius,
                    start_parameter: arc.start_angle,
                    end_parameter: arc.start_angle + arc.sweep,
                    reserved: 0.0,
                    start_point: start,
                    end_point: end,
                },
            );
        }
        self.entities
            .entry(handle)
            .or_default()
            .segments
            .insert(index, node_id);
        if !self.referenced_entities.contains(&handle) {
            self.referenced_entities.push(handle);
        }
        Some(node_id)
    }

    fn datum_line(&mut self, direction: Vector3) -> i32 {
        let node_id = self.alloc_node_id();
        self.push_node(
            node_id,
            "AcConstrainedDatumLine",
            AssocConstraintNodeData::Line {
                geometry_dependency: Handle::NULL,
                geometry_node_id: 0,
                point: Vector3::ZERO,
                direction: if direction.length_squared() > 1.0e-24 {
                    direction.normalize()
                } else {
                    Vector3::UNIT_X
                },
            },
        );
        node_id
    }

    /// Records an undirected edge on both nodes.
    fn connect(&mut self, a: i32, b: i32) {
        if let Some(node) = self.nodes.iter_mut().find(|n| n.node_id == a) {
            node.connections.push(b);
        }
        if let Some(node) = self.nodes.iter_mut().find(|n| n.node_id == b) {
            node.connections.push(a);
        }
    }
}

/// Class name for a plain `Geometrical`-shaped constraint.
fn geometrical_class_name(kind: ConstraintKind) -> Option<&'static str> {
    match kind {
        ConstraintKind::Coincident => Some("AcPointCoincidenceConstraint"),
        ConstraintKind::Perpendicular => Some("AcPerpendicularConstraint"),
        ConstraintKind::Tangent => Some("AcTangentConstraint"),
        // the native format's own `GeomConstraintType` enum (native SDK's
        // `AcGeomConstraint.h`) lists `kNormal` alongside `kPerpendicular`
        // as a distinct, real geometric-constraint kind.
        ConstraintKind::Normal => Some("AcNormalConstraint"),
        ConstraintKind::Concentric => Some("AcConcentricConstraint"),
        ConstraintKind::CenterPoint => Some("AcCenterPointConstraint"),
        ConstraintKind::Colinear => Some("AcColinearConstraint"),
        ConstraintKind::Fixed => Some("AcFixedConstraint"),
        ConstraintKind::Midpoint => Some("AcMidPointConstraint"),
        ConstraintKind::PointOnCurve => Some("AcPointCurveConstraint"),
        ConstraintKind::Symmetric => Some("AcSymmetricConstraint"),
        // Also a plain `Geometrical`-shaped node in the native format's own class list
        // (`is_plain_geometrical_constraint`) — unlike `Equal`, its class
        // name never branches on entity type, so it belongs here rather
        // than in the caller's per-entity-type dispatch.
        ConstraintKind::EqualDistance => Some("AcEqualDistanceConstraint"),
        // `Equal` needs the resolved entity types, so the caller handles it.
        ConstraintKind::Equal
        | ConstraintKind::Smooth
        | ConstraintKind::Horizontal
        | ConstraintKind::Vertical
        | ConstraintKind::Parallel
        | ConstraintKind::Distance
        | ConstraintKind::Angle
        | ConstraintKind::Radius
        | ConstraintKind::Diameter
        | ConstraintKind::DistanceX
        | ConstraintKind::DistanceY
        | ConstraintKind::DistanceDirected
        | ConstraintKind::Angle3Point
        | ConstraintKind::RigidSet => None,
    }
}

/// `Diameter`/`DistanceX`/`DistanceY` reuse `Radius`'/`Distance`'s own DWG
/// class — native implementations represents them as the same
/// `AcRadiusDiameterConstraint`/`AcDistanceConstraint` object with a
/// different `RadiusDiameterConstrType`/`DirectionType` mode byte (set in
/// `dimensional_data` below), not a distinct native class.
const fn dimensional_class_name(kind: ConstraintKind) -> &'static str {
    match kind {
        ConstraintKind::Distance
        | ConstraintKind::DistanceX
        | ConstraintKind::DistanceY
        | ConstraintKind::DistanceDirected => "AcDistanceConstraint",
        ConstraintKind::Angle => "AcAngleConstraint",
        ConstraintKind::Angle3Point => "Ac3PointAngleConstraint",
        ConstraintKind::Radius | ConstraintKind::Diameter => "AcRadiusDiameterConstraint",
        _ => "",
    }
}

/// The node of an entity placed by one point.
fn point_data(point: Vector3) -> (&'static str, AssocConstraintNodeData) {
    (
        "AcConstrainedPoint",
        AssocConstraintNodeData::Point {
            geometry_dependency: Handle::NULL,
            geometry_node_id: 0,
            point: Some(point),
        },
    )
}

/// Class name and content of the whole-geometry node of `entity`. `None` for
/// an entity constraints do not reach, and for splines, which add nodes for
/// their control points too ([`GroupBuilder::push_spline_node`]).
fn geometry_data(entity: &EntityType) -> Option<(&'static str, AssocConstraintNodeData)> {
    Some(match entity {
        EntityType::Point(point) => point_data(point.location),
        EntityType::Insert(insert) => point_data(insert.insert_point),
        EntityType::Text(text) => point_data(text.insertion_point),
        EntityType::MText(text) => point_data(text.insertion_point),
        EntityType::AttributeDefinition(attribute) => point_data(attribute.insertion_point),
        EntityType::AttributeEntity(attribute) => point_data(attribute.insertion_point),
        EntityType::Table(table) => point_data(table.insertion_point),
        EntityType::Line(l) => {
            let point = l.start;
            let direction = (l.end - l.start).normalize();
            (
                "AcConstrainedBoundedLine",
                AssocConstraintNodeData::BoundedLine {
                    geometry_dependency: Handle::NULL,
                    geometry_node_id: 0,
                    point,
                    direction,
                    is_ray: false,
                    start_point: l.start,
                    end_point: l.end,
                },
            )
        }
        EntityType::Ray(ray) => {
            (
                "AcConstrainedBoundedLine",
                AssocConstraintNodeData::BoundedLine {
                    geometry_dependency: Handle::NULL,
                    geometry_node_id: 0,
                    point: ray.base_point,
                    direction: ray.direction,
                    is_ray: true,
                    start_point: ray.base_point,
                    end_point: ray.base_point + ray.direction,
                },
            )
        }
        EntityType::XLine(line) => {
            (
                "AcConstrainedLine",
                AssocConstraintNodeData::Line {
                    geometry_dependency: Handle::NULL,
                    geometry_node_id: 0,
                    point: line.base_point,
                    direction: line.direction,
                },
            )
        }
        EntityType::Circle(c) => {
            let (axis_x, _axis_y) =
                crate::entities::transform::ocs_axes((c.normal.x, c.normal.y, c.normal.z));
            (
                "AcConstrainedCircle",
                AssocConstraintNodeData::Circle {
                    geometry_dependency: Handle::NULL,
                    geometry_node_id: 0,
                    center: c.center,
                    normal: c.normal,
                    direction: Vector3::new(axis_x.0, axis_x.1, axis_x.2),
                    radius: c.radius,
                    start_parameter: 0.0,
                    end_parameter: std::f64::consts::TAU,
                    reserved: 0.0,
                },
            )
        }
        EntityType::Arc(a) => {
            let (axis_x, _axis_y) =
                crate::entities::transform::ocs_axes((a.normal.x, a.normal.y, a.normal.z));
            let direction = Vector3::new(axis_x.0, axis_x.1, axis_x.2);
            let start_point = a.center
                + Vector3::new(axis_x.0, axis_x.1, axis_x.2) * (a.radius * a.start_angle.cos())
                + Vector3::new(-axis_x.1, axis_x.0, 0.0) * (a.radius * a.start_angle.sin());
            let end_point = a.center
                + Vector3::new(axis_x.0, axis_x.1, axis_x.2) * (a.radius * a.end_angle.cos())
                + Vector3::new(-axis_x.1, axis_x.0, 0.0) * (a.radius * a.end_angle.sin());
            (
                "AcConstrainedArc",
                AssocConstraintNodeData::Arc {
                    geometry_dependency: Handle::NULL,
                    geometry_node_id: 0,
                    center: a.center,
                    normal: a.normal,
                    direction,
                    radius: a.radius,
                    start_parameter: a.start_angle,
                    end_parameter: a.end_angle,
                    reserved: 0.0,
                    start_point,
                    end_point,
                },
            )
        }
        EntityType::Ellipse(ellipse) => ellipse_data(ellipse),
        _ => return None,
    })
}

fn ellipse_data(e: &document::entities::Ellipse) -> (&'static str, AssocConstraintNodeData) {
    let major_length = e.major_axis.length();
    let major = if major_length > f64::EPSILON {
        e.major_axis / major_length
    } else {
        Vector3::UNIT_X
    };
    let normal = e.normal.normalize();
    let minor = Vector3::new(
        normal.y * major.z - normal.z * major.y,
        normal.z * major.x - normal.x * major.z,
        normal.x * major.y - normal.y * major.x,
    );
    let point_at = |parameter: f64| {
        e.center
            + e.major_axis * parameter.cos()
            + minor * (major_length * e.minor_axis_ratio * parameter.sin())
    };
    let data = if e.is_full() {
        AssocConstraintNodeData::Ellipse {
            geometry_dependency: Handle::NULL,
            geometry_node_id: 0,
            center: e.center,
            major_axis: e.major_axis,
            axis_ratio: e.minor_axis_ratio,
        }
    } else {
        AssocConstraintNodeData::BoundedEllipse {
            geometry_dependency: Handle::NULL,
            geometry_node_id: 0,
            center: e.center,
            major_axis: e.major_axis,
            axis_ratio: e.minor_axis_ratio,
            start_point: point_at(e.start_parameter),
            end_point: point_at(e.end_parameter),
        }
    };
    let class_name = if e.is_full() {
        "AcConstrainedEllipse"
    } else {
        "AcConstrainedBoundedEllipse"
    };
    (class_name, data)
}

/// Builds one `AssocConstraintNode` for `constraint`, returning its node id
/// so the caller can track which ones still need a `value_dependency`
/// patched in once handles can be allocated (pass 2, `Allocator` — building
/// node *shape* only needs read access to resolve `Equal`'s line-vs-circle
/// split, `AssocGeomDependency`/`AssocValueDependency` handles need mutable
/// access to the same document, so this has to be two passes). `None` if
/// this constraint's refs don't resolve to nodes this pass supports
/// (mirrors `parametric_solve::Sketch::equations`'s own "skip, don't error"
/// contract for an unbuildable constraint).
pub(super) fn constraint_node(
    builder: &mut GroupBuilder,
    document: &Document,
    constraint: &ParametricConstraint,
    needs_value_dependency: &mut Vec<(i32, Option<DrivingValue>)>,
) -> Option<i32> {
    let refs: &[ParametricRef] = &constraint.refs;
    if constraint.kind == ConstraintKind::Smooth {
        return smooth_constraint_node(builder, document, constraint);
    }
    if let Some(class_name) = geometrical_class_name(constraint.kind) {
        let target_refs: Vec<i32> = refs.iter().filter_map(|r| builder.ref_node(*r)).collect();
        if target_refs.len() != refs.len() {
            return None;
        }
        let node_id = builder.alloc_node_id();
        builder.push_node(
            node_id,
            class_name,
            AssocConstraintNodeData::Geometrical {
                owner_id: 0,
                is_implied: false,
                is_active: constraint.enabled,
            },
        );
        for target in &target_refs {
            builder.connect(node_id, *target);
        }
        return Some(node_id);
    }
    match constraint.kind {
        ConstraintKind::Horizontal | ConstraintKind::Vertical => {
            if !matches!(refs.len(), 1 | 2) {
                return None;
            }
            let targets: Vec<_> = refs
                .iter()
                .map(|reference| builder.ref_node(*reference))
                .collect::<Option<_>>()?;
            let horizontal = constraint.kind == ConstraintKind::Horizontal;
            let fallback = if horizontal {
                Vector3::UNIT_X
            } else {
                Vector3::UNIT_Y
            };
            let datum = builder.datum_line(constraint.axis_direction.unwrap_or(fallback));
            let node_id = builder.alloc_node_id();
            builder.push_node(
                node_id,
                if horizontal {
                    "AcHorizontalConstraint"
                } else {
                    "AcVerticalConstraint"
                },
                AssocConstraintNodeData::Parallel {
                    owner_id: 0,
                    is_implied: false,
                    is_active: constraint.enabled,
                    datum_line_index: Some(datum),
                },
            );
            for target in targets {
                builder.connect(node_id, target);
            }
            Some(node_id)
        }
        ConstraintKind::Parallel => {
            let [a, b] = refs else { return None };
            let (na, nb) = (builder.ref_node(*a)?, builder.ref_node(*b)?);
            let node_id = builder.alloc_node_id();
            builder.push_node(
                node_id,
                "AcParallelConstraint",
                AssocConstraintNodeData::Parallel {
                    owner_id: 0,
                    is_implied: false,
                    is_active: constraint.enabled,
                    datum_line_index: None,
                },
            );
            builder.connect(node_id, na);
            builder.connect(node_id, nb);
            Some(node_id)
        }
        ConstraintKind::Equal => {
            let [a, b] = refs else { return None };
            let (na, nb) = (builder.ref_node(*a)?, builder.ref_node(*b)?);
            let is_straight = |reference: &ParametricRef| {
                matches!(
                    document.get_entity(reference.entity),
                    Some(EntityType::Line(_))
                ) || (reference.segment_index().is_some()
                    && matches!(
                        document.get_entity(reference.entity),
                        Some(EntityType::LwPolyline(_) | EntityType::Polyline2D(_))
                    ))
            };
            let both_lines = is_straight(a) && is_straight(b);
            let class_name = if both_lines {
                "AcEqualLengthConstraint"
            } else {
                "AcEqualRadiusConstraint"
            };
            let node_id = builder.alloc_node_id();
            builder.push_node(
                node_id,
                class_name,
                AssocConstraintNodeData::Geometrical {
                    owner_id: 0,
                    is_implied: false,
                    is_active: constraint.enabled,
                },
            );
            builder.connect(node_id, na);
            builder.connect(node_id, nb);
            Some(node_id)
        }
        ConstraintKind::Distance
        | ConstraintKind::DistanceX
        | ConstraintKind::DistanceY
        | ConstraintKind::DistanceDirected
        | ConstraintKind::Angle
        | ConstraintKind::Angle3Point
        | ConstraintKind::Radius
        | ConstraintKind::Diameter => {
            let target_refs = dimensional_targets(builder, constraint)?;
            let node_id = builder.alloc_node_id();
            let data = dimensional_data(constraint)?;
            builder.push_node(node_id, dimensional_class_name(constraint.kind), data);
            for target in &target_refs {
                builder.connect(node_id, *target);
            }
            needs_value_dependency.push((node_id, constraint.driving_param.clone()));
            Some(node_id)
        }
        _ => None,
    }
}

/// Builds a smooth (G2) constraint: a composite owning a coincidence, a tangent
/// and an equal curvature constraint. At least one side has to be an open
/// spline.
fn smooth_constraint_node(
    builder: &mut GroupBuilder,
    document: &Document,
    constraint: &ParametricConstraint,
) -> Option<i32> {
    let (first, second, second_curve_ref) = match constraint.refs.as_slice() {
        [first, second] => (*first, *second, ParametricRef::whole(second.entity)),
        [first, second, second_curve] if second.entity == second_curve.entity => {
            (*first, *second, *second_curve)
        }
        _ => return None,
    };
    let endpoint_parameter = |reference: ParametricRef| {
        let entity = document.get_entity(reference.entity)?;
        let EntityType::Spline(spline) = entity else {
            return Some(None);
        };
        if spline.flags.closed || spline.flags.periodic {
            return None;
        }
        let curve = crate::entities::spline::nurbs3(spline)?;
        let value = match reference.marker {
            Some(0) => curve.knots().get(curve.degree()).copied(),
            Some(1) => curve
                .knots()
                .get(curve.knots().len().checked_sub(curve.degree() + 1)?)
                .copied(),
            _ => None,
        }?;
        Some(Some(value))
    };
    let first_parameter = endpoint_parameter(first)?;
    let second_parameter = endpoint_parameter(second)?;
    if first_parameter.is_none() && second_parameter.is_none() {
        return None;
    }
    let first_curve = builder.geometry_node(first.entity)?;
    let second_curve = builder.ref_node(second_curve_ref)?;
    let first_point = builder.ref_node(first)?;
    let second_point = builder.ref_node(second)?;

    let coincidence = builder.alloc_node_id();
    builder.push_node(
        coincidence,
        "AcPointCoincidenceConstraint",
        AssocConstraintNodeData::Geometrical {
            owner_id: 0,
            is_implied: false,
            is_active: constraint.enabled,
        },
    );
    builder.connect(coincidence, first_point);
    builder.connect(coincidence, second_point);

    let add_help_pair = |builder: &mut GroupBuilder, constraint_class| {
        let mut add_help = |value: Option<f64>| {
            value.map(|value| {
                let node_id = builder.alloc_node_id();
                builder.push_node(
                    node_id,
                    "AcHelpParameter",
                    AssocConstraintNodeData::HelpParameter {
                        value,
                        reserved: false,
                    },
                );
                node_id
            })
        };
        let first_help = add_help(first_parameter);
        let second_help = add_help(second_parameter);
        let child = builder.alloc_node_id();
        builder.push_node(
            child,
            constraint_class,
            AssocConstraintNodeData::Geometrical {
                owner_id: 0,
                is_implied: false,
                is_active: constraint.enabled,
            },
        );
        for target in [
            Some(first_curve),
            Some(second_curve),
            first_help,
            second_help,
        ]
        .into_iter()
        .flatten()
        {
            builder.connect(child, target);
        }
        if let Some(first_help) = first_help {
            builder.connect(first_help, first_curve);
        }
        if let Some(second_help) = second_help {
            builder.connect(second_help, second_curve);
        }
        child
    };
    let tangent = add_help_pair(builder, "AcTangentConstraint");
    let equal_curvature = add_help_pair(builder, "AcEqualCurvatureConstraint");
    let node_id = builder.alloc_node_id();
    builder.push_node(
        node_id,
        "AcG2SmoothConstraint",
        AssocConstraintNodeData::Composite {
            owner_id: 0,
            is_implied: false,
            is_active: constraint.enabled,
            owned_constraint_ids: vec![coincidence, tangent, equal_curvature],
        },
    );
    for child_id in [coincidence, tangent, equal_curvature] {
        if let Some(AssocConstraintNode {
            data: AssocConstraintNodeData::Geometrical { owner_id, .. },
            ..
        }) = builder
            .nodes
            .iter_mut()
            .find(|node| node.node_id == child_id)
        {
            *owner_id = node_id;
        }
    }
    Some(node_id)
}

/// The nodes a dimensional constraint measures between.
fn dimensional_targets(
    builder: &mut GroupBuilder,
    constraint: &ParametricConstraint,
) -> Option<Vec<i32>> {
    let refs: &[ParametricRef] = &constraint.refs;
    Some(match constraint.kind {
        ConstraintKind::Radius | ConstraintKind::Diameter => {
            vec![builder.ref_node(*refs.first()?)?]
        }
        ConstraintKind::Angle3Point => {
            let [a, vertex, b] = refs else { return None };
            vec![
                builder.ref_node(*a)?,
                builder.ref_node(*vertex)?,
                builder.ref_node(*b)?,
            ]
        }
        ConstraintKind::DistanceDirected => {
            if !matches!(refs.len(), 2 | 3) {
                return None;
            }
            refs.iter()
                .map(|reference| builder.ref_node(*reference))
                .collect::<Option<_>>()?
        }
        _ => {
            let [a, b] = refs else { return None };
            vec![builder.ref_node(*a)?, builder.ref_node(*b)?]
        }
    })
}

/// The node content of a dimensional constraint, its value and dimension
/// dependencies still to be linked. `None` for every other kind.
fn dimensional_data(constraint: &ParametricConstraint) -> Option<AssocConstraintNodeData> {
    let owner_id = 0;
    Some(match constraint.kind {
        // Plain two-point distance: undirected (`kNotDirected`).
        ConstraintKind::Distance => AssocConstraintNodeData::Distance {
            owner_id,
            is_implied: false,
            is_active: constraint.enabled,
            value_dependency: Handle::NULL,
            dimension_dependency: Handle::NULL,
            direction_type: distance_direction_type::UNDIRECTED,
            distance: None,
        },
        // X-only/Y-only: `kFixedDirection` with the fixed unit
        // vector the distance is measured along — the native format's own
        // representation of DistanceX/DistanceY, not a distinct
        // constraint class.
        ConstraintKind::DistanceX => AssocConstraintNodeData::Distance {
            owner_id,
            is_implied: false,
            is_active: constraint.enabled,
            value_dependency: Handle::NULL,
            dimension_dependency: Handle::NULL,
            direction_type: distance_direction_type::FIXED,
            distance: Some(Vector3::new(1.0, 0.0, 0.0)),
        },
        ConstraintKind::DistanceY => AssocConstraintNodeData::Distance {
            owner_id,
            is_implied: false,
            is_active: constraint.enabled,
            value_dependency: Handle::NULL,
            dimension_dependency: Handle::NULL,
            direction_type: distance_direction_type::FIXED,
            distance: Some(Vector3::new(0.0, 1.0, 0.0)),
        },
        ConstraintKind::DistanceDirected => AssocConstraintNodeData::Distance {
            owner_id,
            is_implied: false,
            is_active: constraint.enabled,
            value_dependency: Handle::NULL,
            dimension_dependency: Handle::NULL,
            direction_type: constraint.distance_direction_type,
            distance: constraint.distance_direction,
        },
        ConstraintKind::Angle => AssocConstraintNodeData::Angle {
            owner_id,
            is_implied: false,
            is_active: constraint.enabled,
            value_dependency: Handle::NULL,
            dimension_dependency: Handle::NULL,
            sector_type: constraint.angle_sector,
        },
        ConstraintKind::Angle3Point => AssocConstraintNodeData::Angle {
            owner_id,
            is_implied: false,
            is_active: constraint.enabled,
            value_dependency: Handle::NULL,
            dimension_dependency: Handle::NULL,
            sector_type: constraint.angle_sector,
        },
        ConstraintKind::Radius => AssocConstraintNodeData::RadiusDiameter {
            owner_id,
            is_implied: false,
            is_active: constraint.enabled,
            value_dependency: Handle::NULL,
            dimension_dependency: Handle::NULL,
            mode: 0,
        },
        // `kCircleDiameter` — same class as Radius (`mode: 0` /
        // `kCircleRadius`), different mode byte.
        ConstraintKind::Diameter => AssocConstraintNodeData::RadiusDiameter {
            owner_id,
            is_implied: false,
            is_active: constraint.enabled,
            value_dependency: Handle::NULL,
            dimension_dependency: Handle::NULL,
            mode: 1,
        },
        _ => return None,
    })
}
