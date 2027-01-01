use super::*;
use crate::command::result::DocumentEdit;

impl OpenCADStudio {
    /// `scale` names a listed scale to link to the viewport; `lock` locks its
    /// display.
    pub(super) fn handle_mview_create(
        &mut self,
        viewport: document::entities::Viewport,
        preserve_view: bool,
        scale: Option<String>,
        lock: bool,
    ) {
        let i = self.active_tab;
        let saved_view = preserve_view.then_some({
            (
                viewport.view_target,
                viewport.view_direction,
                viewport.view_center,
                viewport.view_height,
                viewport.custom_scale,
                viewport.lens_length,
                viewport.twist_angle,
                viewport.status.perspective,
            )
        });
        let label = self.history_label_from_active_cmd(i, "MVIEW");
        // A named scale can add scale objects to the drawing.
        let pending = self.begin_undo(i, label, 1, scale.is_none());
        let handle = self.commit_entity_handle(document::EntityType::Viewport(Box::new(viewport)));
        if let (Some(handle), Some(saved)) = (handle, saved_view) {
            if let Some(document::EntityType::Viewport(viewport)) =
                self.tabs[i].scene.session.document.get_entity_mut(handle)
            {
                viewport.view_target = saved.0;
                viewport.view_direction = saved.1;
                viewport.view_center = saved.2;
                viewport.view_height = saved.3;
                viewport.custom_scale = saved.4;
                viewport.lens_length = saved.5;
                viewport.twist_angle = saved.6;
                viewport.status.perspective = saved.7;
            }
            if let Some(name) = scale {
                self.tabs[i]
                    .scene
                    .set_viewport_scale_named_for(handle, &name);
            }
            // Last: a locked viewport takes no scale.
            if let Some(document::EntityType::Viewport(viewport)) =
                self.tabs[i].scene.session.document.get_entity_mut(handle)
            {
                viewport.status.locked |= lock;
            }
            self.tabs[i].scene.epochs.camera_generation += 1;
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
    }

    /// Open `layout` and ask where the model area `view` goes on it.
    pub(super) fn handle_mview_place_on_layout(
        &mut self,
        layout: String,
        view: document::tables::View,
    ) -> Task<Message> {
        use crate::command::CadCommand;
        let i = self.active_tab;
        let first_open = self.tabs[i].scene.layout_awaits_first_open(&layout);
        // The viewport a layout gets on first opening would lie under this one.
        let setup = &mut self.tabs[i].scene.layout_setup;
        let create_viewport = std::mem::replace(&mut setup.create_viewport, false);
        let task = self.on_layout_switch_preserving_command(layout);
        let scene = &mut self.tabs[i].scene;
        scene.layout_setup.create_viewport = create_viewport;
        let command = crate::modules::layout::mview::MviewCommand::place_from_model(
            view,
            scene.mview_paper_bounds(),
            scene.mview_scales(),
            scene.default_scale_unit_factor(),
            first_open,
        );
        self.command_line.push_info(&command.prompt());
        self.tabs[i].active_cmd = Some(Box::new(command));
        self.sync_dyn_fields();
        task
    }

    /// VPCLIP: clip `viewport` to a new polygon (`boundary`) or a picked closed
    /// paper-space object (`boundary_handle`), or — with neither — delete its
    /// clip. The viewport shrinks to the boundary's extents and its view
    /// moves with it, so the model stays where it was on paper; the old
    /// boundary is erased. One undo step.
    pub(super) fn handle_vpclip(
        &mut self,
        viewport: Handle,
        boundary: Option<document::EntityType>,
        boundary_handle: Handle,
    ) {
        let i = self.active_tab;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        let Some(document::EntityType::Viewport(vp)) =
            self.tabs[i].scene.session.document.get_entity(viewport).cloned()
        else {
            return;
        };
        if boundary.is_none() && !boundary_handle.is_null() {
            let scene = &self.tabs[i].scene;
            let closed = scene.entity_belongs_to_current_layout(boundary_handle)
                && scene
                    .session.document
                    .get_entity(boundary_handle)
                    .is_some_and(|entity| match entity {
                        document::EntityType::Circle(_) => true,
                        document::EntityType::Ellipse(ellipse) => ellipse.is_full(),
                        document::EntityType::LwPolyline(polyline) => polyline.is_closed,
                        document::EntityType::Polyline(polyline) => polyline.is_closed(),
                        document::EntityType::Polyline2D(polyline) => polyline.is_closed(),
                        _ => false,
                    });
            if !closed {
                self.command_line
                    .push_error(crate::t!("Object is not a closed curve.").as_ref());
                return;
            }
        }
        // VPCLIP puts a maximized viewport back as it starts; through CLIP
        // the viewport may still be maximized here. It goes back first, so
        // the clip is on the viewport as it stays on the sheet: the model
        // keeps its place there, so the boundary shows the same part of it.
        let vp = if self.tabs[i]
            .vpmax_state
            .as_ref()
            .is_some_and(|saved| saved.handle == viewport)
            && self.put_back_maximized_viewport(i).is_some()
        {
            match self.tabs[i].scene.session.document.get_entity(viewport) {
                Some(document::EntityType::Viewport(vp)) => vp.clone(),
                _ => return,
            }
        } else {
            vp
        };
        self.push_undo_snapshot(i, "VPCLIP");
        let old = vp.clip_boundary_handle;
        let scene = &mut self.tabs[i].scene;
        let created = boundary.is_some();
        let clip = match boundary {
            Some(entity) => scene.add_entity(entity),
            None => boundary_handle,
        };
        let mut vp = vp;
        if clip.is_null() {
            vp.clip_boundary_handle = Handle::NULL;
            vp.status.non_rectangular_clipping = false;
        } else {
            let (lo, hi) = clip_boundary_extents(scene, clip)
                .map(|(lo, hi)| (glam::DVec2::from(lo), glam::DVec2::from(hi)))
                .unwrap_or((glam::DVec2::ZERO, glam::DVec2::ZERO));
            if hi.x - lo.x < 1e-6 || hi.y - lo.y < 1e-6 {
                // The polygon drawn for this clip must not stay behind.
                if created {
                    scene.erase_entities(&[clip]);
                }
                self.command_line.push_error(
                    crate::t!("MVIEW: the clipping boundary has no usable area.").as_ref(),
                );
                return;
            }
            // Model units per paper unit; the view centre follows the paper
            // centre so the model does not move on the sheet. The view centre
            // is in display coordinates, whose axes are the sheet's, so a
            // twisted view takes the sheet delta as it is.
            let scale = if vp.height.abs() > 1e-12 {
                vp.view_height / vp.height
            } else {
                1.0
            };
            let center = (lo + hi) * 0.5;
            let (dx, dy) = (center.x - vp.center.x, center.y - vp.center.y);
            vp.view_center.x += dx * scale;
            vp.view_center.y += dy * scale;
            vp.center.x = center.x;
            vp.center.y = center.y;
            vp.width = hi.x - lo.x;
            vp.height = hi.y - lo.y;
            vp.view_height = vp.height * scale;
            vp.clip_boundary_handle = clip;
            vp.status.non_rectangular_clipping = true;
            if let Some(entity) = scene.session.document.get_entity_mut(clip) {
                let common = entity.common_mut();
                if !common.reactors.contains(&viewport) {
                    common.reactors.push(viewport);
                }
            }
        }
        if let Some(entity) = scene.session.document.get_entity_mut(viewport) {
            *entity = document::EntityType::Viewport(vp);
        }
        if !old.is_null() && old != clip {
            scene.erase_entities(&[old]);
        }
        let mut changes = vec![(viewport, crate::scene::ChangeKind::Modified)];
        if !clip.is_null() {
            changes.push((clip, crate::scene::ChangeKind::Modified));
        }
        scene.bump_entities(&changes);
        scene.epochs.camera_generation += 1;
        self.tabs[i].dirty = true;
        self.restore_pre_cmd_tangent();
    }

    pub(super) fn handle_mview_create_clipped(
        &mut self,
        boundary: Option<document::EntityType>,
        boundary_handle: Handle,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        if boundary.is_none() {
            let scene = &self.tabs[i].scene;
            let valid = scene.entity_belongs_to_current_layout(boundary_handle)
                && scene
                    .session.document
                    .get_entity(boundary_handle)
                    .is_some_and(|entity| match entity {
                        document::EntityType::Circle(_) => true,
                        document::EntityType::Ellipse(ellipse) => ellipse.is_full(),
                        document::EntityType::LwPolyline(polyline) => polyline.is_closed,
                        document::EntityType::Polyline(polyline) => polyline.is_closed(),
                        document::EntityType::Polyline2D(polyline) => polyline.is_closed(),
                        document::EntityType::Polyline3D(polyline) => polyline.flags.closed,
                        _ => false,
                    });
            if !valid {
                self.command_line.push_error(
                    crate::t!(
                        "MVIEW Object: select a closed paper-space circle, ellipse, or polyline."
                    )
                    .as_ref(),
                );
                if let Some(prompt) = self.tabs[i]
                    .active_cmd
                    .as_ref()
                    .map(|command| command.prompt())
                {
                    self.command_line.push_info(&prompt);
                }
                return Some(Task::none());
            }
        }

        let created_boundary = boundary.is_some();
        let touched = 2;
        let label = self.history_label_from_active_cmd(i, "MVIEW");
        let pending = self.begin_undo(i, label, touched, true);
        let clip_handle = match boundary {
            Some(boundary) => {
                // A non-rectangular viewport owns its boundary through
                // `clip_boundary_handle`: a visible paper-space object that
                // is picked and erased together with the viewport.
                match self.commit_entity_handle(boundary) {
                    Some(handle) => handle,
                    None => {
                        self.tabs[i].active_cmd = None;
                        if let Some(pending) = pending {
                            self.commit_undo_delta(i, pending);
                        }
                        return Some(Task::none());
                    }
                }
            }
            None => boundary_handle,
        };
        let bounds = clip_boundary_extents(&self.tabs[i].scene, clip_handle);
        let Some(([min_x, min_y], [max_x, max_y])) = bounds else {
            self.command_line
                .push_error(crate::t!("MVIEW: the clipping boundary has no usable area.").as_ref());
            self.tabs[i].active_cmd = None;
            if let Some(pending) = pending {
                self.commit_undo_delta(i, pending);
            }
            return Some(Task::none());
        };
        if max_x - min_x < 1e-6 || max_y - min_y < 1e-6 {
            self.command_line
                .push_error(crate::t!("MVIEW: the clipping boundary has no usable area.").as_ref());
            self.tabs[i].active_cmd = None;
            if let Some(pending) = pending {
                self.commit_undo_delta(i, pending);
            }
            return Some(Task::none());
        }

        let mut viewport = document::entities::Viewport::new();
        viewport.center =
            document::types::Vector3::new((min_x + max_x) / 2.0, (min_y + max_y) / 2.0, 0.0);
        viewport.width = max_x - min_x;
        viewport.height = max_y - min_y;
        viewport.id = 2;
        ocs_model::entities::layout_sheet::show_ucs_icon_at_origin(&mut viewport);
        viewport.clip_boundary_handle = clip_handle;
        viewport.status.non_rectangular_clipping = !clip_handle.is_null();
        let viewport = document::EntityType::Viewport(Box::new(viewport));
        let viewport_handle = if created_boundary {
            self.commit_entity_handle(viewport)
        } else {
            // VIEWPORTLAYER is not for a viewport made from an object: it
            // goes on the current layer.
            let mut viewport = viewport;
            viewport
                .as_entity_mut()
                .set_layer(self.tabs[i].active_layer.clone());
            self.commit_entity_handle_preserve_layer(viewport)
        };
        if let Some(viewport_handle) = viewport_handle {
            if !created_boundary {
                let before = self.tabs[i]
                    .scene
                    .session.document
                    .get_entity(clip_handle)
                    .cloned()
                    .map(std::sync::Arc::new);
                self.tabs[i].scene.record_undo_before(clip_handle, before);
            }
            if let Some(boundary) = self.tabs[i].scene.session.document.get_entity_mut(clip_handle) {
                let common = boundary.common_mut();
                if !common.reactors.contains(&viewport_handle) {
                    common.reactors.push(viewport_handle);
                }
            }
            self.tabs[i]
                .scene
                .bump_entities(&[(clip_handle, crate::scene::ChangeKind::Modified)]);
        }
        self.tabs[i].dirty = true;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        if let Some(pending) = pending {
            self.commit_undo_delta(i, pending);
        }
        None
    }

    pub(super) fn handle_wipeout_from_polyline(
        &mut self,
        handle: Handle,
        erase_source: bool,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        let wipeout = {
            let scene = &self.tabs[i].scene;
            scene
                .entity_belongs_to_active_space(handle)
                .then(|| scene.session.document.get_entity(handle))
                .flatten()
                .and_then(crate::modules::draw::draw::wipeout::wipeout_from_polyline)
        };
        if let Some(wipeout) = wipeout {
            if erase_source {
                return Some(self.apply_cmd_result(CmdResult::Edit(DocumentEdit::ReplaceMany(
                    vec![(handle, Vec::new())],
                    vec![wipeout],
                ))));
            }
            return Some(self.apply_cmd_result(CmdResult::Edit(DocumentEdit::CommitAndExit(wipeout))));
        }
        self.command_line.push_error(
            crate::t!("WIPEOUT Polyline: select a straight, closed, planar 2D polyline with at least 3 non-intersecting vertices.").as_ref(),
        );
        let command = crate::modules::draw::draw::wipeout::WipeoutCommand::new_polyline();
        self.command_line
            .push_info(&crate::command::CadCommand::prompt(&command));
        self.tabs[i].active_cmd = Some(Box::new(command));
        None
    }

    pub(super) fn handle_mview_switch_layout(&mut self, layout: String) -> Task<Message> {
        let i = self.active_tab;
        let task = self.on_layout_switch_preserving_command(layout);
        if let Some(prompt) = self.tabs[i]
            .active_cmd
            .as_ref()
            .map(|command| command.prompt())
        {
            self.command_line.push_info(&prompt);
        }
        task
    }

    pub(super) fn handle_mview_cancel_to_layout(&mut self, layout: String) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.restore_pre_cmd_tangent();
        self.on_layout_switch(layout)
    }

