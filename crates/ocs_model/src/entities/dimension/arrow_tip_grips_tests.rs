// Tests for arrow_tip_grip.
use super::*;
use crate::t;

use super::*;
use crate::entities::object::{GripMenuAction, GripShape};

fn rotated() -> Dimension {
    let mut d =
        DimensionLinear::horizontal(Vector3::new(2.0, 3.0, 0.0), Vector3::new(12.0, 7.0, 0.0));
    d.rotation = std::f64::consts::PI / 6.0;
    d.definition_point = Vector3::new(4.0, 11.0, 0.0);
    d.base.text_middle_point = Vector3::new(20.0, 25.0, 0.0);
    d.base.text_user_positioned = true;
    Dimension::Linear(d)
}

fn aligned() -> Dimension {
    let mut d = DimensionAligned::new(Vector3::new(2.0, 3.0, 0.0), Vector3::new(8.0, 11.0, 0.0));
    d.definition_point = Vector3::new(1.0, 10.0, 0.0);
    d.base.text_middle_point = Vector3::new(20.0, 25.0, 0.0);
    d.base.text_user_positioned = true;
    Dimension::Aligned(d)
}

fn assert_grips(mut dim: Dimension, second: DVec3, tips: [DVec3; 2]) {
    let grips = dim.grips();
    // One middle grip (the text, id 3): no separate dimension-line grip.
    assert_eq!(grips.len(), 5, "two arrow-tip grips must be appended");
    let expected = [
        (0, DVec3::new(2.0, 3.0, 0.0)),
        (1, second),
        (3, DVec3::new(20.0, 25.0, 0.0)),
        (4, tips[0]),
        (5, tips[1]),
    ];
    for (index, (id, point)) in expected.into_iter().enumerate() {
        assert_eq!(grips[index].id, id);
        assert!(
            grips[index].world.distance(point) < 1e-9,
            "grip {id}: {:?}",
            grips[index]
        );
        assert_eq!(grips[index].is_midpoint, id != 0);
        assert_eq!(grips[index].shape, GripShape::Square);
    }
    for id in [4, 5] {
        assert!(dim
            .grip_menu(id)
            .iter()
            .any(|item| item.action == GripMenuAction::FlipArrow));
        dim.apply_grip_menu(id, GripMenuAction::FlipArrow);
    }
    assert!(dim.base().flip_arrow1 && dim.base().flip_arrow2);
}

#[test]
fn rotated_linear_has_projected_tips_and_keeps_ids_0_to_3() {
    let s = 3.0_f64.sqrt();
    assert_grips(
        rotated(),
        DVec3::new(12.0, 7.0, 0.0),
        [
            DVec3::new(2.5 - 2.0 * s, 9.0 - s * 0.5, 0.0),
            DVec3::new(10.0 - s, 10.0 + 2.0 * s, 0.0),
        ],
    );
}

#[test]
fn aligned_has_projected_tips_and_keeps_ids_0_to_3() {
    assert_grips(
        aligned(),
        DVec3::new(8.0, 11.0, 0.0),
        [DVec3::new(-2.0, 6.0, 0.0), DVec3::new(4.0, 14.0, 0.0)],
    );
}

#[test]
fn dragging_either_tip_moves_the_line_through_the_target() {
    let target = DVec3::new(9.0, 17.0, 0.0);
    for dim in [rotated(), aligned()] {
        for id in [4, 5] {
            let mut moved = dim.clone();
            moved.apply_grip(id, GripApply::Absolute(target));
            let definition = dv3(&dimension_definition_point(&moved));
            assert!(
                definition.distance(target) < 1e-9,
                "grip {id} did not move definition_point"
            );
            assert!(dv3(&moved.base().definition_point).distance(target) < 1e-9);
            let (tip4, tip5) = tip_grips(&moved);
            let axis = (tip5 - tip4).normalize();
            assert!((target - tip4).cross(axis).length() < 1e-9);
            let mut middle = dim.clone();
            middle.apply_grip(2, GripApply::Absolute(target));
            assert_eq!(
                moved.base().text_middle_point,
                middle.base().text_middle_point
            );
            let original_tip = grip_world(&dim, id);
            let mut translated = dim.clone();
            translated.apply_grip(id, GripApply::Translate(target - original_tip));
            let (tip4, tip5) = tip_grips(&translated);
            let axis = (tip5 - tip4).normalize();
            assert!((target - tip4).cross(axis).length() < 1e-9);
            assert_eq!(translated.grips()[0].world, dim.grips()[0].world);
            assert_eq!(translated.grips()[1].world, dim.grips()[1].world);
        }
    }
}

fn grip_world(dim: &Dimension, id: usize) -> DVec3 {
    dim.grips().into_iter().find(|g| g.id == id).expect("grip id").world
}

fn tip_grips(dim: &Dimension) -> (DVec3, DVec3) {
    (grip_world(dim, 4), grip_world(dim, 5))
}

#[test]
fn text_drag_with_dimtmove_0_carries_the_dimension_line() {
    // Reference CAD: one middle grip at the text; with "keep dimension line
    // with text" the line moves across by the drag, the text stays on it.
    for dim in [rotated(), aligned()] {
        let before = tip_grips(&dim);
        let axis = (before.1 - before.0).normalize();
        let across = DVec3::new(-axis.y, axis.x, 0.0);
        let old_text = DVec3::new(20.0, 25.0, 0.0);
        let new_text = old_text + axis * 3.0 + across * 7.0;
        let mut moved = dim.clone();
        moved.apply_grip(3, GripApply::Absolute(new_text));
        keep_dimension_line_with_text(&mut moved, old_text, new_text);
        assert!(dv3(&moved.base().text_middle_point).distance(new_text) < 1e-9);
        let after = tip_grips(&moved);
        // The line moved across by 7, not along; extension origins unchanged.
        assert!((after.0 - (before.0 + across * 7.0)).length() < 1e-9, "{after:?}");
        assert!((after.1 - (before.1 + across * 7.0)).length() < 1e-9, "{after:?}");
        assert_eq!(grip_world(&moved, 0), grip_world(&dim, 0));
        assert_eq!(grip_world(&moved, 1), grip_world(&dim, 1));
        assert!(dv3(&moved.base().definition_point).distance(dv3(&dimension_definition_point(&moved))) < 1e-9);
    }
}
