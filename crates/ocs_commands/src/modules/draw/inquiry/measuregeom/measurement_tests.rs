use super::*;
use crate::entities::common::{set_unit_context, unit_context};
use document::{
    entities::{Arc, Circle, Line},
    types::Vector3,
};

fn units() {
    let mut context = unit_context();
    context.lunits = 2;
    context.luprec = 4;
    context.auprec = 2;
    set_unit_context(context);
}
fn result(result: CmdResult) -> String {
    match result {
        CmdResult::Measurement(text) | CmdResult::ReportMeasurement(text) => text,
        _ => panic!("expected measurement"),
    }
}
fn pick(command: &mut MeasureGeomCommand, entity: EntityType, id: u64) -> CmdResult {
    if let Some(c) = command.pick_injection_mut() {
        c.inject_picked_entity(entity);
    }
    command.on_entity_pick(Handle::new(id), DVec3::ZERO)
}
fn line(end: Vector3) -> EntityType {
    EntityType::Line(Line::from_points(Vector3::ZERO, end))
}

#[test]
fn curve_reach_is_never_past_the_curve() {
    const FAR: f64 = f64::INFINITY;
    let c = DVec3::new(100.0, 200.0, 0.0);
    let reach = |a: (f64, f64), b: (f64, f64), axis: usize| {
        let at = |(x, y): (f64, f64)| c + DVec3::new(x, y, 0.0);
        MeasureGeomCommand::curve_reach([[at(a), at(b)]].into_iter(), c, axis)
    };
    // Each piece is 6 or 10 long, so the curve stays within 3 or 5 of it.
    for (a, b, across, along) in [
        ((10.0, -3.0), (10.0, 3.0), [FAR, 7.0], [FAR; 2]),
        ((-10.0, 3.0), (-10.0, -3.0), [7.0, FAR], [FAR; 2]),
        ((10.0, 2.0), (18.0, 8.0), [FAR, 5.0], [FAR; 2]),
        ((10.0, -2.0), (18.0, -8.0), [FAR, 5.0], [FAR; 2]),
        ((10.0, 6.0), (18.0, 12.0), [FAR; 2], [FAR; 2]),
        ((10.0, -6.0), (18.0, -12.0), [FAR; 2], [FAR; 2]),
        ((-3.0, 10.0), (3.0, 10.0), [FAR; 2], [FAR, 7.0]),
        ((1.0, 1.0), (7.0, 1.0), [0.0, 0.0], [0.0, 0.0]),
    ] {
        assert_eq!(reach(a, b, 0), across, "{a:?} {b:?}");
        assert_eq!(reach(a, b, 1), along, "{a:?} {b:?}");
    }
}

/// Close goes back to the first point itself, not to the spot under it; an
/// arc, which lies level, does not get there (#6402).
#[test]
fn a_closed_chain_ends_at_its_first_point_in_space() {
    units();
    let chain = |keywords: &[&str]| {
        let mut command = MeasureGeomCommand::new();
        command.start("Distance");
        command.multiple = true;
        for [x, y, z] in [[0.0, 0.0, 0.0], [6.0, 0.0, 8.0], [6.0, 8.0, 8.0]] {
            command.push_point(DVec3::new(x, y, z));
        }
        keywords.iter().map(|word| command.chain_text(word).unwrap()).last().unwrap()
    };
    // 10 + 8 + the way back: 6, 8 and 8, so the square root of 164.
    let text = result(chain(&["C"]));
    assert!(text.contains("30.8062"), "{text}");
    assert!(matches!(chain(&["A", "CL"]), CmdResult::ReportError(_)));
}

#[test]
fn region_radius_uses_the_hovered_and_picked_boundary() {
    units();
    use ocs_geom::geom2d::{Circle as KernelCircle, Curve};
    let region = crate::scene::model::presspull_model::region_from_loops(
        &[
            vec![Curve::Circle(KernelCircle {
                centre: [0.0, 0.0],
                radius: 10.0,
            })],
            vec![Curve::Circle(KernelCircle {
                centre: [0.0, 0.0],
                radius: 2.0,
            })],
        ],
        WorkingPlane::default(),
    )
    .unwrap();
    let before = format!("{region:?}");
    let mut command = MeasureGeomCommand::radius();
    let handle = Handle::new(1);
    if let Some(c) = command.hover_entity_mut() {
        c.inject_hover_entity(handle, region.clone());
    }
    for radius in [10.0, 2.0] {
        let point = DVec3::X * radius;
        let _ = command.hover_entity_mut().map_or(vec![], |c| c.on_hover_entity(handle, point));
        assert_eq!(
            command.live_readout().and_then(|c| c.measurement_readout(point)),
            Some(MeasureGeomCommand::radius_msg(radius))
        );
        if let Some(c) = command.pick_injection_mut() {
            c.inject_picked_entity(region.clone());
        }
        assert_eq!(
            result(command.on_entity_pick(handle, point)),
            MeasureGeomCommand::radius_msg(radius)
        );
    }
    assert_eq!(format!("{region:?}"), before);
    let _ = command.hover_entity_mut().map_or(vec![], |c| c.on_hover_entity(Handle::NULL, DVec3::ZERO));
    assert!(command.live_readout().and_then(|c| c.measurement_readout(DVec3::ZERO)).is_none());
}

