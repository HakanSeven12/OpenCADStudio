//! Host-side V4 snapshot and notification support for the Python REPL plugin.

use std::collections::HashMap;
use std::sync::Arc;

use ocs_plugin_api::host::{HostNotification, PluginNotification};
use ocs_plugin_api::host_v4::{HostV4SnapshotManager, manager};
use ocs_plugin_api::process::NotificationHandler;
use ocs_plugin_api::shm::DocumentViewInfo;

fn mgr() -> std::sync::MutexGuard<'static, HostV4SnapshotManager> {
    // Poisoned-lock tolerance: a publication panic elsewhere must not turn
    // every later plugin IPC into a panic cascade (`unwrap()` would).
    manager().lock().unwrap_or_else(|e| e.into_inner())
}

/// Open (or refresh) the V4 shared document view for `tab_id`.
pub fn open_document_view_v4(
    tab_id: u64,
    doc: &document::Document,
) -> Result<DocumentViewInfo, String> {
    mgr().open(tab_id, doc)
}

/// Close the V4 shared document view for `tab_id`.
pub fn close_document_view_v4(tab_id: u64) {
    mgr().close(tab_id);
}

/// Publish the latest document to the V4 shared view for `tab_id` and broadcast
/// a change notification when successful.
///
/// Returns the snapshot correlation of what THIS call published — the
/// `(version, generation)` pair the boundary's `DocumentChangedDelta`
/// carries, read atomically with the publication. `Ok(None)` covers BOTH a
/// real publication and the legitimate no-op (no V4 consumer has opened a
/// snapshot for this tab — nothing to publish, no notification to send, and
/// the mutation boundary still settles) plus the no-store case where there
/// is nothing to correlate. `Err` is a real failure the caller must report
/// instead of claiming a boundary that plugins cannot observe.
pub fn publish_document_view_v4(
    tab_id: u64,
    doc: &document::Document,
) -> Result<Option<ocs_plugin_api::host::DocumentDeltaSnapshot>, String> {
    match mgr().publish_correlated(tab_id, doc) {
        Ok(Some(correlation)) => {
            broadcast(HostNotification::DocumentChangedV4 {
                tab_id,
                version: correlation.version,
            });
            Ok(Some(correlation))
        }
        Ok(None) => Ok(None),
        Err(e) => Err(e),
    }
}

/// Notify V4 plugins that a tab has been closed and clean up its snapshot.
pub fn on_tab_closed(tab_id: u64) {
    close_document_view_v4(tab_id);
    broadcast(HostNotification::DocumentTabClosed { tab_id });
}

/// Broadcast a selection change to V4 plugins.
///
/// `HostNotification::SelectionChangedV4` carries the active tab id and the
/// current selection set. The caller is responsible for only calling this when
/// the selection actually changed; see `OpenCADStudio::notify_plugins_selection_changed`.
pub fn publish_selection_changed_v4(tab_id: u64, handles: Vec<document::Handle>) {
    broadcast(HostNotification::SelectionChangedV4 { tab_id, handles });
}

/// Broadcast a selection change with per-endpoint API routing (v22): v22+
/// runners receive the O(1) `SelectionChangedDigest` ({tab_id, revision,
/// count}); older endpoints keep their exact legacy notification streams
/// (`SelectionChangedV4`, plus the plain `SelectionChanged` when
/// `legacy_plain`).
pub fn publish_selection_changed_versioned(
    tab_id: u64,
    handles: Vec<document::Handle>,
    revision: u64,
    legacy_plain: bool,
) {
    #[cfg(test)]
    {
        record_test_dispatch(&HostNotification::SelectionChangedV4 {
            tab_id,
            handles: Vec::new(),
        });
        if legacy_plain {
            record_test_dispatch(&HostNotification::SelectionChanged {
                handles: handles.clone(),
            });
        }
    }
    crate::plugin::external::with_manager(|mgr| {
        mgr.broadcast_selection_changed(tab_id, &handles, revision, legacy_plain);
    });
}

