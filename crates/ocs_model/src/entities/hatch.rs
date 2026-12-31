mod placement;
pub use placement::place_hatch;

use crate::t;
use document::entities::{BoundaryEdge, Hatch};
use glam::Vec3;
use ocs_geom::geom2d::{
    Arc as KernelArc, Curve as KernelCurve, Ellipse as KernelEllipse,
    EllipseArc as KernelEllipseArc, Line as KernelLine, NurbsCurve as KernelNurbs,
    Parameterization, Polyline as KernelPolyline, PolylineVertex as KernelVertex,
};

use crate::entities::common::{
    center_grip, circle_grip, edit_angle_prop as edit_angle, edit_factor_prop as edit_factor,
    edit_prop as edit, parse_prop, ro_prop as ro, PropKind,
};
use crate::entities::traits::{FallbackTess, Grippable, PropertyEditable, Transformable};
use crate::entities::transform::EntityTransform;
use crate::display::tess_util::FallbackGeometry;
use crate::entities::object::{GripApply, GripDef, PropSection, PropValue, Property};
use crate::display::wire_model::SnapHint;

/// The area enclosed by the hatch boundary paths.
pub fn boundary_area(h: &Hatch) -> f64 {
    h.area().unwrap_or(0.0)
}

/// A hatch boundary edge as a kernel curve in the hatch OCS.
pub fn edge_curve(edge: &BoundaryEdge) -> Option<KernelCurve> {
    Some(match edge {
        BoundaryEdge::Line(l) => KernelCurve::Line(KernelLine {
            start: [l.start.x, l.start.y],
            end: [l.end.x, l.end.y],
        }),
        BoundaryEdge::CircularArc(a) => {
            let (start, end) = if a.counter_clockwise {
                (a.start_angle, a.end_angle)
            } else {
                (
                    std::f64::consts::TAU - a.end_angle,
                    std::f64::consts::TAU - a.start_angle,
                )
            };
            KernelCurve::Arc(KernelArc {
                centre: [a.center.x, a.center.y],
                radius: a.radius,
                start_angle: start,
                end_angle: end,
            })
        }
        BoundaryEdge::EllipticArc(e) => {
            let major = (e.major_axis_endpoint.x, e.major_axis_endpoint.y);
            let radius = major.0.hypot(major.1);
            if radius < 1e-12 {
                return None;
            }
            let (start, end) = if e.counter_clockwise {
                (e.start_angle, e.end_angle)
            } else {
                (
                    std::f64::consts::TAU - e.end_angle,
                    std::f64::consts::TAU - e.start_angle,
                )
            };
            KernelCurve::Ellipse(KernelEllipseArc {
                ellipse: KernelEllipse {
                    centre: [e.center.x, e.center.y],
                    major_radius: radius,
                    minor_radius: radius * e.minor_axis_ratio,
                    major_axis: [major.0 / radius, major.1 / radius],
                },
                start_parameter: start,
                end_parameter: end,
            })
        }
        BoundaryEdge::Polyline(poly) => {
            let vertices: Vec<KernelVertex> = poly
                .vertices
                .iter()
                .map(|v| KernelVertex {
                    position: [v.x, v.y],
                    // A boundary polyline stores its bulge in the vertex's
                    // third component.
                    bulge: v.z,
                })
                .collect();
            if vertices.len() < 2 {
                return None;
            }
            KernelCurve::Polyline(KernelPolyline {
                vertices,
                closed: poly.is_closed,
            })
        }
        BoundaryEdge::Spline(s) => {
            let control: Vec<[f64; 2]> = s.control_points.iter().map(|p| [p.x, p.y]).collect();
            // A boundary spline's control points carry their weight in the
            // third component; for a polynomial one it is unset and the
            // kernel's own default of all-ones applies.
            let weights = s
                .rational
                .then(|| s.control_points.iter().map(|p| p.z).collect::<Vec<f64>>());
            let curve =
                KernelNurbs::new(s.degree.max(1) as usize, control, s.knots.clone(), weights)
                    .or_else(|| {
                        // A fit-point boundary spline, interpolated the same way a
                        // SPLINE entity's is.
                        let fit: Vec<[f64; 2]> = s.fit_points.iter().map(|p| [p.x, p.y]).collect();
                        KernelNurbs::interpolate(&fit, None, None, Parameterization::Chord)
                    })?;
            KernelCurve::Nurbs(curve)
        }
    })
}

/// Mean of every boundary edge point (OCS) — the centroid used to place the
/// pattern-origin grip on the hatch body. `None` when there are no boundary
/// points.
fn boundary_centroid(h: &Hatch) -> Option<(f64, f64)> {
    let mut sx = 0.0;
    let mut sy = 0.0;
    let mut n = 0.0;
    let mut add = |x: f64, y: f64| {
        sx += x;
        sy += y;
        n += 1.0;
    };
    for path in &h.paths {
        for edge in &path.edges {
            match edge {
                BoundaryEdge::Polyline(p) => {
                    for v in &p.vertices {
                        add(v.x, v.y);
                    }
                }
                BoundaryEdge::Line(l) => {
                    add(l.start.x, l.start.y);
                    add(l.end.x, l.end.y);
                }
                BoundaryEdge::CircularArc(a) => add(a.center.x, a.center.y),
                BoundaryEdge::EllipticArc(e) => add(e.center.x, e.center.y),
                BoundaryEdge::Spline(s) => {
                    if !s.fit_points.is_empty() {
                        for p in &s.fit_points {
                            add(p.x, p.y);
                        }
                    } else {
                        for p in &s.control_points {
                            add(p.x, p.y);
                        }
                    }
                }
            }
        }
    }
    (n > 0.0).then(|| (sx / n, sy / n))
}

/// Scale a catalog pattern about its intrinsic coordinate origin.
/// Pattern lines loaded from DXF/DWG are rendered prebaked, so their metadata
/// scale is not applied again by the renderer.
pub fn scale_pattern_geometry(pattern: &mut document::entities::HatchPattern, factor: f64) {
    let (origin_x, origin_y) = (0.0, 0.0);
    for line in pattern.lines.iter_mut() {
        line.base_point.x = origin_x + (line.base_point.x - origin_x) * factor;
        line.base_point.y = origin_y + (line.base_point.y - origin_y) * factor;
        line.offset.x *= factor;
        line.offset.y *= factor;
        for dash in line.dash_lengths.iter_mut() {
            *dash *= factor;
        }
    }
}

/// Rotate a catalog pattern about its intrinsic coordinate origin.
/// This keeps the line angle, base point and world-space offset in sync.
pub fn rotate_pattern_geometry(pattern: &mut document::entities::HatchPattern, angle: f64) {
    let (sin, cos) = angle.sin_cos();
    let (origin_x, origin_y) = (0.0, 0.0);
    for line in pattern.lines.iter_mut() {
        line.angle += angle;
        let (x, y) = (line.base_point.x - origin_x, line.base_point.y - origin_y);
        line.base_point.x = origin_x + x * cos - y * sin;
        line.base_point.y = origin_y + x * sin + y * cos;
        let (x, y) = (line.offset.x, line.offset.y);
        line.offset.x = x * cos - y * sin;
        line.offset.y = x * sin + y * cos;
    }
}

/// Move every stored line by the same amount, preserving the pattern phase.
pub fn translate_pattern_geometry(
    pattern: &mut document::entities::HatchPattern,
    dx: f64,
    dy: f64,
) {
    for line in pattern.lines.iter_mut() {
        line.base_point.x += dx;
        line.base_point.y += dy;
    }
}

/// Read the hatch background colour from its `HATCHBACKGROUNDCOLOR` extended
/// data (group 1071, packed true colour: high byte = colour method, low three =
/// RGB). `None` when unset or not a true-colour value.
pub fn background_color(h: &Hatch) -> Option<document::types::Color> {
    let rec = h.common.extended_data.get_record("HATCHBACKGROUNDCOLOR")?;
    let raw = rec.values.iter().find_map(|v| match v {
        document::xdata::XDataValue::Integer32(n) => Some(*n as u32),
        _ => None,
    })?;
    match (raw >> 24) & 0xFF {
        // Colour-method byte: C0 = ByLayer, C1 = ByBlock, C2 = true colour,
        // C3 = ACI index.
        0xC0 => Some(document::types::Color::ByLayer),
        0xC1 => Some(document::types::Color::ByBlock),
        0xC2 => Some(document::types::Color::Rgb {
            r: ((raw >> 16) & 0xFF) as u8,
            g: ((raw >> 8) & 0xFF) as u8,
            b: (raw & 0xFF) as u8,
        }),
        0xC3 => Some(document::types::Color::Index((raw & 0xFF) as u8)),
        _ => None,
    }
}

/// Pack an RGB colour into a `HATCHBACKGROUNDCOLOR` group-1071 true-colour word.
pub fn pack_background_color(c: &document::types::Color) -> i32 {
    use document::types::Color;
    (match c {
        Color::ByLayer => 0xC0000000u32,
        Color::ByBlock => 0xC1000000u32,
        Color::Index(i) => 0xC3000000u32 | (*i as u32),
        _ => {
            let (r, g, b) = c.rgb().unwrap_or((255, 255, 255));
            0xC2000000u32 | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
        }
    }) as i32
}

