use super::interactive::PluginInteractiveAdapter;
use super::validation::resolve_toggle_panel_id;
use super::*;

/// The stable contract a plugin's `dispatch` sees. Each method forwards to the
/// inherent `HostSession` method of the same name (inherent methods take
/// resolution priority, so this is plain delegation, not recursion). The
/// per-tab plugin-state accessors expose the raw `Any` box; the typed
/// `ocs_plugin_api::host::plugin_state*` helpers wrap them.
impl HostApi for HostSession<'_> {
    fn tab_index(&self) -> usize {
        self.tab_index()
    }
    fn document(&self) -> &Document {
        self.document()
    }
    fn document_mut(&mut self) -> &mut Document {
        self.document_mut()
    }
    fn add_entity(&mut self, entity: EntityType) -> Handle {
        self.add_entity(entity)
    }
    fn add_entities(&mut self, entities: Vec<EntityType>) -> Vec<Handle> {
        self.add_entities(entities)
    }
    fn update_entity(&mut self, entity: EntityType) -> bool {
        self.update_entity(entity)
    }
    fn update_entities_transaction(
        &mut self,
        label: &str,
        entities: Vec<EntityType>,
    ) -> Result<(), String> {
        self.update_entities_transaction(label, entities)
    }
    fn selection(&self) -> Vec<Handle> {
        self.selection()
    }
    fn set_selection(&mut self, handles: &[Handle]) -> Result<(), String> {
        self.set_selection(handles)
    }
    fn solid_operation(
        &mut self,
        operation: ocs_plugin_api::host::SolidOperation,
    ) -> Result<Handle, String> {
        self.solid_operation(operation)
    }
    fn remove_entity(&mut self, handle: Handle) -> bool {
        self.remove_entity(handle)
    }
    fn bump_geometry(&mut self) {
        self.bump_geometry()
    }
    fn read_record(&self, handle: Handle, app_name: &str) -> Option<&ExtendedDataRecord> {
        self.read_record(handle, app_name)
    }
    fn write_record(&mut self, handle: Handle, record: ExtendedDataRecord) -> bool {
        self.write_record(handle, record)
    }
    fn remove_record(&mut self, handle: Handle, app_name: &str) -> bool {
        self.remove_record(handle, app_name)
    }
    fn push_undo(&mut self, label: &str) {
        self.push_undo(label)
    }
    fn check_undo_group_owner(&self, plugin_id: &str) -> Result<(), String> {
        self.check_undo_group_owner(plugin_id)
    }
    fn begin_undo_group(&mut self, label: &str) {
        self.begin_undo_group(label)
    }
    fn end_undo_group(&mut self) {
        self.end_undo_group();
        if self.step_lent() {
            return;
        }
        // The group closed (a step landed or the closing dropped an empty
        // one): its registry entry goes with it, so a new group on this tab
        // never inherits an old binding or identifier.
        crate::plugin::writes::op_group_closed(self);
    }
    fn begin_undo_group_for_plugin(&mut self, plugin_id: &str, label: &str) {
        self.begin_undo_group(label);
        if !self.step_lent() {
            crate::plugin::writes::op_group_opened(Some(plugin_id), self);
        }
    }
    fn begin_undo_group_joining(&mut self, label: &str, tab_id: u64, version: u64) {
        self.begin_undo_group_joining(label, tab_id, version)
    }
    fn begin_undo_group_joining_for_plugin(
        &mut self,
        plugin_id: &str,
        label: &str,
        tab_id: u64,
        version: u64,
    ) {
        self.begin_undo_group_joining(label, tab_id, version);
        if !self.step_lent() {
            crate::plugin::writes::op_group_opened(Some(plugin_id), self);
        }
    }
    fn close_plugin_undo_groups(&mut self, plugin_id: &str) {
        self.op_close_owned_group(plugin_id)
    }
    fn query_entities(&mut self, query: &str) -> Result<ocs_plugin_api::host::EntityPage, String> {
        self.query_entities(query)
    }
    fn set_dirty(&mut self) {
        self.set_dirty()
    }
    fn push_info(&mut self, msg: &str) {
        self.push_info(msg)
    }
    fn push_output(&mut self, msg: &str) {
        self.push_output(msg)
    }
    fn push_error(&mut self, msg: &str) {
        self.push_error(msg)
    }
    fn start_interactive(&mut self, command: Box<dyn ocs_plugin_api::host::InteractiveCommand>) {
        let dialog = command.modal_dialog();
        self.app.tabs[self.tab].active_cmd =
            Some(Box::new(PluginInteractiveAdapter::new(command)));
        self.app.sync_plugin_drafting_base(self.tab);
        if let Some(def) = dialog {
            self.app.open_plugin_dialog_on_tab(self.tab, def, None);
        }
    }
    fn plugin_state_any(&self, plugin_id: &str) -> Option<&(dyn Any + Send + Sync)> {
        self.app.tabs[self.tab]
            .plugin_state
            .get(plugin_id)
            .map(|b| b.as_ref())
    }
    fn plugin_state_any_mut(&mut self, plugin_id: &str) -> Option<&mut (dyn Any + Send + Sync)> {
        self.app.tabs[self.tab]
            .plugin_state
            .get_mut(plugin_id)
            .map(|b| b.as_mut())
    }
    fn ensure_plugin_state_any(
        &mut self,
        plugin_id: &'static str,
        init: &mut dyn FnMut() -> Box<dyn Any + Send + Sync>,
    ) -> Option<&mut (dyn Any + Send + Sync)> {
        Some(
            self.app.tabs[self.tab]
                .plugin_state
                .entry(plugin_id)
                .or_insert_with(|| init())
                .as_mut(),
        )
    }
    fn document_reader(&self) -> Box<dyn ocs_plugin_api::host::DocumentReader + '_> {
        Box::new(ocs_plugin_api::host::CadDocumentReader(self.document()))
    }
    fn document_view(&mut self) -> Option<ocs_plugin_api::shm::DocumentViewInfo> {
        self.document_view()
    }
    fn tab_id(&self) -> u64 {
        self.tab_id()
    }
    fn document_path(&self, tab_id: u64) -> Option<std::path::PathBuf> {
        self.document_path(tab_id)
    }
    fn system_variable(&self, name: &str) -> Option<HostSettingValue> {
        self.system_variable(name)
    }
    fn read_system_variable(&mut self, name: &str) -> Option<HostSettingValue> {
        self.read_system_variable(name)
    }
    fn set_system_variable(
        &mut self,
        name: &str,
        value: HostSettingValue,
    ) -> Result<HostSettingValue, String> {
        self.set_system_variable(name, value)
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn document_view_v4(&mut self, tab_id: u64) -> Option<ocs_plugin_api::shm::DocumentViewInfo> {
        self.document_view_v4(tab_id)
    }
    #[cfg(not(target_arch = "wasm32"))]
    fn close_document_view_v4(&mut self, tab_id: u64) {
        self.close_document_view_v4(tab_id)
    }
    fn add_layer(&mut self, config: ocs_plugin_api::host::LayerConfig) -> Option<Handle> {
        self.add_layer(config)
    }
    fn modify_layer(&mut self, config: ocs_plugin_api::host::LayerConfig) -> bool {
        self.modify_layer(config)
    }
    fn execute_command(&mut self, cmd: &str) -> bool {
        self.execute_command(cmd)
    }
    fn table_operation(
        &mut self,
        operation: ocs_plugin_api::host::TableOperation,
    ) -> Result<Handle, String> {
        self.table_operation(operation)
    }
    fn run_command(
        &mut self,
        request: ocs_plugin_api::host::CommandRequest,
    ) -> Result<ocs_plugin_api::host::CommandOutcome, String> {
        self.run_command(request)
    }
    fn create_xrecord(
        &mut self,
        dictionary_path: &[&str],
        name: &str,
        entries: Vec<ocs_plugin_api::host::XRecordEntry>,
    ) -> Result<Handle, String> {
        self.create_xrecord(dictionary_path, name, entries)
    }
    fn read_xrecord(
        &self,
        dictionary_path: &[&str],
        name: &str,
    ) -> Result<Vec<ocs_plugin_api::host::XRecordEntry>, String> {
        self.read_xrecord(dictionary_path, name)
    }
    fn update_xrecord(
        &mut self,
        dictionary_path: &[&str],
        name: &str,
        entries: Vec<ocs_plugin_api::host::XRecordEntry>,
    ) -> Result<Handle, String> {
        self.update_xrecord(dictionary_path, name, entries)
    }
    fn delete_xrecord(
        &mut self,
        dictionary_path: &[&str],
        name: &str,
    ) -> Result<ocs_plugin_api::host::XRecord, String> {
        self.delete_xrecord(dictionary_path, name)
    }
    fn list_xrecords(&self, dictionary_path: &[&str]) -> Result<Vec<String>, String> {
        self.list_xrecords(dictionary_path)
    }
    fn set_geo_location(
        &mut self,
        location: &ocs_plugin_api::host::GeoLocation,
    ) -> Result<Handle, String> {
        self.set_geo_location(location)
    }
    fn remove_geo_location(&mut self) -> Result<bool, String> {
        self.remove_geo_location()
    }
    fn xrefs(&mut self) -> Result<Vec<ocs_plugin_api::host::XrefInfo>, String> {
        Ok(self.xrefs())
    }
    fn plot_media_names(&mut self, device: &str) -> Result<Vec<String>, String> {
        use crate::output::plot_device::{cached_printer_capabilities, PlotDevice};
        // The sheets a printer reported when the plot dialog asked it; the
        // catalogue otherwise, as the plot dialog lists them.
        let printer_sheets = match PlotDevice::from_stored_name(device).0 {
            PlotDevice::Printer(name) => cached_printer_capabilities(&name)
                .map(|caps| caps.media.iter().map(|m| m.paper.canonical.to_string()).collect()),
            _ => None,
        };
        Ok(printer_sheets.unwrap_or_else(|| {
            crate::io::paper_catalog::catalog().iter().map(|p| p.canonical.to_string()).collect()
        }))
    }
    /// The op requests ride the authenticated twin of `op_invoke`: the
    /// registry dispatch gets the calling plugin's id (the transport's,
    /// never wire-carried) together with the tab session, so the write op
    /// can check the caller's capabilities and open the request's undo
    /// step. The unauthenticated `op_invoke` keeps the trait's stateless
    /// default.
    fn op_invoke_for_plugin(
        &mut self,
        plugin_id: &str,
        request: &ocs_plugin_api::ops::OpRequest,
    ) -> Result<ocs_plugin_api::ops::OpResponse, String> {
        crate::plugin::ops::invoke(
            &mut crate::plugin::ops::OpContext {
                plugin_id,
                session: self,
            },
            request,
        )
    }
    fn set_ribbon_enabled(&mut self, tool_id: &str, enabled: bool) -> bool {
        if !self.app.ribbon.has_tool(tool_id) {
            return false;
        }
        let tools = &mut self.app.tabs[self.tab].plugin_disabled_tools;
        if enabled {
            tools.remove(tool_id);
        } else {
            tools.insert(tool_id.to_owned());
        }
        true
    }
    fn set_status_text(&mut self, slot: &str, text: Option<&str>) -> bool {
        let status = &mut self.app.tabs[self.tab].plugin_status;
        match text {
            Some(text) => status.insert(slot.to_owned(), text.to_owned()),
            None => status.remove(slot),
        };
        true
    }
    fn set_reference_only(&mut self, handle: Handle, reference_only: bool) -> Result<(), String> {
        self.set_reference_only(handle, reference_only)
    }
    fn entity_grips(&self, handle: Handle) -> Result<Vec<ocs_plugin_api::host::GripInfo>, String> {
        self.entity_grips(handle)
    }
    fn grip_drag(&mut self, handle: Handle, grip_id: usize, to: [f64; 3]) -> Result<(), String> {
        self.grip_drag(handle, grip_id, to)
    }
    fn set_plugin_grips(
        &mut self,
        plugin_id: &str,
        grips: Vec<ocs_plugin_api::host::PluginGrip>,
    ) -> Result<(), String> {
        self.set_plugin_grips(plugin_id, grips)
    }
    fn set_plugin_grips_ref(
        &mut self,
        plugin_id: &str,
        grips: Vec<ocs_plugin_api::host::PluginGripDecl>,
    ) -> Result<(), String> {
        self.set_plugin_grips_ref(plugin_id, grips)
    }
    fn set_plugin_grips_based(
        &mut self,
        plugin_id: &str,
        grips: Vec<ocs_plugin_api::host::PluginGripBased>,
    ) -> Result<(), String> {
        self.set_plugin_grips_based(plugin_id, grips)
    }
    fn set_draw_order(
        &mut self,
        handles: &[Handle],
        placement: ocs_plugin_api::host::DrawOrderPlacement,
    ) -> Result<(), String> {
        self.set_draw_order(handles, placement)
    }
    fn set_selection_properties_for_plugin(
        &mut self,
        plugin_id: &str,
        tab_id: u64,
        revision: u64,
        sections: Vec<ocs_plugin_api::host::PropertySection>,
    ) -> bool {
        self.set_selection_properties_for_plugin(plugin_id, tab_id, revision, sections)
    }
    fn set_editable_selection_properties_for_plugin(
        &mut self,
        plugin_id: &str,
        tab_id: u64,
        revision: u64,
        sections: Vec<ocs_plugin_api::host::EditablePropertySection>,
    ) -> bool {
        self.set_editable_selection_properties_for_plugin(plugin_id, tab_id, revision, sections)
    }
    fn set_selection_properties_layout_for_plugin(
        &mut self,
        plugin_id: &str,
        tab_id: u64,
        revision: u64,
        layout: ocs_plugin_api::host::SelectionPropertiesLayout,
    ) -> bool {
        self.set_selection_properties_layout_for_plugin(plugin_id, tab_id, revision, layout)
    }
    fn set_map_sources_for_plugin(
        &mut self,
        plugin_id: &str,
        tab_id: u64,
        sources: Vec<ocs_plugin_api::live_map::MapSource>,
    ) -> bool {
        use ocs_plugin_api::live_map::{MapSource, MAX_MAP_SOURCES};
        let Some(tab) = self.app.tabs.iter_mut().find(|tab| tab.id == tab_id) else {
            return false;
        };
        if sources.len() > MAX_MAP_SOURCES || !sources.iter().all(MapSource::is_usable) {
            return false;
        }
        tab.scene.live_map.set_sources(plugin_id, sources);
        true
    }
    fn add_map_tiles(
        &mut self,
        source: &str,
        tiles: Vec<ocs_plugin_api::live_map::MapTile>,
        trouble: Option<String>,
    ) -> bool {
        if tiles.len() > ocs_plugin_api::live_map::MAX_MAP_TILES {
            return false;
        }
        crate::scene::live_map::add_tiles(source, tiles, trouble);
        true
    }
    fn entities_batch(
        &self,
        handles: &[Handle],
    ) -> Result<Vec<Option<document::EntityType>>, String> {
        self.entities_batch(handles)
    }
    fn constraint_create(
        &mut self,
        constraint: ocs_plugin_api::host::PluginConstraint,
    ) -> Result<(), String> {
        self.constraint_create(constraint)
    }
    fn read_xrecords(
        &self,
        reads: &[ocs_plugin_api::host::XRecordRead],
    ) -> Result<Vec<Result<Vec<ocs_plugin_api::host::XRecordEntry>, String>>, String> {
        self.read_xrecords(reads)
    }
    fn update_xrecords(
        &mut self,
        updates: &[ocs_plugin_api::host::XRecordUpdate],
    ) -> Result<Vec<Result<Handle, String>>, String> {
        self.update_xrecords(updates)
    }
    fn list_xrecords_with_entries(
        &self,
        dictionary_path: &[&str],
    ) -> Result<Vec<(String, Vec<ocs_plugin_api::host::XRecordEntry>)>, String> {
        self.list_xrecords_with_entries(dictionary_path)
    }
    fn stage_parametric_chain(
        &mut self,
        reference_name: &str,
        chain: &ocs_plugin_api::host::ParametricChain,
        tolerance: f64,
    ) -> Result<Vec<Handle>, String> {
        self.stage_parametric_chain(reference_name, chain, tolerance)
    }
    fn sample_parametric(
        &self,
        chain: &ocs_plugin_api::host::ParametricChain,
        s: f64,
    ) -> Result<Option<ocs_plugin_api::host::ParametricSample>, String> {
        self.sample_parametric(chain, s)
    }
    fn register_plugin_class(
        &mut self,
        plugin_id: &str,
        class: &ocs_plugin_api::host::PluginClassDeclaration,
    ) -> Result<(), String> {
        self.register_plugin_class(plugin_id, class)
    }
    fn stage_plugin_class_instance(
        &mut self,
        plugin_id: &str,
        instance: &ocs_plugin_api::host::PluginClassInstance,
    ) -> Result<Vec<Handle>, String> {
        self.stage_plugin_class_instance(plugin_id, instance)
    }
    fn plugin_class_instance_properties(
        &self,
        handle: Handle,
    ) -> Result<Vec<ocs_plugin_api::host::PluginClassParameterRow>, String> {
        // API v14 (additive): the wire frame serves the session's own read —
        // the identity stamp resolves, the design record prints its declared
        // rows. Same-name inherent call resolution: see register_plugin_class.
        self.plugin_class_instance_properties(handle)
    }

    fn entity_bounds(&self, entity: &EntityType) -> Result<Option<([f64; 3], [f64; 3])>, String> {
        let doc = self.document();
        match entity {
            EntityType::Text(_)
            | EntityType::MText(_)
            | EntityType::AttributeEntity(_)
            | EntityType::AttributeDefinition(_) => {
                Ok(ocs_model::entities::bounds::text_entity_bounds(doc, entity))
            }
            EntityType::Ray(_) | EntityType::XLine(_) => Ok(None),
            _ => Ok(Some(ocs_model::entities::bounds::entity_bounds_in(doc, entity))),
        }
    }

    fn show_dialog(
        &mut self,
        dialog: ocs_plugin_api::dialog::DialogDef,
    ) -> ocs_plugin_api::dialog::DialogResponse {
        self.app.open_plugin_dialog_on_tab(self.tab, dialog, None);
        ocs_plugin_api::dialog::DialogResponse::Cancelled
    }
    fn show_dialog_for_plugin(
        &mut self,
        plugin_id: &str,
        dialog: ocs_plugin_api::dialog::DialogDef,
    ) -> ocs_plugin_api::dialog::DialogResponse {
        self.app
            .open_plugin_dialog_on_tab(self.tab, dialog, Some(plugin_id.to_string()));
        ocs_plugin_api::dialog::DialogResponse::Cancelled
    }
    fn register_panel(&mut self, panel: ocs_plugin_api::dialog::PanelDef) -> bool {
        let id = panel.id.clone();
        let cmd_opt = panel.command.clone();
        let num = if let Some(&existing_num) = self.app.plugins.plugin_panel_ids.get(&id) {
            existing_num
        } else {
            let by_num = &self.app.plugins.plugin_panel_by_num;
            let next_num = self
                .app
                .dock_ui
                .dock
                .plugin_panel_number(&id, |n| by_num.contains_key(&n));
            self.app.plugins.plugin_panel_ids.insert(id.clone(), next_num);
            self.app.plugins.plugin_panel_by_num.insert(next_num, id.clone());
            next_num
        };

        // A panel gets its place when it is first opened (`dock_open_at_default`);
        // registering it leaves the edges as the user has them.
        let panel_enum = crate::ui::dock::PanelId::Plugin(num);
        if let Some(w) = panel.width {
            let mut panel_settings = self.app.dock_ui.dock.settings(panel_enum);
            panel_settings.width = w;
            self.app.dock_ui.dock.panels.insert(panel_enum, panel_settings);
        }

        // Every host-paged table binding of the panel is checked before the
        // panel is registered; a binding the host cannot serve refuses the
        // registration with its reason.
        if let Err(reason) =
            crate::app::plugin_host::host_tables::validate_host_table_bindings(&panel.controls)
        {
            eprintln!("[plugin] {id}: {reason}");
            return false;
        }
        let mut state = crate::ui::window::plugin_panel::PluginPanelState::from_def(panel);
        // A panel registered again (new labels, a plugin started again in
        // another language) stays open if it was, with what the user is
        // typing in it.
        if let Some(before) = self.app.plugin_panels.remove(&id) {
            state.visible = before.visible;
            state.continue_typing(before);
        }
        self.app.plugin_panels.insert(id.clone(), state);
        // Each binding gets its empty host-side state, so the first page
        // fetch answers from the op and not from a missing entry.
        let table_ids: Vec<String> = self.app.plugin_panels[&id]
            .def
            .controls
            .iter()
            .filter_map(|control| match control {
                ocs_plugin_api::dialog::DialogControl::HostPagedTable { id, .. } => {
                    Some(id.clone())
                }
                _ => None,
            })
            .collect();
        for control_id in table_ids {
            self.app.host_table_state_entry(&id, &control_id);
        }
        self.app.panel_surfaces.remove(&id);
        // The retained projection must forget the dead scene too: a
        // re-registered panel can restart its revisions, and a stale cache
        // entry would paint the old scene at the reused revision.
        crate::ui::window::plugin_scene::forget_all_projections();

        // Pallet-menu listing is capped per edge so a plugin cannot widen
        // the palette beyond a bounded length (see docs/plugin-pallet-menu.md).
        if self.app.plugin_panels.len() > PLUGIN_PALLET_MENU_MAX_ROWS {
            eprintln!(
                "[plugin] {id}: registered beyond the {}-row pallet-menu cap; \
                 the edge (+) menu lists the first {} plugin panels only",
                PLUGIN_PALLET_MENU_MAX_ROWS, PLUGIN_PALLET_MENU_MAX_ROWS
            );
        }

        // Keep command line autocomplete updated with dynamic panel commands
        if let Some(ref c) = cmd_opt {
            let cu = c.to_uppercase();
            if !self.app.command_line.dynamic_commands.contains(&cu) {
                crate::ui::runnable::register(&cu);
                self.app.command_line.dynamic_commands.push(cu);
            }
        }
        let id_u = id.to_uppercase();
        if !self.app.command_line.dynamic_commands.contains(&id_u) {
            crate::ui::runnable::register(&id_u);
            self.app.command_line.dynamic_commands.push(id_u);
        }

        true
    }

    fn register_command_name(&mut self, name: &str) {
        let name = name.to_uppercase();
        let line = &mut self.app.command_line;
        if !line.registered_commands.contains(&name) {
            line.registered_commands.push(name.clone());
        }
        if !line.dynamic_commands.contains(&name) {
            crate::ui::runnable::register(&name);
            line.dynamic_commands.push(name);
        }
    }

    fn unregister_command_name(&mut self, name: &str) {
        let name = name.to_uppercase();
        let line = &mut self.app.command_line;
        line.registered_commands.retain(|cmd| *cmd != name);
        line.dynamic_commands.retain(|cmd| *cmd != name);
        crate::ui::runnable::unregister(&name);
    }

    fn update_panel(
        &mut self,
        panel_id: &str,
        values: std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>,
    ) -> bool {
        if let Some(panel) = self.app.plugin_panels.get_mut(panel_id) {
            panel.update_values(values);
            return true;
        }
        let lower = panel_id.to_lowercase();
        if let Some((_, panel)) = self
            .app
            .plugin_panels
            .iter_mut()
            .find(|(k, _)| k.to_lowercase() == lower)
        {
            panel.update_values(values);
            return true;
        }
        if let Some(state) = &mut self.app.plugins.plugin_dialog_state {
            if panel_id.is_empty()
                || state.def.title == panel_id
                || state.def.title.eq_ignore_ascii_case(panel_id)
            {
                state.update_values(values);
                return true;
            }
        }
        false
    }
    fn toggle_panel(&mut self, panel_id: &str, show: Option<bool>) -> bool {
        let matched_id = resolve_toggle_panel_id(self.app, panel_id);

        if let Some(ref id) = matched_id {
            if let Some(&num) = self.app.plugins.plugin_panel_ids.get(id) {
                let panel_enum = crate::ui::dock::PanelId::Plugin(num);
                let is_currently_open = self
                    .app
                    .plugin_panels
                    .get(id)
                    .map(|p| p.visible)
                    .unwrap_or(false);

                let new_visible = if let Some(s) = show {
                    s
                } else {
                    !is_currently_open
                };

                if let Some(panel) = self.app.plugin_panels.get_mut(id) {
                    panel.visible = new_visible;
                }

                if new_visible {
                    self.app.dock_open_at_default(panel_enum);
                } else {
                    let _ = self.app.dock_set_open(panel_enum, false);
                }
                return true;
            }
        }
        false
    }

    fn register_panel_for_plugin(
        &mut self,
        plugin_id: &str,
        panel: ocs_plugin_api::dialog::PanelDef,
    ) -> bool {
        if plugin_id.is_empty() || panel.id.trim().is_empty() {
            return false;
        }
        let panel_id = panel.id.clone();
        if let Some(existing) = self.app.plugin_panels.get(&panel_id) {
            if existing.owner_plugin_id.as_deref() != Some(plugin_id) {
                return false;
            }
            if existing.def == panel {
                // Re-registering an unchanged form is idempotent: do not
                // discard values, collapsed sections or focus mid-edit.
                return true;
            }
        }
        // Every host-paged table binding names the owner's read grant:
        // the page, child-row and cell reads the host serves for the
        // table spend that grant's budget like the owner's own reads. A
        // binding that names no grant, or one the host does not hold for
        // this owner on this drawing, refuses the registration with its
        // reason per table.
        if let Err(reason) =
            crate::app::plugin_host::host_tables::table_bindings_name_the_owners_grant(
                self,
                plugin_id,
                &panel.controls,
            )
        {
            eprintln!("[plugin] {panel_id}: {reason}");
            return false;
        }
        if !self.register_panel(panel) {
            return false;
        }
        if let Some(state) = self.app.plugin_panels.get_mut(&panel_id) {
            state.owner_plugin_id = Some(plugin_id.to_owned());
        } else {
            return false;
        }
        // The first page of every host-paged table is fetched at
        // registration, under the owner's identity: the plugin declares
        // the binding and the host fills it.
        let table_ids: Vec<String> = self.app.plugin_panels[&panel_id]
            .def
            .controls
            .iter()
            .filter_map(|control| match control {
                ocs_plugin_api::dialog::DialogControl::HostPagedTable { id, .. } => {
                    Some(id.clone())
                }
                _ => None,
            })
            .collect();
        for control_id in table_ids {
            self.host_table_fetch_first(plugin_id, &panel_id, &control_id);
        }
        true
    }

    /// V29: publish the panel's scene for the authenticated owner. Attachment
    /// and ownership resolve here; the store applies the revision rules and
    /// checks the owner again.
    fn panel_surface_publish_for_plugin(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        scene: ocs_plugin_api::scene::PanelScene,
    ) -> Result<ocs_plugin_api::scene::SceneRevision, ocs_plugin_api::scene::SurfaceReject> {
        let resolved = self
            .resolve_surface_panel(plugin_id, panel_id)
            .map_err(|code| ocs_plugin_api::scene::SurfaceReject {
                code,
                current_revision: None,
            })?;
        self.app.panel_surfaces.publish(plugin_id, &resolved, scene)
    }

    /// V29 (additive): publish the panel's WIDGET surface from the
    /// authenticated transport owner; the widget tier's independent
    /// revision space.
    fn panel_widget_publish_for_plugin(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        surface: ocs_plugin_api::widget::WidgetSurface,
    ) -> Result<ocs_plugin_api::widget::WidgetRevision, ocs_plugin_api::widget::WidgetReject> {
        let resolved = self
            .resolve_surface_panel(plugin_id, panel_id)
            .map_err(|code| ocs_plugin_api::widget::WidgetReject {
                code: code.into(),
                current_revision: None,
            })?;
        self.app
            .panel_surfaces
            .publish_widget(plugin_id, &resolved, surface)
    }

    /// V29 (additive): install a bounded widget page atomically from the
    /// authenticated transport owner (lazy expansion / paging).
    fn panel_surface_page_for_plugin(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        page: ocs_plugin_api::widget::WidgetPage,
    ) -> Result<ocs_plugin_api::widget::WidgetRevision, ocs_plugin_api::widget::WidgetReject> {
        let resolved = self
            .resolve_surface_panel(plugin_id, panel_id)
            .map_err(|code| ocs_plugin_api::widget::WidgetReject {
                code: code.into(),
                current_revision: None,
            })?;
        self.app
            .panel_surfaces
            .install_widget_page(plugin_id, &resolved, page)
    }

    /// V29 (additive): publish the panel's TABLE surface from the
    /// authenticated transport owner; the table tier's independent
    /// revision space.
    fn panel_table_publish_for_plugin(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        surface: ocs_plugin_api::tables::TableSurface,
    ) -> Result<ocs_plugin_api::tables::TableRevision, ocs_plugin_api::tables::TableReject> {
        let resolved = self
            .resolve_surface_panel(plugin_id, panel_id)
            .map_err(|code| ocs_plugin_api::tables::TableReject {
                code: code.into(),
                current_revision: None,
            })?;
        self.app
            .panel_surfaces
            .publish_table(plugin_id, &resolved, surface)
    }

    /// V29 (additive): patch the panel's stored TABLE atomically from
    /// the authenticated transport owner (cell/row ops).
    fn panel_surface_table_patch_for_plugin(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        patch: ocs_plugin_api::tables::TablePatch,
    ) -> Result<ocs_plugin_api::tables::TableRevision, ocs_plugin_api::tables::TableReject> {
        let resolved = self
            .resolve_surface_panel(plugin_id, panel_id)
            .map_err(|code| ocs_plugin_api::tables::TableReject {
                code: code.into(),
                current_revision: None,
            })?;
        self.app
            .panel_surfaces
            .patch_table(plugin_id, &resolved, patch)
    }

    /// V29 (additive): patch the panel's stored scene atomically from the
    /// authenticated transport owner. Same attachment/ownership
    /// resolution as publishing; the store owns structural and revision
    /// semantics and re-checks ownership.
    fn panel_surface_patch_for_plugin(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        patch: ocs_plugin_api::scene::ScenePatch,
    ) -> Result<ocs_plugin_api::scene::SceneRevision, ocs_plugin_api::scene::SurfaceReject> {
        use ocs_plugin_api::scene::SurfaceRejectCode;
        if plugin_id.is_empty() || panel_id.trim().is_empty() {
            return Err(ocs_plugin_api::scene::SurfaceReject {
                code: SurfaceRejectCode::Unattached,
                current_revision: None,
            });
        }
        let Some(resolved) = resolve_toggle_panel_id(self.app, panel_id) else {
            return Err(ocs_plugin_api::scene::SurfaceReject {
                code: SurfaceRejectCode::Unattached,
                current_revision: None,
            });
        };
        let Some(registered) = self.app.plugin_panels.get(&resolved) else {
            return Err(ocs_plugin_api::scene::SurfaceReject {
                code: SurfaceRejectCode::Unattached,
                current_revision: None,
            });
        };
        if registered.owner_plugin_id.as_deref() != Some(plugin_id) {
            return Err(ocs_plugin_api::scene::SurfaceReject {
                code: SurfaceRejectCode::OwnedByOther,
                current_revision: None,
            });
        }
        self.app.panel_surfaces.patch(plugin_id, &resolved, patch)
    }

    fn update_panel_for_plugin(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        values: std::collections::HashMap<String, ocs_plugin_api::dialog::DialogValue>,
    ) -> bool {
        if let Some(panel_id) = self.owned_panel_id(plugin_id, panel_id) {
            return self.update_panel(&panel_id, values);
        }
        // A modal dialog the plugin opened is updated in place; it is never
        // routed through `update_panel`, whose side-panel lookup by name
        // could reach another plugin's panel with the same title.
        if let Some(state) = &mut self.app.plugins.plugin_dialog_state {
            if state.plugin_id.as_deref() == Some(plugin_id)
                && (panel_id.is_empty() || state.def.title.eq_ignore_ascii_case(panel_id))
            {
                state.update_values(values);
                return true;
            }
        }
        false
    }

    /// API v51: the new `UpdatePanelValues` call carries the two direct-edit
    /// fields beside the values. An over-cap payload is refused; a dock
    /// panel the caller owns applies the values through the v7 path and
    /// stores the fields the view shows; a modal dialog the plugin opened
    /// applies the values (it has no host-paged table to show the fields
    /// with).
    fn update_panel_values_extended_for_plugin(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        values: ocs_plugin_api::dialog::UpdatePanelValues,
    ) -> bool {
        if let Err(reason) = values.check() {
            eprintln!("[plugin] {plugin_id}: update_panel refused: {reason}");
            return false;
        }
        let (values_only, cell_errors, kpis) = (
            values.values,
            values.cell_errors,
            values.kpis,
        );
        if let Some(resolved) = self.owned_panel_id(plugin_id, panel_id) {
            let applied = self.update_panel(&resolved, values_only);
            if applied {
                if let Some(panel) = self.app.plugin_panels.get_mut(&resolved) {
                    panel.cell_errors = cell_errors;
                    panel.kpis = kpis;
                }
            }
            return applied;
        }
        if let Some(state) = &mut self.app.plugins.plugin_dialog_state {
            if state.plugin_id.as_deref() == Some(plugin_id)
                && (panel_id.is_empty() || state.def.title.eq_ignore_ascii_case(panel_id))
            {
                state.update_values(values_only);
                return true;
            }
        }
        false
    }

    fn toggle_panel_for_plugin(
        &mut self,
        plugin_id: &str,
        panel_id: &str,
        show: Option<bool>,
    ) -> bool {
        let Some(panel_id) = self.owned_panel_id(plugin_id, panel_id) else {
            return false;
        };
        self.toggle_panel(&panel_id, show)
    }

    fn panel_snapshot(
        &self,
        panel_id: &str,
    ) -> Result<ocs_plugin_api::dialog::PanelSnapshot, String> {
        let Some(resolved) = resolve_toggle_panel_id(self.app, panel_id) else {
            return Err(format!("panel {panel_id:?} is not registered"));
        };
        let panel = self
            .app
            .plugin_panels
            .get(&resolved)
            .ok_or_else(|| format!("panel {panel_id:?} is not registered"))?;
        // A direct HostApi command is already executing in a document-bound
        // command context. Unlike the IPC entry point, there is no second
        // transport identity to authenticate here; the caller's command is
        // the capability. The snapshot still carries the registered owner
        // and the actual session tab for the plugin's own target checks.
        Ok(panel.snapshot(self.tab_id()))
    }

    fn panel_snapshot_for_plugin(
        &self,
        plugin_id: &str,
        panel_id: &str,
    ) -> Result<ocs_plugin_api::dialog::PanelSnapshot, String> {
        let Some(resolved) = resolve_toggle_panel_id(self.app, panel_id) else {
            return Err(format!("panel {panel_id:?} is not registered"));
        };
        let panel = self
            .app
            .plugin_panels
            .get(&resolved)
            .ok_or_else(|| format!("panel {panel_id:?} is not registered"))?;
        if panel.owner_plugin_id.as_deref() != Some(plugin_id) {
            return Err(format!(
                "panel {panel_id:?} is not owned by plugin {plugin_id:?}"
            ));
        }
        // HostSession is created by the normal, document-bound command
        // dispatcher. The tab is attached here, never supplied by the form.
        Ok(panel.snapshot(self.tab_id()))
    }

    fn register_quad_panels(
        &mut self,
        plugin_id: &str,
        panels: &[ocs_plugin_api::dialog::QuadPanelDef],
    ) -> Vec<bool> {
        // Same-name inherent: see register_plugin_class (the trait serves
        // the wire; the inherent carries the rules).
        self.register_quad_panels(plugin_id, panels)
    }
    fn unregister_quad_panels(&mut self, plugin_id: &str, panel_ids: &[&str]) -> Vec<bool> {
        self.unregister_quad_panels(plugin_id, panel_ids)
    }
    fn validate_parametric_chain(
        &self,
        chain: &ocs_plugin_api::host::ParametricChain,
        tolerance: f64,
    ) -> Result<(), String> {
        self.validate_parametric_chain(chain, tolerance)
    }
    fn update_entities(&mut self, entities: Vec<EntityType>) -> Vec<bool> {
        self.update_entities(entities)
    }
    fn remove_entities(&mut self, handles: Vec<Handle>) -> Vec<bool> {
        self.remove_entities(handles)
    }
    fn check_plugin_record_write(
        &mut self,
        caller_plugin_id: &str,
        app_name: &str,
        record_json: &serde_json::Value,
    ) -> Result<(), String> {
        crate::plugin::record_schemas::check_plugin_record_write(self.app, caller_plugin_id, app_name, record_json)
    }

    /// API v65: load the first page of every host-paged table of the panel
    /// again, from the drawing now, for the panel's owner. The panel itself
    /// (its definition, its visibility, its cell drafts) stays as it is.
    fn refresh_table(&mut self, panel_id: &str) -> bool {
        let Some(owner) = self
            .app
            .plugin_panels
            .get(panel_id)
            .and_then(|panel| panel.owner_plugin_id.clone())
        else {
            return false;
        };
        let tables: Vec<String> = self.app.plugin_panels[panel_id]
            .def
            .controls
            .iter()
            .filter_map(|control| match control {
                ocs_plugin_api::dialog::DialogControl::HostPagedTable { id, .. } => Some(id.clone()),
                _ => None,
            })
            .collect();
        for control_id in tables {
            self.host_table_fetch_first(&owner, panel_id, &control_id);
        }
        true
    }

    /// API v65: a refresh asked by a plugin reaches only a panel it owns.
    fn refresh_table_for_plugin(&mut self, plugin_id: &str, panel_id: &str) -> bool {
        let Some(panel_id) = self.owned_panel_id(plugin_id, panel_id) else {
            return false;
        };
        self.refresh_table(&panel_id)
    }
}

