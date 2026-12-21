//! What a slot nobody drew gives back: everything, only its render targets
//! (soon after it stops drawing, and for good while it is a viewport of the
//! layout on screen that is off the canvas), or nothing.

use super::{idle_release, IdleRelease};

#[test]
fn what_an_idle_slot_gives_back() {
    use IdleRelease::{Everything, Keep, Targets};
    // (idle frames, urgent, off canvas, holds targets, holds uploads, expected, why)
    let cases = [
        (1, false, false, true, true, Keep, "a sibling widget may still draw it"),
        (2, false, false, true, true, Targets, "render targets go after two frames"),
        (63, false, false, true, true, Targets, "render targets go before the uploads"),
        (63, false, false, false, true, Keep, "parked, uploads not idle long enough"),
        (
            64,
            false,
            false,
            true,
            false,
            Everything,
            "released as before",
        ),
        (
            64,
            false,
            false,
            false,
            true,
            Everything,
            "a parked slot whose layout was left",
        ),
        (64, false, false, false, false, Keep, "nothing to give back"),
        (
            64,
            false,
            true,
            true,
            true,
            Targets,
            "off the canvas, device healthy",
        ),
        (64, false, true, false, true, Keep, "already parked"),
        (
            500,
            false,
            true,
            false,
            true,
            Keep,
            "parked and still off the canvas",
        ),
        (
            1,
            true,
            true,
            true,
            true,
            Keep,
            "a sibling widget may still draw it",
        ),
        (
            2,
            true,
            true,
            true,
            true,
            Everything,
            "memory pressure ignores the canvas",
        ),
        (
            2,
            true,
            false,
            false,
            true,
            Everything,
            "a parked slot under pressure",
        ),
        (2, true, false, false, false, Keep, "nothing to give back"),
    ];
    for (idle, urgent, off_canvas, targets, uploads, expected, why) in cases {
        assert_eq!(
            idle_release(idle, urgent, off_canvas, targets, uploads),
            expected,
            "idle {idle}, urgent {urgent}, off canvas {off_canvas}, targets {targets}, uploads {uploads}: {why}",
        );
    }
}
