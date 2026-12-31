// Properties-panel style sections for dimensions.

use super::*;
use crate::entities::dim_override as ov;
use document::xdata::ExtendedData;

fn on(value: bool) -> &'static str {
    if value { "On" } else { "Off" }
}

fn yes(value: bool) -> &'static str {
    if value { "Yes" } else { "No" }
}

fn number(label: &str, field: &'static str, value: f64, editable: bool) -> Property {
    property(
        label,
        field,
        if editable {
            PropValue::EditText(crate::entities::common::format_decimal(value))
        } else {
            PropValue::ReadOnly(crate::entities::common::format_decimal(value))
        },
    )
}

fn text(label: &str, field: &'static str, value: String, editable: bool) -> Property {
    property(
        label,
        field,
        if editable {
            PropValue::PlainText(value)
        } else {
            PropValue::ReadOnly(value)
        },
    )
}

fn choice(
    label: &str,
    field: &'static str,
    selected: &str,
    options: &[&str],
    editable: bool,
) -> Property {
    property(
        label,
        field,
        if editable {
            choice_value(selected, options)
        } else {
            PropValue::ReadOnly(selected.to_string())
        },
    )
}

/// A precision row, read-only while the option that uses it is off.
fn precision_choice(label: &str, field: &'static str, value: i16, editable: bool) -> Property {
    property(
        label,
        field,
        if editable {
            PropValue::Choice {
                selected: precision_label(value),
                options: precision_options(),
            }
        } else {
            PropValue::ReadOnly(precision_label(value))
        },
    )
}

fn precision_options() -> Vec<String> {
    (0..=8).map(precision_label).collect()
}

fn section_mut<'s>(sections: &'s mut [PropSection], title: &str) -> Option<&'s mut PropSection> {
    sections.iter_mut().find(|section| section.title == title)
}

/// Sorts rows by the place of their field in `order`; the others follow.
fn sort_rows(props: &mut [Property], order: &[&str]) {
    props.sort_by_key(|property| {
        order
            .iter()
            .position(|field| *field == property.field)
            .unwrap_or(order.len())
    });
}

/// Shows the point the text is drawn at in the text position rows.
fn show_text_position(sections: &mut [PropSection], position: Vector3) {
    for section in sections {
        for property in &mut section.props {
            match property.field {
                "text_x" => {
                    property.value = PropValue::EditText(format!("{:.4}", position.x));
                }
                "text_y" => {
                    property.value = PropValue::EditText(format!("{:.4}", position.y));
                }
                _ => {}
            }
        }
    }
}

/// Build the linear-dimension property groups from the assigned style plus
/// any entity-level DSTYLE overrides. Conditional rows remain visible but are
/// read-only while their controlling option is disabled.
pub fn style_sections(
    style: &DimStyle,
    dimension: &Dimension,
    document: &Document,
) -> Vec<PropSection> {
    let effective_style = resolved_dimension_style(style, dimension, document);
    let rows = StyleRows {
        source: style,
        s: &effective_style,
        data: &dimension.base().common.extended_data,
        dimension,
        document,
    };
    let mut sections = vec![
        rows.lines_and_arrows(),
        rows.text_section(),
        rows.fit_section(),
        rows.primary_units(),
        rows.alternate_units(),
        rows.tolerances(),
    ];
    match dimension {
        Dimension::Radius(_) | Dimension::Diameter(_) | Dimension::LargeRadial(_) => {
            rows.fit_radial(&mut sections);
        }
        Dimension::Arc(_) => rows.fit_arc(&mut sections),
        Dimension::Angular2Ln(_) | Dimension::Angular3Pt(_) => rows.fit_angular(&mut sections),
        Dimension::Ordinate(_) => rows.fit_ordinate(&mut sections),
        Dimension::Linear(_) | Dimension::Aligned(_) => {}
    }
    sections
}

/// Reads the values the style rows of one dimension show.
struct StyleRows<'a> {
    /// The assigned style as it is stored.
    source: &'a DimStyle,
    /// The style the dimension draws with.
    s: &'a DimStyle,
    /// The dimension's extended data, which holds its overrides.
    data: &'a ExtendedData,
    dimension: &'a Dimension,
    document: &'a Document,
}

