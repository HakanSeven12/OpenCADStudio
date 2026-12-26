//! A native Stretch action freezes its vertex membership at authoring time.
use super::*;
use document::entities::{BoundaryEdge, Dimension, Hatch};
use document::objects::{BlockPolarStretchAction, BlockStretchAction, BlockStretchHandle};
use document::types::Vector2;

pub fn control_points(e: &EntityType) -> Result<Vec<DVec3>, &'static str> {
    let points = match e {
        EntityType::Leader(l) => l.vertices.iter().copied().map(v).collect(),
        EntityType::Polyline3D(p) => p.vertices.iter().map(|vtx| v(vtx.position)).collect(),
        EntityType::MLine(m) => m.vertices.iter().map(|vtx| v(vtx.position)).collect(),
        EntityType::Face3D(f) => vec![
            v(f.first_corner), v(f.second_corner), v(f.third_corner), v(f.fourth_corner),
        ],
        EntityType::Ray(r) => vec![v(r.base_point)],
        EntityType::XLine(l) => vec![v(l.base_point)],
        EntityType::MultiLeader(m) => {
            let mut points = Vec::new();
            for root in &m.context.leader_roots {
                // Native order: landing midpoint, elbow, content end, then arrow vertices.
                let elbow = v(root.connection_point);
                let span = v(root.direction) * root.landing_distance;
                points.extend([elbow + span * 0.5, elbow, elbow + span]);
                points.extend(root.lines.iter().flat_map(|line| line.points.iter().copied().map(v)));
            }
            points
        }
        EntityType::Mesh(m) => m.vertices.iter().copied().map(v).collect(),
        EntityType::PolygonMesh(m) => m.vertices.iter().map(|vertex| v(vertex.location)).collect(),
        EntityType::PolyfaceMesh(m) => m.vertices.iter().map(|vertex| v(vertex.location)).collect(),
        // These follow the displacement as a whole without vertex bindings.
        EntityType::Table(_)
        | EntityType::Region(_)
        | EntityType::Solid3D(_)
        | EntityType::Ole2Frame(_) => {
            return Ok(Vec::new());
        }
        EntityType::Underlay(u) => vec![v(u.insertion_point)],
        EntityType::Shape(shape) => vec![v(shape.insertion_point)],
        EntityType::Tolerance(t) => vec![v(t.insertion_point)],
        EntityType::RasterImage(image) => {
            let [bl, br, tr, tl] = image.corners();
            vec![v(bl), v(tl), v(tr), v(br)]
        }
        EntityType::Helix(h) => {
            use crate::entities::traits::Grippable;
            let grips = h.grips();
            let [_, start, top, end] = grips.as_slice() else {
                return Err("The helix has no valid stretch frame.");
            };
            vec![start.world, end.world, top.world]
        }
        EntityType::Line(l) => vec![v(l.start), v(l.end)],
        EntityType::Arc(a) => {
            if a.normal.x.abs() > 1e-10 || a.normal.y.abs() > 1e-10 {
                return Err("Stretch requires an arc parallel to the parameter's XY plane.");
            }
            vec![v(a.start_point_wcs()), v(a.end_point_wcs())]
        }
        EntityType::Circle(c) => {
            vec![v(
                document::types::Matrix3::arbitrary_axis(c.normal) * c.center
            )]
        }
        EntityType::Ellipse(e) => vec![v(e.center)],
        EntityType::Point(p) => vec![v(p.location)],
        EntityType::Text(t) => vec![v(
            document::types::Matrix3::arbitrary_axis(t.normal) * t.insertion_point
        )],
        EntityType::MText(t) => vec![v(t.insertion_point)],
        EntityType::AttributeDefinition(t) => vec![v(
            document::types::Matrix3::arbitrary_axis(t.normal) * t.insertion_point
        )],
        EntityType::Insert(i) if supported(e) => vec![v(i.insert_point)],
        EntityType::Wipeout(w) => crate::entities::raster_image::wipeout_boundary(w)
            .into_iter()
            .map(DVec3::from_array)
            .collect(),
        EntityType::Spline(s) => {
            // Native bindings index one grip set, even if the DWG also stores
            // the evaluated control polygon for a fit-point spline.
            let points = if crate::entities::spline::shows_fit_points(s) {
                &s.fit_points
            } else {
                &s.control_points
            };
            points.iter().copied().map(v).collect()
        }
        // Both extension-line origins, the dimension line's two ends, then
        // the text position: a native binding indexes the text as 4.
        EntityType::Dimension(d) => {
            let (p1, p2, def, u) = match &**d {
                document::entities::Dimension::Linear(d) => (
                    v(d.first_point),
                    v(d.second_point),
                    v(d.definition_point),
                    DVec3::new(d.rotation.cos(), d.rotation.sin(), 0.0),
                ),
                document::entities::Dimension::Aligned(d) => (
                    v(d.first_point),
                    v(d.second_point),
                    v(d.definition_point),
                    (v(d.second_point) - v(d.first_point)).normalize_or_zero(),
                ),
                Dimension::Arc(d) => return finite_points(vec![
                    v(d.first_extension_point), v(d.second_extension_point),
                    v(d.definition_point), v(d.base.text_middle_point),
                ]),
                Dimension::Radius(d) => return finite_points(vec![
                    v(d.angle_vertex), v(d.definition_point), v(d.base.text_middle_point),
                ]),
                Dimension::Diameter(d) => return finite_points(vec![
                    v(d.angle_vertex), v(d.definition_point), v(d.base.text_middle_point),
                ]),
                Dimension::Angular3Pt(d) => return finite_points(vec![
                    v(d.first_point), v(d.second_point), v(d.angle_vertex),
                    v(d.definition_point), v(d.base.text_middle_point),
                ]),
                Dimension::Angular2Ln(d) => return finite_points(vec![
                    v(d.first_point), v(d.second_point), v(d.angle_vertex), v(d.definition_point),
                    v(d.dimension_arc), v(d.base.text_middle_point),
                ]),
                Dimension::Ordinate(d) => return finite_points(vec![
                    v(d.feature_location), v(d.leader_endpoint), v(d.definition_point),
                    v(d.base.text_middle_point),
                ]),
                Dimension::LargeRadial(d) => return finite_points(vec![
                    v(d.chord_point), v(d.override_center), v(d.jog_point),
                    v(d.base.text_middle_point),
                ]),
            };
            vec![p1, p2, def + u * (p1 - def).dot(u), def, v(d.base().text_middle_point)]
        }
        EntityType::LwPolyline(p) => {
            let p = crate::entities::curve::lwpolyline_world_xy(p)
                .ok_or("Stretch requires a planar XY lightweight polyline.")?;
            p.vertices
                .iter()
                .map(|v| DVec3::new(v.location.x, v.location.y, p.elevation))
                .collect()
        }
        EntityType::Polyline2D(p) if supported(e) => p
            .vertices
            .iter()
            .map(|v| DVec3::new(v.location.x, v.location.y, p.elevation))
            .collect(),
        EntityType::Hatch(hatch) => hatch_control_points(hatch),
        EntityType::Solid(s) if supported(e) => crate::entities::solid::wcs_corners(s)
            .into_iter()
            .map(DVec3::from_array)
            .collect(),
        _ => return Err("Select a supported Stretch object."),
    };
    finite_points(points)
}

