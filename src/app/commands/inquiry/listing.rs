//! What LIST and DBLIST print for one object.

use crate::command::WorkingPlane;
use crate::entities::prompt_values::{angle, area, decimal, length};
use glam::DVec3;
use std::f64::consts::PI;

/// One property of a listed object: its label and its value. A label that
/// starts with a space belongs under the row before it.
type Row = (String, String);

fn row(label: impl Into<String>, value: impl Into<String>) -> Row {
    (label.into(), value.into())
}

/// What LIST and DBLIST print for one object: its type, then one property per
/// line with the values in one column. Points are in the current UCS, as ID
/// reports them, and numbers in the drawing's units with every place LUPREC
/// and AUPREC ask for, as a prompt default shows them.
pub(super) fn entity_listing(
    scene: &crate::scene::Scene,
    entity: &document::EntityType,
    plane: WorkingPlane,
) -> String {
    let common = entity.common();
    let linetype = if common.linetype.is_empty() { "ByLayer" } else { &common.linetype };
    let mut rows = vec![
        row(crate::t!("Handle"), format!("{:X}", common.handle.value())),
        row(crate::t!("Layer"), common.layer.clone()),
        row(crate::t!("Color"), crate::entities::common::color_label(common.color)),
        row(crate::t!("Linetype"), linetype),
    ];
    rows.extend(entity_rows(scene, entity, plane));
    let mut listed = crate::entities::names::dxf_name(entity).to_string();
    // A very long attribute tag does not push every value to the right.
    let column = rows.iter().map(|(label, _)| columns(label)).max().unwrap_or(0).min(28) + 3;
    for (label, value) in rows {
        let pad = " ".repeat(column.saturating_sub(columns(&label) + 1).max(1));
        let line = format!("\n    {label}:{pad}{}", value.replace(['\r', '\n'], " "));
        listed.push_str(line.trim_end());
    }
    listed
}

/// The cells `text` takes in a fixed-width font: East Asian letters take two.
fn columns(text: &str) -> usize {
    let wide = |c: char| matches!(c as u32, 0x1100..=0x115F | 0x2E80..=0xA4CF | 0xAC00..=0xD7A3 | 0xF900..=0xFAFF | 0xFF00..=0xFF60);
    text.chars().map(|c| if wide(c) { 2 } else { 1 }).sum()
}

/// The properties that depend on the kind of the object.
fn entity_rows(
    scene: &crate::scene::Scene,
    entity: &document::EntityType,
    plane: WorkingPlane,
) -> Vec<Row> {
    let listing = Listing { plane, document: &scene.session.document };
    let mut rows = listing.geometry(entity);
    if let Some(normal) = list_normal(entity).and_then(|normal| tilted_normal(normal, plane)) {
        rows.push(row(crate::t!("Normal"), along_axes(normal.to_array().map(decimal))));
    }
    rows.extend(entity_list_style(scene, entity));
    rows.extend(entity_list_measures(entity));
    rows
}

/// Three values along the axes, written as ID writes a point.
fn along_axes([x, y, z]: [String; 3]) -> String {
    format!("X = {x}  Y = {y}  Z = {z}")
}

fn yes_no(yes: bool) -> std::borrow::Cow<'static, str> {
    if yes { crate::t!("Yes") } else { crate::t!("No") }
}

