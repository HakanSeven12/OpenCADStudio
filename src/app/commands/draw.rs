use super::*;
use crate::ui::messages::ImageMsg;
use crate::command::result::DocumentEdit;
use crate::ui::messages::SelectionEditMsg;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["ATTDISP"]));

impl OpenCADStudio {
    pub(super) fn dispatch_draw(&mut self, cmd: &str, _i: usize) -> Option<Task<Message>> {
        match cmd {

            // IMAGE / IMAGEATTACH / -IMAGEATTACH / IM [path]
            // A bare command opens the file picker. A path on the command
            // line is attached the way a dropped picture is, so a script can
            // place a raster reference without a dialog; the insertion point
            // prompt then follows as usual.
            cmd if {
                let verb = cmd.split_whitespace().next().unwrap_or_default();
                matches!(
                    verb.trim_start_matches('-').to_ascii_uppercase().as_str(),
                    "IMAGE" | "IMAGEATTACH" | "IM"
                )
            } =>
            {
                let rest = cmd
                    .split_once(char::is_whitespace)
                    .map(|(_, rest)| rest.trim())
                    .unwrap_or("");
                if rest.is_empty() {
                    return Some(Task::done(Message::Image(ImageMsg::Pick)));
                }
                let path = std::path::PathBuf::from(rest.trim_matches('"'));
                Some(self.read_image_for_attach(path))
            }

            _ => None,
        }
    }

    /// CENTERRESET / CENTERDISASSOCIATE with no centre object preselected:
    /// ask for them.
    fn start_center_object_select(&mut self, cmd: &str, i: usize) {
        use crate::modules::draw::select::SelectObjectsCommand;
        let (prompt, apply) = if cmd == "CENTERRESET" {
            (
                crate::tr!("center-cmd", "reset-select"),
                "_CENTERRESET_APPLY",
            )
        } else {
            (
                crate::tr!("center-cmd", "disassociate-select"),
                "_CENTERDISASSOCIATE_APPLY",
            )
        };
        let prompt: &'static str = Box::leak(prompt.into_boxed_str());
        let select = SelectObjectsCommand::filtered(
            cmd,
            apply,
            prompt,
            crate::scene::centerline::is_center_carrier,
        );
        self.command_line.push_info(&select.prompt());
        self.tabs[i].active_cmd = Some(Box::new(select));
    }

    fn has_selected_center_object(&self, i: usize) -> bool {
        self.tabs[i]
            .scene
            .selected_handles_in_order()
            .iter()
            .any(|handle| self.tabs[i].scene.is_center_object(*handle))
    }
}

#[cfg(test)]
mod region_tests {
    use crate::app::OpenCADStudio;

    #[test]
    fn region_respects_delobj_and_preserves_unconverted_sources() {
        for delete_sources in [false, true] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);
            app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#);
            let i = app.active_tab;
            let sources: Vec<_> = app.tabs[i]
                .scene
                .session.document
                .entities()
                .map(|entity| {
                    (
                        entity.common().handle,
                        matches!(entity, document::EntityType::Circle(_)),
                    )
                })
                .collect();
            assert_eq!(sources.len(), 2);
            let handles: Vec<_> = sources.iter().map(|(handle, _)| *handle).collect();
            app.tabs[i].scene.select_entities(&handles);
            app.prefs.delete_objects = i16::from(delete_sources);

            let _ = app.dispatch_command("REGION");

            for (handle, is_circle) in &sources {
                assert_eq!(
                    app.tabs[i].scene.session.document.get_entity(*handle).is_some(),
                    !delete_sources || !is_circle,
                );
            }
            let region_count = app.tabs[i]
                .scene
                .session.document
                .entities()
                .filter(|entity| matches!(entity, document::EntityType::Region(_)))
                .count();
            assert_eq!(region_count, 1);

            app.automation_op(r#"{"op":"undo"}"#);
            for (handle, _) in &sources {
                assert!(app.tabs[i].scene.session.document.get_entity(*handle).is_some());
            }
            assert_eq!(app.tabs[i].scene.session.document.entities().count(), 2);
        }
    }
}

#[cfg(test)]
mod degenerate_constraint_tests {
    use crate::app::OpenCADStudio;

    /// Retaining a zero-length line's size used to hand the solver a NaN
    /// Jacobian, and its SVD fallback never returned.
    #[test]
    fn equal_constraint_with_a_zero_length_line_returns() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 0,0 "}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 5,5 20,7 "}"#);
        app.automation_op(r#"{"op":"select","type":"Line"}"#);
        app.automation_op(r#"{"op":"run","cmd":"ECONSTRAINT"}"#);
        let lines = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
        assert_eq!(lines["ok"], true, "{lines}");
    }
}

impl OpenCADStudio {
    /// Whether the floating Hatch panel stands over the drawing while a hatch
    /// is made or edited: always unless HPDLGMODE is 0, then on request.
    pub(in crate::app) fn hatch_panel_visible(&self) -> bool {
        self.theme.model_space.hatch_dialog_mode != 0 || self.hatch_ui.hatch_panel_shown
    }

    /// An edit in the Hatch panel: OK and Cancel end HATCH as Enter and Esc
    /// do; the rest change the running command's settings.
    pub(in crate::app) fn on_hatch_panel(
        &mut self,
        msg: crate::ui::window::hatch_panel::HatchPanelMsg,
    ) -> Task<Message> {
        use crate::command::StepInput;
        use crate::ui::window::hatch_panel::HatchPanelMsg as M;
        let i = self.active_tab;
        // The ribbon's Hatch tab shows a selected hatch too; the first change
        // starts its edit.
        if self.running_hatch_settings().is_none() {
            self.edit_selected_hatch();
        }
        let Some(mut settings) = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_settings()))
        else {
            return Task::none();
        };
        // Each box reads as its kind: arithmetic everywhere, unit names
        // where the value has a unit.
        let length = |typed: &str| {
            crate::entities::common::parse_typed_length(typed).filter(|value| value.is_finite())
        };
        match msg {
            M::Accept => {
                let edit = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_panel_edit()));
                if let Some((handle, before, after)) = edit {
                    self.apply_hatch_panel_edit(handle, &before, &after);
                    return Task::none();
                }
                return self.feed_command(StepInput::Enter);
            }
            M::Cancel => return self.feed_command(StepInput::Escape),
            M::RemoveBoundaries => return self.feed_command(StepInput::Text("REMOVE".into())),
            M::Inherit => {
                let started = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .and_then(|command| command.hatch_panel_mut())
                    .is_some_and(|c| c.begin_hatch_inherit());
                if started {
                    self.hatch_reprompt();
                }
                return Task::none();
            }
            M::Kind(kind) => {
                use crate::modules::draw::draw::hatch::HatchFill;
                if kind != crate::ui::window::hatch_panel::kind_code(&settings.fill) {
                    settings.fill = match kind {
                        0 => HatchFill::Solid,
                        1 => HatchFill::Gradient(
                            crate::scene::model::hatch_model::GradientKind::Linear,
                            false,
                        ),
                        2 => HatchFill::Pattern(
                            crate::modules::draw::draw::hatch::last_pattern_name("ANSI31"),
                        ),
                        _ => HatchFill::User {
                            spacing: 1.0,
                            double: false,
                        },
                    };
                }
            }
            M::PatternPicker | M::TabPatternPicker => {
                let on_tab = matches!(msg, M::TabPatternPicker);
                let current = match &settings.fill {
                    crate::modules::draw::draw::hatch::HatchFill::Pattern(name) => name.clone(),
                    crate::modules::draw::draw::hatch::HatchFill::Solid => "SOLID".into(),
                    _ => String::new(),
                };
                let picker = &mut self.hatch_ui.hatch_drafts.pattern_picker;
                if picker.take().is_some() {
                    return Task::none();
                }
                let focus = crate::ui::properties::filtered_hatch_patterns("")
                    .iter()
                    .position(|entry| entry.name.eq_ignore_ascii_case(&current))
                    .unwrap_or(0);
                *picker = Some((String::new(), focus, current));
                self.hatch_ui.hatch_drafts.picker_on_tab = on_tab;
                return iced::widget::operation::focus(iced::widget::Id::new(
                    "hatch-panel-pattern-search",
                ));
            }
            M::PatternSearch(search) => {
                if let Some(picker) = self.hatch_ui.hatch_drafts.pattern_picker.as_mut() {
                    picker.0 = search;
                    picker.1 = 0;
                }
                return Task::none();
            }
            M::PatternFocus(index) => {
                if let Some(picker) = self.hatch_ui.hatch_drafts.pattern_picker.as_mut() {
                    picker.1 = index;
                }
                return Task::none();
            }
            M::PatternConfirm => {
                let name = self.hatch_ui.hatch_drafts.pattern_picker.as_ref().and_then(|picker| {
                    crate::ui::properties::filtered_hatch_patterns(&picker.0)
                        .get(picker.1)
                        .map(|entry| entry.name.clone())
                });
                return match name {
                    Some(name) => self.on_hatch_panel(M::Pattern(name)),
                    None => Task::none(),
                };
            }
            M::Pattern(name) => {
                self.hatch_ui.hatch_drafts.pattern_picker = None;
                settings.fill = if name.eq_ignore_ascii_case("SOLID") {
                    crate::modules::draw::draw::hatch::HatchFill::Solid
                } else {
                    crate::modules::draw::draw::hatch::HatchFill::Pattern(name)
                };
            }
            M::Gradient(label) => {
                if let Some((kind, invert)) =
                    crate::scene::model::hatch_model::GradientKind::from_choice_label(&label)
                {
                    settings.fill =
                        crate::modules::draw::draw::hatch::HatchFill::Gradient(kind, invert);
                }
            }
            M::Angle(typed) => {
                if let Some(value) = crate::entities::common::parse_typed_degrees(&typed) {
                    settings.angle_deg = value;
                }
                self.hatch_ui.hatch_drafts.angle = Some(typed);
            }
            M::Scale(typed) => {
                let factor = crate::entities::entry::parse_entry(
                    &typed,
                    crate::entities::entry::EntryKind::Scalar,
                );
                if let Some(value) = factor.ok().filter(|value| *value > 0.0) {
                    settings.scale = value;
                }
                self.hatch_ui.hatch_drafts.scale = Some(typed);
            }
            M::Spacing(typed) => {
                if let (
                    Some(value),
                    crate::modules::draw::draw::hatch::HatchFill::User { spacing, .. },
                ) = (
                    length(&typed).filter(|value| *value > 0.0),
                    &mut settings.fill,
                ) {
                    *spacing = value;
                }
                self.hatch_ui.hatch_drafts.spacing = Some(typed);
            }
            M::Double(on) => {
                if let crate::modules::draw::draw::hatch::HatchFill::User { double, .. } =
                    &mut settings.fill
                {
                    *double = on;
                }
            }
            M::OriginX(typed) => {
                if let Some(value) = length(&typed) {
                    settings.origin[0] = value;
                }
                self.hatch_ui.hatch_drafts.origin_x = Some(typed);
            }
            M::OriginY(typed) => {
                if let Some(value) = length(&typed) {
                    settings.origin[1] = value;
                }
                self.hatch_ui.hatch_drafts.origin_y = Some(typed);
            }
            M::Gap(typed) => {
                if let Some(value) = length(&typed).filter(|value| *value >= 0.0) {
                    settings.gap_tolerance = value;
                }
                self.hatch_ui.hatch_drafts.gap = Some(typed);
            }
            M::Method(method) => {
                let editing = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_panel_edit()));
                if let Some((handle, before, after)) = editing {
                    return self.pick_hatch_boundary(handle, before, after, method);
                }
                settings.method = method;
            }
            M::Islands(code) => {
                settings.islands = crate::ui::window::hatch_panel::island_style(code)
            }
            M::Associative(on) => settings.associative = on,
            M::Separate(on) => settings.separate = on,
            M::KeepBoundaries(on) => settings.keep_boundaries = on,
            M::Color(label) => {
                settings.color = if label == crate::ui::window::hatch_panel::current_label() {
                    None
                } else {
                    crate::ui::window::attman_dialog::parse_color(&label)
                };
            }
            M::Background(label) => {
                settings.background = if label == crate::ui::window::hatch_panel::none_label() {
                    None
                } else {
                    crate::ui::window::attman_dialog::parse_color(&label)
                };
            }
            M::GradientColor1(label) => {
                if let Some(color) = crate::ui::window::attman_dialog::parse_color(&label) {
                    settings.gradient_colors[0] = color;
                }
            }
            M::GradientColor2(label) => {
                if let Some(color) = crate::ui::window::attman_dialog::parse_color(&label) {
                    settings.gradient_colors[1] = color;
                }
            }
            M::Layer(name) => {
                settings.layer =
                    (name != crate::ui::window::hatch_panel::current_label()).then_some(name);
            }
            M::Transparency(typed) => {
                match typed.trim() {
                    "" => settings.transparency = None,
                    text => {
                        let count = crate::entities::entry::parse_entry(
                            text,
                            crate::entities::entry::EntryKind::Count,
                        );
                        if let Some(value) = count.ok().filter(|v| (0.0..=90.0).contains(v)) {
                            settings.transparency = Some(value as u8);
                        }
                    }
                }
                self.hatch_ui.hatch_drafts.transparency = Some(typed);
            }
            M::DrawOrder(order) => settings.draw_order = order.min(4),
            M::Annotative(on) => settings.annotative = on,
        }
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            if let Some(c) = command.hatch_panel_mut() { c.set_hatch_settings(settings) }
        }
        self.refresh_area_preview(i);
        self.refresh_hatch_panel_preview(i);
        Task::none()
    }

    /// Pick Points and Select on a hatch being edited: what the panel changed
    /// is applied, then the areas picked are added to the hatch (#5376).
    fn pick_hatch_boundary(
        &mut self,
        handle: document::Handle,
        before: crate::modules::draw::draw::hatch::HatchSettings,
        after: crate::modules::draw::draw::hatch::HatchSettings,
        method: u8,
    ) -> Task<Message> {
        // A boundary is drawn only for a new hatch.
        if method > 1 {
            return Task::none();
        }
        let i = self.active_tab;
        if before != after {
            self.apply_hatch_panel_edit(handle, &before, &after);
            // Refused (a locked layer): the edit goes on as it was.
            if self.tabs[i].active_cmd.is_some() {
                return Task::none();
            }
        }
        let name = self.tabs[i]
            .scene
            .models
            .hatches
            .get(&handle)
            .map(|model| model.name.clone())
            .unwrap_or_default();
        self.apply_cmd_result(crate::command::CmdResult::Edit(
            crate::command::result::DocumentEdit::HatcheditApply {
                handle,
                name,
                scale: after.scale as f32,
                angle: after.angle_deg as f32,
                operation: crate::command::HatchEditOperation::PickBoundary {
                    select: method == 1,
                },
            },
        ))
    }
}

