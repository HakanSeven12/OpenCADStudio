//! HATCH, GRADIENT, BOUNDARY and HATCHEDIT, and the Hatch panel.

use super::*;

/// The fill the Hatch panel starts with for the type at `kind` of its list.
fn fill_of_kind(kind: u8) -> crate::modules::draw::draw::hatch::HatchFill {
    use crate::modules::draw::draw::hatch::HatchFill;
    match kind {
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
    }
}

impl OpenCADStudio {
    /// Whether the floating Hatch panel stands over the drawing while a hatch
    /// is made or edited: on request, always with HPDLGMODE 1, and with 2
    /// where the ribbon's Hatch tab does not hold the same settings.
    pub(in crate::app) fn hatch_panel_visible(&self) -> bool {
        self.hatch_ui.hatch_panel_shown
            || match self.theme.model_space.hatch_dialog_mode {
                0 => false,
                1 => true,
                _ => !self.hatch_tab_in_view(),
            }
    }

    /// Whether the ribbon shows its Hatch tab while a hatch is made.
    pub(in crate::app) fn hatch_tab_in_view(&self) -> bool {
        !self.prefs.ribbon_closed
            && !self.clean_screen_saved.clean_screen
            && self.ribbon.offers_hatch_tab()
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
            M::RemoveBoundaries => {
                let started = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .and_then(|command| command.hatch_panel_mut())
                    .is_some_and(|panel| panel.begin_hatch_removal());
                if !started {
                    return self.feed_command(StepInput::Text("REMOVE".into()));
                }
                self.tabs[i].scene.session.deselect_all();
                self.hatch_reprompt();
                return Task::none();
            }
            M::PickOrigin => {
                let started = self.tabs[i]
                    .active_cmd
                    .as_mut()
                    .and_then(|command| command.hatch_panel_mut())
                    .is_some_and(|panel| panel.begin_hatch_origin());
                if started {
                    self.hatch_ui.hatch_drafts.origin_x = None;
                    self.hatch_ui.hatch_drafts.origin_y = None;
                    self.hatch_reprompt();
                }
                return Task::none();
            }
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
            M::Method(method) => {
                let editing = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_panel_edit()));
                if let Some((handle, ..)) = editing {
                    // A boundary is drawn only for a new hatch.
                    if method <= 1 {
                        self.pick_hatch_boundary(handle, method == 1);
                    }
                    return Task::none();
                }
                settings.method = method;
            }
            msg => self.change_hatch_settings(&mut settings, msg),
        }
        if let Some(command) = self.tabs[i].active_cmd.as_mut() {
            if let Some(c) = command.hatch_panel_mut() { c.set_hatch_settings(settings) }
        }
        self.refresh_area_preview(i);
        Task::none()
    }

    /// Writes a changed box, list or tick of the Hatch panel into `settings`;
    /// what was typed stays in its box.
    fn change_hatch_settings(
        &mut self,
        settings: &mut crate::entities::hatch::HatchSettings,
        msg: crate::ui::window::hatch_panel::HatchPanelMsg,
    ) {
        use crate::ui::window::hatch_panel::HatchPanelMsg as M;
        // Each box reads as its kind: arithmetic everywhere, unit names
        // where the value has a unit.
        let length = |typed: &str| {
            crate::entities::common::parse_typed_length(typed).filter(|value| value.is_finite())
        };
        match msg {
            M::Kind(kind) => {
                if kind != crate::ui::window::hatch_panel::kind_code(&settings.fill) {
                    settings.fill = fill_of_kind(kind);
                }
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
            // The rest is an action of the panel, not a setting.
            _ => {}
        }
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
}

/// The plane a new hatch is stored in, and the UCS it is drawn in.
fn hatch_planes(
    app: &OpenCADStudio,
    i: usize,
) -> (crate::command::WorkingPlane, crate::command::WorkingPlane) {
    let ucs = if app.tabs[i].editing_model_space() {
        app.tabs[i].ucs_xform().working_plane()
    } else {
        crate::command::WorkingPlane::default()
    };
    let normal = ucs.z.normalize_or(glam::DVec3::Z);
    let elevation = ucs.origin.dot(normal);
    let storage = crate::entities::curve::ocs_plane(
        document::types::Vector3::new(normal.x, normal.y, normal.z),
        elevation,
    );
    let plane = crate::command::WorkingPlane::new(
        glam::DVec3::from_array(storage.origin),
        glam::DVec3::from_array(storage.x_axis),
        glam::DVec3::from_array(storage.y_axis),
    );
    (plane, ucs)
}

fn start_hatch(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::hatch::HatchCommand;
    let perf_hatch = crate::perf::enabled();
    let hatch_start = perf_hatch.then(iced::time::Instant::now);
    let (plane, ucs) = hatch_planes(app, i);
    let selected = app.tabs[i].scene.selected_handles_in_order();
    let gap = app.prefs.hatch_gap_tolerance;
    let plane = app.tabs[i].scene.boundary_plane_of(plane, &selected, gap);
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
        .with_ucs(ucs)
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
    &["HATCHEDIT", "-HATCHEDIT"],
    start_hatchedit
));

