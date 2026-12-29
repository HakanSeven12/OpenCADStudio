//! The number of a balloon can be read however its block is turned or mirrored, in
//! the box the block gives it. The angles and the boxes are those measured with
//! balloons made in the reference application.

use document::entities::attribute_definition::HorizontalAlignment as Side;
use document::entities::attribute_definition::VerticalAlignment as Row;
use document::entities::mtext::AttachmentPoint;
use document::entities::{
    AttributeDefinition, AttributeEntity, BlockAttribute, LeaderContentType, MText, MultiLeader,
};
use document::tables::BlockRecord;
use document::types::Vector3;
use document::{Document, EntityType};
use glam::DVec3;
use rstest::rstest;

use super::attribute::attribute_line;
use super::block_ref::insert_matrix;
use super::common::set_fixed_text_heights;
use super::dispatch::apply_transform;
use super::multileader::block_content_insert;
use super::multileader_plane::{coordinates_of, dvec, vector};
use super::text_support::resolve_text_style;
use super::transform::EntityTransform;
use crate::text::test_font::bear_shx_drawing;

/// Inked 12 along its line and 8 up from it, in a font that goes 2 below it.
const NUMBER: &str = "BI";

/// Where the number hangs from in its block.
const POINT: Vector3 = Vector3::new(10.0, 20.0, 0.0);

/// A balloon twice as large as its block, with a number that hangs from [`POINT`].
fn balloon(change: impl FnOnce(&mut AttributeDefinition)) -> (Document, MultiLeader) {
    let mut document = bear_shx_drawing();
    let mut record = BlockRecord::new("BALLOON");
    record.handle = document.allocate_handle();
    let block = record.handle;
    document.block_records.add(record).expect("a new block");
    let mut number = AttributeDefinition::new("NUMBER".into(), "Number".into(), "BB".into());
    number.common.owner_handle = block;
    number.text_style = "BEAR".into();
    number.height = 8.0;
    number.insertion_point = POINT;
    number.alignment_point = POINT;
    change(&mut number);
    let definition = document
        .add_entity(EntityType::AttributeDefinition(Box::new(number)))
        .expect("the number of the block");
    set_fixed_text_heights(&document);

    let mut ml = MultiLeader::new();
    ml.content_type = LeaderContentType::Block;
    ml.block_content_handle = Some(block);
    let mut value = BlockAttribute::new(NUMBER);
    value.attribute_definition_handle = Some(definition);
    ml.block_attributes.push(value);
    let context = &mut ml.context;
    context.has_block_contents = true;
    context.block_content_handle = Some(block);
    context.block_content_scale = Vector3::new(2.0, 2.0, 2.0);
    context.block_content_location = Vector3::new(500.0, 300.0, 0.0);
    context.content_base_point = context.block_content_location;
    let root = context.add_leader_root();
    root.create_line(vec![Vector3::new(400.0, 200.0, 0.0)]);
    root.connection_point = Vector3::new(480.0, 300.0, 0.0);
    root.direction = Vector3::UNIT_X;
    stand(&mut ml, 0.0, false, 0.0);
    (document, ml)
}

fn hung(side: Side, row: Row) -> (Document, MultiLeader) {
    balloon(|number| {
        number.horizontal_alignment = side;
        number.vertical_alignment = row;
    })
}

/// Store the balloon with its block at `turn` and its plane read at `level`, both in
/// degrees. A mirrored block has a scale below zero along its X.
fn stand(ml: &mut MultiLeader, turn: f64, mirrored: bool, level: f64) {
    let context = &mut ml.context;
    context.block_rotation = turn.to_radians();
    let size = context.block_content_scale.x.abs();
    context.block_content_scale.x = if mirrored { -size } else { size };
    let (sin, cos) = level.to_radians().sin_cos();
    context.base_direction = Vector3::new(cos, sin, 0.0);
    context.base_vertical = Vector3::new(-sin, cos, 0.0);
}

fn number(document: &Document, ml: &MultiLeader) -> AttributeEntity {
    let insert = block_content_insert(document, ml).expect("a block");
    insert.attributes.into_iter().next().expect("its number")
}

/// How a number is drawn.
struct Seen {
    /// Its box in the block: left, bottom, right and top.
    ink: [f64; 4],
    /// Where its pen starts in the block.
    start: [f64; 2],
    /// The angle it is read at, in degrees from 0 to 360.
    angle: f64,
    /// Whether its letters are mirrored.
    mirrored: bool,
}