/// Replace (or insert) the hatch's `HATCHBACKGROUNDCOLOR` extended-data record,
/// preserving every other application's records.
pub fn set_background_color(h: &mut Hatch, c: &document::types::Color) {
    use document::xdata::{ExtendedDataRecord, XDataValue};
    const APP: &str = "HATCHBACKGROUNDCOLOR";
    let kept: Vec<ExtendedDataRecord> = h
        .common
        .extended_data
        .records()
        .iter()
        .filter(|r| r.application_name != APP)
        .cloned()
        .collect();
    h.common.extended_data.clear();
    for r in kept {
        h.common.extended_data.add_record(r);
    }
    let mut rec = ExtendedDataRecord::new(APP);
    rec.add_value(XDataValue::Integer32(pack_background_color(c)));
    h.common.extended_data.add_record(rec);
}

/// Remove the hatch's `HATCHBACKGROUNDCOLOR` extended-data record (background
/// off), preserving every other application's records.
pub fn clear_background_color(h: &mut Hatch) {
    use document::xdata::ExtendedDataRecord;
    const APP: &str = "HATCHBACKGROUNDCOLOR";
    let kept: Vec<ExtendedDataRecord> = h
        .common
        .extended_data
        .records()
        .iter()
        .filter(|r| r.application_name != APP)
        .cloned()
        .collect();
    h.common.extended_data.clear();
    for r in kept {
        h.common.extended_data.add_record(r);
    }
}

fn associative_property(h: &Hatch) -> Property {
    if h.paths.iter().any(|path| !path.boundary_handles.is_empty()) {
        Property {
            label: t!("Associative").into_owned(),
            field: "associative",
            value: PropValue::BoolToggle {
                field: "associative",
                value: h.is_associative,
            },
        }
    } else {
        ro(
            t!("Associative").as_ref(),
            "associative",
            if h.is_associative {
                t!("Yes").into_owned()
            } else {
                t!("No").into_owned()
            },
        )
    }
}

fn properties(h: &Hatch) -> Vec<PropSection> {
    let pattern_type = match h.pattern_type {
        document::entities::HatchPatternType::Predefined => "Predefined",
        document::entities::HatchPatternType::UserDefined => "User Defined",
        document::entities::HatchPatternType::Custom => "Custom",
    };
    let style = match h.style {
        document::entities::HatchStyleType::Normal => "Normal",
        document::entities::HatchStyleType::Outer => "Outer",
        document::entities::HatchStyleType::Ignore => "Ignore",
    };
    let area = boundary_area(h);
    let g = &h.gradient_color;
    let default_col = document::types::Color::Index(7);
    let grad_c1 = g.colors.first().map(|e| e.color).unwrap_or(default_col);
    let grad_c2 = g.colors.get(1).map(|e| e.color).unwrap_or(default_col);

    if g.enabled {
        // ── Gradient fill ──────────────────────────────────────────────────
        let grad_type = if g.is_single_color {
            "One color"
        } else {
            "Two color"
        };
        let (kind, inverted) = crate::display::hatch_model::GradientKind::from_name(&g.name);
        let mut pattern_props = vec![
            ro(
                t!("Type").as_ref(),
                "fill_kind",
                t!("Gradient").into_owned(),
            ),
            Property {
                label: t!("Color mode").into_owned(),
                field: "fill_type",
                value: PropValue::Choice {
                    selected: grad_type.to_string(),
                    options: vec!["One color".into(), "Two color".into()],
                },
            },
            Property {
                label: t!("Gradient type").into_owned(),
                field: "gradient_type",
                value: PropValue::Choice {
                    selected: kind.choice_label(inverted).to_string(),
                    options: crate::display::hatch_model::GradientKind::CHOICES
                        .iter()
                        .map(|(kind, inverted)| kind.choice_label(*inverted).to_string())
                        .collect(),
                },
            },
            Property {
                label: t!("Color 1").into_owned(),
                field: "gradient_color_1",
                value: PropValue::ColorChoice(grad_c1),
            },
        ];
        if g.is_single_color {
            pattern_props.push(crate::entities::common::edit_factor_prop(
                t!("Tint/Shade").as_ref(),
                "gradient_tint",
                g.color_tint.clamp(0.0, 1.0),
            ));
        } else {
            pattern_props.push(Property {
                label: t!("Color 2").into_owned(),
                field: "gradient_color_2",
                value: PropValue::ColorChoice(grad_c2),
            });
        }
        pattern_props.push(edit_angle(
            t!("Angle").as_ref(),
            "pattern_angle",
            g.angle.to_degrees(),
        ));
        pattern_props.push(Property {
            label: t!("Centered").into_owned(),
            field: "gradient_centered",
            value: PropValue::BoolToggle {
                field: "gradient_centered",
                value: g.shift < 0.5,
            },
        });

        return vec![
            PropSection {
                title: t!("Pattern").into_owned(),
                props: pattern_props,
            },
            PropSection {
                title: t!("Geometry").into_owned(),
                props: vec![
                    edit(t!("Elevation").as_ref(), "elevation", h.elevation),
                    ro(
                        t!("Area").as_ref(),
                        "area",
                        crate::entities::common::format_area(area),
                    ),
                    ro(
                        t!("Cumulative area").as_ref(),
                        "cumulative_area",
                        crate::entities::common::format_area(area),
                    ),
                ],
            },
            PropSection {
                title: t!("Misc").into_owned(),
                props: vec![
                    associative_property(h),
                    ro(t!("Annotative").as_ref(), "annotative", String::new()),
                    Property {
                        label: t!("Island detection style").into_owned(),
                        field: "style",
                        value: PropValue::Choice {
                            selected: style.to_string(),
                            options: vec!["Normal".into(), "Outer".into(), "Ignore".into()],
                        },
                    },
                ],
            },
        ];
    }

    // ── Hatch (pattern / solid) ────────────────────────────────────────────
    // Show only controls used by the selected fill type.
    // A solid fill is the predefined _SOLID pattern and lists its rows as a
    // pattern does (measured): angle, scale and origin live, spacing, ISO
    // pen width and double greyed.
    let type_row = Property {
        label: t!("Type").into_owned(),
        field: "pattern_type_label",
        value: PropValue::Choice {
            selected: pattern_type.to_string(),
            options: vec!["Predefined".into(), "User Defined".into(), "Custom".into()],
        },
    };
    // A user-defined pattern's name is fixed (measured: greyed `_U`).
    let user_defined = matches!(h.pattern_type, document::entities::HatchPatternType::UserDefined);
    let pattern_name_row = if user_defined {
        ro(t!("Pattern name").as_ref(), "pattern_name", h.pattern.name.clone())
    } else {
        Property {
            label: t!("Pattern name").into_owned(),
            field: "pattern_name",
            value: PropValue::HatchPatternChoice(h.pattern.name.clone()),
        }
    };
    let associative_row = associative_property(h);
    let double_row = Property {
        label: t!("Double").into_owned(),
        field: "double",
        value: PropValue::Choice {
            selected: if h.is_double { t!("Yes") } else { t!("No") }.into_owned(),
            options: vec![t!("Yes").into_owned(), t!("No").into_owned()],
        },
    };
    let island_row = Property {
        label: t!("Island detection style").into_owned(),
        field: "style",
        value: PropValue::Choice {
            selected: style.to_string(),
            options: vec!["Normal".into(), "Outer".into(), "Ignore".into()],
        },
    };
    let spacing_row = edit(t!("Spacing").as_ref(), "spacing", h.pattern_scale);

    let mut pattern_props = vec![type_row, pattern_name_row];
    pattern_props.push(ro(t!("Annotative").as_ref(), "annotative", String::new()));
    if h.is_solid {
        pattern_props.push(edit_angle(
            t!("Angle").as_ref(),
            "pattern_angle",
            h.pattern_angle.to_degrees(),
        ));
        pattern_props.push(edit_factor(
            t!("Scale").as_ref(),
            "pattern_scale",
            h.pattern_scale,
        ));
        pattern_props.push(edit(t!("Origin X").as_ref(), "origin_x", 0.0));
        pattern_props.push(edit(t!("Origin Y").as_ref(), "origin_y", 0.0));
        pattern_props.push(ro(
            t!("Spacing").as_ref(),
            "spacing",
            crate::entities::common::format_length(h.pattern_scale),
        ));
        pattern_props.push(ro(
            t!("ISO pen width").as_ref(),
            "iso_pen_width",
            format!("{:.2} mm", h.pattern_scale),
        ));
        pattern_props.push(ro(
            t!("Double").as_ref(),
            "double",
            if h.is_double { t!("Yes") } else { t!("No") }.into_owned(),
        ));
    } else {
        pattern_props.push(edit_angle(
            t!("Angle").as_ref(),
            "pattern_angle",
            h.pattern_angle.to_degrees(),
        ));
        if matches!(
            h.pattern_type,
            document::entities::HatchPatternType::UserDefined
        ) {
            // Measured order: the scale (the spacing, greyed) and origin
            // sit between angle and spacing.
            pattern_props.push(ro(
                t!("Scale").as_ref(),
                "pattern_scale",
                crate::entities::common::format_decimal(h.pattern_scale),
            ));
            pattern_props.push(edit(t!("Origin X").as_ref(), "origin_x", 0.0));
            pattern_props.push(edit(t!("Origin Y").as_ref(), "origin_y", 0.0));
            pattern_props.push(spacing_row);
            pattern_props.push(double_row);
        } else {
            // A predefined or custom pattern lists spacing, pen width and
            // double greyed after its origin (measured); an ISO pattern's
            // pen width stays editable.
            pattern_props.push(edit_factor(
                t!("Scale").as_ref(),
                "pattern_scale",
                h.pattern_scale,
            ));
            // Origin edits are relative offsets.
            pattern_props.push(edit(t!("Origin X").as_ref(), "origin_x", 0.0));
            pattern_props.push(edit(t!("Origin Y").as_ref(), "origin_y", 0.0));
            pattern_props.push(ro(
                t!("Spacing").as_ref(),
                "spacing",
                crate::entities::common::format_length(h.pattern_scale),
            ));
            if h.pattern.name.to_ascii_uppercase().starts_with("ISO") {
                pattern_props.push(edit(
                    t!("ISO pen width").as_ref(),
                    "iso_pen_width",
                    h.pattern_scale,
                ));
            } else {
                pattern_props.push(ro(
                    t!("ISO pen width").as_ref(),
                    "iso_pen_width",
                    format!("{:.2} mm", h.pattern_scale),
                ));
            }
            pattern_props.push(ro(
                t!("Double").as_ref(),
                "double",
                if h.is_double { t!("Yes") } else { t!("No") }.into_owned(),
            ));
        }
    }
    pattern_props.push(associative_row);
    pattern_props.push(island_row);
    // A solid fill has no background colour row; a pattern lists its
    // background colour, None while it has none.
    if !h.is_solid {
        pattern_props.push(Property {
            label: t!("Background color").into_owned(),
            field: "background_color",
            value: PropValue::ColorChoice(background_color(h).unwrap_or(document::types::Color::None)),
        });
    }

    let sections = vec![
        PropSection {
            title: t!("Pattern").into_owned(),
            props: pattern_props,
        },
        PropSection {
            title: t!("Geometry").into_owned(),
            props: vec![
                edit(t!("Elevation").as_ref(), "elevation", h.elevation),
                ro(
                    t!("Area").as_ref(),
                    "area",
                    crate::entities::common::format_area(area),
                ),
                ro(
                    t!("Cumulative area").as_ref(),
                    "cumulative_area",
                    crate::entities::common::format_area(area),
                ),
            ],
        },
    ];
    sections
}

