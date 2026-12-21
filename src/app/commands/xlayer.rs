//! Inspect the layer and owning reference of a picked object without changing the drawing.
use crate::app::xref_pick::XrefPickInfo;
use crate::app::{Message, OpenCADStudio};
use crate::command::{CadCommand, CmdResult, EntityPickOptions};
use document::Handle;
use glam::DVec3;
use iced::Task;

struct XlaPickCommand;

impl EntityPickOptions for XlaPickCommand {
    fn entity_pick_accepts_points(&self) -> bool {
        true
    }

    fn entity_pick_includes_fills(&self) -> bool {
        true
    }

    fn entity_pick_highlights_hover(&self) -> bool {
        false
    }

    fn entity_pick_skips_hover(&self) -> bool {
        true
    }
}

impl CadCommand for XlaPickCommand {
    fn name(&self) -> &'static str {
        "XLA"
    }

    fn prompt(&self) -> String {
        crate::tr!("xlayer", "pick-prompt")
    }

    fn needs_entity_pick(&self) -> bool {
        true
    }

    fn entity_pick_options(&self) -> Option<&dyn EntityPickOptions> {
        Some(self)
    }

    fn on_entity_pick(&mut self, handle: Handle, point: DVec3) -> CmdResult {
        CmdResult::Dispatch(format!(
            "_XLAPICK {:X} {} {} {}",
            handle.value(),
            point.x,
            point.y,
            point.z
        ))
    }

    fn on_point(&mut self, point: DVec3) -> CmdResult {
        CmdResult::Dispatch(format!("_XLAPICKPT {} {} {}", point.x, point.y, point.z))
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Cancel
    }

    fn on_escape(&mut self) -> CmdResult {
        CmdResult::Cancel
    }
}

impl OpenCADStudio {
    fn start_xla_command(&mut self, i: usize, command: Box<dyn CadCommand>) -> Task<Message> {
        let opts = command.options();
        let task = self.start_count_command(i, command);
        self.command_line.set_step_options(opts);
        task
    }

    fn start_xla_action(&mut self, i: usize, info: Option<XrefPickInfo>) -> Task<Message> {
        self.tabs[i].scene.set_hover_highlight(None);
        let Some(info) = info else {
            self.command_line.set_step_options(Vec::new());
            self.command_line
                .push_error(&crate::tr!("xlayer", "not-xref"));
            return Task::none();
        };
        self.report_xref_pick_info(&info);
        self.command_line.set_step_options(Vec::new());
        Task::none()
    }

    fn dispatch_xlayer(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        let (verb, rest) = cmd.split_once(char::is_whitespace).unwrap_or((cmd, ""));
        let verb_upper = verb.to_ascii_uppercase();
        let bare_upper = verb_upper.trim_start_matches(['_', '.']);
        match verb_upper.as_str() {
            "_XLAPICK" => {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.len() != 4 {
                    self.command_line.set_step_options(Vec::new());
                    return Some(Task::none());
                }
                let Ok(raw_h) = u64::from_str_radix(parts[0], 16) else {
                    self.command_line.set_step_options(Vec::new());
                    return Some(Task::none());
                };
                let (Ok(x), Ok(y), Ok(z)) = (
                    parts[1].parse::<f64>(),
                    parts[2].parse::<f64>(),
                    parts[3].parse::<f64>(),
                ) else {
                    self.command_line.set_step_options(Vec::new());
                    return Some(Task::none());
                };
                let handle = Handle::new(raw_h);
                let pt = DVec3::new(x, y, z);
                let info = self.resolve_xref_at_handle_point(i, handle, pt);
                Some(self.start_xla_action(i, info))
            }
            "_XLAPICKPT" => {
                let parts: Vec<&str> = rest.split_whitespace().collect();
                if parts.len() != 3 {
                    self.command_line.set_step_options(Vec::new());
                    return Some(Task::none());
                }
                let (Ok(x), Ok(y), Ok(z)) = (
                    parts[0].parse::<f64>(),
                    parts[1].parse::<f64>(),
                    parts[2].parse::<f64>(),
                ) else {
                    self.command_line.set_step_options(Vec::new());
                    return Some(Task::none());
                };
                let info = self.resolve_xref_at_world_point(i, DVec3::new(x, y, z));
                Some(self.start_xla_action(i, info))
            }
            _ => match bare_upper {
                "XLA" | "XLAYER" => {
                    self.tabs[i].last_cmd = Some("XLA".to_string());
                    Some(self.start_xla_command(i, Box::new(XlaPickCommand)))
                }
                _ => None,
            },
        }
    }

