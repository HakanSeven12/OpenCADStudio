//! Each real dimension variable has a value in the style and shows by its
//! class: a size in the drawing's units, a factor as a decimal.

use super::common::{set_unit_context, unit_context, UnitContext};
use super::dim_override::{
    exact_text, named_var, named_var_names, parse_var_value, read_real, real_text, real_var_kind,
    style_real, style_value_text, VarKind,
};
use super::entry::{EntryKind, LENGTH};
use document::tables::DimStyle;

#[test]
fn each_real_variable_shows_the_style_value_by_its_class() {
    let saved = unit_context();
    set_unit_context(UnitContext {
        lunits: 4,
        luprec: 4,
        dimzin: 0,
        ..saved
    });
    let style = DimStyle::new("Test");
    let mut wrong = Vec::new();
    for name in named_var_names() {
        let (code, kind) = named_var(name).expect(name);
        if style_value_text(&style, code).is_none() {
            wrong.push(format!("{name}: no text"));
        }
        let value = style_real(&style, code);
        if value.is_some() != (kind == VarKind::Real) {
            wrong.push(format!("{name}: {value:?} for {kind:?}"));
        }
        let Some(value) = value else { continue };
        // Only a size has feet and inches; the style holds the jog angle in
        // radians.
        let (held, shown) = match real_var_kind(name) {
            Some(LENGTH) => (18.0, "1'-6\""),
            Some(EntryKind::Angle) => (18f64.to_radians(), "18.0000"),
            _ => (18.0, "18.0000"),
        };
        if real_text(code, held) != shown {
            wrong.push(format!("{name}: {}", real_text(code, held)));
        }
        if read_real(name, &exact_text(code, held)) != Some(held) {
            wrong.push(format!("{name}: {}", exact_text(code, held)));
        }
        if style_value_text(&style, code) != Some(real_text(code, value)) {
            wrong.push(format!("{name}: {:?}", style_value_text(&style, code)));
        }
    }
    set_unit_context(saved);
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn the_jog_angle_reads_in_degrees_from_5_to_90() {
    let saved = unit_context();
    // Angles in grads: a plain number stays degrees.
    set_unit_context(UnitContext { aunits: 2, ..saved });
    let read = |text: &str| read_real("DIMJOGANG", text).map(f64::to_degrees);
    let taken: Vec<Option<f64>> = ["5", "=90/2", "50g", "90", "100g"].map(read).to_vec();
    let refused: Vec<Option<f64>> = ["0.7854", "4.9", "90.1", "-45", "2m", "abc"]
        .map(read)
        .to_vec();
    set_unit_context(saved);
    for (value, expected) in taken.iter().zip([5.0, 45.0, 45.0, 90.0, 90.0]) {
        let value = value.unwrap_or(f64::NAN);
        assert!((value - expected).abs() < 1e-9, "{taken:?}");
    }
    assert_eq!(refused, [None; 6]);
}

#[test]
fn a_typed_value_reads_by_the_class_of_its_variable() {
    use document::xdata::XDataValue;
    let saved = unit_context();
    // A drawing in millimetres.
    set_unit_context(UnitContext {
        insunits: 4,
        ..saved
    });
    let read = |name: &str, text: &str| parse_var_value(name, VarKind::Real, text);
    let size = read("DIMASZ", "2cm");
    let factor = read("DIMSCALE", "=3/2");
    let refused = read("DIMSCALE", "2cm");
    set_unit_context(saved);
    assert_eq!(size, Some(XDataValue::Real(20.0)));
    assert_eq!(factor, Some(XDataValue::Real(1.5)));
    assert_eq!(refused, None);
    assert_eq!(real_var_kind("DIMASZ"), Some(LENGTH));
    assert_eq!(real_var_kind("DIMSCALE"), Some(EntryKind::Scalar));
    assert_eq!(real_var_kind("DIMTAD"), None);
}