/// Store the second colour of a one-colour gradient, made from its first
/// colour and its tint. A gradient is drawn with its stored colours, here and
/// in other programs, so an edit of the first colour or the tint has to reach
/// them. A two-colour gradient stays as it is.
pub fn store_tinted_color(gradient: &mut document::entities::hatch::HatchGradientPattern) {
    if !gradient.is_single_color {
        return;
    }
    let Some(first) = gradient.colors.first().map(|entry| entry.color) else {
        return;
    };
    // A first colour without a value of its own (ByLayer) goes in the second
    // place too: that has no value either, so the fill takes the tint.
    let color = first.rgb().map_or(first, |(r, g, b)| {
        let base = [r, g, b, 255].map(|channel| f32::from(channel) / 255.0);
        let tint = gradient.color_tint as f32;
        let [r, g, b, _] = crate::display::hatch_model::gradient_tint_color(base, tint)
            .map(|channel| (channel * 255.0).round() as u8);
        document::types::Color::Rgb { r, g, b }
    });
    gradient.colors.truncate(1);
    gradient
        .colors
        .push(document::entities::hatch::GradientColorEntry {
            value: 1.0,
            color,
            ..Default::default()
        });
}

fn apply_geom_prop(h: &mut Hatch, field: &str, value: &str) {
    use document::entities::{HatchPatternType, HatchStyleType};
    // Non-numeric fields (bool toggles / enum choices) — handled before the
    // f64 parse below, which would otherwise reject their string values.
    match field {
        // Background on/off (#415): off removes the HATCHBACKGROUNDCOLOR
        // record entirely (no background), on seeds a white one for the
        // colour picker to change.
        "bg_enabled" => {
            if background_color(h).is_some() {
                clear_background_color(h);
            } else {
                set_background_color(h, &document::types::Color::ByLayer);
            }
            return;
        }
        "double" => {
            h.is_double = if value == "toggle" {
                !h.is_double
            } else {
                value == "true" || value == t!("Yes").as_ref() || value.eq_ignore_ascii_case("yes")
            };
            return;
        }
        "associative" => {
            let requested = if value == "toggle" {
                !h.is_associative
            } else {
                value == "true"
            };
            // An associative flag without source handles is inert and cannot
            // update from boundary edits. Only enable it when a real
            // relationship is available; disabling retains the handles so the
            // user can turn it back on later.
            if !requested || h.paths.iter().any(|path| !path.boundary_handles.is_empty()) {
                h.is_associative = requested;
            }
            return;
        }
        "pattern_type_label" => {
            let requested = match value {
                "Predefined" => HatchPatternType::Predefined,
                "User Defined" => HatchPatternType::UserDefined,
                "Custom" => HatchPatternType::Custom,
                _ => h.pattern_type,
            };
            if requested != h.pattern_type {
                let old_origin = h.pattern_origin();
                h.pattern_type = requested;
                h.is_solid = false;
                match requested {
                    HatchPatternType::UserDefined => {
                        // Rebuild user-defined geometry from its parameters.
                        h.pattern = document::entities::HatchPattern::new("_USER");
                    }
                    HatchPatternType::Predefined => {
                        if let Some(entry) = crate::display::hatch_patterns::find("ANSI31") {
                            let mut pattern =
                                crate::display::hatch_patterns::build_dxf_pattern(entry);
                            scale_pattern_geometry(&mut pattern, h.pattern_scale);
                            rotate_pattern_geometry(&mut pattern, h.pattern_angle);
                            translate_pattern_geometry(&mut pattern, old_origin.x, old_origin.y);
                            h.pattern = pattern;
                        }
                    }
                    HatchPatternType::Custom => {}
                }
            }
            return;
        }
        "style" => {
            h.style = match value {
                "Normal" => HatchStyleType::Normal,
                "Outer" => HatchStyleType::Outer,
                "Ignore" => HatchStyleType::Ignore,
                _ => h.style,
            };
            return;
        }
        "fill_type" => {
            let one_color = value == "One color";
            if one_color && !h.gradient_color.is_single_color {
                h.gradient_color.color_tint = 1.0;
                h.gradient_color.is_single_color = true;
                store_tinted_color(&mut h.gradient_color);
            }
            h.gradient_color.is_single_color = one_color;
            return;
        }
        "gradient_type" => {
            use crate::display::hatch_model::GradientKind;
            if let Some((kind, invert)) = GradientKind::from_choice_label(value) {
                h.gradient_color.name = kind.dxf_name(invert).to_string();
            }
            return;
        }
        "gradient_centered" => {
            let centered = if value == "toggle" {
                h.gradient_color.shift >= 0.5
            } else {
                value == "true"
            };
            h.gradient_color.shift = if centered { 0.0 } else { 1.0 };
            return;
        }
        _ => {}
    }
    // The ISO pen width row shows a pen size such as `0.50 mm`, not a
    // length in the drawing's unit.
    let (value, kind) = match field {
        "pattern_angle" => (value, PropKind::Angle),
        "gradient_tint" | "pattern_scale" => (value, PropKind::Factor),
        "iso_pen_width" => (value.trim().trim_end_matches("mm").trim(), PropKind::Factor),
        _ => (value, PropKind::Length),
    };
    let Some(v) = parse_prop(value, kind) else {
        return;
    };
    match field {
        "pattern_angle" if h.gradient_color.enabled => {
            h.gradient_color.angle = v.to_radians();
            h.pattern_angle = v.to_radians();
        }
        "gradient_tint" if h.gradient_color.enabled => {
            h.gradient_color.color_tint = v.clamp(0.0, 1.0);
            store_tinted_color(&mut h.gradient_color);
        }
        "pattern_angle" => {
            let angle = v.to_radians();
            let delta = angle - h.pattern_angle;
            h.rotate_pattern_about_origin(delta);
            h.pattern_angle = angle;
        }
        // The stored pattern lines are the FINAL rendered geometry (offsets,
        // base points and dashes in world units — see the prebaked path in
        // hatch_model_from_dxf), so changing the scale must rescale them by
        // the ratio or the edit has no visible effect (#415).
        "pattern_scale" if v > 0.0 => {
            let old = h.pattern_scale;
            if old > 1e-12 {
                let k = v / old;
                h.scale_pattern_about_origin(k);
            }
            h.pattern_scale = v;
        }
        // Scale every pattern line's offset so the first line's spacing = v,
        // preserving the relative spacing between lines.
        "spacing" if v > 0.0 => {
            h.pattern_scale = v;
            if matches!(
                h.pattern_type,
                document::entities::HatchPatternType::UserDefined
            ) {
                h.pattern.lines.clear();
                h.pattern.name = "_USER".to_string();
            }
        }
        // Origin rows are relative offsets and return to zero after commit.
        "origin_x" => {
            let origin = h.pattern_origin();
            h.set_pattern_origin(document::types::Vector2::new(origin.x + v, origin.y));
        }
        "origin_y" => {
            let origin = h.pattern_origin();
            h.set_pattern_origin(document::types::Vector2::new(origin.x, origin.y + v));
        }
        "iso_pen_width" if v > 0.0 => {
            let old = h.pattern_scale;
            if old > 1e-12 {
                h.scale_pattern_about_origin(v / old);
            }
            h.pattern_scale = v;
        }
        "elevation" => h.elevation = v,
        _ => {}
    }
}

/// Transparency as the Hatch panel shows it: a percentage, `None` when the
/// hatch follows its layer or block.
fn transparency_percent(t: document::types::Transparency) -> Option<u8> {
    match t {
        document::types::Transparency::Explicit(alpha) => {
            Some((f64::from(alpha) * 100.0 / 255.0).round() as u8)
        }
        _ => None,
    }
}

