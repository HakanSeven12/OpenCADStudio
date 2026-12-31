//! How the application handles the Layer Properties Manager, layer states and the layer translator.

use crate::app::commands::layers::LayerVpStyle;
use super::*;
use crate::ui::window::layers::LayerMsg;
use crate::ui::window::layer_state_manager::LayerStateMsg;
use crate::ui::window::layer_translator::LayerTranslatorMsg;

// ── layer ──
// How the application handles `LayerMsg`, the messages of `crate::ui::window::layers`.

impl OpenCADStudio {
    pub(super) fn update_layer(&mut self, msg: LayerMsg) -> Task<Message> {
        // A press on a selected row's linetype or lineweight keeps the
        // selection after the release, so the value picked there goes to
        // every selected layer (#236).
        let narrow_on_release = matches!(msg, LayerMsg::Select(_));
        match msg {
            LayerMsg::FileRead(done) => self.finish_layer_file_read(*done),
            LayerMsg::ToggleVisible(name) => self.on_layer_toggle_visible(name),
            LayerMsg::Sort(col) => self.on_layer_sort(col),
            LayerMsg::ToggleLock(name) => self.on_layer_toggle_lock(name),
            LayerMsg::ToggleFreeze(name) => self.on_layer_toggle_freeze(name),
            LayerMsg::TogglePlot(name) => self.on_layer_toggle_plot(name),
            LayerMsg::ToggleVpFreeze(name, vp_col_idx) => {
                let Some(idx) = self.layer_panel_index(self.active_tab, &name) else {
                    return Task::none();
                };
                self.on_layer_toggle_vp_freeze(idx, vp_col_idx)
            }
            LayerMsg::VpLinetypeSet(name, vp, value) => {
                self.set_layer_viewport_style(&name, vp, LayerVpStyle::Linetype(value));
                Task::none()
            }
            LayerMsg::VpLineweightSet(name, vp, value) => {
                self.set_layer_viewport_style(&name, vp, LayerVpStyle::Lineweight(value));
                Task::none()
            }
            LayerMsg::VpTransparencySet(name, vp, value) => {
                self.set_layer_viewport_style(&name, vp, LayerVpStyle::Transparency(value));
                Task::none()
            }
            LayerMsg::TableScrolled(view) => {
                self.tabs[self.active_tab].layers.table_view = Some(view);
                Task::none()
            }
            LayerMsg::New => self.on_layer_new(),
            LayerMsg::NewVpFrozen => self.on_layer_new_with(true),
            LayerMsg::Menu(name, action) => self.on_layer_menu(name, action),
            LayerMsg::Delete => self.on_layer_delete(),
            LayerMsg::DeleteConfirm => self.on_layer_delete_confirm(),
            LayerMsg::SetCurrent => self.on_layer_set_current(),
            LayerMsg::Select(name) | LayerMsg::SelectToEdit(name) => self.on_layer_select(name, narrow_on_release),
            LayerMsg::RenameStart(name) => self.on_layer_rename_start(name),
            LayerMsg::RenameEdit(s) => {
                let i = self.active_tab;
                self.tabs[i].layers.edit_buf = s;
                Task::none()
            }
            LayerMsg::RenameCommit => self.on_layer_rename_commit(),
            LayerMsg::RenameFocus(focused) => self.on_layer_rename_focus(focused),
            LayerMsg::ColorPickerToggle(name) => self.on_layer_color_picker_toggle(name),
            LayerMsg::ColorMorePalette => {
                let i = self.active_tab;
                self.tabs[i].layers.color_full_palette = !self.tabs[i].layers.color_full_palette;
                Task::none()
            }
            LayerMsg::ColorSet(color) => self.set_layer_color(color, None),
            LayerMsg::LinetypeSet(lt) => self.on_layer_linetype_set(lt),
            LayerMsg::LineweightSet(lw) => self.on_layer_lineweight_set(lw),
            LayerMsg::PlotStyleSet(style) => self.on_layer_plot_style_set(style),
            LayerMsg::TransparencyEdit(name, s) => self.on_layer_transparency_edit(name, s),
            LayerMsg::TransparencyCommit => self.on_layer_transparency_commit(),
            LayerMsg::DescriptionEdit(name, s) => self.on_layer_description_edit(name, s),
            LayerMsg::DescriptionCommit => self.on_layer_description_commit(),
            LayerMsg::DescriptionFocus(focused) => self.on_layer_description_focus(focused),
            LayerMsg::TransparencyFocus(focused) => self.on_layer_transparency_focus(focused),
            LayerMsg::Show(node) => self.on_layer_show(node),
            LayerMsg::TreeRenameEdit(typed) => self.on_layer_tree_rename_edit(typed),
            LayerMsg::TreeRenameCommit => self.on_layer_tree_rename_commit(),
            LayerMsg::TreeRenameCancel => {
                let i = self.active_tab;
                self.tabs[i].layers.tree_rename = None;
                Task::none()
            }
            LayerMsg::NodeEye(node) => self.on_layer_node_eye(node),
            LayerMsg::SaveSearch => self.on_layer_save_search(),
            LayerMsg::RibbonFollows(on) => self.on_layer_ribbon_follows(on),
            LayerMsg::MoreMenu(open) => {
                let i = self.active_tab;
                self.tabs[i].layers.more_menu = open;
                Task::none()
            }
            LayerMsg::MoreRun(msg) => {
                let i = self.active_tab;
                self.tabs[i].layers.more_menu = false;
                self.update(*msg)
            }
            LayerMsg::SearchOpen(open) => {
                let i = self.active_tab;
                self.tabs[i].layers.search_open = open;
                Task::none()
            }
            LayerMsg::DragEnd => self.on_layer_drag_end(),
            LayerMsg::DragOver(group) => self.on_layer_drag_over(group),
            LayerMsg::Drop(group) => self.on_layer_drop(group),
            LayerMsg::TreeSection(section) => {
                let i = self.active_tab;
                self.tabs[i].layers.toggle_section(section);
                Task::none()
            }
            LayerMsg::Invert(on) => {
                let i = self.active_tab;
                self.tabs[i].layers.invert = on;
                Task::none()
            }
            LayerMsg::Eye(name) => self.on_layer_eye(name),
            LayerMsg::FilterEdit(name) => self.on_layer_filter_edit(name),
            LayerMsg::TreeAction(node, action) => self.on_layer_tree_action(node, action),
            LayerMsg::GroupNew => self.on_layer_group_new(),
            LayerMsg::GroupAdd(name) => self.on_layer_group_add(name),
            LayerMsg::GroupRemove => self.on_layer_group_remove(),
            LayerMsg::GroupDelete => self.on_layer_group_delete(),
            LayerMsg::ManagerFilterChanged(f) => {
                let i = self.active_tab;
                self.tabs[i].layers.filter = f;
                Task::none()
            }
            LayerMsg::ColumnsShowAll => {
                crate::ui::window::layers::show_all_columns();
                self.save_config();
                Task::none()
            }
            LayerMsg::ColumnToggle(col) => {
                crate::ui::window::layers::toggle_column(col);
                self.save_config();
                Task::none()
            }
            LayerMsg::ColumnMove(col, past) => {
                crate::ui::window::layers::move_column(col, past);
                self.save_config();
                Task::none()
            }
            LayerMsg::NameColGrab => self.on_layer_name_col_grab(),
            LayerMsg::ColGrab(col) => self.on_layer_col_grab(col),
        }
    }