/// The session surface the op registry uses: the reads read the document
/// and revision through the trait; the write op (`plugin::writes`) runs on
/// these inherent methods.
impl<'a> HostSession<'a> {
    /// The drawing's revision — the per-tab counter every op answer reports
    /// and every create summary names.
    pub fn revision(&self) -> u64 {
        self.app.tabs[self.tab].edit_revision
    }

    /// What the plugins show with the drawing's objects.
    pub(crate) fn attached_graphics(&self) -> &ocs_session::attached_graphics::AttachedStore {
        &self.app.tabs[self.tab].scene.session.visibility.attached_graphics
    }

    pub(crate) fn attached_graphics_mut(
        &mut self,
    ) -> &mut ocs_session::attached_graphics::AttachedStore {
        &mut self.app.tabs[self.tab].scene.session.visibility.attached_graphics
    }

    /// `plugin` raised these objects by so much only to show them in 3D. The
    /// handles the drawing has no object for.
    pub(crate) fn note_raised(&mut self, plugin: &str, objects: &[(document::Handle, f64)]) -> Vec<document::Handle> {
        let session = &mut self.app.tabs[self.tab].scene.session;
        let mut unknown = Vec::new();
        for (handle, by) in objects {
            match session.document.get_entity(*handle) {
                Some(entity) => session.visibility.raised.set(plugin, entity, *by),
                None => unknown.push(*handle),
            }
        }
        unknown
    }

