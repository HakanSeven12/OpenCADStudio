//! A value typed in a Properties row is read with the row's kind: a length
//! takes unit names, an angle is in the drawing's angle unit unless one is
//! named, and a factor takes arithmetic only.

use super::common::{set_unit_context, unit_context, UnitContext};
use super::dispatch::apply_geom_prop;
use super::object::PropValue;
use super::traits::EntityTypeOps;
use document::entities::{Arc, Circle, Ellipse, Hatch, Text};
use document::types::Vector3;
use document::EntityType;

/// Puts the unit context back when a test ends, also when it fails.
struct Restore(UnitContext);

impl Drop for Restore {
    fn drop(&mut self) {
        set_unit_context(self.0);
    }
}

/// Sets this thread's drawing unit and angle unit until the guard drops.
fn units(insunits: i16, aunits: i16) -> Restore {
    let saved = Restore(unit_context());
    set_unit_context(UnitContext {
        insunits,
        aunits,
        ..saved.0
    });
    saved
}

fn set(mut entity: EntityType, field: &str, value: &str) -> EntityType {
    apply_geom_prop(&mut entity, field, value);
    entity
}

/// Sets this thread's length format, angle format and angle precision until
/// the guard drops.
fn formats(lunits: i16, aunits: i16, auprec: i16) -> Restore {
    let saved = Restore(unit_context());
    set_unit_context(UnitContext {
        lunits,
        aunits,
        auprec,
        ..saved.0
    });
    saved
}

/// Feet and inches, radians, grads: drawings whose rows show a length, an
/// angle and a number each in their own way (LUNITS, AUNITS, AUPREC).
const FORMATS: [(i16, i16, i16); 3] = [(4, 0, 0), (2, 3, 4), (2, 2, 4)];

/// The text a Properties row of `entity` shows.
fn shown(entity: &EntityType, field: &str) -> String {
    let row = entity
        .geometry_properties(&[])
        .into_iter()
        .flat_map(|section| section.props)
        .find(|row| row.field == field)
        .unwrap_or_else(|| panic!("no {field} row"));
    match row.value {
        PropValue::EditText(text) | PropValue::EditNumber(text, _) => text,
        _ => panic!("{field} is no text row"),
    }
}

#[test]
fn a_length_row_takes_units_and_refuses_an_angle() {
    let _units = units(4, 0);
    let circle = EntityType::Circle(Circle::from_center_radius(Vector3::ZERO, 5.0));
    let EntityType::Circle(c) = set(circle.clone(), "radius", "1cm") else {
        unreachable!()
    };
    assert_eq!(c.radius, 10.0);
    let EntityType::Circle(c) = set(circle.clone(), "radius", "45d") else {
        unreachable!()
    };
    assert_eq!(c.radius, 5.0, "an angle is no radius");
    // An area has no unit name here; arithmetic works.
    let EntityType::Circle(c) = set(circle, "area", "=4*pi") else {
        unreachable!()
    };
    assert!((c.radius - 2.0).abs() < 1e-9);
}

#[test]
fn an_angle_row_is_in_the_drawing_angle_unit() {
    let arc = EntityType::Arc(Arc {
        radius: 1.0,
        ..Default::default()
    });
    {
        let _units = units(4, 0);
        let EntityType::Arc(a) = set(arc.clone(), "start_angle", "100g") else {
            unreachable!()
        };
        assert!((a.start_angle - 90f64.to_radians()).abs() < 1e-12);
        let EntityType::Arc(a) = set(arc.clone(), "start_angle", "1cm") else {
            unreachable!()
        };
        assert_eq!(a.start_angle, 0.0, "a length is no angle");
    }
    // A drawing that shows grads reads a plain number in grads.
    let _units = units(4, 2);
    let EntityType::Arc(a) = set(arc, "start_angle", "50") else {
        unreachable!()
    };
    assert!((a.start_angle - 45f64.to_radians()).abs() < 1e-12);
}

