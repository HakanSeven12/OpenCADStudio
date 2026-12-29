//! A block is drawn where its multileader stores it, and an edit puts it where
//! the end of the landing touches it. The places are those measured with labels
//! made in the reference application.

use document::entities::hatch::{BoundaryEdge, BoundaryPath, PolylineEdge};
use document::entities::{
    Arc, AttributeDefinition, BlockContentConnectionType, Circle, Hatch, Insert, LeaderContentType,
    Line, LwPolyline, LwVertex, MultiLeader, Solid, Text,
};
use document::tables::BlockRecord;
use document::types::{Transform, Vector3};
use document::{Document, EntityType, Handle};
use glam::DVec3;
use rstest::rstest;

use super::block_ref::insert_transform;
use super::dispatch::apply_transform;
use super::multileader::{block_content_insert, landing_end};
use super::multileader_plane::{coordinates_of, dvec, vector};
use super::multileader_text::{follow_edit, settle};
use super::transform::{codec_transform, reflection_about_xy_line, EntityTransform, WorkingPlane};
use crate::text::test_font::bear_shx_drawing;
use BlockContentConnectionType::{BasePoint, BlockExtents};

fn at(x: f64, y: f64) -> Vector3 {
    Vector3::new(x, y, 0.0)
}

fn line(from: [f64; 2], to: [f64; 2]) -> EntityType {
    EntityType::Line(Line::from_points(at(from[0], from[1]), at(to[0], to[1])))
}

fn circle(x: f64, radius: f64) -> EntityType {
    EntityType::Circle(Circle::from_center_radius(at(x, 0.0), radius))
}

fn polygon(corners: &[[f64; 2]]) -> EntityType {
    let mut outline = LwPolyline::new();
    outline.is_closed = true;
    outline.vertices = corners
        .iter()
        .map(|&[x, y]| LwVertex::from_coords(x, y))
        .collect();
    EntityType::LwPolyline(outline)
}

/// Half as high as the triangle of the tests, which stands on its insertion point
/// and is six wide.
const HALF: f64 = 2.598_076_211_353_316;
const TRIANGLE: [[f64; 2]; 3] = [[-3.0, 0.0], [3.0, 0.0], [0.0, 2.0 * HALF]];

/// What the block `name` is made of.
fn pieces(name: &str) -> Vec<EntityType> {
    match name {
        "ROUND" | "ROUND BY ITS SIDE" => vec![circle(0.0, 3.0)],
        "RAISED" => {
            let at = Vector3::new(0.0, 0.0, 7.0);
            vec![EntityType::Circle(Circle::from_center_radius(at, 3.0))]
        }
        "TRIANGLE" => vec![polygon(&TRIANGLE)],
        "SIDES" => (0..3)
            .map(|i| line(TRIANGLE[i], TRIANGLE[(i + 1) % 3]))
            .collect(),
        "BOX" => vec![polygon(&[
            [-4.0, -2.0],
            [4.0, -2.0],
            [4.0, 2.0],
            [-4.0, 2.0],
        ])],
        "PAIR" => vec![circle(-6.0, 1.0), circle(6.0, 2.0)],
        "GAP" => vec![
            line([-6.0, 1.0], [-6.0, 3.0]),
            line([6.0, -3.0], [6.0, -1.0]),
        ],
        "FLAG" => {
            let [foot, top, tip, back] = [[0.0, 0.0], [0.0, 6.0], [5.0, 4.5], [0.0, 3.0]];
            vec![line(foot, top), line(top, tip), line(tip, back)]
        }
        "BOW" => vec![EntityType::Arc(Arc::from_center_radius_angles(
            at(0.0, 0.0),
            4.0,
            0.5,
            2.6,
        ))],
        "NEST" => vec![EntityType::Insert(Box::new(Insert::new("TRIANGLE", at(2.0, 1.0))))],
        "TURNED NEST" => {
            let mut nested = Insert::new("TRIANGLE", at(2.0, 1.0));
            nested.set_x_scale(2.0);
            nested.set_y_scale(2.0);
            nested.rotation = 30_f64.to_radians();
            vec![EntityType::Insert(Box::new(nested))]
        }
        "FULL" => {
            let corners =
                [[-3.0, -1.0], [3.0, -1.0], [-3.0, 5.0], [3.0, 5.0]].map(|[x, y]| at(x, y));
            let [first, second, third, fourth] = corners;
            vec![EntityType::Solid(Box::new(Solid::new(first, second, third, fourth)))]
        }
        "HATCH" => {
            let corners = [[-3.0, 0.0], [3.0, 0.0], [0.0, 5.0]].map(|[x, y]| at(x, y));
            let mut path = BoundaryPath::new();
            let outline = PolylineEdge {
                vertices: corners.to_vec(),
                is_closed: true,
            };
            path.edges.push(BoundaryEdge::Polyline(outline));
            let mut hatch = Hatch::solid();
            hatch.add_path(path);
            vec![EntityType::Hatch(Box::new(hatch))]
        }
        "TAGGED" => {
            let mut tag =
                AttributeDefinition::new("NUMBER".into(), "Number".into(), "WIDE TAG".into());
            tag.insertion_point = at(-9.0, 7.0);
            tag.height = 2.0;
            vec![circle(0.0, 3.0), EntityType::AttributeDefinition(Box::new(tag))]
        }
        // Inked from 0 to 22, a stem eight high between two flat signs.
        "WORD" => {
            let mut word = Text::with_value("BIB", at(0.0, 0.0));
            word.style = "BEAR".into();
            word.height = 8.0;
            vec![EntityType::Text(Box::new(word))]
        }
        "CONSTANT" => {
            let mut word = AttributeDefinition::new("B".into(), String::new(), "BIB".into());
            word.text_style = "BEAR".into();
            word.height = 8.0;
            word.flags.constant = true;
            vec![EntityType::AttributeDefinition(Box::new(word))]
        }
        other => panic!("no block {other}"),
    }
}

