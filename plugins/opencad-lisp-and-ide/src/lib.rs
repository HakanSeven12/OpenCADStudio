pub mod paths;
pub mod i18n;
pub mod clock;
pub mod context;
pub mod interactive;
pub mod dispatcher;
pub mod ribbon;
pub mod ide;
pub mod rust_lisp;
mod reactor_events;
mod table_ops;
mod write_batch;
pub mod appload;
pub mod customization;

use ocs_plugin_api::export_plugin;
use ocs_plugin_api::host::{BuiltinPlugin, HostApi, HostNotification};
use ocs_plugin_api::manifest::{ApiVersion, PluginManifest};
use ocs_plugin_api::ribbon::CadModule;

pub static MANIFEST: PluginManifest = PluginManifest {
    id: "opencad.lisp_and_ide",
    name: "OpenCAD LISP & IDE",
    version: env!("CARGO_PKG_VERSION"),
    description: "Run OpenCAD LISP routines, commands, and OCIDE inside OpenCAD Studio",
    api_version: ApiVersion::CURRENT,
    ribbon_order: 150,
    xdata_apps: &[],
    command_prefixes: &["OCIDE", "LSP", "LISP", "LSPRUN", "LSPLIST", "LSPRELOAD", "LSPDIR", "LSPERR", "LISPERR", "APPLOAD", "LSPFLUSH", "LSPRESUME", "LSPCUISYNC"],
};

pub struct OpenCadLispPlugin;

impl BuiltinPlugin for OpenCadLispPlugin {
    fn manifest(&self) -> &'static PluginManifest {
        &MANIFEST
    }

    fn ribbon(&self) -> Box<dyn CadModule> {
        i18n::init_from_host_or_system();
        Box::new(ribbon::OpenCadLispRibbonModule)
    }

    fn dispatch(&self, host: &mut dyn HostApi, cmd: &str) -> bool {
        if let Some(sender) = host.plugin_request_sender() {
            context::set_global_sender(Some(std::sync::Arc::from(sender)));
        }
        let tab_id = host.tab_id();
        let handles = interactive::get_cached_selection_for_tab(tab_id);
        interactive::update_selection_for_tab(tab_id, handles);
        dispatcher::dispatch_command(host, cmd)
    }

    fn on_notification_with_host(
        &mut self,
        host: &mut dyn HostApi,
        command_id: Option<u64>,
        notification: HostNotification,
    ) {
        // Startup files and reactors read the drawing the notification names, a panel's
        // button the one in front.
        let reaches_a_drawing =
            notification.tab().is_some() || matches!(notification, HostNotification::PanelAction { .. });
        let sender = reaches_a_drawing.then(|| host.plugin_request_sender()).flatten();
        let _sender = context::TaskSenderGuard::enter(sender.map(std::sync::Arc::from));
        self.on_notification(command_id, notification);
    }

    fn on_notification(&mut self, _command_id: Option<u64>, notification: HostNotification) {
        match notification {
            HostNotification::SelectionChanged { handles } => {
                let u64s: Vec<u64> = handles.into_iter().map(|h| h.value()).collect();
                interactive::update_selection(u64s.clone());
                ide::server::ide_selection_changed(u64s);
            }
            HostNotification::SelectionChangedV4 { tab_id, handles } => {
                context::set_active_tab_id(tab_id);
                rust_lisp::ensure_tab_initialized_headless(tab_id);
                reactor_events::selection_changed(tab_id);
                let u64s: Vec<u64> = handles.into_iter().map(|h| h.value()).collect();
                interactive::update_selection_for_tab(tab_id, u64s.clone());
                ide::server::ide_selection_changed(u64s);
            }
            HostNotification::DocumentOpened { tab_id } => {
                context::set_active_tab_id(tab_id);
                rust_lisp::invalidate_ent_next_cache();
                let _ = rust_lisp::ensure_tab_initialized_headless(tab_id);
                reactor_events::document_event(tab_id, ":VLR-DOCUMENTCREATED");
            }
            HostNotification::TabActivated { tab_id } => {
                // A drawing gets its scripts-folder routines on its first
                // notification, whichever comes first: an open whose
                // `DocumentOpened` came before the plugin was listening still
                // has its reactors from the first pick.
                context::set_active_tab_id(tab_id);
                rust_lisp::ensure_tab_initialized_headless(tab_id);
                reactor_events::document_event(tab_id, ":VLR-DOCUMENTBECAMECURRENT");
            }
            HostNotification::DocumentTabClosed { tab_id } => {
                reactor_events::document_event(tab_id, ":VLR-DOCUMENTTOBEDESTROYED");
                reactor_events::tab_closed(tab_id);
                rust_lisp::clean_tab_state(tab_id);
            }
            HostNotification::CommandStateChanged { tab_id, command } => {
                context::set_active_tab_id(tab_id);
                rust_lisp::ensure_tab_initialized_headless(tab_id);
                reactor_events::command_state_changed(tab_id, command);
            }
            HostNotification::SelectionChangedDigest { tab_id, .. } => {
                context::set_active_tab_id(tab_id);
                rust_lisp::ensure_tab_initialized_headless(tab_id);
                reactor_events::selection_changed(tab_id);
            }
            HostNotification::DocumentChangedDelta { tab_id, added, modified, deleted, full_refresh_required, .. } => {
                context::set_active_tab_id(tab_id);
                if !added.is_empty() || !deleted.is_empty() || full_refresh_required {
                    rust_lisp::invalidate_ent_next_cache();
                }
                let values = |hs: Vec<ocs_plugin_api::host::Handle>| hs.into_iter().map(|h| h.value()).collect();
                reactor_events::document_changed(tab_id, values(added), values(modified), values(deleted), full_refresh_required);
            }
            HostNotification::DocumentChangedRegions { tab_id, entities, .. } => {
                context::set_active_tab_id(tab_id);
                rust_lisp::invalidate_ent_next_cache();
                // An empty list means the host does not know what changed.
                let all = entities.is_empty();
                reactor_events::document_changed(tab_id, Vec::new(), entities.into_iter().map(|h| h.value()).collect(), Vec::new(), all);
            }
            HostNotification::DocumentChangedV4 { tab_id, .. }
            | HostNotification::DrawingChanged { tab_id, .. } => {
                context::set_active_tab_id(tab_id);
                rust_lisp::invalidate_ent_next_cache();
            }
            HostNotification::PanelAction { panel_id, control_id, action, value } => {
                rust_lisp::handle_panel_action(&panel_id, &control_id, &action, value.as_ref());
            }
            _ => {}
        }
    }

    fn on_load(&mut self, host: &mut dyn HostApi) {
        i18n::init_from_host_or_system();
        let _guard = context::HostGuard::new(host);
        if let Some(sender) = host.plugin_request_sender() {
            context::set_global_sender(Some(std::sync::Arc::from(sender)));
        }
        if let Ok(dir) = rust_lisp::ensure_scripts_dir() {
            let scripts = rust_lisp::list_lisp_scripts();
            let loaded = rust_lisp::auto_load_lisp_scripts(host);
            let dir_str = dir.display().to_string();
            host.push_info(&i18n::tr_args(
                "cmd-loaded",
                &[
                    ("scripts", scripts.len().into()),
                    ("dir", dir_str.as_str().into()),
                    ("commands", loaded.into()),
                ],
            ));
        }
    }
}

export_plugin!(OpenCadLispPlugin);

#[cfg(test)]
mod tests {
    /// LISP error output goes through process-wide state, so tests that read
    /// `host.errors` run one at a time or catch each other's messages.
    static HOST_ERRORS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    use super::*;
    use ocs_plugin_api::host::{CadDocumentReader, CommandStep, Document as CadDocument, DocumentReader, EntityType, Handle, InteractiveCommand};
    use std::any::Any;

    struct MockSender {
        commands: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        errors: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl ocs_plugin_api::host::PluginRequestSender for MockSender {
        fn request(
            &self,
            req: ocs_plugin_api::ipc::protocol::PluginRequest,
        ) -> Result<ocs_plugin_api::ipc::protocol::PluginResponse, ocs_plugin_api::host::PluginRequestError> {
            match req {
                ocs_plugin_api::ipc::protocol::PluginRequest::ExecuteCommand(cmd) => {
                    self.commands.lock().unwrap().push(cmd);
                    Ok(ocs_plugin_api::ipc::protocol::PluginResponse::Bool(true))
                }
                ocs_plugin_api::ipc::protocol::PluginRequest::PushError(err) => {
                    self.errors.lock().unwrap().push(err);
                    Ok(ocs_plugin_api::ipc::protocol::PluginResponse::Ok)
                }
                _ => Ok(ocs_plugin_api::ipc::protocol::PluginResponse::Ok),
            }
        }
    }

    /// The way to one of several drawings: it notes what it is asked.
    #[derive(Clone)]
    struct DrawingSender {
        name: &'static str,
        asked: std::sync::Arc<std::sync::Mutex<Vec<(&'static str, &'static str)>>>,
    }

    impl ocs_plugin_api::host::PluginRequestSender for DrawingSender {
        fn request(
            &self,
            req: ocs_plugin_api::ipc::protocol::PluginRequest,
        ) -> Result<ocs_plugin_api::ipc::protocol::PluginResponse, ocs_plugin_api::host::PluginRequestError> {
            use ocs_plugin_api::ipc::protocol::{PluginRequest, PluginResponse};
            let (what, answer) = match req {
                PluginRequest::DocumentSnapshot => {
                    let mut doc = CadDocument::new();
                    for name in ["WALL", self.name] {
                        let mut layer = ocs_plugin_api::host::codec::tables::Layer::new(name);
                        layer.handle = doc.allocate_handle();
                        let _ = doc.layers.add(layer);
                    }
                    ("copy", PluginResponse::Document(Box::new(doc)))
                }
                _ => return Err(ocs_plugin_api::host::PluginRequestError("not asked for here".into())),
            };
            self.asked.lock().unwrap().push((self.name, what));
            Ok(answer)
        }
    }

    /// A reactor and a startup file read the drawing the notification names, not the one LISP
    /// last ran in, and a pass over the layers copies that drawing once (#5807).
    #[test]
    fn a_notification_runs_lisp_in_the_drawing_it_names() {
        let _guard = crate::paths::TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let asked = std::sync::Arc::default();
        let sender = |name| DrawingSender { name, asked: std::sync::Arc::clone(&asked) };
        let tab_id: u64 = 580_702;
        context::set_active_tab_id(tab_id);
        let eval = |code: &str| rust_lisp::eval_lisp_str_headless(code).unwrap().unwrap_or_default();
        eval("(defun seen-layers (/ d r) (setq d (tblnext \"LAYER\" T)) (while d (setq r (cons (cdr (assoc 2 d)) r) d (tblnext \"LAYER\"))) r)");
        eval("(defun doc-front (reactor args) (setq *seen* (seen-layers)))");
        eval("(vlr-docmanager-reactor nil '((:vlr-documentBecameCurrent . doc-front)))");

        // LISP last ran in another drawing.
        context::set_global_sender(Some(std::sync::Arc::new(sender("OTHER"))));
        let mut host = MockHost::new();
        host.drawing = Some(sender("NAMED"));
        OpenCadLispPlugin.on_notification_with_host(&mut host, None, HostNotification::TabActivated { tab_id });
        context::set_active_tab_id(tab_id);
        let seen = eval("*seen*");
        let copies = asked.lock().unwrap().iter().filter(|(name, _)| *name == "NAMED").count();
        // Without a notification it still goes where LISP last ran.
        let now = eval("(seen-layers)");
        context::set_global_sender(None);
        rust_lisp::clean_tab_state(tab_id);

        assert!(seen.contains("NAMED") && !seen.contains("OTHER"), "{seen}");
        assert_eq!(copies, 1, "{:?}", asked.lock().unwrap());
        assert!(now.contains("OTHER"), "{now}");
    }

    struct MockHost {
        drawing: Option<DrawingSender>,
        doc: CadDocument,
        pub infos: Vec<String>,
        pub outputs: Vec<String>,
        pub errors: Vec<String>,
        pub undos: Vec<String>,
        pub undo_events: Vec<String>,
        pub commands: Vec<String>,
        pub shared_commands: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        pub shared_errors: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        #[allow(dead_code)]
        pub aliases: Vec<(String, String)>,
        pub interactive_cmd: Option<Box<dyn InteractiveCommand>>,
        pub dirty: bool,
        pub bumped: bool,
        pub sysvars: std::collections::HashMap<String, ocs_plugin_api::host::HostSettingValue>,
        pub selection: Vec<Handle>,
        pub registered_panels: Vec<ocs_plugin_api::dialog::PanelDef>,
        pub toggled_panels: Vec<(String, Option<bool>)>,
        pub batch_calls: Vec<String>,
        pub registered_commands: Vec<String>,
    }

    impl MockHost {
        fn new() -> Self {
            let shared_commands = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let shared_errors = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let mut sysvars = std::collections::HashMap::new();
            sysvars.insert("CLAYER".to_string(), ocs_plugin_api::host::HostSettingValue::Text("0".to_string()));
            Self {
                drawing: None,
                doc: CadDocument::new(),
                infos: Vec::new(),
                outputs: Vec::new(),
                errors: Vec::new(),
                undos: Vec::new(),
                undo_events: Vec::new(),
                commands: Vec::new(),
                shared_commands,
                shared_errors,
                aliases: Vec::new(),
                interactive_cmd: None,
                dirty: false,
                bumped: false,
                sysvars,
                selection: Vec::new(),
                registered_panels: Vec::new(),
                toggled_panels: Vec::new(),
                batch_calls: Vec::new(),
                registered_commands: Vec::new(),
            }
        }
    }

