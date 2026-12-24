use document::entities::Point;
use document::EntityType;
use ocs_geom::geom2d::{Circle, Curve, Line};
use ocs_geom::space::{curve::bezier_points, PlanarCurve, Plane, Vec3};

use crate::entities::common::{edit_prop as edit, parse_prop, square_grip, PropKind};
use crate::entities::traits::RenderConvertible;
use crate::entities::transform::EntityTransform;
use crate::display::render_entity::{RenderEntity, RenderObject};
use crate::entities::object::{GripApply, GripDef, PropSection};
use crate::display::wire_model::{PointMarker, SnapHint};
use crate::t;

/// Resolve a positive (absolute) PDSIZE to a world size. Relative/zero PDSIZE
/// is handled by [`relative_render`].
pub fn pdsize_world(pdsize: f64) -> f64 {
    if pdsize > 0.0 {
        pdsize
    } else {
        2.0
    }
}

/// Fast path for `PDMODE == 0` and zero-thickness `POINT`s, returning the WCS
/// position without allocating a transient `RenderEntity` / `snap_pts` `Vec`.
pub fn dot_location(pt: &Point, document: &document::Document) -> Option<[f64; 3]> {
    let pdmode = effective_pdmode(pt, document.header.point_display_mode);
    (pdmode == 0 && pt.thickness.abs() <= 1.0e-10)
        .then_some([pt.location.x, pt.location.y, pt.location.z])
}

/// How a drawing shows its points: `PDMODE` and `PDSIZE` as its header holds
/// them. A relative size (zero or below) stays relative: each view resolves it
/// against its own height.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PointGlyph {
    pub mode: i16,
    pub size: f64,
}

impl PointGlyph {
    pub fn of(document: &document::Document) -> Self {
        Self {
            mode: document.header.point_display_mode,
            size: document.header.point_display_size,
        }
    }

    /// The glyph of a point always shown as the dot ([`always_dot`]) or not.
    fn for_point(self, dot: bool) -> Self {
        Self {
            mode: if dot { 0 } else { self.mode },
            size: self.size,
        }
    }
}

/// Whether nothing but its position, its style and the drawing's
/// [`PointGlyph`] sets how a point looks: no thickness, seen along +Z, its
/// glyph not turned.
pub fn is_plain(pt: &Point) -> bool {
    pt.thickness == 0.0
        && pt.normal.x == 0.0
        && pt.normal.y == 0.0
        && pt.normal.z > 0.0
        && pt.x_axis_angle == 0.0
        && [pt.location.x, pt.location.y, pt.location.z].iter().all(|v| v.is_finite())
}

/// Whether a point keeps the dot whatever `PDMODE` says: a definition point.
pub fn always_dot(pt: &Point) -> bool {
    is_defpoints_layer(&pt.common.layer)
}

/// What a plain point ([`is_plain`]) at `location` draws under `glyph`, and
/// the marker its glyph scales by when the size is relative.
pub fn plain_render(
    location: [f64; 3],
    dot: bool,
    glyph: PointGlyph,
) -> (RenderEntity, Option<PointMarker>) {
    let glyph = glyph.for_point(dot);
    let mut pt = Point::new();
    pt.location = document::types::Vector3::new(location[0], location[1], location[2]);
    let relative = glyph.size <= 0.0 && glyph.mode != 0;
    let half = if relative {
        RELATIVE_HALF_SIZE
    } else {
        pdsize_world(glyph.size) * 0.5
    };
    let render = point_render(&pt, glyph.mode, half);
    let drawn = matches!(&render.object, RenderObject::Lines(points) if !points.is_empty());
    (render, (relative && drawn).then(|| marker_spec(&pt, glyph.size)))
}

/// Build the render entity for a point given the glyph half-size `s` in world
/// units. Shared by the header-driven path ([`to_render`]) and the
/// viewport-aware relative path ([`relative_render`]).
fn point_render(pt: &Point, pdmode: i16, s: f64) -> RenderEntity {
    // POINT location is stored in WCS (the extrusion normal only orients the
    // glyph/thickness) — remapping it through the arbitrary-axis OCS moved
    // mirrored points (normal 0,0,-1) to the wrong side of the drawing.
    let (wx, wy, wz) = (pt.location.x, pt.location.y, pt.location.z);
    let snap = glam::DVec3::new(wx, wy, wz);
    let normal = point_normal(pt);
    let top = snap + normal * pt.thickness;
    if pdmode == 0 && pt.thickness.abs() <= 1.0e-10 {
        // Default: a single position (the driver sizes the dot in pixels).
        return RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Dot([wx, wy, wz]),
            snap_pts: vec![(snap, SnapHint::Node)],
            tangent_geoms: vec![],
            key_vertices: vec![],
            fill_tris: vec![],
        };
    }
    let pts = point_glyph(pt, pdmode, s);
    if pts.is_empty() {
        // PDMODE 1 = nothing — emit an empty Lines wire so picking still works.
        return RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Lines(vec![]),
            snap_pts: vec![(snap, SnapHint::Node)],
            tangent_geoms: vec![],
            key_vertices: vec![],
            fill_tris: vec![],
        };
    }
    RenderEntity {
        pick_tris: Vec::new(),
        object: RenderObject::Lines(pts),
        snap_pts: vec![(snap, SnapHint::Node)],
        tangent_geoms: vec![],
        key_vertices: if pt.thickness.abs() > 1.0e-10 {
            vec![[wx, wy, wz], [top.x, top.y, top.z]]
        } else {
            // Snaps as a Node only, never as an endpoint.
            vec![]
        },
        fill_tris: vec![],
    }
}

