//! What XCLIP lets show in depth. Its front and its back plane were kept with the clip and
//! never applied, a solid in a clipped block was not cut at all, and of a frame along the
//! boundary two sides showed and two did not.

use super::*;
use crate::output::pdf_export::PlotContent;
use crate::scene::model::mesh_model::MeshLodSet;
use document::entities::{
    BoundaryEdge, BoundaryPath, Circle, Face3D, Hatch, Insert, Line, LwPolyline, PolylineEdge,
    RasterImage, Wipeout,
};
use document::types::{Vector2, Vector3};
use document::{EntityType, Handle};
use glam::DVec3;
use rstest::rstest;
use std::sync::Arc;

fn new_app() -> OpenCADStudio {
    let mut app = OpenCADStudio::new_for_test();
    app.automation_op(r#"{"op":"new"}"#);
    run(&mut app, "XCLIPFRAME 0");
    app
}

fn run(app: &mut OpenCADStudio, line: &str) {
    let task = app.run_command_line(line);
    app.drive_headless_task(task).expect("the command");
}

fn scene(app: &mut OpenCADStudio) -> &mut crate::scene::Scene {
    &mut app.tabs[app.active_tab].scene
}

/// A block of `members` where they are, as the only object of the drawing.
fn block_of(app: &mut OpenCADStudio, members: Vec<EntityType>) -> Handle {
    let scene = scene(app);
    scene.define_block_raw("PIECE", Vector3::ZERO, members);
    let block = Insert::new("PIECE", Vector3::ZERO);
    let block = scene.add_entity(EntityType::Insert(Box::new(block)));
    scene.rebuild_derived_caches();
    block
}

/// The same of the solids that commands draw.
fn block_of_solids(app: &mut OpenCADStudio, commands: &[&str]) -> Handle {
    for command in commands {
        run(app, command);
    }
    run(app, "SELECT ALL \"\"");
    run(app, "-BLOCK PIECE 0,0,0 P \"\"");
    let document = &scene(app).session.document;
    let space = document.header.model_space_block_handle;
    let block = document.entities().find_map(|entity| match entity {
        EntityType::Insert(insert) if insert.common.owner_handle == space => {
            Some(insert.common.handle)
        }
        _ => None,
    });
    block.expect("the block")
}

fn clip(app: &mut OpenCADStudio, words: &str) {
    run(app, "SELECT ALL \"\"");
    run(app, &format!("XCLIP {words}"));
}

fn at(x: f64, y: f64, z: f64) -> Vector3 {
    Vector3::new(x, y, z)
}

fn line(from: Vector3, to: Vector3) -> EntityType {
    EntityType::Line(Line::from_points(from, to))
}

/// Eleven level lines, one above the other.
fn levels() -> Vec<EntityType> {
    let level = |z: i32| line(at(0.0, 0.0, z.into()), at(8.0, 0.0, z.into()));
    (-5..=5).map(level).collect()
}

/// Every point of the lines that the block shows.
fn points(app: &mut OpenCADStudio, block: Handle) -> Vec<DVec3> {
    let name = block.value().to_string();
    let wires = scene(app).entity_wires();
    // The frame of the clip is off.
    let own = wires
        .iter()
        .filter(|wire| wire.name == name && wire.display_visible);
    own.flat_map(|wire| (0..wire.points.len()).map(|i| wire.point_world(i, 0.0)))
        .filter(|at| at.is_finite())
        .collect()
}

/// The heights the block has lines at, or their places along another axis.
fn shown(app: &mut OpenCADStudio, block: Handle, axis: usize) -> Vec<i64> {
    let at = |at: DVec3| at[axis].round() as i64;
    let mut shown: Vec<i64> = points(app, block).into_iter().map(at).collect();
    shown.sort_unstable();
    shown.dedup();
    shown
}

#[rstest]
#[case::on_the_plan("", "C D 3 D -2", "", (-2..=3).collect())]
#[case::through_points("", "C 0,0,3 0,0,-2", "", (-2..=3).collect())]
// From the plane the boundary was drawn on.
#[case::on_a_raised_plane("UCS ORIGIN 0,0,1", "C D 3 D -2", "", (-1..=4).collect())]
#[case::through_points_on_it("UCS ORIGIN 0,0,1", "C 0,0,3 0,0,-2", "", (-1..=4).collect())]
// It goes with the block.
#[case::moved_since("", "C D 3 D -2", "MOVE 0,0,0 0,0,4", (2..=7).collect())]
#[case::larger_since("", "C D 3 D -2", "SCALE 0,0,0 2", vec![-4, -2, 0, 2, 4, 6])]
#[case::taken_away("", "C D 3 D -2", "XCLIP C R R", (-5..=5).collect())]
#[case::off("", "C D 3 D -2", "XCLIP OFF", (-5..=5).collect())]
#[case::undone("", "C D 3 D -2", "U", (-5..=5).collect())]
// A front plane behind the back one is not applied.
#[case::front_behind_back("", "C D -3 D 2", "", (-5..=5).collect())]
#[case::by_points_too("", "C 0,0,-3 0,0,2", "", (-5..=5).collect())]
fn a_clipped_block_shows_what_lies_between_its_planes(
    #[case] plane: &str,
    #[case] depth: &str,
    #[case] then: &str,
    #[case] want: Vec<i64>,
) {
    let mut app = new_app();
    let block = block_of(&mut app, levels());
    if !plane.is_empty() {
        run(&mut app, plane);
    }
    clip(&mut app, "N R -1,-1 9,1");
    assert_eq!(
        shown(&mut app, block, 2),
        (-5..=5).collect::<Vec<_>>(),
        "before"
    );
    clip(&mut app, depth);
    if !then.is_empty() {
        run(&mut app, "SELECT ALL \"\"");
        run(&mut app, then);
    }
    assert_eq!(shown(&mut app, block, 2), want);
}

/// A boundary drawn on a front looks towards who looks at the front.
#[rstest]
#[case::so_far("C D 3 D -2")]
#[case::through_points("C 0,0,3 0,0,-2")]
fn the_planes_of_an_upright_boundary_lie_before_it_and_behind(#[case] depth: &str) {
    let mut app = new_app();
    let row = |y: i32| line(at(0.0, y.into(), 0.0), at(8.0, y.into(), 0.0));
    let block = block_of(&mut app, (-5..=5).map(row).collect());
    run(&mut app, "UCS X 90");
    clip(&mut app, "N R -1,-1 9,1");
    clip(&mut app, depth);
    assert_eq!(shown(&mut app, block, 1), (-3..=2).collect::<Vec<_>>());
}

/// The plane that is taken away when the other was set wrong leaves the old one.
#[test]
fn a_rejected_front_plane_leaves_the_one_before() {
    let mut app = new_app();
    let block = block_of(&mut app, levels());
    clip(&mut app, "N R -1,-1 9,1");
    clip(&mut app, "C D 3 D -2");
    clip(&mut app, "C D -4 D 4");
    assert_eq!(shown(&mut app, block, 2), (-5..=3).collect::<Vec<_>>());
}

/// Things that stand upright, from 0 to 10 high.
fn upright(kind: &str) -> EntityType {
    let front = at(0.0, -1.0, 0.0);
    match kind {
        "line" => line(at(0.0, 0.0, 0.0), at(20.0, 0.0, 10.0)),
        "circle" => {
            let mut circle = Circle::new();
            (circle.center, circle.radius, circle.normal) = (at(10.0, 5.0, -1.0), 5.0, front);
            EntityType::Circle(circle)
        }
        "face" => EntityType::Face3D(Box::new(Face3D::new(
            at(0.0, 2.0, 0.0),
            at(20.0, 2.0, 0.0),
            at(20.0, 2.0, 10.0),
            at(0.0, 2.0, 10.0),
        ))),
        "fill" => {
            let corners = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
            let corners = corners.map(|[x, y]| Vector2::new(x, y)).to_vec();
            let mut path = BoundaryPath::new();
            path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners, true)));
            let mut hatch = Hatch::solid();
            hatch.paths.push(path);
            (hatch.normal, hatch.elevation) = (front, -3.0);
            EntityType::Hatch(Box::new(hatch))
        }
        "mask" => {
            let mut mask = Wipeout::rectangular(at(0.0, 4.0, 0.0), 20.0, 10.0);
            mask.v_vector = at(0.0, 0.0, mask.v_vector.y);
            EntityType::Wipeout(Box::new(mask))
        }
        _ => {
            let file = format!("ocs-clip-depth-{}.png", std::process::id());
            let file = std::env::temp_dir().join(file);
            image::RgbImage::from_pixel(8, 8, image::Rgb([30, 160, 60]))
                .save(&file)
                .expect("a picture");
            let mut picture =
                RasterImage::new(&file.to_string_lossy(), at(0.0, 5.0, 0.0), 20.0, 10.0);
            picture.v_vector = at(0.0, 0.0, picture.v_vector.y);
            EntityType::RasterImage(Box::new(picture))
        }
    }
}

