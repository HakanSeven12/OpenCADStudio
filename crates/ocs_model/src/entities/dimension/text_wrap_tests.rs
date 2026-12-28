// Tests for text_wrap.
use super::*;

use document::tables::DimStyle as DimStyleRecord;

#[test]
fn an_architectural_measurement_stays_on_one_line_at_any_dimscale() {
    // 8'-1 3/8" at 1/4" = 1'-0": the label is 4.5 high in a DIMSCALE 48 style
    // and far wider than 10 units, and must not break at its blank (#6175).
    let mut doc = Document::default();
    let mut style = DimStyleRecord::new("Quarter");
    style.dimscale = 48.0;
    style.dimtxt = 0.09375;
    style.dimlunit = 4;
    style.dimdec = 3;
    style.dimfrac = 2; // 3/8 on the line, not stacked
    doc.dim_styles.add(style).unwrap();

    let mut d =
        DimensionLinear::horizontal(Vector3::new(0.0, 0.0, 0.0), Vector3::new(97.375, 0.0, 0.0));
    let mut height = |style: &str, text: Option<&str>| {
        d.base.style_name = style.to_string();
        d.base.user_text = text.map(str::to_string);
        let Some(EntityType::MText(text)) = baked_dimension_text_entity(&Dimension::Linear(d.clone()), &doc, 1.0) else {
            panic!("a measurement is an MTEXT");
        };
        let [_, bottom, _, top] = crate::entities::mtext::layout_of(&text, &doc, false).block;
        (top - bottom).abs() / text.height as f32
    };
    let one = height("Quarter", Some("8"));
    let measured = height("Quarter", None);
    assert!((measured - one).abs() < 0.2, "the measurement is one line high: {measured} beside {one}");
    // A break the user typed is still one.
    let two = height("Quarter", Some("8'-1\\P3/8"));
    assert!(two > one * 1.5, "a typed break still starts a line: {two} beside {one}");
}
