use super::common::UnitContext;
use super::entry::*;
use ocs_expr::UnitTable;

#[test]
fn conventions_default_to_the_spec() {
    let c = EntryConventions::default();
    assert_eq!(c.unitless, UnitlessReading::FollowMeasurement);
    assert_eq!(c.inch_marks, InchMarks::Convert);
    assert!(!c.dash_joins_fraction);
    assert!(c.decimal_comma);
    assert!(!c.arithmetic_needs_equals);
    assert!(c.check_units);
    assert_eq!(c.trig_unit, TrigUnit::DrawingAngleUnit);
    assert_eq!(EntryConventions::DEFAULT, c);
    assert_eq!(entry_conventions(), c);
}

/// The only test that writes the process-wide conventions and host. Every
/// other test reads its own thread's override, so this one cannot change
/// them, and it puts the stored values back before it ends.
#[test]
fn conventions_round_trip() {
    struct PutBack(EntryConventions, Option<Arc<dyn EntryHost>>);
    impl Drop for PutBack {
        fn drop(&mut self) {
            set_entry_conventions(self.0);
            set_entry_host(self.1.take());
        }
    }
    let _put_back = PutBack(stored_entry_conventions(), stored_entry_host());
    let changed = EntryConventions {
        unitless: UnitlessReading::Refuse,
        inch_marks: InchMarks::OneUnitIsOneInch,
        dash_joins_fraction: true,
        decimal_comma: false,
        arithmetic_needs_equals: true,
        check_units: false,
        trig_unit: TrigUnit::Radians,
        space_types_a_space: true,
    };
    set_entry_conventions(changed);
    assert_eq!(stored_entry_conventions(), changed);
    // The reader in a test sees what its own thread set, never what another
    // thread set.
    assert_eq!(entry_conventions(), changed);
    let other = std::thread::spawn(entry_conventions).join().unwrap();
    assert_eq!(other, EntryConventions::DEFAULT);
    set_entry_conventions(EntryConventions::default());
    assert_eq!(stored_entry_conventions(), EntryConventions::default());

    set_entry_host(Some(Arc::new(TestHost)));
    assert_eq!(stored_entry_host().and_then(|h| h.ans()), Some(2.0));
    set_entry_host(None);
    assert!(stored_entry_host().is_none());
}

#[test]
fn unit_context_reads_insunits_and_measurement() {
    let header = document::document::HeaderVariables {
        insertion_units: 6,
        measurement: 0,
        ..Default::default()
    };
    let ctx = UnitContext::from_header(&header);
    assert_eq!(ctx.insunits, 6);
    assert_eq!(ctx.measurement, 0);
}

// ── parse_entry ────────────────────────────────────────────────────────────

use super::common::{set_unit_context, unit_context};
use std::f64::consts::PI;
use std::sync::Arc;

fn d() -> EntryConventions {
    EntryConventions::default()
}

/// Puts the unit context back when a test ends, also when it fails, so a
/// failed test cannot change the next one on the same thread.
struct Restore(UnitContext);

impl Drop for Restore {
    fn drop(&mut self) {
        set_unit_context(self.0);
    }
}

/// Runs `f` with this unit context and these conventions. Both are this
/// thread's own, so tests that run in parallel do not race.
fn with_ctx<T>(
    insunits: i16,
    lunits: i16,
    aunits: i16,
    measurement: i16,
    conventions: EntryConventions,
    f: impl FnOnce() -> T,
) -> T {
    let _restore = Restore(unit_context());
    set_unit_context(UnitContext {
        insunits,
        lunits,
        aunits,
        measurement,
        ..UnitContext::default()
    });
    with_test_conventions(conventions, f)
}

#[track_caller]
fn approx(text: &str, kind: EntryKind, expected: f64) {
    let got = parse_entry(text, kind).unwrap_or_else(|e| panic!("{text:?}: {e:?}"));
    let tolerance = 1e-9 * expected.abs().max(1.0);
    assert!(
        (got - expected).abs() <= tolerance,
        "{text:?}: got {got}, expected {expected}"
    );
}

#[track_caller]
fn fails(text: &str, kind: EntryKind) -> EntryError {
    match parse_entry(text, kind) {
        Ok(v) => panic!("{text:?} reads as {v}"),
        Err(e) => e,
    }
}

#[test]
fn metric_drawing_converts_names() {
    with_ctx(6, 2, 0, 1, d(), || approx("55mm", LENGTH, 0.055));
}

#[test]
fn mixed_units_to_drawing_unit() {
    with_ctx(6, 2, 0, 1, d(), || approx("2m + 45cm", LENGTH, 2.45));
}

#[test]
fn issue_examples() {
    with_ctx(6, 2, 0, 1, d(), || {
        approx("(3.60 - 0.15)/3", LENGTH, 1.15);
        approx("1.5m + 200mm", LENGTH, 1.7);
        approx("2.5 + 15cm", LENGTH, 2.65);
        approx("12.5/2", LENGTH, 6.25);
    });
}

#[test]
fn plain_number_stays_in_drawing_unit() {
    with_ctx(6, 2, 0, 1, d(), || approx("55", LENGTH, 55.0));
}

#[test]
fn marks_convert_in_decimal_display() {
    with_ctx(4, 2, 0, 1, d(), || approx("5'", LENGTH, 1524.0));
}

#[test]
fn marks_follow_feet_inch_display() {
    with_ctx(4, 4, 0, 1, d(), || {
        approx("5'", LENGTH, 60.0);
        approx("5ft", LENGTH, 1524.0);
    });
}

#[test]
fn marks_old_reading_preference() {
    let c = EntryConventions {
        inch_marks: InchMarks::OneUnitIsOneInch,
        ..d()
    };
    with_ctx(4, 2, 0, 1, c, || approx("5'", LENGTH, 60.0));
}

