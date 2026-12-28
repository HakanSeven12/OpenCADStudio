use super::*;

fn restore_layiso_layer(
    current: &mut document::tables::Layer,
    saved: &crate::app::tab_document::LayisoLayerSnapshot,
    mode: crate::app::tab_document::LayisoMode,
) -> bool {
    let mut changed = false;
    if current.flags.off == saved.after.flags.off {
        current.flags.off = saved.before.flags.off;
        changed = true;
    }
    if mode == crate::app::tab_document::LayisoMode::LockAndFade
        && current.flags.locked == saved.after.flags.locked
    {
        current.flags.locked = saved.before.flags.locked;
        changed = true;
    }
    changed
}

impl OpenCADStudio {
    /// A command turned one layer off (or back on): one undo step, and the
    /// command stays for its next pick.
    pub(in crate::app) fn set_layer_on_from_command(&mut self, i: usize, layer: &str, on: bool) {
        // The current layer may be turned off, as `-LAYER` and the layer
        // manager allow: the next object drawn lands on a hidden layer, so
        // say so.
        let current_off = !on
            && layer.eq_ignore_ascii_case(&self.tabs[i].scene.session.document.header.current_layer_name);
        if self.tabs[i]
            .scene.session
            .document
            .layers
            .get(layer)
            .is_none_or(|record| record.flags.off != on)
        {
            return;
        }
        let names = vec![layer.to_string()];
        let undo = self.begin_layer_undo(i, "LAYOFF", &names);
        if let Some(record) = self.tabs[i].scene.session.document.layers.get_mut(layer) {
            if on {
                record.turn_on();
            } else {
                record.turn_off();
            }
        }
        self.tabs[i].scene.invalidate_layer_visibility(&names);
        self.tabs[i].dirty = true;
        self.commit_layer_undo(i, undo);
        self.refresh_layer_flags(&names);
        if current_off {
            self.command_line.push_warning(
                crate::tf!("Layer \"{}\" is the CURRENT layer and is now turned off.", layer).as_ref(),
            );
        } else if !on {
            self.command_line
                .push_info(crate::t!("Layer(s) turned off.").as_ref());
        }
        if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
            self.command_line.push_info(&prompt);
        }
    }

    pub(super) fn dispatch_layers(&mut self, cmd: &str, i: usize) -> Option<Task<Message>> {
        if let Some(task) = self.dispatch_layer_filter(cmd, i) {
            return Some(task);
        }
        if let Some(task) = self.dispatch_layer_group(cmd, i) {
            return Some(task);
        }
        None
    }
}

#[cfg(test)]
mod layiso_tests {
    use super::*;
    use crate::app::tab_document::{LayisoLayerSnapshot, LayisoMode};
    use document::tables::Layer;
    use document::types::Transparency;

    fn snapshot(before: Layer, after: Layer) -> LayisoLayerSnapshot {
        LayisoLayerSnapshot {
            name: before.name.clone(),
            before,
            after,
        }
    }

    #[test]
    fn off_mode_restores_an_originally_on_layer() {
        let before = Layer::new("A");
        let mut after = before.clone();
        after.turn_off();
        let saved = snapshot(before, after.clone());

        assert!(restore_layiso_layer(&mut after, &saved, LayisoMode::Off));
        assert!(!after.is_off());
    }

    #[test]
    fn off_mode_preserves_an_originally_off_layer() {
        let mut before = Layer::new("A");
        before.turn_off();
        let after = before.clone();
        let mut current = after.clone();
        let saved = snapshot(before, after);

        assert!(restore_layiso_layer(&mut current, &saved, LayisoMode::Off));
        assert!(current.is_off());
    }

    #[test]
    fn lock_and_fade_restores_only_its_own_fields() {
        let before = Layer::new("A");
        let mut after = before.clone();
        after.lock();
        after.transparency = Transparency::from_percent(0.5);
        let saved = snapshot(before, after.clone());

        // An unrelated transparency edit after LAYISO must survive, while
        // the lock still returns to its original state.
        after.transparency = Transparency::from_percent(0.2);
        assert!(restore_layiso_layer(
            &mut after,
            &saved,
            LayisoMode::LockAndFade
        ));
        assert!(!after.is_locked());
        assert_eq!(after.transparency, Transparency::from_percent(0.2));
    }

    #[test]
    fn off_mode_hides_a_dimension_picture_and_uniso_restores_it() {
        use document::entities::{Dimension, DimensionLinear, Line};
        use document::types::Vector3;
        use document::EntityType;

        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        let i = app.active_tab;
        let scene = &mut app.tabs[i].scene;
        for name in ["KEEP", "DIM"] {
            scene.session.document.layers.add(Layer::new(name)).unwrap();
        }
        let mut kept = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
        kept.common.layer = "KEEP".into();
        let kept = scene.add_entity(EntityType::Line(kept));

        let mut picture_line = Line::from_points(Vector3::ZERO, Vector3::new(2.0, 0.0, 0.0));
        picture_line.common.layer = "DIM".into();
        scene
            .define_block_from_owned_entities(
                vec![EntityType::Line(picture_line)],
                "DIM_PICTURE",
                glam::DVec3::ZERO,
            )
            .unwrap();
        let mut dimension = DimensionLinear::new(Vector3::ZERO, Vector3::new(2.0, 0.0, 0.0));
        dimension.base.block_name = "DIM_PICTURE".into();
        dimension.base.common.layer = "DIM".into();
        let dimension = scene.add_entity(EntityType::Dimension(Box::new(Dimension::Linear(dimension))));
        let dimension_drawn = |app: &OpenCADStudio| {
            app.tabs[i].scene.entity_wires().iter().any(|wire| {
                crate::scene::Scene::handle_from_wire_name(&wire.name) == Some(dimension)
                    && !wire.points.is_empty()
            })
        };
        assert!(dimension_drawn(&app));

        app.tabs[i].layiso_mode = LayisoMode::Off;
        app.tabs[i].scene.select_entity(kept, false);
        let _ = app.run_command_line("LAYISO");
        assert!(app.tabs[i].scene.session.document.layers.get("DIM").unwrap().is_off());
        assert!(!dimension_drawn(&app));

        let _ = app.run_command_line("LAYUNISO");
        assert!(!app.tabs[i].scene.session.document.layers.get("DIM").unwrap().is_off());
        assert!(dimension_drawn(&app));
    }
}

impl OpenCADStudio {
    /// Translate every layer the two drawings name alike, in one step.
    ///
    /// The common case for a drawing arriving from outside: the names already
    /// line up and only the properties are wrong, so there is nothing to sit in
    /// a dialog and decide.
    pub(in crate::app) fn layer_translate_same(&mut self, path: &std::path::Path) -> Task<Message> {
        use super::layer_file_reads::{LayerFileJob, LayerFiles};
        let i = self.active_tab;
        self.read_layer_files(
            i,
            LayerFileJob::TranslateSame,
            LayerFiles {
                standards: Some(path.to_path_buf()),
                ..LayerFiles::default()
            },
        )
    }

    /// [`Self::layer_translate_same`] when its standards file is read.
    pub(in crate::app) fn layer_translate_same_to(
        &mut self,
        i: usize,
        targets: Result<Vec<crate::modules::draw::layers::laytrans::TargetLayer>, String>,
    ) -> Task<Message> {
        use crate::modules::draw::layers::laytrans;
        let targets = match targets {
            Ok(targets) => targets,
            Err(why) => {
                self.command_line
                    .push_error(crate::tf!("LAYTRANS: {why}.").as_ref());
                return Task::none();
            }
        };
        let current = self.tabs[i].active_layer.clone();
        let sources = laytrans::source_layers(&self.tabs[i].scene, &current);
        let mappings = laytrans::map_same(&sources, &targets);
        if mappings.is_empty() {
            self.command_line.push_info(
                crate::t!(
                    "LAYTRANS: no layer names in common — use LAYTRANS with no file to map them."
                )
                .as_ref(),
            );
            return Task::none();
        }
        self.push_undo_snapshot(i, "LAYTRANS");
        let report = laytrans::translate(
            &mut self.tabs[i].scene,
            &mappings,
            &targets,
            &current,
            laytrans::Options::default(),
        );
        self.finish_layer_translation(i, report)
    }

    /// Apply a mapping list against an optional standards set.
    ///
    /// Names are resolved to the drawing's own spelling before the move, so a
    /// mapping typed in lower case still hits the layer it names. A target
    /// that neither the drawing nor the standards set has is left for
    /// `translate` to report instead of silently guessing a new layer.
    pub(in crate::app) fn apply_layer_translation(
        &mut self,
        i: usize,
        targets: Vec<crate::modules::draw::layers::laytrans::TargetLayer>,
        mappings: &[crate::modules::draw::layers::laytrans::Mapping],
    ) -> Task<Message> {
        use crate::modules::draw::layers::laytrans;
        let resolved: Vec<laytrans::Mapping> = mappings
            .iter()
            .map(|mapping| {
                let from = self.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .names()
                    .find(|name| name.eq_ignore_ascii_case(&mapping.from))
                    .map(str::to_string)
                    .unwrap_or_else(|| mapping.from.clone());
                let to = if let Some(target) = targets
                    .iter()
                    .find(|target| target.name.eq_ignore_ascii_case(&mapping.to))
                {
                    target.name.clone()
                } else if let Some(layer) = self.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .iter()
                    .find(|layer| layer.name.eq_ignore_ascii_case(&mapping.to))
                {
                    layer.name.clone()
                } else {
                    mapping.to.clone()
                };
                laytrans::Mapping { from, to }
            })
            .collect();
        let current = self.tabs[i].active_layer.clone();
        let sources: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .layers
            .names()
            .map(str::to_string)
            .collect();
        let mut runnable = Vec::new();
        for mapping in resolved {
            if !sources
                .iter()
                .any(|name| name.eq_ignore_ascii_case(&mapping.from))
            {
                self.command_line.push_error(
                    crate::tf!(
                        "LAYTRANS: no layer named \"{}\" in this drawing.",
                        mapping.from
                    )
                    .as_ref(),
                );
                continue;
            }
            runnable.push(mapping);
        }
        if runnable.is_empty() {
            self.command_line
                .push_info(crate::t!("LAYTRANS: nothing to translate.").as_ref());
            return Task::none();
        }
        self.push_undo_snapshot(i, "LAYTRANS");
        let report = laytrans::translate(
            &mut self.tabs[i].scene,
            &runnable,
            &targets,
            &current,
            laytrans::Options::default(),
        );
        for (from, to, moved) in &report.translated {
            self.command_line.push_output(
                crate::tf!("LAYTRANS: \"{from}\" -> \"{to}\" ({moved} object(s)).").as_ref(),
            );
        }
        self.finish_layer_translation(i, report)
    }

    /// The `-LAYTRANS` line parser: translate, save a mapping list, load one,
    /// or list the standards layers.
    pub(in crate::app) fn layer_translate_scripted(&mut self, rest: &str) -> Task<Message> {
        use super::layer_file_reads::{LayerFileJob, LayerFiles};
        use crate::modules::draw::layers::laytrans;
        let i = self.active_tab;
        let mut words = rest.split_whitespace();
        let Some(first) = words.next() else {
            self.command_line.push_error(
                crate::t!(
                    "Usage: -LAYTRANS <standards> [FROM=TO …] | -LAYTRANS SAVE <file> FROM=TO … | -LAYTRANS LOAD <file> [<standards>] | -LAYTRANS LIST <standards>"
                )
                .as_ref(),
            );
            return Task::none();
        };
        match first.to_ascii_uppercase().as_str() {
            "SAVE" => {
                let Some(path) = words.next() else {
                    self.command_line
                        .push_error(crate::t!("Usage: -LAYTRANS SAVE <file> FROM=TO …").as_ref());
                    return Task::none();
                };
                let mut mappings = Vec::new();
                for token in words {
                    match laytrans::Mapping::parse(token) {
                        Some(mapping) => mappings.push(mapping),
                        None => {
                            self.command_line.push_error(
                                crate::tf!("LAYTRANS: '{}' is not a FROM=TO mapping.", token)
                                    .as_ref(),
                            );
                            return Task::none();
                        }
                    }
                }
                if mappings.is_empty() {
                    self.command_line.push_info(
                        crate::t!("LAYTRANS: name at least one FROM=TO mapping to save.").as_ref(),
                    );
                    return Task::none();
                }
                match laytrans::save_mappings(std::path::Path::new(path), &mappings) {
                    Ok(()) => self.command_line.push_output(
                        crate::tf!("LAYTRANS: saved {} mapping(s) to {path}.", mappings.len())
                            .as_ref(),
                    ),
                    Err(why) => self
                        .command_line
                        .push_error(crate::tf!("LAYTRANS: could not save — {why}.").as_ref()),
                }
                Task::none()
            }
            "LOAD" => {
                let Some(path) = words.next() else {
                    self.command_line.push_error(
                        crate::t!("Usage: -LAYTRANS LOAD <file> [<standards>]").as_ref(),
                    );
                    return Task::none();
                };
                let files = LayerFiles {
                    mappings: Some(path.into()),
                    standards: words.next().map(Into::into),
                    ..LayerFiles::default()
                };
                self.read_layer_files(i, LayerFileJob::TranslateList, files)
            }
            "LIST" => {
                let Some(path) = words.next() else {
                    self.command_line
                        .push_error(crate::t!("Usage: -LAYTRANS LIST <standards>").as_ref());
                    return Task::none();
                };
                let files = LayerFiles {
                    standards: Some(path.into()),
                    ..LayerFiles::default()
                };
                self.read_layer_files(i, LayerFileJob::ListTargets, files)
            }
            _ => {
                let mut mappings = Vec::new();
                for token in words {
                    match laytrans::Mapping::parse(token) {
                        Some(mapping) => mappings.push(mapping),
                        None => {
                            self.command_line.push_error(
                                crate::tf!("LAYTRANS: '{}' is not a FROM=TO mapping.", token)
                                    .as_ref(),
                            );
                            return Task::none();
                        }
                    }
                }
                let files = LayerFiles {
                    standards: Some(first.into()),
                    ..LayerFiles::default()
                };
                self.read_layer_files(i, LayerFileJob::TranslatePairs(mappings), files)
            }
        }
    }

