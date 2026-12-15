//! Each real dimension variable has a value in the style and shows by its
//! class: a size in the drawing's units, a factor as a decimal.

use super::common::{set_unit_context, unit_context, UnitContext};
use super::dim_override::{
    named_var, named_var_names, real_text, real_var_kind, style_real, style_value_text, VarKind,
};
use super::entry::LENGTH;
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
        // Only a size has feet and inches.
        let size = real_var_kind(name) == Some(LENGTH);
        if real_text(code, 18.0) != if size { "1'-6\"" } else { "18.0000" } {
            wrong.push(format!("{name}: {}", real_text(code, 18.0)));
        }
        if style_value_text(&style, code) != Some(real_text(code, value)) {
            wrong.push(format!("{name}: {:?}", style_value_text(&style, code)));
        }
    }
    set_unit_context(saved);
    assert!(wrong.is_empty(), "{wrong:#?}");
}
