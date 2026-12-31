//! Out-of-process plugin runner logic.
//!
//! This module is used by the host when it spawns itself in runner mode
//! (`--ocs-plugin-runner <socket> <cdylib>`). Keeping the runner code inside
//! `ocs_plugin_api` means the host only needs to know the CLI contract, not the
//! internal plugin-loading and IPC details.
//!
//! Entry points and loops:
//!
//! - [`run`] — loads the cdylib with `libloading`, connects back to the host,
//!   and dispatches to either the V2/V3 loop or the V4 loop based on the plugin's
//!   declared API version.
//! - `run_v3` — synchronous request/response loop over [`crate::ipc::client::IpcClient`].
//! - `run_v4` — multiplexed frame loop over [`crate::ipc::v4::client::V4Client`];
//!   drains notifications and dispatches host requests.
//!
//! Panics inside plugin callbacks are caught by `catch_unwind` and converted to
//! error responses so a buggy plugin callback does not tear down the runner.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use crate::host::{BuiltinPlugin, CommandStep, HostNotification, InteractiveCommand};
use crate::ipc::client::{InteractiveRegistry, IpcClient, PluginHostApi};
use crate::ipc::protocol::{
    HostRequest, HostResponse, HostToPlugin, InteractiveEvent, PLUGIN_TOKEN_ENV, PluginToHost,
};
use crate::ipc::transport::{recv, send};
use crate::ipc::v4::client::{RunnerFrame, V4Client};
use crate::ribbon::owned::{OwnedEntityClasses, OwnedPluginManifest, OwnedRibbonGroup};

/// Bounds ONE notification-drain pass in `run_v4` (P1-20): callbacks run
/// inline on the runner's read loop, so a chain of slow panel actions used to
/// delay host requests for the whole queue length. The queue itself stays
/// count-bounded; the remainder waits for the next pass.
const DRAIN_WALL_BUDGET: std::time::Duration = std::time::Duration::from_millis(250);

/// Maximum interactive commands a command-less `PanelAction` fans out to
/// (P1-20): the whole registry was enumerated and each target received a
/// full clone of the event and value maps inline. Beyond the cap the
/// remainder is dropped with a loud notice — a plugin that needs broadcast
/// semantics for its panel actions registers its owning command id.
const MAX_PANEL_ACTION_TARGETS: usize = 16;

/// Entry point for the plugin runner child process.
///
/// Connects back to the host on `socket_name`, hands control to the v14+
/// cdylib's self-hosted `ocs_plugin_run` entry point, and exits with its code.
/// This function never returns normally; it exits the process on shutdown or
/// fatal error so the child does not fall through to the host's GUI main.
pub fn run(socket_name: &str, cdylib_path: &Path) -> Result<(), Box<dyn std::error::Error>> {
    eprintln!("[runner] starting for {cdylib_path:?} on {socket_name}");
    // Let the plugin locate its own installed cdylib (and sibling binaries/assets
    // like OCIDE or locales/). Preserve the original path set by `PluginProcess`
    // when the runner was given a temp shadow copy.
    if std::env::var_os("OCS_PLUGIN_CDYLIB_PATH").is_none() {
        std::env::set_var("OCS_PLUGIN_CDYLIB_PATH", cdylib_path.as_os_str());
    }
    // SAFETY: loading a plugin runs its code, which is what this process is
    // for: the host names the library the user installed, and the entry points
    // called are those `export_plugin!` emits.
    let code = unsafe { run_self_hosted(socket_name, cdylib_path)? };
    std::process::exit(code);
}

/// The runner loop for `plugin`. A plugin of API v14 and later calls it from
/// its own `ocs_plugin_run` (see `export_plugin!`), so the loop, the plugin and
/// every Rust type they share come from one build: the plugin's.
pub fn run_with_plugin(
    socket_name: &str,
    version: u32,
    mut plugin: Box<dyn BuiltinPlugin>,
) -> Result<(), Box<dyn std::error::Error>> {
    use crate::version_info::{SELF_HOSTED_API_VERSION, WIRE_SCHEMA_ENV, wire_schema};
    if plugin.codec_free() {
        crate::ipc::codec_free::declare();
    } else if version >= SELF_HOSTED_API_VERSION {
        if let Ok(host) = std::env::var(WIRE_SCHEMA_ENV) {
            if host != wire_schema() {
                return Err(format!(
                    "plugin reads codec types of wire schema {}, but the host writes {host}; \
                     rebuild the plugin against this host's ocs_plugin_api",
                    wire_schema()
                )
                .into());
            }
        }
    }
    let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));

    let token = match std::env::var(PLUGIN_TOKEN_ENV) {
        Ok(t) => t,
        Err(_) => {
            eprintln!("[runner] missing {PLUGIN_TOKEN_ENV}; exiting");
            std::process::exit(1);
        }
    };

    if version >= 4 {
        let client = V4Client::connect_handshake(socket_name, &token)?;
        if version >= 5 {
            invoke_on_load(&mut *plugin, &client, &interactive)?;
        }
        run_v4(&mut *plugin, &interactive, client, version)
    } else {
        let client = IpcClient::connect(socket_name)?;
        eprintln!("[runner] connected to host");
        client.send_handshake(&token)?;
        // V2/V3 plugins receive HostApi only during dispatch, so on_load is not
        // meaningful there; skip it to keep the old protocol unchanged.
        run_v3(&*plugin, &interactive, client)
    }
}

fn invoke_on_load(
    plugin: &mut dyn BuiltinPlugin,
    client: &V4Client,
    interactive: &InteractiveRegistry,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut proxy = client.plugin_host_api(0, interactive.clone());
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plugin.on_load(&mut proxy)))
        .map_err(|_| std::io::Error::other("plugin on_load() panicked"))?;
    Ok(())
}

fn run_v3(
    plugin: &dyn BuiltinPlugin,
    interactive: &InteractiveRegistry,
    client: IpcClient,
) -> Result<(), Box<dyn std::error::Error>> {
    loop {
        let msg: HostToPlugin = recv(&mut client.stream_ref())?;
        eprintln!("[runner] host -> runner: {msg:?}");
        match msg {
            HostToPlugin::Request(req) => {
                let resp = crate::ipc::codec_free::check_response(handle_host_request(
                    plugin,
                    interactive,
                    &client,
                    req,
                ));
                eprintln!("[runner] runner -> host: {resp:?}");
                send(&mut client.stream_ref(), &PluginToHost::Response(resp))?;
            }
            HostToPlugin::Response(_) => {
                eprintln!("[runner] unexpected HostToPlugin::Response");
            }
        }
    }
}

