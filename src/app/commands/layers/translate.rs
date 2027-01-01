//! LAYTRANS and the change of the drawing unit.

use super::*;

/// Scales the objects about the origin, those on locked layers too.
fn scale_with_locked_layers(
    scene: &mut crate::scene::Scene,
    handles: &[document::Handle],
    factor: f64,
) {
    // A locked layer is protected from editing, not from the drawing
    // changing what its numbers mean. Converting all but the locked layers
    // would leave the drawing at two scales at once, so the locks are
    // lifted for the duration and put back.
    let relocked: Vec<String> = scene
        .session.document
        .layers
        .iter()
        .filter(|layer| layer.is_locked())
        .map(|layer| layer.name.clone())
        .collect();
    for name in &relocked {
        if let Some(layer) = scene.session.document.layers.get_mut(name) {
            layer.flags.locked = false;
        }
    }
    scene.transform_entities(
        handles,
        &crate::command::EntityTransform::Scale {
            center: glam::DVec3::ZERO,
            factor,
        },
    );
    for name in &relocked {
        if let Some(layer) = scene.session.document.layers.get_mut(name) {
            layer.flags.locked = true;
        }
    }
}

/// Fits the viewports to the new unit; how many changed. `handles` were
/// scaled, `paper` are those in paper space, `sheets` the sheet viewports.
fn reframe_viewports(
    scene: &mut crate::scene::Scene,
    handles: &[document::Handle],
    paper: &std::collections::HashSet<document::Handle>,
    sheets: &std::collections::HashSet<document::Handle>,
    factor: f64,
) -> usize {
    // Model framing follows model units. A sheet left in its own paper
    // unit keeps its framing, so the viewport scales change; a converted
    // sheet grew with the model and its scales stay.
    let scaled: std::collections::HashSet<document::Handle> = handles.iter().copied().collect();
    let mut reframed = 0usize;
    for entity in scene.session.document.entities_mut() {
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
    reframed
}

/// Converts the lengths the drawing keeps as settings and in its dimension
/// styles.
fn scale_unit_settings(scene: &mut crate::scene::Scene, factor: f64) {
    // Keep the active model-space annotation scale in sync as well.
    // annotation_scale is drawing/paper, while CANNOSCALEVALUE stores
    // the reciprocal paper/drawing factor.
    if scene.display_settings.annotation_scale.abs() > 1.0e-12 {
        scene.display_settings.annotation_scale *= factor as f32;
    }

    if scene
        .session.document
        .header
        .annotation_scale_value
        .abs()
        > 1.0e-12
    {
        scene.session.document.header.annotation_scale_value /= factor;
    }
    // Sizes the drawing keeps as settings rather than as geometry: dash
    // lengths, default heights and widths, the radii the fillet and chamfer
    // commands start from. They are all lengths in the unit that just
    // changed, so they change with it or the next line drawn comes out at
    // the old scale. Angles and screen-relative sizes are left alone —
    // PDSIZE is a percentage of the screen when negative.
    let header = &mut scene.session.document.header;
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
    for style in scene.session.document.dim_styles.iter_mut() {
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
}

impl OpenCADStudio {
    /// Translate every layer the two drawings name alike, in one step.
    ///
    /// The common case for a drawing arriving from outside: the names already
    /// line up and only the properties are wrong, so there is nothing to sit in
    /// a dialog and decide.
    pub(in crate::app) fn layer_translate_same(&mut self, path: &std::path::Path) -> Task<Message> {
        use crate::app::commands::layer_file_reads::{LayerFileJob, LayerFiles};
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
        use crate::app::commands::layer_file_reads::{LayerFileJob, LayerFiles};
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
    pub(super) fn ask_drawing_units_scale(&mut self, name: &str) {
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
        scale_with_locked_layers(&mut self.tabs[i].scene, &handles, factor);

        let reframed = reframe_viewports(&mut self.tabs[i].scene, &handles, &paper, &sheets, factor);

        scale_unit_settings(&mut self.tabs[i].scene, factor);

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
        use crate::app::commands::layer_file_reads::{LayerFileJob, LayerFiles};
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