fn seen(document: &Document, ml: &MultiLeader) -> Seen {
    let insert = block_content_insert(document, ml).expect("a block");
    let number = &insert.attributes[0];
    let style = resolve_text_style(&number.text_style, document);
    let placed = attribute_line(number).place(&style, 1.0);
    let to_block = insert_matrix(document, &insert).inverse();
    let plane = coordinates_of(ml);
    let in_block = |[x, y]: [f64; 2]| {
        let at = plane.to_world(DVec3::new(x, y, number.insertion_point.z));
        to_block.transform_point3(at)
    };
    let (start, end) = (in_block(placed.origin), in_block(placed.anchor([2, 3])));
    if !attribute_line(number).has_two_points() {
        let stored = in_block([number.insertion_point.x, number.insertion_point.y]);
        assert!(
            (stored - start).length() < 1e-4,
            "stored at {stored}, not {start}"
        );
    }
    let mirrored = placed.width_factor < 0.0;
    let turned = if mirrored { 180.0 } else { 0.0 };
    Seen {
        ink: [
            start.x.min(end.x),
            start.y.min(end.y),
            start.x.max(end.x),
            start.y.max(end.y),
        ],
        start: [start.x, start.y],
        angle: (f64::from(placed.rotation).to_degrees() + turned).rem_euclid(360.0),
        mirrored,
    }
}

#[track_caller]
fn assert_near<const N: usize>(got: [f64; N], want: [f64; N], what: &str) {
    let near = got.iter().zip(&want).all(|(a, b)| (a - b).abs() < 1e-3);
    assert!(near, "{what}: {got:?} is not {want:?}");
}

#[track_caller]
fn assert_reads(got: f64, want: f64, what: &str) {
    let off = (got - want + 180.0).rem_euclid(360.0) - 180.0;
    assert!(off.abs() < 1e-3, "{what}: read at {got}, not {want}");
}

/// A number is read along the direction its balloon keeps, never upside down against
/// it, and stays in its box. Seen from the other side of its line, one that hangs from
/// its top hangs from the lowest its font goes, and the other way round.
#[rstest]
#[case::as_made(0.0, false, 0.0, 0.0)]
#[case::turned(40.0, false, 40.0, 40.0)]
#[case::turned_upside_down(180.0, false, 180.0, 180.0)]
#[case::turned_further(250.0, false, 250.0, 250.0)]
#[case::mirrored_left_to_right(0.0, true, 0.0, 0.0)]
#[case::mirrored_upside_down(180.0, true, 0.0, 0.0)]
#[case::mirrored_about_a_slope(240.0, true, 60.0, 60.0)]
#[case::turned_and_mirrored(320.0, true, 320.0, 320.0)]
#[case::turned_and_mirrored_upside_down(70.0, true, 70.0, 70.0)]
#[case::read_downwards(80.0, true, 260.0, 260.0)]
#[case::turned_by_its_style(80.0, false, 0.0, 80.0)]
#[case::turned_further_by_its_style(100.0, false, 0.0, 280.0)]
#[case::turned_upside_down_by_its_style(180.0, false, 0.0, 0.0)]
#[case::turned_by_its_style_and_mirrored(330.0, true, 0.0, 330.0)]
#[case::turned_further_by_its_style_and_mirrored(260.0, true, 0.0, 80.0)]
fn a_number_is_read_in_its_box(
    #[case] turn: f64,
    #[case] mirrored: bool,
    #[case] level: f64,
    #[case] reads: f64,
) {
    let along_the_block = turn + if mirrored { 180.0 } else { 0.0 };
    let from_its_end = (reads - along_the_block).rem_euclid(360.0) == 180.0;
    let side_of_its_line = match (from_its_end != mirrored, from_its_end) {
        (false, _) => 0,
        (true, false) => 1,
        (true, true) => 2,
    };
    for (side, row, left, bottom) in [
        (Side::Left, Row::Baseline, 10.0, [20.0; 3]),
        (Side::Center, Row::Baseline, 4.0, [20.0; 3]),
        (Side::Right, Row::Baseline, -2.0, [20.0; 3]),
        (Side::Middle, Row::Baseline, 4.0, [16.0; 3]),
        (Side::Center, Row::Middle, 4.0, [16.0; 3]),
        (Side::Left, Row::Top, 10.0, [12.0, 10.0, 12.0]),
        (Side::Right, Row::Bottom, -2.0, [22.0, 20.0, 20.0]),
    ] {
        let what = format!("{side:?}, {row:?}");
        let (document, mut ml) = hung(side, row);
        stand(&mut ml, turn, mirrored, level);
        let seen = seen(&document, &ml);
        let bottom = bottom[side_of_its_line];
        assert_near(seen.ink, [left, bottom, left + 12.0, bottom + 8.0], &what);
        assert_reads(seen.angle, reads, &what);
        assert!(!seen.mirrored, "{what}: its letters are mirrored");
    }
}

