//! How the application handles `PluginPanelMsg`, the messages of `crate::ui::window::plugin_panel`.

use super::*;
use crate::ui::window::plugin_panel::PluginPanelMsg;

impl OpenCADStudio {
    pub(super) fn update_plugin_panel(&mut self, msg: PluginPanelMsg) -> Task<Message> {
        let msg = match crate::ui::window::plugin_panel::edit_panels(&mut self.plugin_panels, msg) {
            Ok(Some(event)) => {
                crate::plugin::v4_support::publish_panel_action(
                    event.panel,
                    event.control,
                    event.action.to_string(),
                    event.value,
                );
                return Task::none();
            }
            Ok(None) => return Task::none(),
            Err(msg) => msg,
        };
        match msg {
            PluginPanelMsg::ButtonClick(panel_id, control_id, action) => {
                let action_str = action.unwrap_or_default();
                let lower = action_str.to_ascii_lowercase();

                // 1. Built-in keywords
                if lower == "close" || lower == "hide" {
                    if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                        panel.visible = false;
                    }
                    return Task::none();
                } else if lower == "clear" {
                    if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                        for rows in panel.table_values.values_mut() {
                            rows.clear();
                        }
                    }
                    crate::plugin::v4_support::publish_panel_action(
                        panel_id,
                        control_id,
                        "clear".to_string(),
                        None,
                    );
                    return Task::none();
                } else if lower == "reset" {
                    if let Some(panel) = self.plugin_panels.get_mut(&panel_id) {
                        let def = panel.def.clone();
                        let owner = panel.owner_plugin_id.clone();
                        *panel = crate::ui::window::plugin_panel::PluginPanelState::from_def(def);
                        panel.owner_plugin_id = owner;
                    }
                    crate::plugin::v4_support::publish_panel_action(
                        panel_id,
                        control_id,
                        "reset".to_string(),
                        None,
                    );
                    return Task::none();
                }

                // 2. Direct CAD command
                if !action_str.is_empty() {
                    return self.dispatch_command(&action_str);
                }

                // 3. Otherwise broadcast as a button click event to plugin
                crate::plugin::v4_support::publish_panel_action(
                    panel_id,
                    control_id,
                    "click".to_string(),
                    None,
                );
                Task::none()
            }
            PluginPanelMsg::FilePick(panel_id, control_id) => {
                use crate::ui::window::plugin_dialog::{pick_path, pick_target, PickTarget};
                // A panel's file field opens files without a filter, as
                // before; its folder field the folder dialog.
                let panel = self.plugin_panels.get(&panel_id);
                let folder = panel.is_some_and(|p| {
                    pick_target(&p.def.controls, &control_id) == Some(PickTarget::Folder)
                });
                let target = if folder {
                    PickTarget::Folder
                } else {
                    PickTarget::File {
                        save: false,
                        extensions: Vec::new(),
                    }
                };
                let start = panel
                    .and_then(|p| p.file_values.get(&control_id))
                    .map(std::path::PathBuf::from);
                let pid = panel_id.clone();
                let cid = control_id.clone();
                iced::Task::perform(pick_path(target, start), move |path| {
                    Message::PluginPanel(PluginPanelMsg::FilePicked(pid, cid, path))
                })
            }
            PluginPanelMsg::Date(panel_id, control_id, msg) => {
                let Some(panel) = self.plugin_panels.get_mut(&panel_id) else {
                    return Task::none();
                };
                if msg == crate::ui::window::date_field::DateMsg::Close
                    && panel
                        .open_calendar
                        .as_ref()
                        .is_some_and(|(o, _, _)| *o == control_id)
                {
                    self.start_page.calendar_dismissed = Some(iced::time::Instant::now());
                }
                let Some(panel) = self.plugin_panels.get_mut(&panel_id) else {
                    return Task::none();
                };
                let controls = panel.def.controls.clone();
                if let Some(picked) = crate::ui::window::date_field::step(
                    &mut panel.open_calendar,
                    &mut panel.text_values,
                    &controls,
                    &control_id,
                    msg,
                ) {
                    crate::plugin::v4_support::publish_panel_action(
                        panel_id,
                        control_id,
                        "pick".to_string(),
                        Some(ocs_plugin_api::dialog::DialogValue::Text(picked)),
                    );
                }
                Task::none()
            }
            PluginPanelMsg::SurfacePointer {
                owner,
                panel,
                pointer,
                element,
                pos,
            } => {
                // The router owns the semantics (click vs drag, coalescing,
                // settle/cancel). Delivery is owner-targeted and
                // best-effort — the same law as every v4 notification.
                // Desktop-only: the web runtime has no plugin host, so its
                // routed events simply die here (honest no-op — the paired
                // stub convention; no scene surface can exist on web).
                let routed =
                    self.panel_event_router
                        .on_pointer(&panel, pointer, element, pos);
                #[cfg(not(target_arch = "wasm32"))]
                for ev in routed {
                    crate::plugin::v4_support::publish_surface_event_to_plugin(
                        &owner, ev.panel_id, ev.sequence, ev.event,
                    );
                }
                #[cfg(target_arch = "wasm32")]
                let _ = (owner, routed);
                Task::none()
            }
            PluginPanelMsg::WidgetNodeActivated {
                owner,
                panel,
                node,
            } => {
                // Activation is the one widget gesture the plugin needs:
                // best-effort, owner-targeted, sequence-identified.
                let routed = self.panel_event_router.on_node_activated(&panel, node);
                #[cfg(not(target_arch = "wasm32"))]
                crate::plugin::v4_support::publish_surface_event_to_plugin(
                    &owner, routed.panel_id, routed.sequence, routed.event,
                );
                #[cfg(target_arch = "wasm32")]
                let _ = (owner, routed);
                Task::none()
            }
            PluginPanelMsg::WidgetExpandToggled {
                owner,
                panel,
                node,
            } => {
                // Host-local toggle; ONLY expanding an `Unloaded` row
                // notifies the plugin — it is the data source for those
                // children (lazy expansion, finding F4).
                let children = self
                    .panel_surfaces
                    .widget(&owner, &panel)
                    .and_then(|surface| surface.rows.get(&node))
                    .map(|row| row.children.clone());
                let ui = self.plugin_ui.panel_widget_ui.entry(panel.clone()).or_default();
                let notify = match children.as_ref() {
                    Some(children) => ui.toggle_expanded(node, children),
                    None => false,
                };
                if notify {
                    let routed = self.panel_event_router.on_node_expanded(&panel, node);
                    #[cfg(not(target_arch = "wasm32"))]
                    crate::plugin::v4_support::publish_surface_event_to_plugin(
                        &owner, routed.panel_id, routed.sequence, routed.event,
                    );
                    #[cfg(target_arch = "wasm32")]
                    let _ = routed;
                }
                Task::none()
            }
            PluginPanelMsg::TableCellDraft {
                owner,
                panel,
                row,
                column,
                text,
            } => {
                // Host-local draft state; the stored table is untouched.
                self.plugin_ui.panel_table_ui
                    .entry(panel.clone())
                    .or_default()
                    .set_draft(row, column, text);
                let _ = owner;
                Task::none()
            }
            PluginPanelMsg::TableCellSelected { owner, panel, row, column } => {
                self.plugin_ui.panel_table_ui
                    .entry(panel.clone())
                    .or_default()
                    .select((row, column));
                let _ = owner;
                Task::none()
            }
            PluginPanelMsg::TableCellCommitted {
                owner,
                panel,
                row,
                column,
            } => {
                // Typed-commit rule: the edited value takes the existing
                // cell's type; a failed parse keeps the draft. A commit
                // notifies the plugin (best-effort, owner-targeted) — the
                // plugin stays the data authority and canonicalizes with
                // its own table patch.
                let stored = self
                    .panel_surfaces
                    .table(&owner, &panel)
                    .and_then(|surface| {
                        let index = surface.columns.iter().position(|c| c.id == column)?;
                        surface
                            .rows
                            .get(&row)
                            .and_then(|cells| cells.get(index))
                            .cloned()
                    });
                let value = self
                    .plugin_ui.panel_table_ui
                    .entry(panel.clone())
                    .or_default()
                    .commit_draft(row, column, stored.as_ref());
                if let Ok(value) = value {
                    let routed = self
                        .panel_event_router
                        .on_cell_edited(&panel, row, column, value);
                    #[cfg(not(target_arch = "wasm32"))]
                    crate::plugin::v4_support::publish_surface_event_to_plugin(
                        &owner, routed.panel_id, routed.sequence, routed.event,
                    );
                    #[cfg(target_arch = "wasm32")]
                    let _ = routed;
                }
                Task::none()
            }
            // `edit_panels` applied the rest.
            _ => Task::none(),
        }
    }
}