#[test]
fn radius_circle_and_arc_respect_length_precision() {
    units();
    for entity in [
        EntityType::Circle(Circle::from_coords(500000.0, 100000.0, 0.0, 2.34567)),
        EntityType::Arc(Arc::from_center_radius_angles(
            Vector3::ZERO,
            2.34567,
            0.0,
            std::f64::consts::FRAC_PI_2,
        )),
    ] {
        let text = result(pick(&mut MeasureGeomCommand::radius(), entity, 1));
        assert!(text.contains("2.3457"), "{text}");
        assert!(text.contains("4.6913"), "{text}");
    }
}

#[test]
fn radius_rejects_invalid_entities_and_stale_injection() {
    let mut command = MeasureGeomCommand::radius();
    assert!(matches!(
        pick(&mut command, line(Vector3::UNIT_X), 1),
        CmdResult::ReportError(_)
    ));
    for radius in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        assert!(matches!(
            pick(
                &mut command,
                EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, radius)),
                1
            ),
            CmdResult::ReportError(_)
        ));
    }
    if let Some(c) = command.pick_injection_mut() {
        c.inject_picked_entity(EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 2.0)));
    }
    assert!(matches!(
        command.on_entity_pick(Handle::NULL, DVec3::ZERO),
        CmdResult::NeedPoint
    ));
    assert!(matches!(
        command.on_entity_pick(Handle::new(2), DVec3::ZERO),
        CmdResult::ReportError(_)
    ));
}

#[test]
fn known_angles_extreme_scales_and_degenerate_rays() {
    for degrees in [0.0_f64, 30.0, 45.0, 90.0, 135.0, 180.0] {
        let radians = degrees.to_radians();
        let ray = DVec3::new(radians.cos(), radians.sin(), 0.0);
        for scale in [1e-200, 1.0, 1e200] {
            let actual =
                MeasureGeomCommand::angle_degrees(DVec3::X * scale, ray * scale).unwrap();
            assert!((actual - degrees).abs() < 1e-10);
        }
    }
    assert_eq!(
        MeasureGeomCommand::angle_degrees(DVec3::X, DVec3::Z),
        Some(90.0)
    );
    assert_eq!(
        MeasureGeomCommand::angle_degrees(DVec3::ZERO, DVec3::X),
        None
    );
    assert_eq!(
        MeasureGeomCommand::angle_degrees(DVec3::NAN, DVec3::X),
        None
    );
}

#[test]
fn invalid_angle_points_do_not_advance_and_survey_precision_is_retained() {
    units();
    let mut command = MeasureGeomCommand::angle();
    command.on_enter();
    let vertex = DVec3::new(500000.001, 600000.002, 100.0);
    assert!(matches!(
        command.on_point(DVec3::NAN),
        CmdResult::ReportError(_)
    ));
    assert!(command.points.is_empty());
    command.on_point(vertex);
    assert!(matches!(
        command.on_point(vertex),
        CmdResult::ReportError(_)
    ));
    assert_eq!(command.points.len(), 1);
    command.on_point(vertex + DVec3::X * 0.001);
    assert!(matches!(
        command.on_point(vertex),
        CmdResult::ReportError(_)
    ));
    assert_eq!(command.points.len(), 2);
    assert!(result(command.on_point(vertex + DVec3::Y * 0.001)).contains("90.00°"));
}

#[test]
fn angle_preview_two_rays_and_live_value() {
    units();
    let mut command = MeasureGeomCommand::angle();
    command.on_enter();
    command.on_point(DVec3::ZERO);
    assert!(command.live_readout().and_then(|c| c.measurement_readout(DVec3::Y)).is_none());
    command.on_point(DVec3::X);
    assert!(command
        .live_readout().and_then(|c| c.measurement_readout(DVec3::Y))
        .unwrap()
        .contains("90.00°"));
    assert!(command
        .live_readout().and_then(|c| c.measurement_readout(DVec3::X + DVec3::Y))
        .unwrap()
        .contains("45.00°"));
    assert_eq!(
        command.on_mouse_move(DVec3::Y).unwrap().points,
        vec![[1.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.0, 1.0, 0.0]]
    );
}

