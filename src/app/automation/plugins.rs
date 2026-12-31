//! Plugin operations, commands and panels.

use super::*;

/// Request ids of the bridge's declared-command runs (API v47, S07):
/// unique per host process, so a plugin can tell two runs apart.
#[cfg(not(target_arch = "wasm32"))]
static BRIDGE_COMMAND_REQUEST: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

#[cfg(not(target_arch = "wasm32"))]
fn next_bridge_command_request_id() -> u64 {
    BRIDGE_COMMAND_REQUEST.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// One typed table cell, as the automation facade's `plugin_panels` read
/// exposes it (api v29, S08): the scalar itself, typed by JSON kind.
fn cell_value_json(value: &ocs_plugin_api::tables::CellValue) -> Value {
    match value {
        ocs_plugin_api::tables::CellValue::Text(text) => json!(text),
        ocs_plugin_api::tables::CellValue::Number(number) => json!(number),
        ocs_plugin_api::tables::CellValue::Bool(flag) => json!(flag),
    }
}

impl OpenCADStudio {
    /// `{"op":"plugin_wait","quiet_ms":250,"timeout_ms":5000}`: serve the
    /// plugins until none has asked anything for `quiet_ms`, so what they
    /// draw for the drawing as it is now is there for a `plot` that follows.
    /// `settled` is false when they were still asking at the end.
    ///
    /// A plugin that works longer than `quiet_ms` without a request counts as
    /// done. With `"plugins":[id,…]` it waits for the word of each of them
    /// (`drawing.drawn@1`) on the last change they were told of instead, and
    /// `waiting` names those that have not given it (#5940).
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn plugin_wait(&mut self, req: &Value) -> Value {
        use ocs_plugin_api::process::{background_work_count, wait_background_work};
        use std::time::{Duration, Instant};
        let millis = |name: &str, default: u64, most: u64| match &req[name] {
            Value::Null => Ok(Duration::from_millis(default)),
            value => value
                .as_u64()
                .filter(|ms| *ms <= most)
                .map(Duration::from_millis)
                .ok_or_else(|| err(format!("plugin_wait: \"{name}\" is a whole number from 0 to {most}"))),
        };
        let (quiet, timeout) = match (millis("quiet_ms", 250, 5_000), millis("timeout_ms", 5_000, 60_000)) {
            (Ok(quiet), Ok(timeout)) => (quiet, timeout),
            (Err(error), _) | (_, Err(error)) => return error,
        };
        let named: Option<Vec<String>> = match &req["plugins"] {
            Value::Null => None,
            value => match serde_json::from_value(value.clone()) {
                Ok(named) => Some(named),
                Err(_) => return err("plugin_wait: \"plugins\" is a list of plugin ids".to_owned()),
            },
        };
        if named.is_some() {
            self.notify_plugins_document_changed();
        }
        let tab = &self.tabs[self.active_tab];
        let version = self
            .plugin_ui
            .last_plugin_document
            .filter(|(id, _)| *id == tab.id)
            .map_or_else(|| tab.scene.epochs.document_epoch(), |(_, version)| version);
        let waiting = |app: &Self| -> Vec<String> {
            let drawn = &app.tabs[app.active_tab].plugins_drawn;
            let done = |id: &String| drawn.get(id).is_some_and(|said| *said >= version);
            named.iter().flatten().filter(|id| !done(id)).cloned().collect()
        };
        let start = Instant::now();
        let (mut seen, mut last) = (background_work_count(), start);
        let settled = loop {
            self.pump_plugin_requests();
            let left = if named.is_none() {
                quiet.saturating_sub(last.elapsed())
            } else if waiting(self).is_empty() {
                Duration::ZERO
            } else {
                timeout
            };
            if left.is_zero() {
                break true;
            }
            let Some(rest) = timeout.checked_sub(start.elapsed()).filter(|t| !t.is_zero()) else {
                break false;
            };
            wait_background_work(seen, left.min(rest));
            let count = background_work_count();
            if count != seen {
                (seen, last) = (count, Instant::now());
            }
        };
        let mut answer =
            json!({"ok": true, "settled": settled, "waited_ms": start.elapsed().as_millis() as u64});
        if named.is_some() {
            answer["version"] = json!(version);
            answer["waiting"] = json!(waiting(self));
        }
        answer
    }

    /// API v47: the host's operation registry, the same catalog a plugin
    /// reads with the op `ops.catalog@1`, plus the kind-catalog fingerprint
    /// (S03a) a plugin caches `entity.describe@1` answers against and the
    /// host's read-grant maxima (S03d). A read; nothing is recorded.
    pub(in crate::app) fn plugin_ops_read(&self) -> Value {
        let ops = crate::plugin::ops::catalog_entries();
        json!({
            "ok": true,
            "ops": ops,
            "catalog_fingerprint": crate::plugin::ops::catalog_fingerprint(),
            "read_grant": crate::plugin::ops::read_grant_maxima(),
            "next": "A plugin runs an op with HostApi::op_invoke; this read lists the same \
                     registry, with the fingerprint of the kind catalog a plugin caches against \
                     and the read-grant maxima the object-data reads spend against.",
        })
    }

    /// API v47 (S07): the declared commands of every loaded plugin — the
    /// same list a plugin reads for itself with the op `ops.commands@1`,
    /// each entry carrying the owning plugin id, the argument schema as
    /// declared (JSON, `null` when the command takes none) and the undo
    /// label, so a script can run the command with correct arguments.
    /// A read; nothing is recorded.
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn plugin_commands_read(&self) -> Value {
        let plugins = crate::plugin::ops::declared_commands_all(
            &|id: &str| self.plugin_ui.disabled_plugins.contains(id),
        );
        let commands: Vec<Value> = plugins
            .iter()
            .flat_map(|(plugin_id, commands)| {
                commands.iter().map(move |command| {
                    json!({
                        "plugin": plugin_id,
                        "id": command.id,
                        "title": command.title,
                        "kind": command.kind.as_str(),
                        "op": command.op,
                        "input_schema": command.input_schema,
                        "undo_label": command.undo_label,
                        "applies_to": command.applies_to,
                        "ribbon": command.ribbon.as_ref().map(|binding| json!({
                            "tab": binding.tab,
                            "group": binding.group,
                            "size": binding.size.as_str(),
                        })),
                        "quad": command.quad,
                        "recipe_steps": command.recipe.as_ref().map(|recipe| recipe.len()),
                    })
                })
            })
            .collect();
        json!({
            "ok": true,
            "commands": commands,
            "next": "Run a declared HostOp or Recipe command with plugin_command \
                     (plugin_id, command, args); a Recipe run's steps are the host's own, \
                     the listing names them by count. A Command kind runs through the \
                     plugin dispatch (op run).",
        })
    }

    /// API v47 (S07): runs one declared `HostOp` command of one plugin. The
    /// arguments are validated against the command's schema with per-field
    /// reasons, and the operation runs under the declaring plugin's
    /// identity — so its write capabilities apply — with the command's undo
    /// label. A plugin the user turned off and one whose process is gone
    /// are refused first, the way the list read and `plugin_call` refuse
    /// them. A `Command` kind is refused with the route that already
    /// works: the plugin carries it out itself through the dispatch. A
    /// command with an `applies_to` list runs only when the active tab's
    /// selection carries one of its kinds (the invocation check the plan
    /// gives; the placed buttons are enabled on the same verdict).
    #[cfg(not(target_arch = "wasm32"))]
    pub(in crate::app) fn plugin_command_run(&mut self, req: &Value) -> Value {
        const OP: &str = "plugin_command";
        let Some(plugin_id) = req["plugin_id"].as_str() else {
            return err(format!("{OP}: missing \"plugin_id\""));
        };
        let Some(command_id) = req["command"].as_str() else {
            return err(format!("{OP}: missing \"command\""));
        };
        let command = match self.plugin_command_resolved(plugin_id, command_id) {
            Ok(command) => command,
            Err(reason) => return err(format!("{OP}: {reason}")),
        };
        if command.op.is_none() && command.kind != ocs_plugin_api::ops::DeclaredCommandKind::Recipe {
            return err(format!(
                "{OP}: command {command_id:?} is a Command kind the plugin carries out \
                 itself; send it through the existing dispatch: \
                 {{\"op\":\"run\",\"cmd\":\"{}\"}}",
                command.id
            ));
        }
        if let Err(reason) = self.plugin_command_applies_verdict(plugin_id, &command) {
            return err(format!("{OP}: {reason}"));
        }
        let args = match req.get("args") {
            None | Some(Value::Null) => json!({}),
            Some(args) if args.is_object() => args.clone(),
            Some(_) => return err(format!("{OP}: \"args\" must be a JSON object")),
        };
        self.plugin_command_run_core(plugin_id, &command, args)
    }

    /// The checks the bridge run and the placed commands' route share
    /// (stage S07): the plugin is enabled and alive, and it declares the
    /// command. Each refusal names what it refused, the way the list read
    /// and `plugin_call` refuse.
    #[cfg(not(target_arch = "wasm32"))]
    fn plugin_command_resolved(
        &self,
        plugin_id: &str,
        command_id: &str,
    ) -> Result<ocs_plugin_api::ops::DeclaredCommand, String> {
        if self.plugin_ui.disabled_plugins.contains(plugin_id) {
            return Err(format!(
                "plugin {plugin_id:?} is disabled; its commands are refused \
                 until it is enabled"
            ));
        }
        let running = crate::plugin::external::with_manager(|manager| {
            manager
                .process(plugin_id)
                .is_some_and(|process| process.is_alive())
        });
        // A test's installed declarations stand in for a live process;
        // production never reads the stand-ins.
        #[cfg(test)]
        let running = running || crate::plugin::writes::test_declarations(plugin_id).is_some();
        if !running {
            return Err(format!(
                "plugin {plugin_id:?} is not running; plugin_commands lists the \
                 commands of the plugins that are"
            ));
        }
        crate::plugin::ops::declared_command_of(plugin_id, command_id).ok_or_else(|| {
            format!(
                "plugin {plugin_id:?} declares no command {command_id:?}; \
                 plugin_commands lists what is declared"
            )
        })
    }

    /// The `applies_to` invocation check (stage S07): a command that names
    /// kinds runs only when the active tab's selection carries one of them.
    /// The verdict the placed buttons' enable state applies too, so a run
    /// that arrives here despite a stale state is refused with the reason.
    #[cfg(not(target_arch = "wasm32"))]
    fn plugin_command_applies_verdict(
        &self,
        plugin_id: &str,
        command: &ocs_plugin_api::ops::DeclaredCommand,
    ) -> Result<(), String> {
        if command.applies_to.is_empty() {
            return Ok(());
        }
        let kinds = self
            .tabs
            .get(self.active_tab)
            .map(|tab| {
                let handles = tab.scene.selected_handles_in_order();
                crate::plugin::bindings::selection_kinds(&tab.scene.session.document, &handles)
            })
            .unwrap_or_default();
        if crate::plugin::bindings::command_applies(command, &kinds) {
            return Ok(());
        }
        Err(format!(
            "command {:?} of plugin {plugin_id:?} does not apply to the current \
             selection: it applies to the kinds {:?}",
            command.id, command.applies_to,
        ))
    }

    /// Stage S07: the placed declared commands' route. The ribbon buttons
    /// and the context-menu entries the host places dispatch the
    /// `plugincommand:` scheme, and typed input that names it arrives here
    /// the same way. The shared checks run first (identity, liveness, the
    /// `applies_to` kinds against the active selection), then:
    ///
    /// - a `HostOp` runs its op with no arguments through the registry — a
    ///   schema that needs arguments answers with its per-field reasons;
    /// - a `Command` kind is handed to the ordinary command dispatch, the
    ///   existing route the declaring plugin carries its own commands out
    ///   through.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn plugin_command_ui_run(&mut self, cmd: &str) -> Task<Message> {
        let unknown = |app: &mut Self| {
            app.command_line
                .push_error(crate::tf!("Unknown command: {cmd}").as_ref());
            Task::none()
        };
        let Some((plugin_id, command_id)) = crate::plugin::bindings::split_plugin_command(cmd)
        else {
            return unknown(self);
        };
        // The canonical ids: the scheme may arrive uppercased from the
        // command line, and the ids are the same in any letter case.
        let Some((plugin_id, command_id)) =
            crate::plugin::bindings::canonical_plugin_command(plugin_id, command_id)
        else {
            let reason = format!("Unknown command: {cmd} (no loaded plugin declares it)");
            self.command_line.push_error(crate::tf!("{reason}").as_ref());
            return Task::none();
        };
        let command = match self.plugin_command_resolved(&plugin_id, &command_id) {
            Ok(command) => command,
            Err(reason) => {
                let reason = format!("Unknown command: {cmd} ({reason})");
                self.command_line.push_error(crate::tf!("{reason}").as_ref());
                return Task::none();
            }
        };
        if let Err(reason) = self.plugin_command_applies_verdict(&plugin_id, &command) {
            self.command_line.push_error(crate::tf!("{reason}").as_ref());
            return Task::none();
        }
        match command.kind {
            ocs_plugin_api::ops::DeclaredCommandKind::Command => {
                // The plugin carries it out itself: the ordinary dispatch
                // reaches the declaring plugin's own command handler, with
                // the suspension and undo rules the dispatch applies.
                self.update(Message::Command(command.id))
            }
            ocs_plugin_api::ops::DeclaredCommandKind::HostOp => {
                let result = self.plugin_command_run_core(&plugin_id, &command, json!({}));
                if result["ok"] != true {
                    let from_items = || {
                        result["results"].as_array().and_then(|results| {
                            results.iter().find_map(|result| {
                                result["message"].as_str().map(|message| {
                                    format!(
                                        "{}: {}",
                                        result["code"].as_str().unwrap_or("?"),
                                        message
                                    )
                                })
                            })
                        })
                    };
                    let error = match result["error"].as_str() {
                        Some(error) => Some(error.to_owned()),
                        None => from_items(),
                    };
                    if let Some(error) = error {
                        self.command_line.push_error(crate::tf!("{error}").as_ref());
                    }
                }
                Task::none()
            }
            ocs_plugin_api::ops::DeclaredCommandKind::Recipe => {
                // The host runs the recipe itself (API v54, S04): no op id
                // rides it and no arguments the route carries — the
                // schema-validated `{}` is the recipe's argumentless form,
                // so a recipe that references arguments refuses with the
                // schema's own per-field reasons. The run answers through
                // the same core route; a refusal's reasons reach the
                // command line with the step that carries them.
                let result = self.plugin_command_run_core(&plugin_id, &command, json!({}));
                if result["ok"] != true {
                    let from_items = || {
                        result["results"].as_array().and_then(|results| {
                            results.iter().find_map(|result| {
                                result["message"].as_str().map(|message| {
                                    format!(
                                        "{}: {}",
                                        result["code"].as_str().unwrap_or("?"),
                                        message
                                    )
                                })
                            })
                        })
                    };
                    let error = match result["error"].as_str() {
                        Some(error) => Some(error.to_owned()),
                        None => from_items(),
                    };
                    if let Some(error) = error {
                        self.command_line.push_error(crate::tf!("{error}").as_ref());
                    }
                }
                Task::none()
            }
        }
    }

    /// The op run the bridge and the placed commands' route share: the
    /// arguments against the command's schema, then one registry request
    /// under the declaring plugin's identity with the command's undo
    /// label. Answers the bridge's JSON shape.
    #[cfg(not(target_arch = "wasm32"))]
    fn plugin_command_run_core(
        &mut self,
        plugin_id: &str,
        command: &ocs_plugin_api::ops::DeclaredCommand,
        args: Value,
    ) -> Value {
        const OP: &str = "plugin_command";
        let Some(op_id) = command.op.as_deref() else {
            let recipe = match command.recipe.as_ref() {
                Some(recipe) => recipe,
                None => {
                    return err(format!(
                        "{OP}: command {:?} carries no op and no recipe",
                        command.id
                    ));
                }
            };
            // (S04) The recipe's own run: the arguments against the
            // command's schema, then the recipe's steps under the declaring
            // plugin's identity, in the undo step the command's undo label
            // names. One item answers for the whole run.
            if let Some(schema) = &command.input_schema {
                if let Err(reason) =
                    crate::plugin::ops::validate_command_arguments(&command.id, schema, &args)
                {
                    return err(format!("{OP}: {reason}"));
                }
            }
            let tab = self.active_tab;
            let mut session = crate::app::plugin_host::HostSession::new(self, tab);
            let mut context = crate::plugin::ops::OpContext {
                plugin_id,
                session: &mut session,
            };
            let recipe = recipe.clone();
            let response = match crate::plugin::recipes::run_recipe(&mut context, command, &args) {
                Ok(response) => response,
                Err(message) => return err(format!("{OP}: {message}")),
            };
            let (results, refused) = op_results_json(&response.results);
            drop(session);
            let _ = recipe;
            return json!({
                "ok": refused == 0 && !results.is_empty(),
                "plugin": plugin_id,
                "command": command.id,
                "results": results,
                "undo_step": response.undo_step.as_ref().map(|step| json!({
                    "step_id": step.step_id,
                    "label": step.label,
                })),
            });
        };
        if let Some(schema) = &command.input_schema {
            if let Err(reason) =
                crate::plugin::ops::validate_command_arguments(&command.id, schema, &args)
            {
                return err(format!("{OP}: {reason}"));
            }
        }
        let args_json = serde_json::to_string(&args).unwrap_or_else(|_| "{}".to_owned());
        let mut request = ocs_plugin_api::ops::OpRequest::new(
            next_bridge_command_request_id(),
            op_id,
            0,
            args_json,
        );
        if ocs_plugin_api::ops::find_op(op_id).is_some_and(|op| op.effect.accepts_undo()) {
            request.undo = Some(ocs_plugin_api::ops::OpUndo {
                label: command.undo_label.clone(),
                mode: ocs_plugin_api::ops::OpUndoMode::Auto,
            });
        }
        let tab = self.active_tab;
        let mut session = crate::app::plugin_host::HostSession::new(self, tab);
        let mut context = crate::plugin::ops::OpContext {
            plugin_id,
            session: &mut session,
        };
        let response = match crate::plugin::ops::invoke(&mut context, &request) {
            Ok(response) => response,
            Err(message) => return err(format!("{OP}: {message}")),
        };
        // The session's drop releases its snapshot store and the tab borrow;
        // nothing below touches `self`.
        drop(session);
        let (results, refused) = op_results_json(&response.results);
        json!({
            "ok": refused == 0 && !results.is_empty(),
            "plugin": plugin_id,
            "command": command.id,
            "op": op_id,
            "results": results,
            "undo_step": response.undo_step.as_ref().map(|step| json!({
                "step_id": step.step_id,
                "label": step.label,
            })),
        })
    }

    /// Bounded reads of the plugin panel surfaces (api v29, S08): the
    /// automation facade's `plugin_panels`. Without panel_id: one summary
    /// line per surface (owner + per-tier revision and counts). With
    /// panel_id: one tier's detail — scene counts only, widget/table rows
    /// as keyed pages (`after` cursor + `next` continuation) that never
    /// materialize more than the page.
    pub(in crate::app) fn plugin_panels_read(&self, req: &Value) -> Value {
        let Some(panel_id) = req["panel_id"].as_str() else {
            let panels: Vec<Value> = self
                .panel_surfaces
                .surface_summaries()
                .into_iter()
                .map(|s| {
                    let mut entry = json!({
                        "panel_id": s.panel_id,
                        "owner": s.owner,
                    });
                    if let Some((revision, elements)) = s.scene {
                        entry["tiers"]["scene"] =
                            json!({"revision": revision, "elements": elements});
                    }
                    if let Some((revision, rows)) = s.widgets {
                        entry["tiers"]["widgets"] = json!({"revision": revision, "rows": rows});
                    }
                    if let Some((revision, rows, columns)) = s.tables {
                        entry["tiers"]["tables"] =
                            json!({"revision": revision, "rows": rows, "columns": columns});
                    }
                    entry
                })
                .collect();
            return json!({
                "ok": true,
                "panels": panels,
                "next": "Pass panel_id for one surface's bounded detail; plugin_panel_action activates an element.",
            });
        };
        self.plugin_panels_detail(panel_id, req)
    }

    /// One panel's tier detail (see `plugin_panels_read`).
    fn plugin_panels_detail(&self, panel_id: &str, req: &Value) -> Value {
        let tier = req["tier"].as_str().map(|tier| tier.to_ascii_lowercase());
        let tier = tier.as_deref().or({
            // Default to the panel's first published tier.
            if self.panel_surfaces.scene_any_owner(panel_id).is_some() {
                Some("scene")
            } else if self.panel_surfaces.widget_any_owner(panel_id).is_some() {
                Some("widgets")
            } else if self.panel_surfaces.table_any_owner(panel_id).is_some() {
                Some("tables")
            } else {
                None
            }
        });
        let Some(tier) = tier else {
            return err(format!("plugin_panels: no surface for panel {panel_id}"));
        };
        let rows_limit = req["rows"].as_u64().unwrap_or(50).min(200) as usize;
        let after = req["after"].as_u64().map(ocs_plugin_api::scene::StableId);
        match tier {
            "scene" => self.panel_scene_detail(panel_id),
            "widgets" => self.panel_widgets_detail(panel_id, rows_limit, after),
            "tables" => self.panel_tables_detail(panel_id, rows_limit, after),
            other => err(format!(
                "plugin_panels: unknown tier {other} (scene | widgets | tables)"
            )),
        }
    }

    /// The counts of a panel's scene surface.
    fn panel_scene_detail(&self, panel_id: &str) -> Value {
        let Some(scene) = self.panel_surfaces.scene_any_owner(panel_id) else {
            return err(format!(
                "plugin_panels: panel {panel_id} has no scene surface"
            ));
        };
        let mut by_type = json!({"group": 0, "rect": 0, "path": 0, "text": 0});
        fn count(element: &ocs_plugin_api::scene::SceneElement, by_type: &mut Value) {
            match element {
                ocs_plugin_api::scene::SceneElement::Group { children, .. } => {
                    by_type["group"] = json!(by_type["group"].as_u64().unwrap_or(0) + 1);
                    for child in children {
                        count(child, by_type);
                    }
                }
                ocs_plugin_api::scene::SceneElement::Rect { .. } => {
                    by_type["rect"] = json!(by_type["rect"].as_u64().unwrap_or(0) + 1);
                }
                ocs_plugin_api::scene::SceneElement::Path { .. } => {
                    by_type["path"] = json!(by_type["path"].as_u64().unwrap_or(0) + 1);
                }
                ocs_plugin_api::scene::SceneElement::Text { .. } => {
                    by_type["text"] = json!(by_type["text"].as_u64().unwrap_or(0) + 1);
                }
            }
        }
        for element in &scene.elements {
            count(element, &mut by_type);
        }
        json!({
            "ok": true,
            "panel_id": panel_id,
            "tier": "scene",
            "revision": scene.revision.0,
            "elements": scene.elements.len(),
            "by_type": by_type,
            "note": "Scene surfaces expose counts; activate an element with plugin_panel_action.",
        })
    }

    /// A page of the rows of a panel's widget surface.
    fn panel_widgets_detail(
        &self,
        panel_id: &str,
        rows_limit: usize,
        after: Option<ocs_plugin_api::scene::StableId>,
    ) -> Value {
        let Some(surface) = self.panel_surfaces.widget_any_owner(panel_id) else {
            return err(format!(
                "plugin_panels: panel {panel_id} has no widget surface"
            ));
        };
        // Keyed page over the row map in StableId order (the same
        // order the keyed page installs read back in): never more
        // than the page, cursor-continuable.
        let start: std::ops::Bound<ocs_plugin_api::scene::StableId> = match after {
            Some(id) => std::ops::Bound::Excluded(id),
            None => std::ops::Bound::Unbounded,
        };
        let mut rows_json = Vec::with_capacity(rows_limit.min(surface.rows.len()));
        let mut last: Option<ocs_plugin_api::scene::StableId> = None;
        let mut more = false;
        for (id, row) in surface.rows.range::<ocs_plugin_api::scene::StableId, _>((
            start,
            std::ops::Bound::Unbounded,
        )) {
            if rows_json.len() >= rows_limit {
                more = true;
                break;
            }
            let children = match &row.children {
                ocs_plugin_api::widget::WidgetChildren::Leaf => json!("leaf"),
                ocs_plugin_api::widget::WidgetChildren::Unloaded => json!("unloaded"),
                ocs_plugin_api::widget::WidgetChildren::Loaded(children) => {
                    json!(children.iter().map(|c| c.0).collect::<Vec<u64>>())
                }
            };
            rows_json.push(json!({
                "id": id.0,
                "label": row.label,
                "children": children,
                "action": row.action,
            }));
            last = Some(*id);
        }
        json!({
            "ok": true,
            "panel_id": panel_id,
            "tier": "widgets",
            "revision": surface.revision.0,
            "total_rows": surface.rows.len(),
            "rows": rows_json,
            "next": last.filter(|_| more).map(|id| json!({
                "after": id.0,
                "note": "Pass as `after` with the same rows page size."
            })).unwrap_or(json!(null)),
        })
    }

    /// A page of the rows of a panel's table surface.
    fn panel_tables_detail(
        &self,
        panel_id: &str,
        rows_limit: usize,
        after: Option<ocs_plugin_api::scene::StableId>,
    ) -> Value {
        let Some(surface) = self.panel_surfaces.table_any_owner(panel_id) else {
            return err(format!(
                "plugin_panels: panel {panel_id} has no table surface"
            ));
        };
        let columns: Vec<Value> = surface
            .columns
            .iter()
            .map(|column| json!({"id": column.id.0, "label": column.label}))
            .collect();
        // Paged rows in the surface's own `order` (positioned
        // semantics), cursor = the last returned row id.
        let start_index = match after {
            Some(id) => surface
                .order
                .iter()
                .position(|row_id| *row_id == id)
                .map_or(surface.order.len(), |index| index + 1),
            None => 0,
        };
        let page: Vec<&ocs_plugin_api::scene::StableId> = surface
            .order
            .get(start_index..)
            .unwrap_or(&[])
            .iter()
            .take(rows_limit)
            .collect();
        let mut rows_json = Vec::with_capacity(page.len());
        for row_id in &page {
            let cells = surface
                .rows
                .get(*row_id)
                .map(|cells| cells.iter().map(cell_value_json).collect::<Vec<Value>>())
                .unwrap_or_default();
            rows_json.push(json!({"id": row_id.0, "cells": cells}));
        }
        let remaining = surface.order.len().saturating_sub(start_index);
        let more = remaining > page.len();
        let next = page.last().filter(|_| more).map(|id| {
            json!({
                "after": id.0,
                "note": "Pass as `after` with the same rows page size."
            })
        });
        json!({
            "ok": true,
            "panel_id": panel_id,
            "tier": "tables",
            "revision": surface.revision.0,
            "total_rows": surface.rows.len(),
            "columns": columns,
            "rows": rows_json,
            "next": next.unwrap_or(json!(null)),
        })
    }

    /// Activate one element of a plugin panel surface (api v29, S08): the
    /// automation facade's `plugin_panel_action`. Routes through the SAME
    /// [`PanelEventRouter`](crate::app::panel_events::PanelEventRouter)
    /// constructors the GUI gestures use, then delivers owner-targeted via
    /// the same `publish_surface_event_to_plugin` — so an MCP-triggered
    /// activation is the GUI-triggered event, by construction (and by the
    /// recorded-dispatch equivalence test).
    pub(in crate::app) fn plugin_panel_action(&mut self, req: &Value) -> Value {
        let Some(panel_id) = req["panel_id"].as_str() else {
            return err("plugin_panel_action: missing panel_id");
        };
        let Some(raw_element) = req["element"].as_u64() else {
            return err("plugin_panel_action: missing element (stable id)");
        };
        let element = ocs_plugin_api::scene::StableId(raw_element);
        let Some(registered) = self.plugin_panels.get(panel_id) else {
            return err(format!(
                "plugin_panel_action: unknown panel {panel_id} (not registered)"
            ));
        };
        let Some(owner) = registered.owner_plugin_id.as_deref() else {
            return err(format!(
                "plugin_panel_action: panel {panel_id} has no owning plugin"
            ));
        };
        // The element must exist in the surface the kind addresses, so a
        // typo activates nothing (and no sequence number burns).
        let in_widgets = self
            .panel_surfaces
            .widget_any_owner(panel_id)
            .is_some_and(|surface| surface.rows.contains_key(&element));
        let in_scene = self
            .panel_surfaces
            .scene_any_owner(panel_id)
            .is_some_and(|scene| {
                scene
                    .elements
                    .iter()
                    .any(|node| node.stable_id() == element)
            });
        let requested = req["kind"].as_str().map(|kind| kind.to_ascii_lowercase());
        let requested = requested.as_deref();
        let kind = match requested {
            Some("node_activated") => {
                if !in_widgets {
                    return err(format!(
                        "plugin_panel_action: panel {panel_id} has no widget row {raw_element}"
                    ));
                }
                "node_activated"
            }
            Some("element_clicked") => {
                if !in_scene {
                    return err(format!(
                        "plugin_panel_action: panel {panel_id} has no scene element {raw_element}"
                    ));
                }
                "element_clicked"
            }
            Some(other) => {
                return err(format!(
                    "plugin_panel_action: unknown kind {other} (node_activated | element_clicked)"
                ));
            }
            None => {
                if in_widgets {
                    "node_activated"
                } else if in_scene {
                    "element_clicked"
                } else {
                    return err(format!(
                        "plugin_panel_action: panel {panel_id} has no surface element {raw_element}"
                    ));
                }
            }
        };
        let routed = if kind == "node_activated" {
            self.panel_event_router.on_node_activated(panel_id, element)
        } else {
            self.panel_event_router
                .on_element_clicked(panel_id, element)
        };
        let sequence = routed.sequence;
        #[cfg(not(target_arch = "wasm32"))]
        crate::plugin::v4_support::publish_surface_event_to_plugin(
            owner,
            routed.panel_id,
            routed.sequence,
            routed.event,
        );
        #[cfg(target_arch = "wasm32")]
        let _ = (owner, routed);
        json!({
            "ok": true,
            "panel_id": panel_id,
            "element": raw_element,
            "kind": kind,
            "sequence": sequence,
            "delivery": "best_effort_owner_targeted",
        })
    }
}

/// What became of each item of an operation, and how many were refused.
#[cfg(not(target_arch = "wasm32"))]
fn op_results_json(items: &[ocs_plugin_api::ops::OpItemResult]) -> (Vec<Value>, usize) {
    let mut results = Vec::with_capacity(items.len());
    let mut refused = 0usize;
    for result in items {
        match &result.outcome {
            ocs_plugin_api::ops::OpItemOutcome::Applied { summary_json } => {
                results.push(json!({
                    "item_id": result.item_id,
                    "outcome": "applied",
                    "summary": serde_json::from_str::<Value>(summary_json)
                        .unwrap_or(Value::Null),
                }));
            }
            ocs_plugin_api::ops::OpItemOutcome::Rejected {
                code,
                message,
                field_errors,
            } => {
                refused += 1;
                results.push(json!({
                    "item_id": result.item_id,
                    "outcome": "rejected",
                    "code": code,
                    "message": message,
                    "field_errors": field_errors.iter().map(|error| json!({
                        "path": error.path,
                        "code": error.code,
                        "message": error.message,
                    })).collect::<Vec<Value>>(),
                }));
            }
        }
    }
    (results, refused)
}