/// Broadcast the tab-independent `HostNotification::SelectionChanged` to every
/// loaded native plugin (API v9): the plain-handle variant of the selection
/// event, dispatched at the same fingerprint-guarded message boundary as the
/// tab-scoped one above (`OpenCADStudio::notify_plugins_selection_changed`).
pub fn publish_selection_changed(handles: Vec<document::Handle>) {
    broadcast(HostNotification::SelectionChanged { handles });
}

/// Broadcast the tab-independent `HostNotification::DocumentChanged` to every
/// loaded native plugin (API v9): the geometry epoch of the active tab's
/// document after a mutation settled, dispatched at the fingerprint-guarded
/// message boundary (`OpenCADStudio::notify_plugins_document_changed`).
pub fn publish_document_changed(version: u64) {
    broadcast(HostNotification::DocumentChanged { version });
}

/// Exact, categorized change payload of one document boundary (API v27),
/// classified from the scene journal between the last published boundary and
/// now: `added` handles were absent before and present after, `modified`
/// handles existed on both sides with changed data, and `deleted` handles
/// existed before and are absent after — deleted handles STAY in the list
/// even though lookup now fails (the deletion itself is the information).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DocumentBoundary {
    pub added: Vec<document::Handle>,
    pub modified: Vec<document::Handle>,
    pub deleted: Vec<document::Handle>,
    pub records: Vec<(document::Handle, String)>,
    /// The drained legacy dirty set (identity of what the pre-27 v13 Regions
    /// notification would carry): empty at built-in boundaries = the
    /// documented "walk everything" degradation — never a wrong claim.
    pub legacy_entities: Vec<document::Handle>,
    /// The records of that same drained set. `records` also names what undo
    /// and redo changed.
    pub legacy_records: Vec<(document::Handle, String)>,
    /// V4 snapshot-store correlation published for this same boundary: the
    /// exact (version, generation) a plugin can match against its loaded
    /// mapping. `None` when no snapshot was published for the boundary (no
    /// V4 store was open, its publication failed, or the boundary could not
    /// be proven exact — see `full_refresh_required`).
    pub snapshot: Option<ocs_plugin_api::host::DocumentDeltaSnapshot>,
    /// True when the journal cannot prove the entity sets complete: a journal
    /// gap ( eviction past the cap, whole-snapshot restore) or a failed
    /// snapshot publication. Consumers must resynchronize the whole document
    /// and never trust the lists in this case.
    pub full_refresh_required: bool,
}

/// Publish the exact categorized boundary delta, routed per endpoint
/// (the [`HostNotification::SelectionChangedDigest`] discipline): API v27+
/// endpoints receive `DocumentChangedDelta` INSTEAD OF the legacy Regions
/// notification — one notification per boundary, never a duplicate Regions +
/// delta stream — while pre-27 endpoints keep their exact legacy
/// `DocumentChangedRegions` stream (whose empty set keeps its documented
/// "unknown, walk everything" meaning).
pub fn publish_document_delta(tab_id: u64, version: u64, boundary: DocumentBoundary) {
    let DocumentBoundary {
        added,
        modified,
        deleted,
        records,
        legacy_entities,
        legacy_records,
        snapshot,
        full_refresh_required,
    } = boundary;
    // Legacy v13 payload: the drained region sets, exactly as the v13
    // boundary always published them (empty at built-in boundaries = the
    // documented "walk everything" degradation — never a wrong claim).
    let legacy = HostNotification::DocumentChangedRegions {
        tab_id,
        version,
        entities: legacy_entities,
        records: legacy_records,
    };
    // Exact categorized delta for API v27+ endpoints: the classified
    // added/modified/deleted sets with the snapshot correlation of the
    // state the classification was computed from.
    let delta_notification = HostNotification::DocumentChangedDelta {
        tab_id,
        version,
        added,
        modified,
        deleted,
        records,
        snapshot,
        full_refresh_required,
    };
    #[cfg(test)]
    {
        record_test_dispatch(&legacy);
        record_test_dispatch(&delta_notification);
    }
    crate::plugin::external::with_manager(|mgr| {
        mgr.broadcast_for_api(None, &|api: u32| {
            if api >= 27 {
                Some(delta_notification.clone())
            } else {
                Some(legacy.clone())
            }
        });
    });
}