    /// The layers the names in `list` stand for: separated by commas, with
    /// the wildcards `*` and `?`. A name no layer answers to is reported.
    fn layers_named(&mut self, list: &str) -> Vec<Handle> {
        let mut found = Vec::new();
        for name in list.split(',').map(str::trim).filter(|name| !name.is_empty()) {
            let layers = &self.tabs[self.active_tab].scene.session.document.layers;
            let before = found.len();
            found.extend(
                layers
                    .iter()
                    .filter(|layer| crate::io::xref_model::wildcard_match(&layer.name, name))
                    .map(|layer| layer.handle),
            );
            if found.len() == before {
                self.command_line
                    .push_error(crate::tf!("VPLAYER: no layer named \"{name}\".").as_ref());
            }
        }
        let mut seen = rustc_hash::FxHashSet::default();
        found.retain(|handle| seen.insert(*handle));
        found
    }

    pub(crate) fn handle_vp_layer_update(
        &mut self,
        vp_handle: Handle,
        freeze: Vec<String>,
        thaw: Vec<String>,
    ) {
        let freeze = self.layers_named(&freeze.join(","));
        let thaw = self.layers_named(&thaw.join(","));
        let targets = if vp_handle.is_null() {
            self.tabs[self.active_tab].scene.owned_layout_viewport_handles()
        } else {
            vec![vp_handle]
        };
        self.freeze_layers_in(&targets, &freeze, &thaw);
    }