/// How high what a plot of the front has of the block lies, over a line at -10.
fn heights(content: &PlotContent, block: Handle, mark: Handle) -> [f64; 2] {
    let points = |handle: Handle| {
        let name = handle.value().to_string();
        let own = content.wires.iter().filter(move |wire| wire.name == name);
        own.flat_map(|wire| {
            let fill = wire.fill_tris.iter().map(|at| f64::from(at[1]));
            let line = (0..wire.points.len()).map(|i| wire.point_world(i, 0.0).y);
            line.chain(fill).collect::<Vec<_>>()
        })
    };
    let fills = content.hatches.iter().chain(&content.wipeouts);
    let fills = fills.flat_map(|fill| {
        let from = fill.world_origin[1];
        fill.boundary.iter().map(move |at| from + f64::from(at[1]))
    });
    let pictures = content
        .images
        .iter()
        .flat_map(|plot| plot.image.verts.iter());
    let pictures = pictures.map(|v| f64::from(v.pos[1]) + f64::from(v.pos_low[1]));
    let ground = points(mark).fold(f64::MAX, f64::min) + 10.0;
    let own = points(block)
        .chain(fills)
        .chain(pictures)
        .filter(|y| y.is_finite());
    own.fold([f64::MAX, f64::MIN], |[lo, hi], y| {
        [lo.min(y - ground), hi.max(y - ground)]
    })
}

