use super::*;
use crate::scene::{block_distance_parameter as distance, Scene};
use document::entities::Insert;
use document::{DwgReader, DwgWriter};
use std::io::Cursor;

// Author a crossing frame, reload the native bindings and drive the inserted block.
fn stretched(entity: EntityType, expected: &[i32]) -> EntityType {
    let mut scene = Scene::new();
    scene.define_block_raw("STRETCH_TEST", Vector3::ZERO, vec![entity]);
    let mut doc = scene.session.document;
    let block = doc.block_records.get("STRETCH_TEST").unwrap();
    let (def, h) = (block.handle, block.entity_handles[0]);
    let end = Vector3::new(10., 0., 0.);
    let parameter = distance::create(
        &mut doc,
        def,
        distance::Kind::Linear,
        Vector3::ZERO,
        end,
        end,
    )
    .unwrap();
    let action = create_with_frame(
        &mut doc,
        def,
        Kind::Stretch,
        parameter,
        &[h],
        DVec3::ZERO,
        Some([DVec3::new(8., -1., 0.), DVec3::new(12., 30., 0.)]),
    )
    .unwrap();
    let insert = doc
        .add_entity(EntityType::Insert(Box::new(Insert::new(
            "STRETCH_TEST",
            Vector3::ZERO,
        ))))
        .unwrap();
    let doc = DwgReader::from_stream(Cursor::new(DwgWriter::write_to_vec(&doc).unwrap()))
        .read()
        .unwrap();
    let ObjectType::DynamicBlock(o) = &doc.objects[&action] else {
        panic!()
    };
    let DynamicBlockData::StretchAction(a) = &o.data else {
        panic!()
    };
    assert_eq!(
        a.handles
            .iter()
            .find(|b| b.handle == h)
            .map_or(&[][..], |b| b.indexes.as_slice()),
        expected
    );
    let result = instance::evaluate(&doc, insert, parameter, DVec3::new(15., 0., 0.))
        .unwrap()
        .unwrap();
    let EntityType::Insert(reference) = result.get_entity(insert).unwrap() else {
        panic!()
    };
    let block = result.block_records.get(&reference.block_name).unwrap();
    result.get_entity(block.entity_handles[0]).unwrap().clone()
}

#[test]
fn stretch_leader_vertices() {
    let l = document::entities::Leader {
        vertices: vec![
            Vector3::ZERO,
            Vector3::new(10., 9., 0.),
            Vector3::new(10., 10., 0.),
        ],
        ..Default::default()
    };
    let EntityType::Leader(l) = stretched(EntityType::Leader(Box::new(l)), &[1, 2]) else {
        panic!()
    };
    assert_eq!(
        l.vertices,
        [
            Vector3::ZERO,
            Vector3::new(15., 9., 0.),
            Vector3::new(15., 10., 0.)
        ]
    );
}

#[test]
fn stretch_3d_polyline_preserves_vertex_elevations() {
    let p = document::entities::Polyline3D::from_points(vec![
        Vector3::ZERO,
        Vector3::new(10., 3., 1.),
        Vector3::new(10., 4., 2.),
    ]);
    let EntityType::Polyline3D(p) = stretched(EntityType::Polyline3D(Box::new(p)), &[1, 2]) else {
        panic!()
    };
    assert_eq!(p.vertices[0].position, Vector3::ZERO);
    assert_eq!(p.vertices[1].position, Vector3::new(15., 3., 1.));
    assert_eq!(p.vertices[2].position, Vector3::new(15., 4., 2.));
}

#[test]
fn stretch_multiline_rebuilds_joints() {
    let m = document::entities::MLine::from_points(&[
        Vector3::ZERO,
        Vector3::new(10., 6., 0.),
        Vector3::new(10., 8., 0.),
    ]);
    let EntityType::MLine(m) = stretched(EntityType::MLine(Box::new(m)), &[1, 2]) else {
        panic!()
    };
    assert_eq!(m.start_point, Vector3::ZERO);
    assert_eq!(m.vertices[1].position, Vector3::new(15., 6., 0.));
    assert_eq!(m.vertices[2].position, Vector3::new(15., 8., 0.));
    let dir = m.vertices[0].direction;
    assert!((dir.y / dir.x - 0.4).abs() < 1e-9);
}