    /// -LAYTRANS <standards> [FROM=TO …] when its standards file is read:
    /// the pairs, or the layers named alike when there are none.
    pub(in crate::app) fn layer_translate_pairs(
        &mut self,
        i: usize,
        targets: Result<Vec<crate::modules::draw::layers::laytrans::TargetLayer>, String>,
        mut mappings: Vec<crate::modules::draw::layers::laytrans::Mapping>,
    ) -> Task<Message> {
        use crate::modules::draw::layers::laytrans;
        let targets = match targets {
            Ok(targets) => targets,
            Err(why) => {
                self.command_line
                    .push_error(crate::tf!("LAYTRANS: {why}.").as_ref());
                return Task::none();
            }
        };
        if mappings.is_empty() {
            let current = self.tabs[i].active_layer.clone();
            let sources = laytrans::source_layers(&self.tabs[i].scene, &current);
            mappings = laytrans::map_same(&sources, &targets);
            if mappings.is_empty() {
                self.command_line.push_info(
                    crate::t!("LAYTRANS: no layer names in common — name the pairs as FROM=TO.")
                        .as_ref(),
                );
                return Task::none();
            }
        }
        self.apply_layer_translation(i, targets, &mappings)
    }

    /// -LAYTRANS LOAD <file> [<standards>] when its files are read.
    pub(in crate::app) fn layer_translate_list(
        &mut self,
        i: usize,
        path: &str,
        mappings: Result<Vec<crate::modules::draw::layers::laytrans::Mapping>, String>,
        targets: Option<Result<Vec<crate::modules::draw::layers::laytrans::TargetLayer>, String>>,
    ) -> Task<Message> {
        let mappings = match mappings {
            Ok(mappings) => mappings,
            Err(why) => {
                self.command_line
                    .push_error(crate::tf!("LAYTRANS: could not read — {why}.").as_ref());
                return Task::none();
            }
        };
        if mappings.is_empty() {
            self.command_line
                .push_error(crate::tf!("LAYTRANS: no mappings in {path}.").as_ref());
            return Task::none();
        }
        let targets = match targets {
            Some(Ok(targets)) => targets,
            Some(Err(why)) => {
                self.command_line
                    .push_error(crate::tf!("LAYTRANS: {why}.").as_ref());
                return Task::none();
            }
            None => Vec::new(),
        };
        self.apply_layer_translation(i, targets, &mappings)
    }

    /// -LAYTRANS LIST <standards> when its standards file is read.
    pub(in crate::app) fn list_layer_translation_targets(
        &mut self,
        path: &str,
        targets: Result<Vec<crate::modules::draw::layers::laytrans::TargetLayer>, String>,
    ) {
        match targets {
            Ok(targets) => {
                self.command_line.push_output(
                    crate::tf!(
                        "LAYTRANS: {n} target layer(s) in {path}:",
                        n = targets.len()
                    )
                    .as_ref(),
                );
                for target in targets {
                    self.command_line
                        .push_output(crate::tf!("  {}", target.name).as_ref());
                }
            }
            Err(why) => self
                .command_line
                .push_error(crate::tf!("LAYTRANS: {why}.").as_ref()),
        }
    }

    /// LAYERSTATE IMPORT when its file is read.
    pub(in crate::app) fn import_layer_state(
        &mut self,
        i: usize,
        path_text: &str,
        state: Result<document::layer_state::LayerState, String>,
    ) {
        match state {
            Ok(state) => {
                let name = state.name.clone();
                self.push_undo_snapshot(i, "LAYERSTATE IMPORT");
                self.tabs[i].scene.session.document.store_layer_state(state);
                self.tabs[i].dirty = true;
                self.command_line.push_output(
                    crate::tf!("LAYERSTATE: imported \"{name}\" from {path_text}.").as_ref(),
                );
            }
            Err(error) => self
                .command_line
                .push_error(crate::tf!("LAYERSTATE: {error}").as_ref()),
        }
    }

    /// Relabel the drawing's unit and convert the model to suit.
    ///
    /// The label always changes — that is what was asked for. The geometry
    /// changes with it whenever both units measure something, which is what
    /// makes this different from picking a unit off the status bar. Unitless
    /// measures nothing, so a drawing coming from or going to it is relabelled
    /// and left alone.
    /// Ask whether DWGUNITS scales the objects to `name`. A change that has
    /// nothing to scale (the same unit, or unitless) needs no answer.
    fn ask_drawing_units_scale(&mut self, name: &str) {
        use crate::modules::draw::units;
        let i = self.active_tab;
        let from = self.tabs[i].scene.session.document.header.insertion_units;
        let scales = units::code_for_keyword(name).is_some_and(|to| {
            to != from
                && units::conversion_factor(from, to).is_some_and(|f| (f - 1.0).abs() > 1e-12)
        });
        if !scales {
            let _ = self.convert_drawing_units(name, true);
            return;
        }
        let c = DrawingUnitsScaleCommand {
            unit: name.to_string(),
        };
        self.command_line.push_info(&c.prompt());
        self.tabs[i].active_cmd = Some(Box::new(c));
    }

    pub(in crate::app) fn convert_drawing_units(
        &mut self,
        name: &str,
        scale: bool,
    ) -> Task<Message> {
        use crate::command::EntityTransform;
        use crate::modules::draw::units;

        let i = self.active_tab;
        let Some(to) = units::code_for_keyword(name) else {
            self.command_line
                .push_error(crate::t!("DWGUNITS: not a unit this drawing can use.").as_ref());
            return Task::none();
        };
        let from = self.tabs[i].scene.session.document.header.insertion_units;
        if from == to {
            let label = units::label(to);
            self.command_line
                .push_output(crate::tf!("DWGUNITS: already in {label}.").as_ref());
            return Task::none();
        }

        self.push_undo_snapshot(i, "DWGUNITS");
        self.tabs[i].scene.session.document.header.insertion_units = to;
        self.tabs[i].scene.insertion_units_changed(from);

        let factor = units::conversion_factor(from, to).filter(|f| (f - 1.0).abs() > 1e-12);
        let (from_label, to_label) = (units::label(from), units::label(to));
        if !scale && factor.is_some() {
            self.tabs[i].dirty = true;
            self.command_line.push_output(
                crate::tf!("DWGUNITS: now {to_label}. The objects were not scaled.").as_ref(),
            );
            return Task::none();
        }
        let Some(factor) = factor else {
            self.tabs[i].dirty = true;
            self.command_line.push_output(
                crate::tf!(
                    "DWGUNITS: now {to_label}. Nothing was converted — {from_label} has no size to convert from."
                )
                .as_ref(),
            );
            return Task::none();
        };

        let mut handles = units::model_space_handles(&self.tabs[i].scene);
        // Paper space laid out in the old unit converts with the model; its
        // page setup then plots the same sheet in the new unit.
        let paper: std::collections::HashSet<document::Handle> =
            match crate::entities::units::insunits_to_mm(from) {
                Some(from_mm) => self.tabs[i]
                    .scene
                    .convert_layout_units(from_mm, to, factor)
                    .into_iter()
                    .collect(),
                None => Default::default(),
            };
        handles.extend(paper.iter().copied());
        let sheets = self.tabs[i].scene.sheet_viewport_handles();
        let moved = handles.iter().filter(|h| !sheets.contains(h)).count();
        // A locked layer is protected from editing, not from the drawing
        // changing what its numbers mean. Converting all but the locked layers
        // would leave the drawing at two scales at once, so the locks are
        // lifted for the duration and put back.
        let relocked: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .layers
            .iter()
            .filter(|layer| layer.is_locked())
            .map(|layer| layer.name.clone())
            .collect();
        for name in &relocked {
            if let Some(layer) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                layer.flags.locked = false;
            }
        }
        self.tabs[i].scene.transform_entities(
            &handles,
            &EntityTransform::Scale {
                center: glam::DVec3::ZERO,
                factor,
            },
        );
        for name in &relocked {
            if let Some(layer) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                layer.flags.locked = true;
            }
        }

        // Model framing follows model units. A sheet left in its own paper
        // unit keeps its framing, so the viewport scales change; a converted
        // sheet grew with the model and its scales stay.
        let scaled: std::collections::HashSet<document::Handle> = handles.iter().copied().collect();
        let mut reframed = 0usize;
        for entity in self.tabs[i].scene.session.document.entities_mut() {
            let handle = entity.common().handle;
            let document::entities::EntityType::Viewport(vp) = entity else {
                continue;
            };
            let is_sheet = sheets.contains(&handle);
            let converted = paper.contains(&handle);
            if is_sheet && !converted {
                continue;
            }
            if is_sheet {
                // The overall sheet viewport is not transformed with the
                // rest; it frames paper space, which just grew.
                vp.center = vp.center * factor;
                vp.width *= factor;
                vp.height *= factor;
            }
            vp.view_center = vp.view_center * factor;
            vp.view_height *= factor;
            if !converted && vp.custom_scale.abs() > 1e-12 {
                vp.custom_scale /= factor;
            }
            // The transform above already moved the view target of what it
            // scaled; the sheet viewport was not part of it.
            if is_sheet || !scaled.contains(&handle) {
                vp.view_target = vp.view_target * factor;
            }
            reframed += 1;
        }

        // Keep the active model-space annotation scale in sync as well.
        // annotation_scale is drawing/paper, while CANNOSCALEVALUE stores
        // the reciprocal paper/drawing factor.
        if self.tabs[i].scene.display_settings.annotation_scale.abs() > 1.0e-12 {
            self.tabs[i].scene.display_settings.annotation_scale *= factor as f32;
        }

        if self.tabs[i]
            .scene
            .session.document
            .header
            .annotation_scale_value
            .abs()
            > 1.0e-12
        {
            self.tabs[i].scene.session.document.header.annotation_scale_value /= factor;
        }
        // Sizes the drawing keeps as settings rather than as geometry: dash
        // lengths, default heights and widths, the radii the fillet and chamfer
        // commands start from. They are all lengths in the unit that just
        // changed, so they change with it or the next line drawn comes out at
        // the old scale. Angles and screen-relative sizes are left alone —
        // PDSIZE is a percentage of the screen when negative.
        let header = &mut self.tabs[i].scene.session.document.header;
        for length in [
            &mut header.linetype_scale,
            &mut header.current_entity_linetype_scale,
            &mut header.text_height,
            &mut header.trace_width,
            &mut header.sketch_increment,
            &mut header.thickness,
            &mut header.polyline_width,
            &mut header.fillet_radius,
            &mut header.chamfer_distance_a,
            &mut header.chamfer_distance_b,
            &mut header.chamfer_length,
        ] {
            *length *= factor;
        }
        if header.point_display_size > 0.0 {
            header.point_display_size *= factor;
        }
        header.model_space_limits_min = header.model_space_limits_min * factor;
        header.model_space_limits_max = header.model_space_limits_max * factor;
        header.model_space_extents_min = header.model_space_extents_min * factor;
        header.model_space_extents_max = header.model_space_extents_max * factor;
        header.model_space_insertion_base = header.model_space_insertion_base * factor;

        // A dimension style holds its text height and arrow size in drawing
        // units and multiplies them by DIMSCALE, so moving that one factor
        // rescales the whole style. Zero means "take it from the viewport",
        // which is not a length and stays as it is.
        for style in self.tabs[i].scene.session.document.dim_styles.iter_mut() {
            if style.dimscale.abs() > 1e-12 {
                style.dimscale *= factor;
            }
            // The alternate unit is reached from the primary one, which
            // just changed: an inch drawing's ×25.4 to millimetres is ×1
            // once the drawing itself is in millimetres.
            if style.dimaltf.abs() > 1e-12 {
                style.dimaltf /= factor;
            }
        }

        self.tabs[i].scene.bump_geometry();
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line.push_output(
            crate::tf!(
                "DWGUNITS: {from_label} to {to_label} — {moved} object(s) scaled by {factor}, {reframed} viewport(s) reframed."
            )
            .as_ref(),
        );
        Task::none()
    }

    /// Open the translator, optionally with a standard already loaded.
    pub(in crate::app) fn open_layer_translator(
        &mut self,
        preload: Option<std::path::PathBuf>,
    ) -> Task<Message> {
        self.layer_manager.layer_translator.get_or_insert_with(Default::default);
        self.active_modal = Some(crate::app::ModalKind::LayerTranslator);
        match preload {
            Some(path) => Task::done(Message::LayerTranslator(LayerTranslatorMsg::Loaded(path))),
            None => Task::none(),
        }
    }

    /// Read or write the mapping list as plain `from -> to` lines.
    ///
    /// A drawing standards file is where AutoCAD keeps these, but writing them
    /// there would mean inventing a place inside the DWG for something no other
    /// application reads back. A small text file beside the drawing carries the
    /// same information without touching the drawing's own structure.
    pub(in crate::app) fn layer_translator_mappings_file(
        &mut self,
        path: &std::path::Path,
        save: bool,
    ) -> Task<Message> {
        use super::layer_file_reads::{LayerFileJob, LayerFiles};
        if save {
            let Some(state) = self.layer_manager.layer_translator.as_ref() else {
                return Task::none();
            };
            match crate::modules::draw::layers::laytrans::save_mappings(path, &state.mappings) {
                Ok(()) => self.command_line.push_output(
                    crate::tf!("LAYTRANS: saved {n} mapping(s).", n = state.mappings.len())
                        .as_ref(),
                ),
                Err(why) => self
                    .command_line
                    .push_error(crate::tf!("LAYTRANS: could not save — {why}.").as_ref()),
            }
            return Task::none();
        }
        let files = LayerFiles {
            mappings: Some(path.to_path_buf()),
            ..LayerFiles::default()
        };
        self.read_layer_files(self.active_tab, LayerFileJob::WindowMappings, files)
    }

    /// The Layer Translator window's mapping list when it is read.
    pub(in crate::app) fn take_layer_translator_mappings(
        &mut self,
        parsed: Result<Vec<crate::modules::draw::layers::laytrans::Mapping>, String>,
    ) {
        let parsed = match parsed {
            Ok(parsed) => parsed,
            Err(why) => {
                self.command_line
                    .push_error(crate::tf!("LAYTRANS: could not read — {why}.").as_ref());
                return;
            }
        };
        let count = parsed.len();
        if let Some(state) = self.layer_manager.layer_translator.as_mut() {
            state.mappings = parsed;
        }
        self.command_line
            .push_output(crate::tf!("LAYTRANS: loaded {count} mapping(s).").as_ref());
    }

    /// Write what the last translation did beside the drawing.
    pub(in crate::app) fn write_layer_translation_log(&mut self, i: usize) {
        let Some(report) = self.layer_manager.last_layer_translation.as_ref() else {
            return;
        };
        let base = self.tabs[i]
            .current_path
            .clone()
            .unwrap_or_else(|| std::path::PathBuf::from(&self.tabs[i].tab_title));
        let path = base.with_extension("laytrans.log");
        match std::fs::write(&path, report.to_log()) {
            Ok(()) => self
                .command_line
                .push_output(crate::tf!("LAYTRANS: log written to {}.", path.display()).as_ref()),
            Err(why) => self
                .command_line
                .push_error(crate::tf!("LAYTRANS: could not write log — {why}.").as_ref()),
        }
    }

    /// Apply a translation's result: mark the drawing, refresh the panel and
    /// say what moved. Shared by the command and the dialog so both report the
    /// same way.
    pub(in crate::app) fn finish_layer_translation(
        &mut self,
        i: usize,
        report: crate::modules::draw::layers::laytrans::Report,
    ) -> Task<Message> {
        let layers = report.translated.len();
        let objects = report.objects();
        self.tabs[i].dirty = true;
        self.refresh_layer_panel();
        self.refresh_properties();
        for (layer, reason) in &report.skipped {
            self.command_line
                .push_info(crate::tf!("LAYTRANS: skipped \"{layer}\" — {reason}.").as_ref());
        }
        self.command_line.push_output(
            crate::tf!("LAYTRANS: translated {layers} layer(s), {objects} object(s).").as_ref(),
        );
        self.layer_manager.last_layer_translation = Some(report);
        Task::none()
    }
}

