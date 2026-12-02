//! How the application handles `StatusBarMsg`, the messages of `crate::ui::messages`.

use super::*;
use crate::ui::messages::StatusBarMsg;

impl OpenCADStudio {
    pub(super) fn update_status_bar(&mut self, msg: StatusBarMsg) -> Task<Message> {
        match msg {
            // ── Snap / mode toggles ───────────────────────────────────────
            StatusBarMsg::ToggleSnapEnabled => {
                self.snapper.toggle_global();
                self.sync_vport_display(self.active_tab);
                self.persist_settings_if_changed();
                Task::none()
            }
            StatusBarMsg::ToggleSnap3dEnabled => {
                self.snapper.toggle_snap3d();
                self.sync_vport_display(self.active_tab);
                Task::none()
            }
            StatusBarMsg::ToggleGridSnap => {
                self.snapper.toggle_grid_snap();
                self.sync_vport_display(self.active_tab);
                let snap_on = self.snapper.grid_snap();
                self.show_toggle_in_drafting_settings(|state| state.snap_on = snap_on);
                Task::none()
            }
            StatusBarMsg::ToggleIsometricDrafting => {
                self.prefs.isometric_drafting = !self.prefs.isometric_drafting;
                self.persist_settings_if_changed();
                Task::none()
            }
            StatusBarMsg::SetIsoPlane(plane) => {
                self.prefs.isometric_drafting = true;
                self.prefs.iso_plane = plane;
                self.persist_settings_if_changed();
                Task::none()
            }
            StatusBarMsg::CycleIsoPlane => {
                if self.prefs.isometric_drafting {
                    self.prefs.iso_plane = self.prefs.iso_plane.next();
                } else {
                    self.prefs.isometric_drafting = true;
                }
                self.command_line.push_output(
                    crate::tf!("Isometric plane: {}.", self.prefs.iso_plane.label()).as_ref(),
                );
                self.persist_settings_if_changed();
                Task::none()
            }
            StatusBarMsg::ToggleGrid => {
                self.panels_shown.show_grid ^= true;
                self.sync_vport_display(self.active_tab);
                let grid_on = self.panels_shown.show_grid;
                self.show_toggle_in_drafting_settings(|state| state.grid_on = grid_on);
                Task::none()
            }
            StatusBarMsg::ToggleOrtho => {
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
                Task::none()
            }
            StatusBarMsg::ToggleLineweightDisplay => {
                let i = self.active_tab;
                if i < self.tabs.len() {
                    let h = &mut self.tabs[i].scene.session.document.header;
                    h.lineweight_display = !h.lineweight_display;
                    // No retessellate — the wire shader reads the flag from uniforms.
                    self.tabs[i].dirty = true;
                }
                Task::none()
            }
            StatusBarMsg::CycleCoordsMode => {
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
            StatusBarMsg::TogglePolar => {
                self.prefs.polar ^= true;
                if self.prefs.polar {
                    self.drafting_settings.ortho_mode = false;
                }
                Task::none()
            }
            StatusBarMsg::ToggleDynInput => {
                self.set_dyn_input(!self.prefs.dyn_input);
                Task::none()
            }
            StatusBarMsg::ToggleOTrack => {
                self.snapper.otrack_enabled ^= true;
                if !self.snapper.otrack_enabled {
                    self.snapper.clear_tracking();
                    self.otrack.otrack_active = None;
                    self.otrack.otrack_cross = None;
                    self.otrack.otrack_kind = None;
                }
                Task::none()
            }
            StatusBarMsg::SetPolarAngle(deg) => {
                self.prefs.polar_increment_deg = deg;
                self.prefs.polar = true;
                self.drafting_settings.ortho_mode = false;
                self.status_ui.polar_popup_open = false;
                Task::none()
            }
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
            StatusBarMsg::SetAnnotationScale(scale) => {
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
            StatusBarMsg::SetViewportScale(scale) => {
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
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let previous = tab.scene.displayed_annotation_scale_handle();
                    if let Some(handle) = tab.scene.set_viewport_scale_named(&scale) {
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
            StatusBarMsg::ToggleAnnotationVisibility => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    let value = !tab.scene.annotation_all_visible();
                    tab.scene.set_annotation_all_visible(value);
                    tab.dirty = true;
                }
                Task::none()
            }
            StatusBarMsg::ToggleAnnotationAutoAdd => {
                self.anno_scale.annotation_auto_scale = match self.anno_scale.annotation_auto_scale {
                    0 => 4,
                    value => -value,
                };
                Task::none()
            }
            StatusBarMsg::ToggleViewportLock => {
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
            StatusBarMsg::ToggleScalePopup => {
                self.scale_list.scale_popup_open ^= true;
                Task::none()
            }
            StatusBarMsg::CloseScalePopup => {
                self.scale_list.scale_popup_open = false;
                Task::none()
            }
            StatusBarMsg::ToggleLayoutList => {
                if self.tabs[self.active_tab].is_start {
                    self.layout_ui.layout_list_open = false;
                    return Task::none();
                }
                self.layout_ui.layout_list_open ^= true;
                Task::none()
            }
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
            StatusBarMsg::ToggleStatusPill(pill) => {
                // Keep the menu open so several pills can be toggled in a row.
                self.status_ui.statusbar_config.toggle(pill);
                self.save_config();
                Task::none()
            }
            StatusBarMsg::ToggleTransparencyDisplay => {
                let i = self.active_tab;
                if i < self.tabs.len() {
                    // No retessellate — the wire shader reads the flag from uniforms.
                    self.tabs[i].scene.display_settings.transparency_display ^= true;
                }
                Task::none()
            }
            StatusBarMsg::ToggleQuickProperties => {
                self.prefs.quick_properties ^= true;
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
            StatusBarMsg::ToggleSelectionCycling => {
                self.toggle_selection_cycling(self.selection_ui.selection_cycling <= 0);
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
            StatusBarMsg::ToggleSelectionFilterType(name) => {
                let f = &mut self.tabs[self.active_tab].scene.session.selection_set.selection_filter;
                if !f.remove(&name) {
                    f.insert(name);
                }
                Task::none()
            }
            StatusBarMsg::ToggleUnitsPopup => {
                self.status_ui.units_popup_open ^= true;
                Task::none()
            }
            StatusBarMsg::CloseUnitsPopup => {
                self.status_ui.units_popup_open = false;
                Task::none()
            }
            StatusBarMsg::SetLinearFormat(code) => {
                self.status_ui.units_popup_open = false;
                let i = self.active_tab;
                if self.tabs[i].scene.session.document.header.linear_unit_format == code {
                    return Task::none();
                }
                // Every displayed length is written through this, so the whole
                // drawing re-reads at once — no geometry moves, only the way it
                // is written down.
                self.push_undo_snapshot(i, "LUNITS");
                self.tabs[i].scene.session.document.header.linear_unit_format = code;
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
            StatusBarMsg::SetDrawingUnits(code) => {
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
                let lunits = self.tabs[i].scene.session.document.header.linear_unit_format;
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
            StatusBarMsg::ToggleSnapPopup => {
                if self.active_modal == Some(super::super::ModalKind::DraftingSettings) {
                    if !self.drafting_settings.drafting_settings_close_confirm && self.drafting_settings_dirty() {
                        self.drafting_settings.drafting_settings_close_confirm = true;
                        return Task::none();
                    }
                    self.close_active_modal();
                    self.snap_ui.snap_popup_open = false;
                } else {
                    let st =
                        crate::app::drafting_settings::drafting_settings_from_app(self);
                    self.drafting_settings.drafting_settings_saved = Some(st.clone());
                    self.drafting_settings.drafting_settings_state = Some(st);
                    self.drafting_settings.drafting_settings_close_confirm = false;
                    self.active_modal = Some(super::super::ModalKind::DraftingSettings);
                    self.snap_ui.snap_popup_open = true;
                }
                Task::none()
            }
            StatusBarMsg::CloseSnapPopup => {
                self.snap_ui.snap_popup_open = false;
                if self.active_modal == Some(super::super::ModalKind::DraftingSettings) {
                    self.close_active_modal();
                }
                Task::none()
            }
            StatusBarMsg::ToggleDynamicUcs => {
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
    }
}
