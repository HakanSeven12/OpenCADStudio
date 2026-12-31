// SOLID geometry comes from Solidcore; entity coordinates stay in WCS here.

use crate::t;
use document::entities::Solid;

use crate::entities::common::{edit_prop as edit, square_grip};
use crate::entities::traits::{Grippable, PropertyEditable, RenderConvertible, Transformable};
use crate::entities::transform::EntityTransform;
use crate::display::render_entity::{RenderEntity, RenderObject};
use crate::entities::object::{GripApply, GripDef, PropSection};
use crate::display::wire_model::SnapHint;

type Edge = ([f64; 3], [f64; 3]);

struct SolidGeometry {
    edges: Vec<Edge>,
    fill_tris: Vec<[f64; 3]>,
    extruded: bool,
}

fn normal_tuple(solid: &Solid) -> (f64, f64, f64) {
    let normal = glam::DVec3::new(solid.normal.x, solid.normal.y, solid.normal.z)
        .normalize_or(glam::DVec3::Z);
    (normal.x, normal.y, normal.z)
}

fn dvec3(v: [f64; 3]) -> glam::DVec3 {
    glam::DVec3::from_array(v)
}

pub fn wcs_corners(solid: &Solid) -> [[f64; 3]; 4] {
    let n = normal_tuple(solid);
    let w = |v: &document::types::Vector3| {
        let (x, y, z) = crate::entities::transform::ocs_point_to_wcs((v.x, v.y, v.z), n);
        [x, y, z]
    };
    [
        w(&solid.first_corner),
        w(&solid.second_corner),
        w(&solid.third_corner),
        w(&solid.fourth_corner),
    ]
}

fn set_wcs_corner(solid: &mut Solid, index: usize, point: glam::DVec3) {
    let n = normal_tuple(solid);
    let (x, y, z) = crate::entities::transform::wcs_point_to_ocs((point.x, point.y, point.z), n);
    let corner = match index {
        0 => &mut solid.first_corner,
        1 => &mut solid.second_corner,
        2 => &mut solid.third_corner,
        3 => &mut solid.fourth_corner,
        _ => return,
    };
    corner.x = x;
    corner.y = y;
    corner.z = z;
}

fn push_edge(lines: &mut Vec<[f64; 3]>, start: [f64; 3], end: [f64; 3]) {
    lines.extend([start, end, [f64::NAN; 3]]);
}

fn boundary(solid: &Solid) -> Vec<[f64; 3]> {
    let corners = wcs_corners(solid);
    if solid.is_triangle() {
        vec![corners[0], corners[1], corners[2]]
    } else {
        vec![corners[0], corners[1], corners[3], corners[2]]
    }
}

/// The two triangles of an outline whose opposite sides cross: corners given
/// round the edge instead of in the zigzag order the entity stores. Such a
/// solid is filled as a bow tie. `None` when no sides cross.
fn crossed_fill(base: &[[f64; 3]], tolerance: f64) -> Option<Vec<[f64; 3]>> {
    let [a, b, c, d] = *base else { return None };
    // The point where the sides p-q and r-s cross, both strictly inside.
    let crossing = |p: [f64; 3], q: [f64; 3], r: [f64; 3], s: [f64; 3]| {
        let (p, r) = (dvec3(p), dvec3(r));
        let (u, v) = (dvec3(q) - p, dvec3(s) - r);
        let n = u.cross(v);
        let area = n.length_squared();
        if area.is_nan() || area <= (u.length() * v.length() * 1.0e-12).powi(2) {
            return None;
        }
        let t = (r - p).cross(v).dot(n) / area;
        let w = (r - p).cross(u).dot(n) / area;
        let inside = |x: f64| x > 1.0e-9 && x < 1.0 - 1.0e-9;
        let (at, other) = (p + u * t, r + v * w);
        (inside(t) && inside(w) && at.distance(other) <= tolerance).then(|| at.to_array())
    };
    if let Some(x) = crossing(a, b, c, d) {
        return Some(vec![a, x, d, x, b, c]);
    }
    crossing(b, c, d, a).map(|x| vec![a, b, x, x, c, d])
}

fn boundary_edges(points: &[[f64; 3]]) -> Vec<Edge> {
    (0..points.len())
        .map(|index| (points[index], points[(index + 1) % points.len()]))
        .collect()
}