impl OpenCADStudio {
    fn record_layiso_history(
        &mut self,
        i: usize,
        history_len: usize,
        before: Option<crate::app::tab_document::LayisoState>,
        after: Option<crate::app::tab_document::LayisoState>,
    ) {
        if self.tabs[i].history.undo_stack.len() == history_len {
            return;
        }
        if let Some(mut entry) = self.tabs[i].history.last_undo_mut() {
            if let crate::app::tab_document::HistorySnapshot::Delta(delta) = &mut *entry {
                delta.layiso_state = Some((before, after));
            }
        }
    }

    fn set_selected_layer_lock(&mut self, i: usize, locked: bool) {
        let label = if locked { "LAYLCK" } else { "LAYULK" };
        let scene = &self.tabs[i].scene;
        let selected = scene.selected_entities();
        if selected.is_empty() {
            let command = crate::modules::draw::select::SelectObjectsCommand::new(label);
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
            return;
        }
        let names: rustc_hash::FxHashSet<_> = selected.into_iter()
            .filter_map(|(_, entity)| {
                scene.session.document.layers.get(&entity.common().layer)
                    .filter(|layer| layer.is_locked() != locked)
                    .map(|layer| layer.name.clone())
            })
            .collect();
        let names: Vec<_> = names.into_iter().collect();
        if !names.is_empty() {
            let undo = self.begin_layer_undo(i, label, &names);
            for name in &names {
                if let Some(layer) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                    if locked {
                        layer.lock();
                    } else {
                        layer.unlock();
                    }
                }
            }
            self.tabs[i].scene.invalidate_layer_locking(&names);
            self.tabs[i].dirty = true;
            self.commit_layer_undo(i, undo);
            self.refresh_layer_flags(&names);
            self.queue_properties_refresh(i);
        }
        let message = if locked {
            crate::t!("Layer(s) locked.")
        } else {
            crate::t!("Layer(s) unlocked.")
        };
        self.command_line.push_info(message.as_ref());
    }

    fn start_layiso(&mut self, i: usize) {
        let selected_layers: rustc_hash::FxHashSet<String> = self.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(_, entity)| entity.common().layer.clone())
            .collect();

        if selected_layers.is_empty() {
            use crate::modules::draw::select::SelectObjectsCommand;
            let command = SelectObjectsCommand::with_settings(
                "LAYISO",
                "LAYISO",
                "Select objects or [Settings]:",
                || crate::command::CmdResult::Dispatch("LAYISO SETTINGS".to_string()),
            );
            self.command_line.push_info(&command.prompt());
            self.command_line.set_step_options(command.options());
            self.tabs[i].active_cmd = Some(Box::new(command));
            return;
        }

        self.apply_layiso(i, selected_layers);
    }

    pub(in crate::app) fn apply_layiso(&mut self, i: usize, selected_layers: rustc_hash::FxHashSet<String>) {
        let mode = self.tabs[i].layiso_mode;
        let layiso_history_before = self.tabs[i].layiso_state.clone();
        // The current layer is isolated like any other: when none of the
        // selected objects is on it, one of the isolated layers becomes
        // current and LAYUNISO gives the old one back.
        let current_layer = self.tabs[i].active_layer.clone();
        let previous_current = if selected_layers.contains(&current_layer) {
            None
        } else {
            selected_layers.iter().min().cloned().and_then(|layer| {
                self.set_current_layer_name(i, &layer).ok().map(|()| current_layer.clone())
            })
        };
        let before: Vec<_> = self.tabs[i].scene.session.document.layers.iter()
            .filter(|layer| {
                !selected_layers.contains(&layer.name)
                    && match mode {
                        crate::app::tab_document::LayisoMode::Off => !layer.is_off(),
                        crate::app::tab_document::LayisoMode::LockAndFade => !layer.is_locked(),
                    }
            })
            .cloned()
            .collect();
        let names: Vec<_> = before.iter().map(|layer| layer.name.clone()).collect();

        let undo = self.begin_layer_undo(i, "LAYISO", &names);
        for name in &names {
            if let Some(layer) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                match mode {
                    crate::app::tab_document::LayisoMode::Off => layer.turn_off(),
                    // A locked layer already draws faded; its saved
                    // transparency is left alone.
                    crate::app::tab_document::LayisoMode::LockAndFade => layer.lock(),
                }
            }
        }

        let layers = &self.tabs[i].scene.session.document.layers;
        let snapshots = before.into_iter().filter_map(|before| {
            let name = before.name.clone();
            layers.get(&name).cloned().map(|after| crate::app::tab_document::LayisoLayerSnapshot {
                name, before, after,
            })
        }).collect();
        let layiso_history_after = Some(crate::app::tab_document::LayisoState {
            mode,
            layers: snapshots,
            previous_current,
        });
        self.tabs[i].layiso_state = layiso_history_after.clone();

        if !names.is_empty() {
            let scene = &mut self.tabs[i].scene;
            match mode {
                crate::app::tab_document::LayisoMode::Off => {
                    scene.invalidate_layer_visibility(&names);
                }
                crate::app::tab_document::LayisoMode::LockAndFade => {
                    scene.invalidate_layer_locking(&names);
                }
            }
            self.tabs[i].dirty = true;
        }
        let history_len = self.tabs[i].history.undo_stack.len();
        self.commit_layer_undo(i, undo);
        self.record_layiso_history(i, history_len, layiso_history_before, layiso_history_after);
        self.refresh_layer_flags(&names);
        self.command_line
            .push_info(crate::tf!("LAYISO: isolated {} layer(s).", selected_layers.len()).as_ref());
    }

    /// Set linetype, lineweight or transparency in viewport column `vp`.
    pub(in crate::app) fn set_layer_viewport_style(&mut self, layer: &str, vp: usize, style: LayerVpStyle) {
        use document::objects::{KnownXRecordKind as Kind, XRecordValue as Value};
        let i = self.active_tab;
        let Some(viewport) = self.tabs[i].layers.vp_cols.get(vp).map(|c| c.handle) else {
            return;
        };
        let doc = &self.tabs[i].scene.session.document;
        let (kind, value, label) = match style {
            LayerVpStyle::Linetype(name) => {
                let Some(lt) = doc.line_types.iter().find(|l| l.name.eq_ignore_ascii_case(&name)) else {
                    return;
                };
                (Kind::LayerViewportLinetypeOverride, Value::Handle(lt.handle), "VP Linetype")
            }
            LayerVpStyle::Lineweight(lw) => (Kind::LayerViewportLineweightOverride, Value::Int32(lw.value() as i32), "VP Lineweight"),
            LayerVpStyle::Transparency(percent) => {
                // The opacity byte under the "by alpha" method, as the format packs it.
                let alpha = document::types::Transparency::from_percent(f64::from(percent.clamp(0, 90)) / 100.0).alpha();
                (Kind::LayerViewportAlphaOverride, Value::Int32((0x0200_0000u32 | (255 - alpha) as u32) as i32), "VP Transparency")
            }
        };
        self.apply_layer_viewport_override(i, layer, viewport, (kind, value, label));
    }

    /// Give `layer` its own `color` in the layout viewport `viewport`.
    pub(in crate::app) fn set_layer_viewport_color(
        &mut self,
        i: usize,
        layer: &str,
        viewport: document::Handle,
        color: document::types::Color,
    ) {
        use document::objects::{KnownXRecordKind as Kind, XRecordValue as Value};
        let Some(packed) = crate::scene::view::render::pack_layer_override_color(&color) else {
            return;
        };
        self.apply_layer_viewport_override(
            i,
            layer,
            viewport,
            (
                Kind::LayerViewportColorOverride,
                Value::Int32(packed),
                "VP Color",
            ),
        );
    }

    /// A viewport edit has one history entry and one panel refresh, even
    /// when the clicked row belongs to a selection of many layers.
    fn apply_layer_viewport_override(
        &mut self,
        i: usize,
        layer: &str,
        viewport: document::Handle,
        (kind, value, label): (
            document::objects::KnownXRecordKind,
            document::objects::XRecordValue,
            &str,
        ),
    ) {
        let Some(idx) = self.layer_panel_index(i, layer) else {
            return;
        };
        let targets = self.layer_row_action_handles(i, idx);
        if targets.is_empty() {
            return;
        }
        self.push_undo_snapshot(i, label.to_string());
        let scene = &mut self.tabs[i].scene;
        for target in targets {
            scene.session.document.set_layer_viewport_override(
                target,
                kind,
                viewport,
                value.clone(),
            );
        }
        scene.bump_geometry();
        self.tabs[i].dirty = true;
        let doc_layers = self.tabs[i].scene.session.document.layers.clone();
        let vp_info = self.tabs[i].scene.viewport_list();
        self.tabs[i]
            .layers
            .sync_with_viewports(&doc_layers, vp_info);
        self.refresh_view_template_rows();
    }

    /// Restore the saved layer state `name`, returning how many layers it
    /// touched. Inside a layout viewport the state applies to that viewport
    /// alone: its frozen layers become the viewport's freezes, and colour,
    /// linetype, lineweight and transparency become viewport overrides where
    /// they differ from the layer. Layers the state turns off are frozen in
    /// the viewport; lock and plot have no per-viewport form and apply to the
    /// drawing.
    pub(in crate::app) fn restore_layer_state_here(&mut self, i: usize, name: &str) -> usize {
        self.restore_layer_state_filtered(i, name, None)
    }

    /// Restore a named layer state, optionally limited to a property mask
    /// (`None` uses the properties the state itself captured). Inside a paper
    /// viewport the same properties become viewport overrides, so a state can
    /// drive one sheet without touching the others.
    pub(in crate::app) fn restore_layer_state_filtered(
        &mut self,
        i: usize,
        name: &str,
        only: Option<document::layer_state::LayerStateMask>,
    ) -> usize {
        use document::layer_state::LayerStateMask as Mask;
        use document::objects::{KnownXRecordKind as Kind, XRecordValue as Value};
        use document::EntityType;
        let scene = &mut self.tabs[i].scene;
        // The active viewport, or else the viewports selected on the sheet:
        // a state picked with a viewport selected drives that viewport (#3673).
        let viewports: Vec<document::Handle> = if scene.session.current_layout == "Model" {
            Vec::new()
        } else if let Some(active) = scene.session.active_viewport.filter(|handle| {
            matches!(
                scene.session.document.get_entity(*handle),
                Some(EntityType::Viewport(_))
            )
        }) {
            vec![active]
        } else {
            scene
                .selected_entities()
                .into_iter()
                .filter(|(_, entity)| matches!(entity, EntityType::Viewport(_)))
                .map(|(handle, _)| handle)
                .collect()
        };
        let document = &mut scene.session.document;
        if viewports.is_empty() {
            let Some(mask) = only else {
                return document.restore_layer_state(name).unwrap_or(0);
            };
            let Some(state) = document.layer_state(name) else {
                return 0;
            };
            let mut restored = 0;
            for saved in &state.layers {
                let layer_name = if !saved.layer_handle.is_null() {
                    document
                        .layers
                        .iter()
                        .find(|layer| layer.handle == saved.layer_handle)
                        .map(|layer| layer.name.clone())
                } else {
                    None
                }
                .unwrap_or_else(|| saved.layer_name.clone());
                let Some(layer) = document.layers.get_mut(&layer_name) else {
                    continue;
                };
                if mask.contains(Mask::ON) {
                    layer.flags.off = saved.off;
                }
                if mask.contains(Mask::FROZEN) {
                    layer.flags.frozen = saved.frozen;
                }
                if mask.contains(Mask::LOCKED) {
                    layer.flags.locked = saved.locked;
                }
                if mask.contains(Mask::PLOT) {
                    layer.is_plottable = saved.plottable;
                }
                if mask.contains(Mask::NEW_VIEWPORT) {
                    layer.flags.frozen_in_new_viewport = saved.new_viewport_frozen;
                }
                if mask.contains(Mask::COLOR) {
                    layer.color = saved.color;
                    layer.color_name.clone_from(&saved.color_name);
                    layer.book_name.clone_from(&saved.book_name);
                }
                if mask.contains(Mask::LINE_TYPE) && !saved.line_type.is_empty() {
                    layer.line_type.clone_from(&saved.line_type);
                }
                if mask.contains(Mask::LINE_WEIGHT) {
                    layer.line_weight = saved.line_weight;
                }
                if mask.contains(Mask::PLOT_STYLE) {
                    layer.plot_style.clone_from(&saved.plot_style);
                }
                if mask.contains(Mask::TRANSPARENCY) {
                    if let Some(transparency) = saved.transparency {
                        layer.transparency = transparency;
                    }
                }
                restored += 1;
            }
            if mask.contains(Mask::CURRENT_VIEWPORT) {
                if let Some((handle, name)) = document
                    .layers
                    .get(&state.current_layer)
                    .map(|layer| (layer.handle, layer.name.clone()))
                {
                    document.header.current_layer_handle = handle;
                    document.header.current_layer_name = name;
                }
            }
            return restored;
        }
        let Some(state) = document.layer_state(name) else {
            return 0;
        };
        let mask = only.unwrap_or(state.mask);
        let mut restored = 0;
        for &viewport in &viewports {
            restored = 0;
            let (mut freeze, mut thaw) = (Vec::new(), Vec::new());
            for saved in &state.layers {
                let found = document
                    .layers
                    .iter()
                    .find(|layer| {
                        !saved.layer_handle.is_null() && layer.handle == saved.layer_handle
                    })
                    .or_else(|| document.layers.get(&saved.layer_name))
                    .map(|layer| layer.name.clone());
                let Some(layer_name) = found else {
                    continue;
                };
                let line_type_handle = document
                    .line_types
                    .iter()
                    .find(|line_type| line_type.name.eq_ignore_ascii_case(&saved.line_type))
                    .map(|line_type| line_type.handle);
                let Some(layer) = document.layers.get_mut(&layer_name) else {
                    continue;
                };
                restored += 1;
                if mask.contains(Mask::LOCKED) {
                    layer.flags.locked = saved.locked;
                }
                if mask.contains(Mask::PLOT) {
                    layer.is_plottable = saved.plottable;
                }
                if mask.contains(Mask::NEW_VIEWPORT) {
                    layer.flags.frozen_in_new_viewport = saved.new_viewport_frozen;
                }
                let layer = layer.clone();
                // On / off has no per-viewport form; a layer the state turns off
                // is frozen in this viewport instead, so other viewports keep
                // their own visibility.
                let (by_freeze, by_off) = (mask.contains(Mask::FROZEN), mask.contains(Mask::ON));
                if by_freeze || by_off {
                    let hidden = (by_freeze && saved.frozen) || (by_off && saved.off);
                    if hidden { &mut freeze } else { &mut thaw }.push(layer.handle);
                }
                // (kind, saved value, whether it differs from the layer's own)
                let mut overrides: Vec<(Kind, Option<Value>, bool)> = Vec::new();
                if mask.contains(Mask::COLOR) {
                    let packed =
                        crate::scene::view::render::pack_layer_override_color(&saved.color);
                    overrides.push((
                        Kind::LayerViewportColorOverride,
                        packed.map(Value::Int32),
                        saved.color != layer.color,
                    ));
                }
                if mask.contains(Mask::LINE_TYPE) {
                    overrides.push((
                        Kind::LayerViewportLinetypeOverride,
                        line_type_handle.map(Value::Handle),
                        !saved.line_type.eq_ignore_ascii_case(&layer.line_type),
                    ));
                }
                if mask.contains(Mask::LINE_WEIGHT) {
                    overrides.push((
                        Kind::LayerViewportLineweightOverride,
                        Some(Value::Int32(saved.line_weight.value() as i32)),
                        saved.line_weight != layer.line_weight,
                    ));
                }
                if let (true, Some(transparency)) =
                    (mask.contains(Mask::TRANSPARENCY), saved.transparency)
                {
                    // The opacity byte under the "by alpha" method, as the format packs it.
                    let packed = 0x0200_0000u32 | (255 - transparency.alpha()) as u32;
                    overrides.push((
                        Kind::LayerViewportAlphaOverride,
                        Some(Value::Int32(packed as i32)),
                        transparency != layer.transparency,
                    ));
                }
                // An override is written where the state differs from the layer,
                // and where one already exists for this viewport, so it cannot
                // keep an older value.
                let overrides: Vec<(Kind, Value)> = overrides
                    .into_iter()
                    .filter_map(|(kind, value, differs)| {
                        let existing = document
                            .layer_viewport_overrides(layer.handle, kind)
                            .iter()
                            .any(|(handle, _)| *handle == viewport);
                        value
                            .filter(|_| differs || existing)
                            .map(|value| (kind, value))
                    })
                    .collect();
                for (kind, value) in overrides {
                    document.set_layer_viewport_override(layer.handle, kind, viewport, value);
                }
            }
            if let Some(EntityType::Viewport(vp)) = document.get_entity_mut(viewport) {
                vp.frozen_layers.retain(|handle| !thaw.contains(handle));
                for handle in freeze {
                    if !vp.frozen_layers.contains(&handle) {
                        vp.frozen_layers.push(handle);
                    }
                }
            }
        }
        scene.bump_geometry();
        let doc_layers = self.tabs[i].scene.session.document.layers.clone();
        let vp_info = self.tabs[i].scene.viewport_list();
        self.tabs[i]
            .layers
            .sync_with_viewports(&doc_layers, vp_info);
        self.refresh_view_template_rows();
        restored
    }
}