fn finite_points(points: Vec<DVec3>) -> Result<Vec<DVec3>, &'static str> {
    if points.is_empty() || points.iter().any(|p| !p.is_finite()) {
        return Err("Stretch targets need finite vertices.");
    }
    Ok(points)
}

fn hatch_control_points(hatch: &Hatch) -> Vec<DVec3> {
    let Ok(axes) = hatch_stretch_axes(hatch) else {
        // Arcs mixed into a line loop, splines: no vertex grips, so
        // the hatch moves as a whole, from one point on its boundary.
        return hatch_anchor(hatch).into_iter().collect();
    };
    hatch
        .paths
        .iter()
        .flat_map(|path| match path.edges.as_slice() {
            [BoundaryEdge::Polyline(poly)] => poly
                .vertices
                .iter()
                .map(|p| v(axes * Vector3::new(p.x, p.y, hatch.elevation)))
                .collect::<Vec<_>>(),
            edges => edges
                .iter()
                .map(|edge| match edge {
                    BoundaryEdge::Line(line) => {
                        v(axes * Vector3::new(line.start.x, line.start.y, hatch.elevation))
                    }
                    BoundaryEdge::CircularArc(arc) => {
                        v(axes * Vector3::new(arc.center.x, arc.center.y, hatch.elevation))
                    }
                    BoundaryEdge::EllipticArc(arc) => {
                        v(axes * Vector3::new(arc.center.x, arc.center.y, hatch.elevation))
                    }
                    _ => unreachable!("validated hatch boundaries"),
                })
                .collect::<Vec<_>>(),
        })
        .collect()
}

fn hatch_anchor(hatch: &Hatch) -> Option<DVec3> {
    let point = match hatch.paths.first()?.edges.first()? {
        BoundaryEdge::Line(line) => line.start,
        BoundaryEdge::CircularArc(arc) => arc.center,
        BoundaryEdge::EllipticArc(arc) => arc.center,
        BoundaryEdge::Spline(spline) => {
            let p = spline.control_points.first()?;
            Vector2::new(p.x, p.y)
        }
        BoundaryEdge::Polyline(poly) => {
            let p = poly.vertices.first()?;
            Vector2::new(p.x, p.y)
        }
    };
    Some(v(document::types::Matrix3::arbitrary_axis(hatch.normal)
        * Vector3::new(point.x, point.y, hatch.elevation)))
}

/// A hatch the frame holds entirely, or one without vertex grips, moves as a
/// whole. Native bindings of such a hatch keep only index 0, whatever its
/// corner count.
fn hatch_moves_whole(hatch: &Hatch, a: &BlockStretchAction) -> bool {
    if hatch_stretch_axes(hatch).is_err() {
        return true;
    }
    let points = hatch_control_points(hatch);
    let polygon = outline(&a.points, points.first().map_or(0.0, |p| p.z));
    points.iter().all(|p| frame_inside(*p, &polygon))
}

/// A native Hatch binding numbers the corners in boundary order across
/// all paths: line-loop corners for line boundaries, vertices for a
/// single-polyline boundary and a center for a circle or ellipse.
fn hatch_stretch_axes(hatch: &Hatch) -> Result<document::types::Matrix3, &'static str> {
    let full_turn = |start: f64, end: f64| {
        ((end - start).abs() - std::f64::consts::TAU).abs() < 1e-8
    };
    let error = "Stretch requires a planar Hatch with closed line, polyline, circle or ellipse boundaries.";
    if hatch.paths.is_empty()
        || hatch.normal.x.abs() > 1e-10
        || hatch.normal.y.abs() > 1e-10
        || !hatch.normal.z.is_finite()
        || hatch.normal.z.abs() < 1e-10
    {
        return Err(error);
    }
    for path in &hatch.paths {
        match path.edges.as_slice() {
            [BoundaryEdge::Polyline(poly)] => {
                if poly.vertices.len() < 2
                    || poly
                        .vertices
                        .iter()
                        .any(|p| !p.x.is_finite() || !p.y.is_finite())
                {
                    return Err(error);
                }
            }
            [BoundaryEdge::CircularArc(arc)]
                if full_turn(arc.start_angle, arc.end_angle) => {}
            [BoundaryEdge::EllipticArc(arc)]
                if full_turn(arc.start_angle, arc.end_angle) => {}
            edges => {
                if edges.len() < 3 {
                    return Err(error);
                }
                for (edge, next) in edges.iter().zip(edges.iter().cycle().skip(1)) {
                    let (BoundaryEdge::Line(edge), BoundaryEdge::Line(next)) = (edge, next)
                    else {
                        return Err(error);
                    };
                    let scale = edge
                        .end
                        .x
                        .abs()
                        .max(edge.end.y.abs())
                        .max(next.start.x.abs())
                        .max(next.start.y.abs())
                        .max(1.0);
                    if (edge.end.x - next.start.x).hypot(edge.end.y - next.start.y)
                        > 1e-8 + 1e-9 * scale
                    {
                        return Err(error);
                    }
                }
            }
        }
    }
    Ok(document::types::Matrix3::arbitrary_axis(hatch.normal))
}