fn mirror(angle: f64) -> EntityTransform {
    let (sin, cos) = angle.to_radians().sin_cos();
    let p1 = DVec3::new(30.0, 70.0, 0.0);
    EntityTransform::Mirror {
        p1,
        p2: p1 + DVec3::new(cos, sin, 0.0),
        working_normal: DVec3::Z,
    }
}

fn rotate(angle: f64) -> EntityTransform {
    EntityTransform::Rotate {
        center: DVec3::ZERO,
        axis: DVec3::Z,
        angle_rad: angle.to_radians(),
    }
}

fn after(ml: &MultiLeader, steps: &[EntityTransform]) -> MultiLeader {
    let mut entity = EntityType::MultiLeader(Box::new(ml.clone()));
    for by in steps {
        apply_transform(&mut entity, by);
    }
    match entity {
        EntityType::MultiLeader(ml) => *ml,
        _ => unreachable!("still a balloon"),
    }
}

/// The same after the commands that turn and mirror it here.
#[rstest]
#[case::left_to_right(&[mirror(90.0)], 0.0)]
#[case::upside_down(&[mirror(0.0)], 0.0)]
#[case::about_a_slope(&[mirror(30.0)], 60.0)]
#[case::turned(&[rotate(110.0)], 110.0)]
#[case::turned_and_mirrored(&[rotate(40.0), mirror(90.0)], 320.0)]
#[case::turned_and_mirrored_upside_down(&[rotate(110.0), mirror(0.0)], 70.0)]
#[case::read_downwards(&[rotate(-70.0), mirror(90.0)], 250.0)]
#[case::there_and_back(&[mirror(90.0), mirror(90.0)], 0.0)]
#[case::both_ways(&[mirror(90.0), mirror(0.0)], 0.0)]
fn a_number_is_read_after_a_mirror(#[case] steps: &[EntityTransform], #[case] reads: f64) {
    let (document, ml) = hung(Side::Left, Row::Baseline);
    let seen = seen(&document, &after(&ml, steps));
    assert_near(seen.ink, [10.0, 20.0, 22.0, 28.0], "its box");
    assert_reads(seen.angle, reads, "its line");
    assert!(!seen.mirrored, "its letters are mirrored");
}

/// Its letters are as slanted as its text style says, whatever the definition does, and
/// as wide unless the definition has another width.
#[rstest]
#[case::plain([1.0, 0.0], [1.0, 0.0], [1.0, 0.0])]
#[case::slanted_by_its_style([1.0, 15.0], [1.0, 0.0], [1.0, 15.0])]
#[case::slanted_by_both([1.0, 15.0], [1.0, 30.0], [1.0, 15.0])]
#[case::slanted_by_its_definition([1.0, 0.0], [1.0, 15.0], [1.0, 0.0])]
#[case::narrow_by_its_style([0.7, 0.0], [1.0, 0.0], [0.7, 0.0])]
#[case::narrow_by_both([0.7, 0.0], [0.7, 0.0], [0.7, 0.0])]
#[case::narrow_by_its_definition([0.7, 0.0], [0.5, 0.0], [0.5, 0.0])]
fn a_number_has_the_letters_of_its_style(
    #[case] style: [f64; 2],
    #[case] definition: [f64; 2],
    #[case] drawn: [f64; 2],
) {
    let (mut document, mut ml) = balloon(|number| {
        number.width_factor = definition[0];
        number.oblique_angle = definition[1].to_radians();
        number.text_generation_flags = 4;
    });
    let bear = document.text_styles.get_mut("BEAR").expect("the style");
    bear.width_factor = style[0];
    bear.oblique_angle = style[1].to_radians();
    for mirrored in [false, true] {
        stand(&mut ml, 0.0, mirrored, 0.0);
        let number = number(&document, &ml);
        let got = [number.width_factor, number.oblique_angle.to_degrees()];
        assert_near(got, drawn, "its width and its slant");
        assert_eq!(number.text_generation_flags, 0);
    }
}

