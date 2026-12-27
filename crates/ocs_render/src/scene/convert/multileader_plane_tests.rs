//! A multileader that does not lie level is drawn in its plane as it is drawn on
//! the level (measured), and explodes there.

use document::entities::multileader::{LeaderLine, LeaderRoot, TextAttachmentDirectionType};
use document::entities::{
    BlockContentConnectionType, LeaderContentType, Line, MultiLeader, MultiLeaderPathType,
    TextAttachmentType,
};
use document::types::{Color, Matrix3, Vector3};
use document::{Document, EntityType, Handle};
use glam::DVec3;

use super::multileader_tess::MultiLeaderTess;
use crate::display::wire_model::WireModel;
use crate::entities::bounds::entity_bounds_in;
use crate::entities::multileader_text::settle;
use crate::entities::transform::WorkingPlane;
use crate::scene::explode::explode_entity;

/// A label of two lines whose leader comes from (-20, -10) to the origin and
/// lands ten units further, one short of its text.
fn label() -> MultiLeader {
    let mut ml = MultiLeader::default();
    ml.content_type = LeaderContentType::MText;
    ml.path_type = MultiLeaderPathType::StraightLineSegments;
    ml.line_color = Color::from_index(1);
    let context = &mut ml.context;
    context.base_point = Vector3::new(-20.0, -10.0, 0.0);
    context.arrowhead_size = 2.0;
    context.landing_gap = 1.0;
    context.text_string = "LABEL\\P{\\Lof two\\l} lines".into();
    context.text_height = 2.0;
    context.text_color = Color::from_index(3);
    context.text_attachment_point =
        document::entities::multileader::TextAttachmentPointType::TopLeft;
    context.text_location = Vector3::new(11.0, 1.0, 0.0);
    context.content_base_point = Vector3::new(10.0, 0.0, 0.0);
    let mut line = LeaderLine::default();
    line.points = vec![Vector3::new(-20.0, -10.0, 0.0)];
    let mut root = LeaderRoot::default();
    root.direction = Vector3::new(1.0, 0.0, 0.0);
    root.landing_distance = 10.0;
    root.lines = vec![line];
    context.leader_roots = vec![root];
    ml
}

fn drawn(ml: &MultiLeader) -> Vec<WireModel> {
    drawn_in(&Document::default(), ml)
}

fn drawn_in(document: &Document, ml: &MultiLeader) -> Vec<WireModel> {
    let handle = Handle::default();
    ml.tessellate(
        document,
        handle,
        false,
        [1.0; 4],
        1.0,
        1.0,
        None,
        None,
        None,
        None,
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        Default::default(),
    )
}

/// The points of the lines, the fills and the letters of a wire.
pub(super) fn points(wire: &WireModel) -> Vec<DVec3> {
    let lines = wire.points.iter().filter(|p| p[0].is_finite());
    let at = |p: &[f32; 3]| DVec3::from_array(p.map(f64::from));
    let letters = wire.text_verts.iter().map(|v| at(&v.pos) + at(&v.pos_low));
    lines
        .chain(&wire.fill_tris)
        .map(at)
        .chain(letters)
        .collect()
}

/// `ml` as MLEADER leaves it when the working plane is `plane`.
fn placed(ml: &MultiLeader, plane: WorkingPlane) -> MultiLeader {
    match plane.place_entity(EntityType::MultiLeader(Box::new(ml.clone()))) {
        EntityType::MultiLeader(ml) => *ml,
        _ => panic!("still a label"),
    }
}