    pub(in crate::app) fn report_xref_pick_info(&mut self, info: &XrefPickInfo) {
        let mut msg = if info.is_nested {
            match &info.parent_xref_name {
                Some(parent) => crate::tr!(
                    "xlayer",
                    "report-nested-in",
                    xref = info.xref_name.as_str(),
                    parent = parent.as_str()
                ),
                None => crate::tr!("xlayer", "report-nested", xref = info.xref_name.as_str()),
            }
        } else {
            crate::tr!("xlayer", "report-direct", xref = info.xref_name.as_str())
        };
        if let Some(layer) = &info.layer_name {
            msg.push_str(&crate::tr!(
                "xlayer",
                "report-layer",
                layer = layer.as_str()
            ));
        }
        self.command_line.push_output(&msg);
    }
}

inventory::submit!(crate::command::CommandRegistration {
    names: &["XLA", "XLAYER"],
});

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 332,
    dispatch: |app, cmd, i| app.dispatch_xlayer(cmd, i),
});

#[cfg(test)]
mod tests {
    use super::*;
    use document::entities::{Insert, Line};
    use document::tables::{BlockRecord, Layer};
    use document::types::Vector3;
    use document::{Document, EntityType};

    fn add_to_block(
        doc: &mut Document,
        mut entity: EntityType,
        owner_h: Handle,
        block_name: &str,
    ) -> Handle {
        entity.common_mut().owner_handle = owner_h;
        let h = doc.add_entity(entity).unwrap();
        if let Some(br) = doc.block_records.get_mut(block_name) {
            if !br.entity_handles.contains(&h) {
                br.entity_handles.push(h);
            }
        }
        h
    }

    fn setup_app_with_xref() -> (OpenCADStudio, Handle, u64) {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let doc = &mut app.tabs[i].scene.session.document;
        let model_h = doc.block_records.get("*Model_Space").unwrap().handle;

        let mut lay_bore = Layer::new("Site|ControlPoints");
        lay_bore.handle = doc.allocate_handle();
        let _ = doc.layers.add(lay_bore);

        let mut sym_br = BlockRecord::new("Site|Marker");
        sym_br.handle = doc.allocate_handle();
        sym_br.flags.is_external = true;
        let sym_h = sym_br.handle;
        let _ = doc.block_records.add(sym_br);

        let mut sym_line =
            Line::from_points(Vector3::new(0.0, 0.0, 0.0), Vector3::new(10.0, 0.0, 0.0));
        sym_line.common.layer = "0".into();
        add_to_block(doc, EntityType::Line(sym_line), sym_h, "Site|Marker");

        let mut site_br = BlockRecord::new("Site");
        site_br.handle = doc.allocate_handle();
        site_br.flags.is_xref = true;
        site_br.xref_path = "Site.dwg".into();
        let site_h = site_br.handle;
        let _ = doc.block_records.add(site_br);

        let mut sym_ins = Insert::new("Site|Marker", Vector3::ZERO);
        sym_ins.common.layer = "Site|ControlPoints".into();
        add_to_block(doc, EntityType::Insert(sym_ins), site_h, "Site");

        let top_ins = Insert::new("Site", Vector3::ZERO);
        let top_h = add_to_block(doc, EntityType::Insert(top_ins), model_h, "*Model_Space");

        app.tabs[i].scene.bump_geometry();
        (app, top_h, site_h.value())
    }

    #[test]
    fn aliases_inspect_a_nested_layer_and_leave_the_drawing_unmodified() {
        let (mut app, top, _) = setup_app_with_xref();
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.entities().count();
        for alias in ["XLA", "XLAYER"] {
            let _ = app.run_command_line(alias);
            let cmd = app.tabs[i].active_cmd.as_mut().expect("active inspection");
            assert!(cmd.needs_entity_pick());
            let result = cmd.on_entity_pick(top, DVec3::new(5.0, 0.0, 0.0));
            let _ = app.apply_cmd_result(result);
            assert!(app.tabs[i].active_cmd.is_none());
            assert_eq!(
                before,
                app.tabs[i].scene.session.document.entities().count()
            );
            let info = app
                .resolve_xref_at_handle_point(i, top, DVec3::new(5.0, 0.0, 0.0))
                .unwrap();
            assert_eq!(info.layer_name.as_deref(), Some("Site|ControlPoints"));
        }
    }

    #[test]
    fn escape_cancels_inspection() {
        let (mut app, _, _) = setup_app_with_xref();
        let i = app.active_tab;
        let _ = app.run_command_line("XLA");
        let result = app.tabs[i].active_cmd.as_mut().unwrap().on_escape();
        let _ = app.apply_cmd_result(result);
        assert!(app.tabs[i].active_cmd.is_none());
    }
}