#[test]
fn stretch_face_corners() {
    let a = Vector3::ZERO;
    let d = Vector3::new(0., 19., 0.);
    let face = document::entities::Face3D::new(
        a,
        Vector3::new(10., 18., 0.),
        Vector3::new(10., 19., 0.),
        d,
    );
    let EntityType::Face3D(f) = stretched(EntityType::Face3D(Box::new(face)), &[1, 2]) else {
        panic!()
    };
    assert_eq!(f.first_corner, a);
    assert_eq!(f.second_corner, Vector3::new(15., 18., 0.));
    assert_eq!(f.third_corner, Vector3::new(15., 19., 0.));
    assert_eq!(f.fourth_corner, d);
}

#[test]
fn stretch_construction_line_origins() {
    let base = Vector3::new(10., 14., 0.);
    let ray = document::entities::Ray {
        base_point: base,
        direction: Vector3::UNIT_Y,
        ..Default::default()
    };
    let line = document::entities::XLine {
        base_point: base,
        direction: Vector3::UNIT_Y,
        ..Default::default()
    };
    let EntityType::Ray(r) = stretched(EntityType::Ray(ray), &[0]) else {
        panic!()
    };
    let EntityType::XLine(l) = stretched(EntityType::XLine(line), &[0]) else {
        panic!()
    };
    assert_eq!(r.base_point, Vector3::new(15., 14., 0.));
    assert_eq!(l.base_point, r.base_point);
    assert_eq!(r.direction, Vector3::UNIT_Y);
    assert_eq!(l.direction, r.direction);
}

#[test]
fn stretch_multileader_landing_keeps_arrow_fixed() {
    use document::entities::{
        multileader::{LeaderLine, LeaderRoot},
        LeaderContentType, MultiLeader,
    };
    let mut m = MultiLeader::new();
    m.content_type = LeaderContentType::MText;
    let mut root = LeaderRoot::new(0);
    root.connection_point = Vector3::new(10., 12., 0.);
    root.direction = Vector3::UNIT_X;
    root.landing_distance = 1.;
    root.lines
        .push(LeaderLine::from_points(0, vec![Vector3::new(0., 12., 0.)]));
    m.context.leader_roots.push(root);
    m.context.content_base_point = Vector3::new(11., 12., 0.);
    m.context.text_location = Vector3::new(11.5, 12., 0.);
    m.context.has_text_contents = true;
    m.context.text_string = "Note".into();
    let EntityType::MultiLeader(m) = stretched(EntityType::MultiLeader(Box::new(m)), &[0, 1, 2])
    else {
        panic!()
    };
    let root = &m.context.leader_roots[0];
    assert_eq!(root.connection_point.x, 15.);
    assert_eq!(root.lines[0].points[0].x, 0.);
    assert_eq!(m.context.content_base_point.x, 16.);
    assert_eq!(m.context.text_location.x, 16.5);
}

#[test]
fn stretch_mesh_vertices_preserves_topology() {
    use document::entities::{
        polyface_mesh::{PolyfaceFace, PolyfaceVertex},
        polygon_mesh::PolygonMesh,
        polygon_mesh::PolygonMeshVertex,
        Mesh, PolyfaceMesh,
    };
    let pts = [
        Vector3::ZERO,
        Vector3::new(10., 1., 0.),
        Vector3::new(10., 4., 2.),
        Vector3::new(0., 4., 2.),
    ];
    let m = Mesh::from_quads(pts.to_vec(), &[(0, 1, 2, 3)]);
    let EntityType::Mesh(m) = stretched(EntityType::Mesh(Box::new(m)), &[1, 2]) else {
        panic!()
    };
    assert_eq!(m.vertices[2], Vector3::new(15., 4., 2.));
    assert_eq!(m.vertices[0], pts[0]);
    assert_eq!(m.faces.len(), 1);
    let mut grid = PolygonMesh::new();
    grid.m_vertex_count = 2;
    grid.n_vertex_count = 2;
    grid.vertices = pts
        .iter()
        .map(|p| {
            let mut v = PolygonMeshVertex::new();
            v.location = *p;
            v
        })
        .collect();
    let EntityType::PolygonMesh(grid) = stretched(EntityType::PolygonMesh(grid), &[1, 2]) else {
        panic!()
    };
    assert_eq!(grid.vertices[2].location, m.vertices[2]);
    let face = PolyfaceMesh::from_data(
        pts[..3].iter().copied().map(PolyfaceVertex::new).collect(),
        vec![PolyfaceFace::triangle(1, 2, 3)],
    );
    let EntityType::PolyfaceMesh(face) = stretched(EntityType::PolyfaceMesh(Box::new(face)), &[1, 2]) else {
        panic!()
    };
    assert_eq!(face.vertices[2].location, m.vertices[2]);
    assert_eq!(face.faces.len(), 1);
}

