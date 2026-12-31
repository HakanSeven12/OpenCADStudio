//! What is drawn about a text: its background, its frame and the lines that
//! come to it from its leader.

use document::entities::multileader::{LeaderLine, LeaderRoot, TextAttachmentDirectionType};
use document::entities::{
    LeaderContentType, MText, MultiLeader, MultiLeaderPathType, TextAttachmentType,
};
use document::types::{Color, LineWeight, Vector3};
use document::{Document, EntityType, Handle};

use super::multileader_tess::MultiLeaderTess;
use super::tessellate::{tessellate, WireDraw};
use crate::display::wire_model::WireModel;

const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
const BLACK: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// A label two high whose leader comes from (-20, -10) to the origin and lands
/// ten units further, one short of its text.
fn label() -> MultiLeader {
    let mut ml = MultiLeader {
        content_type: LeaderContentType::MText,
        path_type: MultiLeaderPathType::StraightLineSegments,
        line_color: Color::from_index(1),
        line_weight: LineWeight::from_value(100),
        ..MultiLeader::default()
    };
    let context = &mut ml.context;
    context.arrowhead_size = 0.0;
    context.landing_gap = 1.0;
    context.text_string = "LABEL".into();
    context.text_height = 2.0;
    context.text_color = Color::from_index(3);
    let line = LeaderLine {
        points: vec![Vector3::new(-20.0, -10.0, 0.0)],
        ..LeaderLine::default()
    };
    let root = LeaderRoot {
        direction: Vector3::new(1.0, 0.0, 0.0),
        landing_distance: 10.0,
        lines: vec![line],
        ..LeaderRoot::default()
    };
    context.leader_roots = vec![root];
    ml
}

fn drawn(ml: &MultiLeader) -> Vec<WireModel> {
    let (document, handle) = (Document::default(), Handle::default());
    let options = Default::default();
    ml.tessellate(
        &document,
        handle,
        crate::scene::convert::tessellate::WireDraw {
            display_options: options,
            ..crate::scene::convert::tessellate::WireDraw::new([1.0; 4], BLACK)
        },
        Default::default(),
    )
}

/// The points of a wire, end to end.
fn points(wire: &WireModel) -> Vec<[f32; 2]> {
    let ends = wire.points.iter().filter(|point| point[0].is_finite());
    ends.map(|point| [point[0], point[1]]).collect()
}

/// How wide and how high what a wire fills is.
fn filled(wire: &WireModel) -> [f32; 2] {
    [0, 1].map(|axis| {
        let along = wire.fill_tris.iter().map(|point| point[axis]);
        along.clone().fold(f32::MIN, f32::max) - along.fold(f32::MAX, f32::min)
    })
}

/// A leader ends at its landing, or runs straight on to where that would end
/// when it is switched off; one from above has none.
#[test]
fn a_leader_reaches_as_far_as_its_landing_would() {
    let mut ml = label();
    let leader = |ml: &MultiLeader| points(&drawn(ml)[0]);
    assert_eq!(
        leader(&ml),
        [[-20.0, -10.0], [0.0, 0.0], [0.0, 0.0], [10.0, 0.0]]
    );
    ml.enable_dogleg = false;
    assert_eq!(leader(&ml), [[-20.0, -10.0], [10.0, 0.0]]);
    ml.text_attachment_direction = TextAttachmentDirectionType::Vertical;
    assert_eq!(leader(&ml), [[-20.0, -10.0], [0.0, 0.0]]);
}

/// The line under a text and the frame about it are drawn as its leader is,
/// not as its letters are, and a framed text has no such line (measured).
#[test]
fn the_lines_about_a_label_are_those_of_its_leader() {
    let mut ml = label();
    ml.context.text_left_attachment = TextAttachmentType::BottomLine;
    let of_the_leader = |wires: &[WireModel], count: usize| {
        let pieces = wires[1..].iter().filter(|wire| points(wire).len() == count);
        let alike =
            |wire: &&WireModel| wire.color == RED && wire.line_weight_px == wires[0].line_weight_px;
        pieces.clone().filter(alike).count() == 1 && pieces.count() == 1
    };
    let plain = drawn(&ml);
    assert!(
        plain[0].line_weight_px > 1.0,
        "the leader has a weight of its own"
    );
    assert!(of_the_leader(&plain, 2), "the line under the text");
    ml.text_frame = true;
    let framed = drawn(&ml);
    assert!(of_the_leader(&framed, 5), "the frame");
    assert!(
        framed[1..].iter().all(|wire| points(wire).len() != 2),
        "no line under it"
    );
}

/// A background stands its scale less one, in text heights, off the box of its
/// text; a frame without a background half a height, and one with it goes along
/// (measured).
#[test]
fn a_background_and_its_frame_stand_off_the_box() {
    let mut text = MText::with_value("LABEL", Vector3::ZERO);
    text.height = 2.0;
    text.rectangle_width = 30.0;
    text.rectangle_height = Some(8.0);
    text.background_scale = 1.25;
    text.background_color = Color::from_index(2);
    let boxes = |flags: i32| {
        let mut text = text.clone();
        text.background_fill_flags = flags as _;
        let entity = EntityType::MText(Box::new(text));
        let (document, handle) = (Document::default(), Handle::default());
        let options = Default::default();
        let wires = tessellate(
            &document,
            handle,
            &entity,
            WireDraw { display_options: options, ..WireDraw::new(RED, BLACK) },
        );
        let fill = wires
            .iter()
            .find(|wire| wire.fill_tris.len() == 6)
            .map(filled);
        let frame = wires.iter().map(points).find(|points| points.len() == 5);
        (
            fill,
            frame.map(|corners| [corners[2][0] - corners[0][0], corners[2][1] - corners[0][1]]),
        )
    };
    assert_eq!(boxes(0), (None, None));
    assert_eq!(boxes(1), (Some([31.0, 9.0]), None));
    assert_eq!(boxes(16), (None, Some([32.0, 10.0])));
    assert_eq!(boxes(17), (Some([31.0, 9.0]), Some([31.0, 9.0])));
}

/// The background of a label is that of an MTEXT, to its defined width.
#[test]
fn the_background_of_a_label_covers_its_width() {
    let mut ml = label();
    ml.context.text_width = 30.0;
    ml.context.background_mask_fill_on = true;
    ml.context.background_scale_factor = 1.25;
    let mask = drawn(&ml)
        .iter()
        .find(|wire| wire.fill_tris.len() == 6)
        .map(filled);
    assert_eq!(mask, Some([31.0, 3.0]));
}