fn kernel_tolerance(points: &[[f64; 3]]) -> f64 {
    let tolerance = ocs_geom::space::coplanarity_tolerance(points);
    // Corners whose extent overflows f64 give an infinite tolerance, which
    // `Tolerance::new` rejects by panicking.
    if tolerance.is_finite() {
        tolerance.max(1.0e-12)
    } else {
        1.0e-12
    }
}

fn extrusion_body(
    solid: &Solid,
    base: &[[f64; 3]],
    tolerance: f64,
    profile_valid: bool,
) -> Option<ocs_solid::model::Brep> {
    if solid.thickness.abs() <= 1.0e-10 || !profile_valid {
        return None;
    }
    let normal = glam::DVec3::new(solid.normal.x, solid.normal.y, solid.normal.z)
        .normalize_or(glam::DVec3::Z);
    let origin = glam::DVec3::from_array(base[0]);
    let axis = base
        .iter()
        .skip(1)
        .map(|point| glam::DVec3::from_array(*point) - origin)
        .find(|axis| axis.length() > tolerance)?;
    let plane = ocs_geom::space::Plane::orthonormal(base[0], axis.to_array(), normal.to_array())?;
    if base.iter().any(|point| !plane.contains(*point, tolerance)) {
        return None;
    }
    let direction = (normal * solid.thickness.signum()).to_array();
    let profile = ocs_solid::model::polygon(base);
    ocs_solid::model::extrude(&profile, direction, solid.thickness.abs(), 0.0, true).ok()
}

fn solid_geometry(solid: &Solid) -> Option<SolidGeometry> {
    let base = boundary(solid);
    let tolerance = kernel_tolerance(&base);
    if solid.thickness.abs() <= 1.0e-10 {
        if let Some(fill_tris) = crossed_fill(&base, tolerance) {
            return Some(SolidGeometry {
                edges: boundary_edges(&base),
                fill_tris,
                extruded: false,
            });
        }
    }
    let fill_tris =
        ocs_geom::space::polygon::triangulate(&base, ocs_geom::geom2d::Tolerance::new(tolerance));
    if solid.thickness.abs() <= 1.0e-10 {
        return Some(SolidGeometry {
            edges: boundary_edges(&base),
            fill_tris,
            extruded: false,
        });
    }
    let Some(body) = extrusion_body(solid, &base, tolerance, !fill_tris.is_empty()) else {
        return Some(SolidGeometry {
            edges: boundary_edges(&base),
            fill_tris: Vec::new(),
            extruded: false,
        });
    };
    let mesh = crate::display::solid_mesh::tessellate(
        &body,
        crate::display::solid_mesh::DisplayTolerance::new(ocs_geom::tessellation::DEFAULT_ANGLE),
    );
    let Some(mesh) = mesh.filter(|mesh| mesh.missing_faces.is_empty() && !mesh.triangles.is_empty()) else {
        return Some(SolidGeometry {
            edges: boundary_edges(&base),
            fill_tris: Vec::new(),
            extruded: false,
        });
    };
    let edges = mesh
        .edges
        .iter()
        .flat_map(|(_, points)| points.windows(2).map(|pair| (pair[0], pair[1])))
        .collect();
    let mut fill_tris = Vec::with_capacity(mesh.triangles.len() * 3);
    for triangle in &mesh.triangles {
        fill_tris.extend(triangle.map(|index| mesh.positions[index]));
    }
    Some(SolidGeometry {
        edges,
        fill_tris,
        extruded: true,
    })
}

pub fn wcs_bounds(solid: &Solid) -> Option<ocs_solid::geometry::Aabb> {
    let base = boundary(solid);
    let tolerance = kernel_tolerance(&base);
    let profile_valid =
        !ocs_geom::space::polygon::triangulate(&base, ocs_geom::geom2d::Tolerance::new(tolerance))
            .is_empty();
    extrusion_body(solid, &base, tolerance, profile_valid)
        .and_then(|body| ocs_solid::model::aabb(&body))
        .or_else(|| ocs_solid::geometry::Aabb::around(base))
}

