//! Undo steps of the layer, style and group tables.

use super::*;

impl OpenCADStudio {
    pub(in crate::app) fn begin_layer_undo(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
        names: &[String],
    ) -> PendingLayerDelta {
        let joined = self.joins_outer_undo_scope(i);
        if !joined {
            self.finish_pending_history(i);
        }
        PendingLayerDelta {
            label: label.into(),
            current_layout: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: self.tabs[i].dirty,
            before: names
                .iter()
                .map(|name| {
                    (
                        name.clone(),
                        self.tabs[i].scene.session.document.layers.get(name).cloned(),
                    )
                })
                .collect(),
            structure_before: None,
            joined,
        }
    }

    /// LAYERP: put the layers' properties back as they were before the last
    /// layer-property change. One ordinary undo step itself.
    pub(in crate::app) fn layer_previous(&mut self, i: usize) {
        let Some(before) = self.tabs[i].layer_previous.pop() else {
            self.command_line
                .push_info(crate::t!("No previous layer state.").as_ref());
            return;
        };
        // Matched by handle: a layer renamed since, or a new one that took the
        // old name, must not get another record's handle. Name and handle
        // stay as they are now; only the properties go back.
        let names: Vec<String> = before
            .iter()
            .filter_map(|old| {
                self.tabs[i]
                    .scene
                    .session.document
                    .layers
                    .iter()
                    .find(|layer| layer.handle == old.handle)
                    .map(|layer| layer.name.clone())
            })
            .collect();
        if names.is_empty() {
            self.command_line
                .push_info(crate::t!("No previous layer state.").as_ref());
            return;
        }
        let undo = self.begin_layer_undo(i, "LAYERP", &names);
        for mut old in before {
            if let Some(current) = self.tabs[i]
                .scene
                .session.document
                .layers
                .iter_mut()
                .find(|layer| layer.handle == old.handle)
            {
                old.name = std::mem::take(&mut current.name);
                *current = old;
            }
        }
        self.tabs[i].scene.invalidate_layer_visibility(&names);
        self.tabs[i].scene.invalidate_layer_dependencies(&names);
        self.tabs[i].dirty = true;
        self.layer_manager.restoring_layer_previous = true;
        self.commit_layer_undo(i, undo);
        self.layer_manager.restoring_layer_previous = false;
        self.refresh_layer_panel();
        self.sync_ribbon_layers();
        self.command_line
            .push_output(crate::tf!("LAYERP: {} layer(s) restored.", names.len()).as_ref());
    }

