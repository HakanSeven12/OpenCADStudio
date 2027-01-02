//! Host-side IPC request handler.

use crate::host::{Handle, HostApi};
use crate::ipc::protocol::{PluginRequest, PluginResponse};

/// Per-variant batch budgets. Each width is far above legitimate use but
/// below pathological input, so a runaway batch fails fast with an honest
/// error instead of committing the host to full-document work (the frame size
/// envelope already bounds memory; these bound COUNT-dependent CPU passes).
const MAX_BATCH_ENTITIES: usize = 100_000;
const MAX_BATCH_HANDLES: usize = 1_000_000;
const MAX_XRECORD_BATCH: usize = 10_000;
const MAX_QUAD_PANELS: usize = 512;

fn batch_budget_error(name: &str, len: usize, cap: usize) -> PluginResponse {
    PluginResponse::Error(format!(
        "{name} batch of {len} exceeds the host budget ({cap})"
    ))
}

/// API v47: runs a plugin's write of one application record through the
/// record-write gate before it is stored. The gate's default accepts every
/// write, so only records whose app has a declared schema are actually
/// checked. A refusal is pushed to the host's error log and the write does
/// not happen.
fn record_write_allowed(
    host: &mut dyn HostApi,
    plugin_id: &str,
    record: &crate::host::ExtendedDataRecord,
) -> bool {
    let json = crate::records::xdata_record_json(record);
    match host.check_plugin_record_write(plugin_id, &record.application_name, &json) {
        Ok(()) => true,
        Err(reason) => {
            host.push_error(&reason);
            false
        }
    }
}

/// API v47: checks every application record `entity` carries the same way;
/// `false` once a record's refusal was pushed.
fn entity_records_allowed(
    host: &mut dyn HostApi,
    plugin_id: &str,
    entity: &crate::host::EntityType,
) -> bool {
    let records = entity.common().extended_data.records();
    if records.is_empty() {
        return true;
    }
    // A record the stored entity already carries unchanged is not a write:
    // a plugin replacing an entity round-trips other plugins' records.
    let stored: Vec<crate::host::ExtendedDataRecord> = host
        .document()
        .get_entity(entity.common().handle)
        .map(|e| e.common().extended_data.records().to_vec())
        .unwrap_or_default();
    records
        .iter()
        .filter(|record| !stored.contains(record))
        .all(|record| record_write_allowed(host, plugin_id, record))
}

fn addressable_document_snapshot(host: &dyn HostApi) -> document::Document {
    let mut snapshot = host.document().clone();
    let attributes = host
        .document()
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Insert(insert) => Some(insert.attributes.clone()),
            _ => None,
        })
        .flatten()
        .map(|v| document::EntityType::AttributeEntity(Box::new(v)))
        .collect::<Vec<_>>();
    for attribute in attributes {
        // Attribute entities remain canonical children of INSERT in the host
        // document.  The IPC snapshot also indexes them by handle so plugin
        // document models can address a child exactly like any other entity.
        //
        // An attribute never takes a handle that an entity of the snapshot
        // already owns: attributes of blocks inside an external reference keep
        // the handles of the referenced drawing, and such a handle can equal
        // one of the host drawing. Indexed anyway, the attribute shadowed that
        // entity, so a plugin reading the entity by handle got the attribute
        // (and none of the entity's XDATA) instead.
        let handle = attribute.common().handle;
        if !handle.is_null() && snapshot.get_entity(handle).is_some() {
            continue;
        }
        let _ = snapshot.add_entity(attribute);
    }
    snapshot
}

/// Builds the answer to an `OpInvoke`.
///
/// The request's encoded size is checked here first: the transport accepts
/// messages far larger than an op frame and has already decoded this one, so
/// the frame cap holds on the host only through this check. A request above
/// the cap, a host that refuses the request, and a host that answers another
/// request are each answered with one rejection per item, so the plugin
/// always learns the outcome of what it sent.
pub(crate) fn answer_op_invoke(
    request: &crate::ops::OpRequest,
    host_result: Result<crate::ops::OpResponse, String>,
) -> PluginResponse {
    let verdicts_match = |response: &crate::ops::OpResponse| {
        !request.items.is_empty()
            && response.results.len() == request.items.len()
            && response
                .results
                .iter()
                .zip(&request.items)
                .all(|(result, item)| result.item_id == item.item_id)
    };
    let refused = |code: &str, message: &str| request.error_response(code, message);
    let response = match crate::ops::request_size(request) {
        Err(crate::ops::OpFrameError::RequestTooLarge(bytes)) => {
            refused("RequestTooLarge", &format!("the request is {bytes} bytes"))
        }
        Err(error) => refused("InvalidRequest", &error.to_string()),
        Ok(_) => match host_result {
            Ok(response)
                if response.request_id == request.request_id && verdicts_match(&response) =>
            {
                response
            }
            Ok(_) => refused(
                "InvalidResponse",
                "the host's answer does not match this request; nothing of it counts",
            ),
            Err(message) => refused("OpFailed", &message),
        },
    };
    // The answer is checked before it is sent. A refusal holds at most one
    // bounded entry for each of the first 256 items, so the fallback is not
    // reached in practice; it exists so that an over-cap answer is never sent.
    let response = match crate::ops::encode_op_response(&response) {
        Ok(_) => response,
        Err(_) => crate::ops::OpResponse {
            request_id: request.request_id,
            results: Vec::new(),
            undo_step: None,
        },
    };
    PluginResponse::OpResult(Box::new(response))
}