/// Broadcast the DIRTY REGION payload (API v13): the identity set of what
/// changed since the previous boundary — touched entity handles and
/// (entity, app) record pairs. `DocumentChanged` follows the same
/// fingerprint-guarded boundary; this rides next to it so a plugin's
/// boundary work visits only the touched alignment instead of re-walking
/// its whole store. Empty sets mean "too much changed / unknown — walk
/// everything" (an honest degradation, never a wrong claim).
pub fn publish_document_changed_regions(
    tab_id: u64,
    version: u64,
    entities: Vec<document::Handle>,
    records: Vec<(document::Handle, String)>,
) {
    broadcast(HostNotification::DocumentChangedRegions {
        tab_id,
        version,
        entities,
        records,
    });
}

/// Announce that a layer of the drawing in front changed (API v111).
pub fn publish_layers_changed(tab_id: u64) {
    let notification = HostNotification::LayersChanged { tab_id };
    #[cfg(test)]
    record_test_dispatch(&notification);
    crate::plugin::external::with_manager(|mgr| {
        let gated = notification.clone();
        mgr.broadcast_for_api(None, &|api: u32| (api >= 111).then(|| gated.clone()));
    });
}

/// Announce that another drawing is in front (API v65): the tab that is in
/// front now. Routed per endpoint by the notification gate: only plugins
/// whose manifest api major declares the gate version receive it. Best
/// effort like every notification.
pub fn publish_tab_activated(tab_id: u64) {
    let notification = HostNotification::TabActivated { tab_id };
    #[cfg(test)]
    record_test_dispatch(&notification);
    // The gate matches `HostNotification::TabActivated`'s entry in the
    // runner's `notification_api_version`.
    crate::plugin::external::with_manager(|mgr| {
        let gated = notification.clone();
        mgr.broadcast_for_api(None, &|api: u32| (api >= 65).then(|| gated.clone()));
    });
}

/// Tell the plugins a plot waits for that it does (API v110).
pub fn publish_plot_waits(plugins: &[String], tab_id: u64) {
    let notification = HostNotification::PlotWaits { tab_id };
    #[cfg(test)]
    record_test_dispatch(&notification);
    crate::plugin::external::with_manager(|mgr| {
        for plugin in plugins {
            if let Some((process, 110.., true)) = mgr.grip_endpoint(plugin) {
                let _ = process.notify_plugin(None, notification.clone());
            }
        }
    });
}

pub fn publish_map_tiles_wanted(
    plugin_id: &str,
    tab_id: u64,
    source: String,
    tiles: Vec<ocs_plugin_api::live_map::MapTileId>,
) {
    crate::plugin::external::with_manager(|mgr| {
        if let Some((process, 105.., true)) = mgr.grip_endpoint(plugin_id) {
            let _ = process.notify_plugin(None, HostNotification::MapTilesWanted { tab_id, source, tiles });
        }
    });
}

/// Broadcast `HostNotification::DocumentOpened` to every loaded native plugin
/// (API v9): a whole document became resident in a tab — opened from file,
/// created from a template, or loaded by a system open. The counterpart of
/// [`HostNotification::DocumentTabClosed`], so a plugin can re-seed runtime
/// per-document state (e.g. reference-only designations) from load to close.
pub fn publish_document_opened(tab_id: u64) {
    broadcast(HostNotification::DocumentOpened { tab_id });
}

/// Broadcast a change in a tab's active interactive command.
pub fn publish_command_state_changed(tab_id: u64, command: Option<String>) {
    broadcast(HostNotification::CommandStateChanged { tab_id, command });
}

/// Broadcast drawing changes independently of shared-view subscriptions.
pub fn publish_drawing_changed(tab_id: u64, epoch: u64) {
    broadcast(HostNotification::DrawingChanged { tab_id, epoch });
}

