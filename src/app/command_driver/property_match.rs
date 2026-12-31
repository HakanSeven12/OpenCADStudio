use super::*;
use crate::command::CadCommand;

/// What MATCHPROP copies through extended data.
struct MatchedXdata {
    /// `None` when the source is not a hatch, `Some(None)` for a hatch without
    /// a background colour.
    hatch_background: Option<Option<Vec<document::xdata::XDataValue>>>,
    /// The dimension-style overrides of a dimension or leader.
    dimension_style: Option<Vec<(i16, document::xdata::XDataValue)>>,
}

impl MatchedXdata {
    fn of(source: Option<&document::EntityType>) -> Self {
        // This application record is the hatch background colour.
        // Keep the outer Option to distinguish "source is not a
        // hatch" from "source hatch has no background".
        let hatch_background =
            match source {
                Some(document::EntityType::Hatch(h)) => Some(
                    h.common
                        .extended_data
                        .get_record("HATCHBACKGROUNDCOLOR")
                        .map(|r| r.values.clone()),
                ),
                _ => None,
            };
        // Dimension-style overrides ride the ACAD record, identified
        // by a leading DSTYLE string. Matching replicates that payload
        // (or clears the destination when the source has none).
        let dimension_style = source
            .filter(|e| {
                matches!(
                    e,
                    document::EntityType::Dimension(_) | document::EntityType::Leader(_)
                )
            })
            .map(|e| crate::entities::dim_override::pairs(&e.common().extended_data));
        Self {
            hatch_background,
            dimension_style,
        }
    }
}