fn run_v4(
    plugin: &mut dyn BuiltinPlugin,
    interactive: &InteractiveRegistry,
    client: V4Client,
    api_version: u32,
) -> Result<(), Box<dyn std::error::Error>> {
    // API v13: the ChannelReady attach ack is sent AFTER the first fully
    // served request — at that point the manifest handshake is complete on
    // the host side GetManifest is the first request served, so the host has
    // pinned this process's real manifest id and the reader-thread ack
    // attaches under the right name. A pre-handshake ack would arrive while
    // the host still addresses the process by its empty placeholder id and
    // be ignored.
    let mut boot_acked = false;
    loop {
        // Drain any host notifications and dispatch them to the plugin's
        // state-only callback. Panics are caught so a bad callback does not
        // tear down the connection. One drain pass is bounded in wall time
        // (P1-20): an on_dialog_action / on_notification callback that loops
        // or stalls cannot monopolize the read loop and starve host requests;
        // the rest of the queue waits for the next pass (the queue itself is
        // count-bounded by the transport layer).
        let drain_deadline = std::time::Instant::now() + DRAIN_WALL_BUDGET;
        // Bounds BEFORE popping: the wall budget is what limits how much new
        // work this pass takes on. Evaluating it only after `try_recv` had popped
        // an item used to DROP that item without dispatching whenever a
        // preceding callback had already run the pass over budget — a silent
        // notification loss that the 2026-11-14 firetest diag round measured
        // at ~16 lost SelectionChangedV4 in one run.
        while std::time::Instant::now() < drain_deadline {
            let Some((command_id, notification)) = client.try_recv_notification() else {
                break;
            };
            if notification_api_version(&notification) > api_version {
                continue;
            }
            if let HostNotification::PanelAction {
                panel_id,
                control_id,
                action,
                value,
            } = &notification
            {
                let mut updates_to_send: Vec<(
                    String,
                    std::collections::HashMap<String, crate::dialog::DialogValue>,
                )> = Vec::new();
                if api_version >= 17 {
                    let mut registry = interactive.borrow_mut();
                    let mut target_ids: Vec<u64> = if let Some(cid) = command_id {
                        vec![cid]
                    } else {
                        registry.keys().copied().collect()
                    };
                    if target_ids.len() > MAX_PANEL_ACTION_TARGETS {
                        eprintln!(
                            "[runner] panel action fan-out to {} interactive commands exceeds \
                             the {MAX_PANEL_ACTION_TARGETS} budget; the remainder is dropped",
                            target_ids.len()
                        );
                        target_ids.truncate(MAX_PANEL_ACTION_TARGETS);
                    }
                    let (event_val, current_vals) = match value {
                        Some(crate::dialog::DialogValue::Fields(map)) => {
                            let mut map = map.clone();
                            let ev = map
                                .remove("__event_value__")
                                .or_else(|| map.get(control_id).cloned());
                            (ev, map)
                        }
                        other => (other.clone(), std::collections::HashMap::new()),
                    };
                    for cid in target_ids {
                        if let Some(cmd) = registry.get_mut(&cid) {
                            let event = crate::dialog::DialogEvent {
                                control_id: control_id.clone(),
                                action: action.clone(),
                                value: event_val.clone(),
                                current_values: current_vals.clone(),
                            };
                            if let Ok(crate::dialog::DialogActionResponse::UpdateValues(vals)) =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    cmd.on_dialog_action(event)
                                }))
                            {
                                updates_to_send.push((panel_id.clone(), vals));
                            }
                        }
                    }
                }
                let panel_id_owned = panel_id.clone();
                deliver_notification(plugin, &client, interactive, api_version, command_id, notification);
                if api_version >= 7 {
                    let mut registry = interactive.borrow_mut();
                    let mut target_ids: Vec<u64> = if let Some(cid) = command_id {
                        vec![cid]
                    } else {
                        registry.keys().copied().collect()
                    };
                    if target_ids.len() > MAX_PANEL_ACTION_TARGETS {
                        eprintln!(
                            "[runner] panel update fan-out to {} interactive commands exceeds \
                             the {MAX_PANEL_ACTION_TARGETS} budget; the remainder is dropped",
                            target_ids.len()
                        );
                        target_ids.truncate(MAX_PANEL_ACTION_TARGETS);
                    }
                    for cid in target_ids {
                        if let Some(cmd) = registry.get_mut(&cid) {
                            if let Ok(pending) =
                                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                    cmd.take_pending_panel_updates()
                                }))
                            {
                                updates_to_send.extend(pending);
                            }
                        }
                    }
                }
                if !updates_to_send.is_empty() {
                    let mut proxy = client.plugin_host_api(0, interactive.clone());
                    for (target_id, vals) in updates_to_send {
                        let id_to_use = if target_id.is_empty() {
                            panel_id_owned.as_str()
                        } else {
                            target_id.as_str()
                        };
                        let _ = crate::host::HostApi::update_panel(&mut proxy, id_to_use, vals);
                    }
                }
                continue;
            }
            // API v15: a quad panel pick routes to the dedicated callback —
            // the v11 custom-grip vtable gate applies (`BuiltinPlugin::
            // on_quad_action` has no slot in an older cdylib's vtable), so an
            // older plugin never sees the variant at all. The proxy context
            // is the same shape `Dispatch` serves with (tab 0, requests are
            // tab-agnostic unless the plugin scopes them itself).
            if api_version >= 15 {
                if let HostNotification::QuadAction {
                    panel_id,
                    control_id,
                    handles,
                    type_keys,
                    pick_point,
                } = &notification
                {
                    let mut proxy = client.plugin_host_api(0, interactive.clone());
                    let delivered = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let type_keys: Vec<&str> = type_keys.iter().map(String::as_str).collect();
                        plugin.on_quad_action(
                            &mut proxy,
                            panel_id,
                            control_id,
                            handles,
                            &type_keys,
                            *pick_point,
                        );
                    }));
                    if delivered.is_err() {
                        eprintln!("[plugin] on_quad_action panicked (ignored)");
                    }
                    continue;
                }
            }
            deliver_notification(plugin, &client, interactive, api_version, command_id, notification);
        }

        match client.recv_runner_frame_timeout(std::time::Duration::from_millis(50)) {
            Ok(RunnerFrame::Request { id, payload }) => {
                if let Some(resp) = handle_host_request_v4(
                    &mut *plugin,
                    interactive,
                    &client,
                    id,
                    api_version,
                    payload,
                ) {
                    client.send_response(id, crate::ipc::codec_free::check_response(resp))?;
                    // API v13: the notification subscription is verifiably
                    // live — a request has been fully served, so the loop is
                    // draining and the host knows this process's id. The host
                    // defers a process's boot-window broadcasts until this
                    // ack (and flushes them then): a fresh boot's
                    // notifications can never race the runner's startup.
                    if !boot_acked {
                        boot_acked = true;
                        client.notify_plugin(None, crate::host::PluginNotification::ChannelReady);
                    }
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    Ok(())
}

/// Hand a notification to the plugin. A plugin of API v65 or newer receives
/// it with a request path of the drawing it names; an older plugin without
/// one. Either callback's panic is contained.
fn deliver_notification(
    plugin: &mut dyn BuiltinPlugin,
    client: &V4Client,
    interactive: &InteractiveRegistry,
    api_version: u32,
    command_id: Option<u64>,
    notification: HostNotification,
) {
    if api_version >= 65 {
        let mut proxy = client.plugin_host_api_for_tab(notification.tab(), interactive.clone());
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            plugin.on_notification_with_host(&mut proxy, command_id, notification)
        }));
    } else {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            plugin.on_notification(command_id, notification)
        }));
    }
}

/// The API version that added a notification variant. A cdylib built against
/// an older API has no such variant in its enum, so handing it one would be
/// undefined behaviour; the runner drops it instead.
fn notification_api_version(notification: &crate::host::HostNotification) -> u32 {
    use crate::host::HostNotification as N;
    match notification {
        N::QuadAction { .. } => 15,
        N::SelectionChangedDigest { .. } => 22,
        N::DocumentChangedRegions { .. } => 13,
        N::DocumentChangedDelta { .. } => 27,
        N::PanelSurfaceEvent { .. } => 29,
        // EntityActivated is a v53 addition; the gate keeps it from a runner
        // whose declared version predates the enum that holds the variant.
        N::EntityActivated { .. } => 53,
        N::MapTilesWanted { .. } => 105,
        N::TabActivated { .. } => 65,
        N::PlotWaits { .. } => 110,
        N::SelectionPropertyEdited { .. } => 88,
        N::LayersChanged { .. } => 111,
        N::DocumentOpened { .. } => 9,
        N::CommandStateChanged { .. } | N::DrawingChanged { .. } => 7,
        N::DocumentChangedV4 { .. }
        | N::DocumentTabClosed { .. }
        | N::SelectionChangedV4 { .. } => 4,
        _ => 0,
    }
}

/// `on_dialog_action` of the interactive command `command_id`; `None` when the
/// plugin predates API v17, the command is gone, or it panics.
fn run_dialog_action(
    interactive: &InteractiveRegistry,
    command_id: u64,
    event: crate::dialog::DialogEvent,
    api_version: u32,
) -> crate::dialog::DialogActionResponse {
    if api_version < 17 {
        return crate::dialog::DialogActionResponse::None;
    }
    let mut registry = interactive.borrow_mut();
    registry
        .get_mut(&command_id)
        .and_then(|cmd| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cmd.on_dialog_action(event)))
                .ok()
        })
        .unwrap_or(crate::dialog::DialogActionResponse::None)
}

/// `on_undo_step` of the interactive command `command_id` (API v24): `None`
/// when the plugin predates the slot, the command is gone, declines, or
/// panics. A step that ends the command releases it, as for an input event.
fn run_undo_step(
    interactive: &InteractiveRegistry,
    command_id: u64,
    api_version: u32,
) -> Option<Box<CommandStep>> {
    // A cdylib built against API v23 or older has no slot for this method.
    if api_version < 24 {
        return None;
    }
    let step = {
        let mut registry = interactive.borrow_mut();
        let cmd = registry.get_mut(&command_id)?;
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cmd.on_undo_step()))
            .ok()
            .flatten()?
    };
    if matches!(
        step,
        CommandStep::Done
            | CommandStep::Cancel
            | CommandStep::CommitAndEnd(_)
            | CommandStep::CommitManyAndEnd(_)
    ) {
        interactive.borrow_mut().remove(&command_id);
    }
    Some(Box::new(step))
}

/// The answer to `GetDraftingBase`: the command's declared base, `None` for
/// a cdylib built before API v71 (its vtable has no slot for the method).
fn drafting_base_answer(
    interactive: &InteractiveRegistry,
    command_id: u64,
    api_version: u32,
) -> HostResponse {
    if api_version < 71 {
        return HostResponse::DraftingBase(None);
    }
    let registry = interactive.borrow();
    let Some(cmd) = registry.get(&command_id) else {
        return HostResponse::Error(format!("unknown interactive command {command_id}"));
    };
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cmd.drafting_base())) {
        Ok(base) => HostResponse::DraftingBase(base),
        Err(_) => HostResponse::Error("drafting_base() panicked".to_string()),
    }
}