/// Build a unit-sized glyph for a relative (≤ 0) PDSIZE. The wire shader scales
/// its planar displacement from the point origin using the live viewport size,
/// so zooming and resizing do not require retessellation.
///
/// A relative size of N % draws the glyph as an absolute PDSIZE of half of
/// N % of the viewport height: a circle or square spans N / 2 % of it and a
/// cross N % (#4108).
pub fn relative_render(
    entity: &EntityType,
    document: &document::Document,
    _wpp: Option<f32>,
) -> Option<RenderEntity> {
    let EntityType::Point(pt) = entity else {
        return None;
    };
    let pdsize = document.header.point_display_size;
    let pdmode = effective_pdmode(pt, document.header.point_display_mode);
    if pdsize > 0.0 || pdmode == 0 {
        return None;
    }
    Some(point_render(pt, pdmode, RELATIVE_HALF_SIZE))
}

/// Glyph half-size of a relative PDSIZE, in units of N % of the viewport
/// height: the absolute PDSIZE it matches is half of N %.
const RELATIVE_HALF_SIZE: f64 = 0.25;

/// The absolute PDSIZE in world units that draws like a relative PDSIZE at
/// the current viewport height. Used when the style dialog converts a
/// relative value to an absolute one.
pub fn relative_world_size(pdsize: f64, wpp: f32, viewport_height_px: f32) -> f64 {
    let pct = if pdsize == 0.0 { 5.0 } else { -pdsize };
    2.0 * RELATIVE_HALF_SIZE * (pct / 100.0) * viewport_height_px.max(1.0) as f64 * wpp as f64
}

/// Percentage and plane normal encoded into the point wire for live GPU
/// viewport scaling. A zero PDSIZE means the standard five-percent size.
pub fn relative_marker_spec(
    entity: &EntityType,
    document: &document::Document,
) -> Option<PointMarker> {
    if let EntityType::Polyline3D(p) = entity {
        return screen_marker(p);
    }
    let EntityType::Point(pt) = entity else {
        return None;
    };
    let size = document.header.point_display_size;
    if size > 0.0 || effective_pdmode(pt, document.header.point_display_mode) == 0 {
        return None;
    }
    Some(marker_spec(pt, size))
}

fn marker_spec(pt: &Point, size: f64) -> PointMarker {
    let plane = point_plane(pt);
    let normal = Vec3::from(plane.normal().unwrap_or([0.0, 0.0, 1.0]));
    PointMarker {
        origin: glam::DVec3::new(pt.location.x, pt.location.y, pt.location.z),
        normal: glam::DVec3::new(normal.x, normal.y, normal.z),
        axis_x: glam::DVec3::from_array(plane.x_axis),
        axis_y: glam::DVec3::from_array(plane.y_axis),
        viewport_percent: if size == 0.0 { 5.0 } else { -size as f32 },
    }
}

/// XDATA application of a 3D polyline drawn as a marker at a screen size:
/// its one real is the size across, in percent of the viewport's height;
/// its vertices stand one unit across around the marker's point.
pub const SCREEN_MARKER_APP: &str = "OCS_SCREEN_MARKER";

fn screen_marker(p: &document::entities::Polyline3D) -> Option<PointMarker> {
    let percent = p.common.extended_data.records().iter().find(|r| r.application_name == SCREEN_MARKER_APP)?.values.iter().find_map(|v| match v {
        document::xdata::XDataValue::Real(r) => Some(*r),
        _ => None,
    })?;
    let (lo, hi) = p.vertices.iter().fold((glam::DVec3::splat(f64::INFINITY), glam::DVec3::splat(f64::NEG_INFINITY)), |(lo, hi), v| {
        let q = glam::DVec3::new(v.position.x, v.position.y, v.position.z);
        (lo.min(q), hi.max(q))
    });
    lo.is_finite().then(|| PointMarker {
        origin: (lo + hi) * 0.5,
        normal: glam::DVec3::Z,
        axis_x: glam::DVec3::X,
        axis_y: glam::DVec3::Y,
        viewport_percent: percent as f32,
    })
}