/// HATCHMERGE: the selected hatches become one, which keeps everything but its
/// area from the first one selected (#6524). Two or more selected beforehand are
/// used at once.
fn start_hatchmerge(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::select::SelectObjectsCommand;
    if app.selected_hatches(i).len() > 1 {
        app.merge_selected_hatches(i);
        return Some(app.finish_dispatch(command_text));
    }
    let command = SelectObjectsCommand::filtered(
        "HATCHMERGE",
        "HATCHMERGEAPPLY",
        "Select hatches to merge:",
        |entity| matches!(entity, document::EntityType::Hatch(_)),
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HATCHMERGE"],
    start_hatchmerge
));

fn start_hatchmergeapply(app: &mut OpenCADStudio, _command_text: &str, i: usize) -> Option<Task<Message>> {
    app.merge_selected_hatches(i);
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["HATCHMERGEAPPLY"],
    start_hatchmergeapply
));

impl OpenCADStudio {
    /// The selected hatches, the first one picked first.
    fn selected_hatches(&self, i: usize) -> Vec<document::Handle> {
        self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .filter(|(_, entity)| matches!(entity, document::EntityType::Hatch(_)))
            .map(|(handle, _)| handle)
            .collect()
    }

    fn merge_selected_hatches(&mut self, i: usize) {
        use crate::modules::draw::modify::trim::{merge_hatches, MergeError};
        let handles = self.selected_hatches(i);
        if handles.len() < 2 {
            self.command_line
                .push_error(crate::t!("Select at least two hatches.").as_ref());
            return;
        }
        if handles.iter().any(|handle| self.reject_locked_edit(i, *handle)) {
            return;
        }
        let document = &self.tabs[i].scene.session.document;
        let hatches: Vec<&document::entities::Hatch> = handles
            .iter()
            .filter_map(|handle| match document.get_entity(*handle) {
                Some(document::EntityType::Hatch(hatch)) => Some(&**hatch),
                _ => None,
            })
            .collect();
        let merged = match merge_hatches(&hatches) {
            Ok(merged) => merged,
            Err(error) => {
                let reason = match error {
                    MergeError::Plane => crate::t!("The hatches do not lie in one plane."),
                    MergeError::Outline => crate::t!("The outline of these hatches cannot be merged."),
                };
                self.command_line.push_error(reason.as_ref());
                return;
            }
        };
        let annotated = merged.common.xdictionary_handle.is_some();
        self.push_undo_snapshot(i, "HATCHMERGE");
        let scene = &mut self.tabs[i].scene;
        scene.update_entity(document::EntityType::Hatch(Box::new(merged)));
        if annotated {
            // Its annotation scales keep outlines of their own.
            crate::scene::annotative::sync_hatch_boundary_to_contexts(
                &mut scene.session.document,
                handles[0],
            );
            scene.session.poison_undo_recording();
            scene.bump_entities(&[(handles[0], crate::scene::ChangeKind::Modified)]);
        }
        scene.erase_entities_exact(&handles[1..]);
        scene.forget_hatch_sources();
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line
            .push_output(crate::tf!("Hatches merged: {}", handles.len()).as_ref());
    }
}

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
    let (plane, ucs) = hatch_planes(app, i);
    let boundary_sources = app.tabs[i].scene.boundary_sources_on_screen(plane, 1.0e-6);
    let new_cmd = HatchCommand::new(boundary_sources, Vec::new(), None, plane)
        .gradient()
        .with_ucs(ucs)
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
    let selected: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(handle, _)| *handle)
        .collect();
    let gap = app.prefs.hatch_gap_tolerance;
    let plane = app.tabs[i].scene.boundary_plane_of(plane, &selected, gap);
    let sources = app.tabs[i].scene.boundary_sources_on_screen(plane, 1.0e-6);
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
