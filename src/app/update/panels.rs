//! How the application handles the panels: palettes shown, keyboard shortcuts, the status bar, the command history, tabs, drawing tabs, layouts and the Layout Manager, the ribbon and its key tips.

use super::*;
use crate::app::{Message, OpenCADStudio};
use crate::ui::command_line::{CommandHistoryMsg, HistoryObject};
use crate::ui::messages::DocTabMsg;
use crate::ui::messages::LayoutMsg;
use crate::ui::messages::PanelsMsg;
use crate::ui::messages::ShortcutsPanelMsg;
use crate::ui::messages::StatusBarMsg;
use crate::ui::messages::TabMsg;
use crate::ui::properties::PropMsg;
use crate::ui::ribbon::RibbonMsg;
use crate::ui::ribbon::{KeyTipInput, KeyTipStep};
use crate::ui::window::layer_state_manager::LayerStateMsg;
use crate::ui::window::layout_manager::LayoutManagerMsg;
use iced::Task;

// ── panels ──
// How the application handles `PanelsMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_panels(&mut self, msg: PanelsMsg) -> Task<Message> {
        match msg {
            PanelsMsg::ToggleRenderModeMenu(mode) => {
                self.render_menu.render_mode_menu_open = !self.render_menu.render_mode_menu_open;
                self.render_menu.render_mode_preview =
                    self.render_menu.render_mode_menu_open.then_some(mode);
                Task::none()
            }
            PanelsMsg::ToggleLayers => {
                let id = crate::ui::dock::PanelId::Layers;
                if self.dock_panel_visible(id) && self.dock_panel_on_screen(id) {
                    return self.on_dock(crate::ui::dock::DockMsg::Close(id));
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
            PanelsMsg::ToggleProperties => self.on_panels_toggle_properties(),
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
                self.ribbon
                    .set_layout_tabs(self.panels_shown.show_layout_tabs);
                self.save_config();
                Task::none()
            }
            PanelsMsg::ToggleLayoutTabsOneRow => {
                self.panels_shown.layout_tabs_one_row ^= true;
                self.save_config();
                Task::none()
            }
            PanelsMsg::ToggleTableCellPanel => {
                self.panels_shown.show_table_cell_panel ^= true;
                self.ribbon
                    .set_table_cell_panel(self.panels_shown.show_table_cell_panel);
                self.save_config();
                Task::none()
            }
            PanelsMsg::ToggleHatchPanel => self.on_panels_toggle_hatch_panel(),
            PanelsMsg::ToggleCleanScreen => self.on_panels_toggle_clean_screen(),
            // ── Ribbon dropdowns ──────────────────────────────────────────
            PanelsMsg::ToggleRibbonDropdown(id) => self.on_panels_toggle_ribbon_dropdown(id),
            PanelsMsg::ToggleRibbonPanel(id) => {
                if self.tabs[self.active_tab].is_start {
                    self.ribbon.close_dropdown();
                } else {
                    self.ribbon.toggle_collapsed_panel(&id);
                }
                Task::none()
            }
            PanelsMsg::CloseRibbonDropdown => {
                self.ribbon.close_inner_dropdown();
                Task::none()
            }
            PanelsMsg::ShowViewCubeChanged(show) => {
                self.prefs.show_viewcube = show;
                self.ribbon.set_viewcube(show);
                self.persist_settings_if_changed();
                Task::none()
            }
            PanelsMsg::ViewCubeFollowsUcs(on) => {
                self.set_viewcube_follows_ucs(on);
                self.persist_settings_if_changed();
                Task::none()
            }
            PanelsMsg::ShowUcsIconChanged(show) => {
                self.prefs.show_ucs_icon = show;
                self.ribbon.set_ucs_icon(show);
                let i = self.active_tab;
                self.tabs[i]
                    .scene
                    .session
                    .set_active_vport_ucs_icon(show, self.prefs.ucs_icon_at_origin);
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

    /// Toggle the Properties panel visibility (PROPERTIES).
    fn on_panels_toggle_properties(&mut self) -> Task<Message> {
        let id = crate::ui::dock::PanelId::Properties;
        // Open but tucked away (an auto-hiding edge, another group
        // shown): the shortcut brings it into view (#2251).
        if self.dock_panel_visible(id) && !self.dock_panel_on_screen(id) {
            self.dock_reveal(id);
            return Task::none();
        }
        // Shown in an edge: tuck it away into its icon, which stays
        // in the strip, as a press on Layers, Blocks or External
        // References leaves theirs (#5530). The next press brings it
        // back through the reveal above.
        if self.dock_panel_visible(id) && !self.clean_screen_saved.clean_screen {
            if let Some((side, _)) = self.dock_ui.dock.location(id) {
                self.tabs[self.active_tab].properties.open_block_picker = None;
                self.tabs[self.active_tab].properties.open_choice = None;
                self.dock_unpeek(id);
                if !self.dock_ui.dock.edge_auto_hide(side)
                    && self.dock_ui.dock.set_folded(side, true)
                {
                    self.save_config();
                }
                return Task::none();
            }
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

    /// Toggle the floating Hatch panel (HPDLGMODE).
    fn on_panels_toggle_hatch_panel(&mut self) -> Task<Message> {
        let shown = self.hatch_panel_visible();
        self.theme.model_space.hatch_dialog_mode = match shown {
            false => 1,
            // Hidden beside the tab, and still there without it.
            true if self.hatch_tab_in_view() => 2,
            true => 0,
        };
        self.hatch_ui.hatch_panel_shown = false;
        self.hatch_ui.hatch_drafts.pattern_picker = None;
        self.save_config();
        Task::none()
    }

    /// Toggle clean-screen mode (hide ribbon + side panels).
    fn on_panels_toggle_clean_screen(&mut self) -> Task<Message> {
        self.clean_screen_saved.clean_screen ^= true;
        self.clean_screen_saved.clean_screen_properties = false;
        self.clean_screen_saved.clean_screen_layers = false;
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

    /// Toggle a ribbon dropdown open/closed.
    fn on_panels_toggle_ribbon_dropdown(&mut self, id: String) -> Task<Message> {
        let mut task = Task::none();
        // The minimize button's menu works without a drawing.
        if self.tabs[self.active_tab].is_start
            && !crate::ui::ribbon::works_without_drawing(&id)
        {
            self.ribbon.close_dropdown();
        } else {
            // By its own id, or on a panel drawn from the CUI.
            if self.ribbon.list_name_in_cui(&id)
                == crate::modules::insert::insert_block::GALLERY_ID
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
                && self.ribbon.open_dropdown.as_deref() != Some(id.as_str())
            {
                self.prepare_layer_dropdown();
                // The displayed layer follows the selection even when CLAYER differs.
                self.sync_ribbon_from_selection();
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
}

// ── shortcuts_panel ──
// How the application handles `ShortcutsPanelMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_shortcuts_panel(&mut self, msg: ShortcutsPanelMsg) -> Task<Message> {
        match msg {
            ShortcutsPanelMsg::ShortcutsFileRead(path, rows) => {
                self.finish_shortcuts_import(&path, rows);
                Task::none()
            }
            // ── Keyboard Shortcuts Panel ──────────────────────────────────────
            // The keys are a page of Customize User Interface now (Options'
            // button and the shortcut command lead there).
            ShortcutsPanelMsg::Open => {
                self.open_cui_keys_page();
                Task::none()
            }
        }
    }
}

// ── status_bar ──
// How the application handles `StatusBarMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_status_bar(&mut self, msg: StatusBarMsg) -> Task<Message> {
        match msg {
            // ── Snap / mode toggles ───────────────────────────────────────
            StatusBarMsg::ToggleSnapEnabled => self.on_status_bar_toggle_snap_enabled(),
            StatusBarMsg::ToggleSnap3dEnabled => self.on_status_bar_toggle_snap3d_enabled(),
            StatusBarMsg::ToggleGridSnap => self.on_status_bar_toggle_grid_snap(),
            StatusBarMsg::ToggleIsometricDrafting => {
                self.prefs.isometric_drafting = !self.prefs.isometric_drafting;
                self.sync_iso_axes();
                self.persist_settings_if_changed();
                Task::none()
            }
            StatusBarMsg::SetIsoPlane(plane) => self.on_status_bar_set_iso_plane(plane),
            StatusBarMsg::CycleIsoPlane => self.on_status_bar_cycle_iso_plane(),
            StatusBarMsg::ToggleGrid => self.on_status_bar_toggle_grid(),
            StatusBarMsg::ToggleOrtho => self.on_status_bar_toggle_ortho(),
            StatusBarMsg::ToggleLineweightDisplay => self.on_status_bar_toggle_lineweight_display(),
            StatusBarMsg::CycleCoordsMode => self.on_status_bar_cycle_coords_mode(),
            StatusBarMsg::TogglePolar => self.on_status_bar_toggle_polar(),
            StatusBarMsg::ToggleDynInput => self.on_status_bar_toggle_dyn_input(),
            StatusBarMsg::ToggleOTrack => self.on_status_bar_toggle_o_track(),
            StatusBarMsg::SetPolarAngle(deg) => self.on_status_bar_set_polar_angle(deg),
            StatusBarMsg::TogglePolarPopup => {
                // MenuBar owns its open state. Reset only the transient field
                // whenever the caret starts a fresh interaction.
                self.status_ui.polar_custom_input.clear();
                Task::none()
            }
            StatusBarMsg::ClosePolarPopup => {
                self.status_ui.polar_popup_open = false;
                Task::none()
            }
            StatusBarMsg::SetAnnotationScale(scale) => self.on_status_bar_set_annotation_scale(scale),
            StatusBarMsg::SetViewportScale(scale) => self.on_status_bar_set_viewport_scale(scale),
            StatusBarMsg::ViewportScaleInput(text) => {
                self.status_ui.viewport_scale_input = text;
                Task::none()
            }
            StatusBarMsg::SubmitViewportScale => self.on_status_bar_submit_viewport_scale(),
            StatusBarMsg::ToggleAnnotationVisibility => self.on_status_bar_toggle_annotation_visibility(),
            StatusBarMsg::ToggleAnnotationAutoAdd => self.on_status_bar_toggle_annotation_auto_add(),
            StatusBarMsg::ToggleViewportLock => self.on_status_bar_toggle_viewport_lock(),
            StatusBarMsg::ToggleScalePopup => {
                self.scale_list.scale_popup_open ^= true;
                Task::none()
            }
            StatusBarMsg::CloseScalePopup => {
                self.scale_list.scale_popup_open = false;
                Task::none()
            }
            StatusBarMsg::ToggleLayoutList => self.on_status_bar_toggle_layout_list(),
            StatusBarMsg::CloseLayoutList => {
                self.layout_ui.layout_list_open = false;
                Task::none()
            }
            StatusBarMsg::ToggleStatusBarMenu => {
                self.status_ui.statusbar_menu_open ^= true;
                Task::none()
            }
            StatusBarMsg::CloseStatusBarMenu => {
                self.status_ui.statusbar_menu_open = false;
                Task::none()
            }
            StatusBarMsg::ToggleWorkspaceLabel => {
                let config = &mut self.status_ui.statusbar_config;
                config.workspace_label = !config.workspace_label;
                self.save_config();
                Task::none()
            }
            StatusBarMsg::ToggleStatusPill(pill) => {
                // Keep the menu open so several pills can be toggled in a row.
                self.status_ui.statusbar_config.toggle(pill);
                self.save_config();
                Task::none()
            }
            StatusBarMsg::ToggleTransparencyDisplay => self.on_status_bar_toggle_transparency_display(),
            StatusBarMsg::ToggleQuickProperties => self.on_status_bar_toggle_quick_properties(),
            StatusBarMsg::ToggleRolloverTips => {
                self.prefs.rollover_tips ^= true;
                self.persist_settings_if_changed();
                Task::none()
            }
            StatusBarMsg::ToggleSelectionCycling => {
                self.toggle_selection_cycling(self.selection_ui.selection_cycling <= 0);
                self.persist_settings_if_changed();
                Task::none()
            }
            // Options › Selection › Allow Press and Drag for Lasso (#5061).
            StatusBarMsg::ToggleLasso => {
                self.prefs.pick_auto ^= 4;
                self.persist_settings_if_changed();
                Task::none()
            }
            StatusBarMsg::ToggleSelectionFilterPopup => {
                self.selection_ui.selection_filter_popup_open ^= true;
                Task::none()
            }
            StatusBarMsg::CloseSelectionFilterPopup => {
                self.selection_ui.selection_filter_popup_open = false;
                Task::none()
            }
            StatusBarMsg::ToggleSubObjectPicks(bit) => {
                self.prefs.selection_modes ^= bit;
                self.persist_settings_if_changed();
                Task::none()
            }
            StatusBarMsg::ToggleSelectionFilterType(name) => self.on_status_bar_toggle_selection_filter_type(name),
            StatusBarMsg::ToggleUnitsPopup => {
                self.status_ui.units_popup_open ^= true;
                Task::none()
            }
            StatusBarMsg::CloseUnitsPopup => {
                self.status_ui.units_popup_open = false;
                Task::none()
            }
            StatusBarMsg::SetLinearFormat(code) => self.on_status_bar_set_linear_format(code),
            StatusBarMsg::SetDrawingUnits(code) => self.on_status_bar_set_drawing_units(code),
            StatusBarMsg::ToggleIsolatePopup => {
                self.status_ui.isolate_popup_open ^= true;
                Task::none()
            }
            StatusBarMsg::CloseIsolatePopup => {
                self.status_ui.isolate_popup_open = false;
                Task::none()
            }
            StatusBarMsg::ToggleSnap(t) => {
                self.snapper.toggle(t);
                self.persist_settings_if_changed();
                Task::none()
            }
            StatusBarMsg::ToggleSnapPopup => self.on_status_bar_toggle_snap_popup(),
            StatusBarMsg::CloseSnapPopup => self.on_status_bar_close_snap_popup(),
            StatusBarMsg::ToggleDynamicUcs => self.on_status_bar_toggle_dynamic_ucs(),
        }
    }

    /// Toggle the global snap on/off (OSNAP button body click).
    fn on_status_bar_toggle_snap_enabled(&mut self) -> Task<Message> {
        self.snapper.toggle_global();
        self.sync_vport_display(self.active_tab);
        let osnap_on = self.snapper.snap_enabled;
        self.show_toggle_in_drafting_settings(|state| state.osnap_on = osnap_on);
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Toggle 3D object snap on/off — F4.
    fn on_status_bar_toggle_snap3d_enabled(&mut self) -> Task<Message> {
        self.snapper.toggle_snap3d();
        self.sync_vport_display(self.active_tab);
        let osnap3d_on = self.snapper.snap3d();
        self.show_toggle_in_drafting_settings(|state| state.osnap3d_on = osnap3d_on);
        Task::none()
    }

    /// Toggle grid-snap on/off — F9 / SNAP status-bar button.
    fn on_status_bar_toggle_grid_snap(&mut self) -> Task<Message> {
        self.snapper.toggle_grid_snap();
        self.sync_vport_display(self.active_tab);
        let snap_on = self.snapper.grid_snap();
        self.show_toggle_in_drafting_settings(|state| state.snap_on = snap_on);
        Task::none()
    }

    /// Select one isometric drafting axis pair.
    fn on_status_bar_set_iso_plane(&mut self, plane: crate::ui::prefs::IsoPlane) -> Task<Message> {
        self.prefs.isometric_drafting = true;
        self.prefs.iso_plane = plane;
        self.sync_iso_axes();
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Toggle grid display in the viewport — F7 / GRID status-bar button.
    fn on_status_bar_toggle_grid(&mut self) -> Task<Message> {
        self.panels_shown.show_grid ^= true;
        self.sync_vport_display(self.active_tab);
        let grid_on = self.panels_shown.show_grid;
        self.show_toggle_in_drafting_settings(|state| state.grid_on = grid_on);
        Task::none()
    }

    /// Toggle LWDISPLAY header flag — LWT status-bar button.
    fn on_status_bar_toggle_lineweight_display(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if i < self.tabs.len() {
            let h = &mut self.tabs[i].scene.session.document.header;
            h.lineweight_display = !h.lineweight_display;
            // No retessellate — the wire shader reads the flag from uniforms.
            self.tabs[i].dirty = true;
        }
        Task::none()
    }

    fn on_status_bar_toggle_annotation_visibility(&mut self) -> Task<Message> {
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            let value = !tab.scene.annotation_all_visible();
            tab.scene.set_annotation_all_visible(value);
            tab.dirty = true;
        }
        Task::none()
    }

    fn on_status_bar_toggle_annotation_auto_add(&mut self) -> Task<Message> {
        self.anno_scale.annotation_auto_scale = match self.anno_scale.annotation_auto_scale
        {
            0 => 4,
            value => -value,
        };
        Task::none()
    }

    /// Toggle the leftmost hamburger's Model/layout list dropdown.
    fn on_status_bar_toggle_layout_list(&mut self) -> Task<Message> {
        if self.tabs[self.active_tab].is_start {
            self.layout_ui.layout_list_open = false;
            return Task::none();
        }
        self.layout_ui.layout_list_open ^= true;
        Task::none()
    }

    /// Toggle whether entity transparency is shown on screen.
    fn on_status_bar_toggle_transparency_display(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if i < self.tabs.len() {
            // No retessellate — the wire shader reads the flag from uniforms.
            self.tabs[i].scene.display_settings.transparency_display ^= true;
        }
        Task::none()
    }

    /// Include/exclude an entity type from interactive selection.
    fn on_status_bar_toggle_selection_filter_type(&mut self, name: String) -> Task<Message> {
        let f = &mut self.tabs[self.active_tab]
            .scene
            .session
            .selection_set
            .selection_filter;
        if !f.remove(&name) {
            f.insert(name);
        }
        Task::none()
    }

    /// Close the OSNAP popup (click-catcher outside the panel).
    fn on_status_bar_close_snap_popup(&mut self) -> Task<Message> {
        self.snap_ui.snap_popup_open = false;
        if self.active_modal == Some(super::super::ModalKind::DraftingSettings) {
            self.close_active_modal();
        }
        Task::none()
    }

    /// Advance Left → Top → Right, enabling isometric drafting if necessary.
    fn on_status_bar_cycle_iso_plane(&mut self) -> Task<Message> {
        if self.prefs.isometric_drafting {
            self.prefs.iso_plane = self.prefs.iso_plane.next();
        } else {
            self.prefs.isometric_drafting = true;
        }
        self.command_line.push_output(
            crate::tf!("Isometric plane: {}.", self.prefs.iso_plane.label()).as_ref(),
        );
        self.sync_iso_axes();
        self.persist_settings_if_changed();
        Task::none()
    }

    /// Toggle orthogonal drawing constraint — F8 / ORTHO status-bar button.
    fn on_status_bar_toggle_ortho(&mut self) -> Task<Message> {
        if self.mtext_suspends_ortho() {
            return Task::none();
        }
        self.drafting_settings.ortho_mode ^= true;
        if self.drafting_settings.ortho_mode {
            self.prefs.polar = false;
        }
        // If the user manually toggles ortho during a command that
        // suppressed it (e.g. RECTANG), the toggle is permanent —
        // don't restore the pre-command state when the command ends.
        self.drafting_settings.rect_suppressed_ortho = false;
        let ortho_on = self.drafting_settings.ortho_mode;
        self.show_toggle_in_drafting_settings(|state| {
            state.ortho_on = ortho_on;
            // Only Ortho on clears Polar: Ortho off keeps a tick not
            // applied yet.
            if ortho_on {
                state.polar_on = false;
            }
        });
        Task::none()
    }

    /// Cycle the coordinate readout mode ($COORDS): static → live → polar.
    fn on_status_bar_cycle_coords_mode(&mut self) -> Task<Message> {
        // $COORDS 0 (static) → 1 (live absolute) → 2 (polar) → 0.
        let i = self.active_tab;
        if i < self.tabs.len() {
            let mode = {
                let h = &mut self.tabs[i].scene.session.document.header;
                h.coords_mode = (h.coords_mode + 1).rem_euclid(3);
                h.coords_mode
            };
            self.tabs[i].dirty = true;
            let label = match mode {
                0 => "static",
                2 => "polar",
                _ => "live",
            };
            self.command_line
                .push_output(crate::tf!("COORDS = {mode} ({label})").as_ref());
        }
        Task::none()
    }

    /// Toggle polar-angle constraint — F10 / POLAR status-bar button.
    fn on_status_bar_toggle_polar(&mut self) -> Task<Message> {
        self.prefs.polar ^= true;
        if self.prefs.polar {
            self.drafting_settings.ortho_mode = false;
        }
        let polar_on = self.prefs.polar;
        self.show_toggle_in_drafting_settings(|state| {
            state.polar_on = polar_on;
            if polar_on {
                state.ortho_on = false;
            }
        });
        Task::none()
    }

    /// Toggle dynamic input overlay (F12).
    fn on_status_bar_toggle_dyn_input(&mut self) -> Task<Message> {
        let had_input_type = self.prefs.dyn_mode != 0;
        self.set_dyn_input(!self.prefs.dyn_input);
        let dyn_input_on = self.prefs.dyn_input;
        let (pointer, dimension) = (self.dyn_pointer_input(), self.dyn_dimension_input());
        self.show_toggle_in_drafting_settings(|state| {
            state.dyn_input_on = dyn_input_on;
            // From DYNMODE 0 the toggle turns on both input types.
            // Unticked in the dialog, they would make OK turn Dynamic
            // Input off again.
            if !had_input_type {
                state.dyn_prefs.pointer = pointer;
                state.dyn_prefs.dimension = dimension;
            }
        });
        Task::none()
    }

    /// Toggle object snap tracking (F11).
    fn on_status_bar_toggle_o_track(&mut self) -> Task<Message> {
        self.snapper.otrack_enabled ^= true;
        if !self.snapper.otrack_enabled {
            self.snapper.clear_tracking();
            self.otrack.otrack_active = None;
            self.otrack.otrack_cross = None;
            self.otrack.otrack_kind = None;
        }
        let otrack_on = self.snapper.otrack_enabled;
        self.show_toggle_in_drafting_settings(|state| state.otrack_on = otrack_on);
        Task::none()
    }

    /// Set polar tracking angle increment (POLAR picker / right-click cycle).
    fn on_status_bar_set_polar_angle(&mut self, deg: f32) -> Task<Message> {
        self.prefs.polar_increment_deg = deg;
        self.prefs.polar = true;
        self.drafting_settings.ortho_mode = false;
        self.show_toggle_in_drafting_settings(|state| {
            state.polar_increment_deg = deg;
            state.polar_on = true;
            state.ortho_on = false;
        });
        self.status_ui.polar_popup_open = false;
        Task::none()
    }

    /// Set the model-space annotation scale (CANNOSCALE equivalent).
    fn on_status_bar_set_annotation_scale(&mut self, scale: String) -> Task<Message> {
        self.scale_list.scale_popup_open = false;
        let auto_scale = self.anno_scale.annotation_auto_scale;
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            let previous = tab.scene.displayed_annotation_scale_handle();
            if let Some(handle) = tab.scene.set_annotation_scale_named(&scale) {
                if auto_scale > 0 {
                    tab.scene.add_annotation_scale_to_objects(
                        handle,
                        previous,
                        auto_scale as u8,
                    );
                }
                tab.dirty = true;
            }
        }
        Task::none()
    }

    /// Set the active viewport's custom_scale (paper space).
    fn on_status_bar_set_viewport_scale(&mut self, scale: String) -> Task<Message> {
        self.scale_list.scale_popup_open = false;
        let auto_scale = self.anno_scale.annotation_auto_scale;
        // Say why nothing changed instead of leaving the list silent
        // (#2626).
        if let Some(tab) = self.tabs.get(self.active_tab) {
            match tab.scene.scale_target_viewport() {
                None => {
                    self.command_line.push_error(
                        crate::t!(
                            "Select a viewport or double-click into one to set its scale."
                        )
                        .as_ref(),
                    );
                    return Task::none();
                }
                Some(viewport) if tab.scene.session.viewport_display_locked(viewport) => {
                    self.command_line.push_error(
                        crate::t!("The viewport's display is locked; unlock it to change its scale.")
                            .as_ref(),
                    );
                    return Task::none();
                }
                Some(_) => {}
            }
        }
        let i = self.active_tab;
        self.push_undo_snapshot(i, "VPSCALE");
        let mut applied = false;
        if let Some(tab) = self.tabs.get_mut(i) {
            let previous = tab.scene.displayed_annotation_scale_handle();
            tab.scene.ensure_sheet_scale(&scale);
            if let Some(handle) = tab.scene.set_viewport_scale_named(&scale) {
                applied = true;
                if auto_scale > 0 {
                    tab.scene.add_annotation_scale_to_objects(
                        handle,
                        previous,
                        auto_scale as u8,
                    );
                }
                tab.dirty = true;
            }
        }
        if !applied {
            self.discard_last_undo_entry(i);
        }
        Task::none()
    }

    /// Give the viewport the scale typed in the scale menu.
    fn on_status_bar_submit_viewport_scale(&mut self) -> Task<Message> {
        let value = std::mem::take(&mut self.status_ui.viewport_scale_input);
        let value = value.trim();
        let scene = &self.tabs[self.active_tab].scene;
        let listed = scene.scale_name_like(value);
        if listed.is_none() && crate::scene::Scene::parse_scale_name_ratio(value).is_none() {
            if !value.is_empty() {
                self.command_line.push_error(
                    crate::tf!("VPSCALE: cannot apply '{value}' (locked viewport or unknown scale).")
                        .as_ref(),
                );
            }
            return Task::none();
        }
        // A scale the list lacks joins it with the viewport's change,
        // as one undo step.
        let name = listed.unwrap_or_else(|| value.to_string());
        self.update_status_bar(StatusBarMsg::SetViewportScale(name))
    }

    /// Status bar: toggle the display lock of the entered or selected viewports.
    fn on_status_bar_toggle_viewport_lock(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let scene = &self.tabs[i].scene;
        let lock = scene.viewports_display_locked() == Some(false);
        let handles = scene.lockable_viewports();
        self.apply_property_op(i, "CHPROP", &handles, |app, handle| {
            if let Some(document::EntityType::Viewport(vp)) =
                app.tabs[i].scene.session.document.get_entity_mut(handle)
            {
                vp.status.locked = lock;
            }
        });
        Task::none()
    }

    /// Toggle the Quick Properties floating panel.
    fn on_status_bar_toggle_quick_properties(&mut self) -> Task<Message> {
        self.prefs.quick_properties ^= true;
        self.quick_properties_for = None;
        self.tabs[self.active_tab].properties.quick.closed = false;
        // The Quick Properties copy of the row, and its list, go with
        // the panel.
        self.tabs[self.active_tab].properties.open_block_picker = None;
        self.tabs[self.active_tab].properties.open_choice = None;
        if self.prefs.quick_properties {
            self.quick_properties_anchor = self.tabs[self.active_tab].last_cursor_screen;
        }
        self.save_config();
        Task::none()
    }

    /// LUNITS — how lengths are written, from the status-bar units button.
    fn on_status_bar_set_linear_format(&mut self, code: i16) -> Task<Message> {
        self.status_ui.units_popup_open = false;
        let i = self.active_tab;
        if self.tabs[i]
            .scene
            .session
            .document
            .header
            .linear_unit_format
            == code
        {
            return Task::none();
        }
        // Every displayed length is written through this, so the whole
        // drawing re-reads at once — no geometry moves, only the way it
        // is written down.
        self.push_undo_snapshot(i, "LUNITS");
        self.tabs[i]
            .scene
            .session
            .document
            .header
            .linear_unit_format = code;
        self.tabs[i].scene.unit_format_changed();
        self.tabs[i].dirty = true;
        self.tabs[i].scene.bump_geometry();
        self.refresh_properties();
        crate::entities::common::set_unit_context(
            crate::entities::common::UnitContext::from_header(
                &self.tabs[i].scene.session.document.header,
            ),
        );
        let label = crate::modules::draw::units::linear_format_label(code);
        self.command_line
            .push_output(crate::tf!("Length format is now {label}.").as_ref());
        Task::none()
    }

    /// Set the drawing units (INSUNITS) for the active drawing.
    fn on_status_bar_set_drawing_units(&mut self, code: i16) -> Task<Message> {
        self.status_ui.units_popup_open = false;
        let i = self.active_tab;
        let current = self.tabs[i].scene.session.document.header.insertion_units;
        if current == code {
            return Task::none();
        }
        // Relabelling only: the geometry keeps every number it had, and
        // now says they count something else. Say so, because picking a
        // unit and seeing the drawing sit still otherwise reads as the
        // menu having done nothing. (#668)
        self.push_undo_snapshot(i, "UNITS");
        self.tabs[i].scene.session.document.header.insertion_units = code;
        self.tabs[i].scene.insertion_units_changed(current);
        self.tabs[i].dirty = true;
        let label = crate::modules::draw::units::label(code);
        self.command_line.push_output(
            crate::tf!(
                "Drawing unit is now {label}. Geometry unchanged — use DWGUNITS to convert it."
            )
            .as_ref(),
        );
        // Engineering / Architectural lengths read as feet and inches
        // whatever the unit, so a metric unit alone still shows inches
        // while drawing (#3683).
        let metric = matches!(code, 4..=7 | 12..=17);
        let lunits = self.tabs[i]
            .scene
            .session
            .document
            .header
            .linear_unit_format;
        if metric && matches!(lunits, 3 | 4) {
            self.command_line.push_output(
                crate::t!(
                    "Lengths still show in feet and inches: set Length type to Decimal in UNITS."
                )
                .as_ref(),
            );
        }
        Task::none()
    }

    /// Open / close the OSNAP popup (▾ arrow click).
    fn on_status_bar_toggle_snap_popup(&mut self) -> Task<Message> {
        if self.active_modal == Some(super::super::ModalKind::DraftingSettings) {
            if !self.drafting_settings.drafting_settings_close_confirm
                && self.drafting_settings_dirty()
            {
                self.drafting_settings.drafting_settings_close_confirm = true;
                return Task::none();
            }
            self.close_active_modal();
            self.snap_ui.snap_popup_open = false;
        } else {
            let st = crate::app::drafting_settings::drafting_settings_from_app(self);
            self.drafting_settings.drafting_settings_saved = Some(st.clone());
            self.drafting_settings.drafting_settings_state = Some(st);
            self.drafting_settings.drafting_settings_close_confirm = false;
            self.active_modal = Some(super::super::ModalKind::DraftingSettings);
            self.snap_ui.snap_popup_open = true;
        }
        Task::none()
    }

    /// F6 / UCSDETECT: toggle the dynamic UCS.
    fn on_status_bar_toggle_dynamic_ucs(&mut self) -> Task<Message> {
        self.prefs.dynamic_ucs = !self.prefs.dynamic_ucs;
        self.command_line.push_output(
            if self.prefs.dynamic_ucs {
                crate::t!("Dynamic UCS: on")
            } else {
                crate::t!("Dynamic UCS: off")
            }
            .as_ref(),
        );
        self.persist_settings_if_changed();
        Task::none()
    }
}

// ── command_history ──
// How the application handles `CommandHistoryMsg`, the messages of `crate::ui::command_line`.

impl OpenCADStudio {
    pub(super) fn update_command_history(&mut self, msg: CommandHistoryMsg) -> Task<Message> {
        match msg {
            CommandHistoryMsg::Prev => self.on_command_history_prev(),
            CommandHistoryMsg::Next => self.on_command_history_next(),
            CommandHistoryMsg::Hover(hovered) => {
                self.command_line.set_history_hover(hovered);
                Task::none()
            }
            CommandHistoryMsg::Toggle => {
                self.command_line.toggle_history();
                self.light_history_object(None);
                if !self.command_line.history_open {
                    self.command_line_ui.command_history_resizing = false;
                    self.command_line_ui.command_history_drag_last = None;
                }
                self.sync_open_command_history();
                Task::none()
            }
            CommandHistoryMsg::ResizeGrab => {
                if self.command_line.history_open {
                    self.command_line_ui.command_history_resizing = true;
                    self.command_line_ui.command_history_drag_last = None;
                }
                Task::none()
            }
            CommandHistoryMsg::ResizeMove(point) => self.on_command_history_resize_move(point),
            CommandHistoryMsg::ResizeRelease => {
                let changed = self.command_line_ui.command_history_resizing;
                self.command_line_ui.command_history_resizing = false;
                self.command_line_ui.command_history_drag_last = None;
                if changed {
                    self.save_config();
                }
                Task::none()
            }
            CommandHistoryMsg::HeightReset => {
                self.command_line.history_height = crate::ui::command_line::HISTORY_HEIGHT_DEFAULT;
                self.save_config();
                Task::none()
            }
            CommandHistoryMsg::Copy => self.on_command_history_copy(),
            #[cfg(target_arch = "wasm32")]
            CommandHistoryMsg::Copied(copied) => {
                if copied {
                    self.command_line.push_info(crate::t!("Copied").as_ref());
                } else {
                    self.command_line.push_error(crate::t!("Clipboard access is unavailable. Press Ctrl+C or Command+C to copy the selected history.").as_ref());
                }
                Task::none()
            }
            CommandHistoryMsg::LightObject(object) => {
                self.light_history_object(object);
                Task::none()
            }
            CommandHistoryMsg::ShowObject(object) => self.show_history_object(object),
            CommandHistoryMsg::Clear => {
                self.light_history_object(None);
                self.command_line.clear_history();
                self.command_line_ui.history_content = iced::widget::text_editor::Content::new();
                Task::none()
            }
            CommandHistoryMsg::Recent(run, action) => self.on_command_history_recent(run, action),
            CommandHistoryMsg::Edit(action) => self.on_command_history_edit(action),
        }
    }

    /// Recall previous command in history (↑ arrow key).
    fn on_command_history_prev(&mut self) -> Task<Message> {
        if self.tabs[self.active_tab]
            .properties
            .hatch_pattern_picker_open
            || self.palettes.graphic_attributes.hatch_editor.is_some()
        {
            return self.update(Message::Prop(PropMsg::HatchPatternNavigate(-2)));
        }
        // Grip popup wins first — arrow keys walk its items.
        if let Some(popup) = self.grip_edit.grip_popup.as_mut() {
            if !popup.items.is_empty() {
                popup.selected = if popup.selected == 0 {
                    popup.items.len() - 1
                } else {
                    popup.selected - 1
                };
            }
            return Task::none();
        }
        let i = self.active_tab;
        if !self.command_line.history_navigation_active()
            && !self.box_corner_prompt_pending()
            && (self.tabs[i].active_cmd.is_none()
                || self.command_line.has_contextual_suggestions())
            && self.command_line.autocomplete_prev()
        {
            // The highlighted name is in the input now (#4695).
            return iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(
                crate::ui::command_line::CMD_INPUT_ID,
            ));
        }
        self.command_line.history_prev();
        iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(
            crate::ui::command_line::CMD_INPUT_ID,
        ))
    }

    /// Recall next command in history (↓ arrow key).
    fn on_command_history_next(&mut self) -> Task<Message> {
        if self.tabs[self.active_tab]
            .properties
            .hatch_pattern_picker_open
            || self.palettes.graphic_attributes.hatch_editor.is_some()
        {
            return self.update(Message::Prop(PropMsg::HatchPatternNavigate(2)));
        }
        if let Some(popup) = self.grip_edit.grip_popup.as_mut() {
            if !popup.items.is_empty() {
                popup.selected = (popup.selected + 1) % popup.items.len();
            }
            return Task::none();
        }
        let i = self.active_tab;
        if !self.command_line.history_navigation_active()
            && !self.box_corner_prompt_pending()
            && (self.tabs[i].active_cmd.is_none()
                || self.command_line.has_contextual_suggestions())
            && self.command_line.autocomplete_next()
        {
            // The highlighted name is in the input now (#4695).
            return iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(
                crate::ui::command_line::CMD_INPUT_ID,
            ));
        }
        self.command_line.history_next();
        iced::widget::operation::move_cursor_to_end(iced::widget::Id::new(
            crate::ui::command_line::CMD_INPUT_ID,
        ))
    }

    fn on_command_history_resize_move(&mut self, point: iced::Point) -> Task<Message> {
        if self.command_line_ui.command_history_resizing {
            if let Some(last) = self.command_line_ui.command_history_drag_last {
                let dy = point.y - last.y;
                let max_height = crate::ui::command_line::history_max_height(
                    self.active_command_line_host_height(),
                );
                self.command_line.history_height = (self.command_line.history_height - dy)
                    .clamp(crate::ui::command_line::HISTORY_HEIGHT_MIN, max_height);
            }
            self.command_line_ui.command_history_drag_last = Some(point);
        }
        Task::none()
    }

    /// Copy the full command-line history (every line) to the system
    /// clipboard as plain text — issue #232, so output can be pasted for
    /// debugging instead of screenshotted.
    fn on_command_history_copy(&mut self) -> Task<Message> {
        let text = self.command_line.history_plain_text();
        if text.is_empty() {
            return Task::none();
        }
        #[cfg(target_arch = "wasm32")]
        {
            let promise = crate::sys::copy_history_text(
                &text,
                crate::t!("Clipboard access is unavailable. Press Ctrl+C or Command+C to copy the selected history.").as_ref(),
                crate::t!("Close").as_ref(),
            );
            Task::perform(
                async move {
                    wasm_bindgen_futures::JsFuture::from(promise)
                        .await
                        .ok()
                        .and_then(|value| value.as_bool())
                        .unwrap_or(false)
                },
                |v0| Message::CommandHistory(CommandHistoryMsg::Copied(v0)),
            )
        }
        #[cfg(not(target_arch = "wasm32"))]
        iced::clipboard::write(text).discard()
    }

    /// The same from one of the texts above the input, counted from the top.
    fn on_command_history_recent(
        &mut self,
        run: usize,
        action: iced::widget::text_editor::Action,
    ) -> Task<Message> {
        use iced::widget::text_editor::{Action, Edit};
        match action {
            // Words of an input method are for the command line.
            Action::Edit(Edit::Paste(text)) => {
                return self.on_command_append_char(text.to_string());
            }
            Action::Edit(_) | Action::Scroll { .. } => {}
            action => {
                if let Some(content) = self.command_line_ui.recent_contents.get_mut(run) {
                    content.perform(action);
                }
            }
        }
        Task::none()
    }

    /// Text-editor action from the read-only history dropdown. Only
    /// non-editing actions (cursor moves, selection, scroll) are applied so
    /// the log stays read-only while remaining drag-selectable and copyable.
    fn on_command_history_edit(
        &mut self,
        action: iced::widget::text_editor::Action,
    ) -> Task<Message> {
        // Read-only: drop edits, keep selection/cursor actions, and
        // route wheel input to the outer scrollbar. The text editor
        // remains one selectable buffer while the scrollbar stays
        // visible and draggable.
        if let iced::widget::text_editor::Action::Scroll { lines } = action {
            iced::widget::operation::scroll_by(
                iced::widget::Id::new(crate::ui::command_line::HISTORY_SCROLL_ID),
                iced::widget::scrollable::AbsoluteOffset {
                    x: 0.0,
                    y: lines as f32 * 14.0,
                },
            )
        } else {
            // Enter goes to the object of the LIST result at the caret,
            // which is lit while the caret stands in it.
            use iced::widget::text_editor::{Action, Edit};
            let go = matches!(action, Action::Edit(Edit::Enter));
            if !action.is_edit() {
                self.command_line_ui.history_content.perform(action);
            }
            let line = self.command_line_ui.history_content.cursor().position.line;
            let object = self.command_line.object_at_line(line).cloned();
            match object {
                Some(object) if go => self.show_history_object(object),
                object => {
                    self.light_history_object(object);
                    Task::none()
                }
            }
        }
    }

    /// The tab whose document still holds `object`.
    fn history_object_tab(&self, object: &HistoryObject) -> Option<usize> {
        self.tabs.iter().position(|tab| {
            tab.id == object.tab
                && tab.document_generation == object.generation
                && tab.scene.session.document.get_entity(object.handle).is_some()
        })
    }

    /// Light the object of a LIST result while it is in the space shown, and
    /// put out the one lit before.
    fn light_history_object(&mut self, object: Option<HistoryObject>) {
        let i = self.active_tab;
        if let Some(old) = self.command_line_ui.lit_history_object.take() {
            let scene = &mut self.tabs[i].scene;
            if scene.highlights.hover_highlight == Some(old) {
                scene.set_hover_highlight(None);
            }
        }
        let Some(object) = object.filter(|o| self.history_object_tab(o) == Some(i)) else {
            return;
        };
        let scene = &mut self.tabs[i].scene;
        if scene.entity_belongs_to_current_layout(object.handle) {
            scene.set_hover_highlight(Some(object.handle));
            self.command_line_ui.lit_history_object = Some(object.handle);
        }
    }

    /// Zoom to the object of a LIST result, in the drawing and layout it was
    /// listed in.
    fn show_history_object(&mut self, object: HistoryObject) -> Task<Message> {
        self.light_history_object(None);
        let Some(i) = self.history_object_tab(&object) else {
            self.command_line
                .push_error(crate::t!("The selected object is no longer available.").as_ref());
            return Task::none();
        };
        let mut task = Task::none();
        if i != self.active_tab {
            task = self.update(Message::Tab(TabMsg::Switch(i)));
        }
        if self.active_tab == i && self.tabs[i].scene.session.current_layout != object.layout {
            let layout = LayoutMsg::Switch(object.layout.clone());
            task = task.chain(self.update(Message::Layout(layout)));
        }
        if self.active_tab != i || !self.tabs[i].scene.entity_belongs_to_current_layout(object.handle) {
            self.command_line
                .push_error(crate::t!("The selected object is no longer available.").as_ref());
            return task;
        }
        self.tabs[i].scene.remember_current_view();
        if !self.tabs[i].scene.zoom_to_entities(&[object.handle]) {
            self.command_line
                .push_error(crate::t!("ZOOM: selected objects have no visible bounds.").as_ref());
        }
        self.light_history_object(Some(object));
        task
    }
}

// ── tab ──
// How the application handles `TabMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_tab(&mut self, msg: TabMsg) -> Task<Message> {
        match msg {
            // ── Document tabs ─────────────────────────────────────────────
            TabMsg::New => self.on_tab_new(),
            TabMsg::Switch(idx) => self.on_tab_switch(idx),
            TabMsg::Reorder { from, to, after } => self.on_tab_reorder(from, to, after),
            #[cfg(not(target_arch = "wasm32"))]
            TabMsg::Detach(tab_id) => self.detach_tab(tab_id, None),
            #[cfg(not(target_arch = "wasm32"))]
            TabMsg::Reattach {
                tab_id,
                insert_before,
            } => self.reattach_tab(tab_id, insert_before),
            #[cfg(not(target_arch = "wasm32"))]
            TabMsg::TearOut {
                from_idx,
                grab_offset,
            } => self.on_tab_tear_out(from_idx, grab_offset),
            TabMsg::Close(tab_id) => self.on_tab_close_request(tab_id),
        }
    }

    /// Create a new empty document tab.
    fn on_tab_new(&mut self) -> Task<Message> {
        if self.mtext_editor.is_some() {
            self.mtext_cancel();
        }
        self.close_table_cell_editor();
        // Preserve the outgoing drawing's Ortho / running OSNAP.
        self.stamp_header_sysvars(self.active_tab);
        // The quad does not survive the switch to the fresh
        // drawing either (same TabSwitch rule): its window state
        // is per-tab while the panels are app-global.
        self.close_quad();
        self.tab_counter += 1;
        let new_tab =
            super::super::tab_document::DocumentTab::new_drawing(self.tab_counter);
        self.tabs.push(new_tab);
        self.active_tab = self.tabs.len() - 1;
        let idx = self.active_tab;
        // A fresh drawing inherits the app's current Ortho / OSNAP so
        // creating one doesn't silently reset them (its header default is
        // 0 = no snaps); saving then persists them into the file.
        self.stamp_header_sysvars(idx);
        self.apply_display_defaults(idx);
        self.sync_ribbon_layers();
        self.sync_ribbon_styles();
        // #21: reset ribbon Color / Linetype / Lineweight to the
        // fresh tab's defaults (ByLayer) instead of inheriting the
        // previous tab's last selection.
        self.sync_ribbon_from_selection();
        // A fresh drawing starts with grid/snap off (its tile defaults).
        self.adopt_view_display(self.active_tab);
        // QNEW: start from the default template when one is set (#1113).
        let template = self.prefs.qnew_template.trim().to_string();
        if !template.is_empty() {
            match self.apply_template(&template) {
                Ok(_) => {
                    self.tabs[idx].dirty = false;
                    self.refresh_layer_panel();
                    self.sync_ribbon_styles();
                }
                Err(error) => self
                    .command_line
                    .push_error(error["error"].as_str().unwrap_or("template")),
            }
        }
        // Open on the drawing limits (ZOOM All), so the origin sits
        // at the lower left as in a new drawing elsewhere (#4517).
        self.tabs[idx].scene.fit_all_with_limits();
        // The opening view is not an edit.
        self.tabs[idx].scene.sync_camera_to_document();
        self.tabs[idx].last_synced_camera_gen =
            self.tabs[idx].scene.epochs.camera_generation;
        Task::none()
    }

    /// Switch to the given tab index.
    fn on_tab_switch(&mut self, idx: usize) -> Task<Message> {
        self.doc_tabs_ui.doc_tab_layouts = None;
        if idx != self.active_tab {
            self.close_table_cell_editor();
            self.release_pointer_navigation();
        }
        if self.dialog_open(super::super::ModalKind::Recovery) {
            return Task::none();
        }
        if idx < self.tabs.len() && idx != self.active_tab && self.mtext_editor.is_some() {
            self.mtext_cancel();
        }
        self.layout_ui.layout_list_open = false;
        self.layout_ui.layout_rename_state = None;
        for tab in &mut self.tabs {
            tab.properties.open_block_picker = None;
            tab.properties.open_choice = None;
        }
        self.block_dialogs.block_picker_dismissed = false;
        if idx < self.tabs.len() {
            if idx != self.active_tab {
                // The attribute editor is tab-scoped; leaving its tab
                // drops it (its handle is that document's, not this one's).
                self.cancel_attr_editor();
                // Tool dialogs working on the outgoing drawing close
                // with it; program-wide ones (Options, …) stay.
                self.close_document_tools(None);
                // The quad is cursor UI: like the legacy menu on the
                // disrupted transitions, it does not ride a tab
                // switch (its per-tab window state rides
                // app-global panels, so leaving it open would let a
                // pick re-target the outgoing drawing's handles).
                self.close_quad();
                // The Block Properties Table list is tab-scoped for the
                // same reason: it names an insert of the outgoing drawing.
                self.table_edit_ui.table_popup = None;
                // Persist the outgoing drawing's Ortho / running OSNAP
                // before leaving it, so switching back restores them.
                let prev = self.active_tab;
                self.stamp_header_sysvars(prev);
            }
            #[cfg(not(target_arch = "wasm32"))]
            let cancel_prev =
                if idx != self.active_tab && !self.windows.detached_tabs.is_empty() {
                    self.cancel_active_command_for_window_switch()
                } else {
                    Task::none()
                };
            self.active_tab = idx;
            #[cfg(not(target_arch = "wasm32"))]
            {
                let target_id = self.tabs[idx].id;
                if !self.is_tab_detached(target_id) {
                    self.windows.main_window_tab_id = Some(target_id);
                }
            }
            if self.tabs[idx].is_start {
                self.ribbon.close_dropdown();
            }
            // The layer state editor closes with any tab change; the two
            // managers only on the Start tab.
            let closes = match self.active_modal {
                Some(super::super::ModalKind::LayerStateEditor) => true,
                Some(
                    super::super::ModalKind::LayoutManager
                    | super::super::ModalKind::LayerStateManager,
                ) => self.tabs[idx].is_start,
                _ => false,
            };
            if closes {
                self.close_active_modal();
            } else if self.active_modal == Some(super::super::ModalKind::LayerStateManager)
            {
                let mut names: Vec<String> = self.tabs[idx]
                    .scene
                    .session
                    .document
                    .layer_states()
                    .into_iter()
                    .map(|state| state.name)
                    .collect();
                names.sort_by_key(|name| name.to_lowercase());
                self.load_layer_state_editor(names.into_iter().next());
            }
            self.sync_ribbon_layers();
            self.sync_ribbon_styles();
            // #21: also re-seed ribbon Color / Linetype / Lineweight
            // from the newly active tab so they reflect that doc's
            // CECOLOR / CELTYPE / CELWEIGHT (or its current selection
            // if there is one), not the prior tab's choice.
            self.sync_ribbon_from_selection();
            // Grid/snap follow the newly active drawing's viewport.
            self.adopt_view_display(idx);
            // Ortho / running OSNAP follow the newly active drawing.
            self.adopt_header_sysvars(idx);
            // Shared CJK ideographs follow the newly active drawing's
            // language; re-tessellate if it differs from the last. (#141)
            if crate::scene::text::web_font::set_cjk_lang_from_codepage(
                &self.tabs[idx].scene.session.document.header.code_page,
            ) {
                crate::scene::text::ttf_glyph::clear_fallback_cache();
                self.tabs[idx].scene.invalidate_text_geometry_dependencies();
            }
            #[cfg(not(target_arch = "wasm32"))]
            if let Some(doc_win) = self.doc_window_id(self.tabs[idx].id) {
                if self.windows.focused_window != Some(doc_win) {
                    return Task::batch([cancel_prev, iced::window::gain_focus(doc_win)]);
                }
            }
            #[cfg(not(target_arch = "wasm32"))]
            return cancel_prev;
        }
        Task::none()
    }

    /// Move a drawing tab before/after another drawing tab.
    fn on_tab_reorder(&mut self, from: usize, to: usize, after: bool) -> Task<Message> {
        // The layouts list belongs to a tab index the move shifts.
        self.doc_tabs_ui.doc_tab_layouts = None;
        let Some(insertion) = reorder_insertion_index(from, to, after, self.tabs.len())
        else {
            return Task::none();
        };
        if self.tabs.get(from).is_some_and(|tab| tab.is_start)
            || self.tabs.get(to).is_some_and(|tab| tab.is_start)
        {
            return Task::none();
        }

        let active_id = self.tabs[self.active_tab].id;
        let moved = self.tabs.remove(from);
        self.tabs.insert(insertion, moved);
        if let Some(index) = self.tabs.iter().position(|tab| tab.id == active_id) {
            self.active_tab = index;
        }
        self.doc_tabs_ui.hovered_doc_tab = None;
        Task::none()
    }

    /// User dragged a drawing tab vertically past the tear-out threshold off the tab bar.
    #[cfg(not(target_arch = "wasm32"))]
    fn on_tab_tear_out(&mut self, from_idx: usize, grab_offset: iced::Point) -> Task<Message> {
        let Some(tab) = self.tabs.get(from_idx) else {
            return Task::none();
        };
        if tab.is_start {
            return Task::none();
        }
        let tab_id = tab.id;
        if self.windows.wayland_toplevel_drag {
            return self.start_wayland_tab_tear_out(tab_id, grab_offset);
        }
        let at = crate::sys::screen_cursor().map(|p| {
            let scale = crate::ui::icons::scale_factor();
            iced::Point::new(p.x / scale - grab_offset.x, p.y / scale - grab_offset.y)
        });
        self.detach_tab(tab_id, at)
    }

    /// Close the tab with this document id. Carries the stable id, not a
    /// vector index: iced dispatches every message built from one view
    /// snapshot before rebuilding it, so an index captured alongside other
    /// messages can already be stale (and point at a different tab) by the
    /// time it is handled.
    fn on_tab_close_request(&mut self, tab_id: u64) -> Task<Message> {
        if self
            .table_edit_ui
            .table_cell_editor
            .as_ref()
            .is_some_and(|cell| cell.tab_id == tab_id)
        {
            self.close_table_cell_editor();
        }
        self.doc_tabs_ui.hovered_doc_tab = None;
        self.doc_tabs_ui.doc_tab_layouts = None;
        self.release_pointer_navigation();
        // Resolve the stable id when the message is handled, not when
        // it was built: an earlier close in the same batch may have
        // shifted or removed the tab a captured index referred to.
        match self.tabs.iter().position(|tab| tab.id == tab_id) {
            Some(idx) => self.on_tab_close(idx),
            // Already closed by an earlier message — nothing to do.
            None => Task::none(),
        }
    }
}

