//! What LIST and DBLIST print for one object.

use crate::command::WorkingPlane;
use crate::entities::prompt_values::{angle, area, decimal, length};
use glam::DVec3;
use std::f64::consts::PI;

/// The details LIST and DBLIST print for one object: points in the current
/// UCS, as ID reports them, and numbers in the drawing's units with every
/// place LUPREC and AUPREC ask for, as a prompt default shows them.
pub(super) fn entity_list_details(
    scene: &crate::scene::Scene,
    entity: &document::EntityType,
    plane: WorkingPlane,
) -> String {
    let mut details = entity_list_geometry(entity, plane);
    if let Some(normal) = list_normal(entity).and_then(|normal| tilted_normal(normal, plane)) {
        let [x, y, z] = normal.to_array().map(crate::entities::prompt_values::decimal);
        details.push_str(&format!("\n    {}=({x},{y},{z})", crate::t!("Normal")));
    }
    let measures = [entity_list_style(scene, entity), entity_list_measures(entity)]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("  ");
    if !measures.is_empty() {
        if !details.is_empty() {
            details.push_str("\n    ");
        }
        details.push_str(&measures);
    }
    details
}

/// What a dimension, a hatch or a solid shows by its style, its pattern or its
/// shape, as the Properties panel gives it.
fn entity_list_style(scene: &crate::scene::Scene, entity: &document::EntityType) -> String {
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
            let mut listed = format!(
                "{}={}  {}={}",
                crate::t!("Dimension style"),
                base.style_name,
                crate::t!("Measurement"),
                decimal(measured)
            );
            if let Some(text) = dimension::dimension_text_override(base) {
                listed.push_str(&format!("  {}=\"{text}\"", crate::t!("Text override")));
            }
            listed
        }
        document::EntityType::Hatch(hatch) => {
            let mut listed = format!("{}={}", crate::t!("Pattern name"), hatch.pattern.name);
            if !hatch.is_solid {
                listed.push_str(&format!(
                    "  {}={}  {}={}",
                    crate::t!("Scale"),
                    decimal(hatch.pattern_scale),
                    crate::t!("Angle"),
                    crate::entities::prompt_values::angle(hatch.pattern_angle)
                ));
            }
            listed
        }
        document::EntityType::Solid3D(_) | document::EntityType::Body(_) => scene
            .models
            .meshes
            .get(&entity.common().handle)
            .filter(|mesh| mesh.complete)
            .map(|mesh| format!("{}={}", crate::t!("Volume"), decimal(mesh.metrics.volume)))
            .unwrap_or_default(),
        _ => String::new(),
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
fn entity_list_measures(entity: &document::EntityType) -> String {
    use crate::entities::object::PropValue;
    use crate::entities::traits::EntityTypeOps;
    // The geometry line of these holds them already.
    if matches!(
        entity,
        document::EntityType::Line(_)
            | document::EntityType::Circle(_)
            | document::EntityType::Arc(_)
    ) {
        return String::new();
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
                Some(format!("{}={value}", property.label))
            }
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("  ")
}

fn entity_list_geometry(entity: &document::EntityType, plane: WorkingPlane) -> String {
    Listing { plane }.geometry(entity)
}

/// Writes the places and angles of objects as seen from the working plane.
struct Listing {
    plane: WorkingPlane,
}

