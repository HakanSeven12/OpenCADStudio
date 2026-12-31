use document::entities::{mesh::Mesh, polygon_mesh::PolygonMesh, Face3D, PolyfaceMesh};
use glam::Vec3;
use ocs_geom::geom2d::{triangulate, Tolerance};
use ocs_geom::space::{polygon, NurbsSurface3, Plane, Vec3 as KernelVec3};

use crate::entities::common::{
    edit_prop as edit, edit_scalar_prop as edit_scalar, parse_prop, ro_prop as ro, square_grip,
    stepper_prop as stepper, PropKind,
};
use crate::entities::traits::{Grippable, PropertyEditable, RenderConvertible, Transformable};
use crate::entities::transform::EntityTransform;
use crate::display::render_entity::{RenderEntity, RenderObject};
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::display::wire_model::SnapHint;
use crate::t;

/// Triangulate a planar polygon through the kernel.
pub fn triangulate_planar(poly: &[[f64; 3]]) -> Vec<[f64; 3]> {
    triangulate_planar_indices(poly)
        .into_iter()
        .flat_map(|triangle| triangle.map(|index| poly[index]))
        .collect()
}

/// Triangles of a planar polygon as indices into `poly` — for callers that
/// carry per-vertex data (normals) alongside the positions.
pub fn triangulate_planar_indices(poly: &[[f64; 3]]) -> Vec<[usize; 3]> {
    if poly.len() < 3 {
        return Vec::new();
    }
    let origin = KernelVec3::from(poly[0]);
    let tolerance = Tolerance::default().linear();
    let Some(axis) = poly[1..]
        .iter()
        .map(|point| KernelVec3::from(*point) - origin)
        .find(|axis| axis.length() > tolerance)
    else {
        return Vec::new();
    };
    let Some(normal) = polygon::normal(poly) else {
        return Vec::new();
    };
    let Some(plane) = Plane::orthonormal(poly[0], axis.to_array(), normal) else {
        return Vec::new();
    };
    let projected: Vec<[f64; 2]> = poly
        .iter()
        .filter_map(|&point| plane.project(point))
        .collect();
    if projected.len() != poly.len() {
        return Vec::new();
    }
    let (points, triangles) = triangulate(&projected, &[]);
    let source: Vec<usize> = points
        .iter()
        .filter_map(|point| projected.iter().position(|candidate| candidate == point))
        .collect();
    if source.len() != points.len() {
        return Vec::new();
    }
    triangles
        .into_iter()
        .map(|triangle| triangle.map(|index| source[index]))
        .collect()
}

// ── Face3D ────────────────────────────────────────────────────────────────────

fn v3(v: &document::types::Vector3) -> [f64; 3] {
    [v.x, v.y, v.z]
}

fn dvec3(v: &document::types::Vector3) -> glam::DVec3 {
    glam::DVec3::new(v.x, v.y, v.z)
}

fn v3f32(v: &document::types::Vector3) -> [f32; 3] {
    [v.x as f32, v.y as f32, v.z as f32]
}

fn face3d_fill(corners: [[f64; 3]; 4]) -> Vec<[f64; 3]> {
    let tolerance = Tolerance::default();
    let mut ring = Vec::with_capacity(4);
    for corner in corners {
        if ring.last().is_none_or(|previous| {
            KernelVec3::from(*previous).distance(KernelVec3::from(corner)) > tolerance.linear()
        }) {
            ring.push(corner);
        }
    }
    if let [first, .., last] = ring[..] {
        if KernelVec3::from(first).distance(KernelVec3::from(last)) <= tolerance.linear() {
            ring.pop();
        }
    }
    if ring.len() < 3 {
        return Vec::new();
    }

    triangulate_planar(&ring)
}

impl RenderConvertible for Face3D {
    fn to_render(&self, _document: &document::Document) -> Option<RenderEntity> {
        let p0 = v3(&self.first_corner);
        let p1 = v3(&self.second_corner);
        let p2 = v3(&self.third_corner);
        let p3 = v3(&self.fourth_corner);
        let fill_tris = face3d_fill([p0, p1, p2, p3]);
        let p0f = v3f32(&self.first_corner);
        let p1f = v3f32(&self.second_corner);
        let p2f = v3f32(&self.third_corner);
        let p3f = v3f32(&self.fourth_corner);
        let inv = self.invisible_edges;

        // Add edge as a line segment (separated by NaN from previous edges).
        let mut pts: Vec<[f64; 3]> = Vec::new();
        let mut add_edge = |a: [f64; 3], b: [f64; 3]| {
            if !pts.is_empty() {
                pts.push([f64::NAN; 3]);
            }
            pts.push(a);
            pts.push(b);
        };

        if !inv.is_first_invisible() {
            add_edge(p0, p1);
        }
        if !inv.is_second_invisible() {
            add_edge(p1, p2);
        }
        if !inv.is_third_invisible() {
            add_edge(p2, p3);
        }
        if !inv.is_fourth_invisible() {
            add_edge(p3, p0);
        }

        Some(RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Lines(pts),
            snap_pts: vec![
                (Vec3::from(p0f).as_dvec3(), SnapHint::Node),
                (Vec3::from(p1f).as_dvec3(), SnapHint::Node),
                (Vec3::from(p2f).as_dvec3(), SnapHint::Node),
                (Vec3::from(p3f).as_dvec3(), SnapHint::Node),
            ],
            tangent_geoms: vec![],
            key_vertices: vec![p0, p1, p2, p3],
            fill_tris,
        })
    }
}

impl Grippable for Face3D {
    fn grips(&self) -> Vec<GripDef> {
        let mut grips = vec![
            square_grip(0, dvec3(&self.first_corner)),
            square_grip(1, dvec3(&self.second_corner)),
            square_grip(2, dvec3(&self.third_corner)),
        ];
        if !self.is_triangle() {
            grips.push(square_grip(3, dvec3(&self.fourth_corner)));
        }
        grips
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        let was_triangle = self.is_triangle();
        if was_triangle && grip_id == 3 {
            return;
        }
        let corner = match grip_id {
            0 => &mut self.first_corner,
            1 => &mut self.second_corner,
            2 => &mut self.third_corner,
            3 => &mut self.fourth_corner,
            _ => return,
        };
        let current = dvec3(corner);
        let updated = match apply {
            GripApply::Translate(delta) => current + delta,
            GripApply::Absolute(position) => position,
        };
        if !updated.is_finite() {
            return;
        }
        corner.x = updated.x;
        corner.y = updated.y;
        corner.z = updated.z;
        if was_triangle && grip_id == 2 {
            self.fourth_corner = self.third_corner;
        }
    }
}