// ── doc_tab ──
// How the application handles `DocTabMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_doc_tab(&mut self, msg: DocTabMsg) -> Task<Message> {
        match msg {
            DocTabMsg::Hover(index) => self.on_doc_tab_hover(index),
            DocTabMsg::LayoutsSettled(idx, gen) => {
                if gen == self.doc_tabs_ui.doc_tab_hover_gen
                    && self.doc_tabs_ui.hovered_doc_tab == Some(idx)
                    && !self.doc_tabs_ui.doc_tab_menu
                {
                    self.doc_tabs_ui.doc_tab_layouts = Some(idx);
                }
                Task::none()
            }
            DocTabMsg::LayoutsClose => {
                self.doc_tabs_ui.doc_tab_layouts = None;
                Task::none()
            }
            DocTabMsg::Layout(idx, layout) => self.on_doc_tab_layout(idx, layout),
            DocTabMsg::Menu(open, pick) => {
                self.doc_tabs_ui.doc_tab_menu = open;
                self.doc_tabs_ui.doc_tab_layouts = None;
                match pick {
                    Some(idx) if idx < self.tabs.len() && idx != self.active_tab => {
                        self.update(Message::Tab(TabMsg::Switch(idx)))
                    }
                    _ => Task::none(),
                }
            }
            DocTabMsg::SaveAll => self.dispatch_command("SAVEALL"),
            // Both close-* variants resolve ids against the live tab list at
            // handling time (like `TabClose` above), so a batch that closed
            // tabs earlier cannot leave them stale.
            DocTabMsg::CloseAll => {
                let ids = self
                    .tabs
                    .iter()
                    .filter(|tab| !tab.is_start)
                    .map(|tab| tab.id)
                    .collect();
                self.begin_tab_close_queue(ids)
            }
            DocTabMsg::CloseOthers(idx) => self.on_doc_tab_close_others(idx),
            DocTabMsg::CopyFullPath(idx) => self.on_doc_tab_copy_full_path(idx),
            DocTabMsg::OpenFileLocation(idx) => self.on_doc_tab_open_file_location(idx),
        }
    }

    /// Drawing tab currently under the pointer; controls integrated close affordance.
    fn on_doc_tab_hover(&mut self, index: Option<usize>) -> Task<Message> {
        let index = index.filter(|&idx| idx < self.tabs.len());
        if index == self.doc_tabs_ui.hovered_doc_tab {
            return Task::none();
        }
        self.doc_tabs_ui.hovered_doc_tab = index;
        self.doc_tabs_ui.doc_tab_hover_gen =
            self.doc_tabs_ui.doc_tab_hover_gen.wrapping_add(1);
        // Another tab's rest closes the open list; leaving for the
        // list itself keeps it.
        if index.is_some() && index != self.doc_tabs_ui.doc_tab_layouts {
            self.doc_tabs_ui.doc_tab_layouts = None;
        }
        match index {
            // Not while a menu is open.
            Some(idx) if !self.doc_tabs_ui.doc_tab_menu => {
                let gen = self.doc_tabs_ui.doc_tab_hover_gen;
                let delay = std::time::Duration::from_millis(
                    crate::ui::style::kit_metrics::TAB_HOVER_MS,
                );
                Task::perform(rest(delay), move |_| {
                    Message::DocTab(DocTabMsg::LayoutsSettled(idx, gen))
                })
            }
            _ => Task::none(),
        }
    }

    /// Switch to drawing tab `usize` and its layout `String`.
    fn on_doc_tab_layout(&mut self, idx: usize, layout: String) -> Task<Message> {
        self.doc_tabs_ui.doc_tab_layouts = None;
        if idx >= self.tabs.len() {
            return Task::none();
        }
        let switch = if idx == self.active_tab {
            Task::none()
        } else {
            self.update(Message::Tab(TabMsg::Switch(idx)))
        };
        // The switch can be refused (a recovery prompt is open); the
        // layout belongs to that tab, not to the one still active.
        if self.active_tab != idx {
            return switch;
        }
        let layout = if self.tabs[self.active_tab].scene.session.current_layout == layout {
            Task::none()
        } else {
            self.update(Message::Layout(LayoutMsg::Switch(layout)))
        };
        Task::batch([switch, layout])
    }

    /// Close every non-Start drawing tab except the given one.
    fn on_doc_tab_close_others(&mut self, idx: usize) -> Task<Message> {
        let Some(keep_id) = self.tabs.get(idx).filter(|tab| !tab.is_start).map(|t| t.id)
        else {
            return Task::none();
        };
        let switch = self.update(Message::Tab(TabMsg::Switch(idx)));
        let ids = self
            .tabs
            .iter()
            .filter(|tab| !tab.is_start && tab.id != keep_id)
            .map(|tab| tab.id)
            .collect();
        Task::batch([switch, self.begin_tab_close_queue(ids)])
    }

    /// Copy the saved drawing's absolute path to the system clipboard.
    fn on_doc_tab_copy_full_path(&mut self, idx: usize) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(path) = self.tabs.get(idx).and_then(|tab| tab.current_path.clone())
            else {
                self.command_line.push_error(
                    crate::t!("Save the drawing before copying its file path.").as_ref(),
                );
                return Task::none();
            };
            let full_path = path.canonicalize().unwrap_or_else(|_| {
                if path.is_absolute() {
                    path
                } else {
                    std::env::current_dir()
                        .map(|dir| dir.join(&path))
                        .unwrap_or(path)
                }
            });
            self.command_line
                .push_output(crate::tf!("Copied path: {}", full_path.display()).as_ref());
            iced::clipboard::write(full_path.to_string_lossy().into_owned()).discard()
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = idx;
            self.command_line.push_error(
                crate::t!("Full file paths are unavailable in the web application.")
                    .as_ref(),
            );
            Task::none()
        }
    }

    /// Reveal the saved drawing in the platform file manager.
    fn on_doc_tab_open_file_location(&mut self, idx: usize) -> Task<Message> {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let Some(path) = self.tabs.get(idx).and_then(|tab| tab.current_path.clone())
            else {
                self.command_line.push_error(
                    crate::t!("Save the drawing before opening its file location.")
                        .as_ref(),
                );
                return Task::none();
            };
            match crate::sys::reveal_in_file_manager(&path) {
                Ok(()) => self.command_line.push_output(
                    crate::tf!("Opened file location: {}", path.display()).as_ref(),
                ),
                Err(error) => self.command_line.push_error(
                    crate::tf!("Could not open file location: {error}").as_ref(),
                ),
            }
            Task::none()
        }
        #[cfg(target_arch = "wasm32")]
        {
            let _ = idx;
            self.command_line.push_error(
                crate::t!("File locations are unavailable in the web application.")
                    .as_ref(),
            );
            Task::none()
        }
    }
}