impl StyleRows<'_> {
    fn real(&self, code: i16, inherited: f64) -> f64 {
        ov::real(self.data, code).unwrap_or(inherited)
    }

    fn int(&self, code: i16, inherited: i16) -> i16 {
        ov::int(self.data, code).unwrap_or(inherited)
    }

    fn string(&self, code: i16, inherited: &str) -> String {
        ov::string(self.data, code).unwrap_or_else(|| inherited.to_string())
    }

    fn color(&self, code: i16, inherited: i16) -> AcadColor {
        ov::color(self.data, code).unwrap_or_else(|| AcadColor::from_index(inherited))
    }

    fn linetype(&self, code: i16, inherited: Handle) -> String {
        linetype_name(
            self.document,
            ov::handle(self.data, code).unwrap_or(inherited),
        )
    }

    fn decimal_separator(&self) -> String {
        let value = self.int(ov::DIMDSEP, self.s.dimdsep);
        let character = value as u8 as char;
        if value > 0 && !character.is_control() {
            character.to_string()
        } else {
            value.to_string()
        }
    }

    /// The names of the arrowheads at the first and the second end.
    fn arrowheads(&self) -> (String, String) {
        let (s, document, data) = (self.s, self.document, self.data);
        let arrow_name = |code, inherited_handle, inherited_name: &str| {
            ov::handle(data, code)
                .map(|handle| block_name(document, handle, inherited_name))
                .unwrap_or_else(|| block_name(document, inherited_handle, inherited_name))
        };
        // A tick size draws ticks at both ends whatever the arrow blocks are.
        let ticks = self.real(ov::DIMTSZ, s.dimtsz) > 0.0;
        let arrow_1 = if matches!(self.dimension, Dimension::Radius(_) | Dimension::LargeRadial(_)) {
            block_name(
                document,
                ov::handle(data, ov::DIMLDRBLK).unwrap_or(s.dimldrblk),
                "Closed filled",
            )
        } else if ticks {
            "Oblique".to_string()
        } else if s.dimsah {
            arrow_name(ov::DIMBLK1, s.dimblk1, &s.dimblk1_name)
        } else {
            // Separate arrows off: both ends draw DIMBLK, as the renderer does.
            block_name(document, s.dimblk, &s.dimblk_name)
        };
        let arrow_2 = if ticks {
            "Oblique".to_string()
        } else if s.dimsah {
            arrow_name(ov::DIMBLK2, s.dimblk2, &s.dimblk2_name)
        } else {
            block_name(document, s.dimblk, &s.dimblk_name)
        };
        (arrow_1, arrow_2)
    }

    /// The drawing's linetypes and the ones the dimension's lines use.
    fn linetype_options(&self) -> Vec<String> {
        let s = self.s;
        let mut linetype_options: Vec<String> = self
            .document
            .line_types
            .iter()
            .map(|line_type| line_type.name.clone())
            .filter(|name| !name.is_empty())
            .collect();
        for current in [
            self.linetype(ov::DIMLTYPE, s.dimltex_handle),
            self.linetype(ov::DIMLTEX1, s.dimltex1_handle),
            self.linetype(ov::DIMLTEX2, s.dimltex2_handle),
        ] {
            if !linetype_options.contains(&current) {
                linetype_options.push(current);
            }
        }
        linetype_options
    }

    fn lines_and_arrows(&self) -> PropSection {
        let s = self.s;
        let (arrow_1, arrow_2) = self.arrowheads();
        // The standard arrowheads, then any user arrow block in use. (#1820)
        let arrow_options =
            crate::entities::arrowheads::options([&arrow_1, &arrow_2].map(String::as_str));
        let linetype_options = self.linetype_options();
        let mut props = vec![
            property(
                t!("Arrow 1").as_ref(),
                "dim_arrowhead_1",
                PropValue::Choice {
                    selected: arrow_1,
                    options: arrow_options.clone(),
                },
            ),
            property(
                t!("Arrow 2").as_ref(),
                "dim_arrowhead_2",
                PropValue::Choice {
                    selected: arrow_2,
                    options: arrow_options,
                },
            ),
            number(
                t!("Arrow size").as_ref(),
                "dim_arrow_size",
                self.real(ov::DIMASZ, s.dimasz),
                true,
            ),
            property(
                t!("Dim line lineweight").as_ref(),
                "dim_line_lineweight",
                PropValue::Choice {
                    selected: lineweight_label(self.int(ov::DIMLWD, s.dimlwd)),
                    options: lineweight_options(),
                },
            ),
            property(
                t!("Ext line lineweight").as_ref(),
                "dim_ext_line_lineweight",
                PropValue::Choice {
                    selected: lineweight_label(self.int(ov::DIMLWE, s.dimlwe)),
                    options: lineweight_options(),
                },
            ),
            choice(
                t!("Dim line 1").as_ref(),
                "dim_line_1",
                on(self.int(ov::DIMSD1, s.dimsd1 as i16) == 0),
                &["On", "Off"],
                true,
            ),
            choice(
                t!("Dim line 2").as_ref(),
                "dim_line_2",
                on(self.int(ov::DIMSD2, s.dimsd2 as i16) == 0),
                &["On", "Off"],
                true,
            ),
            property(
                t!("Dim line color").as_ref(),
                "dim_line_color",
                PropValue::ColorChoice(self.color(ov::DIMCLRD, s.dimclrd)),
            ),
            property(
                t!("Dim line linetype").as_ref(),
                "dim_linetype",
                PropValue::Choice {
                    selected: self.linetype(ov::DIMLTYPE, s.dimltex_handle),
                    options: linetype_options.clone(),
                },
            ),
            number(
                t!("Dim line ext").as_ref(),
                "dim_line_ext",
                self.real(ov::DIMDLE, s.dimdle),
                true,
            ),
        ];
        props.extend(self.extension_line_rows(linetype_options));
        PropSection {
            title: t!("Lines & Arrows").into_owned(),
            props,
        }
    }

    fn extension_line_rows(&self, linetype_options: Vec<String>) -> Vec<Property> {
        let s = self.s;
        let dimfxlon = self.int(ov::DIMFXLON, s.dimfxlon as i16) != 0;
        vec![
            property(
                t!("Ext line 1 linetype").as_ref(),
                "dim_ext_linetype_1",
                PropValue::Choice {
                    selected: self.linetype(ov::DIMLTEX1, s.dimltex1_handle),
                    options: linetype_options.clone(),
                },
            ),
            property(
                t!("Ext line 2 linetype").as_ref(),
                "dim_ext_linetype_2",
                PropValue::Choice {
                    selected: self.linetype(ov::DIMLTEX2, s.dimltex2_handle),
                    options: linetype_options,
                },
            ),
            choice(
                t!("Ext line 1").as_ref(),
                "dim_ext_line_1",
                on(self.int(ov::DIMSE1, s.dimse1 as i16) == 0),
                &["On", "Off"],
                true,
            ),
            choice(
                t!("Ext line 2").as_ref(),
                "dim_ext_line_2",
                on(self.int(ov::DIMSE2, s.dimse2 as i16) == 0),
                &["On", "Off"],
                true,
            ),
            choice(
                t!("Ext line fixed").as_ref(),
                "dim_ext_line_fixed",
                on(dimfxlon),
                &["On", "Off"],
                true,
            ),
            number(
                t!("Ext line fixed length").as_ref(),
                "dim_ext_line_fixed_length",
                self.real(ov::DIMFXL, s.dimfxl),
                dimfxlon,
            ),
            property(
                t!("Ext line color").as_ref(),
                "dim_ext_line_color",
                PropValue::ColorChoice(self.color(ov::DIMCLRE, s.dimclre)),
            ),
            number(
                t!("Ext line ext").as_ref(),
                "dim_ext_line_ext",
                self.real(ov::DIMEXE, s.dimexe),
                true,
            ),
            number(
                t!("Ext line offset").as_ref(),
                "dim_ext_line_offset",
                self.real(ov::DIMEXO, s.dimexo),
                true,
            ),
        ]
    }

    /// The name of the text style, and whether the text height is the
    /// dimension's to set (a style with a fixed height decides it itself).
    fn text_style(&self) -> (String, bool) {
        let (s, document, data) = (self.s, self.document, self.data);
        let overridden_text_style = ov::handle(data, ov::DIMTXSTY);
        let text_style_name = overridden_text_style
            .and_then(|handle| {
                document
                    .text_styles
                    .iter()
                    .find(|record| record.handle == handle)
                    .map(|record| record.name.clone())
            })
            .unwrap_or_else(|| s.dimtxsty.clone());
        let text_height_editable = document
            .text_styles
            .iter()
            .find(|record| {
                overridden_text_style.is_some_and(|handle| record.handle == handle)
                    || (overridden_text_style.is_none()
                        && record.name.eq_ignore_ascii_case(&text_style_name))
            })
            .is_none_or(|record| !record.has_fixed_height());
        (text_style_name, text_height_editable)
    }

    fn fill_value(&self) -> PropValue {
        let s = self.s;
        let fill_mode = self.int(ov::DIMTFILL, s.dimtfill);
        let fill_color = self.color(ov::DIMTFILLCLR, s.dimtfillclr);
        match fill_mode {
            1 => choice_value("Background", &["None", "Background", "Color"]),
            2 => PropValue::ColorChoice(fill_color),
            _ => choice_value("None", &["None", "Background", "Color"]),
        }
    }

    fn text_section(&self) -> PropSection {
        let s = self.s;
        let dimlunit = self.int(ov::DIMLUNIT, s.dimlunit);
        let (text_style_name, text_height_editable) = self.text_style();
        let text_style_options: Vec<String> = self
            .document
            .text_styles
            .iter()
            .map(|record| record.name.clone())
            .filter(|name| !name.is_empty())
            .collect();
        PropSection {
            title: t!("Text").into_owned(),
            props: vec![
                property(t!("Fill color").as_ref(), "dim_text_fill_color", self.fill_value()),
                choice(
                    t!("Fractional type").as_ref(),
                    "dim_fractional_type",
                    fraction_type_label(self.int(ov::DIMFRAC, s.dimfrac)),
                    &["Horizontal", "Diagonal", "Not stacked"],
                    matches!(dimlunit, 4 | 5),
                ),
                property(
                    t!("Text color").as_ref(),
                    "dim_text_color",
                    PropValue::ColorChoice(self.color(ov::DIMCLRT, s.dimclrt)),
                ),
                number(
                    t!("Text height").as_ref(),
                    "dim_text_height",
                    self.real(ov::DIMTXT, s.dimtxt),
                    text_height_editable,
                ),
                number(
                    t!("Text offset").as_ref(),
                    "dim_text_offset",
                    self.real(ov::DIMGAP, s.dimgap).abs(),
                    true,
                ),
                choice(
                    t!("Text outside align").as_ref(),
                    "dim_text_outside_align",
                    on(self.int(ov::DIMTOH, s.dimtoh as i16) == 0),
                    &["On", "Off"],
                    true,
                ),
                choice(
                    t!("Text pos hor").as_ref(),
                    "dim_text_pos_hor",
                    text_horizontal_label(self.int(ov::DIMJUST, s.dimjust)),
                    &[
                        "Centered",
                        "At extension line 1",
                        "At extension line 2",
                        "Over extension line 1",
                        "Over extension line 2",
                    ],
                    true,
                ),
                choice(
                    t!("Text pos vert").as_ref(),
                    "dim_text_pos_vert",
                    text_vertical_label(self.int(ov::DIMTAD, s.dimtad)),
                    &["Centered", "Above", "Outside", "JIS", "Below"],
                    true,
                ),
                property(
                    t!("Text style").as_ref(),
                    "dim_text_style",
                    PropValue::Choice {
                        selected: text_style_name,
                        options: text_style_options,
                    },
                ),
                choice(
                    t!("Text inside align").as_ref(),
                    "dim_text_inside_align",
                    on(self.int(ov::DIMTIH, s.dimtih as i16) == 0),
                    &["On", "Off"],
                    // Editable whether or not text is forced inside
                    // (measured on a linear dimension with Text inside Off).
                    true,
                ),
                property(
                    t!("Text position X").as_ref(),
                    "text_x",
                    PropValue::EditText(crate::entities::common::format_decimal(
                        self.dimension.base().text_middle_point.x,
                    )),
                ),
                property(
                    t!("Text position Y").as_ref(),
                    "text_y",
                    PropValue::EditText(crate::entities::common::format_decimal(
                        self.dimension.base().text_middle_point.y,
                    )),
                ),
                property(
                    t!("Text rotation").as_ref(),
                    "text_rotation",
                    PropValue::EditText(crate::entities::common::format_decimal(
                        self.dimension.base().text_rotation.to_degrees(),
                    )),
                ),
                choice(
                    t!("Text view direction").as_ref(),
                    "dim_text_view_direction",
                    if self.int(ov::DIMTXTDIRECTION, s.dimtxtdirection as i16) != 0 {
                        "Right-to-Left"
                    } else {
                        "Left-to-Right"
                    },
                    &["Left-to-Right", "Right-to-Left"],
                    true,
                ),
                property(
                    t!("Measurement").as_ref(),
                    "measurement",
                    // The value the dimension text reports (DIMLFAC applied,
                    // including viewport compensation) — not the raw paper
                    // distance, which would disagree with what is drawn.
                    PropValue::ReadOnly(crate::entities::common::format_decimal(
                        displayed_measurement(self.dimension, Some(s)),
                    )),
                ),
                property(
                    t!("Text override").as_ref(),
                    "text_override",
                    PropValue::PlainText(
                        dimension_text_override(self.dimension.base())
                            .unwrap_or("")
                            .to_string(),
                    ),
                ),
            ],
        }
    }

    fn fit_section(&self) -> PropSection {
        let s = self.s;
        PropSection {
            title: t!("Fit").into_owned(),
            props: vec![
                choice(
                    t!("Dim line forced").as_ref(),
                    "dim_line_forced",
                    on(self.int(ov::DIMTOFL, s.dimtofl as i16) != 0),
                    &["On", "Off"],
                    true,
                ),
                choice(
                    t!("Dim line inside").as_ref(),
                    "dim_line_inside",
                    on(self.int(ov::DIMSOXD, s.dimsoxd as i16) == 0),
                    &["On", "Off"],
                    true,
                ),
                number(
                    t!("Dim scale overall").as_ref(),
                    "dim_scale_overall",
                    self.real(ov::DIMSCALE, s.dimscale),
                    !s.annotative,
                ),
                choice(
                    t!("Fit").as_ref(),
                    "dim_fit",
                    fit_label(self.int(ov::DIMATFIT, s.dimatfit)),
                    &["Both text and arrows", "Arrows", "Text", "Best fit"],
                    true,
                ),
                choice(
                    t!("Text inside").as_ref(),
                    "dim_text_inside",
                    on(self.int(ov::DIMTIX, s.dimtix as i16) != 0),
                    &["On", "Off"],
                    true,
                ),
                choice(
                    t!("Text movement").as_ref(),
                    "dim_text_movement",
                    text_movement_label(self.int(ov::DIMTMOVE, s.dimtmove)),
                    &[
                        "Keep dim line with text",
                        "Move text, add leader",
                        "Move text, no leader",
                    ],
                    true,
                ),
            ],
        }
    }

    fn primary_units(&self) -> PropSection {
        let s = self.s;
        let dimlunit = self.int(ov::DIMLUNIT, s.dimlunit);
        let dimzin = self.int(ov::DIMZIN, s.dimzin);
        let (dim_prefix, dim_suffix) =
            split_measurement_template(&self.string(ov::DIMPOST, &s.dimpost));
        let linear_units = [
            "Scientific",
            "Decimal",
            "Engineering",
            "Architectural",
            "Fractional",
            "Desktop",
        ];
        PropSection {
            title: t!("Primary Units").into_owned(),
            props: vec![
                text(
                    t!("Decimal separator").as_ref(),
                    "dim_decimal_separator",
                    self.decimal_separator(),
                    true,
                ),
                text(
                    t!("Dim prefix").as_ref(),
                    "dim_prefix",
                    dim_prefix,
                    true,
                ),
                text(
                    t!("Dim suffix").as_ref(),
                    "dim_suffix",
                    dim_suffix,
                    true,
                ),
                text(
                    t!("Dim sub-units suffix").as_ref(),
                    "dim_sub_units_suffix",
                    self.string(ov::DIMMZS, &s.dimmzs),
                    dimzin & 4 != 0,
                ),
                number(
                    t!("Dim roundoff").as_ref(),
                    "dim_roundoff",
                    self.real(ov::DIMRND, s.dimrnd),
                    true,
                ),
                number(
                    t!("Dim scale linear").as_ref(),
                    "dim_scale_linear",
                    // The *raw* signed DIMLFAC: a negative value is the
                    // paper-space / viewport-compensation convention, and
                    // hiding its sign would make the row uneditable in
                    // practice. `s.dimlfac` is sign-resolved, so fall back to
                    // the unresolved source style instead.
                    self.real(ov::DIMLFAC, self.source.dimlfac),
                    true,
                ),
                number(
                    t!("Dim sub-units scale").as_ref(),
                    "dim_sub_units_scale",
                    self.real(ov::DIMMZF, s.dimmzf),
                    dimzin & 4 != 0,
                ),
                choice(
                    t!("Dim units").as_ref(),
                    "dim_units",
                    linear_unit_label(dimlunit),
                    &linear_units,
                    true,
                ),
                choice(
                    t!("Suppress leading zeros").as_ref(),
                    "dim_suppress_leading_zeros",
                    yes(dimzin & 4 != 0),
                    &["Yes", "No"],
                    true,
                ),
                choice(
                    t!("Suppress trailing zeros").as_ref(),
                    "dim_suppress_trailing_zeros",
                    yes(dimzin & 8 != 0),
                    &["Yes", "No"],
                    true,
                ),
                choice(
                    t!("Suppress zero feet").as_ref(),
                    "dim_suppress_zero_feet",
                    yes(suppresses_zero_feet(dimzin)),
                    &["Yes", "No"],
                    matches!(dimlunit, 3 | 4),
                ),
                choice(
                    t!("Suppress zero inches").as_ref(),
                    "dim_suppress_zero_inches",
                    yes(suppresses_zero_inches(dimzin)),
                    &["Yes", "No"],
                    matches!(dimlunit, 3 | 4),
                ),
                property(
                    t!("Precision").as_ref(),
                    "dim_precision",
                    PropValue::Choice {
                        selected: precision_label(self.int(ov::DIMDEC, s.dimdec)),
                        options: precision_options(),
                    },
                ),
            ],
        }
    }

    fn alternate_units(&self) -> PropSection {
        let s = self.s;
        let dimalt = self.int(ov::DIMALT, s.dimalt as i16) != 0;
        let dimaltz = self.int(ov::DIMALTZ, s.dimaltz);
        let (alt_prefix, alt_suffix) =
            split_measurement_template(&self.string(ov::DIMAPOST, &s.dimapost));
        let alternate_unit_options = [
            "Scientific",
            "Decimal",
            "Engineering",
            "Architectural stacked",
            "Fractional stacked",
            "Architectural",
            "Fractional",
            "Desktop",
        ];
        PropSection {
            title: t!("Alternate Units").into_owned(),
            props: vec![
                choice(
                    t!("Alt enabled").as_ref(),
                    "dim_alt_enabled",
                    on(dimalt),
                    &["On", "Off"],
                    true,
                ),
                choice(
                    t!("Alt format").as_ref(),
                    "dim_alt_format",
                    alternate_unit_label(self.int(ov::DIMALTU, s.dimaltu)),
                    &alternate_unit_options,
                    dimalt,
                ),
                precision_choice(
                    t!("Alt precision").as_ref(),
                    "dim_alt_precision",
                    self.int(ov::DIMALTD, s.dimaltd),
                    dimalt,
                ),
                number(
                    t!("Alt scale factor").as_ref(),
                    "dim_alt_scale_factor",
                    self.real(ov::DIMALTF, s.dimaltf),
                    dimalt,
                ),
                number(
                    t!("Alt sub-units scale").as_ref(),
                    "dim_alt_sub_units_scale",
                    self.real(ov::DIMALTMZF, s.dimaltmzf),
                    dimalt && dimaltz & 4 != 0,
                ),
                number(
                    t!("Alt round").as_ref(),
                    "dim_alt_roundoff",
                    self.real(ov::DIMALTRND, s.dimaltrnd),
                    dimalt,
                ),
                text(
                    t!("Alt prefix").as_ref(),
                    "dim_alt_prefix",
                    alt_prefix,
                    dimalt,
                ),
                text(
                    t!("Alt suffix").as_ref(),
                    "dim_alt_suffix",
                    alt_suffix,
                    dimalt,
                ),
                text(
                    t!("Alt sub-units suffix").as_ref(),
                    "dim_alt_sub_units_suffix",
                    self.string(ov::DIMALTMZS, &s.dimaltmzs),
                    dimalt && dimaltz & 4 != 0,
                ),
                choice(
                    t!("Alt suppress leading zeros").as_ref(),
                    "dim_alt_suppress_leading_zeros",
                    yes(dimaltz & 4 != 0),
                    &["Yes", "No"],
                    dimalt,
                ),
                choice(
                    t!("Alt suppress trailing zeros").as_ref(),
                    "dim_alt_suppress_trailing_zeros",
                    yes(dimaltz & 8 != 0),
                    &["Yes", "No"],
                    dimalt,
                ),
                choice(
                    t!("Alt suppress zero feet").as_ref(),
                    "dim_alt_suppress_zero_feet",
                    yes(suppresses_zero_feet(dimaltz)),
                    &["Yes", "No"],
                    dimalt,
                ),
                choice(
                    t!("Alt suppress zero inches").as_ref(),
                    "dim_alt_suppress_zero_inches",
                    yes(suppresses_zero_inches(dimaltz)),
                    &["Yes", "No"],
                    dimalt,
                ),
            ],
        }
    }

    fn tolerances(&self) -> PropSection {
        let s = self.s;
        let dimalt = self.int(ov::DIMALT, s.dimalt as i16) != 0;
        let dimtol = self.int(ov::DIMTOL, s.dimtol as i16) != 0;
        let dimlim = self.int(ov::DIMLIM, s.dimlim as i16) != 0;
        let dimtp = self.real(ov::DIMTP, s.dimtp);
        let dimtm = self.real(ov::DIMTM, s.dimtm);
        let dimgap = self.real(ov::DIMGAP, s.dimgap);
        let tolerance_display = if dimgap < 0.0 {
            "Basic"
        } else if dimlim {
            "Limits"
        } else if dimtol && (dimtp - dimtm).abs() <= 1e-12 {
            "Symmetrical"
        } else if dimtol {
            "Deviation"
        } else {
            "None"
        };
        let tolerance_enabled = matches!(tolerance_display, "Symmetrical" | "Deviation" | "Limits");
        let alternate_tolerance_enabled = tolerance_enabled && dimalt;
        let dimtzin = self.int(ov::DIMTZIN, s.dimtzin);
        let dimalttz = self.int(ov::DIMALTTZ, s.dimalttz);
        PropSection {
            title: t!("Tolerances").into_owned(),
            props: vec![
                choice(
                    t!("Tolerance display").as_ref(),
                    "dim_tolerance_display",
                    tolerance_display,
                    &["None", "Symmetrical", "Deviation", "Limits", "Basic"],
                    true,
                ),
                precision_choice(
                    t!("Tolerance precision").as_ref(),
                    "dim_tolerance_precision",
                    self.int(ov::DIMTDEC, s.dimtdec),
                    tolerance_enabled,
                ),
                number(
                    t!("Tolerance limit lower").as_ref(),
                    "dim_tolerance_limit_lower",
                    dimtm,
                    matches!(tolerance_display, "Deviation" | "Limits"),
                ),
                number(
                    t!("Tolerance limit upper").as_ref(),
                    "dim_tolerance_limit_upper",
                    dimtp,
                    tolerance_enabled,
                ),
                number(
                    t!("Tolerance text height").as_ref(),
                    "dim_tolerance_text_height",
                    self.real(ov::DIMTFAC, s.dimtfac),
                    tolerance_enabled,
                ),
                choice(
                    t!("Tolerance pos vert").as_ref(),
                    "dim_tolerance_pos_vert",
                    tolerance_vertical_label(self.int(ov::DIMTOLJ, s.dimtolj)),
                    &["Bottom", "Middle", "Top"],
                    true,
                ),
                choice(
                    t!("Tolerance alignment").as_ref(),
                    "dim_tolerance_alignment",
                    tolerance_alignment_label(self.int(ov::DIMTALN, 0)),
                    &["Decimal Separator", "Operational Symbols"],
                    true,
                ),
                choice(
                    t!("Tolerance suppress leading zeros").as_ref(),
                    "dim_tolerance_suppress_leading_zeros",
                    yes(dimtzin & 4 != 0),
                    &["Yes", "No"],
                    tolerance_enabled,
                ),
                choice(
                    t!("Tolerance suppress trailing zeros").as_ref(),
                    "dim_tolerance_suppress_trailing_zeros",
                    yes(dimtzin & 8 != 0),
                    &["Yes", "No"],
                    tolerance_enabled,
                ),
                choice(
                    t!("Tolerance suppress zero feet").as_ref(),
                    "dim_tolerance_suppress_zero_feet",
                    yes(suppresses_zero_feet(dimtzin)),
                    &["Yes", "No"],
                    tolerance_enabled,
                ),
                choice(
                    t!("Tolerance suppress zero inches").as_ref(),
                    "dim_tolerance_suppress_zero_inches",
                    yes(suppresses_zero_inches(dimtzin)),
                    &["Yes", "No"],
                    tolerance_enabled,
                ),
                precision_choice(
                    t!("Alt tolerance precision").as_ref(),
                    "dim_alt_tolerance_precision",
                    self.int(ov::DIMALTTD, s.dimalttd),
                    alternate_tolerance_enabled,
                ),
                choice(
                    t!("Alt tolerance suppress leading zeros").as_ref(),
                    "dim_alt_tolerance_suppress_leading_zeros",
                    yes(dimalttz & 4 != 0),
                    &["Yes", "No"],
                    alternate_tolerance_enabled,
                ),
                choice(
                    t!("Alt tolerance suppress trailing zeros").as_ref(),
                    "dim_alt_tolerance_suppress_trailing_zeros",
                    yes(dimalttz & 8 != 0),
                    &["Yes", "No"],
                    alternate_tolerance_enabled,
                ),
                choice(
                    t!("Alt tolerance suppress zero feet").as_ref(),
                    "dim_alt_tolerance_suppress_zero_feet",
                    yes(suppresses_zero_feet(dimalttz)),
                    &["Yes", "No"],
                    alternate_tolerance_enabled,
                ),
                choice(
                    t!("Alt tolerance suppress zero inches").as_ref(),
                    "dim_alt_tolerance_suppress_zero_inches",
                    yes(suppresses_zero_inches(dimalttz)),
                    &["Yes", "No"],
                    alternate_tolerance_enabled,
                ),
            ],
        }
    }

    /// Fits the groups to a radius, diameter or jogged radius dimension.
    fn fit_radial(&self, sections: &mut [PropSection]) {
        if let Some(lines) = section_mut(sections, &t!("Lines & Arrows")) {
            self.fit_radial_lines(lines);
        }
        if let Some(primary_units) = section_mut(sections, &t!("Primary Units")) {
            primary_units.props.retain(|property| {
                !matches!(
                    property.field,
                    "dim_sub_units_suffix" | "dim_sub_units_scale"
                )
            });
        }
        if matches!(self.dimension, Dimension::LargeRadial(_)) {
            self.fit_large_radial(sections);
        }
    }

    fn fit_radial_lines(&self, lines: &mut PropSection) {
        const RADIUS_LINE_FIELDS: &[&str] = &[
            "dim_arrowhead_1",
            "dim_arrow_size",
            "dim_line_lineweight",
            "dim_ext_line_lineweight",
            "dim_line_2",
            "dim_line_color",
            "dim_linetype",
            "dim_ext_linetype_1",
            "dim_ext_line_1",
            "dim_ext_line_color",
            "dim_ext_line_ext",
            "dim_ext_line_offset",
        ];
        const DIAMETER_LINE_FIELDS: &[&str] = &[
            "dim_arrowhead_1",
            "dim_arrowhead_2",
            "dim_arrow_size",
            "dim_line_lineweight",
            "dim_ext_line_lineweight",
            "dim_line_1",
            "dim_line_2",
            "dim_line_color",
            "dim_linetype",
            "dim_ext_linetype_1",
            "dim_ext_line_1",
            "dim_ext_line_color",
            "dim_ext_line_ext",
            "dim_ext_line_offset",
        ];
        let dimcen = self.real(ov::DIMCEN, self.s.dimcen);
        let center_type = if dimcen > 1e-12 {
            "Mark"
        } else if dimcen < -1e-12 {
            "Line"
        } else {
            "None"
        };
        let retained = if matches!(self.dimension, Dimension::Diameter(_)) {
            DIAMETER_LINE_FIELDS
        } else {
            RADIUS_LINE_FIELDS
        };
        lines
            .props
            .retain(|property| retained.contains(&property.field));
        lines.props.push(choice(
            t!("Center mark").as_ref(),
            "dim_center_type",
            center_type,
            &["None", "Mark", "Line"],
            true,
        ));
        lines.props.push(number(
            t!("Center mark size").as_ref(),
            "dim_center_size",
            dimcen.abs(),
            center_type != "None",
        ));
        if let Dimension::LargeRadial(radial) = self.dimension {
            lines.props.push(edit(
                t!("Center location override X").as_ref(),
                "override_x",
                radial.override_center.x,
            ));
            lines.props.push(edit(
                t!("Center location override Y").as_ref(),
                "override_y",
                radial.override_center.y,
            ));
            lines.props.push(edit(
                t!("Jog location X").as_ref(),
                "jog_x",
                radial.jog_point.x,
            ));
            lines.props.push(edit(
                t!("Jog location Y").as_ref(),
                "jog_y",
                radial.jog_point.y,
            ));
            lines.props.push(edit_angle(
                t!("Jog angle").as_ref(),
                "jog_angle",
                radial.jog_angle.to_degrees(),
            ));
        }
        if matches!(self.dimension, Dimension::Radius(_) | Dimension::LargeRadial(_)) {
            if let Some(arrow) = lines
                .props
                .iter_mut()
                .find(|property| property.field == "dim_arrowhead_1")
            {
                arrow.label = t!("Arrow").into_owned();
                arrow.field = "dim_radial_arrow";
            }
            if let Some(dim_line) = lines
                .props
                .iter_mut()
                .find(|property| property.field == "dim_line_2")
            {
                dim_line.label = t!("Dim line").into_owned();
            }
        }
        if matches!(self.dimension, Dimension::LargeRadial(_)) {
            name_large_radial_lines(lines);
        }
    }

    fn fit_large_radial(&self, sections: &mut [PropSection]) {
        for (section_name, excluded) in [
            (t!("Text"), &["dim_text_pos_hor"][..]),
            (t!("Fit"), &["dim_line_inside"][..]),
            (
                t!("Alternate Units"),
                &["dim_alt_sub_units_scale", "dim_alt_sub_units_suffix"][..],
            ),
        ] {
            if let Some(section) = section_mut(sections, &section_name) {
                section
                    .props
                    .retain(|property| !excluded.contains(&property.field));
            }
        }
        for (section_name, fields) in [
            (
                t!("Text"),
                &["dim_text_outside_align", "dim_text_pos_vert"][..],
            ),
            (t!("Fit"), &["dim_fit", "dim_text_inside"][..]),
        ] {
            if let Some(section) = section_mut(sections, &section_name) {
                for property in &mut section.props {
                    if fields.contains(&property.field) {
                        if let PropValue::Choice { selected, .. } = &property.value {
                            property.value = PropValue::ReadOnly(selected.clone());
                        }
                    }
                }
            }
        }
        if let Some(fit) = section_mut(sections, &t!("Fit")) {
            const LARGE_RADIAL_FIT_ORDER: &[&str] = &[
                "dim_line_forced",
                "dim_scale_overall",
                "dim_fit",
                "dim_text_inside",
                "dim_text_movement",
            ];
            sort_rows(&mut fit.props, LARGE_RADIAL_FIT_ORDER);
        }
        if let Some(alternate_units) = section_mut(sections, &t!("Alternate Units")) {
            const LARGE_RADIAL_ALT_UNITS_ORDER: &[&str] = &[
                "dim_alt_enabled",
                "dim_alt_format",
                "dim_alt_precision",
                "dim_alt_roundoff",
                "dim_alt_scale_factor",
                "dim_alt_suppress_leading_zeros",
                "dim_alt_suppress_trailing_zeros",
                "dim_alt_suppress_zero_feet",
                "dim_alt_suppress_zero_inches",
                "dim_alt_prefix",
                "dim_alt_suffix",
            ];
            sort_rows(&mut alternate_units.props, LARGE_RADIAL_ALT_UNITS_ORDER);
        }
        if let Some(tolerances) = section_mut(sections, &t!("Tolerances")) {
            const LARGE_RADIAL_TOLERANCE_ORDER: &[&str] = &[
                "dim_alt_tolerance_suppress_zero_inches",
                "dim_tolerance_alignment",
                "dim_tolerance_display",
                "dim_tolerance_limit_lower",
                "dim_tolerance_limit_upper",
                "dim_tolerance_pos_vert",
                "dim_tolerance_precision",
                "dim_tolerance_suppress_leading_zeros",
                "dim_tolerance_suppress_trailing_zeros",
                "dim_tolerance_suppress_zero_feet",
                "dim_tolerance_suppress_zero_inches",
                "dim_tolerance_text_height",
                "dim_alt_tolerance_precision",
                "dim_alt_tolerance_suppress_leading_zeros",
                "dim_alt_tolerance_suppress_trailing_zeros",
                "dim_alt_tolerance_suppress_zero_feet",
            ];
            sort_rows(&mut tolerances.props, LARGE_RADIAL_TOLERANCE_ORDER);
        }
        if !self.dimension.base().text_user_positioned {
            let text_position =
                styled_dimension_text_position(self.dimension, self.s, 1.0, Some(self.document));
            show_text_position(sections, text_position);
        }
    }

    fn fit_arc(&self, sections: &mut [PropSection]) {
        if let Some(lines) = section_mut(sections, &t!("Lines & Arrows")) {
            let symbol = match self.int(ov::DIMARCSYM, self.s.dimarcsym) {
                1 => "Above dimension text",
                2 => "None",
                _ => "Preceding dimension text",
            };
            lines.props.insert(
                3,
                choice(
                    t!("Arc length symbol").as_ref(),
                    "dim_arc_symbol",
                    symbol,
                    &["Preceding dimension text", "Above dimension text", "None"],
                    true,
                ),
            );
        }
    }

    fn fit_angular(&self, sections: &mut Vec<PropSection>) {
        if let Some(text_section) = section_mut(sections, &t!("Text")) {
            text_section
                .props
                .retain(|property| property.field != "dim_fractional_type");
        }
        if let Some(primary_units) = section_mut(sections, &t!("Primary Units")) {
            primary_units.props = self.angular_unit_rows();
        }
        sections.retain(|section| section.title != t!("Alternate Units").as_ref());
        if let Some(tolerances) = section_mut(sections, &t!("Tolerances")) {
            tolerances.props.retain(|property| {
                !property.field.starts_with("dim_alt_tolerance_")
                    && !matches!(
                        property.field,
                        "dim_tolerance_suppress_zero_feet" | "dim_tolerance_suppress_zero_inches"
                    )
            });
            sort_rows(&mut tolerances.props, &[
                "dim_tolerance_alignment",
                "dim_tolerance_display",
                "dim_tolerance_limit_lower",
                "dim_tolerance_limit_upper",
                "dim_tolerance_pos_vert",
                "dim_tolerance_precision",
                "dim_tolerance_suppress_leading_zeros",
                "dim_tolerance_suppress_trailing_zeros",
                "dim_tolerance_text_height",
            ]);
        }
        // An arc has no dimension line extension.
        if let Some(lines) = section_mut(sections, &t!("Lines & Arrows")) {
            lines
                .props
                .retain(|property| property.field != "dim_line_ext");
        }
        if let Some(fit) = section_mut(sections, &t!("Fit")) {
            sort_rows(&mut fit.props, &[
                "dim_line_forced",
                "dim_line_inside",
                "dim_scale_overall",
                "dim_fit",
                "dim_text_inside",
                "dim_text_movement",
            ]);
        }
        if let Some(units) = section_mut(sections, &t!("Primary Units")) {
            sort_rows(&mut units.props, &[
                "dim_decimal_separator",
                "dim_prefix",
                "dim_suffix",
                "dim_angle_suppress_leading_zeros",
                "dim_angle_suppress_trailing_zeros",
                "dim_angle_precision",
                "dim_angle_units",
            ]);
        }
        // The measurement reads at the angular precision, and automatic text
        // reports where it is drawn rather than an unset point.
        if let Some(text_section) = section_mut(sections, &t!("Text")) {
            self.show_angular_text(text_section);
        }
    }

    fn angular_unit_rows(&self) -> Vec<Property> {
        let s = self.s;
        let (dim_prefix, dim_suffix) =
            split_measurement_template(&self.string(ov::DIMPOST, &s.dimpost));
        let angle_zero_suppression = self.int(ov::DIMAZIN, s.dimazin);
        let angle_unit = self.int(ov::DIMAUNIT, s.dimaunit);
        vec![
            text(
                t!("Decimal separator").as_ref(),
                "dim_decimal_separator",
                self.decimal_separator(),
                true,
            ),
            text(t!("Prefix").as_ref(), "dim_prefix", dim_prefix, true),
            text(t!("Suffix").as_ref(), "dim_suffix", dim_suffix, true),
            choice(
                t!("Angle format").as_ref(),
                "dim_angle_units",
                angular_unit_label(angle_unit),
                &[
                    "Decimal degrees",
                    "Degrees/minutes/seconds",
                    "Gradians",
                    "Radians",
                ],
                true,
            ),
            choice(
                t!("Suppress leading zeros").as_ref(),
                "dim_angle_suppress_leading_zeros",
                yes(angle_zero_suppression & 1 != 0),
                &["Yes", "No"],
                true,
            ),
            choice(
                t!("Suppress trailing zeros").as_ref(),
                "dim_angle_suppress_trailing_zeros",
                yes(angle_zero_suppression & 2 != 0),
                &["Yes", "No"],
                true,
            ),
            property(
                t!("Precision").as_ref(),
                "dim_angle_precision",
                PropValue::Choice {
                    selected: self.int(ov::DIMADEC, s.dimadec).to_string(),
                    options: (-1..=8).map(|value| value.to_string()).collect(),
                },
            ),
        ]
    }

    fn show_angular_text(&self, text_section: &mut PropSection) {
        let (dimension, s, document) = (self.dimension, self.s, self.document);
        let automatic = stored_text_point(dimension)
            .is_none()
            .then(|| styled_dimension_text_position(dimension, s, 1.0, Some(document)));
        for property in &mut text_section.props {
            match property.field {
                "measurement" => {
                    // The row shows the number at the angular precision,
                    // without the text's degree sign.
                    let value = format_angular_value(
                        displayed_measurement(dimension, Some(s)),
                        Some(s),
                    );
                    property.value =
                        PropValue::ReadOnly(value.trim_end_matches('°').to_string());
                }
                "text_x" => {
                    if let Some(position) = automatic {
                        property.value = PropValue::EditText(format!("{:.4}", position.x));
                    }
                }
                "text_y" => {
                    if let Some(position) = automatic {
                        property.value = PropValue::EditText(format!("{:.4}", position.y));
                    }
                }
                _ => {}
            }
        }
    }

    fn fit_ordinate(&self, sections: &mut [PropSection]) {
        let s = self.s;
        for section in sections.iter_mut() {
            section
                .props
                .retain(|property| match section.title.as_str() {
                    title if title == t!("Lines & Arrows").as_ref() => matches!(
                        property.field,
                        "dim_arrow_size"
                            | "dim_ext_line_lineweight"
                            | "dim_ext_linetype_1"
                            | "dim_ext_line_1"
                            | "dim_ext_line_fixed"
                            | "dim_ext_line_fixed_length"
                            | "dim_ext_line_color"
                            | "dim_ext_line_offset"
                    ),
                    title if title == t!("Text").as_ref() => !matches!(
                        property.field,
                        "dim_text_outside_align" | "dim_text_pos_hor" | "dim_text_inside_align"
                    ),
                    title if title == t!("Fit").as_ref() => {
                        matches!(property.field, "dim_text_movement" | "dim_scale_overall")
                    }
                    _ => true,
                });
        }
        let dim_scale = if s.dimscale > 1e-6 { s.dimscale } else { 1.0 };
        let text_position = dimension_text_pos_f64(
            self.dimension,
            Some(s),
            self.real(ov::DIMTXT, s.dimtxt) * dim_scale,
            dim_scale,
            Some(self.document),
        );
        show_text_position(sections, text_position);
    }
}

