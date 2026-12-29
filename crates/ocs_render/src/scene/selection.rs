use super::*;

/// The address of the object's hyperlink.
pub fn pe_url_of(entity: &EntityType) -> Option<&str> {
    pe_url_strings(entity)
        .next()
        .filter(|text| !text.is_empty())
}

fn pe_url_strings(entity: &EntityType) -> impl Iterator<Item = &str> {
    entity
        .common()
        .extended_data
        .get_record(crate::entities::hyperlink::APP)
        .into_iter()
        .flat_map(|record| record.values.iter())
        .filter_map(|value| match value {
            document::xdata::XDataValue::String(text) => Some(text.trim()),
            _ => None,
        })
}

pub(super) struct SelectionTypes {
    epoch: u64,
    block: Handle,
    membership: Option<u64>,
    handles: std::collections::BTreeMap<String, Vec<(usize, Handle)>>,
}

type SimilarKeys = rustc_hash::FxHashMap<String, rustc_hash::FxHashSet<Vec<Option<String>>>>;

pub(super) struct SimilarMatches {
    epoch: u64,
    block: Handle,
    mode: u16,
    keys: SimilarKeys,
    handles: std::sync::Arc<Vec<Handle>>,
}

impl Scene {
    /// Replace the complete selection and invalidate the GPU highlight overlay
    /// only when its contents actually changed. History/file/command paths must
    /// use this instead of assigning `selected` directly.
    pub fn replace_selection(&mut self, selected: HashSet<Handle>) {
        self.session.selection_set.selected_constraint = None;
        let handles: Vec<Handle> = selected.iter().copied().collect();
        let selected: HashSet<Handle> = self
            .handles_expanded_for_leader_annotations(&handles)
            .into_iter()
            .collect();

        if self.session.selection_set.selected != selected {
            let mut seen = HashSet::default();
            let mut order: Vec<_> = self.session.selection_set.selected_order
                .iter()
                .copied()
                .filter(|handle| selected.contains(handle) && seen.insert(*handle))
                .collect();
            let mut added: Vec<_> = selected
                .iter()
                .copied()
                .filter(|handle| seen.insert(*handle))
                .collect();
            added.sort_unstable_by_key(|handle| handle.value());
            order.extend(added);
            self.session.selection_set.selected = selected;
            self.session.selection_set.selected_order = order;
            self.session.bump_selection_set();
        }
    }