impl OpenCADStudio {
    /// An edit in Customize User Interface: the user's panels change and the
    /// My Tools tab follows at once.
    pub(in crate::app) fn on_ribbon_customize(
        &mut self,
        msg: crate::ui::window::ribbon_customize::Msg,
    ) -> Task<Message> {
        use crate::ui::window::ribbon_customize::Msg as M;
        if let Some(state) = self.menus.ribbon_customize.as_mut() {
            state.follow_keys(&msg);
        }
        // Going to the Panels or My commands page leaves Keyboard shortcuts.
        if matches!(
            msg,
            M::Own(crate::ui::window::user_command_editor::Msg::Show(_)) | M::EditCommand(_)
        ) {
            if let Some(state) = self.menus.ribbon_customize.as_mut() {
                state.keys = false;
                state.aliases = false;
            }
        }
        // A delete runs once its popup is answered yes; any answer closes it.
        if let Some(state) = self.menus.ribbon_customize.as_mut() {
            match msg {
                M::AskDelete(doomed) => {
                    state.ask_delete = Some(doomed);
                    return Task::none();
                }
                M::KeepIt => {
                    state.ask_delete = None;
                    return Task::none();
                }
                M::DeletePanel | M::Own(crate::ui::window::user_command_editor::Msg::Delete) => {
                    state.ask_delete = None;
                }
                _ => {}
            }
        }
        let msg = match msg {
            M::Own(msg) => return self.on_user_command_edit(msg),
            M::Shortcuts => {
                self.open_cui_keys();
                return Task::none();
            }
            M::Aliases => {
                self.open_cui_aliases();
                return Task::none();
            }
            M::ListScrolled(list, view) => {
                if let Some(state) = self.menus.ribbon_customize.as_mut() {
                    state.keys_mut(list).view = Some(view);
                }
                return Task::none();
            }
            M::SelectKey(row) => {
                if let Some(state) = self.menus.ribbon_customize.as_mut() {
                    state.keys_selected = Some(row);
                }
                return Task::none();
            }
            // A user's command picked on a panel opens on My commands.
            M::EditCommand(name) => {
                use crate::ui::window::user_command_editor::Msg as OwnMsg;
                let Some(index) = self
                    .ribbon
                    .user_commands()
                    .iter()
                    .position(|command| command.name.eq_ignore_ascii_case(name.trim()))
                else {
                    return Task::none();
                };
                let _ = self.on_user_command_edit(OwnMsg::Filter(String::new()));
                let _ = self.on_user_command_edit(OwnMsg::Show(true));
                return self.on_user_command_edit(OwnMsg::Select(index));
            }
            M::Review(msg) => return self.on_import_review(msg),
            M::Transfer(msg) => return self.on_cui_transfer(msg),
            M::Export => {
                self.open_cui_export();
                return Task::none();
            }
            M::Import => return super::cui_transfer::pick_import(),
            M::Imported(result) => {
                let picked = result.map(|read| read.map(|text| (String::new(), text)));
                return self.on_cui_transfer(
                    crate::ui::window::cui_transfer::Msg::Picked(picked),
                );
            }
            msg => msg,
        };
        let Some(state) = self.menus.ribbon_customize.as_mut() else {
            return Task::none();
        };
        let mut panels = self.ribbon.custom_panels().to_vec();
        let selected = state.selected.filter(|index| *index < panels.len());
        match msg {
            M::Select(index) => {
                if state.selected != Some(index) {
                    state.command = None;
                    state.preview_offset = 0;
                }
                state.selected = Some(index);
            }
            M::PreviewShift(step) => {
                let n = selected.and_then(|index| panels.get(index)).map_or(0, |p| p.commands.len());
                state.preview_offset = if step < 0 {
                    state.preview_offset.saturating_sub(1)
                } else {
                    (state.preview_offset + 1).min(n.saturating_sub(1))
                };
                return Task::none();
            }
            M::SelectCommand(index) => state.command = Some(index),
            M::NewPanel => {
                let title = (1..)
                    .map(|n| crate::tr!("ribbon-customize", "default-title", n = n))
                    .find(|title| !panels.iter().any(|panel| panel.title == *title))
                    .unwrap_or_default();
                panels.push(crate::ui::ribbon::CustomPanel {
                    title,
                    commands: Vec::new(),
                });
                state.selected = Some(panels.len() - 1);
                state.command = None;
            }
            M::DeletePanel => {
                if let Some(index) = selected {
                    panels.remove(index);
                    state.command = None;
                    state.selected = (!panels.is_empty()).then(|| index.min(panels.len() - 1));
                }
            }
            M::MovePanel(up) => {
                if let Some(index) = selected {
                    let other = if up {
                        index.checked_sub(1)
                    } else {
                        Some(index + 1)
                    };
                    if let Some(other) = other.filter(|other| *other < panels.len()) {
                        panels.swap(index, other);
                        state.selected = Some(other);
                    }
                }
            }
            M::Title(title) => {
                if let Some(panel) = selected.and_then(|index| panels.get_mut(index)) {
                    panel.title = title;
                }
            }
            M::Draft(text) => {
                state.draft = text;
                state.suggestions_hidden = false;
                return Task::none();
            }
            M::HideSuggestions => {
                state.suggestions_hidden = true;
                return Task::none();
            }
            M::AddCommand => {
                let typed = state.draft.trim().to_uppercase();
                state.draft.clear();
                if let (Some(panel), false) = (
                    selected.and_then(|index| panels.get_mut(index)),
                    typed.is_empty(),
                ) {
                    let command = self.resolve_alias(&typed).unwrap_or(typed);
                    panel.commands.push(command);
                }
            }
            M::PickSuggestion(name) => {
                state.draft = name;
                return self.on_ribbon_customize(M::AddCommand);
            }
            M::RemoveCommand => {
                if let (Some(panel), Some(at)) =
                    (selected.and_then(|index| panels.get_mut(index)), state.command)
                {
                    if at < panel.commands.len() {
                        panel.commands.remove(at);
                        // The next row (or the new last one) stays picked.
                        state.command = (!panel.commands.is_empty())
                            .then(|| at.min(panel.commands.len() - 1));
                    }
                }
            }
            M::MoveCommand(up) => {
                if let (Some(panel), Some(at)) =
                    (selected.and_then(|index| panels.get_mut(index)), state.command)
                {
                    let other = if up { at.checked_sub(1) } else { Some(at + 1) };
                    if let Some(other) = other.filter(|other| *other < panel.commands.len()) {
                        panel.commands.swap(at, other);
                        state.command = Some(other);
                    }
                }
            }
            M::Own(_)
            | M::Review(_)
            | M::EditCommand(_)
            | M::Transfer(_)
            | M::Shortcuts
            | M::Aliases
            | M::SelectKey(_)
            | M::ListScrolled(..)
            | M::AskDelete(_)
            | M::KeepIt => return Task::none(),
            // Handled above.
            M::Export | M::Import | M::Imported(_) => return Task::none(),
            M::Exported(result) => {
                match result {
                    Some(Ok(path)) => self.command_line.push_info(
                        crate::tr!("ribbon-customize", "exported", path = path).as_ref(),
                    ),
                    Some(Err(error)) => self.command_line.push_error(
                        crate::tr!("ribbon-customize", "export-failed", error = error).as_ref(),
                    ),
                    None => {}
                }
                return Task::none();
            }
        }
        self.ribbon.set_custom_panels(panels);
        self.save_config();
        Task::none()
    }
}

impl OpenCADStudio {
    /// Customize User Interface, opened (or brought forward) on its
    /// Keyboard shortcuts page: where Options and the old Keyboard
    /// Shortcuts window lead now.
    pub(in crate::app) fn open_cui_keys_page(&mut self) {
        self.open_cui();
        self.open_cui_keys();
    }

    /// Customize User Interface on its Command aliases page (ALIASEDIT).
    pub(in crate::app) fn open_cui_aliases_page(&mut self) {
        self.open_cui();
        self.open_cui_aliases();
    }

    /// Customize User Interface, opened or brought forward as it is.
    fn open_cui(&mut self) {
        let _ = self.update(Message::Ribbon(crate::ui::ribbon::RibbonMsg::CustomizeOpen));
    }

    /// Command aliases inside Customize User Interface: the first visit
    /// loads the aliases in use into the editor's rows; later visits keep
    /// the rows as they were left.
    fn open_cui_aliases(&mut self) {
        let Some(state) = self.menus.ribbon_customize.as_mut() else {
            return;
        };
        state.aliases = true;
        state.keys = false;
        state.own.shown = false;
        if std::mem::replace(&mut state.aliases_loaded, true) {
            return;
        }
        let mut rows: Vec<(String, String)> = self
            .command_aliases
            .iter()
            .map(|(alias, command)| (alias.clone(), command.clone()))
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        self.alias_editor = crate::ui::window::alias_editor::AliasEditor {
            alias_editor_rows: rows,
            ..Default::default()
        };
    }

    /// Keyboard shortcuts inside Customize User Interface: the first visit
    /// loads the saved keys into the editor's rows; later visits keep the
    /// rows as they were left.
    fn open_cui_keys(&mut self) {
        let Some(state) = self.menus.ribbon_customize.as_mut() else {
            return;
        };
        state.keys = true;
        state.aliases = false;
        state.own.shown = false;
        if std::mem::replace(&mut state.keys_loaded, true) {
            return;
        }
        state.keys_selected = None;
        let mut rows: Vec<(String, String)> = self
            .shortcut_editor
            .shortcut_bindings
            .iter()
            .map(|(key, command)| (key.clone(), command.clone()))
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        let editor = &mut self.shortcut_editor;
        editor.shortcut_editor_rows = rows;
        editor.shortcut_filter.clear();
        editor.shortcut_capture_row = None;
        editor.shortcut_pending_add = false;
        editor.shortcut_suggest = None;
        editor.shortcut_reset_confirm = false;
        editor.shortcut_close_confirm = false;
    }
}

impl OpenCADStudio {
    /// Where new toolbars line up: past the left dock, under the menu bar
    /// and the drawing tabs.
    pub(in crate::app) fn toolbar_origin(&self) -> iced::Point {
        let left = self.dock_column_width(crate::app::config::DockSide::Left)
            + self.dock_strip_width(crate::app::config::DockSide::Left);
        iced::Point::new(left + 8.0, 74.0)
    }
}

impl OpenCADStudio {
    /// The points of the closed areas picked with Ctrl+click, for the command
    /// that starts; they are no longer picked.
    fn take_picked_areas(&mut self, i: usize) -> Vec<glam::DVec3> {
        let session = &mut self.tabs[i].scene.session;
        let areas = std::mem::take(&mut session.selection_set.boundaries);
        if !areas.is_empty() {
            session.bump_selection_set();
        }
        areas.into_iter().map(|picked| glam::DVec3::from_array(picked.at)).collect()
    }

    /// Give the running command `areas` as its picked points, after `task`.
    fn feed_picked_areas(&mut self, task: Task<Message>, areas: Vec<glam::DVec3>) -> Task<Message> {
        areas.into_iter().fold(task, |task, at| {
            if self.tabs[self.active_tab].active_cmd.is_none() {
                return task;
            }
            task.chain(self.feed_command(crate::command::StepInput::Point(at)))
        })
    }

    /// ERASE / Delete of `handles` as one undo step. A polyline picked by
    /// segment or vertex (Ctrl+click) loses only those; the rest stays, open
    /// at an erased segment (#3552). A mesh loses its picked faces.
    pub(in crate::app) fn erase_selected_handles(
        &mut self,
        i: usize,
        handles: &[document::Handle],
    ) {
        // Faces picked on a solid (Ctrl+click) are deleted from it; the solid
        // stays.
        let mut handles = handles.to_vec();
        self.picked_face_edits(i, &mut handles, None, |picks, handle| {
            Some(crate::command::SolidEditRequest {
                handle,
                picks,
                action: crate::command::SolidEditAction::DeleteFaces,
            })
        });
        if handles.is_empty() {
            return;
        }
        let handles = &handles[..];
        let remains: Vec<document::EntityType> = handles
            .iter()
            .filter_map(|h| {
                let scene = &self.tabs[i].scene;
                scene.polyline_without_picked_segments(*h).or_else(|| scene.mesh_without_picked_parts(*h))
            })
            .flatten()
            .collect();
        // Erase is delta-safe unless a target is in a group (group cleanup
        // rewrites document.objects).
        let delta_safe = self.delta_erase_safe(i, handles);
        let pending = self.begin_undo(i, "ERASE", handles.len(), delta_safe);
        // Stash the erased entities so OOPS can restore them.
        self.copied.oops_cache = handles
            .iter()
            .filter_map(|h| self.tabs[i].scene.session.document.get_entity_arc(*h))
            .collect();
        self.tabs[i].scene.erase_entities(handles);
        for piece in remains {
            self.tabs[i].scene.add_entity_clone(piece);
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
    }
}

#[cfg(test)]
mod ribbon_customize_suggestion_tests {
    use crate::app::OpenCADStudio;
    use crate::ui::window::ribbon_customize::{suggestions, Msg, State};

    fn app_with_panel() -> OpenCADStudio {
        let mut app = OpenCADStudio::new_for_test();
        app.ribbon
            .set_custom_panels(vec![crate::ui::ribbon::CustomPanel {
                title: "Mine".into(),
                commands: Vec::new(),
            }]);
        app.menus.ribbon_customize = Some(State {
            selected: Some(0),
            ..State::default()
        });
        app
    }

    #[test]
    fn suggestions_rank_prefix_before_substring_and_are_capped() {
        let none = rustc_hash::FxHashMap::default();
        let found = suggestions("lin", crate::app::commands::command_names(), &[], &none);
        assert!(!found.is_empty() && found.len() <= 6);
        assert!(found.contains(&"LINE".to_owned()));
        let first_substring = found.iter().position(|n| !n.starts_with("LIN"));
        let last_prefix = found.iter().rposition(|n| n.starts_with("LIN"));
        if let (Some(sub), Some(pre)) = (first_substring, last_prefix) {
            assert!(pre < sub, "prefix matches come first: {found:?}");
        }
        // Substring match: typed text found inside a name.
        assert!(
            suggestions("ayer", crate::app::commands::command_names(), &[], &none)
                .iter()
                .any(|n| n.contains("AYER"))
        );
        assert!(suggestions("", crate::app::commands::command_names(), &[], &none).is_empty());
        assert!(
            suggestions("QQQQZZ", crate::app::commands::command_names(), &[], &none).is_empty()
        );
    }

    #[test]
    fn suggestions_include_plugin_commands() {
        let none = rustc_hash::FxHashMap::default();
        let found = suggestions(
            "zzplug",
            crate::app::commands::command_names(),
            &["ZzPlugCmd".to_owned()],
            &none,
        );
        assert_eq!(found, vec!["ZZPLUGCMD".to_owned()]);
    }

    #[test]
    fn picking_a_suggestion_goes_through_the_add_path() {
        let mut app = app_with_panel();
        let _ = app.on_ribbon_customize(Msg::PickSuggestion("LINE".to_owned()));
        assert_eq!(app.ribbon.custom_panels()[0].commands, vec!["LINE"]);
        assert!(app.menus.ribbon_customize.as_ref().unwrap().draft.is_empty());
        // The add path resolves an alias to its command, as typing it would.
        app.command_aliases
            .insert("QQ".to_owned(), "CIRCLE".to_owned());
        let _ = app.on_ribbon_customize(Msg::PickSuggestion("QQ".to_owned()));
        assert_eq!(
            app.ribbon.custom_panels()[0].commands,
            vec!["LINE", "CIRCLE"]
        );
    }

    /// The customize window as it is drawn: where the label is, when any of
    /// it shows.
    fn shown(app: &OpenCADStudio, label: &str) -> Option<iced::Rectangle> {
        let mut ui = iced_test::Simulator::with_size(
            iced::Settings::default(),
            iced::Size::new(1280.0, 900.0),
            app.view_main(),
        );
        ui.find(label.to_string())
            .ok()
            .and_then(|found| found.visible_bounds())
    }

    fn open_window_with_draft(draft: &str) -> (OpenCADStudio, Vec<String>) {
        let mut app = app_with_panel();
        app.active_modal = Some(crate::app::ModalKind::RibbonCustomize);
        let _ = app.on_ribbon_customize(Msg::Draft(draft.to_owned()));
        let wanted = suggestions(
            draft,
            app.command_line.command_names,
            &app.command_line.dynamic_commands,
            &app.command_aliases,
        );
        (app, wanted)
    }

    /// The window is sized before anything is typed, so the rows must fit in
    /// the size it has then: every row shows, above the Close row, and the
    /// Close row stays where it was with an empty box.
    #[test]
    fn suggestion_rows_show_without_growing_the_window() {
        let (empty, none) = open_window_with_draft("");
        assert!(none.is_empty());
        let close_before = shown(&empty, "Close").expect("Close shows with an empty box");

        let (typed, wanted) = open_window_with_draft("lin");
        assert_eq!(wanted.len(), 6, "a full list: {wanted:?}");
        let close_after = shown(&typed, "Close").expect("Close still shows with the rows");
        assert_eq!(
            close_after, close_before,
            "the rows must not move the Close row"
        );
        for name in &wanted {
            let row = shown(&typed, name).unwrap_or_else(|| panic!("{name} does not show"));
            assert!(
                row.height > 10.0 && row.y + row.height <= close_after.y,
                "{name} {row:?} is cut off or under the Close row {close_after:?}"
            );
        }
    }

    /// A click on a row in the drawn window adds that command.
    #[test]
    fn clicking_a_suggestion_row_adds_the_command() {
        let (mut app, wanted) = open_window_with_draft("lin");
        let last = wanted.last().expect("a suggestion").clone();
        let messages: Vec<_> = {
            let mut ui = iced_test::Simulator::with_size(
                iced::Settings::default(),
                iced::Size::new(1280.0, 900.0),
                app.view_main(),
            );
            ui.click(last.clone()).expect("the last row can be clicked");
            ui.into_messages().collect()
        };
        for message in messages {
            let _ = app.update(message);
        }
        assert_eq!(app.ribbon.custom_panels()[0].commands, vec![last]);
    }
}

inventory::submit!(crate::command::CommandStart::new(&["EDCONSTRAINT"], || {
    Box::new(crate::modules::parametric::EqualDistanceConstraintCommand::new())
}));

inventory::submit!(crate::command::CommandStart::new(
    &["IMPRINT"],
    || Box::new(crate::modules::model::solidedit_cmd::SolidEditCommand::imprint())
));

/// ── Draw commands ──────────────────────────────────────────────
fn start_mline(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::mline::MlineCommand;
    let header = &app.tabs[i].scene.session.document.header;
    let style_name = header.multiline_style.clone();
    let scale = header.multiline_scale;
    let justification = header.multiline_justification;
    let styles = app.tabs[i]
        .scene
        .session.document
        .objects
        .iter()
        .filter_map(|(handle, object)| match object {
            document::objects::ObjectType::MLineStyle(style) => {
                Some((*handle, style.clone()))
            }
            _ => None,
        })
        .collect();
    let cmd_obj = MlineCommand::with_styles(styles, style_name, scale, justification);
    app.command_line.push_info(&cmd_obj.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd_obj));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MLINE"],
    start_mline
));