    impl HostApi for MockHost {
        fn tab_index(&self) -> usize { 0 }
        fn document(&self) -> &CadDocument { &self.doc }
        fn document_mut(&mut self) -> &mut CadDocument { &mut self.doc }
        fn add_entity(&mut self, mut entity: EntityType) -> Handle {
            if entity.common().handle.is_null() {
                entity.as_entity_mut().set_handle(self.doc.allocate_handle());
            }
            self.undo_events.push("add_entity".to_string());
            self.batch_calls.push("add_entity".to_string());
            self.doc.add_entity(entity).expect("entity added")
        }
        fn add_entities(&mut self, entities: Vec<EntityType>) -> Vec<Handle> {
            self.batch_calls.push(format!("add_entities:{}", entities.len()));
            entities
                .into_iter()
                .map(|mut entity| {
                    if entity.common().handle.is_null() {
                        entity.as_entity_mut().set_handle(self.doc.allocate_handle());
                    }
                    self.undo_events.push("add_entity".to_string());
                    self.doc.add_entity(entity).expect("entity added")
                })
                .collect()
        }
        fn update_entity(&mut self, entity: EntityType) -> bool {
            self.batch_calls.push("update_entity".to_string());
            let handle = entity.common().handle;
            match self.doc.get_entity_mut(handle) {
                Some(slot) => {
                    *slot = entity;
                    true
                }
                None => false,
            }
        }
        fn update_entities(&mut self, entities: Vec<EntityType>) -> Vec<bool> {
            self.batch_calls.push(format!("update_entities:{}", entities.len()));
            entities
                .into_iter()
                .map(|entity| {
                    let handle = entity.common().handle;
                    match self.doc.get_entity_mut(handle) {
                        Some(slot) => {
                            *slot = entity;
                            true
                        }
                        None => false,
                    }
                })
                .collect()
        }
        fn remove_entity(&mut self, handle: Handle) -> bool {
            self.batch_calls.push("remove_entity".to_string());
            self.doc.remove_entity(handle).is_some()
        }
        fn remove_entities(&mut self, handles: Vec<Handle>) -> Vec<bool> {
            self.batch_calls.push(format!("remove_entities:{}", handles.len()));
            handles
                .into_iter()
                .map(|h| self.doc.remove_entity(h).is_some())
                .collect()
        }
        fn bump_geometry(&mut self) { self.bumped = true; }
        fn read_record(&self, _handle: Handle, _app_name: &str) -> Option<&ocs_plugin_api::host::codec::xdata::ExtendedDataRecord> { None }
        fn write_record(&mut self, _handle: Handle, _record: ocs_plugin_api::host::codec::xdata::ExtendedDataRecord) -> bool { true }
        fn remove_record(&mut self, _handle: Handle, _app_name: &str) -> bool { true }
        fn push_undo(&mut self, label: &str) {
            self.undos.push(label.to_string());
            self.undo_events.push(format!("push:{label}"));
        }
        fn begin_undo_group(&mut self, label: &str) {
            self.undos.push(label.to_string());
            self.undo_events.push(format!("begin:{label}"));
        }
        fn end_undo_group(&mut self) {
            self.undo_events.push("end".to_string());
        }
        fn set_dirty(&mut self) { self.dirty = true; }
        fn push_info(&mut self, msg: &str) { self.infos.push(msg.to_string()); }
        fn push_output(&mut self, msg: &str) { self.outputs.push(msg.to_string()); }
        fn register_command_name(&mut self, name: &str) { self.registered_commands.push(name.to_uppercase()); }
        fn push_error(&mut self, msg: &str) { self.errors.push(msg.to_string()); }
        fn start_interactive(&mut self, command: Box<dyn InteractiveCommand>) {
            self.interactive_cmd = Some(command);
        }
        fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn Any + Send + Sync)> { None }
        fn plugin_state_any_mut(&mut self, _plugin_id: &str) -> Option<&mut (dyn Any + Send + Sync)> { None }
        fn ensure_plugin_state_any(&mut self, _plugin_id: &'static str, _init: &mut dyn FnMut() -> Box<dyn Any + Send + Sync>) -> Option<&mut (dyn Any + Send + Sync)> {
            None
        }
        fn document_reader(&self) -> Box<dyn DocumentReader + '_> {
            Box::new(CadDocumentReader(&self.doc))
        }
        fn add_layer(&mut self, config: ocs_plugin_api::host::LayerConfig) -> Option<Handle> {
            let trimmed = config.name.trim();
            if trimmed.is_empty() || self.doc.layers.contains(trimmed) {
                return None;
            }
            let mut layer = ocs_plugin_api::host::codec::tables::Layer::new(trimmed);
            let handle = self.doc.allocate_handle();
            layer.handle = handle;
            if let Some(c) = config.color { layer.color = c; }
            if let Some(lt) = config.linetype { layer.line_type = lt; }
            if let Some(lw) = config.lineweight { layer.line_weight = lw; }
            if let Some(off) = config.off { layer.flags.off = off; }
            if let Some(frz) = config.frozen { if frz { layer.freeze(); } else { layer.thaw(); } }
            if let Some(lck) = config.locked { layer.flags.locked = lck; }
            if let Some(plt) = config.plottable { layer.is_plottable = plt; }
            if let Some(text) = config.description { layer.description = text; }
            if let Some(tr) = config.transparency { layer.transparency = tr; }
            let _ = self.doc.layers.add(layer);
            Some(handle)
        }
        fn modify_layer(&mut self, config: ocs_plugin_api::host::LayerConfig) -> bool {
            let trimmed = config.name.trim();
            if trimmed.is_empty() { return false; }
            let Some(layer) = self.doc.layers.get_mut(trimmed) else { return false; };
            if let Some(c) = config.color { layer.color = c; }
            if let Some(lt) = config.linetype { layer.line_type = lt; }
            if let Some(lw) = config.lineweight { layer.line_weight = lw; }
            if let Some(off) = config.off { layer.flags.off = off; }
            if let Some(frz) = config.frozen { if frz { layer.freeze(); } else { layer.thaw(); } }
            if let Some(lck) = config.locked { layer.flags.locked = lck; }
            if let Some(plt) = config.plottable { layer.is_plottable = plt; }
            if let Some(text) = config.description { layer.description = text; }
            if let Some(tr) = config.transparency { layer.transparency = tr; }
            true
        }
        fn plugin_request_sender(&self) -> Option<Box<dyn ocs_plugin_api::host::PluginRequestSender>> {
            if let Some(drawing) = &self.drawing {
                return Some(Box::new(drawing.clone()));
            }
            Some(Box::new(MockSender {
                commands: std::sync::Arc::clone(&self.shared_commands),
                errors: std::sync::Arc::clone(&self.shared_errors),
            }))
        }
        fn execute_command(&mut self, cmd: &str) -> bool {
            // No pause waits here: a routine goes on at once.
            if cmd.starts_with("_AFTERPAUSE ") {
                return false;
            }
            self.batch_calls.push(format!("execute_command:{}", cmd.trim()));
            self.commands.push(cmd.to_string());
            self.shared_commands.lock().unwrap().push(cmd.to_string());
            true
        }
        fn system_variable(&self, name: &str) -> Option<ocs_plugin_api::host::HostSettingValue> {
            self.sysvars.get(&name.to_ascii_uppercase()).cloned()
        }
        fn set_system_variable(&mut self, name: &str, value: ocs_plugin_api::host::HostSettingValue) -> Result<ocs_plugin_api::host::HostSettingValue, String> {
            let text = match &value {
                ocs_plugin_api::host::HostSettingValue::Number(n) => n.to_string(),
                ocs_plugin_api::host::HostSettingValue::Text(t) => t.clone(),
            };
            self.commands.push(format!("SETVAR {} {text}", name.to_ascii_uppercase()));
            self.sysvars.insert(name.to_ascii_uppercase(), value.clone());
            Ok(value)
        }
        fn selection(&self) -> Vec<Handle> {
            self.selection.clone()
        }
        fn set_selection(&mut self, handles: &[Handle]) -> Result<(), String> {
            self.selection = handles.to_vec();
            Ok(())
        }
        fn solid_operation(&mut self, _operation: ocs_plugin_api::host::SolidOperation) -> Result<Handle, String> {
            Ok(self.doc.allocate_handle())
        }
        fn table_operation(&mut self, operation: ocs_plugin_api::host::TableOperation) -> Result<Handle, String> {
            match operation {
                ocs_plugin_api::host::TableOperation::LayerCreate { config } => {
                    self.add_layer(config).ok_or_else(|| "Failed to create layer".to_string())
                }
                ocs_plugin_api::host::TableOperation::LayerModify { config } => {
                    if self.modify_layer(config) {
                        Ok(Handle::new(1))
                    } else {
                        Err("Failed to modify layer".to_string())
                    }
                }
                ocs_plugin_api::host::TableOperation::LayerRename { from, to } => {
                    if from == "0" {
                        return Err("layer \"0\" cannot be renamed".to_string());
                    }
                    if let Some(mut layer) = self.doc.layers.remove(&from) {
                        layer.name = to.clone();
                        let _ = self.doc.layers.add(layer);
                        Ok(Handle::new(1))
                    } else {
                        Err("Layer not found".to_string())
                    }
                }
                ocs_plugin_api::host::TableOperation::LayerDelete { name, .. } => {
                    if self.doc.layers.remove(&name).is_some() {
                        Ok(Handle::new(1))
                    } else {
                        Err("Layer not found".to_string())
                    }
                }
                ocs_plugin_api::host::TableOperation::LayoutCreate { name } => {
                    self.doc.add_layout(&name).map_err(|e| e.to_string())
                }
                ocs_plugin_api::host::TableOperation::LayoutSetPage { name, paper_size, rotation, scale } => {
                    let layout = self.doc.objects.values_mut().find_map(|o| match o {
                        ocs_plugin_api::host::document::objects::ObjectType::Layout(l) if l.name == name => Some(l),
                        _ => None,
                    });
                    let layout = layout.ok_or("Layout not found")?;
                    if let Some([w, h]) = paper_size {
                        layout.paper_width = w;
                        layout.paper_height = h;
                    }
                    if let Some(r) = rotation {
                        layout.plot_rotation = (r / 90) as i16;
                    }
                    if let Some([n, d]) = scale {
                        layout.plot_scale_numerator = n;
                        layout.plot_scale_denominator = d;
                    }
                    Ok(Handle::NULL)
                }
                ocs_plugin_api::host::TableOperation::LayoutSetPlotSettings { name, texts, reals, ints } => {
                    let (handle, layout) = self
                        .doc
                        .objects
                        .iter_mut()
                        .find_map(|(h, o)| match o {
                            ocs_plugin_api::host::document::objects::ObjectType::Layout(l) if l.name == name => {
                                Some((*h, l))
                            }
                            _ => None,
                        })
                        .ok_or("Layout not found")?;
                    ocs_plugin_api::host::apply_layout_plot_settings(layout, &texts, &reals, &ints)?;
                    Ok(handle)
                }
                ocs_plugin_api::host::TableOperation::GroupCreate { name, members } => {
                    use ocs_plugin_api::host::document::objects::{Group, ObjectType};
                    let taken = self.doc.objects.values().any(|o| {
                        matches!(o, ObjectType::Group(g) if g.name.eq_ignore_ascii_case(&name))
                    });
                    if taken || name.is_empty() {
                        return Err(format!("group name \"{name}\" refused"));
                    }
                    let unnamed = name == "*";
                    let name = if unnamed {
                        let count = self.doc.objects.values().filter(|o| matches!(o, ObjectType::Group(_))).count();
                        format!("*A{}", count + 1)
                    } else {
                        name
                    };
                    let mut group = Group::new(&name);
                    group.unnamed = unnamed;
                    group.handle = self.doc.allocate_handle();
                    group.add_entities(members);
                    let handle = group.handle;
                    self.doc.objects.insert(handle, ObjectType::Group(group));
                    Ok(handle)
                }
                ocs_plugin_api::host::TableOperation::GroupAppend { name, members } => {
                    use ocs_plugin_api::host::document::objects::ObjectType;
                    if members.iter().any(|h| self.doc.get_entity(*h).is_none()) {
                        return Err("not an entity".into());
                    }
                    let group = self
                        .doc
                        .objects
                        .values_mut()
                        .find_map(|o| match o {
                            ObjectType::Group(g) if g.name.eq_ignore_ascii_case(&name) => Some(g),
                            _ => None,
                        })
                        .ok_or("no such group")?;
                    for handle in members {
                        if !group.entities.contains(&handle) {
                            group.entities.push(handle);
                        }
                    }
                    Ok(group.handle)
                }
                ocs_plugin_api::host::TableOperation::GroupRemove { name, members } => {
                    use ocs_plugin_api::host::document::objects::ObjectType;
                    let group = self
                        .doc
                        .objects
                        .values_mut()
                        .find_map(|o| match o {
                            ObjectType::Group(g) if g.name.eq_ignore_ascii_case(&name) => Some(g),
                            _ => None,
                        })
                        .ok_or("no such group")?;
                    if members.iter().any(|h| !group.entities.contains(h)) {
                        return Err("not in the group".into());
                    }
                    group.entities.retain(|h| !members.contains(h));
                    Ok(group.handle)
                }
                ocs_plugin_api::host::TableOperation::GroupRename { name, new_name } => {
                    use ocs_plugin_api::host::document::objects::ObjectType;
                    let group = self
                        .doc
                        .objects
                        .values_mut()
                        .find_map(|o| match o {
                            ObjectType::Group(g) if g.name.eq_ignore_ascii_case(&name) => Some(g),
                            _ => None,
                        })
                        .ok_or("no such group")?;
                    group.name = new_name;
                    group.unnamed = false;
                    Ok(group.handle)
                }
                ocs_plugin_api::host::TableOperation::GroupDelete { name } => {
                    use ocs_plugin_api::host::document::objects::ObjectType;
                    let handle = self
                        .doc
                        .objects
                        .values()
                        .find_map(|o| match o {
                            ObjectType::Group(g) if g.name.eq_ignore_ascii_case(&name) => Some(g.handle),
                            _ => None,
                        })
                        .ok_or("no such group")?;
                    self.doc.objects.remove(&handle);
                    Ok(handle)
                }
                ocs_plugin_api::host::TableOperation::DrawingSaveAs { path } => {
                    self.commands.push(format!("SAVEAS {path}"));
                    Ok(Handle::NULL)
                }
                ocs_plugin_api::host::TableOperation::LayoutSetCurrent { name } => {
                    self.sysvars.insert("CTAB".to_string(), ocs_plugin_api::host::HostSettingValue::Text(name));
                    Ok(Handle::new(1))
                }
                ocs_plugin_api::host::TableOperation::LayoutRename { from, to } => {
                    let layout = self.doc.objects.values_mut().find_map(|o| match o {
                        ocs_plugin_api::host::document::objects::ObjectType::Layout(l) if l.name == from => Some(l),
                        _ => None,
                    });
                    layout.ok_or("Layout not found")?.name = to;
                    Ok(Handle::NULL)
                }
                ocs_plugin_api::host::TableOperation::LayoutSetTabOrder { names } => {
                    for o in self.doc.objects.values_mut() {
                        if let ocs_plugin_api::host::document::objects::ObjectType::Layout(l) = o {
                            if let Some(i) = names.iter().position(|n| *n == l.name) {
                                l.tab_order = i as i16 + 1;
                            }
                        }
                    }
                    Ok(Handle::NULL)
                }
                ocs_plugin_api::host::TableOperation::TextStyleModify { config } => {
                    let style = self.doc.text_styles.get_mut(&config.name).ok_or("no such style")?;
                    if let Some(h) = config.height {
                        style.height = h;
                    }
                    if let Some(w) = config.width_factor {
                        style.width_factor = w;
                    }
                    if let Some(a) = config.oblique_angle {
                        style.oblique_angle = a;
                    }
                    Ok(Handle::new(1))
                }
                ocs_plugin_api::host::TableOperation::LayerViewportColor { layers, layout, except, color, .. } => {
                    if layers.starts_with("Nothing") {
                        return Err(format!("no layer matches {layers:?}"));
                    }
                    self.sysvars.insert(
                        "TEST_VPCOLOR".to_string(),
                        ocs_plugin_api::host::HostSettingValue::Text(format!(
                            "{layers}|{layout:?}|{except:?}|{color:?}"
                        )),
                    );
                    Ok(Handle::NULL)
                }
                other => {
                    self.batch_calls.push(format!("{other:?}"));
                    Ok(self.doc.allocate_handle())
                }
            }
        }
        fn register_panel(&mut self, panel: ocs_plugin_api::dialog::PanelDef) -> bool {
            self.registered_panels.push(panel);
            true
        }
        fn toggle_panel(&mut self, panel_id: &str, show: Option<bool>) -> bool {
            self.toggled_panels.push((panel_id.to_string(), show));
            true
        }
    }

    #[test]
    fn test_opencad_lisp_direct_evaluation_and_reflection() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;

        // 1. Direct S-expression in command line
        let ok_eval = plugin.dispatch(&mut host, "(+ 10 20 30)");
        assert!(ok_eval);

        // 2. Define a CAD command via OpenCAD LISP: (defun c:lisp_box () ...)
        let lisp_def = r#"
        (defun c:lisp_box ()
          (cad:add-line '(0 0 0) '(100 0 0) "LISP_LAYER")
          (cad:add-line '(100 0 0) '(100 50 0) "LISP_LAYER")
          (princ "\nLISP_BOX_CREATED")
        )
        "#;
        let ok_def = plugin.dispatch(&mut host, &format!("LSPRUN {lisp_def}"));
        assert!(ok_def);

        assert!(crate::rust_lisp::has_lisp_command("LISP_BOX"), "c:lisp_box should register LISP_BOX");
        assert!(
            host.registered_commands.iter().any(|name| name == "LISP_BOX"),
            "the host hears about c:lisp_box for autocomplete: {:?}",
            host.registered_commands
        );

        // 3. Execute the registered command directly by name
        let ok_run = plugin.dispatch(&mut host, "LISP_BOX");
        assert!(ok_run);
        assert!(host.doc.entities().count() >= 2);
        assert!(host.doc.layers.contains("LISP_LAYER"));

        // 4. Test calling CAD reflected function directly via S-expression
        let ok_line = plugin.dispatch(&mut host, "(add-line '(10 10 0) '(20 20 0))");
        assert!(ok_line);
        assert!(host.doc.entities().count() >= 3);
    }

    #[test]
    fn test_target_interactive_step() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;

        let sample_code = std::fs::read_to_string("scripts/sample_demo.lsp").unwrap();
        let ok_load = plugin.dispatch(&mut host, &format!("LSPRUN {sample_code}"));
        assert!(ok_load);

        let ok_target = plugin.dispatch(&mut host, "TARGET");
        assert!(ok_target);
        assert!(host.interactive_cmd.is_some());

        let mut cmd = host.interactive_cmd.take().unwrap();
        assert!(cmd.prompt().contains("center point"));

        // User feeds center point (50, 50, 0)
        let step1 = cmd.on_point([50.0, 50.0, 0.0]);
        assert!(matches!(step1, CommandStep::NeedPoint), "Expected NeedPoint, got {:?}", step1);
        assert!(cmd.prompt().contains("radius"));

        // User feeds second point (75, 50, 0) -> radius 25.0
        let step2 = cmd.on_point([75.0, 50.0, 0.0]);
        match &step2 {
            CommandStep::CommitManyAndEnd(ents) => {
                assert_eq!(ents.len(), 3, "Expected 1 circle and 2 lines created via entmake, got {}", ents.len());
            }
            other => {
                panic!("Expected CommitManyAndEnd with 3 entities, got {:?}", other);
            }
        }
    }

    /// What a routine selects after a pick stays selected when it ends, and the routine
    /// itself sees it as the selection.
    #[test]
    fn sssetfirst_after_a_pick_selects_when_the_routine_ends() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        assert!(plugin.dispatch(
            &mut host,
            r#"(progn
               (entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))
               (entmake '((0 . "LINE") (10 5.0 0.0 0.0) (11 6.0 0.0 0.0)))
               (defun c:ssfpick (/ s i)
                 (getpoint "\nPick: ")
                 (setq s (ssget "_X" '((0 . "LINE"))))
                 (sssetfirst nil s)
                 (setq ssf_seen (list (sslength (cadr (ssgetfirst)))
                                      (if (setq i (ssget "_I")) (sslength i))))
                 (princ))
               (defun c:ssfclear () (getpoint "\nPick: ") (sssetfirst nil nil) (princ)))"#,
        ));
        let mut lines: Vec<Handle> = host.doc.entities().map(|e| e.common().handle).collect();
        lines.sort_by_key(|h| h.value());
        assert_eq!(lines.len(), 2);

        // The real host drops the selection of a command that ends, then runs its script.
        let finish = |host: &mut MockHost, step: CommandStep| {
            host.selection.clear();
            if let CommandStep::Dispatch(script) = step {
                for line in script.lines() {
                    plugin.dispatch(host, line);
                }
            }
        };
        assert!(plugin.dispatch(&mut host, "SSFPICK"));
        let mut cmd = host.interactive_cmd.take().expect("the routine asks for a point");
        let step = cmd.on_point([0.5, 0.0, 0.0]);
        finish(&mut host, step);
        let mut selected = host.selection.clone();
        selected.sort_by_key(|h| h.value());
        assert_eq!(selected, lines);

        host.outputs.clear();
        assert!(plugin.dispatch(&mut host, "(princ ssf_seen)"));
        assert!(host.outputs.iter().any(|o| o.contains("(2 2)")), "{:?}", host.outputs);

        assert!(plugin.dispatch(&mut host, "SSFCLEAR"));
        let mut cmd = host.interactive_cmd.take().expect("the routine asks for a point");
        let step = cmd.on_point([0.5, 0.0, 0.0]);
        finish(&mut host, step);
        assert!(host.selection.is_empty());
    }

    #[test]
    fn test_opencad_lisp_radical_stream_load_and_dispatch() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;

        let code = std::fs::read_to_string("scripts/test_radical_stream.lsp").unwrap();
        let ok_load = plugin.dispatch(&mut host, &format!("LSPRUN {code}"));
        assert!(ok_load, "Loading test_radical_stream.lsp must succeed");

        assert!(crate::rust_lisp::has_lisp_command("AUTOLINE"), "AUTOLINE must be registered");
        assert!(crate::rust_lisp::has_lisp_command("PAUSELINE"), "PAUSELINE must be registered");
        assert!(crate::rust_lisp::has_lisp_command("RADICAL_SPIRAL"), "RADICAL_SPIRAL must be registered");
        assert!(crate::rust_lisp::has_lisp_command("RADICAL_STRESS_GRID"), "RADICAL_STRESS_GRID must be registered");

        // Test running AUTOLINE through dispatch
        let ok_run = plugin.dispatch(&mut host, "AUTOLINE");
        assert!(ok_run, "Dispatching AUTOLINE must succeed");

        // Verify command stream was captured
        let shared = host.shared_commands.lock().unwrap();
        assert!(shared.iter().any(|c| c.contains("LINE")), "Expected streamed LINE command in: {:?}", *shared);
    }

    #[test]
    fn celweight_and_cetransparency_are_read_and_set() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let cases = [
            ("(list (getvar \"CELWEIGHT\") (getvar \"CETRANSPARENCY\"))", "(-1 -1)"),
            ("(setvar \"CELWEIGHT\" 25)", "25"),
            ("(setvar \"CETRANSPARENCY\" 30)", "30"),
            ("(list (getvar \"CELWEIGHT\") (getvar \"CETRANSPARENCY\"))", "(25 30)"),
            // Not a standard lineweight, not a transparency: refused, the value stays.
            ("(vl-catch-all-error-p (vl-catch-all-apply 'setvar '(\"CELWEIGHT\" 26)))", "T"),
            ("(vl-catch-all-error-p (vl-catch-all-apply 'setvar '(\"CETRANSPARENCY\" 91)))", "T"),
            ("(setvar \"CETRANSPARENCY\" -2)", "-2"),
            ("(list (getvar \"CELWEIGHT\") (getvar \"CETRANSPARENCY\"))", "(25 -2)"),
        ];
        for (expr, want) in cases {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}");
            assert_eq!(host.outputs.last().map(|s| s.as_str()), Some(want), "{expr}");
        }
        assert!(host.commands.iter().any(|c| c.trim() == "SETVAR CELWEIGHT 25"), "{:?}", host.commands);
        assert!(host.commands.iter().any(|c| c.trim() == "SETVAR CETRANSPARENCY 30"), "{:?}", host.commands);
    }

    #[test]
    fn dimension_style_variables_reach_the_host() {
        // The next dimensions take DIM* variables from the host's SETVAR, which lays them
        // over the current dimension style; the header alone is not enough.
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        for (expr, want) in [
            ("(setvar \"DIMTXT\" 7.0)", "7.0"),
            ("(setvar \"DIMASZ\" 3.5)", "3.5"),
            ("(setvar \"DIMDEC\" 1)", "1"),
            ("(setvar \"DIMTAD\" 1)", "1"),
        ] {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}");
            assert_eq!(host.outputs.last().map(|s| s.as_str()), Some(want), "{expr}");
        }
        for want in ["SETVAR DIMTXT", "SETVAR DIMASZ", "SETVAR DIMDEC 1", "SETVAR DIMTAD 1"] {
            assert!(host.commands.iter().any(|c| c.trim().starts_with(want)), "{want}: {:?}", host.commands);
        }
    }

    #[test]
    fn angbase_is_set_in_radians() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        host.outputs.clear();
        assert!(plugin.dispatch(&mut host, "(setvar \"ANGBASE\" (/ pi 2))"));
        assert_eq!(host.outputs.last().map(|s| s.as_str()), Some("1.5708"));
        assert!((host.document().header.angle_base - std::f64::consts::FRAC_PI_2).abs() < 1e-12);
        assert!(host.commands.iter().any(|c| c.trim() == "SETVAR ANGBASE 90"), "{:?}", host.commands);
    }

    /// What porting routines ran into (#5219, #5220, #5221, #5223).
    #[test]
    fn entnext_ends_spaced_words_stay_whole_handles_and_groups() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let mut run = |expr: &str| {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}");
            host.outputs.last().cloned().unwrap_or_default()
        };
        run("(entmake '((0 . \"LINE\") (8 . \"0\") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0)))");
        run("(entmake '((0 . \"CIRCLE\") (8 . \"0\") (10 50.0 0.0 0.0) (40 . 10.0)))");
        // entnext reaches nil after the last entity.
        assert_eq!(
            run("(progn (setq e (entnext) n 0) (while (and e (< n 100)) (setq e (entnext e) n (1+ n))) n)"),
            "2"
        );
        // HandleToObject finds an object by its handle.
        assert_eq!(
            run("(vla-get-ObjectName (vla-HandleToObject (vla-get-ActiveDocument (vlax-get-acad-object)) (cdr (assoc 5 (entget (entlast))))))"),
            "\"AcDbCircle\""
        );
        // `*` makes an unnamed group.
        let name = run("(vla-get-Name (vla-add (vla-get-Groups (vla-get-ActiveDocument (vlax-get-acad-object))) \"*\"))");
        assert!(name.starts_with("\"*A"), "{name}");
        // A group entmakex made takes its name from dictadd.
        assert_eq!(
            run(concat!(
                "(progn (setq g (entmakex (list '(0 . \"GROUP\") '(100 . \"AcDbGroup\") '(300 . \"\") '(70 . 1) '(71 . 1) (cons 340 (entlast)))))",
                " (dictadd (cdr (assoc -1 (dictsearch (namedobjdict) \"ACAD_GROUP\"))) \"BEAM\" g)",
                " (vla-get-Count (vla-item (vla-get-Groups (vla-get-ActiveDocument (vlax-get-acad-object))) \"BEAM\")))"
            )),
            "1"
        );
        // A word with spaces stays one answer.
        host.commands.clear();
        assert!(plugin.dispatch(&mut host, "(command \"_.-DIMSTYLE\" \"_R\" \"RBCT DIM 20\")"));
        assert!(
            host.commands.iter().any(|c| c.contains("\"RBCT DIM 20\"")),
            "{:?}",
            host.commands
        );
    }

    #[test]
    fn findfile_and_load_dialog_look_in_the_drawing_folder() {
        use ocs_plugin_api::host::HostSettingValue::Text;
        let dir = std::env::temp_dir().join("ocs_lisp_findfile_drawing_folder");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("findfile_probe.dcl"), "probe : dialog { label = \"Probe\"; ok_only; }").unwrap();
        let mut prefix = dir.to_string_lossy().into_owned();
        prefix.push(std::path::MAIN_SEPARATOR);
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        host.sysvars.insert("DWGPREFIX".into(), Text(prefix));
        let cases = [
            // A plain path, the way the drawing folder reads.
            ("(= (findfile \"findfile_probe.dcl\") (strcat (getvar \"DWGPREFIX\") \"findfile_probe.dcl\"))", "T"),
            ("(findfile \"findfile_missing.dcl\")", "nil"),
            ("(> (load_dialog \"findfile_probe.dcl\") 0)", "T"),
        ];
        for (expr, want) in cases {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}");
            assert_eq!(host.outputs.last().map(|s| s.as_str()), Some(want), "{expr}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_opencad_lisp_setvar_dynmode_and_ctab_host_dispatch() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;

        // 1. Set DYNMODE to 0 via OpenCAD LISP and verify SETVAR DYNMODE 0 is executed on the host
        let ok_dyn = plugin.dispatch(&mut host, "(setvar \"DYNMODE\" 0)");
        assert!(ok_dyn);
        assert!(
            host.commands.iter().any(|c| c.trim() == "SETVAR DYNMODE 0"),
            "Expected 'SETVAR DYNMODE 0' in host.commands, got: {:?}",
            host.commands
        );

        // Verify getvar reads live DYNMODE value
        host.outputs.clear();
        let ok_get_dyn = plugin.dispatch(&mut host, "(getvar \"DYNMODE\")");
        assert!(ok_get_dyn);
        assert_eq!(host.outputs.last().map(|s| s.as_str()), Some("0"));

        // 2. Set OSMODE to 35 via OpenCAD LISP and verify both HeaderVariables and SETVAR OSMODE 35 are updated
        let ok_osmode = plugin.dispatch(&mut host, "(setvar \"OSMODE\" 35)");
        assert!(ok_osmode);
        assert_eq!(host.doc.header.object_snap_mode, 35);
        assert!(
            host.commands.iter().any(|c| c.trim() == "SETVAR OSMODE 35"),
            "Expected 'SETVAR OSMODE 35' in host.commands, got: {:?}",
            host.commands
        );

        // 3. Set CTAB to Layout1 via OpenCAD LISP and verify TableOperation::LayoutSetCurrent updated host CTAB
        host.outputs.clear();
        let ok_ctab = plugin.dispatch(&mut host, "(setvar \"CTAB\" \"Layout1\")");
        assert!(ok_ctab);
        let ok_get_ctab = plugin.dispatch(&mut host, "(getvar \"CTAB\")");
        assert!(ok_get_ctab);
        assert_eq!(host.outputs.last().map(|s| s.as_str()), Some("\"Layout1\""));
    }

    #[test]
    fn the_values_commands_start_with_reach_the_host() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        for (code, command) in [
            ("(setvar \"FILLETRAD\" 5.0)", "SETVAR FILLETRAD 5"),
            ("(setvar \"CHAMFERA\" 2.5)", "SETVAR CHAMFERA 2.5"),
            ("(setvar \"TRIMMODE\" 0)", "SETVAR TRIMMODE 0"),
            ("(setvar \"OFFSETDIST\" -1.0)", "SETVAR OFFSETDIST -1"),
            ("(setvar \"POLYSIDES\" 5)", "SETVAR POLYSIDES 5"),
            ("(setvar \"PLINEWID\" 0.5)", "SETVAR PLINEWID 0.5"),
            ("(setvar \"CHAMFERD\" (/ pi 2))", "SETVAR CHAMFERD 90"),
        ] {
            assert!(plugin.dispatch(&mut host, code), "{code}");
            // A real may be written with more decimals than the example.
            let (name, number) = command.rsplit_once(' ').unwrap();
            let number: f64 = number.parse().unwrap();
            assert!(
                host.commands.iter().any(|sent| {
                    sent.trim().rsplit_once(' ').is_some_and(|(sent_name, sent_number)| {
                        sent_name == name
                            && sent_number.parse::<f64>().is_ok_and(|n| (n - number).abs() < 1e-9)
                    })
                }),
                "{command} not in {:?}",
                host.commands
            );
        }
    }

    #[test]
    fn getvar_gives_host_values_their_type() {
        use ocs_plugin_api::host::HostSettingValue::{Number, Text};
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        host.sysvars.insert("OSMODE".into(), Number(16383.0));
        host.sysvars.insert("TILEMODE".into(), Number(0.0));
        host.sysvars.insert("LTSCALE".into(), Number(1.0));
        host.sysvars.insert("INSBASE".into(), Text("1,2,3".into()));
        let cases = [
            ("(logand 16384 (getvar \"OSMODE\"))", "0"),
            ("(type (getvar \"OSMODE\"))", "INT"),
            ("(getvar \"TILEMODE\")", "0"),
            ("(getvar \"LTSCALE\")", "1.0"),
            ("(getvar \"INSBASE\")", "(1.0 2.0 3.0)"),
            // Not answered by the host: the local values.
            ("(logand 8 (getvar \"UNDOCTL\"))", "0"),
            ("(zerop (getvar \"WORLDUCS\"))", "nil"),
            ("(getvar \"VIEWDIR\")", "(0.0 0.0 1.0)"),
            ("(getvar \"UCSXDIR\")", "(1.0 0.0 0.0)"),
            ("(type (getvar \"PSTYLEMODE\"))", "INT"),
            ("(type (getvar \"TEMPPREFIX\"))", "STR"),
        ];
        for (expr, want) in cases {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}");
            assert_eq!(host.outputs.last().map(|s| s.as_str()), Some(want), "{expr}");
        }
    }

    #[test]
    fn dimension_variables_come_from_the_drawing() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        host.doc.header.dim_zero_suppression = 0;
        host.doc.header.dim_text_height = 4.572;
        host.doc.header.dim_text_inside_horizontal = true;
        let cases = [
            ("(getvar \"DIMZIN\")", "0"),
            ("(getvar \"DIMTXT\")", "4.572"),
            ("(getvar \"DIMTIH\")", "1"),
            // rtos keeps the trailing zeros when DIMZIN says so.
            ("(rtos 1.5 2 3)", "\"1.500\""),
            ("(progn (setvar \"DIMZIN\" 8) (rtos 1.5 2 3))", "\"1.5\""),
            ("(progn (setvar \"DIMPOST\" \"<> mm\") (getvar \"DIMPOST\"))", "\"<> mm\""),
        ];
        for (expr, want) in cases {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}");
            assert_eq!(host.outputs.last().map(|s| s.as_str()), Some(want), "{expr}");
        }
        assert_eq!(host.doc.header.dim_zero_suppression, 8);
        assert_eq!(host.doc.header.dim_post, "<> mm");
    }

    #[test]
    fn tblsearch_lists_a_dimension_style() {
        use ocs_plugin_api::host::codec::tables::DimStyle;
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let mut ds = DimStyle::new("Site");
        ds.dimtxt = 4.572;
        ds.dimzin = 0;
        ds.dimpost = "<> m".into();
        ds.dimatfit = 3;
        ds.dimtmove = 1;
        let _ = host.doc.dim_styles.add(ds);
        let cases = [
            ("(length (tblsearch \"DIMSTYLE\" \"Site\"))", "58"),
            (
                "(mapcar '(lambda (c) (cdr (assoc c (tblsearch \"DIMSTYLE\" \"Site\")))) '(2 3 140 78 287))",
                "(\"Site\" \"<> m\" 4.572 0 4)",
            ),
            ("(cdr (assoc 78 (tblnext \"DIMSTYLE\" T)))", "0"),
        ];
        for (expr, want) in cases {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}");
            assert_eq!(host.outputs.last().map(|s| s.as_str()), Some(want), "{expr}");
        }
    }

    #[test]
    fn setvar_dimstyle_loads_the_styles_values_into_the_dim_variables() {
        use ocs_plugin_api::host::codec::tables::DimStyle;
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let mut ds = DimStyle::new("Site");
        ds.dimtxt = 4.572;
        ds.dimasz = 3.0;
        ds.dimzin = 8;
        ds.dimtad = 1;
        ds.dimdec = 4;
        ds.dimtih = false;
        ds.dimpost = "<> mm".into();
        let _ = host.doc.dim_styles.add(ds);
        assert!(plugin.dispatch(&mut host, "(getvar \"DIMTXT\")"));
        assert_eq!(host.outputs.last().map(|s| s.as_str()), Some("0.18"));
        let cases = [
            ("(progn (setvar \"DIMSTYLE\" \"Site\") (getvar \"DIMSTYLE\"))", "\"Site\""),
            ("(getvar \"DIMTXT\")", "4.572"),
            ("(list (getvar \"DIMASZ\") (getvar \"DIMZIN\") (getvar \"DIMTAD\") (getvar \"DIMDEC\"))", "(3.0 8 1 4)"),
            ("(getvar \"DIMTIH\")", "0"),
            ("(getvar \"DIMPOST\")", "\"<> mm\""),
        ];
        for (expr, want) in cases {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}");
            assert_eq!(host.outputs.last().map(|s| s.as_str()), Some(want), "{expr}");
        }
    }

    #[test]
    fn activex_constants_and_ldata_default() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let cases = [
            ("(list acRed acByLayer acTrue acModelSpace acExtendNone acSelectionSetAll)", "(1 256 1 1 0 5)"),
            ("(list acLnWtByLayer acLnWt025 acAttributeModeConstant acArrowNone)", "(-1 25 2 19)"),
            ("(progn (vlax-ldata-put \"tdict\" \"k\" 1) (vlax-ldata-get \"tdict\" \"k\" 99))", "1"),
            ("(vlax-ldata-get \"tdict\" \"nokey\" 99)", "99"),
            ("(vlax-ldata-get \"tdict\" \"nokey\")", "nil"),
            // Names match without regard to case; a key keeps its first spelling.
            ("(progn (vlax-ldata-put \"TDict\" \"kB\" 2) (vlax-ldata-get \"tdict\" \"KB\"))", "2"),
            ("(progn (vlax-ldata-put \"tdict\" \"z\" \"s\") (vlax-ldata-list \"TDICT\"))", "((\"k\" . 1) (\"kB\" . 2) (\"z\" . \"s\"))"),
            ("(list (vlax-ldata-delete \"tdict\" \"Z\") (vlax-ldata-delete \"tdict\" \"Z\"))", "(T nil)"),
        ];
        for (expr, want) in cases {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}");
            assert_eq!(host.outputs.last().map(|s| s.as_str()), Some(want), "{expr}");
        }
    }

    /// A civil surface: found by its type, its name and levels.
    #[test]
    fn civil_surfaces_answer_through_vla() {
        use ocs_plugin_api::host::codec::classes::aec::civil as c3d;
        let mut host = MockHost::new();
        let square = |z: [f64; 4]| {
            let at = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
            [0, 1, 2, 3].map(|i| ocs_plugin_api::host::codec::types::Vector3::new(at[i].0, at[i].1, z[i]))
        };
        let mut add = |name: &str, z: [f64; 4]| {
            c3d::add_tin_surface_from_triangles(&mut host.doc, name, &square(z), &[[0, 1, 2], [0, 2, 3]], &[false; 2], None).unwrap()
        };
        let base = add("EG", [100.0, 110.0, 110.0, 100.0]);
        add("FG", [105.0; 4]);
        let plugin = OpenCadLispPlugin;
        let load = format!("(setq eg (vlax-ename->vla-object (handent \"{:X}\")))", base.value());
        assert!(plugin.dispatch(&mut host, &load));
        let cases = [
            ("(sslength (ssget \"X\" '((0 . \"AECC_TIN_SURFACE\"))))", "2"),
            ("(cdr (assoc 0 (entget (vlax-vla-object->ename eg))))", "\"AECC_TIN_SURFACE\""),
            ("(list (vla-get-name eg) (vla-get-objectname eg))", "(\"EG\" \"AeccDbSurfaceTin\")"),
            ("(vlax-invoke eg 'FindElevationAtXY 2.5 7)", "102.5"),
            ("(vlax-invoke-method eg 'FindElevationAtXY 10 10)", "110.0"),
            ("(vl-catch-all-error-p (vl-catch-all-apply 'vlax-invoke (list eg 'FindElevationAtXY 11 5)))", "T"),
            ("(list (vlax-get eg 'MinElevation) (vlax-get-property (vlax-get eg 'Statistics) 'MaxElevation))", "(100.0 110.0)"),
            ("(vl-catch-all-error-p (vl-catch-all-apply 'vlax-get (list eg 'CutVolume)))", "T"),
            ("(list (vlax-property-available-p eg 'AREA3D) (vlax-method-applicable-p eg 'FindElevationAtXY))", "(T T)"),
        ];
        for (expr, want) in cases {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}: {:?}", host.errors);
            assert_eq!(host.outputs.last().map(|s| s.as_str()), Some(want), "{expr}");
        }
    }

    #[test]
    fn view_variables_come_from_the_host_view() {
        use ocs_plugin_api::host::HostSettingValue::{Number, Text};
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        host.sysvars.insert("VIEWSIZE".into(), Number(50.0));
        host.sysvars.insert("VIEWCTR".into(), Text("10,20,0".into()));
        host.sysvars.insert("SCREENSIZE".into(), Text("1000,500".into()));
        let cases = [
            ("(getvar \"VIEWSIZE\")", "50.0"),
            ("(getvar \"VIEWCTR\")", "(10.0 20.0 0.0)"),
            // Points in the plane are two numbers.
            ("(getvar \"SCREENSIZE\")", "(1000.0 500.0)"),
            ("(/ (getvar 'VIEWSIZE) (cadr (getvar 'SCREENSIZE)))", "0.1"),
            ("(length (getvar \"LIMMAX\"))", "2"),
            // Read-only.
            ("(vl-catch-all-error-p (vl-catch-all-apply 'setvar '(\"SCREENSIZE\" (10 10))))", "T"),
            ("(vl-catch-all-error-p (vl-catch-all-apply 'setvar '(\"VIEWSIZE\" 10.0)))", "T"),
            ("(vl-catch-all-error-p (vl-catch-all-apply 'setvar '(\"VIEWCTR\" (1.0 1.0 0.0))))", "T"),
            ("(type (getvar \"LOCALROOTPREFIX\"))", "STR"),
            ("(type (getvar \"MYDOCUMENTSPREFIX\"))", "STR"),
            ("(vl-catch-all-error-p (vl-catch-all-apply 'setvar '(\"LOCALROOTPREFIX\" \"x\")))", "T"),
        ];
        for (expr, want) in cases {
            host.outputs.clear();
            assert!(plugin.dispatch(&mut host, expr), "{expr}");
            assert_eq!(host.outputs.last().map(|s| s.as_str()), Some(want), "{expr}");
        }
    }

    #[test]
    fn entmake_layer_creates_a_layer_record() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        assert!(plugin.dispatch(
            &mut host,
            r#"(entmake '((0 . "LAYER") (100 . "AcDbSymbolTableRecord") (100 . "AcDbLayerTableRecord") (2 . "Run - R07") (70 . 4) (62 . -3) (6 . "Continuous")))"#
        ));
        assert!(host.errors.is_empty(), "{:?}", host.errors);
        let layer = host.doc.layers.get("Run - R07").cloned().expect("layer created");
        assert!(layer.flags.locked, "70 bit 4 = locked");
        assert!(layer.flags.off, "negative 62 = off");
        assert_eq!(layer.color, ocs_plugin_api::host::codec::types::Color::Index(3));
    }

    /// `entmake` of the other table records (#5848). A kind the program has no
    /// table operation for gives nil and says so.
    #[test]
    fn entmake_makes_text_style_linetype_application_and_ucs_records() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let plugin = OpenCadLispPlugin;
        for (record, wanted) in [
            (
                r#"((0 . "STYLE") (100 . "AcDbSymbolTableRecord") (100 . "AcDbTextStyleTableRecord") (2 . "S2") (70 . 0) (40 . 0.0) (41 . 0.8) (50 . 0.0) (71 . 2) (42 . 2.5) (3 . "txt") (4 . ""))"#,
                &["TextStyleCreate", "S2", "width_factor: Some(0.8)", "Some(\"txt\")", "big_font_file: None", "backward: Some(true)"][..],
            ),
            (
                r#"((0 . "LTYPE") (2 . "DD") (70 . 0) (3 . "dash") (72 . 65) (73 . 2) (40 . 15.0) (49 . 10.0) (74 . 0) (49 . -5.0) (74 . 0))"#,
                &["LinetypeCreate", "DD", "dash", "[10.0, -5.0]"][..],
            ),
            (
                r#"((0 . "LTYPE") (2 . "GAS") (70 . 0) (3 . "gas") (72 . 65) (73 . 3) (40 . 12.0) (49 . 10.0) (74 . 0) (49 . -2.0) (74 . 2) (75 . 0) (46 . 0.5) (50 . 0.0) (44 . -1.0) (45 . -0.5) (9 . "G"))"#,
                &["LinetypeLoad", "A,10,-2,[", "S=0.5,R=0,X=-1,Y=-0.5]"][..],
            ),
            (r#"((0 . "APPID") (2 . "SPM") (70 . 0))"#, &["AppIdCreate", "SPM"][..]),
            (
                r#"((0 . "UCS") (2 . "Site") (70 . 0) (10 1.0 2.0 0.0) (11 0.0 1.0 0.0) (12 -1.0 0.0 0.0))"#,
                &["UcsCreate", "[1.0, 2.0, 0.0]", "[-1.0, 0.0, 0.0]"][..],
            ),
        ] {
            let mut host = MockHost::new();
            assert!(plugin.dispatch(&mut host, &format!("(princ (if (entmakex '{record}) \"made\" \"nil\"))")));
            assert_eq!(host.outputs.first().map(String::as_str), Some("made"), "{record}");
            let sent = host.batch_calls.last().cloned().unwrap_or_default();
            assert!(wanted.iter().all(|part| sent.contains(part)), "{sent}");
        }
        let mut host = MockHost::new();
        assert!(plugin.dispatch(&mut host, r#"(princ (entmake '((0 . "VPORT") (2 . "V"))))"#));
        assert_eq!(host.outputs.first().map(String::as_str), Some("nil"));
        assert!(host.infos.iter().any(|line| line.contains("VPORT")), "{:?}", host.infos);
    }

    /// Group 410 names the space of the new entity, whatever tab is current
    /// (#5851); a layout the drawing does not have makes nothing.
    #[test]
    fn entmake_draws_in_the_space_group_410_names() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let plugin = OpenCadLispPlugin;
        let mut host = MockHost::new();
        host.sysvars.insert("CTAB".into(), ocs_plugin_api::host::HostSettingValue::Text("Layout1".into()));
        let line = |space: &str| {
            format!(r#"(princ (if (entmake '((0 . "LINE") (8 . "0") (10 0. 0. 0.) (11 1. 0. 0.){space})) "made" "nil"))"#)
        };
        assert!(plugin.dispatch(&mut host, &line(r#" (410 . "Model")"#)));
        let sent = host.batch_calls.last().cloned().unwrap_or_default();
        assert!(sent.contains("BlockEntityAdd") && sent.contains("*Model_Space"), "{sent}");
        assert!(plugin.dispatch(&mut host, &line("")));
        assert_eq!(host.batch_calls.last().map(String::as_str), Some("add_entity"));
        host.outputs.clear();
        assert!(plugin.dispatch(&mut host, &line(r#" (410 . "Nowhere")"#)));
        assert_eq!(host.outputs.first().map(String::as_str), Some("nil"));
    }

    #[test]
    fn a_layout_page_setup_changes_through_entmod_and_activex() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let show = |host: &mut MockHost, expr: &str| {
            host.outputs.clear();
            host.errors.clear();
            assert!(plugin.dispatch(host, &format!("(princ {expr})")), "{expr}");
            assert!(host.errors.is_empty(), "{expr}: {:?}", host.errors);
            host.outputs.first().cloned().unwrap_or_default()
        };
        // The reporter's steps: entmod on the LAYOUT object reaches the drawing.
        show(
            &mut host,
            r#"(setq e (dictsearch (cdr (assoc -1 (dictsearch (namedobjdict) "ACAD_LAYOUT"))) "Layout1"))"#,
        );
        show(
            &mut host,
            "(entmod (subst (cons 44 420.0) (assoc 44 e) (subst (cons 45 297.0) (assoc 45 e) (subst (cons 40 7.5) (assoc 40 e) e))))",
        );
        assert_eq!(show(&mut host, "(cdr (assoc 40 (entget (cdr (assoc -1 e)))))"), "7.5");
        let layout = |host: &MockHost| {
            host.doc
                .objects
                .values()
                .find_map(|o| match o {
                    ocs_plugin_api::host::document::objects::ObjectType::Layout(l) if l.name == "Layout1" => {
                        Some(l.as_ref().clone())
                    }
                    _ => None,
                })
                .unwrap()
        };
        assert_eq!(layout(&host).plot_margin_left, 7.5);
        assert_eq!(layout(&host).max_limits, (420.0, 297.0), "the sheet follows the paper");

        // The IAcadLayout plot properties and methods.
        show(
            &mut host,
            r#"(setq lo (vla-item (vla-get-layouts (vla-get-activedocument (vlax-get-acad-object))) "Layout1"))"#,
        );
        show(&mut host, "(vla-put-PlotRotation lo 1)");
        assert_eq!(show(&mut host, "(vla-get-PlotRotation lo)"), "1");
        show(&mut host, "(vla-put-CenterPlot lo :vlax-true)");
        assert_eq!(show(&mut host, "(vla-get-CenterPlot lo)"), ":vlax-true");
        show(&mut host, r#"(vla-put-CanonicalMediaName lo "ISO_A3_(420.00_x_297.00_MM)")"#);
        assert_eq!(show(&mut host, "(vla-get-CanonicalMediaName lo)"), "ISO_A3_(420.00_x_297.00_MM)");
        show(&mut host, "(vla-put-PlotOrigin lo (vlax-3d-point 2.0 3.0 0.0))");
        assert_eq!(show(&mut host, "(vlax-safearray->list (vlax-variant-value (vla-get-PlotOrigin lo)))"), "(2.0 3.0)");
        show(&mut host, "(vla-GetPaperMargins lo 'll 'ur)");
        assert_eq!(show(&mut host, "(car (vlax-safearray->list ll))"), "7.5");
        show(&mut host, "(vla-GetPaperSize lo 'w 'h)");
        assert_eq!(show(&mut host, "(list w h)"), "(420.0 297.0)");
        let edited = layout(&host);
        assert_eq!((edited.plot_rotation, edited.plot_flags.plot_centered), (1, true));
        assert_eq!((edited.plot_origin_x, edited.plot_origin_y), (2.0, 3.0));

        // A value out of range changes nothing.
        host.errors.clear();
        assert!(plugin.dispatch(&mut host, "(vla-put-PlotRotation lo 7)"));
        assert_eq!(layout(&host).plot_rotation, 1);
    }

    #[test]
    fn table_records_change_through_entmod_and_skip_internal_entries() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let show = |host: &mut MockHost, expr: &str| {
            host.outputs.clear();
            host.errors.clear();
            assert!(plugin.dispatch(host, &format!("(princ {expr})")), "{expr}");
            host.outputs.first().cloned().unwrap_or_default()
        };
        assert!(plugin.dispatch(
            &mut host,
            r#"(entmake '((0 . "LAYER") (100 . "AcDbSymbolTableRecord") (100 . "AcDbLayerTableRecord") (2 . "TbA") (70 . 0) (62 . 3) (6 . "Continuous")))"#
        ));

        // Colour through entmod, then a rename that keeps the ename.
        assert!(plugin.dispatch(&mut host, r#"(setq e (tblobjname "LAYER" "TbA"))"#));
        show(&mut host, r#"(entmod (subst '(62 . 5) (assoc 62 (entget e)) (entget e)))"#);
        assert!(host.errors.is_empty(), "{:?}", host.errors);
        assert_eq!(
            host.doc.layers.get("TbA").map(|l| l.color),
            Some(ocs_plugin_api::host::codec::types::Color::Index(5))
        );
        show(&mut host, r#"(entmod (subst '(2 . "TbB") (assoc 2 (entget e)) (entget e)))"#);
        assert!(host.doc.layers.get("TbB").is_some(), "renamed: {:?}", host.errors);
        assert_eq!(show(&mut host, r#"(cdr (assoc 2 (entget e)))"#), "TbB");
        assert_eq!(show(&mut host, r#"(equal e (tblobjname "LAYER" "TbB"))"#), "T");

        // The record lists the real handle and the record classes.
        let groups = show(&mut host, r#"(mapcar 'car (entget e))"#);
        assert!(groups.starts_with("(-1 0 5 100 100 2 70"), "{groups}");

        // Text style oblique angle through entmod.
        assert!(plugin.dispatch(&mut host, r#"(setq s (tblobjname "STYLE" "Standard"))"#));
        show(&mut host, r#"(entmod (subst (cons 50 0.25) (assoc 50 (entget s)) (entget s)))"#);
        assert_eq!(show(&mut host, r#"(cdr (assoc 50 (tblsearch "STYLE" "Standard")))"#), "0.25");

        // A list without the name, or renaming layer 0, gives nil.
        assert_eq!(show(&mut host, r#"(entmod (list (cons -1 s) '(0 . "STYLE") '(40 . 3.0)))"#), "nil");
        assert_eq!(
            show(&mut host, r#"(progn (setq z (entget (tblobjname "LAYER" "0"))) (entmod (subst '(2 . "Zero") (assoc 2 z) z)))"#),
            "nil"
        );

        // Layout blocks and ByBlock/ByLayer are not listed; tblobjname finds them.
        assert_eq!(show(&mut host, r#"(tblsearch "BLOCK" "*Model_Space")"#), "nil");
        assert_eq!(show(&mut host, r#"(type (tblobjname "BLOCK" "*Model_Space"))"#), "ENAME");
        assert_eq!(
            show(&mut host, r#"(progn (setq l nil r (tblnext "LTYPE" T)) (while r (setq l (cons (cdr (assoc 2 r)) l) r (tblnext "LTYPE"))) (vl-position "ByLayer" l))"#),
            "nil"
        );

        // An unknown table is an error with the arguments.
        show(&mut host, r#"(tblnext "NOSUCHTABLE" T)"#);
        assert!(
            host.errors.iter().any(|e| e.contains("invalid table function argument(s): \"NOSUCHTABLE\" T")),
            "{:?}",
            host.errors
        );
    }

    #[test]
    fn ocs_vplayer_color_sends_one_batch_table_operation() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let sent = |host: &MockHost| match host.sysvars.get("TEST_VPCOLOR") {
            Some(ocs_plugin_api::host::HostSettingValue::Text(t)) => t.clone(),
            other => panic!("no LayerViewportColor reached the host: {other:?}"),
        };

        assert!(plugin.dispatch(&mut host, r#"(ocs-vplayer-color "Run - R##,Frame" 8)"#));
        assert_eq!(sent(&host), "Run - R##,Frame|None|[]|Index(8)");

        assert!(plugin.dispatch(&mut host, r#"(ocs-vplayer-color "Frame" '(128 128 128) "Sheet 01")"#));
        assert_eq!(
            sent(&host),
            "Frame|Some(\"Sheet 01\")|[]|Rgb { r: 128, g: 128, b: 128 }"
        );

        host.errors.clear();
        assert!(plugin.dispatch(&mut host, r#"(ocs-vplayer-color "Nothing*" 8)"#));
        assert!(
            host.errors.iter().any(|e| e.contains("no layer matches")),
            "the host's refusal reaches the command line: {:?}",
            host.errors
        );
        host.errors.clear();
        assert!(plugin.dispatch(&mut host, r#"(ocs-vplayer-color "Frame" 300)"#));
        assert!(!host.errors.is_empty(), "colour 300 is refused");
    }

    #[test]
    fn layer_and_layout_properties_through_activex() {
        use ocs_plugin_api::host::document::objects::ObjectType;
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        // A second paper layout behind the one every new drawing has.
        let (mut second, first_name) = host
            .doc
            .objects
            .values()
            .find_map(|o| match o {
                ObjectType::Layout(l) if l.name != "Model" => Some((l.clone(), l.name.clone())),
                _ => None,
            })
            .expect("a paper layout");
        second.name = "ItemsB".into();
        second.tab_order += 1;
        second.handle = host.doc.allocate_handle();
        host.doc.objects.insert(second.handle, ObjectType::Layout(second));

        let run = |host: &mut MockHost, code: &str| {
            host.errors.clear();
            host.outputs.clear();
            plugin.dispatch(host, code);
            (host.outputs.last().cloned().unwrap_or_default(), host.errors.join(" "))
        };
        let ok = |host: &mut MockHost, code: &str, want: &str| {
            let (out, errors) = run(host, code);
            assert!(errors.is_empty(), "{code}: {errors}");
            assert_eq!(out, want, "{code}");
        };
        ok(&mut host, r#"(progn
              (entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))
              (setq doc (vla-get-Document (vlax-ename->vla-object (entlast)))
                    lay (vla-Add (vla-get-Layers doc) "ItemsLay"))
              (vla-get-Name lay))"#, "\"ItemsLay\"");

        // Layer: the defaults, then written values.
        ok(&mut host, "(list (= (vla-get-Plottable lay) :vlax-true) (= (vla-get-Freeze lay) :vlax-false)
              (= (vla-get-LayerOn lay) :vlax-true) (vla-get-Description lay))", "(T T T \"\")");
        ok(&mut host, r#"(progn (vla-put-Plottable lay :vlax-false) (vla-put-Description lay "cable trays")
              (vla-put-Lineweight lay 35) (vla-put-Name lay "ItemsTray")
              (list (= (vla-get-Plottable lay) :vlax-false) (vla-get-Description lay)
                    (vla-get-Lineweight lay) (vla-get-Name lay)))"#, "(T \"cable trays\" 35 \"ItemsTray\")");
        let layer = host.doc.layers.get("ItemsTray").expect("renamed layer");
        assert!(!layer.is_plottable && layer.description == "cable trays");
        assert!(host.doc.layers.get("ItemsLay").is_none());
        assert!(!run(&mut host, "(vla-put-Lineweight lay 4000)").1.is_empty());

        // Layouts: Model is 0, the paper tabs follow from 1.
        ok(&mut host, r#"(progn (setq tabs (vla-get-Layouts doc) b (vla-Item tabs "ItemsB"))
              (list (vla-get-TabOrder (vla-Item tabs "Model")) (vla-get-TabOrder b)
                    (= (vla-get-ModelType b) :vlax-false)))"#, "(0 2 T)");
        ok(&mut host, r#"(progn (vla-put-TabOrder b 1) (vla-put-Name b "ItemsC")
              (list (vla-get-TabOrder b) (vla-get-Name b) (car (layoutlist))))"#,
            "(1 \"ItemsC\" \"ItemsC\")");
        ok(&mut host, &format!("(vla-get-TabOrder (vla-Item tabs \"{first_name}\"))"), "2");
        assert!(run(&mut host, "(vla-put-TabOrder b 3)").1.contains("from 1 to 2"));
        assert!(run(&mut host, "(vla-put-TabOrder (vla-Item tabs \"Model\") 1)").1.contains("Model"));

        // Linetypes: the collection finds what the drawing has.
        ok(&mut host, r#"(progn (setq lts (vla-get-Linetypes doc) n 0)
              (vlax-for lt lts (if (= (strcase (vla-get-Name lt)) "CONTINUOUS") (setq n (1+ n))))
              (list n (= (type (vla-get-Description (vla-Item lts "Continuous"))) 'STR)))"#, "(1 T)");
        assert!(!run(&mut host, "(vla-Item lts \"NoSuchLinetype\")").1.is_empty());
    }

    #[test]
    fn layout_copied_with_add_copyfrom_and_copyobjects() {
        use ocs_plugin_api::host::document::objects::ObjectType;
        use ocs_plugin_api::host::codec::entities::{Line, Viewport};
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let first = host
            .doc
            .objects
            .values_mut()
            .find_map(|o| match o {
                ObjectType::Layout(l) if l.name != "Model" => {
                    (l.paper_width, l.paper_height, l.plot_rotation) = (420.0, 297.0, 1);
                    (l.plot_scale_numerator, l.plot_scale_denominator) = (1.0, 50.0);
                    Some(l.name.clone())
                }
                _ => None,
            })
            .expect("a paper layout");
        let mut line = Line::default();
        line.end.x = 10.0;
        line.common.layer = "0".into();
        host.doc.add_entity_to_layout(EntityType::Line(line), &first).expect("line on the sheet");
        let mut viewport = Viewport::new();
        viewport.id = 2;
        host.doc.add_entity_to_layout(EntityType::Viewport(Box::new(viewport)), &first).expect("viewport");

        let run = |host: &mut MockHost, code: &str| {
            host.errors.clear();
            host.outputs.clear();
            plugin.dispatch(host, code);
            (host.outputs.last().cloned().unwrap_or_default(), host.errors.join(" "))
        };
        // As a tab-copy routine does it: a new layout, the page setup, then every object.
        let (out, errors) = run(&mut host, &format!(r#"(progn
              (entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))
              (setq doc (vla-get-Document (vlax-ename->vla-object (entlast)))
                    lays (vla-get-Layouts doc) old (vla-Item lays "{first}")
                    new (vla-Add lays "{first} (2)") objs nil)
              (vla-CopyFrom new old)
              (vlax-for o (vla-get-Block old) (setq objs (cons o objs)))
              (vla-CopyObjects doc
                (vlax-make-variant (vlax-safearray-fill
                  (vlax-make-safearray vlax-vbObject (cons 0 (1- (length objs)))) (reverse objs)))
                (vla-get-Block new))
              (setq names nil)
              (vlax-for o (vla-get-Block new) (setq names (cons (vla-get-ObjectName o) names)))
              (list (vla-get-Count (vla-get-Block old)) (reverse names)))"#));
        assert!(errors.is_empty(), "{errors}");
        let copied = format!("{first} (2)");
        let layouts: Vec<_> = host
            .doc
            .objects
            .values()
            .filter_map(|o| match o {
                ObjectType::Layout(l) => Some(l.clone()),
                _ => None,
            })
            .collect();
        let new = layouts.iter().find(|l| l.name == copied).expect("the new layout");
        assert_eq!(
            (new.paper_width, new.paper_height, new.plot_rotation, new.plot_scale_denominator),
            (420.0, 297.0, 1, 50.0)
        );
        let owned = |kind: fn(&EntityType) -> bool| {
            host.doc
                .entities()
                .filter(|e| e.common().owner_handle == new.block_record && kind(e))
                .count()
        };
        assert_eq!(owned(|e| matches!(e, EntityType::Line(_))), 1, "{out}");
        let ids: Vec<i16> = host
            .doc
            .entities()
            .filter_map(|e| match e {
                EntityType::Viewport(v) if v.common.owner_handle == new.block_record => Some(v.id),
                _ => None,
            })
            .collect();
        assert_eq!(ids.iter().filter(|id| **id == 1).count(), 1, "one sheet viewport: {ids:?}");
        assert!(ids.contains(&2), "{ids:?}");

        // Only into model space or a layout, and only a layout's page setup.
        assert!(!run(&mut host, r#"(vla-Add lays "Model")"#).1.is_empty());
        assert!(!run(&mut host, "(vla-CopyFrom new (vla-Item lays \"Model\"))").1.is_empty());
        assert_eq!(
            run(&mut host, "(list (vlax-method-applicable-p lays 'Add) (vlax-method-applicable-p new 'CopyFrom) (vlax-method-applicable-p doc 'CopyObjects))").0,
            "(T T T)"
        );
    }

    #[test]
    fn groups_added_filled_and_read_through_activex() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let run = |host: &mut MockHost, code: &str| {
            host.errors.clear();
            host.outputs.clear();
            plugin.dispatch(host, code);
            (host.outputs.last().cloned().unwrap_or_default(), host.errors.join(" "))
        };
        // As a routine groups what it drew: a free name, an empty group, then the objects.
        let (out, errors) = run(&mut host, r#"(progn
              (entmake '((0 . "LINE") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0)))
              (setq e1 (entlast))
              (entmake '((0 . "LINE") (10 0.0 1.0 0.0) (11 1.0 1.0 0.0)))
              (setq e2 (entlast)
                    doc (vla-get-Document (vlax-ename->vla-object e1))
                    groups (vla-get-Groups doc) n 1)
              (while (not (vl-catch-all-error-p
                            (vl-catch-all-apply 'vla-Item (list groups (strcat "ROW-" (itoa n))))))
                (setq n (1+ n)))
              (setq grp (vla-Add groups (strcat "ROW-" (itoa n))))
              (vla-AppendItems grp
                (vlax-make-variant (vlax-safearray-fill
                  (vlax-make-safearray vlax-vbObject '(0 . 1))
                  (mapcar 'vlax-ename->vla-object (list e1 e2)))))
              (vla-AppendItems grp (list (vlax-ename->vla-object e1)))
              (setq names nil)
              (vlax-for o grp (setq names (cons (vla-get-ObjectName o) names)))
              (list (vla-get-Name grp) (vla-get-Count grp) (vla-get-Count groups)
                    (vla-get-ObjectName (vla-Item groups 0)) names
                    (equal (vla-Item grp 1) (vlax-ename->vla-object e2))))"#);
        assert!(errors.is_empty(), "{errors}");
        assert_eq!(out, r#"("ROW-1" 2 1 "IAcadGroup" ("AcDbLine" "AcDbLine") T)"#);

        assert!(!run(&mut host, r#"(vla-Add groups "row-1")"#).1.is_empty(), "taken");
        assert!(!run(&mut host, r#"(vla-Item groups "Nope")"#).1.is_empty());
        assert_eq!(
            run(&mut host, "(list (vlax-method-applicable-p groups 'Add) (vlax-method-applicable-p grp 'AppendItems) (vlax-method-applicable-p doc 'SaveAs))").0,
            "(T T T)"
        );
        let (_, errors) = run(&mut host, r#"(vla-SaveAs doc "C:/Jobs/A.rev2.dwg")"#);
        assert!(errors.is_empty(), "{errors}");
        assert_eq!(host.commands.last().map(String::as_str), Some("SAVEAS C:/Jobs/A.rev2.dwg"));

        // Take one out, refuse one that is not in it, then delete the group.
        let (out, _) = run(&mut host, r#"(list
              (progn (vla-RemoveItems grp (list (vlax-ename->vla-object e1))) (vla-get-Count grp))
              (vl-catch-all-error-p (vl-catch-all-apply 'vla-RemoveItems (list grp (list (vlax-ename->vla-object e1)))))
              (vla-get-Count grp)
              (vlax-method-applicable-p grp 'RemoveItems)
              (progn (vla-Delete grp) (vla-get-Count groups)))"#);
        assert_eq!(out, "(1 T 1 T 0)");
    }

    #[test]
    fn test_opencad_lisp_error_prints_function_and_lsperr() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;

        let ok_def = plugin.dispatch(
            &mut host,
            r#"(progn
                (defun calc-offset (base delta / total)
                  (setq total (+ base delta))
                  (* total 2))
                (defun c:badoffset ()
                  (calc-offset 10 "not-a-number")))"#,
        );
        assert!(ok_def);

        host.errors.clear();
        host.outputs.clear();
        let ok_run = plugin.dispatch(&mut host, "BADOFFSET");
        assert!(ok_run);

        // 1. OCS command line should ONLY receive the concise function error, with no multi-line output clutter
        assert_eq!(
            host.errors,
            vec!["OpenCAD LISP Error in CALC-OFFSET: Type error in +: expected number, got \"not-a-number\" [(+ BASE DELTA)] (line 3)".to_string()],
            "Expected concise function error on OCS command line, got: {:?}",
            host.errors
        );
        assert!(
            host.outputs.is_empty(),
            "OCS command line outputs should not be cluttered with multi-line stack trace, got: {:?}",
            host.outputs
        );

        // 2. Full diagnostic (sent to OCIDE console when open and stored in LAST_LISP_ERROR) must contain all details
        let full_ide_err = crate::rust_lisp::get_last_lisp_error().expect("full error should be stored");
        assert!(full_ide_err.contains("Type error in +: expected number, got \"not-a-number\""));
        assert!(full_ide_err.contains("; in expression: (+ BASE DELTA)"));
        assert!(full_ide_err.contains("; in function:") && full_ide_err.contains("(CALC-OFFSET 10 \"not-a-number\")"));
        assert!(full_ide_err.contains("; definition:") && full_ide_err.contains("(DEFUN CALC-OFFSET (BASE DELTA / TOTAL) (SETQ TOTAL (+ BASE DELTA)) (* TOTAL 2))"));
        assert!(full_ide_err.contains("; called from:") && full_ide_err.contains("(C:BADOFFSET)"));

        // 3. Verify LSPERR reprints the full error diagnostic when explicitly requested
        host.errors.clear();
        host.outputs.clear();
        let ok_lsperr = plugin.dispatch(&mut host, "LSPERR");
        assert!(ok_lsperr);
        assert!(
            host.errors
                .iter()
                .any(|e| e.contains("Last OpenCAD LISP Error: Type error in +")),
            "Expected LSPERR headline, got: {:?}",
            host.errors
        );
        assert!(
            host.outputs
                .iter()
                .any(|o| o.contains("(DEFUN CALC-OFFSET")),
            "Expected LSPERR to output function definition, got: {:?}",
            host.outputs
        );
    }

    #[test]
    fn test_api_v28_manifest_and_document_changed_delta_tracks_tab() {
        let manifest = include_str!("../plugin.toml");
        let expected_line = format!("api_version = {}", ocs_plugin_api::API_VERSION);
        assert!(
            manifest.lines().any(|line| line.trim() == expected_line),
            "plugin.toml must declare `{expected_line}` to match ocs_plugin_api::API_VERSION"
        );
        assert!(ocs_plugin_api::API_VERSION >= 28);

        let mut plugin = OpenCadLispPlugin;
        let prev_tab = crate::context::get_active_tab_id();
        plugin.on_notification(
            None,
            HostNotification::DocumentChangedDelta {
                tab_id: 987654,
                version: 1,
                added: Vec::new(),
                modified: Vec::new(),
                deleted: Vec::new(),
                records: Vec::new(),
                snapshot: None,
                full_refresh_required: false,
            },
        );
        assert_eq!(crate::context::get_active_tab_id(), 987654);
        crate::context::set_active_tab_id(prev_tab);
    }

    #[test]
    fn test_vla_undo_mark_groups_entities_and_handles_nesting() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();

        // 1. Basic vla-StartUndoMark / vla-EndUndoMark wrapping two entmake calls
        let ok = crate::rust_lisp::eval_lisp_expr(
            "(progn \
               (setq doc (vla-get-ActiveDocument (vlax-get-acad-object))) \
               (vla-StartUndoMark doc) \
               (entmake '((0 . \"LINE\") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0))) \
               (entmake '((0 . \"CIRCLE\") (10 5.0 5.0 0.0) (40 . 2.0))) \
               (vla-EndUndoMark doc))",
            &mut host,
        );
        assert!(ok, "Expected vla-StartUndoMark/EndUndoMark eval to succeed; errors: {:?}", host.errors);
        assert_eq!(
            host.undo_events,
            vec!["push:OpenCAD LISP", "begin:OpenCAD LISP", "add_entity", "add_entity", "end"]
        );

        // 2. vlax-invoke StartUndoMark / EndUndoMark
        host.undo_events.clear();
        let ok = crate::rust_lisp::eval_lisp_expr(
            "(progn \
               (setq doc (vla-get-ActiveDocument (vlax-get-acad-object))) \
               (vlax-invoke doc 'StartUndoMark) \
               (entmake '((0 . \"LINE\") (10 0.0 1.0 0.0) (11 5.0 1.0 0.0))) \
               (vlax-invoke doc 'EndUndoMark))",
            &mut host,
        );
        assert!(ok, "Expected vlax-invoke StartUndoMark/EndUndoMark eval to succeed; errors: {:?}", host.errors);
        assert_eq!(
            host.undo_events,
            vec!["push:OpenCAD LISP", "begin:OpenCAD LISP", "add_entity", "end"]
        );

        // 3. Nested StartUndoMark / EndUndoMark keeps one outer group open until outermost EndUndoMark
        host.undo_events.clear();
        let ok = crate::rust_lisp::eval_lisp_expr(
            "(progn \
               (setq doc (vla-get-ActiveDocument (vlax-get-acad-object))) \
               (vla-StartUndoMark doc) \
               (entmake '((0 . \"LINE\") (10 0.0 2.0 0.0) (11 5.0 2.0 0.0))) \
               (vla-StartUndoMark doc) \
               (entmake '((0 . \"LINE\") (10 0.0 3.0 0.0) (11 5.0 3.0 0.0))) \
               (vla-EndUndoMark doc) \
               (entmake '((0 . \"LINE\") (10 0.0 4.0 0.0) (11 5.0 4.0 0.0))) \
               (vla-EndUndoMark doc) \
               (vla-EndUndoMark doc))",
            &mut host,
        );
        assert!(ok, "Expected nested undo mark eval to succeed; errors: {:?}", host.errors);
        assert_eq!(
            host.undo_events,
            vec!["push:OpenCAD LISP", "begin:OpenCAD LISP", "add_entity", "add_entity", "add_entity", "end"]
        );
    }

    /// A run with no undo marks of its own is still one undo step (#4349).
    #[test]
    fn test_a_lisp_run_is_one_undo_step() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let ok = crate::rust_lisp::eval_lisp_expr(
            "(entmake '((0 . \"LINE\") (10 -500.0 -500.0 0.0) (11 -400.0 -400.0 0.0)))",
            &mut host,
        );
        assert!(ok, "errors: {:?}", host.errors);
        assert_eq!(host.undo_events, vec!["push:OpenCAD LISP", "add_entity"]);
    }

    #[test]
    fn test_vla_undo_mark_closes_on_error_and_exit() {
        // It raises a LISP error on purpose: the message must not land in a test that reads errors.
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();

        // 1. Runtime error inside an open undo mark must still close the host undo group
        let ok = crate::rust_lisp::eval_lisp_expr(
            "(progn \
               (setq doc (vla-get-ActiveDocument (vlax-get-acad-object))) \
               (vla-StartUndoMark doc) \
               (entmake '((0 . \"LINE\") (10 0.0 0.0 0.0) (11 1.0 0.0 0.0))) \
               (/ 1 0))",
            &mut host,
        );
        assert!(!ok, "Expected division by zero to fail");
        assert_eq!(
            host.undo_events,
            vec!["push:OpenCAD LISP", "begin:OpenCAD LISP", "add_entity", "end"]
        );

        // 2. Early (exit) inside an open undo mark must also close the host undo group
        host.undo_events.clear();
        let _ = crate::rust_lisp::eval_lisp_expr(
            "(progn \
               (setq doc (vla-get-ActiveDocument (vlax-get-acad-object))) \
               (vla-StartUndoMark doc) \
               (entmake '((0 . \"LINE\") (10 0.0 0.0 0.0) (11 2.0 0.0 0.0))) \
               (exit))",
            &mut host,
        );
        assert_eq!(
            host.undo_events,
            vec!["push:OpenCAD LISP", "begin:OpenCAD LISP", "add_entity", "end"]
        );

        // 3. Subsequent normal undo mark still works cleanly after cleanup
        host.undo_events.clear();
        let ok = crate::rust_lisp::eval_lisp_expr(
            "(progn \
               (setq doc (vla-get-ActiveDocument (vlax-get-acad-object))) \
               (vla-StartUndoMark doc) \
               (vla-EndUndoMark doc))",
            &mut host,
        );
        assert!(ok);
        assert_eq!(host.undo_events, vec!["push:OpenCAD LISP", "begin:OpenCAD LISP", "end"]);
    }

    #[test]
    fn test_debug_host_forwards_undo_groups_synchronously() {
        struct RecordingUndoSender {
            events: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        }

        impl ocs_plugin_api::host::PluginRequestSender for RecordingUndoSender {
            fn request(
                &self,
                req: ocs_plugin_api::ipc::protocol::PluginRequest,
            ) -> Result<
                ocs_plugin_api::ipc::protocol::PluginResponse,
                ocs_plugin_api::host::PluginRequestError,
            > {
                match req {
                    ocs_plugin_api::ipc::protocol::PluginRequest::BeginUndoGroup { label } => {
                        self.events.lock().unwrap().push(format!("begin:{label}"));
                    }
                    ocs_plugin_api::ipc::protocol::PluginRequest::PushUndo { label } => {
                        self.events.lock().unwrap().push(format!("push:{label}"));
                    }
                    ocs_plugin_api::ipc::protocol::PluginRequest::EndUndoGroup => {
                        self.events.lock().unwrap().push("end".to_string());
                    }
                    _ => {}
                }
                Ok(ocs_plugin_api::ipc::protocol::PluginResponse::Ok)
            }
        }

        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sender: std::sync::Arc<dyn ocs_plugin_api::host::PluginRequestSender> =
            std::sync::Arc::new(RecordingUndoSender {
                events: std::sync::Arc::clone(&events),
            });
        let mut host = crate::context::DebugHost::new(Some(sender));
        host.begin_undo_group("OpenCAD LISP");
        host.push_undo("Single Step");
        host.end_undo_group();

        // Synchronous ordering must already be present immediately with zero sleep
        let recorded = events.lock().unwrap().clone();
        assert_eq!(
            recorded,
            vec!["begin:OpenCAD LISP", "push:Single Step", "end"]
        );
    }

    #[test]
    fn test_issue_14_dxf_radians_and_lwpolyline_bulges_roundtrip() {
        let mut host = MockHost::new();
        let pi = std::f64::consts::PI;

        // 1. ARC angles in radians (50 = 0, 51 = pi/2)
        assert!(rust_lisp::eval_lisp_expr(
            &format!(
                "(entmake '((0 . \"ARC\") (8 . \"0\") (10 10.0 20.0 0.0) (40 . 5.0) (50 . 0.0) (51 . {})))",
                pi / 2.0
            ),
            &mut host
        ));
        let arc_h = host.doc.entities().last().unwrap().common().handle;
        if let Some(EntityType::Arc(a)) = host.doc.get_entity(arc_h) {
            assert!((a.start_angle - 0.0).abs() < 1e-9);
            assert!((a.end_angle - pi / 2.0).abs() < 1e-9);
        } else {
            panic!("expected Arc entity");
        }
        host.outputs.clear();
        assert!(rust_lisp::eval_lisp_expr(
            "(cdr (assoc 51 (entget (entlast))))",
            &mut host
        ));
        let out_arc: f64 = host.outputs.last().unwrap().trim().parse().expect("numeric arc angle");
        assert!(
            (out_arc - pi / 2.0).abs() < 1e-4,
            "expected radians ({:.5}), got {out_arc}",
            pi / 2.0
        );

        // 2. TEXT and INSERT rotation in radians (50 = pi/4)
        assert!(rust_lisp::eval_lisp_expr(
            &format!(
                "(entmake '((0 . \"TEXT\") (1 . \"Hi\") (10 0.0 0.0 0.0) (40 . 2.5) (50 . {})))",
                pi / 4.0
            ),
            &mut host
        ));
        let txt_h = host.doc.entities().last().unwrap().common().handle;
        if let Some(EntityType::Text(t)) = host.doc.get_entity(txt_h) {
            assert!((t.rotation - pi / 4.0).abs() < 1e-9);
        } else {
            panic!("expected Text entity");
        }

        // 3. LWPOLYLINE bulges stay bound to their exact vertices (including closing vertex!)
        assert!(rust_lisp::eval_lisp_expr(
            "(entmake '((0 . \"LWPOLYLINE\") (70 . 1) (10 0.0 0.0) (42 . 0.5) (10 10.0 0.0) (42 . 0.0) (10 10.0 10.0) (42 . -0.25)))",
            &mut host
        ));
        let pl_h = host.doc.entities().last().unwrap().common().handle;
        if let Some(EntityType::LwPolyline(pl)) = host.doc.get_entity(pl_h) {
            assert_eq!(pl.vertices.len(), 3);
            assert!((pl.vertices[0].bulge - 0.5).abs() < 1e-9);
            assert!((pl.vertices[1].bulge - 0.0).abs() < 1e-9);
            assert!((pl.vertices[2].bulge - (-0.25)).abs() < 1e-9);
        } else {
            panic!("expected LwPolyline entity");
        }

        // Verify entget emits (42 . bulge) right after EVERY (10 ...) vertex (including 0.0)
        // and that entget -> entmake round-trips bulges faithfully!
        assert!(rust_lisp::eval_lisp_expr(
            "(entmake (vl-remove-if '(lambda (p) (or (= (car p) -1) (= (car p) 5))) (entget (entlast))))",
            &mut host
        ));
        let pl2_h = host.doc.entities().last().unwrap().common().handle;
        if let Some(EntityType::LwPolyline(pl2)) = host.doc.get_entity(pl2_h) {
            assert_eq!(pl2.vertices.len(), 3);
            assert!((pl2.vertices[0].bulge - 0.5).abs() < 1e-9);
            assert!((pl2.vertices[1].bulge - 0.0).abs() < 1e-9);
            assert!((pl2.vertices[2].bulge - (-0.25)).abs() < 1e-9);
        } else {
            panic!("expected round-tripped LwPolyline entity");
        }
    }

    #[test]
    fn test_issue_18_document_opened_notification_preserves_loaded_defuns() {
        let mut plugin = OpenCadLispPlugin;
        let tab_id: u64 = 987_654;
        context::set_active_tab_id(tab_id);

        // Simulate headless (load ...) / (defun ...) running BEFORE queued DocumentOpened drains
        rust_lisp::eval_lisp_str_headless("(defun issue18_fn (x) (+ x 41))").unwrap();
        assert_eq!(
            rust_lisp::eval_lisp_str_headless("(issue18_fn 1)").unwrap().as_deref(),
            Some("42")
        );

        // Delayed DocumentOpened arrives for the same tab_id: MUST NOT wipe the tab Env!
        plugin.on_notification(None, HostNotification::DocumentOpened { tab_id });
        assert_eq!(
            rust_lisp::eval_lisp_str_headless("(issue18_fn 1)").unwrap().as_deref(),
            Some("42"),
            "DocumentOpened must not wipe defuns already loaded on tab_id"
        );

        // Closing the tab cleans up the environment as expected
        plugin.on_notification(None, HostNotification::DocumentTabClosed { tab_id });
    }

    #[test]
    fn test_issue_16_followup_host_bridge_dicts_tblobjname_registry_getfiled() {
        let mut host = MockHost::new();

        // tblobjname + entget on host Layer table
        host.outputs.clear();
        assert!(rust_lisp::eval_lisp_expr(
            "(cdr (assoc 2 (entget (tblobjname \"LAYER\" \"0\"))))",
            &mut host
        ));
        assert_eq!(host.outputs.last().unwrap().trim(), "\"0\"");

        // namedobjdict + entmakex XRECORD + dictadd + dictsearch + entmod + dictnext
        host.outputs.clear();
        assert!(rust_lisp::eval_lisp_expr(
            "(progn \
               (setq _r (namedobjdict)) \
               (setq _i16d (entmakex '((0 . \"DICTIONARY\") (100 . \"AcDbDictionary\")))) \
               (dictadd _r \"OCS_TEST_DICT\" _i16d) \
               (setq _x1 (entmakex '((0 . \"XRECORD\") (100 . \"AcDbXrecord\") (1 . \"One\") (40 . 10.0)))) \
               (setq _x2 (entmakex '((0 . \"XRECORD\") (100 . \"AcDbXrecord\") (1 . \"Two\") (40 . 20.0)))) \
               (dictadd _i16d \"K1\" _x1) \
               (dictadd _i16d \"K2\" _x2) \
               (setq _e1 (dictsearch _i16d \"k1\" T)) \
               (entmod (subst '(1 . \"OneMod\") (assoc 1 _e1) _e1)) \
               (strcat (cdr (assoc 1 (dictsearch _i16d \"K1\"))) \"|\" (cdr (assoc 1 (dictnext _i16d)))))",
            &mut host
        ));
        assert_eq!(host.outputs.last().unwrap().trim(), "\"OneMod|Two\"");

        // Emulated cross-platform vl-registry-* (never touches OS registry; in-memory in tests)
        host.outputs.clear();
        assert!(rust_lisp::eval_lisp_expr(
            "(progn \
               (vl-registry-write \"HKEY_CURRENT_USER\\\\Software\\\\OCSTest\" \"Val\" \"ok\") \
               (vl-registry-write \"HKEY_CURRENT_USER/Software/OCSTest/Sub\" \"N\" 7) \
               (list (vl-registry-read \"hkey_current_user/software/ocstest\" \"val\") \
                     (car (vl-registry-descendents \"HKEY_CURRENT_USER\\\\Software\\\\OCSTest\")) \
                     (vl-registry-delete \"HKEY_CURRENT_USER\\\\Software\\\\OCSTest\\\\Sub\") \
                     (vl-registry-read \"HKEY_CURRENT_USER\\\\Software\\\\OCSTest\\\\Sub\" \"N\")))",
            &mut host
        ));
        assert_eq!(host.outputs.last().unwrap().trim(), "(\"ok\" \"Sub\" T nil)");

        // getfiled safely returns nil in headless test mode without hanging
        host.outputs.clear();
        assert!(rust_lisp::eval_lisp_expr(
            "(getfiled \"Pick\" \"\" \"dwg\" 0)",
            &mut host
        ));
        assert_eq!(host.outputs.last().unwrap().trim(), "nil");

        // dictrename + dictremove + osnap on host bridge
        host.outputs.clear();
        assert!(rust_lisp::eval_lisp_expr(
            "(progn \
               (entmake '((0 . \"LINE\") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0))) \
               (list (dictrename _i16d \"K2\" \"K2_REN\") \
                     (not (null (dictremove _i16d \"K2_REN\"))) \
                     (dictsearch _i16d \"K2_REN\") \
                     (osnap '(4.8 1.0 0.0) \"MID\") \
                     (cvunit 1.0 \"inch\" \"mm\")))",
            &mut host
        ));
        assert_eq!(
            host.outputs.last().unwrap().trim(),
            "(\"K2_REN\" T nil (5.0 0.0 0.0) 25.4)"
        );
    }

    /// A routine keeps its own settings in a dictionary of DICTIONARYVAR records: make the
    /// dictionary and the record, read the value, change it, read it again.
    #[test]
    fn dictionaryvar_records_keep_a_routines_settings() {
        let mut host = MockHost::new();
        host.outputs.clear();
        assert!(rust_lisp::eval_lisp_expr(
            r#"(progn
               (defun dv_get (d v / e)
                 (if (setq e (cdr (assoc -1 (dictsearch (namedobjdict) d))))
                   (cdr (assoc 1 (dictsearch e v)))))
               (defun dv_set (d v x / e r)
                 (or (setq e (cdr (assoc -1 (dictsearch (namedobjdict) d))))
                     (setq e (dictadd (namedobjdict) d
                               (entmakex '((0 . "DICTIONARY") (100 . "AcDbDictionary"))))))
                 (if (setq r (dictsearch e v))
                   (entmod (subst (cons 1 x) (assoc 1 r) r))
                   (dictadd e v
                     (entmakex (list '(0 . "DICTIONARYVAR") '(100 . "DictionaryVariables")
                                     '(280 . 0) (cons 1 x)))))
                 x)
               (list (dv_get "DV_TEST" "Linear")
                     (dv_set "DV_TEST" "Linear" "1") (dv_get "DV_TEST" "Linear")
                     (dv_set "DV_TEST" "Linear" "0") (dv_get "DV_TEST" "Linear")))"#,
            &mut host
        ));
        assert_eq!(host.outputs.last().unwrap().trim(), r#"(nil "1" "1" "0" "0")"#);
    }

    #[test]
    fn test_lisp_bulk_entmod_entdel_uses_v45_batching() {
        let mut host = MockHost::new();

        // 1. Create 30 lines directly
        assert!(rust_lisp::eval_lisp_expr(
            "(progn \
               (setq _ents nil _i 0) \
               (while (< _i 30) \
                 (setq _e (entmakex (list '(0 . \"LINE\") '(8 . \"0\") \
                                          (list 10 (float _i) 0.0 0.0) \
                                          (list 11 (float _i) 10.0 0.0)))) \
                 (setq _ents (cons _e _ents)) \
                 (setq _i (1+ _i))) \
               (length _ents))",
            &mut host
        ));
        assert_eq!(host.outputs.last().unwrap().trim(), "30");
        assert_eq!(host.doc.entities().count(), 30);

        // 2. Bulk entmod across all 30 lines -> mid-batch entget sees edits,
        //    commits in 1 update_entities batch (0 single update_entity calls)
        host.batch_calls.clear();
        host.outputs.clear();
        assert!(rust_lisp::eval_lisp_expr(
            "(progn \
               (setq _sum 0.0) \
               (foreach _e _ents \
                 (setq _d (entget _e)) \
                 (setq _p (cdr (assoc 10 _d))) \
                 (entmod (subst (list 10 (+ (car _p) 5.0) (cadr _p) 0.0) (assoc 10 _d) _d)) \
                 (setq _sum (+ _sum (car (cdr (assoc 10 (entget _e))))))) \
               (fix (+ _sum 0.5)))",
            &mut host
        ));
        // Sum of (i + 5) for i = 0..29 = 435 + 150 = 585
        assert_eq!(host.outputs.last().unwrap().trim(), "585");
        assert!(
            host.batch_calls.iter().any(|c| c == "update_entities:30"),
            "expected 30 entmods to flush in one update_entities batch: {:?}",
            host.batch_calls
        );
        assert_eq!(
            host.batch_calls.iter().filter(|c| c.as_str() == "update_entity").count(),
            0
        );

        // 3. Bulk entdel across all 30 lines -> mid-batch entget sees deletion,
        //    commits in 1 remove_entities batch (0 single remove_entity calls)
        host.batch_calls.clear();
        host.outputs.clear();
        assert!(rust_lisp::eval_lisp_expr(
            "(progn \
               (foreach _e _ents (entdel _e)) \
               (vl-catch-all-error-p (vl-catch-all-apply 'entget (list (car _ents)))))",
            &mut host
        ));
        assert_eq!(host.outputs.last().unwrap().trim(), "T");
        assert_eq!(host.doc.entities().count(), 0);
        assert!(
            host.batch_calls.iter().any(|c| c == "remove_entities:30"),
            "expected 30 entdels to flush in one remove_entities batch: {:?}",
            host.batch_calls
        );
        assert_eq!(
            host.batch_calls.iter().filter(|c| c.as_str() == "remove_entity").count(),
            0
        );
    }

    #[test]
    fn test_lisp_write_batch_flushes_before_command_and_enforces_locked_layer_move() {
        let mut host = MockHost::new();
        host.add_layer(ocs_plugin_api::host::LayerConfig {
            name: "LOCKED_L".to_string(),
            locked: Some(true),
            ..Default::default()
        });

        // 1. Create a line, entmod it, and immediately invoke (command ...):
        //    update_entities must flush BEFORE execute_command runs.
        assert!(rust_lisp::eval_lisp_expr(
            "(progn \
               (setq _wbe (entmakex '((0 . \"LINE\") (8 . \"0\") (10 0.0 0.0 0.0) (11 10.0 0.0 0.0)))) \
               (setq _wbd (entget _wbe)) \
               (entmod (subst '(10 5.0 0.0 0.0) (assoc 10 _wbd) _wbd)) \
               (command \"_.ZOOM\" \"_E\") \
               T)",
            &mut host
        ));
        let upd_pos = host
            .batch_calls
            .iter()
            .position(|c| c == "update_entities:1")
            .expect("buffered entmod should flush before (command ...)");
        let cmd_pos = host
            .batch_calls
            .iter()
            .position(|c| c.starts_with("execute_command:"))
            .expect("command should dispatch to host");
        assert!(
            upd_pos < cmd_pos,
            "update_entities must flush before execute_command: {:?}",
            host.batch_calls
        );

        // 2. Moving an entity onto a locked layer via entmod must commit directly
        //    so a subsequent entmod and entdel in the same turn are refused.
        host.outputs.clear();
        assert!(
            rust_lisp::eval_lisp_expr(
                "(progn \
                   (setq _wbd (entget _wbe)) \
                   (entmod (subst '(8 . \"LOCKED_L\") (assoc 8 _wbd) _wbd)) \
                   (entmod (append (entget _wbe) '((62 . 1)))) \
                   (entdel _wbe) \
                   (list (cdr (assoc 8 (entget _wbe))) (cdr (assoc 62 (entget _wbe)))))",
                &mut host
            ),
            "eval failed: {:?}",
            host.errors
        );
        assert_eq!(host.doc.entities().count(), 1, "entity on locked layer must not be deleted");
        assert_eq!(host.outputs.last().unwrap().trim(), "(\"LOCKED_L\" nil)");
    }

    #[test]
    fn test_command_calling_c_defun_and_reentrant_sexpr_do_not_deadlock() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;

        assert!(plugin.dispatch(
            &mut host,
            "(progn (defun c:g2sub () (setq g2_sub_ran T)) (defun c:g2main () (command \"G2SUB\")))"
        ));
        assert!(plugin.dispatch(&mut host, "G2MAIN"));
        host.outputs.clear();
        assert!(plugin.dispatch(&mut host, "(princ g2_sub_ran)"));
        assert_eq!(host.outputs.last().map(|s| s.as_str()), Some("T"));

        // Simulating host execute_command re-entering dispatch_command during a HostCall
        {
            let _hc = context::HostCallGuard::enter();
            assert!(plugin.dispatch(&mut host, "(+ 1 2)"));
            assert!(plugin.dispatch(&mut host, "LSPRUN (+ 1 2)"));
        }
        assert!(host.errors.iter().any(|e| e.contains("Cannot re-entrantly invoke LISP command")));
    }

    #[test]
    fn test_load_lisp_file_with_interactive_getpoint_finishes_cleanly() {
        let tmp = std::env::temp_dir().join("ocs_g2_interactive_load.lsp");
        std::fs::write(
            &tmp,
            "(setq g2_pt (getpoint \"\\nPick: \"))\n(entmake (list (cons 0 \"POINT\") (cons 10 g2_pt)))\n",
        )
        .unwrap();

        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let path_str = tmp.to_string_lossy().into_owned();
        assert!(plugin.dispatch(&mut host, &format!("LSP \"{path_str}\"")));
        let mut cmd = host
            .interactive_cmd
            .take()
            .expect("interactive LSP file load must yield interactive command");
        let step = cmd.on_point([3.0, 4.0, 0.0]);
        assert!(
            matches!(step, CommandStep::CommitAndEnd(_) | CommandStep::Done),
            "expected interactive load to end cleanly, got {step:?}"
        );
        drop(cmd);

        // Wait briefly for worker teardown and confirm non-interactive writes still target host.
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(plugin.dispatch(&mut host, "(entmake '((0 . \"POINT\") (10 1.0 2.0 0.0)))"));
        assert_eq!(host.doc.entities().count(), 1);

        let _ = std::fs::remove_file(&tmp);
    }

    #[test]
    fn test_xdata_1004_non_ascii_does_not_panic_worker() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        assert!(plugin.dispatch(
            &mut host,
            "(progn \
               (regapp \"APP\") \
               (setq _xde (entmakex '((0 . \"LINE\") (8 . \"0\") (10 0 0 0) (11 1 0 0)))) \
               (entmod (append (entget _xde) '((-3 (\"APP\" (1004 . \"a€\")))))))"
        ));
        host.outputs.clear();
        assert!(plugin.dispatch(&mut host, "(+ 40 2)"));
        assert_eq!(host.outputs.last().map(|s| s.as_str()), Some("42"));
    }

    #[test]
    fn test_get_point_and_get_dist_without_worker_tx_fail_cleanly() {
        let mut br = rust_lisp::OpenCadRustBridge::new();
        assert!(lisp_cad::CadBridge::get_point(&mut br, None, "P: ").is_err());
        assert!(context::active_interactive().is_none());
        assert!(lisp_cad::CadBridge::get_dist(&mut br, None, "D: ").is_err());
        assert!(context::active_interactive().is_none());
        assert!(lisp_cad::CadBridge::get_string(&mut br, false, "S: ").is_err());
        assert!(context::active_interactive().is_none());
        assert!(lisp_cad::CadBridge::get_int(&mut br, "I: ").is_err());
        assert!(context::active_interactive().is_none());
        assert!(lisp_cad::CadBridge::get_real(&mut br, "R: ").is_err());
        assert!(context::active_interactive().is_none());
        assert!(lisp_cad::CadBridge::get_kword(&mut br, "K: ").is_err());
        assert!(context::active_interactive().is_none());
        assert!(lisp_cad::CadBridge::msg_box(&mut br, "Hi", None, 0).is_err());
        assert!(context::active_interactive().is_none());
    }

    #[test]
    fn test_command_recursive_c_defun_hits_depth_limit_and_dot_prefix_uses_native() {
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;

        assert!(plugin.dispatch(
            &mut host,
            "(progn (setq g2_dot_ran nil) (defun c:g2rec () (command \"G2REC\")) (defun c:g2dot () (setq g2_dot_ran T)))"
        ));

        // Recursive (command "G2REC") must hit StackOverflow instead of overflowing the OS stack.
        assert!(plugin.dispatch(&mut host, "G2REC"));
        assert!(
            host.errors.iter().any(|e| !e.is_empty()),
            "expected recursion limit error, got errors={:?}",
            host.errors
        );
        host.outputs.clear();
        assert!(plugin.dispatch(&mut host, "(+ 40 2)"));
        assert_eq!(host.outputs.last().map(|s| s.as_str()), Some("42"));

        // Leading `.` (`_.` / `.`) must bypass LISP `c:` overrides and forward to host command.
        assert!(plugin.dispatch(&mut host, "(command \"_.G2DOT\")"));
        assert!(plugin.dispatch(&mut host, "(command \".G2DOT\")"));
        host.outputs.clear();
        assert!(plugin.dispatch(&mut host, "(princ g2_dot_ran)"));
        assert_eq!(host.outputs.last().map(|s| s.as_str()), Some("nil"));
        assert!(
            host.commands.iter().any(|c| c.contains("G2DOT")),
            "expected native host command invocation, got {:?}",
            host.commands
        );
    }

    #[test]
    fn test_setq_c_command_nil_restores_native_dispatch() {
        let mut host = MockHost::new();
        let tab_id = host.tab_id();
        let plugin = OpenCadLispPlugin;

        assert!(plugin.dispatch(
            &mut host,
            "(progn (setq c_line_ran nil) (defun c:line () (setq c_line_ran T)))"
        ));
        assert!(
            crate::rust_lisp::has_lisp_command_for_tab(tab_id, "LINE"),
            "LINE must be registered while c:line is a function"
        );
        assert!(plugin.dispatch(&mut host, "LINE"));
        host.outputs.clear();
        assert!(plugin.dispatch(&mut host, "(princ c_line_ran)"));
        assert_eq!(host.outputs.last().map(|s| s.as_str()), Some("T"));

        assert!(plugin.dispatch(&mut host, "(setq c:line nil)"));
        assert!(
            !crate::rust_lisp::has_lisp_command_for_tab(tab_id, "LINE"),
            "LINE must be unregistered after (setq c:line nil)"
        );
        assert!(
            !plugin.dispatch(&mut host, "LINE"),
            "LINE command dispatch must fall back to native CAD after (setq c:line nil)"
        );

        host.commands.clear();
        assert!(plugin.dispatch(&mut host, "(command \"LINE\")"));
        assert!(
            host.commands.iter().any(|c| c.contains("LINE")),
            "expected (command \"LINE\") to invoke native host LINE, got {:?}",
            host.commands
        );
    }

    #[test]
    fn activex_submodules_end_to_end_parity() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let show = |host: &mut MockHost, code: &str| {
            host.outputs.clear();
            assert!(plugin.dispatch(host, code), "failed: {code}");
            host.outputs.last().cloned().unwrap_or_default().trim().to_string()
        };

        // activex_block: layout blocks return IsLayout=:vlax-true, IsXRef=:vlax-false, Origin=(0 0 0).
        assert!(plugin.dispatch(&mut host, "(setq _doc (vla-get-ActiveDocument (vlax-get-acad-object)))"));
        assert!(plugin.dispatch(&mut host, r#"(setq _mb (vla-get-Block (vla-item (vla-get-Layouts _doc) "Model")))"#));
        assert_eq!(show(&mut host, "(vla-get-IsLayout _mb)"), ":vlax-true");
        assert_eq!(show(&mut host, "(vla-get-IsXRef _mb)"), ":vlax-false");
        assert_eq!(show(&mut host, "(vla-get-Origin _mb)"), "(0.0 0.0 0.0)");

        // activex_groups & activex_layouts: Variant(SafeArray) works for AppendItems, RemoveItems, CopyObjects.
        assert!(plugin.dispatch(
            &mut host,
            r#"(progn
                 (setq _ms (vla-get-ModelSpace _doc)
                       _ln (vla-AddLine _ms (vlax-3d-point 0 0 0) (vlax-3d-point 5 0 0))
                       _grp (vla-Add (vla-get-Groups _doc) "G_PARITY")
                       _sa (vlax-make-safearray vlax-vbObject '(0 . 0)))
                 (vlax-safearray-put-element _sa 0 _ln)
                 (vla-AppendItems _grp (vlax-make-variant _sa)))"#
        ));
        assert_eq!(show(&mut host, "(vla-get-Count _grp)"), "1");
        assert!(plugin.dispatch(&mut host, "(vla-RemoveItems _grp (vlax-make-variant _sa))"));
        assert_eq!(show(&mut host, "(vla-get-Count _grp)"), "0");

        // activex_layouts: CopyObjects accepts Variant(SafeArray) and PaperSpace owner.
        assert!(plugin.dispatch(&mut host, "(setq _copied (vla-CopyObjects _doc (vlax-make-variant _sa) (vla-get-PaperSpace _doc)))"));
        assert_eq!(show(&mut host, "(length (vlax-safearray->list _copied))"), "1");

        // activex_hatch: AppendOuterLoop accepts SafeArray and Variant(SafeArray).
        assert!(plugin.dispatch(
            &mut host,
            r#"(progn
                 (setq _cir (vla-AddCircle _ms (vlax-3d-point 0 0 0) 5.0)
                       _h (vla-AddHatch _ms 1 "SOLID" :vlax-false)
                       _hsa (vlax-make-safearray vlax-vbObject '(0 . 0)))
                 (vlax-safearray-put-element _hsa 0 _cir)
                 (vla-AppendOuterLoop _h (vlax-make-variant _hsa))
                 (vla-Evaluate _h))"#
        ));
        assert_eq!(show(&mut host, "(vla-get-NumberOfLoops _h)"), "1");
    }

    #[test]
    fn activex_bulged_offset_and_3d_ocs_host_roundtrip() {
        let _serial = HOST_ERRORS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut host = MockHost::new();
        let plugin = OpenCadLispPlugin;
        let show = |host: &mut MockHost, code: &str| {
            host.outputs.clear();
            assert!(plugin.dispatch(host, code), "failed: {code}");
            host.outputs.last().cloned().unwrap_or_default().trim().to_string()
        };

        assert!(plugin.dispatch(
            &mut host,
            r#"(progn
                 (setq _ms (vla-get-ModelSpace (vla-get-ActiveDocument (vlax-get-acad-object))))
                 (setq _el (vla-AddEllipse _ms '(95.0 5.0 0.0) '(6.0 0.0 0.0) 0.5))
                 (vla-Rotate3D _el '(95.0 5.0 0.0) '(101.0 5.0 0.0) (/ pi 2.0))
                 (setq _st (vla-AddLightWeightPolyline _ms '(0.0 0.0 10.0 0.0 10.0 10.0 0.0 10.0)))
                 (vla-put-Closed _st :vlax-true)
                 (vla-SetBulge _st 1 1.0)
                 (vla-SetBulge _st 3 1.0)
                 (setq _st_out (car (vlax-safearray->list (vla-Offset _st 1.0))))
                 (setq _c (vla-AddCircle _ms '(5.0 0.0 0.0) 2.0))
                 (vla-Rotate3D _c '(0.0 0.0 0.0) '(0.0 1.0 0.0) (/ pi 2.0))
                 (setq _arc (vla-AddArc _ms '(0.0 0.0 4.0) 5.0 0.0 (/ pi 2.0)))
                 (setq _arcm (vla-Mirror3D _arc '(0.0 0.0 0.0) '(1.0 0.0 0.0) '(0.0 1.0 0.0))))"#
        ));
        assert_eq!(show(&mut host, "(< (abs (+ (cadr (vla-get-Normal _el)) 1.0)) 1e-6)"), "T");
        assert_eq!(show(&mut host, "(< (abs (- (vla-GetBulge _st_out 1) 1.0)) 1e-6)"), "T");
        assert_eq!(show(&mut host, "(< (abs (- (car (vla-get-Normal _c)) 1.0)) 1e-6)"), "T");
        assert_eq!(show(&mut host, "(< (abs (+ (caddr (vla-get-Normal _arcm)) 1.0)) 1e-6)"), "T");

        // Verify every Space Add* constructor succeeds end-to-end through the real host ent_make pipeline.
        for call in [
            "(vla-AddLine _ms '(0 0 0) '(10 0 0))",
            "(vla-AddCircle _ms '(0 0 0) 5.0)",
            "(vla-AddArc _ms '(0 0 0) 5.0 0.0 1.5)",
            "(vla-AddEllipse _ms '(0 0 0) '(6 0 0) 0.5)",
            "(vla-AddRay _ms '(0 0 0) '(1 0 0))",
            "(vla-AddXline _ms '(0 0 0) '(1 1 0))",
            "(vla-AddSolid _ms '(0 0 0) '(1 0 0) '(0 1 0) '(1 1 0))",
            "(vla-Add3DFace _ms '(0 0 0) '(1 0 0) '(1 1 0))",
            "(vla-AddPolyline _ms '(0.0 0.0 0.0 5.0 0.0 0.0 5.0 5.0 0.0))",
            "(vla-Add3DPoly _ms '(0.0 0.0 0.0 5.0 0.0 1.0 5.0 5.0 2.0))",
            "(vla-AddSpline _ms '(0.0 0.0 0.0 5.0 5.0 0.0 10.0 0.0 0.0) '(1.0 0.0 0.0) '(1.0 0.0 0.0))",
            r#"(vla-AddAttribute _ms 2.5 0 "Prompt:" '(0 0 0) "TAG1" "VAL1")"#,
            "(vla-AddLeader _ms '(0.0 0.0 0.0 5.0 5.0 0.0) nil 2)",
            r#"(vla-AddText _ms "Hello" '(0 0 0) 2.5)"#,
            r#"(vla-AddMText _ms '(0 0 0) 10.0 "Multi")"#,
            "(vla-AddPoint _ms '(1 2 3))",
            "(vla-AddLightWeightPolyline _ms '(0.0 0.0 10.0 0.0 10.0 10.0))",
            "(vla-AddTable _ms '(0 0 0) 3 2 5.0 10.0)",
            r#"(vla-AddHatch _ms 1 "SOLID" :vlax-false)"#,
            "(vla-AddDimAligned _ms '(0 0 0) '(10 0 0) '(5 3 0))",
            "(vla-AddDimArc _ms '(0 0 0) '(5 0 0) '(0 5 0) '(4 4 0))",
            "(vla-AddDimRotated _ms '(0 0 0) '(10 0 0) '(5 3 0) 0.0)",
        ] {
            host.errors.clear();
            assert!(
                plugin.dispatch(&mut host, call) && host.errors.is_empty(),
                "Add* call failed: {call} -> {:?}",
                host.errors
            );
        }
    }
}