#[test]
fn unitless_follows_measurement() {
    with_ctx(0, 2, 0, 0, d(), || approx("1in", LENGTH, 1.0));
    with_ctx(0, 2, 0, 1, d(), || approx("1in", LENGTH, 25.4));
}

#[test]
fn unitless_refuse() {
    let c = EntryConventions {
        unitless: UnitlessReading::Refuse,
        ..d()
    };
    with_ctx(0, 2, 0, 1, c, || {
        assert_eq!(fails("10mm", LENGTH), EntryError::UnitlessDrawing);
        approx("5'", LENGTH, 60.0);
    });
}

#[test]
fn dash_preference() {
    with_ctx(1, 2, 0, 0, d(), || approx("9-1/2", LENGTH, 8.5));
    let c = EntryConventions {
        dash_joins_fraction: true,
        ..d()
    };
    with_ctx(1, 2, 0, 0, c, || approx("9-1/2", LENGTH, 9.5));
    // A drawing that shows fractions types a mixed number with a dash.
    with_ctx(1, 4, 0, 0, d(), || approx("9-1/2", LENGTH, 9.5));
    with_ctx(1, 5, 0, 0, d(), || approx("9-1/2", LENGTH, 9.5));
}

#[test]
fn area_refused_in_length() {
    with_ctx(6, 2, 0, 1, d(), || {
        assert!(matches!(
            fails("2m * 3m", LENGTH),
            EntryError::WrongKind {
                found: Found::Area,
                ..
            }
        ));
    });
}

#[test]
fn check_off_allows_area() {
    let c = EntryConventions {
        check_units: false,
        ..d()
    };
    with_ctx(6, 2, 0, 1, c, || approx("2m * 3m", LENGTH, 6.0));
}

#[test]
fn scalar_takes_cancelling_units() {
    with_ctx(6, 2, 0, 1, d(), || {
        approx("2m / 50cm", EntryKind::Scalar, 4.0);
        assert!(matches!(
            fails("2m", EntryKind::Scalar),
            EntryError::WrongKind { .. }
        ));
    });
}

#[test]
fn count_must_be_whole() {
    with_ctx(6, 2, 0, 1, d(), || {
        approx("12/3", EntryKind::Count, 4.0);
        assert_eq!(fails("7/2", EntryKind::Count), EntryError::NotWhole);
    });
}

#[test]
fn angle_units_and_dms() {
    with_ctx(6, 2, 0, 1, d(), || {
        let a = EntryKind::Angle;
        approx("45d30'", a, 45.5_f64.to_radians());
        approx("50g", a, 45.0_f64.to_radians());
        approx("1.2r", a, 1.2);
        approx("45 + 0.1rad", a, 45.0_f64.to_radians() + 0.1);
        approx("45°", a, 45.0_f64.to_radians());
    });
}

#[test]
fn plain_angle_follows_aunits() {
    with_ctx(6, 2, 2, 1, d(), || approx("50", EntryKind::Angle, PI / 4.0));
}

#[test]
fn length_unit_in_angle_is_error() {
    with_ctx(6, 2, 0, 1, d(), || {
        assert_eq!(
            fails("2m", EntryKind::Angle),
            EntryError::UnknownUnit("m".into())
        );
    });
}

#[test]
fn bearing_whole_entry() {
    // What parse_angle("N45d30'E") gave with AUNITS 4 before it was rebuilt
    // on parse_entry.
    with_ctx(6, 2, 4, 1, d(), || {
        approx("N45d30'E", EntryKind::Angle, 0.7766715171374766);
    });
}

#[test]
fn direction_applies_angbase() {
    with_ctx(6, 2, 0, 1, d(), || {
        set_unit_context(UnitContext {
            angbase: 0.5,
            angdir_cw: true,
            ..unit_context()
        });
        // What parse_direction("30") gave in this context before it was
        // rebuilt on parse_entry.
        approx("30", EntryKind::Direction, -0.023598775598298816);
    });
}

#[test]
fn trig_follows_preference() {
    with_ctx(6, 2, 0, 1, d(), || {
        approx("sin(30)", EntryKind::Scalar, 0.5)
    });
    let c = EntryConventions {
        trig_unit: TrigUnit::Radians,
        ..d()
    };
    with_ctx(6, 2, 0, 1, c, || {
        approx("sin(30)", EntryKind::Scalar, 30.0_f64.sin());
        approx("sin(30deg)", EntryKind::Scalar, 0.5);
    });
}

#[test]
fn inverse_trig_returns_angle() {
    with_ctx(6, 2, 0, 1, d(), || {
        approx("atand(1)", EntryKind::Angle, PI / 4.0);
        assert!(matches!(
            fails("atand(1)", LENGTH),
            EntryError::WrongKind { .. }
        ));
    });
}

#[test]
fn needs_equals_preference() {
    let c = EntryConventions {
        arithmetic_needs_equals: true,
        ..d()
    };
    with_ctx(1, 2, 0, 0, c, || {
        assert_eq!(fails("12/2", LENGTH), EntryError::NeedsEquals);
        approx("=12/2", LENGTH, 6.0);
        approx("9 1/2\"", LENGTH, 9.5);
        approx("-3", LENGTH, -3.0);
    });
}

#[test]
fn decimal_comma_only_at_top_level() {
    with_ctx(6, 2, 0, 1, d(), || {
        approx("2,5", LENGTH, 2.5);
        approx("atand(1,2)", EntryKind::Angle, 2.0_f64.atan());
    });
    let c = EntryConventions {
        decimal_comma: false,
        ..d()
    };
    with_ctx(6, 2, 0, 1, c, || {
        assert_eq!(fails("2,5", LENGTH), EntryError::CommaNotDecimal);
    });
}

