//! An entity's geometry as a kernel curve.
//!
//! One converter, so that what is drawn, what is snapped to and what is
//! trimmed all read the same definition. Before this each of those grew its
//! own per-type match, and the three drifted: an arc's tessellation, its snap
//! points and its trim parameters were computed by different code from the
//! same fields.
//!
//! # The plane
//!
//! A [`Curve`] is two-dimensional; a drawing's curve lives on a plane in
//! space. The two together are a [`PlanarCurve`], and the plane comes from
//! the entity's **OCS** — its extrusion normal, run through the DXF
//! arbitrary-axis algorithm in [`ocs_axes`]. Not from the UCS: the UCS is the
//! working plane a user drew in, and an entity does not remember it. Draw a
//! circle in a UCS turned 30° about Z and the stored normal is still +Z, so
//! the frame this builds is the world one — which is exactly right, because
//! that is where the circle's stored coordinates are read.
//!
//! Entities that store WCS coordinates rather than OCS ones (LINE, ELLIPSE,
//! SPLINE, RAY, XLINE) still get a plane, derived from the geometry itself.
//! Where they turn out not to be planar at all, the answer is `None` rather
//! than a silent projection onto XY, which would move the geometry.
//!
//! # What is deliberately absent
//!
//! Text, hatch, dimensions, meshes, solids, images and blocks are not
//! curves. They keep their own paths and this returns `None` for them, which
//! is what lets a caller ask about any entity without checking first.

use document::entities::{
    Arc as ArcEnt, Circle as CircleEnt, Ellipse as EllipseEnt, LwPolyline as LwPolylineEnt,
    polyline::PolylineFlags, Polyline2D, Spline as SplineEnt,
};
use document::types::Vector3;
use document::EntityType;
use ocs_geom::geom2d::{
    characteristic_points, Arc, Circle, Curve, Ellipse, EllipseArc, Line, Polyline, PolylineVertex,
    Ray, SnapKind, Transform, XLine,
};
use ocs_geom::space::{are_coplanar, coplanarity_tolerance, PlanarCurve, Plane, Vec3};

use crate::entities::spline::spline_to_nurbs_on;
use crate::display::wire_model::SnapHint;
use crate::entities::transform::ocs_axes;
use glam::DVec3;