fn start_revcloud(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::draw::revcloud::RevCloudCommand;
    // REVCLOUDAPPROXARCLEN, or (while it is 0) a twentieth of the
    // view's diagonal.
    let stored = crate::io::drawing_variable(
        &app.tabs[i].scene.session.document,
        crate::entities::revcloud::ARC_LENGTH_VARIABLE,
    )
    .and_then(|value| value.trim().parse::<f64>().ok())
    .filter(|value| value.is_finite() && *value > 0.0);
    let view_height = app.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0;
    let arc_length = stored.unwrap_or_else(|| {
        crate::entities::revcloud::view_arc_length(
            view_height,
            app.tabs[i].scene.view_aspect(),
        )
        .max(1.0e-6)
    });
    let mut command = RevCloudCommand::new(arc_length, stored.is_some());
    let mut prompt = command.prompt();
    // The ribbon's Rectangular / Polygonal / Freehand choose the
    // type first, as `_R` / `_P` / `_F` after the command.
    if let Some(mode) = cmd.strip_prefix("REVCLOUD_") {
        app.command_line.push_info(&prompt);
        command.on_text_input(&mode[..1]);
        prompt = command.prompt();
    }
    app.command_line.push_info(&prompt);
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &[
        "REVCLOUD",
        "REVCLOUD_RECTANGULAR",
        "REVCLOUD_POLYGONAL",
        "REVCLOUD_FREEHAND"
    ],
    start_revcloud
));

fn start_circle_ttr(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::circle::CircleTTRCommand;
    let new_cmd = CircleTTRCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.point_input.pre_cmd_tangent = Some(app.snapper.is_on(crate::snap::SnapType::Tangent));
    app.snapper.enabled.insert(crate::snap::SnapType::Tangent);
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CIRCLE_TTR"],
    start_circle_ttr
));

fn start_circle_ttt(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::circle::CircleTTTCommand;
    let new_cmd = CircleTTTCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.point_input.pre_cmd_tangent = Some(app.snapper.is_on(crate::snap::SnapType::Tangent));
    app.snapper.enabled.insert(crate::snap::SnapType::Tangent);
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CIRCLE_TTT"],
    start_circle_ttt
));

fn start_rect(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::shapes::RectCommand;
    let new_cmd = RectCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    if app.drafting_settings.ortho_mode {
        app.drafting_settings.rect_suppressed_ortho = true;
        app.drafting_settings.ortho_mode = false;
    }
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RECT", "RECTANG"],
    start_rect
));

fn start_rect_rot(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::shapes::RectRotCommand;
    let new_cmd = RectRotCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    if app.drafting_settings.ortho_mode {
        app.drafting_settings.rect_suppressed_ortho = true;
        app.drafting_settings.ortho_mode = false;
    }
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RECT_ROT"],
    start_rect_rot
));

fn start_rect_cen(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::shapes::RectCenCommand;
    let new_cmd = RectCenCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    if app.drafting_settings.ortho_mode {
        app.drafting_settings.rect_suppressed_ortho = true;
        app.drafting_settings.ortho_mode = false;
    }
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RECT_CEN"],
    start_rect_cen
));

fn start_poly_e(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::draw::shapes::PolyECommand;
    let new_cmd = if cmd == "_POLY_E_EDGE" {
        PolyECommand::at_first_endpoint()
    } else {
        PolyECommand::new()
    };
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POLY_E"],
    start_poly_e
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_POLY_E_EDGE"],
    start_poly_e
));

fn start_edge(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::face3d::FaceEdgeCommand;
    let faces = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Face3D(face) => {
                Some((face.common.handle, face.as_ref().clone()))
            }
            _ => None,
        })
        .collect();
    let new_cmd = FaceEdgeCommand::new(faces);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EDGE"],
    start_edge
));

/// 2D filled solid. Reached via SO / SOLID2D — the bare SOLID verb is
/// currently the shaded-display toggle (token collision tracked).
fn start_centerline(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::centerline::CenterLineCommand;
    let settings = app.tabs[i].scene.centerline_settings();
    let names = app.tabs[i].scene.session.layer_names_for_center();
    let new_cmd = CenterLineCommand::new(settings, names);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CENTERLINE"],
    start_centerline
));

fn start_centermark(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::dimcenter::CenterMarkCommand;
    let settings = app.tabs[i].scene.centerline_settings();
    let names = app.tabs[i].scene.session.layer_names_for_center();
    let new_cmd = CenterMarkCommand::new(settings, names);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CENTERMARK"],
    start_centermark
));

fn start_sketch(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::sketch::SketchCommand;
    let header = &app.tabs[i].scene.session.document.header;
    let new_cmd = SketchCommand::new(
        header.sketch_type,
        header.sketch_increment,
        header.sketch_tolerance,
    );
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SKETCH"],
    start_sketch
));

fn start_reverse(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::reverse::ReverseCommand;
    if app.tabs[i].scene.session.selection_set.selected.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let selection = SelectObjectsCommand::new("REVERSE");
        app.command_line.push_info(&selection.prompt());
        app.tabs[i].active_cmd = Some(Box::new(selection));
    } else {
        let replacements = app.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .filter(|(handle, _)| !app.tabs[i].scene.is_layer_locked(*handle))
            .filter_map(|(handle, entity)| {
                ReverseCommand::reversed(entity)
                    .map(|reversed| (handle, vec![reversed]))
            })
            .collect::<Vec<_>>();
        if !replacements.is_empty() {
            return Some(app.apply_cmd_result(
                crate::command::CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, Vec::new())),
            ));
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REVERSE"],
    start_reverse
));

/// GAPCHECK steps through small openings between the loose ends
/// of the selected curves; it changes nothing.
fn start_gapcheck(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::manage::gapcheck::{curve_ends, GapCheckCommand};
    if app.tabs[i].scene.session.selection_set.selected.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let selection = SelectObjectsCommand::new("GAPCHECK");
        app.command_line.push_info(&selection.prompt());
        app.tabs[i].active_cmd = Some(Box::new(selection));
    } else {
        let ends = curve_ends(app.tabs[i].scene.selected_entities());
        let command = GapCheckCommand::new(ends);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GAPCHECK"],
    start_gapcheck
));

/// ── Modify commands ────────────────────────────────────────────
/// MOVE works from picked points, so it already relocates entities
/// in 3D; 3DMOVE is the same operation.
fn start_move(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("MOVE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::translate::MoveCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = MoveCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MOVE", "3DMOVE"],
    start_move
));

fn start_rotate(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ROTATE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::rotate::RotateCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = RotateCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ROTATE"],
    start_rotate
));

/// MOCORO: move, copy, rotate and scale from one repeating prompt. Objects on
/// locked layers are left out, as in MOVE.
fn start_mocoro(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("MOCORO");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::mocoro::MocoroCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = MocoroCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MOCORO"],
    start_mocoro
));

fn start_torient(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("TORIENT");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::torient::TorientCommand;
        let entities: Vec<_> = handles
            .iter()
            .filter_map(|&h| {
                app.tabs[i]
                    .scene
                    .session.document
                    .get_entity(h)
                    .cloned()
                    .map(|e| (h, e))
            })
            .collect();
        let cam_rot = app.tabs[i].scene.view_state.camera.borrow().rotation;
        let right = cam_rot * glam::Vec3::X;
        let view_twist = right.y.atan2(right.x) as f64;
        let new_cmd = TorientCommand::new(entities, view_twist);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TORIENT"],
    start_torient
));

fn start_point(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::draw::point::PointCommand;
    let new_cmd = if cmd == "MULTIPOINT" {
        PointCommand::multiple()
    } else {
        PointCommand::new()
    };
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POINT", "MULTIPOINT"],
    start_point
));

fn start_hatch(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::hatch::HatchCommand;
    let perf_hatch = crate::perf::enabled();
    let hatch_start = perf_hatch.then(iced::time::Instant::now);
    let working_plane = if app.tabs[i].editing_model_space() {
        app.tabs[i].ucs_xform().working_plane()
    } else {
        crate::command::WorkingPlane::default()
    };
    let normal = working_plane.z.normalize_or(glam::DVec3::Z);
    let elevation = working_plane.origin.dot(normal);
    let storage = crate::entities::curve::ocs_plane(
        document::types::Vector3::new(normal.x, normal.y, normal.z),
        elevation,
    );
    let plane = crate::command::WorkingPlane::new(
        glam::DVec3::from_array(storage.origin),
        glam::DVec3::from_array(storage.x_axis),
        glam::DVec3::from_array(storage.y_axis),
    );
    let selected = app.tabs[i].scene.selected_handles_in_order();
    let sources_started = crate::perf::enabled().then(iced::time::Instant::now);
    let boundary_sources = app.tabs[i].scene.boundary_sources_for_selection(plane, 1.0e-6, &selected);
    let sources_ms = crate::perf::elapsed_ms(sources_started);
    let source_count = boundary_sources.len();
    let inherited = selected.iter().find_map(|handle| {
        let model = app.tabs[i].scene.models.hatches.get(handle)?.clone();
        let common = app.tabs[i].scene.session.document.get_entity(*handle)?.common();
        Some((model, common.color, common.transparency))
    });
    // -HATCH (scripts, LISP) always starts at the internal point prompt,
    // where its first answers (Properties, Select objects) are read.
    // Closed areas picked with Ctrl+click are its internal points.
    let areas = app.take_picked_areas(i);
    let pick_start = (app.hatch_ui.hatch_dash_start || !areas.is_empty()) && selected.is_empty();
    let new_cmd = HatchCommand::new(boundary_sources, selected, inherited, plane)
        .with_deferred_screen_sources()
        .with_origin(app.tabs[i].scene.session.document.hatch_origin())
        .with_associative(app.prefs.hatch_associative)
        .with_gap_tolerance(app.prefs.hatch_gap_tolerance)
        .with_prefs(app.hatch_ui.hatch_prefs);
    let new_cmd = if pick_start { new_cmd.with_pick_start() } else { new_cmd };
    if let Some(message) = new_cmd.start_message() {
        app.command_line.push_output(&message);
    }
    app.hatch_ui.hatch_drafts = Default::default();
    app.hatch_ui.hatch_panel_shown = false;
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    app.refresh_area_preview(i);
    let total_ms = crate::perf::elapsed_ms(hatch_start);
    if perf_hatch && total_ms >= 1.0 {
        crate::perf_record!(
            "[perf] hatch-command-start total={total_ms:.1}ms sources={source_count} source-query={sources_ms:.1}ms"
        );
    }
    let task = app.finish_dispatch(command_text);
    Some(app.feed_picked_areas(task, areas))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HATCH"],
    start_hatch
));

impl OpenCADStudio {
    /// HATCHEDIT on a hatch, showing its own pattern, scale, angle and
    /// appearance. `None` when the object is not a hatch.
    pub(in crate::app) fn hatchedit_on(
        &self,
        i: usize,
        handle: document::Handle,
    ) -> Option<crate::modules::draw::draw::hatchedit::HatcheditCommand> {
        use crate::modules::draw::draw::hatchedit::HatcheditCommand;
        let scene = &self.tabs[i].scene;
        let model = scene.models.hatches.get(&handle)?;
        let document = &scene.session.document;
        let entity = document.get_entity(handle);
        let annotative =
            entity.is_some_and(|entity| crate::scene::annotative::is_annotative(document, entity));
        let (scale, angle) = match entity {
            Some(document::EntityType::Hatch(hatch)) => (
                hatch.pattern_scale as f32,
                hatch.pattern_angle.to_degrees() as f32,
            ),
            _ => (model.scale, model.angle_offset.to_degrees()),
        };
        Some(
            HatcheditCommand::with_handle(handle, model.name.clone(), scale, angle, annotative)
                .with_appearance(
                    entity,
                    document.header.current_entity_color,
                    document.current_entity_transparency(),
                )
                .with_origin(document.hatch_origin()),
        )
    }
}

fn start_hatchedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::hatchedit::HatcheditCommand;
    // Each edit shows the picked hatch's own values: what was typed into the
    // panel for the last hatch must not stay in its boxes (#333).
    app.hatch_ui.hatch_drafts = Default::default();
    // If a single hatch is already selected, skip the pick step.
    let sel = app.tabs[i].scene.selected_entities();
    if sel.len() == 1 {
        let (h, _) = sel[0];
        if let Some(cmd) = app.hatchedit_on(i, h) {
            app.command_line.push_info(&cmd.prompt());
            app.tabs[i].active_cmd = Some(Box::new(cmd));
        } else {
            app.command_line.push_error(
                crate::t!("HATCHEDIT: selected entity is not a hatch.").as_ref(),
            );
        }
    } else {
        let cmd = HatcheditCommand::new()
            .with_appearance(
                None,
                app.tabs[i].scene.session.document.header.current_entity_color,
                app.tabs[i].scene.session.document.current_entity_transparency(),
            )
            .with_origin(app.tabs[i].scene.session.document.hatch_origin());
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HATCHEDIT"],
    start_hatchedit
));

/// A hatch selected beforehand is used at once, as HATCHEDIT does; without
/// one the command asks for objects.
fn start_hatch_generate_boundary(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    use crate::modules::draw::draw::hatch_generate_boundary::HatchGenerateBoundaryCommand;
    let selected = app.tabs[i].scene.selected_entities();
    let has_hatch = selected
        .iter()
        .any(|(_, entity)| matches!(entity, document::EntityType::Hatch(_)));
    let handles: Vec<document::Handle> = selected.into_iter().map(|(handle, _)| handle).collect();
    let command = HatchGenerateBoundaryCommand::default();
    if !has_hatch {
        app.command_line.push_info(&command.prompt());
    }
    app.tabs[i].active_cmd = Some(Box::new(command));
    let task = app.finish_dispatch(command_text);
    if !has_hatch {
        return Some(task);
    }
    Some(app.feed_command(crate::command::StepInput::SelectionComplete(handles)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HATCHGENERATEBOUNDARY"],
    start_hatch_generate_boundary
));

fn start_gradient(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::hatch::HatchCommand;
    let plane = crate::command::WorkingPlane::default();
    let boundary_sources = app.tabs[i].scene.boundary_sources_on_screen(plane, 1.0e-6);
    let new_cmd = HatchCommand::new(boundary_sources, Vec::new(), None, plane)
        .gradient()
        .with_origin(app.tabs[i].scene.session.document.hatch_origin())
        .with_associative(app.prefs.hatch_associative)
        .with_gap_tolerance(app.prefs.hatch_gap_tolerance)
        .with_prefs(app.hatch_ui.hatch_prefs);
    if let Some(message) = new_cmd.start_message() {
        app.command_line.push_output(&message);
    }
    app.hatch_ui.hatch_drafts = Default::default();
    app.hatch_ui.hatch_panel_shown = false;
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    app.refresh_area_preview(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GRADIENT"],
    start_gradient
));

fn start_boundary(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::hatch::BoundaryCommand;
    let plane = if app.tabs[i].editing_model_space() {
        app.tabs[i].ucs_xform().working_plane()
    } else {
        crate::command::WorkingPlane::default()
    };
    let sources = app.tabs[i].scene.boundary_sources_on_screen(plane, 1.0e-6);
    let selected = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(handle, _)| *handle)
        .collect();
    let new_cmd =
        BoundaryCommand::new(sources, selected, plane, app.prefs.hatch_gap_tolerance);
    let areas = app.take_picked_areas(i);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    let task = app.finish_dispatch(command_text);
    Some(app.feed_picked_areas(task, areas))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BOUNDARY"],
    start_boundary
));

fn start_ellipse_center(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::ellipse::EllipseCommand;
    let pellipse = app.tabs[i]
        .scene
        .session.document
        .header
        .create_ellipse_as_polyline;
    crate::modules::draw::defaults::set_pellipse(pellipse);
    app.sync_iso_axes();
    let new_cmd = EllipseCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["ELLIPSE_CENTER"],
    start_ellipse_center
));