    /// Give the selected layers a named plot style.
    fn on_layer_plot_style_set(&mut self, style: String) -> Task<Message> {
        let i = self.active_tab;
        let names = self.selected_layer_names(i);
        self.set_layers_plot_style(i, &names, &style);
        Task::none()
    }

    /// The widget focused after a click while a description is being typed.
    fn on_layer_description_focus(
        &mut self,
        focused: Option<iced::advanced::widget::Id>,
    ) -> Task<Message> {
        if focused != Some(crate::ui::window::layers::description_input_id()) {
            return self.on_layer_description_commit();
        }
        Task::none()
    }

    /// The widget focused after a click while a transparency is being typed.
    fn on_layer_transparency_focus(
        &mut self,
        focused: Option<iced::advanced::widget::Id>,
    ) -> Task<Message> {
        if focused != Some(crate::ui::window::layers::transparency_input_id()) {
            return self.on_layer_transparency_commit();
        }
        Task::none()
    }

    /// Add the selected layers to this group.
    fn on_layer_group_add(&mut self, name: String) -> Task<Message> {
        let i = self.active_tab;
        let layers = self.tabs[i].layers.selected_names();
        self.set_layer_group(i, &name, &layers, true);
        Task::none()
    }

    /// Start dragging the divider after a Layer Manager column.
    fn on_layer_col_grab(&mut self, col: crate::ui::window::layers::LayerSortCol) -> Task<Message> {
        // Another column's divider: the same capture sizes it.
        self.dock_ui.dock_drag = Some(crate::ui::dock::DockDrag::LayerColumn(Some(col)));
        self.dock_ui.dock_drag_last = None;
        Task::none()
    }

    /// Sort the Layer Manager table by a clicked column header.
    fn on_layer_sort(&mut self, col: crate::ui::window::layers::LayerSortCol) -> Task<Message> {
        let i = self.active_tab;
        self.tabs[i].layers.sort_by(col);
        // Keep the ribbon dropdown's order (and its toggle indices) in
        // step with the re-sorted manager table.
        self.sync_ribbon_layers();
        Task::none()
    }

    /// The widget focused after a click while a layer rename is open.
    fn on_layer_rename_focus(
        &mut self,
        focused: Option<iced::advanced::widget::Id>,
    ) -> Task<Message> {
        let layers = &self.tabs[self.active_tab].layers;
        let typed = layers
            .editing
            .as_ref()
            .is_some_and(|name| *name != layers.edit_buf);
        if typed && focused != Some(crate::ui::window::layers::rename_input_id()) {
            return self.commit_layer_rename(false);
        }
        Task::none()
    }

    /// The Layer manager tree's rename field: typed, Enter, Esc.
    fn on_layer_tree_rename_edit(&mut self, typed: String) -> Task<Message> {
        let i = self.active_tab;
        if let Some((_, name)) = self.tabs[i].layers.tree_rename.as_mut() {
            *name = typed;
        }
        Task::none()
    }

    /// The ribbon's layer list follows the chosen node, or lists them all.
    fn on_layer_ribbon_follows(&mut self, on: bool) -> Task<Message> {
        self.prefs.ribbon_layers_follow_filter = on;
        let i = self.active_tab;
        self.tabs[i].layers.ribbon_follows = on;
        self.sync_ribbon_layers();
        self.save_config();
        Task::none()
    }

    /// Pressed rows released somewhere that takes no drop.
    fn on_layer_drag_end(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let panel = &mut self.tabs[i].layers;
        panel.dragging = false;
        panel.drag_over = None;
        if let Some(idx) = panel.collapse_on_release.take() {
            panel.selected_multi = vec![idx];
        }
        Task::none()
    }