/// The codec's vector as the array the kernel speaks in. The two have no
/// conversion between them by design — neither crate knows the other — so the
/// bridge is here, once.
fn xyz(v: Vector3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn vector3(v: Vec3) -> Vector3 {
    Vector3::new(v.x, v.y, v.z)
}

pub fn point_along(origin: Vector3, direction: Vector3, parameter: f64) -> Vector3 {
    vector3(Vec3::from(xyz(origin)) + Vec3::from(xyz(direction)) * parameter)
}

pub fn unit_direction(from: Vector3, through: Vector3) -> Option<Vector3> {
    unit_vector3(Vec3::from(xyz(through)) - Vec3::from(xyz(from)))
}

pub fn unit_vector(vector: Vector3) -> Option<Vector3> {
    unit_vector3(Vec3::from(xyz(vector)))
}

fn unit_vector3(vector: Vec3) -> Option<Vector3> {
    let unit = vector.normalize()?;
    (unit.x.is_finite() && unit.y.is_finite() && unit.z.is_finite()).then(|| vector3(unit))
}

/// How far a point may sit off a candidate plane and still be taken to lie on
/// it.
///
/// Relative to the geometry's own size rather than absolute: a spline drawn
/// at survey coordinates carries several orders more rounding in its stored
/// values than one drawn near the origin, and a fixed floor would reject the
/// first or accept anything for the second.
const PLANARITY_TOLERANCE: f64 = 1e-9;

/// The entity's geometry as a curve on the plane it lives on.
///
/// `None` for entities that are not curves, and for the ones that are but
/// whose points do not lie on a plane — a 3D polyline, a spline through
/// points in space.
pub fn entity_curve(entity: &EntityType) -> Option<PlanarCurve> {
    match entity {
        EntityType::Line(line) => straight_curve(line.start, line.end, Straight::Segment),
        EntityType::Ray(ray) => straight_curve(
            ray.base_point,
            ray.base_point + ray.direction,
            Straight::Ray,
        ),
        EntityType::XLine(line) => straight_curve(
            line.base_point,
            line.base_point + line.direction,
            Straight::Infinite,
        ),
        EntityType::Circle(circle) => Some(circle_curve(circle)),
        EntityType::Arc(arc) => Some(arc_curve(arc)),
        EntityType::Ellipse(ellipse) => ellipse_curve(ellipse),
        EntityType::LwPolyline(polyline) => lwpolyline_curve(polyline),
        EntityType::Polyline2D(polyline) => polyline2d_curve(polyline),
        EntityType::Spline(spline) => spline_curve(spline),
        _ => None,
    }
}

/// Exact spatial source geometry for commands that traverse nonplanar curves.
/// Curve construction and arc-length calculations remain in the kernel.
pub fn entity_spatial_measurement(entity: &EntityType) -> Option<ocs_geom::space::ArcLengthCurve3> {
    use ocs_geom::space::{ArcLengthCurve3, NurbsCurve3};
    let curve = match entity {
        EntityType::Polyline3D(polyline) => {
            if polyline.flags.spline_fit {
                use document::entities::polyline3d::SmoothSurfaceType;
                let degree = match polyline.smooth_type {
                    SmoothSurfaceType::QuadraticBSpline => 2,
                    SmoothSurfaceType::CubicBSpline | SmoothSurfaceType::Bezier => 3,
                    SmoothSurfaceType::None => return None,
                };
                let controls: Vec<_> = crate::entities::polyline::polyline3d_controls(polyline)
                    .into_iter()
                    .map(|vertex| xyz(vertex.position))
                    .collect();
                let curve =
                    NurbsCurve3::from_control_polygon(degree, &controls, polyline.is_closed())?;
                return ArcLengthCurve3::from_nurbs(curve);
            }
            let points: Vec<_> = polyline
                .vertices
                .iter()
                .map(|vertex| [vertex.position.x, vertex.position.y, vertex.position.z])
                .collect();
            return ArcLengthCurve3::from_polyline(&points, polyline.is_closed());
        }
        EntityType::Spline(spline) => {
            if crate::entities::spline::uses_fit_method(spline) {
                crate::entities::spline::fit_nurbs3(spline)?
            } else {
                let controls: Vec<_> = spline.control_points.iter().copied().map(xyz).collect();
                let weights = if spline.weights.is_empty() {
                    vec![1.0; controls.len()]
                } else {
                    spline.weights.clone()
                };
                NurbsCurve3::new_strict(
                    spline.degree as usize,
                    controls,
                    spline.knots.clone(),
                    weights,
                )?
                .with_periodicity(spline.flags.periodic)
            }
        }
        _ => return None,
    };
    ArcLengthCurve3::from_nurbs(curve)
}

/// The plane an OCS-stored entity's coordinates are read in.
///
/// `elevation` is the entity's third stored coordinate — the distance along
/// the normal its plane sits at — so the plane's origin is where a stored
/// `(0, 0)` actually lands.
///
/// The axes come from [`ocs_axes`] rather than being derived here. That
/// algorithm is a DXF storage convention with its own history of getting the
/// degenerate cases wrong, and having it in one place is what keeps the
/// second copy from drifting.
pub fn ocs_plane(normal: Vector3, elevation: f64) -> Plane {
    let normal = normalized(normal);
    if is_default_normal(normal) {
        // The overwhelming majority. Named rather than left to the general
        // path so the axes come out bit-exact, which is what lets consumers
        // take the world-XY shortcut.
        return Plane::from_axes([0.0, 0.0, elevation], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
    }
    let (x_axis, y_axis) = ocs_axes((normal.x, normal.y, normal.z));
    Plane::from_axes(
        (Vec3::from(xyz(normal)) * elevation).to_array(),
        [x_axis.0, x_axis.1, x_axis.2],
        [y_axis.0, y_axis.1, y_axis.2],
    )
}

/// Which of the three straight kinds a pair of points describes.
enum Straight {
    Segment,
    Ray,
    Infinite,
}

/// A LINE, RAY or XLINE, which store world coordinates and may run anywhere.
///
/// A straight curve lies in infinitely many planes, so any of them gives the
/// same points back. The one picked is the world XY plane when the geometry
/// is level, because that is the frame everything else in a drawing shares
/// and a caller that wants to intersect two curves needs them in one frame.
/// Otherwise it is the upright plane through the line, which is the only
/// choice that does not depend on an arbitrary rotation.
fn straight_curve(from: Vector3, to: Vector3, kind: Straight) -> Option<PlanarCurve> {
    let along = Vec3::from(xyz(to)) - Vec3::from(xyz(from));
    if along.length_squared() <= 0.0 {
        return None;
    }
    let plane = if (to.z - from.z).abs() <= PLANARITY_TOLERANCE * scale_of(&[from, to]) {
        Plane::from_axes([0.0, 0.0, from.z], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0])
    } else {
        // The upright plane through the line: its normal is horizontal, and
        // perpendicular to the line. A line that is itself vertical has no
        // such normal, and any plane containing it will do — XZ is taken.
        let normal = along.cross(Vec3::Z).normalize().unwrap_or(Vec3::Y);
        Plane::orthonormal(xyz(from), along.to_array(), normal.to_array())?
    };
    let start = plane.project(xyz(from))?;
    let end = plane.project(xyz(to))?;
    let direction = [end[0] - start[0], end[1] - start[1]];
    Some(PlanarCurve::new(
        plane,
        match kind {
            Straight::Segment => Curve::Line(Line { start, end }),
            Straight::Ray => Curve::Ray(Ray {
                origin: start,
                direction,
            }),
            Straight::Infinite => Curve::XLine(XLine {
                base: start,
                direction,
            }),
        },
    ))
}

pub fn circle_curve(circle: &CircleEnt) -> PlanarCurve {
    PlanarCurve::new(
        ocs_plane(circle.normal, circle.center.z),
        Curve::Circle(Circle {
            centre: [circle.center.x, circle.center.y],
            radius: circle.radius,
        }),
    )
}

pub fn arc_curve(arc: &ArcEnt) -> PlanarCurve {
    PlanarCurve::new(
        ocs_plane(arc.normal, arc.center.z),
        Curve::Arc(Arc {
            centre: [arc.center.x, arc.center.y],
            radius: arc.radius,
            start_angle: arc.start_angle,
            end_angle: arc.end_angle,
        }),
    )
}

/// An ELLIPSE, whose centre and major axis are stored in world coordinates
/// even though the shape is planar.
///
/// The plane is still the entity's OCS one, so an ellipse and a circle with
/// the same normal end up in the same frame and can be intersected without
/// re-expressing either. Getting there means projecting the two stored
/// vectors rather than reading them off, which is where the major axis picks
/// up its direction *and* its length.
pub fn ellipse_curve(ellipse: &EllipseEnt) -> Option<PlanarCurve> {
    let normal = normalized(ellipse.normal);
    let elevation = Vec3::from(xyz(ellipse.center)).dot(Vec3::from(xyz(normal)));
    let plane = ocs_plane(normal, elevation);
    let centre = plane.project(xyz(ellipse.center))?;
    let major = plane.project_vector(xyz(ellipse.major_axis))?;
    let major_radius = (major[0] * major[0] + major[1] * major[1]).sqrt();
    if major_radius <= 0.0 {
        return None;
    }
    Some(PlanarCurve::new(
        plane,
        Curve::Ellipse(EllipseArc {
            ellipse: Ellipse {
                centre,
                major_radius,
                minor_radius: major_radius * ellipse.minor_axis_ratio,
                major_axis: [major[0] / major_radius, major[1] / major_radius],
            },
            start_parameter: ellipse.start_parameter,
            end_parameter: ellipse.end_parameter,
        }),
    ))
}

pub fn lwpolyline_curve(polyline: &LwPolylineEnt) -> Option<PlanarCurve> {
    let vertices: Vec<PolylineVertex> = polyline
        .vertices
        .iter()
        .map(|v| PolylineVertex {
            position: [v.location.x, v.location.y],
            bulge: v.bulge,
        })
        .collect();
    (vertices.len() >= 2).then(|| {
        PlanarCurve::new(
            ocs_plane(polyline.normal, polyline.elevation),
            Curve::Polyline(Polyline {
                vertices,
                closed: polyline.is_closed,
            }),
        )
    })
}

/// A heavy 2D POLYLINE. Its vertices carry a Z, but the entity's own
/// `elevation` is what defines the plane; the two agree in a well-formed
/// drawing and the entity field is the one the writer round-trips.
pub fn polyline2d_curve(polyline: &Polyline2D) -> Option<PlanarCurve> {
    // A spline-fit polyline is the curve through its samples; the frame
    // vertices that control them are not on it.
    let drawn = crate::entities::polyline::drawn_vertices2d(polyline);
    let vertices: Vec<PolylineVertex> = drawn
        .as_deref()
        .unwrap_or(&polyline.vertices)
        .iter()
        .map(|v| PolylineVertex {
            position: [v.location.x, v.location.y],
            bulge: v.bulge,
        })
        .collect();
    (vertices.len() >= 2).then(|| {
        PlanarCurve::new(
            ocs_plane(polyline.normal, polyline.elevation),
            Curve::Polyline(Polyline {
                vertices,
                closed: polyline.flags.is_closed(),
            }),
        )
    })
}

/// A SPLINE, whose control and fit points are world coordinates that need not
/// lie on any plane.
///
/// The `planar` flag is not trusted on its own — it is routinely wrong in
/// files written by other software — so the points are checked against the
/// plane the normal describes. A spline that genuinely wanders in space gets
/// `None`, which is honest: flattening it to XY would move it.
pub fn spline_curve(spline: &SplineEnt) -> Option<PlanarCurve> {
    let fit_method = crate::entities::spline::uses_fit_method(spline);
    let source = if fit_method {
        &spline.fit_points
    } else {
        &spline.control_points
    };
    let points: Vec<Vector3> = source.to_vec();
    let first = points.first()?;
    if !spline_is_planar(spline) {
        return None;
    }
    let point_arrays: Vec<[f64; 3]> = points.iter().copied().map(xyz).collect();
    let tolerance = coplanarity_tolerance(&point_arrays);
    let holding = |normal: Vector3| {
        let elevation = Vec3::from(xyz(*first)).dot(Vec3::from(xyz(normal)));
        let plane = ocs_plane(normal, elevation);
        point_arrays
            .iter()
            .all(|p| plane.contains(*p, tolerance))
            .then_some(plane)
    };
    // A DWG spline has no normal of its own: one that stands upright reads
    // with the default, so its plane is the one its points span.
    let plane = holding(normalized(spline.normal)).or_else(|| {
        let [x, y, z] = ocs_geom::space::spanned_normal(&point_arrays)?;
        holding(Vector3::new(x, y, z))
    })?;
    if fit_method && !spline.flags.periodic {
        let plane_normal = Vec3::from(plane.normal()?);
        for tangent in [spline.begin_tangent, spline.end_tangent] {
            let tangent = Vec3::from(xyz(tangent));
            if tangent.length_squared() > 1e-18
                && tangent.dot(plane_normal).abs() > PLANARITY_TOLERANCE * tangent.length().max(1.0)
            {
                return None;
            }
        }
    }
    Some(PlanarCurve::new(
        plane,
        Curve::Nurbs(spline_to_nurbs_on(spline, &plane)?),
    ))
}

/// Whether the defining points and active tangents share a plane.
pub fn spline_is_planar(spline: &SplineEnt) -> bool {
    let fit_method = crate::entities::spline::uses_fit_method(spline);
    let points = if fit_method {
        &spline.fit_points
    } else {
        &spline.control_points
    };
    let points: Vec<[f64; 3]> = points.iter().copied().map(xyz).collect();
    let directions: Vec<[f64; 3]> = if fit_method && !spline.flags.periodic {
        vec![xyz(spline.begin_tangent), xyz(spline.end_tangent)]
    } else {
        Vec::new()
    };
    are_coplanar(&points, &directions)
}

/// The entity's curve in world XY coordinates.
///
/// The editing commands — TRIM, EXTEND, FILLET, OFFSET — work in plan view,
/// where every boundary has to be expressed in one shared frame before two of
/// them can be intersected. [`entity_curve`] gives each entity its own plane,
/// which is right for describing the geometry and wrong for comparing two
/// pieces of it; this folds the plane away.
///
/// `None` when the entity is not a planar curve, and when its plane stands
/// edge-on to the view: a circle seen exactly from the side is a line
/// segment, and there is no honest curve to trim against.
///
/// This is also where an extruded entity stops being read wrong. Reading an
/// arc's `center.x/.y` straight out of the entity treats OCS coordinates as
/// world ones, so an arc carrying the `(0, 0, −1)` normal a MIRROR leaves
/// behind acted as a boundary on the wrong side of the drawing.
pub fn entity_curve_xy(entity: &EntityType) -> Option<Curve> {
    let planar = entity_curve(entity)?;
    let plane = planar.plane;
    if plane.is_xy_aligned() {
        // Already world-aligned, so only the elevation has to be dropped and
        // any origin offset carried over.
        let [x, y, _] = plane.origin;
        return if x == 0.0 && y == 0.0 {
            Some(planar.curve)
        } else {
            planar.curve.transformed(&Transform::translation([x, y]))
        };
    }
    // A plane whose normal has no Z component is edge-on: it projects to a
    // line, and a curve on it has no plan-view shape.
    let normal = plane.normal()?;
    if normal[2].abs() <= 1e-12 {
        return None;
    }
    // Otherwise the drop to XY is affine — each plane axis contributes its own
    // X and Y — so the curve can follow it exactly rather than being sampled.
    planar.curve.transformed(&Transform {
        x_axis: [plane.x_axis[0], plane.x_axis[1]].into(),
        y_axis: [plane.y_axis[0], plane.y_axis[1]].into(),
        origin: [plane.origin[0], plane.origin[1]].into(),
    })
}

/// A heavy 2D polyline as the light one that draws the same: the same
/// vertices, arcs, widths and plane. A fitted one gives the curve it draws,
/// without the frame it was fitted to.
pub fn light_polyline(polyline: &Polyline2D) -> LwPolylineEnt {
    let drawn = crate::entities::polyline::drawn_vertices2d(polyline);
    let or_default = |width: f64, default: f64| if width > 1e-9 { width } else { default };
    let mut light = LwPolylineEnt::new();
    light.common = polyline.common.clone();
    light.vertices = drawn
        .as_deref()
        .unwrap_or(&polyline.vertices)
        .iter()
        .map(|v| {
            let mut vertex = document::entities::LwVertex::from_coords(v.location.x, v.location.y);
            vertex.bulge = v.bulge;
            vertex.start_width = or_default(v.start_width, polyline.start_width);
            vertex.end_width = or_default(v.end_width, polyline.end_width);
            vertex
        })
        .collect();
    light.is_closed = polyline.is_closed();
    light.plinegen = polyline.flags.bits() & PolylineFlags::LINETYPE_CONTINUOUS.bits() != 0;
    light.elevation = polyline.elevation;
    light.thickness = polyline.thickness;
    light.normal = polyline.normal;
    light
}

/// Re-expresses an axis-aligned LWPOLYLINE in world XY coordinates.
pub fn lwpolyline_world_xy(polyline: &LwPolylineEnt) -> Option<LwPolylineEnt> {
    let normal = normalized(polyline.normal);
    if normal.x.abs() > 1e-12 || normal.y.abs() > 1e-12 || normal.z.abs() <= 1e-12 {
        return None;
    }
    let Curve::Polyline(curve) = entity_curve_xy(&EntityType::LwPolyline(polyline.clone()))? else {
        return None;
    };
    if curve.vertices.len() != polyline.vertices.len() {
        return None;
    }

    let mut world = polyline.clone();
    for (vertex, kernel) in world.vertices.iter_mut().zip(curve.vertices) {
        vertex.location.x = kernel.position[0];
        vertex.location.y = kernel.position[1];
        vertex.bulge = kernel.bulge;
    }
    world.elevation = ocs_plane(polyline.normal, polyline.elevation).origin[2];
    world.thickness *= normal.z;
    world.normal = Vector3::new(0.0, 0.0, 1.0);
    Some(world)
}

/// A circle, arc or ellipse whose plane faces straight down (left by
/// mirroring, and common in imported drawings), read as the same curve facing
/// up; `None` for any other. Plan-view code reads a centre, the angles and an
/// ellipse's parameters as XY values, which holds only for a +Z normal. The
/// curve, its height and the way its thickness goes stay as they are.
fn curve_facing_up(entity: &EntityType) -> Option<EntityType> {
    use std::f64::consts::{PI, TAU};
    let down = |normal: &Vector3| normal.z < 0.0 && normal.x.hypot(normal.y) < 1e-6;
    let up = Vector3::new(0.0, 0.0, 1.0);
    // The own axes of a -Z normal: X = -world X, Y = world Y.
    let turned = |center: &Vector3| Vector3::new(-center.x, center.y, -center.z);
    match entity {
        EntityType::Circle(circle) if down(&circle.normal) => {
            let mut circle = circle.clone();
            circle.center = turned(&circle.center);
            circle.thickness = -circle.thickness;
            circle.normal = up;
            Some(EntityType::Circle(circle))
        }
        EntityType::Arc(arc) if down(&arc.normal) => {
            let mut arc = arc.clone();
            let (start, end) = (arc.start_angle, arc.end_angle);
            arc.center = turned(&arc.center);
            arc.thickness = -arc.thickness;
            arc.start_angle = (PI - end).rem_euclid(TAU);
            arc.end_angle = (PI - start).rem_euclid(TAU);
            arc.normal = up;
            Some(EntityType::Arc(arc))
        }
        // An ellipse holds its centre and major axis in world values; only the
        // way round changes.
        EntityType::Ellipse(ellipse) if down(&ellipse.normal) => {
            let mut ellipse = ellipse.clone();
            let (start, end) = (ellipse.start_parameter, ellipse.end_parameter);
            if (end - start).abs() < TAU - 1e-9 {
                ellipse.start_parameter = (-end).rem_euclid(TAU);
                ellipse.end_parameter = (-start).rem_euclid(TAU);
            }
            ellipse.normal = up;
            Some(EntityType::Ellipse(ellipse))
        }
        _ => None,
    }
}

/// An entity as plan-view code reads it: an LWPOLYLINE in world XY, a circle,
/// arc or ellipse facing up. Other types pass through unchanged.
pub fn entity_with_lwpolyline_world_xy(entity: &EntityType) -> EntityType {
    match entity {
        EntityType::LwPolyline(polyline) => lwpolyline_world_xy(polyline)
            .map(EntityType::LwPolyline)
            .unwrap_or_else(|| entity.clone()),
        _ => curve_facing_up(entity).unwrap_or_else(|| entity.clone()),
    }
}

/// Owned counterpart to [`entity_with_lwpolyline_world_xy`].
///
/// Modify commands already own their entity list. Keep the other entities
/// in place instead of cloning the entire drawing a second time while
/// normalizing the small subset that needs it.
pub fn entity_with_lwpolyline_world_xy_owned(entity: EntityType) -> EntityType {
    match entity {
        EntityType::LwPolyline(polyline) => lwpolyline_world_xy(&polyline)
            .map(EntityType::LwPolyline)
            .unwrap_or(EntityType::LwPolyline(polyline)),
        entity => curve_facing_up(&entity).unwrap_or(entity),
    }
}

thread_local! {
    static FINE_CURVES: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Runs `convert` with curves sampled close to their radius. The
/// zoom-independent wire set leaves circles and arcs coarse because the GPU
/// draws them exactly, but a dashed one is drawn from its points: at 48 per
/// circle a dashed circle of radius 250.5 cut a circle half a unit inside it
/// (#5008).
pub fn with_fine_curves<R>(convert: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            FINE_CURVES.with(|fine| fine.set(self.0));
        }
    }
    let _restore = Restore(FINE_CURVES.with(|fine| fine.replace(true)));
    convert()
}

