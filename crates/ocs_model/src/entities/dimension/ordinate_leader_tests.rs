//! The leader of an ordinate dimension under its text.
use super::*;

use document::tables::DimStyle as DimStyleRecord;

fn drawing(dimtad: i16) -> Document {
    let mut doc = Document::default();
    let mut style = DimStyleRecord::new("Ordinates");
    style.dimtxt = 2.5;
    style.dimasz = 2.5;
    style.dimgap = 0.625;
    style.dimexo = 0.625;
    style.dimtad = dimtad;
    doc.dim_styles.add(style).unwrap();
    doc
}

/// An ordinate read at (10, 10) along X or Y, its leader straight out by 30,
/// with its text where a saved file puts it: a gap past the leader's end.
fn ordinate(is_x: bool, text: (f64, f64)) -> Dimension {
    let end = if is_x { (10.0, -20.0) } else { (-20.0, 10.0) };
    let mut dimension = DimensionOrdinate::new(
        Vector3::new(10.0, 10.0, 0.0),
        Vector3::new(end.0, end.1, 0.0),
        is_x,
    );
    dimension.base.style_name = "Ordinates".to_string();
    dimension.base.text_middle_point = Vector3::new(text.0, text.1, 0.0);
    Dimension::Ordinate(dimension)
}

/// How far the leader reaches along -Y (X ordinate) or -X (Y ordinate).
fn reach(dimension: &Dimension, doc: &Document, is_x: bool) -> f32 {
    let geometry =
        baked_dimension_geometry(dimension, doc, 1.0, &ArrowKind::None, &ArrowKind::None, 1.0);
    let origin = if is_x {
        geometry.origin.y as f32
    } else {
        geometry.origin.x as f32
    };
    geometry
        .ext_lines
        .iter()
        .filter(|point| point.iter().all(|value| value.is_finite()))
        .map(|point| origin + if is_x { point[1] } else { point[0] })
        .fold(f32::INFINITY, f32::min)
}

// "10" is two characters: 2 x 2.5 x 0.66 = 3.3 wide, so its far edge is 1.65
// past its middle.
const HALF_TEXT: f32 = 1.65;

#[test]
fn x_ordinate_leader_runs_on_under_text_above_it() {
    let doc = drawing(1);
    let middle = -20.0 - 0.625 - HALF_TEXT;
    let dimension = ordinate(true, (8.125, middle as f64));
    let reach = reach(&dimension, &doc, true);
    assert!(
        (reach - (middle - HALF_TEXT)).abs() < 1.0e-3,
        "DIMTAD 1: X ordinate leader reaches y {reach:.3}, expected the text's far edge {:.3}",
        middle - HALF_TEXT
    );
}

#[test]
fn y_ordinate_leader_runs_on_under_text_above_it() {
    let doc = drawing(1);
    let middle = -20.0 - 0.625 - HALF_TEXT;
    let dimension = ordinate(false, (middle as f64, 11.875));
    let reach = reach(&dimension, &doc, false);
    assert!(
        (reach - (middle - HALF_TEXT)).abs() < 1.0e-3,
        "DIMTAD 1: Y ordinate leader reaches x {reach:.3}, expected the text's far edge {:.3}",
        middle - HALF_TEXT
    );
}

#[test]
fn leader_stops_at_its_end_when_the_text_is_on_it() {
    let doc = drawing(0);
    let middle = -20.0 - 0.625 - HALF_TEXT;
    let dimension = ordinate(true, (10.0, middle as f64));
    let reach = reach(&dimension, &doc, true);
    assert!(
        (reach + 20.0).abs() < 1.0e-3,
        "DIMTAD 0: X ordinate leader reaches y {reach:.3}, expected its end at -20"
    );
}