/// Parse the optional property filter of `-LAYERSTATE RESTORE <name> <filter>`.
/// `None` means "every property the state captured".
fn parse_layer_state_filter(
    text: &str,
) -> Result<Option<document::layer_state::LayerStateMask>, String> {
    use document::layer_state::LayerStateMask as Mask;
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let mut mask = Mask::NONE;
    for token in text.split(|c: char| c == ',' || c.is_whitespace()) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let bit = match token.to_ascii_uppercase().as_str() {
            "ALL" => return Ok(None),
            "ON" | "OFF" => Mask::ON,
            "FROZEN" | "FREEZE" => Mask::FROZEN,
            "LOCKED" | "LOCK" => Mask::LOCKED,
            "PLOT" | "PLOTTABLE" => Mask::PLOT,
            "NEWVIEWPORT" | "NEWVP" => Mask::NEW_VIEWPORT,
            "COLOR" | "COLOUR" => Mask::COLOR,
            "LINETYPE" | "LTYPE" => Mask::LINE_TYPE,
            "LINEWEIGHT" | "LWEIGHT" => Mask::LINE_WEIGHT,
            "PLOTSTYLE" => Mask::PLOT_STYLE,
            "TRANSPARENCY" | "ALPHA" => Mask::TRANSPARENCY,
            "CURRENT" | "CURRENTLAYER" => Mask::CURRENT_VIEWPORT,
            other => {
                return Err(crate::tf!(
                    "LAYERSTATE: unknown restore property '{other}' (use ON, FROZEN, LOCKED, COLOR, LINETYPE, LINEWEIGHT, PLOT, PLOTSTYLE, TRANSPARENCY or ALL)."
                )
                .to_string())
            }
        };
        mask |= bit;
    }
    Ok(if mask == Mask::NONE { None } else { Some(mask) })
}

fn las_text(value: &str) -> String {
    value.replace(['\t', '\n', '\r'], " ")
}

fn las_color(color: document::types::Color) -> String {
    use document::types::Color;
    match color {
        Color::ByLayer => "bylayer".to_string(),
        Color::ByBlock => "byblock".to_string(),
        Color::None => "none".to_string(),
        Color::Index(index) => format!("index:{index}"),
        Color::Rgb { r, g, b } => format!("rgb:{r},{g},{b}"),
    }
}