impl PropertyEditable for Face3D {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        let was_triangle = self.is_triangle();
        let vertex_count = if was_triangle { 3 } else { 4 };
        let current = crate::entities::dispatch::prop_current_vertex().min(vertex_count - 1);
        let corner = match current {
            0 => &self.first_corner,
            1 => &self.second_corner,
            2 => &self.third_corner,
            _ => &self.fourth_corner,
        };
        let inv = self.invisible_edges;
        let edge = |label: &str, field: &'static str, hidden: bool| Property {
            label: label.to_string(),
            field,
            value: PropValue::Choice {
                selected: if hidden {
                    t!("Invisible").into_owned()
                } else {
                    t!("Visible").into_owned()
                },
                options: vec![t!("Visible").into_owned(), t!("Invisible").into_owned()],
            },
        };
        vec![PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                stepper(
                    t!("Current vertex").as_ref(),
                    "current_vertex",
                    format!("{}", current + 1),
                ),
                edit(t!("Vertex X").as_ref(), "f3_vertex_x", corner.x),
                edit(t!("Vertex Y").as_ref(), "f3_vertex_y", corner.y),
                edit(t!("Vertex Z").as_ref(), "f3_vertex_z", corner.z),
                edge(t!("Edge 1").as_ref(), "f3_edge1", inv.is_first_invisible()),
                edge(t!("Edge 2").as_ref(), "f3_edge2", inv.is_second_invisible()),
                edge(t!("Edge 3").as_ref(), "f3_edge3", inv.is_third_invisible()),
                edge(t!("Edge 4").as_ref(), "f3_edge4", inv.is_fourth_invisible()),
            ],
        }]
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        if field.starts_with("f3_edge") {
            let invisible = if value == t!("Invisible").as_ref() {
                true
            } else if value == t!("Visible").as_ref() {
                false
            } else {
                return;
            };
            match field {
                "f3_edge1" => self.invisible_edges.set_first_invisible(invisible),
                "f3_edge2" => self.invisible_edges.set_second_invisible(invisible),
                "f3_edge3" => self.invisible_edges.set_third_invisible(invisible),
                "f3_edge4" => self.invisible_edges.set_fourth_invisible(invisible),
                _ => {}
            }
            return;
        }
        let Some(value) = parse_prop(value, PropKind::Length).filter(|value| value.is_finite())
        else {
            return;
        };
        let was_triangle = self.is_triangle();
        let vertex_count = if was_triangle { 3 } else { 4 };
        let current = crate::entities::dispatch::prop_current_vertex().min(vertex_count - 1);
        let corner = match current {
            0 => &mut self.first_corner,
            1 => &mut self.second_corner,
            2 => &mut self.third_corner,
            _ => &mut self.fourth_corner,
        };
        match field {
            "f3_vertex_x" => corner.x = value,
            "f3_vertex_y" => corner.y = value,
            "f3_vertex_z" => corner.z = value,
            _ => {}
        }
        if was_triangle && current == 2 {
            self.fourth_corner = self.third_corner;
        }
    }
}