fn point_normal(pt: &Point) -> glam::DVec3 {
    let normal = Vec3::new(pt.normal.x, pt.normal.y, pt.normal.z)
        .normalize()
        .unwrap_or(Vec3::Z);
    glam::DVec3::new(normal.x, normal.y, normal.z)
}

fn point_plane(pt: &Point) -> Plane {
    let origin = [pt.location.x, pt.location.y, pt.location.z];
    let normal = Vec3::new(pt.normal.x, pt.normal.y, pt.normal.z)
        .normalize()
        .unwrap_or(Vec3::Z);
    let x_seed = if normal.x.abs() < 1.0 / 64.0 && normal.y.abs() < 1.0 / 64.0 {
        Vec3::Y.cross(normal)
    } else {
        Vec3::Z.cross(normal)
    };
    let base =
        Plane::orthonormal(origin, x_seed.to_array(), normal.to_array()).unwrap_or(Plane::XY);
    let (sin, cos) = pt.x_axis_angle.sin_cos();
    Plane::from_axes(
        origin,
        base.vector_at([cos, sin]),
        base.vector_at([-sin, cos]),
    )
}

fn point_glyph(pt: &Point, pdmode: i16, s_half: f64) -> Vec<[f64; 3]> {
    // PDMODE bits:
    //   shape:  0=dot, 1=nothing, 2='+', 3='×', 4='|'
    //   +32   = enclose in a circle
    //   +64   = enclose in a square
    //   (+96 = both)
    let shape = (pdmode & 0x0F) as i32;
    let circle = (pdmode & 32) != 0;
    let square = (pdmode & 64) != 0;
    let s = s_half;
    // The '+' and '×' arms reach the full PDSIZE (twice the radius), so the
    // cross pokes out past an enclosing circle, which sits at the radius.
    let arm = 2.0 * s_half;
    let mut curves = Vec::new();
    let line = |start, end| Curve::Line(Line { start, end });
    match shape {
        0 => {
            // A dot: the wire shader draws a stroke this short as one round
            // dot of its own width, at any size and zoom (#4108).
            let d = s * 1.0e-4;
            curves.push(line([-d, 0.0], [d, 0.0]));
        }
        1 => {}
        2 => {
            curves.push(line([-arm, 0.0], [arm, 0.0]));
            curves.push(line([0.0, -arm], [0.0, arm]));
        }
        3 => {
            // As long as the arms of the '+', turned by 45 degrees.
            let arm = arm * std::f64::consts::FRAC_1_SQRT_2;
            curves.push(line([-arm, -arm], [arm, arm]));
            curves.push(line([-arm, arm], [arm, -arm]));
        }
        4 => {
            curves.push(line([0.0, 0.0], [0.0, s]));
        }
        _ => {
            curves.push(line([-s, 0.0], [s, 0.0]));
            curves.push(line([0.0, -s], [0.0, s]));
        }
    }
    if circle {
        curves.push(Curve::Circle(Circle {
            centre: [0.0, 0.0],
            radius: s,
        }));
    }
    if square {
        curves.push(line([-s, -s], [s, -s]));
        curves.push(line([s, -s], [s, s]));
        curves.push(line([s, s], [-s, s]));
        curves.push(line([-s, s], [-s, -s]));
    }

    let plane = point_plane(pt);
    let nan = [f64::NAN; 3];
    let mut paths: Vec<Vec<[f64; 3]>> = curves
        .iter()
        .map(|curve| {
            PlanarCurve::new(plane, curve.clone()).tessellate(64.0 / std::f64::consts::TAU)
        })
        .collect();
    if pt.thickness.abs() > 1.0e-10 && !curves.is_empty() {
        let normal = Vec3::from(plane.normal().unwrap_or([0.0, 0.0, 1.0]));
        let top_origin = (Vec3::from(plane.origin) + normal * pt.thickness).to_array();
        let top_plane = Plane::from_axes(top_origin, plane.x_axis, plane.y_axis);
        paths.extend(curves.iter().map(|curve| {
            PlanarCurve::new(top_plane, curve.clone()).tessellate(64.0 / std::f64::consts::TAU)
        }));
        paths.push(bezier_points(&[plane.origin, top_origin], 1));
    }
    let mut points = Vec::new();
    for path in paths {
        if !points.is_empty() {
            points.push(nan);
        }
        points.extend(path);
    }
    points
}

fn is_defpoints_layer(layer: &str) -> bool {
    let name = layer.rsplit_once('|').map_or(layer, |(_, name)| name);
    name.eq_ignore_ascii_case("DEFPOINTS")
}

