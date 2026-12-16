//! The MLEADERALIGN spacing and the MLEADERCOLLECT wrap width follow
//! LUNITS.

use super::*;
use crate::modules::prompt_units_test_support::{in_drawing_units, plain};

#[test]
fn mleaderalign_spacing_follows_lunits() {
    let mut command = MLeaderAlignCommand::new();
    command.spacing = 18.0;
    command.step = AlignStep::Spacing;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("1'-6\""), "{text}");
}

#[test]
fn mleadercollect_wrap_width_follows_lunits() {
    let mut command = MLeaderCollectCommand::new();
    command.layout = MLeaderCollectLayout::Wrap(30.0);
    command.step = CollectStep::WrapWidth;
    let text = plain(&in_drawing_units(|| command.prompt()));
    assert!(text.contains("2'-6\""), "{text}");
}

#[test]
fn mleaderalign_mode_line_spacing_follows_lunits() {
    let mut command = MLeaderAlignCommand::new();
    command.mode = MLeaderAlignMode::Spacing;
    command.spacing = 18.0;
    let text = plain(&in_drawing_units(|| command.mode_line()));
    assert!(text.contains("1'-6\""), "{text}");
}