#[test]
fn stretch_moves_table_as_a_unit() {
    let table = document::entities::Table::new(Vector3::new(10., 14., 0.), 3, 3);
    let EntityType::Table(table) = stretched(EntityType::Table(Box::new(table)), &[]) else {
        panic!()
    };
    assert_eq!(table.insertion_point, Vector3::new(15., 14., 0.));
}

#[test]
fn stretch_moves_modeler_geometry_as_a_unit() {
    use crate::entities::transform::WorkingPlane;
    use crate::scene::model::{presspull_model::region_from_loops, solid_model::sphere_solid};
    use document::entities::{AcisData, Solid3D};
    use ocs_geom::geom2d::{Circle, Curve};
    let ring = vec![Curve::Circle(Circle {
        centre: [8., 0.],
        radius: 3.,
    })];
    let region = region_from_loops(&[ring], WorkingPlane::default()).unwrap();
    let EntityType::Region(region) = stretched(region, &[]) else {
        panic!()
    };
    assert!((crate::entities::solid3d::region_mass_props(&region).cx - 13.).abs() < 1e-6);
    let body = sphere_solid([8., 0., 0.], 3.).unwrap();
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).unwrap();
    let mut solid = Solid3D::new();
    solid.acis_data = AcisData::from_sat(&sat.to_sat_string());
    let EntityType::Solid3D(solid) = stretched(EntityType::Solid3D(Box::new(solid)), &[]) else {
        panic!()
    };
    assert!((solid.reference_point().x - 13.).abs() < 1e-6);
}

#[test]
fn stretch_ordinate_keeps_datum_fixed() {
    use document::entities::{Dimension, DimensionOrdinate};
    let mut d = DimensionOrdinate::new(Vector3::new(10., 7., 0.), Vector3::new(10., 9., 0.), true);
    d.base.text_middle_point = Vector3::new(10., 9.5, 0.);
    let EntityType::Dimension(d) = stretched(
        EntityType::Dimension(Box::new(Dimension::Ordinate(d))),
        &[0, 1, 3],
    ) else {
        panic!()
    };
    let Dimension::Ordinate(d) = *d else { panic!() };
    assert_eq!(d.definition_point, Vector3::ZERO);
    assert_eq!(d.feature_location.x, 15.);
    assert_eq!(d.leader_endpoint.x, 15.);
    assert_eq!(d.base.text_middle_point.x, 15.);
    assert_eq!(d.base.actual_measurement, 15.);
}

#[test]
fn stretch_angular_dimension_endpoints() {
    use document::entities::{Dimension, DimensionAngular2Ln, DimensionAngular3Pt};
    let vertex = Vector3::new(6., 13., 0.);
    let x = Vector3::new(10., 13., 0.);
    let y = Vector3::new(6., 16., 0.);
    let mut d = DimensionAngular3Pt::new(vertex, x, y);
    d.definition_point = Vector3::new(7., 14., 0.);
    let EntityType::Dimension(d) = stretched(
        EntityType::Dimension(Box::new(Dimension::Angular3Pt(d))),
        &[0],
    ) else {
        panic!()
    };
    let Dimension::Angular3Pt(d) = *d else {
        panic!()
    };
    assert_eq!(d.first_point.x, 15.);
    assert_eq!(d.angle_vertex, vertex);
    assert_eq!(d.second_point, y);
    let mut d = DimensionAngular2Ln::new(vertex, x, y);
    d.first_point = vertex;
    d.second_point = x;
    d.angle_vertex = vertex;
    d.definition_point = y;
    d.dimension_arc = Vector3::new(7., 14., 0.);
    let EntityType::Dimension(d) = stretched(
        EntityType::Dimension(Box::new(Dimension::Angular2Ln(d))),
        &[1],
    ) else {
        panic!()
    };
    let Dimension::Angular2Ln(d) = *d else {
        panic!()
    };
    assert_eq!(d.second_point.x, 15.);
    assert_eq!(d.angle_vertex, vertex);
    assert_eq!(d.definition_point, y);
}

