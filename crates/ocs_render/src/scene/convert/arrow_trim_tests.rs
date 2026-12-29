//! A line that ends in a closed arrowhead stops at the arrow's base: drawn to
//! the tip, it shows through the arrowhead once the arrow is selected (its
//! fill is see-through then).

use crate::display::dim_geom::{append_arrow, trim_lines_at_arrow_bases, ArrowKind, DimGeom};
use crate::scene::model::wire_model::WireModel;
use document::entities::{Dimension, DimensionLinear};
use document::types::Vector3;
use document::Document;
use document::EntityType;
use glam::Vec3;
use std::collections::HashSet;

fn segments(points: &[[f32; 3]]) -> Vec<(Vec3, Vec3)> {
    points
        .windows(2)
        .filter(|w| !w[0][0].is_nan() && !w[1][0].is_nan())
        .map(|w| (Vec3::from(w[0]), Vec3::from(w[1])))
        .collect()
}

/// A segment running along the arrow's axis from inside its body.
fn runs_inside(segment: (Vec3, Vec3), tip: Vec3, base: Vec3) -> bool {
    let axis = base - tip;
    let len = axis.length();
    let dir = axis / len;
    [segment.0, segment.1].iter().any(|p| {
        let along = (*p - tip).dot(dir);
        let off = (*p - tip - dir * along).length();
        along < len * 0.99 && along > -len * 0.01 && off < len * 0.01
    }) && {
        let d = (segment.1 - segment.0).normalize_or_zero();
        d.dot(dir).abs() > 0.999
    }
}

#[test]
fn a_leader_line_is_cut_at_a_closed_arrowheads_base_and_a_short_one_is_kept() {
    let arrow = ArrowKind::Triangle {
        size: 2.0,
        filled: true,
        size_mul: 1.0,
    };
    let mut head = DimGeom::new();
    append_arrow(&mut head, Vec3::ZERO, Vec3::X, &arrow);
    let mut line = vec![
        [0.0, 0.0, 0.0],
        [10.0, 0.0, 0.0],
        [f32::NAN; 3],
        [0.0, 0.0, 0.0],
        [1.0, 0.0, 0.0],
    ];
    trim_lines_at_arrow_bases(&mut line, &head.arrow_bases);
    assert_eq!(line[0], [2.0, 0.0, 0.0], "cut at the base");
    assert_eq!(line[1], [10.0, 0.0, 0.0]);
    assert_eq!(
        line[3],
        [0.0, 0.0, 0.0],
        "a run shorter than the arrow stays"
    );
    // An open arrow is not closed: its line stays.
    let open = ArrowKind::Open {
        size: 2.0,
        half_angle: 0.2,
    };
    let mut head = DimGeom::new();
    append_arrow(&mut head, Vec3::ZERO, Vec3::X, &open);
    let mut line = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]];
    trim_lines_at_arrow_bases(&mut line, &head.arrow_bases);
    assert_eq!(line[0], [0.0, 0.0, 0.0]);
}

#[test]
fn a_dimension_line_does_not_run_under_its_closed_arrowheads() {
    let mut document = Document::new();
    let mut dim = DimensionLinear::new(Vector3::ZERO, Vector3::new(100.0, 0.0, 0.0));
    dim.definition_point = Vector3::new(100.0, 20.0, 0.0);
    let handle = document
        .add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dim))))
        .unwrap();
    let entity = document.get_entity(handle).unwrap().clone();
    let wires: Vec<WireModel> = crate::scene::tessellate_entity(
        &document,
        &HashSet::default(),
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        None,
        &entity,
        None,
        None,
        None,
        None,
        &HashSet::default(),
        Default::default(),
    );
    // The arrowheads: the fill triangles' tips sit on the extension lines.
    let fill: Vec<Vec3> = wires
        .iter()
        .flat_map(|w| w.fill_tris.iter().map(|p| Vec3::from(*p)))
        .collect();
    assert!(
        fill.len() >= 6,
        "two filled arrowheads, got {} fill points",
        fill.len()
    );
    let lines: Vec<(Vec3, Vec3)> = wires.iter().flat_map(|w| segments(&w.points)).collect();
    for tri in fill.chunks(3) {
        // The tip is the corner on x = 0 or x = 100; the base is the midpoint of the other two.
        let (tip_i, _) = tri
            .iter()
            .enumerate()
            .min_by(|a, b| {
                let da = a.1.x.min((a.1.x - 100.0).abs()).abs();
                let db = b.1.x.min((b.1.x - 100.0).abs()).abs();
                da.partial_cmp(&db).unwrap()
            })
            .unwrap();
        let tip = tri[tip_i];
        let others: Vec<Vec3> = (0..3).filter(|i| *i != tip_i).map(|i| tri[i]).collect();
        let base = (others[0] + others[1]) * 0.5;
        for s in &lines {
            assert!(
                !runs_inside(*s, tip, base),
                "line {s:?} runs under the arrow at {tip:?}"
            );
        }
    }
}

/// The weight of every wire that has strokes, for one entity on a layer
/// with a heavy lineweight.
fn stroke_weights(document: &mut Document, mut entity: EntityType) -> Vec<f32> {
    entity.common_mut().line_weight = document::types::LineWeight::Value(100);
    let handle = document.add_entity(entity).unwrap();
    let entity = document.get_entity(handle).unwrap().clone();
    let wires: Vec<WireModel> = crate::scene::tessellate_entity(
        document,
        &HashSet::default(),
        None,
        [0.0, 0.0, 0.0, 1.0],
        1.0,
        None,
        &entity,
        None,
        None,
        None,
        None,
        &HashSet::default(),
        Default::default(),
    );
    assert!(wires.iter().any(|w| !w.fill_tris.is_empty()), "it is filled");
    wires
        .iter()
        .filter(|w| !w.points.is_empty() && w.text_verts.is_empty())
        .map(|w| w.line_weight_px)
        .collect()
}

#[test]
fn the_frame_of_a_filled_arrowhead_has_no_weight() {
    let mut document = Document::new();
    let mut dim = DimensionLinear::new(Vector3::ZERO, Vector3::new(100.0, 0.0, 0.0));
    dim.definition_point = Vector3::new(100.0, 20.0, 0.0);
    let weights = stroke_weights(
        &mut document,
        EntityType::Dimension(Box::new(Dimension::Linear(dim))),
    );
    assert!(weights.contains(&0.0), "arrowheads: {weights:?}");
    assert!(weights.iter().any(|w| *w > 3.0), "the lines keep theirs: {weights:?}");

    let leader = document::entities::Leader::from_vertices(vec![
        Vector3::ZERO,
        Vector3::new(50.0, 50.0, 0.0),
    ]);
    let weights = stroke_weights(&mut document, EntityType::Leader(Box::new(leader)));
    assert!(weights.contains(&0.0), "leader arrowhead: {weights:?}");
    assert!(weights.iter().any(|w| *w > 3.0), "its line: {weights:?}");
}

#[test]
fn the_perimeter_of_a_filled_solid_has_no_weight() {
    let solid = document::entities::Solid::triangle(
        Vector3::ZERO,
        Vector3::new(3.0, 1.0, 0.0),
        Vector3::new(3.0, -1.0, 0.0),
    );
    let weights = stroke_weights(&mut Document::new(), EntityType::Solid(Box::new(solid)));
    assert!(!weights.is_empty() && weights.iter().all(|w| *w == 0.0), "{weights:?}");
}