/// What a dimension, a hatch or a solid shows by its style, its pattern or its
/// shape, as the Properties panel gives it.
fn entity_list_style(scene: &crate::scene::Scene, entity: &document::EntityType) -> Vec<Row> {
    use crate::entities::dimension;
    match entity {
        document::EntityType::Dimension(dim) => {
            let document = &scene.session.document;
            let base = dim.base();
            let style = document
                .dim_styles
                .get(&base.style_name)
                .map(|style| dimension::resolved_dimension_style(style, dim, document));
            let measured = dimension::displayed_measurement(dim, style.as_ref());
            let mut rows = vec![
                row(crate::t!("Dimension style"), base.style_name.clone()),
                row(crate::t!("Measurement"), decimal(measured)),
            ];
            if let Some(text) = dimension::dimension_text_override(base) {
                rows.push(row(crate::t!("Text override"), text.to_string()));
            }
            rows
        }
        document::EntityType::Hatch(hatch) => {
            let mut rows = vec![row(crate::t!("Pattern name"), hatch.pattern.name.clone())];
            if !hatch.is_solid {
                rows.push(row(crate::t!("Scale"), decimal(hatch.pattern_scale)));
                rows.push(row(crate::t!("Angle"), angle(hatch.pattern_angle)));
            }
            rows
        }
        document::EntityType::Solid3D(_) | document::EntityType::Body(_) => scene
            .models
            .meshes
            .get(&entity.common().handle)
            .filter(|mesh| mesh.complete)
            .map(|mesh| row(crate::t!("Volume"), decimal(mesh.metrics.volume)))
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// The normal of a flat object that LIST describes by points and angles.
fn list_normal(entity: &document::EntityType) -> Option<document::types::Vector3> {
    use document::EntityType;
    match entity {
        EntityType::Circle(c) => Some(c.normal),
        EntityType::Arc(a) => Some(a.normal),
        EntityType::Ellipse(e) => Some(e.normal),
        EntityType::LwPolyline(p) => Some(p.normal),
        EntityType::Polyline2D(p) => Some(p.normal),
        EntityType::Text(t) => Some(t.normal),
        EntityType::MText(t) => Some(t.normal),
        EntityType::Insert(i) => Some(i.normal),
        _ => None,
    }
}

/// `normal` in the UCS, when its plane is not parallel to the UCS XY plane.
fn tilted_normal(normal: document::types::Vector3, plane: WorkingPlane) -> Option<DVec3> {
    let normal = plane.vector_to_local(world_point(normal)).try_normalize()?;
    (normal.z.abs() < 1.0 - 1e-9).then_some(normal)
}

/// The computed values of an object, as the Properties panel shows them:
/// lengths and areas.
fn entity_list_measures(entity: &document::EntityType) -> Vec<Row> {
    use crate::entities::object::PropValue;
    use crate::entities::traits::EntityTypeOps;
    // The geometry of these holds them already.
    if matches!(
        entity,
        document::EntityType::Line(_)
            | document::EntityType::Circle(_)
            | document::EntityType::Arc(_)
    ) {
        return Vec::new();
    }
    let wanted = [
        crate::t!("Length"),
        crate::t!("Total length"),
        crate::t!("Perimeter"),
        crate::t!("Area"),
    ];
    entity
        .geometry_properties(&[])
        .iter()
        .flat_map(|section| &section.props)
        .filter(|property| wanted.iter().any(|label| *label == property.label))
        .filter_map(|property| match &property.value {
            PropValue::ReadOnly(value) if !value.is_empty() => {
                Some(row(property.label.clone(), value.clone()))
            }
            _ => None,
        })
        .collect()
}

/// Writes the places and angles of objects as seen from the working plane.
struct Listing<'a> {
    plane: WorkingPlane,
    document: &'a document::Document,
}

impl Listing<'_> {
    fn place(&self, world: DVec3) -> String {
        along_axes(self.plane.to_local(world).to_array().map(length))
    }

    /// A direction in the UCS XY plane, counted as DIST counts its angle.
    fn direction(&self, from: DVec3, to: DVec3) -> String {
        angle(crate::modules::draw::inquiry::dist::measure(self.plane, from, to).angle_xy)
    }

    /// An angle in the plane of an object. Out of a plane that is not parallel to
    /// the UCS XY plane it has no such direction, and is given as it is stored.
    fn turned(&self, at: DVec3, stored: f64, normal: document::types::Vector3) -> String {
        if tilted_normal(normal, self.plane).is_some() {
            angle(stored)
        } else {
            self.direction(at, at + ocs_direction(stored, normal))
        }
    }

    /// The points that define the object: how many, then one numbered row each.
    fn points(
        &self,
        label: impl Into<String>,
        world: impl Iterator<Item = DVec3>,
    ) -> Vec<Row> {
        let places: Vec<String> = world.map(|point| self.place(point)).collect();
        let mut rows = vec![row(label, places.len().to_string())];
        rows.extend(places.into_iter().enumerate().map(|(n, place)| row(format!("  {}", n + 1), place)));
        rows
    }

    /// Curves, text, block references and boundaries; the objects given by
    /// their points are in [`Self::point_geometry`].
    fn geometry(&self, entity: &document::EntityType) -> Vec<Row> {
        match entity {
            document::EntityType::Line(l) => {
                let (start, end) = (world_point(l.start), world_point(l.end));
                vec![
                    row(crate::t!("Start point"), self.place(start)),
                    row(crate::t!("End point"), self.place(end)),
                    row(crate::t!("Length"), length(start.distance(end))),
                    row(crate::t!("Angle"), self.direction(start, end)),
                ]
            }
            document::EntityType::Circle(c) => vec![
                row(crate::t!("Center"), self.place(ocs_point(c.center, c.normal))),
                row(crate::t!("Radius"), length(c.radius)),
                row(crate::t!("Area"), area(PI * c.radius * c.radius)),
            ],
            document::EntityType::Arc(a) => {
                let center = ocs_point(a.center, a.normal);
                vec![
                    row(crate::t!("Center"), self.place(center)),
                    row(crate::t!("Radius"), length(a.radius)),
                    row(crate::t!("Start angle"), self.turned(center, a.start_angle, a.normal)),
                    row(crate::t!("End angle"), self.turned(center, a.end_angle, a.normal)),
                ]
            }
            document::EntityType::LwPolyline(p) => {
                let mut rows = vec![
                    row(crate::t!("Closed"), yes_no(p.is_closed)),
                    row(crate::t!("Elevation"), length(p.elevation)),
                ];
                rows.extend(self.points(crate::t!("Vertices"), p.vertices.iter().map(|v| {
                    let vertex = document::types::Vector3::new(v.location.x, v.location.y, p.elevation);
                    ocs_point(vertex, p.normal)
                })));
                rows
            }
            document::EntityType::Text(t) => vec![
                row(crate::t!("Contents"), t.value.clone()),
                row(crate::t!("Height"), length(t.height)),
                row(crate::t!("Position"), self.place(ocs_point(t.insertion_point, t.normal))),
            ],
            // MTEXT stores its insertion point in world coordinates.
            document::EntityType::MText(t) => vec![
                row(crate::t!("Contents"), t.value.clone()),
                row(crate::t!("Height"), length(t.height)),
                row(crate::t!("Position"), self.place(world_point(t.insertion_point))),
            ],
            document::EntityType::Insert(ins) => self.insert_geometry(ins),
            document::EntityType::AttributeDefinition(a) => vec![
                row(crate::t!("Tag"), a.tag.clone()),
                row(crate::t!("Prompt"), a.prompt.clone()),
                row(crate::t!("Default"), a.default_value.clone()),
                row(crate::t!("Position"), self.place(ocs_point(a.insertion_point, a.normal))),
            ],
            document::EntityType::Wipeout(w) => self.points(
                crate::t!("Vertices"),
                w.world_boundary_vertices().into_iter().map(world_point),
            ),
            document::EntityType::Spline(s) => {
                let mut rows = vec![
                    row(crate::t!("Degree"), s.degree.to_string()),
                    row(crate::t!("Closed"), yes_no(s.flags.closed || s.flags.periodic)),
                ];
                // A spline through points may carry no control points at all.
                let (label, points) = if crate::entities::spline::shows_fit_points(s) {
                    (crate::t!("Number of fit points"), &s.fit_points)
                } else {
                    (crate::t!("Number of control points"), &s.control_points)
                };
                rows.extend(self.points(label, points.iter().map(|p| world_point(*p))));
                rows
            }
            // An ellipse stores its center in world coordinates.
            document::EntityType::Ellipse(e) => vec![
                row(crate::t!("Center"), self.place(world_point(e.center))),
                row(crate::t!("Major radius"), length(e.major_axis_length())),
                row(crate::t!("Radius ratio"), decimal(e.minor_axis_ratio)),
            ],
            _ => self.point_geometry(entity),
        }
    }

    /// The name of the block a reference shows. A dynamic block whose
    /// parameters were changed shows an anonymous copy of its definition.
    fn block_name(&self, ins: &document::entities::Insert) -> String {
        let definition = self
            .document
            .dynamic_definition_for_insert(ins.common.handle)
            .and_then(|block| self.document.block_records.iter().find(|r| r.handle == block));
        match definition {
            Some(block) if !block.name.eq_ignore_ascii_case(&ins.block_name) => {
                format!("{} ({})", block.name, ins.block_name)
            }
            _ => ins.block_name.clone(),
        }
    }

    /// A block reference with its scale, its grid and its attributes.
    fn insert_geometry(&self, ins: &document::entities::Insert) -> Vec<Row> {
        let base = ocs_point(ins.insert_point, ins.normal);
        let scale = [ins.x_scale(), ins.y_scale(), ins.z_scale()].map(decimal);
        let mut rows = vec![
            row(crate::t!("Block"), self.block_name(ins)),
            row(crate::t!("Position"), self.place(base)),
            row(crate::t!("Scale"), along_axes(scale)),
            row(crate::t!("Rotation"), self.turned(base, ins.rotation, ins.normal)),
        ];
        if ins.column_count > 1 || ins.row_count > 1 {
            rows.extend([
                row(crate::t!("Columns"), ins.column_count.to_string()),
                row(crate::t!("Rows"), ins.row_count.to_string()),
                row(crate::t!("Column spacing"), length(ins.column_spacing)),
                row(crate::t!("Row spacing"), length(ins.row_spacing)),
            ]);
        }
        if !ins.attributes.is_empty() {
            rows.push(row(crate::t!("Attributes"), ins.attributes.len().to_string()));
            rows.extend(ins.attributes.iter().map(|a| row(format!("  {}", a.tag), a.value.clone())));
        }
        rows
    }

    /// Objects given by the points that define them.
    fn point_geometry(&self, entity: &document::EntityType) -> Vec<Row> {
        let vertices = crate::t!("Vertices");
        let closed = |closed: bool, points: Vec<Row>| {
            std::iter::once(row(crate::t!("Closed"), yes_no(closed))).chain(points).collect()
        };
        match entity {
            document::EntityType::Point(p) => {
                vec![row(crate::t!("Position"), self.place(world_point(p.location)))]
            }
            document::EntityType::Polyline3D(p) => {
                let controls = crate::entities::polyline::polyline3d_controls(p);
                let points = controls.iter().map(|v| world_point(v.position));
                closed(p.is_closed(), self.points(vertices, points))
            }
            document::EntityType::Polyline2D(p) => {
                // The vertices the user placed, not those of a fitted curve.
                let defining = crate::entities::polyline::defining_vertices(p);
                let points = defining.iter().map(|v| {
                    let at = document::types::Vector3::new(v.location.x, v.location.y, p.elevation);
                    ocs_point(at, p.normal)
                });
                closed(p.is_closed(), self.points(vertices, points))
            }
            document::EntityType::MLine(m) => {
                let points = m.vertices.iter().map(|v| world_point(v.position));
                closed(m.is_closed(), self.points(vertices, points))
            }
            document::EntityType::Leader(l) => {
                self.points(vertices, l.vertices.iter().map(|v| world_point(*v)))
            }
            document::EntityType::MultiLeader(m) => {
                let content = &m.context;
                let text = content
                    .has_text_contents
                    .then(|| row(crate::t!("Contents"), content.text_string.clone()));
                let points = content
                    .leader_roots
                    .iter()
                    .flat_map(|root| &root.lines)
                    .flat_map(|line| &line.points)
                    .map(|point| world_point(*point));
                text.into_iter().chain(self.points(vertices, points)).collect()
            }
            document::EntityType::Table(t) => vec![
                row(crate::t!("Rows"), t.row_count().to_string()),
                row(crate::t!("Columns"), t.column_count().to_string()),
                row(crate::t!("Position"), self.place(world_point(t.insertion_point))),
            ],
            document::EntityType::Viewport(v) => vec![
                row(crate::t!("Center"), self.place(world_point(v.center))),
                row(crate::t!("Width"), length(v.width)),
                row(crate::t!("Height"), length(v.height)),
            ],
            document::EntityType::PolyfaceMesh(m) => {
                let points = m.vertices.iter().map(|v| world_point(v.location));
                let faces = row(crate::t!("Faces"), m.faces.len().to_string());
                std::iter::once(faces).chain(self.points(vertices, points)).collect()
            }
            document::EntityType::PolygonMesh(m) => {
                let mut rows = self.points(vertices, m.vertices.iter().map(|v| world_point(v.location)));
                rows[0].1 = format!("{} x {}", m.m_vertex_count, m.n_vertex_count);
                rows
            }
            document::EntityType::Ray(document::entities::Ray { base_point, direction: along, .. })
            | document::EntityType::XLine(document::entities::XLine {
                base_point,
                direction: along,
                ..
            }) => {
                let base = world_point(*base_point);
                vec![
                    row(crate::t!("Base point"), self.place(base)),
                    row(crate::t!("Angle"), self.direction(base, base + world_point(*along))),
                ]
            }
            document::EntityType::Solid(s) => self.points(
                vertices,
                [s.first_corner, s.second_corner, s.third_corner, s.fourth_corner]
                    .into_iter()
                    .map(|corner| ocs_point(corner, s.normal)),
            ),
            document::EntityType::Face3D(f) => self.points(
                vertices,
                [f.first_corner, f.second_corner, f.third_corner, f.fourth_corner]
                    .into_iter()
                    .map(world_point),
            ),
            _ => Vec::new(),
        }
    }
}

