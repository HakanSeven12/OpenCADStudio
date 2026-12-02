//! How the application handles `PanelsMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::PanelsMsg;

impl OpenCADStudio {
    pub(super) fn update_panels(&mut self, msg: PanelsMsg) -> Task<Message> {
        match msg {
            PanelsMsg::ToggleRenderModeMenu(mode) => {
                self.render_menu.render_mode_menu_open = !self.render_menu.render_mode_menu_open;
                self.render_menu.render_mode_preview = self.render_menu.render_mode_menu_open.then_some(mode);
                Task::none()
            }
            PanelsMsg::ToggleLayers => {
                if self.panels_shown.show_layers {
                    // In a window of its own it may be behind the main one,
                    // the only place this can be pressed from: bring it up.
                    if let Some(raise) = self.raise_pallet_window(crate::ui::dock::PanelId::Layers)
                    {
                        return raise;
                    }
                    return self.on_dock(crate::ui::dock::DockMsg::Close(
                        crate::ui::dock::PanelId::Layers,
                    ));
                }
                self.open_layers_pallet();
                Task::none()
            }
            PanelsMsg::ToggleXrefManager => {
                if !self.panels_shown.show_external_references {
                    self.float_on_first_open(crate::ui::dock::PanelId::ExternalReferences);
                }
                self.panels_shown.show_external_references ^= true;
                if self.panels_shown.show_external_references {
                    self.dock_open_at_default(crate::ui::dock::PanelId::ExternalReferences);
                    self.refresh_xref_manager();
                }
                Task::none()
            }
            PanelsMsg::ToggleViewCube => {
                self.prefs.show_viewcube ^= true;
                self.ribbon.set_viewcube(self.prefs.show_viewcube);
                Task::none()
            }
            PanelsMsg::ToggleProperties => {
                let id = crate::ui::dock::PanelId::Properties;
                // Open but tucked away (an auto-hiding edge, another group
                // shown): the shortcut brings it into view (#2251).
                if self.dock_panel_visible(id) && !self.dock_panel_on_screen(id) {
                    self.dock_reveal(id);
                    return Task::none();
                }
                let open = !self.dock_panel_visible(id);
                // Hiding the panel takes its lists with it; a flag left behind
                // would keep the keyboard guard swallowing keys.
                self.tabs[self.active_tab].properties.open_block_picker = None;
                self.tabs[self.active_tab].properties.open_choice = None;
                if self.clean_screen_saved.clean_screen {
                    // Shown over clean screen without changing the panel's
                    // normal state.
                    self.clean_screen_saved.clean_screen_properties = open;
                    if !open {
                        return Task::none();
                    }
                }
                self.dock_set_open(id, open)
            }
            PanelsMsg::ToggleGraphicAttributes => {
                let id = crate::ui::dock::PanelId::GraphicAttributes;
                let open = !self.panels_shown.show_graphic_attributes;
                if open {
                    self.dock_ui.dock.dock_below_properties(id);
                }
                self.dock_set_open(id, open)
            }
            PanelsMsg::ToggleFileTabs => {
                self.panels_shown.show_file_tabs ^= true;
                self.ribbon.set_file_tabs(self.panels_shown.show_file_tabs);
                self.save_config();
                Task::none()
            }
            PanelsMsg::ToggleLayoutTabs => {
                self.panels_shown.show_layout_tabs ^= true;
                self.ribbon.set_layout_tabs(self.panels_shown.show_layout_tabs);
                self.save_config();
                Task::none()
            }
            PanelsMsg::ToggleCleanScreen => {
                self.clean_screen_saved.clean_screen ^= true;
                self.clean_screen_saved.clean_screen_properties = false;
                self.clean_screen_saved.clean_screen_parameters_manager = false;
                self.clean_screen_saved.clean_screen_authoring_palettes = false;
                self.clean_screen_saved.clean_screen_tool_palettes = false;
                if self.clean_screen_saved.clean_screen {
                    // The panel goes with the chrome; its list cannot stay open.
                    self.tabs[self.active_tab].properties.open_block_picker = None;
                    self.tabs[self.active_tab].properties.open_choice = None;
                }
                Task::none()
            }
            // ── Ribbon dropdowns ──────────────────────────────────────────
            PanelsMsg::ToggleRibbonDropdown(id) => {
                let mut task = Task::none();
                // The minimize button's menu works without a drawing.
                if self.tabs[self.active_tab].is_start
                    && !crate::ui::ribbon::works_without_drawing(&id)
                {
                    self.ribbon.close_dropdown();
                } else {
                    if id == crate::modules::insert::insert_block::GALLERY_ID
                        && self.ribbon.open_dropdown.as_deref() != Some(id.as_str())
                    {
                        if self.block_palette_stale() {
                            self.refresh_block_palette();
                        }
                        // Its previews in view are worked out after this
                        // message, like the palette's.
                        task = self.block_dialogs.block_palette.open_gallery();
                    }
                    // The per-viewport freeze column follows the active viewport.
                    if crate::ui::ribbon::qat_list_source(&id).unwrap_or(&id)
                        == crate::ui::ribbon::widgets::LAYER_COMBO_ID
                    {
                        self.refresh_layer_panel();
                        // Refreshing the table restores creation defaults;
                        // the combo must still show the selected object's layer.
                        self.sync_ribbon_from_selection();
                        if self.ribbon.open_dropdown.as_deref() != Some(id.as_str()) {
                            self.ribbon.layer_filter.clear();
                        }
                    }
                    self.ribbon.toggle_dropdown(&id);
                    // Typing goes straight to the layer list's search box.
                    if self.ribbon.open_dropdown.as_deref().is_some_and(|open| {
                        crate::ui::ribbon::qat_list_source(open).unwrap_or(open)
                            == crate::ui::ribbon::widgets::LAYER_COMBO_ID
                    }) {
                        task = task.chain(iced::widget::operation::focus(iced::widget::Id::new(
                            crate::ui::ribbon::widgets::LAYER_SEARCH_ID,
                        )));
                    }
                }
                task
            }
            PanelsMsg::ToggleRibbonPanel(id) => {
                if self.tabs[self.active_tab].is_start {
                    self.ribbon.close_dropdown();
                } else {
                    self.ribbon.toggle_collapsed_panel(&id);
                }
                Task::none()
            }
            PanelsMsg::CloseRibbonDropdown => {
                self.ribbon.close_dropdown();
                Task::none()
            }
            PanelsMsg::ShowViewCubeChanged(show) => {
                self.prefs.show_viewcube = show;
                self.ribbon.set_viewcube(show);
                self.persist_settings_if_changed();
                Task::none()
            }
            PanelsMsg::ShowUcsIconChanged(show) => {
                self.prefs.show_ucs_icon = show;
                self.ribbon.set_ucs_icon(show);
                let i = self.active_tab;
                self.tabs[i]
                    .scene
                    .session.set_active_vport_ucs_icon(show, self.prefs.ucs_icon_at_origin);
                self.persist_settings_if_changed();
                Task::none()
            }


            // ISOLINES is baked into solid meshes, so rebuild once on release.
            PanelsMsg::ShowHistChanged(mode) => {
                self.set_drawing_var(|header| header.show_solid_history = mode.clamp(0, 2));
                let i = self.active_tab;
                if let Some(tab) = self.tabs.get_mut(i) {
                    tab.scene.bump_geometry();
                }
                Task::none()
            }
        }
    }
}