/// The Hatch panel's settings for an existing hatch, as HATCHEDIT shows
/// them. A user-defined hatch's spacing is its pattern scale, as in the
/// Properties palette.
pub fn panel_settings(
    h: &Hatch,
    annotative: bool,
) -> HatchSettings {
    use crate::display::hatch_model::GradientKind;
    let fill = if h.gradient_color.enabled {
        let (kind, invert) = GradientKind::from_name(&h.gradient_color.name);
        HatchFill::Gradient(kind, invert)
    } else if h.is_solid {
        HatchFill::Solid
    } else if matches!(
        h.pattern_type,
        document::entities::HatchPatternType::UserDefined
    ) {
        HatchFill::User {
            spacing: h.pattern_scale,
            double: h.is_double,
        }
    } else {
        HatchFill::Pattern(h.pattern.name.clone())
    };
    let mut gradient_colors = GRADIENT_COLORS;
    for (slot, entry) in gradient_colors.iter_mut().zip(&h.gradient_color.colors) {
        *slot = entry.color;
    }
    let origin = h.pattern_origin();
    HatchSettings {
        fill,
        angle_deg: if h.gradient_color.enabled {
            h.gradient_color.angle
        } else {
            h.pattern_angle
        }
        .to_degrees(),
        scale: h.pattern_scale,
        origin: [origin.x, origin.y],
        method: 0,
        islands: h.style,
        associative: h.is_associative,
        separate: false,
        keep_boundaries: false,
        gap_tolerance: 0.0,
        color: Some(h.common.color),
        background: background_color(h),
        layer: Some(h.common.layer.clone()),
        transparency: transparency_percent(h.common.transparency),
        gradient_colors,
        draw_order: 0,
        annotative,
    }
}

/// Swap the hatch's lines for the predefined pattern `name`, kept at the
/// hatch's scale, angle and origin.
fn set_predefined_pattern(h: &mut Hatch, name: &str) {
    if name.eq_ignore_ascii_case("SOLID") {
        h.pattern = document::entities::HatchPattern::new("SOLID");
        h.pattern_type = document::entities::HatchPatternType::Predefined;
        h.is_solid = true;
        h.gradient_color.enabled = false;
        return;
    }
    let Some(entry) = crate::display::hatch_patterns::find(name) else {
        return;
    };
    let mut pattern = crate::display::hatch_patterns::build_dxf_pattern(entry);
    scale_pattern_geometry(&mut pattern, h.pattern_scale.max(1.0e-6));
    rotate_pattern_geometry(&mut pattern, h.pattern_angle);
    let origin = h.pattern_origin();
    translate_pattern_geometry(&mut pattern, origin.x, origin.y);
    h.pattern = pattern;
    h.pattern_type = document::entities::HatchPatternType::Predefined;
    h.is_solid = false;
    h.gradient_color.enabled = false;
}

/// Give a scripted pattern hatch that names a pattern without listing its
/// lines the lines of the catalogue, at the hatch's scale and angle. A hatch
/// with lines, a solid or gradient one and a user-defined one stay as they are.
pub fn normalize_scripted_hatch(h: &mut Hatch) -> Result<(), String> {
    if h.is_solid
        || h.gradient_color.enabled
        || !h.pattern.lines.is_empty()
        || h.pattern_type == document::entities::HatchPatternType::UserDefined
    {
        return Ok(());
    }
    let name = h.pattern.name.clone();
    if !name.eq_ignore_ascii_case("SOLID") && crate::display::hatch_patterns::find(&name).is_none()
    {
        return Err(format!("hatch pattern {name:?} is not known"));
    }
    set_predefined_pattern(h, &name);
    Ok(())
}

/// Apply what changed on the Hatch panel between `before` and `after` to an
/// existing hatch (HATCHEDIT's OK). Fields the panel did not change keep
/// the hatch's own values; colour, layer and transparency are set by the
/// caller, which owns the layer table.
pub fn apply_panel_settings(
    h: &mut Hatch,
    before: &HatchSettings,
    after: &HatchSettings,
) {
    use HatchFill;
    use document::entities::HatchPatternType;
    let number = |value: f64| value.to_string();
    if after.fill != before.fill {
        match &after.fill {
            HatchFill::Solid => set_predefined_pattern(h, "SOLID"),
            HatchFill::Pattern(name) => set_predefined_pattern(h, name),
            HatchFill::User { spacing, double } => {
                h.gradient_color.enabled = false;
                if h.pattern_type != HatchPatternType::UserDefined {
                    apply_geom_prop(h, "pattern_type_label", "User Defined");
                }
                h.is_solid = false;
                apply_geom_prop(h, "spacing", &number(*spacing));
                h.is_double = *double;
            }
            HatchFill::Gradient(kind, invert) => {
                h.is_solid = true;
                h.gradient_color.enabled = true;
                h.gradient_color.name = kind.dxf_name(*invert).to_string();
                h.gradient_color.angle = after.angle_deg.to_radians();
                h.gradient_color.is_single_color = false;
                h.gradient_color.colors = after
                    .gradient_colors
                    .iter()
                    .enumerate()
                    .map(|(n, color)| document::entities::hatch::GradientColorEntry {
                        value: n as f64,
                        color: *color,
                        ..Default::default()
                    })
                    .collect();
            }
        }
    } else if after.gradient_colors != before.gradient_colors && h.gradient_color.enabled {
        // The panel sets both colours, so the second is no longer a tint.
        if h.gradient_color.colors.len() > 1 {
            h.gradient_color.is_single_color = false;
        }
        for (entry, color) in h
            .gradient_color
            .colors
            .iter_mut()
            .zip(&after.gradient_colors)
        {
            entry.color = *color;
        }
    }
    if after.angle_deg != before.angle_deg {
        apply_geom_prop(h, "pattern_angle", &number(after.angle_deg));
    }
    if after.scale != before.scale && !matches!(after.fill, HatchFill::User { .. }) {
        apply_geom_prop(h, "pattern_scale", &number(after.scale));
    }
    if after.origin != before.origin {
        h.set_pattern_origin(document::types::Vector2::new(
            after.origin[0],
            after.origin[1],
        ));
    }
    if after.islands != before.islands {
        h.style = after.islands;
    }
    if after.associative != before.associative {
        apply_geom_prop(
            h,
            "associative",
            if after.associative { "true" } else { "false" },
        );
    }
    if after.background != before.background {
        match &after.background {
            Some(color) => set_background_color(h, color),
            None => clear_background_color(h),
        }
    }
}

fn apply_transform(h: &mut Hatch, t: &EntityTransform) {
    crate::entities::transform::apply_standard_entity_transform(h, t, |entity, p1, p2| {
        // Keep boundary directions, angles, and sweeps consistent.
        let t = crate::entities::transform::reflection_about_xy_line(p1, p2);
        document::entities::Entity::apply_transform(entity, &t);
    });
}

impl PropertyEditable for Hatch {
    fn geometry_properties(&self, _text_style_names: &[String]) -> Vec<PropSection> {
        properties(self)
    }

    fn apply_geom_prop(&mut self, field: &str, value: &str) {
        apply_geom_prop(self, field, value);
    }
}

impl Transformable for Hatch {
    fn apply_transform(&mut self, t: &EntityTransform) {
        apply_transform(self, t);
    }
}

// ── Grip editing ───────────────────────────────────────────────────────────

/// Assign sequential grip IDs across all boundary paths and edges.
/// Exposed control points per edge type:
///   Polyline       → each vertex (x, y)
///   Line           → each corner once: where one line ends and the next
///                    starts is a single grip moving both ends
///   CircularArc    → center
///   EllipticArc    → center
///   Spline         → fit points if present, else control points (x, y)
impl Grippable for Hatch {
    fn grips(&self) -> Vec<GripDef> {
        let elev = self.elevation;
        let mut out = Vec::new();
        let mut id = 0usize;
        // Grip 0 = pattern-origin handle, shown at the hatch centroid (only when a
        // pattern exists). Dragging it moves the pattern tiling origin; boundary
        // grips follow from the next id.
        if let Some(l0) = self.pattern.lines.first() {
            let (gx, gy) = boundary_centroid(self).unwrap_or((l0.base_point.x, l0.base_point.y));
            out.push(circle_grip(id, glam::DVec3::new(gx, gy, elev)));
            id += 1;
        } else if self.is_associative {
            if let Some((gx, gy)) = boundary_centroid(self) {
                out.push(circle_grip(id, glam::DVec3::new(gx, gy, elev)));
                id += 1;
            }
        }
        // Edit associative boundaries through their source objects.
        if self.is_associative {
            return out;
        }
        for (_, [x, y]) in boundary_points(self) {
            out.push(center_grip(id, glam::DVec3::new(x, y, elev)));
            id += 1;
        }
        // The middle of every straight or bulged segment, as on a polyline.
        for (index, segment) in boundary_segments(self) {
            out.extend(super::lwpolyline::mid_grips(
                &segment.points,
                false,
                elev,
                SEGMENT_GRIPS + index,
            ));
        }
        out
    }