/// The angle step inside [`with_fine_curves`]: a chord stays within 1e-5
/// of its arc's radius (about 700 points round a circle), else `None`.
pub fn fine_curve_angle() -> Option<f64> {
    FINE_CURVES
        .with(|fine| fine.get())
        .then(|| 2.0 * (1.0 - 1e-5f64).acos())
}

/// World-space wire points sampled by the kernel's angular policy.
pub fn curve_points(curve: &PlanarCurve) -> Vec<[f64; 3]> {
    // An arc wider than the analytical cap is drawn from these points at every
    // zoom, so it takes the step a circle that size gets: 7.5 degrees left a
    // shallow arc of radius 2 km as one straight chord (#4049).
    let radius = match &curve.curve {
        Curve::Arc(arc) => arc.radius,
        Curve::Polyline(polyline) => (0..polyline.vertices.len())
            .filter_map(|index| polyline.segment_arc(index))
            .map(|arc| arc.radius)
            .fold(0.0, f64::max),
        _ => 0.0,
    };
    let angle = if radius > crate::entities::circle::ANALYTIC_MAX_RADIUS && radius.is_finite() {
        std::f64::consts::TAU / 16384.0
    } else {
        ocs_geom::tessellation::DEFAULT_ANGLE
    };
    let angle = fine_curve_angle().map_or(angle, |fine| angle.min(fine));
    curve.tessellate_angle(angle)
}