fn handle_host_request(
    plugin: &dyn BuiltinPlugin,
    interactive: &InteractiveRegistry,
    client: &IpcClient,
    req: HostRequest,
) -> HostResponse {
    match req {
        HostRequest::GetManifest => {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plugin.manifest())) {
                Ok(m) => HostResponse::Manifest(m.into()),
                Err(_) => HostResponse::Error("plugin manifest() panicked".to_string()),
            }
        }
        HostRequest::GetRibbon => {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plugin.ribbon())) {
                Ok(groups) => HostResponse::Ribbon(
                    groups
                        .ribbon_groups()
                        .iter()
                        .map(OwnedRibbonGroup::from)
                        .collect(),
                ),
                Err(_) => HostResponse::Error("plugin ribbon() panicked".to_string()),
            }
        }
        HostRequest::Dispatch { cmd } => {
            // The host supplies the active tab index as part of the dispatch
            // context. We cache it inside PluginHostApi.
            let mut proxy = PluginHostApi::new(client.clone(), 0, interactive.clone());
            let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                plugin.dispatch(&mut proxy, &cmd)
            }));
            match handled {
                Ok(b) => HostResponse::Bool(b),
                Err(_) => HostResponse::Error("plugin dispatch panicked".to_string()),
            }
        }
        HostRequest::InteractiveEvent { command_id, event } => {
            if matches!(event, InteractiveEvent::Cancel) {
                interactive.borrow_mut().remove(&command_id);
                return HostResponse::CommandStep(Box::new(CommandStep::Cancel));
            }
            let (step, done) = {
                let mut registry = interactive.borrow_mut();
                let Some(cmd) = registry.get_mut(&command_id) else {
                    return HostResponse::Error(format!(
                        "unknown interactive command {command_id}"
                    ));
                };
                let cmd_ref: &mut dyn InteractiveCommand = cmd.as_mut();
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match event {
                    InteractiveEvent::Point(pt) => cmd_ref.on_point(pt),
                    InteractiveEvent::Enter => cmd_ref.on_enter(),
                    InteractiveEvent::ObjectPick { handle, pt } => {
                        cmd_ref.on_object_pick(handle, pt)
                    }
                    // API v52: the host sends the reference answer only to
                    // plugins whose manifest declares v52 or newer, so an
                    // older cdylib's trait object is never touched past its
                    // vtable.
                    InteractiveEvent::ObjectPickRef(pick) => {
                        if plugin.manifest().api_version.major >= 52 {
                            cmd_ref.on_object_pick_ref(pick)
                        } else {
                            CommandStep::Cancel
                        }
                    }
                    InteractiveEvent::SelectionComplete(handles) => {
                        cmd_ref.on_selection_complete(handles)
                    }
                    InteractiveEvent::Cancel => CommandStep::Cancel,
                    InteractiveEvent::DialogResponse(res) => cmd_ref.on_dialog_response(res),
                    InteractiveEvent::TextInput(_) => CommandStep::NeedPoint,
                }));
                match res {
                    Ok(s) => {
                        let is_done = matches!(
                            s,
                            CommandStep::Done
                                | CommandStep::Cancel
                                | CommandStep::Dispatch(_)
                                | CommandStep::CommitAndEnd(_)
                                | CommandStep::CommitManyAndEnd(_)
                        );
                        (Ok(s), is_done)
                    }
                    Err(_) => (Err(()), true),
                }
            };
            if done {
                interactive.borrow_mut().remove(&command_id);
            }
            match step {
                Ok(s) => HostResponse::CommandStep(Box::new(s)),
                Err(_) => HostResponse::Error("interactive command panicked".to_string()),
            }
        }
        HostRequest::DropInteractive { command_id } => {
            interactive.borrow_mut().remove(&command_id);
            HostResponse::Bool(true)
        }
        HostRequest::GetPrompt { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cmd.prompt()))
                })
            };
            match result {
                Some(Ok(s)) => HostResponse::Text(s),
                Some(Err(_)) => HostResponse::Error("prompt() panicked".to_string()),
                None => HostResponse::Error(format!("unknown interactive command {command_id}")),
            }
        }
        HostRequest::NeedsEntityPick { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cmd.needs_object_pick()
                    }))
                })
            };
            match result {
                Some(Ok(b)) => HostResponse::Bool(b),
                Some(Err(_)) => HostResponse::Error("needs_object_pick() panicked".to_string()),
                None => HostResponse::Error(format!("unknown interactive command {command_id}")),
            }
        }
        HostRequest::IsSelectionGathering { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cmd.is_selection_gathering()
                    }))
                })
            };
            match result {
                Some(Ok(b)) => HostResponse::Bool(b),
                Some(Err(_)) => {
                    HostResponse::Error("is_selection_gathering() panicked".to_string())
                }
                None => HostResponse::Error(format!("unknown interactive command {command_id}")),
            }
        }
        HostRequest::AcceptsDragSelection { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cmd.accepts_drag_selection()
                    }))
                })
            };
            match result {
                Some(Ok(b)) => HostResponse::Bool(b),
                Some(Err(_)) => {
                    HostResponse::Error("accepts_drag_selection() panicked".to_string())
                }
                None => HostResponse::Error(format!("unknown interactive command {command_id}")),
            }
        }
        HostRequest::SelectionRejectsLockedLayers { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cmd.selection_rejects_locked_layers()
                    }))
                })
            };
            match result {
                Some(Ok(b)) => HostResponse::Bool(b),
                Some(Err(_)) => {
                    HostResponse::Error("selection_rejects_locked_layers() panicked".to_string())
                }
                None => HostResponse::Error(format!("unknown interactive command {command_id}")),
            }
        }
        HostRequest::CursorMove { command_id, pt } => {
            let result = {
                let mut registry = interactive.borrow_mut();
                registry.get_mut(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cmd.on_cursor_move(pt)
                    }))
                })
            };
            match result {
                Some(Ok(wires)) => HostResponse::PreviewWires(wires),
                Some(Err(_)) => HostResponse::PreviewWires(Vec::new()),
                None => HostResponse::PreviewWires(Vec::new()),
            }
        }
        HostRequest::GetModalDialog { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).and_then(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cmd.modal_dialog()))
                        .ok()
                        .flatten()
                })
            };
            HostResponse::ModalDialog(result)
        }
        HostRequest::DialogAction { .. } => {
            HostResponse::DialogAction(crate::dialog::DialogActionResponse::None)
        }
        // The V3 path serves plugins far older than v24.
        HostRequest::UndoStep { .. } => HostResponse::UndoStep(None),
        HostRequest::ListTools => HostResponse::Tools(Vec::new()),
        HostRequest::GetRibbonTabs => HostResponse::RibbonTabs(Vec::new()),
        HostRequest::GetDeclarations => HostResponse::Declarations(None),
        HostRequest::DoubleClick { .. } | HostRequest::ContextMenu { .. } => {
            HostResponse::Bool(false)
        }
        HostRequest::RegionInfo { .. } => HostResponse::RegionInfo(None),
        HostRequest::DecodeRegion { .. } => {
            HostResponse::Error("region decoders require the V4 protocol".to_string())
        }
        HostRequest::GetRibbonTitle => HostResponse::Text(String::new()),
        HostRequest::CallTool { .. } => {
            HostResponse::Error("AI tools require the V4 protocol".to_string())
        }
        HostRequest::GetInputKind { .. } => {
            HostResponse::InputKind(crate::host::InteractiveInputKind::Point)
        }
        HostRequest::GetDraftingBase { .. } => HostResponse::DraftingBase(None),
        HostRequest::SheetSetups { .. } | HostRequest::SheetsMade { .. } => {
            HostResponse::Error("sheet setups require the V4 protocol".to_string())
        }
        HostRequest::ExecuteCode { .. } => {
            HostResponse::Error("ExecuteCode requires V4 protocol".to_string())
        }
        HostRequest::CustomGripEvent { .. } => {
            HostResponse::Error("custom grips require the V4 protocol".to_string())
        }
        HostRequest::Shutdown => {
            // Return a positive Ack so the host knows we received the request.
            // run_v3 will then observe the closed stream, break its loop, and
            // return, allowing the plugin object to be dropped and clean up
            // spawned child processes before the runner process exits.
            HostResponse::Bool(true)
        }
    }
}

/// Write a region decoder's RGBA rows into the file the host created for
/// them (API v66): it holds exactly `out.0 × out.1 × 4` bytes.
pub(crate) fn write_region_pixels(path: &str, out: (u32, u32), rgba: &[u8]) -> Result<(), String> {
    let expected = u64::from(out.0) * u64::from(out.1) * 4;
    if rgba.len() as u64 != expected {
        return Err(format!(
            "decode_region returned {} bytes for {}×{} RGBA pixels ({expected} expected)",
            rgba.len(),
            out.0,
            out.1
        ));
    }
    let file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| format!("region pixels {path}: {error}"))?;
    let length = file
        .metadata()
        .map_err(|error| format!("region pixels {path}: {error}"))?
        .len();
    if length != expected {
        return Err(format!(
            "region pixels {path}: {length} bytes, {expected} expected"
        ));
    }
    if expected == 0 {
        return Ok(());
    }
    // SAFETY: the host created the file for this request alone and reads it
    // only after the runner answers, so nothing else maps or resizes it while
    // this mapping lives.
    let mut map = unsafe { memmap2::MmapMut::map_mut(&file) }
        .map_err(|error| format!("region pixels {path}: {error}"))?;
    map.copy_from_slice(rgba);
    map.flush()
        .map_err(|error| format!("region pixels {path}: {error}"))
}

/// The answer to a sheet setup call (API v108): what `call` gives for the
/// JSON text `request`. An older plugin is not called, and a panic of the
/// plugin is an error.
fn sheet_setup_answer(
    api_version: u32,
    request: &str,
    call: impl FnOnce(&serde_json::Value) -> Result<String, String>,
) -> HostResponse {
    if api_version < 108 {
        return HostResponse::ToolResult(Err(
            "the plugin predates sheet setups (API v108)".to_string()
        ));
    }
    let answer = serde_json::from_str(request)
        .map_err(|error| format!("sheet setup request: {error}"))
        .and_then(|request| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(&request)))
                .unwrap_or_else(|_| Err("the plugin panicked".to_string()))
        });
    HostResponse::ToolResult(answer)
}