pub(super) fn world_point(p: document::types::Vector3) -> DVec3 {
    DVec3::new(p.x, p.y, p.z)
}

/// A point stored in the object coordinate system of `normal`, in world
/// coordinates.
fn ocs_point(p: document::types::Vector3, normal: document::types::Vector3) -> DVec3 {
    let (x, y, z) = crate::entities::transform::ocs_point_to_wcs(
        (p.x, p.y, p.z),
        (normal.x, normal.y, normal.z),
    );
    DVec3::new(x, y, z)
}

/// The world direction at `angle` in the object coordinate plane of `normal`.
fn ocs_direction(angle: f64, normal: document::types::Vector3) -> DVec3 {
    let (ax, ay) = crate::entities::transform::ocs_axes((normal.x, normal.y, normal.z));
    let (cos, sin) = (angle.cos(), angle.sin());
    DVec3::new(ax.0, ax.1, ax.2) * cos + DVec3::new(ay.0, ay.1, ay.2) * sin
}

#[cfg(test)]
mod list_details_tests {
    use super::*;
    use document::entities::{EntityType, Point, Polyline3D, Ray, Solid};
    use document::types::Vector3;

    /// The rows of the object's own properties, without the padding.
    fn rows_in(scene: &crate::scene::Scene, entity: &EntityType) -> Vec<String> {
        let listed = entity_listing(scene, entity, WorkingPlane::default());
        let words = |line: &str| line.split_whitespace().collect::<Vec<_>>().join(" ");
        listed.lines().skip(5).map(words).collect()
    }