/// The snap candidates an entity's curve offers, in the two channels the
/// wire model carries them in.
#[derive(Debug, Default, Clone)]
pub struct CurveSnap {
    /// Centres, quadrants and midpoints, in world coordinates.
    pub snap_pts: Vec<(glam::DVec3, SnapHint)>,
    /// The ends of the curve and of each of a chain's segments.
    pub key_vertices: Vec<[f64; 3]>,
}

/// Snap candidates for a caller that already has the curve.
pub fn snap_from(curve: &PlanarCurve) -> CurveSnap {
    // A chain of straight segments is what `key_vertices` means: the snap
    // engine joins consecutive entries and offers the midpoint of each. Only
    // a line or a polyline can promise that, so those two put their ends
    // there and let their midpoints be derived; everything else names its own
    // ends and middle explicitly.
    //
    // The same distinction is why a polyline's arc-segment centres carry
    // their own hint: a wire carrying a `Center` is treated as round
    // elsewhere, which a polyline with one bulge in it is not.
    let chain = matches!(curve.curve, Curve::Line(_) | Curve::Polyline(_));
    let mut out = CurveSnap::default();
    let mut push = |world: [f64; 3], hint: SnapHint| {
        out.snap_pts.push((glam::DVec3::from_array(world), hint));
    };
    for point in characteristic_points(&curve.curve) {
        let world = curve.plane.point_at(point.point);
        match point.kind {
            SnapKind::Endpoint if chain => out.key_vertices.push(world),
            SnapKind::Endpoint => push(world, SnapHint::Endpoint),
            SnapKind::Midpoint if !chain => push(world, SnapHint::Midpoint),
            SnapKind::Centre if !chain => push(world, SnapHint::Center),
            SnapKind::Centre => push(world, SnapHint::ArcCenter),
            SnapKind::Quadrant => push(world, SnapHint::Quadrant),
            _ => {}
        }
    }
    out
}