    fn apply_grip(&mut self, grip_id: usize, apply: GripApply) {
        if grip_id == ORIGIN_GRIP {
            let origin = match apply {
                GripApply::Absolute(point) => document::types::Vector2::new(point.x, point.y),
                GripApply::Translate(delta) => {
                    let origin = self.pattern_origin();
                    document::types::Vector2::new(origin.x + delta.x, origin.y + delta.y)
                }
            };
            self.set_pattern_origin(origin);
            return;
        }
        if let Some(segment) = segment_at(self, grip_id) {
            stretch_segment(self, segment, apply);
            return;
        }
        let elev = self.elevation as f32;

        fn resolve(apply: &GripApply, cur: Vec3) -> (f64, f64) {
            let p = match apply {
                GripApply::Absolute(p) => *p,
                GripApply::Translate(d) => cur.as_dvec3() + *d,
            };
            (p.x, p.y)
        }

        let mut id = 0usize;
        // Grip 0 = pattern origin: shift every line's base point by the delta,
        // preserving relative offsets (mirrors the origin_x / origin_y edits).
        if let Some((ox, oy)) = self
            .pattern
            .lines
            .first()
            .map(|l| (l.base_point.x, l.base_point.y))
        {
            if grip_id == id {
                let (gx, gy) = boundary_centroid(self).unwrap_or((ox, oy));
                let (dx, dy) = match apply {
                    GripApply::Absolute(point) => (point.x - gx, point.y - gy),
                    GripApply::Translate(delta) => (delta.x, delta.y),
                };
                let origin = self.pattern_origin();
                self.set_pattern_origin(document::types::Vector2::new(
                    origin.x + dx,
                    origin.y + dy,
                ));
                return;
            }
            id += 1;
        }

        let Some(&(point, [x, y])) = boundary_points(self).get(grip_id.wrapping_sub(id)) else {
            return;
        };
        let (nx, ny) = resolve(&apply, Vec3::new(x as f32, y as f32, elev));
        set_boundary_point(self, point, nx, ny);
    }

    fn grip_menu(&self, grip_id: usize) -> Vec<crate::entities::object::GripMenuItem> {
        use crate::entities::object::{GripMenuAction, GripMenuItem};
        if let Some(segment) = segment_at(self, grip_id) {
            let mut items = vec![GripMenuItem {
                label: "Stretch",
                action: GripMenuAction::Stretch,
            }];
            if segment.points[0].1.abs() >= 1e-9 {
                items.push(GripMenuItem {
                    label: "Convert to Line",
                    action: GripMenuAction::ConvertToLine,
                });
            } else if segment.vertex.is_some() || path_as_polyline(self, segment.path).is_some() {
                items.push(GripMenuItem {
                    label: "Convert to Arc",
                    action: GripMenuAction::ConvertToArc,
                });
            }
            return items;
        }
        if let Some(point) = vertex_point_at(self, grip_id) {
            let removable = match point {
                BoundaryPoint::LineVertex {
                    ending, starting, ..
                } => ending.is_some() && starting.is_some(),
                _ => true,
            };
            let mut items = vec![
                GripMenuItem {
                    label: "Stretch",
                    action: GripMenuAction::Stretch,
                },
                GripMenuItem {
                    label: "Add Vertex",
                    action: GripMenuAction::AddVertex,
                },
            ];
            if removable {
                items.push(GripMenuItem {
                    label: "Remove Vertex",
                    action: GripMenuAction::RemoveVertex,
                });
            }
            return items;
        }
        if self.pattern.lines.is_empty() || grip_id != 0 {
            return vec![GripMenuItem {
                label: "Stretch",
                action: GripMenuAction::Stretch,
            }];
        }
        vec![
            GripMenuItem {
                label: "Stretch",
                action: GripMenuAction::Stretch,
            },
            GripMenuItem {
                label: "Origin Point",
                action: GripMenuAction::OriginPoint,
            },
            GripMenuItem {
                label: "Hatch Angle",
                action: GripMenuAction::HatchAngle,
            },
            GripMenuItem {
                label: "Hatch Scale",
                action: GripMenuAction::HatchScale,
            },
        ]
    }

    fn apply_grip_menu(
        &mut self,
        grip_id: usize,
        action: crate::entities::object::GripMenuAction,
    ) {
        use crate::entities::object::GripMenuAction as A;
        if let Some(segment) = segment_at(self, grip_id) {
            match action {
                A::ConvertToArc => set_segment_bulge(self, segment, 0.5),
                A::ConvertToLine => set_segment_bulge(self, segment, 0.0),
                _ => {}
            }
            return;
        }
        if let Some(point) = vertex_point_at(self, grip_id) {
            edit_boundary_vertex(self, point, action);
        }
    }

    /// Angle: the direction from the centre grip to the cursor. Scale: 1 time
    /// the present one with the cursor as far from the grip as the farthest
    /// corner, half of it at half that distance.
    fn grip_menu_point_value(
        &self,
        _grip_id: usize,
        action: crate::entities::object::GripMenuAction,
        point: glam::DVec3,
    ) -> Option<f64> {
        use crate::entities::object::GripMenuAction as A;
        // Next to the grip the pattern would get too dense to draw.
        const LEAST: f64 = 0.1;
        let (cx, cy) = boundary_centroid(self)?;
        let (dx, dy) = (point.x - cx, point.y - cy);
        let distance = dx.hypot(dy);
        match action {
            A::HatchAngle => (distance > 1e-9).then(|| dy.atan2(dx).to_degrees()),
            A::HatchScale => {
                let reach = boundary_points(self)
                    .iter()
                    .map(|(_, [x, y])| (x - cx).hypot(y - cy))
                    .fold(0.0, f64::max);
                let scale = Some(self.pattern_scale).filter(|s| *s > 1e-12).unwrap_or(1.0);
                (reach > 1e-9 && distance > 1e-9)
                    .then(|| scale * (distance / reach).max(LEAST))
            }
            _ => None,
        }
    }

    fn grip_menu_value_prompt(
        &self,
        _grip_id: usize,
        action: crate::entities::object::GripMenuAction,
    ) -> Option<&'static str> {
        use crate::entities::object::GripMenuAction as A;
        match action {
            A::HatchAngle => Some("Angle"),
            A::HatchScale => Some("Scale"),
            _ => None,
        }
    }

    fn apply_grip_menu_value(
        &mut self,
        _grip_id: usize,
        action: crate::entities::object::GripMenuAction,
        value: f64,
    ) {
        use crate::entities::object::GripMenuAction as A;
        match action {
            A::HatchAngle => {
                let angle = value.to_radians();
                let delta = angle - self.pattern_angle;
                self.rotate_pattern_about_origin(delta);
                self.pattern_angle = angle;
            }
            A::HatchScale => {
                if value > 0.0 {
                    if self.pattern_scale > 1e-12 {
                        let factor = value / self.pattern_scale;
                        self.scale_pattern_about_origin(factor);
                    }
                    self.pattern_scale = value;
                }
            }
            _ => {}
        }
    }
}

impl FallbackTess for Hatch {
    fn fallback_geometry(&self) -> FallbackGeometry {
        let normal = (self.normal.x, self.normal.y, self.normal.z);
        // Convert a 2D OCS hatch boundary point to absolute WCS.
        let to_wcs = |x: f64, y: f64| -> [f64; 3] {
            let (wx, wy, wz) =
                crate::entities::transform::ocs_point_to_wcs((x, y, self.elevation), normal);
            [wx, wy, wz]
        };
        // Snap point at a world (f64) location, cast to the f32 snap buffer.
        let snap_at = |w: [f64; 3]| Vec3::new(w[0] as f32, w[1] as f32, w[2] as f32);
        let mut pts: Vec<[f64; 3]> = Vec::new();
        let mut key_verts: Vec<[f64; 3]> = Vec::new();
        let mut snap_pts: Vec<(Vec3, SnapHint)> = Vec::new();
        for path in &self.paths {
            for edge in &path.edges {
                let Some(curve) = edge_curve(edge) else {
                    continue;
                };
                let local = curve.tessellate_angle(ocs_geom::tessellation::DEFAULT_ANGLE);
                if local.len() < 2 {
                    continue;
                }
                if !pts.is_empty() {
                    pts.push([f64::NAN; 3]);
                }
                let world: Vec<[f64; 3]> = local
                    .into_iter()
                    .map(|point| to_wcs(point[0], point[1]))
                    .collect();
                match edge {
                    BoundaryEdge::Polyline(poly) => {
                        key_verts.extend(poly.vertices.iter().map(|point| to_wcs(point.x, point.y)))
                    }
                    _ => key_verts.extend([world[0], *world.last().unwrap()]),
                }
                match edge {
                    BoundaryEdge::CircularArc(arc) => snap_pts.push((
                        snap_at(to_wcs(arc.center.x, arc.center.y)),
                        SnapHint::Center,
                    )),
                    BoundaryEdge::EllipticArc(ellipse) => snap_pts.push((
                        snap_at(to_wcs(ellipse.center.x, ellipse.center.y)),
                        SnapHint::Center,
                    )),
                    _ => {}
                }
                pts.extend(world);
            }
        }
        if pts.is_empty() {
            pts = vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]];
        }
        (pts, snap_pts, vec![], key_verts)
    }
}

/// Where one boundary grip's point lives.
#[derive(Clone, Copy, Debug, PartialEq)]
enum BoundaryPoint {
    PolylineVertex {
        path: usize,
        edge: usize,
        vertex: usize,
    },
    /// A corner of a chain of line edges: the end of `ending` and the start
    /// of `starting`, kept together so moving it never opens the boundary.
    LineVertex {
        path: usize,
        ending: Option<usize>,
        starting: Option<usize>,
    },
    ArcCenter {
        path: usize,
        edge: usize,
    },
    EllipseCenter {
        path: usize,
        edge: usize,
    },
    SplinePoint {
        path: usize,
        edge: usize,
        index: usize,
        fit: bool,
    },
}