/// Broadcast a panel control interaction or button click to plugins.
pub fn publish_panel_action(
    panel_id: String,
    control_id: String,
    action: String,
    value: Option<ocs_plugin_api::dialog::DialogValue>,
) {
    broadcast(HostNotification::PanelAction {
        panel_id,
        control_id,
        action,
        value,
    });
}

/// Tell the plugins that declare API v94 that the user pressed Enter in a
/// panel's text field. An older plugin may take any action on a text field for
/// an edit, so it hears nothing.
pub fn publish_panel_submit(
    panel_id: String,
    control_id: String,
    value: Option<ocs_plugin_api::dialog::DialogValue>,
) {
    let notification = HostNotification::PanelAction {
        panel_id,
        control_id,
        action: crate::ui::window::plugin_panel::SUBMIT.to_string(),
        value,
    };
    #[cfg(test)]
    record_test_dispatch(&notification);
    crate::plugin::external::with_manager(|mgr| {
        mgr.broadcast_for_api(None, &|api: u32| (api >= 94).then(|| notification.clone()));
    });
}

/// Tell `owner`, when it declares API v98, that its panel came on screen or
/// left it.
pub fn publish_panel_on_screen(owner: &str, panel_id: String, is_on_screen: bool) {
    let notification = HostNotification::PanelAction {
        panel_id,
        control_id: String::new(),
        action: if is_on_screen { "shown" } else { "hidden" }.to_string(),
        value: None,
    };
    #[cfg(test)]
    record_test_dispatch(&notification);
    crate::plugin::external::with_manager(|mgr| {
        if let Some((process, api_version, true)) = mgr.grip_endpoint(owner) {
            if api_version >= 98 {
                let _ = process.notify_plugin(None, notification);
            }
        }
    });
}

/// Deliver a panel or dialog control interaction to a specific owning plugin
/// (when `plugin_id` is `Some`), or broadcast it to all plugins when `None`.
pub fn publish_panel_action_to_plugin(
    plugin_id: Option<&str>,
    command_id: Option<u64>,
    panel_id: String,
    control_id: String,
    action: String,
    value: Option<ocs_plugin_api::dialog::DialogValue>,
) {
    match plugin_id {
        Some(pid) => {
            let notification = HostNotification::PanelAction {
                panel_id,
                control_id,
                action,
                value,
            };
            #[cfg(test)]
            record_test_dispatch(&notification);
            crate::plugin::external::with_manager(|mgr| {
                if let Some((process, _api_version, alive)) = mgr.grip_endpoint(pid) {
                    if alive {
                        let _ = process.notify_plugin(command_id, notification);
                    }
                }
            });
        }
        None => publish_panel_action(panel_id, control_id, action, value),
    }
}

/// Deliver a semantic panel-surface event to the OWNING plugin only
/// (api v29). Panel surfaces are plugin-owned: only the owner may act on
/// its events (no fan-out). Best-effort by contract — a dead owner's
/// event drops silently (the same law as every v4 notification), and the
/// runner-side `notification_api_version` gate keeps v28 runners from
/// receiving tag 16.
pub fn publish_surface_event_to_plugin(
    plugin_id: &str,
    panel_id: String,
    sequence: u64,
    event: ocs_plugin_api::scene::SurfaceEvent,
) {
    let notification = HostNotification::PanelSurfaceEvent {
        panel_id,
        sequence,
        event,
    };
    #[cfg(test)]
    record_test_dispatch(&notification);
    crate::plugin::external::with_manager(|mgr| {
        if let Some((process, _api_version, alive)) = mgr.grip_endpoint(plugin_id) {
            if alive {
                let _ = process.notify_plugin(None, notification);
            }
        }
    });
}

