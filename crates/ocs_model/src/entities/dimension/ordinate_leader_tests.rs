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
    // A new style has DIMZIN 0; the text is read as "10", trailing zeros
    // suppressed.
    style.dimzin = 8;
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

/// Half the width "10" is drawn with: its far edge is as far past its middle.
fn half_text(doc: &Document) -> f32 {
    let dimension = ordinate(true, (0.0, 0.0));
    let style = dimension_source_style(doc, &dimension)
        .map(|style| resolved_dimension_style(style, &dimension, doc));
    (dimension_text_width(&dimension, style.as_ref(), 2.5, Some(doc)) * 0.5) as f32
}

#[test]
fn x_ordinate_leader_runs_on_under_text_above_it() {
    let doc = drawing(1);
    let half_text = half_text(&doc);
    let middle = -20.0 - 0.625 - half_text;
    let dimension = ordinate(true, (8.125, middle as f64));
    let reach = reach(&dimension, &doc, true);
    assert!(
        (reach - (middle - half_text)).abs() < 1.0e-3,
        "DIMTAD 1: X ordinate leader reaches y {reach:.3}, expected the text's far edge {:.3}",
        middle - half_text
    );
}

#[test]
fn y_ordinate_leader_runs_on_under_text_above_it() {
    let doc = drawing(1);
    let half_text = half_text(&doc);
    let middle = -20.0 - 0.625 - half_text;
    let dimension = ordinate(false, (middle as f64, 11.875));
    let reach = reach(&dimension, &doc, false);
    assert!(
        (reach - (middle - half_text)).abs() < 1.0e-3,
        "DIMTAD 1: Y ordinate leader reaches x {reach:.3}, expected the text's far edge {:.3}",
        middle - half_text
    );
}

#[test]
fn leader_stops_at_its_end_when_the_text_is_on_it() {
    let doc = drawing(0);
    let half_text = half_text(&doc);
    let middle = -20.0 - 0.625 - half_text;
    let dimension = ordinate(true, (10.0, middle as f64));
    let reach = reach(&dimension, &doc, true);
    assert!(
        (reach + 20.0).abs() < 1.0e-3,
        "DIMTAD 0: X ordinate leader reaches y {reach:.3}, expected its end at -20"
    );
}

/// Where OCS places an ordinate's text when the file gives no text point.
fn placed_text(feature: (f64, f64), end: (f64, f64), is_x: bool) -> Vector3 {
    let doc = drawing(1);
    let mut dimension = DimensionOrdinate::new(
        Vector3::new(feature.0, feature.1, 0.0),
        Vector3::new(end.0, end.1, 0.0),
        is_x,
    );
    dimension.base.style_name = "Ordinates".to_string();
    let dimension = Dimension::Ordinate(dimension);
    let style = dimension_source_style(&doc, &dimension)
        .map(|style| resolved_dimension_style(style, &dimension, &doc));
    dimension_text_pos_f64(&dimension, style.as_ref(), 2.5, 1.0, Some(&doc))
}

// DIMTAD 1 puts the text a gap plus half a text height (0.625 + 1.25) off the
// leader, on the side its letters stand on: left of an X ordinate's upright
// text, above a Y ordinate's, whichever way the leader jogs.
const LIFT: f64 = 1.875;

#[test]
fn x_ordinate_text_stands_left_of_its_leader_whichever_way_it_jogs() {
    for (end_x, what) in [(40.0, "jogging right"), (20.0, "jogging left")] {
        let text = placed_text((30.0, 10.0), (end_x, -20.0), true);
        assert!(
            (text.x - (end_x - LIFT)).abs() < 1.0e-6,
            "X ordinate {what}: text middle at x {:.3}, expected {:.3}",
            text.x,
            end_x - LIFT
        );
    }
}

#[test]
fn y_ordinate_text_stands_above_its_leader_whichever_way_it_jogs() {
    for (end_y, what) in [(20.0, "jogging up"), (0.0, "jogging down")] {
        let text = placed_text((10.0, 10.0), (-20.0, end_y), false);
        assert!(
            (text.y - (end_y + LIFT)).abs() < 1.0e-6,
            "Y ordinate {what}: text middle at y {:.3}, expected {:.3}",
            text.y,
            end_y + LIFT
        );
    }
}