impl RenderConvertible for Solid {
    fn to_render(&self, _document: &document::Document) -> Option<RenderEntity> {
        let geometry = solid_geometry(self)?;
        let mut lines = Vec::new();
        for &(start, end) in &geometry.edges {
            push_edge(&mut lines, start, end);
        }
        let mut nodes = Vec::new();
        for &(start, end) in &geometry.edges {
            for point in [start, end] {
                if !nodes.contains(&point) {
                    nodes.push(point);
                }
            }
        }
        let mut snap = Vec::with_capacity(nodes.len() * 2 + geometry.edges.len());
        for point in nodes {
            snap.push((dvec3(point), SnapHint::Node));
            snap.push((dvec3(point), SnapHint::Endpoint));
        }
        snap.extend(
            geometry
                .edges
                .iter()
                .map(|(start, end)| ((dvec3(*start) + dvec3(*end)) * 0.5, SnapHint::Midpoint)),
        );
        let pick_tris = if geometry.extruded {
            geometry.fill_tris.clone()
        } else {
            Default::default()
        };

        Some(RenderEntity {
            pick_tris,
            object: RenderObject::Lines(lines),
            snap_pts: snap,
            tangent_geoms: vec![],
            key_vertices: Vec::new(),
            fill_tris: geometry.fill_tris,
        })
    }
}

impl Grippable for Solid {
    fn grips(&self) -> Vec<GripDef> {
        let corners = wcs_corners(self);
        vec![
            square_grip(0, dvec3(corners[0])),
            square_grip(1, dvec3(corners[1])),
            square_grip(2, dvec3(corners[2])),
            square_grip(3, dvec3(corners[3])),
        ]
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        let Some(current) = wcs_corners(self).get(grip_id).copied() else {
            return;
        };
        let point = match apply {
            GripApply::Translate(delta) => dvec3(current) + delta,
            GripApply::Absolute(point) => point,
        };
        set_wcs_corner(self, grip_id, point);
    }
}

impl PropertyEditable for Solid {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        let corners = wcs_corners(self);
        let elevation = self.first_corner.z;
        vec![PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                edit(t!("Point 1 X").as_ref(), "sl_p1x", corners[0][0]),
                edit(t!("Point 1 Y").as_ref(), "sl_p1y", corners[0][1]),
                edit(t!("Point 1 Z").as_ref(), "sl_p1z", corners[0][2]),
                edit(t!("Point 2 X").as_ref(), "sl_p2x", corners[1][0]),
                edit(t!("Point 2 Y").as_ref(), "sl_p2y", corners[1][1]),
                edit(t!("Point 2 Z").as_ref(), "sl_p2z", corners[1][2]),
                edit(t!("Point 3 X").as_ref(), "sl_p3x", corners[2][0]),
                edit(t!("Point 3 Y").as_ref(), "sl_p3y", corners[2][1]),
                edit(t!("Point 3 Z").as_ref(), "sl_p3z", corners[2][2]),
                edit(t!("Point 4 X").as_ref(), "sl_p4x", corners[3][0]),
                edit(t!("Point 4 Y").as_ref(), "sl_p4y", corners[3][1]),
                edit(t!("Point 4 Z").as_ref(), "sl_p4z", corners[3][2]),
                edit(t!("Elevation").as_ref(), "sl_elev", elevation),
                edit(t!("Thickness").as_ref(), "sl_thickness", self.thickness),
                crate::entities::common::edit_factor_prop(
                    t!("Normal X").as_ref(),
                    "sl_normal_x",
                    self.normal.x,
                ),
                crate::entities::common::edit_factor_prop(
                    t!("Normal Y").as_ref(),
                    "sl_normal_y",
                    self.normal.y,
                ),
                crate::entities::common::edit_factor_prop(
                    t!("Normal Z").as_ref(),
                    "sl_normal_z",
                    self.normal.z,
                ),
            ],
        }]
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        let kind = match field {
            "sl_normal_x" | "sl_normal_y" | "sl_normal_z" => {
                crate::entities::common::PropKind::Factor
            }
            _ => crate::entities::common::PropKind::Length,
        };
        let Some(v) = crate::entities::common::parse_prop(value, kind) else {
            return;
        };
        let point_field = match field {
            "sl_p1x" => Some((0, 0)),
            "sl_p1y" => Some((0, 1)),
            "sl_p1z" => Some((0, 2)),
            "sl_p2x" => Some((1, 0)),
            "sl_p2y" => Some((1, 1)),
            "sl_p2z" => Some((1, 2)),
            "sl_p3x" => Some((2, 0)),
            "sl_p3y" => Some((2, 1)),
            "sl_p3z" => Some((2, 2)),
            "sl_p4x" => Some((3, 0)),
            "sl_p4y" => Some((3, 1)),
            "sl_p4z" => Some((3, 2)),
            _ => None,
        };
        if let Some((point_index, component)) = point_field {
            let mut point = dvec3(wcs_corners(self)[point_index]);
            point[component] = v;
            set_wcs_corner(self, point_index, point);
            return;
        }

        match field {
            "sl_elev" => {
                let delta = v - self.first_corner.z;
                self.first_corner.z += delta;
                self.second_corner.z += delta;
                self.third_corner.z += delta;
                self.fourth_corner.z += delta;
            }
            "sl_thickness" => self.thickness = v,
            "sl_normal_x" | "sl_normal_y" | "sl_normal_z" => {
                let world = wcs_corners(self);
                let mut normal = glam::DVec3::new(self.normal.x, self.normal.y, self.normal.z);
                match field {
                    "sl_normal_x" => normal.x = v,
                    "sl_normal_y" => normal.y = v,
                    "sl_normal_z" => normal.z = v,
                    _ => {}
                }
                if normal.length_squared() > 1.0e-20 {
                    normal = normal.normalize();
                    self.normal.x = normal.x;
                    self.normal.y = normal.y;
                    self.normal.z = normal.z;
                    for (index, point) in world.into_iter().enumerate() {
                        set_wcs_corner(self, index, dvec3(point));
                    }
                }
            }
            _ => {}
        }
    }
}