impl Transformable for Face3D {
    fn apply_transform(&mut self, t: &EntityTransform) {
        crate::entities::transform::apply_standard_entity_transform(
            self,
            t,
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

// ── PolygonMesh (N×M grid) ────────────────────────────────────────────────────

pub fn polygon_mesh_display(mesh: &PolygonMesh) -> (Vec<[f64; 3]>, usize, usize) {
    use document::entities::polygon_mesh::SurfaceSmoothType;

    let m = mesh.m_vertex_count.max(0) as usize;
    let n = mesh.n_vertex_count.max(0) as usize;
    let base: Vec<[f64; 3]> = mesh
        .vertices
        .iter()
        .take(m.saturating_mul(n))
        .map(|vertex| v3(&vertex.location))
        .collect();
    if mesh.smooth_type == SurfaceSmoothType::NoSmooth || base.len() < m.saturating_mul(n) {
        return (base, m, n);
    }

    let (u_degree, v_degree) = match mesh.smooth_type {
        SurfaceSmoothType::NoSmooth => return (base, m, n),
        SurfaceSmoothType::Quadratic => (2.min(m.saturating_sub(1)), 2.min(n.saturating_sub(1))),
        SurfaceSmoothType::Cubic => (3.min(m.saturating_sub(1)), 3.min(n.saturating_sub(1))),
        // A Bezier surface uses every row/column in its polynomial patch.
        // Giving it the cubic B-spline degree made both choices render the
        // same surface even though the stored mesh type was different.
        SurfaceSmoothType::Bezier => (m.saturating_sub(1), n.saturating_sub(1)),
    };
    if u_degree == 0 || v_degree == 0 {
        return (base, m, n);
    }
    let control_points: Vec<Vec<[f64; 3]>> = base.chunks(n).map(|row| row.to_vec()).collect();
    let Some(surface) = NurbsSurface3::from_control_net(
        u_degree,
        v_degree,
        control_points,
        mesh.is_closed_m(),
        mesh.is_closed_n(),
    ) else {
        return (base, m, n);
    };

    let display_m = usize::try_from(mesh.m_smooth_density.max(2))
        .unwrap_or(2)
        .min(200);
    let display_n = usize::try_from(mesh.n_smooth_density.max(2))
        .unwrap_or(2)
        .min(200);
    let parameter = |index: usize, count: usize, closed: bool| {
        if closed {
            index as f64 / count as f64
        } else {
            index as f64 / count.saturating_sub(1).max(1) as f64
        }
    };
    let mut display = Vec::with_capacity(display_m.saturating_mul(display_n));
    for row in 0..display_m {
        let u = parameter(row, display_m, mesh.is_closed_m());
        for column in 0..display_n {
            let v = parameter(column, display_n, mesh.is_closed_n());
            display.push(surface.point_at(u, v));
        }
    }
    (display, display_m, display_n)
}

impl RenderConvertible for PolygonMesh {
    fn to_render(&self, _document: &document::Document) -> Option<RenderEntity> {
        let (vertices, m, n) = polygon_mesh_display(self);
        if m == 0 || n == 0 || vertices.len() < m * n {
            return None;
        }

        let mut lines = Vec::new();
        let mut add_segment = |a: usize, b: usize| {
            let (Some(&a), Some(&b)) = (vertices.get(a), vertices.get(b)) else {
                return;
            };
            if !lines.is_empty() {
                lines.push([f64::NAN; 3]);
            }
            lines.push(a);
            lines.push(b);
        };

        let m_segments = if self.is_closed_m() {
            m
        } else {
            m.saturating_sub(1)
        };
        let n_segments = if self.is_closed_n() {
            n
        } else {
            n.saturating_sub(1)
        };
        for row in 0..m {
            for column in 0..n_segments {
                add_segment(row * n + column, row * n + (column + 1) % n);
            }
        }
        for row in 0..m_segments {
            for column in 0..n {
                add_segment(row * n + column, ((row + 1) % m) * n + column);
            }
        }

        const SNAP_TABLE_MAX_VERTICES: usize = 50_000;
        let snap_pts = if vertices.len() > SNAP_TABLE_MAX_VERTICES {
            Vec::new()
        } else {
            vertices
                .iter()
                .map(|vertex| (glam::DVec3::from_array(*vertex), SnapHint::Node))
                .collect()
        };

        Some(RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Lines(lines),
            snap_pts,
            tangent_geoms: vec![],
            key_vertices: vec![],
            fill_tris: vec![],
        })
    }
}

impl Grippable for PolygonMesh {
    fn grips(&self) -> Vec<GripDef> {
        self.vertices
            .iter()
            .enumerate()
            .map(|(i, v)| {
                square_grip(
                    i,
                    glam::DVec3::new(v.location.x, v.location.y, v.location.z),
                )
            })
            .collect()
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if let Some(v) = self.vertices.get_mut(grip_id) {
            let current = glam::DVec3::new(v.location.x, v.location.y, v.location.z);
            let updated = match apply {
                GripApply::Translate(delta) => current + delta,
                GripApply::Absolute(position) => position,
            };
            if !updated.is_finite() {
                return;
            }
            v.location.x = updated.x;
            v.location.y = updated.y;
            v.location.z = updated.z;
        }
    }
}

impl PropertyEditable for PolygonMesh {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        use document::entities::polygon_mesh::SurfaceSmoothType;

        let smooth = match self.smooth_type {
            SurfaceSmoothType::NoSmooth => "None",
            SurfaceSmoothType::Quadratic => "Quadratic",
            SurfaceSmoothType::Cubic => "Cubic",
            SurfaceSmoothType::Bezier => "Bezier",
        };
        let vertex_count = self.vertices.len();
        let current =
            crate::entities::dispatch::prop_current_vertex().min(vertex_count.saturating_sub(1));
        let vertex = self.vertices.get(current);
        let current_vertex = if vertex_count == 0 { 0 } else { current + 1 };
        vec![
            PropSection {
                title: t!("Geometry").into_owned(),
                props: vec![
                    edit_scalar(
                        t!("Current Vertex").as_ref(),
                        "pm_current_vertex",
                        current_vertex as f64,
                    ),
                    edit(
                        t!("Vertex X").as_ref(),
                        "pm_vx",
                        vertex.map_or(0.0, |vertex| vertex.location.x),
                    ),
                    edit(
                        t!("Vertex Y").as_ref(),
                        "pm_vy",
                        vertex.map_or(0.0, |vertex| vertex.location.y),
                    ),
                    edit(
                        t!("Vertex Z").as_ref(),
                        "pm_vz",
                        vertex.map_or(0.0, |vertex| vertex.location.z),
                    ),
                    Property {
                        label: t!("M closed").into_owned(),
                        field: "pm_closed_m",
                        value: PropValue::Choice {
                            selected: if self.is_closed_m() { "Yes" } else { "No" }.to_string(),
                            options: vec!["No".to_string(), "Yes".to_string()],
                        },
                    },
                    Property {
                        label: t!("N closed").into_owned(),
                        field: "pm_closed_n",
                        value: PropValue::Choice {
                            selected: if self.is_closed_n() { "Yes" } else { "No" }.to_string(),
                            options: vec!["No".to_string(), "Yes".to_string()],
                        },
                    },
                    edit_scalar(
                        t!("M density").as_ref(),
                        "pm_smooth_m",
                        self.m_smooth_density as f64,
                    ),
                    edit_scalar(
                        t!("N density").as_ref(),
                        "pm_smooth_n",
                        self.n_smooth_density as f64,
                    ),
                    ro(
                        t!("M vertex count").as_ref(),
                        "pm_m",
                        self.m_vertex_count.to_string(),
                    ),
                    ro(
                        t!("N vertex count").as_ref(),
                        "pm_n",
                        self.n_vertex_count.to_string(),
                    ),
                ],
            },
            PropSection {
                title: t!("Misc").into_owned(),
                props: vec![Property {
                    label: t!("Fit/smooth").into_owned(),
                    field: "pm_smooth",
                    value: PropValue::Choice {
                        selected: smooth.to_string(),
                        options: vec![
                            "None".to_string(),
                            "Quadratic".to_string(),
                            "Cubic".to_string(),
                            "Bezier".to_string(),
                        ],
                    },
                }],
            },
        ]
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        use document::entities::polygon_mesh::{PolygonMeshFlags, SurfaceSmoothType};

        let bool_value = |current: bool| {
            if value == "toggle" {
                Some(!current)
            } else if value.eq_ignore_ascii_case("true") || value.eq_ignore_ascii_case("yes") {
                Some(true)
            } else if value.eq_ignore_ascii_case("false") || value.eq_ignore_ascii_case("no") {
                Some(false)
            } else {
                None
            }
        };
        match field {
            "pm_closed_m" => {
                if let Some(closed) = bool_value(self.is_closed_m()) {
                    self.flags.set(PolygonMeshFlags::CLOSED_M, closed);
                }
            }
            "pm_closed_n" => {
                if let Some(closed) = bool_value(self.is_closed_n()) {
                    self.flags.set(PolygonMeshFlags::CLOSED_N, closed);
                }
            }
            "pm_smooth" => {
                let smooth = match value.trim().to_ascii_uppercase().as_str() {
                    "NONE" => SurfaceSmoothType::NoSmooth,
                    "QUADRATIC" => SurfaceSmoothType::Quadratic,
                    "CUBIC" => SurfaceSmoothType::Cubic,
                    "BEZIER" => SurfaceSmoothType::Bezier,
                    _ => return,
                };
                self.smooth_type = smooth;
                if self.smooth_type != SurfaceSmoothType::NoSmooth {
                    if !(2..=200).contains(&self.m_smooth_density) {
                        self.m_smooth_density = 6;
                    }
                    if !(2..=200).contains(&self.n_smooth_density) {
                        self.n_smooth_density = 6;
                    }
                }
            }
            "pm_smooth_m" => {
                if let Ok(density @ 0..=200) = value.trim().parse::<i16>() {
                    self.m_smooth_density = density;
                }
            }
            "pm_smooth_n" => {
                if let Ok(density @ 0..=200) = value.trim().parse::<i16>() {
                    self.n_smooth_density = density;
                }
            }
            "pm_vx" | "pm_vy" | "pm_vz" => {
                let Some(number) =
                    parse_prop(value, PropKind::Length).filter(|number| number.is_finite())
                else {
                    return;
                };
                let index = crate::entities::dispatch::prop_current_vertex()
                    .min(self.vertices.len().saturating_sub(1));
                if let Some(vertex) = self.vertices.get_mut(index) {
                    match field {
                        "pm_vx" => vertex.location.x = number,
                        "pm_vy" => vertex.location.y = number,
                        "pm_vz" => vertex.location.z = number,
                        _ => {}
                    }
                }
            }
            _ => {}
        }
    }
}

impl Transformable for PolygonMesh {
    fn apply_transform(&mut self, t: &EntityTransform) {
        crate::entities::transform::apply_standard_entity_transform(
            self,
            t,
            |entity, p1, p2| {
                for v in &mut entity.vertices {
                    crate::entities::transform::reflect_xy_point(
                        &mut v.location.x,
                        &mut v.location.y,
                        p1,
                        p2,
                    );
                }
            },
        );
    }
}

// ── PolyfaceMesh (arbitrary faces with 1-based vertex indices) ────────────────

impl RenderConvertible for PolyfaceMesh {
    fn to_render(&self, _document: &document::Document) -> Option<RenderEntity> {
        if self.vertices.is_empty() || self.faces.is_empty() {
            return None;
        }

        Some(RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Lines(Vec::new()),
            snap_pts: vec![],
            tangent_geoms: vec![],
            key_vertices: vec![],
            fill_tris: vec![],
        })
    }
}

impl Grippable for PolyfaceMesh {
    fn grips(&self) -> Vec<GripDef> {
        self.vertices
            .iter()
            .enumerate()
            .map(|(i, v)| {
                square_grip(
                    i,
                    glam::DVec3::new(v.location.x, v.location.y, v.location.z),
                )
            })
            .collect()
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if let Some(v) = self.vertices.get_mut(grip_id) {
            crate::entities::dimension::apply_to_v3(&mut v.location, &apply);
        }
    }
}

