// Tests for linear_transform.
use crate::entities::dimension::*;
use document::entities::{
    Dimension, DimensionAligned, DimensionAngular2Ln, DimensionAngular3Pt, DimensionDiameter,
    DimensionLinear, DimensionRadius,
};
use document::types::Vector3;
use document::{Document, Handle};
use glam::DVec3;
use crate::scene::convert::dimension_tess::DimensionTess;

use std::f64::consts::FRAC_PI_2;
use crate::entities::transform::EntityTransform;

/// A horizontal linear dimension measuring 10 units along X.
fn horizontal() -> Dimension {
    let mut d =
        DimensionLinear::horizontal(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
    d.definition_point = Vector3::new(0.0, 5.0, 0.0);
    Dimension::Linear(d)
}

fn rotation(dim: &Dimension) -> f64 {
    match dim {
        Dimension::Linear(d) => d.rotation,
        _ => unreachable!("linear dimension expected"),
    }
}

/// The stored and the live value both still read 10.
fn assert_measures_ten(dim: &Dimension) {
    let stored = dim.base().actual_measurement;
    assert!(
        (stored - 10.0).abs() < 1e-9,
        "stored measurement must stay 10, got {stored}"
    );
    let live = dim.measurement();
    assert!(
        (live - 10.0).abs() < 1e-9,
        "measurement must stay 10, got {live}"
    );
}

/// ROTATE in the drawing plane turns the measured axis with the points.
/// Left at 0, a horizontal dimension turned 90° measured its now-vertical
/// points along X and dropped to 0.
#[test]
fn rotate_turns_the_measured_axis() {
    let mut dim = horizontal();
    apply_transform(
        &mut dim,
        &EntityTransform::Rotate {
            center: DVec3::ZERO,
            axis: DVec3::Z,
            angle_rad: FRAC_PI_2,
        },
    );
    assert_measures_ten(&dim);
    let turned = rotation(&dim);
    assert!(
        (turned - FRAC_PI_2).abs() < 1e-9,
        "rotation must follow the rotate, got {turned}"
    );
}

/// MIRROR in the drawing plane reflects the measured axis. Mirrored about
/// y = x, the horizontal dimension becomes a vertical one of the same value.
#[test]
fn mirror_reflects_the_measured_axis() {
    let mut dim = horizontal();
    apply_transform(
        &mut dim,
        &EntityTransform::Mirror {
            p1: DVec3::ZERO,
            p2: DVec3::new(1.0, 1.0, 0.0),
            working_normal: DVec3::Z,
        },
    );
    assert_measures_ten(&dim);
    let reflected = rotation(&dim);
    assert!(
        (reflected - FRAC_PI_2).abs() < 1e-9,
        "rotation must be reflected, got {reflected}"
    );
}

/// A zero-length mirror line leaves the points alone, so the axis too.
#[test]
fn degenerate_mirror_keeps_the_measured_axis() {
    let mut dim = horizontal();
    apply_transform(
        &mut dim,
        &EntityTransform::Mirror {
            p1: DVec3::new(3.0, 3.0, 0.0),
            p2: DVec3::new(3.0, 3.0, 0.0),
            working_normal: DVec3::Z,
        },
    );
    assert_eq!(rotation(&dim), 0.0);
    assert_measures_ten(&dim);
}

/// The point the dimension line passes through.
fn definition_point(dim: &Dimension) -> DVec3 {
    let p = dimension_definition_point(dim);
    DVec3::new(p.x, p.y, p.z)
}

fn assert_near(actual: DVec3, expected: DVec3, what: &str) {
    assert!(
        actual.abs_diff_eq(expected, 1e-9),
        "{what}: expected {expected:?}, got {actual:?}"
    );
}

/// ROTATE about an axis off world Z (a working plane other than world XY)
/// turns the dimension like the geometry it measures. It used to only move
/// by where the origin went, leaving the dimension line and plane unturned.
#[test]
fn rotate_off_world_z_turns_the_dimension() {
    let center = DVec3::new(0.0, 10.0, 0.0);
    let turn = glam::DQuat::from_axis_angle(DVec3::X, FRAC_PI_2);
    let mut dim = horizontal();
    apply_transform(
        &mut dim,
        &EntityTransform::Rotate {
            center,
            axis: DVec3::X,
            angle_rad: FRAC_PI_2,
        },
    );
    assert_near(
        definition_point(&dim),
        turn * (DVec3::new(0.0, 5.0, 0.0) - center) + center,
        "definition point",
    );
    let normal = dim.base().normal;
    assert_near(
        DVec3::new(normal.x, normal.y, normal.z),
        turn * DVec3::Z,
        "normal",
    );
    assert_measures_ten(&dim);
}

/// MIRROR in a working plane off world Z reflects the dimension through
/// the mirror plane instead of only moving it.
#[test]
fn mirror_off_world_z_reflects_the_dimension() {
    // Working plane YZ; the line runs along Z at y = 2, so the mirror
    // plane is y = 2.
    let mut dim = horizontal();
    apply_transform(
        &mut dim,
        &EntityTransform::Mirror {
            p1: DVec3::new(0.0, 2.0, 0.0),
            p2: DVec3::new(0.0, 2.0, 1.0),
            working_normal: DVec3::X,
        },
    );
    assert_near(
        definition_point(&dim),
        DVec3::new(0.0, -1.0, 0.0),
        "definition point",
    );
    assert_measures_ten(&dim);
}

/// Every stroke point the dimension draws, with its low residual added.
fn stroke_points(dim: &Dimension) -> Vec<DVec3> {
    let document = Document::new();
    let wires = dim.tessellate(
        &document,
        Handle::new(0x40),
        false,
        [1.0; 4],
        1.0,
        1.0,
        &rustc_hash::FxHashSet::default(),
        None,
        [0.0, 0.0, 0.0, 1.0],
        None,
        None,
        &rustc_hash::FxHashSet::default(),
        Default::default(),
    );
    let mut points = Vec::new();
    for wire in &wires {
        for (index, high) in wire.points.iter().enumerate() {
            if !high[0].is_finite() {
                continue;
            }
            let low = wire.points_low.get(index).unwrap_or([0.0; 3]);
            points.push(DVec3::new(
                high[0] as f64 + low[0] as f64,
                high[1] as f64 + low[1] as f64,
                high[2] as f64 + low[2] as f64,
            ));
        }
    }
    points
}

/// Turned 90° about X into the XZ plane, the dimension has to draw the
/// same strokes turned with it.
fn assert_draws_turned_with_its_plane(flat: Dimension) {
    let turn = glam::DQuat::from_axis_angle(DVec3::X, FRAC_PI_2);
    let expected: Vec<DVec3> = stroke_points(&flat).into_iter().map(|p| turn * p).collect();
    assert!(!expected.is_empty(), "the dimension draws no strokes");
    let mut turned = flat;
    apply_transform(
        &mut turned,
        &EntityTransform::Rotate {
            center: DVec3::ZERO,
            axis: DVec3::X,
            angle_rad: FRAC_PI_2,
        },
    );
    let drawn = stroke_points(&turned);
    assert_eq!(drawn.len(), expected.len(), "stroke point count");
    for (index, (got, want)) in drawn.iter().zip(&expected).enumerate() {
        assert!(
            got.abs_diff_eq(*want, 1e-3),
            "point {index}: expected {want:?}, got {got:?}"
        );
    }
}

/// A linear dimension in a working plane off world Z draws in that plane.
/// Its offset used to be read in world XY only, so once it ran along Z the
/// dimension line fell onto the measured points and the extension lines
/// stuck out along world Y.
#[test]
fn a_linear_dimension_off_world_z_draws_in_its_own_plane() {
    assert_draws_turned_with_its_plane(horizontal());
}

/// An aligned dimension draws through the same builder and plane.
#[test]
fn an_aligned_dimension_off_world_z_draws_in_its_own_plane() {
    let mut d = DimensionAligned::new(Vector3::new(0.0, 0.0, 0.0), Vector3::new(6.0, 8.0, 0.0));
    d.definition_point = Vector3::new(2.0, 11.0, 0.0);
    assert_draws_turned_with_its_plane(Dimension::Aligned(d));
}

/// One of each kind that measures a curve or an angle.
fn curved_kinds() -> Vec<(&'static str, Dimension)> {
    let at = |x: f64, y: f64| Vector3::new(x, y, 0.0);
    let mut lines = DimensionAngular2Ln::new(at(0.0, 0.0), at(10.0, 0.0), at(0.0, 10.0));
    lines.first_point = at(2.0, 0.0);
    lines.second_point = at(10.0, 0.0);
    lines.angle_vertex = at(0.0, 2.0);
    lines.definition_point = at(0.0, 10.0);
    lines.dimension_arc = at(5.0, 5.0);
    let mut points = DimensionAngular3Pt::new(at(0.0, 0.0), at(10.0, 0.0), at(0.0, 10.0));
    points.definition_point = at(5.0, 5.0);
    vec![
        ("radius", Dimension::Radius(DimensionRadius::new(at(1.0, 2.0), at(4.0, 6.0)))),
        ("diameter", Dimension::Diameter(DimensionDiameter::new(at(-3.0, -4.0), at(3.0, 4.0)))),
        ("angle of two lines", Dimension::Angular2Ln(lines)),
        ("angle of three points", Dimension::Angular3Pt(points)),
    ]
}

fn turned_about_x(dim: &Dimension) -> Dimension {
    let mut turned = dim.clone();
    apply_transform(
        &mut turned,
        &EntityTransform::Rotate {
            center: DVec3::ZERO,
            axis: DVec3::X,
            angle_rad: FRAC_PI_2,
        },
    );
    turned
}

/// Radius, diameter and angular dimensions were still laid out in world XY:
/// the text and arrowheads stood across the plane, and an angle lost its arc.
#[test]
fn curved_dimensions_off_world_z_draw_in_their_own_plane() {
    for (kind, flat) in curved_kinds() {
        println!("{kind}");
        assert_draws_turned_with_its_plane(flat);
    }
}

/// The text of every kind sits where it sits in the flat dimension.
#[test]
fn dimension_text_off_world_z_sits_in_the_plane() {
    let document = Document::new();
    let style = document::tables::DimStyle::standard();
    let turn = glam::DQuat::from_axis_angle(DVec3::X, FRAC_PI_2);
    let mut kinds = curved_kinds();
    kinds.push(("linear", horizontal()));
    let mut aligned = DimensionAligned::new(Vector3::ZERO, Vector3::new(6.0, 8.0, 0.0));
    aligned.definition_point = Vector3::new(2.0, 11.0, 0.0);
    kinds.push(("aligned", Dimension::Aligned(aligned)));
    for (kind, flat) in kinds {
        let at = |dim: &Dimension| {
            let p = dimension_text_pos_f64(dim, Some(&style), 0.18, 1.0, Some(&document));
            DVec3::new(p.x, p.y, p.z)
        };
        let (got, want) = (at(&turned_about_x(&flat)), turn * at(&flat));
        assert!(got.abs_diff_eq(want, 1e-5), "{kind}: expected {want:?}, got {got:?}");
    }
}

/// Dragging the text of a dimension takes its line along, up the plane too.
#[test]
fn the_dimension_line_follows_its_text_off_world_z() {
    let turn = glam::DQuat::from_axis_angle(DVec3::X, FRAC_PI_2);
    let mut flat = horizontal();
    let (from, to) = (DVec3::new(5.0, 5.0, 0.0), DVec3::new(7.0, 8.0, 0.0));
    let mut turned = turned_about_x(&flat);
    keep_dimension_line_with_text(&mut flat, from, to);
    keep_dimension_line_with_text(&mut turned, turn * from, turn * to);
    assert_near(definition_point(&flat), DVec3::new(0.0, 8.0, 0.0), "flat");
    assert_near(definition_point(&turned), DVec3::new(0.0, 0.0, 8.0), "turned");
    assert_measures_ten(&turned);
}