    /// The dragged rows are over this group (`None`: off it).
    fn on_layer_drag_over(&mut self, group: Option<String>) -> Task<Message> {
        let i = self.active_tab;
        let panel = &mut self.tabs[i].layers;
        if panel.dragging {
            panel.drag_over = group;
        }
        Task::none()
    }

    /// A new layer group from the selected layers.
    fn on_layer_group_new(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let name = self.next_layer_group_name(i);
        let layers = self.tabs[i].layers.selected_names();
        self.set_layer_group(i, &name, &layers, true);
        self.tabs[i].layers.set_group(Some(name));
        Task::none()
    }

    /// Take the selected layers out of the shown group.
    fn on_layer_group_remove(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if let Some(name) = self.tabs[i].layers.shown_group().cloned() {
            let layers = self.tabs[i].layers.selected_names();
            self.set_layer_group(i, &name, &layers, false);
        }
        Task::none()
    }

    /// Delete the shown group (its layers stay).
    fn on_layer_group_delete(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if let Some(name) = self.tabs[i].layers.shown_group().cloned() {
            self.tabs[i].layers.set_group(None);
            self.delete_layer_group_named(i, &name);
        }
        Task::none()
    }

    /// Start dragging the Layer Manager's Name-column divider.
    fn on_layer_name_col_grab(&mut self) -> Task<Message> {
        // Start a Name-column divider drag; the dock's pointer capture
        // feeds it (see `on_dock`).
        self.dock_ui.dock_drag = Some(crate::ui::dock::DockDrag::LayerColumn(None));
        self.dock_ui.dock_drag_last = None;
        Task::none()
    }

    fn on_layer_toggle_visible(&mut self, name: String) -> Task<Message> {
        let i = self.active_tab;
        let Some(idx) = self.layer_panel_index(i, &name) else {
            return Task::none();
        };
        // New state = toggle of the clicked row, applied to every target
        // (the whole selection when the clicked row is part of it) (#236).
        let on = self.tabs[i].layers.layers.get(idx).map(|l| !l.visible);
        let targets = self.layer_row_action_targets(i, idx);
        if let Some(on) = on {
            if !targets.is_empty() {
                #[cfg(not(target_arch = "wasm32"))]
                let pending = self.reserve_layer_pick();
                let undo = self.begin_layer_undo(i, "LAYER OFF/ON", &targets);
                #[cfg(not(target_arch = "wasm32"))]
                let previous_epoch = self.tabs[i].scene.epochs.geometry_epoch;
                self.tabs[i].scene.set_layers_visible(&targets, on);
                for row in self.tabs[i].layers.rows_named_mut(&targets) {
                    row.visible = on;
                }
                self.tabs[i].dirty = true;
                self.commit_layer_undo(i, undo);
                #[cfg(not(target_arch = "wasm32"))]
                {
                    let tab = &self.tabs[i];
                    if tab.scene.session.current_layout == "Model"
                        && crate::scene::Scene::low_memory_viewing()
                        && tab.active_cmd.is_none()
                        && tab.suspended_cmd.is_none()
                        && tab.active_block_edit.is_none()
                    {
                        self.command_line.defer_idle_caret();
                    }
                }
                self.command_line.push_output(
                    crate::tf!(
                        "{} layer(s) turned {}",
                        targets.len(),
                        if on { "on" } else { "off" }
                    )
                    .as_ref(),
                );
                self.sync_ribbon_layers();
                #[cfg(not(target_arch = "wasm32"))]
                if self.tabs[i].scene.epochs.geometry_epoch != previous_epoch {
                    return self.follow_model_layer_pick(i, pending);
                }
            }
        }
        Task::none()
    }

