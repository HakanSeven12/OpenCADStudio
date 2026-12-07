use super::*;

#[test]
fn length_table_names() {
    use UnitTable::Length as L;
    for (name, mm) in [
        ("mm", 1.0),
        ("cm", 10.0),
        ("dm", 100.0),
        ("m", 1000.0),
        ("km", 1e6),
        ("in", 25.4),
        ("ft", 304.8),
        ("yd", 914.4),
        ("mi", 1_609_344.0),
        ("MM", 1.0),
    ] {
        assert_eq!(lookup_entry_unit(name, L), Some(Unit::Length(mm)), "{name}");
    }
    assert_eq!(lookup_entry_unit("'", L), Some(Unit::InchMark(12.0)));
    assert_eq!(lookup_entry_unit("\"", L), Some(Unit::InchMark(1.0)));
    // The full angle names work in a length entry, for functions like
    // `sin(30deg)`; the short ones do not.
    use std::f64::consts::PI;
    for (name, rad) in [
        ("deg", PI / 180.0),
        ("°", PI / 180.0),
        ("rad", 1.0),
        ("grad", PI / 200.0),
    ] {
        assert_eq!(lookup_entry_unit(name, L), Some(Unit::Angle(rad)), "{name}");
    }
    for name in ["d", "r", "g"] {
        assert_eq!(lookup_entry_unit(name, L), None, "{name}");
    }
}

#[test]
fn angle_table_names() {
    use std::f64::consts::PI;
    use UnitTable::Angle as A;
    for (name, rad) in [
        ("deg", PI / 180.0),
        ("d", PI / 180.0),
        ("°", PI / 180.0),
        ("rad", 1.0),
        ("r", 1.0),
        ("grad", PI / 200.0),
        ("g", PI / 200.0),
        ("'", PI / 10_800.0),
        ("\"", PI / 648_000.0),
    ] {
        assert_eq!(lookup_entry_unit(name, A), Some(Unit::Angle(rad)), "{name}");
    }
    for name in ["mm", "m", "ft", "in"] {
        assert_eq!(lookup_entry_unit(name, A), None, "{name}");
    }
}

#[test]
fn calc_table_unchanged() {
    assert_eq!(lookup_unit("'"), Some(Unit::Length(304.8)));
    assert_eq!(lookup_unit("dm"), None);
}

#[test]
fn apply_unit_known_values() {
    use std::f64::consts::PI;
    let close = |a: f64, b: f64| assert!((a - b).abs() < 1e-9, "{a} != {b}");
    // Lengths: value * mm per unit / mm per drawing unit.
    close(
        apply_unit(3.0, Unit::Length(10.0), 5.0, AngleMode::Degrees),
        6.0,
    );
    close(
        apply_unit(2.0, Unit::Length(25.4), 1.0, AngleMode::Degrees),
        50.8,
    );
    // Marks: value * inches per mark * 25.4 / base.
    close(
        apply_unit(2.0, Unit::InchMark(12.0), 1.0, AngleMode::Degrees),
        609.6,
    );
    close(
        apply_unit(3.0, Unit::InchMark(1.0), 25.4, AngleMode::Degrees),
        3.0,
    );
    close(
        apply_unit(2.0, Unit::InchMark(12.0), 304.8, AngleMode::Degrees),
        2.0 * 25.4 * 12.0 / 304.8,
    );
    close(
        apply_unit(5.0, Unit::InchMark(2.0), 10.0, AngleMode::Radians),
        25.4,
    );
    // Angles: value * radians per unit, in the angle mode.
    close(
        apply_unit(90.0, Unit::Angle(PI / 180.0), 1.0, AngleMode::Degrees),
        90.0,
    );
    close(
        apply_unit(90.0, Unit::Angle(PI / 180.0), 1.0, AngleMode::Radians),
        PI / 2.0,
    );
    close(
        apply_unit(2.0, Unit::Angle(1.0), 1.0, AngleMode::Degrees),
        2.0 * 180.0 / PI,
    );
}
