//! BSCALE from its first prompt to the line it hands to the application.

use document::Handle;

use super::bscale::{new_scale, BScaleCommand};
use crate::command::{CadCommand, CmdResult};

/// The line sent after `answers`; an empty answer is Enter.
fn applied(answers: &[&str]) -> String {
    let mut command = BScaleCommand::new(vec![Handle::new(0x1A), Handle::new(0x2B)]);
    let (last, first) = answers.split_last().expect("an answer");
    for answer in first {
        assert!(matches!(command.on_text_input(answer), Some(CmdResult::NeedPoint)), "{answer}");
    }
    match command.on_text_input(last) {
        Some(CmdResult::Dispatch(line)) => line,
        _ => panic!("{last:?} did not end the command"),
    }
}

#[test]
fn a_uniform_factor_scales_every_axis() {
    assert_eq!(applied(&["A", "2.5"]), "_BSCALEAPPLY A 2.5 2.5 2.5 1A,2B");
    assert_eq!(applied(&["_RELATIVE", "-1"]), "_BSCALEAPPLY R -1 -1 -1 1A,2B");
    // Enter twice: absolute, factor 1.
    assert_eq!(applied(&["", ""]), "_BSCALEAPPLY A 1 1 1 1A,2B");
}

#[test]
fn xyz_asks_each_axis_and_enter_repeats_the_x_scale() {
    assert_eq!(applied(&["R", "XYZ", "2", "3", "4"]), "_BSCALEAPPLY R 2 3 4 1A,2B");
    assert_eq!(applied(&["A", "xyz", "2", "3", ""]), "_BSCALEAPPLY A 2 3 2 1A,2B");
    assert_eq!(applied(&["A", "XYZ", "", "", "5"]), "_BSCALEAPPLY A 1 1 5 1A,2B");
}

#[test]
fn a_refused_answer_keeps_the_prompt() {
    let mut command = BScaleCommand::new(vec![Handle::new(1)]);
    let refuse = |command: &mut BScaleCommand, text: &str| {
        let asked = command.prompt();
        assert!(matches!(command.on_text_input(text), Some(CmdResult::ReportError(_))), "{text}");
        assert_eq!(command.prompt(), asked);
    };
    refuse(&mut command, "FIT");
    let _ = command.on_text_input("A");
    refuse(&mut command, "0");
    refuse(&mut command, "wide");
    assert!(matches!(
        command.on_text_input("2"),
        Some(CmdResult::Dispatch(line)) if line == "_BSCALEAPPLY A 2 2 2 1"
    ));
}

#[test]
fn an_absolute_scale_keeps_a_mirrored_axis_mirrored() {
    assert_eq!(new_scale(-3.0, 2.0, false), -2.0);
    assert_eq!(new_scale(3.0, 2.0, false), 2.0);
    assert_eq!(new_scale(-3.0, 2.0, true), -6.0);
}