fn start_ellipse(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::ellipse::EllipseAxisCommand;
    let pellipse = app.tabs[i]
        .scene
        .session.document
        .header
        .create_ellipse_as_polyline;
    crate::modules::draw::defaults::set_pellipse(pellipse);
    app.sync_iso_axes();
    let new_cmd = EllipseAxisCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ELLIPSE", "ELLIPSE_AXIS"],
    start_ellipse
));

fn start_ellipse_arc(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::ellipse::EllipseArcCommand;
    let pellipse = app.tabs[i]
        .scene
        .session.document
        .header
        .create_ellipse_as_polyline;
    crate::modules::draw::defaults::set_pellipse(pellipse);
    app.sync_iso_axes();
    let new_cmd = EllipseArcCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ELLIPSE_ARC"],
    start_ellipse_arc
));

fn start_ellipse_iso(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::ellipse::EllipseIsoCommand;
    let pellipse = app.tabs[i]
        .scene
        .session.document
        .header
        .create_ellipse_as_polyline;
    crate::modules::draw::defaults::set_pellipse(pellipse);
    app.sync_iso_axes();
    let new_cmd = EllipseIsoCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["ELLIPSE_ISO"],
    start_ellipse_iso
));

impl OpenCADStudio {
    /// Hand the isometric drafting axes to the drawing commands (ELLIPSE
    /// Isocircle), after any change of the mode or the plane.
    pub(crate) fn sync_iso_axes(&self) {
        crate::modules::draw::defaults::set_iso_axes(
            self.prefs
                .isometric_drafting
                .then(|| self.prefs.iso_plane.angles()),
        );
    }
}

fn start_spline(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::draw::spline::SplineCommand;
    let new_cmd = if cmd == "SPLINECV" {
        SplineCommand::control_vertices()
    } else {
        SplineCommand::new()
    }
    .with_document(&app.tabs[i].scene.session.document);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SPLINE", "SPLINECV"],
    start_spline
));

fn start_mirror(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("MIRROR");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::mirror::MirrorCommand;
        let (wires, text_ghosts) = app.tabs[i].scene.mirror_preview_parts(&handles);
        let mirror_text = app.tabs[i].scene.session.document.header.mirror_text;
        let new_cmd = MirrorCommand::new(handles, wires, text_ghosts, mirror_text);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MIRROR"],
    start_mirror
));

fn start_erase(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // A selected Block Editor parameter/action erases like Delete.
    if app.tabs[i].selected_authoring.is_some()
        && app.tabs[i].scene.session.selection_set.selected.is_empty()
    {
        return Some(app.update(Message::SelectionEdit(SelectionEditMsg::DeleteSelected)));
    }
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ERASE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        // Erasing an associative hatch drops its link to its boundary.
        let associative_hatch = handles.iter().any(|h| {
            matches!(
                app.tabs[i].scene.session.document.get_entity(*h),
                Some(document::EntityType::Hatch(hatch)) if hatch.is_associative
            )
        });
        app.erase_selected_handles(i, &handles);
        if associative_hatch {
            app.command_line
                .push_output(&crate::tr!("hatch-cmd", "associativity-removed"));
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ERASE"],
    start_erase
));

/// ── Persistent constraints ────────────────────────────────────
fn start_constraintbar(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::parametric::ConstraintBarOptionCommand;

    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() && cmd == "CONSTRAINTBAR" {
        use crate::modules::draw::select::SelectObjectsCommand;
        let command =
            SelectObjectsCommand::routed("CONSTRAINTBAR", "CONSTRAINTBAR_OPTIONS");
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else if handles.is_empty() {
        app.command_line.push_output("No objects selected.");
    } else {
        let command = ConstraintBarOptionCommand::new(handles);
        app.command_line.push_info(&command.prompt());
        app.command_line.set_step_options(command.options());
        app.tabs[i].active_cmd = Some(Box::new(command));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CONSTRAINTBAR"],
    start_constraintbar
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["CONSTRAINTBAR_OPTIONS"],
    start_constraintbar
));

fn start_gcshow(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else {
        let scope = app.tabs[i].current_parametric_scope();
        let dimensional = cmd.starts_with("DC");
        let visible = !matches!(cmd, "GCHIDE" | "DCHIDE");
        let count = app.tabs[i].scene.set_parametric_constraint_visibility(
            scope,
            Some(&handles),
            dimensional,
            visible,
        );
        app.command_line.push_output(
            format!("{} constraint indicator(s) updated.", count).as_str(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCSHOW", "GCHIDE", "DCSHOW", "DCHIDE"],
    start_gcshow
));

fn start_gcreset(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        app.command_line
            .push_error(crate::t!("No objects selected.").as_ref());
    } else {
        let scope = app.tabs[i].current_parametric_scope();
        let count = app.tabs[i].scene.set_parametric_constraint_visibility(
            scope,
            Some(&handles),
            false,
            true,
        );
        if count == 0 {
            app.command_line.push_output(
                crate::t!("No constraint indicators on the selection.").as_ref(),
            );
        } else {
            app.command_line.push_output(
                crate::tf!("{} constraint indicator(s) reset.", count).as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCRESET"],
    start_gcreset
));

fn start_constraintbar_reset(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        app.command_line.push_output("No objects selected.");
    } else {
        let scope = app.tabs[i].current_parametric_scope();
        let count = app.tabs[i].scene.set_parametric_constraint_visibility(
            scope,
            Some(&handles),
            false,
            true,
        );
        app.command_line
            .push_output(format!("{} constraint bar(s) reset.", count).as_str());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["CONSTRAINTBAR_RESET"],
    start_constraintbar_reset
));

fn start_gcshowall(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let scope = app.tabs[i].current_parametric_scope();
    let dimensional = cmd.starts_with("DC");
    let visible = matches!(cmd, "GCSHOWALL" | "DCSHOWALL");
    let count = app.tabs[i].scene.set_parametric_constraint_visibility(
        scope,
        None,
        dimensional,
        visible,
    );
    app.command_line
        .push_output(crate::tf!("{} constraint indicator(s) updated.", count).as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCSHOWALL", "GCHIDEALL", "DCSHOWALL", "DCHIDEALL"],
    start_gcshowall
));

fn start_delconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else {
        let scope = app.tabs[i].current_parametric_scope();
        let Some(before) = app.tabs[i].scene.parametric_constraint_set(scope).cloned()
        else {
            app.command_line.push_output("No constraints found.");
            return None;
        };
        let mut ids: Vec<_> = before
            .constraints
            .iter()
            .filter(|constraint| {
                constraint
                    .refs
                    .iter()
                    .any(|reference| handles.contains(&reference.entity))
            })
            .map(|constraint| constraint.id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            app.command_line.push_output("No constraints found.");
            return None;
        }
        let dimensions: Vec<document::Handle> = ids
            .iter()
            .filter_map(|id| before.dimensions.get(id).copied())
            .collect();
        let parameters: Vec<String> = ids
            .iter()
            .filter_map(|id| before.get(*id))
            .filter_map(|constraint| match &constraint.driving_param {
                Some(crate::scene::named_parameters::DrivingValue::Named(name)) => {
                    Some(name.clone())
                }
                _ => None,
            })
            .collect();
        let pending = app.begin_undo(
            i,
            "Delete constraints",
            handles.len(),
            dimensions.is_empty(),
        );
        app.tabs[i]
            .scene
            .record_undo_parametric_constraints_before(scope, before);
        let set = app.tabs[i].scene.parametric_constraint_set_mut(scope);
        for id in &ids {
            set.remove(*id);
        }
        app.purge_dimensional_extras(i, dimensions, parameters);
        app.tabs[i].scene.bump_constraints_epoch();
        let changes: Vec<_> = handles
            .iter()
            .copied()
            .map(|handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        app.tabs[i].scene.bump_entities(&changes);
        app.tabs[i].dirty = true;
        app.refresh_properties();
        app.command_line
            .push_output(format!("{} constraint(s) deleted.", ids.len()).as_str());
        if let Some(pd) = pending {
            app.commit_undo_delta(i, pd);
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DELCONSTRAINT"],
    start_delconstraint
));

fn start_constraintsettings(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.auto_constrain.auto_constrain_saved = Some(app.prefs.auto_constrain.clone());
    app.auto_constrain.auto_constrain_selected_row = 0;
    app.auto_constrain.auto_constrain_distance_input =
        format!("{}", app.prefs.auto_constrain.distance_tolerance);
    app.auto_constrain.auto_constrain_angle_input =
        format!("{}", app.prefs.auto_constrain.angle_tolerance_deg);
    app.active_modal = Some(crate::app::ModalKind::AutoConstrainSettings);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CONSTRAINTSETTINGS"],
    start_constraintsettings
));

fn start_autoconstrain(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::auto_constrain(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else {
        let scope = app.tabs[i].current_parametric_scope();
        let inferred = app.tabs[i].scene.inferred_parametric_constraints(
            scope,
            &handles,
            &app.prefs.auto_constrain,
        );
        if inferred.is_empty() {
            app.command_line.push_output(
                format!("0 constraint(s) applied to {} object(s).", handles.len())
                    .as_str(),
            );
            app.tabs[i].scene.session.deselect_all();
            app.refresh_selected_grips();
        } else {
            let before = app.tabs[i]
                .scene
                .parametric_constraint_set(scope)
                .cloned()
                .unwrap_or_else(|| {
                    crate::scene::parametric_constraints::ParametricConstraintSet::new(
                        scope,
                    )
                });
            let pending = app.begin_undo(i, "Auto constrain", handles.len(), true);
            app.tabs[i]
                .scene
                .record_undo_parametric_constraints_before(scope, before);
            let count = inferred.len();
            let mut per_kind: std::collections::BTreeMap<&'static str, usize> =
                std::collections::BTreeMap::new();
            for (kind, _) in &inferred {
                *per_kind.entry(kind.label()).or_default() += 1;
            }
            for (kind, refs) in inferred {
                let id = app.tabs[i]
                    .scene
                    .parametric_constraint_set_mut(scope)
                    .add(kind, refs, None);
                app.tabs[i].scene.note_parametric_constraint_applied(
                    scope,
                    id,
                    app.prefs.constraint_bar_display,
                );
            }
            let changes: Vec<_> = handles
                .iter()
                .copied()
                .map(|handle| (handle, crate::scene::ChangeKind::Modified))
                .collect();
            app.tabs[i].scene.bump_entities_after_constraint_added(
                &changes,
                &[],
                app.prefs.constraint_solve_mode,
                &[],
            );
            app.tabs[i].dirty = true;
            app.refresh_properties();
            app.command_line.push_output(
                format!(
                    "{} constraint(s) applied to {} object(s).",
                    count,
                    handles.len()
                )
                .as_str(),
            );
            let mut breakdown: Vec<(&str, usize)> = per_kind.into_iter().collect();
            breakdown.sort_by(|left, right| {
                right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0))
            });
            for (name, n) in breakdown {
                app.command_line
                    .push_output(format!("{n} {name}").as_str());
            }
            app.report_pending_network_moves(i);
            if let Some(pd) = pending {
                app.commit_undo_delta(i, pd);
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["AUTOCONSTRAIN"],
    start_autoconstrain
));

fn start_gcsmooth(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::SmoothConstraintCommand;
    app.constraint_ui.geom_constraint_last = "Smooth";
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        let command = SmoothConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else if handles.len() != 2 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Smooth requires an open spline first and a target curve second.",
        );
        let command = SmoothConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        let first = app.tabs[i].scene.session.document.get_entity(handles[0]);
        let second = app.tabs[i].scene.session.document.get_entity(handles[1]);
        let refs = first.zip(second).and_then(|(first, second)| {
            SmoothConstraintCommand::preselected_refs(
                (first, handles[0]),
                (second, handles[1]),
            )
        });
        let Some(refs) = refs else {
            app.tabs[i].scene.session.deselect_all();
            app.command_line.push_error(
                "Smooth requires an open spline first and a line, arc, polyline segment or open spline second.",
            );
            let command = SmoothConstraintCommand::new();
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
            return None;
        };
        use crate::command::CmdResult;
        use crate::scene::parametric_constraints::ConstraintKind;
        return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddParametricConstraint {
            kind: ConstraintKind::Smooth,
            refs,
            driving_param: None,
            label: "Smooth constraint",
        })));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCSMOOTH"],
    start_gcsmooth
));

/// A pre-selection is not used: the reference always asks, and it
/// gathers associative dimensions only.
fn start_dcconvert(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::select::SelectObjectsCommand;
    app.tabs[i].scene.session.deselect_all();
    let sel = SelectObjectsCommand::associative_dimensions(
        cmd,
        "DCCONVERTAPPLY",
        "Select associative dimensions to convert:",
    );
    app.command_line.push_info(&sel.prompt());
    app.tabs[i].active_cmd = Some(Box::new(sel));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCCONVERT"],
    start_dcconvert
));

fn start_gchorizontal(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::command::{CmdResult, HorizontalConstraintSelection};
    use crate::modules::parametric::HorizontalConstraintCommand;
    use crate::scene::parametric_constraints::ConstraintKind;

    // Vertical is Horizontal mirrored onto the working plane's Y
    // axis: same picks, same 2Points flow, same reference types.
    let vertical = cmd != "GCHORIZONTAL";
    let (kind, axis, label) = if vertical {
        (ConstraintKind::Vertical, "Vertical", "Vertical constraint")
    } else {
        (
            ConstraintKind::Horizontal,
            "Horizontal",
            "Horizontal constraint",
        )
    };
    app.constraint_ui.geom_constraint_last = axis;
    let new_command = || {
        if vertical {
            HorizontalConstraintCommand::vertical()
        } else {
            HorizontalConstraintCommand::new()
        }
    };
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        let command = new_command();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else if handles.len() != 1 {
        app.command_line
            .push_error(&format!("{axis}: select exactly one compatible object."));
    } else {
        let handle = handles[0];
        let reference =
            app.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .and_then(|entity| {
                    HorizontalConstraintCommand::preselected_reference(entity, handle)
                });
        if let Some(reference) = reference {
            let plane = app.tabs[i].ucs_xform().working_plane();
            let direction = if vertical { plane.y } else { plane.x };
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddHorizontalConstraint {
                kind,
                selection: HorizontalConstraintSelection::Reference(reference),
                direction: document::types::Vector3::new(
                    direction.x,
                    direction.y,
                    direction.z,
                ),
                label,
            })));
        }
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(&format!(
            "Invalid selection for {axis}. Select a line segment, polyline segment, text, MText, major or minor axis of ellipse or elliptical arc."
        ));
        let command = new_command();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCHORIZONTAL", "VCONSTRAINT", "GCVERTICAL"],
    start_gchorizontal
));

fn start_fxconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CmdResult;
    use crate::modules::parametric::FixConstraintCommand;
    use crate::scene::parametric_constraints::ConstraintKind;

    app.constraint_ui.geom_constraint_last = "Fix";

    // One preselected whole curve applies at once (ribbon
    // "select first, then click"); anything else goes through
    // the reference's own point-or-object prompt.
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if let [handle] = handles.as_slice() {
        let reference =
            app.tabs[i]
                .scene
                .session.document
                .get_entity(*handle)
                .and_then(|entity| {
                    FixConstraintCommand::preselected_reference(entity, *handle)
                });
        if let Some(reference) = reference {
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddParametricConstraint {
                kind: ConstraintKind::Fixed,
                refs: vec![reference],
                driving_param: None,
                label: "Fixed constraint",
            })));
        }
    }
    if !handles.is_empty() {
        app.tabs[i].scene.session.deselect_all();
    }
    let command = FixConstraintCommand::new();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FXCONSTRAINT", "GCFIX"],
    start_fxconstraint
));

fn start_cconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::CoincidentConstraintCommand;
    app.constraint_ui.geom_constraint_last = "Coincident";
    let new_cmd = CoincidentConstraintCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CCONSTRAINT", "GCCOINCIDENT"],
    start_cconstraint
));

fn start_geomconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::GeomConstraintCommand;
    let new_cmd = GeomConstraintCommand::new(app.constraint_ui.geom_constraint_last);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GEOMCONSTRAINT"],
    start_geomconstraint
));

fn start_dimconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::DimConstraintMenuCommand;
    app.command_line.push_output(&format!(
        "Current settings:  Constraint form = {}",
        app.constraint_form_name()
    ));
    let new_cmd = DimConstraintMenuCommand::new(app.constraint_ui.dim_constraint_last);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMCONSTRAINT"],
    start_dimconstraint
));

fn start_dcform(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::ConstraintFormCommand;
    let new_cmd = ConstraintFormCommand::new(app.constraint_ui.constraint_form_annotational);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCFORM"],
    start_dcform
));