fn las_parse_color(text: &str) -> document::types::Color {
    use document::types::Color;
    if let Some(rest) = text.strip_prefix("index:") {
        return rest
            .parse::<u8>()
            .map(Color::Index)
            .unwrap_or(Color::Index(7));
    }
    if let Some(rest) = text.strip_prefix("rgb:") {
        let parts: Vec<&str> = rest.split(',').collect();
        if parts.len() == 3 {
            if let (Ok(r), Ok(g), Ok(b)) = (
                parts[0].parse::<u8>(),
                parts[1].parse::<u8>(),
                parts[2].parse::<u8>(),
            ) {
                return Color::Rgb { r, g, b };
            }
        }
    }
    match text {
        "bylayer" => Color::ByLayer,
        "byblock" => Color::ByBlock,
        "none" => Color::None,
        _ => Color::Index(7),
    }
}

fn las_alpha(transparency: Option<document::types::Transparency>) -> String {
    use document::types::Transparency;
    match transparency {
        Some(Transparency::ByLayer) => "bylayer".to_string(),
        Some(Transparency::ByBlock) => "byblock".to_string(),
        Some(Transparency::Explicit(alpha)) => format!("explicit:{alpha}"),
        None => "byblock".to_string(),
    }
}

fn las_parse_alpha(text: &str) -> Option<document::types::Transparency> {
    use document::types::Transparency;
    if let Some(rest) = text.strip_prefix("explicit:") {
        return rest.parse::<u8>().ok().map(Transparency::Explicit);
    }
    match text {
        "bylayer" => Some(Transparency::ByLayer),
        "byblock" => Some(Transparency::ByBlock),
        _ => None,
    }
}

/// Write a layer state as the line-oriented `.las` interchange text. Every
/// property the state captured round-trips, including the current layer.
fn layer_state_to_las(state: &document::layer_state::LayerState) -> String {
    let mut out = String::from("OCSLAS\t1\n");
    out.push_str(&format!("NAME\t{}\n", las_text(&state.name)));
    out.push_str(&format!("DESC\t{}\n", las_text(&state.description)));
    out.push_str(&format!("MASK\t{}\n", state.mask.bits()));
    out.push_str(&format!("CURRENT\t{}\n", las_text(&state.current_layer)));
    for layer in &state.layers {
        out.push_str(&format!(
            "LAYER\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            las_text(&layer.layer_name),
            u8::from(layer.off),
            u8::from(layer.frozen),
            u8::from(layer.locked),
            u8::from(layer.plottable),
            u8::from(layer.new_viewport_frozen),
            las_color(layer.color),
            las_text(&layer.line_type),
            layer.line_weight.value(),
            las_text(&layer.plot_style),
            las_alpha(layer.transparency),
        ));
    }
    out.push_str("END\n");
    out
}

pub(super) fn layer_state_from_las(
    text: &str,
) -> Result<document::layer_state::LayerState, String> {
    use document::layer_state::{LayerState, LayerStateLayer, LayerStateMask};
    let mut state = LayerState {
        name: String::new(),
        description: String::new(),
        mask: LayerStateMask::SUPPORTED,
        hidden: false,
        current_layer: "0".to_string(),
        layers: Vec::new(),
    };
    for line in text.lines() {
        let mut fields = line.split('\t');
        match fields.next().unwrap_or("") {
            "NAME" => state.name = fields.next().unwrap_or("").to_string(),
            "DESC" => state.description = fields.next().unwrap_or("").to_string(),
            "MASK" => {
                if let Some(bits) = fields.next().and_then(|value| value.parse::<u32>().ok()) {
                    state.mask = LayerStateMask::from_bits(bits);
                }
            }
            "CURRENT" => {
                state.current_layer = fields.next().unwrap_or("0").to_string();
            }
            "LAYER" => {
                let values: Vec<&str> = fields.collect();
                if values.len() < 10 {
                    continue;
                }
                state.layers.push(LayerStateLayer {
                    layer_handle: document::types::Handle::NULL,
                    layer_name: values[0].to_string(),
                    off: values[1] == "1",
                    frozen: values[2] == "1",
                    locked: values[3] == "1",
                    plottable: values[4] == "1",
                    new_viewport_frozen: values[5] == "1",
                    color: las_parse_color(values[6]),
                    color_name: None,
                    book_name: None,
                    line_type: values[7].to_string(),
                    line_weight: values[8]
                        .parse::<i16>()
                        .map(document::types::LineWeight::from_value)
                        .unwrap_or_default(),
                    plot_style: values[9].to_string(),
                    transparency: values.get(10).and_then(|value| las_parse_alpha(value)),
                });
            }
            _ => {}
        }
    }
    if state.name.is_empty() {
        return Err(crate::t!("LAYERSTATE: the file holds no named layer state.").to_string());
    }
    Ok(state)
}
impl OpenCADStudio {
    pub(in crate::app) fn handle_merge_layers(&mut self, sources: Vec<String>, target: String) {
        let i = self.active_tab;
        self.merge_layers(i, sources, target);
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.command_line.set_step_options(Vec::new());
        self.restore_pre_cmd_tangent();
    }

    pub(in crate::app) fn merge_layers(&mut self, i: usize, sources: Vec<String>, target: String) {
        // Validate the whole operation before the one snapshot or any mutation.
        if sources.is_empty()
            || !self.tabs[i].scene.session.document.layers.contains(&target)
            || sources.iter().any(|src| {
                src == "0"
                    || src == &target
                    || src.eq_ignore_ascii_case(&self.tabs[i].active_layer)
                    || !self.tabs[i].scene.session.document.layers.contains(src)
            })
        {
            return;
        }
        self.push_undo_snapshot(i, "LAYMRG");
        for src in sources {
            let moved = crate::modules::draw::layers::laytrans::merge_layer(
                &mut self.tabs[i].scene,
                &src,
                &target,
                false,
            );
            let dst = &target;
            self.command_line.push_output(
                crate::tf!("LAYMRG: merged \"{src}\" into \"{dst}\" ({moved} object(s)).").as_ref(),
            );
        }
        self.tabs[i].scene.invalidate_dependency_index();
        self.tabs[i]
            .scene
            .invalidate_layer_dependencies(std::slice::from_ref(&target));
        self.tabs[i].dirty = true;
        self.refresh_layer_panel();
    }
}

#[cfg(test)]
#[path = "laymrg_tests.rs"]
mod laymrg_tests;

use crate::command::CmdResult;
use crate::ui::window::layer_state_manager::LayerStateMsg;
use crate::ui::window::layer_translator::LayerTranslatorMsg;

/// DWGUNITS' second step: scale the objects to the new unit, or only
/// change the unit. Dispatches `DWGUNITS <unit> Yes|No`; Enter is Yes.
struct DrawingUnitsScaleCommand {
    unit: String,
}

impl DrawingUnitsScaleCommand {
    fn answer(&self, scale: bool) -> CmdResult {
        let answer = if scale { "Yes" } else { "No" };
        CmdResult::Dispatch(format!("DWGUNITS {} {answer}", self.unit))
    }
}

impl crate::command::CadCommand for DrawingUnitsScaleCommand {
    fn name(&self) -> &'static str {
        "DWGUNITS"
    }

    fn prompt(&self) -> String {
        crate::t!("DWGUNITS  Scale objects in the current drawing to the new unit? <Yes>:")
            .into_owned()
    }

    fn options(&self) -> Vec<crate::command::CmdOption> {
        vec![
            crate::command::CmdOption::new("Yes", "YES"),
            crate::command::CmdOption::new("No", "NO"),
        ]
    }

    fn wants_text_input(&self) -> bool {
        true
    }

    fn on_text_input(&mut self, text: &str) -> Option<CmdResult> {
        let t = text.trim().trim_start_matches('_').to_ascii_uppercase();
        match t.as_str() {
            "" => None,
            "Y" | "YES" => Some(self.answer(true)),
            "N" | "NO" => Some(self.answer(false)),
            _ => Some(CmdResult::NeedPoint),
        }
    }

    fn on_point(&mut self, _pt: glam::DVec3) -> CmdResult {
        CmdResult::NeedPoint
    }

    fn on_enter(&mut self) -> CmdResult {
        self.answer(true)
    }
}

inventory::submit!(crate::command::CommandStart::new(&["LAYDEL"], || Box::new(
    crate::command::ValuePromptCommand::new("LAYDEL", "LAYDEL  layer to delete:")
)));

/// The follow-up to the pallet's *Select Objects* button: the pick
/// relaunches this name once the objects are in hand.
fn start_laywalk_select(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.walk_picked_objects();
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["LAYWALK_SELECT"],
    start_laywalk_select
));

/// ISOLATEOBJECTS — hide every object except the current selection
fn start_isolateobjects(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.selection_set.selected.is_empty() {
        app.command_line.push_error(
            crate::t!("ISOLATEOBJECTS: select the objects to isolate first.").as_ref(),
        );
    } else {
        let n = app.tabs[i].scene.session.selection_set.selected.len();
        let before = app.tabs[i].scene.session.visibility.object_isolation.clone();
        let selected_before = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        app.tabs[i].scene.isolate_selected();
        app.push_object_visibility_history(
            i,
            "ISOLATEOBJECTS",
            before,
            selected_before,
        );
        app.command_line.push_info(
            crate::tf!("Isolated {n} object(s). UNISOLATEOBJECTS to restore.").as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ISOLATEOBJECTS"],
    start_isolateobjects
));

/// HIDEOBJECTS — hide the current selection
fn start_hideobjects(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.session.selection_set.selected.is_empty() {
        app.command_line.push_error(
            crate::t!("HIDEOBJECTS: select the objects to hide first.").as_ref(),
        );
    } else {
        let n = app.tabs[i].scene.session.selection_set.selected.len();
        let before = app.tabs[i].scene.session.visibility.object_isolation.clone();
        let selected_before = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        app.tabs[i].scene.hide_selected();
        app.push_object_visibility_history(i, "HIDEOBJECTS", before, selected_before);
        app.refresh_properties();
        app.command_line.push_info(
            crate::tf!("Hid {n} object(s). UNISOLATEOBJECTS to restore.").as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["HIDEOBJECTS"],
    start_hideobjects
));

/// UNISOLATEOBJECTS — bring back everything hidden by Isolate / Hide,
/// including objects the drawing was saved with as invisible (e.g.
/// hidden by another CAD program's HIDEOBJECTS).
fn start_unisolateobjects(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let session = app.tabs[i].scene.session.is_isolation_active();
    if session {
        let before = app.tabs[i].scene.session.visibility.object_isolation.clone();
        let selected_before = app.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        app.tabs[i].scene.end_isolation();
        app.push_object_visibility_history(
            i,
            "UNISOLATEOBJECTS",
            before,
            selected_before,
        );
    }
    let dirty_before = app.tabs[i].dirty;
    let originals = app.tabs[i].scene.show_persisted_hidden_objects();
    let shown = !originals.is_empty();
    if shown {
        app.push_entity_group_history(
            i,
            "UNISOLATEOBJECTS",
            originals,
            Vec::new(),
            dirty_before,
        );
        app.tabs[i].dirty = true;
    }
    if session || shown {
        app.command_line
            .push_info(crate::t!("Isolation ended — all objects shown.").as_ref());
    } else {
        app.command_line
            .push_info(crate::t!("No hidden objects.").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["UNISOLATEOBJECTS"],
    start_unisolateobjects
));

/// Named group editing: rename a group, or add/remove members
/// without dissolving it. `GROUP` on its own still creates one.
fn start_group_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.strip_prefix("GROUP").unwrap_or("").trim();
    let parts: Vec<&str> = rest.split_whitespace().collect();
    let sub = parts
        .first()
        .map(|p| p.to_ascii_uppercase())
        .unwrap_or_default();
    match sub.as_str() {
        "LIST" | "?" => {
            let mut rows: Vec<String> = app.tabs[i]
                .scene
                .session.groups()
                .map(|group| {
                    format!("{} ({} object(s))", group.name, group.entities.len())
                })
                .collect();
            rows.sort();
            if rows.is_empty() {
                app.command_line
                    .push_info(crate::t!("GROUP: no groups in this drawing.").as_ref());
            } else {
                app.command_line.push_output(
                    &format!("{}\n  {}", crate::t!("Groups:"), rows.join("\n  ")),
                );
            }
        }
        "RENAME" | "NAME" => {
            let old = parts.get(1).copied().unwrap_or("");
            let new = parts.get(2).copied().unwrap_or("");
            if old.is_empty() || new.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: GROUP RENAME <old name> <new name>").as_ref(),
                );
            } else if !app.tabs[i]
                .scene
                .session.groups()
                .any(|group| group.name.eq_ignore_ascii_case(old))
            {
                app.command_line
                    .push_error(crate::tf!("GROUP: no group named '{old}'.").as_ref());
            } else if app.tabs[i]
                .scene
                .session.groups()
                .any(|group| group.name.eq_ignore_ascii_case(new))
            {
                app.command_line.push_error(
                    crate::tf!("GROUP: a group named '{new}' already exists.").as_ref(),
                );
            } else {
                let undo = app.begin_group_undo(i, "GROUP RENAME");
                let renamed = app.tabs[i].scene.session.rename_group_named(old, new);
                app.tabs[i].dirty = true;
                app.commit_group_undo(i, undo);
                if renamed {
                    app.command_line.push_output(
                        crate::tf!("GROUP: renamed '{old}' to '{new}'.").as_ref(),
                    );
                }
            }
        }
        "ADD" | "REMOVE" => {
            let adding = sub == "ADD";
            let name = parts.get(1).copied().unwrap_or("");
            if name.is_empty() {
                app.command_line.push_error(
                    crate::tf!(
                        "Usage: GROUP {} <group name> [handle ...]",
                        if adding { "ADD" } else { "REMOVE" }
                    )
                    .as_ref(),
                );
            } else if !app.tabs[i]
                .scene
                .session.groups()
                .any(|group| group.name.eq_ignore_ascii_case(name))
            {
                app.command_line
                    .push_error(crate::tf!("GROUP: no group named '{name}'.").as_ref());
            } else {
                let mut handles: Vec<document::Handle> = parts
                    .get(2..)
                    .unwrap_or(&[])
                    .iter()
                    .filter_map(|token| {
                        u64::from_str_radix(token.trim_start_matches(['_', '.']), 16)
                            .ok()
                            .map(document::Handle::new)
                    })
                    .collect();
                if handles.is_empty() {
                    handles = app.tabs[i]
                        .scene
                        .selected_entities()
                        .into_iter()
                        .map(|(handle, _)| handle)
                        .collect();
                }
                let members = app.tabs[i]
                    .scene
                    .session.groups()
                    .find(|group| group.name.eq_ignore_ascii_case(name))
                    .map(|group| group.entities.clone())
                    .unwrap_or_default();
                handles.retain(|handle| {
                    adding != members.contains(handle)
                        && app.tabs[i].scene.session.document.get_entity(*handle).is_some()
                });
                if handles.is_empty() {
                    app.command_line.push_info(
                        crate::tf!(
                            "GROUP: nothing to {}.",
                            if adding { "add" } else { "remove" }
                        )
                        .as_ref(),
                    );
                } else {
                    let undo = app.begin_group_undo(
                        i,
                        if adding { "GROUP ADD" } else { "GROUP REMOVE" },
                    );
                    let mut changed = 0usize;
                    for handle in handles {
                        let ok = if adding {
                            app.tabs[i].scene.add_entity_to_group_named(name, handle)
                        } else {
                            app.tabs[i]
                                .scene
                                .remove_entity_from_group_named(name, handle)
                        };
                        if ok {
                            changed += 1;
                        }
                    }
                    app.tabs[i].dirty = true;
                    app.commit_group_undo(i, undo);
                    app.command_line.push_output(
                        crate::tf!(
                            "GROUP: {} {} object(s) {} '{name}'.",
                            if adding { "added" } else { "removed" },
                            changed,
                            if adding { "to" } else { "from" }
                        )
                        .as_ref(),
                    );
                }
            }
        }
        _ => {
            app.command_line.push_error(
                crate::t!(
                    "Usage: GROUP [LIST | RENAME <old> <new> | ADD <name> [handle ...] | REMOVE <name> [handle ...]]"
                )
                .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "GROUP ",
    start: start_group_args,
});

fn start_graphicattributelayer_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let name = cmd.trim_start_matches("GRAPHICATTRIBUTELAYER").trim();
    Some(app.create_graphic_attributes_layer(name))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "GRAPHICATTRIBUTELAYER ",
    start: start_graphicattributelayer_args,
});