/// Deliver an edit of a plugin's Properties row
/// (`HostNotification::SelectionPropertyEdited`, API v88) to the plugin
/// that gave the row, and to no other. Best effort like every notification;
/// the runner's gate keeps it from a runner older than v88.
pub fn publish_selection_property_edit(plugin_id: &str, notification: HostNotification) {
    #[cfg(test)]
    record_test_dispatch(&notification);
    crate::plugin::external::with_manager(|mgr| {
        if let Some((process, api_version, alive)) = mgr.grip_endpoint(plugin_id) {
            if alive && api_version >= 88 {
                let _ = process.notify_plugin(None, notification);
            }
        }
    });
}

/// Deliver a quad cursor menu pick to the OWNING plugin only (API v15).
///
/// The quad is not an active command: the pick path resolves the item's
/// `quadplugin:` triple host-side and routes it as
/// `HostNotification::QuadAction`, owner-targeted (unlike
/// [`publish_panel_action`], whose panels are host-owned and therefore fan
/// out to every plugin — quad panels are plugin-owned, so only the owner may
/// act). The notification rides the same guarded path as every other v4
/// notification; a plugin that is mid-teardown just fails its send, which is
/// swallowed (`broadcast`'s best-effort law — nothing prints; a dead owner's
/// action drops silently, the store's reaper drops its panels at the same
/// visibility boundary).
///
/// `handles` / `type_keys` are the quad target's selection at dispatch time;
/// `pick_point` is a best-effort world point (the host supplies `[0.0; 3]`
/// where none is available, see the pick path's host dispatch).
pub fn publish_quad_action(
    plugin_id: &str,
    panel_id: &str,
    control_id: &str,
    handles: Vec<document::Handle>,
    type_keys: Vec<String>,
    pick_point: [f64; 3],
) {
    let notification = HostNotification::QuadAction {
        panel_id: panel_id.to_string(),
        control_id: control_id.to_string(),
        handles,
        type_keys,
        pick_point,
    };
    #[cfg(test)]
    record_test_dispatch(&notification);
    crate::plugin::external::with_manager(|mgr| {
        if let Some((process, _api_version, alive)) = mgr.grip_endpoint(plugin_id) {
            if alive {
                // Best-effort send: a mid-teardown failure is swallowed like
                // every notification send.
                let _ = process.notify_plugin(None, notification);
            }
        }
        // A dead owner's action drops silently — the same visibility
        // boundary reaps its panels from the store.
    });
}

/// V4 notification handler installed on the plugin manager.
///
/// Forwards REPL status messages to the log; other notifications are handled
/// by the manager's per-plugin routing.
pub fn notification_handler() -> NotificationHandler {
    Arc::new(|plugin_id, _command_id, notification| {
        match notification {
            PluginNotification::ReplStatus { status, message } => {
                eprintln!("[{plugin_id}] REPL status {status}: {message}");
            }
            // API v13 attach determinism: the runner's main loop entered and
            // is draining — its notification channel is verifiably live.
            // The ack is ENQUEUED here (this handler runs on the V4 reader
            // thread and must never block: taking the manager lock from
            // here would deadlock the very handshakes the ack rides — the
            // boot loader holds the lock while spawning). The main thread
            // processes the queue at its next message boundary
            // (`DrainPluginRequests`), attaching the channel and flushing
            // everything deferred during the boot window; the broadcasts
            // keep deferring until then, so nothing is lost.
            PluginNotification::ChannelReady => {
                CHANNEL_READY_QUEUE
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .push(plugin_id.to_string());
            }
            // What a running plugin command reports for the status bar
            // (#3650); the main thread reads it with `take_command_status`.
            PluginNotification::Progress { percent } => {
                command_status(plugin_id, |status| status.percent = Some(percent.min(100)));
            }
            PluginNotification::Output { text } | PluginNotification::Error { text } => {
                let line = text
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or("");
                if !line.is_empty() {
                    let line = line.trim().to_string();
                    command_status(plugin_id, |status| status.line = Some(line));
                }
            }
            _ => {}
        }
    })
}