#[test]
fn entry_trims_and_accepts_space_before_unit() {
    with_ctx(6, 2, 0, 1, d(), || approx("  2 m  ", LENGTH, 2.0));
}

#[test]
fn range_check_after_conversion() {
    with_ctx(6, 2, 0, 1, d(), || {
        assert_eq!(fails("1e19km", LENGTH), EntryError::OutOfRange);
        approx("1/3mm", LENGTH, 1.0 / 3000.0);
    });
}

#[test]
fn unknown_unit_is_named() {
    with_ctx(6, 2, 0, 1, d(), || {
        assert_eq!(fails("2mn", LENGTH), EntryError::UnknownUnit("mn".into()));
        // A Scalar reads the same unit table and names the same unit.
        assert_eq!(
            fails("2mn", EntryKind::Scalar),
            EntryError::UnknownUnit("mn".into())
        );
    });
}

struct TestHost;

impl EntryHost for TestHost {
    fn variable(&self, name: &str) -> Option<f64> {
        (name == "w").then_some(3.0)
    }
    fn ans(&self) -> Option<f64> {
        Some(2.0)
    }
    fn sysvar(&self, name: &str) -> Option<f64> {
        name.eq_ignore_ascii_case("luprec").then_some(4.0)
    }
}

#[test]
fn variables_from_host() {
    with_ctx(6, 2, 0, 1, d(), || {
        with_test_host(Some(Arc::new(TestHost)), || {
            approx("$w * 2", LENGTH, 6.0);
            approx("ans + 1", LENGTH, 3.0);
            approx("getvar(luprec) + 1", EntryKind::Scalar, 5.0);
        });
        // With no host the names are unknown again.
        assert_eq!(
            fails("$w * 2", LENGTH),
            EntryError::Syntax(0..2, Unreadable::UnknownVariable("w".into()))
        );
        assert_eq!(
            fails("ans + 1", LENGTH),
            EntryError::Syntax(0..3, Unreadable::NoPreviousResult)
        );
    });
}

#[test]
fn last_error_is_kept_and_cleared() {
    with_ctx(6, 2, 0, 1, d(), || {
        let _ = parse_entry("2 +", LENGTH);
        assert!(matches!(last_entry_error(), Some(EntryError::Syntax(..))));
        approx("2", LENGTH, 2.0);
        assert_eq!(last_entry_error(), None);
    });
}

#[test]
fn fixed_base_for_paper() {
    with_ctx(6, 2, 0, 1, d(), || {
        approx(
            "10mm",
            EntryKind::Length(LengthBase::Fixed(25.4)),
            10.0 / 25.4,
        );
    });
}

#[test]
fn inch_entries_are_exact() {
    with_ctx(1, 2, 0, 0, d(), || {
        for (text, expected) in [
            ("3\"", 3.0),
            ("12\"", 12.0),
            ("1'", 12.0),
            ("1ft", 12.0),
            ("0.75in", 0.75),
            ("5'-9 1/2\"", 69.5),
        ] {
            assert_eq!(parse_entry(text, LENGTH), Ok(expected), "{text:?}");
        }
    });
}

#[test]
fn nan_is_not_a_real_number() {
    with_ctx(6, 2, 0, 1, d(), || {
        assert_eq!(fails("(-8)^(1/3)", EntryKind::Scalar), EntryError::NotReal);
        // Infinity and a value too large stay out of range.
        assert_eq!(fails("1e300^2", EntryKind::Scalar), EntryError::OutOfRange);
        assert_eq!(fails("2e15", EntryKind::Scalar), EntryError::OutOfRange);
    });
}

#[test]
fn entry_is_fast() {
    with_ctx(6, 2, 0, 1, d(), || {
        let mut text = String::from("1.5m + 20cm");
        while text.len() + " + 1.5m + 20cm".len() <= 256 {
            text.push_str(" + 1.5m + 20cm");
        }
        // Pad to exactly 256 characters with spaces, which the reader trims.
        while text.len() < 256 {
            text.push(' ');
        }
        assert_eq!(text.len(), 256);
        let start = std::time::Instant::now();
        for _ in 0..100 {
            assert!(parse_entry(&text, LENGTH).is_ok());
        }
        let average = start.elapsed() / 100;
        assert!(
            average < std::time::Duration::from_millis(1),
            "average {average:?}"
        );
    });
}

#[test]
fn error_messages_name_the_problem() {
    assert_eq!(EntryError::Empty.to_string(), "enter a value");
    assert_eq!(
        EntryError::UnknownUnit("mn".into()).to_string(),
        "unknown unit 'mn'"
    );
    assert_eq!(
        EntryError::WrongKind {
            expected: LENGTH,
            found: Found::Area
        }
        .to_string(),
        "expected a length, found an area"
    );
    assert_eq!(EntryError::DivisionByZero.to_string(), "division by zero");
    assert_eq!(fails_text("1/0"), "division by zero");
}

fn fails_text(text: &str) -> String {
    let _restore = Restore(unit_context());
    parse_entry(text, LENGTH).unwrap_err().to_string()
}

#[test]
fn unit_context_default_matches_the_thread_default() {
    // A fresh thread holds the thread-local default.
    let fresh = std::thread::spawn(unit_context).join().unwrap();
    let default = UnitContext::default();
    assert_eq!(default.measurement, 1);
    assert_eq!(
        (
            default.lunits,
            default.luprec,
            default.aunits,
            default.auprec
        ),
        (fresh.lunits, fresh.luprec, fresh.aunits, fresh.auprec)
    );
    assert_eq!(
        (default.insunits, default.measurement, default.dimzin),
        (fresh.insunits, fresh.measurement, fresh.dimzin)
    );
    assert_eq!(
        (default.angbase, default.angdir_cw),
        (fresh.angbase, fresh.angdir_cw)
    );
}