/// `DWGUNITS <unit>` asks whether to scale the objects;
/// `DWGUNITS <unit> Yes|No` answers it.
fn start_dwgunits_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let args: Vec<&str> = cmd["DWGUNITS".len()..].split_whitespace().collect();
    match args.as_slice() {
        [unit] => app.ask_drawing_units_scale(unit),
        [unit, answer] => {
            let scale = !answer.to_ascii_uppercase().starts_with('N');
            return Some(app.convert_drawing_units(unit, scale));
        }
        _ => app.command_line.push_error(
            crate::t!("DWGUNITS: usage DWGUNITS <unit> [Yes|No].").as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DWGUNITS ",
    start: start_dwgunits_args,
});

fn start_laytrans_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let path = std::path::PathBuf::from(cmd.trim_start_matches("LAYTRANS").trim());
    Some(app.layer_translate_same(&path))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LAYTRANS ",
    start: start_laytrans_args,
});

fn start_laydel_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let name = cmd.trim_start_matches("LAYDEL").trim();
    if name.is_empty() {
        app.command_line
            .push_error(crate::t!("Usage: LAYDEL <layer name>").as_ref());
        return Some(Task::none());
    }
    let resolved = app.tabs[i]
        .scene
        .session.document
        .layers
        .names()
        .find(|k| k.eq_ignore_ascii_case(name))
        .map(|s| s.to_string());
    let Some(layer) = resolved else {
        app.command_line
            .push_error(crate::tf!("LAYDEL: no layer named \"{name}\".").as_ref());
        return Some(Task::none());
    };
    if layer == "0" {
        app.command_line
            .push_error(crate::t!("LAYDEL: layer \"0\" cannot be deleted.").as_ref());
        return Some(Task::none());
    }
    if layer.eq_ignore_ascii_case(&app.tabs[i].active_layer) {
        app.command_line.push_error(
            crate::t!("LAYDEL: cannot delete the current layer. Make another layer current first.").as_ref(),
        );
        return Some(Task::none());
    }
    let handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter(|e| e.common().layer == layer)
        .map(|e| e.common().handle)
        .collect();
    app.push_undo_snapshot(i, "LAYDEL");
    let n = handles.len();
    if !handles.is_empty() {
        app.tabs[i].scene.erase_entities(&handles);
    }
    app.tabs[i].scene.session.document.layers.remove(&layer);
    app.tabs[i].dirty = true;
    app.refresh_layer_panel();
    app.command_line.push_output(
        crate::tf!("LAYDEL: deleted layer \"{layer}\" and {n} object(s).").as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LAYDEL ",
    start: start_laydel_args,
});

fn start_laymrg_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.trim_start_matches("LAYMRG").trim();
    let parts: Vec<&str> = rest.split_whitespace().collect();
    if parts.len() != 2 {
        app.command_line.push_error(
            crate::t!("Usage: LAYMRG <source layer> <target layer>").as_ref(),
        );
        return Some(Task::none());
    }
    let keys: Vec<String> = app.tabs[i]
        .scene
        .session.document
        .layers
        .names()
        .map(|s| s.to_string())
        .collect();
    let src = keys
        .iter()
        .find(|k| k.eq_ignore_ascii_case(parts[0]))
        .cloned();
    let dst = keys
        .iter()
        .find(|k| k.eq_ignore_ascii_case(parts[1]))
        .cloned();
    let (Some(src), Some(dst)) = (src, dst) else {
        app.command_line.push_error(
            crate::t!("LAYMRG: source and target layers must both exist.").as_ref(),
        );
        return Some(Task::none());
    };
    if src == dst {
        app.command_line.push_error(
            crate::t!("LAYMRG: source and target are the same layer.").as_ref(),
        );
        return Some(Task::none());
    }
    if src == "0" {
        app.command_line.push_error(
            crate::t!("LAYMRG: layer \"0\" cannot be merged away.").as_ref(),
        );
        return Some(Task::none());
    }
    if src.eq_ignore_ascii_case(&app.tabs[i].active_layer) {
        app.command_line.push_error(
            crate::t!("LAYMRG: cannot merge the current layer. Make another layer current first.").as_ref(),
        );
        return Some(Task::none());
    }
    app.merge_layers(i, vec![src], dst);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "LAYMRG ",
    start: start_laymrg_args,
});

fn start_qlayer_apply_hex_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::layers::quick_layer::QuickLayerCommand;

    let encoded = cmd.trim_start_matches("QLAYER_APPLY_HEX").trim();

    let Some(requested) = QuickLayerCommand::decode_layer_name(encoded) else {
        app.command_line
            .push_error(crate::t!("QLAYER: invalid encoded layer name.").as_ref());
        return Some(Task::none());
    };

    let resolved = app.tabs[i]
        .scene
        .session.document
        .layers
        .names()
        .find(|name| name.eq_ignore_ascii_case(&requested))
        .map(|name| name.to_string());

    let Some(layer) = resolved else {
        app.command_line
            .push_error(crate::tf!("QLAYER: no layer named \"{requested}\".").as_ref());
        return Some(Task::none());
    };

    let handles: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, _)| handle)
        .collect();

    if handles.is_empty() {
        match app.set_current_layer_name(i, &layer) {
            Ok(()) => {
                app.command_line.push_info(
                    crate::tf!("QLAYER: current layer set to \"{layer}\".").as_ref(),
                );
            }
            Err(error) => {
                app.command_line.push_error(&error);
            }
        }
    } else {
        let count = handles.len();

        app.apply_property_op(i, "QLAYER", &handles, |app_name, handle| {
            if let Some(entity) = app_name.tabs[i].scene.session.document.get_entity_mut(handle) {
                crate::scene::view::dispatch::apply_common_prop(
                    entity, "layer", &layer,
                );
            }
        });

        app.ribbon.active_layer = layer.clone();

        app.command_line.push_info(
            crate::tf!("QLAYER: moved {count} object(s) to layer \"{layer}\".")
                .as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "QLAYER_APPLY_HEX ",
    start: start_qlayer_apply_hex_args,
});

/// ── Layer object commands ──────────────────────────────────────
fn start_layoff(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.prefs.layoff_instant {
        let cmd = crate::modules::draw::layers::layoff::LayoffInstantCommand::default();
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_info(&cmd.prompt());
        app.command_line.set_step_options(cmd.options());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
        return Some(Task::batch([
            app.command_interaction_index_task(),
            app.finish_dispatch(command_text),
        ]));
    }
    let selected = app.tabs[i].scene.selected_entities();
    if selected.is_empty() {
        // Gather a selection (picks and windows, as LAYFRZ does); Enter
        // comes back here with it. (#4273)
        let cmd = crate::modules::draw::select::SelectObjectsCommand::with_selection_keyword(
            "LAYOFF",
            "Select objects or [Mode]:",
            "Mode",
            // The bare M: a selection prompt reads an M that is no option
            // keyword of the step as Multiple.
            "M",
            || crate::command::CmdResult::Dispatch("LAYOFF MODE".to_string()),
        );
        app.command_line.push_info(&cmd.prompt());
        app.command_line.set_step_options(cmd.options());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
        return Some(app.command_interaction_index_task());
    } else {
        let table = &app.tabs[i].scene.session.document.layers;
        let layers: rustc_hash::FxHashSet<String> = selected
            .into_iter()
            .filter_map(|(_, entity)| table.get(&entity.common().layer))
            .filter(|layer| !layer.flags.off)
            .map(|layer| layer.name.clone())
            .collect();
        let current = app.tabs[i]
            .scene
            .session.document
            .header
            .current_layer_name
            .clone();
        let current_off = layers.iter().any(|name| name.eq_ignore_ascii_case(&current));
        let names: Vec<String> = layers.into_iter().collect();
        if names.is_empty() {
            return Some(Task::none());
        }
        let undo = app.begin_layer_undo(i, "LAYOFF", &names);
        for name in &names {
            if let Some(dl) = app.tabs[i].scene.session.document.layers.get_mut(name) {
                dl.turn_off();
            }
        }
        app.tabs[i].scene.invalidate_layer_visibility(&names);
        app.tabs[i].dirty = true;
        app.commit_layer_undo(i, undo);
        app.refresh_layer_flags(&names);
        app.command_line
            .push_info(crate::t!("Layer(s) turned off.").as_ref());
        if current_off {
            app.command_line.push_warning(
                crate::tf!("Layer \"{}\" is the CURRENT layer and is now turned off.", current).as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYOFF"],
    start_layoff
));

fn start_layoff_mode(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // The option listing is drawn as buttons, so the text left beside them
    // has to ask the question and name the current mode by itself.
    let (current, prompt) = if app.prefs.layoff_instant {
        (
            "INSTANT",
            "LAYOFF  Choose when layers turn off [Instant/Batch] <Instant>:",
        )
    } else {
        (
            "BATCH",
            "LAYOFF  Choose when layers turn off [Instant/Batch] <Batch>:",
        )
    };
    let command = crate::command::KeywordCommand::new(
        "LAYOFF MODE",
        prompt,
        vec![("Instant", "INSTANT", None), ("Batch", "BATCH", None)],
    ).with_default(current);
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYOFF MODE", "LAYOFF SETTINGS"],
    start_layoff_mode
));

fn start_layoff_instant(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.prefs.layoff_instant = true;
    app.persist_settings_if_changed();
    start_layoff(app, command_text, i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYOFF MODE INSTANT", "LAYOFF SETTINGS INSTANT", "LAYOFF INSTANT"],
    start_layoff_instant
));

fn start_layoff_batch(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.prefs.layoff_instant = false;
    app.persist_settings_if_changed();
    app.tabs[i].scene.session.deselect_all();
    start_layoff(app, command_text, i)
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYOFF MODE BATCH", "LAYOFF SETTINGS BATCH", "LAYOFF BATCH"],
    start_layoff_batch
));

