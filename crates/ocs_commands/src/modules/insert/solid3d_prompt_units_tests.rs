//! The SWEEP and LOFT prompt defaults follow the drawing's units: lengths in
//! LUNITS, angles in AUNITS, and scale factors and magnitudes at LUPREC.

use super::*;
use crate::entities::common::{set_unit_context, unit_context, UnitContext};

/// `prompt` in a drawing with architectural lengths to 1/4" (LUNITS 4,
/// LUPREC 2), angles in degrees, minutes and seconds (AUNITS 1, AUPREC 0)
/// and DIMZIN 0, which a dimension uses to drop zero inches (`1'`) but a
/// prompt default does not (`1'-0"`).
/// The thread's own unit settings come back afterwards.
fn in_drawing_units(prompt: impl FnOnce() -> String) -> String {
    let saved = unit_context();
    set_unit_context(UnitContext {
        lunits: 4,
        luprec: 2,
        aunits: 1,
        auprec: 0,
        dimzin: 0,
        ..saved
    });
    let text = prompt();
    set_unit_context(saved);
    text
}

#[test]
fn sweep_defaults_follow_the_drawing_units() {
    let mut command = SweepCommand::new([0.0; 4], 4);
    command.options.scale = 1.5;
    command.options.twist_angle = 45f64.to_radians();
    command.reference_length = 12.0;
    command.end_length = 6.0;
    let cases = [
        (
            SweepStep::Scale,
            "SWEEP  Enter scale factor or [Reference/Expression]<1.50>:",
        ),
        (
            SweepStep::Twist,
            "SWEEP  Enter twist angle or allow banking for a non-planar sweep path [Bank/EXpression]<45d>:",
        ),
        (
            SweepStep::ReferenceLength,
            "SWEEP  Specify start reference length <1'-0\">:",
        ),
        (SweepStep::NewLength, "SWEEP  Specify end reference length <6\">:"),
    ];
    for (step, expected) in cases {
        command.step = step;
        assert_eq!(in_drawing_units(|| command.prompt()), expected);
    }
}

#[test]
fn loft_defaults_follow_the_drawing_units() {
    let mut command = LoftCommand::new([0.0; 4], 4, ExtrudeMode::Solid, Vec::new(), Vec::new());
    let options = &mut command.state.options;
    options.start_draft_angle = 90f64.to_radians();
    options.end_draft_angle = 45f64.to_radians();
    options.start_magnitude = 2.5;
    options.end_magnitude = 1.0;
    options.start_bulge = 0.5;
    options.end_bulge = 1.0;
    let cases = [
        (LoftStep::StartDraft, "LOFT  Start draft angle <90d>:"),
        (LoftStep::EndDraft, "LOFT  End draft angle <45d>:"),
        (LoftStep::StartMagnitude, "LOFT  Start magnitude <2.50>:"),
        (LoftStep::EndMagnitude, "LOFT  End magnitude <1.00>:"),
        (
            LoftStep::StartBulge,
            "LOFT  Start point bulge magnitude <0.50>:",
        ),
        (
            LoftStep::EndBulge,
            "LOFT  End point bulge magnitude <1.00>:",
        ),
    ];
    for (step, expected) in cases {
        command.state.step = step;
        assert_eq!(in_drawing_units(|| command.prompt()), expected);
    }
}