fn broadcast(notification: HostNotification) {
    #[cfg(test)]
    record_test_dispatch(&notification);
    crate::plugin::external::with_manager(|mgr| {
        mgr.broadcast_notification(None, notification);
    });
}

/// Announce the entity a double-click activated (the tail of the v53
/// notification stream): a double click that resolved an entity and took
/// none of the host's editors — no command started, no table cell edited —
/// reached for that entity. Routed per endpoint by the notification gate:
/// only plugins whose manifest api major declares the gate version receive
/// it (their runner is built against the enum that holds the variant),
/// older endpoints are skipped at the send. Best-effort like every
/// notification: a mid-teardown failure is swallowed.
pub fn publish_entity_activated(tab_id: u64, handle: document::Handle, kind: String) {
    let notification = HostNotification::EntityActivated {
        tab_id,
        handle,
        kind,
    };
    #[cfg(test)]
    record_test_dispatch(&notification);
    // The gate matches `HostNotification::EntityActivated`'s entry in the
    // runner's `notification_api_version`.
    crate::plugin::external::with_manager(|mgr| {
        let gated = notification.clone();
        mgr.broadcast_for_api(None, &|api: u32| (api >= 53).then(|| gated.clone()));
    });
}

// ── Running command status (#3650) ──────────────────────────────────────────
//
// The latest progress and output line each plugin reported, written by the
// reader-thread handler and read by the main thread while that plugin's
// command runs. Only the latest values matter, so this is a map, not a queue.

/// What a running plugin command reported last.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommandStatus {
    pub percent: Option<u8>,
    pub line: Option<String>,
}

static COMMAND_STATUS: std::sync::Mutex<Option<HashMap<String, CommandStatus>>> =
    std::sync::Mutex::new(None);

fn command_status(plugin_id: &str, update: impl FnOnce(&mut CommandStatus)) {
    let mut map = COMMAND_STATUS.lock().unwrap_or_else(|e| e.into_inner());
    update(
        map.get_or_insert_with(HashMap::new)
            .entry(plugin_id.to_string())
            .or_default(),
    );
}

/// The status `plugin_id` reported since the last call, cleared.
pub fn take_command_status(plugin_id: &str) -> Option<CommandStatus> {
    COMMAND_STATUS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_mut()
        .and_then(|map| map.remove(plugin_id))
}

// ── ChannelReady ack queue (API v13) ────────────────────────────────────────
//
// The reader-thread notification handler pushes attach acks here; the main
// thread drains them at message boundaries (see `drain_channel_ready_acks`),
// where taking the manager lock is safe. PROCESS-GLOBAL by necessity: the
// producer is a reader thread, the consumer the main thread. Stale acks for
// plugins removed meanwhile are ignored by name; an empty (handshake-window)
// ack resolves by elimination among unattached candidates.

static CHANNEL_READY_QUEUE: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

/// Process every queued ChannelReady ack on the main thread (API v13): mark
/// the named plugin's notification channel live and flush its deferred boot
/// window. An empty id is the handshake-window placeholder — the manager's
/// attach-by-elimination resolves it. Called from the `DrainPluginRequests`
/// boundary.
pub fn drain_channel_ready_acks() {
    let acks = std::mem::take(
        &mut *CHANNEL_READY_QUEUE
            .lock()
            .unwrap_or_else(|e| e.into_inner()),
    );
    for plugin_id in acks {
        crate::plugin::external::with_manager(|manager| {
            match manager.attach_notification_channel(&plugin_id) {
                ocs_plugin_api::process::AttachOutcome::Attached(count) => {
                    eprintln!(
                        "[{plugin_id}] notification channel attached \
                         ({count} deferred flushed)"
                    );
                }
                ocs_plugin_api::process::AttachOutcome::AlreadyAttached => {
                    eprintln!("[{plugin_id}] ChannelReady duplicate for a live channel; ignored");
                }
                ocs_plugin_api::process::AttachOutcome::Ambiguous(waiting) => {
                    eprintln!(
                        "[{plugin_id}] ChannelReady ambiguous ({waiting} unattached \
                         candidates); nothing attached - the boot grace covers it"
                    );
                }
                ocs_plugin_api::process::AttachOutcome::UnknownPlugin => {
                    eprintln!("[{plugin_id}] ChannelReady from an unloaded plugin; ignored");
                }
            }
        });
    }
}