fn start_layfrz(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("LAYFRZ");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        let layers: rustc_hash::FxHashSet<String> = app.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .map(|(_, e)| e.common().layer.clone())
            .collect();
        // Inside a layout viewport the pick freezes the layer in
        // that viewport only, the way VPLAYER Freeze does. (#3401)
        let scene = &app.tabs[i].scene;
        if scene.session.current_layout != "Model" {
            if let Some(vp) = scene.session.active_viewport {
                app.handle_vp_layer_update(vp, layers.into_iter().collect(), vec![]);
                app.tabs[i].scene.session.deselect_all();
                return Some(Task::none());
            }
        }
        let current = app.tabs[i]
            .scene
            .session.document
            .header
            .current_layer_name
            .clone();
        if layers.contains(&current) {
            app.command_line.push_error(
                crate::tf!(
                    "Cannot freeze layer \"{}\". It is the CURRENT layer.",
                    current
                )
                .as_ref(),
            );
        }
        let names: Vec<String> = layers
            .iter()
            .filter(|name| name.as_str() != "0" && name.as_str() != current)
            .filter(|name| {
                app.tabs[i].scene.session.document.layers.get(name)
                    .is_some_and(|record| !record.flags.frozen)
            })
            .cloned()
            .collect();
        if names.is_empty() {
            return Some(Task::none());
        }
        let undo = app.begin_layer_undo(i, "LAYFRZ", &names);
        for name in &names {
            if let Some(dl) = app.tabs[i].scene.session.document.layers.get_mut(name) {
                dl.freeze();
            }
        }
        app.tabs[i].scene.invalidate_layer_visibility(&names);
        app.tabs[i].dirty = true;
        app.commit_layer_undo(i, undo);
        app.refresh_layer_panel();
        app.command_line
            .push_info(crate::t!("Layer(s) frozen.").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYFRZ"],
    start_layfrz
));

/// DWGUNITS — change what one drawing unit measures, and convert the
/// model to match. The units pill only relabels, which is all the
/// label is for; this is the one place geometry moves. (#668)
fn start_dwgunits(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::KeywordCommand;
    use crate::modules::draw::units;
    // Buttons read as full names; the token behind each is the
    // abbreviation, since that is what gets typed. Unitless is left
    // off — there is nothing to convert to.
    let choices: Vec<(&str, &str, Option<&str>)> = units::all()
        .filter(|&(code, _)| code != 0)
        .map(|(code, label)| (label, units::short(code), None))
        .collect();
    let current = crate::t!(units::label(
        app.tabs[i].scene.session.document.header.insertion_units
    ));
    app.command_line
        .push_info(crate::tf!("DWGUNITS  current unit: {current}").as_ref());
    let c = KeywordCommand::new("DWGUNITS", "DWGUNITS  Convert drawing to:", choices);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DWGUNITS"],
    start_dwgunits
));

/// Interactive LAYMRG gathers source layers and confirms a target.
/// LAYMRG <source> <target> keeps the immediate form for scripts.
fn start_laymrg(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let selected = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    let (c, message) = crate::modules::draw::layers::laymrg::LayMrgCommand::new(
        &app.tabs[i].scene,
        &app.tabs[i].active_layer,
        selected,
    );
    if let Some(message) = message {
        app.command_line.push_info(&message);
    }
    app.command_line.push_info(&c.prompt());
    app.command_line.set_step_options(c.options());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYMRG"],
    start_laymrg
));

fn start_laylck(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.set_selected_layer_lock(i, true);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYLCK"],
    start_laylck
));

fn start_laymcur(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let entities = app.tabs[i].scene.selected_entities();
    if entities.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        // LAYMCUR acts on one object's layer; apply on the first pick.
        let cmd = SelectObjectsCommand::instant("LAYMCUR");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        let layer = entities[0].1.common().layer.clone();
        // Keep the document header (CLAYER) in sync, not just the
        // per-tab default, so a later no-selection ribbon refresh
        // (e.g. after Esc) doesn't snap back to the stale header
        // layer. See #93.
        let handle = app.tabs[i]
            .scene
            .session.document
            .layers
            .get(&layer)
            .map(|l| l.handle)
            .unwrap_or(document::types::Handle::NULL);
        app.tabs[i].scene.session.document.header.current_layer_name = layer.clone();
        app.tabs[i].scene.session.document.header.current_layer_handle = handle;
        app.tabs[i].active_layer = layer.clone();
        app.ribbon.active_layer = layer.clone();
        app.tabs[i].layers.current_layer = layer.clone();
        app.tabs[i].dirty = true;
        app.command_line
            .push_info(crate::tf!("Current layer set to \"{layer}\".").as_ref());
        app.refresh_layer_panel();
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYMCUR"],
    start_laymcur
));

fn start_layon(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let names = app.tabs[i]
        .scene
        .session.document
        .layers
        .iter()
        .filter(|layer| layer.flags.off)
        .map(|layer| layer.name.clone())
        .collect::<Vec<_>>();
    if names.is_empty() {
        app.command_line
            .push_info(crate::t!("All layers turned on.").as_ref());
        return Some(Task::none());
    }
    let undo = app.begin_layer_undo(i, "LAYON", &names);
    let mut shown = Vec::new();
    for name in &names {
        if let Some(dl) = app.tabs[i].scene.session.document.layers.get_mut(name) {
            dl.turn_on();
            if !dl.flags.frozen {
                shown.push(name.clone());
            }
        }
    }
    if !shown.is_empty() {
        app.tabs[i].scene.invalidate_layer_visibility(&shown);
    }
    app.tabs[i].dirty = true;
    app.commit_layer_undo(i, undo);
    app.refresh_layer_flags(&names);
    app.command_line
        .push_info(crate::t!("All layers turned on.").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYON"],
    start_layon
));

fn start_laythw(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let names = app.tabs[i]
        .scene
        .session.document
        .layers
        .iter()
        .filter(|layer| layer.flags.frozen)
        .map(|layer| layer.name.clone())
        .collect::<Vec<_>>();
    if names.is_empty() {
        app.command_line
            .push_info(crate::t!("All layers thawed.").as_ref());
        return Some(Task::none());
    }
    let undo = app.begin_layer_undo(i, "LAYTHW", &names);
    for name in &names {
        if let Some(dl) = app.tabs[i].scene.session.document.layers.get_mut(name) {
            dl.thaw();
        }
    }
    app.tabs[i].scene.invalidate_layer_visibility(&names);
    app.tabs[i].dirty = true;
    app.commit_layer_undo(i, undo);
    app.refresh_layer_panel();
    app.command_line
        .push_info(crate::t!("All layers thawed.").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYTHW"],
    start_laythw
));

fn start_layulk(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.set_selected_layer_lock(i, false);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYULK"],
    start_layulk
));

/// LAYISO Settings is kept as a command-line subcommand so it is
/// available both from the selection prompt and from scripts.
fn start_layiso_settings(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::KeywordCommand;
    let command = KeywordCommand::new(
        "LAYISO SETTINGS",
        "LAYISO  Settings [Off / Lock and Fade]:",
        vec![("Off", "OFF", None), ("Lock and Fade", "LOCKANDFADE", None)],
    );
    app.command_line.push_info(&command.prompt());
    app.command_line.set_step_options(command.options());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYISO SETTINGS"],
    start_layiso_settings
));

fn start_layiso_settings_off(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].layiso_mode = crate::app::tab_document::LayisoMode::Off;
    app.command_line
        .push_info(crate::t!("LAYISO Settings: Off.").as_ref());
    app.start_layiso(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYISO SETTINGS OFF"],
    start_layiso_settings_off
));

fn start_layiso_settings_lockandfade(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.tabs[i].layiso_mode = crate::app::tab_document::LayisoMode::LockAndFade;
    app.command_line
        .push_info(crate::t!("LAYISO Settings: Lock and Fade.").as_ref());
    app.start_layiso(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYISO SETTINGS LOCKANDFADE"],
    start_layiso_settings_lockandfade
));

/// LAYUNISO — restore the last LAYISO state for this drawing.
fn start_layuniso(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let Some(state) = app.tabs[i].layiso_state.clone() else {
        app.command_line.push_info(
            crate::t!("LAYUNISO: no layers were isolated by LAYISO.").as_ref(),
        );
        return Some(Task::none());
    };
    let names: Vec<String> = state
        .layers
        .iter()
        .map(|layer| layer.name.clone())
        .collect();
    let layiso_history_before = app.tabs[i].layiso_state.clone();
    let history_len = app.tabs[i].history.undo_stack.len();
    let undo = app.begin_layer_undo(i, "LAYUNISO", &names);
    let mut changed = Vec::new();
    for saved in &state.layers {
        let Some(current) = app.tabs[i].scene.session.document.layers.get_mut(&saved.name)
        else {
            continue;
        };
        // Restore only fields that still have the value LAYISO
        // wrote. This preserves independent edits made after
        // LAYISO where the current and saved values differ.
        let previous = (current.flags.off, current.flags.locked);
        restore_layiso_layer(current, saved, state.mode);
        if previous != (current.flags.off, current.flags.locked) {
            changed.push(saved.name.clone());
        }
    }
    if !changed.is_empty() {
        let scene = &mut app.tabs[i].scene;
        match state.mode {
            crate::app::tab_document::LayisoMode::Off => {
                scene.invalidate_layer_visibility(&changed);
            }
            crate::app::tab_document::LayisoMode::LockAndFade => {
                scene.invalidate_layer_locking(&changed);
            }
        }
        app.tabs[i].dirty = true;
    }
    app.tabs[i].layiso_state = None;
    if let Some(layer) = &state.previous_current {
        // The layer may have been deleted or renamed since LAYISO.
        let _ = app.set_current_layer_name(i, layer);
    }
    app.commit_layer_undo(i, undo);
    app.record_layiso_history(i, history_len, layiso_history_before, None);
    app.refresh_layer_flags(&changed);
    app.command_line
        .push_info(crate::t!("LAYUNISO: all layers restored.").as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYUNISO"],
    start_layuniso
));

fn start_qlayer(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::layers::quick_layer::{
        QuickLayerCommand, QuickLayerEntry,
    };

    let layers: Vec<QuickLayerEntry> = app.tabs[i]
        .layers
        .layers
        .iter()
        .filter(|layer| !layer.name.starts_with('*'))
        .map(|layer| {
            QuickLayerEntry::new(
                layer.name.clone(),
                layer.color,
                layer.visible,
                layer.frozen,
                layer.locked,
            )
        })
        .collect();

    let selected: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, _)| handle)
        .collect();

    let command = QuickLayerCommand::new_with_entries(layers, selected);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["QLAYER"],
    start_qlayer
));

/// LAYCUR: the selected objects move to the current layer.
fn start_laycur(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("LAYCUR");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        let layer = app.tabs[i]
            .scene
            .session.document
            .header
            .current_layer_name
            .clone();
        let editable: Vec<_> = handles
            .into_iter()
            .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
            .collect();
        app.push_undo_snapshot(i, "LAYCUR");
        for handle in &editable {
            if let Some(entity) = app.tabs[i].scene.session.document.get_entity_mut(*handle) {
                entity.common_mut().layer = layer.clone();
            }
        }
        // The new layer's ByLayer colour, linetype and lineweight
        // show at once.
        app.invalidate_property_targets(i, &editable);
        app.tabs[i].dirty = true;
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_info(
            crate::tf!("{} object(s) changed to layer \"{layer}\".", editable.len())
                .as_ref(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYCUR"],
    start_laycur
));

fn start_laymatch(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::layers::match_layer::LayMatchCommand;
    let dest: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    // The preselection is consumed so it cannot become the
    // source object picked next.
    app.tabs[i].scene.session.deselect_all();
    let cmd = if cmd == "COPYTOLAYER" {
        LayMatchCommand::copy_to_layer(dest)
    } else {
        LayMatchCommand::new(dest)
    };
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYMATCH", "LAYMCH", "COPYTOLAYER"],
    start_laymatch
));

