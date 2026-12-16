//! The mesh settings read and show by what they are: a count, a length in
//! the drawing's unit, or an angle in degrees.

use super::{set_var, setting, steps, var};
use crate::command::{CadCommand, CmdResult};
use crate::modules::prompt_units_test_support::in_drawing_units;
use crate::modules::surface::command::SurfaceCommand;

/// MESHOPTIONS at its closing prompt, with a value for each option.
fn mesh_options() -> SurfaceCommand {
    let steps = steps("MESHOPTIONS", "").expect("a command of this module");
    SurfaceCommand::new("MESHOPTIONS", steps, Vec::new())
        .with_value("FACETERMESHTYPE", 2.0)
        .with_value("FACETERDEVSURFACE", 18.0)
        .with_value("FACETERDEVNORMAL", 40.0)
        .with_value("FACETERSMOOTHLEV", 1.0)
}

/// The prompt that option `keyword` asks, in an architectural drawing to 1/4".
fn option_prompt(keyword: &str) -> String {
    let mut command = mesh_options();
    let _ = command.on_text_input(keyword);
    in_drawing_units(|| command.prompt())
}

/// What MESHOPTIONS holds for `key` after `typed` at option `keyword`.
fn option_value(keyword: &str, typed: &str, key: &str) -> f64 {
    let mut command = mesh_options();
    let _ = command.on_text_input(keyword);
    let _ = command.on_text_input(typed);
    command.take_request().value(key, f64::NAN)
}

#[test]
fn each_mesh_option_shows_its_value_by_its_class() {
    assert!(
        option_prompt("T").ends_with("<2>:"),
        "{}",
        option_prompt("T")
    );
    assert!(
        option_prompt("D").ends_with("<1'-6\">:"),
        "{}",
        option_prompt("D")
    );
    // Degrees, though this drawing shows angles in degrees, minutes and seconds.
    assert!(
        option_prompt("A").ends_with("<40.00>:"),
        "{}",
        option_prompt("A")
    );
    assert!(
        option_prompt("S").ends_with("<1>:"),
        "{}",
        option_prompt("S")
    );
}

#[test]
fn each_mesh_option_reads_a_typed_value_by_its_class() {
    let distance = option_value("D", "=2*3", "FACETERDEVSURFACE");
    assert_eq!(distance, 6.0);
    let angle = option_value("A", "50g", "FACETERDEVNORMAL");
    assert!((angle - 45.0).abs() < 1e-9, "{angle}");
    // A count takes arithmetic but no unit name: the value stays.
    assert_eq!(option_value("T", "=2-1", "FACETERMESHTYPE"), 1.0);
    assert_eq!(option_value("T", "1m", "FACETERMESHTYPE"), 2.0);
}

#[test]
fn a_mesh_division_is_a_count() {
    let steps = steps("MESHPRIMITIVEOPTIONS", "BOX").expect("the divisions of a box");
    let mut command = SurfaceCommand::new("MESHPRIMITIVEOPTIONS", steps, Vec::new())
        .with_value("DIVMESHBOXLENGTH", 12.0);
    let prompt = in_drawing_units(|| command.prompt());
    assert!(prompt.ends_with("<12>:"), "{prompt}");
    assert!(matches!(
        command.on_text_input("2m"),
        Some(CmdResult::ReportError(_))
    ));
    let _ = command.on_text_input("=2*4");
    assert_eq!(command.take_request().value("DIVMESHBOXLENGTH", 0.0), 8.0);
}

#[test]
fn a_value_that_is_not_a_number_is_refused_in_each_class() {
    for name in ["FACETERMESHTYPE", "FACETERDEVSURFACE", "FACETERDEVNORMAL"] {
        let var = setting(name).expect(name);
        assert_eq!(var.read("abc"), None, "{name}");
        assert_eq!(var.read("=1/0"), None, "{name}");
    }
}

#[test]
fn a_setting_takes_the_ends_of_its_range_and_nothing_outside_it() {
    // SMOOTHMESHMAXLEV (a count, 1 to 255): no other test of this crate
    // reads it.
    let name = "SMOOTHMESHMAXLEV";
    for taken in [1.0, 255.0, 4.0] {
        assert_eq!(set_var(name, taken), Ok(()));
        assert_eq!(var(name), taken);
    }
    for refused in [0.0, 256.0, 4.5, f64::NAN, f64::INFINITY] {
        assert!(set_var(name, refused).is_err(), "{refused}");
        assert_eq!(var(name), 4.0, "{refused}");
    }
    // An angle can have a fraction, but not leave its range.
    assert!(set_var("FACETERDEVNORMAL", 91.5).is_err());
    assert_eq!(set_var("FACETERDEVNORMAL", 40.5), Ok(()));
    assert_eq!(set_var("FACETERDEVNORMAL", 40.0), Ok(()));
}