#[test]
fn stretch_radial_dimensions_preserves_measurement() {
    use document::entities::{Dimension, DimensionDiameter, DimensionRadius};
    let center = Vector3::new(10., 3., 0.);
    let rim = Vector3::new(11., 3., 0.);
    let mut r = DimensionRadius::new(center, rim);
    r.base.text_middle_point = Vector3::new(11.9, 3., 0.);
    let mut d = DimensionDiameter::new(Vector3::new(9., 3., 0.), rim);
    d.base.text_middle_point = Vector3::new(8.1, 3., 0.);
    for (dim, value) in [(Dimension::Radius(r), 1.), (Dimension::Diameter(d), 2.)] {
        let EntityType::Dimension(result) =
            stretched(EntityType::Dimension(Box::new(dim)), &[0, 1, 2])
        else {
            panic!()
        };
        assert_eq!(result.stored_measurement(), value);
        assert_eq!(result.base().definition_point.x, 16.);
    }
}

#[test]
fn stretch_shape_insertion() {
    let shape = document::entities::Shape::with_name(Vector3::new(10., 16., 0.), "BOX", 1.);
    let EntityType::Shape(shape) = stretched(EntityType::Shape(Box::new(shape)), &[0]) else {
        panic!()
    };
    assert_eq!(shape.insertion_point, Vector3::new(15., 16., 0.));
}

#[test]
fn stretch_tolerance_frame() {
    let tolerance = document::entities::Tolerance::with_text(Vector3::new(10., 5., 0.), "TEST");
    let EntityType::Tolerance(t) = stretched(EntityType::Tolerance(Box::new(tolerance)), &[0]) else {
        panic!()
    };
    assert_eq!(t.insertion_point, Vector3::new(15., 5., 0.));
}

#[test]
fn stretch_image_pins_opposite_corner_and_preserves_aspect() {
    let image = document::entities::RasterImage::with_size(
        "test.png",
        Vector3::new(10., 5., 0.),
        24.,
        24.,
        1.,
        1.,
    );
    let EntityType::RasterImage(image) = stretched(EntityType::RasterImage(Box::new(image)), &[0, 1, 2, 3])
    else {
        panic!()
    };
    let corners = image.corners();
    assert!((corners[3].x - 10.).abs() < 1e-8 && (corners[3].y - 6.).abs() < 1e-8);
    assert!((corners[1].x - 16.).abs() < 1e-8 && corners[1].y.abs() < 1e-8);
}

#[test]
fn stretch_arc_dimension_extension() {
    use document::entities::{Dimension, DimensionArc};
    let mut arc = DimensionArc {
        center_point: Vector3::new(6., 4., 0.),
        first_extension_point: Vector3::new(10., 4., 0.),
        second_extension_point: Vector3::new(2., 4., 0.),
        definition_point: Vector3::new(9., 9., 0.),
        ..Default::default()
    };
    arc.base.text_middle_point = Vector3::new(6., 10., 0.);
    let EntityType::Dimension(d) = stretched(
        EntityType::Dimension(Box::new(Dimension::Arc(arc))),
        &[0, 2],
    ) else {
        panic!()
    };
    let Dimension::Arc(arc) = *d else { panic!() };
    assert_eq!(arc.first_extension_point.x, 15.);
    assert_eq!(arc.second_extension_point.x, 2.);
    assert_eq!(arc.center_point.x, 6.);
}