/// Definition points always use the dot style.
fn effective_pdmode(pt: &Point, pdmode: i16) -> i16 {
    if is_defpoints_layer(&pt.common.layer) {
        0
    } else {
        pdmode
    }
}

fn to_render(pt: &Point, document: &document::Document) -> RenderEntity {
    let pdmode = effective_pdmode(pt, document.header.point_display_mode);
    let s = pdsize_world(document.header.point_display_size) * 0.5;
    point_render(pt, pdmode, s)
}

fn grips(pt: &Point) -> Vec<GripDef> {
    let p = glam::DVec3::new(pt.location.x, pt.location.y, pt.location.z);
    vec![square_grip(0, p)]
}

fn properties(pt: &Point) -> Vec<PropSection> {
    vec![PropSection {
        title: t!("Geometry").into_owned(),
        props: vec![
            edit(t!("Position X").as_ref(), "loc_x", pt.location.x),
            edit(t!("Position Y").as_ref(), "loc_y", pt.location.y),
            edit(t!("Position Z").as_ref(), "loc_z", pt.location.z),
        ],
    }]
}

fn apply_geom_prop(pt: &mut Point, field: &str, value: &str) {
    let Some(v) = parse_prop(value, PropKind::Length) else {
        return;
    };
    match field {
        "loc_x" => pt.location.x = v,
        "loc_y" => pt.location.y = v,
        "loc_z" => pt.location.z = v,
        _ => {}
    }
}

fn apply_grip(pt: &mut Point, _grip_id: usize, apply: GripApply) {
    match apply {
        GripApply::Absolute(p) => {
            pt.location.x = p.x;
            pt.location.y = p.y;
            pt.location.z = p.z;
        }
        GripApply::Translate(d) => {
            pt.location.x += d.x;
            pt.location.y += d.y;
            pt.location.z += d.z;
        }
    }
}

fn apply_transform(pt: &mut Point, t: &EntityTransform) {
    crate::entities::transform::apply_standard_entity_transform(pt, t, |entity, p1, p2| {
        crate::entities::transform::reflect_xy_point(
            &mut entity.location.x,
            &mut entity.location.y,
            p1,
            p2,
        );
    });
}

impl RenderConvertible for Point {
    fn to_render(&self, document: &document::Document) -> Option<RenderEntity> {
        Some(to_render(self, document))
    }
}

crate::impl_entity_basics!(Point);

#[cfg(test)]
mod tests {
    use super::*;

    fn point_on(layer: &str) -> Point {
        let mut pt = Point::default();
        pt.common.layer = layer.to_string();
        pt.location = document::types::Vector3::new(1.0, 2.0, 0.0);
        pt
    }

    #[test]
    fn definition_points_ignore_the_point_style() {
        let mut doc = document::Document::new();
        doc.header.point_display_mode = 34;
        doc.header.point_display_size = 2.0;

        let drawn = to_render(&point_on("0"), &doc);
        assert!(
            matches!(drawn.object, RenderObject::Lines(ref pts) if !pts.is_empty()),
            "a point the user placed still follows PDMODE"
        );

        for layer in ["Defpoints", "DEFPOINTS", "defpoints", "xref|Defpoints"] {
            let defpoint = to_render(&point_on(layer), &doc);
            assert!(
                matches!(defpoint.object, RenderObject::Dot(_)),
                "a definition point on {layer} must stay a dot"
            );
        }
    }

    #[test]
    fn definition_points_ignore_the_point_style_at_relative_pdsize() {
        let mut doc = document::Document::new();
        doc.header.point_display_mode = 34;
        doc.header.point_display_size = -5.0;

        let drawn = relative_render(&EntityType::Point(point_on("0")), &doc, Some(0.01));
        assert!(
            drawn.is_some(),
            "a user point still takes the viewport-aware path"
        );

        let defpoint = relative_render(
            &EntityType::Point(point_on("xref|Defpoints")),
            &doc,
            Some(0.01),
        );
        assert!(
            defpoint.is_none(),
            "a definition point falls through to the dot instead of a sized glyph"
        );
    }

    /// The two crosses are the same figure, one turned by 45 degrees.
    #[test]
    fn the_diagonal_cross_is_as_long_as_the_upright_one() {
        let mut doc = document::Document::new();
        doc.header.point_display_size = 2.0;
        for mode in [2, 3, 34, 35] {
            doc.header.point_display_mode = mode;
            let pt = point_on("0");
            let RenderObject::Lines(points) = to_render(&pt, &doc).object else {
                panic!("a cross is drawn as lines");
            };
            let reach = points
                .iter()
                .filter(|p| p[0].is_finite())
                .map(|p| (p[0] - pt.location.x).hypot(p[1] - pt.location.y))
                .fold(0.0, f64::max);
            assert!((reach - 2.0).abs() < 1.0e-9, "PDMODE {mode} reaches {reach}");
        }
    }
}