    fn rows(entity: EntityType) -> Vec<String> {
        rows_in(&crate::scene::Scene::new(), &entity)
    }

    fn details(entity: EntityType) -> String {
        rows(entity).join("\n")
    }

    /// One property per line, with the values in one column.
    #[test]
    fn the_values_of_a_listing_line_up() {
        let mut circle = document::entities::Circle { radius: 2.0, ..Default::default() };
        circle.common.layer = "Walls".into();
        let entity = EntityType::Circle(circle);
        let listed = entity_listing(&crate::scene::Scene::new(), &entity, WorkingPlane::default());
        let lines: Vec<_> = listed.lines().collect();
        assert_eq!(lines[0], "CIRCLE");
        assert_eq!(lines[2], "    Layer:     Walls");
        assert_eq!(lines[3], "    Color:     ByLayer");
        assert_eq!(lines[6], "    Radius:    2.0000");
        assert_eq!(columns("半径"), 4);
    }

    #[test]
    fn points_and_rays_are_listed_with_their_place() {
        let mut point = Point::new();
        point.location = Vector3::new(1.0, 2.0, 3.0);
        assert_eq!(details(EntityType::Point(point)), "Position: X = 1.0000 Y = 2.0000 Z = 3.0000");
        let ray = Ray::new(Vector3::new(1.0, 1.0, 0.0), Vector3::new(0.0, 1.0, 0.0));
        let listed = details(EntityType::Ray(ray));
        assert_eq!(listed, "Base point: X = 1.0000 Y = 1.0000 Z = 0.0000\nAngle: 90");
    }