    /// Forgets what `plugin` said with [`Self::note_raised`].
    pub(crate) fn forget_raised(&mut self, plugin: &str) {
        self.app.tabs[self.tab].scene.session.visibility.raised.clear(plugin);
    }

    /// `plugin` wants a halo on the texts of these layers and of no others.
    pub(crate) fn set_halo_layers(&mut self, plugin: &str, layers: &[String]) {
        let changed = self.app.tabs[self.tab].scene.session.visibility.text_halos.set(plugin, layers);
        self.app.redraw_text_halos(self.tab, &changed);
    }

    /// `plugin` wants these layers, and no others, hidden on the Model tab.
    pub(crate) fn set_model_hidden_layers(&mut self, plugin: &str, layers: &[String]) {
        self.app.tabs[self.tab].scene.session.visibility.model_hidden.set(plugin, layers);
        self.app.refresh_model_shown(self.tab);
    }

    /// The drawing's version now, and the last edits of whole objects.
    pub(crate) fn native_edits(&self) -> (u64, &ocs_session::native_edits::NativeEdits) {
        let scene = &self.app.tabs[self.tab].scene;
        (scene.epochs.document_epoch(), &scene.session.native_edits)
    }

    /// `plugin` is done with the drawing up to `version`; the last it said.
    pub(crate) fn note_plugin_drawn(&mut self, plugin: &str, version: u64) -> u64 {
        let said = self.app.tabs[self.tab].plugins_drawn.entry(plugin.to_owned()).or_default();
        *said = version.max(*said);
        *said
    }

