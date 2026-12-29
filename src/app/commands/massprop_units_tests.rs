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
    app.tabs[i].scene.add_entity(EntityType::Solid3D(Box::new(solid)))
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
    let region = app.tabs[i].scene.add_entity(EntityType::Region(Box::new(region)));
    let output = massprop(&mut app, i, region);
    assert!(output.contains("Centroid=(2\",0\")"), "{output}");
}

/// A drawing in decimal units, four places, with the UCS `ucs`.
fn decimal_app(ucs: document::tables::Ucs) -> (OpenCADStudio, usize) {
    let (mut app, i) = app(ucs);
    app.tabs[i].scene.session.document.header.linear_unit_format = 2;
    (app, i)
}

fn add_polyline(app: &mut OpenCADStudio, i: usize, points: &[[f64; 2]], closed: bool) -> Handle {
    let mut polyline = document::entities::LwPolyline::new();
    for [x, y] in points {
        polyline.add_point(document::types::Vector2::new(*x, *y));
    }
    polyline.is_closed = closed;
    app.tabs[i].scene.add_entity(EntityType::LwPolyline(polyline))
}

fn rectangle([x, y]: [f64; 2], [w, h]: [f64; 2]) -> [[f64; 2]; 4] {
    [[x, y], [x + w, y], [x + w, y + h], [x, y + h]]
}

#[track_caller]
fn assert_lines(output: &str, lines: &[&str]) {
    for line in lines {
        assert!(output.contains(line), "missing {line:?} in:\n{output}");
    }
}

/// 3 by 8 with its corner at the UCS origin: b·h³/3 and h·b³/3 about the axes,
/// b·h³/12 and h·b³/12 about the centroid, b·h²/6 and h·b²/6 for the moduli.
#[test]
fn massprop_gives_a_rectangle_its_section_values() {
    let (mut app, i) = decimal_app(world_ucs());
    let polyline = add_polyline(&mut app, i, &rectangle([0.0, 0.0], [3.0, 8.0]), true);
    let output = massprop(&mut app, i, polyline);
    assert_lines(
        &output,
        &[
            "Bounding box  X=0.0000 to 3.0000  Y=0.0000 to 8.0000",
            "Moments of inertia  X=512.0000  Y=72.0000\n",
            "Product of inertia  XY=144.0000",
            "Radii of gyration  X=4.6188  Y=1.7321\n",
            "I=128.0000 along [1.0000 0.0000]  J=18.0000 along [0.0000 1.0000]",
            "Moments about centroid  X=128.0000  Y=18.0000  XY=0.0000",
            "Section modulus  X=32.0000  Y=12.0000",
        ],
    );
}

/// In a UCS turned 90° the same rectangle lies on its side.
#[test]
fn massprop_measures_a_section_along_the_ucs_axes() {
    let (mut app, i) = decimal_app(turned_ucs());
    let polyline = add_polyline(&mut app, i, &rectangle([12.0, 24.0], [3.0, 8.0]), true);
    let output = massprop(&mut app, i, polyline);
    assert_lines(
        &output,
        &[
            "Bounding box  X=0.0000 to 8.0000  Y=-3.0000 to 0.0000",
            "Moments of inertia  X=72.0000  Y=512.0000",
            "Product of inertia  XY=-144.0000",
            "Section modulus  X=12.0000  Y=32.0000",
        ],
    );
}

#[test]
fn massprop_gives_a_circle_and_an_ellipse_their_moments() {
    let (mut app, i) = decimal_app(world_ucs());
    let circle = Circle { radius: 2.0, ..Default::default() };
    let circle = app.tabs[i].scene.add_entity(EntityType::Circle(circle));
    // πr⁴/4 and πr³/4.
    let output = massprop(&mut app, i, circle);
    assert_lines(&output, &["Moments of inertia  X=12.5664  Y=12.5664", "Section modulus  X=6.2832"]);

    let ellipse = document::entities::Ellipse {
        major_axis: Vector3::new(4.0, 0.0, 0.0),
        minor_axis_ratio: 0.5,
        start_parameter: 0.0,
        end_parameter: std::f64::consts::TAU,
        ..Default::default()
    };
    let ellipse = app.tabs[i].scene.add_entity(EntityType::Ellipse(Box::new(ellipse)));
    // πab³/4 = 8π and πa³b/4 = 32π.
    let output = massprop(&mut app, i, ellipse);
    assert_lines(&output, &["Moments of inertia  X=25.1327  Y=100.5310"]);
}

/// A 4-by-4 region with a 2-by-2 hole: (4⁴ − 2⁴)/12 = 20.
#[test]
fn massprop_takes_the_hole_out_of_a_region() {
    use ocs_geom::geom2d::{Curve, Line as KernelLine};
    let (mut app, i) = decimal_app(world_ucs());
    let side = |points: [[f64; 2]; 4]| -> Vec<Curve> {
        (0..4)
            .map(|k| {
                Curve::Line(KernelLine { start: points[k], end: points[(k + 1) % 4] })
            })
            .collect()
    };
    let mut hole = rectangle([1.0, 1.0], [2.0, 2.0]);
    hole.reverse();
    let region = crate::scene::model::presspull_model::region_from_loops(
        &[side(rectangle([0.0, 0.0], [4.0, 4.0])), side(hole)],
        crate::command::WorkingPlane::default(),
    )
    .expect("a region with a hole");
    let region = app.tabs[i].scene.add_entity(region);
    let output = massprop(&mut app, i, region);
    assert_lines(
        &output,
        &["REGION  Area=12.0000", "Moments about centroid  X=20.0000  Y=20.0000  XY=0.0000"],
    );
}