/// The names and the order of a jogged radius dimension's line rows.
fn name_large_radial_lines(lines: &mut PropSection) {
    for property in &mut lines.props {
        property.label = match property.field {
            "dim_ext_line_1" => t!("Ext line").into_owned(),
            "dim_ext_line_lineweight" => t!("Ext line weight").into_owned(),
            "dim_ext_linetype_1" => t!("Ext line type").into_owned(),
            _ => property.label.clone(),
        };
    }
    const LARGE_RADIAL_ORDER: &[&str] = &[
        "dim_radial_arrow",
        "dim_arrow_size",
        "dim_center_type",
        "dim_center_size",
        "dim_line_lineweight",
        "dim_line_2",
        "dim_linetype",
        "dim_line_color",
        "override_x",
        "override_y",
        "jog_x",
        "jog_y",
        "dim_ext_line_1",
        "jog_angle",
        "dim_ext_line_lineweight",
        "dim_ext_linetype_1",
        "dim_ext_line_ext",
        "dim_ext_line_color",
        "dim_ext_line_offset",
    ];
    sort_rows(&mut lines.props, LARGE_RADIAL_ORDER);
}

pub fn dimension_style_scale(style: &DimStyle, fallback: f64) -> f64 {
    if style.dimscale > 1.0e-6 {
        style.dimscale
    } else {
        fallback
    }
}