impl PropertyEditable for PolyfaceMesh {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        let smooth = match self.smooth_surface {
            document::entities::PolyfaceSmoothType::None => "None",
            document::entities::PolyfaceSmoothType::Quadratic => "Quadratic",
            document::entities::PolyfaceSmoothType::Cubic => "Cubic",
            document::entities::PolyfaceSmoothType::Bezier => "Bezier",
        };
        let first = self.vertices.first();
        vec![
            PropSection {
                title: t!("Geometry").into_owned(),
                props: vec![
                    ro(t!("Vertex").as_ref(), "pfm_vertex", String::new()),
                    ro(
                        t!("Vertex X").as_ref(),
                        "pfm_vx",
                        first
                            .map(|v| format!("{:.4}", v.location.x))
                            .unwrap_or_default(),
                    ),
                    ro(
                        t!("Vertex Y").as_ref(),
                        "pfm_vy",
                        first
                            .map(|v| format!("{:.4}", v.location.y))
                            .unwrap_or_default(),
                    ),
                    ro(
                        t!("Vertex Z").as_ref(),
                        "pfm_vz",
                        first
                            .map(|v| format!("{:.4}", v.location.z))
                            .unwrap_or_default(),
                    ),
                    // Polyface meshes store an explicit vertex/face list rather
                    // than an M×N grid, so the grid-only rows are not applicable.
                    ro(t!("M vertex count").as_ref(), "pfm_m", String::new()),
                    ro(t!("N vertex count").as_ref(), "pfm_n", String::new()),
                    ro(t!("M closed").as_ref(), "pfm_closed_m", String::new()),
                    ro(t!("N closed").as_ref(), "pfm_closed_n", String::new()),
                    ro(t!("M density").as_ref(), "pfm_density_m", String::new()),
                    ro(t!("N density").as_ref(), "pfm_density_n", String::new()),
                    ro(
                        t!("Vertex count").as_ref(),
                        "pfm_v",
                        self.vertices.len().to_string(),
                    ),
                    ro(
                        t!("Face count").as_ref(),
                        "pfm_f",
                        self.faces.len().to_string(),
                    ),
                ],
            },
            PropSection {
                title: t!("Misc").into_owned(),
                props: vec![ro(t!("Fit/smooth").as_ref(), "pfm_smooth", smooth)],
            },
        ]
    }

    fn apply_geom_prop(&mut self, _field: &str, _value: &str) {}
}

impl Transformable for PolyfaceMesh {
    fn apply_transform(&mut self, t: &EntityTransform) {
        crate::entities::transform::apply_standard_entity_transform(
            self,
            t,
            |entity, p1, p2| {
                for v in &mut entity.vertices {
                    crate::entities::transform::reflect_xy_point(
                        &mut v.location.x,
                        &mut v.location.y,
                        p1,
                        p2,
                    );
                }
            },
        );
    }
}

// ── Mesh (SubD mesh) ──────────────────────────────────────────────────────────
//
// Modern subdivision mesh — distinct from PolygonMesh. The render path emits
// the refined per-edge wireframe and triangulates each face into fill_tris so
// solid views draw the same Catmull-Clark surface described by the DWG.

#[derive(Clone)]
pub struct RefinedMesh {
    pub vertices: Vec<[f64; 3]>,
    pub faces: Vec<Vec<usize>>,
    pub creases: std::collections::HashMap<(usize, usize), f64>,
}

pub fn edge_key(a: usize, b: usize) -> (usize, usize) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn mul3(a: [f64; 3], scale: f64) -> [f64; 3] {
    [a[0] * scale, a[1] * scale, a[2] * scale]
}

fn mix3(a: [f64; 3], b: [f64; 3], amount: f64) -> [f64; 3] {
    add3(mul3(a, 1.0 - amount), mul3(b, amount))
}

fn mean_points<'a>(points: impl Iterator<Item = &'a [f64; 3]>) -> [f64; 3] {
    let mut sum = [0.0; 3];
    let mut count = 0usize;
    for point in points {
        sum = add3(sum, *point);
        count += 1;
    }
    if count == 0 {
        sum
    } else {
        mul3(sum, 1.0 / count as f64)
    }
}

fn base_refined_mesh(mesh: &Mesh) -> RefinedMesh {
    let vertices: Vec<[f64; 3]> = mesh.vertices.iter().map(|v| [v.x, v.y, v.z]).collect();
    let faces = mesh
        .faces
        .iter()
        .filter_map(|face| {
            let valid: Vec<usize> = face
                .vertices
                .iter()
                .copied()
                .filter(|&index| index < vertices.len())
                .collect();
            (valid.len() >= 3).then_some(valid)
        })
        .collect();
    let creases = mesh
        .edges
        .iter()
        .filter_map(|edge| {
            // A negative crease ("Always") stays sharp at every level.
            let sharpness = edge.crease.map(|c| if c < 0.0 { f64::INFINITY } else { c })?;
            (edge.start < vertices.len() && edge.end < vertices.len() && sharpness > 0.0)
                .then_some((edge_key(edge.start, edge.end), sharpness))
        })
        .collect();
    RefinedMesh {
        vertices,
        faces,
        creases,
    }
}

fn subdivide_catmull_clark(mesh: &RefinedMesh, blend_crease: bool) -> RefinedMesh {
    use std::collections::{HashMap, HashSet};

    if mesh.faces.is_empty() {
        return mesh.clone();
    }

    let face_points: Vec<[f64; 3]> = mesh
        .faces
        .iter()
        .map(|face| mean_points(face.iter().filter_map(|&index| mesh.vertices.get(index))))
        .collect();

    let mut edge_faces: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    let mut vertex_faces: Vec<Vec<usize>> = vec![Vec::new(); mesh.vertices.len()];
    let mut vertex_edges: Vec<HashSet<(usize, usize)>> = vec![HashSet::new(); mesh.vertices.len()];
    for (face_index, face) in mesh.faces.iter().enumerate() {
        for &vertex in face {
            if let Some(faces) = vertex_faces.get_mut(vertex) {
                faces.push(face_index);
            }
        }
        for corner in 0..face.len() {
            let a = face[corner];
            let b = face[(corner + 1) % face.len()];
            if a == b {
                continue;
            }
            let key = edge_key(a, b);
            edge_faces.entry(key).or_default().push(face_index);
            if let Some(edges) = vertex_edges.get_mut(a) {
                edges.insert(key);
            }
            if let Some(edges) = vertex_edges.get_mut(b) {
                edges.insert(key);
            }
        }
    }

    let vertex_points = refined_vertices(mesh, &face_points, &edge_faces, &vertex_faces, &vertex_edges, blend_crease);


    let mut edge_point_indices = HashMap::with_capacity(edge_faces.len());
    let mut vertices = vertex_points;
    for (&key, adjacent_faces) in &edge_faces {
        let Some((&a, &b)) = mesh.vertices.get(key.0).zip(mesh.vertices.get(key.1)) else {
            continue;
        };
        let midpoint = mul3(add3(a, b), 0.5);
        let smooth = if adjacent_faces.len() == 2 {
            let f0 = face_points[adjacent_faces[0]];
            let f1 = face_points[adjacent_faces[1]];
            mul3(add3(add3(a, b), add3(f0, f1)), 0.25)
        } else {
            midpoint
        };
        let boundary = adjacent_faces.len() != 2;
        let sharpness = mesh.creases.get(&key).copied().unwrap_or(0.0);
        let amount = if boundary {
            1.0
        } else if blend_crease {
            sharpness.clamp(0.0, 1.0)
        } else if sharpness > 0.0 {
            1.0
        } else {
            0.0
        };
        edge_point_indices.insert(key, vertices.len());
        vertices.push(mix3(smooth, midpoint, amount));
    }

    let face_point_start = vertices.len();
    vertices.extend(face_points.iter().copied());
    let mut faces = Vec::new();
    let mut creases = HashMap::new();
    for (face_index, face) in mesh.faces.iter().enumerate() {
        for corner in 0..face.len() {
            let vertex = face[corner];
            let next_key = edge_key(vertex, face[(corner + 1) % face.len()]);
            let prev_key = edge_key(face[(corner + face.len() - 1) % face.len()], vertex);
            let (Some(&next_edge), Some(&prev_edge)) = (
                edge_point_indices.get(&next_key),
                edge_point_indices.get(&prev_key),
            ) else {
                continue;
            };
            faces.push(vec![
                vertex,
                next_edge,
                face_point_start + face_index,
                prev_edge,
            ]);
        }
    }

    for (&key, &sharpness) in &mesh.creases {
        let Some(&edge_point) = edge_point_indices.get(&key) else {
            continue;
        };
        let child_sharpness = (sharpness - 1.0).max(0.0);
        if child_sharpness > 0.0 {
            creases.insert(edge_key(key.0, edge_point), child_sharpness);
            creases.insert(edge_key(edge_point, key.1), child_sharpness);
        }
    }

    RefinedMesh {
        vertices,
        faces,
        creases,
    }
}

