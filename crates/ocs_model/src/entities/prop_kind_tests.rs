//! A value typed in a Properties row is read with the row's kind: a length
//! takes unit names, an angle is in the drawing's angle unit unless one is
//! named, and a factor takes arithmetic only.

use super::common::{set_unit_context, unit_context, UnitContext};
use super::dispatch::apply_geom_prop;
use document::entities::{Arc, Circle, Hatch, Text};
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
    let text = EntityType::Text(Text {
        width_factor: 1.0,
        height: 2.5,
        ..Default::default()
    });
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
    let insert = EntityType::Insert(Insert::new("B".to_string(), Vector3::ZERO));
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
    let definition = EntityType::AttributeDefinition(AttributeDefinition {
        height: 2.5,
        width_factor: 1.0,
        ..Default::default()
    });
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