fn handle_host_request_v4(
    plugin: &mut dyn BuiltinPlugin,
    interactive: &InteractiveRegistry,
    client: &V4Client,
    id: u64,
    api_version: u32,
    req: HostRequest,
) -> Option<HostResponse> {
    match req {
        HostRequest::GetManifest => {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plugin.manifest())) {
                Ok(m) => {
                    let mut manifest = OwnedPluginManifest::from(m);
                    // API v10: fold the plugin's entity-class declarations into
                    // the registered manifest. The call is guarded by the ABI
                    // version the cdylib was actually built against (the
                    // exported symbol, not the manifest's claim): an older
                    // cdylib's vtable predates the slot, so touching it would
                    // be undefined behavior. Its entities simply keep their
                    // native type names.
                    if api_version >= 10 {
                        let classes =
                            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                                plugin.entity_classes()
                            }));
                        manifest.entity_classes = match classes {
                            Ok(classes) => classes.map(OwnedEntityClasses::from),
                            Err(_) => {
                                return Some(HostResponse::Error(
                                    "plugin entity_classes() panicked".to_string(),
                                ));
                            }
                        };
                    }
                    Some(HostResponse::Manifest(manifest))
                }
                Err(_) => Some(HostResponse::Error(
                    "plugin manifest() panicked".to_string(),
                )),
            }
        }
        HostRequest::GetRibbon => {
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plugin.ribbon())) {
                Ok(groups) => Some(HostResponse::Ribbon(
                    groups
                        .ribbon_groups()
                        .iter()
                        .map(OwnedRibbonGroup::from)
                        .collect(),
                )),
                Err(_) => Some(HostResponse::Error("plugin ribbon() panicked".to_string())),
            }
        }
        HostRequest::Dispatch { cmd } => {
            let mut proxy = client.plugin_host_api(0, interactive.clone());
            let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                plugin.dispatch(&mut proxy, &cmd)
            }));
            match handled {
                Ok(b) => Some(HostResponse::Bool(b)),
                Err(_) => Some(HostResponse::Error("plugin dispatch panicked".to_string())),
            }
        }
        HostRequest::InteractiveEvent { command_id, event } => {
            if matches!(event, InteractiveEvent::Cancel) {
                interactive.borrow_mut().remove(&command_id);
                return Some(HostResponse::CommandStep(Box::new(CommandStep::Cancel)));
            }
            let (step, done) = {
                let mut registry = interactive.borrow_mut();
                let Some(cmd) = registry.get_mut(&command_id) else {
                    return Some(HostResponse::Error(format!(
                        "unknown interactive command {command_id}"
                    )));
                };
                let cmd_ref: &mut dyn InteractiveCommand = cmd.as_mut();
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match event {
                    InteractiveEvent::Point(pt) => cmd_ref.on_point(pt),
                    InteractiveEvent::Enter => cmd_ref.on_enter(),
                    InteractiveEvent::ObjectPick { handle, pt } => {
                        cmd_ref.on_object_pick(handle, pt)
                    }
                    // API v52: the reference pick reaches only plugins whose
                    // manifest declares v52 or newer; a lower declaration
                    // keeps the legacy pick (the default declines).
                    InteractiveEvent::ObjectPickRef(pick) => {
                        if api_version >= 52 {
                            cmd_ref.on_object_pick_ref(pick)
                        } else {
                            CommandStep::Cancel
                        }
                    }
                    InteractiveEvent::SelectionComplete(handles) => {
                        cmd_ref.on_selection_complete(handles)
                    }
                    InteractiveEvent::Cancel => CommandStep::Cancel,
                    InteractiveEvent::DialogResponse(res) => cmd_ref.on_dialog_response(res),
                    InteractiveEvent::TextInput(text) => {
                        if api_version >= 28 {
                            cmd_ref.on_text_input(&text)
                        } else {
                            CommandStep::NeedPoint
                        }
                    }
                }));
                match res {
                    Ok(s) => {
                        let is_done = matches!(
                            s,
                            CommandStep::Done
                                | CommandStep::Cancel
                                | CommandStep::Dispatch(_)
                                | CommandStep::CommitAndEnd(_)
                                | CommandStep::CommitManyAndEnd(_)
                        );
                        (Ok(s), is_done)
                    }
                    Err(_) => (Err(()), true),
                }
            };
            if done {
                interactive.borrow_mut().remove(&command_id);
            }
            match step {
                Ok(s) => Some(HostResponse::CommandStep(Box::new(s))),
                Err(_) => Some(HostResponse::Error(
                    "interactive command panicked".to_string(),
                )),
            }
        }
        HostRequest::DropInteractive { command_id } => {
            interactive.borrow_mut().remove(&command_id);
            Some(HostResponse::Bool(true))
        }
        HostRequest::GetPrompt { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cmd.prompt()))
                })
            };
            match result {
                Some(Ok(s)) => Some(HostResponse::Text(s)),
                Some(Err(_)) => Some(HostResponse::Error("prompt() panicked".to_string())),
                None => Some(HostResponse::Error(format!(
                    "unknown interactive command {command_id}"
                ))),
            }
        }
        HostRequest::NeedsEntityPick { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cmd.needs_object_pick()
                    }))
                })
            };
            match result {
                Some(Ok(b)) => Some(HostResponse::Bool(b)),
                Some(Err(_)) => Some(HostResponse::Error(
                    "needs_object_pick() panicked".to_string(),
                )),
                None => Some(HostResponse::Error(format!(
                    "unknown interactive command {command_id}"
                ))),
            }
        }
        HostRequest::IsSelectionGathering { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cmd.is_selection_gathering()
                    }))
                })
            };
            match result {
                Some(Ok(b)) => Some(HostResponse::Bool(b)),
                Some(Err(_)) => Some(HostResponse::Error(
                    "is_selection_gathering() panicked".to_string(),
                )),
                None => Some(HostResponse::Error(format!(
                    "unknown interactive command {command_id}"
                ))),
            }
        }
        HostRequest::AcceptsDragSelection { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cmd.accepts_drag_selection()
                    }))
                })
            };
            match result {
                Some(Ok(b)) => Some(HostResponse::Bool(b)),
                Some(Err(_)) => Some(HostResponse::Error(
                    "accepts_drag_selection() panicked".to_string(),
                )),
                None => Some(HostResponse::Error(format!(
                    "unknown interactive command {command_id}"
                ))),
            }
        }
        HostRequest::SelectionRejectsLockedLayers { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cmd.selection_rejects_locked_layers()
                    }))
                })
            };
            match result {
                Some(Ok(b)) => Some(HostResponse::Bool(b)),
                Some(Err(_)) => Some(HostResponse::Error(
                    "selection_rejects_locked_layers() panicked".to_string(),
                )),
                None => Some(HostResponse::Error(format!(
                    "unknown interactive command {command_id}"
                ))),
            }
        }
        HostRequest::CursorMove { command_id, pt } => {
            let result = {
                let mut registry = interactive.borrow_mut();
                registry.get_mut(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cmd.on_cursor_move(pt)
                    }))
                })
            };
            match result {
                Some(Ok(wires)) => Some(HostResponse::PreviewWires(wires)),
                Some(Err(_)) => Some(HostResponse::PreviewWires(Vec::new())),
                None => Some(HostResponse::PreviewWires(Vec::new())),
            }
        }
        HostRequest::GetModalDialog { command_id } => {
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).and_then(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cmd.modal_dialog()))
                        .ok()
                        .flatten()
                })
            };
            Some(HostResponse::ModalDialog(result))
        }
        HostRequest::DialogAction { command_id, event } => Some(HostResponse::DialogAction(
            run_dialog_action(interactive, command_id, event, api_version),
        )),
        HostRequest::UndoStep { command_id } => Some(HostResponse::UndoStep(run_undo_step(
            interactive,
            command_id,
            api_version,
        ))),
        // API v31 gate: an older cdylib's vtable has no `ribbon_tabs` slot.
        HostRequest::GetRibbonTabs => {
            if api_version < 31 {
                return Some(HostResponse::RibbonTabs(Vec::new()));
            }
            Some(
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    plugin.ribbon_tabs()
                })) {
                    Ok(tabs) => HostResponse::RibbonTabs(tabs.iter().map(Into::into).collect()),
                    Err(_) => HostResponse::Error("plugin ribbon_tabs() panicked".to_string()),
                },
            )
        }
        // API v47 gate: an older cdylib's vtable has no `declarations` slot.
        HostRequest::GetDeclarations => {
            if api_version < 47 {
                return Some(HostResponse::Declarations(None));
            }
            Some(
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    plugin.declarations()
                })) {
                    Ok(text) => {
                        HostResponse::Declarations(text.map(|text| text.to_owned()))
                    }
                    Err(_) => HostResponse::Error("plugin declarations() panicked".to_string()),
                },
            )
        }
        // API v34 gate: older plugins keep their manifest name on the tab.
        HostRequest::GetRibbonTitle => {
            if api_version < 34 {
                return Some(HostResponse::Text(String::new()));
            }
            Some(
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    plugin.ribbon().title().to_string()
                })) {
                    Ok(title) => HostResponse::Text(title),
                    Err(_) => HostResponse::Error("plugin ribbon() panicked".to_string()),
                },
            )
        }
        // API v25 gate: an older cdylib's vtable has neither slot.
        HostRequest::ListTools => {
            if api_version < 25 {
                return Some(HostResponse::Tools(Vec::new()));
            }
            Some(
                match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| plugin.tools())) {
                    Ok(tools) => HostResponse::Tools(tools),
                    Err(_) => HostResponse::Error("plugin tools() panicked".to_string()),
                },
            )
        }
        HostRequest::CallTool {
            tab_index,
            name,
            arguments,
        } => {
            if api_version < 25 {
                return Some(HostResponse::ToolResult(Err(
                    "the plugin predates AI tools (API v25)".to_string(),
                )));
            }
            let mut proxy = client.plugin_host_api(tab_index, interactive.clone());
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                plugin.call_tool(&mut proxy, &name, &arguments)
            }));
            Some(HostResponse::ToolResult(result.unwrap_or_else(|_| {
                Err(format!("plugin tool '{name}' panicked"))
            })))
        }
        // API v53 gate: an older cdylib's vtable has no `on_double_click`
        // slot. A panic counts as not handled: the host opens its own editor.
        HostRequest::DoubleClick {
            tab_index,
            handle,
            point,
        } => {
            if api_version < 53 {
                return Some(HostResponse::Bool(false));
            }
            let mut proxy = client.plugin_host_api(tab_index, interactive.clone());
            let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                plugin.on_double_click(&mut proxy, handle, point)
            }));
            Some(HostResponse::Bool(handled.unwrap_or(false)))
        }
        // API v53 gate, as for the double-click: a panic counts as not
        // handled.
        HostRequest::ContextMenu {
            tab_index,
            id,
            handles,
        } => {
            if api_version < 53 {
                return Some(HostResponse::Bool(false));
            }
            let mut proxy = client.plugin_host_api(tab_index, interactive.clone());
            let handled = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                plugin.on_context_menu(&mut proxy, &id, &handles)
            }));
            Some(HostResponse::Bool(handled.unwrap_or(false)))
        }
        // API v66 gate: an older cdylib's vtable has no region slots. A panic
        // counts as not reading the file.
        HostRequest::RegionInfo { path } => {
            if api_version < 66 {
                return Some(HostResponse::RegionInfo(None));
            }
            let info = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                plugin.region_info(&path)
            }));
            Some(HostResponse::RegionInfo(info.unwrap_or(None)))
        }
        HostRequest::DecodeRegion {
            path,
            rect,
            out,
            pixels,
        } => {
            if api_version < 66 {
                return Some(HostResponse::Error(
                    "the plugin predates region decoders (API v66)".to_string(),
                ));
            }
            let decoded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                plugin.decode_region(&path, rect, out)
            }))
            .unwrap_or_else(|_| Err(format!("plugin decode_region panicked on {path}")));
            Some(match decoded.and_then(|rgba| write_region_pixels(&pixels, out, &rgba)) {
                Ok(()) => HostResponse::Bool(true),
                Err(error) => HostResponse::Error(error),
            })
        }
        // API v108 gate: an older cdylib's vtable has no sheet setup slots.
        HostRequest::SheetSetups { tab_index, request } => {
            let mut proxy = client.plugin_host_api(tab_index, interactive.clone());
            Some(sheet_setup_answer(api_version, &request, |request| {
                plugin
                    .sheet_setups(&mut proxy, request)
                    .map(|found| found.to_string())
            }))
        }
        HostRequest::SheetsMade { tab_index, request } => {
            let mut proxy = client.plugin_host_api(tab_index, interactive.clone());
            Some(sheet_setup_answer(api_version, &request, |request| {
                plugin
                    .on_sheets_made(&mut proxy, request)
                    .map(|()| String::new())
            }))
        }
        HostRequest::GetDraftingBase { command_id } => {
            Some(drafting_base_answer(interactive, command_id, api_version))
        }
        HostRequest::GetInputKind { command_id } => {
            if api_version < 28 {
                return Some(HostResponse::InputKind(
                    crate::host::InteractiveInputKind::Point,
                ));
            }
            let result = {
                let registry = interactive.borrow();
                registry.get(&command_id).map(|cmd| {
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| cmd.input_kind()))
                })
            };
            match result {
                Some(Ok(kind)) => Some(HostResponse::InputKind(kind)),
                Some(Err(_)) => Some(HostResponse::Error("input_kind() panicked".to_string())),
                None => Some(HostResponse::Error(format!(
                    "unknown interactive command {command_id}"
                ))),
            }
        }
        HostRequest::ExecuteCode {
            command_id,
            source,
            code,
            tab_index,
        } => {
            let mut proxy = client.plugin_host_api(tab_index, interactive.clone());
            let respond = client.execute_code_responder(id);
            let started = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                plugin.start_execute_code(&mut proxy, command_id, &code, source, respond)
            }));
            match started {
                Ok(true) => None,
                Ok(false) => Some(HostResponse::Error(
                    "plugin does not support code execution".to_string(),
                )),
                Err(_) => Some(HostResponse::Error(
                    "plugin start_execute_code panicked".to_string(),
                )),
            }
        }
        HostRequest::CustomGripEvent { tab_index, event } => {
            // API v11 gate: a cdylib compiled against API v10 or older has a
            // BuiltinPlugin vtable without this slot — never call it (same
            // rule as entity_classes). The grip was declared by this plugin,
            // so the empty response simply keeps its preview as-is.
            if api_version < 11 {
                return Some(HostResponse::CustomGrip(Default::default()));
            }
            // A full HostApi proxy: the settle phase may write (possibly
            // nested requests, served inline by the host) inside the
            // plugin's own undo scope.
            let mut proxy = client.plugin_host_api(tab_index, interactive.clone());
            let guarded = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                plugin.on_custom_grip_event(&mut proxy, event)
            }));
            match guarded {
                Ok(mut resp) => {
                    // A v11 cdylib's response has no `live_entities` slot:
                    // what sits there is not a Vec, so never read or drop it.
                    if api_version < 12 {
                        std::mem::forget(std::mem::take(&mut resp.live_entities));
                    }
                    Some(HostResponse::CustomGrip(resp))
                }
                Err(_) => Some(HostResponse::Error(
                    "plugin on_custom_grip_event panicked".to_string(),
                )),
            }
        }
        HostRequest::Shutdown => {
            // Return a positive Ack so the host knows we received the request.
            // run_v4 will then observe the closed V4 writer, break its loop,
            // and return, allowing the plugin object to be dropped and clean up
            // spawned child processes before the runner process exits.
            Some(HostResponse::Bool(true))
        }
    }
}