    fn on_layer_toggle_lock(&mut self, name: String) -> Task<Message> {
        let i = self.active_tab;
        let Some(idx) = self.layer_panel_index(i, &name) else {
            return Task::none();
        };
        let locked = self.tabs[i].layers.layers.get(idx).map(|l| !l.locked);
        let targets = self.layer_row_action_targets(i, idx);
        if let Some(locked) = locked {
            if !targets.is_empty() {
                let undo = self.begin_layer_undo(i, "LAYER LOCK/UNLOCK", &targets);
                for name in &targets {
                    if let Some(dl) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                        dl.flags.locked = locked;
                    }
                }
                for row in self.tabs[i].layers.rows_named_mut(&targets) {
                    row.locked = locked;
                }
                // Lock state changes the display colour in the Model
                // view, so invalidate all render dependencies as well
                // as the editability state.
                self.tabs[i].scene.invalidate_layer_dependencies(&targets);
                self.tabs[i].dirty = true;
                self.commit_layer_undo(i, undo);
                self.command_line.push_output(
                    crate::tf!(
                        "{} layer(s) {}",
                        targets.len(),
                        if locked { "locked" } else { "unlocked" }
                    )
                    .as_ref(),
                );
                self.sync_ribbon_layers();
                self.refresh_properties();
            }
        }
        Task::none()
    }

    fn on_layer_toggle_freeze(&mut self, name: String) -> Task<Message> {
        let i = self.active_tab;
        let Some(idx) = self.layer_panel_index(i, &name) else {
            return Task::none();
        };
        let frozen = self.tabs[i].layers.layers.get(idx).map(|l| !l.frozen);
        let mut targets = self.layer_row_action_targets(i, idx);
        // The current layer can't be frozen; thawing it is fine.
        if frozen == Some(true) {
            let current = self.tabs[i]
                .scene
                .session.document
                .header
                .current_layer_name
                .clone();
            let before = targets.len();
            targets.retain(|name| !name.eq_ignore_ascii_case(&current));
            if targets.len() < before {
                self.command_line.push_info(
                    crate::t!("The current layer can't be frozen — skipped.").as_ref(),
                );
            }
        }
        if let Some(frozen) = frozen {
            if !targets.is_empty() {
                let undo = self.begin_layer_undo(i, "LAYER FREEZE", &targets);
                for name in &targets {
                    if let Some(dl) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                        if frozen {
                            dl.freeze();
                        } else {
                            dl.thaw();
                        }
                    }
                }
                for row in self.tabs[i].layers.rows_named_mut(&targets) {
                    row.frozen = frozen;
                }
                self.tabs[i].scene.invalidate_layer_visibility(&targets);
                self.tabs[i].dirty = true;
                self.commit_layer_undo(i, undo);
                self.command_line.push_output(
                    crate::tf!(
                        "{} layer(s) {}",
                        targets.len(),
                        if frozen { "frozen" } else { "thawed" }
                    )
                    .as_ref(),
                );
                self.sync_ribbon_layers();
            }
        }
        Task::none()
    }

    fn on_layer_toggle_plot(&mut self, name: String) -> Task<Message> {
        let i = self.active_tab;
        let Some(idx) = self.layer_panel_index(i, &name) else {
            return Task::none();
        };

        let plottable = self.tabs[i]
            .layers
            .layers
            .get(idx)
            .map(|layer| !layer.plottable);

        let targets = self.layer_row_action_targets(i, idx);

        if let Some(plottable) = plottable {
            if !targets.is_empty() {
                let undo = self.begin_layer_undo(i, "LAYER PLOT/NOPLOT", &targets);

                for name in &targets {
                    if let Some(layer) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                        layer.is_plottable = plottable;
                    }
                }
                for row in self.tabs[i].layers.rows_named_mut(&targets) {
                    row.plottable = plottable;
                }

                // Like the other toggles, no re-sort: the row stays
                // under the pointer.
                self.tabs[i].scene.invalidate_layer_dependencies(&targets);

                self.tabs[i].dirty = true;
                self.commit_layer_undo(i, undo);

                self.command_line.push_output(
                    crate::tf!(
                        "{} layer(s) set to {}",
                        targets.len(),
                        if plottable { "Plot" } else { "No Plot" }
                    )
                    .as_ref(),
                );
            }
        }

        Task::none()
    }

    fn on_layer_select(&mut self, name: String, narrow_on_release: bool) -> Task<Message> {
        let i = self.active_tab;
        let Some(idx) = self.layer_panel_index(i, &name) else {
            return Task::none();
        };
        if self.tabs[i].layers.editing.is_some() {
            return Task::done(Message::Layer(LayerMsg::RenameCommit));
        }
        let (shift, ctrl) = (self.keys.shift_down, self.keys.ctrl_down);
        let panel = &mut self.tabs[i].layers;
        panel.tree_rename = None;
        // The press may become a drag onto a group in the tree.
        panel.dragging = true;
        panel.tree_focus = false;
        panel.collapse_on_release = None;
        if ctrl {
            // Ctrl/Cmd-click toggles this row in the selection.
            if let Some(pos) = panel.selected_multi.iter().position(|&x| x == idx) {
                panel.selected_multi.remove(pos);
            } else {
                panel.selected_multi.push(idx);
            }
        } else if shift {
            // Shift-click selects the range from the anchor to here —
            // visible rows only, so filtered-out rows between them
            // cannot join bulk edits/deletes (#50).
            let anchor = panel.selected.unwrap_or(idx);
            let (lo, hi) = (anchor.min(idx), anchor.max(idx));
            let visible: std::collections::HashSet<usize> =
                panel.visible_indices().into_iter().collect();
            panel.selected_multi = (lo..=hi).filter(|r| visible.contains(r)).collect();
        } else if !panel.selected_multi.contains(&idx) {
            // Plain click collapses to this row — but NOT when it is
            // already part of a multi-selection, so clicking a property
            // combo (linetype / lineweight) on one of the selected rows
            // keeps the selection and the edit stays bulk (#236).
            panel.selected_multi = vec![idx];
        } else if narrow_on_release && panel.selected_multi.len() > 1 {
            // A row of the multi-selection: the press may start a drag
            // of all of them, so the selection narrows on release.
            panel.collapse_on_release = Some(idx);
        }
        panel.selected = Some(idx);
        panel.keys_active = true;
        Task::none()
    }

    fn on_layer_rename_start(&mut self, name: String) -> Task<Message> {
        // Ctrl/Shift on a name extends the selection, as on the rest
        // of the row; it does not start a rename (#2610).
        if self.keys.ctrl_down || self.keys.shift_down {
            return self.update(Message::Layer(LayerMsg::Select(name)));
        }
        let i = self.active_tab;
        if self.tabs[i].layers.pending_new_layer.as_ref()
            .is_some_and(|(pending, _)| pending != &name)
        {
            self.tabs[i].layers.pending_new_layer = None;
            self.refresh_layer_panel();
        }
        let Some(idx) = self.layer_panel_index(i, &name) else {
            return Task::none();
        };
        self.tabs[i].layers.selected = Some(idx);
        self.tabs[i].layers.selected_multi = vec![idx];
        self.tabs[i].layers.edit_buf = name.clone();
        self.tabs[i].layers.editing = Some(name);
        focus_layer_name_field()
    }

    fn on_layer_color_picker_toggle(&mut self, name: String) -> Task<Message> {
        let i = self.active_tab;
        let Some(idx) = self.layer_panel_index(i, &name) else {
            return Task::none();
        };
        let panel = &mut self.tabs[i].layers;
        if panel.color_picker_row.as_deref() == Some(name.as_str()) {
            panel.color_picker_row = None;
            panel.color_full_palette = false;
        } else {
            panel.color_picker_row = Some(name);
            panel.color_full_palette = false;
            panel.selected = Some(idx);
            // Opening the swatch on a row outside the current
            // multi-selection narrows to just that row; on a selected
            // row it keeps the multi-selection so the pick applies to all.
            if !panel.selected_multi.contains(&idx) {
                panel.selected_multi = vec![idx];
            }
        }
        Task::none()
    }

    fn on_layer_linetype_set(&mut self, lt: String) -> Task<Message> {
        let i = self.active_tab;
        let names = self.selected_layer_names(i);
        if !names.is_empty() {
            let mut undo = self.begin_layer_undo(i, "LAYER LINETYPE", &names);
            if !self.tabs[i]
                .scene
                .session.document
                .line_types
                .iter()
                .any(|entry| entry.name.eq_ignore_ascii_case(&lt))
            {
                undo.capture_structure(&mut self.tabs[i].scene.session.document);
                let _ = self.ensure_tab_catalog_linetype(i, &lt);
            }
            for name in &names {
                if let Some(dl) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                    dl.line_type = lt.clone();
                }
            }
            for row in self.tabs[i].layers.rows_named_mut(&names) {
                row.linetype.clone_from(&lt);
            }
            self.tabs[i].dirty = true;
            self.commit_layer_undo(i, undo);
            // Linetype is baked into the cached wires; repaint.
            self.tabs[i].scene.invalidate_layer_dependencies(&names);
        }
        Task::none()
    }

    fn on_layer_lineweight_set(&mut self, lw: document::types::LineWeight) -> Task<Message> {
        let i = self.active_tab;
        let names = self.selected_layer_names(i);
        if !names.is_empty() {
            let undo = self.begin_layer_undo(i, "LAYER LINEWEIGHT", &names);
            for name in &names {
                if let Some(dl) = self.tabs[i].scene.session.document.layers.get_mut(name) {
                    dl.line_weight = lw;
                }
            }
            for row in self.tabs[i].layers.rows_named_mut(&names) {
                row.lineweight = lw;
            }
            self.tabs[i].dirty = true;
            self.commit_layer_undo(i, undo);
            // Lineweight is baked into the cached wires; repaint.
            self.tabs[i].scene.invalidate_layer_dependencies(&names);
        }
        Task::none()
    }

    /// Typing in a layer's transparency field: (layer name, text).
    fn on_layer_transparency_edit(&mut self, name: String, s: String) -> Task<Message> {
        let i = self.active_tab;
        if self.layer_panel_index(i, &name).is_none() {
            return Task::none();
        }
        // Another row's typed value is applied before this one starts.
        let other = self.tabs[i]
            .layers
            .transparency_edit
            .as_ref()
            .is_some_and(|(editing, _)| *editing != name);
        let task = if other {
            self.on_layer_transparency_commit()
        } else {
            Task::none()
        };
        self.tabs[i].layers.transparency_edit = Some((name, s));
        task
    }

    /// Typing in a layer's description: (layer name, text).
    fn on_layer_description_edit(&mut self, name: String, s: String) -> Task<Message> {
        let i = self.active_tab;
        if self.layer_panel_index(i, &name).is_none() {
            return Task::none();
        }
        let other = self.tabs[i]
            .layers
            .description_edit
            .as_ref()
            .is_some_and(|(editing, _)| *editing != name);
        let task = if other {
            self.on_layer_description_commit()
        } else {
            Task::none()
        };
        self.tabs[i].layers.description_edit = Some((name, s));
        task
    }

    /// Show a node of the Layer manager's filter tree.
    fn on_layer_show(&mut self, node: crate::ui::window::layers::TreeNode) -> Task<Message> {
        let i = self.active_tab;
        let panel = &mut self.tabs[i].layers;
        // A press on the tree is never the end of a row drag: one
        // released elsewhere must not file the layers here.
        panel.dragging = false;
        panel.drag_over = None;
        // A rename open on another node ends with the click.
        if panel.tree_rename.as_ref().is_some_and(|(n, _)| *n != node) {
            panel.tree_rename = None;
        }
        panel.view = node;
        panel.tree_focus = true;
        panel.keys_active = true;
        if self.prefs.ribbon_layers_follow_filter {
            self.sync_ribbon_layers();
        }
        Task::none()
    }

    /// A tree node's eye: all its layers lit, or none of them.
    fn on_layer_node_eye(&mut self, node: crate::ui::window::layers::TreeNode) -> Task<Message> {
        let i = self.active_tab;
        let panel = &mut self.tabs[i].layers;
        let members = panel.node_layers(&node);
        let all_on = !members.is_empty() && members.iter().all(|m| panel.eye_on(m));
        panel
            .eye_layers
            .retain(|l| !members.iter().any(|m| m.eq_ignore_ascii_case(l)));
        if !all_on {
            panel.eye_layers.extend(members);
        }
        panel.highlight_key = None;
        if panel.eye_layers.is_empty() {
            panel.highlighted = 0;
            self.tabs[i].scene.set_filter_preview_highlights(&[]);
        }
        self.refresh_layer_counts();
        Task::none()
    }

    /// The dragged rows dropped onto this group.
    fn on_layer_drop(&mut self, group: String) -> Task<Message> {
        let i = self.active_tab;
        let panel = &mut self.tabs[i].layers;
        let dropped = panel.dragging;
        panel.dragging = false;
        panel.drag_over = None;
        panel.collapse_on_release = None;
        if dropped {
            let layers = panel.selected_names();
            if !layers.is_empty() {
                self.set_layer_group(i, &group, &layers, true);
            }
        }
        Task::none()
    }

    /// Turn a layer's eye on or off: its objects highlighted in the drawing.
    fn on_layer_eye(&mut self, name: String) -> Task<Message> {
        let i = self.active_tab;
        let panel = &mut self.tabs[i].layers;
        if panel.eye_on(&name) {
            panel.eye_layers.retain(|l| !l.eq_ignore_ascii_case(&name));
        } else {
            panel.eye_layers.push(name);
        }
        panel.highlight_key = None;
        if panel.eye_layers.is_empty() {
            panel.highlighted = 0;
            self.tabs[i].scene.set_filter_preview_highlights(&[]);
        }
        self.refresh_layer_counts();
        Task::none()
    }
}