// ── Test-only dispatch observation ──────────────────────────────────────────
//
// App-level tests assert boundary dispatch behaviour through this per-thread
// log: `cargo test` runs each test on its own thread, so a thread-local log
// records exactly the notifications this test's app instance broadcast,
// without cross-test interference. One recorded entry stands for one fan-out
// to every loaded native plugin (the manager's broadcast), so counts here are
// counts per plugin.

#[cfg(test)]
thread_local! {
    static TEST_DISPATCH_LOG: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(test)]
fn record_test_dispatch(notification: &HostNotification) {
    let kind = match notification {
        HostNotification::DocumentChanged { version } => {
            format!("DocumentChanged({version})")
        }
        HostNotification::SelectionChanged { handles } => {
            format!("SelectionChanged({} handles)", handles.len())
        }
        HostNotification::DocumentOpened { tab_id } => format!("DocumentOpened({tab_id})"),
        HostNotification::DocumentTabClosed { tab_id } => format!("DocumentTabClosed({tab_id})"),
        HostNotification::DrawingChanged { tab_id, epoch } => {
            format!("DrawingChanged({tab_id}, {epoch})")
        }
        HostNotification::SelectionChangedV4 { tab_id, .. } => {
            format!("SelectionChangedV4({tab_id})")
        }
        HostNotification::DocumentChangedV4 { tab_id, version } => {
            format!("DocumentChangedV4({tab_id}, {version})")
        }
        HostNotification::CommandStateChanged { tab_id, command } => {
            format!("CommandStateChanged({tab_id}, {command:?})")
        }
        HostNotification::DocumentChangedRegions {
            entities, records, ..
        } => format!(
            "DocumentChangedRegions({} entities, {} records)",
            entities.len(),
            records.len()
        ),
        // API v15: owner-targeted quad actions (one entry per delivery, not
        // per fan-out — see publish_quad_action).
        HostNotification::QuadAction {
            panel_id,
            control_id,
            handles,
            ..
        } => format!(
            "QuadAction({panel_id}.{control_id}, {} handles)",
            handles.len()
        ),
        HostNotification::DocumentChangedDelta {
            added,
            modified,
            deleted,
            records,
            full_refresh_required,
            ..
        } => format!(
            "DocumentChangedDelta(+{}, ~{}, -{}, {} records{})",
            added.len(),
            modified.len(),
            deleted.len(),
            records.len(),
            if *full_refresh_required {
                ", FULL REFRESH REQUIRED"
            } else {
                ""
            }
        ),
        // API v29 (S08 equivalence): one entry per owner-targeted surface
        // event; identity is the per-surface sequence, so the log keeps it.
        HostNotification::PanelSurfaceEvent {
            panel_id,
            sequence,
            event,
        } => format!("PanelSurfaceEvent({panel_id}, seq {sequence}, {event:?})"),
        // API v51 (S08): one entry per owner-targeted panel action, with
        // the action name — a table edit or row activation of a host-paged
        // table rides the v7 frame.
        HostNotification::PanelAction {
            panel_id,
            control_id,
            action,
            ..
        } => format!("PanelAction({panel_id}.{control_id}, {action})"),
        // API v53: one entry per qualifying double-click, not one per
        // endpoint — the gate filters at the manager like every fan-out.
        HostNotification::EntityActivated { tab_id, handle, kind } => {
            format!("EntityActivated({tab_id}, {:X}, {kind})", handle.value())
        }
        HostNotification::LayersChanged { tab_id } => format!("LayersChanged({tab_id})"),
        // API v65: one entry per tab that came in front.
        HostNotification::TabActivated { tab_id } => format!("TabActivated({tab_id})"),
        HostNotification::PlotWaits { tab_id } => format!("PlotWaits({tab_id})"),
        HostNotification::SelectionPropertyEdited {
            tab_id,
            section_id,
            row_id,
            targets,
            value,
            ..
        } => format!(
            "SelectionPropertyEdited({tab_id}, {section_id}, {row_id}, {} targets, {value:?})",
            targets.len()
        ),
        _ => "Other".to_string(),
    };
    TEST_DISPATCH_LOG.with(|log| log.borrow_mut().push(kind));
}

