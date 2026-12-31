use super::*;
use crate::scene::view::render::InheritStyle;
use document::entities::{Insert, Line, LwPolyline};
use document::tables::BlockRecord;
use document::types::Vector2;

const RED: AcadColor = AcadColor::Index(1);
const BLUE: AcadColor = AcadColor::Index(5);

fn add_block(document: &mut Document, name: &str) -> Handle {
    let mut block = BlockRecord::new(name);
    block.handle = document.allocate_handle();
    let handle = block.handle;
    document.block_records.add(block).unwrap();
    handle
}

fn add_member(document: &mut Document, owner: Handle, mut entity: EntityType) -> Handle {
    entity.common_mut().owner_handle = owner;
    document.add_entity(entity).unwrap()
}

/// A horizontal unit line at height `y`.
fn line(y: usize, color: AcadColor) -> EntityType {
    let mut line = EntityType::Line(Line::from_points(
        Vector3::new(0.0, y as f64, 0.0),
        Vector3::new(1.0, y as f64, 0.0),
    ));
    line.common_mut().color = color;
    line
}

/// A wide polyline: a band, which covers what lies under it.
fn band(y: usize) -> EntityType {
    let mut band = LwPolyline::from_points(vec![
        Vector2::new(0.0, y as f64),
        Vector2::new(1.0, y as f64),
    ]);
    band.constant_width = 0.5;
    let mut band = EntityType::LwPolyline(band);
    band.common_mut().color = RED;
    band
}

/// The rank of the member at `place` of `members`: all below zero, where
/// members without a rank of their own are drawn.
fn rank(members: usize, place: usize) -> f32 {
    -0.9 + 0.8 * place as f32 / (members as f32 + 1.0)
}

/// Ranks in member order.
fn ranks(members: &[Handle]) -> crate::scene::slot_table::DrawDepthMap {
    members
        .iter()
        .enumerate()
        .map(|(place, member)| (member.value(), [rank(members.len(), place), 0.001]))
        .collect()
}

/// Block `B` holding `members`, placed once; the wires it expands to, as
/// `(lines, depth)` sorted by depth.
fn expand(
    members: Vec<EntityType>,
    ranks: impl Fn(&[Handle]) -> crate::scene::slot_table::DrawDepthMap,
) -> Vec<(usize, f32)> {
    let mut document = Document::new();
    let block = add_block(&mut document, "B");
    let handles: Vec<Handle> = members
        .into_iter()
        .map(|member| add_member(&mut document, block, member))
        .collect();
    let insert = Insert::new("B", Vector3::ZERO);
    let handle = document
        .add_entity(EntityType::Insert(Box::new(insert.clone())))
        .unwrap();
    let cache = BlockCache::build(&document, BlockBuild::new(&ranks(&handles)));
    let wires = expand_insert(
        &document,
        &cache,
        &insert,
        handle,
        &InsertDraw::new(
            crate::scene::convert::tess::BlockObjectStyle {
                color: [1.0; 4],
                aci: 0,
                pattern_length: 0.0,
                pattern: [0.0; 8],
                line_weight_px: 1.0,
                layer: InheritStyle {
                    color: [1.0; 4],
                    pat_len: 0.0,
                    pat: [0.0; 8],
                    lw_px: 1.0,
                    off: false,
                },
                layer_aci: 0,
                layer_plottable: true,
            },
            [0.0, 0.0, 0.0, 1.0],
        ),
    )
    .unwrap();
    let mut strokes: Vec<(usize, f32)> = wires
        .iter()
        .filter(|wire| wire.world_width == 0.0 && !wire.points.is_empty())
        .map(|wire| {
            let lines = wire
                .points
                .split(|point| point[0].is_nan())
                .filter(|part| part.len() >= 2)
                .count();
            (
                lines,
                wire.depth_override().expect("a block member keeps a rank"),
            )
        })
        .collect();
    strokes.sort_by(|a, b| a.1.total_cmp(&b.1));
    strokes
}

#[test]
fn lines_alike_and_next_in_draw_order_share_one_wire() {
    let strokes = expand((0..500).map(|y| line(y, RED)).collect(), ranks);
    // One wire at the first line's rank, not a wire for every line.
    assert_eq!(strokes, vec![(500, rank(500, 0))]);
}

#[test]
fn a_line_of_another_look_ends_the_run_and_keeps_its_place() {
    let strokes = expand(
        vec![
            line(0, RED),
            line(1, RED),
            line(2, BLUE),
            line(3, RED),
            line(4, RED),
        ],
        ranks,
    );
    // The blue line stays above the first two red ones and below the
    // last two, which is why the last two cannot join the first.
    assert_eq!(
        strokes,
        vec![(2, rank(5, 0)), (1, rank(5, 2)), (2, rank(5, 3))]
    );
}