#[test]
fn angle_names_work_in_length_and_scalar_entries() {
    with_ctx(6, 2, 0, 1, d(), || {
        approx("2m * sin(30deg)", LENGTH, 1.0);
        approx("sin(30deg)", EntryKind::Scalar, 0.5);
        // An angle alone is still the wrong kind for a length.
        assert!(matches!(
            fails("30deg", LENGTH),
            EntryError::WrongKind {
                found: Found::Angle,
                ..
            }
        ));
    });
}

#[test]
fn mixed_dimensions_are_a_unit_mismatch() {
    with_ctx(6, 2, 0, 1, d(), || {
        assert_eq!(fails("2m*3m + 1m", LENGTH), EntryError::UnitMismatch);
        assert_eq!(fails("2m + 30deg", LENGTH), EntryError::UnitMismatch);
        assert_eq!(EntryError::UnitMismatch.to_string(), "units do not match");
    });
}

// ── Coordinates and the readers built on parse_entry ──────────────────────

use super::common::{format_angle, format_length, parse_angle, parse_direction, parse_length};
use super::coord_parse::{parse_coord, CoordKind};
use glam::{dvec3, DVec3};

/// Runs `f` with `ctx` as the unit context and the default conventions;
/// puts the unit context back after.
fn in_context<T>(ctx: UnitContext, f: impl FnOnce() -> T) -> T {
    let _restore = Restore(unit_context());
    set_unit_context(ctx);
    with_test_conventions(d(), f)
}

#[track_caller]
fn coord(text: &str, expected: DVec3, kind: CoordKind) {
    let Some((point, got)) = parse_coord(text) else {
        panic!("{text:?} was rejected: {:?}", last_entry_error());
    };
    assert!(
        (point - expected).length() < 1e-9,
        "{text:?}: expected {expected:?}, got {point:?}"
    );
    assert_eq!(got, kind, "{text:?}");
}

#[test]
fn coord_parts_take_units() {
    let metres = UnitContext {
        insunits: 6,
        ..UnitContext::default()
    };
    in_context(metres, || {
        coord("@2m,30cm", dvec3(2.0, 0.3, 0.0), CoordKind::Relative);
        let r45 = 45.0_f64.to_radians();
        coord(
            "1.5m<45d",
            dvec3(1.5 * r45.cos(), 1.5 * r45.sin(), 0.0),
            CoordKind::Default,
        );
        coord("#1m,2m,50cm", dvec3(1.0, 2.0, 0.5), CoordKind::Absolute);
        // The comma inside the parentheses separates arguments, not parts:
        // atand(1, 2) is atan(2 / 1).
        let a = 2.0_f64.atan();
        coord(
            "1m<atand(1,2)",
            dvec3(a.cos(), a.sin(), 0.0),
            CoordKind::Default,
        );
    });
}

