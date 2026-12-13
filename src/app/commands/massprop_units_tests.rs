//! MASSPROP reports in the current UCS and in the drawing's units, as LIST
//! does.

use crate::app::{Message, OpenCADStudio};
use crate::ui::command_line::{CommandLineMsg, EntryKind};
use document::entities::{Circle, Line, Solid3D};
use document::types::Vector3;
use document::{EntityType, Handle};

/// A new drawing in architectural units to 1/16" (LUNITS 4, LUPREC 4), with
/// the UCS `ucs`.
fn app(ucs: document::tables::Ucs) -> (OpenCADStudio, usize) {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    let i = app.active_tab;
    let header = &mut app.tabs[i].scene.session.document.header;
    header.linear_unit_format = 4;
    header.linear_unit_precision = 4;
    app.tabs[i].active_ucs = Some(ucs);
    (app, i)
}

/// A UCS at (12,24,0) turned 90° about Z: its X axis is the world Y axis and
/// its Y axis the world -X axis.
fn turned_ucs() -> document::tables::Ucs {
    let mut ucs = document::tables::Ucs::new("MASSPROP-turned");
    ucs.origin = Vector3::new(12.0, 24.0, 0.0);
    ucs.x_axis = Vector3::new(0.0, 1.0, 0.0);
    ucs.y_axis = Vector3::new(-1.0, 0.0, 0.0);
    ucs
}

/// MASSPROP on the preselected `handle`, typed and ended with Enter, and the
/// output it wrote.
fn massprop(app: &mut OpenCADStudio, i: usize, handle: Handle) -> String {
    app.tabs[i].scene.select_entities(&[handle]);
    let from = app.command_line.history.len();
    let _ = app.update(Message::CommandInput("MASSPROP".to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    app.command_line.history[from..]
        .iter()
        .filter(|entry| matches!(entry.kind, EntryKind::Output))
        .map(|entry| entry.text.as_str())
        .collect::<Vec<_>>()
        .join("\n")
}

/// A box solid of `size` with its centroid at `center` (world).
fn add_box(app: &mut OpenCADStudio, i: usize, center: [f64; 3], size: [f64; 3]) -> Handle {
    use crate::scene::model::solid_model;
    let body = solid_model::box_solid(center, size[0], size[1], size[2]).expect("kernel box");
    let sat = crate::scene::convert::acis_export::solid_to_sat(&body).expect("sat");
    let mut solid = Solid3D::new();
    solid.set_sat_document(&sat);
    solid.wires = solid_model::edge_wires(&body);
    app.tabs[i].scene.add_entity(EntityType::Solid3D(solid))
}

#[test]
fn massprop_gives_a_solid_in_the_ucs_and_the_drawing_units() {
    let (mut app, i) = app(turned_ucs());
    // 2 along world X, 4 along world Y, 6 along world Z, centroid (11,30,3):
    // in the UCS the centroid is (6,1,3) and the box is 4 along X, 2 along Y.
    let solid = add_box(&mut app, i, [11.0, 30.0, 3.0], [2.0, 4.0, 6.0]);

    let output = massprop(&mut app, i, solid);
    // Volume 48. Moments about the UCS axes: the central moment
    // 48·(a²+b²)/12 plus 48·(distance of the centroid from the axis)²:
    // X 160 + 48·10, Y 208 + 48·45, Z 80 + 48·37.
    for line in [
        "3DSOLID  Volume=48.0000  Centroid=(6\",1\",3\")",
        "Moments of inertia  X=640.0000  Y=2368.0000  Z=1856.0000",
        // Mass times the distances from two planes: 48·x·y, 48·y·z, 48·z·x.
        "Products of inertia  XY=288.0000  YZ=144.0000  ZX=864.0000",
        // √(640/48) = 3.65, √(2368/48) = 7.02, √(1856/48) = 6.22 inches.
        "Radii of gyration  X=3 5/8\"  Y=7\"  Z=6 3/16\"",
        "Principal moments about centroid  I=80.0000  J=160.0000  K=208.0000",
    ] {
        assert!(output.contains(line), "missing {line:?} in:\n{output}");
    }
}

#[test]
fn massprop_gives_a_curve_in_the_ucs_and_the_drawing_units() {
    let (mut app, i) = app(turned_ucs());
    let circle = Circle {
        center: Vector3::new(12.0, 36.0, 0.0),
        radius: 6.0,
        ..Default::default()
    };
    let circle = app.tabs[i].scene.add_entity(EntityType::Circle(circle));

    let output = massprop(&mut app, i, circle);
    // Area 36π stays a decimal; the perimeter 12π = 37.70" is a length.
    assert!(
        output.contains("CIRCLE  Area=113.0973  Perimeter=3'-1 11/16\"  Centroid=(1'-0\",0\")"),
        "{output}"
    );
}

#[test]
fn massprop_gives_the_height_of_a_curve_in_a_front_ucs() {
    // A front UCS: its Y axis is the world Z axis.
    let mut ucs = document::tables::Ucs::new("MASSPROP-front");
    ucs.x_axis = Vector3::new(1.0, 0.0, 0.0);
    ucs.y_axis = Vector3::new(0.0, 0.0, 1.0);
    let (mut app, i) = app(ucs);
    let circle = Circle {
        center: Vector3::new(24.0, 5.0, 10.0),
        radius: 1.0,
        ..Default::default()
    };
    let circle = app.tabs[i].scene.add_entity(EntityType::Circle(circle));

    // The circle is not in the UCS XY plane: its centroid has a UCS Z.
    let output = massprop(&mut app, i, circle);
    assert!(output.contains("Centroid=(2'-0\",10\",-5\")"), "{output}");
}

/// A 2-by-2 square region with its corner at the origin of `plane`.
fn add_square_region(
    app: &mut OpenCADStudio,
    i: usize,
    plane: crate::command::WorkingPlane,
) -> Handle {
    use ocs_geom::geom2d::{Curve, Line as KernelLine};
    let corners = [[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]];
    let sides = (0..4)
        .map(|k| {
            Curve::Line(KernelLine {
                start: corners[k],
                end: corners[(k + 1) % 4],
            })
        })
        .collect();
    let region = crate::scene::model::presspull_model::region_from_loops(&[sides], plane)
        .expect("a square region");
    app.tabs[i].scene.add_entity(region)
}

fn world_ucs() -> document::tables::Ucs {
    document::tables::Ucs::new("MASSPROP-world")
}

#[test]
fn massprop_gives_a_region_in_the_ucs_xy_plane_a_2d_centroid() {
    let (mut app, i) = app(world_ucs());
    let region = add_square_region(&mut app, i, crate::command::WorkingPlane::default());
    let output = massprop(&mut app, i, region);
    assert!(
        output.contains("REGION  Area=4.0000  Perimeter=8\"  Centroid=(1\",1\")"),
        "{output}"
    );
}

#[test]
fn massprop_gives_a_region_above_the_ucs_xy_plane_a_3d_centroid() {
    let (mut app, i) = app(world_ucs());
    let raised = crate::command::WorkingPlane {
        origin: glam::DVec3::new(0.0, 0.0, 5.0),
        ..Default::default()
    };
    let region = add_square_region(&mut app, i, raised);
    let output = massprop(&mut app, i, region);
    assert!(output.contains("Centroid=(1\",1\",5\")"), "{output}");
}

#[test]
fn massprop_gives_a_region_across_the_ucs_xy_plane_a_3d_centroid() {
    // A region in the world YZ plane with its centroid at the UCS origin:
    // its centroid's Z is 0, but the region is not in the XY plane.
    let (mut app, i) = app(world_ucs());
    let side = crate::command::WorkingPlane {
        origin: glam::DVec3::new(0.0, -1.0, -1.0),
        x: glam::DVec3::Y,
        y: glam::DVec3::Z,
        z: glam::DVec3::X,
    };
    let region = add_square_region(&mut app, i, side);
    let output = massprop(&mut app, i, region);
    assert!(output.contains("Centroid=(0\",0\",0\")"), "{output}");
}

#[test]
fn massprop_gives_a_tilted_circle_through_the_ucs_origin_a_3d_centroid() {
    let (mut app, i) = app(world_ucs());
    let circle = Circle {
        radius: 1.0,
        normal: Vector3::new(1.0, 0.0, 0.0),
        ..Default::default()
    };
    let circle = app.tabs[i].scene.add_entity(EntityType::Circle(circle));
    let output = massprop(&mut app, i, circle);
    assert!(output.contains("Centroid=(0\",0\",0\")"), "{output}");
}

#[test]
fn massprop_gives_a_line_a_3d_centroid_only_off_the_ucs_xy_plane() {
    let (mut app, i) = app(world_ucs());
    let flat = app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(4.0, 0.0, 0.0),
        )));
    let output = massprop(&mut app, i, flat);
    assert!(output.contains("Centroid=(2\",0\")"), "{output}");

    let rising = app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(4.0, 0.0, 2.0),
        )));
    let output = massprop(&mut app, i, rising);
    assert!(output.contains("Centroid=(2\",0\",1\")"), "{output}");
}