// ── layout ──
// How the application handles `LayoutMsg`, the messages of `crate::ui::messages`.

impl OpenCADStudio {
    pub(super) fn update_layout(&mut self, msg: LayoutMsg) -> Task<Message> {
        match msg {
            LayoutMsg::Settled => {
                // Restore the scene after the notice redraw.
                self.layout_ui.layout_settling = false;
                Task::none()
            }
            LayoutMsg::Switch(name) => {
                self.layout_ui.layout_list_open = false;
                self.on_layout_switch(name)
            }
            LayoutMsg::Reorder { from, to, after } => {
                let i = self.active_tab;
                if self.tabs[i].is_start {
                    return Task::none();
                }
                let mut paper: Vec<String> = self.tabs[i]
                    .scene
                    .layout_names()
                    .into_iter()
                    .skip(1)
                    .collect();
                let Some(from_index) = paper.iter().position(|name| name == &from) else {
                    return Task::none();
                };
                let Some(to_index) = paper.iter().position(|name| name == &to) else {
                    return Task::none();
                };
                let Some(insertion) =
                    reorder_insertion_index(from_index, to_index, after, paper.len())
                else {
                    return Task::none();
                };

                let moved = paper.remove(from_index);
                paper.insert(insertion, moved);
                self.push_undo_snapshot(i, "LAYOUT REORDER");
                self.tabs[i].scene.set_layout_tab_order(&paper);
                self.tabs[i].dirty = true;
                Task::none()
            }
            LayoutMsg::Create => self.on_layout_create(),
            LayoutMsg::Copy(name) => self.on_layout_copy(name),
            LayoutMsg::PageSetup(name) => {
                let switch_task = self.on_layout_switch(name);
                Task::batch([switch_task, self.on_plot_dialog_open()])
            }
            LayoutMsg::Plot(name) => {
                let switch_task = self.on_layout_switch(name);
                Task::batch([switch_task, Task::done(Message::Command("PLOT".into()))])
            }
            LayoutMsg::Export(name) => {
                let switch_task = self.on_layout_switch(name);
                Task::batch([switch_task, Task::done(Message::Command("EXPORTLAYOUT".into()))])
            }
            LayoutMsg::Delete(name) => {
                let i = self.active_tab;
                let deleting_current = self.tabs[i].scene.session.current_layout == name;
                let cancel_task = if deleting_current {
                    self.cancel_active_command_for_space_change()
                } else {
                    Task::none()
                };
                self.push_undo_snapshot(i, "LAYOUT DEL");
                let switch_task = if deleting_current {
                    self.on_layout_switch("Model".to_string())
                } else {
                    Task::none()
                };
                if self.tabs[i].scene.delete_layout(&name) {
                    self.layout_ui.layout_rename_state = None;
                    self.command_line
                        .push_output(crate::tf!("Layout '{name}' deleted.").as_ref());
                    self.tabs[i].dirty = true;
                }
                Task::batch([cancel_task, switch_task])
            }
            LayoutMsg::RenameStart(name) => {
                if name != "Model" {
                    self.layout_ui.layout_rename_state = Some((name.clone(), name));
                    // Focus the inline field so the user types into it
                    // directly instead of the command line (issue #86).
                    return iced::widget::operation::focus(iced::widget::Id::new(
                        crate::ui::statusbar::LAYOUT_RENAME_INPUT_ID,
                    ));
                }
                Task::none()
            }
            LayoutMsg::RenameEdit(val) => {
                if let Some((orig, _)) = &self.layout_ui.layout_rename_state {
                    let orig = orig.clone();
                    self.layout_ui.layout_rename_state = Some((orig, val));
                }
                Task::none()
            }
            LayoutMsg::RenameCommit => self.on_layout_rename_commit(),
            LayoutMsg::RenameCancel => {
                self.layout_ui.layout_rename_state = None;
                Task::none()
            }
            LayoutMsg::TemplateLoaded {
                tab_id,
                path,
                pattern,
                result,
            } => self.finish_template_layouts(tab_id, &path, &pattern, result),
        }
    }
}