fn same_point(a: &document::types::Vector2, b: &document::types::Vector2) -> bool {
    let scale = a.x.abs().max(a.y.abs()).max(1.0);
    (a.x - b.x).abs() <= 1e-9 * scale && (a.y - b.y).abs() <= 1e-9 * scale
}

/// The non-associative boundary's grip points, in grip order (after the
/// pattern-origin grip), each joined corner of a line chain once.
fn boundary_points(hatch: &Hatch) -> Vec<(BoundaryPoint, [f64; 2])> {
    let mut out = Vec::new();
    for (path_index, path) in hatch.paths.iter().enumerate() {
        let mut pending_end: Option<usize> = None;
        let mut first_start: Option<usize> = None;
        let line = |edge: usize| match &path.edges[edge] {
            BoundaryEdge::Line(line) => Some(line),
            _ => None,
        };
        for (edge_index, edge) in path.edges.iter().enumerate() {
            if let BoundaryEdge::Line(current) = edge {
                match pending_end {
                    Some(previous) if same_point(&line(previous).unwrap().end, &current.start) => {
                        out.push((
                            BoundaryPoint::LineVertex {
                                path: path_index,
                                ending: Some(previous),
                                starting: Some(edge_index),
                            },
                            [current.start.x, current.start.y],
                        ));
                    }
                    pending => {
                        if let Some(previous) = pending {
                            let end = &line(previous).unwrap().end;
                            out.push((
                                BoundaryPoint::LineVertex {
                                    path: path_index,
                                    ending: Some(previous),
                                    starting: None,
                                },
                                [end.x, end.y],
                            ));
                        }
                        if edge_index == 0 {
                            first_start = Some(out.len());
                        }
                        out.push((
                            BoundaryPoint::LineVertex {
                                path: path_index,
                                ending: None,
                                starting: Some(edge_index),
                            },
                            [current.start.x, current.start.y],
                        ));
                    }
                }
                pending_end = Some(edge_index);
                continue;
            }
            if let Some(previous) = pending_end.take() {
                let end = &line(previous).unwrap().end;
                out.push((
                    BoundaryPoint::LineVertex {
                        path: path_index,
                        ending: Some(previous),
                        starting: None,
                    },
                    [end.x, end.y],
                ));
            }
            match edge {
                BoundaryEdge::Polyline(polyline) => {
                    for (vertex, v) in polyline.vertices.iter().enumerate() {
                        out.push((
                            BoundaryPoint::PolylineVertex {
                                path: path_index,
                                edge: edge_index,
                                vertex,
                            },
                            [v.x, v.y],
                        ));
                    }
                }
                BoundaryEdge::CircularArc(arc) => out.push((
                    BoundaryPoint::ArcCenter {
                        path: path_index,
                        edge: edge_index,
                    },
                    [arc.center.x, arc.center.y],
                )),
                BoundaryEdge::EllipticArc(ellipse) => out.push((
                    BoundaryPoint::EllipseCenter {
                        path: path_index,
                        edge: edge_index,
                    },
                    [ellipse.center.x, ellipse.center.y],
                )),
                BoundaryEdge::Spline(spline) => {
                    let fit = !spline.fit_points.is_empty();
                    let points: Vec<[f64; 2]> = if fit {
                        spline.fit_points.iter().map(|p| [p.x, p.y]).collect()
                    } else {
                        spline.control_points.iter().map(|p| [p.x, p.y]).collect()
                    };
                    for (index, point) in points.into_iter().enumerate() {
                        out.push((
                            BoundaryPoint::SplinePoint {
                                path: path_index,
                                edge: edge_index,
                                index,
                                fit,
                            },
                            point,
                        ));
                    }
                }
                BoundaryEdge::Line(_) => {}
            }
        }
        // A closed chain: the last line ends where the first one starts.
        if let Some(last) = pending_end {
            let end = line(last).unwrap().end;
            match first_start.map(|slot| (slot, &mut out[slot])) {
                Some((
                    _,
                    (
                        BoundaryPoint::LineVertex {
                            ending,
                            starting: Some(0),
                            ..
                        },
                        _,
                    ),
                )) if ending.is_none() && same_point(&line(0).unwrap().start, &end) => {
                    *ending = Some(last);
                }
                _ => out.push((
                    BoundaryPoint::LineVertex {
                        path: path_index,
                        ending: Some(last),
                        starting: None,
                    },
                    [end.x, end.y],
                )),
            }
        }
    }
    out
}

/// Move one boundary grip point, every edge end it stands for included.
fn set_boundary_point(hatch: &mut Hatch, point: BoundaryPoint, x: f64, y: f64) {
    match point {
        BoundaryPoint::PolylineVertex { path, edge, vertex } => {
            if let BoundaryEdge::Polyline(polyline) = &mut hatch.paths[path].edges[edge] {
                polyline.vertices[vertex].x = x;
                polyline.vertices[vertex].y = y;
            }
        }
        BoundaryPoint::LineVertex {
            path,
            ending,
            starting,
        } => {
            if let Some(edge) = ending {
                if let BoundaryEdge::Line(line) = &mut hatch.paths[path].edges[edge] {
                    line.end = document::types::Vector2::new(x, y);
                }
            }
            if let Some(edge) = starting {
                if let BoundaryEdge::Line(line) = &mut hatch.paths[path].edges[edge] {
                    line.start = document::types::Vector2::new(x, y);
                }
            }
        }
        BoundaryPoint::ArcCenter { path, edge } => {
            if let BoundaryEdge::CircularArc(arc) = &mut hatch.paths[path].edges[edge] {
                arc.center.x = x;
                arc.center.y = y;
            }
        }
        BoundaryPoint::EllipseCenter { path, edge } => {
            if let BoundaryEdge::EllipticArc(ellipse) = &mut hatch.paths[path].edges[edge] {
                ellipse.center.x = x;
                ellipse.center.y = y;
            }
        }
        BoundaryPoint::SplinePoint {
            path,
            edge,
            index,
            fit,
        } => {
            if let BoundaryEdge::Spline(spline) = &mut hatch.paths[path].edges[edge] {
                if fit {
                    if let Some(point) = spline.fit_points.get_mut(index) {
                        point.x = x;
                        point.y = y;
                    }
                } else if let Some(point) = spline.control_points.get_mut(index) {
                    point.x = x;
                    point.y = y;
                }
            }
        }
    }
}

/// The grip ids of segment middles start here and count every segment of the
/// boundary, so that a segment keeps its id when its loop changes from
/// separate edges to a polyline.
const SEGMENT_GRIPS: usize = 1 << 24;

/// The pattern's origin while it is placed from the grip menu (Origin Point):
/// not one of the shown grips.
pub const ORIGIN_GRIP: usize = usize::MAX - 5;

/// A segment of a boundary loop that a grip in its middle edits.
struct BoundarySegment {
    path: usize,
    edge: usize,
    /// The vertex it starts at, in a polyline loop; `None` for a line edge.
    vertex: Option<usize>,
    /// Its start with its bulge, and its end.
    points: [([f64; 2], f64); 2],
}

/// The straight and bulged segments of a non-associative boundary, each with
/// its number among all the segments.
fn boundary_segments(hatch: &Hatch) -> Vec<(usize, BoundarySegment)> {
    let mut out = Vec::new();
    let mut index = 0;
    for (path, boundary) in hatch.paths.iter().enumerate() {
        for (edge, shape) in boundary.edges.iter().enumerate() {
            let mut push = |index: usize, vertex, points: [([f64; 2], f64); 2]| {
                if points[0].0 != points[1].0 {
                    out.push((index, BoundarySegment { path, edge, vertex, points }));
                }
            };
            match shape {
                BoundaryEdge::Line(line) => {
                    let end = |p: &document::types::Vector2| ([p.x, p.y], 0.0);
                    push(index, None, [end(&line.start), end(&line.end)]);
                    index += 1;
                }
                BoundaryEdge::Polyline(polyline) => {
                    let n = polyline.vertices.len();
                    let count = if polyline.is_closed { n } else { n.saturating_sub(1) };
                    for vertex in 0..count {
                        let (a, b) = (polyline.vertices[vertex], polyline.vertices[(vertex + 1) % n]);
                        push(index + vertex, Some(vertex), [([a.x, a.y], a.z), ([b.x, b.y], 0.0)]);
                    }
                    index += count;
                }
                _ => index += 1,
            }
        }
    }
    out
}

fn segment_at(hatch: &Hatch, grip_id: usize) -> Option<BoundarySegment> {
    let index = grip_id.checked_sub(SEGMENT_GRIPS)?;
    if hatch.is_associative {
        return None;
    }
    boundary_segments(hatch)
        .into_iter()
        .find_map(|(number, segment)| (number == index).then_some(segment))
}

/// Drag the middle of a segment: a straight one moves, with the corners it
/// shares, and an arc runs through the new place.
fn stretch_segment(hatch: &mut Hatch, segment: BoundarySegment, apply: GripApply) {
    let mut points = segment.points;
    super::lwpolyline::apply_mid_grip(&mut points, false, 0, apply);
    let [(start, bulge), (end, _)] = points;
    if let Some(vertex) = segment.vertex {
        if let BoundaryEdge::Polyline(polyline) =
            &mut hatch.paths[segment.path].edges[segment.edge]
        {
            let n = polyline.vertices.len();
            polyline.vertices[vertex] = document::types::Vector3::new(start[0], start[1], bulge);
            let after = &mut polyline.vertices[(vertex + 1) % n];
            (after.x, after.y) = (end[0], end[1]);
        }
        return;
    }
    for (point, _) in boundary_points(hatch) {
        let BoundaryPoint::LineVertex { path, ending, starting } = point else {
            continue;
        };
        if path != segment.path {
            continue;
        }
        if starting == Some(segment.edge) {
            set_boundary_point(hatch, point, start[0], start[1]);
        }
        if ending == Some(segment.edge) {
            set_boundary_point(hatch, point, end[0], end[1]);
        }
    }
}