// ── layer_state ──
// How the application handles `LayerStateMsg`, the messages of `crate::ui::window::layer_state_manager`.

impl OpenCADStudio {
    pub(super) fn update_layer_state(&mut self, msg: LayerStateMsg) -> Task<Message> {
        let Some(msg) = self.layer_manager.layer_state.edit(msg) else {
            return Task::none();
        };
        match msg {
            LayerStateMsg::ManagerOpen => self.on_layer_state_manager_open(),
            LayerStateMsg::ManagerSelect(name) => {
                self.layer_manager.layer_state.list_keys.active = true;
                self.load_layer_state_editor(Some(name));
                Task::none()
            }
            LayerStateMsg::ManagerListScrolled(view) => {
                let rows = self.layer_state_rows().len();
                let manager = &mut self.layer_manager.layer_state;
                manager.list_keys.view = Some(view);
                manager.list_view_rows = rows;
                Task::none()
            }
            LayerStateMsg::ManagerNew => {
                self.load_layer_state_editor(None);
                Task::none()
            }
            LayerStateMsg::ManagerSave => self.on_layer_state_manager_save(),
            LayerStateMsg::ManagerRestore => self.on_layer_state_manager_restore(),
            LayerStateMsg::ManagerDelete => self.on_layer_state_manager_delete(),
            LayerStateMsg::ManagerEdit => self.on_layer_state_manager_edit(),
            LayerStateMsg::EditorSave => self.on_layer_state_editor_save(),
            LayerStateMsg::EditorCancel => {
                self.layer_manager.layer_state.close_editor();
                self.active_modal = Some(super::super::ModalKind::LayerStateManager);
                Task::none()
            }
            // `LayerStateEditor::edit` applied the rest.
            _ => Task::none(),
        }
    }

