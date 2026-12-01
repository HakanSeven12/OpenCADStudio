use super::*;
use crate::command::CadCommand;

impl OpenCADStudio {
    pub(super) fn handle_match_entity_layer(&mut self, dest: Vec<Handle>, src: Handle, copy: bool) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        let src_layer = self.tabs[i]
            .scene
            .session.document
            .get_entity(src)
            .map(|e| e.common().layer.clone());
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
            let _ = crate::entities::match_props::match_layer_kernel(
                &mut self.tabs[i].scene.session.document,
                &dest,
                src,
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
        if dest.is_empty() {
            return Some(Task::none());
        }
        // The command stays active after each apply so more targets
        // can keep being picked; Enter / Esc ends it (#362).
        let src_clone = self.tabs[i].scene.session.document.get_entity(src).cloned();
        // This application record is the hatch background colour.
        // Keep the outer Option to distinguish "source is not a
        // hatch" from "source hatch has no background".
        let hatch_background_xdata: Option<Option<Vec<document::xdata::XDataValue>>> =
            match src_clone.as_ref() {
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
        let dstyle_xdata: Option<Vec<(i16, document::xdata::XDataValue)>> = src_clone
            .as_ref()
            .filter(|e| {
                matches!(
                    e,
                    document::EntityType::Dimension(_) | document::EntityType::Leader(_)
                )
            })
            .map(|e| crate::entities::dim_override::pairs(&e.common().extended_data));

        if src_clone.is_some() {
            // Entity-level transfer lives in the shared kernel so headless
            // callers share it; the `&mut Document` xdata paths, undo,
            // tessellation, selection and echo stay caller-side here.
            // MATCHMODE decides what crosses; the xdata paths below honour
            // the same bits.
            use crate::entities::match_props::MatchOpts;
            let match_opts = MatchOpts::for_document(&self.tabs[i].scene.session.document);
            self.apply_property_op(i, "MATCHPROP", &dest, |app, handle| {
                let mut is_dim = false;
                let mut is_hatch = false;
                if let Some(se) = &src_clone {
                    if let Some(e) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                        is_dim = matches!(e, document::EntityType::Dimension(_));
                        is_hatch = matches!(e, document::EntityType::Hatch(_));
                        crate::entities::match_props::match_properties_kernel(se, e, &match_opts);
                    }
                    // A dimension or text onto a multileader: style, height
                    // and arrow resolve through the document.
                    let doc = &app.tabs[i].scene.session.document;
                    if let Some(matched) = doc.get_entity(handle).and_then(|e| {
                        crate::entities::match_props::match_annotation_onto_mleader(
                            se,
                            e,
                            doc,
                            &match_opts,
                        )
                    }) {
                        if let Some(e) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                            *e = matched;
                        }
                    }
                    // The justification moves the anchor points with it, so
                    // it is measured against the document after the kernel.
                    let doc = &app.tabs[i].scene.session.document;
                    if let Some(matched) = doc.get_entity(handle).and_then(|e| {
                        crate::modules::annotate::text_edit::match_text_justification(
                            se,
                            e,
                            doc,
                            &match_opts,
                        )
                    }) {
                        if let Some(e) = app.tabs[i].scene.session.document.get_entity_mut(handle) {
                            *e = matched;
                        }
                    }
                }
                if is_hatch && match_opts.has(MatchOpts::HATCH) {
                    if let Some(values) = &hatch_background_xdata {
                        crate::scene::view::dispatch::set_entity_xdata(
                            &mut app.tabs[i].scene.session.document,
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
                        app.tabs[i].scene.session.document.get_entity(handle),
                        Some(document::EntityType::Dimension(_) | document::EntityType::Leader(_))
                    )
                    && matches!(
                        src_clone,
                        Some(document::EntityType::Dimension(_) | document::EntityType::Leader(_))
                    )
                {
                    crate::entities::dim_override::replace(
                        &mut app.tabs[i].scene.session.document,
                        handle,
                        dstyle_xdata.clone().unwrap_or_default(),
                    );
                }
                // A centre line is rebuilt on its own sources with the
                // source's extensions (centre marks are done in the kernel).
                if match_opts.has(MatchOpts::CENTER) {
                    app.tabs[i].scene.match_centerline_extensions(src, handle);
                }
                // A restyled dimension renders from its baked *D block —
                // drop the stale block so the new style shows (#398).
                if is_dim {
                    app.tabs[i].scene.invalidate_dim_block_recorded(handle);
                }
                // Hatch fills render from a prebuilt model (#415).
                app.tabs[i].scene.refresh_fill_model(handle);
            });
            // Color / linetype / lineweight are baked into the cached
            // wires at tessellation time; re-tessellate only the matched
            // objects instead of rebuilding a large drawing.
            let changes: Vec<_> = dest
                .iter()
                .copied()
                .map(|handle| (handle, crate::scene::ChangeKind::Modified))
                .collect();
            self.tabs[i].scene.bump_entities(&changes);
            self.command_line
                .push_info(crate::tf!("Properties matched to {} object(s).", dest.len()).as_ref());
            // Clear the consumed target selection and keep prompting.
            self.tabs[i].scene.session.deselect_all();
            // The source keeps its fill glow between targets, as at the prompt.
            let source_fill = self.tabs[i].scene.matchprop_source_highlight_hatches(src);
            self.tabs[i].scene.set_command_preview_hatches(source_fill);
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
}
