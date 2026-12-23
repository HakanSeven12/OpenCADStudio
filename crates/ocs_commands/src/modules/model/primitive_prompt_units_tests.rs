//! The prompt defaults of CONE, PYRAMID, SPHERE, TORUS and WEDGE follow the
//! drawing's LUNITS and LUPREC, not a fixed four decimals.

use super::*;
use crate::entities::common::{set_unit_context, unit_context, UnitContext};

/// Architectural lengths to 1/16".
fn architectural() -> UnitContext {
    UnitContext {
        lunits: 4,
        luprec: 4,
        ..unit_context()
    }
}

/// The prompt of `command` in an architectural drawing; the thread's own
/// unit settings come back afterwards.
fn prompt_in_architectural(command: &PrimitiveCommand) -> String {
    let saved = unit_context();
    set_unit_context(architectural());
    let prompt = command.prompt();
    set_unit_context(saved);
    prompt
}

#[test]
fn cone_defaults_follow_lunits() {
    // The fields are set on the command, not in the remembered defaults,
    // because other tests change those at the same time.
    let mut command = PrimitiveCommand::new("CONE");
    command.cone_defaults.base_x_radius = 18.0;
    command.cone_defaults.height = 30.0;
    command.cone_defaults.top_radius = 6.0;
    let cases = [
        (
            ConeStep::BaseRadius,
            "CONE  Specify base radius or [Diameter] <1'-6\">:",
        ),
        (
            ConeStep::BaseDiameter,
            "CONE  Specify base diameter <3'-0\">:",
        ),
        (
            ConeStep::EllipseCenterFirstAxis(DVec3::ZERO),
            "CONE  Specify distance to first axis <1'-6\">:",
        ),
        (
            ConeStep::Height,
            "CONE  Specify height or [2Point/Axis endpoint/Top radius] <2'-6\">:",
        ),
        (
            ConeStep::HeightAfterTopRadius,
            "CONE  Specify height or [2Point/Axis endpoint] <2'-6\">:",
        ),
        (ConeStep::TopRadius, "CONE  Specify top radius <6\">:"),
    ];
    for (step, expected) in cases {
        command.cone_step = step;
        assert_eq!(prompt_in_architectural(&command), expected);
    }
}

#[test]
fn pyramid_defaults_follow_lunits() {
    let mut command = PrimitiveCommand::new("PYRAMID");
    command.pyramid_defaults.displayed_base_radius = 18.0;
    command.pyramid_defaults.height = 30.0;
    command.pyramid_defaults.displayed_top_radius = 6.0;
    command.pyramid_type = PyramidType::Inscribed;
    let cases = [
        (
            PyramidStep::BaseRadius,
            "PYRAMID  Specify base radius or [Circumscribed] <1'-6\">:",
        ),
        (
            PyramidStep::Height,
            "PYRAMID  Specify height or [2Point/Axis endpoint/Top radius] <2'-6\">:",
        ),
        (
            PyramidStep::HeightAfterTopRadius,
            "PYRAMID  Specify height or [2Point/Axis endpoint] <2'-6\">:",
        ),
        (PyramidStep::TopRadius, "PYRAMID  Specify top radius <6\">:"),
    ];
    for (step, expected) in cases {
        command.pyramid_step = step;
        assert_eq!(prompt_in_architectural(&command), expected);
    }
    command.pyramid_type = PyramidType::Circumscribed;
    command.pyramid_step = PyramidStep::BaseRadius;
    assert_eq!(
        prompt_in_architectural(&command),
        "PYRAMID  Specify base radius or [Inscribed] <1'-6\">:"
    );
}

#[test]
fn sphere_defaults_follow_lunits() {
    let mut command = PrimitiveCommand::new("SPHERE");
    command.sphere_default_radius = 18.0;
    command.sphere_step = SphereStep::Radius(DVec3::ZERO);
    assert_eq!(
        prompt_in_architectural(&command),
        "SPHERE  Specify radius or [Diameter] <1'-6\">:"
    );
    command.sphere_step = SphereStep::Diameter(DVec3::ZERO);
    assert_eq!(
        prompt_in_architectural(&command),
        "SPHERE  Specify diameter <3'-0\">:"
    );
}

#[test]
fn torus_defaults_follow_lunits() {
    let mut command = PrimitiveCommand::new("TORUS");
    command.torus_defaults.major_radius = 18.0;
    command.torus_defaults.minor_radius = 3.0;
    let tube = (DVec3::ZERO, 18.0);
    let cases = [
        (
            TorusStep::Radius(DVec3::ZERO),
            "TORUS  Specify radius or [Diameter] <1'-6\">:",
        ),
        (
            TorusStep::Diameter(DVec3::ZERO),
            "TORUS  Specify diameter <3'-0\">:",
        ),
        (
            TorusStep::TubeRadius {
                center: tube.0,
                major_radius: tube.1,
            },
            "TORUS  Specify tube radius or [2Point/Diameter] <3\">:",
        ),
        (
            TorusStep::TubeDiameter {
                center: tube.0,
                major_radius: tube.1,
            },
            "TORUS  Specify tube diameter <6\">:",
        ),
    ];
    for (step, expected) in cases {
        command.torus_step = step;
        assert_eq!(prompt_in_architectural(&command), expected);
    }
}

#[test]
fn wedge_height_default_follows_lunits() {
    let saved = LAST_WEDGE_HEIGHT.get();
    LAST_WEDGE_HEIGHT.set(30f64.to_bits());
    let mut command = PrimitiveCommand::new("WEDGE");
    command.box_step = BoxStep::Height;
    let prompt = prompt_in_architectural(&command);
    LAST_WEDGE_HEIGHT.set(saved);
    assert_eq!(prompt, "WEDGE  Specify height or [2Point] <2'-6\">:");
}

#[test]
fn a_new_cone_or_pyramid_is_pointed_after_a_truncated_one() {
    cone_defaults().lock().unwrap().top_radius = 5.0;
    pyramid_defaults().lock().unwrap().displayed_top_radius = 5.0;
    assert_eq!(PrimitiveCommand::new("CONE").cone_top_radius, 0.0);
    assert_eq!(PrimitiveCommand::new("PYRAMID").pyramid_top_radius, 0.0);
    // Other tests share the remembered values.
    cone_defaults().lock().unwrap().top_radius = 0.0;
    pyramid_defaults().lock().unwrap().displayed_top_radius = 0.0;
}