/// Where the vertices of `mesh` move to: towards the mean of their faces and
/// edges, held back by the creases that meet there.
fn refined_vertices(
    mesh: &RefinedMesh,
    face_points: &[[f64; 3]],
    edge_faces: &std::collections::HashMap<(usize, usize), Vec<usize>>,
    vertex_faces: &[Vec<usize>],
    vertex_edges: &[std::collections::HashSet<(usize, usize)>],
    blend_crease: bool,
) -> Vec<[f64; 3]> {
    let mut vertex_points = Vec::with_capacity(mesh.vertices.len());
    for (vertex_index, &point) in mesh.vertices.iter().enumerate() {
        let incident_edges = &vertex_edges[vertex_index];
        let incident_faces = &vertex_faces[vertex_index];
        if incident_edges.is_empty() || incident_faces.is_empty() {
            vertex_points.push(point);
            continue;
        }

        let face_average = mean_points(
            incident_faces
                .iter()
                .filter_map(|&index| face_points.get(index)),
        );
        let edge_midpoints: Vec<[f64; 3]> = incident_edges
            .iter()
            .filter_map(|&(a, b)| {
                let other = if a == vertex_index { b } else { a };
                mesh.vertices.get(other).map(|&p| mul3(add3(point, p), 0.5))
            })
            .collect();
        let edge_average = mean_points(edge_midpoints.iter());
        let n = incident_faces.len() as f64;
        let smooth = mul3(
            add3(
                add3(face_average, mul3(edge_average, 2.0)),
                mul3(point, n - 3.0),
            ),
            1.0 / n,
        );

        let mut sharp_neighbours: Vec<(f64, [f64; 3])> = incident_edges
            .iter()
            .filter_map(|&key| {
                let boundary = edge_faces.get(&key).is_some_and(|faces| faces.len() == 1);
                let sharpness = if boundary {
                    f64::INFINITY
                } else {
                    mesh.creases.get(&key).copied().unwrap_or(0.0)
                };
                if sharpness <= 0.0 {
                    return None;
                }
                let other = if key.0 == vertex_index { key.1 } else { key.0 };
                mesh.vertices.get(other).copied().map(|p| (sharpness, p))
            })
            .collect();
        sharp_neighbours.sort_by(|a, b| b.0.total_cmp(&a.0));

        let crease_point = match sharp_neighbours.as_slice() {
            [(_, first), (_, second), ..] => {
                mul3(add3(add3(mul3(point, 6.0), *first), *second), 1.0 / 8.0)
            }
            _ => smooth,
        };
        let corner_point = if sharp_neighbours.len() >= 3 {
            point
        } else {
            crease_point
        };
        let sharpness = sharp_neighbours.get(1).map(|item| item.0).unwrap_or(0.0);
        let amount = if blend_crease {
            sharpness.clamp(0.0, 1.0)
        } else if sharpness > 0.0 {
            1.0
        } else {
            0.0
        };
        vertex_points.push(mix3(smooth, corner_point, amount));
    }
    vertex_points
}

/// The corners of each face, as vertex indices.
pub type FaceLoops = Vec<Vec<usize>>;

/// The crease of each sharpened edge, by its two vertex indices.
pub type EdgeCreases = std::collections::HashMap<(usize, usize), f64>;

/// The cage `mesh` is drawn as at its smoothness level: vertices, face loops and the creases
/// left (infinite for one that stays sharp).
pub fn smoothed_cage(
    mesh: &Mesh,
) -> (Vec<[f64; 3]>, FaceLoops, EdgeCreases) {
    let refined = display_mesh(mesh);
    (refined.vertices, refined.faces, refined.creases)
}

/// The outline of cage part `part` of `mesh` as it is drawn at its smoothness level: the edges
/// around the faces a cage face became, or the edges a cage edge became (those its two faces'
/// regions share), NaN-separated.
pub fn display_part_outline(mesh: &Mesh, part: crate::entities::mesh_edit::Part) -> Vec<[f64; 3]> {
    use crate::entities::mesh_edit::Part;
    use std::collections::HashMap;
    let cage = |a: usize, b: usize| -> Vec<[f64; 3]> {
        [a, b].iter().filter_map(|&i| mesh.vertices.get(i)).map(|v| [v.x, v.y, v.z]).collect()
    };
    let mut refined = base_refined_mesh(mesh);
    // The base mesh drops faces with fewer than three valid corners.
    let valid = |face: &document::entities::MeshFace| face.vertices.iter().filter(|&&v| v < mesh.vertices.len()).count() >= 3;
    let base_index = |f: usize| -> Option<usize> {
        mesh.faces.get(f).filter(|face| valid(face))?;
        Some(mesh.faces[..f].iter().filter(|face| valid(face)).count())
    };
    let cage_faces: Vec<usize> = match part {
        Part::Face(face) => vec![face],
        Part::Edge((a, b)) => (0..mesh.faces.len())
            .filter(|&f| {
                let loop_ = &mesh.faces[f].vertices;
                (0..loop_.len()).any(|k| edge_key(loop_[k], loop_[(k + 1) % loop_.len()]) == edge_key(a, b))
            })
            .collect(),
    };
    let mut ranges: Vec<(usize, usize)> = cage_faces.iter().filter_map(|&f| base_index(f)).map(|i| (i, i + 1)).collect();
    for _ in 0..mesh.subdivision_level.clamp(0, 4) {
        // Each face becomes one quad per corner, in face order.
        let mut starts = Vec::with_capacity(refined.faces.len() + 1);
        let mut total = 0;
        for face in &refined.faces {
            starts.push(total);
            total += face.len();
        }
        starts.push(total);
        refined = subdivide_catmull_clark(&refined, mesh.blend_crease);
        if refined.faces.len() != total {
            ranges.clear();
            break;
        }
        for range in &mut ranges {
            *range = (starts[range.0], starts[range.1]);
        }
    }
    // The edges each region's faces use once: its boundary.
    let boundaries: Vec<HashMap<(usize, usize), (usize, usize)>> = ranges
        .iter()
        .map(|&(start, end)| {
            let mut uses: HashMap<(usize, usize), ((usize, usize), u32)> = HashMap::new();
            for face in &refined.faces[start..end] {
                for k in 0..face.len() {
                    let (a, b) = (face[k], face[(k + 1) % face.len()]);
                    uses.entry(edge_key(a, b)).or_insert(((a, b), 0)).1 += 1;
                }
            }
            uses.into_iter().filter(|(_, (_, n))| *n == 1).map(|(key, (edge, _))| (key, edge)).collect()
        })
        .collect();
    let edges: Vec<(usize, usize)> = match (part, boundaries.as_slice()) {
        (Part::Face(_), [region]) => region.values().copied().collect(),
        (Part::Edge(_), [first, second]) => first.iter().filter(|(key, _)| second.contains_key(key)).map(|(_, e)| *e).collect(),
        (Part::Edge((a, b)), _) => return cage(a, b),
        (Part::Face(face), _) => {
            let loop_ = mesh.faces.get(face).map_or(&[][..], |face| &face.vertices[..]);
            let mut points: Vec<[f64; 3]> =
                loop_.iter().filter_map(|&i| mesh.vertices.get(i)).map(|v| [v.x, v.y, v.z]).collect();
            if let Some(&first) = points.first() {
                points.push(first);
            }
            return points;
        }
    };
    let mut points = Vec::with_capacity(edges.len() * 3);
    for (a, b) in edges {
        if let (Some(&p), Some(&q)) = (refined.vertices.get(a), refined.vertices.get(b)) {
            points.extend([p, q, [f64::NAN; 3]]);
        }
    }
    points
}

