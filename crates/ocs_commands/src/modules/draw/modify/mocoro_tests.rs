use super::*;
use crate::command::PointStepDetails;

fn square() -> WireModel {
    WireModel::solid(
        "sq".into(),
        vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
        WireModel::CYAN,
        false,
    )
}

fn command() -> MocoroCommand {
    MocoroCommand::new(vec![Handle::new(1)], vec![square()])
}

fn keywords(cmd: &MocoroCommand) -> Vec<String> {
    cmd.options().into_iter().map(|o| o.keyword).collect()
}

fn transform_of(result: CmdResult) -> EntityTransform {
    match result {
        CmdResult::Edit(DocumentEdit::TransformSelectedContinue(handles, transform)) => {
            assert_eq!(handles, vec![Handle::new(1)]);
            transform
        }
        _ => panic!("expected a transform that keeps the command"),
    }
}

/// The first point of the selection's ghost at `pt`.
fn ghost_start(cmd: &mut MocoroCommand, pt: DVec3) -> [f32; 3] {
    let wires = cmd.on_preview_wires(pt);
    let ghost = wires
        .iter()
        .find(|w| w.name == "preview_sq")
        .expect("the selection's ghost");
    ghost.points[0]
}

#[test]
fn a_pick_moves_the_selection_and_the_base_point_follows() {
    let mut cmd = command();
    assert!(matches!(
        cmd.on_point(DVec3::new(1.0, 1.0, 0.0)),
        CmdResult::NeedPoint
    ));
    match transform_of(cmd.on_point(DVec3::new(4.0, 5.0, 0.0))) {
        EntityTransform::Translate(d) => assert_eq!(d, DVec3::new(3.0, 4.0, 0.0)),
        _ => panic!("expected a translation"),
    }
    // The next move measures from where the base point went.
    match transform_of(cmd.on_point(DVec3::new(6.0, 5.0, 0.0))) {
        EntityTransform::Translate(d) => assert_eq!(d, DVec3::new(2.0, 0.0, 0.0)),
        _ => panic!("expected a translation"),
    }
    assert_eq!(cmd.resolved_anchor(), Some(DVec3::new(6.0, 5.0, 0.0)));
}

#[test]
fn copy_mode_leaves_copies_and_keeps_the_base_point() {
    let mut cmd = command();
    cmd.on_point(DVec3::ZERO);
    assert!(matches!(cmd.on_text_input("C"), Some(CmdResult::NeedPoint)));
    for (pt, expected) in [
        (DVec3::new(10.0, 0.0, 0.0), 10.0),
        (DVec3::new(20.0, 0.0, 0.0), 20.0),
    ] {
        match cmd.on_point(pt) {
            CmdResult::Edit(DocumentEdit::CopySelected(handles, EntityTransform::Translate(d))) => {
                assert_eq!(handles, vec![Handle::new(1)]);
                assert_eq!(
                    d,
                    DVec3::new(expected, 0.0, 0.0),
                    "each copy is placed from the base point"
                );
            }
            _ => panic!("expected a copy"),
        }
    }
    assert_eq!(cmd.resolved_anchor(), Some(DVec3::ZERO));
    // Move goes back to moving the selection itself.
    cmd.on_text_input("M");
    assert!(matches!(
        cmd.on_point(DVec3::new(1.0, 0.0, 0.0)),
        CmdResult::Edit(DocumentEdit::TransformSelectedContinue(..))
    ));
}

