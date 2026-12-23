use super::*;

use crate::entities::property_link::{self, Target};
use crate::scene::named_parameters::{typed_formula, ParamError, ParameterTable};

struct PropertyUpdate {
    handle: Handle,
    target: Target,
    source: String,
    value: f64,
}

impl OpenCADStudio {
    /// Validate every reader before changing the table or opening an undo
    /// step. This includes readers of parameters derived from the edited one.
    fn property_updates(
        &self,
        i: usize,
        table: &ParameterTable,
        renamed: &[(&str, &str)],
    ) -> Result<Vec<PropertyUpdate>, String> {
        let scene = &self.tabs[i].scene;
        let doc = &scene.session.document;
        let mut updates = Vec::new();
        if !doc.app_ids.contains(property_link::APP) {
            return Ok(updates);
        }
        let values = table.resolve_all();
        let current = scene.named_parameters();
        for (handle, link) in property_link::drawing_links(doc) {
            let name = renamed
                .iter()
                .find(|(old, _)| *old == link.name)
                .map_or(link.name, |(_, new)| *new);
            // A source deleted in another editor, or a paste from a drawing
            // with the same fingerprint, must not block unrelated edits. A
            // parameter created under that name takes the link back.
            if !current.contains(link.name) && !table.contains(name) {
                continue;
            }
            let label = link.target.label();
            let value = values.get(name).and_then(|result| result.as_ref().ok()).copied()
                    .filter(|v| link.target.accepts(*v))
                    .ok_or_else(|| format!("Parameter {name} sets a linked {label}. Supply a valid size or replace the link first."))?;
            if property_link::same_value(value, link.value) && name == link.name {
                continue;
            }
            if scene.is_layer_locked(handle) || scene.native_edit_disabled(handle) {
                return Err(format!(
                    "Parameter {name} drives a protected object. Unlock it before editing."
                ));
            }
            updates.push(PropertyUpdate {
                handle,
                target: link.target,
                source: name.into(),
                value,
            });
        }
        Ok(updates)
    }

    /// Covers properties linked through a parameter derived from `name`. A
    /// link that already fails without the deletion reports its own error.
    fn check_delete_against_links(&self, i: usize, name: &str) -> Result<(), String> {
        let current = self.tabs[i].scene.named_parameters();
        let mut table = current.clone();
        table.remove(name);
        match self.property_updates(i, &table, &[]) {
            Ok(_) => Ok(()),
            Err(error) if self.property_updates(i, current, &[]).is_err() => Err(error),
            Err(_) => Err(format!(
                "Parameter {name} is used by a linked property. Replace the link with a number first."
            )),
        }
    }

    fn apply_property_updates(&mut self, i: usize, updates: Vec<PropertyUpdate>) {
        let mut handles = Vec::new();
        let scene = &mut self.tabs[i].scene;
        for update in updates {
            let handle = update.handle;
            let before = scene.session.document.get_entity_arc(handle);
            scene.record_undo_before(handle, before);
            let doc = &mut scene.session.document;
            update.target.write(doc, handle, update.value);
            property_link::set(
                doc,
                handle,
                update.target,
                Some((&update.source, update.value)),
            );
            handles.push(handle);
        }
        handles.sort_unstable();
        handles.dedup();
        if !handles.is_empty() {
            self.invalidate_property_targets_or_blocks(i, &handles);
        }
    }

    /// Drops what removed dimensional constraints leave behind: their dynamic
    /// dimensions, and their parameters when no other constraint reads them.
    pub(crate) fn purge_dimensional_extras(
        &mut self,
        i: usize,
        dimensions: Vec<Handle>,
        parameters: Vec<String>,
    ) {
        if !dimensions.is_empty() {
            self.tabs[i].scene.erase_constraint_owned(&dimensions);
        }
        self.tabs[i].scene.drop_unread_named_parameters(parameters);
    }

