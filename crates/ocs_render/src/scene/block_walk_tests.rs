//! The walks that look for one kind of object through block references (the
//! solids, fills, masks and pictures placed by them) go down only to the
//! blocks that hold that kind: the references in a site plan to blocks of
//! plain lines are not opened, member by member, to find none.

use document::entities::{
    BoundaryEdge, BoundaryPath, Hatch, Insert, Line, PolyfaceFace, PolyfaceMesh, PolyfaceVertex,
    PolylineEdge, RasterImage, Wipeout,
};
use document::types::{Vector2, Vector3};
use document::EntityType;

use crate::scene::Scene;

fn line(x: f64) -> EntityType {
    EntityType::Line(Line::from_points(Vector3::new(x, 0.0, 0.0), Vector3::new(x, 1.0, 0.0)))
}

/// A site plan placed in Model: lines, 50 references to a block of 200
/// lines, and one reference to a block holding `target`.
fn site(target: EntityType) -> Scene {
    let mut scene = Scene::new();
    scene
        .define_block_from_owned_entities(vec![target], "TARGET", glam::DVec3::ZERO)
        .unwrap();
    scene
        .define_block_from_owned_entities((0..200).map(|i| line(f64::from(i))).collect(), "PLAIN", glam::DVec3::ZERO)
        .unwrap();
    let mut site: Vec<EntityType> = (0..100).map(|i| line(f64::from(i))).collect();
    site.extend((0..50).map(|i| EntityType::Insert(Box::new(Insert::new("PLAIN", Vector3::new(f64::from(i), 5.0, 0.0))))));
    site.push(EntityType::Insert(Box::new(Insert::new("TARGET", Vector3::new(0.0, 10.0, 0.0)))));
    scene.define_block_from_owned_entities(site, "SITE", glam::DVec3::ZERO).unwrap();
    scene.add_entity(EntityType::Insert(Box::new(Insert::new("SITE", Vector3::ZERO))));
    scene
}

/// The block members `walk` looks at, and what it returns.
fn members_visited<T>(walk: impl FnOnce() -> T) -> (usize, T) {
    let visits = || crate::scene::render_graph::BLOCK_MEMBER_VISITS.with(std::cell::Cell::get);
    let before = visits();
    let found = walk();
    (visits() - before, found)
}

/// The site's own 151 members are looked at; the 50 x 200 lines of the
/// plain blocks are not.
fn assert_plain_blocks_skipped(visited: usize, kind: &str) {
    assert!(
        visited < 1000,
        "{visited} block members were visited to find one {kind}, the plain blocks' lines among them"
    );
}

#[test]
fn the_mesh_walk_skips_block_members_that_hold_no_mesh() {
    let mut mesh = PolyfaceMesh::new();
    for (x, y) in [(0.0, 0.0), (4.0, 0.0), (4.0, 4.0), (0.0, 4.0)] {
        mesh.add_vertex(PolyfaceVertex::new(Vector3::new(x, y, 0.0)));
    }
    mesh.add_face(PolyfaceFace::quad(1, 2, 3, 4));
    let scene = site(EntityType::PolyfaceMesh(Box::new(mesh)));
    let (visited, meshes) = members_visited(|| scene.meshes_arc());
    assert_eq!(meshes.len(), 1, "the one mesh is placed");
    assert_plain_blocks_skipped(visited, "mesh");
}

#[test]
fn the_fill_walk_skips_block_members_that_hold_no_fill() {
    let mut hatch = Hatch::new();
    hatch.is_solid = true;
    let mut path = BoundaryPath::new();
    path.add_edge(BoundaryEdge::Polyline(PolylineEdge::new(
        [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]]
            .into_iter()
            .map(|p| Vector2::new(p[0], p[1]))
            .collect(),
        true,
    )));
    hatch.paths.push(path);
    let scene = site(EntityType::Hatch(Box::new(hatch)));
    let (visited, fills) = members_visited(|| scene.hatch_models_arc());
    assert_eq!(fills.len(), 1, "the one fill is placed");
    assert_plain_blocks_skipped(visited, "fill");
    let (visited, picked) = members_visited(|| scene.insert_hatches_for_click());
    assert_eq!(picked.values().map(Vec::len).sum::<usize>(), 1, "the one fill can be picked");
    assert_plain_blocks_skipped(visited, "fill to pick");
}

#[test]
fn the_mask_walk_skips_block_members_that_hold_no_mask() {
    let mask = Wipeout::polygonal(
        &[
            Vector2::new(-1.0, -1.0),
            Vector2::new(1.0, -1.0),
            Vector2::new(1.0, 1.0),
            Vector2::new(-1.0, 1.0),
        ],
        0.5,
    );
    let scene = site(EntityType::Wipeout(Box::new(mask)));
    let (visited, masks) = members_visited(|| scene.wipeout_models_arc());
    assert_eq!(masks.len(), 1, "the one mask is placed");
    assert_plain_blocks_skipped(visited, "mask");
}

#[test]
fn the_picture_walk_skips_block_members_that_hold_no_picture() {
    let folder = std::env::temp_dir().join(format!("ocs-block-walk-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("picture.png");
    image::RgbaImage::from_pixel(2, 2, image::Rgba([200, 40, 40, 255])).save(&file).unwrap();
    let picture = RasterImage::with_size(
        file.to_str().unwrap(),
        Vector3::new(0.0, 0.0, 0.0),
        16.0,
        16.0,
        10.0,
        10.0,
    );
    let scene = site(EntityType::RasterImage(Box::new(picture)));
    let (visited, pictures) = members_visited(|| scene.images_arc());
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(pictures.len(), 1, "the one picture is placed");
    assert_plain_blocks_skipped(visited, "picture");
}