    /// Whether a save of the drawing waits for `plugin` from now on.
    pub(crate) fn set_save_waits_for(&mut self, plugin: &str, wait: bool) {
        let waits = &mut self.app.tabs[self.tab].saves_wait_for;
        if wait {
            waits.insert(plugin.to_owned());
        } else {
            waits.remove(plugin);
        }
    }

    /// The same for a plot of the drawing.
    pub(crate) fn set_plot_waits_for(&mut self, plugin: &str, wait: bool) {
        let waits = &mut self.app.tabs[self.tab].plots_wait_for;
        if wait {
            waits.insert(plugin.to_owned());
        } else {
            waits.remove(plugin);
        }
    }

    /// The blocks of model space and the sheets.
    pub(crate) fn layout_blocks(&self) -> rustc_hash::FxHashSet<document::Handle> {
        self.app.tabs[self.tab].scene.session.layout_block_handles()
    }

    /// Model space and the sheets by the handle of their block.
    pub(crate) fn space_names(&self) -> rustc_hash::FxHashMap<document::Handle, String> {
        let scene = &self.app.tabs[self.tab].scene;
        scene
            .layout_names()
            .into_iter()
            .map(|name| (scene.layout_block_handle(&name), name))
            .filter(|(block, _)| !block.is_null())
            .collect()
    }

