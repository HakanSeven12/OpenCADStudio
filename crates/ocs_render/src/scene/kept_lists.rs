//! The names and lists read off the tables of the drawing, each kept until its
//! epoch moves.

use super::*;

impl Scene {
    /// [`document::Document::extension_dictionary_handle`], remembered until
    /// the geometry or the object count changes.
    pub fn extension_dictionary_cached(&self, owner: Handle) -> Option<Handle> {
        let key = (self.epochs.geometry_epoch, self.session.document.objects.len());
        {
            let cache = self.caches.ext_dict_cache.borrow();
            if cache.0 == key {
                if let Some(found) = cache.1.get(&owner) {
                    return *found;
                }
            }
        }
        let found = self.session.document.extension_dictionary_handle(owner);
        let mut cache = self.caches.ext_dict_cache.borrow_mut();
        if cache.0 != key {
            cache.0 = key;
            cache.1.clear();
        }
        cache.1.insert(owner, found);
        found
    }

    /// [`document::Document::xrecord`] through
    /// [`Self::extension_dictionary_cached`].
    pub fn xrecord_cached(&self, owner: Handle, key: &str) -> Option<&document::objects::XRecord> {
        let dictionary = self.extension_dictionary_cached(owner)?;
        let record = match self.session.document.objects.get(&dictionary)? {
            ObjectType::Dictionary(dictionary) => dictionary.get(key)?,
            _ => return None,
        };
        match self.session.document.objects.get(&record)? {
            ObjectType::XRecord(record) => Some(record),
            _ => None,
        }
    }

    /// Sorted list of layout names: "Model" first, then paper layouts by tab order.
    pub fn layout_names(&self) -> Vec<String> {
        let mut names = vec!["Model".to_string()];
        // Deduplicate by name: prefer the entry with a non-null block_record (the
        // real layout from the file) over the default placeholder created by
        // Document::new().
        let mut by_name: rustc_hash::FxHashMap<String, (i16, Handle)> = Default::default();
        for obj in self.session.document.objects.values() {
            if let ObjectType::Layout(l) = obj {
                if l.name == "Model" || l.name.is_empty() {
                    continue;
                }
                let entry = by_name
                    .entry(l.name.clone())
                    .or_insert((l.tab_order, l.block_record));
                if entry.1.is_null() && !l.block_record.is_null() {
                    *entry = (l.tab_order, l.block_record);
                }
            }
        }
        let mut paper: Vec<(i16, String)> = by_name
            .into_iter()
            .map(|(name, (order, _))| (order, name))
            .collect();
        paper.sort_by_key(|(order, _)| *order);
        names.extend(paper.into_iter().map(|(_, n)| n));
        names
    }

    pub fn bump_layout_epoch(&mut self) {
        self.epochs.layout_epoch += 1;
    }

    pub fn cached_layout_names(&self) -> std::sync::Arc<Vec<String>> {
        if let Some((epoch, names)) = self.caches.layout_names_cache.borrow().as_ref() {
            if *epoch == self.epochs.layout_epoch {
                return std::sync::Arc::clone(names);
            }
        }
        let names = std::sync::Arc::new(self.layout_names());
        *self.caches.layout_names_cache.borrow_mut() =
            Some((self.epochs.layout_epoch, std::sync::Arc::clone(&names)));
        names
    }

    pub fn bump_scale_epoch(&mut self) {
        self.epochs.scale_epoch += 1;
    }

    /// Current parametric-constraint-set epoch (cache key input for the
    /// memoised `cached_glyph_placements` accessor).
    #[allow(dead_code)]
    pub fn constraints_epoch(&self) -> u64 {
        self.parametrics.constraints_epoch
    }

    /// Drops the named parameters in `names` that no constraint drives any more.
    ///
    /// A parameter declared by a constraint goes with that constraint, but a
    /// name any constraint set still drives stays. The scan spans every set
    /// because a block set may name a drawing-level parameter. Names that only
    /// formulas read are not consulted, so the rule errs toward keeping.
    pub fn drop_unread_named_parameters(&mut self, names: Vec<String>) {
        // Constraint cleanup must preserve a source read by a property,
        // including a source used through a derived parameter.
        if names.is_empty() {
            return;
        }
        let readers: Vec<_> = crate::entities::property_link::drawing_links(&self.session.document)
            .map(|(_, link)| link.name)
            .collect();
        let unread: Vec<String> = names
            .into_iter()
            .filter(|name| {
                !readers
                    .iter()
                    .any(|source| self.named_parameters().depends_on(source, name))
            })
            .filter(|name| {
                !self
                    .session.parametric_constraints
                    .iter()
                    .flat_map(|set| set.constraints.iter())
                    .any(|constraint| {
                        matches!(
                            &constraint.driving_param,
                            Some(crate::scene::named_parameters::DrivingValue::Named(used))
                                if used == name
                        )
                    })
            })
            .collect();
        if unread.is_empty() {
            return;
        }
        self.session.record_undo_named_parameters_before();
        for name in &unread {
            self.named_parameters_mut().remove(name);
        }
    }