    fn on_layer_state_manager_open(&mut self) -> Task<Message> {
        let i = self.active_tab;
        self.ribbon.close_dropdown();
        if self.tabs[i].is_start {
            self.command_line.push_info(
                crate::t!("Open or create a drawing to manage layer states.").as_ref(),
            );
            return Task::none();
        }
        let mut names: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .layer_states()
            .into_iter()
            .map(|state| state.name)
            .collect();
        names.sort_by_key(|name| name.to_lowercase());
        self.load_layer_state_editor(names.into_iter().next());
        self.layer_manager.layer_state.list_keys.active = false;
        self.active_modal = Some(super::super::ModalKind::LayerStateManager);
        Task::none()
    }

    fn on_layer_state_manager_save(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let name = self.layer_manager.layer_state.name_buf.trim().to_string();
        if name.is_empty() {
            self.command_line
                .push_error(crate::t!("Layer state name cannot be empty.").as_ref());
            return Task::none();
        }
        let old_name = self.layer_manager.layer_state.selected.clone();
        let duplicate =
            self.tabs[i]
                .scene
                .session.document
                .layer_states()
                .into_iter()
                .any(|state| {
                    state.name.eq_ignore_ascii_case(&name)
                        && old_name
                            .as_deref()
                            .is_none_or(|old| !state.name.eq_ignore_ascii_case(old))
                });
        if duplicate {
            self.command_line
                .push_error(crate::tf!("Layer state \"{name}\" already exists.").as_ref());
            return Task::none();
        }

        self.push_undo_snapshot(i, "LAYERSTATE SAVE");
        if let Some(old_name) = old_name.as_deref() {
            if !old_name.eq_ignore_ascii_case(&name) {
                self.tabs[i]
                    .scene
                    .session.document
                    .rename_layer_state(old_name, &name);
            }
        }
        self.tabs[i]
            .scene
            .session.document
            .capture_layer_state(&name, self.layer_manager.layer_state.description_buf.trim());
        self.tabs[i].dirty = true;
        self.layer_manager.layer_state.selected = Some(name.clone());
        self.layer_manager.layer_state.name_buf = name.clone();
        self.command_line.push_output(
            crate::tf!("LAYERSTATE: saved \"{name}\" in the drawing.").as_ref(),
        );
        Task::none()
    }

    fn on_layer_state_manager_restore(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(name) = self.layer_manager.layer_state.selected.clone() else {
            return Task::none();
        };
        let layer_names: Vec<String> = self.tabs[i]
            .scene
            .session.document
            .layers
            .iter()
            .map(|layer| layer.name.clone())
            .collect();
        self.push_undo_snapshot(i, "LAYERSTATE RESTORE");
        let restored = self.restore_layer_state_here(i, &name);
        let active = self.tabs[i]
            .scene
            .session.document
            .header
            .current_layer_name
            .clone();
        self.tabs[i].active_layer = active;
        self.tabs[i]
            .scene
            .invalidate_layer_dependencies(&layer_names);
        self.tabs[i].dirty = true;
        self.refresh_layer_panel();
        self.command_line.push_output(
            crate::tf!("LAYERSTATE: restored \"{name}\" ({restored} layer(s)).").as_ref(),
        );
        Task::none()
    }