    pub(in crate::app) fn commit_layer_undo(&mut self, i: usize, pending: PendingLayerDelta) {
        let entries: Vec<_> = pending
            .before
            .into_iter()
            .filter_map(|(name, before)| {
                let after = self.tabs[i].scene.session.document.layers.get(&name).cloned();
                (before != after).then_some(TableEntryDelta {
                    name,
                    before,
                    after,
                })
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        // LAYERP keeps the layers' properties from before this change; its
        // own restore doesn't add a step to go back to.
        if !self.layer_manager.restoring_layer_previous {
            let before: Vec<document::tables::Layer> = entries
                .iter()
                .filter(|entry| entry.after.is_some())
                .filter_map(|entry| entry.before.clone())
                .collect();
            if !before.is_empty() {
                let history = &mut self.tabs[i].layer_previous;
                history.push(before);
                if history.len() > LAYER_PREVIOUS_LIMIT {
                    history.remove(0);
                }
            }
        }
        // A visibility change can only remove items from this selection.
        // Refresh before returning even when we joined an outer undo step.
        if i == self.active_tab
            && self.tabs[i].scene.session.selection_set.selected.len()
                < pending.selected_before.len()
        {
            self.refresh_grips_after_layer_hide();
        }
        if pending.joined {
            return;
        }
        let selected_after = self.tabs[i].scene.session.selection_set.selected.iter().copied().collect();
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities: Vec::new(),
            current_layout_before: pending.current_layout,
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: pending.selected_before,
            selected_after,
            dirty_before: pending.dirty_before,
            dirty_after: self.tabs[i].dirty,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: Some(match pending.structure_before {
                Some(before) => StructureSnapshot::Full(before),
                None => StructureSnapshot::Layers(entries),
            }),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: pending.label,
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    pub(in crate::app) fn begin_text_style_undo(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
        names: &[String],
    ) -> PendingTextStyleDelta {
        let joined = self.joins_outer_undo_scope(i);
        if !joined {
            self.finish_pending_history(i);
        }
        PendingTextStyleDelta {
            label: label.into(),
            current_layout: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: self.tabs[i].dirty,
            before: names
                .iter()
                .map(|name| {
                    (
                        name.clone(),
                        self.tabs[i].scene.session.document.text_styles.get(name).cloned(),
                    )
                })
                .collect(),
            joined,
        }
    }

    pub(in crate::app) fn commit_text_style_undo(&mut self, i: usize, pending: PendingTextStyleDelta) {
        if pending.joined {
            return;
        }
        let entries: Vec<_> = pending
            .before
            .into_iter()
            .filter_map(|(name, before)| {
                let after = self.tabs[i].scene.session.document.text_styles.get(&name).cloned();
                (before != after).then_some(TableEntryDelta {
                    name,
                    before,
                    after,
                })
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities: Vec::new(),
            current_layout_before: pending.current_layout,
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: pending.selected_before,
            selected_after: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: pending.dirty_before,
            dirty_after: self.tabs[i].dirty,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: Some(StructureSnapshot::TextStyles(entries)),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: pending.label,
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    pub(in crate::app) fn begin_dim_style_undo(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
        names: &[String],
    ) -> PendingDimStyleDelta {
        let joined = self.joins_outer_undo_scope(i);
        if !joined {
            self.finish_pending_history(i);
        }
        PendingDimStyleDelta {
            label: label.into(),
            current_layout: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: self.tabs[i].dirty,
            before: names
                .iter()
                .map(|name| {
                    (
                        name.clone(),
                        self.tabs[i].scene.session.document.dim_styles.get(name).cloned(),
                    )
                })
                .collect(),
            joined,
        }
    }

    pub(in crate::app) fn commit_dim_style_undo(&mut self, i: usize, pending: PendingDimStyleDelta) {
        if pending.joined {
            return;
        }
        let entries: Vec<_> = pending
            .before
            .into_iter()
            .filter_map(|(name, before)| {
                let after = self.tabs[i].scene.session.document.dim_styles.get(&name).cloned();
                (before != after).then_some(TableEntryDelta {
                    name,
                    before,
                    after,
                })
            })
            .collect();
        if entries.is_empty() {
            return;
        }
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities: Vec::new(),
            current_layout_before: pending.current_layout,
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: pending.selected_before,
            selected_after: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: pending.dirty_before,
            dirty_after: self.tabs[i].dirty,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: Some(StructureSnapshot::DimStyles(entries)),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: pending.label,
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    fn group_object_state(&self, i: usize) -> FxHashMap<Handle, document::objects::ObjectType> {
        use document::objects::ObjectType;
        let document = &self.tabs[i].scene.session.document;
        let dictionary = document.header.acad_group_dict_handle;
        document
            .objects
            .iter()
            .filter(|(handle, object)| {
                **handle == dictionary || matches!(object, ObjectType::Group(_))
            })
            .map(|(handle, object)| (*handle, object.clone()))
            .collect()
    }

    pub(in crate::app) fn begin_group_undo(
        &mut self,
        i: usize,
        label: impl Into<HistoryLabel>,
    ) -> PendingObjectDelta {
        let joined = self.joins_outer_undo_scope(i);
        if !joined {
            self.finish_pending_history(i);
            self.tabs[i].scene.begin_undo_recording();
        }
        PendingObjectDelta {
            label: label.into(),
            current_layout: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: self.tabs[i].dirty,
            before: if joined {
                FxHashMap::default()
            } else {
                self.group_object_state(i)
            },
            joined,
        }
    }

    pub(in crate::app) fn commit_group_undo(&mut self, i: usize, pending: PendingObjectDelta) {
        if pending.joined {
            return;
        }
        let entities: Vec<_> = self.tabs[i]
            .scene
            .session.take_undo_recording()
            .map(|rec| rec.into_recorded_images().0)
            .unwrap_or_default()
            .into_iter()
            .map(|(handle, before)| {
                let after = self.tabs[i].scene.session.document.get_entity_arc(handle);
                (handle, before, after)
            })
            .collect();
        let after = self.group_object_state(i);
        let mut handles: HashSet<Handle> = pending.before.keys().copied().collect();
        handles.extend(after.keys().copied());
        let entries: Vec<_> = handles
            .into_iter()
            .filter_map(|handle| {
                let before = pending.before.get(&handle).cloned();
                let after = after.get(&handle).cloned();
                (before != after).then_some(ObjectEntryDelta {
                    handle,
                    before,
                    after,
                })
            })
            .collect();
        if entries.is_empty() && entities.is_empty() {
            return;
        }
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities,
            current_layout_before: pending.current_layout,
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: pending.selected_before,
            selected_after: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before: pending.dirty_before,
            dirty_after: self.tabs[i].dirty,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: Some(StructureSnapshot::Objects(entries)),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: pending.label,
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }

    pub(in crate::app) fn commit_style_undo(
        &mut self,
        i: usize,
        before: crate::app::style_ops::StyleStateSnapshot,
        after: crate::app::style_ops::StyleStateSnapshot,
        mut entities: Vec<crate::app::tab_document::EntityImages>,
        mut dirty_before: bool,
        merge_at: Option<usize>,
    ) {
        if self.joins_outer_undo_scope(i) {
            return;
        }
        if before == after && entities.is_empty() {
            return;
        }
        self.finish_pending_history(i);
        let mut before = before;
        // A window that is one undo step (the text style manager) folds a
        // further Apply into the step its first one made, as long as nothing
        // else was done in between.
        if merge_at == Some(self.tabs[i].history.undo_stack.len()) {
            let merges = matches!(
                self.tabs[i].history.undo_stack.last(),
                Some(HistorySnapshot::Delta(delta))
                    if matches!(delta.structure, Some(StructureSnapshot::Styles { .. }))
            );
            if merges {
                if let Some(HistorySnapshot::Delta(previous)) = self.tabs[i].history.pop_undo() {
                    let previous = *previous;
                    dirty_before = previous.dirty_before;
                    if let Some(StructureSnapshot::Styles { before: first, .. }) =
                        previous.structure
                    {
                        before = first;
                    }
                    // Each entity goes back to how the first step found it.
                    for (handle, earlier, _) in previous.entities {
                        match entities.iter_mut().find(|(h, ..)| *h == handle) {
                            Some(entry) => entry.1 = earlier,
                            None => {
                                let now = self.tabs[i].scene.session.document.get_entity_arc(handle);
                                entities.push((handle, earlier, now));
                            }
                        }
                    }
                }
            }
        }
        let (text_names, dim_names, object_handles) = after.changed_keys(&before);
        let delta = DeltaSnapshot {
            visibility_states: None,
            entities,
            current_layout_before: self.tabs[i].scene.session.current_layout.clone(),
            current_layout_after: self.tabs[i].scene.session.current_layout.clone(),
            selected_before: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            selected_after: self.tabs[i].scene.session.selection_set.selected.iter().copied().collect(),
            dirty_before,
            dirty_after: true,
            view: None,
            active_layer: None,
            layiso_state: None,
            structure: Some(StructureSnapshot::Styles {
                before,
                after,
                text_names,
                dim_names,
                object_handles,
            }),
            parametric_constraints: Vec::new(),
            reference_designations: Vec::new(),
            reference_session: None,
            graph: None,
            named_parameters: None,
            label: "STYLE".into(),
        };
        self.push_undo_entry(i, HistorySnapshot::Delta(Box::new(delta)));
    }
}
