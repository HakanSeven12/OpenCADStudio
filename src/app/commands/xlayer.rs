//! Inspect a reference, then optionally hide the picked layer or unload its owner.
use crate::app::xref_pick::XrefPickInfo;
use crate::app::{Message, OpenCADStudio};
use crate::command::result::DocumentEdit;
use crate::command::{CadCommand, CmdOption, CmdResult, EntityPickOptions, InputKind};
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

struct XlaActionCommand {
    info: XrefPickInfo,
    confirm_unload: bool,
}

impl XlaActionCommand {
    fn reference_layer(&self) -> Option<&str> {
        // A direct image or an unqualified fallback can report a host layer
        // (including 0). Turning it off would hide unrelated host objects.
        self.info
            .layer_name
            .as_deref()
            .filter(|name| name.contains('|'))
    }
}

impl CadCommand for XlaActionCommand {
    fn name(&self) -> &'static str {
        "XLA"
    }

    fn prompt(&self) -> String {
        let options = self.options();
        let choices = options
            .iter()
            .map(|option| format!("{} ({})", option.label, option.keyword))
            .collect::<Vec<_>>()
            .join("/");
        let subject = if self.confirm_unload {
            crate::tr!(
                "xlayer",
                "confirm-unload",
                xref = self.info.xref_name.as_str()
            )
        } else {
            self.reference_layer()
                .unwrap_or(&self.info.xref_name)
                .to_owned()
        };
        // The last button is always the non-mutating default (Cancel or No).
        let default = &options.last().unwrap().label;
        format!("{subject} [{choices}] <{default}>")
    }

    fn options(&self) -> Vec<CmdOption> {
        if self.confirm_unload {
            return vec![CmdOption::new("Yes", "Y"), CmdOption::new("No", "N")];
        }
        let mut options = Vec::new();
        if self.reference_layer().is_some() {
            options.push(CmdOption::new(&crate::tr!("xlayer", "hide-layer"), "H"));
        }
        if self.info.unload_key.is_some() && !cfg!(target_arch = "wasm32") {
            let label = if self.info.is_nested {
                crate::t!("Unload for this session").into_owned()
            } else {
                crate::tr!("xlayer", "unload-reference")
            };
            options.push(CmdOption::new(&label, "U"));
        }
        options.push(CmdOption::new("Cancel", "C"));
        options
    }

    fn input_kind(&self) -> InputKind {
        InputKind::SingleToken
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let word = text.trim().trim_start_matches(['_', '.']).to_uppercase();
        let options = self.options();
        let token = match word.as_str() {
            "" | "C" | "CANCEL" | "ANULUJ" => return Some(CmdResult::Done),
            "HIDE" | "UKRYJ" => "H",
            "UNLOAD" | "WYCZYTAJ" | "WYŁADUJ" | "WYLADUJ" => "U",
            "YES" | "T" | "TAK" => "Y",
            "NO" | "NIE" => "N",
            other => other,
        };
        let choice = options
            .iter()
            .find(|o| o.keyword == token || o.label.to_uppercase() == word);
        Some(match choice.map(|o| o.keyword.as_str()) {
            Some("H") => CmdResult::Edit(DocumentEdit::HideXrefLayer(
                self.reference_layer()?.to_owned(),
            )),
            Some("U") => {
                self.confirm_unload = true;
                CmdResult::NeedPoint
            }
            Some("Y") => CmdResult::Edit(DocumentEdit::UnloadReference(self.info.unload_key?)),
            Some("N" | "C") => CmdResult::Done,
            _ => CmdResult::ReportError(crate::t!("Invalid option keyword.").into_owned()),
        })
    }

    fn on_point(&mut self, _point: DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        CmdResult::Done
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
        let action = XlaActionCommand {
            info,
            confirm_unload: false,
        };
        if action.reference_layer().is_none()
            && (action.info.unload_key.is_none() || cfg!(target_arch = "wasm32"))
        {
            self.command_line.set_step_options(Vec::new());
            return Task::none();
        }
        self.start_xla_command(i, Box::new(action))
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
    use crate::command::StepInput;
    use crate::ui::command_line::CommandLineMsg;
    use crate::ui::messages::HistoryMsg;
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
        add_to_block(doc, EntityType::Insert(Box::new(sym_ins)), site_h, "Site");

        let top_ins = Insert::new("Site", Vector3::ZERO);
        let top_h = add_to_block(doc, EntityType::Insert(Box::new(top_ins)), model_h, "*Model_Space");

        app.tabs[i].scene.bump_geometry();
        (app, top_h, site_h.value())
    }

    fn pick(app: &mut OpenCADStudio, alias: &str, top: Handle) {
        let _ = app.run_command_line(alias);
        assert!(app.tabs[app.active_tab]
            .active_cmd
            .as_ref()
            .unwrap()
            .needs_entity_pick());
        let _ = app.feed_command(StepInput::EntityPick(top, DVec3::new(5.0, 0.0, 0.0)));
    }

    fn choices(app: &OpenCADStudio) -> Vec<&str> {
        app.command_line
            .step_options()
            .iter()
            .map(|o| o.keyword.as_str())
            .collect()
    }

    fn respond(app: &mut OpenCADStudio, text: &str) {
        if choices(app).contains(&text) {
            let _ = app.update(Message::CommandLine(CommandLineMsg::OptionPick(
                text.into(),
            )));
        } else {
            let _ = app.feed_command(StepInput::Text(text.into()));
        }
    }

    #[test]
    fn aliases_report_the_pick_and_allow_inspection_without_edits() {
        let (mut app, top, key) = setup_app_with_xref();
        let i = app.active_tab;
        let before = app.tabs[i].scene.session.document.entities().count();
        let dirty = app.tabs[i].dirty;
        for alias in ["XLA", "XLAYER"] {
            let start = app.command_line.history.len();
            pick(&mut app, alias, top);
            assert!(app.command_line.history[start..]
                .iter()
                .any(|e| e.text.contains("Site|ControlPoints")));
            assert_eq!(choices(&app), ["H", "U", "C"]);
            let _ = app.feed_command(StepInput::Enter);
            assert!(app.tabs[i].active_cmd.is_none());
            assert!(choices(&app).is_empty());
            assert_eq!(
                before,
                app.tabs[i].scene.session.document.entities().count()
            );
            assert_eq!(dirty, app.tabs[i].dirty);
            assert!(!app.tabs[i].xref_unloaded.is_unloaded(key));
            assert!(!app.tabs[i]
                .scene
                .session
                .document
                .layers
                .get("Site|ControlPoints")
                .unwrap()
                .is_off());
        }
    }

    #[test]
    fn hide_uses_the_inherited_layer_only_and_undo_restores_it() {
        let (mut app, top, key) = setup_app_with_xref();
        let i = app.active_tab;
        let mut other = Layer::new("Other|ControlPoints");
        other.handle = app.tabs[i].scene.session.document.allocate_handle();
        app.tabs[i]
            .scene
            .session
            .document
            .layers
            .add(other)
            .unwrap();
        let off = |app: &OpenCADStudio, name: &str| {
            app.tabs[i]
                .scene
                .session
                .document
                .layers
                .get(name)
                .unwrap()
                .is_off()
        };
        for keyword in ["H", "Ukryj"] {
            pick(&mut app, "XLA", top);
            respond(&mut app, keyword);
            assert!(app.tabs[i].active_cmd.is_none());
            assert!(choices(&app).is_empty());
            assert_eq!(app.tabs[i].last_cmd.as_deref(), Some("XLA"));
            assert!(off(&app, "Site|ControlPoints"));
            assert!(!off(&app, "0"));
            assert!(!off(&app, "Other|ControlPoints"));
            assert!(!app.tabs[i].xref_unloaded.is_unloaded(key));
            let _ = app.update(Message::History(HistoryMsg::Undo));
            assert!(!off(&app, "Site|ControlPoints"));
        }
    }

    #[test]
    fn unloading_requires_explicit_confirmation_and_keeps_the_definition_for_undo() {
        let (mut app, top, key) = setup_app_with_xref();
        let i = app.active_tab;
        let contents = |app: &OpenCADStudio| {
            app.tabs[i]
                .scene
                .session
                .document
                .block_records
                .get("Site")
                .unwrap()
                .entity_handles
                .clone()
        };
        let before = contents(&app);
        assert!(!before.is_empty());
        for stop in [
            StepInput::Enter,
            StepInput::Escape,
            StepInput::Text("Nie".into()),
        ] {
            pick(&mut app, "XLAYER", top);
            respond(&mut app, "U");
            assert_eq!(choices(&app), ["Y", "N"]);
            assert!(app.tabs[i]
                .active_cmd
                .as_ref()
                .unwrap()
                .prompt()
                .contains("Site"));
            let _ = app.feed_command(stop);
            assert!(app.tabs[i].active_cmd.is_none());
            assert!(!app.tabs[i].xref_unloaded.is_unloaded(key));
            assert_eq!(contents(&app), before);
        }
        pick(&mut app, "XLAYER", top);
        respond(&mut app, "Wyczytaj");
        respond(&mut app, "Tak");
        assert!(app.tabs[i].active_cmd.is_none());
        assert!(app.tabs[i].xref_unloaded.is_unloaded(key));
        assert!(contents(&app).is_empty());
        assert!(app.tabs[i].scene.session.document.get_entity(top).is_some());
        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert!(!app.tabs[i].xref_unloaded.is_unloaded(key));
        assert_eq!(contents(&app), before);
    }

    #[test]
    fn open_area_pick_unloads_only_the_nested_image_under_the_picked_parent() {
        use crate::io::xref_model::{RefKind, UnloadKey};
        use document::entities::RasterImage;
        use document::objects::{ImageDefinition, ObjectType};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sheet.dwg");
        let mut sheet = Document::new();
        let image = sheet.allocate_handle();
        let mut def = ImageDefinition::with_dimensions("tile.tif", 20, 20);
        def.handle = image;
        sheet
            .objects
            .insert(image, ObjectType::ImageDefinition(def));
        let mut raster = RasterImage::new("tile.tif", Vector3::ZERO, 20., 20.);
        raster.definition_handle = Some(image);
        sheet.add_entity(EntityType::RasterImage(Box::new(raster))).unwrap();
        let bytes = crate::io::save_to_bytes(&sheet, "dwg", sheet.version).unwrap();
        std::fs::write(&path, &bytes).unwrap();
        std::fs::write(dir.path().join("tile.tif"), b"path lookup only").unwrap();

        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        app.tabs[i].current_path = Some(dir.path().join("host.dwg"));
        let doc = &mut app.tabs[i].scene.session.document;
        for (name, x) in [("West", 0.), ("East", 100.)] {
            let mut br = BlockRecord::new(name);
            br.handle = doc.allocate_handle();
            br.flags.is_xref = true;
            br.xref_path = path.to_string_lossy().into_owned();
            doc.block_records.add(br).unwrap();
            doc.add_entity(EntityType::Insert(Box::new(Insert::new(
                name,
                Vector3::new(x, 0., 0.),
            ))))
            .unwrap();
        }
        crate::io::xref::resolve_xrefs(doc, dir.path());
        let west = doc.block_records.get("West").unwrap().handle.value();
        let east = doc.block_records.get("East").unwrap().handle.value();
        app.tabs[i].scene.bump_geometry();
        app.refresh_xref_manager();
        let manager = &mut app.xref_ui.xref_manager;
        let target = manager
            .entries
            .iter()
            .find(|e| e.parent_key == Some(west) && e.kind == RefKind::Image)
            .unwrap()
            .key;
        manager
            .selected
            .insert(manager.entries.iter().position(|e| e.key == east).unwrap());
        let images = |app: &OpenCADStudio| {
            app.tabs[i]
                .scene
                .session
                .document
                .entities()
                .filter(|e| matches!(e, EntityType::RasterImage(_)))
                .count()
        };
        assert_eq!(images(&app), 2);
        let dirty = app.tabs[i].dirty;
        let _ = app.run_command_line("XLA");
        let _ = app.feed_command(StepInput::Point(DVec3::new(5., 5., 0.)));
        assert_eq!(choices(&app), ["U", "C"]);
        respond(&mut app, "H");
        assert!(!app.tabs[i]
            .scene
            .session
            .document
            .layers
            .get("0")
            .unwrap()
            .is_off());
        respond(&mut app, "U");
        respond(&mut app, "Y");
        assert!(app.tabs[i]
            .xref_unloaded
            .is_unloaded_key(UnloadKey::Nested(target)));
        assert!(!app.tabs[i].xref_unloaded.is_unloaded(west));
        assert!(!app.tabs[i].xref_unloaded.is_unloaded(east));
        assert_eq!(app.tabs[i].dirty, dirty);
        assert_eq!(images(&app), 1);
        assert_eq!(std::fs::read(&path).unwrap(), bytes);
        let _ = app.update(Message::History(HistoryMsg::Undo));
        assert_eq!(images(&app), 2);
        assert!(!app.tabs[i]
            .xref_unloaded
            .is_unloaded_key(UnloadKey::Nested(target)));
    }

    #[test]
    fn a_pick_on_a_host_object_offers_no_actions() {
        let (mut app, _, _) = setup_app_with_xref();
        let i = app.active_tab;
        let line = app.tabs[i].scene.add_entity(EntityType::Line(Line::new()));
        pick(&mut app, "XLA", line);
        assert!(app.tabs[i].active_cmd.is_none());
        assert!(choices(&app).is_empty());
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