/// Whatever is in the block ends at the planes, and not only its lines.
#[rstest]
fn everything_ends_at_the_planes(
    #[values("line", "circle", "face", "fill", "mask", "picture")] kind: &str,
) {
    let mut app = new_app();
    run(&mut app, "IMAGEFRAME 0");
    run(&mut app, "WIPEOUTFRAME 0");
    let block = block_of(&mut app, vec![upright(kind)]);
    clip(&mut app, "N R -1,-1 21,11");
    let mark = line(at(0.0, 0.0, -10.0), at(20.0, 0.0, -10.0));
    let mark = scene(&mut app).add_entity(mark);
    run(&mut app, "VIEW FRONT");
    let plotted = |app: &mut OpenCADStudio| {
        let content = app.extents_plot_job().expect("a page").content;
        heights(&content, block, mark)
    };
    let [low, high] = plotted(&mut app);
    assert!(
        low.abs() < 1e-3 && (high - 10.0).abs() < 1e-3,
        "{kind}: {low} to {high}"
    );
    clip(&mut app, "C D 7 D 2");
    let [low, high] = plotted(&mut app);
    assert!(
        (low - 2.0).abs() < 1e-3 && (high - 7.0).abs() < 1e-3,
        "{kind}: {low} to {high}"
    );
}

/// The solids of the drawing.
fn solids(app: &mut OpenCADStudio) -> Vec<Arc<MeshLodSet>> {
    scene(app).meshes_arc().iter().cloned().collect()
}