#[test]
fn a_factor_row_refuses_a_unit_name() {
    let _units = units(4, 0);
    let text = EntityType::Text(Box::new(Text {
        width_factor: 1.0,
        height: 2.5,
        ..Default::default()
    }));
    let EntityType::Text(t) = set(text.clone(), "width_factor", "=3/2") else {
        unreachable!()
    };
    assert_eq!(t.width_factor, 1.5);
    let EntityType::Text(t) = set(text, "width_factor", "2m") else {
        unreachable!()
    };
    assert_eq!(t.width_factor, 1.0);
}

#[test]
fn the_iso_pen_width_is_a_pen_size_in_any_drawing() {
    // A drawing in inches: `0.50 mm` is still a pen width of 0.5.
    let _units = units(1, 0);
    let hatch = EntityType::Hatch(Box::new(Hatch {
        pattern_scale: 1.0,
        ..Default::default()
    }));
    let EntityType::Hatch(h) = set(hatch, "iso_pen_width", "0.50 mm") else {
        unreachable!()
    };
    assert_eq!(h.pattern_scale, 0.5);
}

#[test]
fn an_insert_reads_scales_as_factors_and_its_rotation_as_an_angle() {
    use document::entities::Insert;
    let _units = units(4, 0);
    let insert = EntityType::Insert(Box::new(Insert::new("B".to_string(), Vector3::ZERO)));
    let EntityType::Insert(i) = set(insert.clone(), "x_scale", "=3/2") else {
        unreachable!()
    };
    assert_eq!(i.x_scale(), 1.5);
    let EntityType::Insert(i) = set(insert.clone(), "x_scale", "2m") else {
        unreachable!()
    };
    assert_eq!(i.x_scale(), 1.0, "a scale has no unit");
    let EntityType::Insert(i) = set(insert.clone(), "rotation", "100g") else {
        unreachable!()
    };
    assert!((i.rotation - 90f64.to_radians()).abs() < 1e-12);
    let EntityType::Insert(i) = set(insert, "ins_x", "1cm") else {
        unreachable!()
    };
    assert_eq!(i.insert_point.x, 10.0);
}

#[test]
fn a_viewport_twist_is_an_angle_and_a_ucs_axis_has_no_unit() {
    use document::entities::Viewport;
    let _units = units(4, 2);
    let viewport = EntityType::Viewport(Box::default());
    let EntityType::Viewport(v) = set(viewport.clone(), "vp_twist", "50") else {
        unreachable!()
    };
    assert!(
        (v.twist_angle - 45f64.to_radians()).abs() < 1e-12,
        "50 grads"
    );
    let EntityType::Viewport(v) = set(viewport, "vp_ucs_xx", "1cm") else {
        unreachable!()
    };
    assert_eq!(
        v.ucs_x_axis.x,
        Viewport::default().ucs_x_axis.x,
        "an axis has no unit"
    );
}

#[test]
fn an_attribute_definition_reads_its_width_factor_and_height() {
    use document::entities::AttributeDefinition;
    let _units = units(4, 0);
    let definition = EntityType::AttributeDefinition(Box::new(AttributeDefinition {
        height: 2.5,
        width_factor: 1.0,
        ..Default::default()
    }));
    let EntityType::AttributeDefinition(d) = set(definition.clone(), "att_wf", "2m") else {
        unreachable!()
    };
    assert_eq!(d.width_factor, 1.0);
    let EntityType::AttributeDefinition(d) = set(definition, "att_h", "1cm") else {
        unreachable!()
    };
    assert_eq!(d.height, 10.0);
}

