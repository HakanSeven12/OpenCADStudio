//! A layer that a step adds or renames follows the view templates of the
//! drawing, in the same step.

use super::super::tab_document::{DeltaSnapshot, StructureSnapshot};
use crate::app::OpenCADStudio;
use document::tables::Layer;
use document::{Document, EntityType, Handle};
use ocs_session::view_templates as templates;
use rustc_hash::{FxHashMap, FxHashSet};
use std::sync::Arc;

impl OpenCADStudio {
    /// Every edit closes as a step of the history, whatever made its layers, so
    /// the one check is here.
    pub(super) fn follow_view_templates(&mut self, i: usize, delta: &mut DeltaSnapshot) {
        // The step that saves a block to the drawing has the objects of the
        // block, not a viewport that an edit in the block editor changed. That
        // step comes here too, with every layer made in the editor.
        let tab = &self.tabs[i];
        if tab.block_edit_history.is_some() || tab.block_edits.len() > 1 {
            return;
        }
        let document = &mut self.tabs[i].scene.session.document;
        let Some(structure) = &delta.structure else {
            return;
        };
        if !templates::has_templates(document) {
            return;
        }
        let mut layers = FxHashSet::default();
        named_layers(structure, document, &mut layers);
        if layers.is_empty() {
            return;
        }
        let before: Vec<(Handle, Option<Arc<EntityType>>)> = templates::templates(document)
            .iter()
            .flat_map(|template| templates::linked_viewports(document, template.id))
            .map(|viewport| (viewport, document.get_entity_arc(viewport)))
            .collect();
        if before.is_empty() {
            return;
        }
        // A whole structure image already holds the links and the overrides as
        // they were.
        let earlier = (!structure.is_full()).then(|| document.snapshot_structure());

        let outcome = self.tabs[i].scene.follow_view_templates(&layers);

        if let (Some(earlier), Some(step)) = (earlier, delta.structure.take_if(|s| !s.is_full())) {
            // Undo takes the parts back in this order: the last change first.
            let parts = vec![StructureSnapshot::Full(earlier), step];
            delta.structure = Some(StructureSnapshot::Combined(parts));
        }
        let document = &self.tabs[i].scene.session.document;
        for (viewport, before) in before {
            let after = document.get_entity_arc(viewport);
            let mut entities = delta.entities.iter_mut();
            if let Some(entity) = entities.find(|(handle, ..)| *handle == viewport) {
                entity.2 = after;
            } else if before.as_ref().map(Arc::as_ptr) != after.as_ref().map(Arc::as_ptr) {
                delta.entities.push((viewport, before, after));
            }
        }
        if outcome.changed.is_empty() {
            return;
        }
        if i == self.active_tab {
            self.refresh_layer_panel();
        }
        self.report_updated(&outcome);
    }
}

/// The layers of `document` that `structure`, the state before a step, does not
/// have, or has under another name.
fn named_layers(structure: &StructureSnapshot, document: &Document, found: &mut FxHashSet<Handle>) {
    match structure {
        StructureSnapshot::Combined(parts) => {
            for part in parts {
                named_layers(part, document, found);
            }
        }
        StructureSnapshot::Full(before)
        | StructureSnapshot::Plugin {
            document: before, ..
        } => compare(before.layers.iter(), document.layers.iter(), found),
        StructureSnapshot::Layers(entries) => {
            let before = entries.iter().filter_map(|entry| entry.before.as_ref());
            let after = entries.iter().filter_map(|entry| entry.after.as_ref());
            compare(before, after, found);
        }
        _ => {}
    }
}

fn compare<'a>(
    before: impl Iterator<Item = &'a Layer>,
    after: impl Iterator<Item = &'a Layer>,
    found: &mut FxHashSet<Handle>,
) {
    let names: FxHashMap<Handle, &str> = before
        .map(|layer| (layer.handle, layer.name.as_str()))
        .collect();
    found.extend(
        after
            .filter(|layer| match names.get(&layer.handle) {
                // A bound xref layer, `plan|E-LITE` to `plan$0$E-LITE`, no
                // longer matches `E-*`. The bind must not show it again.
                Some(old) => !old.eq_ignore_ascii_case(&layer.name) && !old.contains('|'),
                None => true,
            })
            .map(|layer| layer.handle),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::tab_document::TableEntryDelta;

    /// The parts of a step are looked through, whichever names the layer.
    #[test]
    fn a_combined_step_names_the_layers_of_its_parts() {
        let mut layer = Layer::new("E-LITE");
        layer.handle = Handle::new(0x99);
        let added = StructureSnapshot::Layers(vec![TableEntryDelta {
            name: layer.name.clone(),
            before: None,
            after: Some(layer),
        }]);
        let parts = vec![StructureSnapshot::Objects(Vec::new()), added];
        let mut found = FxHashSet::default();
        named_layers(
            &StructureSnapshot::Combined(parts),
            &Document::new(),
            &mut found,
        );
        assert!(found.contains(&Handle::new(0x99)) && found.len() == 1);
    }
}