// ── ribbon ──
// How the application handles `RibbonMsg`, the messages of `crate::ui::ribbon`.

impl OpenCADStudio {
    pub(super) fn update_ribbon(&mut self, msg: RibbonMsg) -> Task<Message> {
        let Some(msg) = self.ribbon.edit(msg) else {
            return Task::none();
        };
        match msg {
            RibbonMsg::SelectTab(idx) => {
                if self.ribbon.click_tab(idx, iced::time::Instant::now()) {
                    self.save_config();
                }
                Task::none()
            }
            RibbonMsg::FloatPanel {
                module,
                title,
                x,
                y,
            } => {
                if self.ribbon.float_panel(module, &title, x, y) {
                    self.save_config();
                }
                Task::none()
            }
            RibbonMsg::ReorderPanels { module, titles } => {
                self.ribbon.reorder_panels(module, &titles);
                self.save_config();
                Task::none()
            }
            // A key tip, a search hit or `ribbon_press` reach a greyed tool
            // too; it does nothing, as its button does.
            RibbonMsg::ToolClick { tool_id, .. }
                if self.tabs[self.active_tab]
                    .plugin_disabled_tools
                    .contains(&tool_id) =>
            {
                Task::none()
            }
            RibbonMsg::ToolClick { tool_id, event } => {
                // A tool clicked in a minimized ribbon's popup closes it.
                self.ribbon.close_popup();
                let sweep = self.sync_active_field_if_any();
                Task::batch(vec![sweep, self.on_ribbon_tool_click(tool_id, event)])
            }
            RibbonMsg::LayerStateRestore(name) => {
                self.ribbon.close_dropdown();
                self.layer_manager.layer_state.selected = Some(name);
                self.update(Message::LayerState(LayerStateMsg::ManagerRestore))
            }
            RibbonMsg::TextFindSubmit => self.on_ribbon_text_find_submit(),
            RibbonMsg::TextHeightSubmit => self.on_ribbon_text_height_submit(),
            RibbonMsg::TextHeightFocus => iced::widget::operation::focus(iced::widget::Id::new(
                crate::ui::ribbon::widgets::TEXT_HEIGHT_ID,
            )),
            RibbonMsg::OpenMenuBarMenu(index) => self.open_menu_bar_index(index),
            RibbonMsg::DimLayer(layer) => self.on_ribbon_dim_layer(layer),
            RibbonMsg::MLeaderLayer(layer) => self.on_ribbon_m_leader_layer(layer),
            RibbonMsg::CenterLayer(layer) => self.on_ribbon_center_layer(layer),
            RibbonMsg::TextLayer(layer) => self.on_ribbon_text_layer(layer),
            RibbonMsg::ImageAdjust(adjust, value) => {
                self.image_tab_slide(adjust, value);
                Task::none()
            }
            RibbonMsg::ImageAdjustDone => {
                self.image_tab_slide_done();
                Task::none()
            }
            RibbonMsg::LayerChanged(layer) => self.on_ribbon_layer_changed(layer),
            RibbonMsg::ColorChanged(color) => self.on_ribbon_color_changed(color),
            RibbonMsg::LayerColorChanged { layer, color } => {
                self.set_ribbon_layer_color(&layer, color, None)
            }
            RibbonMsg::LinetypeChanged(lt) => self.on_ribbon_linetype_changed(lt),
            RibbonMsg::LineweightChanged(lw) => self.on_ribbon_lineweight_changed(lw),
            RibbonMsg::StyleChanged { key, name } => self.on_ribbon_style_picked(key, name),
            // The Customize window on the ribbon's panels, the user's panel
            // on show picked.
            RibbonMsg::CustomizeOpen => self.on_ribbon_customize_open(),
            RibbonMsg::MyToolsToggle(command) => self.on_ribbon_my_tools_toggle(command),
            RibbonMsg::MyToolsControl(kind) => self.on_ribbon_my_tools_control(kind),
            RibbonMsg::VisibleChanged(shown) => {
                self.prefs.ribbon_closed = !shown;
                self.persist_settings_if_changed();
                Task::none()
            }
            RibbonMsg::CenteredChanged(centered) => {
                self.ribbon.set_centered(centered);
                self.save_config();
                Task::none()
            }
            RibbonMsg::WheelTabsChanged(on) => {
                self.ribbon.set_wheel_switches_tabs(on);
                self.save_config();
                Task::none()
            }
            RibbonMsg::AnimatedTipsChanged(on) => {
                self.ribbon.set_animated_tips(on);
                self.save_config();
                Task::none()
            }
            RibbonMsg::KeyTip(input) => self.on_keytip(input),
            // `Ribbon::edit` applied the rest.
            _ => Task::none(),
        }
    }