pub fn display_mesh(mesh: &Mesh) -> RefinedMesh {
    let mut refined = base_refined_mesh(mesh);
    for _ in 0..mesh.subdivision_level.clamp(0, 4) {
        refined = subdivide_catmull_clark(&refined, mesh.blend_crease);
    }
    refined
}

/// Convert a closed indexed mesh entity to an exact planar-faced B-rep.
/// Open, non-manifold, non-planar, and degenerate meshes return `None` so a
/// modelling command can leave the source untouched.
pub fn closed_mesh_body(entity: &document::EntityType) -> Option<ocs_solid::model::Brep> {
    if let document::EntityType::PolygonMesh(mesh) = entity {
        if !mesh.is_closed_m() || !mesh.is_closed_n() {
            return None;
        }
    }
    let (vertices, faces) = mesh_polygons(entity)?;
    ocs_solid::model::faceted_solid(&vertices, &faces)
}

/// The vertices and face loops (vertex indices) of a MESH, polygon mesh or
/// polyface mesh, as drawn without smoothing.
pub fn mesh_polygons(
    entity: &document::EntityType,
) -> Option<(Vec<[f64; 3]>, FaceLoops)> {
    match entity {
        document::EntityType::Mesh(mesh) => {
            let base = base_refined_mesh(mesh);
            Some((base.vertices, base.faces))
        }
        document::EntityType::PolygonMesh(mesh) => {
            let m = mesh.m_vertex_count.max(0) as usize;
            let n = mesh.n_vertex_count.max(0) as usize;
            let vertices = mesh
                .vertices
                .iter()
                .take(m.saturating_mul(n))
                .map(|vertex| v3(&vertex.location))
                .collect::<Vec<_>>();
            if m < 2 || n < 2 || vertices.len() != m.saturating_mul(n) {
                return None;
            }
            let rows = if mesh.is_closed_m() { m } else { m - 1 };
            let columns = if mesh.is_closed_n() { n } else { n - 1 };
            let mut faces = Vec::with_capacity(rows.saturating_mul(columns));
            for row in 0..rows {
                for column in 0..columns {
                    faces.push(vec![
                        row * n + column,
                        ((row + 1) % m) * n + column,
                        ((row + 1) % m) * n + (column + 1) % n,
                        row * n + (column + 1) % n,
                    ]);
                }
            }
            Some((vertices, faces))
        }
        document::EntityType::PolyfaceMesh(mesh) => {
            let vertices = mesh
                .vertices
                .iter()
                .map(|vertex| v3(&vertex.location))
                .collect::<Vec<_>>();
            let faces = mesh
                .faces
                .iter()
                .filter_map(|face| {
                    let indices = [face.index1, face.index2, face.index3, face.index4]
                        .into_iter()
                        .filter(|index| *index != 0)
                        .map(|index| (index.unsigned_abs() as usize).checked_sub(1))
                        .collect::<Option<Vec<_>>>()?;
                    (indices.len() >= 3).then_some(indices)
                })
                .collect::<Vec<_>>();
            Some((vertices, faces))
        }
        _ => None,
    }
}

/// The part of a mesh on one side of a cut: every face loop clipped to where
/// `side` is positive (`keep_positive`) or negative, rebuilt as a MESH with
/// `common`. The mesh stays open where the cut crossed it. `None` when no face
/// reaches that side.
pub fn clipped_mesh(
    vertices: &[[f64; 3]],
    faces: &[Vec<usize>],
    side: impl Fn([f64; 3]) -> f64,
    keep_positive: bool,
    common: &document::entities::EntityCommon,
) -> Option<Mesh> {
    let sign = if keep_positive { 1.0 } else { -1.0 };
    let distances: Vec<f64> = vertices.iter().map(|&point| sign * side(point)).collect();
    let mut mesh = Mesh::new();
    mesh.common = common.clone();
    let mut welded: std::collections::HashMap<[u64; 3], usize> = Default::default();
    let mut index_of = |mesh: &mut Mesh, point: [f64; 3]| {
        *welded.entry(point.map(f64::to_bits)).or_insert_with(|| {
            mesh.add_vertex(document::types::Vector3::new(point[0], point[1], point[2]))
        })
    };
    for face in faces {
        if face.iter().any(|&index| index >= vertices.len()) {
            continue;
        }
        let mut loop_points = Vec::with_capacity(face.len() + 2);
        for (k, &a) in face.iter().enumerate() {
            let b = face[(k + 1) % face.len()];
            let (da, db) = (distances[a], distances[b]);
            if da >= 0.0 {
                loop_points.push(vertices[a]);
            }
            if (da > 0.0 && db < 0.0) || (da < 0.0 && db > 0.0) {
                let t = da / (da - db);
                let (pa, pb) = (vertices[a], vertices[b]);
                loop_points.push(std::array::from_fn(|axis| {
                    pa[axis] + (pb[axis] - pa[axis]) * t
                }));
            }
        }
        if loop_points.len() < 3 {
            continue;
        }
        let indices = loop_points
            .into_iter()
            .map(|point| index_of(&mut mesh, point))
            .collect::<Vec<_>>();
        mesh.add_face(document::entities::MeshFace::new(indices));
    }
    (!mesh.faces.is_empty()).then_some(mesh)
}