#[test]
fn a_light_reads_its_hotspot_as_an_angle_and_its_intensity_as_a_factor() {
    use document::entities::Light;
    let _units = units(4, 0);
    let light = EntityType::Light(Box::new(Light {
        intensity: 1.0,
        ..Default::default()
    }));
    let EntityType::Light(l) = set(light.clone(), "li_hotspot", "100g") else {
        unreachable!()
    };
    assert!((l.hotspot_angle - 90f64.to_radians()).abs() < 1e-12);
    let EntityType::Light(l) = set(light, "li_intensity", "2m") else {
        unreachable!()
    };
    assert_eq!(l.intensity, 1.0, "an intensity has no unit");
}

#[test]
fn a_multileader_reads_its_arrowhead_as_a_length_and_its_scale_as_a_factor() {
    let _units = units(4, 0);
    let leader = EntityType::MultiLeader(Box::default());
    let EntityType::MultiLeader(m) = set(leader.clone(), "arrowhead_size", "1cm") else {
        unreachable!()
    };
    assert_eq!(m.arrowhead_size, 10.0);
    let before = match &leader {
        EntityType::MultiLeader(m) => m.scale_factor,
        _ => unreachable!(),
    };
    let EntityType::MultiLeader(m) = set(leader, "scale_factor", "2m") else {
        unreachable!()
    };
    assert_eq!(m.scale_factor, before, "a scale has no unit");
}

#[test]
fn an_ellipse_takes_back_the_angles_its_rows_show() {
    let shown_from = EntityType::Ellipse(Box::new(Ellipse {
        start_parameter: 45f64.to_radians(),
        end_parameter: 180f64.to_radians(),
        ..Default::default()
    }));
    let mut misread = Vec::new();
    for (lunits, aunits, auprec) in FORMATS {
        let _formats = formats(lunits, aunits, auprec);
        // Typed into another ellipse, so a value refused shows as well.
        let mut ellipse = EntityType::Ellipse(Box::new(Ellipse::default()));
        let start = shown(&shown_from, "start_angle");
        let end = shown(&shown_from, "end_angle");
        apply_geom_prop(&mut ellipse, "start_angle", &start);
        apply_geom_prop(&mut ellipse, "end_angle", &end);
        let EntityType::Ellipse(e) = ellipse else {
            unreachable!()
        };
        for (text, read, wanted) in [
            (start, e.start_parameter, 45.0),
            (end, e.end_parameter, 180.0),
        ] {
            if (read - f64::to_radians(wanted)).abs() > 1e-4 {
                misread.push(format!(
                    "LUNITS {lunits} AUNITS {aunits}: `{text}` read as {}°, not {wanted}°",
                    read.to_degrees()
                ));
            }
        }
    }
    assert!(misread.is_empty(), "{misread:#?}");
}

#[test]
fn an_ellipse_takes_back_the_ratio_its_row_shows() {
    let shown_from = EntityType::Ellipse(Box::new(Ellipse {
        minor_axis_ratio: 0.25,
        ..Default::default()
    }));
    let mut misread = Vec::new();
    for (lunits, aunits, auprec) in FORMATS {
        let _formats = formats(lunits, aunits, auprec);
        let ratio = shown(&shown_from, "ratio");
        let EntityType::Ellipse(e) = set(EntityType::Ellipse(Box::new(Ellipse::default())), "ratio", &ratio)
        else {
            unreachable!()
        };
        if e.minor_axis_ratio != 0.25 {
            misread.push(format!(
                "LUNITS {lunits}: `{ratio}` read as {}, not 0.25",
                e.minor_axis_ratio
            ));
        }
    }
    assert!(misread.is_empty(), "{misread:#?}");
}