pub fn styled_dimension_text_position(
    dimension: &Dimension,
    style: &DimStyle,
    fallback_scale: f64,
    document: Option<&Document>,
) -> Vector3 {
    let scale = dimension_style_scale(style, fallback_scale);
    dimension_text_pos_f64(
        dimension,
        Some(style),
        style.dimtxt * scale,
        scale,
        document,
    )
}

pub fn materialize_large_radial_text_position(
    document: &mut Document,
    handle: Handle,
    value: &str,
) {
    if parse_prop(value, PropKind::Length).is_none() {
        return;
    }
    let Some(EntityType::Dimension(dimension)) = document.get_entity(handle) else {
        return;
    };
    if !matches!(&**dimension, Dimension::LargeRadial(_)) || dimension.base().text_user_positioned {
        return;
    }
    let source = dimension_source_style(document, dimension);
    let position = source
        .map(|style| resolved_dimension_style(style, dimension, document))
        .map(|style| styled_dimension_text_position(dimension, &style, 1.0, Some(&*document)))
        .unwrap_or_else(|| dimension_text_pos_f64(dimension, None, 2.5, 1.0, None));
    if let Some(Dimension::LargeRadial(radial)) =
        document.get_entity_mut(handle).and_then(as_dimension_mut)
    {
        radial.base.text_middle_point = position;
    }
}