fn start_matchprop(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::properties::match_prop::MatchPropCommand;
    // One preselected object is the source. Multiple objects are
    // ambiguous, so keep the explicit source-pick prompt for them.
    let src = match app.tabs[i].scene.selected_entities().as_slice() {
        [(handle, _)] => *handle,
        _ => document::Handle::NULL,
    };
    // Consume the preselection so it cannot become a destination.
    app.tabs[i].scene.session.deselect_all();
    let last = app.tabs[i].last_matchprop_src;
    let last = match app.tabs[i].scene.session.document.get_entity(last) {
        Some(_) => last,
        None => document::Handle::NULL,
    };
    let cmd = MatchPropCommand::new(src).with_last(last);
    if !src.is_null() {
        app.command_line.push_output(
            &crate::entities::match_props::active_settings_line(
                crate::entities::match_props::match_mode(),
            ),
        );
        app.command_line.set_step_options(cmd.options());
    }
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    app.refresh_active_cmd_preview(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MATCHPROP"],
    start_matchprop
));

fn start_groupedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::groups::groupedit::GroupEditCommand;
    let groups = app.tabs[i]
        .scene
        .session.groups()
        .map(|group| (group.name.clone(), group.entities.clone()))
        .collect();
    let selected: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    let cmd = GroupEditCommand::for_selection(groups, &selected);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GROUPEDIT"],
    start_groupedit
));

fn start_ungroup(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::groups::ungroup::UngroupCommand;
        let cmd = UngroupCommand::new();
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        let undo = app.begin_group_undo(i, "UNGROUP");
        let count = app.tabs[i].scene.delete_groups_containing(&handles);
        app.tabs[i].dirty = true;
        app.commit_group_undo(i, undo);
        // The picked members keep their selection, but the group
        // box and centre grip they showed belong to no group now.
        app.refresh_selected_grips();
        if count > 0 {
            app.command_line
                .push_info(crate::tf!("{} group(s) dissolved.", count).as_ref());
        } else {
            app.command_line
                .push_info(crate::t!("No groups found for selected objects.").as_ref());
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["UNGROUP"],
    start_ungroup
));

fn start_group(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("GROUP");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        let auto_name =
            super::super::helpers::next_group_auto_name(&app.tabs[i].scene);
        use crate::modules::draw::groups::group::GroupCommand;
        let cmd = GroupCommand::new(handles, auto_name);
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GROUP"],
    start_group
));

/// LAYTRANS — translate this drawing's layers onto a set taken from
/// another drawing. Bare opens the mapping dialog; with a file it
/// maps every name the two drawings share and translates at once,
/// which is what most drawings coming from outside need. (#624)
fn start_laytrans(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.open_layer_translator(None))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYTRANS"],
    start_laytrans
));

/// LAYERSTATE — save / restore named snapshots of all layer states
/// in the drawing's native ACAD_LAYERSTATES dictionary.
/// LAYERSTATE SAVE <name> | RESTORE <name> [filter] | RENAME <old> <new>
/// DELETE <name> | EXPORT <name> <file.las> | IMPORT <file.las>
/// The `-LAYERSTATE` spelling is the scriptable one and never opens
/// the manager dialog.
fn start_layerstate(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::LayerState(LayerStateMsg::ManagerOpen)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYERSTATE", "LAS", "LMAN"],
    start_layerstate
));

/// LAYWALK — the non-modal layer walk. The pallet is the whole
/// command: a second LAYWALK closes the one it just opened, the way
/// the ribbon button toggles it.
fn start_laywalk(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.toggle_layer_walk())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYWALK"],
    start_laywalk
));

/// LAYISO — isolate the layers used by the selected entities.
fn start_layiso_2(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.start_layiso(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYISO"],
    start_layiso_2
));

fn start_layerp(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.layer_previous(i);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LAYERP"],
    start_layerp
));

/// The Groups panel's Group Selection button.
fn start_togglegroups(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.run_action("TOGGLEGROUPS"))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TOGGLEGROUPS"],
    start_togglegroups
));

/// -LAYTRANS — the scriptable translator. It never opens the
/// dialog, so a script can map source layers onto a standards file
/// (or a saved mapping list) and finish in one line.
/// -LAYTRANS <standards> [FROM=TO …]   translate (same names when no pairs)
/// -LAYTRANS SAVE <file> FROM=TO …     write a mapping list
/// -LAYTRANS LOAD <file> [<standards>] read a list and translate
/// -LAYTRANS LIST <standards>          show the target layers
fn start_laytrans_any_case(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd
        .trim_start_matches('-')
        .split_once(char::is_whitespace)
        .map(|(_, tail)| tail.trim())
        .unwrap_or("");
    Some(app.layer_translate_scripted(rest))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.eq_ignore_ascii_case("-LAYTRANS") || cmd.to_ascii_uppercase().starts_with("-LAYTRANS "),
    start: start_laytrans_any_case,
});

fn start_layerstate_any_case(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let line = cmd.trim_start_matches('-');
    let rest = line
        .trim_start_matches("LAYERSTATE")
        .trim_start_matches("LMAN")
        .trim_start_matches("LAS")
        .trim();
    let mut parts = rest.splitn(2, char::is_whitespace);
    let sub = parts.next().unwrap_or("").to_uppercase();
    let arg_text = parts.next().unwrap_or("").trim();
    let (arg, tail) = match arg_text.split_once(char::is_whitespace) {
        Some((head, tail)) => (head, tail.trim()),
        None => (arg_text, ""),
    };
    match sub.as_str() {
        "" | "?" | "LIST" => {
            let states = app.tabs[i].scene.session.document.layer_states();
            if states.is_empty() {
                app.command_line.push_info(
                    crate::t!(
                        "LAYERSTATE: no saved states. Use LAYERSTATE SAVE <name>."
                    )
                    .as_ref(),
                );
            } else {
                let mut names: Vec<&str> =
                    states.iter().map(|state| state.name.as_str()).collect();
                names.sort_unstable();
                app.command_line.push_output(
                    crate::tf!("Saved layer states: {}", names.join(", ")).as_ref(),
                );
            }
        }
        "SAVE" | "S" => {
            if arg.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: LAYERSTATE SAVE <name>").as_ref());
            } else {
                let description = app.tabs[i]
                    .scene
                    .session.document
                    .layer_state(arg)
                    .map(|state| state.description)
                    .unwrap_or_default();
                app.push_undo_snapshot(i, "LAYERSTATE SAVE");
                app.tabs[i]
                    .scene
                    .session.document
                    .capture_layer_state(arg, description);
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("LAYERSTATE: saved \"{arg}\".").as_ref());
            }
        }
        "RESTORE" | "R" => {
            if arg.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: LAYERSTATE RESTORE <name> [filter]").as_ref(),
                );
            } else if app.tabs[i].scene.session.document.layer_state(arg).is_none() {
                app.command_line.push_error(
                    crate::tf!("LAYERSTATE: no saved state named \"{arg}\".").as_ref(),
                );
            } else {
                let mask = match parse_layer_state_filter(tail) {
                    Ok(mask) => mask,
                    Err(error) => {
                        app.command_line.push_error(&error);
                        return Some(app.finish_dispatch(cmd));
                    }
                };
                let names: Vec<String> = app.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .iter()
                    .map(|layer| layer.name.clone())
                    .collect();
                app.push_undo_snapshot(i, "LAYERSTATE RESTORE");
                let n = app.restore_layer_state_filtered(i, arg, mask);
                app.tabs[i].active_layer = app.tabs[i]
                    .scene
                    .session.document
                    .header
                    .current_layer_name
                    .clone();
                app.tabs[i].scene.invalidate_layer_dependencies(&names);
                app.tabs[i].dirty = true;
                app.refresh_layer_panel();
                let filtered = if mask.is_some() { " [filtered]" } else { "" };
                app.command_line.push_output(
                    crate::tf!(
                        "LAYERSTATE: restored \"{arg}\" ({n} layer(s)){filtered}."
                    )
                    .as_ref(),
                );
            }
        }
        "RENAME" | "REN" => {
            let new_name = tail.trim_matches('"');
            if arg.is_empty() || new_name.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: LAYERSTATE RENAME <old> <new>").as_ref(),
                );
            } else if app.tabs[i].scene.session.document.layer_state(arg).is_none() {
                app.command_line.push_error(
                    crate::tf!("LAYERSTATE: no saved state named \"{arg}\".").as_ref(),
                );
            } else if app.tabs[i].scene.session.document.layer_state(new_name).is_some() {
                app.command_line.push_error(
                    crate::tf!(
                        "LAYERSTATE: a state named \"{new_name}\" already exists."
                    )
                    .as_ref(),
                );
            } else {
                app.push_undo_snapshot(i, "LAYERSTATE RENAME");
                if app.tabs[i]
                    .scene
                    .session.document
                    .rename_layer_state(arg, new_name)
                {
                    app.tabs[i].dirty = true;
                    app.command_line.push_output(
                        crate::tf!("LAYERSTATE: renamed \"{arg}\" to \"{new_name}\".")
                            .as_ref(),
                    );
                } else {
                    app.command_line.push_error(
                        crate::tf!("LAYERSTATE: could not rename \"{arg}\".").as_ref(),
                    );
                }
            }
        }
        "DELETE" | "D" => {
            if arg.is_empty() {
                app.command_line
                    .push_error(crate::t!("Usage: LAYERSTATE DELETE <name>").as_ref());
            } else if app.tabs[i].scene.session.document.layer_state(arg).is_none() {
                app.command_line.push_error(
                    crate::tf!("LAYERSTATE: no saved state named \"{arg}\".").as_ref(),
                );
            } else {
                app.push_undo_snapshot(i, "LAYERSTATE DELETE");
                app.tabs[i].scene.session.document.delete_layer_state(arg);
                app.tabs[i].dirty = true;
                app.command_line
                    .push_output(crate::tf!("LAYERSTATE: deleted \"{arg}\".").as_ref());
            }
        }
        "EXPORT" | "E" => {
            let path_text = tail.trim().trim_matches('"');
            if arg.is_empty() || path_text.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: LAYERSTATE EXPORT <name> <file.las>").as_ref(),
                );
            } else {
                match app.tabs[i].scene.session.document.layer_state(arg) {
                    Some(state) => {
                        match std::fs::write(path_text, layer_state_to_las(&state)) {
                            Ok(()) => app.command_line.push_output(
                                crate::tf!(
                                    "LAYERSTATE: exported \"{arg}\" to {path_text}."
                                )
                                .as_ref(),
                            ),
                            Err(error) => app
                                .command_line
                                .push_error(crate::tf!("LAYERSTATE: {error}").as_ref()),
                        }
                    }
                    None => app.command_line.push_error(
                        crate::tf!("LAYERSTATE: no saved state named \"{arg}\".")
                            .as_ref(),
                    ),
                }
            }
        }
        "IMPORT" | "I" => {
            let path_text = arg_text.trim().trim_matches('"');
            if path_text.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: LAYERSTATE IMPORT <file.las>").as_ref(),
                );
            } else {
                use super::layer_file_reads::{LayerFileJob, LayerFiles};
                return Some(app.read_layer_files(
                    i,
                    LayerFileJob::LayerStateImport,
                    LayerFiles {
                        layer_state: Some(path_text.into()),
                        ..LayerFiles::default()
                    },
                ));
            }
        }
        _ => {
            app.command_line.push_error(
                crate::t!(
                    "Usage: LAYERSTATE SAVE|RESTORE|RENAME|DELETE|EXPORT|IMPORT <name> | ? (list)"
                )
                .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| cmd.eq_ignore_ascii_case("-LAYERSTATE") || cmd.to_ascii_uppercase().starts_with("-LAYERSTATE ") || cmd.starts_with("LAYERSTATE ") || cmd.starts_with("LAS ") || cmd.starts_with("LMAN "),
    start: start_layerstate_any_case,
});

inventory::submit!(crate::app::commands::AppCommandFamily {
    order: 150,
    dispatch: |app, cmd, i| app.dispatch_layers(cmd, i),
});

/// A layer's per-viewport style the Layer Manager sets.
pub(in crate::app) enum LayerVpStyle {
    Linetype(String),
    Lineweight(document::types::LineWeight),
    /// Percent, 0–90.
    Transparency(i32),
}