/// Hands a v14+ plugin the whole runner through its C entry point and returns
/// its exit code. Pre-v14 plugins are rejected before reading any Rust trait
/// objects across cdylib boundaries.
unsafe fn run_self_hosted(
    socket_name: &str,
    path: &Path,
) -> Result<i32, Box<dyn std::error::Error>> {
    let lib = libloading::Library::new(path)?;
    let version: libloading::Symbol<extern "C" fn() -> u32> = lib
        .get(b"ocs_plugin_api_version")
        .map_err(|_| "missing ocs_plugin_api_version symbol")?;
    let v = version();
    if v < crate::version_info::SELF_HOSTED_API_VERSION {
        return Err(format!(
            "the library was built with API version {v}, older than the self-hosted runner \
             (v{}); rebuild the plugin against the current ocs_plugin_api",
            crate::version_info::SELF_HOSTED_API_VERSION
        )
        .into());
    }
    if !crate::host_accepts_plugin_version(v) {
        return Err(format!(
            "API version {v} is incompatible (host supports {}-{})",
            crate::API_VERSION_MIN_SUPPORTED,
            crate::effective_max_api_version()
        )
        .into());
    }
    let run: libloading::Symbol<extern "C" fn(*const std::os::raw::c_char) -> i32> = lib
        .get(b"ocs_plugin_run")
        .map_err(|_| "missing ocs_plugin_run symbol")?;
    let socket = std::ffi::CString::new(socket_name)?;
    let code = run(socket.as_ptr());
    // The plugin's code may still run on its threads until the process exits.
    let _ = std::mem::ManuallyDrop::new(lib);
    Ok(code)
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::thread;

    use interprocess::local_socket::{
        GenericNamespaced, ListenerOptions, Stream, ToNsName,
        traits::{Listener, Stream as StreamTrait},
    };

    use super::*;
    use crate::host::{BuiltinPlugin, CommandSource, HostApi};
    use crate::ipc::protocol::HostRequest;
    use crate::ipc::v4::client::V4Client;
    use crate::manifest::{ApiVersion, PluginManifest};
    use crate::ribbon::{CadModule, RibbonGroup};
    use crate::test_lock::ENV_LOCK;

    static TEST_MANIFEST: PluginManifest = PluginManifest {
        id: "test.repl",
        name: "Test REPL",
        version: "0.1.0",
        description: "test",
        api_version: ApiVersion { major: 4 },
        ribbon_order: 0,
        xdata_apps: &[],
        command_prefixes: &[],
    };

    struct EmptyModule;
    impl CadModule for EmptyModule {
        fn id(&self) -> &'static str {
            "test.repl"
        }
        fn title(&self) -> &'static str {
            "Test"
        }
        fn ribbon_groups(&self) -> &[RibbonGroup] {
            &[]
        }
    }

    struct UnsupportedReplPlugin;
    impl BuiltinPlugin for UnsupportedReplPlugin {
        fn manifest(&self) -> &'static PluginManifest {
            &TEST_MANIFEST
        }
        fn ribbon(&self) -> Box<dyn CadModule> {
            Box::new(EmptyModule)
        }
        fn dispatch(&self, _host: &mut dyn HostApi, _cmd: &str) -> bool {
            false
        }
    }

    fn unique_socket_name() -> String {
        static COUNTER: AtomicU64 = AtomicU64::new(0);
        let n = COUNTER.fetch_add(1, Ordering::Relaxed);
        format!("ocs_plugin_runner_test_{}_{}", std::process::id(), n)
    }

    fn connect_pair() -> (Stream, Stream) {
        let name = unique_socket_name();
        let name_ref = name
            .clone()
            .to_ns_name::<GenericNamespaced>()
            .expect("valid name");
        let listener = ListenerOptions::new()
            .name(name_ref)
            .create_sync()
            .expect("listener");
        let client_name = name.clone();
        let client_thread = thread::spawn(move || {
            StreamTrait::connect(client_name.to_ns_name::<GenericNamespaced>().unwrap())
                .expect("connect")
        });
        let server = listener.accept().expect("accept");
        let client = client_thread.join().expect("client thread");
        (server, client)
    }

    /// A plugin's region decoder answers through the runner: the info as it
    /// is, the pixels into the host's file; a wrong pixel count and an API
    /// older than v66 are refused.
    #[test]
    fn v4_runner_serves_a_region_decoder() {
        struct DecodingPlugin;
        impl BuiltinPlugin for DecodingPlugin {
            fn manifest(&self) -> &'static PluginManifest {
                &TEST_MANIFEST
            }
            fn ribbon(&self) -> Box<dyn CadModule> {
                Box::new(EmptyModule)
            }
            fn dispatch(&self, _host: &mut dyn HostApi, _cmd: &str) -> bool {
                false
            }
            fn region_info(&mut self, path: &str) -> Option<crate::host::RegionRasterInfo> {
                path.ends_with(".ecw").then_some(crate::host::RegionRasterInfo {
                    width: 8,
                    height: 4,
                    georef: None,
                })
            }
            fn decode_region(
                &mut self,
                _path: &str,
                rect: [u32; 4],
                out: (u32, u32),
            ) -> Result<Vec<u8>, String> {
                // One pixel too few when asked for a 3-pixel-wide region.
                let count = (out.0 * out.1) as usize - usize::from(rect[2] == 3);
                Ok((0..count * 4).map(|i| i as u8).collect())
            }
        }
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        let mut plugin = DecodingPlugin;
        let info = |path: &str, api| {
            let req = HostRequest::RegionInfo { path: path.into() };
            match handle_host_request_v4(&mut DecodingPlugin, &interactive, &client, 1, api, req) {
                Some(HostResponse::RegionInfo(info)) => info,
                other => panic!("expected region info, got {other:?}"),
            }
        };
        assert_eq!(info("a.ecw", 66).map(|i| (i.width, i.height)), Some((8, 4)));
        assert_eq!(info("a.tif", 66), None);
        assert_eq!(info("a.ecw", 65), None, "a v65 plugin has no region slot");

        let file = std::env::temp_dir().join(format!(
            "ocs_runner_region_test_{}_{}.rgba",
            std::process::id(),
            unique_socket_name()
        ));
        let mut decode = |rect: [u32; 4], api| {
            std::fs::write(&file, vec![0u8; 2 * 2 * 4]).expect("host file");
            let req = HostRequest::DecodeRegion {
                path: "a.ecw".into(),
                rect,
                out: (2, 2),
                pixels: file.to_string_lossy().into_owned(),
            };
            handle_host_request_v4(&mut plugin, &interactive, &client, 2, api, req)
        };
        assert!(matches!(decode([0, 0, 4, 4], 66), Some(HostResponse::Bool(true))));
        assert_eq!(
            std::fs::read(&file).expect("pixels"),
            (0..16).collect::<Vec<u8>>()
        );
        assert!(matches!(decode([0, 0, 3, 4], 66), Some(HostResponse::Error(e)) if e.contains("expected")));
        assert!(matches!(decode([0, 0, 4, 4], 65), Some(HostResponse::Error(e)) if e.contains("v66")));
        let _ = std::fs::remove_file(&file);
        drop(host_stream);
    }

    /// Both sheet setup calls answer through the runner. A plugin of an older
    /// API is not called, and a panic or a request that is no JSON is an
    /// error.
    #[test]
    fn v4_runner_serves_sheet_setups() {
        #[derive(Default)]
        struct SheetPlugin {
            calls: usize,
        }
        impl BuiltinPlugin for SheetPlugin {
            fn manifest(&self) -> &'static PluginManifest {
                &TEST_MANIFEST
            }
            fn ribbon(&self) -> Box<dyn CadModule> {
                Box::new(EmptyModule)
            }
            fn dispatch(&self, _host: &mut dyn HostApi, _cmd: &str) -> bool {
                false
            }
            fn sheet_setups(
                &mut self,
                _host: &mut dyn HostApi,
                request: &serde_json::Value,
            ) -> Result<serde_json::Value, String> {
                self.calls += 1;
                Ok(serde_json::json!([{ "id": request["paper"]["width"] }]))
            }
            fn on_sheets_made(
                &mut self,
                _host: &mut dyn HostApi,
                request: &serde_json::Value,
            ) -> Result<(), String> {
                self.calls += 1;
                match request["id"].as_str() {
                    Some("good") => Ok(()),
                    Some("panic") => panic!("a fault of the plugin"),
                    _ => Err("no such title block".to_string()),
                }
            }
        }
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        let mut plugin = SheetPlugin::default();
        let mut answer = |api, req| match handle_host_request_v4(
            &mut plugin,
            &interactive,
            &client,
            1,
            api,
            req,
        ) {
            Some(HostResponse::ToolResult(answer)) => (answer, plugin.calls),
            other => panic!("unexpected: {other:?}"),
        };
        let ask = |request: &str| HostRequest::SheetSetups {
            tab_index: 0,
            request: request.to_string(),
        };
        let made = |id: &str| HostRequest::SheetsMade {
            tab_index: 0,
            request: serde_json::json!({ "id": id }).to_string(),
        };
        let paper = r#"{"paper":{"width":420.0}}"#;

        let (old, calls) = answer(107, ask(paper));
        assert!(old.is_err() && calls == 0, "a v107 plugin has no slot");
        let (old, calls) = answer(107, made("good"));
        assert!(old.is_err() && calls == 0, "a v107 plugin has no slot");

        assert_eq!(
            answer(108, ask(paper)).0,
            Ok(r#"[{"id":420.0}]"#.to_string())
        );
        assert!(answer(108, ask("{")).0.is_err());
        assert_eq!(answer(108, made("good")).0, Ok(String::new()));
        assert_eq!(
            answer(108, made("other")).0,
            Err("no such title block".to_string())
        );
        assert!(answer(108, made("panic")).0.is_err());
        drop(host_stream);
    }

    #[test]
    fn v4_runner_execute_code_unsupported_returns_error() {
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        let mut plugin = UnsupportedReplPlugin;
        let req = HostRequest::ExecuteCode {
            command_id: 1,
            source: CommandSource::Editor,
            code: "1+1".to_string(),
            tab_index: 0,
        };
        let resp = handle_host_request_v4(&mut plugin, &interactive, &client, 99, 4, req);
        match resp {
            Some(HostResponse::Error(msg)) => {
                assert!(msg.contains("does not support code execution"));
            }
            other => panic!("expected unsupported error, got {other:?}"),
        }
        drop(host_stream);
    }

    /// A command that replaces its dialog on a button and remembers the event.
    struct DialogActionCommand {
        seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
    }

    impl InteractiveCommand for DialogActionCommand {
        fn prompt(&self) -> String {
            String::new()
        }
        fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
            CommandStep::NeedPoint
        }
        fn on_dialog_action(
            &mut self,
            event: crate::dialog::DialogEvent,
        ) -> crate::dialog::DialogActionResponse {
            self.seen
                .lock()
                .expect("seen")
                .push(event.control_id.clone());
            if event.control_id == "next" {
                crate::dialog::DialogActionResponse::ReplaceDialog(Box::new(
                    crate::dialog::DialogDef::new("Page 2"),
                ))
            } else {
                crate::dialog::DialogActionResponse::None
            }
        }
    }

    #[test]
    fn dialog_action_reaches_the_command_and_returns_its_answer() {
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        interactive.borrow_mut().insert(
            7,
            Box::new(DialogActionCommand { seen: seen.clone() }) as Box<dyn InteractiveCommand>,
        );
        let mut plugin = UnsupportedReplPlugin;
        let event = |id: &str| crate::dialog::DialogEvent {
            control_id: id.to_string(),
            action: "click".to_string(),
            value: None,
            current_values: HashMap::new(),
        };
        let req = HostRequest::DialogAction {
            command_id: 7,
            event: event("next"),
        };
        match handle_host_request_v4(&mut plugin, &interactive, &client, 1, 19, req) {
            Some(HostResponse::DialogAction(
                crate::dialog::DialogActionResponse::ReplaceDialog(dialog),
            )) => assert_eq!(dialog.title, "Page 2"),
            other => panic!("expected the replaced dialog, got {other:?}"),
        }
        // An unknown command answers None instead of failing.
        let req = HostRequest::DialogAction {
            command_id: 8,
            event: event("next"),
        };
        assert!(matches!(
            handle_host_request_v4(&mut plugin, &interactive, &client, 2, 19, req),
            Some(HostResponse::DialogAction(
                crate::dialog::DialogActionResponse::None
            ))
        ));
        assert_eq!(*seen.lock().expect("seen"), ["next"]);
        drop(host_stream);
    }

    #[test]
    fn dialog_action_is_gated_below_api_v17() {
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        interactive.borrow_mut().insert(
            7,
            Box::new(DialogActionCommand { seen: seen.clone() }) as Box<dyn InteractiveCommand>,
        );
        let mut plugin = UnsupportedReplPlugin;
        let req = HostRequest::DialogAction {
            command_id: 7,
            event: crate::dialog::DialogEvent {
                control_id: "next".to_string(),
                action: "click".to_string(),
                value: None,
                current_values: HashMap::new(),
            },
        };
        assert!(matches!(
            handle_host_request_v4(&mut plugin, &interactive, &client, 1, 16, req),
            Some(HostResponse::DialogAction(
                crate::dialog::DialogActionResponse::None
            ))
        ));
        assert!(
            seen.lock().expect("seen").is_empty(),
            "v16 runner must not invoke on_dialog_action vtable slot"
        );
        drop(host_stream);
    }

    /// A command that collects points and drops the last one on Ctrl+Z.
    struct CollectPoints {
        points: Vec<[f64; 3]>,
        undo_calls: std::sync::Arc<AtomicU64>,
    }

    impl InteractiveCommand for CollectPoints {
        fn prompt(&self) -> String {
            format!("Point {}", self.points.len() + 1)
        }
        fn on_point(&mut self, pt: [f64; 3]) -> CommandStep {
            self.points.push(pt);
            CommandStep::NeedPoint
        }
        fn on_undo_step(&mut self) -> Option<CommandStep> {
            self.undo_calls.fetch_add(1, Ordering::SeqCst);
            self.points.pop().map(|_| CommandStep::NeedPoint)
        }
    }

    /// A command whose step back ends it.
    struct UndoEnds;

    impl InteractiveCommand for UndoEnds {
        fn prompt(&self) -> String {
            String::new()
        }
        fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
            CommandStep::NeedPoint
        }
        fn on_undo_step(&mut self) -> Option<CommandStep> {
            Some(CommandStep::Cancel)
        }
    }

    fn registry_with_two_points(undo_calls: &std::sync::Arc<AtomicU64>) -> InteractiveRegistry {
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        interactive.borrow_mut().insert(
            7,
            Box::new(CollectPoints {
                points: vec![[0.0, 0.0, 0.0], [1.0, 0.0, 0.0]],
                undo_calls: undo_calls.clone(),
            }) as Box<dyn InteractiveCommand>,
        );
        interactive
    }

    fn prompt_of(
        plugin: &mut dyn BuiltinPlugin,
        interactive: &InteractiveRegistry,
        client: &V4Client,
    ) -> String {
        match handle_host_request_v4(
            plugin,
            interactive,
            client,
            50,
            24,
            HostRequest::GetPrompt { command_id: 7 },
        ) {
            Some(HostResponse::Text(prompt)) => prompt,
            other => panic!("expected the prompt, got {other:?}"),
        }
    }

    #[test]
    fn undo_step_reaches_a_v24_command_and_returns_its_step() {
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let undo_calls = std::sync::Arc::new(AtomicU64::new(0));
        let interactive = registry_with_two_points(&undo_calls);
        let mut plugin = UnsupportedReplPlugin;
        let undo = |plugin: &mut UnsupportedReplPlugin, command_id: u64| {
            handle_host_request_v4(
                plugin,
                &interactive,
                &client,
                1,
                24,
                HostRequest::UndoStep { command_id },
            )
        };
        assert!(matches!(
            undo(&mut plugin, 7),
            Some(HostResponse::UndoStep(Some(ref step))) if matches!(**step, CommandStep::NeedPoint)
        ));
        assert_eq!(prompt_of(&mut plugin, &interactive, &client), "Point 2");
        assert!(matches!(
            undo(&mut plugin, 7),
            Some(HostResponse::UndoStep(Some(_)))
        ));
        // Nothing left to drop: the command declines and stays registered.
        assert!(matches!(
            undo(&mut plugin, 7),
            Some(HostResponse::UndoStep(None))
        ));
        assert!(interactive.borrow().contains_key(&7));
        // An unknown command answers None instead of failing.
        assert!(matches!(
            undo(&mut plugin, 8),
            Some(HostResponse::UndoStep(None))
        ));
        assert_eq!(undo_calls.load(Ordering::SeqCst), 3);
        drop(host_stream);
    }

    #[test]
    fn undo_step_that_ends_the_command_releases_it() {
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        interactive
            .borrow_mut()
            .insert(3, Box::new(UndoEnds) as Box<dyn InteractiveCommand>);
        let mut plugin = UnsupportedReplPlugin;
        let resp = handle_host_request_v4(
            &mut plugin,
            &interactive,
            &client,
            1,
            24,
            HostRequest::UndoStep { command_id: 3 },
        );
        assert!(matches!(
            resp,
            Some(HostResponse::UndoStep(Some(ref step))) if matches!(**step, CommandStep::Cancel)
        ));
        assert!(!interactive.borrow().contains_key(&3));
        drop(host_stream);
    }

    /// A plugin built against API v23 has no `on_undo_step` slot: the runner
    /// never calls it and answers that the command declines.
    #[test]
    fn undo_step_is_never_asked_of_a_pre_v24_command() {
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let undo_calls = std::sync::Arc::new(AtomicU64::new(0));
        let interactive = registry_with_two_points(&undo_calls);
        let mut plugin = UnsupportedReplPlugin;
        let resp = handle_host_request_v4(
            &mut plugin,
            &interactive,
            &client,
            1,
            23,
            HostRequest::UndoStep { command_id: 7 },
        );
        assert!(matches!(resp, Some(HostResponse::UndoStep(None))));
        assert_eq!(undo_calls.load(Ordering::SeqCst), 0);
        assert_eq!(prompt_of(&mut plugin, &interactive, &client), "Point 3");
        drop(host_stream);
    }

    static V10_MANIFEST: PluginManifest = PluginManifest {
        id: "test.classed",
        name: "Test Classed",
        version: "0.1.0",
        description: "test",
        api_version: ApiVersion { major: 10 },
        ribbon_order: 0,
        xdata_apps: &["CVIFC"],
        command_prefixes: &[],
    };

    static TEST_ENTITY_CLASSES: crate::manifest::EntityClasses = crate::manifest::EntityClasses {
        app_id: "CVIFC",
        class_prefix: "CVIFC-CLASS:",
        labels: &[
            ("LINE", "Linear Element"),
            ("CIRCULARARC", "Circular Arc Element"),
        ],
    };

    struct ClassedPlugin;
    impl BuiltinPlugin for ClassedPlugin {
        fn manifest(&self) -> &'static PluginManifest {
            &V10_MANIFEST
        }
        fn ribbon(&self) -> Box<dyn CadModule> {
            Box::new(EmptyModule)
        }
        fn dispatch(&self, _host: &mut dyn HostApi, _cmd: &str) -> bool {
            false
        }
        fn entity_classes(&self) -> Option<&'static crate::manifest::EntityClasses> {
            Some(&TEST_ENTITY_CLASSES)
        }
    }

    fn manifest_response_of(
        plugin: &mut dyn BuiltinPlugin,
        api_version: u32,
    ) -> Option<HostResponse> {
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        let resp = handle_host_request_v4(
            plugin,
            &interactive,
            &client,
            99,
            api_version,
            HostRequest::GetManifest,
        );
        drop(host_stream);
        resp
    }

    #[test]
    fn get_manifest_folds_entity_classes_for_v10_plugin() {
        let mut plugin = ClassedPlugin;
        match manifest_response_of(&mut plugin, 10) {
            Some(HostResponse::Manifest(manifest)) => {
                let classes = manifest.entity_classes.expect("declaration folded in");
                assert_eq!(classes.app_id, "CVIFC");
                assert_eq!(classes.class_prefix, "CVIFC-CLASS:");
                assert_eq!(
                    classes.labels.get("LINE").map(String::as_str),
                    Some("Linear Element")
                );
                assert_eq!(
                    classes.labels.get("CIRCULARARC").map(String::as_str),
                    Some("Circular Arc Element")
                );
            }
            other => panic!("expected manifest response, got {other:?}"),
        }
    }

    #[test]
    fn get_manifest_leaves_entity_classes_default_below_v10() {
        // A cdylib whose exported ABI symbol predates v10 must not have the
        // trait slot called, even if the in-process plugin object happens to
        // implement it: the declaration stays `None` (native display types).
        let mut plugin = ClassedPlugin;
        match manifest_response_of(&mut plugin, 9) {
            Some(HostResponse::Manifest(manifest)) => {
                assert!(
                    manifest.entity_classes.is_none(),
                    "entity classes must not be folded in for pre-v10 plugins"
                );
            }
            other => panic!("expected manifest response, got {other:?}"),
        }
    }

    #[test]
    fn get_manifest_reports_entity_classes_panic() {
        struct PanickingClassesPlugin;
        impl BuiltinPlugin for PanickingClassesPlugin {
            fn manifest(&self) -> &'static PluginManifest {
                &V10_MANIFEST
            }
            fn ribbon(&self) -> Box<dyn CadModule> {
                Box::new(EmptyModule)
            }
            fn dispatch(&self, _host: &mut dyn HostApi, _cmd: &str) -> bool {
                false
            }
            fn entity_classes(&self) -> Option<&'static crate::manifest::EntityClasses> {
                panic!("boom")
            }
        }

        let mut plugin = PanickingClassesPlugin;
        match manifest_response_of(&mut plugin, 10) {
            Some(HostResponse::Error(msg)) => {
                assert!(msg.contains("entity_classes() panicked"), "got: {msg}");
            }
            other => panic!("expected error response, got {other:?}"),
        }
    }

    /// Records every notification the runner gate hands it (the v27 delta
    /// routing harness). The gate reads the API version NUMERICALLY, so the
    /// manifest (v4) is irrelevant here and both sides reuse `TEST_MANIFEST`.
    struct NotifPlugin {
        delivered: std::sync::Arc<std::sync::Mutex<Vec<HostNotification>>>,
    }

    impl BuiltinPlugin for NotifPlugin {
        fn manifest(&self) -> &'static PluginManifest {
            &TEST_MANIFEST
        }
        fn ribbon(&self) -> Box<dyn CadModule> {
            Box::new(EmptyModule)
        }
        fn dispatch(&self, _host: &mut dyn HostApi, _cmd: &str) -> bool {
            false
        }
        fn on_notification(&mut self, _command_id: Option<u64>, notification: HostNotification) {
            self.delivered
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(notification);
        }
    }

    /// Deliver the v13 Regions + v27 delta boundary pair at `socket`, then end
    /// the connection after the frames are certainly queued so `run_v4`
    /// drains them and sees the disconnect.
    fn send_boundary_pair(
        socket: Stream,
        regions: HostNotification,
        delta: HostNotification,
    ) -> thread::JoinHandle<()> {
        use crate::ipc::transport::send;
        use crate::ipc::v4::protocol::{HostToPluginV4, NotificationEnvelope};

        thread::spawn(move || {
            let mut socket = socket;
            for notification in [regions, delta] {
                send(
                    &mut socket,
                    &HostToPluginV4::Notification(NotificationEnvelope {
                        command_id: None,
                        payload: notification,
                    }),
                )
                .expect("send boundary notification");
            }
            // Let the client's reader thread pick both frames up before the
            // socket ends; run_v4's drain hands them to the plugin on the
            // next pass and disconnects out of the loop hereafter.
            thread::sleep(std::time::Duration::from_millis(400));
        })
    }

    fn drain_boundary_pair_through_run_v4(api_version: u32) -> Vec<HostNotification> {
        // The client reads its queue size from the environment for each
        // notification, and another test sets it to 1.
        let _env_guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        let delivered = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));

        // The boundary pair of one real change boundary: the legacy v13
        // Regions stream, and the v27 categorized delta the host routes
        // INSTEAD OF it to API v27+ endpoints.
        let regions = HostNotification::DocumentChangedRegions {
            tab_id: 7,
            version: 41,
            entities: Vec::new(),
            records: Vec::new(),
        };
        let delta = HostNotification::DocumentChangedDelta {
            tab_id: 7,
            version: 41,
            added: vec![document::Handle::from(5)],
            modified: vec![document::Handle::from(9)],
            deleted: vec![document::Handle::from(11)],
            records: Vec::new(),
            snapshot: Some(crate::host::DocumentDeltaSnapshot {
                version: 41,
                generation: 2,
            }),
            full_refresh_required: true,
        };

        let sender = send_boundary_pair(host_stream, regions, delta);

        let mut plugin = NotifPlugin {
            delivered: std::sync::Arc::clone(&delivered),
        };
        run_v4(&mut plugin, &interactive, client, api_version).expect("run_v4 drains and exits");
        sender.join().expect("boundary sender thread");
        let got = delivered.lock().unwrap_or_else(|e| e.into_inner()).clone();
        got
    }

    #[test]
    fn notification_api_version_pins_document_changed_delta_at_27() {
        // The v27 delta routes (via the runner gate) to plugins whose
        // exported `ocs_plugin_api_version` reports 27+: the gate maps the
        // variant to exactly 27, keeping the v13 Regions stream it replaces
        // at its legacy 13.
        assert_eq!(
            notification_api_version(&HostNotification::DocumentChangedDelta {
                tab_id: 0,
                version: 0,
                added: Vec::new(),
                modified: Vec::new(),
                deleted: Vec::new(),
                records: Vec::new(),
                snapshot: None,
                full_refresh_required: false,
            }),
            27
        );
        assert_eq!(
            notification_api_version(&HostNotification::DocumentChangedRegions {
                tab_id: 0,
                version: 0,
                entities: Vec::new(),
                records: Vec::new(),
            }),
            13
        );
    }

    #[test]
    fn run_v4_drops_document_changed_delta_from_pre_v27_plugin() {
        // API v26 runner: the delta is newer than the plugin's ABI — the
        // runner gate drops it (UB guard) and the legacy Regions stream is
        // the exact, sole delivery.
        let from_v26 = drain_boundary_pair_through_run_v4(26);
        assert_eq!(
            from_v26.len(),
            1,
            "a pre-v27 runner delivers exactly the legacy Regions stream: {from_v26:?}"
        );
        assert!(
            matches!(
                from_v26.first(),
                Some(HostNotification::DocumentChangedRegions { .. })
            ),
            "the legacy stream is what a v26 plugin sees: {from_v26:?}"
        );
        assert!(
            !from_v26
                .iter()
                .any(|n| matches!(n, HostNotification::DocumentChangedDelta { .. })),
            "a pre-v27 plugin must never see the delta (UB guard)"
        );
    }

    #[test]
    fn run_v4_delivers_document_changed_delta_to_v27_plugin() {
        // API v27 runner: the categorized delta rides the state-only
        // on_notification callback exactly like the legacy Regions stream
        // next to it.
        let from_v27 = drain_boundary_pair_through_run_v4(27);
        assert!(
            matches!(
                from_v27.first(),
                Some(HostNotification::DocumentChangedRegions { .. })
            ),
            "the legacy Regions stream still arrives: {from_v27:?}"
        );
        assert!(
            from_v27
                .iter()
                .any(|n| matches!(n, HostNotification::DocumentChangedDelta { .. })),
            "a v27 plugin receives the categorized delta: {from_v27:?}"
        );
        assert_eq!(
            from_v27.len(),
            2,
            "both boundary notifications arrive once each: {from_v27:?}"
        );
    }

    #[test]
    fn notification_api_version_pins_entity_activated_at_53() {
        // The v53 entity-activated notification routes (via the runner gate)
        // to plugins whose declared version reports 53+; the gate above it
        // keeps every older notification at the version that added it.
        assert_eq!(
            notification_api_version(&HostNotification::EntityActivated {
                tab_id: 0,
                handle: document::Handle::from(0),
                kind: String::new(),
            }),
            53
        );
    }

    /// Deliver the v13 Regions stream next to the v53 entity-activated
    /// notification at `socket`, then end the connection — the drain
    /// harness of the boundary pair, with the new variant in the second
    /// slot.
    fn drain_entity_activated_through_run_v4(api_version: u32) -> Vec<HostNotification> {
        // As in `drain_boundary_pair_through_run_v4`: two notifications queue.
        let _env_guard = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        let delivered = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let regions = HostNotification::DocumentChangedRegions {
            tab_id: 7,
            version: 41,
            entities: Vec::new(),
            records: Vec::new(),
        };
        let activated = HostNotification::EntityActivated {
            tab_id: 7,
            handle: document::Handle::from(0x2A),
            kind: "cogo_point".to_owned(),
        };
        let sender =
            send_boundary_pair(host_stream, regions, activated);
        let mut plugin = NotifPlugin {
            delivered: std::sync::Arc::clone(&delivered),
        };
        run_v4(&mut plugin, &interactive, client, api_version).expect("run_v4 drains and exits");
        sender.join().expect("notification sender thread");
        let got = delivered.lock().unwrap_or_else(|e| e.into_inner()).clone();
        got
    }

    #[test]
    fn run_v4_drops_entity_activated_from_pre_v53_plugin() {
        // API v52 runner: EntityActivated is newer than the plugin's
        // declared ABI — the runner gate drops it and the legacy Regions
        // stream is the exact, sole delivery.
        let from_v52 = drain_entity_activated_through_run_v4(52);
        assert_eq!(
            from_v52.len(),
            1,
            "a pre-53 runner delivers exactly the legacy stream: {from_v52:?}"
        );
        assert!(
            matches!(
                from_v52.first(),
                Some(HostNotification::DocumentChangedRegions { .. })
            ),
            "the legacy stream is what a v52 plugin sees: {from_v52:?}"
        );
        assert!(
            !from_v52
                .iter()
                .any(|n| matches!(n, HostNotification::EntityActivated { .. })),
            "a pre-53 plugin must never see the activation (UB guard): {from_v52:?}"
        );
    }

    #[test]
    fn run_v4_delivers_entity_activated_to_v53_plugin() {
        // API v53 runner: the entity activation rides the state-only
        // on_notification callback exactly like the legacy Regions stream
        // next to it.
        let from_v53 = drain_entity_activated_through_run_v4(53);
        assert!(
            from_v53
                .iter()
                .any(|n| matches!(n, HostNotification::EntityActivated {
                    tab_id: 7,
                    handle,
                    kind
                } if *handle == document::Handle::from(0x2A) && kind == "cogo_point")),
            "a v53 plugin receives the entity activation: {from_v53:?}"
        );
        assert_eq!(
            from_v53.len(),
            2,
            "both notifications arrive once each: {from_v53:?}"
        );
    }

    #[test]
    fn text_input_and_input_kind_are_gated_by_api_version() {
        struct TextPromptCommand {
            seen: std::sync::Arc<std::sync::Mutex<Vec<String>>>,
        }
        impl InteractiveCommand for TextPromptCommand {
            fn prompt(&self) -> String {
                "Enter label:".into()
            }
            fn on_point(&mut self, _pt: [f64; 3]) -> CommandStep {
                CommandStep::NeedPoint
            }
            fn input_kind(&self) -> crate::host::InteractiveInputKind {
                crate::host::InteractiveInputKind::FreeText
            }
            fn on_text_input(&mut self, text: &str) -> CommandStep {
                self.seen.lock().expect("seen").push(text.to_string());
                CommandStep::Done
            }
        }

        let (host_stream, runner_stream) = connect_pair();
        let client = V4Client::from_stream_for_test(runner_stream);
        let interactive: InteractiveRegistry = Rc::new(RefCell::new(HashMap::new()));
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        interactive.borrow_mut().insert(
            9,
            Box::new(TextPromptCommand { seen: seen.clone() }) as Box<dyn InteractiveCommand>,
        );
        let mut plugin = UnsupportedReplPlugin;

        assert!(matches!(
            handle_host_request_v4(
                &mut plugin,
                &interactive,
                &client,
                1,
                27,
                HostRequest::GetInputKind { command_id: 9 },
            ),
            Some(HostResponse::InputKind(
                crate::host::InteractiveInputKind::Point
            ))
        ));
        assert!(matches!(
            handle_host_request_v4(
                &mut plugin,
                &interactive,
                &client,
                2,
                27,
                HostRequest::InteractiveEvent {
                    command_id: 9,
                    event: InteractiveEvent::TextInput("ignored".into()),
                },
            ),
            Some(HostResponse::CommandStep(step)) if matches!(*step, CommandStep::NeedPoint)
        ));

        assert!(matches!(
            handle_host_request_v4(
                &mut plugin,
                &interactive,
                &client,
                3,
                28,
                HostRequest::GetInputKind { command_id: 9 },
            ),
            Some(HostResponse::InputKind(
                crate::host::InteractiveInputKind::FreeText
            ))
        ));
        assert!(matches!(
            handle_host_request_v4(
                &mut plugin,
                &interactive,
                &client,
                4,
                28,
                HostRequest::InteractiveEvent {
                    command_id: 9,
                    event: InteractiveEvent::TextInput("Hello World".into()),
                },
            ),
            Some(HostResponse::CommandStep(step)) if matches!(*step, CommandStep::Done)
        ));
        assert_eq!(*seen.lock().expect("seen"), ["Hello World"]);
        drop(host_stream);
    }
}