pub fn property(label: &str, field: &'static str, value: PropValue) -> Property {
    Property {
        label: label.to_string(),
        field,
        value,
    }
}

pub fn split_measurement_template(value: &str) -> (String, String) {
    value
        .split_once("<>")
        .map(|(prefix, suffix)| (prefix.to_string(), suffix.to_string()))
        .unwrap_or_else(|| (String::new(), value.to_string()))
}

pub fn fraction_type_label(value: i16) -> &'static str {
    match value {
        1 => "Diagonal",
        2 => "Not stacked",
        _ => "Horizontal",
    }
}

pub fn suppresses_zero_feet(value: i16) -> bool {
    matches!(value & 3, 0 | 3)
}

pub fn suppresses_zero_inches(value: i16) -> bool {
    matches!(value & 3, 0 | 2)
}

pub fn text_horizontal_label(value: i16) -> &'static str {
    match value {
        1 => "At extension line 1",
        2 => "At extension line 2",
        3 => "Over extension line 1",
        4 => "Over extension line 2",
        _ => "Centered",
    }
}

pub fn text_vertical_label(value: i16) -> &'static str {
    match value {
        1 => "Above",
        2 => "Outside",
        3 => "JIS",
        4 => "Below",
        _ => "Centered",
    }
}

pub fn fit_label(value: i16) -> &'static str {
    match value {
        1 => "Arrows",
        2 => "Text",
        3 => "Best fit",
        _ => "Both text and arrows",
    }
}

