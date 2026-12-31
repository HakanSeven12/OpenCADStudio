use super::OpenCADStudio;
use crate::ui;
use crate::ui::ribbon::StyleChoice;

impl OpenCADStudio {
    /// The scene has already removed hidden entities from the selection.
    /// Recompute grips for the survivors: a partial group or a selection
    /// below GRIPOBJLIMIT can now show grips that were previously absent.
    pub(super) fn refresh_grips_after_layer_hide(&mut self) {
        let selected = &self.tabs[self.active_tab]
            .scene
            .session
            .selection_set
            .selected;
        if self
            .grip_edit
            .grip_hover
            .as_ref()
            .is_some_and(|h| !selected.contains(&h.handle))
        {
            self.grip_edit.grip_hover = None;
        }
        if self
            .grip_edit
            .grip_popup
            .as_ref()
            .is_some_and(|p| !selected.contains(&p.handle))
        {
            self.grip_edit.grip_popup = None;
        }
        self.refresh_selected_grips();
    }

    /// Apply the current layer to the document header and all per-tab/UI
    /// creation state. Both built-in commands and plugin settings use this.
    pub(super) fn set_current_layer_name(&mut self, tab: usize, layer: &str) -> Result<(), String> {
        let (handle, layer) = self.tabs[tab]
            .scene
            .session.document
            .layers
            .get(layer)
            // The name as the table has it, however it was typed.
            .map(|entry| (entry.handle, entry.name.clone()))
            .ok_or_else(|| format!("layer {layer:?} does not exist"))?;
        let layer = layer.as_str();
        self.tabs[tab].scene.session.document.header.current_layer_name = layer.to_owned();
        self.tabs[tab].scene.session.document.header.current_layer_handle = handle;
        self.tabs[tab].active_layer = layer.to_owned();
        self.tabs[tab].layers.current_layer = layer.to_owned();
        self.tabs[tab].dirty = true;
        if tab == self.active_tab {
            self.ribbon.active_layer = layer.to_owned();
            self.refresh_layer_panel();
        }
        Ok(())
    }
    pub(super) fn load_layer_state_editor(&mut self, selected: Option<String>) {
        let i = self.active_tab;
        if let Some(name) = selected {
            if let Some(state) = self.tabs[i].scene.session.document.layer_state(&name) {
                self.layer_manager.layer_state.name_buf = state.name.clone();
                self.layer_manager.layer_state.description_buf = state.description;
                self.layer_manager.layer_state.selected = Some(state.name);
                return;
            }
        }
        self.layer_manager.layer_state.selected = None;
        self.layer_manager.layer_state.description_buf.clear();
        let names: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .layer_states()
            .into_iter()
            .map(|state| state.name)
            .collect();
        let n = (1usize..)
            .find(|n| {
                let candidate = format!("Layer State {n}");
                !names
                    .iter()
                    .any(|name| name.eq_ignore_ascii_case(&candidate))
            })
            .unwrap_or(1);
        self.layer_manager.layer_state.name_buf = format!("Layer State {n}");
    }

    /// Reload the `LayerPanel` cache from the document and push the
    /// fresh state through to the ribbon dropdown + every other
    /// layer-aware UI mirror. Use this whenever a command mutates the
    /// document's layer table directly (LAYOFF / LAYFRZ / LAYLCK …) so
    /// the panel + dropdown reflect the change. See #39.
    pub(super) fn refresh_layer_panel(&mut self) {
        let i = self.active_tab;
        let doc_layers = self.tabs[i].scene.session.document.layers.clone();
        let vp_info = self.tabs[i].scene.viewport_list();
        let names_before: Vec<String> = self.tabs[i]
            .layers
            .layers
            .iter()
            .map(|l| l.name.clone())
            .collect();
        self.tabs[i]
            .layers
            .sync_with_viewports(&doc_layers, vp_info);
        let groups = self.layer_group_names(i);
        self.tabs[i].layers.set_groups(groups);
        self.sync_ribbon_layers();
        // A walk in flight reads the same table: a layer added, renamed or
        // erased by any other command has to reach its rows, or the override
        // would go on hiding (or showing) what no longer exists.
        self.walk_rebuild();
        // The Properties palette lists layer names it read when it was built;
        // a layer added, removed or renamed must reach that list too (#1664).
        // Only then: the rebuild is costly for a large selection.
        let names_changed = self.tabs[i].layers.layers.len() != names_before.len()
            || self.tabs[i]
                .layers
                .layers
                .iter()
                .zip(&names_before)
                .any(|(layer, before)| layer.name != *before);
        if names_changed {
            self.refresh_properties();
        } else {
            self.refresh_view_template_rows();
        }
    }