#[test]
fn stretch_jogged_radius_keeps_jog_offset() {
    use document::entities::{Dimension, DimensionLargeRadial};
    let mut r = DimensionLargeRadial {
        definition_point: Vector3::new(10., 13., 0.),
        chord_point: Vector3::new(11., 13., 0.),
        override_center: Vector3::new(7., 13., 0.),
        jog_point: Vector3::new(9., 13., 0.),
        ..Default::default()
    };
    r.base.text_middle_point = r.definition_point;
    let EntityType::Dimension(d) = stretched(
        EntityType::Dimension(Box::new(Dimension::LargeRadial(r))),
        &[0, 2, 3],
    ) else {
        panic!()
    };
    let Dimension::LargeRadial(r) = *d else {
        panic!()
    };
    assert_eq!(r.chord_point.x, 16.);
    assert_eq!(r.override_center.x, 12.);
    assert_eq!(r.jog_point.x, 14.);
    assert_eq!(r.measurement(), 1.);
}

#[test]
fn stretch_helix_rebuilds_taper_and_preserves_height() {
    let mut h = document::entities::Helix::new();
    h.axis_base_point = Vector3::new(10., 26., 0.);
    h.axis_vector = Vector3::UNIT_Z;
    h.start_point = Vector3::new(11., 26., 0.);
    h.radius = 1.;
    h.turns = 3.;
    h.turn_height = 2. / 3.;
    crate::entities::helix::normalize_scripted_helix(None, &mut h).unwrap();
    let EntityType::Helix(h) = stretched(EntityType::Helix(Box::new(h)), &[0, 1, 2]) else {
        panic!()
    };
    assert_eq!(h.axis_base_point.x, 10.);
    assert!((h.start_point.x - 16.).abs() < 1e-7);
    let top = h.spline.control_points.last().unwrap();
    assert!((top.x - 21.).abs() < 1e-7);
    assert!((top.z - 2.).abs() < 1e-7);
}

#[test]
fn stretch_hatch_round_loops_by_center() {
    use document::entities::{BoundaryEdge, BoundaryPath, CircularArcEdge, EllipticArcEdge, Hatch};
    use document::types::Vector2;
    let center = Vector2::new(10., 6.);
    for edge in [
        BoundaryEdge::CircularArc(CircularArcEdge {
            center,
            radius: 2.,
            start_angle: 0.,
            end_angle: std::f64::consts::TAU,
            counter_clockwise: true,
        }),
        BoundaryEdge::EllipticArc(EllipticArcEdge {
            center,
            major_axis_endpoint: Vector2::new(3., 0.),
            minor_axis_ratio: 0.5,
            start_angle: 0.,
            end_angle: std::f64::consts::TAU,
            counter_clockwise: true,
        }),
    ] {
        let mut path = BoundaryPath::external();
        path.add_edge(edge);
        let mut hatch = Hatch::solid();
        hatch.paths.push(path);
        let result = stretched(EntityType::Hatch(Box::new(hatch)), &[0]);
        assert_eq!(
            stretch::control_points(&result).unwrap(),
            [DVec3::new(15., 6., 0.)]
        );
    }
}

#[test]
fn stretch_frame_projects_elevated_geometry_without_flattening_it() {
    use document::entities::{Circle, Line, Point};
    let start = Vector3::new(0., 1., 2.);
    let end = Vector3::new(10., 1., 3.);
    let EntityType::Line(line) = stretched(EntityType::Line(Line::from_points(start, end)), &[1])
    else {
        panic!()
    };
    assert_eq!(line.start, start);
    assert_eq!(line.end, Vector3::new(15., 1., 3.));
    let EntityType::Point(point) = stretched(EntityType::Point(Point::at(end)), &[0]) else {
        panic!()
    };
    assert_eq!(point.location, line.end);
    let EntityType::Circle(circle) = stretched(
        EntityType::Circle(Circle::from_center_radius(end, 1.)),
        &[0],
    ) else {
        panic!()
    };
    assert_eq!(circle.center, line.end);
}

#[test]
fn stretch_fit_spline_uses_only_native_fit_grip_indexes() {
    let spline = document::entities::Spline::from_fit_points(vec![
        Vector3::new(0., 6., 0.),
        Vector3::new(10., 6., 1.),
        Vector3::new(10., 8., 2.),
    ]);
    let EntityType::Spline(s) = stretched(EntityType::Spline(Box::new(spline)), &[1, 2]) else {
        panic!()
    };
    assert_eq!(
        s.fit_points,
        [
            Vector3::new(0., 6., 0.),
            Vector3::new(15., 6., 1.),
            Vector3::new(15., 8., 2.)
        ]
    );
}