/// The centres and quadrants of a polyline's arc segments, for a polyline
/// render that names its vertices itself.
pub fn arc_segment_snaps(entity: &EntityType) -> Vec<(glam::DVec3, SnapHint)> {
    entity_curve(entity)
        .map(|curve| {
            snap_from(&curve)
                .snap_pts
                .into_iter()
                .filter(|(_, hint)| matches!(hint, SnapHint::ArcCenter | SnapHint::Quadrant))
                .collect()
        })
        .unwrap_or_default()
}

/// The magnitude the geometry's own coordinates sit at, for scaling a
/// relative tolerance. Floored at one so geometry near the origin does not
/// end up with a tolerance of nothing.
fn scale_of(points: &[Vector3]) -> f64 {
    points
        .iter()
        .map(|p| p.x.abs().max(p.y.abs()).max(p.z.abs()))
        .fold(1.0, f64::max)
}

fn is_default_normal(normal: Vector3) -> bool {
    normal.x == 0.0 && normal.y == 0.0 && normal.z == 1.0
}

/// A unit normal, falling back to +Z for the degenerate vector some files
/// store. Zero would make every axis collapse and put the whole entity at
/// one point.
fn normalized(normal: Vector3) -> Vector3 {
    unit_vector(normal).unwrap_or(Vector3::new(0.0, 0.0, 1.0))
}

/// Apply fixed endpoint membership, shared by ordinary and dynamic Stretch.
pub fn stretch_arc_endpoints(
    arc: &mut document::entities::Arc,
    start_in: bool,
    finish_in: bool,
    delta: DVec3,
) -> bool {
    use document::types::{Matrix3, Vector3};
    let ocs = Matrix3::arbitrary_axis(arc.normal);
    let end = |angle: f64| {
        Vector3::new(
            arc.center.x + arc.radius * angle.cos(),
            arc.center.y + arc.radius * angle.sin(),
            arc.center.z,
        )
    };
    let (start, finish) = (end(arc.start_angle), end(arc.end_angle));
    if !start_in && !finish_in {
        return false;
    }
    let local = ocs.transpose() * Vector3::new(delta.x, delta.y, delta.z);
    if start_in && finish_in {
        arc.center = arc.center + local;
        return true;
    }
    let sweep = (arc.end_angle - arc.start_angle).rem_euclid(std::f64::consts::TAU);
    let shift = |p: Vector3, moved: bool| if moved { p + local } else { p };
    let (a, b) = (shift(start, start_in), shift(finish, finish_in));
    let old_chord = (finish.x - start.x).hypot(finish.y - start.y);
    let new_chord = (b.x - a.x).hypot(b.y - a.y);
    if old_chord <= 1e-12 || new_chord <= 1e-12 {
        return false;
    }
    let bulge = (sweep / 4.0).tan() * old_chord / new_chord;
    // The arc through `a` and `b` with that bulge, counter-clockwise from
    // `a`: its centre sits off the chord's midpoint by the apothem.
    let sweep = 4.0 * bulge.atan();
    let radius = new_chord / (2.0 * (sweep / 2.0).sin());
    let apothem = radius * (sweep / 2.0).cos();
    let (ux, uy) = ((b.x - a.x) / new_chord, (b.y - a.y) / new_chord);
    let centre = Vector3::new(
        (a.x + b.x) / 2.0 - uy * apothem,
        (a.y + b.y) / 2.0 + ux * apothem,
        arc.center.z,
    );
    arc.center = centre;
    arc.radius = radius.abs();
    arc.start_angle = (a.y - centre.y).atan2(a.x - centre.x);
    arc.end_angle = (b.y - centre.y).atan2(b.x - centre.x);
    true
}