/// With MIRRTEXT on it is as much part of the block as the circle around it.
#[rstest]
#[case::as_made(0.0, false, 0.0, 0.0)]
#[case::left_to_right(0.0, true, 0.0, 180.0)]
#[case::upside_down(180.0, true, 0.0, 0.0)]
#[case::about_a_slope(240.0, true, 60.0, 60.0)]
#[case::turned_by_its_style(180.0, false, 0.0, 180.0)]
fn mirrtext_mirrors_a_number_with_its_block(
    #[case] turn: f64,
    #[case] mirrored: bool,
    #[case] level: f64,
    #[case] reads: f64,
) {
    for (side, row, left, bottom) in [
        (Side::Left, Row::Baseline, 10.0, 20.0),
        (Side::Right, Row::Top, -2.0, 12.0),
    ] {
        let (mut document, mut ml) = hung(side, row);
        document.header.mirror_text = true;
        stand(&mut ml, turn, mirrored, level);
        let seen = seen(&document, &ml);
        assert_near(
            seen.ink,
            [left, bottom, left + 12.0, bottom + 8.0],
            "its box",
        );
        assert_near(seen.start, [left, bottom], "its first letter");
        assert_reads(seen.angle, reads, "its line");
        assert_eq!(seen.mirrored, mirrored);
    }
}

/// A number that stands on its head in the block turns round the point it hangs from.
/// `starts` are the places of its pen, along and over the line it is read on, as the
/// balloon is made and once it is mirrored left to right.
#[rstest]
#[case::upright(30.0, Side::Left, [30.0, 330.0], [[0.0, 0.0], [12.0, 0.0]])]
#[case::upwards(90.0, Side::Left, [90.0, 90.0], [[0.0, 0.0], [0.0, 8.0]])]
#[case::on_its_head(180.0, Side::Left, [0.0, 0.0], [[0.0, 0.0], [12.0, 0.0]])]
#[case::past_upwards(120.0, Side::Left, [300.0, 60.0], [[0.0, 0.0], [12.0, 0.0]])]
#[case::by_its_end(120.0, Side::Right, [300.0, 60.0], [[-12.0, 0.0], [0.0, 0.0]])]
fn a_number_on_its_head_in_the_block_is_read_too(
    #[case] turn: f64,
    #[case] side: Side,
    #[case] reads: [f64; 2],
    #[case] starts: [[f64; 2]; 2],
) {
    let (mut document, mut ml) = balloon(|number| {
        number.horizontal_alignment = side;
        number.rotation = turn.to_radians();
    });
    let (sin, cos) = reads[0].to_radians().sin_cos();
    let place = |[along, up]: [f64; 2]| {
        let (x, y) = (along * cos - up * sin, along * sin + up * cos);
        [POINT.x + x, POINT.y + y]
    };
    for (index, what) in ["as made", "mirrored"].into_iter().enumerate() {
        stand(&mut ml, 0.0, index == 1, 0.0);
        let seen = seen(&document, &ml);
        assert_reads(seen.angle, reads[index], what);
        assert_near(seen.start, place(starts[index]), what);
    }
    // MIRRTEXT leaves it as it stands in the block.
    document.header.mirror_text = true;
    stand(&mut ml, 0.0, false, 0.0);
    assert_reads(seen(&document, &ml).angle, turn, "with MIRRTEXT on");
}

/// Between two points it runs from one to the other, and stays between them.
#[rstest]
#[case::fit(Side::Fit, 28.0)]
#[case::aligned(Side::Aligned, 36.0)]
fn a_number_between_two_points_stays_between_them(#[case] side: Side, #[case] top: f64) {
    let (document, mut ml) = balloon(|number| {
        number.horizontal_alignment = side;
        number.insertion_point = Vector3::new(4.0, 20.0, 0.0);
        number.alignment_point = Vector3::new(28.0, 20.0, 0.0);
    });
    for (turn, mirrored, level, reads) in [
        (0.0, false, 0.0, 0.0),
        (0.0, true, 0.0, 0.0),
        (180.0, true, 0.0, 0.0),
        (180.0, false, 0.0, 0.0),
        (180.0, false, 180.0, 180.0),
    ] {
        let what = format!("{turn}, {mirrored}, {level}");
        stand(&mut ml, turn, mirrored, level);
        let seen = seen(&document, &ml);
        assert_near(seen.ink, [4.0, 20.0, 28.0, top], &what);
        assert_reads(seen.angle, reads, &what);
    }
}