    /// `Dynamic` or `Annotational`, the DCFORM setting.
    pub(crate) fn constraint_form_name(&self) -> &'static str {
        if self.constraint_ui.constraint_form_annotational {
            "Annotational"
        } else {
            "Dynamic"
        }
    }

    /// The value prompt a double-clicked constraint dimension opens.
    pub(crate) fn dynamic_dimension_value_command(
        &self,
        i: usize,
        handle: Handle,
    ) -> Option<crate::modules::parametric::DimensionValueCommand> {
        use crate::scene::named_parameters::DrivingValue;
        use crate::scene::parametric_constraints::{
            angle_decimals, constraint_angle_text, constraint_length_text, ConstraintKind,
        };
        let scene = &self.tabs[i].scene;
        for set in &scene.session.parametric_constraints {
            let Some((id, _)) = set
                .dimensions
                .iter()
                .find(|(_, dimension)| **dimension == handle)
            else {
                continue;
            };
            let constraint = set.get(*id)?;
            let Some(DrivingValue::Named(name)) = &constraint.driving_param else {
                return None;
            };
            let table = if set.local_parameters.is_empty() {
                scene.named_parameters()
            } else {
                &set.local_parameters
            };
            let source = table.get(name).map(|parameter| parameter.source.trim());
            // A formula as it is; a plain number as the drawing shows it.
            let angular = matches!(
                constraint.kind,
                ConstraintKind::Angle | ConstraintKind::Angle3Point
            );
            let current = match source.map(|source| (source, source.parse::<f64>())) {
                Some((_, Ok(degrees))) if angular => {
                    constraint_angle_text(degrees, angle_decimals(&scene.session.document, None))
                }
                Some((_, Ok(length))) => constraint_length_text(length),
                Some((formula, Err(_))) => formula.to_string(),
                None => String::new(),
            };
            return Some(crate::modules::parametric::DimensionValueCommand::new(
                name.clone(),
                current,
            ));
        }
        None
    }

    /// Applies `expression` or `newname=expression` to parameter `name`:
    /// the dimension value prompt and -PARAMETERS Edit.
    pub(crate) fn apply_parameter_input(&mut self, i: usize, name: &str, input: &str) {
        let input = input.trim();
        let (target, expression) = match input.split_once('=') {
            // `=2m + 5`: a leading `=` starts arithmetic, as in any entry.
            Some((new_name, expression)) if new_name.trim().is_empty() => {
                (name.to_string(), expression.trim().to_string())
            }
            Some((new_name, expression)) => {
                (new_name.trim().to_string(), expression.trim().to_string())
            }
            None => (name.to_string(), input.to_string()),
        };
        if expression.is_empty() {
            return;
        }
        if target != name {
            if let Err(error) =
                self.rename_parameter_with_value(i, name, &target, Some(&expression))
            {
                self.command_line.push_error(&error);
            }
            return;
        }
        if let Err(error) = self.redefine_parameter(i, &target, &expression, true) {
            self.command_line.push_error(&error);
        }
    }

    /// `expression` as typed for parameter `name`, with its units turned into
    /// the drawing's (see [`typed_formula`]).
    fn typed_expression(
        &self,
        i: usize,
        name: &str,
        expression: &str,
    ) -> Result<String, ParamError> {
        let kinds = self.tabs[i].scene.parameter_kinds();
        typed_formula(expression, kinds.get(name).copied())
    }

    fn redefine_parameter(
        &mut self, i: usize, name: &str, expression: &str, require_resolved: bool,
    ) -> Result<(), String> {
        let mut table = self.tabs[i].scene.named_parameters().clone();
        self.typed_expression(i, name, expression)
            .and_then(|expression| table.set(name, &expression))
            .map_err(|error| error.to_string())?;
        if require_resolved && !table.resolve(name).is_ok_and(f64::is_finite) {
            return Err("Invalid expression.".into());
        }
        let updates = self.property_updates(i, &table, &[])?;
        let pending = self.begin_undo(i, "Edit parameter", updates.len(), updates.is_empty());
        self.tabs[i].scene.session.record_undo_named_parameters_before();
        self.tabs[i].scene.session.named_parameters = table;
        self.apply_property_updates(i, updates);
        self.resolve_named_parameter_edit(i, name);
        self.tabs[i].scene.refresh_dynamic_dimension_texts();
        self.tabs[i].dirty = true;
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        self.refresh_properties();
        Ok(())
    }

    /// -PARAMETERS New.
    pub(crate) fn create_parameter(&mut self, i: usize, name: &str, expression: &str) {
        if self.tabs[i].scene.named_parameters().contains(name) {
            self.command_line
                .push_error(&format!("Parameter {name} already exists."));
            return;
        }
        let mut table = self.tabs[i].scene.named_parameters().clone();
        let defined = self
            .typed_expression(i, name, expression)
            .and_then(|expression| table.set(name, &expression));
        if let Err(error) = defined {
            self.command_line.push_error(&error.to_string());
            return;
        }
        let updates = match self.property_updates(i, &table, &[]) {
            Ok(updates) => updates,
            Err(error) => {
                self.command_line.push_error(&error);
                return;
            }
        };
        let pending = self.begin_undo(i, "New parameter", updates.len(), updates.is_empty());
        self.tabs[i].scene.session.record_undo_named_parameters_before();
        self.tabs[i].scene.session.named_parameters = table;
        self.apply_property_updates(i, updates);
        self.tabs[i].scene.sync_native_parametric_graph();
        self.tabs[i].dirty = true;
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        self.refresh_properties();
    }

    /// Renames a parameter everywhere: the table, the expressions that use
    /// it and the constraints it drives.
    pub(crate) fn rename_parameter(
        &mut self,
        i: usize,
        old: &str,
        new: &str,
    ) -> Result<(), String> {
        self.rename_parameter_with_value(i, old, new, None)
    }

    fn rename_parameter_with_value(
        &mut self,
        i: usize,
        old: &str,
        new: &str,
        expression: Option<&str>,
    ) -> Result<(), String> {
        use crate::scene::named_parameters::{is_reserved_name, is_valid_name, rename_reference};
        let table = self.tabs[i].scene.named_parameters().clone();
        let Some(source) = table.get(old).map(|parameter| parameter.source.clone()) else {
            return Err(format!("Parameter {old} not found."));
        };
        if !is_valid_name(new) || is_reserved_name(new) || table.contains(new) {
            return Err(format!("Invalid parameter name {new}."));
        }
        let formula = match expression {
            Some(expression) => self
                .typed_expression(i, old, expression)
                .map_err(|error| error.to_string())?,
            None => source,
        };
        let mut renamed = table.clone();
        renamed
            .set(new, &formula)
            .map_err(|error| error.to_string())?;
        renamed.set_description(new, table.description(old));
        for parameter in table.iter() {
            if parameter.name == old {
                continue;
            }
            let rewritten =
                rename_reference(&parameter.source, old, new).map_err(|e| e.to_string())?;
            if rewritten != parameter.source {
                renamed
                    .set(&parameter.name, &rewritten)
                    .map_err(|error| error.to_string())?;
            }
        }
        renamed.remove(old);
        if expression.is_some() && !renamed.resolve(new).is_ok_and(f64::is_finite) {
            return Err("Invalid expression.".into());
        }
        let updates = self.property_updates(i, &renamed, &[(old, new)])?;
        let pending = self.begin_undo(i, "Rename parameter", updates.len(), updates.is_empty());
        self.tabs[i].scene.session.record_undo_named_parameters_before();
        self.tabs[i].scene.session.named_parameters = renamed;
        self.rename_constraint_readers(i, &[(old, new)]);
        self.apply_property_updates(i, updates);
        self.resolve_named_parameter_edit(i, new);
        self.tabs[i].scene.refresh_dynamic_dimension_texts();
        self.tabs[i].dirty = true;
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        self.refresh_properties();
        Ok(())
    }

    fn rename_constraint_readers(&mut self, i: usize, renames: &[(&str, &str)]) {
        use crate::scene::named_parameters::DrivingValue;
        if renames.is_empty() {
            return;
        }
        let scopes: Vec<_> = self.tabs[i]
            .scene
            .session.parametric_constraints
            .iter()
            .map(|set| set.scope)
            .collect();
        for scope in scopes {
            let before = self.tabs[i]
                .scene
                .parametric_constraint_set(scope)
                .filter(|set| {
                    set.constraints.iter().any(|constraint| {
                        matches!(&constraint.driving_param, Some(DrivingValue::Named(name)) if renames.iter().any(|(old, _)| *old == name.as_str()))
                    })
                })
                .cloned();
            let Some(before) = before else {
                continue;
            };
            self.tabs[i]
                .scene
                .record_undo_parametric_constraints_before(scope, before);
            let set = self.tabs[i].scene.parametric_constraint_set_mut(scope);
            for constraint in &mut set.constraints {
                if let Some(DrivingValue::Named(name)) = &mut constraint.driving_param {
                    if let Some((_, new)) = renames.iter().find(|(old, _)| *old == name.as_str()) {
                        *name = (*new).to_owned();
                    }
                }
            }
        }
        self.tabs[i].scene.bump_constraints_epoch();
    }

    /// -PARAMETERS Delete: a parameter no constraint, formula or linked property reads.
    pub(crate) fn delete_parameter(&mut self, i: usize, name: &str) {
        use crate::scene::named_parameters::DrivingValue;
        if !self.tabs[i].scene.named_parameters().contains(name) {
            self.command_line
                .push_error(&format!("Parameter {name} not found."));
            return;
        }
        let in_use = self.tabs[i]
            .scene
            .session.parametric_constraints
            .iter()
            .flat_map(|set| set.constraints.iter())
            .any(|constraint| {
                matches!(&constraint.driving_param, Some(DrivingValue::Named(used)) if used == name)
            });
        if in_use {
            self.command_line
                .push_error(&format!("Parameter {name} is used by a constraint."));
            return;
        }
        let table = self.tabs[i].scene.named_parameters();
        let reader = table
            .iter()
            .find(|other| other.name != name && table.depends_on(&other.name, name))
            .map(|other| other.name.clone());
        if let Some(reader) = reader {
            self.command_line
                .push_error(&format!("Parameter {name} is used by parameter {reader}."));
            return;
        }
        if let Err(error) = self.check_delete_against_links(i, name) {
            self.command_line.push_error(&error);
            return;
        }
        let pending = self.begin_undo(i, "Delete parameter", 0, true);
        self.tabs[i].scene.session.record_undo_named_parameters_before();
        self.tabs[i].scene.named_parameters_mut().remove(name);
        self.tabs[i].scene.sync_native_parametric_graph();
        self.tabs[i].dirty = true;
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        self.refresh_properties();
    }

    fn remove_parametric_constraint(
        &mut self,
        id: crate::scene::parametric_constraints::ConstraintId,
        label: &'static str,
    ) -> bool {
        let i = self.active_tab;
        let scope = self.tabs[i].current_parametric_scope();
        let Some(set) = self.tabs[i].scene.parametric_constraint_set(scope) else {
            return false;
        };
        let Some(constraint) = set.get(id) else {
            return false;
        };
        let touched: Vec<Handle> = constraint.refs.iter().map(|r| r.entity).collect();
        let dimension = set.dimensions.get(&id).copied();
        let parameter = match &constraint.driving_param {
            Some(crate::scene::named_parameters::DrivingValue::Named(name)) => Some(name.clone()),
            _ => None,
        };
        let constraints_before = set.clone();
        let pending = self.begin_undo(i, label, touched.len(), dimension.is_none());
        self.tabs[i]
            .scene
            .record_undo_parametric_constraints_before(scope, constraints_before);
        self.tabs[i]
            .scene
            .parametric_constraint_set_mut(scope)
            .remove(id);
        self.purge_dimensional_extras(
            i,
            dimension.into_iter().collect(),
            parameter.into_iter().collect(),
        );
        self.tabs[i].scene.bump_constraints_epoch();
        if self.tabs[i].scene.session.selection_set.selected_constraint == Some(id) {
            self.tabs[i].scene.session.selection_set.selected_constraint = None;
        }
        let changes: Vec<(Handle, crate::scene::ChangeKind)> = touched
            .into_iter()
            .map(|h| (h, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i].scene.bump_entities(&changes);
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        self.refresh_properties();
        true
    }

    /// Removes and re-solves the first conflicting constraint in the active scope.
    pub(in crate::app) fn resolve_one_parametric_conflict(&mut self) {
        let i = self.active_tab;
        let scope = self.tabs[i].current_parametric_scope();
        let Some(id) = self.tabs[i]
            .scene
            .parametric_constraint_set(scope)
            .and_then(|set| set.conflicts.first().map(|(id, _)| *id))
        else {
            return;
        };
        self.remove_parametric_constraint(id, "Remove conflicting constraint");
    }

    /// Removes one user-selected constraint from the active standard graph scope.
    pub(in crate::app) fn delete_parametric_constraint(
        &mut self,
        id: crate::scene::parametric_constraints::ConstraintId,
    ) {
        self.remove_parametric_constraint(id, "Delete constraint");
    }

    /// Rebuilds the active tab's `Scene::named_parameters` from the
    /// editor's working buffer and re-solves dependent constraints. All rows
    /// or none: the buffer is the whole table, so leaving out a row with an
    /// error would delete its parameter from the drawing. Returns whether the
    /// rows were applied.
    pub(in crate::app) fn apply_named_parameter_editor_rows(&mut self) -> bool {
        let i = self.active_tab;
        use crate::ui::window::named_parameters::{buffered_parameters, BufferedParameters};
        let previous = self.tabs[i].scene.named_parameters();
        let buffered = buffered_parameters(
            &self.named_parameter_editor_rows,
            previous,
            &self.tabs[i].scene.parameter_kinds(),
        );
        let errors = buffered.blocking_errors(&self.named_parameter_editor_rows, previous);
        if !errors.is_empty() {
            for (name, error) in errors {
                self.command_line
                    .push_error(&format!("Parameter '{name}': {error}"));
            }
            self.named_parameter_editor_error = Some(
                crate::t!("Nothing was applied. Correct the rows that show an error.").into_owned(),
            );
            return false;
        }
        let BufferedParameters {
            table,
            renames: owned_renames,
            ..
        } = buffered;
        let renames: Vec<_> = owned_renames
            .iter()
            .map(|(a, b)| (a.as_str(), b.as_str()))
            .collect();
        let updates = match self.property_updates(i, &table, &renames) {
            Ok(updates) => updates,
            Err(error) => {
                self.command_line.push_error(&error);
                self.named_parameter_editor_error = Some(error);
                return false;
            }
        };
        let applied = crate::tf!("{} parameter(s) applied.", table.len());
        // Save also closes a dialog with no edits: no undo step for that, and
        // the drawing is not modified.
        if renames.is_empty()
            && updates.is_empty()
            && table == *self.tabs[i].scene.named_parameters()
        {
            self.command_line.push_info(applied.as_ref());
            return true;
        }

        // The whole table just changed, not one isolated value, so there is
        // no cheaper "which handles actually moved" test worth doing here —
        // re-solve every scope with a constraint driven by *any* named
        // parameter (mirrors `solve_scope`'s own "full rebuild, not
        // incremental" philosophy).
        let touched: Vec<Handle> = self.tabs[i]
            .scene
            .session.parametric_constraints
            .iter()
            .flat_map(|set| set.constraints.iter())
            .filter(|c| {
                c.enabled
                    && matches!(
                        c.driving_param,
                        Some(crate::scene::named_parameters::DrivingValue::Named(_))
                    )
            })
            .flat_map(|c| c.refs.iter().map(|r| r.entity))
            .collect();

        // A changed value moves a dimensional constraint's second point; its
        // first point stays, as in the reference.
        let anchors: Vec<crate::scene::parametric_constraints::ParametricRef> = self.tabs[i]
            .scene
            .session.parametric_constraints
            .iter()
            .flat_map(|set| set.constraints.iter())
            .filter(|c| {
                c.enabled
                    && matches!(
                        c.driving_param,
                        Some(crate::scene::named_parameters::DrivingValue::Named(_))
                    )
            })
            .flat_map(|c| {
                crate::scene::parametric_constraints::dimensional_anchor_refs(
                    &self.tabs[i].scene.session.document,
                    &c.refs,
                )
            })
            .collect();
        let pending = self.begin_undo(i, "Apply named parameters", touched.len() + updates.len(), updates.is_empty());
        self.tabs[i].scene.session.record_undo_named_parameters_before();
        self.tabs[i].scene.session.named_parameters = table;
        self.rename_constraint_readers(i, &renames);
        self.apply_property_updates(i, updates);
        let mut readers = std::collections::HashMap::<String, usize>::new();
        for (_, link) in property_link::drawing_links(&self.tabs[i].scene.session.document) {
            *readers.entry(link.name.to_owned()).or_default() += 1;
        }
        for row in &mut self.named_parameter_editor_rows {
            if let Some(p) = self.tabs[i].scene.named_parameters().get(row.name.trim()) {
                row.original_name = Some(p.name.clone());
                row.formula.clone_from(&p.source);
                row.property_readers = readers.get(&p.name).copied().unwrap_or(0);
            }
        }
        self.tabs[i].scene.refresh_expression_sweeps();
        self.tabs[i].dirty = true;
        if !touched.is_empty() {
            let changes: Vec<(Handle, crate::scene::ChangeKind)> = touched
                .into_iter()
                .map(|h| (h, crate::scene::ChangeKind::Modified))
                .collect();
            self.tabs[i].scene.bump_entities_with_parametric_policy(
                &changes,
                &anchors,
                self.prefs.constraint_solve_mode,
            );
        } else {
            self.tabs[i].scene.sync_native_parametric_graph();
        }
        self.tabs[i].scene.refresh_dynamic_dimension_texts();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        self.refresh_properties();
        self.command_line.push_info(applied.as_ref());
        true
    }

    /// Re-solves every entity touched by an enabled constraint driven by
    /// `name` — the targeted, single-row counterpart to
    /// `apply_named_parameter_editor_rows`'s "re-solve what it affects": an
    /// inline Properties-panel edit changes one parameter, not the whole
    /// table, so unlike that whole-table Apply this can cheaply scope the
    /// re-solve to just the entities that actually reference it.
    fn resolve_named_parameter_edit(&mut self, i: usize, name: &str) {
        self.tabs[i].scene.refresh_expression_sweeps();
        let readers: Vec<&crate::scene::parametric_constraints::ParametricConstraint> = self
            .tabs[i]
            .scene
            .session.parametric_constraints
            .iter()
            .flat_map(|set| set.constraints.iter())
            .filter(|c| {
                c.enabled
                    && matches!(&c.driving_param, Some(crate::scene::named_parameters::DrivingValue::Named(n)) if n == name)
            })
            .collect();
        let touched: Vec<Handle> = readers
            .iter()
            .flat_map(|c| c.refs.iter().map(|r| r.entity))
            .collect();
        // A changed value moves a dimensional constraint's second point; its
        // first point (and the line it measures perpendicular to) stays, as
        // in the reference.
        let anchors: Vec<crate::scene::parametric_constraints::ParametricRef> = readers
            .iter()
            .flat_map(|c| {
                crate::scene::parametric_constraints::dimensional_anchor_refs(
                    &self.tabs[i].scene.session.document,
                    &c.refs,
                )
            })
            .collect();
        // Editing a corner turns a side and leaves both lengths alone, as
        // applying it does. Retention covers every entity the scope solves,
        // so it is only safe when all this parameter drives is a two-side
        // corner: a radius would be pinned to its current size, and the
        // three-point form needs the solver free to resize.
        let retain_sizes = self.prefs.constraint_solve_mode
            && readers
                .iter()
                .all(|c| c.kind == crate::scene::parametric_constraints::ConstraintKind::Angle);
        self.tabs[i].dirty = true;
        if touched.is_empty() {
            self.tabs[i].scene.sync_native_parametric_graph();
            return;
        }
        let changes: Vec<(Handle, crate::scene::ChangeKind)> = touched
            .into_iter()
            .map(|h| (h, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i]
            .scene
            .bump_entities_with_parametric_policy(&changes, &anchors, retain_sizes);
    }

    /// Inline and modal editors validate every linked reader before committing.
    /// A name edit uses the same rename operation as the command line.
    pub(in crate::app) fn on_prop_param_commit(
        &mut self,
        index: usize,
        field: crate::ui::window::named_parameters::ParamField,
    ) -> Task<Message> {
        use crate::ui::properties::FieldKey;
        use crate::ui::window::named_parameters::ParamField;
        let i = self.active_tab;
        let key = FieldKey::Param(index, field);
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i].properties.edit_buf.remove(&key) else {
            return Task::none();
        };
        let typed = typed.trim().to_string();
        let Some(current) = self.tabs[i]
            .scene
            .named_parameters()
            .iter()
            .nth(index)
            .cloned()
        else {
            self.refresh_properties();
            return Task::none();
        };

        match field {
            ParamField::Formula if typed.is_empty() || typed == current.source => {
                self.refresh_properties();
                return Task::none();
            }
            ParamField::Name if typed.is_empty() || typed == current.name => {
                self.refresh_properties();
                return Task::none();
            }
            ParamField::Name if self.tabs[i].scene.named_parameters().contains(&typed) => {
                self.command_line
                    .push_error(crate::tf!("Parameter '{}' already exists.", typed).as_ref());
                self.refresh_properties();
                return Task::none();
            }
            _ => {}
        }

        let edit = match field {
            ParamField::Name => self.rename_parameter(i, &current.name, &typed),
            ParamField::Formula => self.redefine_parameter(i, &current.name, &typed, false),
        };
        if let Err(error) = edit {
            self.command_line.push_error(&error);
        }
        self.refresh_properties();
        Task::none()
    }

    /// The dynamic dimension the Properties panel targets: its handle, scope,
    /// constraint id and parameter name.
    fn dynamic_dimension_target(
        &self,
        i: usize,
    ) -> Option<(
        Handle,
        crate::scene::parametric_constraints::ParametricScope,
        crate::scene::parametric_constraints::ConstraintId,
        String,
    )> {
        use crate::scene::named_parameters::DrivingValue;
        use crate::scene::parametric_constraints::dynamic_dimension_constraint;
        let handle = *self.property_target_handles(i).first()?;
        let (set, constraint) =
            dynamic_dimension_constraint(&self.tabs[i].scene.session.parametric_constraints, handle)?;
        let Some(DrivingValue::Named(name)) = &constraint.driving_param else {
            return None;
        };
        Some((handle, set.scope, constraint.id, name.clone()))
    }

    /// Commits a dynamic dimension's Description row into its parameter.
    pub(in crate::app) fn on_dynamic_dimension_description_commit(
        &mut self,
        field: &'static str,
    ) -> Task<Message> {
        use crate::ui::properties::FieldKey;
        let i = self.active_tab;
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i]
            .properties
            .edit_buf
            .remove(&FieldKey::Geom(field))
        else {
            return Task::none();
        };
        let Some((_, _, _, name)) = self.dynamic_dimension_target(i) else {
            self.refresh_properties();
            return Task::none();
        };
        let pending = self.begin_undo(i, "Constraint description", 0, true);
        self.tabs[i].scene.session.record_undo_named_parameters_before();
        self.tabs[i]
            .scene
            .named_parameters_mut()
            .set_description(&name, &typed);
        self.tabs[i].dirty = true;
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        self.refresh_properties();
        Task::none()
    }

    /// Applies a dynamic dimension's Constraint Form or Reference choice.
    pub(in crate::app) fn on_dynamic_dimension_choice(
        &mut self,
        field: &'static str,
        value: &str,
    ) -> Task<Message> {
        use crate::scene::parametric_constraints::DYNAMIC_DIMENSION_LAYER;
        let i = self.active_tab;
        let Some((handle, scope, id, _)) = self.dynamic_dimension_target(i) else {
            return Task::none();
        };
        match field {
            "dyn_constraint_form" => {
                // Annotational: an ordinary dimension on the current layer
                // that plots; Dynamic: the gray one on the constraints layer.
                let annotational = value.eq_ignore_ascii_case("Annotational");
                let active_layer = self.tabs[i].active_layer.clone();
                if !annotational {
                    self.tabs[i].scene.ensure_dynamic_dimension_layer();
                }
                self.apply_property_op(i, "Constraint form", &[handle], |app, handle| {
                    use crate::entities::dim_override as dov;
                    let Some(mut entity) = app.tabs[i].scene.session.document.get_entity(handle).cloned()
                    else {
                        return;
                    };
                    if annotational {
                        entity.as_entity_mut().set_layer(active_layer.clone());
                        entity.common_mut().color = document::types::Color::ByLayer;
                        // The dynamic form's screen-size and horizontal-text
                        // overrides go; the style draws it.
                        for code in [
                            dov::DIMSCALE,
                            dov::DIMGAP,
                            dov::DIMEXO,
                            dov::DIMEXE,
                            dov::DIMASZ,
                            dov::DIMTAD,
                            dov::DIMTIH,
                            dov::DIMTOH,
                        ] {
                            dov::set_on_entity(&mut entity, code, None);
                        }
                    } else {
                        entity
                            .as_entity_mut()
                            .set_layer(DYNAMIC_DIMENSION_LAYER.to_string());
                        entity.common_mut().color = document::types::Color::Rgb {
                            r: 103,
                            g: 109,
                            b: 118,
                        };
                    }
                    app.tabs[i].scene.update_entity(entity);
                });
                // The dynamic form is rescaled to the screen and shows the
                // trimmed value; the annotational one is never hidden.
                self.tabs[i].scene.refresh_dynamic_dimension_scales(true);
                self.tabs[i].scene.refresh_dynamic_dimension_texts();
                self.tabs[i].scene.refresh_hidden_dynamic_dimensions();
            }
            "dyn_constraint_reference" => {
                // A reference constraint reads the geometry instead of
                // driving it; its text sits in parentheses.
                let reference =
                    value.eq_ignore_ascii_case("Yes") || value == crate::t!("Yes").as_ref();
                let Some(before) = self.tabs[i].scene.parametric_constraint_set(scope).cloned()
                else {
                    return Task::none();
                };
                let pending = self.begin_undo(i, "Constraint reference", 0, true);
                self.tabs[i]
                    .scene
                    .record_undo_parametric_constraints_before(scope, before);
                self.tabs[i].scene.session.record_undo_named_parameters_before();
                let set = self.tabs[i].scene.parametric_constraint_set_mut(scope);
                if let Some(constraint) = set.constraints.iter_mut().find(|c| c.id == id) {
                    constraint.enabled = !reference;
                }
                // Toggling `enabled` changes the glyph placement set (and the
                // dynamic pills), so the memoised placements must miss next
                // frame — same guarantee `set_constraint_enabled` gives.
                self.tabs[i].scene.bump_constraints_epoch();
                self.tabs[i].scene.refresh_dynamic_dimension_texts();
                self.tabs[i].scene.sync_native_parametric_graph();
                self.tabs[i].dirty = true;
                if let Some(pd) = pending {
                    self.commit_undo_delta(i, pd);
                }
                self.refresh_properties();
            }
            _ => {}
        }
        Task::none()
    }

    /// Commits a dynamic dimension's Name or Expression row: the typed text
    /// goes to the Parameters-section row of the constraint's parameter.
    pub(in crate::app) fn on_dynamic_dimension_field_commit(
        &mut self,
        field: &'static str,
        param_field: crate::ui::window::named_parameters::ParamField,
    ) -> Task<Message> {
        use crate::scene::named_parameters::DrivingValue;
        use crate::scene::parametric_constraints::dynamic_dimension_constraint;
        use crate::ui::properties::FieldKey;
        let i = self.active_tab;
        self.tabs[i].properties.active_field = None;
        let Some(typed) = self.tabs[i]
            .properties
            .edit_buf
            .remove(&FieldKey::Geom(field))
        else {
            return Task::none();
        };
        let handles = self.property_target_handles(i);
        let name = handles.first().and_then(|handle| {
            let (_, constraint) =
                dynamic_dimension_constraint(&self.tabs[i].scene.session.parametric_constraints, *handle)?;
            match &constraint.driving_param {
                Some(DrivingValue::Named(name)) => Some(name.clone()),
                _ => None,
            }
        });
        let index = name.and_then(|name| {
            self.tabs[i]
                .scene
                .named_parameters()
                .iter()
                .position(|parameter| parameter.name == name)
        });
        let Some(index) = index else {
            self.refresh_properties();
            return Task::none();
        };
        self.tabs[i]
            .properties
            .edit_buf
            .insert(FieldKey::Param(index, param_field), typed);
        self.on_prop_param_commit(index, param_field)
    }

    /// Removes Parameters-section row `index` immediately. Any
    /// constraint that referenced it gets the same "undefined reference"
    /// resolve-failure treatment a formula's own bad reference already gets
    /// (`build_constraint`) — re-solving surfaces that rather than needing
    /// special-case handling here.
    pub(in crate::app) fn on_prop_param_delete(&mut self, index: usize) -> Task<Message> {
        let i = self.active_tab;
        let Some(name) = self.tabs[i]
            .scene
            .named_parameters()
            .iter()
            .nth(index)
            .map(|p| p.name.clone())
        else {
            return Task::none();
        };
        if let Err(error) = self.check_delete_against_links(i, &name) {
            self.command_line.push_error(&error);
            return Task::none();
        }
        let pending = self.begin_undo(i, "Delete named parameter", 0, true);
        self.tabs[i].scene.session.record_undo_named_parameters_before();
        self.tabs[i].scene.named_parameters_mut().remove(&name);
        self.resolve_named_parameter_edit(i, &name);
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        self.refresh_properties();
        Task::none()
    }

    /// The Parameters section's "+ Add parameter" row: appends a fresh,
    /// uniquely-named parameter (`param1`, `param2`, …) the user then
    /// renames/redefines inline via `on_prop_param_commit`. Defaults to `1`,
    /// not `0`: renaming this onto a name an existing Distance/Radius
    /// constraint already references (unusual, but reachable — define
    /// first, wire up the constraint's reference later) would otherwise
    /// briefly collapse that geometry to a zero-length/zero-radius
    /// degenerate state, which is a genuine numerical singularity for a
    /// point-to-point distance constraint to grow back out of (no defined
    /// direction to separate two exactly-coincident points from). `1` never
    /// hits that.
    pub(in crate::app) fn on_prop_param_add_new(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let mut n = 1usize;
        let name = loop {
            let candidate = format!("param{n}");
            if !self.tabs[i].scene.named_parameters().contains(&candidate) {
                break candidate;
            }
            n += 1;
        };
        let pending = self.begin_undo(i, "Add named parameter", 0, true);
        self.tabs[i].scene.session.record_undo_named_parameters_before();
        let _ = self.tabs[i].scene.named_parameters_mut().set(&name, "1");
        self.tabs[i].scene.sync_native_parametric_graph();
        self.tabs[i].dirty = true;
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
        self.refresh_properties();
        Task::none()
    }

    pub(super) fn apply_continuous_constraints(
        &mut self,
        i: usize,
        new_handles: &[document::Handle],
    ) {
        let supported_creation = self.tabs[i].active_cmd.as_ref().is_some_and(|command| {
            matches!(
                command.name(),
                "LINE"
                    | "PLINE"
                    | "POLYLINE"
                    | "RECTANG"
                    | "RECTANGLE"
                    | "POLYGON"
                    | "CIRCLE"
                    | "ARC"
            )
        });
        if supported_creation {
            self.apply_inferred_constraints(i, new_handles);
        }
    }

    pub(in crate::app) fn apply_inferred_constraints(
        &mut self,
        i: usize,
        changed_handles: &[document::Handle],
    ) {
        if !self.prefs.constraint_infer || changed_handles.is_empty() {
            return;
        }
        let scope = self.tabs[i].current_parametric_scope();
        let owner = scope.owner_handle(&self.tabs[i].scene.session.document);
        let candidates = self.tabs[i]
            .scene
            .session.document
            .block_records
            .iter()
            .find(|record| record.handle == owner)
            .map(|record| record.entity_handles.clone())
            .unwrap_or_default();
        let inferred = self.tabs[i].scene.inferred_parametric_constraints(
            scope,
            &candidates,
            &self.prefs.auto_constrain,
        );
        let inferred: Vec<_> = inferred
            .into_iter()
            .filter(|(_, refs)| {
                refs.iter()
                    .any(|reference| changed_handles.contains(&reference.entity))
            })
            .collect();
        if inferred.is_empty() {
            return;
        }
        let before = self.tabs[i]
            .scene
            .parametric_constraint_set(scope)
            .cloned()
            .unwrap_or_else(|| {
                crate::scene::parametric_constraints::ParametricConstraintSet::new(scope)
            });
        self.tabs[i]
            .scene
            .record_undo_parametric_constraints_before(scope, before);
        let mut touched = Vec::new();
        for (kind, refs) in inferred {
            touched.extend(refs.iter().map(|reference| reference.entity));
            let id = self.tabs[i]
                .scene
                .parametric_constraint_set_mut(scope)
                .add(kind, refs, None);
            self.tabs[i].scene.note_parametric_constraint_applied(
                scope,
                id,
                self.prefs.constraint_bar_display,
            );
        }
        touched.sort_unstable_by_key(|handle| handle.value());
        touched.dedup();
        let changes: Vec<_> = touched
            .into_iter()
            .map(|handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        self.tabs[i].scene.bump_entities_with_parametric_policy(
            &changes,
            &[],
            self.prefs.constraint_solve_mode,
        );
    }
}