impl Listing {
    fn xyz(&self, world: DVec3) -> [String; 3] {
        let p = self.plane.to_local(world);
        [length(p.x), length(p.y), length(p.z)]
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

    /// One line for each point that defines the object.
    fn points(&self, world: &mut dyn Iterator<Item = DVec3>) -> String {
        world
            .map(|point| {
                let [x, y, z] = self.xyz(point);
                format!("({x},{y},{z})")
            })
            .collect::<Vec<_>>()
            .join("\n    ")
    }

    fn counted(&self, count: usize, closed: bool, list: String) -> String {
        let yes_no = if closed { crate::t!("Yes") } else { crate::t!("No") };
        format!(
            "{}={count}  {}={yes_no}\n    {list}",
            crate::t!("Vertices"),
            crate::t!("Closed"),
        )
    }

    /// Curves, text, block references and boundaries; the objects given by
    /// their points are in [`Self::point_geometry`].
    fn geometry(&self, entity: &document::EntityType) -> String {
        match entity {
            document::EntityType::Line(l) => {
                let (start, end) = (world_point(l.start), world_point(l.end));
                let ([x1, y1, z1], [x2, y2, z2]) = (self.xyz(start), self.xyz(end));
                format!(
                    "{}  {}={}",
                    crate::tf!(
                        "from ({},{},{}) to ({},{},{})  len={}",
                        x1,
                        y1,
                        z1,
                        x2,
                        y2,
                        z2,
                        length(start.distance(end))
                    ),
                    crate::t!("Angle"),
                    self.direction(start, end)
                )
            }
            document::EntityType::Circle(c) => {
                let [x, y, z] = self.xyz(ocs_point(c.center, c.normal));
                crate::tf!(
                    "center ({},{},{})  r={}  area={}",
                    x,
                    y,
                    z,
                    length(c.radius),
                    area(PI * c.radius * c.radius)
                )
                .into_owned()
            }
            document::EntityType::Arc(a) => {
                let center = ocs_point(a.center, a.normal);
                let [x, y, z] = self.xyz(center);
                crate::tf!(
                    "center ({},{},{})  r={}  start={} end={}",
                    x,
                    y,
                    z,
                    length(a.radius),
                    self.turned(center, a.start_angle, a.normal),
                    self.turned(center, a.end_angle, a.normal)
                )
                .into_owned()
            }
            document::EntityType::LwPolyline(p) => {
                let mut details = crate::tf!(
                    "{} vertices  closed={}  elevation={}",
                    p.vertices.len(),
                    p.is_closed,
                    length(p.elevation)
                )
                .into_owned();
                for v in &p.vertices {
                    let vertex = document::types::Vector3::new(v.location.x, v.location.y, p.elevation);
                    let [x, y, z] = self.xyz(ocs_point(vertex, p.normal));
                    details.push_str(&format!("\n    ({x},{y},{z})"));
                }
                details
            }
            document::EntityType::Text(t) => {
                let [x, y, z] = self.xyz(ocs_point(t.insertion_point, t.normal));
                crate::tf!(
                    "\"{}\"  h={}  at ({},{})",
                    t.value,
                    length(t.height),
                    x,
                    format!("{y},{z}")
                )
                .into_owned()
            }
            // MTEXT stores its insertion point in world coordinates.
            document::EntityType::MText(t) => {
                let [x, y, z] = self.xyz(world_point(t.insertion_point));
                crate::tf!(
                    "\"{}\"  h={}  at ({},{})",
                    t.value.chars().take(40).collect::<String>(),
                    length(t.height),
                    x,
                    format!("{y},{z}")
                )
                .into_owned()
            }
            document::EntityType::Insert(ins) => self.insert_geometry(ins),
            document::EntityType::AttributeDefinition(a) => format!(
                "{}={}  {}=\"{}\"  {}=\"{}\"\n    {}",
                crate::t!("Tag"),
                a.tag,
                crate::t!("Prompt"),
                a.prompt,
                crate::t!("Default"),
                a.default_value,
                self.points(&mut [ocs_point(a.insertion_point, a.normal)].into_iter())
            ),
            document::EntityType::Wipeout(w) => {
                self.points(&mut w.world_boundary_vertices().into_iter().map(world_point))
            }
            // A spline through points may carry no control points at all.
            document::EntityType::Spline(s) if crate::entities::spline::shows_fit_points(s) => {
                let closed = s.flags.closed || s.flags.periodic;
                format!(
                    "{}={}  {}={}  {}={}\n    {}",
                    crate::t!("Number of fit points"),
                    s.fit_points.len(),
                    crate::t!("Degree"),
                    s.degree,
                    crate::t!("Closed"),
                    if closed { crate::t!("Yes") } else { crate::t!("No") },
                    self.points(&mut s.fit_points.iter().map(|p| world_point(*p)))
                )
            }
            document::EntityType::Spline(s) => format!(
                "{}\n    {}",
                crate::tf!(
                    "{} ctrl pts  degree={}  closed={}",
                    s.control_points.len(),
                    s.degree,
                    s.flags.closed
                ),
                self.points(&mut s.control_points.iter().map(|p| world_point(*p)))
            ),
            // An ellipse stores its center in world coordinates.
            document::EntityType::Ellipse(e) => {
                let [x, y, z] = self.xyz(world_point(e.center));
                crate::tf!(
                    "center ({},{})  major_len={}  ratio={}",
                    x,
                    format!("{y},{z}"),
                    length(e.major_axis_length()),
                    decimal(e.minor_axis_ratio)
                )
                .into_owned()
            }
            _ => self.point_geometry(entity),
        }
    }

    /// A block reference with its scale, its grid and its attributes.
    fn insert_geometry(&self, ins: &document::entities::Insert) -> String {
        let base = ocs_point(ins.insert_point, ins.normal);
        let [x, y, z] = self.xyz(base);
        let mut listed = crate::tf!(
            "block=\"{}\"  at ({},{},{})  scale=({},{},{})  rot={}",
            ins.block_name,
            x,
            y,
            z,
            decimal(ins.x_scale()),
            decimal(ins.y_scale()),
            decimal(ins.z_scale()),
            self.turned(base, ins.rotation, ins.normal)
        )
        .into_owned();
        if ins.column_count > 1 || ins.row_count > 1 {
            listed.push_str(&format!(
                "\n    {}={}  {}={}  {}={}  {}={}",
                crate::t!("Columns"),
                ins.column_count,
                crate::t!("Rows"),
                ins.row_count,
                crate::t!("Column spacing"),
                length(ins.column_spacing),
                crate::t!("Row spacing"),
                length(ins.row_spacing)
            ));
        }
        for attribute in &ins.attributes {
            listed.push_str(&format!("\n    {}=\"{}\"", attribute.tag, attribute.value));
        }
        listed
    }

    /// Objects given by the points that define them.
    fn point_geometry(&self, entity: &document::EntityType) -> String {
        match entity {
            document::EntityType::Point(p) => self.points(&mut [world_point(p.location)].into_iter()),
            document::EntityType::Polyline3D(p) => {
                let vertices = crate::entities::polyline::polyline3d_controls(p);
                let list = self.points(&mut vertices.iter().map(|v| world_point(v.position)));
                self.counted(vertices.len(), p.is_closed(), list)
            }
            document::EntityType::Polyline2D(p) => {
                // The vertices the user placed, not those of a fitted curve.
                let vertices = crate::entities::polyline::defining_vertices(p);
                let list = self.points(&mut vertices.iter().map(|v| {
                    let at = document::types::Vector3::new(v.location.x, v.location.y, p.elevation);
                    ocs_point(at, p.normal)
                }));
                self.counted(vertices.len(), p.is_closed(), list)
            }
            document::EntityType::MLine(m) => {
                let list = self.points(&mut m.vertices.iter().map(|v| world_point(v.position)));
                self.counted(m.vertices.len(), m.is_closed(), list)
            }
            document::EntityType::Leader(l) => {
                self.points(&mut l.vertices.iter().map(|v| world_point(*v)))
            }
            document::EntityType::MultiLeader(m) => {
                let content = &m.context;
                let mut listed = if content.has_text_contents {
                    format!("\"{}\"\n    ", content.text_string)
                } else {
                    String::new()
                };
                listed.push_str(&self.points(
                    &mut content
                        .leader_roots
                        .iter()
                        .flat_map(|root| &root.lines)
                        .flat_map(|line| &line.points)
                        .map(|point| world_point(*point)),
                ));
                listed
            }
            document::EntityType::Table(t) => format!(
                "{}={}  {}={}\n    {}",
                crate::t!("Rows"),
                t.row_count(),
                crate::t!("Columns"),
                t.column_count(),
                self.points(&mut [world_point(t.insertion_point)].into_iter())
            ),
            document::EntityType::Viewport(v) => format!(
                "{}  {}={}  {}={}",
                self.points(&mut [world_point(v.center)].into_iter()),
                crate::t!("Width"),
                length(v.width),
                crate::t!("Height"),
                length(v.height)
            ),
            document::EntityType::PolyfaceMesh(m) => format!(
                "{}={}  {}={}\n    {}",
                crate::t!("Vertices"),
                m.vertices.len(),
                crate::t!("Faces"),
                m.faces.len(),
                self.points(&mut m.vertices.iter().map(|v| world_point(v.location)))
            ),
            document::EntityType::PolygonMesh(m) => format!(
                "{}={} x {}\n    {}",
                crate::t!("Vertices"),
                m.m_vertex_count,
                m.n_vertex_count,
                self.points(&mut m.vertices.iter().map(|v| world_point(v.location)))
            ),
            document::EntityType::Ray(document::entities::Ray { base_point, direction: along, .. })
            | document::EntityType::XLine(document::entities::XLine {
                base_point,
                direction: along,
                ..
            }) => {
                let base = world_point(*base_point);
                format!(
                    "{}  {}={}",
                    self.points(&mut [base].into_iter()),
                    crate::t!("Angle"),
                    self.direction(base, base + world_point(*along))
                )
            }
            document::EntityType::Solid(s) => self.points(
                &mut [s.first_corner, s.second_corner, s.third_corner, s.fourth_corner]
                    .into_iter()
                    .map(|corner| ocs_point(corner, s.normal)),
            ),
            document::EntityType::Face3D(f) => self.points(
                &mut [f.first_corner, f.second_corner, f.third_corner, f.fourth_corner]
                    .into_iter()
                    .map(world_point),
            ),
            _ => String::new(),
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

    fn details(entity: EntityType) -> String {
        let scene = crate::scene::Scene::new();
        entity_list_details(&scene, &entity, WorkingPlane::default())
    }

    #[test]
    fn points_and_rays_are_listed_with_their_place() {
        let mut point = Point::new();
        point.location = Vector3::new(1.0, 2.0, 3.0);
        assert_eq!(details(EntityType::Point(point)), "(1.0000,2.0000,3.0000)");
        let ray = Ray::new(Vector3::new(1.0, 1.0, 0.0), Vector3::new(0.0, 1.0, 0.0));
        let listed = details(EntityType::Ray(ray));
        assert_eq!(listed, "(1.0000,1.0000,0.0000)  Angle=90");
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
        assert!(listed.contains("(2.0000,0.0000,1.0000)"), "{listed}");
        assert!(listed.contains("(2.0000,0.0000,7.0000)"), "{listed}");
        assert!(listed.contains("Normal=("), "{listed}");

        let arc = document::entities::Arc {
            center: Vector3::new(10.0, 5.0, 0.0),
            radius: 5.0,
            start_angle: 270f64.to_radians(),
            end_angle: 90f64.to_radians(),
            normal: front,
            ..Default::default()
        };
        let listed = details(EntityType::Arc(arc));
        assert!(listed.contains("(10.0000,0.0000,5.0000)"), "{listed}");
        assert!(listed.contains("start=270 end=90"), "{listed}");

        let mut insert = document::entities::Insert::new("b", Vector3::new(5.0, 5.0, 0.0));
        insert.rotation = 90f64.to_radians();
        insert.normal = front;
        let listed = details(EntityType::Insert(Box::new(insert)));
        assert!(listed.contains("rot=90"), "{listed}");
    }

    #[test]
    fn a_3d_polyline_is_listed_with_its_vertices_and_length() {
        let polyline = Polyline3D::from_points(vec![
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(3.0, 0.0, 4.0),
            Vector3::new(3.0, 5.0, 4.0),
        ]);
        let listed = details(EntityType::Polyline3D(Box::new(polyline)));
        let lines: Vec<_> = listed.lines().map(str::trim).collect();
        assert_eq!(
            lines,
            [
                "Vertices=3  Closed=No",
                "(0.0000,0.0000,0.0000)",
                "(3.0000,0.0000,4.0000)",
                "(3.0000,5.0000,4.0000)",
                "Length=10.0000",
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
        let lines: Vec<_> = listed.lines().map(str::trim).take(4).collect();
        assert_eq!(
            lines,
            [
                "Vertices=3  Faces=1",
                "(0.0000,0.0000,1.0000)",
                "(4.0000,0.0000,1.0000)",
                "(4.0000,3.0000,2.0000)",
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
        let lines: Vec<_> = listed.lines().map(str::trim).take(4).collect();
        assert_eq!(
            lines,
            [
                "Number of fit points=3  Degree=3  Closed=No",
                "(0.0000,0.0000,0.0000)",
                "(5.0000,5.0000,0.0000)",
                "(10.0000,0.0000,2.0000)",
            ]
        );
    }

    #[test]
    fn dimensions_and_hatches_are_listed_with_what_they_show() {
        use document::entities::{Dimension, DimensionLinear, Hatch};
        let mut scene = crate::scene::Scene::new();
        let list = |scene: &crate::scene::Scene, entity: EntityType| {
            entity_list_details(scene, &entity, WorkingPlane::default())
        };
        scene.session.document.dim_styles.get_mut("Standard").expect("a style").dimlfac = 2.0;
        let mut dim = DimensionLinear::new(Vector3::ZERO, Vector3::new(20.0, 0.0, 0.0));
        dim.base.style_name = "Standard".into();
        let dimension = |dim| EntityType::Dimension(Box::new(Dimension::Linear(dim)));
        assert_eq!(
            list(&scene, dimension(dim.clone())),
            "Dimension style=Standard  Measurement=40.0000"
        );
        dim.base.user_text = Some("<> mm".into());
        assert_eq!(
            list(&scene, dimension(dim)),
            "Dimension style=Standard  Measurement=40.0000  Text override=\"<> mm\""
        );

        let mut hatch = Hatch::new();
        hatch.is_solid = false;
        hatch.pattern.name = "ANSI31".into();
        hatch.pattern_scale = 3.0;
        let listed = list(&scene, EntityType::Hatch(Box::new(hatch)));
        assert!(listed.starts_with("Pattern name=ANSI31  Scale=3.0000  Angle=0"), "{listed}");
    }

    #[test]
    fn a_block_reference_is_listed_with_its_attributes_and_grid() {
        use document::entities::{AttributeDefinition, AttributeEntity, Insert};
        let mut insert = Insert::new("DOOR", Vector3::new(1.0, 2.0, 0.0));
        insert.column_count = 3;
        insert.column_spacing = 6.0;
        insert.attributes.push(AttributeEntity::new("WIDTH".into(), "900".into()));
        let listed = details(EntityType::Insert(Box::new(insert)));
        let lines: Vec<_> = listed.lines().map(str::trim).skip(1).collect();
        assert_eq!(lines[1..], ["WIDTH=\"900\""]);
        assert!(lines[0].starts_with("Columns=3  Rows=1  Column spacing=6.0000"), "{listed}");

        let mut definition =
            AttributeDefinition::new("WIDTH".into(), "Door width".into(), "800".into());
        definition.insertion_point = Vector3::new(4.0, 5.0, 0.0);
        let listed = details(EntityType::AttributeDefinition(definition.into()));
        let lines: Vec<_> = listed.lines().map(str::trim).collect();
        assert_eq!(
            lines[..2],
            [
                "Tag=WIDTH  Prompt=\"Door width\"  Default=\"800\"",
                "(4.0000,5.0000,0.0000)",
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
        assert!(listed.contains("(5.0000,2.0000,"), "{listed}");
        assert!(!listed.contains("(-5.0000"), "{listed}");
    }
}