pub fn native_frame(corners: &[DVec3], plane: f64) -> Result<Vec<Vector2>, &'static str> {
    if corners.len() < 2
        || corners
            .iter()
            .any(|p| !p.is_finite() || (p.z - plane).abs() > 1e-8)
    {
        return Err("Specify finite stretch-frame corners in the parameter's XY plane.");
    }
    let points = if corners.len() == 2 {
        let low = corners[0].min(corners[1]);
        let high = corners[0].max(corners[1]);
        if high.x - low.x < 1e-9 || high.y - low.y < 1e-9 {
            return Err("The stretch frame needs a nonzero width and height.");
        }
        vec![Vector2::new(low.x, low.y), Vector2::new(high.x, high.y)]
    } else {
        corners
            .iter()
            .map(|point| Vector2::new(point.x, point.y))
            .collect()
    };
    validate_polygon(&outline(&points, plane))?;
    Ok(points)
}

fn validate_polygon(points: &[Vector3]) -> Result<(), &'static str> {
    let error = "Use a simple polygon with distinct vertices and nonzero area.";
    if points.len() < 3 {
        return Err(error);
    }
    let points = points
        .iter()
        .map(|point| v(*point) - v(points[0]))
        .collect::<Vec<_>>();
    let scale = points
        .iter()
        .map(|point| point.abs().max_element())
        .fold(0., f64::max);
    let coordinate_tolerance = f64::EPSILON * scale * 64.;
    let area_tolerance = coordinate_tolerance * scale;
    let cross = |a: DVec3, b: DVec3, c: DVec3| (b - a).cross(c - a).z;
    let on = |a: DVec3, b: DVec3, p: DVec3| {
        cross(a, b, p).abs() <= area_tolerance
            && p.x >= a.x.min(b.x) - coordinate_tolerance
            && p.x <= a.x.max(b.x) + coordinate_tolerance
            && p.y >= a.y.min(b.y) - coordinate_tolerance
            && p.y <= a.y.max(b.y) + coordinate_tolerance
    };
    let mut area = 0.;
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        if a.distance(b) < 1e-9 {
            return Err(error);
        }
        area += a.cross(b).z;
        for j in i + 1..points.len() {
            if j == i + 1 || (i == 0 && j == points.len() - 1) {
                continue;
            }
            let (c, d) = (points[j], points[(j + 1) % points.len()]);
            let (ab_c, ab_d, cd_a, cd_b) = (
                cross(a, b, c),
                cross(a, b, d),
                cross(c, d, a),
                cross(c, d, b),
            );
            if (ab_c * ab_d < 0. && cd_a * cd_b < 0.)
                || on(a, b, c)
                || on(a, b, d)
                || on(c, d, a)
                || on(c, d, b)
            {
                return Err(error);
            }
        }
    }
    if !area.is_finite() || area.abs() <= area_tolerance {
        return Err(error);
    }
    Ok(())
}

pub fn bind_frame(
    doc: &Document,
    targets: &[Handle],
    frame: &[DVec3],
    plane: f64,
) -> Result<(Vec<Vector2>, Vec<BlockStretchHandle>), &'static str> {
    let points = native_frame(frame, plane)?;
    let bindings = bind_existing(doc, targets, &points, plane)?;
    Ok((points, bindings))
}

/// Whether `p` lies in the frame's outline or on its edge, seen along Z.
fn outline_holds(polygon: &[Vector3], p: DVec3) -> bool {
    let mut crossing = false;
    for (a, b) in polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .take(polygon.len())
    {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let cross = (p.x - a.x) * dy - (p.y - a.y) * dx;
        if cross.abs() < 1e-8
            && p.x >= a.x.min(b.x) - 1e-8
            && p.x <= a.x.max(b.x) + 1e-8
            && p.y >= a.y.min(b.y) - 1e-8
            && p.y <= a.y.max(b.y) + 1e-8
        {
            return true;
        }
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            crossing = !crossing;
        }
    }
    crossing
}

/// The points of `candidates` a frame of picked corners holds.
pub fn held_by(frame: &[DVec3], plane: f64, candidates: &[DVec3]) -> Vec<bool> {
    let polygon = native_frame(frame, plane)
        .map(|points| outline(&points, plane))
        .unwrap_or_default();
    candidates
        .iter()
        .map(|p| outline_holds(&polygon, *p))
        .collect()
}

pub fn bind_existing(
    doc: &Document,
    targets: &[Handle],
    frame: &[Vector2],
    plane: f64,
) -> Result<Vec<BlockStretchHandle>, &'static str> {
    let polygon = outline(frame, plane);
    if polygon.len() < 3 || polygon.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
        return Err("The Stretch frame is invalid.");
    }
    let mut bindings = vec![];
    let mut unique = targets.to_vec();
    unique.sort();
    unique.dedup();
    for handle in unique {
        let entity = doc.get_entity(handle).ok_or("A Stretch target is unavailable.")?;
        let points = control_points(entity)?;
        // The crossing frame selects 3D vertices in XY, preserving elevation.
        let indexes = points
            .into_iter()
            .enumerate()
            .filter(|(_, p)| outline_holds(&polygon, *p))
            .map(|(i, _)| i as i32)
            .collect::<Vec<_>>();
        if !indexes.is_empty() {
            bindings.push(BlockStretchHandle { handle, indexes });
        }
    }
    Ok(bindings)
}

/// Objects [`apply`] translates whole. Their native bindings can index grips
/// we do not list (an ellipse's four quadrants), which are never dereferenced.
fn moves_whole(e: &EntityType) -> bool {
    matches!(
        e,
        EntityType::Circle(_)
            | EntityType::Ellipse(_)
            | EntityType::Point(_)
            | EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::AttributeDefinition(_)
            | EntityType::Solid3D(_)
            | EntityType::Region(_)
            | EntityType::Shape(_)
            | EntityType::Tolerance(_)
            | EntityType::Table(_)
            | EntityType::Underlay(_)
            | EntityType::Ole2Frame(_)
            | EntityType::Ray(_)
            | EntityType::XLine(_)
            | EntityType::Insert(_)
    )
}