/// The faces of a cube seen isometrically, the plane that faces that view, one
/// on edge, one turned upright, one tilted, a level one read from below and one
/// turned on the level.
const PLANES: [([f64; 3], [f64; 3]); 9] = [
    ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
    ([0.0, -1.0, 0.0], [0.0, 0.0, 1.0]),
    ([1.0, -1.0, 0.0], [1.0, 1.0, 2.0]),
    ([0.0, 0.0, 1.0], [-1.0, 0.0, 0.0]),
    ([0.8, 0.6, 0.0], [0.0, 0.0, 1.0]),
    ([1.0, 0.0, 0.0], [0.0, 0.8, 0.6]),
    ([-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    ([0.6, 0.8, 0.0], [-0.8, 0.6, 0.0]),
];

/// Labels with all that is drawn about a text.
fn labels() -> [(&'static str, MultiLeader); 6] {
    let vertical = TextAttachmentDirectionType::Vertical;
    let mut ruled = label();
    ruled.context.text_left_attachment = TextAttachmentType::BottomLine;
    let mut framed = label();
    framed.text_frame = true;
    framed.context.background_mask_fill_on = true;
    framed.context.background_fill_color = Color::from_index(2);
    let mut curved = label();
    curved.path_type = MultiLeaderPathType::Spline;
    let mut under = label();
    under.text_attachment_direction = vertical;
    under.text_bottom_attachment = TextAttachmentType::CenterOfTextOverline;
    under.context.leader_roots[0].text_attachment_direction = vertical;
    let mut straight = label();
    straight.enable_dogleg = false;
    let mut turned = label();
    turned.context.text_direction = Vector3::new(0.0, 1.0, 0.0);
    [
        ("a rule", ruled),
        ("a frame and a mask", framed),
        ("a curve", curved),
        ("a leader from below", under),
        ("no landing", straight),
        ("a turned text", turned),
    ]
    .map(|(name, mut ml)| {
        settle(&mut ml, &Document::default());
        (name, ml)
    })
}

pub(super) fn planes() -> impl Iterator<Item = WorkingPlane> {
    let from = DVec3::new(100.0, 50.0, 25.0);
    PLANES
        .into_iter()
        .map(move |(x, y)| WorkingPlane::new(from, x.into(), y.into()))
}

/// The points of the level drawing are those of the one in `plane`, taken there.
#[track_caller]
pub(super) fn assert_stands(
    name: &str,
    plane: WorkingPlane,
    level: &[Vec<DVec3>],
    stood: &[Vec<DVec3>],
) {
    assert_eq!(level.len(), stood.len(), "{name}");
    for (level, stood) in level.iter().zip(stood) {
        assert_eq!(level.len(), stood.len(), "{name}");
        for (from, to) in level.iter().zip(stood) {
            let want = plane.to_world(*from);
            assert!(
                to.distance(want) < 1e-3,
                "{name} in {}: {from} is at {to}, not {want}",
                plane.z
            );
        }
    }
}

#[test]
fn a_label_is_drawn_in_its_plane() {
    for plane in planes() {
        for (name, ml) in labels() {
            let points = |ml| drawn(ml).iter().map(points).collect::<Vec<_>>();
            assert_stands(name, plane, &points(&ml), &points(&placed(&ml, plane)));
        }
    }
}

/// The box it is found and zoomed to by holds its leader, its text and the line
/// under it.
#[test]
fn the_box_of_a_label_holds_what_it_draws_in_its_plane() {
    let document = Document::default();
    for plane in planes() {
        for (name, ml) in labels().into_iter().filter(|(_, ml)| !ml.text_frame) {
            let ml = placed(&ml, plane);
            let lines = drawn(&ml).iter().flat_map(points).collect::<Vec<_>>();
            let entity = EntityType::MultiLeader(Box::new(ml.clone()));
            let (low, high) = entity_bounds_in(&document, &entity);
            let (low, high) = (DVec3::from(low), DVec3::from(high));
            // The cells of the letters are larger than their strokes, by less
            // than a letter is high.
            let slack = DVec3::splat(ml.context.text_height);
            for at in lines {
                assert!(
                    at.cmpge(low - slack).all() && at.cmple(high + slack).all(),
                    "{name} in {}: {at} is out of {low} {high}",
                    plane.z
                );
            }
        }
    }
}

/// Where the points of a piece are in the drawing; those of a text are its
/// place and one step along it and one off its face.
fn places(piece: &EntityType) -> Vec<DVec3> {
    let in_the_drawing = |normal: Vector3, at: Vector3| Matrix3::arbitrary_axis(normal) * at;
    let places = match piece {
        EntityType::Line(line) => vec![line.start, line.end],
        EntityType::Solid(solid) => {
            let corners = [solid.first_corner, solid.second_corner, solid.third_corner];
            corners.map(|at| in_the_drawing(solid.normal, at)).to_vec()
        }
        EntityType::LwPolyline(frame) => {
            let corners = frame.vertices.iter().map(|vertex| vertex.location);
            let corners = corners.map(|at| Vector3::new(at.x, at.y, frame.elevation));
            corners.map(|at| in_the_drawing(frame.normal, at)).collect()
        }
        EntityType::MText(text) => {
            let (sin, cos) = text.rotation.sin_cos();
            let along = text.dwg_x_direction.unwrap_or(Vector3::new(cos, sin, 0.0));
            let at = text.insertion_point;
            vec![at, at + along, at + text.normal]
        }
        other => panic!("a label has no {}", other.as_entity().entity_type()),
    };
    places
        .into_iter()
        .map(|at| DVec3::new(at.x, at.y, at.z))
        .collect()
}

#[test]
fn a_label_explodes_in_its_plane() {
    let document = Document::default();
    for plane in planes() {
        for (name, ml) in labels() {
            let pieces = |ml: &MultiLeader| {
                let label = EntityType::MultiLeader(Box::new(ml.clone()));
                let pieces = explode_entity(&label, &document);
                pieces.iter().map(places).collect::<Vec<_>>()
            };
            assert_stands(name, plane, &pieces(&ml), &pieces(&placed(&ml, plane)));
        }
    }
}

/// A drawing with a block and a label that holds it.
fn label_with_a_block() -> (Document, MultiLeader) {
    let mut document = Document::default();
    let mut record = document::tables::BlockRecord::new("FLAG");
    record.handle = document.allocate_handle();
    let line = Line::from_points(Vector3::new(1.0, 2.0, 0.0), Vector3::new(7.0, 5.0, 0.0));
    let line = document.add_entity(EntityType::Line(line)).unwrap();
    record.entity_handles.push(line);
    let mut ml = label();
    ml.content_type = LeaderContentType::Block;
    ml.block_content_handle = Some(record.handle);
    ml.context.has_block_contents = true;
    ml.context.block_content_location = Vector3::new(10.0, 0.0, 0.0);
    document.block_records.add(record).unwrap();
    (document, ml)
}

/// A block whose normal is not that of its leaders, as this program left it in a
/// turned UCS, explodes as it is drawn.
#[test]
fn a_label_whose_block_lies_otherwise_explodes_as_it_is_drawn() {
    let (document, ml) = label_with_a_block();
    let elevation = WorkingPlane::new(DVec3::ZERO, DVec3::X, DVec3::Z);
    let mut ml = placed(&ml, elevation);
    ml.context.block_content_normal = Vector3::new(0.0, 0.0, 1.0);
    let arrowhead: Vec<DVec3> = drawn_in(&document, &ml)
        .iter()
        .flat_map(|wire| {
            wire.fill_tris
                .iter()
                .map(|p| DVec3::from_array(p.map(f64::from)))
        })
        .collect();
    let pieces = explode_entity(&EntityType::MultiLeader(Box::new(ml)), &document);
    let solids = pieces.iter().filter(|p| matches!(p, EntityType::Solid(_)));
    let corners: Vec<DVec3> = solids.flat_map(places).collect();
    assert!(!corners.is_empty());
    for at in corners {
        let near = arrowhead.iter().any(|drawn| drawn.distance(at) < 1e-3);
        assert!(near, "{at} is not in {arrowhead:?}");
    }
}

/// So is one that holds a block.
#[test]
fn the_block_of_a_label_is_drawn_in_its_plane() {
    let (document, mut ml) = label_with_a_block();
    for plane in planes() {
        for connection in [
            BlockContentConnectionType::BasePoint,
            BlockContentConnectionType::BlockExtents,
        ] {
            ml.block_connection_type = connection;
            let points = |ml| {
                drawn_in(&document, ml)
                    .iter()
                    .map(points)
                    .collect::<Vec<_>>()
            };
            assert_stands("a block", plane, &points(&ml), &points(&placed(&ml, plane)));
        }
    }
}
