//! The section line and the drawing view border: their grips, their rows in
//! Properties, and what a move, turn, scale or mirror makes of them.

use crate::entities::object::{GripApply, PropValue};
use crate::entities::traits::{Grippable, PropertyEditable, Transformable};
use crate::entities::transform::EntityTransform;
use document::entities::section_symbol::SectionSymbolPoint;
use document::entities::{SectionSymbol, ViewBorder};
use document::types::Vector3;
use document::Handle;
use glam::DVec3;

/// A section A-A from (0, 0) to (10, 0), its label 2 above the line.
fn section() -> SectionSymbol {
    let mut section = SectionSymbol::new();
    section.points = [0.0, 10.0]
        .map(|x| SectionSymbolPoint {
            point: Vector3::new(x, 0.0, 0.0),
            label: "A".to_string(),
            label_offset: Vector3::new(0.0, 2.0, 0.0),
            ..SectionSymbolPoint::new()
        })
        .to_vec();
    section.sync_display_fields();
    section
}

/// A view 20 by 10 about (10, 5).
fn border() -> ViewBorder {
    let mut border = ViewBorder::new();
    (border.min, border.max, border.center) = ([0.0, 0.0], [20.0, 10.0], [10.0, 5.0]);
    border
}

fn row(entity: &impl PropertyEditable, field: &str) -> PropValue {
    let sections = entity.geometry_properties(&[]);
    let row = sections.into_iter().flat_map(|section| section.props).find(|row| row.field == field);
    row.unwrap_or_else(|| panic!("no row {field}")).value
}

fn text(entity: &impl PropertyEditable, field: &str) -> String {
    match row(entity, field) {
        PropValue::ReadOnly(text) | PropValue::EditNumber(text, _) => text,
        other => panic!("{field}: {other:?}"),
    }
}

fn near<const N: usize>(a: [f64; N], b: [f64; N]) {
    assert!(a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9), "{a:?} is not {b:?}");
}

/// The ends drawn for the section, and the side its labels stand on.
fn drawn(section: &SectionSymbol) -> [f64; 6] {
    let [a, b] = [section.end_a, section.end_b];
    [a[0], a[1], b[0], b[1], section.tick_a, section.tick_b]
}

fn turn() -> EntityTransform {
    EntityTransform::Rotate { center: DVec3::ZERO, axis: DVec3::Z, angle_rad: std::f64::consts::FRAC_PI_2 }
}

fn mirror_in_y_axis() -> EntityTransform {
    EntityTransform::Mirror { p1: DVec3::ZERO, p2: DVec3::Y, working_normal: DVec3::Z }
}

#[test]
fn a_section_line_follows_the_grips_of_its_points() {
    let mut section = section();
    let grips: Vec<DVec3> = section.grips().iter().map(|grip| grip.world).collect();
    assert_eq!(grips, [DVec3::ZERO, DVec3::new(10.0, 0.0, 0.0)]);
    section.apply_grip(1, GripApply::Absolute(DVec3::new(10.0, 8.0, 0.0)));
    section.apply_grip(0, GripApply::Translate(DVec3::new(-1.0, 3.0, 0.0)));
    section.apply_grip(2, GripApply::Translate(DVec3::X));
    near(drawn(&section), [-1.0, 3.0, 10.0, 8.0, 2.0, 2.0]);
}

#[test]
fn a_transformed_section_line_takes_its_labels_along() {
    let moved = |transform: EntityTransform| {
        let mut section = section();
        section.apply_transform(&transform);
        let [first, last] = [&section.points[0], &section.points[1]].map(|point| point.label_offset);
        near([first.x, first.y], [last.x, last.y]);
        (drawn(&section), [first.x, first.y])
    };
    let (ends, label) = moved(EntityTransform::Translate(DVec3::new(5.0, -1.0, 0.0)));
    near(ends, [5.0, -1.0, 15.0, -1.0, 2.0, 2.0]);
    near(label, [0.0, 2.0]);
    let (ends, label) = moved(turn());
    near(ends, [0.0, 0.0, 0.0, 10.0, 0.0, 0.0]);
    near(label, [-2.0, 0.0]);
    let (ends, label) = moved(EntityTransform::Scale { center: DVec3::ZERO, factor: 3.0 });
    near(ends, [0.0, 0.0, 30.0, 0.0, 6.0, 6.0]);
    near(label, [0.0, 6.0]);
    let (ends, label) = moved(mirror_in_y_axis());
    near(ends, [0.0, 0.0, -10.0, 0.0, 2.0, 2.0]);
    near(label, [0.0, 2.0]);
}