    /// Draws the objects whose attached graphics changed again.
    pub(crate) fn redraw_attached(&mut self, owners: &[document::Handle]) {
        self.app.redraw_attached_graphics(self.tab, owners);
    }

    /// The tab's staged overlay store and its scene, in one split borrow —
    /// the surface the stage ops serve on (S09 part 3): the store is the
    /// truth, the scene's `plugin_overlays` wires are its projection.
    pub(crate) fn staging_parts(
        &mut self,
    ) -> (
        &mut crate::plugin::staging::PluginOverlayStore,
        &mut crate::scene::Scene,
    ) {
        let tab = &mut self.app.tabs[self.tab];
        (&mut tab.plugin_overlays, &mut tab.scene)
    }

    /// The read surfaces the object-data reads serve on, in one split
    /// borrow: the document, the drawing revision, the tab's read-grant
    /// ledger (mutated as the request's items spend their budget) and the
    /// tab's document generation (a replaced document invalidates the
    /// grants held for the old one).
    pub(crate) fn read_parts(
        &mut self,
    ) -> (
        &Document,
        u64,
        &mut crate::plugin::grants::ReadGrants,
        u64,
    ) {
        let tab = &mut self.app.tabs[self.tab];
        (
            &tab.scene.session.document,
            tab.edit_revision,
            &mut tab.read_grants,
            tab.document_generation,
        )
    }

