//! Each real dimension variable has a value in the style and shows by its
//! class: a size in the drawing's units, a factor as a decimal.

use super::common::{set_unit_context, unit_context, UnitContext};
use super::dim_override::{
    exact_text, named_var, named_var_names, read_real, real_text, real_var_kind, style_real,
    style_value_text, VarKind,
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