    /// VPLAYER's option on the viewports chosen for it.
    pub(crate) fn handle_vp_layers(
        &mut self,
        viewports: &[Handle],
        action: crate::command::result::VpLayerAction,
        layers: &[String],
    ) {
        use crate::command::result::VpLayerAction;
        let names = layers.join(",");
        if let VpLayerAction::Override(channel, value) = &action {
            self.override_layers_in(viewports, &names, *channel, value);
            return self.show_vplayer_prompt();
        }
        let handles = self.layers_named(&names);
        let document = &self.tabs[self.active_tab].scene.session.document;
        let (freeze, thaw): (Vec<_>, Vec<_>) = handles.into_iter().partition(|handle| match action {
            VpLayerAction::Freeze => true,
            VpLayerAction::Thaw => false,
            // Back to the setting the layer has for new viewports.
            _ => document
                .layers
                .iter()
                .any(|layer| layer.handle == *handle && layer.flags.frozen_in_new_viewport),
        });
        self.freeze_layers_in(viewports, &freeze, &thaw);
    }

    fn show_vplayer_prompt(&mut self) {
        let command = self.tabs[self.active_tab].active_cmd.as_ref();
        if let Some((prompt, options)) = command.map(|c| (c.prompt(), c.options())) {
            self.command_line.push_info(&prompt);
            self.command_line.set_step_options(options);
        }
    }