    // ── Selection ─────────────────────────────────────────────────────────
    /// Treat a classic LEADER and its attached annotation as one logical object.
    /// Clicking/copying/deleting either side expands to the complete pair.
    /// Every LEADER that points at `annotation`, resolved once per
    /// `geometry_epoch` rather than by walking the document per handle.
    fn leaders_by_annotation(&self) -> std::cell::Ref<'_, (u64, HashMap<Handle, Vec<Handle>>)> {
        {
            let cache = self.caches.leaders_by_annotation_cache.borrow();
            if cache
                .as_ref()
                .is_some_and(|(epoch, _)| *epoch == self.epochs.geometry_epoch)
            {
                drop(cache);
                return std::cell::Ref::map(self.caches.leaders_by_annotation_cache.borrow(), |c| {
                    c.as_ref().unwrap()
                });
            }
        }
        let mut by_annotation: HashMap<Handle, Vec<Handle>> = HashMap::default();
        for entity in self.session.document.entities() {
            if let EntityType::Leader(leader) = entity {
                if !leader.annotation_handle.is_null() {
                    by_annotation
                        .entry(leader.annotation_handle)
                        .or_default()
                        .push(entity.common().handle);
                }
            }
        }
        *self.caches.leaders_by_annotation_cache.borrow_mut() = Some((self.epochs.geometry_epoch, by_annotation));
        std::cell::Ref::map(self.caches.leaders_by_annotation_cache.borrow(), |c| {
            c.as_ref().unwrap()
        })
    }

    fn expanded_with_leaders(&self, handles: &[Handle]) -> Vec<Handle> {
        let leaders = self.leaders_by_annotation();
        let mut expanded = Vec::with_capacity(handles.len());
        for &handle in handles {
            let start = expanded.len();
            expanded.push(handle);
            if let Some(EntityType::Leader(leader)) = self.session.document.get_entity(handle) {
                if !leader.annotation_handle.is_null() {
                    expanded.push(leader.annotation_handle);
                }
            }
            if let Some(pointing) = leaders.1.get(&handle) {
                expanded.extend(pointing.iter().copied());
            }
            expanded[start..].sort_unstable_by_key(Handle::value);
        }
        expanded
    }

    pub fn select_entities(&mut self, handles: &[Handle]) {
        if handles.is_empty() {
            return;
        }
        self.session.selection_set.selected_constraint = None;
        self.session.selection_set.table_cells = None;
        let expanded = self.expanded_with_leaders(handles);
        let mut changed = false;
        for handle in expanded {
            if self.session.selection_set.selected.insert(handle) {
                self.session.selection_set.selected_order.push(handle);
                changed = true;
            }
        }
        if changed {
            self.session.bump_selection_set();
        }
    }

    pub fn deselect_entities(&mut self, handles: &[Handle]) {
        if handles.is_empty() {
            return;
        }
        let doomed: HashSet<Handle> = self.expanded_with_leaders(handles).into_iter().collect();
        let mut changed = false;
        for handle in &doomed {
            changed |= self.session.selection_set.selected.remove(handle);
        }
        if changed {
            self.session.selection_set.selected_order
                .retain(|handle| !doomed.contains(handle));
            self.session.bump_selection_set();
        }
    }

    pub fn handles_expanded_for_leader_annotations(
        &self,
        handles: &[Handle],
    ) -> Vec<Handle> {
        let mut expanded = self.expanded_with_leaders(handles);
        // A viewport's clip boundary goes with its viewport: picking the
        // boundary selects both, erasing it erases the viewport.
        let viewports: Vec<Handle> = expanded
            .iter()
            .filter_map(|h| self.session.document.get_entity(*h).map(|e| (*h, e)))
            .flat_map(|(h, e)| {
                e.common().reactors.iter().copied().filter(move |r| {
                    matches!(self.session.document.get_entity(*r),
                        Some(EntityType::Viewport(vp)) if vp.clip_boundary_handle == h)
                })
            })
            .collect();
        expanded.extend(viewports);
        expanded.sort_unstable_by_key(|handle| handle.value());
        expanded.dedup();
        expanded
    }
    pub fn select_entity(&mut self, handle: Handle, exclusive: bool) {
        self.session.selection_set.selected_constraint = None;
        self.session.selection_set.table_cells = None;
        let handles = self.handles_expanded_for_leader_annotations(&[handle]);
        let mut changed = false;

        if exclusive {
            changed = self.session.selection_set.selected.len() != handles.len()
                || handles.iter().any(|handle| !self.session.selection_set.selected.contains(handle));
            self.session.selection_set.selected.clear();
            self.session.selection_set.selected_order.clear();
        }

        for handle in handles {
            if self.session.selection_set.selected.insert(handle) {
                self.session.selection_set.selected_order.push(handle);
                changed = true;
            }
        }
        if changed {
            self.session.bump_selection_set();
        }
    }

    /// Snapshot the current selection as the "previous" set SELECTPREVIOUS
    /// hands back. Called when a command starts, before its own picks replace
    /// the set, and skipped by the commands that only read the set.
    pub fn remember_selection_set(&mut self) {
        let current = self.selected_handles_in_order();
        if current != self.session.selection_set.previous_selected {
            self.session.selection_set.previous_selected = current;
        }
    }

    /// Swap the current selection with the remembered one. Returns the number
    /// of objects restored, or `None` when nothing was remembered.
    pub fn select_previous(&mut self) -> Option<usize> {
        if self.session.selection_set.previous_selected.is_empty() {
            return None;
        }
        let current = self.selected_handles_in_order();
        let previous = std::mem::take(&mut self.session.selection_set.previous_selected);
        self.replace_selection_exact(&previous);
        self.session.selection_set.previous_selected = current;
        Some(previous.len())
    }

    /// Script-facing replacement: preserve exactly the validated input order.
    /// UI picks still use `select_entity` and its leader/annotation expansion.
    #[cfg_attr(target_arch = "wasm32", allow(dead_code))]
    pub fn replace_selection_exact(&mut self, handles: &[Handle]) {
        if self.selected_handles_in_order() == handles {
            return;
        }
        self.session.selection_set.selected_constraint = None;
        self.session.selection_set.selected = handles.iter().copied().collect();
        self.session.selection_set.selected_order = handles.to_vec();
        self.session.bump_selection_set();
    }

    pub fn select_all_visible(&mut self) -> usize {
        let block = self.interaction_block_handle();
        let frozen: Option<HashSet<Handle>> = self
            .interaction_viewport_frozen_layers()
            .map(|layers| layers.iter().copied().collect());
        let annotation_scale = self.displayed_annotation_scale_handle();
        let all_visible = self.annotation_all_visible();
        let concealed = self.hidden_clouds();
        let handles = self
            .session.document
            .block_records
            .iter()
            .find(|record| record.handle == block)
            .map(|record| record.entity_handles.clone())
            .unwrap_or_default();
        let selected = self
            .without_sheet_viewports(&handles)
            .into_iter()
            .filter(|handle| self.passes_selection_filter(*handle))
            .filter(|handle| !self.session.is_reference_only(*handle) && !concealed.contains(handle))
            .filter(|handle| {
                self.session.document.get_entity(*handle).is_some_and(|entity| {
                    self.resident_entity_visible(
                        entity,
                        block,
                        frozen.as_ref(),
                        annotation_scale,
                        all_visible,
                    ) && !self.on_layer_turned_off(entity)
                })
            })
            .collect();
        self.replace_selection(selected);
        self.session.selection_set.selected.len()
    }

    #[cfg(any(test, not(target_arch = "wasm32")))]
    pub fn selection_fingerprint(&mut self) -> u64 {
        if self.session.selection_set.selection_fingerprint_dirty {
            // Same order-independent wrapping-mul XOR fold as
            // `selected_set_sig`: one multiply per handle instead of a
            // SipHash construction each (186k handles on a select-all).
            let mut fingerprint = self.session.selection_set.selected.len() as u64;
            for handle in &self.session.selection_set.selected {
                fingerprint ^= handle.value().wrapping_mul(0x9E37_79B9_7F4A_7C15);
            }
            self.caches.selection_fingerprint_cache = fingerprint;
            self.session.selection_set.selection_fingerprint_dirty = false;
        }
        self.caches.selection_fingerprint_cache
    }

    pub fn selected_handles_in_order(&self) -> Vec<Handle> {
        let mut seen = HashSet::with_capacity_and_hasher(
            self.session.selection_set.selected.len(),
            Default::default(),
        );
        let mut ordered: Vec<_> = Vec::with_capacity(
            self.session.selection_set.selected_order.len(),
        );
        ordered.extend(
            self.session
                .selection_set
                .selected_order
                .iter()
                .copied()
                .filter(|handle| {
                    self.session.selection_set.selected.contains(handle) && seen.insert(*handle)
                }),
        );
        // The common case (order covers the set) has no missing handles:
        // skip the second pass that would only re-probe every handle.
        if seen.len() == self.session.selection_set.selected.len() {
            return ordered;
        }
        let mut missing: Vec<_> = self
            .session.selection_set.selected
            .iter()
            .copied()
            .filter(|handle| seen.insert(*handle))
            .collect();
        missing.sort_unstable_by_key(|handle| handle.value());
        ordered.extend(missing);
        ordered
    }

    /// Remove a single entity from the selection (Shift+click subtractive pick).
    pub fn deselect_entity(&mut self, handle: Handle) {
        let handles = self.handles_expanded_for_leader_annotations(&[handle]);
        let mut changed = false;
        for handle in &handles {
            changed |= self.session.selection_set.selected.remove(handle);
        }
        if changed {
            self.session.selection_set.selected_order.retain(|selected| {
                handles.binary_search_by_key(&selected.value(), |handle| handle.value()).is_err()
            });
            self.session.bump_selection_set();
        }
    }

    pub fn selected_entities(&self) -> Vec<(Handle, &EntityType)> {
        self.selected_handles_in_order()
            .into_iter()
            .filter_map(|h| self.session.document.get_entity(h).map(|e| (h, e)))
            .collect()
    }

    /// Iterates every entity owned by the current layout's block-record.
    /// Returns an empty vec when the block-record is missing or holds no
    /// entity handles (legacy DXF without group-code 330 — we err on the
    /// side of "no candidates" instead of scanning the whole document, so
    /// model-block entities don't leak into a paper-layout selection).
    fn entity_handles_in_block(&self, block: Handle) -> &[Handle] {
        self.session.document.block_records.iter()
            .find(|record| record.handle == block)
            .map(|record| record.entity_handles.as_slice())
            .unwrap_or_default()
    }

    /// The objects QSELECT, FILTER and the layer manager's selection look at.
    /// The layout's own sheet viewport is not one of them, as selecting
    /// everything leaves it out too.
    fn qselect_candidate_handles(&self, scope: crate::filter::QSelectScope) -> Vec<Handle> {
        let block = self.interaction_block_handle();
        let mut handles = match scope {
            crate::filter::QSelectScope::CurrentSpace => self.entity_handles_in_block(block).to_vec(),
            crate::filter::QSelectScope::CurrentSelection => self.selected_handles_in_order(),
        };
        if let Some(sheet) = self.sheet_viewport_in(block) {
            handles.retain(|handle| *handle != sheet);
        }
        handles
    }

    /// The sheet viewport that can be among `block`'s objects: the current
    /// layout's own, when `block` is that layout's sheet. None for model
    /// space (Model, or a viewport being worked in) and for a block being
    /// edited, so a large drawing is not gone through to leave it out.
    fn sheet_viewport_in(&self, block: Handle) -> Option<Handle> {
        if self.current_sheet_block_handle() != Some(block) {
            return None;
        }
        let sheet = self.current_layout_sheet_viewport_handle();
        (!sheet.is_null()).then_some(sheet)
    }

    fn selection_types(&self, block: Handle, current_selection: bool) -> std::cell::Ref<'_, SelectionTypes> {
        let epoch = self.epochs.geometry_epoch;
        let membership = current_selection.then_some(self.session.selection_set.membership_generation);
        let cache = &self.caches.selection_types;
        if !cache.borrow().as_ref().is_some_and(|entry| {
            entry.epoch == epoch && entry.block == block && entry.membership == membership
        }) {
            let selected;
            let candidates = if current_selection {
                selected = self.selected_handles_in_order();
                selected.as_slice()
            } else {
                self.entity_handles_in_block(block)
            };
            // The layout's own sheet viewport is not an object to pick.
            let sheet = self.sheet_viewport_in(block);
            let mut handles = std::collections::BTreeMap::<String, Vec<_>>::new();
            for (index, &handle) in candidates.iter().enumerate() {
                if Some(handle) == sheet {
                    continue;
                }
                if let Some(entity) = self.session.document.get_entity(handle) {
                    let name = crate::entities::traits::entity_type_name(entity);
                    if let Some(existing) = handles.get_mut(name) {
                        existing.push((index, handle));
                    } else {
                        handles.insert(name.to_owned(), vec![(index, handle)]);
                    }
                }
            }
            *cache.borrow_mut() = Some(SelectionTypes { epoch, block, membership, handles });
        }
        std::cell::Ref::map(cache.borrow(), |entry| entry.as_ref().expect("selection types cached"))
    }

    /// Select the current space's objects on `layers` (names, any case).
    /// Returns how many are selected.
    pub fn select_objects_on_layers(&mut self, layers: &[String]) -> usize {
        let handles: HashSet<Handle> = self.objects_on_layers(layers).into_iter().collect();
        self.replace_selection(handles);
        self.session.selection_set.selected.len()
    }

    /// The current space's objects on `layers` (names, any case).
    pub fn objects_on_layers(&self, layers: &[String]) -> Vec<Handle> {
        self.qselect_candidate_handles(crate::filter::QSelectScope::CurrentSpace)
            .into_iter()
            .filter(|h| {
                self.session.document.get_entity(*h).is_some_and(|e| {
                    let layer = &e.common().layer;
                    layers.iter().any(|name| name.eq_ignore_ascii_case(layer))
                })
            })
            .collect()
    }

    /// How many objects `qselect_candidate_handles` gives, counted without
    /// listing them.
    pub fn qselect_candidate_count(&self, scope: crate::filter::QSelectScope) -> usize {
        let block = self.interaction_block_handle();
        let sheet = self.sheet_viewport_in(block);
        match scope {
            crate::filter::QSelectScope::CurrentSpace => {
                let handles = self.entity_handles_in_block(block);
                handles.len() - usize::from(sheet.is_some_and(|sheet| handles.contains(&sheet)))
            }
            crate::filter::QSelectScope::CurrentSelection => {
                let selected = &self.session.selection_set.selected;
                selected.len() - usize::from(sheet.is_some_and(|sheet| selected.contains(&sheet)))
            }
        }
    }

    /// The object types in the scope, by name, with how many of each.
    pub fn qselect_type_counts(&self, scope: crate::filter::QSelectScope) -> Vec<(String, usize)> {
        let types = self.selection_types(
            self.interaction_block_handle(),
            scope == crate::filter::QSelectScope::CurrentSelection,
        );
        types.handles.iter().map(|(name, handles)| (name.clone(), handles.len())).collect()
    }

    /// The values `field` takes on the scope's objects (of `type_name`, when
    /// given), most frequent first, at most `limit` of them.
    pub fn qselect_value_counts(
        &self,
        scope: crate::filter::QSelectScope,
        type_name: Option<&str>,
        field: &str,
        limit: usize,
    ) -> Vec<(String, usize)> {
        use crate::entities::traits::entity_type_name;
        let mut counts = rustc_hash::FxHashMap::<String, usize>::default();
        for h in self.qselect_candidate_handles(scope) {
            let Some(entity) = self.session.document.get_entity(h) else {
                continue;
            };
            if type_name.is_some_and(|wanted| entity_type_name(entity) != wanted) {
                continue;
            }
            if let Some(value) = self.entity_property_value(entity, field) {
                if !value.trim().is_empty() {
                    *counts.entry(value).or_default() += 1;
                }
            }
        }
        let mut counts: Vec<(String, usize)> = counts.into_iter().collect();
        counts.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
        counts.truncate(limit);
        counts
    }

    /// Extends the current selection with every entity in the active
    /// layout that matches one of the selected entities by `(variant,
    /// layer)`. The seed selection stays selected. No-op when nothing is
    /// selected. Returns the number of newly-added entities.
    /// Add every object of the active layout that has the type of a
    /// selected object and the same properties `mode` names (the
    /// SELECTSIMILARMODE bits, see [`SIMILAR_FIELDS`]).
    pub fn select_similar(&mut self, mode: u16) -> usize {
        use crate::entities::traits::entity_type_name;
        if self.session.selection_set.selected.is_empty() {
            return 0;
        }
        let key = |e: &document::EntityType| -> Vec<Option<String>> {
            SIMILAR_FIELDS
                .iter()
                .filter(|(bit, _)| mode & bit != 0)
                .map(|(_, fields)| {
                    fields
                        .iter()
                        .find_map(|field| self.entity_property_value(e, field))
                })
                .collect()
        };
        let mut keys = SimilarKeys::default();
        for entity in self.session.selection_set.selected.iter()
            .filter_map(|handle| self.session.document.get_entity(*handle))
        {
            let name = entity_type_name(entity);
            let signature = key(entity);
            if let Some(existing) = keys.get_mut(name) {
                existing.insert(signature);
            } else {
                keys.entry(name.to_owned()).or_default().insert(signature);
            }
        }
        let epoch = self.epochs.geometry_epoch;
        // Inside a viewport the similar objects are looked for in the model,
        // where the picked ones are, not on the sheet around the viewport.
        let block = self.interaction_block_handle();
        let cached = self.caches.similar_matches.borrow().as_ref()
            .filter(|entry| entry.epoch == epoch && entry.block == block
                && entry.mode == mode && entry.keys == keys)
            .map(|entry| std::sync::Arc::clone(&entry.handles));
        let candidates = cached.unwrap_or_else(|| {
            let types = self.selection_types(block, false);
            let mut matches = Vec::new();
            let layer_index = SIMILAR_FIELDS.iter()
                .filter(|(bit, _)| mode & bit != 0)
                .position(|(bit, _)| *bit == 2);
            for (name, wanted) in &keys {
                let Some(candidates) = types.handles.get(name) else {
                    continue;
                };
                // Layer is an exact match. Reject other layers before
                // formatting the rest of the candidate's property values.
                let layers = layer_index.map(|index| {
                    wanted.iter()
                        .filter_map(|signature| signature[index].as_deref())
                        .collect::<HashSet<_>>()
                });
                matches.extend(candidates.iter().copied().filter(|&(_, handle)| {
                    self.session.document.get_entity(handle).is_some_and(|entity| {
                        layers.as_ref().is_none_or(|layers| {
                            layers.contains(entity.common().layer.as_str())
                        }) && wanted.contains(&key(entity))
                    })
                }));
            }
            if keys.len() > 1 {
                matches.sort_unstable_by_key(|&(index, _)| index);
            }
            let handles = std::sync::Arc::new(matches.into_iter().map(|(_, handle)| handle).collect());
            // Keep the last query for repeated use, without retaining large
            // sets of distinct property strings from unusual seed selections.
            if keys.values().map(|values| values.len()).sum::<usize>() <= 256 {
                *self.caches.similar_matches.borrow_mut() = Some(SimilarMatches {
                    epoch, block, mode, keys, handles: std::sync::Arc::clone(&handles),
                });
            }
            handles
        });
        // Visibility is checked against the live view on every invocation.
        let frozen: HashSet<_> = self.interaction_viewport_frozen_layers()
            .unwrap_or_default().iter().copied().collect();
        let scale = self.pick_annotation_scale();
        let all_visible = self.annotation_all_visible();
        let matches: Vec<_> = candidates.iter().copied().filter(|handle| {
            !self.session.selection_set.selected.contains(handle)
                && self.session.document.get_entity(*handle).is_some_and(|entity| {
                    self.entity_pickable_in_view(
                        *handle,
                        entity,
                        |handle| frozen.contains(&handle),
                        || (scale, all_visible),
                    )
                })
        }).collect();
        for &h in &matches {
            self.session.selection_set.selected.insert(h);
            self.session.selection_set.selected_order.push(h);
        }
        if !matches.is_empty() {
            self.session.bump_selection_set();
        }
        matches.len()
    }

    /// Replace the selection with its complement: every selectable object
    /// in the active layout that isn't currently selected. The candidate
    /// set is the visible wire set, so objects on off/frozen layers (which
    /// can't be picked anyway) are excluded. Returns the new count.
    pub fn invert_selection(&mut self) -> usize {
        let prev: rustc_hash::FxHashSet<Handle> = self.session.selection_set.selected.iter().copied().collect();
        // Handles only: a block copy drawn as a stub names its reference, so
        // the stubs need not be expanded into a copy of every wire.
        let concealed = self.hidden_clouds();
        let all: Vec<Handle> =
            self.whole_hit_test_wires().handles().filter(|handle| !concealed.contains(handle)).collect();
        self.session.selection_set.selected.clear();
        self.session.selection_set.selected_order.clear();
        for h in all {
            if !prev.contains(&h) && !self.session.selection_set.selected.contains(&h) {
                self.session.selection_set.selected.insert(h);
                self.session.selection_set.selected_order.push(h);
            }
        }
        if self.session.selection_set.selected != prev {
            self.session.bump_selection_set();
        }
        self.session.selection_set.selected.len()
    }

    /// Builds a selection from the chosen scope and filter. Exclude mode
    /// keeps candidates that do not match. Append mode unions the result
    /// with the selection that existed before the query.
    ///
    /// `type_name` of `None` means "any type". `property_field` of
    /// `None` skips the property test (only the type filter applies).
    /// The operator's `Any` variant also skips the property test.
    /// Numeric operators (`Gt` / `Lt`) parse both sides as `f64` and
    /// reject anything non-numeric.
    pub fn qselect(
        &mut self,
        scope: crate::filter::QSelectScope,
        type_name: Option<&str>,
        property_field: Option<&str>,
        op: crate::filter::QSelectOp,
        value: &str,
        mode: crate::filter::QSelectMode,
        append: bool,
    ) -> usize {
        let condition = crate::filter::QSelectCondition {
            type_filter: type_name.map(str::to_owned),
            property: property_field.map(|field| crate::filter::QSelectPropertyChoice {
                field: field.to_owned(),
                label: field.to_owned(),
                editor: crate::filter::QSelectValueEditor::Text,
            }),
            operator: op,
            value: value.to_owned(),
        };
        let result = if append {
            crate::filter::QSelectResult::Add
        } else {
            crate::filter::QSelectResult::New
        };
        self.qselect_conditions(scope, &[condition], mode, result)
    }

    /// The scope's objects the conditions find (or, in Exclude mode, don't),
    /// without touching the selection.
    pub fn qselect_matches(
        &self,
        scope: crate::filter::QSelectScope,
        conditions: &[crate::filter::QSelectCondition],
        mode: crate::filter::QSelectMode,
    ) -> Vec<Handle> {
        let filter = crate::filter::qselect::filter_from_conditions(conditions);
        let source = EntityProperties(self);
        let include = matches!(mode, crate::filter::QSelectMode::Include);
        let block = self.interaction_block_handle();
        let sheet = self.sheet_viewport_in(block);
        let candidates = match scope {
            crate::filter::QSelectScope::CurrentSpace => {
                std::borrow::Cow::Borrowed(self.entity_handles_in_block(block))
            }
            crate::filter::QSelectScope::CurrentSelection => {
                std::borrow::Cow::Owned(self.selected_handles_in_order())
            }
        };
        candidates.iter().copied()
            .filter(|h| Some(*h) != sheet)
            .filter(|h| {
                self.session.document
                    .get_entity(*h)
                    .is_some_and(|e| filter.matches(&source, e) == include)
            })
            .collect()
    }

    /// The scope's objects a whole filter finds (or, with `invert`, the
    /// ones it doesn't), without touching the selection.
    pub fn filter_matches(
        &self,
        scope: crate::filter::QSelectScope,
        filter: &crate::filter::Filter,
        invert: bool,
    ) -> Vec<Handle> {
        let source = EntityProperties(self);
        self.qselect_candidate_handles(scope)
            .into_iter()
            .filter(|h| {
                self.session.document
                    .get_entity(*h)
                    .is_some_and(|e| filter.matches(&source, e) != invert)
            })
            .collect()
    }

    /// `handles` become, join or leave the selection.
    pub fn apply_found(
        &mut self,
        handles: Vec<Handle>,
        result: crate::filter::QSelectResult,
    ) -> usize {
        use crate::filter::QSelectResult;
        let selection: HashSet<Handle> = match result {
            QSelectResult::New => handles.into_iter().collect(),
            QSelectResult::Add => self.session.selection_set.selected.iter().copied().chain(handles).collect(),
            QSelectResult::Remove => {
                let found: HashSet<Handle> = handles.into_iter().collect();
                self.session.selection_set.selected
                    .iter()
                    .copied()
                    .filter(|h| !found.contains(h))
                    .collect()
            }
        };
        self.replace_selection(selection);
        self.session.selection_set.selected.len()
    }

    /// Evaluate all conditions against the same candidate set, then apply the
    /// result once: the matches become, join or leave the selection.
    pub fn qselect_conditions(
        &mut self,
        scope: crate::filter::QSelectScope,
        conditions: &[crate::filter::QSelectCondition],
        mode: crate::filter::QSelectMode,
        result: crate::filter::QSelectResult,
    ) -> usize {
        let matches = self.qselect_matches(scope, conditions, mode);
        self.apply_found(matches, result)
    }

    /// Entity type names in the current layout for the selection-filter menu.
    /// Pure additions are folded into the cached set; other changes rebuild it.
    pub fn entity_type_names_in_layout(&self) -> std::sync::Arc<Vec<String>> {
        use crate::entities::traits::entity_type_name;
        let block = self.current_layout_block_handle();
        let epoch = self.epochs.geometry_epoch;
        let mut cache = self.caches.layout_type_names_cache.borrow_mut();
        if let Some(names) = cache.as_mut().filter(|names| names.block == block) {
            if names.epoch == epoch {
                return std::sync::Arc::clone(&names.list);
            }
            // Fold the changes since then in: the status bar asks after every
            // edit, and a rescan of every object of the layout each time cost
            // about a second on a 3.8M-object drawing.
            if let Some(deltas) = self.replay_since(names.epoch) {
                let mut moved = false;
                for (handle, kind) in &deltas {
                    if let Some(old) = names.kinds.remove(handle) {
                        moved |= names.uncount(old);
                    }
                    if matches!(kind, ChangeKind::Removed) {
                        continue;
                    }
                    if let Some(entity) = self.session.document.get_entity(*handle) {
                        if entity.common().owner_handle == block {
                            let kind = names.intern(entity_type_name(entity));
                            names.kinds.insert(*handle, kind);
                            moved |= names.count(kind);
                        }
                    }
                }
                if moved {
                    names.publish();
                }
                names.epoch = epoch;
                return std::sync::Arc::clone(&names.list);
            }
        }

        let mut names = LayoutTypeNames {
            epoch,
            block,
            ..LayoutTypeNames::default()
        };
        if let Some(record) = self
            .session.document
            .block_records
            .iter()
            .find(|record| record.handle == block)
        {
            use crate::par::prelude::*;
            // Scanned in parallel chunks (about 1 s on one thread for 3.8M
            // objects). Tests use tiny chunks so a small drawing spans several.
            const CHUNK: usize = if cfg!(any(test, feature = "test-hooks")) { 2 } else { 64 * 1024 };
            let document = &self.session.document;
            let chunk_kinds: Vec<Vec<(Handle, &str)>> = record
                .entity_handles
                .chunks(CHUNK)
                .collect::<Vec<_>>()
                .into_par_iter()
                .map(|chunk| {
                    chunk
                        .iter()
                        .filter_map(|&handle| {
                            document.get_entity(handle).map(|entity| (handle, entity_type_name(entity)))
                        })
                        .collect()
                })
                .collect();
            for (handle, name) in chunk_kinds.into_iter().flatten() {
                let kind = names.intern(name);
                names.kinds.insert(handle, kind);
                names.count(kind);
            }
        }
        names.publish();
        let list = std::sync::Arc::clone(&names.list);
        *cache = Some(names);
        list
    }

    /// True when `handle`'s entity type is allowed by the selection filter.
    /// The filter stores excluded type names; empty = everything allowed.
    pub fn passes_selection_filter(&self, handle: Handle) -> bool {
        if !self.display_settings.pick_locked && self.is_layer_locked(handle) {
            return false;
        }
        if self.session.selection_set.selection_filter.is_empty() {
            return true;
        }
        match self.session.document.get_entity(handle) {
            Some(e) => !self
                .session.selection_set.selection_filter
                .contains(crate::entities::traits::entity_type_name(e)),
            None => true,
        }
    }

    /// Returns common and type-specific filter properties with the editor
    /// each value needs. Choice editors are enriched from both document
    /// tables and values present in the selected candidate scope.
    pub fn qselect_properties(
        &self,
        type_name: Option<&str>,
        scope: crate::filter::QSelectScope,
    ) -> Vec<crate::filter::QSelectPropertyChoice> {
        self.qselect_properties_with_sample(type_name, scope, None)
    }

    /// Use the picked entity's own property schema, including optional fields
    /// that may not be present on the first entity of this type in the drawing.
    fn qselect_properties_with_sample(
        &self,
        type_name: Option<&str>,
        scope: crate::filter::QSelectScope,
        sample_handle: Option<Handle>,
    ) -> Vec<crate::filter::QSelectPropertyChoice> {
        use crate::filter::{QSelectPropertyChoice, QSelectValueEditor};
        use crate::entities::traits::{entity_type_name, EntityTypeOps};
        use crate::scene::model::object::PropValue;

        let candidate_handles: Vec<Handle> = self
            .qselect_candidate_handles(scope)
            .into_iter()
            .filter(|h| {
                self.session.document
                    .get_entity(*h)
                    .is_some_and(|entity| type_name.is_none_or(|t| entity_type_name(entity) == t))
            })
            .collect();

        let mut layer_options: Vec<String> = self
            .session.document
            .layers
            .iter()
            .map(|layer| layer.name.clone())
            .collect();
        layer_options.sort_by_key(|value| value.to_lowercase());
        let mut linetype_options = vec!["ByLayer".to_string(), "ByBlock".to_string()];
        linetype_options.extend(
            self.session.document
                .line_types
                .iter()
                .map(|linetype| linetype.name.clone()),
        );

        let choice =
            |field: &str, label: String, editor: QSelectValueEditor| QSelectPropertyChoice {
                field: field.to_string(),
                label,
                editor,
            };
        let mut out = vec![
            choice(
                "handle",
                crate::t!("Handle").into_owned(),
                QSelectValueEditor::Text,
            ),
            choice(
                "color",
                crate::t!("Color").into_owned(),
                QSelectValueEditor::Choice(vec!["ByLayer".into(), "ByBlock".into()]),
            ),
            choice(
                "layer",
                crate::t!("Layer").into_owned(),
                QSelectValueEditor::Choice(layer_options.clone()),
            ),
            choice(
                "linetype",
                crate::t!("Linetype").into_owned(),
                QSelectValueEditor::Choice(linetype_options.clone()),
            ),
            choice(
                "linetype_scale",
                crate::t!("Linetype scale").into_owned(),
                QSelectValueEditor::Number,
            ),
            choice(
                "plot_style",
                crate::t!("Plot style").into_owned(),
                QSelectValueEditor::Choice(vec![
                    "ByLayer".into(),
                    "ByBlock".into(),
                    "ByColor".into(),
                ]),
            ),
            choice(
                "lineweight",
                crate::t!("Lineweight").into_owned(),
                QSelectValueEditor::Choice(vec![
                    "ByLayer".into(),
                    "ByBlock".into(),
                    "Default".into(),
                ]),
            ),
            choice(
                "transparency",
                crate::t!("Transparency").into_owned(),
                QSelectValueEditor::Choice(vec!["ByLayer".into()]),
            ),
            choice(
                "hyperlink",
                crate::t!("Hyperlink").into_owned(),
                QSelectValueEditor::Text,
            ),
        ];
        if let Some(t) = type_name {
            let text_style_names: Vec<String> = self
                .session.document
                .text_styles
                .iter()
                .map(|s| s.name.clone())
                .collect();
            let sample = sample_handle
                .and_then(|handle| self.session.document.get_entity(handle))
                .filter(|entity| entity_type_name(entity) == t)
                .or_else(|| {
                    candidate_handles
                        .iter()
                        .copied()
                        .filter_map(|h| self.session.document.get_entity(h))
                        .find(|e| entity_type_name(e) == t)
                });
            if let Some(sample) = sample {
                let mut sections = vec![crate::scene::cache::properties::general_section(sample)];
                if let Some(section) =
                    crate::scene::cache::properties::visualization_section(sample)
                {
                    sections.push(section);
                }
                sections.extend(sample.geometry_properties(&text_style_names));
                for section in sections {
                    for prop in section.props {
                        if out.iter().any(|item| item.field == prop.field) {
                            continue;
                        }
                        let editor = if prop.field == "material" {
                            QSelectValueEditor::Choice(vec![
                                "ByLayer".into(),
                                "ByBlock".into(),
                                "Custom".into(),
                            ])
                        } else {
                            match prop.value {
                                PropValue::PlainText(_) | PropValue::Hyperlink(_) => {
                                    QSelectValueEditor::Text
                                }
                                PropValue::ReadOnly(ref value)
                                | PropValue::ReadOnlyWithTooltip { ref value, .. }
                                | PropValue::EditText(ref value)
                                | PropValue::EditNumber(ref value, _) => {
                                    let field = prop.field.to_ascii_lowercase();
                                    let textual = [
                                        "name",
                                        "text",
                                        "content",
                                        "style",
                                        "tag",
                                        "prompt",
                                        "value",
                                        "description",
                                        "format",
                                        "font",
                                        "path",
                                        "file",
                                        "url",
                                    ]
                                    .iter()
                                    .any(|part| field.contains(part));
                                    if !textual
                                        && crate::entities::common::parse_shown_number(value)
                                            .is_some()
                                    {
                                        QSelectValueEditor::Number
                                    } else {
                                        QSelectValueEditor::Text
                                    }
                                }
                                PropValue::LayerChoice(_) => {
                                    QSelectValueEditor::Choice(layer_options.clone())
                                }
                                PropValue::Choice { ref options, .. }
                                | PropValue::ChoiceWithTooltip { ref options, .. } => {
                                    QSelectValueEditor::Choice(options.clone())
                                }
                                PropValue::EditChoice {
                                    ref value,
                                    ref options,
                                } => {
                                    let mut values = options.clone();
                                    if !values.iter().any(|item| item == value) {
                                        values.push(value.clone());
                                    }
                                    QSelectValueEditor::Choice(values)
                                }
                                PropValue::ColorChoice(_) | PropValue::NamedColorChoice { .. } => {
                                    QSelectValueEditor::Choice(vec![
                                        "ByLayer".into(),
                                        "ByBlock".into(),
                                    ])
                                }
                                PropValue::LwChoice(_) | PropValue::FieldLwChoice { .. } => {
                                    QSelectValueEditor::Choice(vec![
                                        "ByLayer".into(),
                                        "ByBlock".into(),
                                        "Default".into(),
                                    ])
                                }
                                PropValue::LinetypeChoice(_) => {
                                    QSelectValueEditor::Choice(linetype_options.clone())
                                }
                                PropValue::HatchPatternChoice(value) => {
                                    let mut patterns: Vec<String> =
                                        crate::scene::model::hatch_patterns::catalog()
                                            .iter()
                                            .map(|entry| entry.name.clone())
                                            .collect();
                                    if !patterns.iter().any(|item| item == &value) {
                                        patterns.push(value);
                                    }
                                    QSelectValueEditor::Choice(patterns)
                                }
                                PropValue::BoolToggle { .. } => {
                                    QSelectValueEditor::Choice(vec!["false".into(), "true".into()])
                                }
                                PropValue::AttrText { .. } => QSelectValueEditor::Text,
                                PropValue::PluginParam { .. } | PropValue::PluginEdit { .. } => {
                                    // A class parameter's record value is text to the
                                    // quick-select reader; the committed edit stays on
                                    // the class's own record path (API v14).
                                    QSelectValueEditor::Text
                                }
                                PropValue::BlockNumber { .. }
                                | PropValue::BlockChoice { .. }
                                | PropValue::Stepper { .. }
                                | PropValue::ColorVaries
                                | PropValue::LwVaries
                                | PropValue::FieldLwVaries { .. }
                                | PropValue::EntityLink { .. }
                                | PropValue::ParamRow { .. }
                                | PropValue::ParamAddRow
                                | PropValue::ParamsVisibilityToggle(_) => continue,
                            }
                        };
                        out.push(choice(prop.field, prop.label, editor));
                    }
                }
            }
        }

        for property in &mut out {
            let QSelectValueEditor::Choice(options) = &mut property.editor else {
                continue;
            };
            let common_choice = matches!(
                property.field.as_str(),
                "color"
                    | "layer"
                    | "linetype"
                    | "plot_style"
                    | "lineweight"
                    | "transparency"
                    | "material"
            );
            if !common_choice && !options.is_empty() {
                continue;
            }
            for handle in &candidate_handles {
                let Some(entity) = self.session.document.get_entity(*handle) else {
                    continue;
                };
                if let Some(value) = self.entity_property_value(entity, &property.field) {
                    if !options
                        .iter()
                        .any(|option| option.eq_ignore_ascii_case(&value))
                    {
                        options.push(value);
                    }
                }
            }
            options.sort_by_key(|value| value.to_lowercase());
        }
        out
    }

    /// Build editable equality conditions without changing the current selection.
    /// The unique handle and empty values are deliberately not sampled.
    pub fn qselect_conditions_from_entity(
        &self,
        handle: Handle,
    ) -> Vec<crate::filter::QSelectCondition> {
        use crate::filter::{QSelectCondition, QSelectOp, QSelectScope, QSelectValueEditor};
        let Some(entity) = self.session.document.get_entity(handle) else {
            return Vec::new();
        };
        let type_name = crate::entities::traits::entity_type_name(entity).to_owned();
        let mut conditions = vec![QSelectCondition {
            type_filter: Some(type_name.clone()),
            property: None,
            operator: QSelectOp::Eq,
            value: String::new(),
        }];
        let properties = self.qselect_properties_with_sample(
            Some(&type_name),
            QSelectScope::CurrentSpace,
            Some(handle),
        );
        for mut property in properties {
            if property.field == "handle" {
                continue;
            }
            let Some(value) = self.entity_property_value(entity, &property.field) else {
                continue;
            };
            if value.trim().is_empty() {
                continue;
            }
            // Ensure a sampled choice can also be edited, even outside the
            // filter's current-selection scope.
            if let QSelectValueEditor::Choice(options) = &mut property.editor {
                if !options.contains(&value) {
                    options.push(value.clone());
                }
            }
            let condition = QSelectCondition {
                type_filter: Some(type_name.clone()),
                property: Some(property),
                operator: QSelectOp::Eq,
                value,
            };
            if condition.validation_error().is_none() {
                conditions.push(condition);
            }
        }
        conditions
    }

    /// Reads a property value from an entity for QSELECT comparison.
    /// Returns the canonical string used as the left-hand side of the
    /// operator test. Common properties have hand-rolled formatting so
    /// `"ByLayer"` / `"7"` / `"0.30mm"` are stable; everything else
    /// goes through `geometry_properties()` and pulls the matching
    /// row's value out.
    pub fn entity_property_value(
        &self,
        entity: &document::EntityType,
        field: &str,
    ) -> Option<String> {
        use crate::entities::traits::EntityTypeOps;
        use crate::scene::model::object::PropValue;
        match field {
            // The type test as a property, so a command-line filter can match
            // type names with the same wildcards and comparisons as any other
            // value. The dialog keeps using `Condition::type_filter` directly.
            "type" => Some(crate::entities::traits::entity_type_name(entity).to_string()),
            "handle" => Some(entity.common().handle.value().to_string()),
            "layer" => Some(entity.common().layer.clone()),
            "color" => Some(
                entity
                    .common()
                    .color_name
                    .clone()
                    .unwrap_or_else(|| Self::format_color(entity.common().color)),
            ),
            "linetype" => Some(if entity.common().linetype.is_empty() {
                "ByLayer".to_string()
            } else {
                entity.common().linetype.clone()
            }),
            "linetype_scale" => Some(crate::entities::common::format_decimal(
                entity.common().linetype_scale,
            )),
            "plot_style" => Some(
                match entity.common().plotstyle_flags {
                    0 => "ByLayer",
                    1 => "ByBlock",
                    _ => "ByColor",
                }
                .to_string(),
            ),
            "lineweight" => Some(Self::format_lineweight(entity.common().line_weight)),
            "transparency" => Some(match entity.common().transparency {
                document::types::Transparency::ByLayer => "ByLayer".to_string(),
                document::types::Transparency::ByBlock => "ByBlock".to_string(),
                document::types::Transparency::Explicit(alpha) => {
                    ((alpha as f64 / 255.0 * 100.0).round() as u32).to_string()
                }
            }),
            "hyperlink" => Some(pe_url_of(entity).unwrap_or_default().to_owned()),
            "material" => Some(
                match entity.common().material_flags {
                    0 => "ByLayer",
                    1 => "ByBlock",
                    _ => "Custom",
                }
                .to_string(),
            ),
            _ => {
                let text_style_names: Vec<String> = self
                    .session.document
                    .text_styles
                    .iter()
                    .map(|s| s.name.clone())
                    .collect();
                let mut sections = vec![crate::scene::cache::properties::general_section(entity)];
                if let Some(section) =
                    crate::scene::cache::properties::visualization_section(entity)
                {
                    sections.push(section);
                }
                sections.extend(entity.geometry_properties(&text_style_names));
                let prop = sections
                    .into_iter()
                    .flat_map(|s| s.props)
                    .find(|p| p.field == field)?;
                Some(match prop.value {
                    PropValue::ReadOnly(s)
                    | PropValue::ReadOnlyWithTooltip { value: s, .. }
                    | PropValue::EditText(s)
                    | PropValue::EditNumber(s, _)
                    | PropValue::PlainText(s)
                    | PropValue::Hyperlink(s) => s,
                    PropValue::LayerChoice(s) => s,
                    PropValue::Choice { selected, .. }
                    | PropValue::ChoiceWithTooltip { selected, .. } => selected,
                    PropValue::EditChoice { value, .. } => value,
                    PropValue::ColorChoice(c) => Self::format_color(c),
                    PropValue::NamedColorChoice { name, .. } => name,
                    PropValue::LwChoice(lw) | PropValue::FieldLwChoice { value: lw, .. } => {
                        Self::format_lineweight(lw)
                    }
                    PropValue::LinetypeChoice(s) => s,
                    PropValue::HatchPatternChoice(s) => s,
                    PropValue::BoolToggle { value, .. } => value.to_string(),
                    PropValue::AttrText { value, .. } => value,
                    PropValue::PluginParam { value, .. } | PropValue::PluginEdit { value, .. } => value,
                    PropValue::Stepper { display, .. } => display,
                    PropValue::BlockNumber { .. }
                    | PropValue::BlockChoice { .. }
                    | PropValue::ColorVaries
                    | PropValue::LwVaries
                    | PropValue::FieldLwVaries { .. }
                    | PropValue::EntityLink { .. }
                    | PropValue::ParamRow { .. }
                    | PropValue::ParamAddRow
                    | PropValue::ParamsVisibilityToggle(_) => return None,
                })
            }
        }
    }

    fn format_color(c: document::types::Color) -> String {
        use document::types::Color;
        match c {
            Color::ByLayer => "ByLayer".to_string(),
            Color::None => "None".to_string(),
            Color::ByBlock => "ByBlock".to_string(),
            Color::Index(i) => i.to_string(),
            Color::Rgb { r, g, b } => format!("{},{},{}", r, g, b),
        }
    }

    fn format_lineweight(lw: document::types::LineWeight) -> String {
        use document::types::LineWeight;
        match lw {
            LineWeight::ByLayer => "ByLayer".to_string(),
            LineWeight::ByBlock => "ByBlock".to_string(),
            LineWeight::Default => "Default".to_string(),
            LineWeight::Value(v) => format!("{:.2}mm", v as f64 / 100.0),
        }
    }

    // ── Erase ─────────────────────────────────────────────────────────────

    pub fn erase_entities(&mut self, handles: &[Handle]) {
        let handles = self.without_sheet_viewports(handles);
        self.remove_entities(&handles, true, true, true);
    }

    /// Replace only planned sources, preserving annotations or leaders not exploded.
    pub fn erase_entities_exact(&mut self, handles: &[Handle]) {
        let handles = self.without_sheet_viewports(handles);
        self.remove_entities(&handles, true, true, false);
    }

    /// Like [`erase_entities`](Self::erase_entities) but without the
    /// reference-only skip. The plugin owns reference-only entities and
    /// removes them through the plugin host API; locked-layer policy stays
    /// enforced either way.
    pub fn erase_entities_plugin(&mut self, handles: &[Handle]) {
        let handles = self.without_sheet_viewports(handles);
        self.remove_entities(&handles, true, false, true);
    }

    /// Erase entities a constraint owns, such as the dimension it draws.
    /// Ownership, not the layer, decides: a locked layer must not keep a
    /// measurement alive after the geometry it measured is gone. The
    /// reference-only skip is bypassed as well; a constraint-owned dimension is
    /// never plugin-designated.
    pub fn erase_constraint_owned(&mut self, handles: &[Handle]) {
        self.remove_entities(handles, false, false, true);
    }

    /// Roll back entities created by the current command after a downstream
    /// registration failure. These entities were never successful command
    /// results, so locked-layer edit policy must not prevent their removal.
    /// The shared removal path keeps first-touch undo state, history objects,
    /// groups, selection, and derived caches coherent.
    pub fn rollback_new_entities(&mut self, handles: &[Handle]) {
        self.remove_entities(handles, false, false, true);
    }

    fn remove_entities(
        &mut self,
        handles: &[Handle],
        respect_layer_locks: bool,
        respect_reference_only: bool,
        expand_linked: bool,
    ) {
        let erase_handles = if expand_linked {
            let mut linked = self.handles_expanded_for_leader_annotations(handles);
            // A wall takes the doors, windows and openings in it along, an
            // object its tags.
            let held = crate::entities::arch::held_by(&self.session.document, &linked);
            linked.extend(held);
            linked
        } else {
            handles.to_vec()
        };
        crate::entities::arch::keep_plans(&self.session.document, &erase_handles);

        // One pass over document.objects instead of a scan per erased handle.
        let mut managers_by_section: HashMap<Handle, Vec<Handle>> = HashMap::default();
        for (handle, object) in self.session.document.objects.iter() {
            if let ObjectType::ClassObject(object) = object {
                if let document::objects::ClassObjectData::SectionManager(manager) = &object.data {
                    for &section in &manager.sections {
                        managers_by_section
                            .entry(section)
                            .or_default()
                            .push(*handle);
                    }
                }
            }
        }

        let mut handle_set: HashSet<Handle> = HashSet::default();
        let mut erased: Vec<(Handle, ChangeKind)> = Vec::new();
        let mut candidate_block_handles: Vec<Handle> = Vec::new();
        let mut sentinel_handles: Vec<(Handle, ChangeKind)> = Vec::new();
        let mut selection_changed = false;
        let mut hover_changed = false;

        for &h in &erase_handles {
            // Objects on a locked layer can't be erased. Reference-only
            // entities are plugin-owned: only the plugin-owned erase path
            // may remove them.
            if respect_layer_locks && self.is_layer_locked(h) {
                continue;
            }
            if respect_reference_only && (self.session.is_reference_only(h) || self.native_edit_disabled(h))
            {
                continue;
            }
            let settings_handle = self.session.document.get_entity(h).and_then(|entity| match entity {
                EntityType::Extended(extended) => match &extended.data {
                    document::entities::ExtendedEntityData::SectionObject(data)
                        if !data.settings_handle.is_null() =>
                    {
                        Some(data.settings_handle)
                    }
                    _ => None,
                },
                _ => None,
            });
            if let Some(entity) = self.session.document.get_entity(h) {
                let owner = entity.common().owner_handle;
                if !owner.is_null() {
                    candidate_block_handles.push(owner);
                }
                if matches!(entity, EntityType::Block(_) | EntityType::BlockEnd(_)) {
                    sentinel_handles.push((h, ChangeKind::Removed));
                }
                self.session
                    .erased_dictionaries
                    .extend(crate::scene::block_actions::instance::extension_dictionaries(entity));
            }
            let section_managers: Vec<Handle> =
                managers_by_section.get(&h).cloned().unwrap_or_default();
            // Delta-undo: capture the removed entity so an undo can re-insert it.
            if self.session.is_recording_undo() {
                let before = self.session.document.get_entity_arc(h);
                self.record_undo_before(h, before);
                if let Some(settings_handle) = settings_handle {
                    let before = self.session.document.objects.get(&settings_handle).cloned();
                    self.session.record_undo_object_before(settings_handle, before);
                }
                for &manager_handle in &section_managers {
                    let before = self.session.document.objects.get(&manager_handle).cloned();
                    self.session.record_undo_object_before(manager_handle, before);
                }
                // The designation set is scene state, not document state: a
                // designated entity's set entry joins the same first-touch
                // recording so undo restores entity and designation together.
                if self.session.visibility.reference_only.is_marked(h) {
                    self.record_undo_reference_designation_before(h);
                }
            }
            self.remove_image_definition_reactor(h);
            self.delete_solid_history(h);
            if let Some(settings_handle) = settings_handle {
                self.session.document.objects.remove(&settings_handle);
            }
            for manager_handle in section_managers {
                if let Some(ObjectType::ClassObject(object)) =
                    self.session.document.objects.get_mut(&manager_handle)
                {
                    if let document::objects::ClassObjectData::SectionManager(manager) =
                        &mut object.data
                    {
                        manager.sections.retain(|section| *section != h);
                    }
                }
            }
            self.remember_removed_cache_categories(h);
            // A COGO point leaves the drawing's point database and point groups with it.
            if self.session.document.get_entity(h).is_some_and(|e| {
                crate::entities::civil::civil_class(e) == Some("AECC_COGO_POINT")
            }) {
                if self.session.is_recording_undo() {
                    let points: Vec<(Handle, ObjectType)> = self
                        .session.document
                        .objects
                        .iter()
                        .filter(|(_, o)| {
                            matches!(o, ObjectType::Civil(a) if a.dxf_name.starts_with("AECC_POINT")
                                || a.dxf_name == "AECC_QUERY_STATEMENT")
                        })
                        .map(|(h, o)| (*h, o.clone()))
                        .collect();
                    for (handle, before) in points {
                        self.session.record_undo_object_before(handle, Some(before));
                    }
                }
                let _ = document::classes::aec::civil::remove_cogo_point(&mut self.session.document, h);
            }
            self.session.document.remove_entity_arc(h);
            // The set entry dies with its entity (an absent entity is never
            // reference-only). Undo restores it through the recorded channel.
            self.session.visibility.reference_only.remove(h);
            selection_changed |= self.session.selection_set.selected.remove(&h);
            if self.highlights.hover_highlight == Some(h) {
                self.highlights.hover_highlight = None;
                self.highlights.hover_expanded.clear();
                hover_changed = true;
            }
            hover_changed |= self.highlights.constraint_hover_highlights.remove(&h);
            hover_changed |= self.highlights.box_hover_highlights.remove(&h);
            if self
                .highlights.constraint_hover_refs
                .iter()
                .any(|reference| reference.entity == h)
            {
                self.highlights.constraint_hover_refs.clear();
                self.highlights.constraint_hover_wires.clear();
                self.highlights.constraint_hover_highlights.clear();
                hover_changed = true;
            }
            self.clear_derived_caches_for(h);
            handle_set.insert(h);
            erased.push((h, ChangeKind::Removed));
        }
        crate::entities::layout_sheet::sync_layout_viewports(
            &mut self.session.document,
            erased.iter().map(|(handle, _)| *handle),
        );
        // Erased dimensions take their DIMASSOC along.
        self.detach_erased_dimension_associations(&handle_set);
        // The walls an erased wall or opening joined or cut close again.
        let gone: Vec<Handle> = erased.iter().map(|(handle, _)| *handle).collect();
        let written = crate::entities::arch::redraw_neighbours(&mut self.session.document, &gone);
        erased.extend(self.keep_written(written).into_iter().map(|handle| (handle, ChangeKind::Modified)));
        // Once for the whole batch: per handle this is quadratic in the selection.
        if selection_changed {
            self.session.selection_set.selected_order
                .retain(|selected| !handle_set.contains(selected));
            self.session.bump_selection_set();
        } else if hover_changed {
            self.bump_hover();
        }
        // Capture exactly the group objects that this erase will rewrite, plus
        // the group dictionary when an emptied group will be removed. Do this
        // before taking mutable object-map borrows below.
        if self.session.is_recording_undo() && !handle_set.is_empty() {
            let affected_groups: Vec<(Handle, ObjectType)> = self
                .session.document
                .objects
                .iter()
                .filter_map(|(&handle, object)| match object {
                    ObjectType::Group(group)
                        if group.entities.iter().any(|h| handle_set.contains(h)) =>
                    {
                        Some((handle, object.clone()))
                    }
                    _ => None,
                })
                .collect();
            if !affected_groups.is_empty() {
                let removes_group = affected_groups.iter().any(|(_, object)| {
                    matches!(
                        object,
                        ObjectType::Group(group)
                            if group.entities.iter().all(|h| handle_set.contains(h))
                    )
                });
                if removes_group {
                    let dictionary = self.session.document.header.acad_group_dict_handle;
                    let dictionary_before = self.session.document.objects.get(&dictionary).cloned();
                    self.session.record_undo_object_before(dictionary, dictionary_before);
                }
                for (handle, object) in affected_groups {
                    self.session.record_undo_object_before(handle, Some(object));
                }
            }
        }
        // Remove erased handles from all groups; delete groups that become empty.
        let group_dict_handle = self.session.document.header.acad_group_dict_handle;
        let to_remove: Vec<Handle> = self
            .session.document
            .objects
            .values_mut()
            .filter_map(|obj| match obj {
                ObjectType::Group(g) => {
                    g.entities.retain(|h| !handle_set.contains(h));
                    if g.entities.is_empty() {
                        Some(g.handle)
                    } else {
                        None
                    }
                }
                _ => None,
            })
            .collect();
        for gh in &to_remove {
            if let Some(ObjectType::Dictionary(dict)) =
                self.session.document.objects.get_mut(&group_dict_handle)
            {
                dict.entries.retain(|(_, h)| h != gh);
            }
            self.session.document.objects.remove(gh);
        }
        // Deleting top-level entities/inserts leaves block definitions intact.
        // Report the exact erased handles so derived caches drop just those and
        // the resident set removes only their wires (bump_entities drops them
        // from the tessellation memos too).
        if !erased.is_empty() {
            let touched_blocks =
                self.touched_block_definition_names(&sentinel_handles, &candidate_block_handles, &[]);
            // Erasing drawn objects leaves the index naming handles that are
            // gone, which no query minds; erasing from a definition changes
            // the block graph.
            if !touched_blocks.is_empty() {
                self.invalidate_dependency_index();
            }
            self.invalidate_association_hints();
            if touched_blocks.is_empty() {
                self.bump_entities(&erased);
            } else {
                self.bump_entities_with_block_deps(&erased, &[], &touched_blocks, false);
            }
        }
    }

    /// Restore erased Arc-backed entities without re-linking their still-present
    /// block-record handles. Used by OOPS and history replay.
    pub fn restore_erased_entities(&mut self, entities: Vec<Arc<EntityType>>) -> Vec<Handle> {
        let mut restored = Vec::with_capacity(entities.len());
        let mut changes = Vec::with_capacity(entities.len());
        for entity in entities {
            let handle = entity.common().handle;
            if handle.is_null() || self.session.document.get_entity(handle).is_some() {
                continue;
            }
            if self.session.is_recording_undo() {
                self.record_undo_before(handle, None);
            }
            // OOPS restores entities without replaying the erased object images.
            let entity = if matches!(entity.as_ref(), EntityType::RasterImage(_)) {
                let mut image = (*entity).clone();
                self.session.ensure_image_definition(&mut image);
                Arc::new(image)
            } else {
                entity
            };
            if self.session.document.restore_entity_arc(entity).is_some() {
                self.reseed_derived_caches(handle);
                restored.push(handle);
                changes.push((handle, ChangeKind::Added));
            }
        }
        if !changes.is_empty() {
            crate::entities::layout_sheet::sync_layout_viewports(
                &mut self.session.document,
                restored.iter().copied(),
            );
            self.note_dependency_changes(&changes);
            self.invalidate_association_hints();
            self.bump_entities(&changes);
        }
        restored
    }
}