fn placed(set: &MeshLodSet, high: &[[f32; 3]], low: &[[f32; 3]]) -> Vec<DVec3> {
    let place = |(high, low): (&[f32; 3], &[f32; 3])| {
        let at = DVec3::from(high.map(f64::from)) + DVec3::from(low.map(f64::from));
        let transform = set.instance_transform.expect("a solid of a block");
        let at = transform.apply(Vector3::new(at.x, at.y, at.z));
        DVec3::new(at.x, at.y, at.z)
    };
    high.iter().zip(low).map(place).collect()
}

/// The faces of a solid as triangles, its edges and the border of its cut as pairs.
fn parts(set: &MeshLodSet) -> [Vec<DVec3>; 3] {
    let mesh = &set.geometry_lods()[0];
    let corners = placed(set, &mesh.verts, &mesh.verts_low);
    let faces = mesh.indices.iter().map(|i| corners[*i as usize]).collect();
    let (edges, edges_low) = set.geometry_edges();
    let border = set
        .cut()
        .map(|cut| placed(set, &cut.border, &cut.border_low));
    [
        faces,
        placed(set, edges, edges_low),
        border.unwrap_or_default(),
    ]
}

fn extent(points: &[DVec3]) -> [DVec3; 2] {
    let empty = [DVec3::MAX, DVec3::MIN];
    points
        .iter()
        .fold(empty, |[lo, hi], at| [lo.min(*at), hi.max(*at)])
}

fn near(got: [DVec3; 2], want: [[f64; 3]; 2]) -> bool {
    got.iter()
        .zip(want)
        .all(|(got, want)| got.abs_diff_eq(DVec3::from(want), 1e-4))
}

fn length(lines: &[DVec3]) -> f64 {
    lines
        .as_chunks::<2>()
        .0
        .iter()
        .map(|[a, b]| a.distance(*b))
        .sum()
}

fn area(faces: &[DVec3]) -> f64 {
    let area = |[a, b, c]: &[DVec3; 3]| (*b - *a).cross(*c - *a).length() / 2.0;
    faces.as_chunks::<3>().0.iter().map(area).sum()
}

/// A box of 20 by 10 by 6 cut by the outline, and then by both planes. It is left open.
#[test]
fn a_solid_in_a_clipped_block_is_cut() {
    let mut app = new_app();
    block_of_solids(&mut app, &["BOX 0,0,0 20,10,6"]);
    clip(&mut app, "N R -1,-1 12,11");
    let [set] = &solids(&mut app)[..] else {
        panic!("one solid");
    };
    let [faces, edges, border] = parts(set);
    assert!(
        near(extent(&faces), [[0.0; 3], [12.0, 10.0, 6.0]]),
        "{:?}",
        extent(&faces)
    );
    // Four sides 12 long and the end that is left, and no lid where it is cut.
    assert!(
        (area(&faces) - (2.0 * 12.0 * 16.0 + 60.0)).abs() < 1e-3,
        "{}",
        area(&faces)
    );
    assert!(
        (length(&edges) - (4.0 * 12.0 + 32.0)).abs() < 1e-3,
        "{}",
        length(&edges)
    );
    assert!((length(&border) - 32.0).abs() < 1e-3, "{}", length(&border));
    assert!(border.iter().all(|at| (at.x - 12.0).abs() < 1e-4));

    clip(&mut app, "C D 4 D 1");
    let [set] = &solids(&mut app)[..] else {
        panic!("one solid");
    };
    let [faces, edges, border] = parts(set);
    assert!(
        near(extent(&faces), [[0.0, 0.0, 1.0], [12.0, 10.0, 4.0]]),
        "{:?}",
        extent(&faces)
    );
    assert!(
        (area(&faces) - 3.0 * (24.0 + 10.0)).abs() < 1e-3,
        "{}",
        area(&faces)
    );
    assert!((length(&edges) - 6.0).abs() < 1e-3, "{}", length(&edges));
    assert!(
        (length(&border) - (2.0 * 34.0 + 6.0)).abs() < 1e-3,
        "{}",
        length(&border)
    );

    // Undone it is cut by the outline alone, and off it is whole and shared again.
    run(&mut app, "U");
    let faces = parts(&solids(&mut app)[0])[0].clone();
    assert!(
        near(extent(&faces), [[0.0; 3], [12.0, 10.0, 6.0]]),
        "{:?}",
        extent(&faces)
    );
    clip(&mut app, "OFF");
    let sets = solids(&mut app);
    assert!(sets[0].cut().is_none());
    assert!((area(&parts(&sets[0])[0]) - 760.0).abs() < 1e-3);
}