#[test]
fn rotate_turns_about_the_base_point_and_returns_to_the_prompt() {
    let mut cmd = command();
    cmd.on_point(DVec3::new(2.0, 3.0, 0.0));
    assert!(matches!(cmd.on_text_input("R"), Some(CmdResult::NeedPoint)));
    assert!(keywords(&cmd).is_empty(), "the angle prompt has no options");
    match transform_of(cmd.on_point(DVec3::new(2.0, 8.0, 0.0))) {
        EntityTransform::Rotate {
            center,
            axis,
            angle_rad,
        } => {
            assert_eq!(center, DVec3::new(2.0, 3.0, 0.0));
            assert_eq!(axis, DVec3::Z);
            assert!((angle_rad - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        }
        _ => panic!("expected a rotation"),
    }
    assert!(
        keywords(&cmd).contains(&"R".to_string()),
        "back at the repeating prompt"
    );
    assert_eq!(
        cmd.resolved_anchor(),
        Some(DVec3::new(2.0, 3.0, 0.0)),
        "a turn keeps the base point"
    );
}

#[test]
fn a_typed_angle_rotates_by_that_angle() {
    let mut cmd = command();
    cmd.on_point(DVec3::ZERO);
    cmd.on_text_input("R");
    let expected = crate::entities::common::parse_typed_angle("30").expect("a typed angle");
    match transform_of(cmd.on_text_input("30").expect("the angle is taken")) {
        EntityTransform::Rotate { angle_rad, .. } => assert_eq!(angle_rad, expected),
        _ => panic!("expected a rotation"),
    }
}

#[test]
fn scale_takes_a_typed_or_picked_factor_and_refuses_zero_or_less() {
    let mut cmd = command();
    cmd.on_point(DVec3::new(1.0, 1.0, 0.0));
    cmd.on_text_input("S");
    assert!(cmd.on_text_input("0").is_none());
    assert!(cmd.on_text_input("-2").is_none());
    match transform_of(cmd.on_text_input("2").expect("the factor is taken")) {
        EntityTransform::Scale { center, factor } => {
            assert_eq!(center, DVec3::new(1.0, 1.0, 0.0));
            assert_eq!(factor, 2.0);
        }
        _ => panic!("expected a scale"),
    }
    cmd.on_text_input("S");
    assert!(
        matches!(
            cmd.on_point(DVec3::new(1.0, 1.0, 0.0)),
            CmdResult::NeedPoint
        ),
        "factor 0 is refused"
    );
    match transform_of(cmd.on_point(DVec3::new(4.0, 1.0, 0.0))) {
        EntityTransform::Scale { factor, .. } => assert_eq!(factor, 3.0),
        _ => panic!("expected a scale"),
    }
}

#[test]
fn the_preview_starts_from_where_the_earlier_steps_left_the_selection() {
    let mut cmd = command();
    cmd.on_point(DVec3::ZERO);
    cmd.on_point(DVec3::new(10.0, 0.0, 0.0));
    // The selection now starts at 10,0 with the base point there too: a
    // cursor 5 to the right shows it starting at 15,0.
    assert_eq!(
        ghost_start(&mut cmd, DVec3::new(15.0, 0.0, 0.0)),
        [15.0, 0.0, 0.0]
    );
    // Scaled by 2 about 10,0, the line now ends at 12,0.
    cmd.on_text_input("S");
    cmd.on_text_input("2");
    cmd.on_text_input("R");
    // A quarter turn about 10,0: the far end goes to 10,2.
    let wires = cmd.on_preview_wires(DVec3::new(10.0, 5.0, 0.0));
    let ghost = wires
        .iter()
        .find(|w| w.name == "preview_sq")
        .expect("the selection's ghost");
    let end = ghost.points[1];
    assert!(
        (end[0] - 10.0).abs() < 1e-5 && (end[1] - 2.0).abs() < 1e-5,
        "{end:?}"
    );
}

#[test]
fn base_picks_a_new_base_point_without_a_change_to_the_drawing() {
    let mut cmd = command();
    cmd.on_point(DVec3::ZERO);
    assert!(matches!(cmd.on_text_input("B"), Some(CmdResult::NeedPoint)));
    assert!(matches!(
        cmd.on_point(DVec3::new(5.0, 5.0, 0.0)),
        CmdResult::NeedPoint
    ));
    match transform_of(cmd.on_point(DVec3::new(6.0, 5.0, 0.0))) {
        EntityTransform::Translate(d) => assert_eq!(d, DVec3::new(1.0, 0.0, 0.0)),
        _ => panic!("expected a translation"),
    }
}

#[test]
fn undo_takes_back_one_step_at_a_time() {
    let mut cmd = command();
    cmd.on_point(DVec3::ZERO);
    assert!(
        !keywords(&cmd).contains(&"U".to_string()),
        "no Undo before a step"
    );
    assert!(cmd.on_text_input("U").is_none());
    cmd.on_point(DVec3::new(10.0, 0.0, 0.0));
    cmd.on_text_input("B");
    cmd.on_point(DVec3::new(50.0, 50.0, 0.0));
    // Undo of the new base point changes nothing in the drawing.
    assert!(matches!(cmd.on_text_input("U"), Some(CmdResult::NeedPoint)));
    assert_eq!(cmd.resolved_anchor(), Some(DVec3::new(10.0, 0.0, 0.0)));
    // Undo of the move takes back one document change and puts the base
    // point and the ghost back.
    assert!(matches!(
        cmd.on_text_input("U"),
        Some(CmdResult::UndoDocument)
    ));
    assert_eq!(cmd.resolved_anchor(), Some(DVec3::ZERO));
    assert_eq!(
        ghost_start(&mut cmd, DVec3::new(3.0, 0.0, 0.0)),
        [3.0, 0.0, 0.0]
    );
    assert!(
        !keywords(&cmd).contains(&"U".to_string()),
        "nothing left to undo"
    );
    assert!(cmd.on_undo_step().is_none());
}

#[test]
fn undo_of_a_copy_keeps_the_base_point() {
    let mut cmd = command();
    cmd.on_point(DVec3::ZERO);
    cmd.on_text_input("C");
    cmd.on_point(DVec3::new(10.0, 0.0, 0.0));
    assert!(matches!(cmd.on_undo_step(), Some(CmdResult::UndoDocument)));
    assert_eq!(cmd.resolved_anchor(), Some(DVec3::ZERO));
}

#[test]
fn enter_ends_the_command_at_the_prompt_and_leaves_an_option_prompt() {
    let mut cmd = command();
    assert!(
        matches!(cmd.on_enter(), CmdResult::Cancel),
        "no base point yet"
    );
    cmd.on_point(DVec3::ZERO);
    for option in ["R", "S", "B"] {
        cmd.on_text_input(option);
        assert!(keywords(&cmd).is_empty());
        assert!(matches!(cmd.on_enter(), CmdResult::NeedPoint));
        assert!(
            !keywords(&cmd).is_empty(),
            "back at the repeating prompt after {option}"
        );
    }
    assert!(matches!(cmd.on_enter(), CmdResult::Done));
    assert!(matches!(cmd.on_text_input("X"), Some(CmdResult::Done)));
}

#[test]
fn the_options_are_offered_at_the_repeating_prompt_only() {
    let mut cmd = command();
    assert!(keywords(&cmd).is_empty());
    cmd.on_point(DVec3::ZERO);
    assert_eq!(keywords(&cmd), ["M", "C", "R", "S", "B", "X"]);
    cmd.on_point(DVec3::new(1.0, 0.0, 0.0));
    assert_eq!(keywords(&cmd), ["M", "C", "R", "S", "B", "U", "X"]);
}