    fn on_ribbon_text_find_submit(&mut self) -> Task<Message> {
        let search = self.ribbon.text_find.trim().to_string();
        if search.is_empty() {
            return Task::none();
        }
        self.find_text_from_ribbon(search)
    }

    /// Annotate > Dimensions: DIMLAYER picked (empty: Use Current).
    fn on_ribbon_dim_layer(&mut self, layer: String) -> Task<Message> {
        self.ribbon.close_dropdown();
        let value = if layer.is_empty() {
            ".".to_string()
        } else {
            layer
        };
        self.dispatch_command(&format!("DIMLAYER {value}"))
    }

    /// Annotate > Leaders: MLEADERLAYER picked (empty: Use Current).
    fn on_ribbon_m_leader_layer(&mut self, layer: String) -> Task<Message> {
        self.ribbon.close_dropdown();
        let value = if layer.is_empty() {
            ".".to_string()
        } else {
            layer
        };
        self.dispatch_command(&format!("MLEADERLAYER {value}"))
    }

    /// Annotate > Centerlines: CENTERLAYER picked (empty: Use Current).
    fn on_ribbon_center_layer(&mut self, layer: String) -> Task<Message> {
        self.ribbon.close_dropdown();
        let value = if layer.is_empty() {
            ".".to_string()
        } else {
            layer
        };
        self.dispatch_command(&format!("CENTERLAYER {value}"))
    }