pub fn text_movement_label(value: i16) -> &'static str {
    match value {
        1 => "Move text, add leader",
        2 => "Move text, no leader",
        _ => "Keep dim line with text",
    }
}

pub fn alternate_unit_label(value: i16) -> &'static str {
    match value {
        1 => "Scientific",
        3 => "Engineering",
        4 => "Architectural stacked",
        5 => "Fractional stacked",
        6 => "Architectural",
        7 => "Fractional",
        8 => "Desktop",
        _ => "Decimal",
    }
}

pub fn angular_unit_label(value: i16) -> &'static str {
    match value {
        1 => "Degrees/minutes/seconds",
        2 => "Gradians",
        3 => "Radians",
        _ => "Decimal degrees",
    }
}

pub fn tolerance_vertical_label(value: i16) -> &'static str {
    match value {
        0 => "Bottom",
        2 => "Top",
        _ => "Middle",
    }
}

pub fn precision_label(value: i16) -> String {
    let decimals = value.clamp(0, 8) as usize;
    if decimals == 0 {
        "0".to_string()
    } else {
        format!("0.{}", "0".repeat(decimals))
    }
}

pub fn tolerance_alignment_label(value: i16) -> &'static str {
    if value == 0 {
        "Decimal Separator"
    } else {
        "Operational Symbols"
    }
}

pub fn choice_value(
    selected: &str,
    options: &[&str],
) -> crate::entities::object::PropValue {
    crate::entities::object::PropValue::Choice {
        selected: selected.to_string(),
        options: options.iter().map(|value| (*value).to_string()).collect(),
    }
}

/// The arrowhead picker's name for `handle`; `fallback` names a block the
/// drawing does not hold.
pub fn block_name(document: &Document, handle: document::Handle, fallback: &str) -> String {
    if !handle.is_null() && !document.block_records.iter().any(|b| b.handle == handle) {
        return crate::entities::arrowheads::label_for_block(fallback);
    }
    crate::entities::arrowheads::label(document, handle)
}

pub fn linetype_name(document: &Document, handle: document::Handle) -> String {
    document
        .line_types
        .iter()
        .find(|line_type| line_type.handle == handle)
        .map(|line_type| line_type.name.clone())
        .unwrap_or_else(|| "ByBlock".to_string())
}

pub fn linear_unit_label(value: i16) -> &'static str {
    match value {
        1 => "Scientific",
        3 => "Engineering",
        4 => "Architectural",
        5 => "Fractional",
        6 => "Desktop",
        _ => "Decimal",
    }
}
