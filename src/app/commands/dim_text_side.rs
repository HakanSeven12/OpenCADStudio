//! DIMTEDIT's Left, Center and Right: `_DIMTEXTBESIDE handle LEFT`, which the
//! command hands over because the place depends on the dimension style and
//! the width of the text in its font.

use document::entities::AttachmentPointType;
use document::{EntityType, Handle};
use iced::Task;

use crate::app::command_driver::dim_edit::displayed_dimension;
use crate::app::{Message, OpenCADStudio};
use crate::command::result::DocumentEdit;
use crate::command::CmdResult;
use crate::entities::dimension::{justified_text_position, TextSide};

fn start_dim_text_side(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let mut words = command_text.split_whitespace().skip(1);
    let handle = Handle::new(u64::from_str_radix(words.next()?, 16).ok()?);
    let side = match words.next()? {
        "LEFT" => TextSide::Left,
        "RIGHT" => TextSide::Right,
        _ => TextSide::Center,
    };
    app.tabs[i].active_cmd = None;
    let doc = &app.tabs[i].scene.session.document;
    let Some(EntityType::Dimension(dimension)) = doc.get_entity(handle) else {
        return Some(Task::none());
    };
    // Only a linear or aligned dimension has a left and a right.
    let shown = displayed_dimension(&app.tabs[i].scene, handle);
    let Some(place) = shown.and_then(|shown| justified_text_position(doc, &shown, side)) else {
        return Some(Task::none());
    };
    let mut entity = EntityType::Dimension(dimension.clone());
    if let EntityType::Dimension(dimension) = &mut entity {
        let base = dimension.base_mut();
        base.text_middle_point = place;
        base.insertion_point = place;
        base.text_user_positioned = true;
        base.attachment_point = AttachmentPointType::MiddleCenter;
    }
    Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::UpdateEntityAndFinish { handle, entity })))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_DIMTEXTBESIDE ",
    start: start_dim_text_side,
});

#[cfg(test)]
mod tests {
    use super::*;
    use crate::command::StepInput;
    use document::entities::{Dimension, DimensionAligned, DimensionLinear};
    use document::types::Vector3;

    /// The text's middle after `DIMTEDIT` with `side` on `dimension`.
    fn placed(dimension: Dimension, side: &str) -> Vector3 {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let handle = app.tabs[i].scene.add_entity(EntityType::Dimension(Box::new(dimension)));
        let _ = app.dispatch_command("DIMTEDIT");
        let _ = app.feed_command(StepInput::EntityPick(handle, glam::DVec3::ZERO));
        let _ = app.feed_command(StepInput::Text(side.to_string()));
        assert!(app.tabs[i].active_cmd.is_none(), "{side}: the command ended");
        match app.tabs[i].scene.session.document.get_entity(handle) {
            Some(EntityType::Dimension(dimension)) => dimension.base().text_middle_point,
            other => panic!("{other:?}"),
        }
    }

    fn linear(from: [f64; 2], to: [f64; 2], line: [f64; 2], rotation: f64) -> Dimension {
        let mut dimension = DimensionLinear::new(Vector3::new(from[0], from[1], 0.0), Vector3::new(to[0], to[1], 0.0));
        dimension.definition_point = Vector3::new(line[0], line[1], 0.0);
        dimension.rotation = rotation;
        Dimension::Linear(dimension)
    }

    /// #5791: a dimension picked from right to left put its text at the end
    /// opposite to the one asked for.
    #[test]
    fn left_and_right_do_not_depend_on_the_order_of_the_picks() {
        for (from, to) in [([0.0, 0.0], [100.0, 0.0]), ([100.0, 0.0], [0.0, 0.0])] {
            let aligned = || {
                let mut d = DimensionAligned::new(Vector3::new(from[0], 0.0, 0.0), Vector3::new(to[0], 0.0, 0.0));
                d.definition_point = Vector3::new(to[0], 20.0, 0.0);
                Dimension::Aligned(d)
            };
            for rotation in [0.0, std::f64::consts::PI] {
                for (side, low, high) in [("L", 0.0, 40.0), ("R", 60.0, 100.0), ("C", 49.0, 51.0)] {
                    for dimension in [aligned(), linear(from, to, [to[0], 20.0], rotation)] {
                        let at = placed(dimension, side);
                        // Inside the extension lines, off the end itself.
                        assert!(low < at.x && at.x < high, "{side} from {from:?} turned {rotation}: {at:?}");
                    }
                }
            }
        }
        // A vertical dimension reads upwards: its left is at the bottom.
        let up = std::f64::consts::FRAC_PI_2;
        for (from, to) in [([0.0, 0.0], [0.0, 100.0]), ([0.0, 100.0], [0.0, 0.0])] {
            let at = placed(linear(from, to, [-20.0, to[1]], up), "L");
            assert!(0.0 < at.y && at.y < 40.0, "{at:?}");
        }
    }

    /// An annotative dimension whose line stands elsewhere at the displayed
    /// scale: placing the text leaves the line there (#5796).
    #[test]
    fn placing_the_text_leaves_the_line_the_scale_keeps() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let dimension = linear([0.0, 0.0], [100.0, 0.0], [100.0, 20.0], 0.0);
        let handle = app.tabs[i].scene.add_entity(EntityType::Dimension(Box::new(dimension)));
        let doc = &mut app.tabs[i].scene.session.document;
        let name = doc.header.current_annotation_scale.clone();
        let scale = crate::entities::annotative::ensure_scale_object(doc, &document::objects::Scale::new(&name, 1.0, 1.0));
        crate::entities::annotative::create_annotation_context(doc, handle, scale);
        // The object's own line moves away from the one its scale keeps.
        if let Some(EntityType::Dimension(dimension)) = doc.get_entity_mut(handle) {
            if let Dimension::Linear(d) = &mut **dimension {
                d.definition_point.y = 50.0;
                d.base.definition_point.y = 50.0;
            }
        }
        let _ = app.dispatch_command("DIMTEDIT");
        let _ = app.feed_command(StepInput::EntityPick(handle, glam::DVec3::ZERO));
        let _ = app.feed_command(StepInput::Text("L".to_string()));
        let Some(Dimension::Linear(shown)) = displayed_dimension(&app.tabs[i].scene, handle) else {
            panic!("expected the linear dimension");
        };
        assert_eq!(shown.definition_point.y, 20.0);
        let text = shown.base.text_middle_point;
        assert!(shown.base.text_user_positioned && text.x < 40.0 && (text.y - 20.0).abs() < 10.0, "{text:?}");
    }
}