/// One that no clip reaches is not drawn, and one that lies within it keeps the geometry
/// that all the copies of its block share.
#[test]
fn a_solid_beside_the_boundary_is_all_there_or_not_at_all() {
    let mut app = new_app();
    block_of_solids(&mut app, &["BOX 0,0,0 4,4,4", "BOX 10,0,0 14,4,4"]);
    clip(&mut app, "N R -1,-1 6,6");
    let sets = solids(&mut app);
    assert_eq!(sets.len(), 1);
    assert!(sets[0].cut().is_none());
    assert!(near(extent(&parts(&sets[0])[0]), [[0.0; 3], [4.0; 3]]));
    clip(&mut app, "C D -1 D -3");
    assert!(solids(&mut app).is_empty());
}

/// The outline of a round solid ends at the planes too.
#[test]
fn the_outline_of_a_cut_cylinder_ends_at_the_cut() {
    let mut app = new_app();
    block_of_solids(&mut app, &["CYLINDER 0,0,0 5 10"]);
    clip(&mut app, "N R -6,-6 6,6");
    clip(&mut app, "C D 7 D 2");
    let sets = solids(&mut app);
    let source = sets[0]
        .instance_source
        .as_ref()
        .expect("a solid of a block");
    let outline: Vec<DVec3> = source
        .curved_gens
        .iter()
        .flat_map(|generator| generator.source.outline([0.0, -1.0, 0.0]))
        .map(DVec3::from)
        .collect();
    assert!(
        (length(&outline) - 10.0).abs() < 1e-3,
        "two sides 5 high: {}",
        length(&outline)
    );
    let [low, high] = extent(&outline);
    assert!(
        (low.z - 2.0).abs() < 1e-6 && (high.z - 7.0).abs() < 1e-6,
        "{low} {high}"
    );
    assert!(
        (low.x + 5.0).abs() < 0.05 && (high.x - 5.0).abs() < 0.05,
        "{low} {high}"
    );
}

/// Copies that are cut alike draw one geometry; one that is cut elsewhere has its own.
#[test]
fn copies_of_a_clipped_block_share_the_cut_solid() {
    let mut app = new_app();
    block_of_solids(&mut app, &["BOX 0,0,0 20,10,6"]);
    clip(&mut app, "N R -1,-1 12,11");
    run(&mut app, "SELECT ALL \"\"");
    run(&mut app, "-BLOCK AROUND 0,0,0 P \"\"");
    let scene = scene(&mut app);
    for x in [100.0, 200.3] {
        let copy = Insert::new("AROUND", at(x, 7.1, 3.0));
        scene.add_entity(EntityType::Insert(Box::new(copy)));
    }
    let sets = solids(&mut app);
    assert_eq!(sets.len(), 3);
    let source = |set: &MeshLodSet| set.instance_source.as_ref().map(|source| source.key());
    assert!(source(&sets[0]).is_some());
    assert!(sets
        .iter()
        .all(|set| set.cut().is_some() && source(set) == source(&sets[0])));
}

