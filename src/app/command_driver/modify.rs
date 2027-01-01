use super::*;
use crate::command::result::DocumentEdit;

const KEEPS_ONE_BOUNDARY: &str = "HATCHEDIT: a hatch keeps at least one boundary.";

impl OpenCADStudio {
    pub(super) fn handle_lengthen_entity(
        &mut self,
        handle: Handle,
        pick_pt: glam::DVec3,
        mode: crate::modules::draw::modify::lengthen::LenMode,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        if self.reject_locked_edit(i, handle) {
            return Some(Task::none());
        }
        use crate::modules::draw::modify::lengthen::lengthen_entity;
        let result = self.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .and_then(|e| lengthen_entity(e, pick_pt.as_vec3(), &mode));
        match result {
            Some(new_entity) => {
                let label = self.history_label_from_active_cmd(i, "LENGTHEN");
                self.push_undo_snapshot(i, label);
                self.replace_command_entity(i, handle, vec![new_entity]);
                self.tabs[i].dirty = true;
                self.command_line
                    .push_output(crate::t!("LENGTHEN: applied.").as_ref());
                self.refresh_properties();
            }
            None => {
                self.command_line
                    .push_error(crate::t!("LENGTHEN: entity type not supported.").as_ref());
            }
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        None
    }

    pub(super) fn handle_divide_entity(
        &mut self,
        handle: Handle,
        n: usize,
        marker: Option<crate::command::CurveMarker>,
    ) {
        let i = self.active_tab;
        use crate::modules::draw::inquiry::divide::divide_entity;
        let pts = self.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .map(|e| divide_entity(e, n, marker.as_ref()))
            .unwrap_or_default();
        let count = pts.len();
        if count > 0 {
            self.push_undo_snapshot(i, "DIVIDE");
            let layer = self.tabs[i].active_layer.clone();
            let markers = pts
                .into_iter()
                .map(|mut p| {
                    p.as_entity_mut().set_layer(layer.clone());
                    p
                })
                .collect();
            self.tabs[i].scene.add_entities(markers);
            self.tabs[i].dirty = true;
            self.command_line
                .push_output(crate::tf!("DIVIDE: {count} marker(s) placed.").as_ref());
        } else {
            self.command_line
                .push_error(crate::t!("DIVIDE: entity type not supported or N < 2.").as_ref());
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
    }

    pub(super) fn handle_measure_entity(&mut self, result: CmdResult) {
        let i = self.active_tab;
        let CmdResult::Edit(DocumentEdit::MeasureEntity {
            handle,
            segment_length,
            pick_point,
            marker,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        use crate::modules::draw::inquiry::divide::measure_entity;
        let pts = self.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .map(|e| measure_entity(e, segment_length, pick_point, marker.as_ref()))
            .unwrap_or_default();
        let count = pts.len();
        if count > 0 {
            self.push_undo_snapshot(i, "MEASURE");
            let layer = self.tabs[i].active_layer.clone();
            let markers = pts
                .into_iter()
                .map(|mut p| {
                    p.as_entity_mut().set_layer(layer.clone());
                    p
                })
                .collect();
            self.tabs[i].scene.add_entities(markers);
            self.tabs[i].dirty = true;
            self.command_line
                .push_output(crate::tf!("MEASURE: {count} marker(s) placed.").as_ref());
        } else {
            self.command_line
                .push_output(crate::t!("MEASURE: 0 markers placed.").as_ref());
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
    }

    pub(super) fn handle_pedit_op(
        &mut self,
        handle: Handle,
        op: crate::modules::draw::modify::pedit::PeditOp,
    ) -> Task<Message> {
        let i = self.active_tab;
        self.apply_pedit_result(i, handle, op)
    }

    pub(super) fn handle_join_to_source(
        &mut self,
        source: Handle,
        handles: Vec<Handle>,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        if self.reject_locked_edit(i, source) {
            return Some(Task::none());
        }
        let joined = self.tabs[i]
            .scene
            .session.document
            .get_entity(source)
            .and_then(|entity| {
                let candidates: Vec<_> = handles
                    .iter()
                    .filter(|handle| {
                        **handle != source && !self.tabs[i].scene.is_layer_locked(**handle)
                    })
                    .filter_map(|handle| {
                        self.tabs[i]
                            .scene
                            .session.document
                            .get_entity(*handle)
                            .map(|entity| (*handle, entity))
                    })
                    .collect();
                crate::modules::draw::modify::join::join_to_source(entity, &candidates)
            });
        let line_source = matches!(
            self.tabs[i].scene.session.document.get_entity(source),
            Some(document::EntityType::Line(_))
        );
        if let Some((replacement, consumed)) = joined {
            self.push_undo_snapshot(i, "JOIN");
            if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(source) {
                *entity = replacement;
            }
            self.tabs[i].scene.erase_entities(&consumed);
            self.tabs[i].scene.refresh_fill_model(source);
            self.tabs[i]
                .scene
                .bump_entities(&[(source, crate::scene::ChangeKind::Modified)]);
            self.tabs[i].dirty = true;
            let count = consumed.len();
            let message = match self.tabs[i].scene.session.document.get_entity(source) {
                Some(document::EntityType::Arc(_) | document::EntityType::Ellipse(_)) if count == 1 => {
                    crate::tf!("{count} arc joined to source")
                }
                Some(document::EntityType::Arc(_) | document::EntityType::Ellipse(_)) => {
                    crate::tf!("{count} arcs joined to source")
                }
                Some(document::EntityType::Line(_)) if line_source && count == 1 => {
                    crate::tf!("{count} line joined to source")
                }
                Some(document::EntityType::Line(_)) if line_source => {
                    crate::tf!("{count} lines joined to source")
                }
                _ => crate::tf!("{count} segments added to polyline"),
            };
            self.command_line.push_output(message.as_ref());
            self.refresh_properties();
        } else {
            self.command_line
                .push_info("JOIN: no compatible objects joined to source.");
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        None
    }

    pub(super) fn handle_join_entities(&mut self, handles: Vec<Handle>) -> Option<Task<Message>> {
        let i = self.active_tab;
        if let Some(handle) = handles
            .iter()
            .find(|handle| self.tabs[i].scene.is_layer_locked(**handle))
        {
            self.reject_locked_edit(i, *handle);
            return Some(Task::none());
        }
        use crate::modules::draw::modify::join::join_entities;
        let pairs: Vec<_> = handles
            .iter()
            .filter_map(|&h| self.tabs[i].scene.session.document.get_entity(h).map(|e| (h, e)))
            .collect();
        let discarded_note = |discarded: usize| match discarded {
            0 => String::new(),
            1 => crate::t!(", 1 object discarded from the operation").into_owned(),
            count => crate::tf!(", {count} objects discarded from the operation").into_owned(),
        };
        match join_entities(&pairs) {
            Some((to_remove, merged)) => {
                // The reference's summary: what went in and what came out.
                let count_in = to_remove.len();
                let joined: Vec<&document::EntityType> = pairs
                    .iter()
                    .filter(|(h, _)| to_remove.contains(h))
                    .map(|(_, e)| *e)
                    .collect();
                let all = |test: fn(&document::EntityType) -> bool| joined.iter().all(|e| test(e));
                let polylines = joined
                    .iter()
                    .filter(|e| {
                        matches!(
                            e,
                            document::EntityType::LwPolyline(_)
                                | document::EntityType::Polyline2D(_)
                        )
                    })
                    .count();
                let summary = match (merged.as_slice(), merged.len()) {
                    ([document::EntityType::Line(_)], _)
                        if all(|e| matches!(e, document::EntityType::Line(_))) =>
                    {
                        crate::tf!("{count_in} lines joined into 1 line").into_owned()
                    }
                    ([document::EntityType::Arc(_)], _)
                        if all(|e| matches!(e, document::EntityType::Arc(_))) =>
                    {
                        crate::tf!("{count_in} arcs joined into 1 arc").into_owned()
                    }
                    ([document::EntityType::Ellipse(_)], _)
                        if all(|e| matches!(e, document::EntityType::Ellipse(_))) =>
                    {
                        crate::tf!("{count_in} arcs joined into 1 arc").into_owned()
                    }
                    (_, 1) if polylines > 0 => {
                        let count = count_in - polylines;
                        if count == 1 {
                            crate::t!("1 segment joined into 1 polyline").into_owned()
                        } else {
                            crate::tf!("{count} segments joined into 1 polyline").into_owned()
                        }
                    }
                    (_, 1) => crate::tf!("{count_in} objects converted to 1 polyline").into_owned(),
                    (_, count) => {
                        crate::tf!("{count_in} objects converted to {count} polylines").into_owned()
                    }
                } + &discarded_note(pairs.len() - count_in);
                let label = self.history_label_from_active_cmd(i, "JOIN");
                self.push_undo_snapshot(i, label);
                // Each result of the same type is the first object of its
                // chain, extended.
                let kept: Vec<Handle> = merged.iter().map(|e| e.common().handle).collect();
                let consumed: Vec<Handle> = to_remove
                    .into_iter()
                    .filter(|handle| !kept.contains(handle))
                    .collect();
                self.tabs[i].scene.erase_entities(&consumed);
                for entity in merged {
                    let handle = entity.common().handle;
                    self.replace_command_entity(i, handle, vec![entity]);
                }
                self.tabs[i].dirty = true;
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.restore_pre_cmd_tangent();
                self.command_line.push_output(&summary);
                self.refresh_properties();
            }
            None => {
                let count = pairs.len();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.tabs[i].scene.clear_preview_wire();
                self.restore_pre_cmd_tangent();
                self.command_line.push_output(
                    crate::tf!("0 objects joined, {count} objects discarded from the operation")
                        .as_ref(),
                );
            }
        }
        None
    }

    pub(super) fn handle_break_entity(
        &mut self,
        handle: Handle,
        p1: glam::DVec3,
        p2: glam::DVec3,
    ) -> Option<Task<Message>> {
        let i = self.active_tab;
        if self.reject_locked_edit(i, handle) {
            return Some(Task::none());
        }
        use crate::modules::draw::modify::break_cmd::break_entity;
        let up = self.tabs[i].ucs_xform().axes().3;
        let replacement = self.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .and_then(|e| break_entity(e, p1, p2, up));
        match replacement {
            Some(frags) => {
                let unchanged = frags.len() == 1
                    && self.tabs[i]
                        .scene
                        .session.document
                        .get_entity(handle)
                        .is_some_and(|original| {
                            let mut fragment = frags[0].clone();
                            fragment.common_mut().handle = handle;
                            &fragment == original
                        });
                if unchanged {
                    self.tabs[i].active_cmd = None;
                    self.tabs[i].snap_result = None;
                    self.tabs[i].scene.clear_preview_wire();
                    self.restore_pre_cmd_tangent();
                    self.command_line.push_output("BREAK: no geometry changed.");
                    return Some(Task::none());
                }
                let label = self.history_label_from_active_cmd(i, "BREAK");
                self.push_undo_snapshot(i, label);
                let count = frags.len();
                self.replace_command_entity(i, handle, frags);
                self.tabs[i].dirty = true;
                self.tabs[i].scene.clear_preview_wire();
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.restore_pre_cmd_tangent();
                self.command_line
                    .push_output(crate::tf!("BREAK: {} fragment(s).", count).as_ref());
                self.refresh_properties();
            }
            None => {
                self.tabs[i].active_cmd = None;
                self.tabs[i].snap_result = None;
                self.tabs[i].scene.clear_preview_wire();
                self.restore_pre_cmd_tangent();
                self.command_line
                    .push_error(crate::t!("BREAK: entity type not supported.").as_ref());
            }
        }
        None
    }

    pub(super) fn handle_hatchedit_apply(&mut self, result: CmdResult) -> Option<Task<Message>> {
        let i = self.active_tab;
        let CmdResult::Edit(DocumentEdit::HatcheditApply {
            handle,
            name,
            scale,
            angle,
            operation,
        }) = result
        else {
            unreachable!("router only routes the matching variant");
        };
        if self.reject_locked_edit(i, handle) {
            return Some(Task::none());
        }
        if !matches!(
            self.tabs[i].scene.session.document.get_entity(handle),
            Some(document::EntityType::Hatch(_))
        ) {
            self.command_line
                .push_error(crate::t!("HATCHEDIT: hatch entity not found.").as_ref());
        } else {
            use crate::command::HatchEditOperation;
            let pattern = HatchPatternChoice { name, scale, angle };
            let edited = match operation {
                HatchEditOperation::PickBoundary { select } => {
                    self.pick_hatch_boundary(handle, select);
                    return Some(Task::none());
                }
                HatchEditOperation::BeginAssociate => {
                    self.ask_hatch_association(i, handle, pattern);
                    return Some(Task::none());
                }
                HatchEditOperation::DrawOrderBoundary { above } => {
                    return Some(self.order_hatch_by_boundary(i, handle, above));
                }
                HatchEditOperation::DrawOrderFront => {
                    return Some(self.order_hatch(i, handle, "DRAWORDER FRONT"));
                }
                HatchEditOperation::DrawOrderBack => {
                    return Some(self.order_hatch(i, handle, "DRAWORDER BACK"));
                }
                HatchEditOperation::Appearance {
                    color,
                    layer,
                    transparency,
                } => {
                    self.push_undo_snapshot(i, "HATCHEDIT");
                    self.set_hatch_appearance(i, handle, color, layer, transparency)
                }
                HatchEditOperation::Update {
                    origin,
                    store_origin,
                    disassociate,
                    style,
                    annotative,
                } => {
                    self.push_undo_snapshot(i, "HATCHEDIT");
                    let stored = match origin {
                        Some((x, y)) if store_origin => self.store_hatch_origin(i, x, y),
                        _ => true,
                    };
                    if stored {
                        if let Some(document::EntityType::Hatch(hatch)) =
                            self.tabs[i].scene.session.document.get_entity_mut(handle)
                        {
                            pattern.apply_to(hatch);
                            if let Some((x, y)) = origin {
                                hatch.set_pattern_origin(document::types::Vector2::new(x, y));
                            }
                            if disassociate {
                                for path in &mut hatch.paths {
                                    path.boundary_handles.clear();
                                    path.flags.set_external(false);
                                }
                                hatch.is_associative = false;
                            }
                            if let Some(style) = style {
                                hatch.style = style;
                            }
                        }
                        self.finish_hatch_update(i, handle, annotative);
                    }
                    stored
                }
                HatchEditOperation::AddBoundaries(handles) => {
                    self.push_undo_snapshot(i, "HATCHEDIT");
                    self.tabs[i]
                        .scene
                        .edit_hatch_boundary_handles(handle, &handles, true);
                    true
                }
                HatchEditOperation::RemoveBoundaries(handles) => {
                    self.push_undo_snapshot(i, "HATCHEDIT");
                    self.tabs[i]
                        .scene
                        .edit_hatch_boundary_handles(handle, &handles, false);
                    true
                }
                HatchEditOperation::AssociatePaths(paths) => {
                    self.push_undo_snapshot(i, "HATCHEDIT");
                    self.associate_hatch_paths(i, handle, paths)
                }
                HatchEditOperation::RecreateBoundary { associate, region } => {
                    self.push_undo_snapshot(i, "HATCHEDIT");
                    self.recreate_hatch_boundary(i, handle, associate, region)
                }
                HatchEditOperation::Separate => {
                    self.push_undo_snapshot(i, "HATCHEDIT");
                    let pieces = self.tabs[i].scene.separate_hatch(handle);
                    self.report_separated(pieces.len());
                    true
                }
            };
            if !edited {
                return Some(Task::none());
            }
            self.tabs[i].dirty = true;
            self.command_line
                .push_output(crate::t!("HATCHEDIT: hatch updated.").as_ref());
            // The hatch can stay selected: its area and loops changed.
            self.refresh_properties();
        }
        self.tabs[i].active_cmd = None;
        self.tabs[i].snap_result = None;
        self.tabs[i].scene.clear_preview_wire();
        self.restore_pre_cmd_tangent();
        None
    }

    /// Ask for the objects that hatch `handle` is to follow.
    fn ask_hatch_association(&mut self, i: usize, handle: Handle, pattern: HatchPatternChoice) {
        use crate::command::CadCommand;
        let associative = matches!(self.tabs[i].scene.session.document.get_entity(handle),Some(document::EntityType::Hatch(h)) if h.is_associative);
        if associative {
            self.command_line
                .push_info("HATCHEDIT: hatch is already associative.");
            self.tabs[i].active_cmd = None;
        } else {
            let (plane, sources) = self.hatch_boundary_sources(i, handle);
            let command =
                crate::modules::draw::draw::hatchedit::HatcheditCommand::for_association(
                    handle,
                    pattern.name,
                    pattern.scale,
                    pattern.angle,
                    plane,
                    sources,
                );
            self.tabs[i].scene.session.deselect_all();
            self.command_line.push_info(&command.prompt());
            self.tabs[i].active_cmd = Some(Box::new(command));
        }
    }

    /// Put hatch `handle` above or under the objects that bound it.
    fn order_hatch_by_boundary(&mut self, i: usize, handle: Handle, above: bool) -> Task<Message> {
        let references: Vec<_> = match self.tabs[i].scene.session.document.get_entity(handle) {
            Some(document::EntityType::Hatch(h)) => h
                .paths
                .iter()
                .flat_map(|p| p.boundary_handles.iter())
                .filter(|h| self.tabs[i].scene.session.document.get_entity(**h).is_some())
                .map(|h| format!("{:X}", h.value()))
                .collect(),
            _ => Vec::new(),
        };
        self.tabs[i].active_cmd = None;
        if references.is_empty() {
            self.command_line
                .push_info("HATCHEDIT: no associated boundary objects.");
            return Task::none();
        }
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.select_entity(handle, false);
        let command = format!(
            "DRAWORDER {} {}",
            if above { "ABOVE" } else { "UNDER" },
            references.join(" ")
        );
        self.dispatch_families(&command, i).unwrap_or_else(Task::none)
    }

    /// Run the draw order `command` on hatch `handle`.
    fn order_hatch(&mut self, i: usize, handle: Handle, command: &str) -> Task<Message> {
        self.tabs[i].scene.session.deselect_all();
        self.tabs[i].scene.select_entity(handle, false);
        self.tabs[i].active_cmd = None;
        self.dispatch_families(command, i).unwrap_or_else(Task::none)
    }

    /// Take back the undo entry of a hatch edit that cannot be made, and say
    /// why. Always `false`: the edit is over.
    fn refuse_hatch_edit(&mut self, i: usize, reason: &str) -> bool {
        self.discard_last_undo_entry(i);
        self.command_line.push_error(reason);
        false
    }

    /// Colour, layer and transparency of hatch `handle`; `false` when the layer
    /// does not exist.
    fn set_hatch_appearance(
        &mut self,
        i: usize,
        handle: Handle,
        color: Option<document::types::Color>,
        layer: Option<String>,
        transparency: Option<document::types::Transparency>,
    ) -> bool {
        let layer = layer.map(|name| {
            if name == "." {
                self.tabs[i].active_layer.clone()
            } else {
                name
            }
        });
        if layer
            .as_ref()
            .is_some_and(|name| self.tabs[i].scene.session.document.layers.get(name).is_none())
        {
            return self.refuse_hatch_edit(i, "HATCHEDIT: layer not found.");
        }
        if let Some(entity) = self.tabs[i].scene.session.document.get_entity_mut(handle) {
            let common = entity.common_mut();
            if let Some(value) = color {
                common.color = value;
                common.color_name = None;
                common.color_book_handle = None;
            }
            if let Some(value) = layer {
                common.layer = value;
            }
            if let Some(value) = transparency {
                common.transparency = value;
            }
        }
        self.tabs[i].scene.refresh_fill_model(handle);
        self.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        self.refresh_properties();
        true
    }

    /// Make `x`, `y` the drawing's origin of new hatches.
    fn store_hatch_origin(&mut self, i: usize, x: f64, y: f64) -> bool {
        self.tabs[i].scene.session.document.set_hatch_origin([x, y])
            || self.refuse_hatch_edit(i, "HATCHEDIT: cannot store default origin.")
    }

    /// Turn hatch `handle` annotative or not, when asked, and redraw it.
    fn finish_hatch_update(&mut self, i: usize, handle: Handle, annotative: Option<bool>) {
        if let Some(value) = annotative {
            crate::scene::annotative::set_entity_annotative(
                &mut self.tabs[i].scene.session.document,
                handle,
                value,
            );
            if value {
                if let Some(scale_handle) =
                    self.tabs[i].scene.creation_annotation_scale_handle()
                {
                    crate::scene::annotative::create_annotation_context(
                        &mut self.tabs[i].scene.session.document,
                        handle,
                        scale_handle,
                    );
                }
            }
        }
        self.tabs[i].scene.refresh_fill_model(handle);
        self.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
    }

    /// Let hatch `handle` follow the objects of `paths`; `false` when one of
    /// them is gone.
    fn associate_hatch_paths(
        &mut self,
        i: usize,
        handle: Handle,
        paths: Vec<document::entities::BoundaryPath>,
    ) -> bool {
        if paths.is_empty()
            || paths.iter().any(|path| {
                path.boundary_handles.is_empty()
                    || path.boundary_handles.iter().any(|source| {
                        self.tabs[i].scene.session.document.get_entity(*source).is_none()
                    })
            })
        {
            return self.refuse_hatch_edit(
                i,
                "HATCHEDIT: associated boundary is no longer available.",
            );
        }
        self.tabs[i].scene.replace_hatch_association(handle, paths);
        true
    }

    /// Draw the boundary of hatch `handle` again, as regions or polylines, and
    /// let the hatch follow it when `associate`; `false` when it cannot be drawn.
    fn recreate_hatch_boundary(
        &mut self,
        i: usize,
        handle: Handle,
        associate: bool,
        region: bool,
    ) -> bool {
        let source = self.tabs[i].scene.session.document.get_entity(handle).cloned();
        if let Some(document::EntityType::Hatch(source)) = source {
            let storage =
                crate::entities::curve::ocs_plane(source.normal, source.elevation);
            let plane = crate::command::WorkingPlane::new(
                glam::DVec3::from_array(storage.origin),
                glam::DVec3::from_array(storage.x_axis),
                glam::DVec3::from_array(storage.y_axis),
            );
            let boundary = if region {
                region_boundary(&source, plane)
            } else {
                polyline_boundary(&source, plane)
            };
            let Some((entities, path_groups)) = boundary else {
                return self.refuse_hatch_edit(
                    i,
                    if region {
                        "HATCHEDIT: boundary cannot form a region."
                    } else {
                        "HATCHEDIT: boundary cannot form a polyline."
                    },
                );
            };
            let mut path_handles = vec![None; source.paths.len()];
            for (entity, paths) in entities.into_iter().zip(path_groups) {
                if let Some(boundary) = self.commit_entity_handle(entity) {
                    for path in paths {
                        if let Some(slot) = path_handles.get_mut(path) {
                            *slot = Some(boundary);
                        }
                    }
                }
            }
            if associate {
                if let Some(document::EntityType::Hatch(hatch)) =
                    self.tabs[i].scene.session.document.get_entity_mut(handle)
                {
                    for (path, boundary) in
                        hatch.paths.iter_mut().zip(path_handles.iter().copied())
                    {
                        if let Some(boundary) = boundary {
                            path.boundary_handles = vec![boundary];
                            path.flags.set_external(true);
                        }
                    }
                    hatch.is_associative = path_handles.iter().all(Option::is_some);
                }
            }
            self.tabs[i]
                .scene
                .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        }
        true
    }

    /// The plane of hatch `handle`, and the objects in it that can bound it.
    fn hatch_boundary_sources(
        &self,
        i: usize,
        handle: Handle,
    ) -> (
        crate::command::WorkingPlane,
        rustc_hash::FxHashMap<Handle, crate::scene::BoundarySource>,
    ) {
        let plane = match self.tabs[i].scene.session.document.get_entity(handle) {
            Some(document::EntityType::Hatch(h)) => {
                let storage = crate::entities::curve::ocs_plane(h.normal, h.elevation);
                crate::command::WorkingPlane::new(
                    glam::DVec3::from_array(storage.origin),
                    glam::DVec3::from_array(storage.x_axis),
                    glam::DVec3::from_array(storage.y_axis),
                )
            }
            _ => self.tabs[i].ucs_xform().working_plane(),
        };
        let mut sources = self.tabs[i].scene.boundary_sources_on_plane(plane, 1e-6);
        sources.remove(&handle);
        (plane, sources)
    }

    /// Add boundaries of HATCHEDIT, typed or by Pick Points and Select on the
    /// panel: the running command asks for them, and the panel stays with what
    /// was changed on it (#5376, #6410).
    pub(in crate::app) fn pick_hatch_boundary(&mut self, handle: Handle, select: bool) {
        let i = self.active_tab;
        if self.reject_locked_edit(i, handle) {
            return;
        }
        let (plane, sources) = self.hatch_boundary_sources(i, handle);
        self.tabs[i].scene.session.deselect_all();
        if let Some(panel) = self.tabs[i]
            .active_cmd
            .as_mut()
            .and_then(|command| command.hatch_panel_mut())
        {
            panel.pick_hatch_boundaries(plane, sources, select);
        }
        self.hatch_reprompt();
        self.refresh_area_preview(i);
    }

    /// `hatch` as HATCHEDIT leaves it: the panel's settings, with the picked
    /// loops added and removed. The number of loops removed.
    fn edit_hatch(
        hatch: &mut document::entities::Hatch,
        before: &crate::modules::draw::draw::hatch::HatchSettings,
        after: &crate::modules::draw::draw::hatch::HatchSettings,
        added: Vec<document::entities::BoundaryPath>,
        removed: &[[f64; 3]],
        inherited: Option<&document::entities::Hatch>,
    ) -> usize {
        crate::scene::Scene::append_hatch_paths(hatch, added);
        let gone = if removed.is_empty() {
            0
        } else {
            crate::modules::draw::draw::hatchedit::remove_hatch_paths_near(hatch, removed)
        };
        let taken = inherited.and_then(|source| take_hatch_pattern(hatch, source, before, after));
        apply_hatch_panel_props(hatch, taken.as_ref().unwrap_or(before), after);
        gone
    }

    /// The hatch that the running HATCHEDIT took its settings from.
    fn hatch_edit_source(&self, i: usize) -> Option<document::entities::Hatch> {
        let command = self.tabs[i].active_cmd.as_ref()?;
        command.hatch_panel()?.hatch_inherited().cloned()
    }

    /// The Hatch tab's Separate Hatches on an existing hatch, `running` when
    /// it is being edited and not only selected: splits it at once, with the
    /// other changes made so far, or says that there is nothing to split (#6523).
    pub(in crate::app) fn separate_hatch_now(&mut self, running: bool) -> Task<Message> {
        use crate::ui::window::hatch_panel::HatchPanelMsg;
        let i = self.active_tab;
        if !running && !self.edit_selected_hatch() {
            return Task::none();
        }
        let edit = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel()?.hatch_panel_edit());
        let hatch = edit.and_then(|(handle, before, after)| {
            let entity = self.tabs[i].scene.session.document.get_entity(handle).cloned();
            let Some(document::EntityType::Hatch(mut hatch)) = entity else {
                return None;
            };
            let (added, removed) = self.hatch_loop_edits(i);
            Self::edit_hatch(&mut hatch, &before, &after, added, &removed, None);
            Some(hatch)
        });
        if hatch.is_some_and(|hatch| crate::scene::separated_hatch_path_groups(&hatch).len() > 1) {
            let _ = self.on_hatch_panel(HatchPanelMsg::Separate(true));
            return self.on_hatch_panel(HatchPanelMsg::Accept);
        }
        self.report_separated(1);
        if running {
            return Task::none();
        }
        self.on_hatch_panel(HatchPanelMsg::Cancel)
    }

    /// Say how many hatches Separate left of one.
    fn report_separated(&mut self, count: usize) {
        if count > 1 {
            self.command_line
                .push_output(crate::tf!("Separate hatches created: {}", count).as_ref());
        } else {
            self.command_line.push_info(
                crate::t!("The hatch has only one area, so there is nothing to separate.").as_ref(),
            );
        }
    }

    /// The loops HATCHEDIT adds, and where it takes loops away.
    fn hatch_loop_edits(
        &self,
        i: usize,
    ) -> (Vec<document::entities::BoundaryPath>, Vec<[f64; 3]>) {
        self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel())
            .map(|panel| (panel.hatch_added_paths(), panel.hatch_removed_at().to_vec()))
            .unwrap_or_default()
    }

    /// HATCHEDIT's panel shows its edit on the hatch while it is open: the
    /// edited fill stands in for the original until OK or Cancel (#3904).
    pub(in crate::app) fn refresh_hatch_panel_preview(&mut self, i: usize) {
        let edit = self.tabs[i]
            .active_cmd
            .as_ref()
            .and_then(|command| command.hatch_panel().and_then(|c| c.hatch_panel_edit()));
        // HATCH's own panel has no edit: its preview is the new fill.
        let Some((handle, before, after)) = edit else {
            return;
        };
        let (added, removed) = self.hatch_loop_edits(i);
        if before == after && added.is_empty() && removed.is_empty() {
            self.tabs[i].scene.set_command_preview_hidden(&[]);
            self.tabs[i].scene.set_command_preview_hatches(Vec::new());
            return;
        }
        let Some(document::EntityType::Hatch(mut hatch)) =
            self.tabs[i].scene.session.document.get_entity(handle).cloned()
        else {
            return;
        };
        let source = self.hatch_edit_source(i);
        let gone =
            Self::edit_hatch(&mut hatch, &before, &after, added, &removed, source.as_ref());
        if gone < removed.len() {
            // Said at the pick, and the pick is dropped: it must not take a
            // boundary added after it (#6513).
            self.command_line.push_error(KEEPS_ONE_BOUNDARY);
            let command = self.tabs[i].active_cmd.as_mut();
            if let Some(panel) = command.and_then(|command| command.hatch_panel_mut()) {
                panel.keep_hatch_removals(gone);
            }
        }
        let models = self.tabs[i]
            .scene
            .edited_hatch_preview(handle, &document::EntityType::Hatch(hatch));
        self.tabs[i].scene.set_command_preview_hidden(&[handle]);
        self.tabs[i].scene.set_command_preview_hatches(models);
    }

    /// OK on the Hatch panel during HATCHEDIT, or Enter: what changed on the
    /// panel and the loops picked go onto the hatch as one undo step, and
    /// HATCHEDIT ends.
    pub(in crate::app) fn apply_hatch_panel_edit(
        &mut self,
        handle: document::Handle,
        before: &crate::modules::draw::draw::hatch::HatchSettings,
        after: &crate::modules::draw::draw::hatch::HatchSettings,
    ) {
        let i = self.active_tab;
        let finish = |app: &mut Self| {
            app.tabs[i].active_cmd = None;
            app.tabs[i].snap_result = None;
            app.tabs[i].scene.clear_preview_wire();
            app.restore_pre_cmd_tangent();
        };
        let (added, removed) = self.hatch_loop_edits(i);
        let loops = !added.is_empty() || !removed.is_empty();
        if before == after && !loops {
            finish(self);
            return;
        }
        if self.reject_locked_edit(i, handle) {
            return;
        }
        let Some(document::EntityType::Hatch(mut hatch)) =
            self.tabs[i].scene.session.document.get_entity(handle).cloned()
        else {
            self.command_line
                .push_error(crate::t!("HATCHEDIT: hatch entity not found.").as_ref());
            finish(self);
            return;
        };
        let layer = after
            .layer
            .clone()
            .filter(|name| before.layer.as_ref() != Some(name));
        if layer
            .as_ref()
            .is_some_and(|name| self.tabs[i].scene.session.document.layers.get(name).is_none())
        {
            self.command_line.push_error("HATCHEDIT: layer not found.");
            return;
        }
        let separate = after.separate && !before.separate;
        let source_layer = hatch.common.layer.clone();
        let adds = !added.is_empty();
        let source = self.hatch_edit_source(i);
        let gone = Self::edit_hatch(&mut hatch, before, after, added, &removed, source.as_ref());
        if gone == 0 && !removed.is_empty() {
            self.command_line
                .push_error(KEEPS_ONE_BOUNDARY);
            if before == after && !adds {
                finish(self);
                return;
            }
        }
        self.push_undo_snapshot(i, "HATCHEDIT");
        // A hatch on a locked layer takes no edit: it goes to its new layer once it is separated.
        let new_layer = std::mem::replace(&mut hatch.common.layer, source_layer);
        if !separate {
            hatch.common.layer = new_layer.clone();
        }
        self.tabs[i]
            .scene
            .update_entity(document::EntityType::Hatch(hatch));
        if loops {
            // The boundary objects were selected for this edit only.
            self.tabs[i].scene.session.deselect_all();
            self.tabs[i].scene.forget_hatch_sources();
        }
        if after.annotative != before.annotative {
            crate::scene::annotative::set_entity_annotative(
                &mut self.tabs[i].scene.session.document,
                handle,
                after.annotative,
            );
            if after.annotative {
                if let Some(scale) = self.tabs[i].scene.creation_annotation_scale_handle() {
                    crate::scene::annotative::create_annotation_context(
                        &mut self.tabs[i].scene.session.document,
                        handle,
                        scale,
                    );
                }
            }
        }
        let handles = if separate {
            let scene = &mut self.tabs[i].scene;
            let handles = scene.separate_hatch(handle);
            for &piece in &handles {
                if let Some(mut entity) = scene.session.document.get_entity(piece).cloned() {
                    entity.common_mut().layer = new_layer.clone();
                    scene.update_entity(entity);
                }
            }
            handles
        } else {
            vec![handle]
        };
        if after.draw_order != before.draw_order {
            let _ = match after.draw_order {
                1 => self.apply_draw_order(i, &handles, Some(false), None),
                2 => self.apply_draw_order(i, &handles, Some(true), None),
                _ => None,
            };
        }
        self.tabs[i]
            .scene
            .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
        self.tabs[i].dirty = true;
        self.refresh_properties();
        self.command_line
            .push_output(crate::t!("HATCHEDIT: hatch updated.").as_ref());
        if separate {
            self.report_separated(handles.len());
        }
        finish(self);
    }

    fn apply_pedit_result(
        &mut self,
        tab: usize,
        handle: Handle,
        op: crate::modules::draw::modify::pedit::PeditOp,
    ) -> Task<Message> {
        use crate::modules::draw::modify::pedit::{apply_pedit, convert_to_polyline, PeditOp};

        // PEDIT Spline samples by the drawing's SPLINETYPE and SPLINESEGS.
        {
            let header = &self.tabs[tab].scene.session.document.header;
            crate::entities::polyline::set_spline_type(header.spline_type);
            crate::entities::polyline::set_spline_segments(header.spline_segments);
        }

        if !matches!(
            &op,
            PeditOp::Multiple(_, _) | PeditOp::JoinSelection(_, _, _)
        ) && self.reject_locked_edit(tab, handle)
        {
            return Task::none();
        }
        match &op {
            PeditOp::JoinSelection(handles, fuzz, kind) => {
                self.pedit_join_selection(tab, handles, *fuzz, *kind);
            }
            PeditOp::Multiple(handles, operation) => {
                if !self.pedit_multiple(tab, handles, operation) {
                    return Task::none();
                }
            }
            PeditOp::Join(others) => {
                self.pedit_join(tab, handle, others);
            }
            PeditOp::VertexRange { first, last, split } => {
                let pieces = self.tabs[tab]
                    .scene
                    .session.document
                    .get_entity(handle)
                    .and_then(|entity| {
                        crate::modules::draw::modify::pedit::edit_vertex_range(
                            entity, *first, *last, *split,
                        )
                    });
                if let Some(mut pieces) = pieces {
                    self.push_undo_snapshot(tab, "PEDIT");
                    let source = pieces.remove(0);
                    self.tabs[tab].scene.update_entity(source);
                    let pieces = pieces
                        .into_iter()
                        .map(|mut piece| {
                            piece.common_mut().handle = Handle::NULL;
                            piece
                        })
                        .collect();
                    self.tabs[tab].scene.add_entities(pieces);
                    let updated = self.tabs[tab].scene.session.document.get_entity(handle).cloned();
                    if let Some(command) = self.tabs[tab].active_cmd.as_mut() {
                        if let Some(entity) = updated {
                            if let Some(c) = command.pick_injection_mut() { c.inject_picked_entity(entity) }
                        }
                        if let Some(c) = command.document_feedback_mut() { c.on_pedit_applied() }
                    }
                    self.tabs[tab].dirty = true;
                    self.refresh_properties();
                } else {
                    self.command_line.push_error("PEDIT: invalid vertex range.");
                }
            }
            PeditOp::ConvertToPolyline => {
                let converted = self.tabs[tab]
                    .scene
                    .session.document
                    .get_entity(handle)
                    .and_then(convert_to_polyline);
                match converted {
                    Some(polyline) => {
                        return self
                            .apply_cmd_result(CmdResult::Edit(DocumentEdit::ReplaceEntity(handle, vec![polyline])));
                    }
                    None => self
                        .command_line
                        .push_error(crate::t!("PEDIT: cannot convert this entity.").as_ref()),
                }
            }
            _ => {
                self.push_undo_snapshot(tab, "PEDIT");
                let changed = self.tabs[tab]
                    .scene
                    .session.document
                    .get_entity_mut(handle)
                    .map(|entity| apply_pedit(entity, &op))
                    .unwrap_or(false);
                if changed {
                    let updated = self.tabs[tab].scene.session.document.get_entity(handle).cloned();
                    if let Some(command) = self.tabs[tab].active_cmd.as_mut() {
                        if let Some(entity) = updated {
                            if let Some(c) = command.pick_injection_mut() { c.inject_picked_entity(entity) }
                        }
                        if let Some(c) = command.document_feedback_mut() { c.on_pedit_applied() }
                    }
                    self.tabs[tab].dirty = true;
                    self.tabs[tab].scene.refresh_fill_model(handle);
                    self.tabs[tab]
                        .scene
                        .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
                    self.command_line
                        .push_output(crate::t!("PEDIT: applied.").as_ref());
                    self.refresh_properties();
                } else {
                    self.discard_last_undo_entry(tab);
                    self.command_line.push_error(
                        crate::t!("PEDIT: operation not applicable to this entity.").as_ref(),
                    );
                }
            }
        }
        if let Some(prompt) = self.tabs[tab]
            .active_cmd
            .as_ref()
            .map(|command| command.prompt())
        {
            self.command_line.push_info(&prompt);
        }
        Task::none()
    }

    /// PEDIT Join: the polyline takes in what it reaches of `others`.
    fn pedit_join(&mut self, tab: usize, handle: Handle, others: &[Handle]) {
        let joined = {
            let scene = &self.tabs[tab].scene;
            let candidates: Vec<_> = others
                .iter()
                .filter(|other| !scene.is_layer_locked(**other))
                .filter_map(|other| {
                    scene.session.document.get_entity(*other).map(|entity| (*other, entity))
                })
                .collect();
            scene.session.document.get_entity(handle).and_then(|source| {
                crate::modules::draw::modify::join::join_to_source(source, &candidates)
            })
        };
        let count = joined.as_ref().map_or(0, |(_, consumed)| consumed.len());
        if let Some((result, consumed)) = joined {
            self.push_undo_snapshot(tab, "PEDIT");
            self.tabs[tab].scene.erase_entities(&consumed);
            self.tabs[tab].scene.update_entity(result.clone());
            if let Some(command) = self.tabs[tab].active_cmd.as_mut() {
                if let Some(c) = command.pick_injection_mut() { c.inject_picked_entity(result) }
                if let Some(c) = command.document_feedback_mut() { c.on_pedit_applied() }
            }
            self.tabs[tab].dirty = true;
            self.refresh_properties();
        }
        self.command_line
            .push_output(crate::tf!("{count} segments added to polyline").as_ref());
    }

    /// PEDIT Join of a selection: every object that reaches another within
    /// `fuzz` becomes part of one polyline with it.
    fn pedit_join_selection(
        &mut self,
        tab: usize,
        handles: &[Handle],
        fuzz: f64,
        kind: crate::modules::draw::modify::pedit::JoinType,
    ) {
        let mut available = handles
            .iter()
            .filter_map(|handle| {
                if self.tabs[tab].scene.is_layer_locked(*handle) {
                    return None;
                }
                self.tabs[tab]
                    .scene
                    .session.document
                    .get_entity(*handle)
                    .cloned()
                    .map(|entity| (*handle, entity))
            })
            .collect::<Vec<_>>();
        let connector_distance =
            crate::modules::draw::modify::pedit::selection_connector_distance(
                &available, fuzz,
            );
        let mut changes = Vec::new();
        while !available.is_empty() {
            let (source_handle, source) = available.remove(0);
            let candidates = available
                .iter()
                .map(|(handle, entity)| (*handle, entity))
                .collect::<Vec<_>>();
            if let Some((mut result, consumed)) =
                crate::modules::draw::modify::pedit::join_selection_extend(
                    &source,
                    &candidates,
                    fuzz,
                    kind,
                    connector_distance,
                )
            {
                *result.common_mut() = source.common().clone();
                available.retain(|(handle, _)| !consumed.contains(handle));
                changes.push((source_handle, result, consumed));
            }
        }
        if !changes.is_empty() {
            self.push_undo_snapshot(tab, "PEDIT");
            for (source, replacement, consumed) in changes {
                self.tabs[tab].scene.erase_entities(&consumed);
                self.tabs[tab].scene.update_entity(replacement.clone());
                if let Some(command) = self.tabs[tab].active_cmd.as_mut() {
                    for old in consumed {
                        if let Some(c) = command.document_feedback_mut() { c.on_entity_replaced(old, &[source]) }
                    }
                    if let Some(c) = command.pick_injection_mut() { c.inject_picked_entity(replacement) }
                }
            }
            if let Some(command) = self.tabs[tab].active_cmd.as_mut() {
                if let Some(c) = command.document_feedback_mut() { c.on_pedit_applied() }
            }
            self.tabs[tab].dirty = true;
            self.refresh_properties();
        }
    }

    /// Apply `operation` to every polyline of a PEDIT Multiple selection;
    /// `false` when it changes none of them.
    fn pedit_multiple(
        &mut self,
        tab: usize,
        handles: &[Handle],
        operation: &crate::modules::draw::modify::pedit::PeditOp,
    ) -> bool {
        use crate::modules::draw::modify::pedit::{apply_pedit, convert_to_polyline, PeditOp};

        let replacements: Vec<_> = handles
            .iter()
            .filter(|handle| !self.tabs[tab].scene.is_layer_locked(**handle))
            .filter_map(|handle| {
                let original = self.tabs[tab].scene.session.document.get_entity(*handle)?;
                if matches!(operation, PeditOp::ConvertToPolyline) {
                    convert_to_polyline(original)
                        .map(|replacement| (*handle, replacement, true))
                } else {
                    let mut replacement = original.clone();
                    apply_pedit(&mut replacement, operation).then_some((
                        *handle,
                        replacement,
                        false,
                    ))
                }
            })
            .collect();
        if replacements.is_empty() {
            return false;
        }
        self.push_undo_snapshot(tab, "PEDIT");
        for (handle, replacement, converted) in replacements {
            let updated_handle = if converted {
                let new_handles =
                    self.replace_command_entity(tab, handle, vec![replacement]);
                if let Some(command) = self.tabs[tab].active_cmd.as_mut() {
                    if let Some(c) = command.document_feedback_mut() { c.on_entity_replaced(handle, &new_handles) }
                }
                new_handles.first().copied().unwrap_or(handle)
            } else {
                if let Some(entity) = self.tabs[tab].scene.session.document.get_entity_mut(handle) {
                    *entity = replacement;
                }
                self.tabs[tab].scene.refresh_fill_model(handle);
                self.tabs[tab]
                    .scene
                    .bump_entities(&[(handle, crate::scene::ChangeKind::Modified)]);
                handle
            };
            let updated = self.tabs[tab]
                .scene
                .session.document
                .get_entity(updated_handle)
                .cloned();
            if let (Some(command), Some(entity)) =
                (self.tabs[tab].active_cmd.as_mut(), updated)
            {
                if let Some(c) = command.pick_injection_mut() { c.inject_picked_entity(entity) }
            }
        }
        if let Some(command) = self.tabs[tab].active_cmd.as_mut() {
            if let Some(c) = command.document_feedback_mut() { c.on_pedit_applied() }
        }
        self.tabs[tab].dirty = true;
        self.refresh_properties();
        true
    }
}

/// The Hatch panel's edits on `hatch`: fill settings, colour, layer and
/// transparency (annotative and draw order live outside the entity).
/// Give `hatch` the pattern of `source` line by line, when the settings still
/// name it: the catalogue may not have it, or have other lines under its name.
/// Returns what the panel's settings are then measured against.
fn take_hatch_pattern(
    hatch: &mut document::entities::Hatch,
    source: &document::entities::Hatch,
    before: &crate::modules::draw::draw::hatch::HatchSettings,
    after: &crate::modules::draw::draw::hatch::HatchSettings,
) -> Option<crate::modules::draw::draw::hatch::HatchSettings> {
    use crate::modules::draw::draw::hatch::{HatchFill, HatchSettings};
    let of_source = crate::entities::hatch::panel_settings(source, before.annotative);
    if !matches!(after.fill, HatchFill::Pattern(_)) || after.fill != of_source.fill {
        return None;
    }
    hatch.pattern = source.pattern.clone();
    hatch.pattern_type = source.pattern_type;
    hatch.pattern_scale = source.pattern_scale;
    hatch.pattern_angle = source.pattern_angle;
    hatch.is_double = source.is_double;
    hatch.is_solid = false;
    hatch.gradient_color.enabled = false;
    hatch.record_pattern_origin(source.pattern_origin());
    Some(HatchSettings {
        fill: of_source.fill,
        scale: of_source.scale,
        angle_deg: of_source.angle_deg,
        origin: of_source.origin,
        ..before.clone()
    })
}

fn apply_hatch_panel_props(
    hatch: &mut document::entities::Hatch,
    before: &crate::modules::draw::draw::hatch::HatchSettings,
    after: &crate::modules::draw::draw::hatch::HatchSettings,
) {
    crate::entities::hatch::apply_panel_settings(hatch, before, after);
    if after.color != before.color {
        hatch.common.color = after.color.unwrap_or(document::types::Color::ByLayer);
        hatch.common.color_name = None;
        hatch.common.color_book_handle = None;
    }
    if let Some(name) = after.layer.as_ref().filter(|name| before.layer.as_ref() != Some(*name)) {
        hatch.common.layer = name.clone();
    }
    if after.transparency != before.transparency {
        hatch.common.transparency = match after.transparency {
            Some(percent) => document::types::Transparency::from_percent(f64::from(percent) / 100.0),
            None => document::types::Transparency::ByLayer,
        };
    }
}

/// The pattern HATCHEDIT was given: its name, scale and angle in degrees.
struct HatchPatternChoice {
    name: String,
    scale: f32,
    angle: f32,
}

impl HatchPatternChoice {
    /// Give `hatch` this pattern, or rescale and turn the one it has.
    fn apply_to(&self, hatch: &mut document::entities::Hatch) {
        let &Self {
            ref name,
            scale,
            angle,
        } = self;
        if !name.is_empty() && *name != hatch.pattern.name {
            if let Some(entry) = crate::scene::model::hatch_patterns::find(name) {
                let mut pattern =
                    crate::scene::model::hatch_patterns::build_dxf_pattern(entry);
                crate::entities::hatch::scale_pattern_geometry(
                    &mut pattern,
                    scale.max(1.0e-6) as f64,
                );
                crate::entities::hatch::rotate_pattern_geometry(
                    &mut pattern,
                    (angle as f64).to_radians(),
                );
                let origin = hatch.pattern_origin();
                crate::entities::hatch::translate_pattern_geometry(
                    &mut pattern,
                    origin.x,
                    origin.y,
                );
                hatch.pattern = pattern;
                hatch.is_solid = matches!(
                    entry.gpu,
                    crate::scene::model::hatch_model::HatchPattern::Solid
                );
                hatch.pattern_type =
                    document::entities::HatchPatternType::Predefined;
                hatch.gradient_color.enabled = false;
            }
        } else {
            let requested_scale = scale.max(1.0e-6) as f64;
            if hatch.pattern_scale > 1.0e-12 {
                let factor = requested_scale / hatch.pattern_scale;
                hatch.scale_pattern_about_origin(factor);
            }
            let requested_angle = (angle as f64).to_radians();
            let delta = requested_angle - hatch.pattern_angle;
            hatch.rotate_pattern_about_origin(delta);
        }
        hatch.pattern_scale = scale.max(1.0e-6) as f64;
        hatch.pattern_angle = (angle as f64).to_radians();
    }
}

/// New boundary objects of a hatch, and the hatch paths each of them bounds.
type HatchBoundary = (Vec<document::EntityType>, Vec<Vec<usize>>);

/// The boundary of `source` as regions, islands as their holes.
fn region_boundary(
    source: &document::entities::Hatch,
    plane: crate::command::WorkingPlane,
) -> Option<HatchBoundary> {
    let loops = source
        .paths
        .iter()
        .map(|path| {
            path.edges
                .iter()
                .map(crate::entities::hatch::edge_curve)
                .collect::<Option<Vec<_>>>()
        })
        .collect::<Option<Vec<_>>>();
    let loops = loops
        .filter(|loops| !loops.is_empty() && loops.iter().all(|ring| !ring.is_empty()))?;
    let contained = loops
        .iter()
        .enumerate()
        .map(|(inner, ring)| {
            let seed = ring[0].point_at(0.0);
            loops
                .iter()
                .enumerate()
                .map(|(outer, boundary)| {
                    inner != outer
                        && ocs_geom::geom2d::contains(
                            boundary,
                            seed,
                            ocs_geom::geom2d::Tolerance::new(1e-6),
                        )
                })
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let depths = contained
        .iter()
        .map(|row| row.iter().filter(|inside| **inside).count())
        .collect::<Vec<_>>();
    let groups = depths
        .iter()
        .enumerate()
        .filter(|(_, depth)| **depth % 2 == 0)
        .map(|(outer, depth)| {
            let mut indices = vec![outer];
            indices.extend((0..loops.len()).filter(|inner| {
                depths[*inner] == *depth + 1 && contained[*inner][outer]
            }));
            indices
        })
        .collect::<Vec<_>>();
    let entities = groups
        .iter()
        .map(|indices| {
            let profiles = indices
                .iter()
                .map(|index| loops[*index].clone())
                .collect::<Vec<_>>();
            crate::scene::model::presspull_model::region_from_loops(
                &profiles, plane,
            )
        })
        .collect::<Option<Vec<_>>>()?;
    Some((entities, groups))
}

/// The boundary of `source` as one polyline a path.
fn polyline_boundary(
    source: &document::entities::Hatch,
    plane: crate::command::WorkingPlane,
) -> Option<HatchBoundary> {
    let rings = crate::scene::hatch_boundary_rings(source);
    if rings.len() != source.paths.len() {
        return None;
    }
    let entities = crate::scene::boundary_entities(&rings, plane);
    if entities.len() != source.paths.len() {
        return None;
    }
    let groups = (0..entities.len()).map(|index| vec![index]).collect();
    Some((entities, groups))
}