pub fn validate_options(a: &BlockStretchAction) -> Result<(), &'static str> {
    options::validate(&a.offsets)?;
    if a.connections[0].code != a.connections[1].code
        || !matches!(
            [
                a.connections[0].name.as_str(),
                a.connections[1].name.as_str()
            ],
            ["XDelta", "YDelta"]
                | ["BaseXDelta", "BaseYDelta"]
                | ["EndXDelta", "BaseYDelta"]
                | ["BaseXDelta", "EndYDelta"]
                | ["EndXDelta", "EndYDelta"]
        )
    {
        return Err("This Stretch action uses options or parameter bindings not supported yet.");
    }
    Ok(())
}

pub fn validate(
    doc: &Document,
    definition: Handle,
    a: &BlockStretchAction,
) -> Result<(), &'static str> {
    validate_options(a)?;
    basepoint_target(doc, definition, a)?;
    if a.points.len() < 2
        || a.points
            .iter()
            .any(|p| !p.x.is_finite() || !p.y.is_finite())
    {
        return Err("The Stretch frame is invalid.");
    }
    let mut seen = std::collections::BTreeSet::new();
    for binding in &a.handles {
        if !a.action.dependencies.contains(&binding.handle) || !seen.insert(binding.handle) {
            return Err("The Stretch action has invalid target bindings.");
        }
        let entity = doc
            .get_entity(binding.handle)
            .ok_or("A Stretch target is unavailable.")?;
        let count = control_points(entity)?.len();
        let unique = binding
            .indexes
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        // Whole-object moves can carry native subentity indexes we never dereference.
        if unique.len() != binding.indexes.len()
            || binding.indexes.iter().any(|i| {
                *i < 0 || (*i as usize >= count && !moves_whole(entity))
            })
        {
            return Err("A Stretch vertex binding no longer matches its object.");
        }
    }
    // Selected objects without a partial vertex binding move as a whole.
    for h in super::targets::geometry(
        doc,
        definition,
        Kind::Stretch,
        a.connections[0].code,
        &a.action.dependencies,
    )? {
        control_points(
            doc.get_entity(h)
                .ok_or("A Stretch target is unavailable.")?,
        )?;
    }
    Ok(())
}

fn basepoint_target(
    doc: &Document,
    definition: Handle,
    action: &BlockStretchAction,
) -> Result<Option<Handle>, &'static str> {
    let Some((handle, basepoint)) = super::super::block_basepoint::parameter(doc, definition)
        .filter(|(handle, _)| action.action.dependencies.contains(handle))
    else {
        return Ok(None);
    };
    let node = basepoint.parameter.parameter.element.eval.node_id;
    // Reference files list the base point parameter (and its node in
    // action_ids) without a (node, [0]) secondary binding; that binding
    // only marks the cases where a Stretch also carries the base point.
    // A binding for this node in any other shape is still malformed.
    if !action.action.action_ids.contains(&node)
        || action
            .codes
            .iter()
            .filter(|binding| binding.code == node)
            .any(|binding| binding.indexes != [0])
    {
        return Err("The Stretch action has an invalid Base Point binding.");
    }
    Ok(Some(handle))
}

pub fn polar_key_point(a: &BlockPolarStretchAction) -> Result<XyKeyPoint, &'static str> {
    let key = match [
        a.connections[0].name.as_str(),
        a.connections[1].name.as_str(),
    ] {
        ["BaseXDelta", "BaseYDelta"] => XyKeyPoint::Base,
        ["EndXDelta", "EndYDelta"] => XyKeyPoint::End,
        _ => return Err("This Polar Stretch action uses unsupported key-point connections."),
    };
    let connection_code = a.connections[0].code;
    if a.connections.iter().any(|c| c.code != connection_code)
        || a.connections[2..].iter().map(|c| c.name.as_str()).ne([
            "Base",
            "End",
            "UpdatedBase",
            "UpdatedEnd",
        ])
    {
        return Err("This Polar Stretch action uses unsupported frame connections.");
    }
    Ok(key)
}

pub fn validate_polar(
    doc: &Document,
    definition: Handle,
    a: &BlockPolarStretchAction,
) -> Result<(), &'static str> {
    polar_key_point(a)?;
    if !a.distance_multiplier.is_finite()
        || !a.angle_offset.is_finite()
        || !a.extra.is_empty()
        || a.points.len() < 2
        || a.points
            .iter()
            .any(|p| !p.x.is_finite() || !p.y.is_finite())
    {
        return Err("This Polar Stretch action uses options not supported yet.");
    }
    let geometric = super::targets::geometry(
        doc,
        definition,
        Kind::PolarStretch,
        a.connections[0].code,
        &a.action.dependencies,
    )?;
    let mut handles = a.handles.clone();
    handles.sort();
    handles.dedup();
    if handles.len() != a.handles.len() || handles.iter().any(|h| !geometric.contains(h)) {
        return Err("The Polar Stretch action has invalid target bindings.");
    }
    let mut seen = std::collections::BTreeSet::new();
    for binding in &a.bindings {
        if !a.action.dependencies.contains(&binding.handle) || !seen.insert(binding.handle) {
            return Err("The Polar Stretch action has invalid vertex bindings.");
        }
        let entity = doc
            .get_entity(binding.handle)
            .ok_or("A Polar Stretch target is unavailable.")?;
        let count = control_points(entity)?.len();
        let unique = binding
            .indexes
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>();
        if unique.len() != binding.indexes.len()
            || binding
                .indexes
                .iter()
                .any(|i| *i < 0 || (*i as usize >= count && !moves_whole(entity)))
        {
            return Err("A Polar Stretch vertex binding no longer matches its object.");
        }
    }
    for h in geometric {
        control_points(
            doc.get_entity(h)
                .ok_or("A Polar Stretch target is unavailable.")?,
        )?;
    }
    Ok(())
}

/// Whether the action's stretch frame holds `p`.
pub(super) fn frame_holds(action: &BlockStretchAction, p: DVec3) -> bool {
    frame_inside(p, &outline(&action.points, p.z))
}