/// Define `name` in `document`, and the block it holds.
fn define(document: &mut Document, name: &str) -> Handle {
    if let Some(record) = document.block_records.get(name) {
        return record.handle;
    }
    if name.contains("NEST") {
        define(document, "TRIANGLE");
    }
    let mut record = BlockRecord::new(name);
    record.handle = document.allocate_handle();
    if name == "ROUND BY ITS SIDE" {
        record.base_point = at(-3.0, 0.0);
    }
    let block = record.handle;
    document.block_records.add(record).expect("a new block");
    for mut piece in pieces(name) {
        piece.common_mut().owner_handle = block;
        document.add_entity(piece).expect("its pieces");
    }
    block
}

/// A label that holds `block`, with a landing four long that ends at 16 to the
/// right of its leader or at -16 to the left. Nothing says yet where the block is.
fn label(block: Handle, attachment: BlockContentConnectionType, side: f64) -> MultiLeader {
    let mut ml = MultiLeader::new();
    ml.content_type = LeaderContentType::Block;
    ml.block_content_handle = Some(block);
    ml.block_connection_type = attachment;
    let context = &mut ml.context;
    context.has_block_contents = true;
    context.block_content_handle = Some(block);
    context.block_connection_type = attachment;
    context.content_base_point = at(16.0 * side, 9.0);
    context.block_content_location = context.content_base_point;
    let root = context.add_leader_root();
    root.create_line(vec![at(0.0, 0.0)]);
    root.connection_point = at(12.0 * side, 9.0);
    root.direction = at(side, 0.0);
    root.landing_distance = 4.0;
    ml
}

/// The label as other programs store it with its block at `place`: beside the place
/// is the matrix the block is drawn with.
fn stored_at(mut ml: MultiLeader, place: Vector3) -> MultiLeader {
    let context = &mut ml.context;
    let (sin, cos) = context.block_rotation.sin_cos();
    let size = context.block_content_scale;
    context.block_content_location = place;
    context.transform_matrix = [
        [size.x * cos, -size.y * sin, 0.0, place.x],
        [size.x * sin, size.y * cos, 0.0, place.y],
        [0.0, 0.0, size.z, place.z],
        [0.0, 0.0, 0.0, 1.0],
    ]
    .concat()
    .try_into()
    .expect("sixteen numbers");
    ml
}

#[track_caller]
fn assert_at(got: Vector3, want: Vector3) {
    assert!((got - want).length() < 1e-4, "{got:?} is not {want:?}");
}