/// Drain this thread's recorded plugin-notification broadcasts (test-only).
#[cfg(test)]
pub fn take_test_dispatch_log() -> Vec<String> {
    TEST_DISPATCH_LOG.with(|log| std::mem::take(&mut *log.borrow_mut()))
}

#[cfg(test)]
mod command_state_tests {
    use crate::app::{Message, OpenCADStudio};
    use crate::ui::command_line::CommandLineMsg;

    fn line(app: &mut OpenCADStudio, text: &str) -> Vec<String> {
        let _ = app.update(Message::CommandInput(text.to_string()));
        let _ = app.update(Message::CommandLine(CommandLineMsg::Submit));
        super::take_test_dispatch_log()
            .into_iter()
            .filter(|l| l.starts_with("CommandState"))
            .collect()
    }

    /// #6470: plugins hear the name users know a command by, and a command that
    /// asks for its text in the editor ends when the text is there.
    #[test]
    fn plugins_hear_known_names_and_mtext_runs_until_its_text_is_there() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.prefs.dyn_input = false;
        let _ = super::take_test_dispatch_log();
        let tab = app.tabs[app.active_tab].id;
        let told = |name: Option<&str>| format!("CommandStateChanged({tab}, {name:?})");
        for (typed, name) in [("RECTANG", "RECTANG"), ("POLYGON", "POLYGON"), ("CIRCLE", "CIRCLE"), ("ARC", "ARC")] {
            assert_eq!(line(&mut app, typed), [told(Some(name))]);
            let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
            let _ = super::take_test_dispatch_log();
        }
        assert_eq!(line(&mut app, "MTEXT"), [told(Some("MTEXT"))]);
        let mut log = line(&mut app, "0,0");
        log.extend(line(&mut app, "40,-20"));
        assert!(app.mtext_editor.is_some());
        assert_eq!(log, Vec::<String>::new());
        app.mtext_editor = None;
        app.publish_command_state();
        assert_eq!(super::take_test_dispatch_log(), [told(None)]);
    }

    /// #4659: a point modifier inside DIM is part of DIM, and a command a
    /// control request runs from start to end is told as both.
    #[test]
    fn a_command_is_told_once_and_a_whole_run_is_told_too() {
        let mut app = OpenCADStudio::new_for_test();
        let _ = app.automation_op(r#"{"op":"new"}"#);
        app.prefs.dyn_input = false;
        let _ = super::take_test_dispatch_log();
        let tab = app.tabs[app.active_tab].id;
        assert_eq!(line(&mut app, "DIM"), [format!("CommandStateChanged({tab}, Some(\"DIM\"))")]);
        assert_eq!(line(&mut app, "FROM"), Vec::<String>::new());
        for _ in 0..4 {
            let _ = app.update(Message::CommandLine(CommandLineMsg::Escape));
        }
        let _ = super::take_test_dispatch_log();
        assert!(app.tabs[app.active_tab].active_cmd.is_none(), "{:?} {:?}", app.tabs[app.active_tab].active_cmd.as_ref().map(|c| c.name()), app.tabs[app.active_tab].suspended_cmd.as_ref().map(|c| c.name()));
        let _ = app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10 "}"#);
        let log: Vec<String> = super::take_test_dispatch_log()
            .into_iter()
            .filter(|l| l.starts_with("CommandState"))
            .collect();
        assert_eq!(
            log,
            [
                format!("CommandStateChanged({tab}, Some(\"LINE\"))"),
                format!("CommandStateChanged({tab}, None)"),
            ]
        );
    }
}