    /// Every open drawing by the id of its tab, with its revision, beside the
    /// ledger and the document generation of this one, which a read of any of
    /// them is charged to.
    pub(crate) fn open_drawings(&mut self) -> (Vec<(u64, &Document, u64)>, &mut crate::plugin::grants::ReadGrants, u64) {
        let (before, rest) = self.app.tabs.split_at_mut(self.tab);
        let (own, after) = rest.split_at_mut(1);
        let own = &mut own[0];
        let mut drawings = Vec::new();
        for tab in before.iter().filter(|tab| !tab.is_start) {
            drawings.push((tab.id, &tab.scene.session.document, tab.edit_revision));
        }
        drawings.push((own.id, &own.scene.session.document, own.edit_revision));
        for tab in after.iter().filter(|tab| !tab.is_start) {
            drawings.push((tab.id, &tab.scene.session.document, tab.edit_revision));
        }
        (drawings, &mut own.read_grants, own.document_generation)
    }

    /// The body of a solid or surface, as the scene holds it or read from
    /// the entity; `None` for another entity and for one without a body.
    pub(crate) fn solid_body(&self, handle: Handle) -> Option<ocs_solid::model::Brep> {
        use crate::scene::convert::solid3d_tess::{solid_record, surface_record};
        let scene = &self.app.tabs[self.tab].scene;
        let entity = scene.session.document.get_entity(handle)?;
        let stored = || scene.models.solid_models.get(&handle).cloned();
        match entity {
            EntityType::Solid3D(solid) => stored().or_else(|| solid_record(solid)),
            EntityType::Surface(surface) => stored().or_else(|| surface_record(surface)),
            _ => None,
        }
    }