#[test]
fn a_point_cloud_takes_back_the_rotation_its_row_shows() {
    use super::extended::point_cloud_rotation_scale;
    use document::entities::{EntityCommon, ExtendedEntity, ExtendedEntityData, PointCloudExData};
    use document::Handle;
    let cloud = |degrees: f64| {
        let (sin, cos) = degrees.to_radians().sin_cos();
        EntityType::Extended(Box::new(ExtendedEntity {
            common: EntityCommon::new(),
            data: ExtendedEntityData::PointCloudEx(PointCloudExData {
                class_version: 1,
                extents_min: Vector3::ZERO,
                extents_max: Vector3::new(1.0, 1.0, 1.0),
                ucs_origin: Vector3::ZERO,
                ucs_x_direction: Vector3::new(cos, sin, 0.0),
                ucs_y_direction: Vector3::new(-sin, cos, 0.0),
                ucs_z_direction: Vector3::UNIT_Z,
                locked: false,
                definition_handle: Handle::NULL,
                reactor_handle: Handle::NULL,
                name: String::new(),
                show_intensity: false,
                show_cropping: true,
                hidden_scans: Vec::new(),
                hidden_regions: Vec::new(),
                stylization_type: 1,
                intensity_color_scheme: String::new(),
                current_color_scheme: String::new(),
                classification_color_scheme: String::new(),
                elevation_min: 0.0,
                elevation_max: 0.0,
                intensity_min: 0,
                intensity_max: 100,
                intensity_out_of_range_behavior: 1,
                elevation_out_of_range_behavior: 1,
                elevation_apply_to_fixed_range: false,
                intensity_as_gradient: true,
                elevation_as_gradient: false,
                croppings: Vec::new(),
            }),
        }))
    };
    let shown_from = cloud(30.0);
    let mut misread = Vec::new();
    for (lunits, aunits, auprec) in FORMATS {
        let _formats = formats(lunits, aunits, auprec);
        let rotation = shown(&shown_from, "ext_pcx_rotation");
        let EntityType::Extended(e) = set(cloud(0.0), "ext_pcx_rotation", &rotation) else {
            unreachable!()
        };
        let ExtendedEntityData::PointCloudEx(data) = &e.data else {
            unreachable!()
        };
        let (turned, _) = point_cloud_rotation_scale(data);
        if (turned - 30f64.to_radians()).abs() > 1e-4 {
            misread.push(format!(
                "AUNITS {aunits}: `{rotation}` read as {}°, not 30°",
                turned.to_degrees()
            ));
        }
    }
    assert!(misread.is_empty(), "{misread:#?}");
}

#[test]
fn factor_rows_take_back_the_values_they_show() {
    use document::entities::{AttributeDefinition, Helix, Insert};
    let insert = || EntityType::Insert(Box::new(Insert::new("B".to_string(), Vector3::ZERO)));
    let rows: [(EntityType, EntityType, &str, f64); 6] = [
        (
            EntityType::Text(Box::new(Text {
                width_factor: 0.25,
                ..Default::default()
            })),
            EntityType::Text(Box::new(Text::default())),
            "width_factor",
            0.25,
        ),
        (set(insert(), "x_scale", "0.25"), insert(), "x_scale", 0.25),
        (set(insert(), "y_scale", "0.25"), insert(), "y_scale", 0.25),
        (set(insert(), "z_scale", "0.25"), insert(), "z_scale", 0.25),
        (
            EntityType::Helix(Box::new(Helix {
                turns: 2.5,
                ..Default::default()
            })),
            EntityType::Helix(Box::default()),
            "turns",
            2.5,
        ),
        (
            EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                width_factor: 0.25,
                height: 2.5,
                ..Default::default()
            })),
            EntityType::AttributeDefinition(Box::new(AttributeDefinition {
                width_factor: 1.0,
                height: 2.5,
                ..Default::default()
            })),
            "att_wf",
            0.25,
        ),
    ];
    let read = |entity: &EntityType, field: &str| match (entity, field) {
        (EntityType::Text(t), _) => t.width_factor,
        (EntityType::Insert(i), "x_scale") => i.x_scale(),
        (EntityType::Insert(i), "y_scale") => i.y_scale(),
        (EntityType::Insert(i), _) => i.z_scale(),
        (EntityType::Helix(h), _) => h.turns,
        (EntityType::AttributeDefinition(d), _) => d.width_factor,
        _ => unreachable!(),
    };
    let mut misread = Vec::new();
    for (lunits, aunits, auprec) in FORMATS {
        let _formats = formats(lunits, aunits, auprec);
        for (shown_from, target, field, want) in &rows {
            let text = shown(shown_from, field);
            let got = read(&set(target.clone(), field, &text), field);
            if got != *want {
                misread.push(format!(
                    "LUNITS {lunits}: {field} `{text}` read as {got}, not {want}"
                ));
            }
        }
    }
    assert!(misread.is_empty(), "{misread:#?}");
}