fn frame_inside(p: DVec3, polygon: &[Vector3]) -> bool {
    let mut crossing = false;
    for (a, b) in polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .take(polygon.len())
    {
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let cross = (p.x - a.x) * dy - (p.y - a.y) * dx;
        if cross.abs() < 1e-8
            && p.x >= a.x.min(b.x) - 1e-8
            && p.x <= a.x.max(b.x) + 1e-8
            && p.y >= a.y.min(b.y) - 1e-8
            && p.y <= a.y.max(b.y) + 1e-8
        {
            return true;
        }
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            crossing = !crossing;
        }
    }
    crossing
}

fn move_points(points: &mut [&mut Vector3], indexes: &[i32], delta: DVec3) {
    for (index, point) in points.iter_mut().enumerate() {
        if indexes.contains(&(index as i32)) {
            **point = **point + native(delta);
        }
    }
}

pub fn apply(
    e: &mut EntityType,
    a: &BlockStretchAction,
    delta: DVec3,
) -> Result<(), &'static str> {
    if delta == DVec3::ZERO {
        return Ok(());
    }
    let synthetic;
    let binding = match a
        .handles
        .iter()
        .find(|b| b.handle == e.common().handle && !b.indexes.is_empty())
    {
        Some(b) => b,
        None => {
            // No frozen binding. Reference-authored Hatch dependencies may
            // omit the vertex binding while the frame splits the boundary:
            // membership is then decided by the frame at evaluation time.
            // Every other unbound target moves as a whole, as authored.
            if !matches!(e, EntityType::Hatch(_)) {
                crate::entities::dispatch::apply_transform(
                    e,
                    &crate::entities::transform::EntityTransform::Translate(delta),
                );
                return Ok(());
            }
            let points = control_points(e)?;
            let plane = points.first().map_or(0.0, |p| p.z);
            let polygon = outline(&a.points, plane);
            let indexes: Vec<i32> = points
                .iter()
                .enumerate()
                .filter(|(_, p)| frame_inside(**p, &polygon))
                .map(|(i, _)| i as i32)
                .collect();
            if indexes.is_empty() || indexes.len() == points.len() {
                crate::entities::dispatch::apply_transform(
                    e,
                    &crate::entities::transform::EntityTransform::Translate(delta),
                );
                return Ok(());
            }
            synthetic = BlockStretchHandle {
                handle: e.common().handle,
                indexes,
            };
            &synthetic
        }
    };
    if matches!(e, EntityType::Hatch(hatch) if hatch_moves_whole(hatch, a)) {
        crate::entities::dispatch::apply_transform(
            e,
            &crate::entities::transform::EntityTransform::Translate(delta),
        );
        return Ok(());
    }
    match e {
        EntityType::Arc(arc) => {
            if !crate::entities::curve::stretch_arc_endpoints(
                arc,
                binding.indexes.contains(&0),
                binding.indexes.contains(&1),
                delta,
            ) {
                return Err("The Stretch displacement collapses the arc chord.");
            }
        }
        EntityType::Circle(_)
        | EntityType::Ellipse(_)
        | EntityType::Point(_)
        | EntityType::Text(_)
        | EntityType::MText(_)
        | EntityType::AttributeDefinition(_)
        | EntityType::Solid3D(_)
        | EntityType::Region(_)
        | EntityType::Shape(_)
        | EntityType::Tolerance(_)
        | EntityType::Table(_)
        | EntityType::Underlay(_)
        | EntityType::Ole2Frame(_)
        | EntityType::Ray(_)
        | EntityType::XLine(_)
        | EntityType::Insert(_) => {
            crate::entities::dispatch::apply_transform(
                e,
                &crate::entities::transform::EntityTransform::Translate(delta),
            );
        }
        EntityType::Leader(l) => {
            for &index in &binding.indexes {
                let point = l.vertices.get_mut(index as usize).ok_or("Invalid leader vertex.")?;
                *point = *point + native(delta);
            }
        }
        EntityType::Polyline3D(p) => {
            for &index in &binding.indexes {
                let vertex = p.vertices.get_mut(index as usize).ok_or("Invalid 3D polyline vertex.")?;
                vertex.position = vertex.position + native(delta);
            }
        }
        EntityType::MLine(m) => {
            for &index in &binding.indexes {
                let vertex = m.vertices.get_mut(index as usize).ok_or("Invalid multiline vertex.")?;
                vertex.position = vertex.position + native(delta);
            }
            if !crate::entities::mline::rebuild_mline_geometry(m) {
                return Err("The Stretch displacement collapses the multiline.");
            }
        }
        EntityType::Face3D(f) => {
            for (i, corner) in [
                &mut f.first_corner, &mut f.second_corner, &mut f.third_corner, &mut f.fourth_corner,
            ].into_iter().enumerate() {
                if binding.indexes.contains(&(i as i32)) {
                    *corner = *corner + native(delta);
                }
            }
        }
        EntityType::MultiLeader(m) => {
            let moves = |i| binding.indexes.contains(&i);
            let mut offset = 0;
            let mut move_content = false;
            for root in &mut m.context.leader_roots {
                let middle = moves(offset);
                let elbow = middle || moves(offset + 1);
                let end = middle || moves(offset + 2);
                let axis = v(root.direction).normalize_or_zero();
                let shift = delta.dot(axis);
                if elbow && end {
                    root.connection_point = root.connection_point + native(delta);
                } else if elbow && root.landing_distance > shift {
                    root.connection_point = root.connection_point + native(axis * shift);
                    root.landing_distance -= shift;
                } else if end && root.landing_distance + shift > 0. {
                    root.landing_distance += shift;
                }
                move_content |= end;
                offset += 3;
                for point in root.lines.iter_mut().flat_map(|line| &mut line.points) {
                    if moves(offset) {
                        *point = *point + native(delta);
                    }
                    offset += 1;
                }
            }
            if move_content {
                let c = &mut m.context;
                c.content_base_point = c.content_base_point + native(delta);
                if m.content_type == document::entities::LeaderContentType::MText {
                    c.text_location = c.text_location + native(delta);
                } else {
                    c.block_content_location = c.block_content_location + native(delta);
                }
            }
        }
        EntityType::Mesh(_) | EntityType::PolygonMesh(_) | EntityType::PolyfaceMesh(_) => {
            use crate::entities::{object::GripApply, traits::Grippable};
            let mesh: &mut dyn Grippable = match e {
                EntityType::Mesh(m) => m,
                EntityType::PolygonMesh(m) => m,
                EntityType::PolyfaceMesh(m) => m,
                _ => unreachable!(),
            };
            for &index in &binding.indexes {
                mesh.apply_grip(index as usize, GripApply::Translate(delta));
            }
        }
        EntityType::RasterImage(image) => {
            // Native image grips run clockwise from the lower left. The last
            // bound corner sizes the image about the opposite, fixed corner.
            let [bl, br, tr, tl] = image.corners().map(v);
            let corners = [bl, tl, tr, br];
            let i = *binding.indexes.last().ok_or("Missing image corner.")? as usize;
            let anchor = corners[(i + 2) % 4];
            let target = *corners.get(i).ok_or("Invalid image corner.")? + delta - anchor;
            let u = br - bl;
            let w = tl - bl;
            let normal = u.cross(w);
            let area = normal.length_squared();
            if !area.is_finite() || area <= 0. {
                return Err("The image has a degenerate frame.");
            }
            let scale = (target.cross(w).dot(normal).abs()
                .max(u.cross(target).dot(normal).abs())) / area;
            if !scale.is_finite() || scale <= 0. {
                return Err("The Stretch displacement collapses the image.");
            }
            image.insertion_point = native(anchor + (bl - anchor) * scale);
            image.u_vector = image.u_vector * scale;
            image.v_vector = image.v_vector * scale;
        }
        EntityType::Helix(h) => {
            use crate::entities::{object::GripApply, traits::Grippable};
            // Change the base radius first. The top grip acts on the resulting taper.
            let axis = v(h.axis_vector).try_normalize().ok_or("Invalid helix axis.")?;
            let radial = delta - axis * delta.dot(axis);
            let grips = h.grips();
            let [_, _, top, end] = grips.as_slice() else {
                return Err("Invalid helix grips.");
            };
            let top_radius = end.world.distance(top.world);
            let height_delta = axis * delta.dot(axis);
            if binding.indexes.contains(&2) && height_delta != DVec3::ZERO {
                h.apply_grip(2, GripApply::Absolute(top.world + height_delta));
            }
            h.radius = top_radius;
            if binding.indexes.contains(&0) {
                let old_radius = v(h.start_point).distance(v(h.axis_base_point));
                let start = v(h.start_point) + radial;
                let change = start.distance(v(h.axis_base_point)) - old_radius;
                h.start_point = native(start);
                h.radius += change;
            }
            if binding.indexes.contains(&1) {
                h.radius += (end.world + radial).distance(top.world) - top_radius;
            }
            crate::entities::helix::normalize_scripted_helix(None, h)
                .map_err(|_| "The Stretch displacement collapses the helix.")?;
        }
        EntityType::Line(l) => {
            for index in &binding.indexes {
                let at = match index {
                    0 => &mut l.start,
                    1 => &mut l.end,
                    _ => return Err("Invalid Stretch line endpoint."),
                };
                *at = *at + native(delta);
            }
        }
        EntityType::LwPolyline(p) => {
            let mut world = crate::entities::curve::lwpolyline_world_xy(p)
                .ok_or("Stretch requires a planar XY lightweight polyline.")?;
            let before = world
                .vertices
                .iter()
                .map(|v| [v.location.x, v.location.y])
                .collect::<Vec<_>>();
            for index in &binding.indexes {
                let v = world
                    .vertices
                    .get_mut(*index as usize)
                    .ok_or("Invalid Stretch polyline vertex.")?;
                v.location.x += delta.x;
                v.location.y += delta.y;
            }
            let after = world
                .vertices
                .iter()
                .map(|v| [v.location.x, v.location.y])
                .collect::<Vec<_>>();
            for (i, v) in world.vertices.iter_mut().enumerate() {
                v.bulge = crate::entities::curve::held_bulge(
                    v.bulge,
                    &before,
                    &after,
                    i,
                    world.is_closed,
                );
            }
            *p = world;
        }
        EntityType::Polyline2D(p) => {
            let before = p
                .vertices
                .iter()
                .map(|v| [v.location.x, v.location.y])
                .collect::<Vec<_>>();
            for &index in &binding.indexes {
                let vertex = p
                    .vertices
                    .get_mut(index as usize)
                    .ok_or("Invalid Stretch polyline vertex.")?;
                vertex.location.x += delta.x;
                vertex.location.y += delta.y;
            }
            let after = p
                .vertices
                .iter()
                .map(|v| [v.location.x, v.location.y])
                .collect::<Vec<_>>();
            let closed = p.is_closed();
            for (index, vertex) in p.vertices.iter_mut().enumerate() {
                vertex.bulge = crate::entities::curve::held_bulge(
                    vertex.bulge,
                    &before,
                    &after,
                    index,
                    closed,
                );
            }
        }
        EntityType::Hatch(hatch) => {
            let delta = hatch_stretch_axes(hatch)?.transpose() * native(delta);
            let delta = Vector2::new(delta.x, delta.y);
            let mut offset = 0i32;
            for path in &mut hatch.paths {
                if let [BoundaryEdge::Polyline(poly)] = path.edges.as_mut_slice() {
                    for (i, vertex) in poly.vertices.iter_mut().enumerate() {
                        if binding.indexes.contains(&(offset + i as i32)) {
                            vertex.x += delta.x;
                            vertex.y += delta.y;
                        }
                    }
                    offset += poly.vertices.len() as i32;
                    continue;
                }
                // A full circle or ellipse contributes its center as one grip.
                let center = match path.edges.as_mut_slice() {
                    [BoundaryEdge::CircularArc(arc)] => Some(&mut arc.center),
                    [BoundaryEdge::EllipticArc(arc)] => Some(&mut arc.center),
                    _ => None,
                };
                if let Some(center) = center {
                    if binding.indexes.contains(&offset) {
                        *center = *center + delta;
                    }
                    offset += 1;
                    continue;
                }
                let count = path.edges.len() as i32;
                for (index, edge) in path.edges.iter_mut().enumerate() {
                    let BoundaryEdge::Line(line) = edge else {
                        unreachable!("validated hatch boundaries");
                    };
                    if binding.indexes.contains(&(offset + index as i32)) {
                        line.start = line.start + delta;
                    }
                    if binding.indexes.contains(&(offset + ((index + 1) % count as usize) as i32))
                    {
                        line.end = line.end + delta;
                    }
                }
                offset += count;
            }
        }
        EntityType::Solid(s) => {
            let triangle = s.is_triangle();
            let last_corner_moves = binding.indexes.contains(&2) || binding.indexes.contains(&3);
            for (index, corner) in [
                &mut s.first_corner,
                &mut s.second_corner,
                &mut s.third_corner,
                &mut s.fourth_corner,
            ]
            .into_iter()
            .enumerate()
            {
                if binding.indexes.contains(&(index as i32))
                    || (triangle && index >= 2 && last_corner_moves)
                {
                    *corner = *corner + native(delta);
                }
            }
        }
        EntityType::Dimension(d) => {
            let moves = |i: i32| binding.indexes.contains(&i);
            let (p1, p2, def, rotation) = match &mut **d {
                document::entities::Dimension::Linear(d) => (
                    &mut d.first_point,
                    &mut d.second_point,
                    &mut d.definition_point,
                    Some(d.rotation),
                ),
                document::entities::Dimension::Aligned(d) => {
                    (&mut d.first_point, &mut d.second_point, &mut d.definition_point, None)
                }
                Dimension::Arc(arc) => {
                    move_points(&mut [
                        &mut arc.first_extension_point, &mut arc.second_extension_point,
                        &mut arc.definition_point, &mut arc.base.text_middle_point,
                    ], &binding.indexes, delta);
                    arc.base.definition_point = arc.definition_point;
                    arc.base.actual_measurement = arc.measurement();
                    return Ok(());
                }
                Dimension::Radius(r) => {
                    let center = v(r.angle_vertex);
                    let rim = v(r.definition_point);
                    let next = if moves(0) { center + delta } else { center };
                    let tip = if moves(1) { rim + delta } else { rim };
                    let direction = (tip - next).try_normalize()
                        .ok_or("The Stretch displacement collapses the radial dimension.")?;
                    r.angle_vertex = native(next);
                    r.definition_point = native(next + direction * center.distance(rim));
                    r.base.definition_point = r.definition_point;
                    if moves(2) || (moves(0) && moves(1)) {
                        r.base.text_middle_point = r.base.text_middle_point + native(delta);
                    }
                    r.base.actual_measurement = r.measurement();
                    return Ok(());
                }
                Dimension::Diameter(r) => {
                    if moves(0) && moves(1) {
                        r.angle_vertex = r.angle_vertex + native(delta);
                        r.definition_point = r.definition_point + native(delta);
                    } else if moves(0) || moves(1) {
                        let center = v(r.center());
                        let radial = v(r.angle_vertex) - center;
                        let target = if moves(0) { radial + delta } else { radial - delta };
                        let axis = target.try_normalize()
                            .ok_or("The Stretch displacement collapses the diameter dimension.")?;
                        r.angle_vertex = native(center + axis * radial.length());
                        r.definition_point = native(center - axis * radial.length());
                    }
                    r.base.definition_point = r.definition_point;
                    if moves(2) || (moves(0) && moves(1)) {
                        r.base.text_middle_point = r.base.text_middle_point + native(delta);
                    }
                    r.base.actual_measurement = r.measurement();
                    return Ok(());
                }
                Dimension::Angular3Pt(d) => {
                    move_points(&mut [
                        &mut d.first_point, &mut d.second_point, &mut d.angle_vertex,
                        &mut d.definition_point, &mut d.base.text_middle_point,
                    ], &binding.indexes, delta);
                    d.base.definition_point = d.definition_point;
                    d.base.actual_measurement = d.measurement_radians();
                    return Ok(());
                }
                Dimension::Angular2Ln(d) => {
                    move_points(&mut [
                        &mut d.first_point, &mut d.second_point, &mut d.angle_vertex,
                        &mut d.definition_point, &mut d.dimension_arc, &mut d.base.text_middle_point,
                    ], &binding.indexes, delta);
                    d.base.definition_point = d.definition_point;
                    d.base.actual_measurement = d.measurement_radians();
                    return Ok(());
                }
                Dimension::Ordinate(d) => {
                    move_points(&mut [
                        &mut d.feature_location, &mut d.leader_endpoint, &mut d.definition_point,
                        &mut d.base.text_middle_point,
                    ], &binding.indexes, delta);
                    d.base.definition_point = d.definition_point;
                    d.base.actual_measurement = d.measurement();
                    return Ok(());
                }
                Dimension::LargeRadial(r) => {
                    if moves(0) && moves(2) && moves(3) {
                        r.definition_point = r.definition_point + native(delta);
                        r.chord_point = r.chord_point + native(delta);
                        r.override_center = r.override_center + native(delta);
                        r.jog_point = r.jog_point + native(delta);
                        r.base.text_middle_point = r.base.text_middle_point + native(delta);
                    } else {
                        if moves(1) {
                            r.override_center = r.override_center + native(delta);
                        }
                        if moves(2) {
                            r.jog_point = r.jog_point + native(delta);
                        }
                        if moves(0) {
                            let axis = (v(r.override_center) - v(r.definition_point)).normalize_or_zero();
                            r.chord_point = native(v(r.definition_point) + axis * r.measurement());
                        }
                    }
                    r.base.definition_point = r.definition_point;
                    r.base.actual_measurement = r.measurement();
                    return Ok(());
                }
            };
            for (point, moved) in [(&mut *p1, moves(0)), (&mut *p2, moves(1))] {
                if moved {
                    *point = *point + native(delta);
                }
            }
            let u = match rotation {
                Some(r) => DVec3::new(r.cos(), r.sin(), 0.0),
                None => (v(*p2) - v(*p1)).normalize_or_zero(),
            };
            // A moved end shifts the dimension line across itself; the
            // definition point stays where the line meets extension line 2.
            let across = if moves(2) || moves(3) {
                delta - u * delta.dot(u)
            } else {
                DVec3::ZERO
            };
            let line = v(*def) + across;
            *def = native(line + u * (v(*p2) - line).dot(u));
            if moves(4) {
                let base = d.base_mut();
                base.text_middle_point = base.text_middle_point + native(delta);
            }
            d.base_mut().actual_measurement = d.stored_measurement();
        }
        EntityType::Spline(s) => {
            use crate::entities::{object::GripApply, traits::Grippable};
            for &index in &binding.indexes {
                s.apply_grip(index as usize, GripApply::Translate(delta));
            }
        }
        EntityType::Wipeout(_) => {
            let points = control_points(e)?;
            let bound = binding
                .indexes
                .iter()
                .filter_map(|i| points.get(*i as usize).copied())
                .collect::<Vec<_>>();
            let in_win = |x: f64, y: f64| {
                bound
                    .iter()
                    .any(|p| (p.x - x).abs() <= 1e-9 && (p.y - y).abs() <= 1e-9)
            };
            if let EntityType::Wipeout(w) = e {
                crate::entities::raster_image::stretch_wipeout(w, &in_win, delta);
            }
        }
        _ => return Err("Unsupported Stretch target."),
    }
    Ok(())
}