/// Rounding noise in Z does not lift an object out of the XY plane: the
/// tolerance grows with the coordinates (survey drawings) and stays above zero
/// at the origin.
#[test]
fn massprop_keeps_a_2d_centroid_through_rounding_noise() {
    let (mut app, i) = app(world_ucs());
    let far = Circle {
        center: Vector3::new(500_000.0, 4_000_000.0, 1e-8),
        radius: 1.0,
        ..Default::default()
    };
    let far = app.tabs[i].scene.add_entity(EntityType::Circle(far));
    let output = massprop(&mut app, i, far);
    assert!(
        output.contains("Centroid=(41666'-8\",333333'-4\")"),
        "{output}"
    );

    let near = app.tabs[i]
        .scene
        .add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 1e-12),
            Vector3::new(4.0, 0.0, 0.0),
        )));
    let output = massprop(&mut app, i, near);
    assert!(output.contains("Centroid=(2\",0\")"), "{output}");
}

/// A region with only display wires has no plane to read: its centroid decides.
#[test]
fn massprop_gives_a_region_with_only_wires_a_2d_centroid_at_z_0() {
    let (mut app, i) = app(world_ucs());
    let mut wire = document::entities::Wire::new();
    wire.points = vec![
        Vector3::new(0.0, 0.0, 0.0),
        Vector3::new(2.0, 0.0, 0.0),
        Vector3::new(4.0, 0.0, 0.0),
    ];
    let mut region = document::entities::Region::new();
    region.wires.push(wire);
    let region = app.tabs[i].scene.add_entity(EntityType::Region(region));
    let output = massprop(&mut app, i, region);
    assert!(output.contains("Centroid=(2\",0\")"), "{output}");
}