impl Transformable for Solid {
    fn apply_transform(&mut self, t: &EntityTransform) {
        let normal = self.normal;
        crate::entities::transform::apply_ocs_entity_transform(
            self,
            t,
            normal,
            |entity, p1, p2| {
                for corner in [
                    &mut entity.first_corner,
                    &mut entity.second_corner,
                    &mut entity.third_corner,
                    &mut entity.fourth_corner,
                ] {
                    crate::entities::transform::reflect_xy_point(
                        &mut corner.x,
                        &mut corner.y,
                        p1,
                        p2,
                    );
                }
            },
        );
    }
}

#[cfg(test)]
mod overflow_tests {
    use super::*;
    use document::types::Vector3;

    /// Corners 1e308 apart overflow the coplanarity tolerance to infinity,
    /// which the kernel's `Tolerance::new` rejects by panicking.
    #[test]
    fn corners_with_overflowing_extent_do_not_panic() {
        let solid = Solid::new(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1e308, 0.0, 0.0),
            Vector3::new(0.0, 1e308, 0.0),
            Vector3::new(1e308, 1e308, 0.0),
        );
        let _ = wcs_bounds(&solid);
        let _ = solid_geometry(&solid);
    }
}

#[cfg(test)]
mod crossed_fill_tests {
    use super::*;
    use document::types::Vector3;

    fn fill_area(corners: [[f64; 2]; 4]) -> f64 {
        let v = |p: [f64; 2]| Vector3::new(p[0], p[1], 0.0);
        let [a, b, c, d] = corners.map(v);
        let geometry = solid_geometry(&Solid::new(a, b, c, d)).unwrap();
        geometry
            .fill_tris
            .as_chunks::<3>().0
            .iter()
            .map(|t| {
                let (p, q, r) = (dvec3(t[0]), dvec3(t[1]), dvec3(t[2]));
                (q - p).cross(r - p).length() * 0.5
            })
            .sum()
    }

    /// Corners given round the edge make the outline cross itself: other CAD
    /// programs fill the two triangles, whichever pair of sides crosses.
    #[test]
    fn a_solid_with_crossed_sides_is_filled() {
        let (a, b, c, d) = ([0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]);
        assert!((fill_area([a, b, c, d]) - 50.0).abs() < 1e-9);
        assert!((fill_area([b, c, d, a]) - 50.0).abs() < 1e-9);
        // In the entity's own zigzag order the whole square is filled.
        assert!((fill_area([a, b, d, c]) - 100.0).abs() < 1e-9);
        // Unequal triangles, crossing off the middle.
        let area = fill_area([[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 4.0]]);
        assert!((area - 200.0 / 7.0).abs() < 1e-9, "{area}");
    }
}