/// What the block of a label is drawn with.
fn matrix(document: &Document, ml: &MultiLeader) -> Transform {
    insert_transform(
        document,
        &block_content_insert(document, ml).expect("a block"),
    )
}

/// Where the insertion point of the block of a label is drawn. A reference stores it
/// in its object coordinates.
fn drawn(document: &Document, ml: &MultiLeader) -> Vector3 {
    let insert = block_content_insert(document, ml).expect("a block");
    vector(coordinates_of(ml).to_world(dvec(insert.insert_point)))
}

/// The block is drawn at `place`, and is stored there as another program would.
#[track_caller]
fn assert_stands(document: &Document, ml: &MultiLeader, place: Vector3) {
    assert_at(ml.context.block_content_location, place);
    assert_at(drawn(document, ml), place);
    let stored = ml.context.transform_matrix;
    for (row, want) in matrix(document, ml).matrix.m.iter().enumerate() {
        let got = &stored[4 * row..4 * row + 4];
        let same = got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-9);
        assert!(same, "row {row} is {got:?}, not {want:?}");
    }
}

/// How far the insertion point of each block is from the end of a landing that
/// comes from the left and of one that comes from the right.
#[rstest]
#[case::circle("ROUND", BlockExtents, [3.0, 0.0], [-3.0, 0.0])]
#[case::circle_by_its_middle("ROUND", BasePoint, [3.0, 0.0], [-3.0, 0.0])]
#[case::box_around_its_middle("BOX", BlockExtents, [4.0, 0.0], [-4.0, 0.0])]
#[case::triangle("TRIANGLE", BlockExtents, [1.5, -HALF], [-1.5, -HALF])]
#[case::triangle_by_its_foot("TRIANGLE", BasePoint, [3.0, 0.0], [-3.0, 0.0])]
#[case::triangle_of_lines("SIDES", BlockExtents, [1.5, -HALF], [-1.5, -HALF])]
#[case::two_circles("PAIR", BlockExtents, [7.0, 0.0], [-8.0, 0.0])]
#[case::nothing_in_the_way("GAP", BlockExtents, [0.0, 0.0], [0.0, 0.0])]
#[case::flag("FLAG", BlockExtents, [0.0, -3.0], [0.0, -3.0])]
#[case::flag_by_its_foot("FLAG", BasePoint, [0.0, 0.0], [0.0, 0.0])]
#[case::arc("BOW", BlockExtents, [2.6917, -2.95885], [-2.6917, -2.95885])]
#[case::arc_by_its_centre("BOW", BasePoint, [0.0, 0.0], [0.0, 0.0])]
#[case::block_in_a_block("NEST", BlockExtents, [-0.5, -3.59808], [-3.5, -3.59808])]
#[case::turned_block_in_a_block("TURNED NEST", BlockExtents, [3.19615, -5.5], [-4.59808, -5.5])]
#[case::solid("FULL", BlockExtents, [3.0, -2.0], [-3.0, -2.0])]
#[case::hatch_is_no_line("HATCH", BlockExtents, [0.0, -2.5], [0.0, -2.5])]
#[case::attribute_does_not_count("TAGGED", BlockExtents, [3.0, 0.0], [-3.0, 0.0])]
#[case::text_as_a_box("WORD", BlockExtents, [0.0, -4.0], [-22.0, -4.0])]
#[case::constant_attribute_by_its_value("CONSTANT", BlockExtents, [0.0, -4.0], [-22.0, -4.0])]
#[case::base_point_of_its_own("ROUND BY ITS SIDE", BlockExtents, [0.0, 0.0], [-6.0, 0.0])]
#[case::by_a_base_point_of_its_own("ROUND BY ITS SIDE", BasePoint, [0.0, 0.0], [-6.0, 0.0])]
fn a_block_is_where_the_end_of_the_landing_touches_it(
    #[case] name: &str,
    #[case] attachment: BlockContentConnectionType,
    #[case] from_the_left: [f64; 2],
    #[case] from_the_right: [f64; 2],
) {
    let mut document = bear_shx_drawing();
    let block = define(&mut document, name);
    for (side, [x, y]) in [(1.0, from_the_left), (-1.0, from_the_right)] {
        let mut ml = label(block, attachment, side);
        settle(&mut ml, &document);
        assert_stands(&document, &ml, at(16.0 * side + x, 9.0 + y));
    }
}