#[test]
fn two_lines_smaller_angle_and_invalid_selections() {
    units();
    let mut command = MeasureGeomCommand::angle();
    assert!(command.needs_entity_pick());
    assert!(matches!(
        pick(&mut command, line(Vector3::ZERO), 1),
        CmdResult::ReportError(_)
    ));
    assert!(matches!(
        pick(&mut command, line(Vector3::UNIT_X), 1),
        CmdResult::NeedPoint
    ));
    assert!(matches!(
        pick(
            &mut command,
            EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 1.0)),
            2
        ),
        CmdResult::ReportError(_)
    ));
    assert!(
        result(pick(&mut command, line(Vector3::new(-1.0, -1.0, 0.0)), 2)).contains("45.00°")
    );
    assert_eq!(
        MeasureGeomCommand::line_angle(DVec3::X, -DVec3::X),
        Some(0.0)
    );
}

#[test]
fn hover_clears_on_miss_without_completing_measurement() {
    units();
    let mut command = MeasureGeomCommand::radius();
    let handle = Handle::new(5);
    assert!(command.hover_entity().is_some_and(|c| c.wants_hover_entity(handle)));
    if let Some(c) = command.hover_entity_mut() {
        c.inject_hover_entity(
            handle,
            EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 2.0)),
        );
    }
    let _ = command.hover_entity_mut().map_or(vec![], |c| c.on_hover_entity(handle, DVec3::ZERO));
    assert!(command
        .live_readout().and_then(|c| c.measurement_readout(DVec3::ZERO))
        .unwrap()
        .contains("2.0000"));
    assert!(!command.hover_entity().is_some_and(|c| c.wants_hover_entity(handle)));
    assert!(command.picked.is_none());
    let _ = command.hover_entity_mut().map_or(vec![], |c| c.on_hover_entity(Handle::NULL, DVec3::ZERO));
    assert!(command.live_readout().and_then(|c| c.measurement_readout(DVec3::ZERO)).is_none());
    if let Some(c) = command.hover_entity_mut() {
        c.inject_hover_entity(handle, line(Vector3::UNIT_X));
    }
    assert!(command.live_readout().and_then(|c| c.measurement_readout(DVec3::ZERO)).is_none());
}

#[test]
fn measuregeom_all_four_modes_remain_available() {
    units();
    assert_eq!(MeasureGeomCommand::new().options().len(), 10);
    let mut command = MeasureGeomCommand::new();
    command.on_text_input("D");
    command.on_point(DVec3::ZERO);
    assert!(result(command.on_point(DVec3::new(3.0, 4.0, 0.0))).contains("5.0000"));
    let mut command = MeasureGeomCommand::new();
    command.on_text_input("AR");
    for p in [DVec3::ZERO, DVec3::X * 4.0, DVec3::Y * 3.0] {
        command.on_point(p);
    }
    let text = result(command.on_enter());
    assert!(text.contains("6.0000") && text.contains("12.0000"));
    let mut command = MeasureGeomCommand::new();
    command.on_text_input("A");
    // Angle opens on the object prompt; Enter goes to the vertex.
    command.on_enter();
    command.on_point(DVec3::ZERO);
    command.on_point(DVec3::X);
    assert!(result(command.on_point(DVec3::Y)).contains("90.00°"));
    let mut command = MeasureGeomCommand::new();
    command.on_text_input("R");
    assert!(result(pick(
        &mut command,
        EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 3.0)),
        1
    ))
    .contains("3.0000"));
}

/// The typed chord is read from the X axis, not from ANGBASE, so the
/// default is too.
#[test]
fn chord_direction_default_follows_aunits() {
    use crate::modules::prompt_units_test_support::{in_drawing_units, plain, with_angbase_90};
    let mut command = MeasureGeomCommand::new();
    command.arc_sub = Sub::ArcRadiusAngleDir { r: 1.0, angle: 1.0 };
    command.tangent = Some(Vec2::Y);
    for text in [
        in_drawing_units(|| command.arc_prompt()),
        with_angbase_90(|| command.arc_prompt()),
    ] {
        assert!(plain(&text).ends_with("<90d>:"), "{text}");
    }
}