/// A value of several lines hangs from the other corner of its box.
#[test]
fn a_value_of_several_lines_is_read_in_its_box() {
    use AttachmentPoint::{BottomLeft, BottomRight, TopLeft, TopRight};
    let (document, mut ml) = balloon(|number| {
        number.is_multiline = true;
        let mut lines = MText::with_value("BB", POINT);
        lines.style = "BEAR".into();
        lines.attachment_point = TopLeft;
        number.embedded_mtext = Some(Box::new(lines));
    });
    for (turn, mirrored, level, corner, reads) in [
        (0.0, false, 0.0, TopLeft, 0.0),
        (0.0, true, 0.0, TopRight, 0.0),
        (180.0, true, 0.0, BottomLeft, 0.0),
        (180.0, false, 0.0, BottomRight, 0.0),
        (180.0, false, 180.0, TopLeft, 180.0),
    ] {
        let what = format!("{turn}, {mirrored}, {level}");
        stand(&mut ml, turn, mirrored, level);
        let number = number(&document, &ml);
        let lines = number.embedded_mtext.expect("its lines");
        assert_eq!(lines.value, NUMBER);
        assert_eq!(lines.attachment_point, corner, "{what}");
        assert_reads(lines.rotation.to_degrees(), reads, &what);
        let insert = block_content_insert(&document, &ml).expect("a block");
        let at = insert_matrix(&document, &insert).transform_point3(dvec(POINT));
        assert!((dvec(lines.insertion_point) - at).length() < 1e-9, "{what}");
    }
}

/// On a drawing that stands up a balloon is read in its plane.
#[test]
fn a_number_of_an_elevation_is_read_in_its_plane() {
    let up = EntityTransform::Rotate {
        center: DVec3::ZERO,
        axis: DVec3::X,
        angle_rad: std::f64::consts::FRAC_PI_2,
    };
    let (document, ml) = hung(Side::Left, Row::Baseline);
    for steps in [
        vec![],
        vec![mirror(90.0)],
        vec![mirror(0.0)],
        vec![rotate(110.0)],
    ] {
        let level = after(&ml, &steps);
        let mut steps = steps;
        steps.push(up.clone());
        let standing = after(&ml, &steps);
        let (want, got) = (seen(&document, &level), seen(&document, &standing));
        assert_near(got.ink, want.ink, "its box");
        assert_near(got.start, want.start, "its first letter");
        assert!(!got.mirrored, "its letters are mirrored");
    }
}

/// Without a direction for its plane, or with one that shows the back of it, a balloon is
/// read like the drawing.
#[test]
fn a_balloon_without_a_direction_is_read_like_the_drawing() {
    let (document, mut ml) = hung(Side::Left, Row::Baseline);
    let (none, back) = (Vector3::ZERO, -Vector3::UNIT_X);
    for (turn, mirrored, reads) in [(0.0, false, 0.0), (0.0, true, 0.0), (180.0, false, 0.0)] {
        for directions in [[none, none], [back, Vector3::UNIT_Y]] {
            stand(&mut ml, turn, mirrored, 0.0);
            [ml.context.base_direction, ml.context.base_vertical] = directions;
            let seen = seen(&document, &ml);
            assert_near(seen.ink, [10.0, 20.0, 22.0, 28.0], "its box");
            assert_reads(seen.angle, reads, "its line");
        }
    }
}

/// EXPLODE takes the attribute with its tag, whatever it hangs from.
#[test]
fn a_number_keeps_its_tag() {
    for (side, row) in [(Side::Left, Row::Baseline), (Side::Center, Row::Middle)] {
        let (document, ml) = hung(side, row);
        let number = number(&document, &ml);
        assert_eq!([number.tag.as_str(), &number.value], ["NUMBER", NUMBER]);
        let at = coordinates_of(&ml).to_world(dvec(number.insertion_point));
        assert!(vector(at).z.abs() < 1e-9);
    }
}