    /// Visibility and lock edits keep counts and viewport overrides intact.
    /// Synchronize the flags in the UI mirrors without rebuilding their rows.
    pub(super) fn refresh_layer_flags(&mut self, names: &[String]) {
        if names.is_empty() {
            return;
        }
        let i = self.active_tab;
        if self.tabs[i].layer_walk.is_some()
            || self.prefs.ribbon_layers_follow_filter
            || matches!(
                self.tabs[i].layers.sort_col,
                Some(ui::window::layers::LayerSortCol::On
                    | ui::window::layers::LayerSortCol::Freeze
                    | ui::window::layers::LayerSortCol::Lock)
            )
        {
            self.refresh_layer_panel();
            return;
        }
        let tab = &mut self.tabs[i];
        let flags: rustc_hash::FxHashMap<_, _> = names.iter()
            .filter_map(|name| tab.scene.session.document.layers.get(name))
            .map(|layer| (layer.name.as_str(), (!layer.flags.off, layer.flags.frozen, layer.flags.locked)))
            .collect();
        for row in &mut tab.layers.layers {
            if let Some(&(visible, frozen, locked)) = flags.get(row.name.as_str()) {
                (row.visible, row.frozen, row.locked) = (visible, frozen, locked);
            }
        }
        for layer in &mut self.ribbon.layer_infos {
            if let Some(&(visible, frozen, locked)) = flags.get(layer.name.as_str()) {
                (layer.visible, layer.frozen, layer.locked) = (visible, frozen, locked);
            }
        }
    }

    /// Pick up layers an entity edit registered on the fly (`ensure_layer`).
    pub(super) fn sync_registered_layers(&mut self, tab: usize) {
        if !std::mem::take(&mut self.tabs[tab].scene.session.layer_table_dirty) {
            return;
        }
        self.tabs[tab].dirty = true;
        self.refresh_layer_panel();
    }

    /// Opening a combo needs the layer flags and the active viewport column.
    /// Keep the manager's sort order without rebuilding every viewport override.
    pub(super) fn prepare_layer_dropdown(&mut self) {
        let tab = &self.tabs[self.active_tab];
        let session = &tab.scene.session;
        let doc = &session.document;
        if tab.is_start || tab.layer_walk.is_some() || self.prefs.ribbon_layers_follow_filter {
            self.refresh_layer_panel();
            return;
        }

        // A newly created viewport may not have a column yet. A DWG import or
        // script may also have changed layers since the last panel sync.
        let viewport = if let Some(handle) = session.active_viewport {
            let Some(column) = tab.layers.vp_cols.iter().position(|c| c.handle == handle) else {
                self.refresh_layer_panel();
                return;
            };
            let Some(document::EntityType::Viewport(vp)) = doc.get_entity(handle) else {
                self.refresh_layer_panel();
                return;
            };
            let frozen: rustc_hash::FxHashSet<_> = vp.frozen_layers.iter().copied().collect();
            Some((column, frozen))
        } else {
            None
        };
        let current = tab.layers.layers.len()
            == doc.layers.iter().filter(|l| !l.name.starts_with('*')).count()
            && tab.layers.layers.iter().all(|row| {
                doc.layers.get(&row.name).is_some_and(|layer| {
                    layer.name == row.name
                        && row.color == layer.color
                        && row.visible != layer.flags.off
                        && row.frozen == layer.flags.frozen
                        && row.locked == layer.flags.locked
                        && viewport.as_ref().is_none_or(|(column, frozen)| {
                            row.vp_frozen.get(*column).copied() == Some(frozen.contains(&layer.handle))
                        })
                })
            });
        if current {
            self.sync_ribbon_layer_list();
        } else {
            self.refresh_layer_panel();
        }
    }

    pub(super) fn sync_ribbon_layers(&mut self) {
        let i = self.active_tab;
        self.ribbon.group_selection = self.tabs[i].scene.session.document.header.pick_style & 1 != 0;
        // The Start (welcome) tab has no document — leave the layer and
        // linetype dropdowns empty instead of showing a placeholder "0".
        if self.tabs[i].is_start {
            self.ribbon.set_layers(vec![], "");
            self.ribbon.set_available_linetypes(vec![]);
            self.sync_ribbon_styles();
            return;
        }
        self.sync_ribbon_layer_list();
        let lt_items: Vec<ui::properties::LinetypeItem> = self.tabs[i]
            .scene
            .session.document
            .line_types
            .iter()
            .map(|lt| {
                let name = if lt.name.eq_ignore_ascii_case("bylayer") {
                    "ByLayer".to_string()
                } else {
                    lt.name.clone()
                };
                let art = crate::io::linetypes::extract_pattern(&lt.description);
                ui::properties::LinetypeItem { name, art }
            })
            .chain(catalog_linetype_items(&self.tabs[i].scene.session.document))
            .collect();
        self.tabs[i].layers.sync_linetypes(lt_items.clone());
        self.ribbon.set_available_linetypes(lt_items);
        self.sync_ribbon_styles();
    }

