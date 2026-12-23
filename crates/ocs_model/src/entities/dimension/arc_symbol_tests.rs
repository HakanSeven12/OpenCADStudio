// The arc symbol of an arc length dimension and the gap it stands in.
use super::*;

fn arc_dimension(symbol: i16) -> (Dimension, DimStyle) {
    let (sin, cos) = 60.0_f64.to_radians().sin_cos();
    let dimension = Dimension::Arc(document::entities::DimensionArc {
        center_point: Vector3::ZERO,
        first_extension_point: Vector3::new(40.0 * cos, 40.0 * sin, 0.0),
        second_extension_point: Vector3::new(-40.0 * cos, 40.0 * sin, 0.0),
        definition_point: Vector3::new(0.0, 60.0, 0.0),
        arc_start_parameter: 60.0_f64.to_radians(),
        arc_end_parameter: 120.0_f64.to_radians(),
        ..Default::default()
    });
    let mut style = DimStyle::standard();
    style.dimtxt = 2.5;
    style.dimgap = 0.6;
    style.dimarcsym = symbol;
    (dimension, style)
}

#[test]
fn the_dimension_line_leaves_room_for_the_arc_symbol() {
    let layout = |symbol| {
        let (dimension, style) = arc_dimension(symbol);
        dimension_text_layout(&dimension, Some(&style), 2.5, 1.0, None)
    };
    let (dimension, style) = arc_dimension(0);
    let symbol =
        arc_length_symbol_points(&dimension, Some(&style), 2.5, 1.0, 0, None).unwrap();
    let (before, none) = (layout(0), layout(2));
    let plain = none.break_box.unwrap();
    let text_left = none.position.x - plain.half_width;
    let gap = before.break_box.unwrap();
    let (left, right) = (gap.center.x - gap.half_width, gap.center.x + gap.half_width);
    for point in &symbol {
        assert!(
            point.x < text_left - 0.5,
            "the symbol keeps clear of the text at {text_left}: {point}"
        );
        assert!(
            point.x > left - 1.0e-3,
            "the symbol stands in the gap from {left}: {point}"
        );
    }
    assert!((right - (none.position.x + plain.half_width)).abs() < 1.0e-3);
    assert!((before.width - none.width - (right - left - 2.0 * plain.half_width)).abs() < 1.0e-3);
    assert_eq!(before.position, none.position, "the text stays where it was");
}

#[test]
fn a_symbol_above_the_text_or_left_out_leaves_the_gap_as_the_text_needs_it() {
    let half = |symbol| {
        let (dimension, style) = arc_dimension(symbol);
        let layout = dimension_text_layout(&dimension, Some(&style), 2.5, 1.0, None);
        layout.break_box.unwrap().half_width
    };
    assert_eq!(half(1), half(2));
    assert!(half(0) > half(2) + 1.0);
}