/// SELECTSIMILARMODE's default: layer and name.
pub const SELECT_SIMILAR_DEFAULT: u16 = 130;

/// The SELECTSIMILARMODE bits and the property each compares; the first
/// field an object has is its value.
const SIMILAR_FIELDS: &[(u16, &[&str])] = &[
    (1, &["color"]),
    (2, &["layer"]),
    (4, &["linetype"]),
    (8, &["linetype_scale"]),
    (16, &["lineweight"]),
    (32, &["plot_style"]),
    (64, &["style", "style_name", "dimension_style"]),
    (128, &["block"]),
];

#[cfg(test)]
mod tests {
    /// The type list is gathered chunk by chunk in parallel: types from every
    /// chunk show, and an erase that removes the last of a type drops it.
    #[test]
    fn layout_type_names_cover_every_chunk_and_follow_erases() {
        use document::entities::{Circle, Line};
        use document::types::Vector3;
        let mut scene = crate::scene::Scene::new();
        let line = || {
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(1.0, 0.0, 0.0),
            ))
        };
        for _ in 0..5 {
            scene.add_entity(line());
        }
        let circle = scene.add_entity(EntityType::Circle(Circle::from_coords(0.0, 0.0, 0.0, 1.0)));
        scene.add_entity(line());
        assert_eq!(
            *scene.entity_type_names_in_layout(),
            vec!["Circle".to_string(), "Line".to_string()]
        );

        scene.erase_entities(&[circle]);

        assert_eq!(
            *scene.entity_type_names_in_layout(),
            vec!["Line".to_string()]
        );
    }

    /// #5902: a save leaves out the extension dictionary of an erased object
    /// with everything in it; undo, OOPS and an object that took it over keep it.
    #[test]
    fn a_save_leaves_out_what_an_erased_object_owned() {
        use document::entities::Line;
        use document::objects::{Dictionary, ObjectType, XRecord};
        let mut scene = crate::scene::Scene::new();
        let line = |scene: &mut crate::scene::Scene| {
            scene.add_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0)))
        };
        let (erased, kept) = (line(&mut scene), line(&mut scene));
        let document = &mut scene.session.document;
        let mut owned = Vec::new();
        for owner in [erased, kept] {
            let (root, record) = (document.allocate_handle(), document.allocate_handle());
            let mut dictionary = Dictionary::new();
            dictionary.handle = root;
            dictionary.owner = owner;
            dictionary.entries.push(("QA".into(), record));
            let mut data = XRecord::new();
            data.handle = record;
            data.owner = root;
            document.objects.insert(root, ObjectType::Dictionary(dictionary));
            document.objects.insert(record, ObjectType::XRecord(data));
            document.get_entity_mut(owner).unwrap().common_mut().xdictionary_handle = Some(root);
            owned.push([root, record]);
        }
        let saved = |scene: &crate::scene::Scene, handles: [Handle; 2]| {
            let document = scene.document_for_save_with(|_| ());
            handles.map(|h| document.objects.contains_key(&h))
        };
        let entity = scene.session.document.get_entity_arc(erased).unwrap();
        scene.erase_entities(&[erased]);
        assert_eq!(saved(&scene, owned[0]), [false; 2]);
        assert_eq!(saved(&scene, owned[1]), [true; 2]);
        scene.restore_erased_entities(vec![entity]);
        assert_eq!(saved(&scene, owned[0]), [true; 2], "brought back");
        scene.erase_entities(&[erased]);
        assert_eq!(saved(&scene, owned[0]), [false; 2]);
        let taker = scene.session.document.get_entity_mut(kept).unwrap();
        taker.common_mut().xdictionary_handle = Some(owned[0][0]);
        assert_eq!(saved(&scene, owned[0]), [true; 2], "another object has it");
    }

    /// #5965: the handle of an erased object's dictionary can name something
    /// else, in the next drawing or after an undo gave it back.
    #[test]
    fn a_save_keeps_what_took_the_handle_of_an_erased_dictionary() {
        use document::entities::Line;
        use document::objects::{Dictionary, ObjectType, XRecord};
        for (replaced, record_at_it) in [(true, true), (false, true), (false, false)] {
            let mut scene = crate::scene::Scene::new();
            let add = |scene: &mut crate::scene::Scene| {
                scene.add_entity(EntityType::Line(Line::from_coords(0.0, 0.0, 0.0, 1.0, 0.0, 0.0)))
            };
            let erased = add(&mut scene);
            let taken = Handle::new(0x5000);
            let line = scene.session.document.get_entity_mut(erased).unwrap();
            line.common_mut().xdictionary_handle = Some(taken);
            scene.erase_entities(&[erased]);
            assert!(scene.session.erased_dictionaries.contains(&taken));
            if replaced {
                scene.clear();
                assert!(scene.session.erased_dictionaries.is_empty());
            }
            // The handle of an XRECORD in a line's dictionary, or of the
            // dictionary of a layer.
            let owner = if record_at_it {
                let line = add(&mut scene);
                let root = Handle::new(0x4fff);
                let mut dictionary = Dictionary::new();
                dictionary.handle = root;
                dictionary.owner = line;
                dictionary.entries.push(("TEST".into(), taken));
                let document = &mut scene.session.document;
                document.objects.insert(root, ObjectType::Dictionary(dictionary));
                document.get_entity_mut(line).unwrap().common_mut().xdictionary_handle = Some(root);
                root
            } else {
                scene.session.document.layers.get("0").unwrap().handle
            };
            let object = if record_at_it {
                let mut record = XRecord::new();
                record.handle = taken;
                record.owner = owner;
                ObjectType::XRecord(record)
            } else {
                let mut dictionary = Dictionary::new();
                dictionary.handle = taken;
                dictionary.owner = owner;
                ObjectType::Dictionary(dictionary)
            };
            scene.session.document.objects.insert(taken, object);
            let saved = scene.document_for_save_with(|_| ());
            assert!(saved.objects.contains_key(&taken), "{replaced} {record_at_it}");
        }
    }

    #[test]
    fn erasing_part_of_a_selection_keeps_the_rest_in_pick_order() {
        let mut scene = crate::scene::Scene::new();
        let mut line = |y| {
            scene.add_entity(document::EntityType::Line(
                document::entities::Line::from_coords(0.0, y, 0.0, 1.0, y, 0.0),
            ))
        };
        let (a, b, c) = (line(0.0), line(1.0), line(2.0));
        for handle in [c, b, a] {
            scene.select_entity(handle, false);
        }

        scene.erase_entities(&[b]);

        assert_eq!(scene.selected_handles_in_order(), vec![c, a]);
    }

    #[test]
    fn qselect_sample_matches_identical_entities_without_unique_handles() {
        use crate::filter::{QSelectMode, QSelectScope};
        use document::entities::Line;
        use document::types::Vector3;
        let mut scene = Scene::new();
        let line = || {
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(10.0, 0.0, 0.0),
            ))
        };
        let first = scene.add_entity(line());
        let second = scene.add_entity(line());
        scene.select_entity(second, false);
        let before = scene.session.selection_set.selected.clone();
        let conditions = scene.qselect_conditions_from_entity(first);
        assert_eq!(
            scene.session.selection_set.selected, before,
            "sampling must not change the selection"
        );
        assert!(conditions.iter().any(|condition| condition
            .property
            .as_ref()
            .is_some_and(|property| property.field == "layer")));
        assert!(conditions.iter().all(|condition| condition
            .property
            .as_ref()
            .is_none_or(|property| property.field != "handle")));
        assert!(conditions
            .iter()
            .all(|condition| condition.validation_error().is_none()));
        assert_eq!(
            scene.qselect_conditions(
                QSelectScope::CurrentSpace,
                &conditions,
                QSelectMode::Include,
                crate::filter::QSelectResult::New,
            ),
            2
        );
        assert!(scene.session.selection_set.selected.contains(&first) && scene.session.selection_set.selected.contains(&second));
    }

    /// #2611: samples of two types find objects like either one, and a typed
    /// number matches its displayed value whatever the precision.
    #[test]
    fn qselect_samples_of_two_types_and_numbers_compare_as_numbers() {
        use crate::filter::{QSelectMode, QSelectScope};
        use document::entities::{Circle, Line};
        use document::types::Vector3;
        let mut scene = Scene::new();
        let line = scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::ZERO,
            Vector3::new(10.0, 0.0, 0.0),
        )));
        let mut circle = Circle::new();
        circle.radius = 3.0;
        let circle = scene.add_entity(EntityType::Circle(circle));
        let mut conditions = scene.qselect_conditions_from_entity(line);
        conditions.extend(scene.qselect_conditions_from_entity(circle));
        let found = scene.qselect_conditions(
            QSelectScope::CurrentSpace,
            &conditions,
            QSelectMode::Include,
            crate::filter::QSelectResult::New,
        );
        assert_eq!(found, 2, "a Line and a Circle sample find both");

        assert!(crate::filter::compare::values_equal("10.0000", "10"));
        assert!(!crate::filter::compare::values_equal("10.0000", "10.5"));
        assert!(crate::filter::compare::values_equal("Walls", "WALLS"));
    }

    /// #2611: Quick Select on the shared filter engine. Layer patterns work,
    /// an untyped condition holds for every type group, and Exclude keeps the
    /// rest.
    #[test]
    fn qselect_runs_on_the_filter_engine_with_patterns_and_type_groups() {
        use crate::filter::{
            QSelectCondition, QSelectMode, QSelectOp, QSelectPropertyChoice, QSelectScope,
            QSelectValueEditor,
        };
        use document::entities::{Circle, Line};
        use document::types::Vector3;
        let mut scene = Scene::new();
        for name in ["FAL-KULSO", "AJTO"] {
            let _ = scene
                .session.document
                .layers
                .add(document::tables::Layer::new(name));
        }
        let mut add = |entity: EntityType, layer: &str| {
            let mut entity = entity;
            entity.common_mut().layer = layer.to_string();
            scene.add_entity(entity)
        };
        let line = || {
            EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(1.0, 0.0, 0.0),
            ))
        };
        let circle = || EntityType::Circle(Circle::new());
        let wall_line = add(line(), "FAL-KULSO");
        let wall_circle = add(circle(), "FAL-KULSO");
        let door_line = add(line(), "AJTO");
        let condition =
            |type_filter: Option<&str>, field: Option<&str>, value: &str| QSelectCondition {
                type_filter: type_filter.map(str::to_owned),
                property: field.map(|field| QSelectPropertyChoice {
                    field: field.to_owned(),
                    label: field.to_owned(),
                    editor: QSelectValueEditor::Text,
                }),
                operator: QSelectOp::Eq,
                value: value.to_owned(),
            };
        let layer_fal = condition(None, Some("layer"), "FAL*");
        assert_eq!(
            scene.qselect_conditions(
                QSelectScope::CurrentSpace,
                &[layer_fal.clone()],
                QSelectMode::Include,
                crate::filter::QSelectResult::New
            ),
            2
        );
        assert!(scene.session.selection_set.selected.contains(&wall_line) && scene.session.selection_set.selected.contains(&wall_circle));
        // Line or Circle, both on FAL*: the door line is left out.
        let typed = [
            condition(Some("Line"), None, ""),
            condition(Some("Circle"), None, ""),
            layer_fal,
        ];
        assert_eq!(
            scene.qselect_conditions(
                QSelectScope::CurrentSpace,
                &typed,
                QSelectMode::Include,
                crate::filter::QSelectResult::New
            ),
            2
        );
        assert_eq!(
            scene.qselect_conditions(
                QSelectScope::CurrentSpace,
                &typed,
                QSelectMode::Exclude,
                crate::filter::QSelectResult::New
            ),
            1
        );
        assert!(scene.session.selection_set.selected.contains(&door_line));
    }
    #[test]
    fn pe_url_of_reads_standard_hyperlink_xdata() {
        use document::entities::Point;
        use document::xdata::{ExtendedDataRecord, XDataValue};

        let mut doc = Document::new();

        // An entity carrying a PE_URL hyperlink resolves to that link.
        let mut linked = Point::new();
        let mut rec = ExtendedDataRecord::new("PE_URL");
        rec.add_value(XDataValue::String("https://example.com/gui".to_string()));
        linked.common.extended_data.add_record(rec);
        let linked_handle = doc
            .add_entity(EntityType::Point(linked))
            .expect("linked entity added");
        assert_eq!(
            pe_url_of(doc.get_entity(linked_handle).unwrap()),
            Some("https://example.com/gui")
        );

        // No PE_URL record -> None.
        let plain_handle = doc
            .add_entity(EntityType::Point(Point::new()))
            .expect("plain entity added");
        assert_eq!(pe_url_of(doc.get_entity(plain_handle).unwrap()), None);

        // Empty string in the record -> None.
        let mut empty = Point::new();
        let mut empty_rec = ExtendedDataRecord::new("PE_URL");
        empty_rec.add_value(XDataValue::String(String::new()));
        empty_rec.add_value(XDataValue::String("https://description.invalid/".into()));
        empty.common.extended_data.add_record(empty_rec);
        let empty_handle = doc
            .add_entity(EntityType::Point(empty))
            .expect("empty-link entity added");
        assert_eq!(pe_url_of(doc.get_entity(empty_handle).unwrap()), None);
    }

    use super::*;

    #[test]
    fn bulk_selection_matches_selecting_one_at_a_time() {
        use document::entities::Line;
        use document::types::Vector3;

        let build = || {
            let mut scene = Scene::new();
            let handles: Vec<_> = (0..40)
                .map(|k| {
                    let x = k as f64;
                    scene.add_entity(EntityType::Line(Line::from_points(
                        Vector3::new(x, 0.0, 0.0),
                        Vector3::new(x + 1.0, 0.0, 0.0),
                    )))
                })
                .collect();
            (scene, handles)
        };

        // Picked in an order that is neither creation nor handle order.
        let picked = |handles: &[Handle]| -> Vec<Handle> {
            let mut order: Vec<_> = handles.iter().copied().collect();
            order.reverse();
            order.retain(|h| h.value() % 3 != 0);
            order
        };

        let (mut one_at_a_time, handles) = build();
        let order = picked(&handles);
        for &handle in &order {
            one_at_a_time.select_entity(handle, false);
        }

        let (mut in_bulk, handles) = build();
        in_bulk.select_entities(&picked(&handles));

        assert_eq!(
            in_bulk.selected_handles_in_order(),
            one_at_a_time.selected_handles_in_order(),
            "the bulk path must select the same entities in the same order",
        );

        // And removing a subset must agree too.
        let drop: Vec<_> = order.iter().copied().take(7).collect();
        for &handle in &drop {
            one_at_a_time.deselect_entity(handle);
        }
        in_bulk.deselect_entities(&drop);
        assert_eq!(
            in_bulk.selected_handles_in_order(),
            one_at_a_time.selected_handles_in_order(),
            "the bulk removal must leave the same selection in the same order",
        );
    }

    #[test]
    fn the_leader_index_matches_a_document_walk() {
        use document::entities::Leader;
        use document::types::Vector3;

        let mut scene = Scene::new();
        let line = |x: f64| {
            EntityType::Line(document::entities::Line::from_points(
                Vector3::new(x, 0.0, 0.0),
                Vector3::new(x + 1.0, 0.0, 0.0),
            ))
        };
        let annotation = scene.add_entity(line(0.0));
        let unrelated = scene.add_entity(line(5.0));
        let mut leader_on = |target: Handle| {
            let mut leader = Leader::default();
            leader.annotation_handle = target;
            scene.add_entity(EntityType::Leader(Box::new(leader)))
        };
        // Two leaders share one annotation; a third points nowhere.
        let first = leader_on(annotation);
        let second = leader_on(annotation);
        let dangling = leader_on(Handle::NULL);

        // The walk this replaced, written out so the index is compared against
        // behaviour rather than against itself.
        let by_walk = |handle: Handle| -> Vec<Handle> {
            let mut out = vec![handle];
            if let Some(EntityType::Leader(leader)) = scene.session.document.get_entity(handle) {
                if !leader.annotation_handle.is_null() {
                    out.push(leader.annotation_handle);
                }
            }
            out.extend(scene.session.document.entities().filter_map(|entity| match entity {
                EntityType::Leader(leader)
                    if !leader.annotation_handle.is_null()
                        && leader.annotation_handle == handle =>
                {
                    Some(entity.common().handle)
                }
                _ => None,
            }));
            out.sort_unstable_by_key(Handle::value);
            out.dedup();
            out
        };

        for handle in [annotation, unrelated, first, second, dangling] {
            assert_eq!(
                scene.handles_expanded_for_leader_annotations(&[handle]),
                by_walk(handle),
                "the index must answer exactly what the walk answered",
            );
        }
        let expanded = scene.handles_expanded_for_leader_annotations(&[annotation]);
        assert!(
            expanded.contains(&first) && expanded.contains(&second),
            "both leaders on one annotation must come back, not just one",
        );
        for handle in [first, annotation, second] {
            scene.session.deselect_all();
            scene.select_entity(handle, false);
            let expected = scene.selected_handles_in_order();
            scene.session.deselect_all();
            scene.select_entities(&[handle]);
            assert_eq!(scene.selected_handles_in_order(), expected);
        }
    }

    #[test]
    fn adding_a_type_already_present_reuses_the_list() {
        use document::entities::{Circle, EntityType, Line};
        use document::types::Vector3;
        use std::sync::Arc;

        let line = || {
            EntityType::Line(Line::from_points(
                Vector3::new(0.0, 0.0, 0.0),
                Vector3::new(1.0, 0.0, 0.0),
            ))
        };
        let mut scene = Scene::new();
        scene.add_entity(line());
        let first = scene.entity_type_names_in_layout();

        scene.add_entity(line());
        let second = scene.entity_type_names_in_layout();
        assert!(
            Arc::ptr_eq(&first, &second),
            "a second line changes no type name, so the list must be reused",
        );

        scene.add_entity(EntityType::Circle(Circle::new()));
        let third = scene.entity_type_names_in_layout();
        assert_eq!(
            third.as_slice(),
            ["Circle", "Line"],
            "a new type must appear"
        );

        // The incremental answer has to be the answer a full walk gives.
        scene.caches.layout_type_names_cache.borrow_mut().take();
        assert_eq!(
            scene.entity_type_names_in_layout().as_slice(),
            third.as_slice(),
            "folding edits in must match rebuilding from scratch",
        );
    }

    #[test]
    fn changing_an_entity_type_rebuilds_the_type_names() {
        use document::entities::{Circle, EntityType, Line};
        use document::types::Vector3;

        let mut scene = Scene::new();
        let handle = scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        )));
        assert_eq!(scene.entity_type_names_in_layout().as_slice(), ["Line"]);

        let mut circle = Circle::new();
        circle.common.handle = handle;
        assert!(scene.update_entity(EntityType::Circle(circle)));
        assert_eq!(scene.entity_type_names_in_layout().as_slice(), ["Circle"]);
    }

    #[test]
    fn layout_type_cache_reuses_and_invalidates_on_edits_undo_and_layout() {
        use document::entities::{Circle, EntityType, Line};
        use document::types::Vector3;
        use std::sync::Arc;

        let mut scene = Scene::new();
        let empty = scene.entity_type_names_in_layout();
        assert!(empty.is_empty());
        assert!(Arc::ptr_eq(&empty, &scene.entity_type_names_in_layout()));
        scene.add_entity(EntityType::Line(Line::from_points(
            Vector3::new(0.0, 0.0, 0.0),
            Vector3::new(1.0, 0.0, 0.0),
        )));
        let lines = scene.entity_type_names_in_layout();
        assert_eq!(lines.as_slice(), ["Line"]);
        assert!(Arc::ptr_eq(&lines, &scene.entity_type_names_in_layout()));
        let circle = scene.add_entity(EntityType::Circle(Circle::new()));
        let before = scene.session.document.get_entity_arc(circle);
        assert_eq!(
            scene.entity_type_names_in_layout().as_slice(),
            ["Circle", "Line"]
        );
        scene.erase_entities(&[circle]);
        assert_eq!(scene.entity_type_names_in_layout().as_slice(), ["Line"]);
        let changes = scene.apply_entity_delta(&[(circle, before, None)], true);
        scene.bump_entities(&changes);
        assert_eq!(
            scene.entity_type_names_in_layout().as_slice(),
            ["Circle", "Line"]
        );
        scene.set_current_layout("Layout1".to_owned());
        assert!(scene.entity_type_names_in_layout().is_empty());
        scene.set_current_layout("Model".to_owned());
        assert_eq!(
            scene.entity_type_names_in_layout().as_slice(),
            ["Circle", "Line"]
        );
    }

    #[test]
    fn selection_fingerprint_tracks_final_set_only() {
        let mut scene = Scene::default();
        let first = Handle::new(1);
        let second = Handle::new(2);
        scene.select_entity(first, false);
        scene.select_entity(second, false);
        let fingerprint = scene.selection_fingerprint();
        assert!(!scene.session.selection_set.selection_fingerprint_dirty);

        scene.session.deselect_all();
        scene.select_entity(second, false);
        scene.select_entity(first, false);
        assert!(scene.session.selection_set.selection_fingerprint_dirty);
        assert_eq!(scene.selection_fingerprint(), fingerprint);

        scene.set_hover_highlight(Some(Handle::new(3)));
        assert!(!scene.session.selection_set.selection_fingerprint_dirty);
        assert_eq!(scene.selection_fingerprint(), fingerprint);
    }
}

