//! The DIMDISTRIBUTE offset default follows LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn dim_distribute_offset_follows_lunits() {
    let mut command = DimDistributeCommand::new(6.0);
    command.offset_pending = true;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("6\""), "{text}");
}