    fn freeze_layers_in(&mut self, targets: &[Handle], freeze: &[Handle], thaw: &[Handle]) {
        let (frozen_count, thawed_count) = self.update_viewport_layer_freeze(targets, freeze, thaw);
        if frozen_count > 0 {
            self.command_line.push_info(
                crate::tf!("VPLAYER: {frozen_count} layer(s) frozen in viewport.").as_ref(),
            );
        }
        if thawed_count > 0 {
            self.command_line.push_info(
                crate::tf!("VPLAYER: {thawed_count} layer(s) thawed in viewport.").as_ref(),
            );
        }

        // Show updated prompt (command stays active for more operations).
        self.show_vplayer_prompt();
    }

    /// Apply one layer-freeze operation to the named viewports. Capture each
    /// viewport before touching it, and leave a repeated freeze/thaw alone.
    pub(in crate::app) fn update_viewport_layer_freeze(
        &mut self,
        targets: &[Handle],
        freeze: &[Handle],
        thaw: &[Handle],
    ) -> (usize, usize) {
        let i = self.active_tab;
        let scene = &self.tabs[i].scene;
        let thaw: rustc_hash::FxHashSet<_> = thaw.iter().copied().collect();
        let mut seen = rustc_hash::FxHashSet::default();
        let freeze: Vec<_> = freeze.iter().copied()
            .filter(|layer| !thaw.contains(layer) && seen.insert(*layer))
            .collect();
        let mut edits = Vec::new();
        let mut frozen_count = 0;
        let mut thawed_count = 0;
        for &handle in targets {
            let Some(document::EntityType::Viewport(viewport)) = scene.session.document.get_entity(handle) else {
                continue;
            };
            let before: rustc_hash::FxHashSet<_> = viewport.frozen_layers.iter().copied().collect();
            let added: rustc_hash::FxHashSet<_> = freeze.iter().copied()
                .filter(|layer| !before.contains(layer)).collect();
            let removed: rustc_hash::FxHashSet<_> = thaw.intersection(&before).copied().collect();
            if added.is_empty() && removed.is_empty() {
                continue;
            }
            let mut after = viewport.frozen_layers.clone();
            after.retain(|layer| !removed.contains(layer));
            after.extend(freeze.iter().copied().filter(|layer| added.contains(layer)));
            frozen_count += added.len();
            thawed_count += removed.len();
            edits.push((handle, after, added, removed));
        }
        if edits.is_empty() {
            return (0, 0);
        }

        let undo = self.begin_undo(i, "VPLAYER", edits.len(), true);
        let tab = &mut self.tabs[i];
        for (handle, after, _, _) in &mut edits {
            let before = tab.scene.session.document.get_entity_arc(*handle);
            tab.scene.record_undo_before(*handle, before);
            if let Some(document::EntityType::Viewport(viewport)) = tab.scene.session.document.get_entity_mut(*handle) {
                viewport.frozen_layers = std::mem::take(after);
            }
        }
        // Update the affected cells in place, keeping the layer panel's rows,
        // selection and per-viewport style overrides.
        for (handle, _, added, removed) in edits {
            let Some(column) = tab.layers.vp_cols.iter().position(|col| col.handle == handle) else {
                continue;
            };
            for row in &mut tab.layers.layers {
                let Some(layer) = tab.scene.session.document.layers.get(&row.name) else {
                    continue;
                };
                if let Some(cell) = row.vp_frozen.get_mut(column) {
                    if added.contains(&layer.handle) {
                        *cell = true;
                    } else if removed.contains(&layer.handle) {
                        *cell = false;
                    }
                }
            }
            let exceptions = tab.scene.view_template_exceptions(handle).layers;
            let layers = &tab.scene.session.document.layers;
            tab.layers.mark_exceptions(column, layers, &exceptions);
        }
        tab.scene.invalidate_view_visibility();
        tab.dirty = true;
        if let Some(undo) = undo {
            self.commit_undo_delta(i, undo);
        }
        self.refresh_view_template_rows();
        (frozen_count, thawed_count)
    }