pub fn face_triangle_indices(vertices: &[[f64; 3]], faces: &[Vec<usize>]) -> (Vec<u32>, Vec<usize>) {
    let mut indices = Vec::new();
    let mut triangle_faces = Vec::new();
    for (face_index, face) in faces.iter().enumerate() {
        let polygon: Vec<[f64; 3]> = face
            .iter()
            .filter_map(|&index| vertices.get(index).copied())
            .collect();
        if polygon.len() < 3 {
            continue;
        }
        for triangle in triangulate_planar(&polygon).as_chunks::<3>().0 {
            let mut mapped = [0u32; 3];
            let mut valid = true;
            for corner in 0..3 {
                let Some(local) = polygon.iter().position(|point| *point == triangle[corner])
                else {
                    valid = false;
                    break;
                };
                mapped[corner] = face[local] as u32;
            }
            if valid && mapped[0] != mapped[1] && mapped[1] != mapped[2] && mapped[2] != mapped[0] {
                indices.extend(mapped);
                triangle_faces.push(face_index);
            }
        }
    }
    (indices, triangle_faces)
}

/// Faces meeting at more than this many degrees keep their own shading: a
/// wall stays flat up to its corner, rolling ground stays smooth.
const SHARP_FOLD: f64 = 40.0;

/// The mesh as it is shaded: a vertex is repeated for every group of faces
/// around it that lie flatter than [`SHARP_FOLD`] to each other, and each copy
/// has the area-weighted normal of its own group. Returns the vertices, their
/// normals and the triangles over them.
pub fn shaded_vertices(
    vertices: &[[f64; 3]],
    indices: &[u32],
) -> (Vec<[f64; 3]>, Vec<[f32; 3]>, Vec<u32>) {
    struct Copy {
        facing: glam::DVec3,
        sum: glam::DVec3,
        next: u32,
    }
    const NONE: u32 = u32::MAX;
    let flat_enough = SHARP_FOLD.to_radians().cos();
    let mut shown = vertices.to_vec();
    let mut copies: Vec<Copy> = vertices
        .iter()
        .map(|_| Copy {
            facing: glam::DVec3::ZERO,
            sum: glam::DVec3::ZERO,
            next: NONE,
        })
        .collect();
    let mut shaded = indices.to_vec();
    for triangle in shaded.as_chunks_mut::<3>().0 {
        let [Some(a), Some(b), Some(c)] =
            [0, 1, 2].map(|k| vertices.get(triangle[k] as usize).map(|&p| glam::DVec3::from(p)))
        else {
            continue;
        };
        let weighted = (b - a).cross(c - a);
        let facing = weighted.normalize_or_zero();
        for corner in triangle {
            let mut at = *corner;
            loop {
                let copy = &mut copies[at as usize];
                if copy.facing == glam::DVec3::ZERO {
                    copy.facing = facing;
                }
                if facing == glam::DVec3::ZERO || copy.facing.dot(facing) >= flat_enough {
                    copy.sum += weighted;
                    break;
                }
                if copy.next == NONE {
                    copy.next = shown.len() as u32;
                    at = copy.next;
                    shown.push(vertices[*corner as usize]);
                    copies.push(Copy {
                        facing,
                        sum: weighted,
                        next: NONE,
                    });
                    break;
                }
                at = copy.next;
            }
            *corner = at;
        }
    }
    let normals = copies
        .iter()
        .map(|copy| copy.sum.try_normalize().unwrap_or(glam::DVec3::Z).as_vec3().to_array())
        .collect();
    (shown, normals, shaded)
}

pub fn append_feature_edge(
    edge_verts: &mut Vec<[f32; 3]>,
    edge_verts_low: &mut Vec<[f32; 3]>,
    vertices: &[[f64; 3]],
    a: usize,
    b: usize,
) {
    for index in [a, b] {
        let Some(&[x, y, z]) = vertices.get(index) else {
            continue;
        };
        let high = [x as f32, y as f32, z as f32];
        edge_verts.push(high);
        edge_verts_low.push([
            (x - high[0] as f64) as f32,
            (y - high[1] as f64) as f32,
            (z - high[2] as f64) as f32,
        ]);
    }
}

/// VSEDGESMOOTH's default crease angle in degrees. A mesh edge whose two
/// faces meet flatter than the angle is not drawn in the shaded-with-edges
/// modes, so smooth curved meshes show their outline, not every facet.
pub const DEFAULT_EDGE_SMOOTH: f32 = 1.0;

/// The edges of `faces` worth drawing, each once: boundary edges, edges
/// shared by more than two faces, and those whose two faces meet at more than
/// `edge_smooth` degrees (VSEDGESMOOTH). `shown` says whether a face shows the
/// edge that starts at one of its corners; one face that does is enough.
pub fn crease_edges(
    vertices: &[[f64; 3]],
    faces: &[Vec<usize>],
    shown: impl Fn(usize, usize) -> bool,
    edge_smooth: f32,
) -> Vec<[usize; 2]> {
    let crease = f64::from(edge_smooth.clamp(0.0, 180.0)).to_radians();
    // Newell normals: right for any planar polygon, sane for a warped one.
    let normal = |face: &Vec<usize>| {
        let mut n = glam::DVec3::ZERO;
        for (k, &a) in face.iter().enumerate() {
            let (Some(p), Some(q)) = (vertices.get(a), vertices.get(face[(k + 1) % face.len()]))
            else {
                continue;
            };
            n.x += (p[1] - q[1]) * (p[2] + q[2]);
            n.y += (p[2] - q[2]) * (p[0] + q[0]);
            n.z += (p[0] - q[0]) * (p[1] + q[1]);
        }
        n.normalize_or_zero()
    };
    // One entry per side of a face: its two vertices, then the face. Sorted,
    // the faces that share an edge stand side by side. A terrain has millions
    // of edges, and a list of faces for each took ten times the memory.
    let mut sides: Vec<(u32, u32, u32)> = Vec::with_capacity(faces.iter().map(Vec::len).sum());
    for (index, face) in faces.iter().enumerate() {
        for corner in 0..face.len() {
            let (a, b) = edge_key(face[corner], face[(corner + 1) % face.len()]);
            if b < vertices.len() {
                let hidden = u32::from(!shown(index, corner));
                sides.push((a as u32, b as u32, (index as u32) << 1 | hidden));
            }
        }
    }
    sides.sort_unstable();
    let normals: Vec<glam::DVec3> = if crease > 0.0 {
        faces.iter().map(normal).collect()
    } else {
        Vec::new()
    };
    let cos_crease = crease.cos();
    let folds = |sides: &[(u32, u32, u32)]| match sides {
        [(.., a), (.., b)] if crease > 0.0 => {
            let (a, b) = (normals[(a >> 1) as usize], normals[(b >> 1) as usize]);
            // Faces wound either way: the fold is the smaller angle.
            a == glam::DVec3::ZERO || b == glam::DVec3::ZERO || a.dot(b).abs() < cos_crease
        }
        _ => true,
    };
    sides
        .chunk_by(|p, q| (p.0, p.1) == (q.0, q.1))
        .filter(|sides| sides.iter().any(|side| side.2 & 1 == 0) && folds(sides))
        .map(|sides| [sides[0].0 as usize, sides[0].1 as usize])
        .collect()
}