fn start_dcradius(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::parametric::{DimConstraintAxis, DimConstraintCommand};
    use crate::scene::parametric_constraints::next_radial_parameter_name;
    let diameter = cmd == "DCDIAMETER";
    // Run on its own either one leaves DIMCONSTRAINT's default
    // alone; the Dispatch arm sets it when DIMCONSTRAINT is what
    // asked for this command.
    // The reference asks for the circle itself, whatever is
    // selected, so a pick-first set is left alone.
    let name =
        next_radial_parameter_name(app.tabs[i].scene.named_parameters(), diameter);
    let command = DimConstraintCommand::new(
        if diameter {
            DimConstraintAxis::Diameter
        } else {
            DimConstraintAxis::Radius
        },
        name,
    )
    .with_text_format(
        app.tabs[i].scene.parametrics.constraint_name_format,
        app.constraint_ui.constraint_form_annotational,
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCRADIUS", "DCDIAMETER"],
    start_dcradius
));

fn start_dconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if handles.len() != 1 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Select exactly one line or circle, then run this constraint again.",
        );
    } else {
        use crate::modules::parametric::{DistanceConstraintCommand, DistanceMode};
        let (command_name, mode) = match cmd {
            "DCLINEAR" => ("DCLINEAR", DistanceMode::Linear),
            "DCHORIZONTAL" => ("DCHORIZONTAL", DistanceMode::X),
            "DCVERTICAL" => ("DCVERTICAL", DistanceMode::Y),
            "DCALIGNED" => ("DCALIGNED", DistanceMode::Aligned),
            _ => ("DCONSTRAINT", DistanceMode::Auto),
        };
        match DistanceConstraintCommand::with_mode(
            &app.tabs[i].scene,
            handles[0],
            command_name,
            mode,
        ) {
            Some(new_cmd) => {
                app.command_line.push_info(&new_cmd.prompt());
                app.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }
            None => {
                app.tabs[i].scene.session.deselect_all();
                app.command_line.push_error(
                    "Select a line, circle or arc for a distance constraint.",
                );
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCONSTRAINT"],
    start_dconstraint
));

fn start_aconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::{DimConstraintAxis, DimConstraintCommand};
    use crate::scene::parametric_constraints::{
        angle_decimals, next_angular_parameter_name,
    };
    app.constraint_ui.dim_constraint_last = "ANgular";
    let name = next_angular_parameter_name(app.tabs[i].scene.named_parameters());
    let decimals = angle_decimals(&app.tabs[i].scene.session.document, None);
    // Both sides are picked inside the command.
    app.tabs[i].scene.session.deselect_all();
    let command = DimConstraintCommand::new(DimConstraintAxis::Angular, name)
        .with_angle_decimals(decimals)
        .with_text_format(
            app.tabs[i].scene.parametrics.constraint_name_format,
            app.constraint_ui.constraint_form_annotational,
        );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ACONSTRAINT", "DCANGULAR"],
    start_aconstraint
));

fn start_shell(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::shell_cmd::ShellCommand;
    let selected = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .filter(|handle| {
            matches!(
                app.tabs[i].scene.session.document.get_entity(*handle),
                Some(document::EntityType::Solid3D(_))
            )
        })
        .collect::<Vec<_>>();
    // `then_some` evaluates its argument eagerly: indexing an empty
    // selection here crashed the app when SHELL was started with
    // nothing selected.
    let target = match selected.as_slice() {
        [handle] => Some(*handle),
        _ => None,
    };
    let new_cmd = ShellCommand::direct(target);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SHELL"],
    start_shell
));

fn start_xedges(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::solidedit_cmd::ExtractEdgesCommand;
    let selected = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, entity)| (handle, entity.clone()))
        .collect();
    let new_cmd = ExtractEdgesCommand::new(selected);
    if let Some(result) = new_cmd.ready() {
        return Some(app.apply_cmd_result(result));
    }
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["XEDGES"],
    start_xedges
));

/// ── Solid booleans ─────────────────────────────────────────────
fn start_union(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::boolean_cmd::BoolOp;
    if app.union_ready() {
        return Some(app.solid_boolean(BoolOp::Union));
    }
    use crate::modules::draw::select::SelectObjectsCommand;
    let selection = SelectObjectsCommand::plain("UNION", "UNIONAPPLY");
    app.command_line.push_info(&selection.prompt());
    app.tabs[i].active_cmd = Some(Box::new(selection));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["UNION"],
    start_union
));

fn start_unionapply(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    use crate::modules::model::boolean_cmd::BoolOp;
    Some(app.solid_boolean(BoolOp::Union))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["UNIONAPPLY"],
    start_unionapply
));

fn start_intersect(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::model::boolean_cmd::BoolOp;
    if !app.intersect_ready() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let selection = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&selection.prompt());
        app.tabs[i].active_cmd = Some(Box::new(selection));
    } else {
        return Some(app.solid_boolean(BoolOp::Intersect));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["INTERSECT"],
    start_intersect
));

fn start_subtract(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::boolean_cmd::SubtractCommand;
    let (bases, bases_have_mesh) = {
        let scene = &app.tabs[i].scene;
        let bases = scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| !scene.is_layer_locked(*handle))
            .filter(|handle| {
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(
                        document::EntityType::Solid3D(_)
                            | document::EntityType::Region(_)
                            | document::EntityType::Surface(_)
                            | document::EntityType::Mesh(_)
                            | document::EntityType::PolygonMesh(_)
                            | document::EntityType::PolyfaceMesh(_)
                    )
                )
            })
            .collect::<Vec<_>>();
        let bases_have_mesh = bases.iter().any(|handle| {
            matches!(
                scene.session.document.get_entity(*handle),
                Some(
                    document::EntityType::Mesh(_)
                        | document::EntityType::PolygonMesh(_)
                        | document::EntityType::PolyfaceMesh(_)
                )
            )
        });
        (bases, bases_have_mesh)
    };
    app.tabs[i].scene.session.deselect_all();
    let subtract = SubtractCommand::new(bases, bases_have_mesh);
    app.command_line.push_info(&subtract.prompt());
    app.tabs[i].active_cmd = Some(Box::new(subtract));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SUBTRACT"],
    start_subtract
));

/// SECTIONCULL — erase what lies outside a section object.
fn start_sectioncull(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.section_cull())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SECTIONCULL"],
    start_sectioncull
));

/// INTERFERE — non-destructive intersect: solid from the overlap.
fn start_interfere(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.solid_interfere())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["INTERFERE"],
    start_interfere
));

/// FLATSHOT — flatten the selected solid's edges to 2D lines at Z=0.
fn start_flatshot(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.solid_flatshot())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FLATSHOT"],
    start_flatshot
));

fn start_polysolid(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::polysolid_cmd::PolysolidCommand;
    let preselected = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .find(|(_, entity)| {
            matches!(
                entity,
                document::EntityType::Line(_)
                    | document::EntityType::Arc(_)
                    | document::EntityType::Circle(_)
                    | document::EntityType::Ellipse(_)
                    | document::EntityType::LwPolyline(_)
                    | document::EntityType::Spline(_)
            )
        })
        .map(|(handle, entity)| (handle, entity.clone()));
    let c = PolysolidCommand::new(preselected);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POLYSOLID"],
    start_polysolid
));

/// SPLINEFIT — fit a smooth spline through the selected polyline's points.
fn start_splinefit(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.fit_spline())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SPLINEFIT", "FITSPLINE"],
    start_splinefit
));

fn start_sectionplane(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::sectionplane_cmd::SectionPlaneCommand;
    let (bounds, next_name) = {
        let scene = &mut app.tabs[i].scene;
        let solid_handles = scene
            .session.document
            .entities()
            .filter_map(|entity| {
                matches!(
                    entity,
                    document::EntityType::Solid3D(_)
                        | document::EntityType::Surface(_)
                        | document::EntityType::Region(_)
                        | document::EntityType::Body(_)
                )
                .then_some(entity.common().handle)
            })
            .collect::<Vec<_>>();
        scene.restore_solid_models(&solid_handles);
        let bounds = solid_handles
            .iter()
            .filter_map(|handle| scene.models.solid_models.get(handle))
            .filter_map(crate::scene::model::solid_model::extent)
            .fold(None::<(glam::DVec3, glam::DVec3)>, |bounds, (low, high)| {
                let low = glam::DVec3::from_array(low);
                let high = glam::DVec3::from_array(high);
                Some(match bounds {
                    None => (low, high),
                    Some((min, max)) => (min.min(low), max.max(high)),
                })
            });
        let next_name = scene
            .session.document
            .entities()
            .filter_map(|entity| {
                let document::EntityType::Extended(extended) = entity else {
                    return None;
                };
                let document::entities::ExtendedEntityData::SectionObject(data) =
                    &extended.data
                else {
                    return None;
                };
                data.name
                    .strip_prefix("Section Plane (")
                    .and_then(|name| name.strip_suffix(')'))
                    .and_then(|name| name.parse::<usize>().ok())
            })
            .max()
            .unwrap_or(0)
            + 1;
        (bounds, next_name)
    };
    let command = SectionPlaneCommand::new(bounds, next_name);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SECTIONPLANE"],
    start_sectionplane
));

/// ── Annotate commands ──────────────────────────────────────────
fn start_text(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::text::TextCommand;
    let (defaults, styles, annotation_multiplier) = {
        let scene = &app.tabs[i].scene;
        let annotation_multiplier = scene.creation_annotation_multiplier();
        let defaults =
            crate::scene::creation_style::current_text_defaults(&scene.session.document);
        let styles = scene.session.document.text_styles.iter().cloned().collect();
        (defaults, styles, annotation_multiplier)
    };
    let new_cmd = TextCommand::with_defaults(
        defaults,
        styles,
        annotation_multiplier,
        app.tabs[i].id,
    );
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TEXT"],
    start_text
));

fn start_ddedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::ddedit::DdeditCommand;
    // A single text entity already selected opens its in-place
    // editor directly; otherwise prompt for a pick.
    let sel = app.tabs[i].scene.selected_entities();
    let editable = (sel.len() == 1).then(|| sel[0].0).filter(|h| {
        app.tabs[i].scene.session.document.get_entity(*h).is_some_and(|e| {
            super::super::text_inline::read_text_field(e).is_some()
                || matches!(e, document::EntityType::Leader(_))
        })
    });
    if let Some(h) = editable {
        return Some(app.begin_text_edit(h));
    }
    if sel.len() == 1 {
        app.command_line
            .push_error(crate::t!("DDEDIT: selected entity is not text.").as_ref());
    } else {
        let cmd = DdeditCommand::new();
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DDEDIT"],
    start_ddedit
));

fn start_mtext(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::mtext::MTextCommand;
    let height = crate::scene::creation_style::current_text_defaults(
        &app.tabs[i].scene.session.document,
    )
    .height;
    let style = app.tabs[i]
        .scene
        .session.document
        .header
        .current_text_style_name
        .clone();
    // An annotative style's default height is on paper; the editor
    // and the entity work in the model height of this scale.
    let height = if crate::scene::annotative::text_style_is_annotative(
        &app.tabs[i].scene.session.document,
        &style,
    ) {
        height * app.tabs[i].scene.creation_annotation_multiplier()
    } else {
        height
    };
    let annotative = crate::scene::annotative::text_style_is_annotative(
        &app.tabs[i].scene.session.document,
        &style,
    );
    let new_cmd =
        MTextCommand::with_defaults(height, style).with_annotative(annotative);
    // -MTEXT (scripts, LISP) reads its text on the command line.
    let new_cmd = if app.hatch_ui.hatch_dash_start { new_cmd.with_typed_text() } else { new_cmd };
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MTEXT"],
    start_mtext
));

fn start_textedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::textedit::TexteditCommand;
    let mode_str = if app.prefs.texteditmode {
        "Single"
    } else {
        "Multiple"
    };
    app.command_line
        .push_output(crate::tf!("Current settings: Edit mode = {}", mode_str).as_ref());
    let new_cmd = TexteditCommand::new(app.prefs.texteditmode);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TEXTEDIT", "TEDIT"],
    start_textedit
));

/// WIPEOUT's Frames option: a new mode regenerates twice (the
/// reference prints it twice); the current mode changes nothing.
fn start_wipeout_frames_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let mode = cmd["_WIPEOUT_FRAMES ".len()..]
        .trim()
        .parse::<i16>()
        .unwrap_or(1);
    let current = crate::modules::draw::draw::wipeout::wipeout_frame_mode(
        &app.tabs[i].scene.session.document,
    );
    if mode != current {
        let task = app.dispatch_command(&format!("WIPEOUTFRAME {mode}"));
        app.command_line
            .push_output(crate::t!("Regenerating model.").as_ref());
        return Some(task);
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_WIPEOUT_FRAMES ",
    start: start_wipeout_frames_args,
});

/// `ATTDISP <mode>`; the ATTMODE commands start it too.
pub(super) fn start_attdisp_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let mode = match cmd[8..].trim().to_ascii_uppercase().as_str() {
        "OFF" => 0,
        "ON" => 2,
        "NORMAL" | "N" => 1,
        _ => {
            app.command_line.push_rejection("Invalid option keyword.");
            return Some(Task::none());
        }
    };
    if app.tabs[i].scene.session.document.header.attribute_visibility != mode {
        app.push_undo_snapshot(i, "ATTDISP");
        app.tabs[i].scene.session.document.header.attribute_visibility = mode;
        app.tabs[i].dirty = true;
        app.tabs[i].scene.bump_geometry();
    }
    app.command_line.push_output("Regenerating model.");
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ATTDISP ",
    start: start_attdisp_args,
});

fn start_dcdisplay_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let visible = match cmd["DCDISPLAY ".len()..]
        .trim()
        .to_ascii_uppercase()
        .as_str()
    {
        "" | "S" | "SHOW" => true,
        "H" | "HIDE" => false,
        _ => {
            app.command_line
                .push_error(crate::t!("Usage: DCDISPLAY [Show|Hide]").as_ref());
            return Some(app.finish_dispatch(cmd));
        }
    };
    let handles = app.tabs[i].scene.selected_handles_in_order();
    let scope = app.tabs[i].current_parametric_scope();
    let count = app.tabs[i].scene.set_parametric_constraint_visibility(
        scope,
        Some(&handles),
        true,
        visible,
    );
    app.command_line
        .push_output(crate::tf!("{} constraint indicator(s) updated.", count).as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DCDISPLAY ",
    start: start_dcdisplay_args,
});

/// DCFORM's answer: convert the selected dimensional constraints,
/// or, with nothing selected, set the form new ones will use.
fn start_dcform_set_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::parametric::DimConstraintMenuCommand;
    let annotational = cmd
        .trim_start_matches("DCFORM_SET ")
        .trim()
        .eq_ignore_ascii_case("Annotational");
    let dimensions = app.tabs[i]
        .scene
        .selected_dimensional_constraint_dimensions();
    if !dimensions.is_empty() {
        let form = app.constraint_form_name();
        let changing: Vec<_> = dimensions
            .iter()
            .copied()
            .filter(|handle| {
                app.tabs[i].scene.dimension_is_annotational(*handle) != annotational
            })
            .collect();
        if changing.is_empty() {
            app.constraint_ui.constraint_form_annotational = annotational;
            app.command_line.push_output(&format!(
                "The selected dimensional constraint already uses the {form} form."
            ));
            app.tabs[i].active_cmd = None;
            app.tabs[i].snap_result = None;
            return Some(app.finish_dispatch(cmd));
        }
        let layer = app.tabs[i].active_layer.clone();
        let pending = app.begin_undo(i, "Constraint form", changing.len(), false);
        let mut converted = 0;
        for handle in &changing {
            if app.tabs[i].scene.set_dimensional_constraint_form(
                *handle,
                annotational,
                &layer,
            ) {
                converted += 1;
            }
        }
        if converted > 0 {
            app.constraint_ui.constraint_form_annotational = annotational;
            app.tabs[i].scene.refresh_dynamic_dimension_texts();
            app.tabs[i].scene.refresh_dynamic_dimension_scales(true);
            app.tabs[i].scene.refresh_hidden_dynamic_dimensions();
            app.tabs[i].dirty = true;
            app.refresh_properties();
        }
        let failed = changing.len() - converted;
        if failed > 0 {
            app.command_line.push_error(&format!(
                "{failed} of {} dimensional constraints could not be changed; a locked layer or a read-only dimension blocks them.",
                changing.len()
            ));
        } else {
            app.command_line.push_output(&format!(
                "{converted} dimensional constraint{} converted to the {form} form.",
                if converted == 1 { "" } else { "s" }
            ));
        }
        app.tabs[i].active_cmd = None;
        app.tabs[i].snap_result = None;
        if let Some(pd) = pending {
            if converted > 0 {
                app.commit_undo_delta(i, pd);
            } else {
                // Nothing changed, so the recording must not
                // become an empty history step.
                let _ = app.tabs[i].scene.session.take_undo_recording();
            }
        }
        return Some(app.finish_dispatch(cmd));
    }
    if !app.tabs[i].scene.selected_handles_in_order().is_empty() {
        app.command_line.push_error(
            "No dimensional constraint is selected; select its dimension and run DCFORM again.",
        );
        app.tabs[i].active_cmd = None;
        app.tabs[i].snap_result = None;
        return Some(app.finish_dispatch(cmd));
    }
    app.constraint_ui.constraint_form_annotational = annotational;
    app.command_line.push_output(&format!(
        "Current settings:  Constraint form = {} (used by new dimensional constraints).",
        app.constraint_form_name()
    ));
    let new_cmd = DimConstraintMenuCommand::new(app.constraint_ui.dim_constraint_last);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DCFORM_SET ",
    start: start_dcform_set_args,
});

