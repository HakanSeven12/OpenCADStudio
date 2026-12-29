//! Each curve's MASSPROP centroid keeps its world Z, so MASSPROP can give it
//! in a UCS that is not parallel to the world XY plane.

use crate::entities::traits::EntityTypeOps;
use document::entities::{Arc, Circle, Ellipse, Line, LwPolyline, LwVertex, Region, Wire};
use document::types::{Vector2, Vector3};
use document::EntityType;

fn centroid_z(entity: EntityType) -> f64 {
    entity.mass_props().expect("a curve has mass properties").cz
}

#[test]
fn an_elevated_curve_has_its_elevation_as_centroid_z() {
    let circle = Circle {
        center: Vector3::new(1.0, 2.0, 4.0),
        radius: 1.0,
        ..Default::default()
    };
    assert_eq!(centroid_z(EntityType::Circle(circle)), 4.0);

    let arc = Arc {
        center: Vector3::new(1.0, 2.0, 4.0),
        radius: 1.0,
        start_angle: 0.0,
        end_angle: std::f64::consts::PI,
        ..Default::default()
    };
    assert!((centroid_z(EntityType::Arc(arc)) - 4.0).abs() < 1e-12);

    let line = Line::from_points(Vector3::new(0.0, 0.0, 2.0), Vector3::new(3.0, 1.0, 6.0));
    assert_eq!(centroid_z(EntityType::Line(line)), 4.0);

    let ellipse = Ellipse {
        center: Vector3::new(1.0, 2.0, 4.0),
        major_axis: Vector3::new(2.0, 0.0, 0.0),
        minor_axis_ratio: 0.5,
        ..Default::default()
    };
    assert_eq!(centroid_z(EntityType::Ellipse(Box::new(ellipse))), 4.0);

    let polyline = LwPolyline {
        elevation: 4.0,
        is_closed: true,
        vertices: [(0.0, 0.0), (2.0, 0.0), (2.0, 2.0), (0.0, 2.0)]
            .map(|(x, y)| LwVertex::new(Vector2::new(x, y)))
            .to_vec(),
        ..Default::default()
    };
    assert!((centroid_z(EntityType::LwPolyline(polyline)) - 4.0).abs() < 1e-12);
}

/// A region with no area (here, wires along one line) falls back to the
/// mean point of its wires.
#[test]
fn a_region_with_only_wires_has_their_mean_point() {
    let mut wire = Wire::new();
    wire.points = vec![
        Vector3::new(0.0, 1.0, 2.0),
        Vector3::new(2.0, 3.0, 4.0),
        Vector3::new(4.0, 5.0, 6.0),
    ];
    let mut region = Region::new();
    region.wires.push(wire);
    let props = EntityType::Region(Box::new(region))
        .mass_props()
        .expect("a region has mass properties");
    assert_eq!([props.cx, props.cy, props.cz], [2.0, 3.0, 4.0]);
}