/// Apply one plugin request to the host's `HostApi` implementation.
///
/// `plugin_id` is the identity of the process the request came from — fixed
/// by the transport (the serving process's own manifest id), never carried on
/// the wire: the grip declaration stores the calling plugin's true id, so a
/// plugin cannot declare grips in another plugin's name.
///
/// `on_start_interactive` is called when the plugin starts an interactive
/// command; the host should install an adapter that sends
/// `HostRequest::InteractiveEvent` back to the plugin process.
///
/// `serve_commands` selects the serve context (API v12): in a GRIP-EVENT
/// delivery (the coalesced pump) nested command frames are refused — their
/// execution needs the host's message loop, which a UI-thread grip delivery
/// cannot pump (the v11.1 UI-freeze wedge). The plugin receives an honest
/// `Err` naming the constraint, so its settle callback proceeds data-plane
/// (push_undo + direct writes work inline as ever) or reports the boundary.
pub fn handle_plugin_request(
    host: &mut dyn HostApi,
    plugin_id: &str,
    req: PluginRequest,
    on_start_interactive: &mut dyn FnMut(u64),
    serve_commands: bool,
) -> PluginResponse {
    use PluginRequest::*;
    if matches!(&req, BeginUndoGroup { .. } | BeginUndoGroupJoining { .. } | EndUndoGroup) {
        if let Err(reason) = host.check_undo_group_owner(plugin_id) {
            return PluginResponse::Error(reason);
        }
    }
    match req {
        PushInfo(msg) => {
            host.push_info(&msg);
            PluginResponse::Ok
        }
        PushOutput(msg) => {
            host.push_output(&msg);
            PluginResponse::Ok
        }
        PushError(msg) => {
            host.push_error(&msg);
            PluginResponse::Ok
        }
        AddEntity(entity) => {
            if entity_records_allowed(host, plugin_id, &entity) {
                PluginResponse::Handle(host.add_entity(entity))
            } else {
                // The gate refused: nothing is added; the null handle is the
                // caller's failure signal.
                PluginResponse::Handle(Handle::default())
            }
        }
        AddEntities(entities) => {
            if entities.len() > MAX_BATCH_ENTITIES {
                batch_budget_error("add_entities", entities.len(), MAX_BATCH_ENTITIES)
            } else {
                // API v47: every entity's application records pass the
                // record-write gate first; a refused entity is not added and
                // its handle is null.
                let mut results: Vec<Option<Handle>> = Vec::with_capacity(entities.len());
                let mut addable = Vec::new();
                for entity in entities {
                    if entity_records_allowed(host, plugin_id, &entity) {
                        results.push(None);
                        addable.push(entity);
                    } else {
                        results.push(Some(Handle::default()));
                    }
                }
                let mut added = host.add_entities(addable).into_iter();
                for slot in &mut results {
                    if slot.is_none() {
                        *slot = added.next();
                    }
                }
                PluginResponse::Handles(
                    results
                        .into_iter()
                        .map(|added| added.unwrap_or_default())
                        .collect(),
                )
            }
        }
        UpdateEntity(entity) => {
            if entity_records_allowed(host, plugin_id, &entity) {
                PluginResponse::Bool(host.update_entity(entity))
            } else {
                PluginResponse::Bool(false)
            }
        }
        RemoveEntity { handle } => PluginResponse::Bool(host.remove_entity(handle)),
        BumpGeometry => {
            host.bump_geometry();
            PluginResponse::Ok
        }
        ReadRecord { handle, app_name } => {
            PluginResponse::Record(host.read_record(handle, &app_name).cloned())
        }
        WriteRecord { handle, record } => {
            if record_write_allowed(host, plugin_id, &record) {
                PluginResponse::Bool(host.write_record(handle, record))
            } else {
                PluginResponse::Bool(false)
            }
        }
        RemoveRecord { handle, app_name } => {
            PluginResponse::Bool(host.remove_record(handle, &app_name))
        }
        PushUndo { label } => {
            host.push_undo(&label);
            PluginResponse::Ok
        }
        BeginUndoGroup { label } => {
            host.begin_undo_group_for_plugin(plugin_id, &label);
            PluginResponse::Ok
        }
        EndUndoGroup => {
            host.end_undo_group();
            PluginResponse::Ok
        }
        BeginUndoGroupJoining {
            label,
            tab_id,
            version,
        } => {
            host.begin_undo_group_joining_for_plugin(plugin_id, &label, tab_id, version);
            PluginResponse::Ok
        }
        QueryEntities { query } => PluginResponse::EntityPage(host.query_entities(&query)),
        SetDirty => {
            host.set_dirty();
            PluginResponse::Ok
        }
        StartInteractive { command_id } => {
            on_start_interactive(command_id);
            PluginResponse::Ok
        }
        DocumentSnapshot => PluginResponse::Document(Box::new(addressable_document_snapshot(host))),
        OpenDocumentView => match host.document_view() {
            Some(info) => PluginResponse::DocumentView {
                path: info.path,
                version: info.version,
            },
            None => PluginResponse::Error("shared document view unavailable".to_string()),
        },
        OpenDocumentViewV4 { tab_id } => match host.document_view_v4(tab_id) {
            Some(info) => PluginResponse::DocumentViewV4 {
                path: info.path,
                version: info.version,
            },
            None => PluginResponse::Error("V4 shared document view unavailable".to_string()),
        },
        CloseDocumentViewV4 { tab_id } => {
            host.close_document_view_v4(tab_id);
            PluginResponse::Ok
        }
        GetTabId => PluginResponse::TabId(host.tab_id()),
        DocumentPath { tab_id } => PluginResponse::DocumentPath(
            host.document_path(tab_id).map(|path| path.into_os_string()),
        ),
        AddLayer(config) => PluginResponse::OptHandle(host.add_layer(config)),
        ModifyLayer(config) => PluginResponse::Bool(host.modify_layer(config)),
        ExecuteCommand(cmd) => {
            if !serve_commands {
                // API v12: a grip-event delivery refuses nested command
                // frames — their execution would need the host message loop
                // the blocked delivery cannot pump (UI-freeze wedge).
                PluginResponse::Error(format!(
                    "execute_command({cmd:?}) refused during a custom-grip drag: the host \
                     message loop cannot pump nested commands from a grip delivery; apply \
                     the edits directly in the settle callback (push_undo + update/add \
                     entities), or replay commands at your own boundary"
                ))
            } else {
                PluginResponse::Bool(host.execute_command(&cmd))
            }
        }
        GetSystemVariable { name } => PluginResponse::SystemVariable(host.read_system_variable(&name)),
        SetSystemVariable { name, value } => {
            PluginResponse::SystemVariableResult(host.set_system_variable(&name, value))
        }
        UpdateEntitiesTransaction { label, entities } => {
            if entities.len() > MAX_BATCH_ENTITIES {
                batch_budget_error(
                    "update_entities_transaction",
                    entities.len(),
                    MAX_BATCH_ENTITIES,
                )
            } else {
                // API v47: a transaction replaces whole entities including
                // their application records, so every entity passes the
                // record-write gate before anything is written. The gate's
                // reasons are pushed as they refuse; the transaction is
                // all-or-nothing, so one refusal writes nothing.
                let all_allowed = entities
                    .iter()
                    .all(|entity| entity_records_allowed(host, plugin_id, entity));
                if all_allowed {
                    PluginResponse::EntityTransactionResult(
                        host.update_entities_transaction(&label, entities),
                    )
                } else {
                    PluginResponse::EntityTransactionResult(Err(
                        "the transaction was refused by the record-write gate; nothing was \
                         written"
                            .to_owned(),
                    ))
                }
            }
        }
        GetSelection => PluginResponse::Selection(host.selection()),
        SetSelection { handles } => {
            if handles.len() > MAX_BATCH_HANDLES {
                batch_budget_error("set_selection", handles.len(), MAX_BATCH_HANDLES)
            } else {
                PluginResponse::SelectionResult(host.set_selection(&handles))
            }
        }
        SolidOperation { operation } => {
            PluginResponse::SolidResult(host.solid_operation(operation))
        }
        TableOperation { operation } => {
            PluginResponse::TableResult(host.table_operation(operation))
        }
        RunCommand { request } => {
            if !serve_commands {
                // API v12: same grip-event refusal as execute_command — a
                // nested run_command needs the iced loop; the plugin gets
                // the honest Err, not a hang.
                PluginResponse::CommandResult(Err(
                    "run_command refused during a custom-grip drag: the host message loop \
                     cannot pump nested commands from a grip delivery; apply the edits \
                     directly in the settle callback (push_undo + update/add entities), \
                     or replay commands at your own boundary"
                        .to_string(),
                ))
            } else {
                PluginResponse::CommandResult(host.run_command(request))
            }
        }
        CreateXRecord {
            dictionary_path,
            name,
            entries,
        } => {
            let path: Vec<&str> = dictionary_path.iter().map(String::as_str).collect();
            PluginResponse::XRecordCreateResult(host.create_xrecord(&path, &name, entries))
        }
        ReadXRecord {
            dictionary_path,
            name,
        } => {
            let path: Vec<&str> = dictionary_path.iter().map(String::as_str).collect();
            PluginResponse::XRecordEntries(host.read_xrecord(&path, &name))
        }
        UpdateXRecord {
            dictionary_path,
            name,
            entries,
        } => {
            let path: Vec<&str> = dictionary_path.iter().map(String::as_str).collect();
            PluginResponse::XRecordUpdateResult(host.update_xrecord(&path, &name, entries))
        }
        DeleteXRecord {
            dictionary_path,
            name,
        } => {
            let path: Vec<&str> = dictionary_path.iter().map(String::as_str).collect();
            PluginResponse::XRecordDeleteResult(host.delete_xrecord(&path, &name))
        }
        ListXRecords { dictionary_path } => {
            let path: Vec<&str> = dictionary_path.iter().map(String::as_str).collect();
            PluginResponse::XRecordNames(host.list_xrecords(&path))
        }
        SetReferenceOnly {
            handle,
            reference_only,
        } => {
            PluginResponse::SetReferenceOnlyResult(host.set_reference_only(handle, reference_only))
        }
        EntityGrips { handle } => PluginResponse::EntityGripsResult(host.entity_grips(handle)),
        GripDrag {
            handle,
            grip_id,
            to,
        } => PluginResponse::GripDragResult(host.grip_drag(handle, grip_id, to)),
        SetPluginGrips { grips } => {
            PluginResponse::SetPluginGripsResult(host.set_plugin_grips(plugin_id, grips))
        }
        GetEntitiesBatch { handles } => {
            if handles.len() > MAX_BATCH_HANDLES {
                PluginResponse::GetEntitiesBatchResult(Err(format!(
                    "get_entities_batch of {} handles exceeds the host budget ({MAX_BATCH_HANDLES})",
                    handles.len()
                )))
            } else {
                PluginResponse::GetEntitiesBatchResult(host.entities_batch(&handles))
            }
        }
        CreateConstraint { constraint } => {
            PluginResponse::CreateConstraintResult(host.constraint_create(constraint))
        }
        ReadXRecords { reads } => {
            if reads.len() > MAX_XRECORD_BATCH {
                PluginResponse::ReadXRecordsResult(Err(format!(
                    "read_xrecords batch of {} exceeds the host budget ({MAX_XRECORD_BATCH})",
                    reads.len()
                )))
            } else {
                PluginResponse::ReadXRecordsResult(host.read_xrecords(&reads))
            }
        }
        UpdateXRecords { updates } => {
            if updates.len() > MAX_XRECORD_BATCH {
                PluginResponse::UpdateXRecordsResult(Err(format!(
                    "update_xrecords batch of {} exceeds the host budget ({MAX_XRECORD_BATCH})",
                    updates.len()
                )))
            } else {
                PluginResponse::UpdateXRecordsResult(host.update_xrecords(&updates))
            }
        }
        ListXRecordsWithEntries { dictionary_path } => {
            let path: Vec<&str> = dictionary_path.iter().map(|s| s.as_str()).collect();
            PluginResponse::ListXRecordsWithEntriesResult(host.list_xrecords_with_entries(&path))
        }
        StageParametricChain {
            reference_name,
            chain,
            tolerance,
        } => PluginResponse::StageParametricChainResult(host.stage_parametric_chain(
            &reference_name,
            &chain,
            tolerance,
        )),
        SampleParametric { chain, s } => {
            PluginResponse::SampleParametricResult(host.sample_parametric(&chain, s))
        }
        ValidateParametricChain { chain, tolerance } => {
            PluginResponse::ValidateParametricChainResult(
                host.validate_parametric_chain(&chain, tolerance),
            )
        }
        RegisterPluginClass { class } => {
            PluginResponse::RegisterPluginClassResult(host.register_plugin_class(plugin_id, &class))
        }
        StagePluginClassInstance { instance } => PluginResponse::StagePluginClassInstanceResult(
            host.stage_plugin_class_instance(plugin_id, &instance),
        ),
        PluginClassInstanceProperties { handle } => {
            PluginResponse::PluginClassInstancePropertiesResult(
                host.plugin_class_instance_properties(handle),
            )
        }
        ShowDialog(dialog) => PluginResponse::DialogResult(if plugin_id.is_empty() {
            host.show_dialog(dialog)
        } else {
            host.show_dialog_for_plugin(plugin_id, dialog)
        }),
        // A transport with no identity keeps the unowned panel calls, as
        // ShowDialog does.
        RegisterPanel(panel) => PluginResponse::PanelRegistered(if plugin_id.is_empty() {
            host.register_panel(panel)
        } else {
            host.register_panel_for_plugin(plugin_id, panel)
        }),
        UpdatePanel { panel_id, values } => PluginResponse::PanelUpdated(if plugin_id.is_empty() {
            host.update_panel(&panel_id, values)
        } else {
            host.update_panel_for_plugin(plugin_id, &panel_id, values)
        }),
        // API v51: the payload carries the two optional direct-edit fields
        // beside the values; a host that predates the fields answers through
        // the v7 path above.
        UpdatePanelValues { panel_id, values } => PluginResponse::PanelUpdated(
            if plugin_id.is_empty() {
                host.update_panel_values_extended(&panel_id, values)
            } else {
                host.update_panel_values_extended_for_plugin(plugin_id, &panel_id, values)
            },
        ),
        // API v52: the reference-anchored grip batch. The answer is the
        // v11 grip declaration's own verdict variant: a declaration is a
        // declaration, whatever anchored its points.
        SetPluginGripsRef { grips } => {
            PluginResponse::SetPluginGripsResult(host.set_plugin_grips_ref(plugin_id, grips))
        }
        // API v70: the grip batch with drafting bases, answered like the v11
        // declaration.
        SetPluginGripsBased { grips } => {
            PluginResponse::SetPluginGripsResult(host.set_plugin_grips_based(plugin_id, grips))
        }
        // API v81: draw order of the plugin's entities.
        SetDrawOrder { handles, placement } => {
            PluginResponse::SetDrawOrderResult(host.set_draw_order(&handles, placement))
        }
        SetSelectionProperties {
            tab_id,
            revision,
            sections,
        } => PluginResponse::Bool(if plugin_id.is_empty() {
            host.set_selection_properties(tab_id, revision, sections)
        } else {
            host.set_selection_properties_for_plugin(plugin_id, tab_id, revision, sections)
        }),
        SetEditableSelectionProperties {
            tab_id,
            revision,
            sections,
        } => PluginResponse::Bool(if plugin_id.is_empty() {
            host.set_editable_selection_properties(tab_id, revision, sections)
        } else {
            host.set_editable_selection_properties_for_plugin(
                plugin_id, tab_id, revision, sections,
            )
        }),
        SetSelectionPropertiesLayout {
            tab_id,
            revision,
            layout,
        } => PluginResponse::Bool(if plugin_id.is_empty() {
            host.set_selection_properties_layout(tab_id, revision, layout)
        } else {
            host.set_selection_properties_layout_for_plugin(plugin_id, tab_id, revision, layout)
        }),
        SetMapSources { tab_id, sources } => {
            PluginResponse::Bool(host.set_map_sources_for_plugin(plugin_id, tab_id, sources))
        }
        AddMapTiles { source, tiles, trouble } => {
            PluginResponse::Bool(host.add_map_tiles(&source, tiles, trouble))
        }
        EntityBounds { entity } => PluginResponse::EntityBounds(host.entity_bounds(&entity)),
        RefreshPanelTable { panel_id } => PluginResponse::Bool(if plugin_id.is_empty() {
            host.refresh_table(&panel_id)
        } else {
            host.refresh_table_for_plugin(plugin_id, &panel_id)
        }),
        TogglePanel { panel_id, show } => PluginResponse::PanelToggled(if plugin_id.is_empty() {
            host.toggle_panel(&panel_id, show)
        } else {
            host.toggle_panel_for_plugin(plugin_id, &panel_id, show)
        }),
        RegisterQuadPanels { panels } => {
            if panels.len() > MAX_QUAD_PANELS {
                return batch_budget_error("register_quad_panels", panels.len(), MAX_QUAD_PANELS);
            }
            // API v15: the owning plugin's id is transport identity (see
            // handle_plugin_request's doc), so one plugin's registration can
            // never rewrite another plugin's panel. The outcome shape is one
            // entry per panel; refused entries get a short reason string (a
            // capable host reports its own specific reason on the command
            // line; the wire reason stays honest and short).
            let ok = host.register_quad_panels(plugin_id, &panels);
            let errors: Vec<String> = ok
                .iter()
                .map(|accepted| {
                    if *accepted {
                        String::new()
                    } else {
                        "quad panel refused".to_owned()
                    }
                })
                .collect();
            PluginResponse::QuadPanelsRegistered { ok, errors }
        }
        UnregisterQuadPanels { panel_ids } => {
            if panel_ids.len() > MAX_QUAD_PANELS {
                return batch_budget_error(
                    "unregister_quad_panels",
                    panel_ids.len(),
                    MAX_QUAD_PANELS,
                );
            }
            // API v15: the ownership law runs both ways — the transport's
            // plugin id scopes the removal exactly like RegisterQuadPanels
            // scopes the registration, so one plugin can never remove
            // another plugin's panel.
            let refs: Vec<&str> = panel_ids.iter().map(String::as_str).collect();
            let ok = host.unregister_quad_panels(plugin_id, &refs);
            let errors: Vec<String> = ok
                .iter()
                .map(|accepted| {
                    if *accepted {
                        String::new()
                    } else {
                        "quad panel not owned".to_owned()
                    }
                })
                .collect();
            PluginResponse::QuadPanelsRegistered { ok, errors }
        }
        PanelSnapshot { panel_id } => {
            PluginResponse::PanelSnapshot(host.panel_snapshot_for_plugin(plugin_id, &panel_id))
        }
        PanelSurfacePublish { panel_id, surface } => match surface {
            crate::scene::PanelSurface::Scene(scene) => PluginResponse::PanelSurfacePublished(
                host.panel_surface_publish_for_plugin(plugin_id, &panel_id, scene),
            ),
            crate::scene::PanelSurface::Widgets(widgets) => PluginResponse::PanelWidgetPublished(
                host.panel_widget_publish_for_plugin(plugin_id, &panel_id, widgets),
            ),
            crate::scene::PanelSurface::Tables(tables) => PluginResponse::PanelTablePublished(
                host.panel_table_publish_for_plugin(plugin_id, &panel_id, tables),
            ),
        },
        PanelSurfacePatch { panel_id, patch } => PluginResponse::PanelSurfacePatchResult(
            host.panel_surface_patch_for_plugin(plugin_id, &panel_id, patch),
        ),
        PanelSurfacePage { panel_id, page } => PluginResponse::PanelSurfacePageResult(
            host.panel_surface_page_for_plugin(plugin_id, &panel_id, page),
        ),
        PanelSurfaceTablePatch { panel_id, patch } => PluginResponse::PanelTablePatchResult(
            host.panel_surface_table_patch_for_plugin(plugin_id, &panel_id, patch),
        ),
        SetGeoLocation { location } => {
            PluginResponse::GeoLocationSet(host.set_geo_location(&location))
        }
        RemoveGeoLocation => PluginResponse::GeoLocationRemoved(host.remove_geo_location()),
        Xrefs => PluginResponse::Xrefs(host.xrefs()),
        PlotMediaNames { device } => PluginResponse::PlotMediaNames(host.plot_media_names(&device)),
        SetRibbonEnabled { tool_id, enabled } => {
            PluginResponse::RibbonEnabledSet(host.set_ribbon_enabled(&tool_id, enabled))
        }
        SetStatusText { slot, text } => {
            PluginResponse::StatusTextSet(host.set_status_text(&slot, text.as_deref()))
        }
        UpdateEntities(entities) => {
            if entities.len() > MAX_BATCH_ENTITIES {
                batch_budget_error("update_entities", entities.len(), MAX_BATCH_ENTITIES)
            } else {
                // API v47: every entity's application records pass the
                // record-write gate first; a refused entity is not written and
                // its per-entity result is `false`.
                let mut results: Vec<Option<bool>> = Vec::with_capacity(entities.len());
                let mut writable = Vec::new();
                for entity in entities {
                    if entity_records_allowed(host, plugin_id, &entity) {
                        results.push(None);
                        writable.push(entity);
                    } else {
                        results.push(Some(false));
                    }
                }
                let mut written = host.update_entities(writable).into_iter();
                for slot in &mut results {
                    if slot.is_none() {
                        *slot = written.next();
                    }
                }
                PluginResponse::Bools(
                    results
                        .into_iter()
                        .map(|written| written.unwrap_or(false))
                        .collect(),
                )
            }
        }
        RemoveEntities { handles } => {
            if handles.len() > MAX_BATCH_HANDLES {
                batch_budget_error("remove_entities", handles.len(), MAX_BATCH_HANDLES)
            } else {
                PluginResponse::Bools(host.remove_entities(handles))
            }
        }
        OpInvoke { request } => {
            answer_op_invoke(&request, host.op_invoke_for_plugin(plugin_id, &request))
        }
        RegisterCommandName(name) => {
            host.register_command_name(&name);
            PluginResponse::Ok
        }
        UnregisterCommandName(name) => {
            host.unregister_command_name(&name);
            PluginResponse::Ok
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dialog::{DialogValue, PanelDef, PanelSnapshot};
    use crate::host::{
        CadDocumentReader, Document, DocumentReader, EntityType, ExtendedDataRecord, Handle,
        InteractiveCommand,
    };
    use std::any::Any;
    use std::collections::HashMap;
    use std::sync::Mutex;

    const CALLER: &str = "example.actual_caller";
    const PANEL_ID: &str = "forged.plugin.id";
    const OWNER_ERROR: &str = "panel is not owned by caller";

    #[derive(Debug, PartialEq)]
    enum PanelCall {
        Register {
            plugin_id: String,
            panel_id: String,
        },
        Update {
            plugin_id: String,
            panel_id: String,
            values: HashMap<String, DialogValue>,
        },
        Toggle {
            plugin_id: String,
            panel_id: String,
            show: Option<bool>,
        },
        Snapshot {
            plugin_id: String,
            panel_id: String,
        },
        LegacyRegister {
            panel_id: String,
        },
        LegacyUpdate {
            panel_id: String,
            values: HashMap<String, DialogValue>,
        },
        LegacyToggle {
            panel_id: String,
            show: Option<bool>,
        },
    }

    #[derive(Default)]
    struct HostState {
        calls: Vec<PanelCall>,
        snapshot: Option<PanelSnapshot>,
        document_reads: usize,
        document_writes: usize,
    }

    struct RecordingHost {
        document: Document,
        state: Mutex<HostState>,
    }

    impl RecordingHost {
        fn new(snapshot: PanelSnapshot) -> Self {
            Self {
                document: Document::new(),
                state: Mutex::new(HostState {
                    snapshot: Some(snapshot),
                    ..HostState::default()
                }),
            }
        }
    }

    struct LegacyHost {
        document: Document,
        state: Mutex<HostState>,
    }

    impl Default for LegacyHost {
        fn default() -> Self {
            Self {
                document: Document::new(),
                state: Mutex::new(HostState::default()),
            }
        }
    }

    macro_rules! required_host_api_methods {
        () => {
            fn tab_index(&self) -> usize {
                0
            }

            fn document(&self) -> &Document {
                self.state.lock().unwrap().document_reads += 1;
                &self.document
            }

            fn document_mut(&mut self) -> &mut Document {
                self.state.get_mut().unwrap().document_writes += 1;
                &mut self.document
            }

            fn add_entity(&mut self, _entity: EntityType) -> Handle {
                self.state.get_mut().unwrap().document_writes += 1;
                Handle::default()
            }

            fn bump_geometry(&mut self) {}

            fn read_record(&self, _handle: Handle, _app_name: &str) -> Option<&ExtendedDataRecord> {
                self.state.lock().unwrap().document_reads += 1;
                None
            }

            fn write_record(&mut self, _handle: Handle, _record: ExtendedDataRecord) -> bool {
                self.state.get_mut().unwrap().document_writes += 1;
                false
            }

            fn remove_record(&mut self, _handle: Handle, _app_name: &str) -> bool {
                self.state.get_mut().unwrap().document_writes += 1;
                false
            }

            fn push_undo(&mut self, _label: &str) {}
            fn set_dirty(&mut self) {}
            fn push_info(&mut self, _msg: &str) {}
            fn push_output(&mut self, _msg: &str) {}
            fn push_error(&mut self, _msg: &str) {}
            fn start_interactive(&mut self, _command: Box<dyn InteractiveCommand>) {}

            fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn Any + Send + Sync)> {
                None
            }

            fn plugin_state_any_mut(
                &mut self,
                _plugin_id: &str,
            ) -> Option<&mut (dyn Any + Send + Sync)> {
                None
            }

            fn ensure_plugin_state_any(
                &mut self,
                _plugin_id: &'static str,
                _init: &mut dyn FnMut() -> Box<dyn Any + Send + Sync>,
            ) -> Option<&mut (dyn Any + Send + Sync)> {
                None
            }

            fn document_reader(&self) -> Box<dyn DocumentReader + '_> {
                self.state.lock().unwrap().document_reads += 1;
                Box::new(CadDocumentReader(&self.document))
            }
        };
    }

    /// API v47: the op frames cross the real codec inside their plugin
    /// request and response, and the host's answer names every item.
    #[test]
    fn op_frames_roundtrip_through_the_plugin_request_codec() {
        use crate::ops::{OpItem, OpItemOutcome, OpRequest, OP_CATALOG};
        let request = OpRequest {
            request_id: 31,
            op_id: OP_CATALOG.to_owned(),
            undo: None,
            apply: crate::ops::OpApply::AllOrNothing,
            items: vec![OpItem {
                item_id: 5,
                args_json: "{}".to_owned(),
            }],
        };
        let frame = PluginRequest::OpInvoke {
            request: Box::new(request.clone()),
        };
        let bytes = bincode::serialize(&frame).expect("the plugin request encodes");
        let back: PluginRequest = bincode::deserialize(&bytes).expect("the host decodes it");
        let PluginRequest::OpInvoke { request: decoded } = back else {
            panic!("the frame keeps its variant");
        };
        assert_eq!(*decoded, request);

        let answer = answer_op_invoke(&decoded, crate::ops::invoke_builtin(&decoded));
        let bytes = bincode::serialize(&answer).expect("the answer encodes");
        let back: PluginResponse = bincode::deserialize(&bytes).expect("the plugin decodes it");
        let PluginResponse::OpResult(response) = back else {
            panic!("the answer keeps its variant");
        };
        assert_eq!(response.request_id, 31);
        assert!(matches!(
            &response.results[0].outcome,
            OpItemOutcome::Applied { summary_json } if summary_json.contains(OP_CATALOG)
        ));
        assert_eq!(response.undo_step, None);
    }

    /// API v47: the host holds the request byte cap itself, whatever the
    /// transport accepted, and answers one rejection per item.
    #[test]
    fn op_invoke_above_the_frame_cap_is_refused_by_the_host() {
        use crate::ops::{OpItem, OpItemOutcome, OpRequest, MAX_OP_JSON_BYTES};
        let mut request = OpRequest::new(1, crate::ops::OP_CATALOG, 0, "{}".to_owned());
        request.items = (0..8u32)
            .map(|item_id| OpItem {
                item_id,
                args_json: "x".repeat(MAX_OP_JSON_BYTES),
            })
            .collect();
        let PluginResponse::OpResult(response) =
            answer_op_invoke(&request, Ok(catalog_answer(1)))
        else {
            panic!("answered with OpResult");
        };
        for result in &response.results {
            assert!(matches!(
                &result.outcome,
                OpItemOutcome::Rejected { code, .. } if code == "RequestTooLarge"
            ));
        }
        assert_eq!(response.undo_step, None);
    }

    #[test]
    fn op_invoke_answer_follows_the_host_verdict() {
        use crate::ops::{OpItemOutcome, OpRequest, OP_CATALOG};
        let request = OpRequest::new(4, OP_CATALOG, 0, "{}".to_owned());
        let code_of = |response: &crate::ops::OpResponse| match &response.results[0].outcome {
            OpItemOutcome::Applied { .. } => "applied".to_owned(),
            OpItemOutcome::Rejected { code, .. } => code.clone(),
        };
        let PluginResponse::OpResult(response) =
            answer_op_invoke(&request, Ok(catalog_answer(4)))
        else {
            panic!("answered with OpResult");
        };
        assert_eq!(code_of(&response), "applied");
        let PluginResponse::OpResult(response) =
            answer_op_invoke(&request, Ok(catalog_answer(99)))
        else {
            panic!("answered with OpResult");
        };
        assert_eq!(code_of(&response), "InvalidResponse");
        let PluginResponse::OpResult(response) =
            answer_op_invoke(&request, Err("no such op".to_owned()))
        else {
            panic!("answered with OpResult");
        };
        assert_eq!(code_of(&response), "OpFailed");
    }

    /// API v47: a request with far too many items is refused once, and the
    /// answer does not repeat the excess.
    #[test]
    fn op_invoke_refuses_an_oversized_request_with_a_bounded_answer() {
        use crate::ops::{OpItem, OpItemOutcome, OpRequest, MAX_OP_ITEMS, MAX_OP_RESPONSE_BYTES};
        let mut request = OpRequest::new(1, crate::ops::OP_CATALOG, 0, "{}".to_owned());
        request.items = (0..100_000u32)
            .map(|item_id| OpItem {
                item_id,
                args_json: String::new(),
            })
            .collect();
        let PluginResponse::OpResult(response) =
            answer_op_invoke(&request, Ok(catalog_answer(1)))
        else {
            panic!("answered with OpResult");
        };
        assert_eq!(response.results.len(), MAX_OP_ITEMS);
        for result in &response.results {
            assert!(matches!(
                &result.outcome,
                OpItemOutcome::Rejected { code, .. } if code == "InvalidRequest"
            ));
        }
        let encoded = crate::ops::encode_op_response(&response).expect("the answer fits its cap");
        assert!(encoded.len() < MAX_OP_RESPONSE_BYTES);
        assert!(encoded.len() < 64 * 1024);
    }

    /// API v47: a host answer that does not name every item of the request is
    /// not forwarded as if it did.
    #[test]
    fn op_invoke_answer_requires_one_verdict_per_item() {
        use crate::ops::{OpItem, OpItemOutcome, OpRequest, OP_CATALOG};
        let request = OpRequest {
            items: vec![
                OpItem {
                    item_id: 1,
                    args_json: "{}".to_owned(),
                },
                OpItem {
                    item_id: 2,
                    args_json: "{}".to_owned(),
                },
            ],
            ..OpRequest::new(1, OP_CATALOG, 0, String::new())
        };
        let short = crate::ops::catalog_response(&OpRequest::new(1, OP_CATALOG, 1, "{}".to_owned()));
        let PluginResponse::OpResult(response) = answer_op_invoke(&request, Ok(short)) else {
            panic!("answered with OpResult");
        };
        assert_eq!(response.results.len(), 2);
        assert!(response.results.iter().all(|result| matches!(
            &result.outcome,
            OpItemOutcome::Rejected { code, .. } if code == "InvalidResponse"
        )));
        let full = crate::ops::catalog_response(&request);
        let PluginResponse::OpResult(response) = answer_op_invoke(&request, Ok(full)) else {
            panic!("answered with OpResult");
        };
        assert!(response
            .results
            .iter()
            .all(|result| matches!(&result.outcome, OpItemOutcome::Applied { .. })));
    }

    fn catalog_answer(request_id: u64) -> crate::ops::OpResponse {
        crate::ops::catalog_response(&crate::ops::OpRequest::new(
            request_id,
            crate::ops::OP_CATALOG,
            0,
            "{}".to_owned(),
        ))
    }

    impl HostApi for RecordingHost {
        required_host_api_methods!();

        fn register_panel_for_plugin(&mut self, plugin_id: &str, panel: PanelDef) -> bool {
            self.state.lock().unwrap().calls.push(PanelCall::Register {
                plugin_id: plugin_id.to_owned(),
                panel_id: panel.id,
            });
            true
        }

        fn update_panel_for_plugin(
            &mut self,
            plugin_id: &str,
            panel_id: &str,
            values: HashMap<String, DialogValue>,
        ) -> bool {
            self.state.lock().unwrap().calls.push(PanelCall::Update {
                plugin_id: plugin_id.to_owned(),
                panel_id: panel_id.to_owned(),
                values,
            });
            true
        }

        fn toggle_panel_for_plugin(
            &mut self,
            plugin_id: &str,
            panel_id: &str,
            show: Option<bool>,
        ) -> bool {
            self.state.lock().unwrap().calls.push(PanelCall::Toggle {
                plugin_id: plugin_id.to_owned(),
                panel_id: panel_id.to_owned(),
                show,
            });
            true
        }

        fn panel_snapshot_for_plugin(
            &self,
            plugin_id: &str,
            panel_id: &str,
        ) -> Result<PanelSnapshot, String> {
            let mut state = self.state.lock().unwrap();
            state.calls.push(PanelCall::Snapshot {
                plugin_id: plugin_id.to_owned(),
                panel_id: panel_id.to_owned(),
            });
            let snapshot = state.snapshot.clone().expect("recording host snapshot");
            if plugin_id != snapshot.plugin_id.as_str() || panel_id != snapshot.panel_id.as_str() {
                Err(OWNER_ERROR.to_owned())
            } else {
                Ok(snapshot)
            }
        }
    }

    impl HostApi for LegacyHost {
        required_host_api_methods!();

        fn register_panel(&mut self, panel: PanelDef) -> bool {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(PanelCall::LegacyRegister { panel_id: panel.id });
            true
        }

        fn update_panel(&mut self, panel_id: &str, values: HashMap<String, DialogValue>) -> bool {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(PanelCall::LegacyUpdate {
                    panel_id: panel_id.to_owned(),
                    values,
                });
            true
        }

        fn toggle_panel(&mut self, panel_id: &str, show: Option<bool>) -> bool {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(PanelCall::LegacyToggle {
                    panel_id: panel_id.to_owned(),
                    show,
                });
            true
        }
    }

    /// The bundled LISP plugin's shape: a direct `HostApi` implementor that
    /// overrides the v7 panel calls (`register_panel`, `update_panel` with
    /// the value map, `toggle_panel`) and none of the later additive calls.
    /// It must compile unchanged against the v51 crate.
    struct LispPluginStyleHost {
        document: Document,
        state: Mutex<HostState>,
    }

    impl Default for LispPluginStyleHost {
        fn default() -> Self {
            Self {
                document: Document::new(),
                state: Mutex::new(HostState::default()),
            }
        }
    }

    impl HostApi for LispPluginStyleHost {
        required_host_api_methods!();

        fn register_panel(&mut self, panel: PanelDef) -> bool {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(PanelCall::LegacyRegister { panel_id: panel.id });
            true
        }

        fn update_panel(&mut self, panel_id: &str, values: HashMap<String, DialogValue>) -> bool {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(PanelCall::LegacyUpdate {
                    panel_id: panel_id.to_owned(),
                    values,
                });
            true
        }

        fn toggle_panel(&mut self, panel_id: &str, show: Option<bool>) -> bool {
            self.state
                .lock()
                .unwrap()
                .calls
                .push(PanelCall::LegacyToggle {
                    panel_id: panel_id.to_owned(),
                    show,
                });
            true
        }
    }

    /// The old method keeps its name, its signature and its behaviour: a
    /// host written against `update_panel` alone compiles, the old-name
    /// call and the unimplemented extended call both reach it with the map,
    /// and the v7 request's payload on the wire is byte-identical to the
    /// bytes the request has encoded since v7.
    #[test]
    fn an_old_method_implementor_still_compiles_and_the_v7_payload_keeps_its_bytes() {
        let mut host = LispPluginStyleHost::default();
        let values = HashMap::from([("length".to_owned(), DialogValue::Text("2.5".to_owned()))]);

        // The trait keeps the map-taking call the plugin already makes.
        assert!(host.update_panel("panel", values.clone()));
        // The extended call, which the plugin does not implement, forwards
        // to it with the values and drops the two direct-edit fields.
        assert!(host.update_panel_values_extended(
            "panel",
            crate::dialog::UpdatePanelValues::from_values(values.clone()),
        ));
        assert!(matches!(
            request(
                &mut host,
                CALLER,
                PluginRequest::UpdatePanel {
                    panel_id: PANEL_ID.to_owned(),
                    values: values.clone(),
                }
            ),
            PluginResponse::PanelUpdated(true)
        ));
        assert_eq!(
            host.state.lock().unwrap().calls,
            vec![
                PanelCall::LegacyUpdate {
                    panel_id: "panel".to_owned(),
                    values: values.clone(),
                },
                PanelCall::LegacyUpdate {
                    panel_id: "panel".to_owned(),
                    values: values.clone(),
                },
                PanelCall::LegacyUpdate {
                    panel_id: PANEL_ID.to_owned(),
                    values: values.clone(),
                },
            ]
        );

        // The old method's payload is byte-identical to before the request:
        // the v7 discriminant, the panel id, the value map — nothing else.
        let wire = bincode::serialize(&PluginRequest::UpdatePanel {
            panel_id: PANEL_ID.to_owned(),
            values: values.clone(),
        })
        .expect("serialize the v7 request");
        let mut legacy_bytes = 52u32.to_le_bytes().to_vec();
        legacy_bytes.extend_from_slice(&bincode::serialize(&PANEL_ID.to_string()).unwrap());
        legacy_bytes.extend_from_slice(&bincode::serialize(&values).unwrap());
        assert_eq!(wire, legacy_bytes, "the v7 payload keeps its exact bytes");
    }

    fn request(host: &mut dyn HostApi, plugin_id: &str, request: PluginRequest) -> PluginResponse {
        handle_plugin_request(
            host,
            plugin_id,
            request,
            &mut |_| panic!("unexpected interactive command"),
            true,
        )
    }

    #[test]
    fn snapshot_attribute_never_shadows_an_entity_with_the_same_handle() {
        use crate::host::document::entities::{AttributeEntity, Insert, Line};
        use crate::host::document::types::Vector3;
        let mut host = LegacyHost::default();
        let line = host
            .document
            .add_entity(EntityType::Line(Line::from_points(
                Vector3::ZERO,
                Vector3::new(1.0, 0.0, 0.0),
            )))
            .unwrap();
        // An attribute of a block in an external reference that carries the
        // handle of the line (handles of the referenced drawing), and one
        // with a handle of its own.
        let mut clash = AttributeEntity::new("TAG".into(), "A".into());
        clash.common.handle = line;
        let mut own = AttributeEntity::new("TAG2".into(), "B".into());
        own.common.handle = Handle::new(line.value() + 1000);
        let own_handle = own.common.handle;
        let mut insert = Insert::new("XREF|LAMP", Vector3::ZERO);
        insert.attributes = vec![clash, own];
        host.document
            .add_entity(EntityType::Insert(Box::new(insert)))
            .unwrap();

        let snapshot = addressable_document_snapshot(&host);
        assert!(matches!(
            snapshot.get_entity(line),
            Some(EntityType::Line(_))
        ));
        assert!(matches!(
            snapshot.get_entity(own_handle),
            Some(EntityType::AttributeEntity(_))
        ));
    }

    #[test]
    fn panel_requests_use_caller_identity_and_protect_snapshot_read_back() {
        let values = HashMap::from([
            (
                "name".to_owned(),
                DialogValue::Text("  Bracket & <A>  ".to_owned()),
            ),
            ("quantity".to_owned(), DialogValue::Number(12.5)),
            ("enabled".to_owned(), DialogValue::Bool(true)),
        ]);
        let raw_text = HashMap::from([
            ("name".to_owned(), "  Bracket & <A>  ".to_owned()),
            ("quantity".to_owned(), " 12.500 ".to_owned()),
        ]);
        let mut host = RecordingHost::new(PanelSnapshot {
            panel_id: PANEL_ID.to_owned(),
            plugin_id: CALLER.to_owned(),
            tab_id: 73,
            values: values.clone(),
            raw_text: raw_text.clone(),
            errors: Vec::new(),
        });

        assert!(matches!(
            request(
                &mut host,
                CALLER,
                PluginRequest::RegisterPanel(PanelDef::new(PANEL_ID, "Forged identity"))
            ),
            PluginResponse::PanelRegistered(true)
        ));
        assert!(matches!(
            request(
                &mut host,
                CALLER,
                PluginRequest::UpdatePanelValues {
                    panel_id: PANEL_ID.to_owned(),
                    values: crate::dialog::UpdatePanelValues::from_values(values.clone()),
                }
            ),
            PluginResponse::PanelUpdated(true)
        ));
        assert!(matches!(
            request(
                &mut host,
                CALLER,
                PluginRequest::TogglePanel {
                    panel_id: PANEL_ID.to_owned(),
                    show: Some(true),
                }
            ),
            PluginResponse::PanelToggled(true)
        ));

        let snapshot = match request(
            &mut host,
            CALLER,
            PluginRequest::PanelSnapshot {
                panel_id: PANEL_ID.to_owned(),
            },
        ) {
            PluginResponse::PanelSnapshot(Ok(snapshot)) => snapshot,
            other => panic!("unexpected correct-owner snapshot response: {other:?}"),
        };
        assert_eq!(snapshot.plugin_id, CALLER);
        assert_eq!(snapshot.tab_id, 73);
        assert_eq!(snapshot.values, values);
        assert_eq!(snapshot.raw_text, raw_text);
        assert!(snapshot.errors.is_empty());

        match request(
            &mut host,
            "example.wrong_owner",
            PluginRequest::PanelSnapshot {
                panel_id: PANEL_ID.to_owned(),
            },
        ) {
            PluginResponse::PanelSnapshot(Err(error)) => assert_eq!(error, OWNER_ERROR),
            other => panic!("wrong-owner snapshot was not rejected: {other:?}"),
        }

        let state = host.state.lock().unwrap();
        assert_eq!(
            state.calls,
            vec![
                PanelCall::Register {
                    plugin_id: CALLER.to_owned(),
                    panel_id: PANEL_ID.to_owned(),
                },
                PanelCall::Update {
                    plugin_id: CALLER.to_owned(),
                    panel_id: PANEL_ID.to_owned(),
                    values: values.clone(),
                },
                PanelCall::Toggle {
                    plugin_id: CALLER.to_owned(),
                    panel_id: PANEL_ID.to_owned(),
                    show: Some(true),
                },
                PanelCall::Snapshot {
                    plugin_id: CALLER.to_owned(),
                    panel_id: PANEL_ID.to_owned(),
                },
                PanelCall::Snapshot {
                    plugin_id: "example.wrong_owner".to_owned(),
                    panel_id: PANEL_ID.to_owned(),
                },
            ]
        );
        assert_eq!(state.document_reads, 0);
        assert_eq!(state.document_writes, 0);
    }

    #[test]
    fn legacy_host_defaults_reject_snapshot_and_keep_panel_registration_behavior() {
        let mut host = LegacyHost::default();
        let values = HashMap::from([("enabled".to_owned(), DialogValue::Bool(true))]);

        assert!(matches!(
            request(
                &mut host,
                CALLER,
                PluginRequest::RegisterPanel(PanelDef::new(PANEL_ID, "Legacy panel"))
            ),
            PluginResponse::PanelRegistered(true)
        ));
        assert!(matches!(
            request(
                &mut host,
                CALLER,
                PluginRequest::UpdatePanel {
                    panel_id: PANEL_ID.to_owned(),
                    values: values.clone(),
                }
            ),
            PluginResponse::PanelUpdated(true)
        ));
        assert!(matches!(
            request(
                &mut host,
                CALLER,
                PluginRequest::TogglePanel {
                    panel_id: PANEL_ID.to_owned(),
                    show: None,
                }
            ),
            PluginResponse::PanelToggled(true)
        ));
        match request(
            &mut host,
            CALLER,
            PluginRequest::PanelSnapshot {
                panel_id: PANEL_ID.to_owned(),
            },
        ) {
            PluginResponse::PanelSnapshot(Err(error)) => {
                assert_eq!(
                    error,
                    "Authenticated panel snapshots are not supported by this host"
                );
            }
            other => panic!("legacy host returned a snapshot: {other:?}"),
        }

        let state = host.state.lock().unwrap();
        assert_eq!(
            state.calls,
            vec![
                PanelCall::LegacyRegister {
                    panel_id: PANEL_ID.to_owned(),
                },
                PanelCall::LegacyUpdate {
                    panel_id: PANEL_ID.to_owned(),
                    values,
                },
                PanelCall::LegacyToggle {
                    panel_id: PANEL_ID.to_owned(),
                    show: None,
                },
            ]
        );
        assert_eq!(state.document_reads, 0);
        assert_eq!(state.document_writes, 0);
    }

    /// API v47 state of the record-write gate host.
    #[derive(Default)]
    struct GateState {
        /// One entry per gate call: the authenticated plugin id, the record's
        /// app name and the record's JSON form.
        checks: Vec<(String, String, serde_json::Value)>,
        errors: Vec<String>,
        /// App names of the records actually written.
        stored_records: Vec<String>,
        /// Entities actually written or added.
        stored_entities: usize,
        added_entities: usize,
        /// Transactions actually applied.
        transactions: usize,
    }

    /// A host with a one-entry schema registry: the `REFUSED` app refuses
    /// every record, everything else is accepted. Written records and
    /// entities, gate calls and pushed errors are recorded.
    struct GateHost {
        document: Document,
        state: Mutex<GateState>,
    }

    impl HostApi for GateHost {
        fn tab_index(&self) -> usize {
            0
        }

        fn document(&self) -> &Document {
            &self.document
        }

        fn document_mut(&mut self) -> &mut Document {
            &mut self.document
        }

        fn add_entity(&mut self, _entity: EntityType) -> Handle {
            let mut state = self.state.lock().unwrap();
            state.added_entities += 1;
            // Non-null, so a refused add's null handle is distinguishable.
            Handle::from(0xA0 + state.added_entities as u64)
        }

        fn bump_geometry(&mut self) {}

        fn read_record(&self, _handle: Handle, _app_name: &str) -> Option<&ExtendedDataRecord> {
            None
        }

        fn write_record(&mut self, _handle: Handle, record: ExtendedDataRecord) -> bool {
            let mut state = self.state.lock().unwrap();
            state.stored_records.push(record.application_name.clone());
            true
        }

        fn remove_record(&mut self, _handle: Handle, _app_name: &str) -> bool {
            false
        }

        fn push_undo(&mut self, _label: &str) {}
        fn set_dirty(&mut self) {}
        fn push_info(&mut self, _msg: &str) {}
        fn push_output(&mut self, _msg: &str) {}

        fn push_error(&mut self, msg: &str) {
            self.state.lock().unwrap().errors.push(msg.to_owned());
        }

        fn start_interactive(&mut self, _command: Box<dyn InteractiveCommand>) {}

        fn plugin_state_any(&self, _plugin_id: &str) -> Option<&(dyn Any + Send + Sync)> {
            None
        }

        fn plugin_state_any_mut(
            &mut self,
            _plugin_id: &str,
        ) -> Option<&mut (dyn Any + Send + Sync)> {
            None
        }

        fn ensure_plugin_state_any(
            &mut self,
            _plugin_id: &'static str,
            _init: &mut dyn FnMut() -> Box<dyn Any + Send + Sync>,
        ) -> Option<&mut (dyn Any + Send + Sync)> {
            None
        }

        fn document_reader(&self) -> Box<dyn DocumentReader + '_> {
            Box::new(CadDocumentReader(&self.document))
        }

        fn update_entity(&mut self, _entity: EntityType) -> bool {
            self.state.lock().unwrap().stored_entities += 1;
            true
        }

        fn update_entities_transaction(
            &mut self,
            _label: &str,
            entities: Vec<EntityType>,
        ) -> Result<(), String> {
            let mut state = self.state.lock().unwrap();
            state.transactions += 1;
            state.stored_entities += entities.len();
            Ok(())
        }

        fn check_plugin_record_write(
            &mut self,
            caller_plugin_id: &str,
            app_name: &str,
            record_json: &serde_json::Value,
        ) -> Result<(), String> {
            let mut state = self.state.lock().unwrap();
            state.checks.push((
                caller_plugin_id.to_owned(),
                app_name.to_owned(),
                record_json.clone(),
            ));
            if app_name == "REFUSED" {
                Err("the REFUSED schema does not accept this record".to_owned())
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn a_refused_record_write_is_not_stored_and_names_the_caller() {
        let mut host = GateHost {
            document: Document::new(),
            state: Mutex::new(GateState::default()),
        };
        let response = request(
            &mut host,
            CALLER,
            PluginRequest::WriteRecord {
                handle: Handle::from(1),
                record: ExtendedDataRecord::new("REFUSED"),
            },
        );
        assert!(matches!(response, PluginResponse::Bool(false)));
        let state = host.state.lock().unwrap();
        assert!(
            state.stored_records.is_empty(),
            "the refused record is not stored"
        );
        assert_eq!(
            state.checks,
            vec![(
                CALLER.to_owned(),
                "REFUSED".to_owned(),
                serde_json::json!([])
            )],
            "the gate sees the authenticated plugin id and the JSON form"
        );
        assert_eq!(
            state.errors,
            vec!["the REFUSED schema does not accept this record".to_owned()],
            "the refusal is pushed to the host's error log"
        );
    }

    #[test]
    fn an_accepted_record_write_is_stored_as_before() {
        let mut host = GateHost {
            document: Document::new(),
            state: Mutex::new(GateState::default()),
        };
        let mut record = ExtendedDataRecord::new("DEMO");
        record.values = vec![
            crate::host::XDataValue::String("a road".to_owned()),
            crate::host::XDataValue::Integer32(-7),
        ];
        let response = request(
            &mut host,
            CALLER,
            PluginRequest::WriteRecord {
                handle: Handle::from(2),
                record,
            },
        );
        assert!(matches!(response, PluginResponse::Bool(true)));
        let state = host.state.lock().unwrap();
        assert_eq!(state.stored_records, vec!["DEMO".to_owned()]);
        assert_eq!(
            state.checks,
            vec![(
                CALLER.to_owned(),
                "DEMO".to_owned(),
                serde_json::json!(["a road", -7])
            )],
        );
        assert!(state.errors.is_empty());
    }

    #[test]
    fn an_entity_with_a_refused_record_is_not_written() {
        use crate::host::document::entities::Line;
        use crate::host::document::types::Vector3;
        let entity_with_record = |app: &str| {
            let mut line = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
            line.common
                .extended_data
                .upsert_record(ExtendedDataRecord::new(app));
            EntityType::Line(line)
        };

        let mut host = GateHost {
            document: Document::new(),
            state: Mutex::new(GateState::default()),
        };
        assert!(matches!(
            request(
                &mut host,
                CALLER,
                PluginRequest::UpdateEntity(entity_with_record("REFUSED"))
            ),
            PluginResponse::Bool(false)
        ));
        assert_eq!(host.state.lock().unwrap().stored_entities, 0);

        // The batch keeps one result per input entity; the refused one is
        // `false` and alone is not written.
        let entities = vec![
            entity_with_record("DEMO"),
            entity_with_record("REFUSED"),
            entity_with_record("DEMO"),
        ];
        assert!(matches!(
            request(&mut host, CALLER, PluginRequest::UpdateEntities(entities)),
            PluginResponse::Bools(ref results)
                if results == &vec![true, false, true]
        ));
        let state = host.state.lock().unwrap();
        assert_eq!(
            state.stored_entities, 2,
            "only the batch's two accepted entities are written"
        );
        assert_eq!(
            state
                .checks
                .iter()
                .map(|(plugin_id, app, _)| (plugin_id.as_str(), app.as_str()))
                .collect::<Vec<_>>(),
            vec![
                (CALLER, "REFUSED"),
                (CALLER, "DEMO"),
                (CALLER, "REFUSED"),
                (CALLER, "DEMO"),
            ],
            "every record is checked under the authenticated plugin id"
        );
        assert_eq!(state.errors.len(), 2);
    }

    #[test]
    fn an_entity_with_a_refused_record_is_not_added() {
        use crate::host::document::entities::Line;
        use crate::host::document::types::Vector3;
        let entity_with_record = |app: &str| {
            let mut line = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
            line.common
                .extended_data
                .upsert_record(ExtendedDataRecord::new(app));
            EntityType::Line(line)
        };

        let mut host = GateHost {
            document: Document::new(),
            state: Mutex::new(GateState::default()),
        };
        // A refused single add answers the null handle and adds nothing.
        assert!(matches!(
            request(
                &mut host,
                CALLER,
                PluginRequest::AddEntity(entity_with_record("REFUSED"))
            ),
            PluginResponse::Handle(handle) if handle == Handle::default()
        ));
        assert_eq!(host.state.lock().unwrap().added_entities, 0);

        // The batch keeps one handle per input entity; a refused entity's
        // handle is null and it alone is not added.
        let entities = vec![
            entity_with_record("DEMO"),
            entity_with_record("REFUSED"),
            entity_with_record("DEMO"),
        ];
        match request(&mut host, CALLER, PluginRequest::AddEntities(entities)) {
            PluginResponse::Handles(handles) => {
                assert_eq!(handles.len(), 3);
                assert!(!handles[0].is_null() && !handles[2].is_null(), "{handles:?}");
                assert!(handles[1].is_null(), "{handles:?}");
            }
            other => panic!("unexpected add_entities response: {other:?}"),
        }
        let state = host.state.lock().unwrap();
        assert_eq!(state.added_entities, 2, "only the accepted two are added");
        assert_eq!(state.errors.len(), 2, "one refusal per refused entity");
        assert_eq!(
            state.checks.len(),
            4,
            "the single refusal plus the batch's three records"
        );
    }

    #[test]
    fn a_transaction_with_a_refused_record_writes_nothing() {
        use crate::host::document::entities::Line;
        use crate::host::document::types::Vector3;
        let entity_with_record = |app: &str| {
            let mut line = Line::from_points(Vector3::ZERO, Vector3::new(1.0, 0.0, 0.0));
            line.common
                .extended_data
                .upsert_record(ExtendedDataRecord::new(app));
            EntityType::Line(line)
        };

        let mut host = GateHost {
            document: Document::new(),
            state: Mutex::new(GateState::default()),
        };
        // One refused entity refuses the whole transaction, and the reason is
        // on the host's error log.
        let entities = vec![
            entity_with_record("DEMO"),
            entity_with_record("REFUSED"),
        ];
        match request(
            &mut host,
            CALLER,
            PluginRequest::UpdateEntitiesTransaction {
                label: "gate".to_owned(),
                entities,
            },
        ) {
            PluginResponse::EntityTransactionResult(Err(reason)) => {
                assert!(reason.contains("nothing was written"), "{reason}");
            }
            other => panic!("unexpected transaction response: {other:?}"),
        }
        assert_eq!(host.state.lock().unwrap().transactions, 0);

        // A transaction whose every record passes runs as before.
        let entities = vec![
            entity_with_record("DEMO"),
            entity_with_record("DEMO"),
        ];
        assert!(matches!(
            request(
                &mut host,
                CALLER,
                PluginRequest::UpdateEntitiesTransaction {
                    label: "gate".to_owned(),
                    entities,
                },
            ),
            PluginResponse::EntityTransactionResult(Ok(()))
        ));
        let state = host.state.lock().unwrap();
        assert_eq!(state.transactions, 1);
        assert_eq!(state.errors.len(), 1, "the refused transaction's reason");
    }
}