/// A leader that has no landing to show runs on to the insertion point of a block
/// attached by it, and to the side of one attached by its extents.
#[rstest]
#[case::by_its_insertion_point(BasePoint, at(16.0, 9.0))]
#[case::by_its_extents(BlockExtents, at(17.5, 9.0 - HALF))]
fn a_leader_without_a_landing_reaches_its_block(
    #[case] attachment: BlockContentConnectionType,
    #[case] place: Vector3,
) {
    let mut document = Document::default();
    let block = define(&mut document, "TRIANGLE");
    let mut ml = label(block, attachment, 1.0);
    ml.enable_dogleg = false;
    settle(&mut ml, &document);
    assert_stands(&document, &ml, place);
}

/// The leader ends as high as what it meets.
#[rstest]
fn a_raised_block_is_met_at_its_height(
    #[values(BasePoint, BlockExtents)] attachment: BlockContentConnectionType,
) {
    let mut document = Document::default();
    let block = define(&mut document, "RAISED");
    let mut ml = label(block, attachment, 1.0);
    settle(&mut ml, &document);
    assert_stands(&document, &ml, Vector3::new(19.0, 9.0, -7.0));
}

/// Turned or larger, the block turns and grows about its middle, and the landing
/// touches what is drawn.
#[rstest]
#[case::turned("TRIANGLE", 30.0, 1.0, 0.0, [2.59808, -2.25], [-1.29904, -2.25])]
#[case::twice_as_large("TRIANGLE", 0.0, 2.0, 0.0, [3.0, -2.0 * HALF], [-3.0, -2.0 * HALF])]
#[case::turned_and_larger("TRIANGLE", 30.0, 2.0, 0.0, [5.19615, -4.5], [-2.59808, -4.5])]
#[case::turned_box("BOX", 30.0, 1.0, 0.0, [4.0, 0.0], [-4.0, 0.0])]
#[case::in_a_turned_ucs("TRIANGLE", 30.0, 1.0, 30.0, [2.59808, -1.5], [0.0, -3.0])]
fn a_turned_block_is_where_the_end_of_the_landing_touches_it(
    #[case] name: &str,
    #[case] turn: f64,
    #[case] scale: f64,
    #[case] landing: f64,
    #[case] from_the_left: [f64; 2],
    #[case] from_the_right: [f64; 2],
) {
    let mut document = Document::default();
    let block = define(&mut document, name);
    for (side, [x, y]) in [(1.0, from_the_left), (-1.0, from_the_right)] {
        let mut ml = label(block, BlockExtents, side);
        ml.block_rotation = turn.to_radians();
        ml.context.block_rotation = ml.block_rotation;
        ml.block_scale = Vector3::new(scale, scale, scale);
        ml.context.block_content_scale = ml.block_scale;
        let (sin, cos) = landing.to_radians().sin_cos();
        ml.context.leader_roots[0].direction = at(side * cos, side * sin);
        let end = landing_end(&ml, &ml.context.leader_roots[0], 1.0);
        ml.context.content_base_point = end;
        ml.context.block_content_location = end;
        settle(&mut ml, &document);
        assert_stands(&document, &ml, end + at(x, y));
    }
}

/// In an elevation it stands as on the level.
#[test]
fn a_block_of_an_elevation_is_where_the_end_of_the_landing_touches_it() {
    let mut document = Document::default();
    let block = define(&mut document, "TRIANGLE");
    let plane = WorkingPlane::new(DVec3::new(100.0, 50.0, 25.0), DVec3::X, DVec3::Z);
    let level = label(block, BlockExtents, 1.0);
    let placed = plane.place_entity(EntityType::MultiLeader(Box::new(level)));
    let EntityType::MultiLeader(mut ml) = placed else {
        panic!("still a label");
    };
    settle(&mut ml, &document);
    let want = plane.to_world(DVec3::new(17.5, 9.0 - HALF, 0.0));
    let got = ml.context.block_content_location;
    assert!(
        DVec3::new(got.x, got.y, got.z).distance(want) < 1e-9,
        "{got:?} is not {want}"
    );
}