/// A dynamic dimension's value prompt (double-click).
fn start_dcvalue_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.trim_start_matches("DCVALUE ").trim();
    if let Some((name, input)) = rest.split_once(' ') {
        app.apply_parameter_input(i, name.trim(), input);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DCVALUE ",
    start: start_dcvalue_args,
});

fn start_parameters_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.trim_start_matches("-PARAMETERS ").trim();
    let (op, args) = rest.split_once(' ').unwrap_or((rest, ""));
    match op {
        "LIST" => {
            let rule = "-".repeat(74);
            let rows: Vec<String> = {
                let table = app.tabs[i].scene.named_parameters();
                table
                    .iter()
                    .map(|parameter| {
                        let value =
                            app.tabs[i].scene.parameter_value_text(&parameter.name);
                        format!(
                            "Parameter: {:<12} Expression: {:<21} Value: {value}",
                            parameter.name, parameter.source
                        )
                    })
                    .collect()
            };
            app.command_line.push_output(&rule);
            for row in rows {
                app.command_line.push_output(&row);
            }
            app.command_line.push_output(&rule);
        }
        "NEW" => {
            if let Some((name, expression)) = args.split_once(' ') {
                app.create_parameter(i, name.trim(), expression.trim());
            }
        }
        "EDIT" => {
            use crate::modules::parametric::ParametersCliCommand;
            let name = args.trim().to_string();
            let old = {
                let table = app.tabs[i].scene.named_parameters();
                table.get(&name).map(|parameter| {
                    let value = app.tabs[i].scene.parameter_value_text(&name);
                    format!("Old Expression = {}, Value = {value}", parameter.source)
                })
            };
            match old {
                Some(line) => {
                    app.command_line.push_output(&line);
                    let new_cmd = ParametersCliCommand::edit_expression(name);
                    app.command_line.push_info(&new_cmd.prompt());
                    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
                }
                None => app
                    .command_line
                    .push_error(&format!("Parameter {name} not found.")),
            }
        }
        "SET" => {
            if let Some((name, expression)) = args.split_once(' ') {
                app.apply_parameter_input(i, name.trim(), expression.trim());
            }
        }
        "RENAME" => {
            if let Some((old, new)) = args.split_once(' ') {
                if let Err(error) = app.rename_parameter(i, old.trim(), new.trim()) {
                    app.command_line.push_error(&error);
                }
            }
        }
        "DELETE" => app.delete_parameter(i, args.trim()),
        _ => {}
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-PARAMETERS ",
    start: start_parameters_args,
});

fn start_section_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<String> = cmd
        .split_whitespace()
        .skip(1)
        .map(|s| s.to_uppercase())
        .collect();
    let (axis, val_idx) = match parts.first().map(String::as_str) {
        Some("X") => (0, 1),
        Some("Y") => (1, 1),
        Some("Z") => (2, 1),
        _ => (2, 0),
    };
    match parts
        .get(val_idx)
        .and_then(|s| crate::entities::common::parse_length(s))
    {
        Some(v) => return Some(app.solid_section(axis, v)),
        None => app.command_line.push_error(
            crate::t!(
                "Usage: SECTION [X|Y|Z] <value>   (cross-sections the selected solid)"
            )
            .as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SECTION ",
    start: start_section_args,
});

fn start_wipeout_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::draw::wipeout::WipeoutCommand;
    let args = cmd
        .split_once(' ')
        .map(|(_, r)| r.trim().to_uppercase())
        .unwrap_or_default();
    let wo_cmd = match args.as_str() {
        "P" | "POLYLINE" => WipeoutCommand::new_polyline(),
        "R" | "RECTANGULAR" => WipeoutCommand::new_rectangular(),
        _ => WipeoutCommand::new_polygonal(
            crate::modules::draw::draw::wipeout::wipeout_frame_mode(
                &app.tabs[i].scene.session.document,
            ),
        ),
    };
    app.command_line.push_info(&wo_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(wo_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["WIPEOUT"],
    start_wipeout_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "WIPEOUT ",
    start: start_wipeout_args,
});

/// SOLIDEDIT, and the ribbon's `SOLIDEDIT FACE EXTRUDE` style
/// entries that start it at one of its options.
fn start_solidedit_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::model::solidedit_cmd::SolidEditCommand;
    let new_cmd = SolidEditCommand::new()
        .with_options(cmd.strip_prefix("SOLIDEDIT").unwrap_or_default());
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SOLIDEDIT"],
    start_solidedit_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SOLIDEDIT ",
    start: start_solidedit_args,
});

/// PYRAMID <radius> <height> [sides] keeps the direct numeric form.
fn start_pyramid_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // Tokens that are no length (a typed point) are skipped, as before.
    let nums: Vec<f64> = cmd
        .split_whitespace()
        .skip(1)
        .filter_map(crate::entities::common::parse_length)
        .collect();
    if nums.len() >= 2 && nums[0] > 0.0 && nums[1] > 0.0 {
        let sides = nums.get(2).map(|s| *s as usize).unwrap_or(4);
        return Some(app.solid_pyramid(nums[0], nums[1], sides));
    }
    app.command_line.push_error(
        crate::t!("Usage: PYRAMID <radius> <height> [sides]   (default 4 sides)")
            .as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PYRAMID ",
    start: start_pyramid_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PYR ",
    start: start_pyramid_args,
});

fn start_3dmirror_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<String> = cmd
        .split_whitespace()
        .skip(1)
        .map(|s| s.to_uppercase())
        .collect();
    let axis = match parts.first().map(String::as_str) {
        Some("X") => 0,
        Some("Y") => 1,
        Some("Z") => 2,
        _ => {
            app.command_line.push_error(
                crate::t!("Usage: 3DMIRROR [X|Y|Z]   (mirrors the selected solid across that plane)").as_ref(),
            );
            return None;
        }
    };
    Some(app.solid_mirror3d(axis))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "3DMIRROR ",
    start: start_3dmirror_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "MIRROR3D ",
    start: start_3dmirror_args,
});

fn start_3drotate_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<String> = cmd
        .split_whitespace()
        .skip(1)
        .map(|s| s.to_uppercase())
        .collect();
    let axis = match parts.first().map(String::as_str) {
        Some("X") => 0,
        Some("Y") => 1,
        _ => 2,
    };
    // In degrees, as the rotation takes it.
    let angle: Option<f64> = parts
        .iter()
        .find_map(|s| crate::entities::common::parse_angle(s))
        .map(f64::to_degrees);
    match angle {
        Some(a) => return Some(app.solid_rotate3d(axis, a)),
        None => app.command_line.push_error(
            crate::t!("Usage: 3DROTATE [X|Y|Z] <angle>   (rotates the selected solid)")
                .as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "3DROTATE ",
    start: start_3drotate_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ROTATE3D ",
    start: start_3drotate_args,
});

fn start_slice_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<String> = cmd
        .split_whitespace()
        .skip(1)
        .map(|s| s.to_uppercase())
        .collect();
    let (axis, val_idx) = match parts.first().map(String::as_str) {
        Some("X") => (0, 1),
        Some("Y") => (1, 1),
        Some("Z") => (2, 1),
        _ => (2, 0), // default Z plane
    };
    let value: Option<f64> = parts.get(val_idx).and_then(|s| s.parse().ok());
    let keep_low = !parts.iter().any(|s| s == "TOP");
    match value {
        Some(v) => {
            let (origin, x, normal) = match axis {
                0 => ([v, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
                1 => ([0.0, v, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
                _ => ([0.0, 0.0, v], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
            };
            let plane = ocs_geom::space::Plane::orthonormal(origin, x, normal)
                .expect("fixed world axes define a plane");
            let side = glam::DVec3::from_array(origin)
                + glam::DVec3::from_array(normal) * if keep_low { -1.0 } else { 1.0 };
            return Some(app.slice_selected(plane, Some(side)));
        }
        None => app.command_line.push_error(
            crate::t!(
                "Usage: SLICE [X|Y|Z] <value> [TOP|BOTTOM]   (cuts the selected solid)"
            )
            .as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SLICE ",
    start: start_slice_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SL ",
    start: start_slice_args,
});

/// ATTDISP sets ATTMODE: 0 hides every attribute, 1 shows the
/// visible ones, 2 shows them all. The definitions are not touched.
fn start_attdisp(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let command = crate::modules::draw::draw::attdef::AttdispCommand::new(
        app.tabs[i].scene.session.document.header.attribute_visibility,
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ATTDISP"],
    start_attdisp
));

fn start_circle(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::circle::CircleCommand;
    let new_cmd = CircleCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CIRCLE"],
    start_circle
));

fn start_dcdisplay(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::command::ValuePromptCommand;
    use crate::modules::draw::select::SelectObjectsCommand;
    if app.tabs[i].scene.selected_handles_in_order().is_empty() {
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else {
        let c = ValuePromptCommand::new(
            "DCDISPLAY",
            "DCDISPLAY  Enter an option [Show/Hide] <Show>:",
        );
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCDISPLAY"],
    start_dcdisplay
));

/// The gathered dimensions become dimensional constraints: each one
/// keeps its dimension, which turns into the constraint's dynamic
/// (or annotational) dimension driven by a new parameter.
fn start_dcconvertapply(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{
        dynamic_dimension_text, next_angular_parameter_name,
        next_dimensional_parameter_name, next_radial_parameter_name, ConstraintKind,
    };

    let scope = app.tabs[i].current_parametric_scope();
    let handles = app.tabs[i].scene.selected_handles_in_order();
    let annotational = app.constraint_ui.constraint_form_annotational;
    let mut table = app.tabs[i].scene.named_parameters().clone();
    let mut conversions = Vec::new();
    let mut refused = 0usize;
    for handle in handles {
        if app.tabs[i].scene.is_layer_locked(handle) {
            refused += 1;
            continue;
        }
        // A dimension already driving a constraint is not converted
        // a second time.
        if crate::scene::parametric_constraints::dynamic_dimension_constraint(
            &app.tabs[i].scene.session.parametric_constraints,
            handle,
        )
        .is_some()
        {
            refused += 1;
            continue;
        }
        let Some((kind, refs, value)) =
            crate::scene::dimension_assoc::constraint_from_associative_dimension(
                &app.tabs[i].scene.session.document,
                handle,
            )
        else {
            refused += 1;
            continue;
        };
        let DrivingValue::Literal(measured) = value else {
            refused += 1;
            continue;
        };
        if app.tabs[i]
            .scene
            .validate_parametric_constraint(
                kind,
                &refs,
                Some(&DrivingValue::Literal(measured)),
            )
            .is_err()
        {
            refused += 1;
            continue;
        }
        // The parameter is named after the constraint it drives,
        // as a constraint made by hand would be.
        let name = match kind {
            ConstraintKind::Radius => next_radial_parameter_name(&table, false),
            ConstraintKind::Diameter => next_radial_parameter_name(&table, true),
            ConstraintKind::Angle | ConstraintKind::Angle3Point => {
                next_angular_parameter_name(&table)
            }
            _ => next_dimensional_parameter_name(&table),
        };
        let expression =
            crate::scene::parametric_constraints::measured_expression(measured);
        if table.set(&name, &expression).is_err() {
            refused += 1;
            continue;
        }
        conversions.push((handle, kind, refs, name, expression, measured));
    }
    if conversions.is_empty() {
        app.command_line
            .push_output(crate::t!("0 associative dimensions converted").as_ref());
        app.command_line.push_output(
            crate::tf!("{refused} associative dimension(s) could not be converted")
                .as_ref(),
        );
        app.tabs[i].scene.session.deselect_all();
        app.refresh_properties();
        return Some(app.finish_dispatch(command_text));
    }
    let constraints_before = app.tabs[i]
        .scene
        .parametric_constraint_set(scope)
        .cloned()
        .unwrap_or_else(|| {
            crate::scene::parametric_constraints::ParametricConstraintSet::new(scope)
        });
    let mut touched: Vec<_> = conversions
        .iter()
        .flat_map(|(_, _, refs, _, _, _)| refs.iter().map(|r| r.entity))
        .collect();
    touched.sort_unstable();
    touched.dedup();
    // The constraints layer is made before the recording opens: a
    // new layer inside it would cost the delta its entity undo.
    if !annotational {
        app.tabs[i].scene.ensure_dynamic_dimension_layer();
    }
    let pending = app.begin_undo(
        i,
        "Convert dimensions to constraints",
        touched.len() + conversions.len(),
        false,
    );
    app.tabs[i]
        .scene
        .record_undo_parametric_constraints_before(scope, constraints_before);
    app.tabs[i].scene.session.record_undo_named_parameters_before();
    app.tabs[i].scene.session.named_parameters = table;
    let format = app.tabs[i].scene.parametrics.constraint_name_format;
    let converted = conversions.len();
    for (handle, kind, refs, name, expression, measured) in conversions {
        let angular =
            matches!(kind, ConstraintKind::Angle | ConstraintKind::Angle3Point);
        let decimals = angular.then(|| {
            crate::scene::parametric_constraints::angle_decimals(
                &app.tabs[i].scene.session.document,
                None,
            )
        });
        let text = dynamic_dimension_text(
            &name,
            measured,
            format,
            false,
            Some(&expression),
            annotational,
            decimals,
        );
        if let Some(document::EntityType::Dimension(mut dimension)) =
            app.tabs[i].scene.session.document.get_entity(handle).cloned()
        {
            let before = app.tabs[i].scene.session.document.get_entity_arc(handle);
            app.tabs[i].scene.record_undo_before(handle, before);
            crate::entities::dimension::set_dimension_text_override(
                dimension.base_mut(),
                Some(text),
            );
            // The dynamic form lives on the reference's hidden
            // constraints layer in the constraint grey; the
            // annotational form stays where the dimension is.
            if !annotational {
                dimension.base_mut().common.layer =
                    crate::scene::parametric_constraints::DYNAMIC_DIMENSION_LAYER
                        .to_string();
                dimension.base_mut().common.color = document::types::Color::Rgb {
                    r: 103,
                    g: 109,
                    b: 118,
                };
            }
            app.tabs[i]
                .scene
                .update_entity(document::EntityType::Dimension(dimension));
        }
        let set = app.tabs[i].scene.parametric_constraint_set_mut(scope);
        let id = set.add(kind, refs, Some(DrivingValue::Named(name)));
        set.dimensions.insert(id, handle);
        app.tabs[i].scene.note_parametric_constraint_applied(
            scope,
            id,
            app.prefs.constraint_bar_display,
        );
    }
    let changes: Vec<_> = touched
        .into_iter()
        .map(|handle| (handle, crate::scene::ChangeKind::Modified))
        .collect();
    app.tabs[i]
        .scene
        .bump_entities_after_constraint_added(&changes, &[], false, &[]);
    app.tabs[i].scene.refresh_hidden_dynamic_dimensions();
    app.tabs[i].scene.refresh_dynamic_dimension_scales(true);
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].dirty = true;
    app.refresh_properties();
    app.command_line.push_output(
        crate::tf!("{converted} associative dimensions converted").as_ref(),
    );
    app.command_line.push_output(
        crate::tf!("{refused} associative dimension(s) could not be converted")
            .as_ref(),
    );
    app.report_pending_network_moves(i);
    if let Some(pd) = pending {
        app.commit_undo_delta(i, pd);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["DCCONVERTAPPLY"],
    start_dcconvertapply
));

fn start_qconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CmdResult;
    use crate::modules::parametric::PerpendicularConstraintCommand;

    app.constraint_ui.geom_constraint_last = "Perpendicular";
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        let command = PerpendicularConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else if handles.len() != 2 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line
            .push_error("Select exactly two perpendicular-compatible objects.");
    } else {
        let picks = handles
            .iter()
            .filter_map(|handle| {
                let entity = app.tabs[i].scene.session.document.get_entity(*handle)?;
                PerpendicularConstraintCommand::preselected_reference(entity, *handle)
            })
            .collect::<Vec<_>>();
        if picks.len() == 2 && picks[0].reference != picks[1].reference {
            return Some(app.apply_cmd_result(
                CmdResult::Edit(DocumentEdit::AddPerpendicularConstraint {
                    first: picks[0].reference,
                    second: picks[1].reference,
                    first_fixed: picks[0].fixed_reference,
                    second_start: picks[1].start_reference,
                    label: "Perpendicular constraint",
                }),
            ));
        }
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Invalid selection for Perpendicular. Select a line segment, polyline segment, text, MText, major or minor axis of ellipse or elliptical arc.",
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["QCONSTRAINT", "GCPERPENDICULAR"],
    start_qconstraint
));

fn start_tconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CmdResult;
    use crate::modules::parametric::TangentConstraintCommand;

    app.constraint_ui.geom_constraint_last = "Tangent";
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        let command = TangentConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else if handles.len() != 2 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line
            .push_error("Select exactly two tangent-compatible objects.");
    } else {
        let refs = handles
            .iter()
            .filter_map(|handle| {
                let entity = app.tabs[i].scene.session.document.get_entity(*handle)?;
                TangentConstraintCommand::preselected_reference(entity, *handle)
            })
            .collect::<Vec<_>>();
        if refs.len() == 2 && refs[0] != refs[1] {
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddTangentConstraint {
                first: refs[0],
                second: refs[1],
                label: "Tangent constraint",
            })));
        }
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Invalid selection for Tangent. Select a line, polyline segment, circle, arc or ellipse.",
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TCONSTRAINT", "GCTANGENT"],
    start_tconstraint
));