#[test]
fn more_factor_rows_take_back_the_values_they_show() {
    use document::entities::{LeaderContentType, Light, MLine, MultiLeader, Ray};
    let ray = || {
        EntityType::Ray(Ray {
            direction: Vector3::new(0.25, 0.0, 0.0),
            ..Default::default()
        })
    };
    // The line spacing row shows for text content, the block scale row for
    // a block.
    let leader = |content: LeaderContentType, scale: f64, spacing: f64, block: f64| {
        let mut m = MultiLeader {
            content_type: content,
            scale_factor: scale,
            block_scale: Vector3::new(block, block, block),
            ..Default::default()
        };
        m.context.line_spacing_factor = spacing;
        // The context keeps the scale the block is drawn at.
        m.context.block_content_scale = m.block_scale;
        EntityType::MultiLeader(Box::new(m))
    };
    let (text, block) = (LeaderContentType::MText, LeaderContentType::Block);
    let rows: [(EntityType, EntityType, &str, f64); 6] = [
        (ray(), EntityType::Ray(Ray::default()), "ray_dx", 0.25),
        (
            EntityType::Light(Box::new(Light {
                intensity: 0.25,
                ..Default::default()
            })),
            EntityType::Light(Box::default()),
            "li_intensity",
            0.25,
        ),
        (
            EntityType::MLine(Box::new(MLine {
                scale_factor: 0.25,
                ..Default::default()
            })),
            EntityType::MLine(Box::new(MLine {
                scale_factor: 1.0,
                ..Default::default()
            })),
            "ml_scale",
            0.25,
        ),
        (
            leader(text, 0.25, 1.0, 1.0),
            leader(text, 1.0, 1.0, 1.0),
            "scale_factor",
            0.25,
        ),
        (
            leader(text, 1.0, 0.25, 1.0),
            leader(text, 1.0, 1.0, 1.0),
            "line_spacing",
            0.25,
        ),
        (
            leader(block, 1.0, 1.0, 0.25),
            leader(block, 1.0, 1.0, 1.0),
            "block_scale",
            0.25,
        ),
    ];
    let read = |entity: &EntityType, field: &str| match (entity, field) {
        (EntityType::Ray(r), _) => r.direction.x,
        (EntityType::Light(l), _) => l.intensity,
        (EntityType::MLine(m), _) => m.scale_factor,
        (EntityType::MultiLeader(m), "scale_factor") => m.scale_factor,
        (EntityType::MultiLeader(m), "line_spacing") => m.context.line_spacing_factor,
        (EntityType::MultiLeader(m), _) => m.block_scale.x,
        _ => unreachable!(),
    };
    let mut misread = Vec::new();
    for (lunits, aunits, auprec) in FORMATS {
        let _formats = formats(lunits, aunits, auprec);
        for (shown_from, target, field, want) in &rows {
            let text = shown(shown_from, field);
            let got = read(&set(target.clone(), field, &text), field);
            if (got - want).abs() > 1e-9 {
                misread.push(format!(
                    "LUNITS {lunits}: {field} `{text}` read as {got}, not {want}"
                ));
            }
        }
    }
    assert!(misread.is_empty(), "{misread:#?}");
}