#[test]
fn a_member_that_covers_keeps_the_lines_on_either_side_apart() {
    let strokes = expand(
        vec![
            line(0, RED),
            line(1, RED),
            band(2),
            line(3, RED),
            line(4, RED),
        ],
        ranks,
    );
    // The band is drawn over the first two lines and under the last two.
    assert_eq!(strokes, vec![(2, rank(5, 0)), (2, rank(5, 3))]);
    assert!(rank(5, 0) < rank(5, 2) && rank(5, 2) < rank(5, 3));
}

#[test]
fn circles_and_arcs_in_a_block_keep_their_own_ranks() {
    // A circle and an arc are drawn by the analytic curve pipeline; they
    // order against their block siblings (a solid fill before them, say)
    // by their own rank, as a line does, not at the insert's bare depth.
    use document::entities::{Arc, Circle};
    let members = vec![
        line(0, RED),
        EntityType::Circle(Circle::from_coords(5.0, 5.0, 0.0, 3.0)),
        EntityType::Arc(Arc::from_coords(5.0, 5.0, 0.0, 2.0, 0.0, 1.5)),
    ];
    let strokes = expand(members, ranks);
    assert_eq!(
        strokes,
        vec![(1, rank(3, 0)), (1, rank(3, 1)), (1, rank(3, 2))],
        "each member at its own rank, the curves included"
    );
}

#[test]
fn lines_out_of_draw_order_keep_their_own_ranks() {
    // Ranks handed out against member order: places 1, 0, 3, 2.
    let shuffled = |members: &[Handle]| {
        let order = [1usize, 0, 3, 2];
        members
            .iter()
            .zip(order)
            .map(|(member, place)| (member.value(), [rank(4, place), 0.05]))
            .collect()
    };
    let strokes = expand((0..4).map(|y| line(y, RED)).collect(), shuffled);
    // The first two are neighbours in rank and so are the last two, each
    // pair at the depth of its first member. The second and third are
    // three places apart, with both others between them.
    assert_eq!(strokes, vec![(2, rank(4, 1)), (2, rank(4, 3))]);
}

#[test]
fn a_run_stops_at_the_depth_of_the_inserts_attributes() {
    // An insert's attributes are drawn at their own rank: a line below it
    // may not be moved above it, nor one above it below.
    let at = crate::scene::INSERT_ATTRIBUTE_RANK;
    let straddling = |members: &[Handle]| {
        let around = [at - 0.05, at - 0.01, at + 0.01, at + 0.05];
        members
            .iter()
            .zip(around)
            .map(|(member, rank)| (member.value(), [rank, 0.01]))
            .collect()
    };
    let strokes = expand((0..4).map(|y| line(y, RED)).collect(), straddling);
    assert_eq!(strokes, vec![(2, at - 0.05), (2, at + 0.01)]);
}

#[test]
fn lines_level_with_another_member_keep_their_own_ranks() {
    // No ranks at all: every member sits at 0, level with the others.
    let strokes = expand((0..3).map(|y| line(y, RED)).collect(), |_| {
        crate::scene::slot_table::DrawDepthMap::default()
    });
    assert_eq!(strokes, vec![(3, 0.0)]);
    // A rank shared with a band: the line may not leave it for another.
    let level = |members: &[Handle]| {
        let places = [0usize, 1, 1];
        members
            .iter()
            .zip(places)
            .map(|(member, place)| (member.value(), [rank(3, place), 0.05]))
            .collect()
    };
    let strokes = expand(vec![line(0, RED), line(1, RED), band(2)], level);
    assert_eq!(strokes, vec![(1, rank(3, 0)), (1, rank(3, 1))]);
}

#[test]
fn clip_source_id_quantizes_float_jitter_and_caps_entries() {
    let cache = BlockCache::new();
    let p1 = [[10.0, 20.0], [30.0, 40.0]];
    let p2 = [[10.0 + 1e-10, 20.0 - 1e-10], [30.0, 40.0]];
    let id1 = cache.clip_source_id(7, &p1, [1.0, 2.0, 0.0]);
    let id2 = cache.clip_source_id(7, &p2, [1.0, 2.0, 0.0]);
    assert_eq!(id1, id2);

    for i in 0..(MAX_CLIP_PROTOTYPES + 100) {
        cache.clip_source_id(9, &[[i as f64, 0.0], [i as f64 + 1.0, 1.0]], [0.0; 3]);
    }
    assert!(cache.clip_prototypes.lock().unwrap().len() <= MAX_CLIP_PROTOTYPES);
}