fn start_econstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CmdResult;
    use crate::modules::parametric::EqualConstraintCommand;
    app.constraint_ui.geom_constraint_last = "Equal";
    // A live selection is the set the constraint is about: the
    // umbrella dispatches the type while the picks are still in
    // place, and the reference consumes a pickfirst selection
    // there too. The first object is the datum, as it is for a
    // first-then-second pick; with nothing selected the command
    // picks its own two objects.
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.len() >= 2 {
        let refs = handles
            .iter()
            .filter_map(|handle| {
                let entity = app.tabs[i].scene.session.document.get_entity(*handle)?;
                EqualConstraintCommand::preselected_reference(entity, *handle)
            })
            .collect::<Vec<_>>();
        if refs.len() == handles.len() {
            let (first, others) = refs.split_first().expect("checked len >= 2");
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddEqualConstraint {
                first: *first,
                others: others.to_vec(),
                multiple: false,
                label: "Equal constraint",
            })));
        }
        app.command_line
            .push_error(EqualConstraintCommand::INVALID_OBJECT);
    }
    app.tabs[i].scene.session.deselect_all();
    let command = EqualConstraintCommand::new();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ECONSTRAINT", "GCEQUAL"],
    start_econstraint
));

fn start_gcconcentric(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CmdResult;
    use crate::modules::parametric::ConcentricConstraintCommand;

    app.constraint_ui.geom_constraint_last = "Concentric";
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        let command = ConcentricConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        let refs = handles
            .iter()
            .filter_map(|handle| {
                let entity = app.tabs[i].scene.session.document.get_entity(*handle)?;
                ConcentricConstraintCommand::preselected_reference(entity, *handle)
            })
            .collect::<Vec<_>>();
        if handles.len() == 2 && refs.len() == 2 && refs[0] != refs[1] {
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddConcentricConstraint {
                first: refs[0],
                second: refs[1],
                label: "Concentric constraint",
            })));
        }
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Invalid selection for Concentric. Select a circle, arc, ellipse or polyline arc segment.",
        );
        let command = refs
            .first()
            // Unlike the perpendicular and tangent refusals, this
            // one keeps a pick that did convert: the command asks
            // for the partner of a circle it already holds.
            .copied()
            .map(ConcentricConstraintCommand::with_first)
            .unwrap_or_else(ConcentricConstraintCommand::new);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCCONCENTRIC"],
    start_gcconcentric
));

fn start_syconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.constraint_ui.geom_constraint_last = "Symmetric";
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::parametric::SymmetricConstraintCommand;
        let command = SymmetricConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        use crate::command::{CmdResult, SymmetricConstraintSelection};
        use crate::modules::parametric::SymmetricConstraintCommand;

        let refs = (handles.len() == 3)
            .then(|| {
                let first = app.tabs[i].scene.session.document.get_entity(handles[0])?;
                let second = app.tabs[i].scene.session.document.get_entity(handles[1])?;
                let axis = app.tabs[i].scene.session.document.get_entity(handles[2])?;
                SymmetricConstraintCommand::preselected_refs(
                    (first, handles[0]),
                    (second, handles[1]),
                    (axis, handles[2]),
                )
            })
            .flatten();
        if let Some([first, second, axis]) = refs {
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddSymmetricConstraint {
                selection: SymmetricConstraintSelection::Objects(first, second),
                axis,
                label: "Symmetric constraint",
            })));
        }
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Symmetric: select two compatible objects followed by a line axis.",
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SYCONSTRAINT", "GCSYMMETRIC"],
    start_syconstraint
));

fn start_box(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::model::primitive_cmd::PrimitiveCommand;
    let new_cmd = PrimitiveCommand::new(cmd);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BOX", "WEDGE", "CONE", "SPHERE", "PYRAMID", "PYR", "TORUS"],
    start_box
));

/// REGION — convert exact closed planar profiles into regions.
fn start_region(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.selected_entities().is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let command = SelectObjectsCommand::new("REGION");
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(iced::Task::none());
    }
    use document::entities::Region;
    use document::types::Vector3;
    let mut regions = Vec::new();
    let mut sources = Vec::new();
    for (handle, e) in app.tabs[i].scene.selected_entities().iter() {
        if !matches!(e, document::EntityType::Region(_)) {
            let Some((plane, loops, true)) =
                crate::scene::model::presspull_model::profile_geometry(e)
            else {
                continue;
            };
            let Some(body) = ocs_solid::model::planar_region(plane, &loops) else {
                continue;
            };
            let mut region = Region::new();
            region.point_of_reference =
                Vector3::new(plane.origin[0], plane.origin[1], plane.origin[2]);
            region.common.layer = app.tabs[i].active_layer.clone();
            regions.push((region, body));
            sources.push(*handle);
        }
    }
    // Open inputs must share one geometric plane, independently of the UCS.
    let open_curves: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .filter(|(handle, _)| !sources.contains(handle))
        .filter_map(|(_, entity)| crate::entities::curve::entity_curve(entity))
        .collect();
    let open_plane = ocs_geom::space::common_curve_plane(&open_curves, 1.0e-6);
    let open_plane_rejected = !open_curves.is_empty() && open_plane.is_none();
    if let Some(plane) = open_plane {
        let working_plane = crate::command::WorkingPlane::new(
            glam::DVec3::from_array(plane.origin),
            glam::DVec3::from_array(plane.x_axis),
            glam::DVec3::from_array(plane.y_axis),
        );
        let selected_handles: rustc_hash::FxHashSet<_> = app.tabs[i]
            .scene
            .selected_entities()
            .iter()
            .map(|(handle, _)| *handle)
            .collect();
        let mut boundary_sources = app.tabs[i]
            .scene
            .boundary_sources_on_plane(working_plane, 1.0e-6);
        boundary_sources.retain(|handle, _| {
            selected_handles.contains(handle) && !sources.contains(handle)
        });
        for ring in crate::scene::boundary_faces(&boundary_sources, 1.0e-6) {
            let paths = crate::scene::exact_hatch_paths(
                std::slice::from_ref(&ring),
                &[true],
                &boundary_sources,
                1.0e-6,
            );
            let Some(path) = paths.first() else {
                continue;
            };
            let Some(curves) = path
                .edges
                .iter()
                .map(crate::entities::hatch::edge_curve)
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let Some(body) = ocs_solid::model::planar_region(plane, &[curves]) else {
                continue;
            };
            let mut region = Region::new();
            region.point_of_reference =
                Vector3::new(plane.origin[0], plane.origin[1], plane.origin[2]);
            region.common.layer = app.tabs[i].active_layer.clone();
            regions.push((region, body));
            sources.extend(crate::scene::ring_source_handles(&ring, &boundary_sources));
        }
    } else if open_plane_rejected {
        app.command_line.push_error(
            "REGION: open objects must form coplanar, noncollinear boundaries.",
        );
    }
    if regions.is_empty() {
        if !open_plane_rejected {
            app.command_line.push_error(
                "REGION: select closed planar profiles or connected coplanar edges.",
            );
        }
    } else {
        app.push_undo_snapshot(i, "REGION");
        let count = regions.len();
        let mut created = Vec::with_capacity(count);
        for (region, body) in regions {
            let handle = app.add_region_model(region, body);
            if handle.is_null() {
                app.tabs[i].scene.rollback_new_entities(&created);
                app.discard_last_undo_entry(i);
                return Some(iced::Task::none());
            }
            created.push(handle);
        }
        if app.prefs.delete_objects != 0 {
            sources.sort_by_key(|handle| handle.value());
            sources.dedup();
            app.tabs[i].scene.erase_entities(&sources);
            app.refresh_properties();
        }
        // The command consumes the selection, kept sources included.
        app.tabs[i].scene.session.deselect_all();
        app.refresh_properties();
        app.tabs[i].dirty = true;
        app.command_line
            .push_output(crate::tf!("REGION: created {count} region(s).").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REGION", "REG"],
    start_region
));

/// SECTION [X|Y|Z] <value> — draw the cross-section outline of the solid.
fn start_section(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenKeywordCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenKeywordCommand::new(
        "SECTION",
        "SECTION  cutting-plane axis  [X / Y / Z]:",
        vec![
            ("X", "X", Some("SECTION  offset along X:")),
            ("Y", "Y", Some("SECTION  offset along Y:")),
            ("Z", "Z", Some("SECTION  offset along Z:")),
        ],
        has_sel,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SECTION"],
    start_section
));

/// 3DMIRROR [X|Y|Z] — add a mirror of the selected solid across a plane.
fn start_3dmirror(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenKeywordCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenKeywordCommand::new(
        "3DMIRROR",
        "3DMIRROR  mirror plane  [X / Y / Z]:",
        vec![("X", "X", None), ("Y", "Y", None), ("Z", "Z", None)],
        has_sel,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["3DMIRROR", "MIRROR3D"],
    start_3dmirror
));

/// 3DROTATE [X|Y|Z] <angle> — rotate the selected solid about an axis.
/// 3DROTATE — any objects about an axis through a base point.
fn start_3drotate(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("3DROTATE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::rotate::RotateCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = RotateCommand::new_3d(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["3DROTATE", "ROTATE3D"],
    start_3drotate
));

fn start_slice(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::slice_cmd::SliceCommand;
    let (targets, centre, radius, view_normal) = {
        let scene = &mut app.tabs[i].scene;
        let mut targets = scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| !scene.is_layer_locked(*handle))
            .filter(|handle| {
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(
                        document::EntityType::Solid3D(_)
                            | document::EntityType::Surface(_)
                            | document::EntityType::Mesh(_)
                            | document::EntityType::PolygonMesh(_)
                            | document::EntityType::PolyfaceMesh(_)
                    )
                )
            })
            .collect::<Vec<_>>();
        scene.restore_solid_models(&targets);
        let mesh_extent = |handle: &document::Handle| {
            let entity = scene.session.document.get_entity(*handle)?;
            let (vertices, _) = crate::entities::mesh::mesh_polygons(entity)?;
            vertices.iter().fold(None, |bounds, point| {
                let (mut min, mut max) = bounds.unwrap_or((*point, *point));
                for axis in 0..3 {
                    min[axis] = f64::min(min[axis], point[axis]);
                    max[axis] = f64::max(max[axis], point[axis]);
                }
                Some((min, max))
            })
        };
        targets.retain(|handle| {
            scene.models.solid_models.contains_key(handle) || mesh_extent(handle).is_some()
        });
        let bounds = targets
            .iter()
            .filter_map(|handle| match scene.models.solid_models.get(handle) {
                Some(body) => crate::scene::model::solid_model::extent(body),
                None => mesh_extent(handle),
            })
            .fold(None::<([f64; 3], [f64; 3])>, |bounds, (low, high)| {
                Some(match bounds {
                    None => (low, high),
                    Some((mut min, mut max)) => {
                        for axis in 0..3 {
                            min[axis] = min[axis].min(low[axis]);
                            max[axis] = max[axis].max(high[axis]);
                        }
                        (min, max)
                    }
                })
            });
        let (centre, radius) =
            bounds.map_or((glam::DVec3::ZERO, 10.0), |(min, max)| {
                let min = glam::DVec3::from_array(min);
                let max = glam::DVec3::from_array(max);
                ((min + max) * 0.5, (max - min).length().max(2.0) * 0.65)
            });
        (targets, centre, radius, scene.active_gaze_dir().as_dvec3())
    };
    let c = SliceCommand::new(targets, view_normal, centre, radius);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SLICE", "SL"],
    start_slice
));

fn start_texteditmode(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::textedit::TexteditmodeCommand;
    let cmd = TexteditmodeCommand::new(app.prefs.texteditmode);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TEXTEDITMODE"],
    start_texteditmode
));

fn start_measuregeom(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::inquiry::measuregeom::MeasureGeomCommand;
    let new_cmd = match cmd {
        "MEASURERADIUS" => MeasureGeomCommand::radius(),
        "MEASUREANGLE" => MeasureGeomCommand::angle(),
        // A first arc or length segment leaves where the
        // drawing's last line or arc ended.
        _ => MeasureGeomCommand::new()
            .with_last_direction(app.point_input.cont_anchor.map(|(_, direction)| direction)),
    };
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MEASUREGEOM", "MEASURERADIUS", "MEASUREANGLE"],
    start_measuregeom
));

fn start_copy(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("COPY");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::copy::CopyCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = CopyCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["COPY"],
    start_copy
));

fn start_cpconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if handles.len() != 1 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Select exactly one entity (the circle or line the point should attach to), then run this constraint again.",
        );
    } else {
        use crate::modules::parametric::PointOnEntityConstraintCommand;
        use crate::scene::parametric_constraints::ConstraintKind;
        let (name, kind, label) = match cmd {
            "CPCONSTRAINT" => (
                "CPCONSTRAINT",
                ConstraintKind::CenterPoint,
                "Center point constraint",
            ),
            "MPCONSTRAINT" => (
                "MPCONSTRAINT",
                ConstraintKind::Midpoint,
                "Midpoint constraint",
            ),
            _ => (
                "OCCONSTRAINT",
                ConstraintKind::PointOnCurve,
                "Point on curve constraint",
            ),
        };
        let new_cmd =
            PointOnEntityConstraintCommand::new(name, kind, handles[0], label);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CPCONSTRAINT", "MPCONSTRAINT", "OCCONSTRAINT"],
    start_cpconstraint
));

fn start_dclinear(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::parametric::{DimConstraintAxis, DimConstraintCommand};
    use crate::scene::parametric_constraints::next_dimensional_parameter_name;
    let axis = match cmd {
        "DCHORIZONTAL" => DimConstraintAxis::Horizontal,
        "DCVERTICAL" => DimConstraintAxis::Vertical,
        "DCALIGNED" => DimConstraintAxis::Aligned,
        _ => DimConstraintAxis::Linear,
    };
    app.constraint_ui.dim_constraint_last = match cmd {
        "DCHORIZONTAL" => "Horizontal",
        "DCVERTICAL" => "Vertical",
        "DCALIGNED" => "Aligned",
        _ => "Linear",
    };
    let name = next_dimensional_parameter_name(app.tabs[i].scene.named_parameters());
    // Both constraint points are picked inside the command.
    app.tabs[i].scene.session.deselect_all();
    let command = DimConstraintCommand::new(axis, name).with_text_format(
        app.tabs[i].scene.parametrics.constraint_name_format,
        app.constraint_ui.constraint_form_annotational,
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCLINEAR", "DCHORIZONTAL", "DCVERTICAL", "DCALIGNED"],
    start_dclinear
));