/// Where a Polar Stretch finds the parameter's other grip.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PolarPartner {
    /// No action on the other grip: the selection follows it.
    Follows,
    /// An action on the other grip runs later: this one keeps it where it was.
    Stays,
    /// An action on the other grip ran first and has already moved it.
    Moved,
}

/// The bound key point is driven; the opposite endpoint anchors the action.
pub fn apply_polar_frame(
    entity: &mut EntityType,
    action: &BlockPolarStretchAction,
    old_base: DVec3,
    old_end: DVec3,
    new_base: DVec3,
    new_end: DVec3,
    partner: PolarPartner,
) -> Result<(), &'static str> {
    let (pivot, old_tip, new_pivot, new_tip) = match polar_key_point(action)? {
        XyKeyPoint::End => (old_base, old_end, new_base, new_end),
        XyKeyPoint::Base => (old_end, old_base, new_end, new_base),
        _ => unreachable!(),
    };
    // The action reads only its own key point's delta: dragging the other
    // grip of the parameter leaves it alone. Applying it anyway turned the
    // selection a second time when both grips carry an action (#3570).
    if old_tip == new_tip {
        return Ok(());
    }
    match partner {
        PolarPartner::Follows => {
            apply_polar(entity, action, pivot, old_tip, pivot + (new_tip - new_pivot))?;
            crate::entities::dispatch::apply_transform(
                entity,
                &crate::entities::transform::EntityTransform::Translate(new_pivot - pivot),
            );
        }
        // With both grips moved, the two actions share the frame change as
        // two drags would: the first turns about the other grip's old place,
        // the second about its new one (was: each turned the whole change,
        // and the second turned the selection a second time).
        PolarPartner::Stays => apply_polar(entity, action, pivot, old_tip, new_tip)?,
        PolarPartner::Moved => apply_polar(entity, action, new_pivot, old_tip, new_tip)?,
    }
    Ok(())
}