/// A label is moved with the matrix of its block left behind, as other programs do
/// too: the block is drawn where it is stored all the same.
#[test]
fn a_block_is_drawn_where_it_is_stored_and_not_where_its_matrix_says() {
    let mut document = Document::default();
    let block = define(&mut document, "ROUND");
    let mut ml = stored_at(label(block, BlockExtents, 1.0), at(25.0, 9.0));
    ml.context.block_content_location = at(30.0, 9.0);
    assert_at(drawn(&document, &ml), at(30.0, 9.0));
}

/// The block is drawn where its label stores it, also when its landing asks for it
/// elsewhere, as after its definition was changed, until something edits the label.
#[test]
fn a_block_stays_where_it_is_stored() {
    let mut document = Document::default();
    let block = define(&mut document, "ROUND");
    let mut ml = stored_at(label(block, BlockExtents, 1.0), at(19.0, 9.0));
    for entity in document.entities_mut() {
        if let EntityType::Circle(circle) = entity {
            circle.radius = 6.0;
        }
    }
    assert_stands(&document, &ml, at(19.0, 9.0));
    settle(&mut ml, &document);
    assert_stands(&document, &ml, at(22.0, 9.0));
}

/// An older version of this program could gather balloons and turn the leader of the
/// first one the wrong way. It put them in their row, with no matrix.
#[test]
fn a_block_of_an_older_version_stays_in_its_row() {
    let mut document = Document::default();
    let block = define(&mut document, "ROUND");
    for (base, led) in [(22.0, true), (28.0, true), (22.0, false), (28.0, false)] {
        let mut ml = label(block, BlockExtents, 1.0);
        ml.context.block_content_location = at(25.0, 9.0);
        ml.context.content_base_point = at(base, 9.0);
        ml.context.leader_roots[0].connection_point = at(base + 4.0, 9.0);
        if !led {
            ml.context.leader_roots.clear();
        }
        assert_at(drawn(&document, &ml), at(25.0, 9.0));
    }
}

/// Older versions of this program drew the block by its landing. Where one of them left
/// behind the place of the block or its matrix, or stored none, it still is.
#[test]
fn a_block_left_behind_is_drawn_by_its_landing() {
    let mut document = Document::default();
    let round = define(&mut document, "ROUND");
    define(&mut document, "BOX");
    type Edit = fn(&mut MultiLeader, &Document);
    let edits: [(&str, Edit, Vector3); 6] = [
        (
            "made there",
            |ml, _| ml.context.transform_matrix = MultiLeader::new().context.transform_matrix,
            at(19.0, 9.0),
        ),
        (
            "larger",
            |ml, _| ml.context.block_content_scale = Vector3::new(4.0, 4.0, 4.0),
            at(28.0, 9.0),
        ),
        (
            "longer landing",
            |ml, _| {
                ml.context.leader_roots[0].landing_distance = 6.0;
                ml.context.content_base_point = at(18.0, 9.0);
                ml.context.block_content_location = at(18.0, 9.0);
            },
            at(21.0, 9.0),
        ),
        (
            "another block, where the first one was stored",
            |ml, document| {
                let block = document.block_records.get("BOX").map(|block| block.handle);
                ml.context.content_base_point = ml.context.block_content_location;
                ml.block_content_handle = block;
                ml.context.block_content_handle = block;
            },
            at(20.0, 9.0),
        ),
        (
            "another block, at another annotation scale",
            |ml, document| {
                let block = document.block_records.get("BOX").map(|block| block.handle);
                ml.block_content_handle = block;
            },
            at(20.0, 9.0),
        ),
        (
            "without the leader it had",
            |ml, _| {
                ml.context.block_content_location = ml.context.content_base_point;
                ml.context.leader_roots.clear();
            },
            at(19.0, 9.0),
        ),
    ];
    for (name, edit, place) in edits {
        let mut ml = stored_at(label(round, BlockExtents, 1.0), at(25.0, 9.0));
        assert_at(drawn(&document, &ml), at(25.0, 9.0));
        edit(&mut ml, &document);
        let got = drawn(&document, &ml);
        assert!((got - place).length() < 1e-9, "{name}: {got:?}");
        // The next edit stores it there.
        settle(&mut ml, &document);
        assert_stands(&document, &ml, place);
    }
}

