//! An OFFSET copy keeps its source's colour, linetype,
//! lineweight and linetype scale; the Layer option only picks the layer.
#[cfg(test)]
mod offset_appearance_tests {
    use super::super::*;
    use crate::command::CadCommand;
    use crate::modules::draw::modify::offset::OffsetCommand;
    use document::types::{Color, LineWeight, Vector3};

    fn styled_line(y: f64) -> document::EntityType {
        let mut line = document::entities::Line::from_points(
            Vector3::new(0.0, y, 0.0),
            Vector3::new(10.0, y, 0.0),
        );
        line.common.layer = "SRC".into();
        line.common.color = Color::Index(1);
        line.common.linetype = "DASHED".into();
        line.common.line_weight = LineWeight::W0_50;
        line.common.linetype_scale = 2.5;
        document::EntityType::Line(line)
    }

    fn app_with_offset(layer_current: bool) -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let mut cmd = OffsetCommand::new(vec![]);
        if layer_current {
            cmd.on_text_input("L");
            cmd.on_text_input("C");
        }
        app.tabs[app.active_tab].active_cmd = Some(Box::new(cmd));
        app
    }

    fn committed(app: &OpenCADStudio) -> Vec<document::EntityType> {
        app.tabs[app.active_tab]
            .scene
            .session
            .document
            .entities()
            .filter(|e| matches!(e, document::EntityType::Line(_)))
            .cloned()
            .collect()
    }

    fn assert_appearance_kept(e: &document::EntityType) {
        let c = e.common();
        assert_eq!(c.color, Color::Index(1), "colour");
        assert_eq!(c.linetype, "DASHED", "linetype");
        assert_eq!(c.line_weight, LineWeight::W0_50, "lineweight");
        assert!((c.linetype_scale - 2.5).abs() < 1e-12, "linetype scale");
    }

    #[test]
    fn single_offset_copy_keeps_source_appearance_and_layer() {
        let mut app = app_with_offset(false);
        let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::CommitEntity(styled_line(2.0))));
        let lines = committed(&app);
        assert_eq!(lines.len(), 1);
        assert_appearance_kept(&lines[0]);
        assert_eq!(lines[0].common().layer, "SRC");
    }

    #[test]
    fn several_offset_copies_keep_source_appearance_and_layer() {
        let mut app = app_with_offset(false);
        let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::CommitEntities(vec![
            styled_line(2.0),
            styled_line(4.0),
        ])));
        let lines = committed(&app);
        assert_eq!(lines.len(), 2);
        for line in &lines {
            assert_appearance_kept(line);
            assert_eq!(line.common().layer, "SRC");
        }
    }

    #[test]
    fn layer_current_puts_the_copy_on_the_current_layer_but_keeps_appearance() {
        let mut app = app_with_offset(true);
        let current = app.tabs[app.active_tab].active_layer.clone();
        assert_ne!(current, "SRC");
        let _ = app.apply_cmd_result(CmdResult::Edit(DocumentEdit::CommitEntity(styled_line(2.0))));
        let lines = committed(&app);
        assert_eq!(lines.len(), 1);
        assert_appearance_kept(&lines[0]);
        assert_eq!(lines[0].common().layer, current);
    }
}