impl RenderConvertible for Mesh {
    fn to_render(&self, _document: &document::Document) -> Option<RenderEntity> {
        if self.vertices.is_empty() {
            return None;
        }

        // Per-vertex snap tables cost ~56 B/vertex and are retained in every
        // copy of the wire set. On NWD-scale imports (#358: tens of millions
        // of mesh vertices) that is GBs for snap targets far too dense to
        // pick apart on screen — so past this size ship none, which is what
        // PolyfaceMesh / PolygonMesh already do at any size.
        const SNAP_TABLE_MAX_VERTICES: usize = 50_000;
        let (snap_pts, key_vertices) = if self.vertices.len() > SNAP_TABLE_MAX_VERTICES {
            (Vec::new(), Vec::new())
        } else {
            (
                self.vertices
                    .iter()
                    .map(|v| (glam::DVec3::new(v.x, v.y, v.z), SnapHint::Node))
                    .collect(),
                self.vertices.iter().map(|v| [v.x, v.y, v.z]).collect(),
            )
        };

        Some(RenderEntity {
            pick_tris: Vec::new(),
            object: RenderObject::Lines(Vec::new()),
            snap_pts,
            tangent_geoms: vec![],
            key_vertices,
            fill_tris: vec![],
        })
    }
}

impl Grippable for Mesh {
    fn grips(&self) -> Vec<GripDef> {
        Vec::new()
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if let Some(v) = self.vertices.get_mut(grip_id) {
            crate::entities::dimension::apply_to_v3(v, &apply);
        }
    }
}

impl PropertyEditable for Mesh {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        // Watertight when every face edge is shared by exactly two faces
        // (closed manifold). Empty meshes are not watertight.
        let mut edge_use: std::collections::HashMap<(usize, usize), u32> =
            std::collections::HashMap::new();
        for face in &self.faces {
            let vs = &face.vertices;
            for i in 0..vs.len() {
                let a = vs[i];
                let b = vs[(i + 1) % vs.len()];
                let key = if a < b { (a, b) } else { (b, a) };
                *edge_use.entry(key).or_insert(0) += 1;
            }
        }
        let watertight = !self.faces.is_empty() && edge_use.values().all(|&c| c == 2);
        vec![PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                Property {
                    label: t!("Level of Smoothness").into_owned(),
                    field: "msh_subdiv_edit",
                    value: PropValue::EditText(self.subdivision_level.to_string()),
                },
                Property {
                    label: t!("Blend Creases").into_owned(),
                    field: "msh_blend_crease",
                    value: PropValue::BoolToggle {
                        field: "msh_blend_crease",
                        value: self.blend_crease,
                    },
                },
                ro(
                    t!("Number of Faces").as_ref(),
                    "msh_f",
                    self.faces.len().to_string(),
                ),
                ro(
                    t!("Number of Vertices").as_ref(),
                    "msh_v",
                    self.vertices.len().to_string(),
                ),
                ro(
                    t!("Number of Edges").as_ref(),
                    "msh_e",
                    self.edges.len().to_string(),
                ),
                ro(
                    t!("Creased Edges").as_ref(),
                    "msh_creased",
                    self.edges
                        .iter()
                        .filter(|edge| edge.crease.is_some_and(|value| value > 0.0))
                        .count()
                        .to_string(),
                ),
                ro(
                    t!("Override Option").as_ref(),
                    "msh_override",
                    self.override_option.to_string(),
                ),
                ro(
                    t!("Number of Grips").as_ref(),
                    "msh_grips",
                    self.vertices.len().to_string(),
                ),
                ro(
                    t!("Watertight").as_ref(),
                    "msh_watertight",
                    if watertight { "Yes" } else { "No" },
                ),
            ],
        }]
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        match field {
            "msh_subdiv_edit" => {
                if let Some(value) = parse_prop(value, PropKind::Factor) {
                    self.subdivision_level = (value.round() as i32).clamp(0, 4);
                }
            }
            "msh_blend_crease" => {
                self.blend_crease = match value {
                    "toggle" => !self.blend_crease,
                    "On" | "Yes" | "true" | "1" => true,
                    "Off" | "No" | "false" | "0" => false,
                    _ => self.blend_crease,
                };
            }
            _ => {}
        }
    }
}

impl Transformable for Mesh {
    fn apply_transform(&mut self, t: &EntityTransform) {
        crate::entities::transform::apply_standard_entity_transform(
            self,
            t,
            |entity, p1, p2| {
                for v in &mut entity.vertices {
                    crate::entities::transform::reflect_xy_point(&mut v.x, &mut v.y, p1, p2);
                }
            },
        );
    }
}

#[cfg(test)]
mod crease_edge_tests {
    use super::*;

    /// A wall stays flat up to its corner; two slopes of a gentle roll share
    /// one normal at the ridge.
    #[test]
    fn a_sharp_fold_is_shaded_as_two_flat_faces() {
        let fold = |degrees: f64| {
            let (up, along) = degrees.to_radians().sin_cos();
            let vertices = [
                [0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [-1.0, 0.0, 0.0],
                [along, 0.0, up], [along, 1.0, up],
            ];
            let faces = [vec![0, 1, 2, 3], vec![0, 4, 5, 1]];
            let (indices, _) = face_triangle_indices(&vertices, &faces);
            shaded_vertices(&vertices, &indices)
        };
        let (shown, normals, triangles) = fold(90.0);
        assert_eq!((shown.len(), normals.len()), (8, 8));
        for triangle in triangles.as_chunks::<3>().0 {
            let [a, b, c] = [0, 1, 2].map(|k| glam::DVec3::from(shown[triangle[k] as usize]));
            let flat = (b - a).cross(c - a).normalize().as_vec3();
            for corner in triangle {
                let normal = glam::Vec3::from(normals[*corner as usize]);
                assert!(normal.distance(flat) < 1e-6, "{normal} on a face that looks to {flat}");
            }
        }
        let (shown, normals, _) = fold(20.0);
        assert_eq!(shown.len(), 6);
        let lean = -normals[0][0];
        assert!(lean > 0.05 && lean < 20f32.to_radians().sin() - 0.05, "between the two slopes: {lean}");
    }

    /// #1860: an edge between coplanar faces is not drawn; one at a fold is.
    #[test]
    fn flat_shared_edges_hide_and_folds_show() {
        // Two quads side by side in one plane share edge 1–4.
        let flat = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [2.0, 1.0, 0.0],
        ];
        let faces = vec![vec![0, 1, 4, 3], vec![1, 2, 5, 4]];
        let kept = crease_edges(&flat, &faces, |_, _| true, DEFAULT_EDGE_SMOOTH);
        assert!(!kept.contains(&[1, 4]));
        assert_eq!(kept.len(), 6, "the outline stays");
        // The second quad folded up by 90° keeps the shared edge.
        let folded = [
            [0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0],
            [1.0, 0.0, 1.0],
            [0.0, 1.0, 0.0],
            [1.0, 1.0, 0.0],
            [1.0, 1.0, 1.0],
        ];
        let kept = crease_edges(&folded, &faces, |_, _| true, DEFAULT_EDGE_SMOOTH);
        assert!(kept.contains(&[1, 4]));
        // Hidden by one of its two faces it is still drawn, by both it is not.
        let kept = crease_edges(&folded, &faces, |face, corner| (face, corner) != (0, 1), DEFAULT_EDGE_SMOOTH);
        assert!(kept.contains(&[1, 4]));
        let hidden = |face, corner| (face, corner) != (0, 1) && (face, corner) != (1, 3);
        let kept = crease_edges(&folded, &faces, hidden, DEFAULT_EDGE_SMOOTH);
        assert!(!kept.contains(&[1, 4]));
        assert_eq!(kept.len(), 6);
    }
}