#[test]
fn a_section_lists_its_points_and_takes_a_typed_scale() {
    let mut section = section();
    section.style_handle = Handle::new(0x2AF);
    section.points[1].bulge = 0.5;
    assert_eq!(text(&section, "section_style"), "2AF");
    assert_eq!(text(&section, "section_view_rep"), "None");
    assert_eq!(text(&section, "section_label"), "A");
    assert_eq!(text(&section, "section_point_count"), "2");
    let points = text(&section, "section_points");
    let lines: Vec<&str> = points.lines().collect();
    assert_eq!(lines.len(), 2);
    assert!(lines[1].starts_with("2: ") && lines[1].contains("10.000000") && lines[1].contains("0.500000"));

    section.apply_geom_prop("section_scale", "2.5");
    assert_eq!(text(&section, "section_scale"), "2.5000");
    section.apply_geom_prop("section_scale", "large");
    section.apply_geom_prop("section_label", "9");
    assert_eq!((section.symbol_scale, section.label.as_str()), (2.5, "A"));
    section.apply_geom_prop("section_scale", "-1");
    assert_eq!(section.symbol_scale, 0.0, "a scale is never negative");
}

/// A corner grip moves its corner, the middle one the whole view; the centre
/// stays the middle of the two corners.
#[test]
fn a_view_border_follows_its_grips() {
    let mut border = border();
    let grips: Vec<DVec3> = border.grips().iter().map(|grip| grip.world).collect();
    assert_eq!(grips, [DVec3::ZERO, DVec3::new(20.0, 10.0, 0.0), DVec3::new(10.0, 5.0, 0.0)]);
    border.apply_grip(0, GripApply::Absolute(DVec3::new(-4.0, 2.0, 0.0)));
    assert_eq!((border.min, border.max, border.center), ([-4.0, 2.0], [20.0, 10.0], [8.0, 6.0]));
    border.apply_grip(1, GripApply::Translate(DVec3::new(4.0, 0.0, 0.0)));
    assert_eq!((border.min, border.max, border.center), ([-4.0, 2.0], [24.0, 10.0], [10.0, 6.0]));
    border.apply_grip(2, GripApply::Absolute(DVec3::new(0.0, 0.0, 0.0)));
    assert_eq!((border.min, border.max, border.center), ([-14.0, -4.0], [14.0, 4.0], [0.0, 0.0]));
    let still = border.clone();
    border.apply_grip(3, GripApply::Absolute(DVec3::X));
    border.apply_grip(3, GripApply::Translate(DVec3::X));
    assert_eq!(border, still);
}

/// A centre typed in Properties moves the view and keeps its size.
#[test]
fn the_rows_of_a_view_border_show_what_was_typed_in_them() {
    let mut border = border();
    border.active_viewport = Handle::new(0x1B);
    assert_eq!(text(&border, "view_border_viewport"), "1B");
    assert_eq!(text(&border, "view_border_scale_handle"), "None");
    for (field, value, shown) in [
        ("view_border_x", "100", "100.0000"),
        ("view_border_y", "-5", "-5.0000"),
        ("view_border_scale", "0.5", "0.5000"),
        ("view_border_rotation", "30", "30"),
        ("view_border_scale", "half", "0.5000"),
    ] {
        border.apply_geom_prop(field, value);
        assert_eq!(text(&border, field), shown, "{field} = {value}");
    }
    assert_eq!((border.min, border.max), ([90.0, -10.0], [110.0, 0.0]));
    assert_eq!(text(&border, "view_border_width"), "20.000000");
    assert_eq!(text(&border, "view_border_height"), "10.000000");
    near([border.rotation_angle], [std::f64::consts::FRAC_PI_6]);
}

/// Turned a quarter the border is 10 wide and 20 high and its view stands on
/// its side; mirrored it lies on the other side of the line.
#[test]
fn a_transformed_view_border_stays_round_its_view() {
    let moved = |transform: EntityTransform| {
        let mut border = border();
        border.apply_transform(&transform);
        near(border.center, [(border.min[0] + border.max[0]) / 2.0, (border.min[1] + border.max[1]) / 2.0]);
        [border.min[0], border.min[1], border.max[0], border.max[1], border.rotation_angle.to_degrees()]
    };
    near(moved(EntityTransform::Translate(DVec3::new(1.0, 2.0, 0.0))), [1.0, 2.0, 21.0, 12.0, 0.0]);
    near(moved(turn()), [-10.0, 0.0, 0.0, 20.0, 90.0]);
    near(moved(EntityTransform::Scale { center: DVec3::ZERO, factor: 2.0 }), [0.0, 0.0, 40.0, 20.0, 0.0]);
    let mirrored = moved(mirror_in_y_axis());
    near([mirrored[0], mirrored[1], mirrored[2], mirrored[3]], [-20.0, 0.0, 0.0, 10.0]);
}