/// Any outline cuts a solid straight through: one with a corner that goes in, and one that
/// hides what is inside it, whichever way round that was drawn. An edge along a side of it
/// goes with the border unless it is a rectangle, but not what only lies in line with a
/// side: the left of the second box, of which half runs along one. The faces, the edges and
/// the border.
#[rstest]
#[case::a_corner("0,0,0", "N P -1,-1 21,-1 21,5 10,5 10,11 -1,11 \"\"", [570.0, 108.0, 42.0])]
#[case::in_line_with_a_side("10,0,0", "N P -1,-1 21,-1 21,5 10,5 10,11 -1,11 \"\"", [250.0, 52.0, 42.0])]
#[case::inside_out("0,0,0", "N I R 5,2 15,8", [640.0, 144.0, 64.0])]
#[case::inside_out_from_the_right("0,0,0", "N I R 15,2 5,8", [640.0, 144.0, 64.0])]
#[case::inside_out_from_above("0,0,0", "N I R 15,8 5,2", [640.0, 144.0, 64.0])]
#[case::inside_out_from_the_left("0,0,0", "N I R 5,8 15,2", [640.0, 144.0, 64.0])]
// The slope runs from a corner of the box, along an edge of it, to 10,10.
#[case::a_slope("0,0,0", "N P -1,-1 21,-1 21,21 \"\"", [540.0, 92.0, 40.2843])]
#[case::a_rectangle_around_it("0,0,0", "N R 0,0 20,10", [760.0, 144.0, 0.0])]
#[case::a_polygon_around_it("0,0,0", "N P 0,0 20,0 20,10 0,10 \"\"", [760.0, 0.0, 144.0])]
fn a_solid_is_cut_by_any_outline(
    #[case] from: &str,
    #[case] boundary: &str,
    #[case] want: [f64; 3],
) {
    let mut app = new_app();
    block_of_solids(&mut app, &[&format!("BOX {from} 20,10,6")]);
    clip(&mut app, boundary);
    let sets = solids(&mut app);
    let [faces, edges, border] = sets.first().map(|set| parts(set)).unwrap_or_default();
    let got = [area(&faces), length(&edges), length(&border)];
    let near = |(got, want): (&f64, &f64)| (got - want).abs() < 0.01;
    assert!(got.iter().zip(&want).all(near), "{boundary}: {got:?}");
}

/// Things that lie flat, from (-40, -20) to (60, 30).
fn flat(kind: &str) -> EntityType {
    let from = at(-40.0, -20.0, 0.0);
    match kind {
        "line" => line(at(-40.0, 5.0, 0.0), at(60.0, 5.0, 0.0)),
        "solid" => {
            let corners = [
                at(60.0, -20.0, 0.0),
                at(-40.0, 30.0, 0.0),
                at(60.0, 30.0, 0.0),
            ];
            let [b, c, d] = corners;
            EntityType::Solid(Box::new(document::entities::Solid::new(from, b, c, d)))
        }
        "fill" => {
            let corners = [[-40.0, -20.0], [60.0, -20.0], [60.0, 30.0], [-40.0, 30.0]];
            let corners = corners.map(|[x, y]| Vector2::new(x, y)).to_vec();
            let mut path = BoundaryPath::new();
            path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(corners, true)));
            let mut hatch = Hatch::solid();
            hatch.paths.push(path);
            EntityType::Hatch(Box::new(hatch))
        }
        "mask" => EntityType::Wipeout(Box::new(Wipeout::rectangular(from, 100.0, 50.0))),
        _ => {
            let EntityType::RasterImage(picture) = upright("picture") else {
                unreachable!("a picture")
            };
            let picture = RasterImage::new(&picture.file_path, from, 100.0, 50.0);
            EntityType::RasterImage(Box::new(picture))
        }
    }
}