    fn sync_ribbon_layer_list(&mut self) {
        let i = self.active_tab;
        let active = self.tabs[i].active_layer.clone();
        let vp_column = self.tabs[i].scene.session.active_viewport.and_then(|vp| {
            (self.tabs[i].scene.session.current_layout != "Model")
                .then(|| {
                    self.tabs[i]
                        .layers
                        .vp_cols
                        .iter()
                        .position(|c| c.handle == vp)
                })
                .flatten()
        });
        let active_name = active.as_str();
        let chosen = self
            .prefs
            .ribbon_layers_follow_filter
            .then(|| self.tabs[i].layers.chosen_node_predicate());
        let infos: Vec<crate::ui::ribbon::LayerInfo> = self.tabs[i]
            .layers
            .layers
            .iter()
            // The reference's hidden system layers (`*ADSK_CONSTRAINTS`) stay out.
            .filter(|l| !l.name.starts_with('*'))
            // With the option on, only the Layer manager's chosen node's
            // layers, and always the current one (#2610 LM-25).
            .filter(move |l| {
                l.name.eq_ignore_ascii_case(active_name) || chosen.as_ref().is_none_or(|test| test(l))
            })
            .map(|l| crate::ui::ribbon::LayerInfo {
                stored_color: l.color,
                name: l.name.clone(),
                color: crate::ui::window::layers::iced_color_from_acad(&l.color),
                visible: l.visible,
                frozen: l.frozen,
                locked: l.locked,
                vp_frozen: vp_column
                    .map(|column| (column, l.vp_frozen.get(column).copied().unwrap_or(false))),
            })
            .collect();
        let active = if infos.iter().any(|info| info.name == active) {
            active
        } else {
            "0".to_string()
        };
        self.tabs[i].active_layer = active.clone();
        self.tabs[i].layers.current_layer = active.clone();
        self.ribbon.set_layers(infos, &active);
        let mut states: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .layer_states()
            .into_iter()
            .map(|state| state.name)
            .collect();
        states.sort_by_key(|name| name.to_lowercase());
        self.ribbon.layer_states = states;
    }

    pub(super) fn sync_ribbon_styles(&mut self) {
        self.sync_ribbon_property_styles();
        let i = self.active_tab;
        // The Start (welcome) tab has no real document — keep the Annotate
        // style dropdowns empty rather than showing a placeholder style.
        if self.tabs[i].is_start {
            self.ribbon.set_styles(
                StyleChoice::default(),
                StyleChoice::default(),
                StyleChoice::default(),
                StyleChoice::default(),
            );
            return;
        }
        let doc = &self.tabs[i].scene.session.document;

        let text_names: Vec<String> = doc
            .text_styles
            .iter()
            .filter(|s| !s.is_shape_file)
            .map(|s| s.name.clone())
            .collect();
        let active_text = doc.header.current_text_style_name.clone();
        let active_text = if text_names.contains(&active_text) {
            active_text
        } else {
            text_names.first().cloned().unwrap_or_default()
        };

        let dim_names: Vec<String> = doc.dim_styles.iter().map(|s| s.name.clone()).collect();
        let active_dim = doc.header.current_dimstyle_name.clone();
        let active_dim = if dim_names.contains(&active_dim) {
            active_dim
        } else {
            dim_names.first().cloned().unwrap_or_default()
        };

        let mleader_names: Vec<String> = doc
            .objects
            .values()
            .filter_map(|o| {
                if let document::objects::ObjectType::MultiLeaderStyle(mls) = o {
                    Some(mls.name.clone())
                } else {
                    None
                }
            })
            .collect();
        let current_mleader = doc.header.current_mleader_style_name.clone();

        let active_mleader = mleader_names
            .iter()
            .find(|name| name.eq_ignore_ascii_case(&current_mleader))
            .cloned()
            .or_else(|| mleader_names.first().cloned())
            .unwrap_or_default();

        let table_names: Vec<String> = doc
            .objects
            .values()
            .filter_map(|o| {
                if let document::objects::ObjectType::TableStyle(ts) = o {
                    Some(ts.name.clone())
                } else {
                    None
                }
            })
            .collect();
        let active_table = doc.header.current_table_style_name.clone();
        let active_table = if table_names.contains(&active_table) {
            active_table
        } else {
            table_names.first().cloned().unwrap_or_default()
        };

        let choice = |names, active: String| StyleChoice { names, active };
        self.ribbon.set_styles(
            choice(text_names, active_text),
            choice(dim_names, active_dim),
            choice(mleader_names, active_mleader),
            choice(table_names, active_table),
        );
    }
}

/// The catalog linetypes the drawing lacks, offered after its own; a pick
/// loads the one chosen (`ensure_catalog_linetype`).
pub(super) fn catalog_linetype_items(
    document: &document::Document,
) -> impl Iterator<Item = ui::properties::LinetypeItem> {
    crate::io::linetypes::catalog_missing_from(document)
        .into_iter()
        .map(|(name, description)| ui::properties::LinetypeItem {
            name,
            art: crate::io::linetypes::extract_pattern(&description),
        })
}