    /// Objects drawn in a vertical plane show their heights and angles.
    #[test]
    fn objects_in_a_vertical_plane_are_listed_with_their_height() {
        let front = Vector3::new(0.0, -1.0, 0.0);
        let mut polyline = document::entities::LwPolyline::from_points(vec![
            document::types::Vector2::new(2.0, 1.0),
            document::types::Vector2::new(2.0, 7.0),
        ]);
        polyline.normal = front;
        let listed = details(EntityType::LwPolyline(polyline));
        assert!(listed.contains("X = 2.0000 Y = 0.0000 Z = 1.0000"), "{listed}");
        assert!(listed.contains("X = 2.0000 Y = 0.0000 Z = 7.0000"), "{listed}");
        assert!(listed.contains("Normal: X = "), "{listed}");

        let arc = document::entities::Arc {
            center: Vector3::new(10.0, 5.0, 0.0),
            radius: 5.0,
            start_angle: 270f64.to_radians(),
            end_angle: 90f64.to_radians(),
            normal: front,
            ..Default::default()
        };
        let listed = details(EntityType::Arc(arc));
        assert!(listed.contains("X = 10.0000 Y = 0.0000 Z = 5.0000"), "{listed}");
        assert!(listed.contains("Start angle: 270\nEnd angle: 90"), "{listed}");

        let mut insert = document::entities::Insert::new("b", Vector3::new(5.0, 5.0, 0.0));
        insert.rotation = 90f64.to_radians();
        insert.normal = front;
        let listed = details(EntityType::Insert(Box::new(insert)));
        assert!(listed.contains("Rotation: 90"), "{listed}");
    }