/// What moves, turns or mirrors a label takes every point of its block along, with
/// the matrix that is stored for it.
#[rstest]
#[case::moved(EntityTransform::Translate(DVec3::new(5.0, 7.0, 3.0)))]
#[case::scaled(EntityTransform::Scale { center: DVec3::ONE, factor: 2.0 })]
#[case::turned(EntityTransform::Rotate { center: DVec3::ONE, axis: DVec3::Z, angle_rad: 0.5 })]
#[case::turned_up(EntityTransform::Rotate { center: DVec3::ONE, axis: DVec3::X, angle_rad: 1.0 })]
#[case::mirrored(EntityTransform::Mirror { p1: DVec3::ONE, p2: DVec3::new(5.0, 9.0, 1.0), working_normal: DVec3::Z })]
#[case::mirrored_with_a_block(EntityTransform::Affine(reflection_about_xy_line(
    DVec3::ONE,
    DVec3::new(5.0, 9.0, 1.0)
)))]
fn a_transform_takes_the_whole_block_along(#[case] by: EntityTransform) {
    let mut document = Document::default();
    let block = define(&mut document, "FLAG");
    let mut ml = label(block, BlockExtents, 1.0);
    ml.block_rotation = 0.3;
    ml.context.block_rotation = 0.3;
    let ml = stored_at(ml, at(21.0, 3.0));
    let was = matrix(&document, &ml);
    assert_at(was.apply(Vector3::ZERO), at(21.0, 3.0));
    let mut entity = EntityType::MultiLeader(Box::new(ml));
    apply_transform(&mut entity, &by);
    let EntityType::MultiLeader(ml) = entity else {
        panic!("still a label");
    };
    let is = matrix(&document, &ml);
    let moved = codec_transform(&by);
    for corner in [at(0.0, 0.0), at(0.0, 6.0), at(5.0, 4.5)] {
        assert_at(is.apply(corner), moved.apply(was.apply(corner)));
    }
    assert_stands(&document, &ml, moved.apply(at(21.0, 3.0)));
}

/// A script that changes the size of a balloon, or how it is attached, leaves its place
/// to its landing.
#[test]
fn a_script_leaves_the_place_of_a_balloon_to_its_landing() {
    let mut document = Document::default();
    let block = define(&mut document, "TRIANGLE");
    let mut was = label(block, BlockExtents, 1.0);
    settle(&mut was, &document);
    let after = |change: fn(&mut MultiLeader)| {
        let mut ml = was.clone();
        change(&mut ml);
        follow_edit(&was, &mut ml, &document);
        ml
    };
    let larger = after(|ml| ml.context.block_content_scale = Vector3::new(2.0, 2.0, 2.0));
    assert_stands(&document, &larger, at(19.0, 9.0 - 2.0 * HALF));
    let held = after(|ml| ml.block_connection_type = BasePoint);
    assert_stands(&document, &held, at(19.0, 9.0));
}

/// One that gives a balloon another place has it as it says, and so does what takes an
/// edit back.
#[test]
fn a_balloon_given_a_place_is_left_as_it_is() {
    let mut document = Document::default();
    let block = define(&mut document, "ROUND");
    let mut older = label(block, BlockExtents, 1.0);
    older.context.block_content_location = older.context.content_base_point;
    let kept = stored_at(label(block, BlockExtents, 1.0), at(25.0, 9.0));
    for was in [older, kept] {
        let mut moved = was.clone();
        let step = Vector3::new(5.0, 7.0, 0.0);
        let context = &mut moved.context;
        context.block_content_location = context.block_content_location + step;
        context.content_base_point = context.content_base_point + step;
        let root = &mut context.leader_roots[0];
        root.connection_point = root.connection_point + step;
        for (from, to) in [(&was, &moved), (&moved, &was)] {
            let mut ml = to.clone();
            follow_edit(from, &mut ml, &document);
            assert_eq!(&ml, to);
        }
        assert_at(drawn(&document, &moved), drawn(&document, &was) + step);
    }
}