/// Every length and angle the drawing displays reads back to a value that
/// displays the same.
#[test]
fn round_trip_every_display_format() {
    let values = [0.0, 0.5, -66.0, 1234.5678, 0.015625, 1e6];
    let mut failures = Vec::new();
    for (insunits, measurement) in [(1, 0), (4, 1), (6, 1), (0, 0), (0, 1)] {
        for lunits in 1..=5 {
            for luprec in 0..=8 {
                let ctx = UnitContext {
                    insunits,
                    measurement,
                    lunits,
                    luprec,
                    ..UnitContext::default()
                };
                in_context(ctx, || {
                    for v in values {
                        let shown = format_length(v);
                        let again = parse_length(&shown).map(format_length);
                        if again.as_deref() != Some(shown.as_str()) {
                            failures.push(format!(
                                "INSUNITS {insunits} MEASUREMENT {measurement} LUNITS \
                                 {lunits} LUPREC {luprec}: {v} shows {shown:?}, reads back \
                                 as {again:?}"
                            ));
                        }
                    }
                });
            }
        }
    }
    let angles = [0.0, 0.3, 1.0, 2.5, 4.0, 6.0];
    for aunits in 0..=4 {
        for auprec in 0..=8 {
            let ctx = UnitContext {
                aunits,
                auprec,
                ..UnitContext::default()
            };
            in_context(ctx, || {
                for v in angles {
                    let shown = format_angle(v);
                    let again = parse_angle(&shown).map(format_angle);
                    if again.as_deref() != Some(shown.as_str()) {
                        failures.push(format!(
                            "AUNITS {aunits} AUPREC {auprec}: {v} shows {shown:?}, reads \
                             back as {again:?}"
                        ));
                    }
                }
            });
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// The forms the readers took before parse_entry still read the same.
/// The values are what `parse_length` and `parse_angle` gave before they
/// were rebuilt on `parse_entry`.
#[test]
fn old_forms_still_read() {
    let architectural = UnitContext {
        insunits: 1,
        lunits: 4,
        aunits: 0,
        ..UnitContext::default()
    };
    in_context(architectural, || {
        for (text, expected) in [
            ("5'-9 1/2\"", 69.5),
            ("5'9", 69.0),
            ("60\"", 60.0),
            ("1/2", 0.5),
            ("9 1/2", 9.5),
            ("-5'-6\"", -66.0),
            ("3.35E-01", 0.335),
        ] {
            assert_eq!(parse_length(text), Some(expected), "{text:?}");
        }
        for (text, expected) in [
            // The old reader gave exactly a quarter of pi here.
            ("50g", std::f64::consts::FRAC_PI_4),
            ("1.2r", 1.2),
            ("45d20'6\"", 0.7912450163916294),
            ("N45d20'6\"E", 0.7795513104032673),
            ("E", 0.0),
            ("W", PI),
        ] {
            let got = parse_angle(text).unwrap_or_else(|| panic!("{text:?} was rejected"));
            assert!(
                (got - expected).abs() < 1e-12,
                "{text:?}: got {got}, expected {expected}"
            );
            let got = parse_direction(text).unwrap_or_else(|| panic!("{text:?} was rejected"));
            assert!(
                (got - expected).abs() < 1e-12,
                "direction {text:?}: got {got}, expected {expected}"
            );
        }
    });
}

/// An error in one part of a coordinate points at that part of the text.
#[test]
fn coord_errors_point_into_the_text() {
    in_context(UnitContext::default(), || {
        assert_eq!(
            parse_coord_entry("@1, abc"),
            Err(EntryError::Syntax(
                4..7,
                Unreadable::UnknownName("abc".into())
            ))
        );
        assert_eq!(
            parse_coord_entry("1,2,3,4"),
            Err(EntryError::Syntax(0..7, Unreadable::Other))
        );
        assert_eq!(
            parse_coord_entry("10<0<30,5"),
            Err(EntryError::Syntax(
                7..8,
                Unreadable::UnexpectedToken(",".into())
            ))
        );
        assert_eq!(parse_coord_entry(" @ "), Err(EntryError::Empty));
        // The wrapper keeps the reason.
        assert_eq!(parse_coord("1,2m*3m"), None);
        assert!(matches!(
            last_entry_error(),
            Some(EntryError::WrongKind { .. })
        ));
    });
}

/// `parse_length`, `parse_angle` and `parse_direction` refuse a comma as
/// they always did: some callers try them on text that may be a coordinate.
/// The `parse_typed_*` readers take it as a decimal point.
#[test]
fn only_the_typed_readers_take_a_decimal_comma() {
    use super::common::{parse_typed_angle, parse_typed_direction, parse_typed_length};
    in_context(UnitContext::default(), || {
        assert_eq!(parse_length("300,50"), None);
        assert_eq!(last_entry_error(), Some(EntryError::CommaNotDecimal));
        assert_eq!(parse_angle("1,5"), None);
        assert_eq!(parse_direction("1,5"), None);
        assert_eq!(parse_typed_length("1,5"), Some(1.5));
        assert_eq!(parse_typed_angle("90,0"), Some(PI / 2.0));
        assert_eq!(parse_typed_direction("90,0"), Some(PI / 2.0));
        // A comma inside parentheses separates arguments in both.
        assert_eq!(parse_length("max(1,2)"), Some(2.0));
    });
}

// ── Messages, keywords and the early evaluation step ──────────────────────

/// Each problem the reader finds has its own message.
#[test]
fn each_problem_has_its_message() {
    with_ctx(6, 2, 0, 1, d(), || {
        for (text, message) in [
            ("foo(2)", "unknown function 'foo'"),
            ("x+1", "Unknown name x"),
            ("$q", "Unknown variable $q"),
            ("getvar(x)", "Unknown system variable x"),
            ("ans", "no previous result yet"),
            ("(2+3", "missing ')'"),
            ("2m*", "unexpected end of expression"),
            ("2 & 3", "unexpected character '&'"),
            ("2 3", "unexpected '3'"),
            ("$", "Type a variable name after $"),
            ("sqrt(-1)", "result is not a real number"),
            ("log(-1)", "result is not a real number"),
            ("1e300^2", "value is out of range"),
            ("1/0", "division by zero"),
            ("2mn", "unknown unit 'mn'"),
            ("2m*3m", "expected a length, found an area"),
            ("2m*3m*4m", "expected a length, found a volume"),
            (
                "2m*3m*4m*5m",
                "expected a length, found a value with length units",
            ),
            ("", "enter a value"),
        ] {
            let got = fails(text, LENGTH).to_string();
            assert_eq!(got, message, "{text:?}");
        }
        let long = "1+".repeat(600) + "1";
        assert_eq!(fails(&long, LENGTH).to_string(), "expression is too long");
        let deep = "(".repeat(50) + "1" + &")".repeat(50);
        assert_eq!(
            fails(&deep, LENGTH).to_string(),
            "expression is too deeply nested"
        );
        assert_eq!(
            fails("2m", EntryKind::Scalar).to_string(),
            "expected a number, found a length"
        );
        assert_eq!(
            fails("30deg", EntryKind::Count).to_string(),
            "expected a whole number, found an angle"
        );
        assert_eq!(
            fails("2m", EntryKind::Direction).to_string(),
            "unknown unit 'm'"
        );
        assert_eq!(
            fails("2*1rad", EntryKind::Scalar).to_string(),
            "expected a number, found an angle"
        );
    });
}

/// A lone letter or word is a command keyword, never a length: `M` is not
/// metres and `E` is not Euler's number.
#[test]
fn keywords_are_not_lengths() {
    with_ctx(6, 2, 0, 1, d(), || {
        for text in ["M", "E", "e", "MM", "end"] {
            assert_eq!(parse_length(text), None, "{text:?}");
        }
        assert_eq!(parse_length("2m"), Some(2.0));
        approx("pi", EntryKind::Scalar, PI);
    });
}

/// A syntax error range counts from the start of the typed text, past a
/// leading `=` and spaces.
#[test]
fn syntax_ranges_count_the_equals_and_spaces() {
    with_ctx(6, 2, 0, 1, d(), || {
        let range = |text: &str| match fails(text, LENGTH) {
            EntryError::Syntax(r, _) => r,
            other => panic!("{text:?}: {other:?}"),
        };
        assert_eq!(range("x"), 0..1);
        assert_eq!(range("  x"), 2..3);
        assert_eq!(range("=x"), 1..2);
        assert_eq!(range("  =  2 + x"), 9..10);
    });
}

#[test]
fn coord_trailing_separator_is_a_syntax_error() {
    in_context(UnitContext::default(), || {
        let comma = |range| {
            Err(EntryError::Syntax(
                range,
                Unreadable::UnexpectedToken(",".into()),
            ))
        };
        assert_eq!(parse_coord_entry("10,20,"), comma(5..6));
        assert_eq!(parse_coord_entry("10,20, "), comma(5..6));
        assert_eq!(parse_coord_entry("10,,3"), comma(3..4));
        assert_eq!(parse_coord_entry(",5"), comma(0..1));
        assert_eq!(parse_coord_entry("10<45,"), comma(5..6));
        assert_eq!(
            parse_coord_entry("10<"),
            Err(EntryError::Syntax(
                2..3,
                Unreadable::UnexpectedToken("<".into())
            ))
        );
    });
}

#[test]
fn units_in_cylindrical_and_spherical_forms() {
    let millimetres = UnitContext {
        insunits: 4,
        ..UnitContext::default()
    };
    in_context(millimetres, || {
        let r45 = 45.0_f64.to_radians();
        coord(
            "10<45,2m",
            dvec3(10.0 * r45.cos(), 10.0 * r45.sin(), 2000.0),
            CoordKind::Default,
        );
        coord(
            "1m<45d<30d",
            dvec3(
                1000.0 * 30f64.to_radians().cos() * r45.cos(),
                1000.0 * 30f64.to_radians().cos() * r45.sin(),
                1000.0 * 30f64.to_radians().sin(),
            ),
            CoordKind::Default,
        );
        coord(
            "2cm<0<50g",
            dvec3(20.0 * r45.cos(), 0.0, 20.0 * r45.sin()),
            CoordKind::Default,
        );
    });
}

#[test]
fn world_prefixes_take_units() {
    let millimetres = UnitContext {
        insunits: 4,
        ..UnitContext::default()
    };
    in_context(millimetres, || {
        coord(
            "@*2m,30cm",
            dvec3(2000.0, 300.0, 0.0),
            CoordKind::WorldRelative,
        );
        coord("*1m,2m,5cm", dvec3(1000.0, 2000.0, 50.0), CoordKind::World);
        coord("#*1in,0", dvec3(25.4, 0.0, 0.0), CoordKind::World);
        coord("@*1m<90", dvec3(0.0, 1000.0, 0.0), CoordKind::WorldRelative);
    });
}

// ── Cases that mutation testing showed were not covered ───────────────────

/// A comma after a closed parenthesis is at the top level again: a decimal
/// comma, or a coordinate separator.
#[test]
fn a_comma_after_a_closed_parenthesis_is_top_level() {
    with_ctx(6, 2, 0, 1, d(), || {
        approx("max(1,2)+2,5", EntryKind::Scalar, 4.5);
        // Without the decimal comma it is refused, so it was seen.
        let c = EntryConventions {
            decimal_comma: false,
            ..d()
        };
        with_test_conventions(c, || {
            assert_eq!(
                fails("max(1,2)+2,5", EntryKind::Scalar),
                EntryError::CommaNotDecimal
            );
        });
        // A coordinate split after a call.
        assert_eq!(
            parse_coord_entry("max(1,2),3"),
            Ok((dvec3(2.0, 3.0, 0.0), CoordKind::Default))
        );
        assert_eq!(parse_coord_entry("max(1,2)<90"), parse_coord_entry("2<90"));
        assert_eq!(
            parse_coord_entry("max(1,2),3,max(4,5)"),
            Ok((dvec3(2.0, 3.0, 5.0), CoordKind::Default))
        );
    });
}

/// Refuse mode: a length unit name on one side of a binary node only.
#[test]
fn refuse_mode_finds_a_unit_name_on_either_side() {
    let c = EntryConventions {
        unitless: UnitlessReading::Refuse,
        ..d()
    };
    with_ctx(0, 2, 0, 1, c, || {
        assert_eq!(fails("2m+3", LENGTH), EntryError::UnitlessDrawing);
        assert_eq!(fails("3+2m", LENGTH), EntryError::UnitlessDrawing);
        assert_eq!(fails("3*(1+2m)", LENGTH), EntryError::UnitlessDrawing);
        approx("3+2", LENGTH, 5.0);
    });
}

/// Inverse trig gives an Angle (radians); `ptdist` and `ptangle` read points.
#[test]
fn inverse_trig_and_point_functions() {
    with_ctx(6, 2, 0, 1, d(), || {
        approx("asin(0.5)", EntryKind::Angle, 30f64.to_radians());
        approx("acos(0.5)", EntryKind::Angle, 60f64.to_radians());
        approx("atan(1)", EntryKind::Angle, 45f64.to_radians());
        approx("atan2(1,1)", EntryKind::Angle, 45f64.to_radians());
        // atand(a, b) is atan(b / a).
        approx("atand(2,1)", EntryKind::Angle, 0.5f64.atan());
        approx("atan2(1,-1)", EntryKind::Angle, 135f64.to_radians());
        approx("ptdist(0,0,3,4)", EntryKind::Scalar, 5.0);
        approx("ptdist(1,1,4,5)", EntryKind::Scalar, 5.0);
        approx("ptdist(3,4,0,0)", EntryKind::Scalar, 5.0);
        approx("ptangle(0,0,1,1)", EntryKind::Angle, 45f64.to_radians());
        approx("ptangle(1,1,1,2)", EntryKind::Angle, 90f64.to_radians());
        approx("ptangle(1,1,2,1)", EntryKind::Angle, 0.0);
        approx("ptangle(2,2,1,2)", EntryKind::Angle, PI);
        // A length argument counts as a number.
        approx(
            "ptdist(0,0,3m,4m)",
            EntryKind::Length(LengthBase::Drawing),
            5.0,
        );
        // The wrong argument count is an error.
        assert!(parse_entry("ptdist(1,2,3)", EntryKind::Scalar).is_err());
    });
}

/// Text that starts with a letter that is not a pole is no bearing.
#[test]
fn bearing_needs_a_pole_letter() {
    use super::common::parse_bearing;
    assert_eq!(parse_bearing("E"), Some(0.0));
    assert_eq!(parse_bearing("W"), Some(PI));
    assert_eq!(parse_bearing("N"), Some(PI / 2.0));
    assert!(parse_bearing("N45D20'E").is_some());
    for text in ["W45E", "E45W", "W 45 E", "E90E", "W45D20'6\"E"] {
        assert_eq!(parse_bearing(text), None, "{text:?}");
    }
}

/// An empty part after a separator: the error is at the separator after the
/// gap, else the one in front of it.
#[test]
fn empty_part_error_ranges() {
    in_context(UnitContext::default(), || {
        let at = |range: std::ops::Range<usize>, s: &str| {
            Err(EntryError::Syntax(
                range,
                Unreadable::UnexpectedToken(s.into()),
            ))
        };
        assert_eq!(parse_coord_entry("1,2,"), at(3..4, ","));
        assert_eq!(parse_coord_entry("1,,2"), at(2..3, ","));
        assert_eq!(parse_coord_entry("@1,2,"), at(4..5, ","));
        assert_eq!(parse_coord_entry("12<"), at(2..3, "<"));
        assert_eq!(parse_coord_entry("12<45<"), at(5..6, "<"));
        // A gap of spaces: the range starts after the gap's text.
        assert_eq!(parse_coord_entry("1,  ,2"), at(4..5, ","));
        assert_eq!(parse_coord_entry("1,2,  "), at(3..4, ","));
    });
}

/// Each name the dynamic input boxes keep a letter for is a unit the reader
/// knows, in the table of that kind.
#[test]
fn the_unit_names_for_typed_letters_match_the_reader() {
    use ocs_expr::units::{lookup_entry_unit, UnitTable};
    for name in LENGTH_UNIT_NAMES {
        assert!(
            lookup_entry_unit(name, UnitTable::Length).is_some(),
            "{name}"
        );
    }
    for name in ANGLE_UNIT_NAMES {
        assert!(
            lookup_entry_unit(name, UnitTable::Angle).is_some(),
            "{name}"
        );
    }
}

#[test]
fn a_letter_continues_a_number_only_toward_a_unit_name() {
    for (text, kind, continues) in [
        ("2m", LENGTH, true),
        ("2c", LENGTH, true),
        ("2.5k", LENGTH, true),
        ("1/2i", LENGTH, true),
        ("50g", EntryKind::Angle, true),
        ("45d", EntryKind::Angle, true),
        ("1.2ra", EntryKind::Angle, true),
        // No unit name starts so.
        ("2p", LENGTH, false),
        ("2x", LENGTH, false),
        // Each kind has its own names.
        ("50g", LENGTH, false),
        ("2m", EntryKind::Angle, false),
        ("2m", EntryKind::Scalar, false),
        // A letter with no number before it starts a keyword.
        ("m", LENGTH, false),
        ("(m", LENGTH, false),
    ] {
        assert_eq!(
            ends_in_unit_start(text, kind),
            continues,
            "{text:?} {kind:?}"
        );
    }
}

/// Each grip value prompt reads its own kind, in the unit its edit takes.
#[test]
fn each_grip_prompt_reads_its_kind() {
    use crate::entities::object::GripMenuAction;
    let millimetres = UnitContext {
        insunits: 4,
        ..UnitContext::default()
    };
    in_context(millimetres, || {
        let read = |action: GripMenuAction, text: &str| action.read_typed_value(text).ok();
        assert_eq!(read(GripMenuAction::Lengthen, "1in"), Some(25.4));
        assert_eq!(read(GripMenuAction::Radius, "2m+45cm"), Some(2450.0));
        // Hatch angles and text rotations go on in degrees.
        let degrees = read(GripMenuAction::HatchAngle, "50g").unwrap();
        assert!((degrees - 45.0).abs() < 1e-9, "{degrees}");
        let degrees = read(GripMenuAction::RotateText, "0.5rad").unwrap();
        assert!((degrees - 0.5_f64.to_degrees()).abs() < 1e-9, "{degrees}");
        // A scale is a plain factor: a length is not one.
        assert_eq!(read(GripMenuAction::HatchScale, "2.5"), Some(2.5));
        assert_eq!(read(GripMenuAction::HatchScale, "2m"), None);
        assert_eq!(read(GripMenuAction::RotateText, "2m"), None);
        assert_eq!(read(GripMenuAction::Radius, "50g"), None);
    });
    // A text rotation counts from ANGBASE, as a direction does; a hatch
    // angle does not.
    let turned = UnitContext {
        angbase: std::f64::consts::FRAC_PI_2,
        ..UnitContext::default()
    };
    in_context(turned, || {
        let rotation = GripMenuAction::RotateText.read_typed_value("0").unwrap();
        assert!((rotation - 90.0).abs() < 1e-9, "{rotation}");
        assert_eq!(GripMenuAction::HatchAngle.read_typed_value("0"), Ok(0.0));
    });
}

/// Taking the last error clears it, so a later look sees only newer reads.
#[test]
fn taking_the_last_error_clears_it() {
    assert!(parse_entry("2q", LENGTH).is_err());
    assert!(matches!(
        take_last_entry_error(),
        Some(EntryError::UnknownUnit(_))
    ));
    assert_eq!(take_last_entry_error(), None);
    assert_eq!(last_entry_error(), None);
}

/// A typed count is a whole number that is not negative.
#[test]
fn a_typed_count_is_a_whole_number_not_negative() {
    use super::common::parse_typed_count;
    assert_eq!(parse_typed_count("=2*4"), Some(8));
    assert_eq!(parse_typed_count("0"), Some(0));
    assert_eq!(parse_typed_count("-3"), None);
    assert_eq!(parse_typed_count("2.5"), None);
    assert_eq!(parse_typed_count("2m"), None);
}

// ── Formulas ───────────────────────────────────────────────────────────────

const LENGTH_UNITS: UnitTable = UnitTable::Length;
const ANGLE_UNITS: UnitTable = UnitTable::Angle;

fn formula(text: &str, expected: Option<UnitTable>) -> String {
    formula_in_drawing_units(text, expected).unwrap_or_else(|e| panic!("{text}: {e}"))
}

fn formula_fails(text: &str, expected: Option<UnitTable>) -> EntryError {
    formula_in_drawing_units(text, expected).expect_err(text)
}

#[test]
fn a_formula_keeps_its_names_and_turns_units_into_drawing_units() {
    // Millimetres, then inches.
    with_ctx(4, 2, 0, 1, d(), || {
        assert_eq!(formula("2m", None), "2000");
        assert_eq!(formula("2m + gap/2", None), "2000 + gap/2");
        assert_eq!(formula("max(`a m`, 3cm) * 2", None), "max(`a m`, 30) * 2");
        assert_eq!(formula("3.3ft", None), "1005.84");
        assert_eq!(formula("= 5'-9\"", None), "1752.6");
        assert_eq!(formula("2m*m", None), "2000*m", "a lone m is a name");
        assert_eq!(formula("2,5cm", None), "25");
    });
    with_ctx(1, 2, 0, 0, d(), || {
        assert_eq!(formula("1ft + 1\"", None), "12 + 1")
    });
}

#[test]
fn a_formula_without_units_stays_as_typed() {
    with_ctx(4, 2, 0, 1, d(), || {
        for text in [
            "2 * hole_dia + 1.5",
            "a-1/2",
            "9-1/2",
            "sqrt(16)",
            "1e3",
            "-(3 + 4)",
        ] {
            assert_eq!(formula(text, None), text);
            assert_eq!(formula(text, Some(LENGTH_UNITS)), text);
        }
    });
    // An architectural drawing writes a mixed number with a dash.
    with_ctx(1, 4, 0, 0, d(), || {
        assert_eq!(formula("w + 9-1/2", None), "w + 9.5")
    });
}

#[test]
fn an_angle_formula_is_in_degrees_and_a_plain_number_counts_the_angle_unit() {
    with_ctx(4, 2, 0, 1, d(), || {
        assert_eq!(formula("45d30'", None), "45.5");
        assert_eq!(formula("30'", Some(ANGLE_UNITS)), "0.5");
        assert_eq!(formula("50g + ang1", Some(ANGLE_UNITS)), "45 + ang1");
        assert_eq!(formula("50", Some(ANGLE_UNITS)), "50");
    });
    // AUNITS 2: gradians.
    with_ctx(4, 2, 2, 1, d(), || {
        assert_eq!(formula("50", Some(ANGLE_UNITS)), "45");
        assert_eq!(formula("ang1 - 2*25", Some(ANGLE_UNITS)), "ang1 - 45");
        assert_eq!(formula("2*ang1 + 30deg", Some(ANGLE_UNITS)), "2*ang1 + 30");
        assert_eq!(formula("50", None), "50", "no kind: only a number");
        assert_eq!(formula("50 + 1cm", Some(LENGTH_UNITS)), "50 + 10");
        // Mixed numbers: an angle here, a factor there.
        assert_eq!(formula("9 1/2", Some(ANGLE_UNITS)), "8.55");
        assert_eq!(formula("9 1/2 + 50g", Some(ANGLE_UNITS)), "8.55 + 45");
        assert_eq!(formula("2 1/2*ang1", Some(ANGLE_UNITS)), "2.5*ang1");
        assert_eq!(formula("-(ang1 + 50)", Some(ANGLE_UNITS)), "-(ang1 + 45)");
        assert_eq!(formula("max(ang1, 50)", Some(ANGLE_UNITS)), "max(ang1, 45)");
        assert_eq!(formula("pow(ang1, 2)", Some(ANGLE_UNITS)), "pow(ang1, 2)");
    });
}

#[test]
fn a_formula_refuses_units_of_the_wrong_kind() {
    with_ctx(4, 2, 0, 1, d(), || {
        assert_eq!(
            formula_fails("gap + 30deg", Some(LENGTH_UNITS)),
            EntryError::WrongKind {
                expected: LENGTH,
                found: Found::Angle
            }
        );
        assert_eq!(
            formula_fails("2m * 3m", Some(LENGTH_UNITS)),
            EntryError::WrongKind {
                expected: LENGTH,
                found: Found::Area
            }
        );
        assert_eq!(
            formula_fails("2m", Some(ANGLE_UNITS)),
            EntryError::UnknownUnit("m".into())
        );
        assert_eq!(
            formula_fails("gap*2m + 30deg", None),
            EntryError::UnitMismatch
        );
        assert_eq!(formula("2m * 3m", None), "2000 * 3000");
        assert_eq!(
            formula_fails("2q", None),
            EntryError::UnknownUnit("q".into())
        );
    });
    let refuse = EntryConventions {
        unitless: UnitlessReading::Refuse,
        ..d()
    };
    with_ctx(0, 2, 0, 1, refuse, || {
        assert_eq!(formula_fails("2m", None), EntryError::UnitlessDrawing);
    });
}

#[test]
fn text_that_is_no_formula_comes_back_for_its_reader_to_refuse() {
    with_ctx(4, 2, 0, 1, d(), || {
        for text in ["", "1 +", "(1 + 2", "1 @ 2"] {
            assert_eq!(formula(text, None), text);
        }
    });
}