pub use ocs_session::TableCellSelection;

impl Scene {
    /// Select cells of a table: the table becomes the only selected object.
    pub fn select_table_cells(&mut self, cells: TableCellSelection) {
        self.select_entity(cells.table, true);
        self.session.selection_set.table_cells = Some(cells);
        self.session.bump_selection_set();
    }

    /// The cell of a shown table in the current space whose inside holds
    /// `point` at least `margin` from its edges, topmost table first.
    pub fn table_cell_pick(
        &self,
        point: glam::DVec3,
        margin: f64,
    ) -> Option<(Handle, (usize, usize))> {
        // Asked on every click: skip the walk of the space when the drawing
        // has no table at all.
        if !self.has_tables() {
            return None;
        }
        let block = self.interaction_block_handle();
        let record = self
            .session.document
            .block_records
            .iter()
            .find(|r| r.handle == block)?;
        record.entity_handles.iter().rev().find_map(|&handle| {
            let Some(EntityType::Table(table)) = self.session.document.get_entity(handle) else {
                return None;
            };
            let layer = self.session.document.layers.get(&table.common.layer);
            if self.entity_temporarily_hidden(handle)
                || self.session.is_reference_only(handle)
                || !self.passes_selection_filter(handle)
                || layer.is_some_and(|l| l.is_off() || l.is_frozen() || l.is_locked())
                || table.common.invisible
            {
                return None;
            }
            let style =
                table
                    .table_style_handle
                    .and_then(|h| match self.session.document.objects.get(&h)? {
                        document::objects::ObjectType::TableStyle(style) => Some(&**style),
                        _ => None,
                    });
            crate::entities::table::table_cell_inside(table, style, point, margin)
                .map(|cell| (handle, cell))
        })
    }

}