/// The bulge of the segment from vertex `k` once its ends moved from
/// `before` to `after`: the arc keeps its height, bulge · chord / 2.
pub fn held_bulge(
    bulge: f64,
    before: &[[f64; 2]],
    after: &[[f64; 2]],
    k: usize,
    closed: bool,
) -> f64 {
    let next = if k + 1 < before.len() {
        k + 1
    } else if closed {
        0
    } else {
        return bulge;
    };
    let chord = |p: &[[f64; 2]]| (p[next][0] - p[k][0]).hypot(p[next][1] - p[k][1]);
    let (old, new) = (chord(before), chord(after));
    if bulge == 0.0 || old <= 1e-12 || new <= 1e-12 {
        bulge
    } else {
        bulge * old / new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::lwpolyline::LwVertex;
    use document::entities::{Line as LineEnt, Ray as RayEnt, XLine as XLineEnt};
    use document::types::Vector2;
    use std::f64::consts::{FRAC_PI_2, PI, TAU};

    fn v3(x: f64, y: f64, z: f64) -> Vector3 {
        Vector3::new(x, y, z)
    }

    /// A curve facing down keeps its place, its extent and the way its
    /// thickness goes when plan-view code reads it facing up.
    #[test]
    fn a_curve_facing_down_reads_as_the_same_curve_facing_up() {
        let down = v3(0.0, 0.0, -1.0);
        let mut circle = CircleEnt::new();
        circle.normal = down;
        circle.center = v3(-3.0, 1.0, -2.0);
        circle.radius = 10.0;
        circle.thickness = 4.0;
        let mut arc = ArcEnt::new();
        arc.normal = down;
        arc.center = v3(-3.0, 1.0, -2.0);
        arc.radius = 10.0;
        arc.thickness = 4.0;
        arc.start_angle = 20f64.to_radians();
        arc.end_angle = 100f64.to_radians();
        let mut ellipse = EllipseEnt::new();
        ellipse.normal = down;
        ellipse.center = v3(2.0, 1.0, 5.0);
        ellipse.major_axis = v3(8.0, 3.0, 0.0);
        ellipse.minor_axis_ratio = 0.4;
        ellipse.start_parameter = 0.5;
        ellipse.end_parameter = 2.0;

        let points = |entity: &EntityType, back: bool| -> Vec<[f64; 3]> {
            let curve = entity_curve(entity).unwrap();
            (0..=20)
                .map(|k| k as f64 / 20.0)
                .map(|t| curve.point_at(if back { 1.0 - t } else { t }))
                .collect()
        };
        for (before, thickness) in [
            (EntityType::Arc(arc), Some(-4.0)),
            (EntityType::Ellipse(Box::new(ellipse)), None),
        ] {
            let after = entity_with_lwpolyline_world_xy(&before);
            // The same curve, run the other way round.
            for (a, b) in points(&before, false).iter().zip(points(&after, true)) {
                for axis in 0..3 {
                    assert!((a[axis] - b[axis]).abs() < 1e-9, "{a:?} {b:?}");
                }
            }
            match after {
                EntityType::Arc(arc) => {
                    assert_eq!((arc.normal.z, Some(arc.thickness)), (1.0, thickness));
                }
                EntityType::Ellipse(ellipse) => assert_eq!(ellipse.normal.z, 1.0),
                other => panic!("{other:?}"),
            }
        }
        let EntityType::Circle(circle) =
            entity_with_lwpolyline_world_xy_owned(EntityType::Circle(circle))
        else {
            panic!("a circle stays a circle");
        };
        assert_eq!((circle.center.x, circle.center.y, circle.center.z), (3.0, 1.0, 2.0));
        assert_eq!((circle.normal.z, circle.thickness), (1.0, -4.0));
    }

    /// Every point the curve reports, against a direct evaluation of the
    /// entity's own fields. The property that matters: the converter must not
    /// move anything.
    fn assert_on(curve: &PlanarCurve, expected: impl Fn(f64) -> [f64; 3]) {
        for i in 0..=8 {
            let t = i as f64 / 8.0;
            let got = curve.point_at(t);
            let want = expected(t);
            for axis in 0..3 {
                assert!(
                    (got[axis] - want[axis]).abs() < 1e-9,
                    "t={t}: {got:?} vs {want:?}"
                );
            }
        }
    }

    #[test]
    fn a_flat_circle_lands_on_the_world_xy_plane() {
        let circle = CircleEnt {
            center: v3(10.0, 20.0, 4.0),
            radius: 3.0,
            normal: v3(0.0, 0.0, 1.0),
            ..Default::default()
        };
        let curve = entity_curve(&EntityType::Circle(circle)).unwrap();
        assert!(curve.plane.is_xy_aligned());
        assert_on(&curve, |t| {
            let a = t * TAU;
            [10.0 + 3.0 * a.cos(), 20.0 + 3.0 * a.sin(), 4.0]
        });
    }

    #[test]
    fn an_extruded_arc_uses_the_arbitrary_axis_frame() {
        // Normal along −Z: the frame flips, and a converter that ignored it
        // would put the arc on the wrong side of the drawing.
        let arc = ArcEnt {
            center: v3(5.0, 0.0, 2.0),
            radius: 1.0,
            start_angle: 0.0,
            end_angle: FRAC_PI_2,
            normal: v3(0.0, 0.0, -1.0),
            ..Default::default()
        };
        let curve = entity_curve(&EntityType::Arc(arc)).unwrap();
        assert!(!curve.plane.is_xy_aligned());
        assert_on(&curve, |t| {
            let a = t * FRAC_PI_2;
            let wcs = crate::entities::transform::ocs_point_to_wcs(
                (5.0 + a.cos(), a.sin(), 2.0),
                (0.0, 0.0, -1.0),
            );
            [wcs.0, wcs.1, wcs.2]
        });
    }

    #[test]
    fn a_level_line_shares_the_world_frame() {
        let line = LineEnt {
            start: v3(1.0, 2.0, 7.0),
            end: v3(4.0, 6.0, 7.0),
            ..Default::default()
        };
        let curve = entity_curve(&EntityType::Line(line)).unwrap();
        assert!(curve.plane.is_xy_aligned(), "{:?}", curve.plane);
        assert_on(&curve, |t| [1.0 + 3.0 * t, 2.0 + 4.0 * t, 7.0]);
    }

    #[test]
    fn a_sloping_line_still_reports_its_own_points() {
        // No XY frame contains it, so the plane is the upright one through
        // the line. The points are what must not change.
        let line = LineEnt {
            start: v3(0.0, 0.0, 0.0),
            end: v3(3.0, 4.0, 12.0),
            ..Default::default()
        };
        let curve = entity_curve(&EntityType::Line(line)).unwrap();
        assert!(!curve.plane.is_xy_aligned());
        assert_on(&curve, |t| [3.0 * t, 4.0 * t, 12.0 * t]);
    }

    #[test]
    fn a_vertical_line_is_not_a_degenerate_case() {
        // `along × Z` is zero here, which is where an unguarded normal would
        // collapse the frame and send every point to the origin.
        let line = LineEnt {
            start: v3(2.0, 3.0, 0.0),
            end: v3(2.0, 3.0, 10.0),
            ..Default::default()
        };
        let curve = entity_curve(&EntityType::Line(line)).unwrap();
        assert_on(&curve, |t| [2.0, 3.0, 10.0 * t]);
    }

    #[test]
    fn a_zero_length_line_has_no_curve() {
        let line = LineEnt {
            start: v3(1.0, 1.0, 1.0),
            end: v3(1.0, 1.0, 1.0),
            ..Default::default()
        };
        assert!(entity_curve(&EntityType::Line(line)).is_none());
    }

    #[test]
    fn an_ellipse_keeps_its_axis_length_and_direction() {
        let mut ellipse = EllipseEnt {
            center: v3(10.0, 5.0, 0.0),
            ..Default::default()
        };
        ellipse.major_axis = v3(0.0, 4.0, 0.0); // up, length 4
        ellipse.minor_axis_ratio = 0.5;
        ellipse.start_parameter = 0.0;
        ellipse.end_parameter = TAU;
        ellipse.normal = v3(0.0, 0.0, 1.0);
        let curve = entity_curve(&EntityType::Ellipse(Box::new(ellipse))).unwrap();
        let Curve::Ellipse(arc) = &curve.curve else {
            panic!("expected an ellipse");
        };
        assert!((arc.ellipse.major_radius - 4.0).abs() < 1e-12);
        assert!((arc.ellipse.minor_radius - 2.0).abs() < 1e-12);
        assert_on(&curve, |t| {
            let a = t * TAU;
            // Major axis points along +Y, so the roles of the two axes swap.
            [10.0 - 2.0 * a.sin(), 5.0 + 4.0 * a.cos(), 0.0]
        });
    }

    #[test]
    fn an_ellipse_on_an_extruded_plane_stays_on_it() {
        let ellipse = EllipseEnt {
            center: v3(0.0, 0.0, 3.0),
            major_axis: v3(2.0, 0.0, 0.0),
            minor_axis_ratio: 0.5,
            start_parameter: 0.0,
            end_parameter: PI,
            normal: v3(0.0, 1.0, 0.0),
            ..Default::default()
        };
        // The centre is off that plane, so the entity is inconsistent and the
        // projection is what decides. What must hold is that the result is a
        // planar curve whose points all sit on the plane it reports.
        let curve = entity_curve(&EntityType::Ellipse(Box::new(ellipse))).unwrap();
        for point in curve.tessellate(20.0) {
            assert!(curve.plane.contains(point, 1e-9), "{point:?}");
        }
    }

    #[test]
    fn a_polyline_carries_its_bulges_and_closure() {
        let polyline = LwPolylineEnt {
            elevation: 2.0,
            is_closed: true,
            normal: v3(0.0, 0.0, 1.0),
            vertices: vec![
                LwVertex::with_bulge(Vector2::new(0.0, 0.0), 1.0),
                LwVertex::from_coords(10.0, 0.0),
            ],
            ..Default::default()
        };
        let curve = entity_curve(&EntityType::LwPolyline(polyline)).unwrap();
        assert!(curve.is_closed());
        // A bulge of 1 is a half circle. Left to right it dips below.
        let points = curve.tessellate(20.0);
        assert!(points.iter().all(|p| (p[2] - 2.0).abs() < 1e-12));
        assert!(
            points.iter().any(|p| p[1] < -4.9),
            "the semicircle should reach y = −5"
        );
    }

    #[test]
    fn a_two_point_minimum_is_enforced() {
        let polyline = LwPolylineEnt {
            vertices: vec![LwVertex::from_coords(0.0, 0.0)],
            ..Default::default()
        };
        assert!(entity_curve(&EntityType::LwPolyline(polyline)).is_none());
    }

    #[test]
    fn a_flat_spline_converts_and_a_spatial_one_does_not() {
        let mut spline = SplineEnt {
            degree: 3,
            fit_points: vec![
                v3(0.0, 0.0, 5.0),
                v3(1.0, 2.0, 5.0),
                v3(3.0, 1.0, 5.0),
                v3(5.0, 4.0, 5.0),
            ],
            normal: v3(0.0, 0.0, 1.0),
            ..Default::default()
        };
        let curve = entity_curve(&EntityType::Spline(Box::new(spline.clone()))).unwrap();
        assert!(curve.plane.is_xy_aligned());
        for point in curve.tessellate(20.0) {
            assert!((point[2] - 5.0).abs() < 1e-9, "{point:?}");
        }

        // One point lifted out of the plane. The `planar` flag still says
        // nothing; the geometry is what is checked.
        spline.fit_points[2].z = 9.0;
        assert!(entity_curve(&EntityType::Spline(Box::new(spline))).is_none());
    }

    #[test]
    fn spatial_polyline_measurement_uses_unflagged_fit_controls() {
        use document::entities::polyline3d::SmoothSurfaceType;
        use document::entities::{Polyline3D, Vertex3DPolyline};

        let mut polyline = Polyline3D::new();
        polyline.flags.spline_fit = true;
        polyline.smooth_type = SmoothSurfaceType::Bezier;
        polyline.vertices = vec![
            Vertex3DPolyline::from_xyz(0.0, 0.0, 0.0),
            Vertex3DPolyline::from_xyz(1.0, 2.0, 1.0),
            Vertex3DPolyline::from_xyz(3.0, 1.0, 3.0),
            Vertex3DPolyline::from_xyz(5.0, 4.0, 2.0),
        ];

        let curve = entity_spatial_measurement(&EntityType::Polyline3D(Box::new(polyline))).unwrap();
        assert!(curve.length().is_finite() && curve.length() > 0.0);
    }

    #[test]
    fn spatial_fit_spline_accepts_unset_tangents_and_closes() {
        let mut spline = SplineEnt {
            degree: 3,
            ..Default::default()
        };
        spline.flags.closed = true;
        spline.fit_points = vec![
            v3(0.0, 0.0, 0.0),
            v3(2.0, 0.0, 1.0),
            v3(2.0, 2.0, 3.0),
            v3(0.0, 2.0, 1.0),
        ];

        let curve = entity_spatial_measurement(&EntityType::Spline(Box::new(spline))).unwrap();
        assert!(curve.is_closed());
        assert!(curve.length().is_finite() && curve.length() > 0.0);
    }

    fn hints(snap: &CurveSnap, want: SnapHint) -> Vec<glam::DVec3> {
        snap.snap_pts
            .iter()
            .filter(|(_, hint)| std::mem::discriminant(hint) == std::mem::discriminant(&want))
            .map(|&(p, _)| p)
            .collect()
    }

    #[test]
    fn an_arc_offers_the_quadrants_its_sweep_covers() {
        let mut arc = ArcEnt {
            center: v3(0.0, 0.0, 0.0),
            radius: 2.0,
            start_angle: 0.0,
            ..Default::default()
        };
        arc.end_angle = PI; // the upper half
        arc.normal = v3(0.0, 0.0, 1.0);
        let snap = snap_from(&entity_curve(&EntityType::Arc(arc)).unwrap());
        let quadrants = hints(&snap, SnapHint::Quadrant);
        // 0° and 90° and 180° are on it; 270° is not.
        assert_eq!(quadrants.len(), 3, "{quadrants:?}");
        assert!(quadrants.iter().all(|q| q.y >= -1e-9));

        assert_eq!(hints(&snap, SnapHint::Center), vec![glam::DVec3::ZERO]);
        assert_eq!(hints(&snap, SnapHint::Midpoint).len(), 1);
        // Ends go through the hint channel, not `key_vertices`: a pair there
        // would also offer the chord's midpoint, which is not on the arc.
        assert_eq!(hints(&snap, SnapHint::Endpoint).len(), 2);
        assert!(snap.key_vertices.is_empty());
    }

    #[test]
    fn a_polyline_puts_its_vertices_in_the_chain_channel() {
        let polyline = LwPolylineEnt {
            normal: v3(0.0, 0.0, 1.0),
            vertices: vec![
                LwVertex::from_coords(0.0, 0.0),
                LwVertex::from_coords(10.0, 0.0),
                LwVertex::from_coords(10.0, 5.0),
            ],
            ..Default::default()
        };
        let snap = snap_from(&entity_curve(&EntityType::LwPolyline(polyline)).unwrap());
        assert_eq!(snap.key_vertices.len(), 3);
        // Midpoints are derived from those by the snap engine, so emitting
        // them here as well would offer every one of them twice.
        assert!(snap.snap_pts.is_empty(), "{:?}", snap.snap_pts);
    }

    #[test]
    fn a_polyline_arc_segment_offers_its_centre_and_quadrants() {
        let mut polyline = LwPolylineEnt {
            normal: v3(0.0, 0.0, 1.0),
            ..Default::default()
        };
        let mut bend = LwVertex::from_coords(0.0, 0.0);
        bend.bulge = 0.9999999999999999;
        polyline.vertices = vec![
            LwVertex::from_coords(-20.0, 0.0),
            bend,
            LwVertex::from_coords(20.0, 0.0),
        ];
        let snaps = arc_segment_snaps(&EntityType::LwPolyline(polyline));
        let at = |hint: SnapHint, x: f64, y: f64| {
            snaps.iter().any(|(p, h)| {
                std::mem::discriminant(h) == std::mem::discriminant(&hint)
                    && (p.x - x).abs() < 1e-9
                    && (p.y - y).abs() < 1e-9
            })
        };
        assert!(at(SnapHint::ArcCenter, 10.0, 0.0), "{snaps:?}");
        assert!(at(SnapHint::Quadrant, 10.0, -10.0), "{snaps:?}");
        assert!(!at(SnapHint::Quadrant, 10.0, 10.0), "{snaps:?}");
    }

    #[test]
    fn a_closed_curve_has_no_ends_to_offer() {
        let circle = CircleEnt {
            radius: 1.0,
            normal: v3(0.0, 0.0, 1.0),
            ..Default::default()
        };
        let snap = snap_from(&entity_curve(&EntityType::Circle(circle)).unwrap());
        assert!(snap.key_vertices.is_empty());
        assert!(hints(&snap, SnapHint::Endpoint).is_empty());
        assert!(hints(&snap, SnapHint::Midpoint).is_empty());
        assert_eq!(hints(&snap, SnapHint::Quadrant).len(), 4);
    }

    #[test]
    fn a_closed_fit_point_spline_comes_back_closed() {
        // The interpolation behind a fit-point spline is a clamped solve and
        // does not model a wrap, so without closing the point list the curve
        // ended somewhere else entirely — and a TRIM against it cut nothing
        // along the seam.
        let mut spline = SplineEnt {
            degree: 3,
            ..Default::default()
        };
        spline.flags.closed = true;
        spline.fit_points = vec![
            v3(0.0, 0.0, 0.0),
            v3(10.0, 0.0, 0.0),
            v3(10.0, 10.0, 0.0),
            v3(0.0, 10.0, 0.0),
        ];
        spline.normal = v3(0.0, 0.0, 1.0);
        let curve = entity_curve(&EntityType::Spline(Box::new(spline))).unwrap();
        let (start, end) = (curve.point_at(0.0), curve.point_at(1.0));
        assert!(
            (start[0] - end[0]).abs() < 1e-9 && (start[1] - end[1]).abs() < 1e-9,
            "{start:?} vs {end:?}"
        );
        assert!(curve.is_closed());
    }

    #[test]
    fn entities_that_are_not_curves_say_so() {
        assert!(entity_curve(&EntityType::Point(Default::default())).is_none());
        assert!(entity_curve(&EntityType::Text(Default::default())).is_none());
        assert!(entity_curve(&EntityType::Hatch(Default::default())).is_none());
        assert!(entity_curve(&EntityType::MText(Default::default())).is_none());
        // A 3D polyline is a curve but not a planar one, so it goes the same
        // way rather than being flattened.
        assert!(entity_curve(&EntityType::Polyline3D(Default::default())).is_none());
    }

    #[test]
    fn a_zero_normal_falls_back_rather_than_collapsing() {
        let circle = CircleEnt {
            center: v3(1.0, 2.0, 0.0),
            radius: 1.0,
            normal: v3(0.0, 0.0, 0.0),
            ..Default::default()
        };
        let curve = entity_curve(&EntityType::Circle(circle)).unwrap();
        assert!(curve.plane.is_xy_aligned());
        assert_eq!(curve.point_at(0.0), [2.0, 2.0, 0.0]);
    }

    #[test]
    fn a_ray_keeps_its_direction_and_a_construction_line_its_extent() {
        let ray = RayEnt {
            base_point: v3(1.0, 1.0, 0.0),
            direction: v3(2.0, 0.0, 0.0),
            ..Default::default()
        };
        let curve = entity_curve(&EntityType::Ray(ray)).unwrap();
        assert_eq!(curve.extent(), ocs_geom::geom2d::Extent::Forward);
        assert_eq!(curve.point_at(1.0), [3.0, 1.0, 0.0]);

        let line = XLineEnt {
            base_point: v3(0.0, 0.0, 0.0),
            direction: v3(0.0, 3.0, 0.0),
            ..Default::default()
        };
        let curve = entity_curve(&EntityType::XLine(line)).unwrap();
        assert_eq!(curve.extent(), ocs_geom::geom2d::Extent::Infinite);
        assert_eq!(curve.point_at(-1.0), [0.0, -3.0, 0.0]);
    }

    /// A spline of a DWG has no normal stored, so an upright flat one reads
    /// with +Z; its plane is the one it lies in.
    #[test]
    fn an_upright_spline_lies_in_its_own_plane() {
        let mut spline = document::entities::Spline::new();
        spline.degree = 3;
        spline.control_points = vec![
            v3(1.0, 5.0, 0.0),
            v3(2.0, 5.0, 4.0),
            v3(4.0, 5.0, -3.0),
            v3(6.0, 5.0, 1.0),
        ];
        spline.knots = vec![0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0];
        let curve = spline_curve(&spline).expect("a flat spline is a planar curve");
        assert!(curve.plane.normal().unwrap()[1].abs() > 0.999);
        for (t, want) in [(0.0, [1.0, 5.0, 0.0]), (1.0, [6.0, 5.0, 1.0])] {
            let got = curve.point_at(t);
            assert!((0..3).all(|k| (got[k] - want[k]).abs() < 1e-9), "{got:?}");
        }
        spline.control_points[1].y = 9.0;
        assert!(spline_curve(&spline).is_none(), "a twisted one has no plane");
    }
}