/// Where a Polar Stretch carries a parameter point (the block's base point,
/// or the base of a parameter its selection holds): turned with the
/// selection, and stretched too when the action binds the parameter's node
/// with that point (the point lies inside the stretch frame).
#[allow(clippy::too_many_arguments)]
pub fn polar_point(
    action: &BlockPolarStretchAction,
    node: i32,
    point: DVec3,
    old_base: DVec3,
    old_end: DVec3,
    new_base: DVec3,
    new_end: DVec3,
    partner: PolarPartner,
) -> Result<DVec3, &'static str> {
    // A stand-in POINT, so the base point goes through the same frame logic
    // as the geometry the action carries.
    let handle = Handle::new(u64::MAX);
    let mut entity = EntityType::Point(document::entities::Point::at(native(point)));
    entity.common_mut().handle = handle;
    let mut action = action.clone();
    action.handles.clear();
    action.bindings = action
        .codes
        .iter()
        .any(|code| code.code == node && code.indexes.contains(&0))
        .then(|| BlockStretchHandle {
            handle,
            indexes: vec![0],
        })
        .into_iter()
        .collect();
    apply_polar_frame(&mut entity, &action, old_base, old_end, new_base, new_end, partner)?;
    Ok(control_points(&entity)?[0])
}

/// Rotate the selection first, then extend frozen vertices along the updated
/// polar direction. Explicit rotate-only targets retain their original size.
pub fn apply_polar(
    e: &mut EntityType,
    action: &BlockPolarStretchAction,
    base: DVec3,
    old_end: DVec3,
    new_end: DVec3,
) -> Result<(), &'static str> {
    let (old_vec, new_vec) = (old_end - base, new_end - base);
    let (old_length, new_length) = (old_vec.length(), new_vec.length());
    if !old_length.is_finite()
        || !new_length.is_finite()
        || old_length <= 1e-9
        || new_length <= 1e-9
    {
        return Err("The Polar parameter needs a nonzero distance.");
    }
    if old_end == new_end {
        return Ok(());
    }
    let angle = old_vec.cross(new_vec).z.atan2(old_vec.dot(new_vec));
    if angle != 0. {
        crate::entities::dispatch::apply_transform(
            e,
            &crate::entities::transform::EntityTransform::Rotate {
                center: base,
                axis: DVec3::Z,
                angle_rad: angle,
            },
        );
    }
    if action.handles.contains(&e.common().handle) {
        return Ok(());
    }
    let delta = options::displacement(
        &BlockActionOffsets {
            distance_multiplier: action.distance_multiplier,
            angle_offset: action.angle_offset,
            flags: 0,
        },
        new_vec / new_length * (new_length - old_length),
    )?;
    let stretch = BlockStretchAction {
        handles: action.bindings.clone(),
        ..Default::default()
    };
    apply(e, &stretch, delta)
}

pub fn outline(points: &[Vector2], z: f64) -> Vec<Vector3> {
    let points = if points.len() == 2 {
        let (a, b) = (points[0], points[1]);
        vec![a, Vector2::new(b.x, a.y), b, Vector2::new(a.x, b.y)]
    } else {
        points.to_vec()
    };
    points
        .into_iter()
        .map(|p| Vector3::new(p.x, p.y, z))
        .collect()
}