    #[test]
    fn a_3d_polyline_is_listed_with_its_vertices_and_length() {
        let polyline = Polyline3D::from_points(vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(3.0, 0.0, 4.0),
            Vector3::new(3.0, 5.0, 4.0),
        ]);
        let listed = details(EntityType::Polyline3D(Box::new(polyline)));
        let lines: Vec<_> = listed.lines().collect();
        assert_eq!(
            lines,
            [
                "Closed: No",
                "Vertices: 3",
                "1: X = 0.0000 Y = 0.0000 Z = 0.0000",
                "2: X = 3.0000 Y = 0.0000 Z = 4.0000",
                "3: X = 3.0000 Y = 5.0000 Z = 4.0000",
                "Length: 10.0000",
            ]
        );
    }

    #[test]
    fn a_polyface_mesh_is_listed_with_its_name_and_vertices() {
        let mut mesh = document::entities::PolyfaceMesh::new();
        mesh.add_vertex_xyz(0.0, 0.0, 1.0);
        mesh.add_vertex_xyz(4.0, 0.0, 1.0);
        mesh.add_vertex_xyz(4.0, 3.0, 2.0);
        mesh.add_triangle(1, 2, 3);
        let entity = EntityType::PolyfaceMesh(Box::new(mesh));
        assert_eq!(crate::entities::names::dxf_name(&entity), "POLYFACEMESH");
        let listed = details(entity);
        let lines: Vec<_> = listed.lines().take(5).collect();
        assert_eq!(
            lines,
            [
                "Faces: 1",
                "Vertices: 3",
                "1: X = 0.0000 Y = 0.0000 Z = 1.0000",
                "2: X = 4.0000 Y = 0.0000 Z = 1.0000",
                "3: X = 4.0000 Y = 3.0000 Z = 2.0000",
            ]
        );
    }

    #[test]
    fn a_spline_is_listed_with_the_points_it_was_drawn_through() {
        let mut spline = document::entities::Spline::new();
        spline.degree = 3;
        spline.fit_points = vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(5.0, 5.0, 0.0),
            Vector3::new(10.0, 0.0, 2.0),
        ];
        let listed = details(EntityType::Spline(Box::new(spline)));
        let lines: Vec<_> = listed.lines().take(6).collect();
        assert_eq!(
            lines,
            [
                "Degree: 3",
                "Closed: No",
                "Number of fit points: 3",
                "1: X = 0.0000 Y = 0.0000 Z = 0.0000",
                "2: X = 5.0000 Y = 5.0000 Z = 0.0000",
                "3: X = 10.0000 Y = 0.0000 Z = 2.0000",
            ]
        );
    }

    #[test]
    fn dimensions_and_hatches_are_listed_with_what_they_show() {
        use document::entities::{Dimension, DimensionLinear, Hatch};
        let mut scene = crate::scene::Scene::new();
        let list = |scene: &crate::scene::Scene, entity: EntityType| rows_in(scene, &entity);
        scene.session.document.dim_styles.get_mut("Standard").expect("a style").dimlfac = 2.0;
        let mut dim = DimensionLinear::new(Vector3::ZERO, Vector3::new(20.0, 0.0, 0.0));
        dim.base.style_name = "Standard".into();
        let dimension = |dim| EntityType::Dimension(Box::new(Dimension::Linear(dim)));
        assert_eq!(
            list(&scene, dimension(dim.clone())),
            ["Dimension style: Standard", "Measurement: 40.0000"]
        );
        dim.base.user_text = Some("<> mm".into());
        assert_eq!(
            list(&scene, dimension(dim)),
            ["Dimension style: Standard", "Measurement: 40.0000", "Text override: <> mm"]
        );

        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.pattern.name = "ANSI31".into();
        hatch.pattern_scale = 3.0;
        let listed = list(&scene, EntityType::Hatch(Box::new(hatch)));
        assert_eq!(listed[..3], ["Pattern name: ANSI31", "Scale: 3.0000", "Angle: 0"]);
    }

    #[test]
    fn a_block_reference_is_listed_with_its_attributes_and_grid() {
        use document::entities::{AttributeDefinition, AttributeEntity, Insert};
        let mut insert = Insert::new("DOOR", Vector3::new(1.0, 2.0, 0.0));
        insert.column_count = 3;
        insert.column_spacing = 6.0;
        insert.attributes.push(AttributeEntity::new("WIDTH".into(), "900".into()));
        let lines = rows(EntityType::Insert(Box::new(insert)));
        assert_eq!(lines[0], "Block: DOOR");
        assert_eq!(lines[4..7], ["Columns: 3", "Rows: 1", "Column spacing: 6.0000"]);
        assert_eq!(lines[8..], ["Attributes: 1", "WIDTH: 900"]);

        let mut definition =
            AttributeDefinition::new("WIDTH".into(), "Door width".into(), "800".into());
        definition.insertion_point = Vector3::new(4.0, 5.0, 0.0);
        assert_eq!(
            rows(EntityType::AttributeDefinition(definition.into()))[..4],
            [
                "Tag: WIDTH",
                "Prompt: Door width",
                "Default: 800",
                "Position: X = 4.0000 Y = 5.0000 Z = 0.0000",
            ]
        );
    }

    /// Corners of an object facing down are listed where they are.
    #[test]
    fn a_solid_facing_down_is_listed_in_the_ucs() {
        let mut solid = Solid::new(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(-5.0, 0.0, 0.0),
            Vector3::new(0.0, 2.0, 0.0),
            Vector3::new(-5.0, 2.0, 0.0),
        );
        solid.normal = Vector3::new(0.0, 0.0, -1.0);
        let listed = details(EntityType::Solid(Box::new(solid)));
        assert!(listed.contains("X = 5.0000 Y = 2.0000"), "{listed}");
        assert!(!listed.contains("X = -5.0000"), "{listed}");
    }
}