/// Objects with number rows of every kind, for the row kind check below.
fn objects_with_number_rows() -> Vec<EntityType> {
    use document::entities::*;
    let mut line = Line::new();
    line.end = Vector3::new(10.0, 0.0, 0.0);
    let mut circle = Circle::new();
    circle.radius = 5.0;
    let mut arc = Arc::new();
    arc.radius = 5.0;
    arc.end_angle = 1.0;
    let mut ellipse = Ellipse::new();
    ellipse.major_axis = Vector3::new(10.0, 0.0, 0.0);
    ellipse.minor_axis_ratio = 0.5;
    let mut text = Text::new();
    text.value = "A".into();
    text.height = 2.5;
    let mut lwpolyline = LwPolyline::new();
    lwpolyline.add_point(document::types::Vector2::new(0.0, 0.0));
    lwpolyline.add_point(document::types::Vector2::new(10.0, 0.0));
    let mut hatch = Hatch::new();
    hatch.is_solid = false;
    vec![
        EntityType::Line(line),
        EntityType::Circle(circle),
        EntityType::Arc(arc),
        EntityType::Ellipse(Box::new(ellipse)),
        EntityType::Text(Box::new(text)),
        EntityType::LwPolyline(lwpolyline),
        EntityType::Hatch(Box::new(hatch)),
        EntityType::Insert(Box::new(Insert::new("B", Vector3::ZERO))),
        EntityType::Ray(Ray::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0))),
        EntityType::Point(Point::new()),
        EntityType::MText(Box::new(MText::new())),
        EntityType::Spline(Box::new(Spline::new())),
        EntityType::XLine(XLine::new(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0))),
        EntityType::Solid(Box::new(Solid::new(
            Vector3::ZERO,
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::new(0.0, 1.0, 0.0),
            Vector3::new(1.0, 1.0, 0.0),
        ))),
        EntityType::Face3D(Box::new(Face3D::new(
            Vector3::ZERO,
            Vector3::new(1.0, 0.0, 0.0),
            Vector3::new(1.0, 1.0, 0.0),
            Vector3::new(0.0, 1.0, 0.0),
        ))),
        EntityType::Leader(Box::new(Leader::new())),
        EntityType::MultiLeader(Box::new(MultiLeader::new())),
        EntityType::Tolerance(Box::new(Tolerance::new())),
        EntityType::Viewport(Box::new(Viewport::new())),
        EntityType::AttributeDefinition(Box::new(AttributeDefinition::new(
            "TAG".into(),
            "Prompt".into(),
            String::new(),
        ))),
        EntityType::Helix(Box::new(Helix::new())),
        EntityType::MLine(Box::new(MLine::new())),
        EntityType::Shape(Box::new(Shape::new())),
        EntityType::Polyline2D(Box::new(Polyline2D::new())),
    ]
}

/// A number row checks typed text with the kind its object reads: text of
/// another kind (an angle in a length row, a length in an angle or factor
/// row) changes nothing, so the row's red edge never marks a value the
/// object would take.
#[test]
fn a_number_row_checks_the_kind_its_object_reads() {
    use super::common::PropKind;
    let _units = units(4, 0);
    let mut wrong = Vec::new();
    let mut checked = 0;
    for entity in objects_with_number_rows() {
        let rows: Vec<_> = entity
            .geometry_properties(&[])
            .into_iter()
            .flat_map(|section| section.props)
            .filter_map(|row| match row.value {
                PropValue::EditNumber(_, kind) => Some((row.field, kind)),
                _ => None,
            })
            .collect();
        for (field, kind) in rows {
            let others: &[&str] = match kind {
                PropKind::Length => &["37d"],
                PropKind::Angle => &["37mm"],
                PropKind::Factor => &["37mm", "37d"],
            };
            checked += 1;
            for other in others {
                if set(entity.clone(), field, other) != entity {
                    wrong.push(format!("{field} ({kind:?}) took {other}"));
                }
            }
        }
    }
    // The objects above show about 150 number rows.
    assert!(checked > 100, "only {checked} number rows checked");
    assert!(wrong.is_empty(), "{wrong:#?}");
}