    fn on_layer_state_manager_delete(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(name) = self.layer_manager.layer_state.selected.clone() else {
            return Task::none();
        };
        self.push_undo_snapshot(i, "LAYERSTATE DELETE");
        if self.tabs[i].scene.session.document.delete_layer_state(&name) {
            self.tabs[i].dirty = true;
            let mut names: Vec<String> = self.tabs[i]
                .scene
                .session.document
                .layer_states()
                .into_iter()
                .map(|state| state.name)
                .collect();
            names.sort_by_key(|name| name.to_lowercase());
            self.load_layer_state_editor(names.into_iter().next());
            self.command_line
                .push_output(crate::tf!("LAYERSTATE: deleted \"{name}\".").as_ref());
        }
        Task::none()
    }

    fn on_layer_state_manager_edit(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(name) = self.layer_manager.layer_state.selected.clone() else {
            return Task::none();
        };
        let Some(state) = self.tabs[i].scene.session.document.layer_state(&name) else {
            self.command_line
                .push_error(crate::tf!("Layer state \"{name}\" was not found.").as_ref());
            return Task::none();
        };
        self.layer_manager.layer_state.edit_draft = Some(state);
        self.layer_manager.layer_state.edit_filter.clear();
        self.layer_manager.layer_state.edit_color_open = None;
        self.active_modal = Some(super::super::ModalKind::LayerStateEditor);
        Task::none()
    }

    fn on_layer_state_editor_save(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let Some(draft) = self.layer_manager.layer_state.edit_draft.as_ref() else {
            return Task::none();
        };
        let name = draft.name.trim().to_string();
        if name.is_empty() {
            self.command_line
                .push_error(crate::t!("Layer state name cannot be empty.").as_ref());
            return Task::none();
        }
        let old_name = self.layer_manager.layer_state.selected.clone();
        let duplicate =
            self.tabs[i]
                .scene
                .session.document
                .layer_states()
                .into_iter()
                .any(|state| {
                    state.name.eq_ignore_ascii_case(&name)
                        && old_name
                            .as_deref()
                            .is_none_or(|old| !state.name.eq_ignore_ascii_case(old))
                });
        if duplicate {
            self.command_line
                .push_error(crate::tf!("Layer state \"{name}\" already exists.").as_ref());
            return Task::none();
        }
        let Some(state) = self.layer_manager.layer_state.edit_draft.take() else {
            return Task::none();
        };
        let mut state = state;
        state.name.clone_from(&name);
        state.description = state.description.trim().to_string();
        let description = state.description.clone();
        let linetypes: Vec<String> = state
            .layers
            .iter()
            .map(|layer| layer.line_type.clone())
            .collect();
        self.push_undo_snapshot(i, "LAYERSTATE EDIT");
        for lt in &linetypes {
            let _ = self.ensure_tab_catalog_linetype(i, lt);
        }
        if let Some(old_name) = old_name.as_deref() {
            if !old_name.eq_ignore_ascii_case(&name) {
                self.tabs[i]
                    .scene
                    .session.document
                    .rename_layer_state(old_name, &name);
            }
        }
        self.tabs[i].scene.session.document.store_layer_state(state);
        self.tabs[i].dirty = true;
        self.layer_manager.layer_state.selected = Some(name.clone());
        self.layer_manager.layer_state.name_buf = name.clone();
        self.layer_manager.layer_state.description_buf = description;
        self.layer_manager.layer_state.edit_filter.clear();
        self.layer_manager.layer_state.edit_color_open = None;
        self.active_modal = Some(super::super::ModalKind::LayerStateManager);
        self.command_line
            .push_output(crate::tf!("LAYERSTATE: updated \"{name}\".").as_ref());
        Task::none()
    }
}

// ── layer_translator ──
// How the application handles `LayerTranslatorMsg`, the messages of `crate::ui::window::layer_translator`.

