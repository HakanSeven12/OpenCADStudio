//! A drawing with MEASUREMENT 0 (imperial) takes the metric catalog patterns
//! at 1/25.4 the size, except the ISO patterns.

use super::hatch_model::HatchPattern;
use super::hatch_patterns::{build_dxf_pattern, catalog, find, pattern_at, unit_factor};
use crate::display::unit_context::{set_unit_context, unit_context, UnitContext};

const IMPERIAL: i16 = 0;
const METRIC: i16 = 1;

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6 * b.abs().max(1.0)
}

/// The distance between the lines of a stored pattern line.
fn spacing(line: &document::entities::HatchPatternLine) -> f64 {
    (-line.offset.x * line.angle.sin() + line.offset.y * line.angle.cos()).abs()
}

fn with_measurement<T>(measurement: i16, f: impl FnOnce() -> T) -> T {
    let saved = unit_context();
    set_unit_context(UnitContext {
        measurement,
        ..saved
    });
    let result = f();
    set_unit_context(saved);
    result
}

#[test]
fn an_imperial_drawing_takes_the_patterns_in_inches() {
    assert!(close(unit_factor("ANSI31", IMPERIAL), 1.0 / 25.4));
    assert!(close(unit_factor("ansi31", IMPERIAL), 1.0 / 25.4));
    assert_eq!(unit_factor("ANSI31", METRIC), 1.0);
}

#[test]
fn a_pattern_from_a_users_own_file_keeps_its_size() {
    // Not in the bundled file: a user's own `.pat` adds such names.
    assert_eq!(unit_factor("MY_OWN_PATTERN", IMPERIAL), 1.0);
    assert!(crate::catalog::patterns::is_bundled("ansi31"));
    assert!(!crate::catalog::patterns::is_bundled("MY_OWN_PATTERN"));
}

#[test]
fn the_iso_patterns_keep_their_millimetre_size() {
    assert_eq!(unit_factor("ISO02W100", IMPERIAL), 1.0);
    assert_eq!(unit_factor("ACAD_ISO02W100", IMPERIAL), 1.0);
}

#[test]
fn ansi31_is_an_eighth_of_an_inch_apart_in_an_imperial_drawing() {
    let entry = find("ANSI31").expect("ANSI31");
    let HatchPattern::Pattern(families) = pattern_at(entry, IMPERIAL) else {
        panic!("ANSI31 is a line pattern");
    };
    assert!(close(f64::from(families[0].dy), 0.125));
    let HatchPattern::Pattern(metric) = pattern_at(entry, METRIC) else {
        panic!("ANSI31 is a line pattern");
    };
    assert!(close(f64::from(metric[0].dy), 3.175));
}

#[test]
fn the_stored_lines_follow_the_drawing() {
    let entry = find("ANSI31").expect("ANSI31");
    let imperial = with_measurement(IMPERIAL, || build_dxf_pattern(entry));
    let metric = with_measurement(METRIC, || build_dxf_pattern(entry));
    assert!(close(spacing(&imperial.lines[0]), 0.125));
    assert!(close(spacing(&metric.lines[0]), 3.175));
}

#[test]
fn an_iso_pattern_is_stored_at_its_millimetre_size_in_an_imperial_drawing() {
    let entry = find("ISO02W100").expect("ISO02W100");
    let imperial = with_measurement(IMPERIAL, || build_dxf_pattern(entry));
    let metric = with_measurement(METRIC, || build_dxf_pattern(entry));
    assert!(close(
        spacing(&imperial.lines[0]),
        spacing(&metric.lines[0])
    ));
}

/// How many times larger the metric size of `name` is than its imperial one.
fn ratio(name: &str) -> f64 {
    1.0 / unit_factor(name, IMPERIAL)
}

#[test]
fn every_stored_size_of_every_pattern_follows_the_drawing() {
    for entry in catalog() {
        let r = ratio(&entry.name);
        let imperial = with_measurement(IMPERIAL, || build_dxf_pattern(entry));
        let metric = with_measurement(METRIC, || build_dxf_pattern(entry));
        assert_eq!(imperial.lines.len(), metric.lines.len());
        for (inch, mm) in imperial.lines.iter().zip(&metric.lines) {
            let pairs = [
                (inch.base_point.x, mm.base_point.x),
                (inch.base_point.y, mm.base_point.y),
                (inch.offset.x, mm.offset.x),
                (inch.offset.y, mm.offset.y),
            ];
            for (a, b) in pairs.into_iter().chain(
                inch.dash_lengths
                    .iter()
                    .copied()
                    .zip(mm.dash_lengths.iter().copied()),
            ) {
                assert!(close(a * r, b), "{}: {a} against {b}", entry.name);
            }
        }
    }
}

#[test]
fn every_shader_size_of_every_pattern_follows_the_drawing() {
    for entry in catalog() {
        let r = ratio(&entry.name);
        match (pattern_at(entry, IMPERIAL), pattern_at(entry, METRIC)) {
            (HatchPattern::Pattern(inch), HatchPattern::Pattern(mm)) => {
                assert_eq!(inch.len(), mm.len());
                for (a, b) in inch.iter().zip(&mm) {
                    assert_eq!(a.angle_deg, b.angle_deg);
                    let pairs = [(a.x0, b.x0), (a.y0, b.y0), (a.dx, b.dx), (a.dy, b.dy)];
                    for (x, y) in pairs
                        .into_iter()
                        .chain(a.dashes.iter().copied().zip(b.dashes.iter().copied()))
                    {
                        let (x, y) = (f64::from(x), f64::from(y));
                        assert!(
                            (x * r - y).abs() < 1e-4 * y.abs().max(1.0),
                            "{}: {x} against {y}",
                            entry.name
                        );
                    }
                }
            }
            (HatchPattern::Solid, HatchPattern::Solid) => {}
            _ => panic!("{}: the kind of pattern changed", entry.name),
        }
    }
}