    /// The read-grant op's surfaces: the tab's grant ledger and the tab's
    /// document generation.
    pub(crate) fn read_grant_ledger(
        &mut self,
    ) -> (&mut crate::plugin::grants::ReadGrants, u64) {
        let tab = &mut self.app.tabs[self.tab];
        (&mut tab.read_grants, tab.document_generation)
    }

    /// Whether an undo scope is open on the tab — a plugin group or a
    /// command's pending step. The write ops refuse while a scope that is
    /// not the calling plugin's undo group is open: joining it here would
    /// change what that scope's gesture undoes.
    pub(crate) fn op_undo_scope_open(&self) -> bool {
        self.app.tabs[self.tab].history.pending.is_some()
    }

    /// The identity of the tab's open plugin undo group, when one is open:
    /// the tab's id and the address of the pending undo record's change
    /// recorder — a fresh recorder is made when a scope opens, so the pair
    /// names one open group for as long as it stays open (the undo stack
    /// cannot move while a plugin group is held: every step that would land
    /// closes the group first). `None` when no scope is open, or when the
    /// open scope is not a plugin's held group — a command's pending step
    /// is nobody's group to join.
    pub(crate) fn op_open_group_identity(&self) -> Option<(u64, usize)> {
        let pending = self.app.tabs[self.tab].history.pending.as_ref()?;
        if !(pending.plugin_owned && pending.held) {
            return None;
        }
        Some((self.app.tabs[self.tab].id, std::sync::Arc::as_ptr(&pending.recorder) as usize))
    }