/// How much of a page its faces, fills, masks and pictures cover.
fn covered(content: &PlotContent) -> f64 {
    let turn = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| {
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let triangles = |corners: Vec<[f64; 2]>| -> f64 {
        let triangles = corners.as_chunks::<3>().0.iter();
        triangles
            .map(|[a, b, c]| turn(*a, *b, *c).abs() / 2.0)
            .sum()
    };
    let flat = |at: &[f32; 3]| [f64::from(at[0]), f64::from(at[1])];
    let faces = content.wires.iter();
    let faces = faces.map(|wire| triangles(wire.fill_tris.iter().map(flat).collect()));
    let fills = content.hatches.iter().chain(&content.wipeouts).map(|fill| {
        let (points, faces) = fill.fill_mesh();
        let corner = |index: &u32| points[*index as usize].map(f64::from);
        triangles(faces.iter().map(corner).collect())
    });
    // A picture takes along the rings that cut it: what each leaves out of its box.
    let left_out = |ring: &Vec<[f64; 2]>| {
        let sides = ring.iter().zip(ring.iter().cycle().skip(1));
        let area: f64 = sides.map(|(a, b)| turn(ring[0], *a, *b) / 2.0).sum();
        let empty = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
        let [a, b, c, d] = ring.iter().fold(empty, |[a, b, c, d], [x, y]| {
            [a.min(*x), b.max(*x), c.min(*y), d.max(*y)]
        });
        (b - a) * (d - c) - area.abs()
    };
    let pictures = content.images.iter().map(|plot| {
        let whole = triangles(plot.image.verts.iter().map(|v| flat(&v.pos)).collect());
        whole - plot.clips.iter().map(left_out).sum::<f64>()
    });
    faces.chain(fills).chain(pictures).sum()
}

/// Inside out a clip hides what its boundary goes around and nothing else, also of a block
/// that is larger now than when it was made.
#[rstest]
fn a_block_that_grew_shows_around_an_inverted_clip(
    #[values("line", "solid", "fill", "mask", "picture")] kind: &str,
    #[values("", "C D 1 D -1")] depth: &str,
) {
    let mut app = new_app();
    run(&mut app, "IMAGEFRAME 0");
    run(&mut app, "WIPEOUTFRAME 0");
    let small = line(at(0.0, 5.0, 0.0), at(20.0, 5.0, 0.0));
    let block = block_of(&mut app, vec![small]);
    clip(&mut app, "N I R 15,8 5,2");
    if !depth.is_empty() {
        clip(&mut app, depth);
    }
    let scene = scene(&mut app);
    scene.define_block_raw("GROWN", Vector3::ZERO, vec![flat(kind)]);
    if let Some(EntityType::Insert(insert)) = scene.session.document.get_entity_mut(block) {
        insert.block_name = "GROWN".into();
    }
    scene.rebuild_derived_caches();
    if kind == "line" {
        let line = points(&mut app, block);
        let along: Vec<i64> = line.iter().map(|at| at.x.round() as i64).collect();
        assert_eq!(along, [-40, 5, 15, 60]);
        return;
    }
    // A page has to have lines.
    let frame = line(at(-50.0, -30.0, 0.0), at(70.0, 40.0, 0.0));
    app.tabs[app.active_tab].scene.add_entity(frame);
    let left = covered(&app.extents_plot_job().expect("a page").content);
    clip(&mut app, "OFF");
    let whole = covered(&app.extents_plot_job().expect("a page").content);
    let hidden = 1.0 - left / whole;
    assert!(
        (hidden - 60.0 / 5000.0).abs() < 1e-4,
        "{kind}: {left} of {whole}"
    );
}

/// A click finds what a cut in the middle of a solid leaves by the line where it ends.
#[test]
fn a_solid_without_edges_left_is_found_by_its_border() {
    let mut app = new_app();
    let block = block_of_solids(&mut app, &["BOX 0,0,0 20,10,6"]);
    clip(&mut app, "N R 5,2 15,8");
    let [faces, edges, border] = parts(&solids(&mut app)[0]);
    assert!((area(&faces) - 120.0).abs() < 1e-3 && edges.is_empty() && !border.is_empty());
    let found = |app: &mut OpenCADStudio, x: f64| {
        let found = scene(app).mesh_edges_near_xy(glam::DVec2::new(x, 5.0), 0.1);
        found.iter().any(|(_, handle)| *handle == block)
    };
    assert!(found(&mut app, 5.0) && !found(&mut app, 10.0) && !found(&mut app, 0.0));
}

/// However small the block is drawn.
#[test]
fn a_solid_drawn_very_small_is_cut_too() {
    let mut app = new_app();
    block_of_solids(&mut app, &["BOX 0,0,0 20,10,6"]);
    run(&mut app, "SELECT ALL \"\"");
    run(&mut app, "SCALE 0,0,0 0.0001");
    clip(&mut app, "N R -0.0001,-0.0001 0.0012,0.0011");
    let sets = solids(&mut app);
    let faces = parts(&sets[0])[0]
        .iter()
        .map(|at| *at * 1e4)
        .collect::<Vec<_>>();
    assert!(sets[0].cut().is_some());
    assert!((area(&faces) - 444.0).abs() < 0.1, "{}", area(&faces));
}

/// Where the faces are painted a plot shows where they end; as a wireframe only the
/// edges that are left.
#[test]
fn a_hidden_plot_shows_the_border_of_a_cut_solid() {
    let mut app = new_app();
    let block = block_of_solids(&mut app, &["BOX 0,0,0 20,10,6"]);
    clip(&mut app, "N R -1,-1 21,11");
    clip(&mut app, "C D 4 D 1");
    run(&mut app, "VIEW FRONT");
    // How far apart the outermost level lines of the plot lie that go all along the box.
    let level = |app: &mut OpenCADStudio, style: &str| -> Option<f64> {
        run(app, &format!("VSCURRENT {style}"));
        let content = app.extents_plot_job().expect("a page").content;
        let name = block.value().to_string();
        let wires = content.wires.iter().filter(|wire| wire.name == name);
        let mut along = std::collections::BTreeMap::<i64, f64>::new();
        for wire in wires {
            for i in 1..wire.points.len() {
                let [a, b] = [i - 1, i].map(|i| wire.point_world(i, 0.0));
                if (a.y - b.y).abs() < 1e-6 {
                    *along.entry((a.y * 1e3).round() as i64).or_default() += (a.x - b.x).abs();
                }
            }
        }
        along.retain(|_, length| *length > 19.9);
        let (low, high) = (along.first_key_value()?.0, along.last_key_value()?.0);
        Some((high - low) as f64 / 1e3)
    };
    assert_eq!(level(&mut app, "WIREFRAME2D"), None);
    let apart = level(&mut app, "HIDDENLINE").expect("where the faces end");
    assert!((apart - 3.0).abs() < 2e-3, "{apart}");
}

/// A line that runs along a side of the boundary shows on all sides of a rectangle, and
/// on none of a polygon; the frame that crosses it is cut.
#[rstest]
#[case::a_rectangle("N R 0,0 20,10", 60.0)]
#[case::from_the_other_corner("N R 20,10 0,0", 60.0)]
#[case::a_polygon("N P 0,0 20,0 20,10 0,10 \"\"", 0.0)]
#[case::half_of_it("N R 0,0 10,10", 30.0)]
#[case::a_larger_rectangle("N R -1,-1 21,11", 60.0)]
fn a_frame_along_the_boundary_shows_whole_or_not_at_all(#[case] boundary: &str, #[case] want: f64) {
    let mut app = new_app();
    let corners = [[0.0, 0.0], [20.0, 0.0], [20.0, 10.0], [0.0, 10.0]];
    let mut frame = LwPolyline::from_points(corners.map(|[x, y]| Vector2::new(x, y)).to_vec());
    frame.is_closed = true;
    let block = block_of(&mut app, vec![EntityType::LwPolyline(frame)]);
    clip(&mut app, boundary);
    let name = block.value().to_string();
    let wires = scene(&mut app).entity_wires();
    let own = wires
        .iter()
        .filter(|wire| wire.name == name && wire.display_visible);
    let left: f64 = own
        .flat_map(|wire| {
            (1..wire.points.len()).map(|i| [i - 1, i].map(|i| wire.point_world(i, 0.0)))
        })
        .map(|[a, b]| a.distance(b))
        .filter(|length| length.is_finite())
        .sum();
    assert!((left - want).abs() < 1e-3, "{boundary}: {left}");
}