    pub(in crate::app) fn handle_vp_layer_override(
        &mut self,
        vp_handle: Handle,
        layer: &str,
        channel: crate::command::VpOverrideChannel,
        value: &str,
    ) {
        let i = self.active_tab;
        let target_handles: Vec<Handle> = if vp_handle == document::Handle::NULL {
            let block_handle = self.tabs[i].scene.current_layout_block_handle_pub();
            self.tabs[i]
                .scene
                .session.document
                .entities()
                .filter(|e| {
                    e.common().owner_handle == block_handle
                        && matches!(e, document::EntityType::Viewport(_))
                })
                .map(|e| e.common().handle)
                .collect()
        } else {
            vec![vp_handle]
        };
        self.override_layers_in(&target_handles, layer, channel, value);
    }

    fn override_layers_in(
        &mut self,
        target_handles: &[Handle],
        layer: &str,
        channel: crate::command::VpOverrideChannel,
        value: &str,
    ) {
        let i = self.active_tab;
        let layer_handles = self.layers_named(layer);
        if layer_handles.is_empty() {
            return;
        }
        if target_handles.is_empty() {
            self.command_line.push_error(
                crate::t!("VPLAYER: no viewport to apply the override to.").as_ref(),
            );
            return;
        }

        // Validate once before starting undo: all values must parse before
        // anything is written.
        let valid = self.vp_override_value_is_valid(i, channel, value);
        if !valid {
            self.command_line.push_error(
                crate::tf!(
                    "VPLAYER: \"{}\" is not valid — nothing was written.",
                    value
                )
                .as_ref(),
            );
            return;
        }

        self.push_undo_snapshot(i, "VPLAYER");
        let mut changed = rustc_hash::FxHashSet::default();
        let pairs = target_handles
            .iter()
            .flat_map(|target| layer_handles.iter().map(move |layer| (target, *layer)));
        for (target_handle, layer_handle) in pairs {
            let ok = self.write_vp_layer_override(i, channel, value, layer_handle, *target_handle);
            if ok {
                changed.insert(*target_handle);
            }
        }
        let changed = changed.len();
        if changed > 0 {
            self.tabs[i].dirty = true;
            // Only what those layers reach redraws: a full bump dropped every
            // memo and the dependency index (~1 s on a large drawing).
            let names: Vec<String> = self.tabs[i]
                .scene
                .session
                .document
                .layers
                .iter()
                .filter(|layer| layer_handles.contains(&layer.handle))
                .map(|layer| layer.name.clone())
                .collect();
            self.tabs[i].scene.invalidate_layer_dependencies(&names);
            let doc_layers = self.tabs[i].scene.session.document.layers.clone();
            let vp_info = self.tabs[i].scene.viewport_list();
            self.tabs[i]
                .layers
                .sync_with_viewports(&doc_layers, vp_info);
            self.refresh_view_template_rows();
            self.command_line.push_info(
                crate::tf!("VPLAYER: override written for {changed} viewport(s).").as_ref(),
            );
        }
    }