    /// Annotate > Text slide-out: TEXTLAYER picked (empty: Use Current).
    fn on_ribbon_text_layer(&mut self, layer: String) -> Task<Message> {
        self.ribbon.close_dropdown();
        let value = if layer.is_empty() {
            ".".to_string()
        } else {
            layer
        };
        self.dispatch_command(&format!("TEXTLAYER {value}"))
    }

    /// Put this command on the My Tools tab, or take it off the user's
    /// panels (handled by the app: the customization file changes).
    fn on_ribbon_my_tools_toggle(&mut self, command: String) -> Task<Message> {
        let title = crate::tr!("cui", "new-panel-title", n = 1);
        self.edit_cui(|user, resolved| {
            crate::ui::cui::edit_ribbon::toggle_my_tools(user, resolved, &command, &title)
        });
        Task::none()
    }

    /// Put this list on the My Tools tab, or take it off the user's panels.
    fn on_ribbon_my_tools_control(&mut self, kind: crate::ui::cui::ControlKind) -> Task<Message> {
        let title = crate::tr!("cui", "new-panel-title", n = 1);
        self.edit_cui(|user, resolved| {
            crate::ui::cui::edit_ribbon::toggle_my_tools_control(
                user, resolved, kind, &title,
            )
        });
        Task::none()
    }