fn start_centerreset(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // They work on the preselected centre objects, or ask for them.
    if cmd == "CENTERRESET" && !app.has_selected_center_object(i) {
        app.start_center_object_select(cmd, i);
        return Some(app.finish_dispatch(cmd));
    }
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter(|handle| app.tabs[i].scene.is_center_object(*handle))
        .collect();
    app.tabs[i].scene.session.deselect_all();
    // An empty selection ends the command without a report.
    if handles.is_empty() {
        return Some(app.finish_dispatch(cmd));
    }
    app.push_undo_snapshot(i, "CENTERRESET");
    let count = app.tabs[i].scene.reset_centerlines(&handles)
        + app.tabs[i].scene.reset_center_marks(&handles);
    if count > 0 {
        app.tabs[i].dirty = true;
    }
    app.command_line.push_output(&crate::tr!(
        "center-cmd",
        "reset-done",
        count = count
    ));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CENTERRESET"],
    start_centerreset
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_CENTERRESET_APPLY"],
    start_centerreset
));

fn start_centerdisassociate(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // They work on the preselected centre objects, or ask for them.
    if cmd == "CENTERDISASSOCIATE" && !app.has_selected_center_object(i) {
        app.start_center_object_select(cmd, i);
        return Some(app.finish_dispatch(cmd));
    }
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter(|handle| app.tabs[i].scene.is_center_object(*handle))
        .collect();
    app.tabs[i].scene.session.deselect_all();
    if handles.is_empty() {
        return Some(app.finish_dispatch(cmd));
    }
    let was_associated: Vec<(bool, bool)> = handles
        .iter()
        .filter_map(|handle| app.tabs[i].scene.session.center_object_state(*handle))
        .collect();
    app.push_undo_snapshot(i, "CENTERDISASSOCIATE");
    let count = app.tabs[i]
        .scene
        .set_centerline_association(&handles, false)
        + app.tabs[i]
            .scene
            .set_center_mark_association(&handles, false);
    if count > 0 {
        app.tabs[i].dirty = true;
    }
    app.command_line.push_output(&crate::tr!(
        "center-cmd",
        "disassociate-done",
        count = count
    ));
    for (mark, associated) in was_associated {
        if associated {
            app.command_line.push_output(&if mark {
                crate::tr!("center-cmd", "mark-disassociated")
            } else {
                crate::tr!("center-cmd", "line-disassociated")
            });
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CENTERDISASSOCIATE"],
    start_centerdisassociate
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_CENTERDISASSOCIATE_APPLY"],
    start_centerdisassociate
));

fn start_pconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    match cmd {
        "PCONSTRAINT" | "GCPARALLEL" => app.constraint_ui.geom_constraint_last = "Parallel",
        "LCONSTRAINT" | "GCCOLLINEAR" => app.constraint_ui.geom_constraint_last = "Collinear",
        _ => {}
    }
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if handles.len() != 2 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Select exactly two entities (first = reference, second = the one that moves), then run this constraint again.",
        );
    } else {
        use crate::command::CmdResult;
        use crate::scene::parametric_constraints::{ConstraintKind, ParametricRef};
        let (kind, label) = match cmd {
            "PCONSTRAINT" | "GCPARALLEL" => {
                (ConstraintKind::Parallel, "Parallel constraint")
            }
            "LCONSTRAINT" | "GCCOLLINEAR" => {
                (ConstraintKind::Colinear, "Colinear constraint")
            }
            _ => (ConstraintKind::Normal, "Normal constraint"),
        };
        return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddParametricConstraint {
            kind,
            refs: vec![
                ParametricRef::whole(handles[0]),
                ParametricRef::whole(handles[1]),
            ],
            driving_param: None,
            label,
        })));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &[
        "PCONSTRAINT",
        "LCONSTRAINT",
        "NRCONSTRAINT",
        "GCPARALLEL",
        "GCCOLLINEAR"
    ],
    start_pconstraint
));

fn start_scale(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("SCALE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::scale::ScaleCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = ScaleCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SCALE"],
    start_scale
));

fn start_arc_cont(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::arc::{continue_anchor, ArcContCommand};
    // Prefer the anchor recorded when the last line/arc was drawn (it
    // knows the true drawing-end tangent); otherwise fall back to the
    // last line/arc found in the document (e.g. after a file load).
    let seed = app.point_input.cont_anchor.or_else(|| {
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| continue_anchor(e, None))
            .last()
    });
    match seed {
        Some((s, tangent)) => {
            app.point_input.last_point = Some(s);
            let new_cmd = ArcContCommand::new(s, tangent);
            app.command_line.push_info(&new_cmd.prompt());
            app.tabs[i].active_cmd = Some(Box::new(new_cmd));
        }
        None => {
            app.command_line.push_info(
                crate::t!("ARC Continue  No previous line or arc to continue.")
                    .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARC_CONT"],
    start_arc_cont
));

/// Command-line attribute editing on selected Insert entities. Bare
/// ATTEDIT and the ATE alias launch the interactive editor instead
/// (see the ATTEDIT arm in the inquiry family); the dash form is the
/// command-line entry point.
/// Usage:
/// -ATTEDIT                        — ask the measured question flow
/// -ATTEDIT REPLACE <old> <new> [block] [tag] [value]
/// — swap one string inside matching values
/// ATTEDIT <tag> <v>               — quick-set attribute <tag> to <v>
fn start_attedit_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd
        .strip_prefix("-ATTEDIT")
        .or_else(|| cmd.strip_prefix("ATTEDIT"))
        .unwrap_or("")
        .trim();
    if rest.is_empty() {
        use crate::modules::draw::modify::attedit::{
            AttributeCandidate, DashAtteditCommand,
        };
        let candidates: Vec<AttributeCandidate> = app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Insert(insert) => Some(insert),
                _ => None,
            })
            .flat_map(|insert| {
                let on_screen = app.typed_point_in_view(
                    i,
                    glam::DVec3::new(
                        insert.insert_point.x,
                        insert.insert_point.y,
                        insert.insert_point.z,
                    ),
                );
                let handle = insert.common.handle;
                insert
                    .attributes
                    .iter()
                    .map(move |attr| AttributeCandidate {
                        handle,
                        block: insert.block_name.clone(),
                        tag: attr.tag.clone(),
                        value: attr.get_value().to_string(),
                        on_screen,
                    })
            })
            .collect();
        let command = DashAtteditCommand::new(candidates);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(Task::none());
    }
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let selection: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .collect();
    // A leading token names a block reference when the drawing has
    // an Insert with that handle; otherwise it is a tag filter.
    let first_handle = tokens.first().and_then(|token| {
        let hex = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            .unwrap_or(token);
        let value = u64::from_str_radix(hex, 16).ok()?;
        let handle = document::Handle::new(value);
        app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .filter(|entity| matches!(entity, document::EntityType::Insert(_)))
            .map(|_| handle)
    });
    let mut targets: Vec<document::Handle> = match first_handle {
        Some(handle) => vec![handle],
        None => selection.clone(),
    };
    let args: &[&str] = if first_handle.is_some() {
        &tokens[1..]
    } else {
        &tokens[..]
    };
    let option = args.first().map(|arg| arg.to_ascii_uppercase());

    if option.as_deref() == Some("RENAME") {
        let (Some(old), Some(new)) = (args.get(1), args.get(2)) else {
            app.command_line.push_error(
                crate::t!("ATTEDIT: usage is -ATTEDIT RENAME <old tag> <new tag>.")
                    .as_ref(),
            );
            return Some(Task::none());
        };
        // No handle and no selection means the whole drawing: the
        // global rename every reference sees.
        if targets.is_empty() {
            targets = app.tabs[i]
                .scene
                .session.document
                .entities()
                .filter_map(|entity| match entity {
                    document::EntityType::Insert(_) => Some(entity.common().handle),
                    _ => None,
                })
                .collect();
        }
        let old_up = old.to_uppercase();
        let mut reports = Vec::new();
        let mut changed = 0usize;
        let mut refs = 0usize;
        app.push_undo_snapshot(i, "ATTEDIT RENAME");
        for handle in &targets {
            if app.tabs[i].scene.is_layer_locked(*handle) {
                continue;
            }
            if let Some(document::EntityType::Insert(ins)) = app.tabs[i]
                .scene
                .session.document
                .entities_mut()
                .find(|e| e.common().handle == *handle)
            {
                let mut renamed_here = 0usize;
                for attr in &mut ins.attributes {
                    if attr.tag.to_uppercase() == old_up {
                        let previous = attr.tag.clone();
                        attr.tag = (*new).to_string();
                        reports.push(format!(
                            "  Insert {handle:x}: [{previous}] -> [{new}]"
                        ));
                        changed += 1;
                        renamed_here += 1;
                    }
                }
                if renamed_here > 0 {
                    refs += 1;
                }
            }
        }
        if changed > 0 {
            app.tabs[i].dirty = true;
            for line in &reports {
                app.command_line.push_output(line);
            }
            app.command_line.push_output(
                crate::tf!(
                    "ATTEDIT: renamed {changed} attribute(s) [{old_up}] -> [{new}] in {refs} reference(s)."
                )
                .as_ref(),
            );
        } else {
            app.command_line
                .push_error(crate::tf!("ATTEDIT: tag '{old_up}' not found.").as_ref());
        }
    } else if option.as_deref() == Some("REPLACE") {
        let (Some(old), Some(new)) = (args.get(1).copied(), args.get(2).copied())
        else {
            app.command_line.push_error(
                crate::t!(
                    "ATTEDIT: usage is -ATTEDIT REPLACE <old string> <new string>."
                )
                .as_ref(),
            );
            return Some(Task::none());
        };
        // No handle and no selection means the whole drawing.
        if targets.is_empty() {
            targets = app.tabs[i]
                .scene
                .session.document
                .entities()
                .filter_map(|entity| match entity {
                    document::EntityType::Insert(_) => Some(entity.common().handle),
                    _ => None,
                })
                .collect();
        }
        // The reference narrows the global edit with block-name,
        // tag and value specifications, in that order.
        let block_spec = args.get(3).copied().unwrap_or("*");
        let tag_spec = args.get(4).copied().unwrap_or("*");
        let value_spec = args.get(5).copied().unwrap_or("*");
        // The global question flow appends its on-screen answer.
        let visible_only = args
            .get(6)
            .is_some_and(|flag| flag.eq_ignore_ascii_case("VISIBLE"));
        let on_screen: std::collections::HashSet<document::Handle> = if visible_only {
            app.tabs[i]
                .scene
                .session.document
                .entities()
                .filter_map(|entity| match entity {
                    document::EntityType::Insert(insert)
                        if app.typed_point_in_view(
                            i,
                            glam::DVec3::new(
                                insert.insert_point.x,
                                insert.insert_point.y,
                                insert.insert_point.z,
                            ),
                        ) =>
                    {
                        Some(entity.common().handle)
                    }
                    _ => None,
                })
                .collect()
        } else {
            std::collections::HashSet::new()
        };
        let mut changed = 0usize;
        let mut occurrences = 0usize;
        app.push_undo_snapshot(i, "ATTEDIT REPLACE");
        for handle in &targets {
            if app.tabs[i].scene.is_layer_locked(*handle) {
                continue;
            }
            if visible_only && !on_screen.contains(handle) {
                continue;
            }
            if let Some(document::EntityType::Insert(ins)) = app.tabs[i]
                .scene
                .session.document
                .entities_mut()
                .find(|e| e.common().handle == *handle)
            {
                if !crate::wildcard::wildcard_match(&ins.block_name, block_spec) {
                    continue;
                }
                for attr in &mut ins.attributes {
                    if !crate::wildcard::wildcard_match(&attr.tag, tag_spec) {
                        continue;
                    }
                    let value = attr.get_value().to_string();
                    if crate::wildcard::wildcard_match(&value, value_spec)
                        && value.contains(old)
                    {
                        occurrences += value.matches(old).count();
                        attr.set_value(value.replace(old, new));
                        changed += 1;
                    }
                }
            }
        }
        if changed > 0 {
            app.tabs[i].dirty = true;
            app.command_line.push_output(
                crate::tf!(
                    "ATTEDIT: replaced {occurrences} occurrence(s) of '{old}' with '{new}' in {changed} attribute(s)."
                )
                .as_ref(),
            );
        } else {
            app.command_line
                .push_error(crate::tf!("ATTEDIT: string '{old}' not found.").as_ref());
        }
    } else if targets.is_empty() {
        // No handle and nothing selected: ask for the reference
        // instead of refusing to start.
        if args.is_empty() {
            use crate::modules::draw::modify::attedit::AtteditCommand;
            let command = AtteditCommand::new(
                crate::modules::draw::modify::attedit::AtteditKind::Classic,
                None,
            );
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
        } else {
            app.command_line.push_error(
                crate::t!("ATTEDIT: no Insert entities in selection.").as_ref(),
            );
        }
    } else {
        let mut lines = Vec::new();
        let mut found_any = false;
        for handle in &targets {
            if let Some(document::EntityType::Insert(ins)) =
                app.tabs[i].scene.session.document.get_entity(*handle)
            {
                found_any = true;
                if args.is_empty() {
                    if ins.attributes.is_empty() {
                        lines.push(format!(
                            "  Insert {:x}: no attributes.",
                            handle.value()
                        ));
                    } else {
                        for attr in &ins.attributes {
                            lines.push(format!(
                                "  [{}] = {}",
                                attr.tag,
                                attr.get_value()
                            ));
                        }
                    }
                } else if args.len() == 1 {
                    // Individual mode: list the one tag asked for.
                    let tag_up = args[0].to_uppercase();
                    for attr in &ins.attributes {
                        if attr.tag.to_uppercase() == tag_up {
                            lines.push(format!(
                                "  [{}] = {}",
                                attr.tag,
                                attr.get_value()
                            ));
                        }
                    }
                }
            }
        }
        if !found_any {
            app.command_line.push_error(
                crate::t!("ATTEDIT: no Insert entities in selection.").as_ref(),
            );
        }
        for line in lines {
            app.command_line.push_output(&line);
        }
        // Tag and value supplied: set it on every target.
        if args.len() >= 2 {
            let tag_up = args[0].to_uppercase();
            let new_val = args[1];
            let mut changed = 0usize;
            let mut reports = Vec::new();
            app.push_undo_snapshot(i, "ATTEDIT");
            for handle in &targets {
                if app.tabs[i].scene.is_layer_locked(*handle) {
                    continue;
                }
                if let Some(document::EntityType::Insert(ins)) = app.tabs[i]
                    .scene
                    .session.document
                    .entities_mut()
                    .find(|e| e.common().handle == *handle)
                {
                    for attr in &mut ins.attributes {
                        if attr.tag.to_uppercase() == tag_up {
                            let previous = attr.get_value().to_string();
                            attr.set_value(new_val);
                            reports.push(format!(
                                "  Insert {:x}: [{}] '{}' -> '{}'",
                                handle.value(),
                                attr.tag,
                                previous,
                                new_val
                            ));
                            changed += 1;
                        }
                    }
                }
            }
            if changed > 0 {
                app.tabs[i].dirty = true;
                for line in &reports {
                    app.command_line.push_output(line);
                }
                app.command_line.push_output(
                    crate::tf!(
                    "ATTEDIT: updated {changed} attribute(s) [{tag_up}] = {new_val}."
                )
                    .as_ref(),
                );
            } else {
                app.command_line.push_error(
                    crate::tf!("ATTEDIT: tag '{tag_up}' not found in selection.")
                        .as_ref(),
                );
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-ATTEDIT"],
    start_attedit_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ATTEDIT ",
    start: start_attedit_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-ATTEDIT ",
    start: start_attedit_args,
});

/// 3DALIGN <18 numbers> — align the selected solid by 3 source→3 dest points.
fn start_3dalign_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let n: Vec<f64> = cmd
        .split_whitespace()
        .skip(1)
        // Points may be typed as `x,y,z` too.
        .flat_map(|word| word.split(','))
        .filter_map(crate::entities::common::parse_length)
        .collect();
    if n.len() >= 18 {
        let src = [[n[0], n[1], n[2]], [n[3], n[4], n[5]], [n[6], n[7], n[8]]];
        let dst = [
            [n[9], n[10], n[11]],
            [n[12], n[13], n[14]],
            [n[15], n[16], n[17]],
        ];
        return Some(app.solid_align3d(src, dst));
    }
    app.command_line.push_error(
        crate::t!("Usage: 3DALIGN <sx1 sy1 sz1 … sx3 sy3 sz3  dx1 dy1 dz1 … dx3 dy3 dz3>  (18 numbers: 3 source then 3 destination points)").as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["3DALIGN", "ALIGN3D"],
    start_3dalign_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "3DALIGN ",
    start: start_3dalign_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ALIGN3D ",
    start: start_3dalign_args,
});

fn start_imageembed_args(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Image(ImageMsg::EmbedPick)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["IMAGEEMBED"],
    start_imageembed_args
));

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 380,
    dispatch: |app, cmd, i| app.dispatch_draw(cmd, i),
});