    /// Whether `value` can be written to `channel` of a layer in a viewport.
    fn vp_override_value_is_valid(
        &self,
        i: usize,
        channel: crate::command::VpOverrideChannel,
        value: &str,
    ) -> bool {
        use crate::command::VpOverrideChannel;
        match channel {
            VpOverrideChannel::Color => parse_override_color(value)
                .and_then(|color| crate::scene::view::render::pack_layer_override_color(&color))
                .is_some(),
            VpOverrideChannel::Linetype => self.tabs[i]
                .scene
                .session.document
                .line_types
                .iter()
                .any(|lt| lt.name.eq_ignore_ascii_case(value)),
            VpOverrideChannel::Alpha => value
                .trim_end_matches('%')
                .trim()
                .parse::<f64>()
                .map(|p| (0.0..=90.0).contains(&p))
                .unwrap_or(false),
            VpOverrideChannel::Lineweight => {
                crate::ui::window::attman_dialog::parse_lineweight(value).is_some()
            }
        }
    }

    /// Write `value` to `channel` of `layer` in viewport `target`; `true` when
    /// the drawing took it.
    fn write_vp_layer_override(
        &mut self,
        i: usize,
        channel: crate::command::VpOverrideChannel,
        value: &str,
        layer: Handle,
        target: Handle,
    ) -> bool {
        use crate::command::VpOverrideChannel;
        use document::objects::{KnownXRecordKind as Kind, XRecordValue as Value};
        match channel {
            VpOverrideChannel::Color => {
                let Some(color) = parse_override_color(value) else {
                    return false;
                };
                let Some(packed) = crate::scene::view::render::pack_layer_override_color(&color)
                else {
                    return false;
                };
                self.tabs[i].scene.session.document.set_layer_viewport_override(
                    layer,
                    Kind::LayerViewportColorOverride,
                    target,
                    Value::Int32(packed),
                )
            }
            VpOverrideChannel::Linetype => {
                let Some(line_type) = self
                    .tabs[i]
                    .scene
                    .session.document
                    .line_types
                    .iter()
                    .find(|lt| lt.name.eq_ignore_ascii_case(value))
                    .map(|lt| lt.handle)
                else {
                    return false;
                };
                self.tabs[i].scene.session.document.set_layer_viewport_override(
                    layer,
                    Kind::LayerViewportLinetypeOverride,
                    target,
                    Value::Handle(line_type),
                )
            }
            VpOverrideChannel::Lineweight => {
                let Some(line_weight) =
                    crate::ui::window::attman_dialog::parse_lineweight(value)
                else {
                    return false;
                };
                self.tabs[i].scene.session.document.set_layer_viewport_override(
                    layer,
                    Kind::LayerViewportLineweightOverride,
                    target,
                    Value::Int32(line_weight.value() as i32),
                )
            }
            VpOverrideChannel::Alpha => {
                let percent = value.trim_end_matches('%').trim().parse::<f64>().unwrap_or(0.0);
                let alpha = (percent * 2.55).round() as u32;
                let packed = 0x0200_0000u32 | (255 - alpha);
                self.tabs[i].scene.session.document.set_layer_viewport_override(
                    layer,
                    Kind::LayerViewportAlphaOverride,
                    target,
                    Value::Int32(packed as i32),
                )
            }
        }
    }