    fn on_ribbon_text_height_submit(&mut self) -> Task<Message> {
        self.ribbon.text_height_editing = false;
        let i = self.active_tab;
        // The text shown is rounded to LUPREC: Enter on it keeps the
        // exact height.
        let shown = crate::modules::annotate::text_height_label(
            &self.tabs[i].scene.session.document.header,
        );
        if self.ribbon.text_height == shown {
            return Task::none();
        }
        // TEXTSIZE is a length in the drawing's unit (`2.5mm`, `=5/2`).
        match crate::entities::common::parse_typed_length(&self.ribbon.text_height) {
            Some(height) if height.is_finite() && height > 0.0 => {
                if (self.tabs[i].scene.session.document.header.text_height - height).abs()
                    > 1e-12
                {
                    self.tabs[i].scene.session.document.header.text_height = height;
                    self.tabs[i].dirty = true;
                }
            }
            _ => self
                .command_line
                .push_rejection(crate::t!("Cannot set TEXTSIZE to that value.").as_ref()),
        }
        self.sync_frame_dropdown();
        Task::none()
    }

    /// User selected a style from a style combobox in the ribbon: the
    /// selected objects it is for take it, else it becomes current.
    fn on_ribbon_style_picked(
        &mut self,
        key: crate::modules::StyleKey,
        name: String,
    ) -> Task<Message> {
        self.ribbon.close_dropdown();
        if self.pointer_pulses.properties_refresh_pending == Some(self.active_tab) {
            self.refresh_properties();
        }
        self.sync_ribbon_property_styles();
        let selected = self.ribbon.property_style_selection.as_ref();
        if !selected.is_some_and(|(selected, _)| *selected == key) {
            return self.on_ribbon_style_changed(key, name);
        }
        let field = match key {
            crate::modules::StyleKey::TextStyle => "style",
            crate::modules::StyleKey::DimStyle => "style_name",
            crate::modules::StyleKey::MLeaderStyle => "mleader_style",
            // No selection sets the table style list.
            crate::modules::StyleKey::TableStyle => return Task::none(),
        };
        self.on_prop_geom_choice_changed(field, name)
    }

    /// Open Customize User Interface (CUI).
    fn on_ribbon_customize_open(&mut self) -> Task<Message> {
        let panel = self.ribbon.active_user_panel();
        let task =
            self.open_customize_at(crate::ui::window::cui_editor::Node::RibbonPanels);
        if let Some(alias) = panel {
            let _ = self.update_cui_editor(crate::ui::window::cui_editor::Msg::Ribbon(
                crate::ui::window::cui_editor::ribbon::RibbonEdit::Select(
                    crate::ui::window::cui_editor::TreeTarget::RibbonPanel(alias),
                ),
            ));
            // Picked as a press on its row would, but no button is
            // down: no drag starts.
            if let Some(state) = self.cui_editor.as_mut() {
                state.drag = None;
            }
        }
        task
    }
}

// ── keytips ──
// Ribbon key tips: a lone Alt opens them, typed codes walk the ribbon and Esc goes back one level.