impl OpenCADStudio {
    pub(super) fn update_layer_translator(&mut self, msg: LayerTranslatorMsg) -> Task<Message> {
        match msg {
            // ── Layer Translator (#624) ──────────────────────────────────
            LayerTranslatorMsg::Load => Self::on_layer_translator_load(),
            #[cfg(target_arch = "wasm32")]
            LayerTranslatorMsg::LoadedWeb(loaded) => self.on_layer_translator_loaded_web(loaded),
            LayerTranslatorMsg::Loaded(path) => {
                use crate::app::commands::layer_file_reads::{LayerFileJob, LayerFiles};
                let files = LayerFiles {
                    standards: Some(path),
                    ..LayerFiles::default()
                };
                self.read_layer_files(self.active_tab, LayerFileJob::WindowStandards, files)
            }
            LayerTranslatorMsg::SelectFrom(name) => {
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    state.selected_from = Some(name);
                }
                Task::none()
            }
            LayerTranslatorMsg::SelectTo(name) => {
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    state.selected_to = Some(name);
                }
                Task::none()
            }
            LayerTranslatorMsg::Map => self.on_layer_translator_map(),
            LayerTranslatorMsg::MapSame => self.on_layer_translator_map_same(),
            LayerTranslatorMsg::Unmap(from) => {
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    state.mappings.retain(|m| m.from != from);
                }
                Task::none()
            }
            LayerTranslatorMsg::ForceByLayer(value) => {
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    state.force_bylayer = value;
                }
                Task::none()
            }
            LayerTranslatorMsg::WriteLog(value) => {
                if let Some(state) = self.layer_manager.layer_translator.as_mut() {
                    state.write_log = value;
                }
                Task::none()
            }
            LayerTranslatorMsg::SaveMappings => Task::perform(
                crate::io::pick_layer_mapping_path(true),
                |path| match path {
                    Some(path) => Message::LayerTranslator(LayerTranslatorMsg::MappingsPath(path, true)),
                    None => Message::Noop,
                },
            ),
            LayerTranslatorMsg::LoadMappings => Task::perform(
                crate::io::pick_layer_mapping_path(false),
                |path| match path {
                    Some(path) => Message::LayerTranslator(LayerTranslatorMsg::MappingsPath(path, false)),
                    None => Message::Noop,
                },
            ),
            LayerTranslatorMsg::MappingsPath(path, save) => {
                self.layer_translator_mappings_file(&path, save)
            }
            LayerTranslatorMsg::Translate => self.on_layer_translator_translate(),
        }
    }

    /// Pick the drawing whose layers become the translation targets.
    fn on_layer_translator_load() -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            Task::perform(crate::io::pick_layer_standard_path(), |path| match path {
                Some(path) => Message::LayerTranslator(LayerTranslatorMsg::Loaded(path)),
                None => Message::Noop,
            })
        }
        // Web: read the picked file's bytes and parse them on the
        // worker right away — a name-only path has nothing behind it
        // for `load_targets` to read later.
        #[cfg(target_arch = "wasm32")]
        {
            Task::perform(
                async {
                    crate::io::pick_and_parse_web(
                        crate::t!("Load layer standard").as_ref(),
                        crate::t!("Drawings and standards").as_ref(),
                        &["dwg", "dws", "dwt", "dxf", "DWG", "DWS", "DWT", "DXF"],
                    )
                    .await
                    .and_then(|picked| {
                        picked.map_or(Ok(None), |(name, document)| {
                            crate::modules::draw::layers::laytrans::targets_from_document(
                                &document,
                            )
                            .map(|targets| Some((name, targets)))
                        })
                    })
                },
                |loaded| Message::LayerTranslator(LayerTranslatorMsg::LoadedWeb(loaded)),
            )
        }
    }

    /// Web: a standards drawing picked and parsed in the browser, with the
    /// target layers already extracted — a name-only path has nothing behind
    /// it for `load_targets` to read. `Ok(None)` = cancelled.
    #[cfg(target_arch = "wasm32")]
    fn on_layer_translator_loaded_web(
        &mut self,
        loaded: Result< Option<( String, Vec<crate::modules::draw::layers::laytrans::TargetLayer>, )>, String, >,
    ) -> Task<Message> {
        match loaded {
            Ok(Some((source_file, targets))) => {
                let state = self.layer_manager.layer_translator.get_or_insert_with(Default::default);
                state.source_file = source_file;
                state.targets = targets;
                // A target set that no longer contains a mapped name
                // would translate onto nothing.
                let names: Vec<String> =
                    state.targets.iter().map(|t| t.name.clone()).collect();
                state
                    .mappings
                    .retain(|m| names.iter().any(|n| n.eq_ignore_ascii_case(&m.to)));
                state.selected_to = None;
            }
            Err(why) => self
                .command_line
                .push_error(crate::tf!("LAYTRANS: {why}.").as_ref()),
            Ok(None) => {}
        }
        Task::none()
    }

    /// Pair the two selected layers.
    fn on_layer_translator_map(&mut self) -> Task<Message> {
        use crate::modules::draw::layers::laytrans::Mapping;
        if let Some(state) = self.layer_manager.layer_translator.as_mut() {
            if let (Some(from), Some(to)) =
                (state.selected_from.take(), state.selected_to.clone())
            {
                state
                    .mappings
                    .retain(|m| !m.from.eq_ignore_ascii_case(&from));
                state.mappings.push(Mapping { from, to });
            }
        }
        Task::none()
    }

    /// Pair every layer the two drawings name alike.
    fn on_layer_translator_map_same(&mut self) -> Task<Message> {
        use crate::modules::draw::layers::laytrans;
        let i = self.active_tab;
        let current = self.tabs[i].active_layer.clone();
        let sources = laytrans::source_layers(&self.tabs[i].scene, &current);
        if let Some(state) = self.layer_manager.layer_translator.as_mut() {
            for mapping in laytrans::map_same(&sources, &state.targets) {
                if !state
                    .mappings
                    .iter()
                    .any(|m| m.from.eq_ignore_ascii_case(&mapping.from))
                {
                    state.mappings.push(mapping);
                }
            }
        }
        Task::none()
    }

    /// Apply every mapping.
    fn on_layer_translator_translate(&mut self) -> Task<Message> {
        use crate::modules::draw::layers::laytrans;
        let Some(state) = self.layer_manager.layer_translator.take() else {
            return Task::none();
        };
        self.active_modal = None;
        let i = self.active_tab;
        let current = self.tabs[i].active_layer.clone();
        self.push_undo_snapshot(i, "LAYTRANS");
        let report = laytrans::translate(
            &mut self.tabs[i].scene,
            &state.mappings,
            &state.targets,
            &current,
            laytrans::Options {
                force_bylayer: state.force_bylayer,
            },
        );
        let write_log = state.write_log;
        let task = self.finish_layer_translation(i, report);
        if write_log {
            self.write_layer_translation_log(i);
        }
        task
    }
}