    /// The label of the tab's open plugin undo group — the label the group's
    /// single step carries when it lands. `None` when no plugin group is
    /// open.
    pub(crate) fn op_open_group_label(&self) -> Option<String> {
        let pending = self.app.tabs[self.tab].history.pending.as_ref()?;
        (pending.plugin_owned && pending.held)
            .then(|| pending.label.display().to_string())
    }

    /// The entity images a joined request's probe names, taken before the
    /// request's writes run: the `Arc` of each handle's entity, `None` for a
    /// handle that names no entity (an object, or nothing).
    pub(crate) fn op_entity_probe(
        &self,
        handles: &[Handle],
    ) -> Vec<(Handle, Option<std::sync::Arc<EntityType>>)> {
        handles
            .iter()
            .map(|handle| (*handle, self.document().get_entity_arc(*handle)))
            .collect()
    }

    /// Whether an entity a probe names carries a different image now — the
    /// history's own entity criterion (a replaced image counts, equal
    /// value or not), narrowed to the handles the request touched. The
    /// structure comparison the op runs beside it covers the objects.
    pub(crate) fn op_entity_probe_changed(
        &self,
        probe: &[(Handle, Option<std::sync::Arc<EntityType>>)],
    ) -> bool {
        probe.iter().any(|(handle, before)| {
            let after = self.document().get_entity_arc(*handle);
            match (before, after) {
                (Some(before), Some(after)) => !std::sync::Arc::ptr_eq(before, &after),
                (None, None) => false,
                _ => true,
            }
        })
    }

    /// Closes the open group of this tab (teardown): the group lands as one
    /// step when something changed in it and is discarded when nothing did
    /// — exactly what `end_undo_group` does — and the group's registry
    /// entry goes with it.
    pub(crate) fn op_close_tab_group(&mut self) {
        if self.step_lent() {
            return;
        }
        // Only a plugin's held group: the attribute editor holds its own
        // pending step while its window is open, and a command ending
        // beside it must not land that step.
        if self.op_open_group_identity().is_some() {
            self.end_undo_group();
        }
        crate::plugin::writes::op_group_closed(self);
    }

    /// Closes the open group of this tab when `plugin_id` owns it
    /// (teardown for one plugin's command end, cancel or dead process).
    pub(crate) fn op_close_owned_group(&mut self, plugin_id: &str) {
        if crate::plugin::writes::op_group_owned_by(plugin_id, self) {
            self.op_close_tab_group();
        }
    }

    /// Whether the session's tab is the app's active tab. The create op is
    /// served on the drawing in front: its undo step and its rollback ride
    /// the app's undo machinery, which undoes the active tab.
    pub(crate) fn op_tab_is_active(&self) -> bool {
        self.tab == self.app.active_tab
    }

    /// The failed op write's rollback: the group the request opened is
    /// closed as a step and immediately undone through the host's own undo,
    /// and the redo entries the undo made are dropped, so a request that
    /// failed while applying leaves no document change, no undo entry and no
    /// redo entry — the shape `update_entities_transaction`'s rollback gives
    /// its writes. The caller has checked that the tab is the active tab
    /// ([`Self::op_tab_is_active`]); the undo machinery undoes the active
    /// tab, whose newest step is the request's own. When the group closes
    /// empty — an apply that failed before the first creation, which the
    /// history drops as an unchanged pending — no step was created and the
    /// helper returns, so it never undoes a step the plugin did not open.
    pub(crate) fn op_write_rollback(&mut self) {
        let steps_before = self.app.tabs[self.tab].history.undo_stack.len();
        self.end_undo_group();
        if self.app.tabs[self.tab].history.undo_stack.len() == steps_before {
            return;
        }
        self.app.undo_steps_reported(1, false);
        let discarded = self.app.tabs[self.tab].history.take_redo();
        drop(discarded);
    }

    /// The write op's completion on its tab — the civil commands' refresh
    /// after a direct document write: the dirty flag, the entity bump for
    /// the created entities, the registered-layer sync and the view
    /// publish. Called once per request that created something.
    pub(crate) fn op_write_refresh(&mut self, changes: &[(Handle, crate::scene::ChangeKind)]) {
        if changes.is_empty() {
            return;
        }
        let tab = &mut self.app.tabs[self.tab];
        tab.dirty = true;
        tab.scene.bump_entities(changes);
        self.app.sync_registered_layers(self.tab);
        self.publish_document_view();
        self.refresh_grips_of_active_tab();
    }
}
