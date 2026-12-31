use super::*;
use crate::scene::assoc_array::{param_value, polar_params};

const CENTER: DVec3 = DVec3::new(6_517_636.771_6, 6_568_363.507_7, 0.0);

fn source() -> WireModel {
    WireModel::solid_f64(
        "1".into(),
        vec![
            (CENTER + DVec3::X * 0.4).to_array(),
            (CENTER + DVec3::Y * 0.2).to_array(),
        ],
        WireModel::WHITE,
        false,
    )
}

fn polar(degrees: f64) -> ArrayPolarCommand {
    let mut cmd = ArrayPolarCommand::new(vec![Handle::new(1)], vec![source()]);
    cmd.default_count = 4;
    cmd.default_angle = degrees;
    cmd.associative = false;
    cmd
}

fn assert_point(actual: DVec3, expected: DVec3) {
    assert!(
        actual.distance(expected) < 1e-7,
        "{actual:?} vs {expected:?}"
    );
}

#[test]
fn polar_keeps_the_cursor_and_picked_center_at_survey_precision() {
    let mut cmd = polar(360.0);
    let hover = cmd.on_preview_wires(CENTER);
    cmd.on_point(CENTER);
    let picked = cmd.on_preview_wires(CENTER + DVec3::X);
    cmd.on_enter();
    let counted = cmd.on_preview_wires(CENTER - DVec3::Y);
    for wires in [hover, picked, counted] {
        assert_point(wires[0].point_world(0, 2.0), CENTER + DVec3::Y * 0.4);
        assert_point(wires[0].point_world(1, 2.0), CENTER - DVec3::X * 0.2);
        assert_eq!(wires.len(), 3);
    }
}

#[test]
fn polar_preview_and_both_output_modes_agree_on_the_last_item() {
    for (degrees, step) in [
        (180.0, 60.0_f64),
        (-180.0, -60.0),
        (360.0, 90.0),
        (-360.0, -90.0),
    ] {
        let mut cmd = polar(degrees);
        cmd.on_point(CENTER);
        cmd.on_enter();
        let preview = cmd.on_preview_wires(DVec3::ZERO);
        let CmdResult::Edit(DocumentEdit::BatchCopy(_, transforms)) = cmd.on_enter() else {
            panic!("expected independent copies");
        };
        let params = polar_params(4, degrees.to_radians(), 0.4, 0.0);
        let spacing = param_value(&params, "ItemSpacing").unwrap();
        assert!((spacing - step.to_radians()).abs() < 1e-12);
        assert_eq!(transforms.len(), 3);
        assert_eq!(preview.len(), 3);
        for (i, transform) in transforms.iter().enumerate() {
            let EntityTransform::Rotate {
                center,
                axis,
                angle_rad,
            } = transform
            else {
                panic!("expected rotation");
            };
            let angle = spacing * (i + 1) as f64;
            assert_eq!((*center, *axis), (CENTER, DVec3::Z));
            assert!((*angle_rad - angle).abs() < 1e-12);
            let (s, c) = angle.sin_cos();
            assert_point(
                preview[i].point_world(0, 2.0),
                CENTER + DVec3::new(c, s, 0.0) * 0.4,
            );
        }
    }
}

#[test]
fn rectangular_prompts_use_the_drawing_precision_for_subunit_spacing() {
    let mut cmd = ArrayRectCommand::new(vec![Handle::new(1)], vec![source()]);
    cmd.default_row_sp = 0.2;
    cmd.default_col_sp = 1.2;
    cmd.on_enter();
    cmd.on_enter();
    let row = crate::entities::prompt_values::length(0.2);
    let column = crate::entities::prompt_values::length(1.2);
    assert!(cmd.prompt().contains(&row));
    cmd.on_enter();
    let prompt = cmd.prompt();
    assert!(prompt.contains(&column));
    assert!(prompt.contains(&row));
}

#[test]
fn rectangular_preview_preserves_fractional_offsets_across_a_wide_grid() {
    let mut cmd = ArrayRectCommand::new(vec![Handle::new(1)], vec![source()]);
    cmd.default_rows = 2;
    cmd.default_cols = 2;
    cmd.default_row_sp = -0.2;
    cmd.default_col_sp = 123_456.789;
    cmd.associative = false;
    let preview = cmd.on_preview_wires(CENTER);
    for _ in 0..3 {
        cmd.on_enter();
    }
    let CmdResult::Edit(DocumentEdit::BatchCopy(_, transforms)) = cmd.on_enter() else {
        panic!("expected independent copies");
    };
    assert_eq!(transforms.len(), 3);
    assert_eq!(preview.len(), 3);
    for (wire, transform) in preview.iter().zip(transforms) {
        let EntityTransform::Translate(offset) = transform else {
            panic!("expected translation");
        };
        assert_point(wire.point_world(0, 2.0), CENTER + DVec3::X * 0.4 + offset);
    }
}