/// Bow a segment into an arc, or straighten it. A loop of separate line and
/// arc edges becomes a polyline first, so its corners stay joined.
fn set_segment_bulge(hatch: &mut Hatch, segment: BoundarySegment, bulge: f64) {
    let BoundarySegment { path, edge, vertex, .. } = segment;
    if let Some(vertex) = vertex {
        if let BoundaryEdge::Polyline(polyline) = &mut hatch.paths[path].edges[edge] {
            polyline.vertices[vertex].z = bulge;
        }
        return;
    }
    // An edge of the loop is one segment of the polyline, in the same order.
    let Some(mut polyline) = path_as_polyline(hatch, path) else {
        return;
    };
    polyline.vertices[edge].z = bulge;
    let boundary = &mut hatch.paths[path];
    boundary.edges.clear();
    boundary.add_edge(BoundaryEdge::Polyline(polyline));
}

/// A closed loop of line and circular arc edges as one polyline, a vertex per
/// edge; `None` for a loop with another kind of edge or one that does not run
/// from edge to edge.
fn path_as_polyline(hatch: &Hatch, path: usize) -> Option<document::entities::PolylineEdge> {
    use document::types::{Vector2, Vector3};
    let edges = &hatch.paths[path].edges;
    // Each edge's start, end and bulge.
    let runs: Vec<(Vector2, Vector2, f64)> = edges
        .iter()
        .map(|edge| match edge {
            BoundaryEdge::Line(line) => Some((line.start, line.end, 0.0)),
            BoundaryEdge::CircularArc(arc) => {
                // A clockwise edge is stored mirrored.
                let turn = if arc.counter_clockwise { 1.0 } else { -1.0 };
                let at = |angle: f64| {
                    let (sin, cos) = (angle * turn).sin_cos();
                    Vector2::new(arc.center.x + arc.radius * cos, arc.center.y + arc.radius * sin)
                };
                let sweep = (arc.end_angle - arc.start_angle).rem_euclid(std::f64::consts::TAU);
                Some((at(arc.start_angle), at(arc.end_angle), (sweep / 4.0).tan() * turn))
            }
            _ => None,
        })
        .collect::<Option<_>>()?;
    // An arc's end is worked out from its angles: allow for their rounding.
    let meet = |a: &Vector2, b: &Vector2| {
        let size = a.x.abs().max(a.y.abs()).max(1.0);
        (a.x - b.x).hypot(a.y - b.y) <= 1e-6_f64.max(1e-9 * size)
    };
    let joined = runs.len() > 1
        && (0..runs.len()).all(|i| meet(&runs[i].1, &runs[(i + 1) % runs.len()].0));
    joined.then(|| document::entities::PolylineEdge {
        vertices: runs
            .iter()
            .map(|(start, _, bulge)| Vector3::new(start.x, start.y, *bulge))
            .collect(),
        is_closed: true,
    })
}

/// How many grips stand for points of a non-associative boundary.
pub fn boundary_point_count(hatch: &Hatch) -> usize {
    stretch_boundary_vertices(hatch).len()
}

/// Non-associative hatch boundary grip `(grip_id, world_pos)` entries in the
/// exact order used by [`Hatch::grips`]. Empty when associative.
pub fn stretch_boundary_vertices(hatch: &Hatch) -> Vec<(usize, glam::DVec3)> {
    if hatch.is_associative {
        return Vec::new();
    }
    let first = usize::from(!hatch.pattern.lines.is_empty());
    let elev = hatch.elevation;
    boundary_points(hatch)
        .into_iter()
        .enumerate()
        .map(|(k, (_, [x, y]))| (first + k, glam::DVec3::new(x, y, elev)))
        .collect()
}

/// Translate the non-associative hatch boundary vertices matching `ids`
/// (in [`Hatch::grips`] coordinates). Returns `true` if any point moved.
pub fn translate_boundary_vertices(hatch: &mut Hatch, ids: &[usize], delta: glam::DVec3) -> bool {
    if hatch.is_associative || ids.is_empty() {
        return false;
    }
    let first = usize::from(!hatch.pattern.lines.is_empty());
    let pts = boundary_points(hatch);
    let mut moved = false;
    for (k, (point, [x, y])) in pts.into_iter().enumerate() {
        if ids.contains(&(first + k)) {
            set_boundary_point(hatch, point, x + delta.x, y + delta.y);
            moved = true;
        }
    }
    moved
}

/// The boundary vertex a grip stands for, when it is one that vertices can
/// be added after or removed at.
fn vertex_point_at(hatch: &Hatch, grip_id: usize) -> Option<BoundaryPoint> {
    if hatch.is_associative {
        return None;
    }
    // Grip 0 is the pattern origin when there is a pattern.
    let first = usize::from(!hatch.pattern.lines.is_empty());
    let (point, _) = *boundary_points(hatch).get(grip_id.checked_sub(first)?)?;
    matches!(
        point,
        BoundaryPoint::PolylineVertex { .. } | BoundaryPoint::LineVertex { .. }
    )
    .then_some(point)
}

/// Add a vertex after `point` (halfway along the following segment, on
/// the arc for a bulged one) or remove `point`, keeping the loop closed.
fn edit_boundary_vertex(
    hatch: &mut Hatch,
    point: BoundaryPoint,
    action: crate::entities::object::GripMenuAction,
) {
    use crate::entities::object::GripMenuAction as A;
    match point {
        BoundaryPoint::PolylineVertex { path, edge, vertex } => {
            let BoundaryEdge::Polyline(polyline) = &mut hatch.paths[path].edges[edge] else {
                return;
            };
            let n = polyline.vertices.len();
            match action {
                A::AddVertex => {
                    if vertex + 1 == n && !polyline.is_closed {
                        let last = polyline.vertices[vertex];
                        polyline
                            .vertices
                            .push(document::types::Vector3::new(last.x, last.y, 0.0));
                        return;
                    }
                    let a = polyline.vertices[vertex];
                    let b = polyline.vertices[(vertex + 1) % n];
                    let (cx, cy) = (b.x - a.x, b.y - a.y);
                    // The arc's midpoint sits off the chord by the sagitta,
                    // to the right of a positive (counter-clockwise) bulge.
                    let sagitta = a.z * 0.5;
                    let half = (a.z.atan() * 0.5).tan();
                    let mid = document::types::Vector3::new(
                        (a.x + b.x) * 0.5 + cy * sagitta,
                        (a.y + b.y) * 0.5 - cx * sagitta,
                        half,
                    );
                    polyline.vertices[vertex].z = half;
                    polyline.vertices.insert(vertex + 1, mid);
                }
                A::RemoveVertex if n > if polyline.is_closed { 3 } else { 2 } => {
                    polyline.vertices.remove(vertex);
                }
                _ => {}
            }
        }
        BoundaryPoint::LineVertex {
            path,
            ending,
            starting,
        } => {
            let edges = &mut hatch.paths[path].edges;
            match (action, ending, starting) {
                (A::AddVertex, _, Some(edge)) => {
                    let BoundaryEdge::Line(line) = &mut edges[edge] else {
                        return;
                    };
                    let mid = document::types::Vector2::new(
                        (line.start.x + line.end.x) * 0.5,
                        (line.start.y + line.end.y) * 0.5,
                    );
                    let tail = document::entities::LineEdge {
                        start: mid,
                        end: line.end,
                    };
                    line.end = mid;
                    edges.insert(edge + 1, BoundaryEdge::Line(tail));
                }
                (A::RemoveVertex, Some(previous), Some(edge)) if previous != edge => {
                    let lines = edges
                        .iter()
                        .filter(|edge| matches!(edge, BoundaryEdge::Line(_)))
                        .count();
                    if lines <= 3 {
                        return;
                    }
                    let BoundaryEdge::Line(removed) = edges[edge].clone() else {
                        return;
                    };
                    if let BoundaryEdge::Line(line) = &mut edges[previous] {
                        line.end = removed.end;
                    }
                    edges.remove(edge);
                }
                _ => {}
            }
        }
        _ => {}
    }
}

/// The boundary method and draw mode HATCH and GRADIENT start with, kept in
/// the profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HatchPrefs {
    /// 0 pick internal point, 1 select objects, 2 draw.
    pub method: u8,
    /// Draw mode Path (else Area).
    pub path: bool,
    /// Path width.
    pub width: f64,
    /// Path alignment: 0 center, 1 inside, 2 outside.
    pub alignment: u8,
}

impl Default for HatchPrefs {
    fn default() -> Self {
        Self {
            method: 0,
            path: false,
            width: 0.25,
            alignment: 0,
        }
    }
}

/// What a hatch is filled with.
#[derive(Clone, Debug, PartialEq)]
pub enum HatchFill {
    Solid,
    Pattern(String),
    /// Parallel lines `spacing` apart, crossed at 90° when `double`.
    User {
        spacing: f64,
        double: bool,
    },
    Gradient(crate::display::hatch_model::GradientKind, bool),
}