impl OpenCADStudio {
    pub(in crate::app) fn on_keytip(&mut self, input: KeyTipInput) -> Task<Message> {
        match input {
            KeyTipInput::AltTap if self.ribbon.keytips_active() => self.hide_keytips(),
            KeyTipInput::AltTap => {
                let i = self.active_tab;
                // The Start tab has no drawing for the ribbon or the Quick
                // Access Toolbar, so no key tips either.
                if self.tabs[i].is_start
                    || self.active_modal.is_some()
                    || self.clean_screen_saved.clean_screen
                    || (self.prefs.ribbon_closed && !self.prefs.show_menu_bar)
                    || self.tabs[i].active_cmd.is_some()
                    || self.tabs[i].suspended_cmd.is_some()
                    || self.control.get_point.is_some()
                    || self.control.user_select.is_some()
                {
                    return Task::none();
                }
                // A focused field other than the command line keeps Alt.
                iced::advanced::widget::operate(
                    iced::advanced::widget::operation::focusable::count(),
                )
                .then(|count| {
                    if count.focused.is_none() {
                        return Task::done(Message::Ribbon(RibbonMsg::KeyTip(KeyTipInput::Open {
                            refocus: false,
                        })));
                    }
                    iced::widget::operation::is_focused(iced::widget::Id::new(
                        crate::ui::command_line::CMD_INPUT_ID,
                    ))
                    .map(|command_line| {
                        if command_line {
                            Message::Ribbon(RibbonMsg::KeyTip(KeyTipInput::Open { refocus: true }))
                        } else {
                            Message::Noop
                        }
                    })
                })
            }
            KeyTipInput::Open { .. } if self.tabs[self.active_tab].is_start => Task::none(),
            KeyTipInput::Open { refocus } => {
                self.ribbon.show_keytips_on(
                    refocus,
                    !self.prefs.ribbon_closed,
                    self.prefs.show_menu_bar,
                );
                // Typed codes must not reach the command line.
                if refocus {
                    self.unfocus_widgets()
                } else {
                    Task::none()
                }
            }
            KeyTipInput::Hide => self.hide_keytips(),
            KeyTipInput::Escape => {
                if self.ribbon.keytip_escape() {
                    Task::none()
                } else {
                    self.hide_keytips()
                }
            }
            KeyTipInput::Char(_) | KeyTipInput::Enter => {
                let ch = match &input {
                    KeyTipInput::Char(ch) => Some(ch.as_str()),
                    _ => None,
                };
                match self.ribbon.keytip_type(ch) {
                    KeyTipStep::Ignore | KeyTipStep::Stay => Task::none(),
                    KeyTipStep::Open(message) => self.update(message),
                    KeyTipStep::Run(message) => {
                        let refocus = self.hide_keytips();
                        Task::batch([refocus, self.update(message)])
                    }
                }
            }
        }
    }

    /// Close the key tips, returning the focus to the command line if it had
    /// it.
    pub(in crate::app) fn hide_keytips(&mut self) -> Task<Message> {
        if self.ribbon.hide_keytips() {
            self.focus_cmd_input()
        } else {
            Task::none()
        }
    }
}

// ── layout_manager ──
// How the application handles `LayoutManagerMsg`, the messages of `crate::ui::window::layout_manager`.

impl OpenCADStudio {
    pub(super) fn update_layout_manager(&mut self, msg: LayoutManagerMsg) -> Task<Message> {
        match msg {
            LayoutManagerMsg::Open => self.on_layout_manager_open(),
            LayoutManagerMsg::Close => {
                self.close_active_modal();
                Task::none()
            }
            LayoutManagerMsg::Select(name) => {
                self.layout_ui.layout_manager_keys.active = true;
                self.layout_ui.layout_manager_rename_buf = if name == "Model" {
                    String::new()
                } else {
                    name.clone()
                };
                self.layout_ui.layout_manager_selected = name;
                Task::none()
            }
            LayoutManagerMsg::ListScrolled(view) => {
                self.layout_ui.layout_manager_keys.view = Some(view);
                Task::none()
            }
            LayoutManagerMsg::RenameBuf(s) => {
                self.layout_ui.layout_manager_keys.active = false;
                self.layout_ui.layout_manager_rename_buf = s;
                Task::none()
            }
            LayoutManagerMsg::RenameCommit => self.on_layout_manager_rename_commit(),
            LayoutManagerMsg::New => self.on_layout_manager_new(),
            LayoutManagerMsg::Delete => self.on_layout_manager_delete(),
            LayoutManagerMsg::MoveLeft => self.on_layout_manager_move_left(),
            LayoutManagerMsg::MoveRight => self.on_layout_manager_move_right(),
            LayoutManagerMsg::SetCurrent => {
                let name = self.layout_ui.layout_manager_selected.clone();
                let task = self.on_layout_switch(name.clone());
                if self.tabs[self.active_tab].scene.session.current_layout == name {
                    self.command_line
                        .push_output(crate::tf!("Switched to layout '{name}'.").as_ref());
                }
                task
            }
        }
    }

    fn on_layout_manager_open(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].is_start {
            self.command_line.push_info(
                crate::t!("Open or create a drawing to manage layouts.").as_ref(),
            );
            return Task::none();
        }
        let current = self.tabs[i].scene.session.current_layout.clone();
        self.layout_ui.layout_manager_selected = current.clone();
        self.layout_ui.layout_manager_rename_buf = if current == "Model" {
            String::new()
        } else {
            current
        };
        self.layout_ui.layout_manager_keys.active = false;
        self.active_modal = Some(super::super::ModalKind::LayoutManager);
        Task::none()
    }

    fn on_layout_manager_rename_commit(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let old_name = self.layout_ui.layout_manager_selected.clone();
        let new_name = self.layout_ui.layout_manager_rename_buf.trim().to_string();
        if old_name == "Model" {
            self.command_line
                .push_error(crate::t!("Cannot rename the Model layout.").as_ref());
        } else if new_name.is_empty() {
            self.command_line
                .push_error(crate::t!("Layout name cannot be empty.").as_ref());
        } else if new_name == old_name {
            // no-op
        } else {
            self.push_undo_snapshot(i, "LAYOUT RENAME");
            self.tabs[i].scene.rename_layout(&old_name, &new_name);
            if self.tabs[i].scene.session.current_layout == old_name {
                self.tabs[i].scene.set_current_layout(new_name.clone());
            }
            self.layout_ui.layout_manager_selected = new_name.clone();
            self.tabs[i].dirty = true;
            self.command_line.push_output(
                crate::tf!("Layout renamed: '{old_name}' → '{new_name}'").as_ref(),
            );
        }
        Task::none()
    }

    fn on_layout_manager_new(&mut self) -> Task<Message> {
        let i = self.active_tab;
        if self.tabs[i].is_start {
            self.command_line
                .push_info(crate::t!("Open or create a drawing to add a layout.").as_ref());
            return Task::none();
        }
        let existing = self.tabs[i].scene.layout_names();
        let n = (1usize..)
            .find(|n| !existing.contains(&format!("Layout{n}")))
            .unwrap_or(1);
        let name = format!("Layout{n}");
        self.push_undo_snapshot(i, "LAYOUT NEW");
        match self.tabs[i].scene.add_layout(&name) {
            Ok(_) => {
                self.tabs[i].dirty = true;
                self.layout_ui.layout_manager_selected = name.clone();
                self.layout_ui.layout_manager_rename_buf = name.clone();
                self.command_line
                    .push_output(crate::tf!("Layout '{name}' created.").as_ref());
            }
            Err(e) => self
                .command_line
                .push_error(crate::tf!("LAYOUT: {e}").as_ref()),
        }
        Task::none()
    }

    fn on_layout_manager_delete(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let name = self.layout_ui.layout_manager_selected.clone();
        if name == "Model" {
            self.command_line
                .push_error(crate::t!("Cannot delete the Model layout.").as_ref());
            Task::none()
        } else {
            let deleting_current = self.tabs[i].scene.session.current_layout == name;
            let cancel_task = if deleting_current {
                self.cancel_active_command_for_space_change()
            } else {
                Task::none()
            };
            self.push_undo_snapshot(i, "LAYOUT DELETE");
            let switch_task = if deleting_current {
                self.on_layout_switch("Model".to_string())
            } else {
                Task::none()
            };
            self.tabs[i].scene.delete_layout(&name);
            self.tabs[i].dirty = true;
            self.layout_ui.layout_manager_selected = "Model".to_string();
            self.layout_ui.layout_manager_rename_buf = String::new();
            self.command_line
                .push_output(crate::tf!("Layout '{name}' deleted.").as_ref());
            Task::batch([cancel_task, switch_task])
        }
    }

    fn on_layout_manager_move_left(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let name = self.layout_ui.layout_manager_selected.clone();
        if name == "Model" {
            return Task::none();
        }
        let names = self.tabs[i].scene.layout_names();
        // Find position among paper layouts only.
        let paper: Vec<&str> = names.iter().skip(1).map(|s| s.as_str()).collect();
        if let Some(pos) = paper.iter().position(|&n| n == name) {
            if pos > 0 {
                self.push_undo_snapshot(i, "LAYOUT REORDER");
                self.tabs[i].scene.swap_layout_order(&name, paper[pos - 1]);
                self.tabs[i].dirty = true;
            }
        }
        Task::none()
    }

    fn on_layout_manager_move_right(&mut self) -> Task<Message> {
        let i = self.active_tab;
        let name = self.layout_ui.layout_manager_selected.clone();
        if name == "Model" {
            return Task::none();
        }
        let names = self.tabs[i].scene.layout_names();
        let paper: Vec<&str> = names.iter().skip(1).map(|s| s.as_str()).collect();
        if let Some(pos) = paper.iter().position(|&n| n == name) {
            if pos + 1 < paper.len() {
                self.push_undo_snapshot(i, "LAYOUT REORDER");
                self.tabs[i].scene.swap_layout_order(&name, paper[pos + 1]);
                self.tabs[i].dirty = true;
            }
        }
        Task::none()
    }
}

#[cfg(test)]
mod keytips_tests {
    use crate::app::OpenCADStudio;
    use crate::ui::ribbon::KeyTipInput;

    #[test]
    fn no_key_tips_on_the_start_tab() {
        let mut app = OpenCADStudio::new_for_test();
        assert!(app.tabs[app.active_tab].is_start);
        let _ = app.on_keytip(KeyTipInput::AltTap);
        let _ = app.on_keytip(KeyTipInput::Open { refocus: false });
        assert!(!app.ribbon.keytips_active());

        // With a drawing they open.
        app.automation_op(r#"{"op":"new"}"#);
        assert!(!app.tabs[app.active_tab].is_start);
        let _ = app.on_keytip(KeyTipInput::Open { refocus: false });
        let opened = app.ribbon.keytips_active();
        // Key tips are process-wide: close them before asserting, or other
        // tests' keys go to them.
        let _ = app.on_keytip(KeyTipInput::Hide);
        assert!(opened);
        assert!(!app.ribbon.keytips_active());
    }
}