/// Two halves picked together are the whole section.
#[test]
fn massprop_totals_flat_objects_as_one_section() {
    let (mut app, i) = decimal_app(world_ucs());
    let low = add_polyline(&mut app, i, &rectangle([0.0, 0.0], [3.0, 5.0]), true);
    let high = add_polyline(&mut app, i, &rectangle([0.0, 5.0], [3.0, 3.0]), true);
    app.tabs[i].scene.select_entities(&[low, high]);
    let from = app.command_line.history.len();
    let _ = app.dispatch_command("MASSPROP");
    let output: Vec<_> = app.command_line.history[from..].iter().map(|e| e.text.clone()).collect();
    let total = output.iter().position(|line| line.starts_with("Total (2)")).expect("a total");
    assert_lines(
        &output[total..].join("\n"),
        &["Moments about centroid  X=128.0000  Y=18.0000", "Section modulus  X=32.0000  Y=12.0000"],
    );
}

/// No section: an open outline, one that crosses itself, one off the plane.
#[test]
fn massprop_gives_no_moments_without_a_section() {
    let (mut app, i) = decimal_app(world_ucs());
    let open = add_polyline(&mut app, i, &rectangle([0.0, 0.0], [3.0, 8.0]), false);
    let bow = [[0.0, 0.0], [4.0, 4.0], [4.0, 0.0], [0.0, 5.0]];
    let bow = add_polyline(&mut app, i, &bow, true);
    let raised = Circle { center: Vector3::new(0.0, 0.0, 5.0), radius: 2.0, ..Default::default() };
    let raised = app.tabs[i].scene.add_entity(EntityType::Circle(raised));
    for handle in [open, bow, raised] {
        let output = massprop(&mut app, i, handle);
        assert!(output.contains("Area="), "{output}");
        assert!(!output.contains("inertia"), "{output}");
    }
}

/// Table: one row per value, under the object's name, and one undo step.
#[test]
fn massprop_puts_its_report_in_a_table() {
    let (mut app, i) = decimal_app(world_ucs());
    let polyline = add_polyline(&mut app, i, &rectangle([0.0, 0.0], [3.0, 8.0]), true);
    massprop(&mut app, i, polyline);
    let _ = app.update(Message::CommandInput("T".to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    let _ = app.update(Message::CommandInput("20,30".to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    assert!(app.tabs[i].active_cmd.is_none(), "the command is over");
    let table = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .find_map(|entity| match entity {
            EntityType::Table(table) => Some(table.clone()),
            _ => None,
        })
        .expect("a table");
    assert_eq!((table.insertion_point.x, table.insertion_point.y), (20.0, 30.0));
    let cell = |row: usize, column: usize| table.cell(row, column).unwrap().text_value().to_string();
    let rows: Vec<_> = (0..table.rows.len()).map(|r| (cell(r, 0), cell(r, 1))).collect();
    for (property, value) in [
        ("Property", "Value"),
        ("LWPOLYLINE", ""),
        ("Area", "24.0000"),
        ("Moments of inertia X", "512.0000"),
        ("Section modulus Y", "12.0000"),
    ] {
        assert!(
            rows.iter().any(|(p, v)| p == property && v == value),
            "missing {property} | {value} in {rows:?}"
        );
    }
    // The principal moments are the longest values, and stay on one line.
    let text = table.rows[1].height / 0.36 * 0.15;
    for (column, longest) in [
        rows.iter().map(|(p, _)| p.chars().count()).max().unwrap(),
        rows.iter().map(|(_, v)| v.chars().count()).max().unwrap(),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(table.columns[column].width > longest as f64 * text, "column {column}");
    }
}

/// Enter ends the command, and so does going on with another one.
#[test]
fn massprop_lets_the_next_command_through_its_question() {
    let (mut app, i) = decimal_app(world_ucs());
    let polyline = add_polyline(&mut app, i, &rectangle([0.0, 0.0], [3.0, 8.0]), true);
    massprop(&mut app, i, polyline);
    assert_eq!(app.tabs[i].active_cmd.as_ref().map(|c| c.name()), Some("MASSPROP"));
    let _ = app.update(Message::CommandInput("LINE".to_string()));
    let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
    assert_eq!(app.tabs[i].active_cmd.as_ref().map(|c| c.name()), Some("LINE"));
}

/// The file holds the report as it was shown.
#[test]
fn massprop_writes_its_report_to_a_file() {
    let (mut app, _) = decimal_app(world_ucs());
    let path = std::env::temp_dir().join(format!("ocs-massprop-{}.mpr", std::process::id()));
    app.on_massprop_save("REGION  Area=1.0000\r\n".into(), path.clone());
    let written = std::fs::read_to_string(&path);
    let _ = std::fs::remove_file(&path);
    assert_eq!(written.unwrap(), "REGION  Area=1.0000\r\n");
    assert!(app.command_line.history.last().unwrap().text.contains("report written"));
}

/// 0.1 by 0.2 metres: the moment is 0.0000667 m⁴, not 0.0001.
#[test]
fn massprop_keeps_the_figures_of_a_small_section() {
    let (mut app, i) = decimal_app(world_ucs());
    let polyline = add_polyline(&mut app, i, &rectangle([5.0, 5.0], [0.1, 0.2]), true);
    let output = massprop(&mut app, i, polyline);
    assert_lines(
        &output,
        &[
            "Moments about centroid  X=0.00006667  Y=0.00001667  XY=0.0000",
            "Section modulus  X=0.0006667  Y=0.0003333",
        ],
    );
}