/// HATCH's settings as the Hatch panel shows and edits them.
#[derive(Clone, Debug, PartialEq)]
pub struct HatchSettings {
    /// Solid, a named pattern, user-defined lines or a gradient.
    pub fill: HatchFill,
    pub angle_deg: f64,
    pub scale: f64,
    pub origin: [f64; 2],
    /// 0 pick internal point, 1 select objects, 2 draw.
    pub method: u8,
    pub islands: document::entities::HatchStyleType,
    pub associative: bool,
    pub separate: bool,
    pub keep_boundaries: bool,
    pub gap_tolerance: f64,
    /// `None`: the current colour.
    pub color: Option<document::types::Color>,
    /// `None`: no background colour.
    pub background: Option<document::types::Color>,
    /// `None`: the current layer.
    pub layer: Option<String>,
    /// `None`: the current transparency; else 0–90 percent.
    pub transparency: Option<u8>,
    /// GFCLR1 / GFCLR2.
    pub gradient_colors: [document::types::Color; 2],
    /// HPDRAWORDER: 0 none, 1 back, 2 front, 3 behind the boundary,
    /// 4 in front of the boundary.
    pub draw_order: u8,
    /// HPANNOTATIVE.
    pub annotative: bool,
}

/// The pattern a fill draws with, and its name.
/// GFCLR1 / GFCLR2: the two colours a new gradient starts with.
pub const GRADIENT_COLORS: [document::types::Color; 2] = [
    document::types::Color::Index(5),
    document::types::Color::Index(2),
];

#[cfg(test)]
mod gradient_color_tests {
    use super::*;
    use document::entities::hatch::GradientColorEntry;
    use document::types::Color;

    /// A gradient from blue to white, as a file with a tint of 0 can hold it.
    fn gradient(one_color: bool) -> Hatch {
        let mut hatch = Hatch::solid();
        hatch.gradient_color.enabled = true;
        hatch.gradient_color.name = "LINEAR".into();
        hatch.gradient_color.is_single_color = one_color;
        hatch.gradient_color.colors = [(0.0, 5), (1.0, 7)]
            .map(|(value, index)| GradientColorEntry {
                value,
                color: Color::Index(index),
                ..Default::default()
            })
            .to_vec();
        hatch
    }

    fn colors(hatch: &Hatch) -> Vec<Color> {
        let stored = &hatch.gradient_color.colors;
        stored.iter().map(|entry| entry.color).collect()
    }

    const BLUE: Color = Color::Index(5);
    const BLACK: Color = Color::Rgb { r: 0, g: 0, b: 0 };
    const WHITE: Color = Color::Rgb {
        r: 255,
        g: 255,
        b: 255,
    };

    #[test]
    fn a_tint_edit_reaches_the_stored_second_colour() {
        let mut hatch = gradient(true);
        apply_geom_prop(&mut hatch, "pattern_angle", "30");
        assert_eq!(colors(&hatch), [BLUE, Color::Index(7)]);
        apply_geom_prop(&mut hatch, "gradient_tint", "0");
        assert_eq!(colors(&hatch), [BLUE, BLACK]);
        apply_geom_prop(&mut hatch, "gradient_tint", "0.25");
        assert_eq!(colors(&hatch), [BLUE, Color::Rgb { r: 0, g: 0, b: 128 }]);
        // Without a second colour in the file it is added.
        hatch.gradient_color.colors.truncate(1);
        apply_geom_prop(&mut hatch, "gradient_tint", "1");
        assert_eq!(colors(&hatch), [BLUE, WHITE]);
        // A colour without a value of its own leaves the tint to the drawing.
        hatch.gradient_color.colors[0].color = Color::ByLayer;
        apply_geom_prop(&mut hatch, "gradient_tint", "0");
        assert_eq!(colors(&hatch), [Color::ByLayer, Color::ByLayer]);
    }

    #[test]
    fn the_colour_mode_stores_the_tint_only_when_it_changes_to_one_colour() {
        let mut hatch = gradient(true);
        hatch.gradient_color.colors[1].color = Color::Index(1);
        apply_geom_prop(&mut hatch, "fill_type", "One color");
        assert_eq!(colors(&hatch), [BLUE, Color::Index(1)]);
        apply_geom_prop(&mut hatch, "fill_type", "Two color");
        assert_eq!(colors(&hatch), [BLUE, Color::Index(1)]);
        apply_geom_prop(&mut hatch, "fill_type", "One color");
        assert_eq!(colors(&hatch), [BLUE, WHITE]);
        assert!(hatch.gradient_color.is_single_color);
    }

    #[test]
    fn colours_from_the_hatch_panel_make_a_two_colour_gradient() {
        let mut hatch = gradient(true);
        let before = panel_settings(&hatch, false);
        let mut after = before.clone();
        after.gradient_colors[1] = Color::Index(1);
        apply_panel_settings(&mut hatch, &before, &after);
        assert_eq!(colors(&hatch), [BLUE, Color::Index(1)]);
        assert!(!hatch.gradient_color.is_single_color);
    }
}

#[cfg(test)]
mod segment_grip_tests {
    use super::*;
    use crate::entities::object::GripMenuAction as Action;
    use document::entities::{BoundaryPath, CircularArcEdge, LineEdge};
    use document::types::Vector2;

    fn hatch(edges: Vec<BoundaryEdge>) -> Hatch {
        let mut path = BoundaryPath::external();
        for edge in edges {
            path.add_edge(edge);
        }
        let mut hatch = Hatch::solid();
        hatch.is_associative = false;
        hatch.add_path(path);
        hatch
    }

    fn line(a: (f64, f64), b: (f64, f64)) -> BoundaryEdge {
        BoundaryEdge::Line(LineEdge {
            start: Vector2::new(a.0, a.1),
            end: Vector2::new(b.0, b.1),
        })
    }

    fn middle(hatch: &Hatch, segment: usize) -> (f64, f64) {
        let id = SEGMENT_GRIPS + segment;
        let grip = hatch.grips().into_iter().find(|g| g.id == id).expect("a grip");
        (grip.world.x, grip.world.y)
    }

    /// #5906: a straight side of a hatch becomes an arc, in place, whether the
    /// loop is lines, lines and arcs, or a polyline.
    #[test]
    fn a_side_of_a_hatch_converts_to_an_arc_and_back() {
        let lines = || {
            vec![
                line((0.0, 0.0), (10.0, 0.0)),
                line((10.0, 0.0), (10.0, 10.0)),
                line((10.0, 10.0), (0.0, 10.0)),
                line((0.0, 10.0), (0.0, 0.0)),
            ]
        };
        // The right side bows out by a half circle, stored either way round.
        let half = std::f64::consts::FRAC_PI_2;
        let mut mixed = lines();
        mixed[1] = BoundaryEdge::CircularArc(CircularArcEdge {
            center: Vector2::new(10.0, 5.0),
            radius: 5.0,
            start_angle: -half,
            end_angle: half,
            counter_clockwise: true,
        });
        let mut inward = lines();
        inward[1] = BoundaryEdge::CircularArc(CircularArcEdge {
            center: Vector2::new(10.0, 5.0),
            radius: 5.0,
            start_angle: half,
            end_angle: 3.0 * half,
            counter_clockwise: false,
        });
        for (edges, right) in [(lines(), 0.0), (mixed, 1.0), (inward, -1.0)] {
            let mut hatch = hatch(edges);
            let id = SEGMENT_GRIPS;
            assert_eq!(middle(&hatch, 0), (5.0, 0.0));
            assert!(hatch.grip_menu(id).iter().any(|i| i.action == Action::ConvertToArc));
            hatch.apply_grip_menu(id, Action::ConvertToArc);
            hatch.apply_grip(id, GripApply::Absolute(glam::DVec3::new(5.0, -2.0, 0.0)));
            let (x, y) = middle(&hatch, 0);
            assert!((x - 5.0).abs() < 1e-9 && (y + 2.0).abs() < 1e-9, "{x} {y}");
            let [BoundaryEdge::Polyline(p)] = &hatch.paths[0].edges[..] else {
                panic!("expected a polyline loop");
            };
            assert!(hatch.paths[0].flags.is_polyline() && p.is_closed);
            assert_eq!(p.vertices.len(), 4);
            assert!((p.vertices[1].z - right).abs() < 1e-9, "{}", p.vertices[1].z);
            hatch.apply_grip_menu(id, Action::ConvertToLine);
            assert_eq!(middle(&hatch, 0), (5.0, 0.0));
        }
    }

    #[test]
    fn the_middle_of_a_hatch_side_moves_the_side_with_its_corners() {
        let mut hatch = hatch(vec![
            line((0.0, 0.0), (10.0, 0.0)),
            line((10.0, 0.0), (5.0, 8.0)),
            line((5.0, 8.0), (0.0, 0.0)),
        ]);
        hatch.apply_grip(SEGMENT_GRIPS, GripApply::Translate(glam::DVec3::new(0.0, -3.0, 0.0)));
        let ends: Vec<_> = hatch.paths[0]
            .edges
            .iter()
            .map(|edge| match edge {
                BoundaryEdge::Line(l) => ((l.start.x, l.start.y), (l.end.x, l.end.y)),
                _ => panic!("the loop keeps its lines"),
            })
            .collect();
        assert_eq!(
            ends,
            [
                ((0.0, -3.0), (10.0, -3.0)),
                ((10.0, -3.0), (5.0, 8.0)),
                ((5.0, 8.0), (0.0, -3.0))
            ]
        );
    }
}