    pub(in crate::app) fn handle_zoom_to_window(&mut self, p1: glam::DVec3, p2: glam::DVec3) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.tabs[i].scene.remember_current_view();
        self.tabs[i]
            .scene
            .zoom_to_window(p1, p2);
        self.command_line
            .push_output(crate::t!("Zoom Window").as_ref());
    }

    /// MVSETUP Scale viewports: each picked layout viewport shows the model
    /// at `factor` paper units per model unit. One undo step.
    pub(in crate::app) fn handle_scale_viewports(&mut self, handles: Vec<Handle>, factor: f64) {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        let handles: Vec<Handle> = handles
            .into_iter()
            .filter(|handle| {
                // The sheet viewport is told by the layout's stored order, not
                // by its number: some drawings number it 2.
                matches!(
                    self.tabs[i].scene.session.document.get_entity(*handle),
                    Some(document::EntityType::Viewport(_))
                ) && !self.tabs[i].scene.is_sheet_viewport_handle(*handle)
            })
            .collect();
        if handles.is_empty() {
            return;
        }
        self.push_undo_snapshot(i, "MVSETUP");
        for handle in handles {
            self.tabs[i]
                .scene
                .set_viewport_scale_factor_for(handle, factor);
        }
        self.tabs[i].dirty = true;
    }

    /// Turn the active view about its line of sight so the drawing shows
    /// `twist` radians counter-clockwise from its untwisted orientation.
    pub(in crate::app) fn handle_twist_view(&mut self, twist: f64) {
        let i = self.active_tab;
        self.tabs[i].scene.remember_current_view();
        let set = |camera: &mut crate::scene::view::camera::Camera| {
            // The drawing turns one way when the camera rolls the other.
            camera.roll_by(-twist as f32 - camera.roll());
        };
        if self.tabs[i].scene.session.active_viewport.is_some() {
            self.tabs[i].scene.mutate_active_viewport_camera(set);
        } else {
            set(&mut self.tabs[i].scene.view_state.camera.borrow_mut());
        }
        self.tabs[i].scene.epochs.camera_generation += 1;
        if let Some(prompt) = self.tabs[i].active_cmd.as_ref().map(|c| c.prompt()) {
            self.command_line.push_info(&prompt);
        }
    }

    pub(super) fn handle_set_plot_window(&mut self, p1: glam::DVec3, p2: glam::DVec3) {
        let i = self.active_tab;
        let layout_name = self.tabs[i].scene.session.current_layout.clone();
        if layout_name == "Model" {
            // Model space: remember the window, in the view's own axes, for
            // the plot dialog.
            let view = self.model_plot_view();
            let (p1, p2) = (view.place(p1), view.place(p2));
            let x0 = p1.x.min(p2.x);
            let y0 = p1.y.min(p2.y);
            let x1 = p1.x.max(p2.x);
            let y1 = p1.y.max(p2.y);
            self.plot_ui.plot_window = Some((x0, y0, x1, y1));
            self.plot_ui.plot_dialog.window = self.plot_ui.plot_window;
            self.command_line.push_output(
                crate::tf!("Plot window: {x0:.2},{y0:.2} to {x1:.2},{y1:.2}").as_ref(),
            );
            // Pick window closed the plot dialog so the viewport could
            // receive the two clicks — bring the dialog back with the
            // window now active.
            self.plot_ui.plot_dialog.area = "Window".to_string();
            // Remember the pick immediately, like the printer choice.
            self.save_config();
            self.active_modal = Some(super::super::ModalKind::Plot);
        } else {
            // PLOTWINDOW always describes the plotted layout. In MSPACE
            // the command points are model coordinates, so map them back
            // through the active floating viewport first.
            let p1 = self.tabs[i].scene.model_to_paper(p1);
            let p2 = self.tabs[i].scene.model_to_paper(p2);
            let x1 = p1.x.min(p2.x);
            let y1 = p1.y.min(p2.y);
            let x2 = p1.x.max(p2.x);
            let y2 = p1.y.max(p2.y);
            self.plot_ui.plot_window = Some((x1, y1, x2, y2));
            self.plot_ui.plot_dialog.window = self.plot_ui.plot_window;
            self.command_line.push_output(
                crate::tf!("Plot window: {x1:.2},{y1:.2} to {x2:.2},{y2:.2}").as_ref(),
            );
            self.plot_ui.plot_dialog.area = "Window".to_string();
            self.save_config();
            self.active_modal = Some(super::super::ModalKind::Plot);
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
    }

    pub(super) fn handle_quick_print(&mut self, handles: Vec<Handle>) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        self.on_quick_print_handles(handles)
    }
}

