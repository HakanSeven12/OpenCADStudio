use super::*;
use crate::command::CmdResult;
use crate::scene::{model::hatch_model::HatchModel, WireModel};
use glam::DVec3;
use crate::command::result::DocumentEdit;

#[derive(Default)]
pub(in crate::app) struct ParameterPreview {
    pub wires: Vec<WireModel>,
    pub hatches: Vec<HatchModel>,
    pub hidden: Vec<Handle>,
}

impl OpenCADStudio {
    pub(in crate::app) fn block_parameter_geometry_preview(
        &mut self,
        i: usize,
        cursor: DVec3,
    ) -> Option<ParameterPreview> {
        let tab = &self.tabs[i];
        let typed = tab
            .dyn_fields
            .first()
            .filter(|field| field.component == crate::app::tab_document::DynComponent::Scalar)
            .and_then(|field| field.buffer.as_deref());
        let CmdResult::Edit(DocumentEdit::EvaluateBlockParameter {
            grip,
            insert,
            document,
            definition,
            parameter,
            value,
        }) = tab.active_cmd.as_ref()?.block_parameter_test().and_then(|c| c.block_parameter_preview(cursor, typed))?
        else {
            return None;
        };
        let empty = || Some(ParameterPreview::default());
        if tab.id != document || !cursor.is_finite() || tab.active_block_edit_session().is_some() {
            return empty();
        }
        let handle = if let Some(insert_handle) = insert {
            if tab.block_test.is_some()
                || actions::instance::definition(&tab.scene.session.document, insert_handle)
                    != Some(definition)
            {
                return empty();
            }
            insert_handle
        } else {
            let Some(test) = tab
                .block_test
                .as_ref()
                .filter(|test| test.definition == definition)
            else {
                return empty();
            };
            test.insert
        };
        let source = if insert.is_some() {
            &tab.scene.session.document
        } else {
            tab.block_test.as_ref()?.baseline.as_ref()
        };
        // `selected_handle` names only a single selected object; a grip of
        // any selected reference previews (#3506).
        if !tab.scene.session.selection_set.selected.contains(&handle)
            || tab.scene.is_layer_locked(handle)
            || !actions::has_action(source, definition, parameter)
            || grip.is_some_and(|id| {
                !crate::scene::block_grips::runtime::action_grip_available(
                    source, definition, parameter, id,
                )
            })
        {
            return empty();
        }
        let Some(EntityType::Insert(reference)) = tab.scene.session.document.get_entity(handle) else {
            return empty();
        };
        if !tab.scene.entity_belongs_to_active_space(handle) {
            return empty();
        }
        if insert.is_none() && tab.scene.session.document.entities().any(|entity| matches!(entity, EntityType::Insert(other)
            if other.common.handle != handle && (other.block_name == reference.block_name
                || tab.scene.session.document.dynamic_definition_for_insert(other.common.handle) == Some(definition)))) { return empty(); }
        let Some(inverse) = crate::scene::inverse_affine(
            &crate::scene::render_graph::insert_transform(&tab.scene.session.document, reference),
        ) else {
            return empty();
        };
        let local = value.map_points(|point| actions::v(inverse.apply(actions::native(point))));
        if insert.is_some() {
            let Some((wires, hatches)) = self
                .tabs[i]
                .scene
                .dynamic_block_parameter_preview(handle, definition, parameter, local)
            else {
                return empty();
            };
            Some(ParameterPreview {
                wires,
                hatches,
                hidden: vec![handle],
            })
        } else {
            let tab = &self.tabs[i];
            let source = tab.block_test.as_ref()?.baseline.as_ref();
            let Ok(staged) = actions::instance::evaluate_test_value(
                &tab.scene.session.document,
                source,
                definition,
                handle,
                parameter,
                local,
            ) else {
                return empty();
            };
            let Some((wires, hatches)) = tab
                .scene
                .reference_document_preview(staged.as_ref().unwrap_or(&tab.scene.session.document), handle)
            else {
                return empty();
            };
            Some(ParameterPreview {
                wires,
                hatches,
                hidden: vec![handle],
            })
        }
    }
}
