//! The DVIEW twist default shows every place AUPREC asks for.

use super::*;
use crate::entities::common::{set_unit_context, unit_context, UnitContext};

#[test]
fn dview_twist_shows_every_aunits_place() {
    let mut command = DviewCommand::new(45f64.to_radians());
    command.twist_prompt = true;
    let saved = unit_context();
    // Decimal degrees to two places; a zero suppression setting must not
    // drop the places a prompt default shows.
    set_unit_context(UnitContext {
        aunits: 0,
        auprec: 2,
        dimzin: 8,
        ..saved
    });
    let text = command.prompt();
    set_unit_context(saved);
    assert_eq!(text, "DVIEW  Specify view twist angle <45.00>:");
}
