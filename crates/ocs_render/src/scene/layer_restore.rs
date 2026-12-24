//! One reversible Model layer hide. Keep only the block cache that was
//! actually replaced by the hide. Rendered views and GPU buffers are never
//! pinned here, and all visibility changes still go through the scene journal.

use super::cache::block_cache::{BlockCache, DisplayOptions};
use super::Scene;
use std::sync::{Arc, Weak};

struct SavedBlocks {
    key: u64,
    visible: Arc<BlockCache>,
    hidden: Weak<BlockCache>,
}

pub(super) struct ModelLayerRestore {
    layer: document::tables::Layer,
    visible_epoch: u64,
    hidden_epoch: u64,
    atlas: u64,
    options: DisplayOptions,
    blocks: Option<SavedBlocks>,
}

fn restore_budget(available: Option<u64>) -> usize {
    (available.unwrap_or(0).saturating_sub(2 << 30) / 16).min(256 << 20) as usize
}

#[cfg(test)]
impl ModelLayerRestore {
    pub(super) fn saved(&self) -> bool {
        self.blocks.is_some()
    }
}

impl Scene {
    /// Apply the Layer Manager's on/off flag. The ordinary invalidation API
    /// also handles freezes and compound edits, where we cannot infer the
    /// original layer state from the new one.
    pub fn set_layers_visible(&mut self, names: &[String], on: bool) {
        let previous = self.epochs.block_epoch;
        let restore = self.caches.model_layer_restore.get_mut().take();
        let single = match names {
            [name]
                if self.session.current_layout == "Model"
                    && self.session.selection_set.selected.is_empty()
                    && self.block_edit.block_edit_block.is_none()
                    && !self.constraint_shading_active() =>
            {
                self.session
                    .document
                    .layers
                    .get(name)
                    .filter(|layer| layer.flags.off == on && !layer.flags.frozen)
                    .cloned()
            }
            _ => None,
        };
        for name in names {
            if let Some(layer) = self.session.document.layers.get_mut(name) {
                layer.flags.off = !on;
            }
        }
        self.invalidate_layer_visibility(names);
        let Some(mut layer) = single else { return };
        if previous == self.epochs.block_epoch {
            return;
        }
        let atlas = super::text::sdf_atlas::generation();
        let options = self.display_settings.display_options;
        if !on {
            *self.caches.model_layer_restore.get_mut() = Some(ModelLayerRestore {
                layer,
                visible_epoch: previous,
                hidden_epoch: self.epochs.block_epoch,
                atlas,
                options,
                blocks: None,
            });
            return;
        }
        let Some(restore) = restore else { return };
        layer.flags.off = false;
        if previous != restore.hidden_epoch
            || layer != restore.layer
            || atlas != restore.atlas
            || options != restore.options
        {
            return;
        }
        // A cleared cache, a scale change that evicted it or an atlas rebuild
        // can replace the entry without a block edit. Never recreate it here.
        let Some(saved) = restore.blocks else { return };
        let Some((epoch, current)) = self.caches.block_defn_cache.get_mut().get_mut(&saved.key)
        else {
            return;
        };
        if *epoch == previous && saved.hidden.ptr_eq(&Arc::downgrade(current)) {
            *epoch = self.epochs.block_epoch;
            *current = saved.visible;
            if crate::perf::enabled() {
                crate::perf_record!("[perf] model-layer restored visible block cache");
            }
        }
    }

    pub(super) fn remember_visible_blocks(
        &self,
        key: u64,
        from: u64,
        old: Arc<BlockCache>,
        hidden: &Arc<BlockCache>,
    ) {
        let mut slot = self.caches.model_layer_restore.borrow_mut();
        let Some(hide) = slot.as_mut() else { return };
        if hide.blocks.is_some()
            || hide.visible_epoch != from
            || hide.hidden_epoch != self.epochs.block_epoch
            || self.session.current_layout != "Model"
            || hide.atlas != super::text::sdf_atlas::generation()
            || hide.options != self.display_settings.display_options
            || self.constraint_shading_active()
        {
            return;
        }
        // Bound the *additional* data, leaving headroom for the next frame.
        // Both versions share all definitions unrelated to the layer.
        let budget = restore_budget(ocs_base::sysinfo::available_memory());
        if budget == 0 {
            return;
        }
        let bytes = old.retained_bytes_over(hidden, budget);
        if crate::perf::enabled() {
            crate::perf_record!("[perf] model-layer additional-bytes={bytes} budget={budget}");
        }
        if bytes <= budget {
            hide.blocks = Some(SavedBlocks {
                key,
                visible: old,
                hidden: Arc::downgrade(hidden),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_budget_keeps_headroom_and_caps_large_machines() {
        assert_eq!(restore_budget(None), 0);
        assert_eq!(restore_budget(Some(1 << 30)), 0);
        assert_eq!(restore_budget(Some(2 << 30)), 0);
        assert_eq!(restore_budget(Some(3 << 30)), 64 << 20);
        assert_eq!(restore_budget(Some(32 << 30)), 256 << 20);
    }
}