/// Parse a colour argument for a VPLAYER override. Accepts the named
/// palette ("Red", "ByLayer", …), a bare ACI index, "Color N" and an
/// "R,G,B" triple, matching how the command line parses colours elsewhere.
fn parse_override_color(text: &str) -> Option<document::types::Color> {
    crate::entities::table::parse_cell_color(text).or_else(|| {
        text.trim()
            .parse::<u8>()
            .ok()
            .filter(|n| (1..=255).contains(n))
            .map(document::types::Color::Index)
    })
}

/// Paper-space extents of a viewport clip boundary: exact for lines, arcs
/// and circles (bulges included), else from its outline.
fn clip_boundary_extents(
    scene: &crate::scene::Scene,
    clip: Handle,
) -> Option<([f64; 2], [f64; 2])> {
    let exact = scene
        .session.document
        .get_entity(clip)
        .and_then(crate::entities::curve::entity_curve_xy)
        .and_then(|curve| ocs_geom::geom2d::analytic_curve_bounds(&[curve]));
    if exact.is_some() {
        return exact;
    }
    let polygon = scene.clip_boundary_polygon(clip, 0.0);
    polygon
        .iter()
        .filter(|p| p[0].is_finite() && p[1].is_finite())
        .fold(None, |bounds: Option<([f64; 2], [f64; 2])>, p| {
            let (x, y) = (p[0] as f64, p[1] as f64);
            Some(match bounds {
                Some((lo, hi)) => ([lo[0].min(x), lo[1].min(y)], [hi[0].max(x), hi[1].max(y)]),
                None => ([x, y], [x, y]),
            })
        })
}