impl OpenCADStudio {
    pub(super) fn handle_match_entity_layer(&mut self, dest: Vec<Handle>, to: crate::command::result::LayerSource, copy: bool) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        let document = &self.tabs[i].scene.session.document;
        let src_layer = match to {
            crate::command::result::LayerSource::Object(src) => {
                document.get_entity(src).map(|e| e.common().layer.clone())
            }
            crate::command::result::LayerSource::Name(name) => Some(name),
        };
        let dest: Vec<_> = dest
            .into_iter()
            .filter(|handle| !self.tabs[i].scene.is_layer_locked(*handle))
            .collect();
        if dest.is_empty() {
            self.command_line
                .push_info(crate::t!("No editable objects selected.").as_ref());
        } else if let Some(layer) = src_layer {
            self.push_undo_snapshot(i, if copy { "COPYTOLAYER" } else { "LAYMATCH" });
            // Create the copies now; placement continues without another undo entry.
            let dest = if copy {
                self.tabs[i].scene.copy_entities(
                    &dest,
                    &crate::command::EntityTransform::Translate(glam::DVec3::ZERO),
                )
            } else {
                dest
            };
            // Pure mutation lives in the shared kernel; lock-filter (above)
            // plus undo, invalidate, dirty and echo stay caller-side.
            crate::entities::match_props::set_layer_kernel(
                &mut self.tabs[i].scene.session.document,
                &dest,
                &layer,
            );
            // New layer changes the baked by-layer colour/linetype/
            // lineweight — re-tessellate the moved entities so they
            // repaint immediately (issue #231 class).
            self.invalidate_property_targets(i, &dest);
            self.tabs[i].dirty = true;
            if copy {
                self.command_line.push_info(
                    crate::tf!("{} object(s) copied to layer \"{layer}\".", dest.len()).as_ref(),
                );
            } else {
                self.command_line
                    .push_info(crate::tf!("Layer matched to \"{layer}\".").as_ref());
            }
            self.sync_ribbon_layers();
            if copy && !dest.is_empty() {
                use crate::modules::draw::modify::copy::CopyCommand;
                let wires = self.tabs[i].scene.wire_models_for(&dest);
                self.tabs[i].scene.session.deselect_all();
                let cmd = CopyCommand::move_layer_copies(dest, wires);
                self.command_line.push_info(&cmd.prompt());
                self.command_line.set_step_options(cmd.options());
                self.tabs[i].active_cmd = Some(Box::new(cmd));
                self.sync_dyn_fields();
            }
        } else {
            self.command_line
                .push_error(crate::t!("Source object not found.").as_ref());
        }
    }

    pub(super) fn handle_match_properties(
        &mut self,
        mut dest: Vec<Handle>,
        src: Handle,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        self.tabs[i].last_matchprop_src = src;
        dest.retain(|handle| !self.tabs[i].scene.is_layer_locked(*handle));
        // The layout's own sheet viewport takes nothing from another object:
        // its scale and view are the sheet's own.
        let dest = self.tabs[i].scene.without_sheet_viewports(&dest);
        if dest.is_empty() {
            self.command_line
                .push_info(crate::t!("No editable objects selected.").as_ref());
            // Like a matched pick, a refused one is used up: clear it and keep
            // prompting, so a refused sheet does not stay selected.
            self.tabs[i].scene.session.deselect_all();
            if let Some(cmd) = &self.tabs[i].active_cmd {
                self.command_line.push_info(&cmd.prompt());
            }
            return Some(Task::none());
        }
        // The command stays active after each apply so more targets
        // can keep being picked; Enter / Esc ends it (#362).
        let source = self.tabs[i].scene.session.document.get_entity_arc(src);
        let xdata = MatchedXdata::of(source.as_deref());

        if source.is_some() {
            // Entity-level transfer lives in the shared kernel so headless
            // callers share it; the `&mut Document` xdata paths, undo,
            // tessellation, selection and echo stay caller-side here.
            // MATCHMODE decides what crosses; the xdata paths below honour
            // the same bits.
            use crate::entities::match_props::MatchOpts;
            let match_opts = MatchOpts::for_document(&self.tabs[i].scene.session.document);
            let entity_undo = self.property_targets_allow_entity_undo(i, &dest);
            let appearance_only = entity_undo
                && match_opts.0 & !(MatchOpts::COLOR | MatchOpts::LINEWEIGHT) == 0;
            self.apply_property_batch(i, "MATCHPROP".into(), &dest, entity_undo, appearance_only, |app, handle| {
                app.match_properties_onto(i, src, source.as_deref(), handle, &xdata, &match_opts);
            });
            self.command_line
                .push_info(crate::tf!("Properties matched to {} object(s).", dest.len()).as_ref());
            // Clear the consumed target selection and keep prompting.
            self.tabs[i].scene.session.deselect_all();
            // The source keeps its halo between targets, as at the prompt.
            self.tabs[i].scene.set_command_preview_hatches(Vec::new());
            let source_glow = self.tabs[i].scene.matchprop_source_highlight_wires(src);
            self.tabs[i].scene.set_preview_wires(source_glow);
            if let Some(cmd) = &self.tabs[i].active_cmd {
                self.command_line.push_info(&cmd.prompt());
            }
        } else {
            self.command_line
                .push_error(crate::t!("Source object not found.").as_ref());
            self.tabs[i].active_cmd = None;
            self.tabs[i].snap_result = None;
            self.tabs[i].scene.clear_preview_wire();
        }
        None
    }

    /// Give object `handle` what MATCHPROP carries over from `source`, the
    /// object `src`.
    fn match_properties_onto(
        &mut self,
        i: usize,
        src: Handle,
        source: Option<&document::EntityType>,
        handle: Handle,
        xdata: &MatchedXdata,
        match_opts: &crate::entities::match_props::MatchOpts,
    ) {
        use crate::entities::match_props::MatchOpts;
        let mut is_hatch = false;
        if let Some(se) = source {
            if let Some(e) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
                is_hatch = matches!(e, document::EntityType::Hatch(_));
                crate::entities::match_props::match_properties_kernel(se, e, match_opts);
            }
            // A dimension or text onto a multileader: style, height
            // and arrow resolve through the document.
            let doc = &self.tabs[i].scene.session.document;
            if let Some(matched) = doc.get_entity(handle).and_then(|e| {
                crate::entities::match_props::match_annotation_onto_mleader(
                    se,
                    e,
                    doc,
                    match_opts,
                )
            }) {
                if let Some(e) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
                    *e = matched;
                }
            }
            let of_leaders = matches!(se, document::EntityType::MultiLeader(_));
            if of_leaders && match_opts.has(MatchOpts::MLEADER) {
                let document = &mut self.tabs[i].scene.session.document;
                crate::entities::multileader_text::settle_in(document, handle);
                crate::entities::multileader_block::settle_at_each_scale(document, handle);
            }
            // The justification moves the anchor points with it, so
            // it is measured against the document after the kernel.
            let doc = &self.tabs[i].scene.session.document;
            if let Some(matched) = doc.get_entity(handle).and_then(|e| {
                crate::modules::annotate::text_edit::match_text_justification(
                    se,
                    e,
                    doc,
                    match_opts,
                )
            }) {
                if let Some(e) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
                    *e = matched;
                }
            }
        }
        if is_hatch && match_opts.has(MatchOpts::HATCH) {
            if let Some(values) = &xdata.hatch_background {
                crate::scene::view::dispatch::set_entity_xdata(
                    &mut self.tabs[i].scene.session.document,
                    handle,
                    "HATCHBACKGROUNDCOLOR",
                    values.clone(),
                );
            }
        }
        // Dim-style overrides follow the style for dimension /
        // leader destinations — through set_entity_xdata so no
        // stale raw record survives. Caller-side: needs `&mut Document`.
        // (Collapsed: the old outer `dstyle_xdata.is_some() || dst-is-dim`
        // gate is subsumed — the replace only ever ran when both dst
        // and src are dim/leader.)
        if match_opts.has(MatchOpts::DIM)
            && matches!(
                self.tabs[i].scene.session.document.get_entity(handle),
                Some(document::EntityType::Dimension(_) | document::EntityType::Leader(_))
            )
            && matches!(
                source,
                Some(document::EntityType::Dimension(_) | document::EntityType::Leader(_))
            )
        {
            crate::entities::dim_override::replace(
                &mut self.tabs[i].scene.session.document,
                handle,
                xdata.dimension_style.clone().unwrap_or_default(),
            );
        }
        // A centre line is rebuilt on its own sources with the
        // source's extensions (centre marks are done in the kernel).
        if match_opts.has(MatchOpts::CENTER) {
            self.tabs[i].scene.match_centerline_extensions(src, handle);
        }
    }
}