/// The drawing's objects as the filter engine reads them: the type name and
/// each property as Properties shows it.
struct EntityProperties<'a>(&'a Scene);

impl crate::filter::PropertySource for EntityProperties<'_> {
    type Item = document::EntityType;
    fn type_name<'a>(&'a self, item: &'a document::EntityType) -> &'a str {
        crate::entities::traits::entity_type_name(item)
    }
    fn value(&self, item: &document::EntityType, property: &str) -> Option<String> {
        self.0.entity_property_value(item, property)
    }
}

/// The object types present in a layout ([`Scene::entity_type_names_in_layout`]).
#[derive(Default)]
pub(crate) struct LayoutTypeNames {
    epoch: u64,
    block: Handle,
    /// Each listed entity's type, as an index into `table`.
    kinds: HashMap<Handle, u16>,
    table: Vec<String>,
    /// How many entities of each `table` type the layout holds.
    counts: Vec<usize>,
    /// The types with at least one entity, sorted: what the UI reads.
    list: std::sync::Arc<Vec<String>>,
}

impl LayoutTypeNames {
    fn intern(&mut self, name: &str) -> u16 {
        match self.table.iter().position(|known| known == name) {
            Some(index) => index as u16,
            None => {
                self.table.push(name.to_string());
                self.counts.push(0);
                (self.table.len() - 1) as u16
            }
        }
    }

    /// Count one more of `kind`; true when the type just appeared.
    fn count(&mut self, kind: u16) -> bool {
        let count = &mut self.counts[kind as usize];
        *count += 1;
        *count == 1
    }

    /// Count one fewer of `kind`; true when the type just went.
    fn uncount(&mut self, kind: u16) -> bool {
        let count = &mut self.counts[kind as usize];
        *count = count.saturating_sub(1);
        *count == 0
    }

    fn publish(&mut self) {
        let mut list: Vec<String> = self
            .table
            .iter()
            .zip(&self.counts)
            .filter(|(_, &count)| count > 0)
            .map(|(name, _)| name.clone())
            .collect();
        list.sort_unstable();
        self.list = std::sync::Arc::new(list);
    }
}