    /// Carries the constraints on an edited object over to the pieces they
    /// were put on, before the solve that follows the edit reads them. Hand
    /// the result to [`Self::drop_constraint_leftovers`] once the edit is in
    /// the drawing.
    pub fn follow_constraint_edit(
        &mut self,
        old: &EntityType,
        new: &EntityType,
    ) -> ConstraintLeftovers {
        let handle = old.common().handle;
        let cut = self.parametrics.edit_cuts_ends;
        let mut leftovers = ConstraintLeftovers::default();
        for index in 0..self.session.parametric_constraints.len() {
            let set = &self.session.parametric_constraints[index];
            if set.constraints_referencing(handle).next().is_none() {
                continue;
            }
            let mut followed = set.clone();
            let Some(removed) = followed.follow_edit(handle, old, new, cut) else {
                continue;
            };
            let before = std::mem::replace(&mut self.session.parametric_constraints[index], followed);
            self.record_undo_parametric_constraints_before(before.scope, before);
            for (constraint, dimension) in removed {
                leftovers.dimensions.extend(dimension);
                if let Some(named_parameters::DrivingValue::Named(name)) = constraint.driving_param {
                    leftovers.parameters.push(name);
                }
            }
            self.bump_constraints_epoch();
        }
        leftovers
    }

    /// Erases the dimensions and parameters of the constraints an edit took out.
    pub fn drop_constraint_leftovers(&mut self, leftovers: ConstraintLeftovers) {
        if !leftovers.dimensions.is_empty() {
            self.erase_constraint_owned(&leftovers.dimensions);
        }
        self.drop_unread_named_parameters(leftovers.parameters);
    }

    /// Invalidate constraint-glyph consumers. Call on EVERY mutation of the
    /// constraint set or its visibility overrides — a missed bump serves
    /// stale glyphs.
    pub fn bump_constraints_epoch(&mut self) {
        self.parametrics.constraints_epoch += 1;
    }

    pub fn cached_scale_picker_list(&self) -> std::sync::Arc<Vec<(String, f32, f64)>> {
        let factor = self.default_scale_unit_factor();
        let imperial = self.session.prefers_imperial_scales();
        let current = self.session.document.header.current_annotation_scale.clone();
        if let Some((epoch, cached_factor, cached_imperial, cached_current, list)) =
            self.caches.scale_picker_cache.borrow().as_ref()
        {
            if *epoch == self.epochs.scale_epoch
                && *cached_factor == factor
                && *cached_imperial == imperial
                && *cached_current == current
            {
                return std::sync::Arc::clone(list);
            }
        }
        let list = std::sync::Arc::new(self.scale_picker_list());
        *self.caches.scale_picker_cache.borrow_mut() = Some((
            self.epochs.scale_epoch,
            factor,
            imperial,
            current,
            std::sync::Arc::clone(&list),
        ));
        list
    }

    pub fn bump_ucs_epoch(&mut self) {
        self.epochs.ucs_epoch += 1;
    }

    /// Named-UCS names for the ViewCube picker, memoised behind `ucs_epoch`
    /// (#34, mirrors `cached_layout_names`). Same empty-name filter the view
    /// blocks used when building the list inline every frame.
    pub fn cached_ucs_names(&self) -> std::sync::Arc<[String]> {
        if let Some((epoch, names)) = self.caches.ucs_names_cache.borrow().as_ref() {
            if *epoch == self.epochs.ucs_epoch {
                return std::sync::Arc::clone(names);
            }
        }
        let names: std::sync::Arc<[String]> = self
            .session.document
            .ucss
            .iter()
            .map(|u| u.name.clone())
            .filter(|n| !n.is_empty())
            .collect::<Vec<_>>()
            .into();
        *self.caches.ucs_names_cache.borrow_mut() = Some((self.epochs.ucs_epoch, std::sync::Arc::clone(&names)));
        names
    }
}
