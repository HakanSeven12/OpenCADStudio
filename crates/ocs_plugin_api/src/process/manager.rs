//! Process manager for out-of-process plugins.
//!
//! `PluginManager` is the host's owner of every loaded plugin process. It is
//! responsible for:
//!
//! - Spawning plugins via [`PluginProcess::spawn`] and building their ribbon
//!   modules.
//! - Routing commands to plugins through [`PluginManager::dispatch`].
//! - Broadcasting host notifications to every alive V4 plugin via
//!   [`PluginManager::broadcast_notification`].
//! - Surfacing dead plugins and per-plugin errors in [`DispatchResult`].
//!
//! Notifications are V4-only: `broadcast_notification` skips non-V4 processes.
//! The plugin-to-host notification handler (set via
//! [`PluginManager::set_notification_handler`]) runs on the V4 reader thread
//! and must not block. For heavy work, forward the notification to a channel.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::Duration;

use crate::host::{HostApi, HostNotification, PluginNotification};
use crate::process::{PluginError, PluginProcess};
use crate::ribbon::owned::{to_shared_module, OwnedEntityClasses, SharedCadModule};

/// Maximum notifications parked in the boot-window `attach.pending` queue
/// (review finding 6): a plugin that never acks its ChannelReady cannot grow
/// host memory without bound during the grace period.
const MAX_PENDING_ATTACH: usize = 256;

/// Callback the host installs to receive plugin-to-host notifications.
pub type NotificationHandler = Arc<dyn Fn(&str, Option<u64>, PluginNotification) + Send + Sync>;

/// Owner of every spawned plugin process.
pub struct PluginManager {
    plugins: Vec<LoadedPlugin>,
    notification_handler: Option<NotificationHandler>,
}

thread_local! {
    /// Ids of plugins whose spawn/bootstrap is IN FLIGHT (`load_with_expected_id`
    /// began and has not returned): owner-scoped declarations (entity classes,
    /// quad panels, custom grips) arrive as nested requests during that window —
    /// the host is actively authenticated with the very process making them —
    /// but the registry entry does not exist until the load returns, and the
    /// empty-identity manifest call used to refuse them. Cleared when the load
    /// finishes (entry inserted) or fails, so a marker never outlives a plugin.
    ///
    /// Kept per THREAD, not per manager (#3602): the host's startup load fills
    /// a local manager and installs it only after every plugin has loaded, so
    /// a marker on that manager was invisible to the installed (empty) one the
    /// declaration law asks. Boot and its nested requests run on one thread.
    static BOOTING: std::cell::RefCell<std::collections::HashSet<String>> =
        std::cell::RefCell::new(std::collections::HashSet::new());
}

struct LoadedPlugin {
    process: Arc<PluginProcess>,
    /// The library and expected id it was loaded with, to start it again
    /// ([`PluginManager::restart_all`]).
    library: std::path::PathBuf,
    expected_id: Option<String>,
    module: SharedCadModule,
    /// Extra tabs (API v27), in `process.ribbon_tabs()` order; ids are
    /// `<plugin id>:<tab id>`.
    tabs: Vec<SharedCadModule>,
    /// The declared commands' own tab (stage S07), synthesized from the
    /// parsed commands' ribbon bindings; `None` when no command declares a
    /// binding. It joins the other tabs in [`Self::ribbon_modules`].
    declared_tab: Option<SharedCadModule>,
    /// API v13 notification-attach state (interior: broadcasts reach the
    /// manager through a shared reference): notifications to this process
    /// are deferred (parked) until its runner acks
    /// `PluginNotification::ChannelReady` — the main loop entered and is
    /// draining — or the boot grace window expires (an older runner never
    /// acks; the host cannot distinguish it from a slow boot, so after the
    /// grace the queue flushes, exactly like the dispatch table's boot
    /// retry heals the command side).
    attach: std::sync::Mutex<NotificationAttach>,
}

/// Per-plugin notification-attach bookkeeping (API v13).
#[derive(Default)]
struct NotificationAttach {
    attached: bool,
    /// Boot grace deadline (set at spawn); `None` once attached or expired.
    grace_deadline: Option<std::time::Instant>,
    /// Set when the grace expired without an ack (logged once).
    grace_expired: bool,
    /// Deferred boot-window notifications, flushed on attach or grace.
    pending: Vec<(Option<u64>, HostNotification)>,
}

/// The boot-grace window a runner has to ack `ChannelReady` before the
/// host treats it as an older (never-acking) runner and flushes anyway.
fn notification_boot_grace() -> std::time::Duration {
    std::time::Duration::from_millis(NOTIFICATION_BOOT_GRACE_MS.load(Ordering::Relaxed))
}

static NOTIFICATION_BOOT_GRACE_MS: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(60_000);

impl Default for PluginManager {
    fn default() -> Self {
        Self::new()
    }
}

/// Outcome of [`PluginManager::dispatch`].
#[derive(Default)]
pub struct DispatchResult {
    /// A plugin handled the command.
    pub handled: bool,
    /// An interactive command was started by a plugin.
    pub started: Option<(Arc<PluginProcess>, u64)>,
    /// Plugins whose process died before or during dispatch.
    pub dead_plugins: Vec<String>,
    /// Plugins that returned an error while trying to handle the command.
    pub errors: Vec<(String, String)>,
}

/// The outcome of [`PluginManager::attach_notification_channel`] — honest
/// diagnostics for the ChannelReady drain: the ambiguous case used to be
/// indistinguishable from a successful attach in the log (both printed as
/// "attached (0 deferred flushed)"), which masked the boot-death class.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AttachOutcome {
    /// The plugin's channel attached; N deferred boot notifications flushed.
    Attached(usize),
    /// A duplicate ack for an already-live channel; nothing to do.
    AlreadyAttached,
    /// An empty-id ack with several unattached candidates: ambiguous — the
    /// ack cannot name its plugin, nothing attached; the boot grace is the
    /// fallback (its flush path logs separately).
    Ambiguous(usize),
    /// No loaded plugin carries this id (a stale ack after an unload).
    UnknownPlugin,
}

/// A record schema a plugin declared for one of its record apps (API v47).
#[derive(Debug)]
pub struct RecordSchemaRef<'a> {
    /// Id of the plugin that declared the schema.
    pub owner_plugin_id: &'a str,
    /// The declared schema version.
    pub schema_version: u32,
    /// The schema as the plugin declared it, as parsed at spawn: the process
    /// keeps its declarations parsed once, so the reference borrows from the
    /// manager's process and nothing is cloned per read.
    pub schema: &'a serde_json::Value,
    /// Identity of the declaring process: unique per spawn and never reused,
    /// so a validator cached under it can never serve a reloaded plugin's
    /// changed schema.
    pub process_serial: u64,
}

/// The outcome of the record-schema lookup for one record app (API v47).
#[derive(Debug)]
pub enum RecordSchemaLookup<'a> {
    /// No loaded plugin declares a schema for the app; the write is not gated.
    Undeclared,
    /// The schema a plugin declared for the app.
    Declared(RecordSchemaRef<'a>),
    /// A loaded plugin whose manifest names the app has declarations the host
    /// cannot read: text that is not valid JSON, or a malformed entry. The
    /// write is refused — the gate is fail-closed.
    Unreadable {
        /// The plugin whose declarations cannot be read.
        plugin_id: &'a str,
        /// What cannot be read about them.
        reason: String,
    },
    /// Two loaded plugins declared a schema for the app (API v47); the
    /// conflict refuses the write. Both count: each declaring plugin's own
    /// manifest names the app, the declarations are readable and the entry
    /// well formed.
    Conflicted {
        /// The plugin whose declaration was seen first.
        first: &'a str,
        /// The second declaring plugin.
        second: &'a str,
    },
}

impl PluginManager {
    /// Create an empty manager.
    pub fn new() -> Self {
        Self {
            plugins: Vec::new(),
            notification_handler: None,
        }
    }

    /// Install a handler for plugin-to-host notifications. The handler runs on
    /// the V4 reader thread and must not block or allocate heavily; forward to
    /// a channel if heavy work is required. Should be set before [`load`] is
    /// called so notifications from newly loaded plugins are delivered.
    pub fn set_notification_handler(&mut self, handler: NotificationHandler) {
        self.notification_handler = Some(handler);
    }

    /// Spawn `cdylib_path` as a separate plugin process, build its ribbon
    /// module, and store it. Returns the plugin id on success.
    /// `known_kind` is the host's kind registry, for the declared
    /// commands' `applies_to` check.
    pub fn load(
        &mut self,
        cdylib_path: &Path,
        host: &mut dyn HostApi,
        known_kind: &dyn Fn(&str) -> bool,
        field_catalog: &dyn Fn(&str, &str) -> crate::recipe::RecipeFieldFact,
    ) -> Result<String, PluginError> {
        self.load_with_expected_id(cdylib_path, None, host, known_kind, field_catalog)
    }

    /// Unload a running plugin by id (case-insensitive), shutting down its
    /// runner subprocess and removing its shadow-copied binary.
    pub fn unload(&mut self, id: &str) -> bool {
        let before = self.plugins.len();
        self.plugins
            .retain(|p| !p.process.id().eq_ignore_ascii_case(id));
        self.plugins.len() != before
    }

    /// Like [`PluginManager::load`], but with the package's expected plugin id:
    /// the runner's self-declared manifest id must match (the transport stays
    /// the verified identity), the id must not collide with an already-loaded
    /// plugin, and the spawn bootstrap's declaration window carries it.
    pub fn load_with_expected_id(
        &mut self,
        cdylib_path: &Path,
        expected_id: Option<&str>,
        host: &mut dyn HostApi,
        known_kind: &dyn Fn(&str) -> bool,
        field_catalog: &dyn Fn(&str, &str) -> crate::recipe::RecipeFieldFact,
    ) -> Result<String, PluginError> {
        if let Some(expected) = expected_id {
            if self
                .plugins
                .iter()
                .any(|p| p.process.id().eq_ignore_ascii_case(expected))
            {
                return Err(PluginError::Runner(format!(
                    "a plugin with id `{expected}` is already loaded; refusing duplicate \
                     registration"
                )));
            }
        }
        let handler: NotificationHandler = match self.notification_handler.as_ref() {
            Some(h) => Arc::clone(h),
            None => Arc::new(|_id, _cmd, _notif| {}),
        };
        // A notification that arrives before the spawn pins the manifest id
        // carries the empty placeholder. The package-declared id names this
        // process from the start, so the ChannelReady ack of one of several
        // plugins booting together is not ambiguous (#3581).
        let handler: NotificationHandler = match expected_id {
            Some(expected) if !expected.is_empty() => {
                let expected = expected.to_string();
                Arc::new(move |id, command, notification| {
                    let id = if id.is_empty() { expected.as_str() } else { id };
                    handler(id, command, notification)
                })
            }
            _ => handler,
        };
        // The spawn bootstrap IS the declaration window: quad panels/classes/
        // grips register while GetManifest is still in flight (the spawn
        // attributes them to the package-declared id). Mark the boot so the
        // declaration law sees a live transport; every exit path closes it.
        let booting: Option<String> = expected_id.map(str::to_string);
        if let Some(id) = &booting {
            self.begin_boot(id);
        }
        let load = (|| {
            let process = PluginProcess::spawn(cdylib_path, host, handler, expected_id, known_kind, field_catalog)?;
            let id = process.id().to_string();
            if self
                .plugins
                .iter()
                .any(|p| p.process.id().eq_ignore_ascii_case(&id))
            {
                process.shutdown();
                return Err(PluginError::Runner(format!(
                    "a plugin with id `{id}` is already loaded; refusing duplicate registration"
                )));
            }
            let module = to_shared_module(
                id.clone(),
                process.tab_title().to_string(),
                process.ribbon().to_vec(),
            );
            let tabs = process
                .ribbon_tabs()
                .iter()
                .map(|tab| {
                    to_shared_module(
                        format!("{id}:{}", tab.id),
                        tab.title.clone(),
                        tab.groups.clone(),
                    )
                })
                .collect();
            // The declared commands' own tab (stage S07): one tab with a
            // button per bound command, built from the parsed commands the
            // spawn validated. No binding declares no tab.
            let declared_tab = crate::ribbon::owned::declared_commands_tab(&id, process.commands())
                .map(|(title, groups)| {
                    to_shared_module(format!("{id}::declared_commands"), title, groups)
                });
            self.plugins.push(LoadedPlugin {
                process: Arc::new(process),
                library: cdylib_path.to_path_buf(),
                expected_id: expected_id.map(str::to_string),
                module,
                tabs,
                declared_tab,
                attach: std::sync::Mutex::new(NotificationAttach {
                    grace_deadline: Some(std::time::Instant::now() + notification_boot_grace()),
                    ..Default::default()
                }),
            });
            Ok(id)
        })();
        if let Some(id) = &booting {
            self.end_boot(id);
        }
        load
    }

    /// Fan out a host notification to every alive V4 plugin. Per-process errors
    /// are logged; this is best-effort.
    ///
    /// API v13 attach determinism: a process whose runner has not acked
    /// `PluginNotification::ChannelReady` yet gets the notification DEFERRED
    /// (parked, flushed on attach) — a fresh boot's notifications can never
    /// race the runner's startup and vanish. The boot grace bounds the
    /// deferral for older runners that never ack: past the deadline the
    /// queue flushes once (logged), and the process is treated as attached
    /// from then on.
    pub fn broadcast_notification(&self, command_id: Option<u64>, notification: HostNotification) {
        let since = notification.since_api();
        self.broadcast_for_api(command_id, &|api| {
            (api >= since).then(|| notification.clone())
        });
    }

    /// Fan out a notification chosen PER PLUGIN by its manifest API major
    /// (`None` skips the endpoint entirely). Same deferral/boot-window
    /// semantics and best-effort error handling as
    /// [`Self::broadcast_notification`]; the per-endpoint choice lets a v22+
    /// plugin receive an O(1) digest while pre-v22 plugins keep the exact
    /// legacy streams.
    pub fn broadcast_for_api(
        &self,
        command_id: Option<u64>,
        for_api: &dyn Fn(u32) -> Option<HostNotification>,
    ) {
        for p in &self.plugins {
            if !p.process.is_alive() || !p.process.is_v4() {
                continue;
            }
            let notification = match for_api(p.process.manifest().api_version) {
                Some(notification) => notification,
                None => continue,
            };
            let flush_now = {
                let mut attach = p.attach.lock().unwrap_or_else(|e| e.into_inner());
                if attach.attached {
                    false
                } else if attach
                    .grace_deadline
                    .is_some_and(|deadline| std::time::Instant::now() >= deadline)
                {
                    // Boot grace expired: an older runner never acks. Flush
                    // the parked boot window once (logged) and treat the
                    // channel as live from here on.
                    if !attach.grace_expired {
                        attach.grace_expired = true;
                        eprintln!(
                            "[plugin] {} did not ack ChannelReady within the boot grace; \
                             flushing {} deferred notifications (older runner assumed)",
                            p.process.id(),
                            attach.pending.len()
                        );
                    }
                    attach.attached = true;
                    attach.grace_deadline = None;
                    let pending = std::mem::take(&mut attach.pending);
                    for (cid, deferred) in pending {
                        if let Err(e) = p.process.notify_plugin(cid, deferred) {
                            eprintln!(
                                "[plugin] deferred notification flush failed for {}: {e}",
                                p.process.id()
                            );
                        }
                    }
                    // The new notification follows below through the normal
                    // send path.
                    true
                } else {
                    // Bounded park (review finding 6): a never-acking plugin
                    // during the boot grace cannot grow host memory without
                    // bound; the OLDEST parked is dropped (the plugin's
                    // listener never saw it anyway).
                    if attach.pending.len() >= MAX_PENDING_ATTACH {
                        attach.pending.remove(0);
                        if crate::process::verbose() {
                            eprintln!(
                                "[plugin] dropped the oldest boot-window notification for {} \
                                 ({} parked)",
                                p.process.id(),
                                attach.pending.len()
                            );
                        }
                    }
                    attach.pending.push((command_id, notification.clone()));
                    if crate::process::verbose() {
                        eprintln!(
                            "[plugin] deferring notification for {} until ChannelReady \
                             ({} parked)",
                            p.process.id(),
                            attach.pending.len()
                        );
                    }
                    continue;
                }
            };
            let _ = flush_now;
            if let Err(e) = p.process.notify_plugin(command_id, notification.clone()) {
                eprintln!(
                    "[plugin] broadcast_notification failed for {}: {e}",
                    p.process.id()
                );
            }
        }
    }

    /// Selection-boundary router (v22): API-22+ endpoints receive the O(1)
    /// `SelectionChangedDigest`; older endpoints keep the tab-tagged handle
    /// list (`SelectionChangedV4`) and, when `legacy_plain` is set (the app's
    /// own selection boundary), the plain `SelectionChanged` after it, as
    /// before v22.
    pub fn broadcast_selection_changed(
        &self,
        tab_id: u64,
        handles: &[crate::ipc::protocol::Handle],
        revision: u64,
        legacy_plain: bool,
    ) {
        let count = handles.len() as u64;
        self.broadcast_for_api(None, &|api: u32| match api {
            22.. => Some(HostNotification::SelectionChangedDigest {
                tab_id,
                revision,
                count,
            }),
            _ => Some(HostNotification::SelectionChangedV4 {
                tab_id,
                handles: handles.to_vec(),
            }),
        });
        if legacy_plain {
            self.broadcast_for_api(None, &|api: u32| {
                (api < 22).then(|| HostNotification::SelectionChanged {
                    handles: handles.to_vec(),
                })
            });
        }
    }

    /// Mark a plugin's notification channel verifiably live and flush every
    /// notification deferred during its boot window (API v13). Called when
    /// the runner acks `PluginNotification::ChannelReady`.
    pub fn attach_notification_channel(&self, plugin_id: &str) -> AttachOutcome {
        // A handshake-window ack may reach the reader thread before the spawn
        // thread has pinned the manifest id (the empty placeholder id): the
        // ack itself is what proves the channel is live, so attach by
        // elimination — but only when exactly one plugin waits. With several
        // booting at once the ack is ambiguous; the boot grace covers them.
        if plugin_id.is_empty() {
            let unattached =
                |p: &&LoadedPlugin| !p.attach.lock().unwrap_or_else(|e| e.into_inner()).attached;
            let mut waiting = self
                .plugins
                .iter()
                .enumerate()
                .filter(|(_, p)| unattached(p))
                .map(|(index, _)| index);
            return match (waiting.next(), waiting.next()) {
                (Some(index), None) => self.attach_by_index(index),
                (None, _) => AttachOutcome::AlreadyAttached,
                (_, _) => AttachOutcome::Ambiguous(self.plugins.iter().filter(unattached).count()),
            };
        }
        match self
            .plugins
            .iter()
            .position(|p| p.process.id().eq_ignore_ascii_case(plugin_id))
        {
            Some(index) => self.attach_by_index(index),
            None => AttachOutcome::UnknownPlugin,
        }
    }

    /// Attach one plugin by index (shared helper).
    fn attach_by_index(&self, index: usize) -> AttachOutcome {
        let p = &self.plugins[index];
        let pending = {
            let mut attach = p.attach.lock().unwrap_or_else(|e| e.into_inner());
            if attach.attached {
                // A second ack (runner restart on the same process, a
                // duplicate frame): idempotent, nothing deferred.
                return AttachOutcome::AlreadyAttached;
            }
            attach.attached = true;
            attach.grace_deadline = None;
            std::mem::take(&mut attach.pending)
        };
        let flushed = pending.len();
        if flushed > 0 {
            eprintln!(
                "[plugin] {} acked ChannelReady; flushing {} deferred boot notifications",
                p.process.id(),
                flushed
            );
        }
        for (command_id, notification) in pending {
            if let Err(e) = p.process.notify_plugin(command_id, notification) {
                eprintln!(
                    "[plugin] deferred notification flush failed for {}: {e}",
                    p.process.id()
                );
            }
        }
        AttachOutcome::Attached(flushed)
    }

    /// Whether a plugin's notification channel has been acked live (or the
    /// boot grace has passed for an older runner).
    pub fn notification_channel_attached(&self, plugin_id: &str) -> Option<bool> {
        self.plugins
            .iter()
            .find(|p| p.process.id() == plugin_id)
            .map(|p| p.attach.lock().unwrap_or_else(|e| e.into_inner()).attached)
    }

    /// Deferred-boot-notification count for one plugin (diagnostics).
    pub fn pending_notification_count(&self, plugin_id: &str) -> Option<usize> {
        self.plugins
            .iter()
            .find(|p| p.process.id() == plugin_id)
            .map(|p| {
                p.attach
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .pending
                    .len()
            })
    }

    /// Ribbon modules for alive, non-disabled plugins, sorted by `ribbon_order`.
    pub fn ribbon_modules<F: Fn(&str) -> bool>(
        &self,
        is_disabled: F,
    ) -> Vec<(i32, SharedCadModule)> {
        let mut out: Vec<(i32, SharedCadModule)> = self
            .plugins
            .iter()
            .filter(|p| !is_disabled(p.process.id()) && p.process.is_alive())
            .flat_map(|p| {
                let order = p.process.manifest().ribbon_order;
                std::iter::once(&p.module)
                    .chain(&p.tabs)
                    .chain(p.declared_tab.iter())
                    .map(move |module| (order, module.clone()))
            })
            .collect();
        out.sort_by_key(|(order, _)| *order);
        out
    }

    /// Each alive, non-disabled plugin with its ribbon modules, sorted as
    /// [`Self::ribbon_modules`]: the process and its modules.
    pub fn plugin_modules<F: Fn(&str) -> bool>(
        &self,
        is_disabled: F,
    ) -> Vec<(Arc<PluginProcess>, Vec<SharedCadModule>)> {
        let mut out: Vec<_> = self
            .plugins
            .iter()
            .filter(|p| !is_disabled(p.process.id()) && p.process.is_alive())
            .map(|p| {
                let modules = std::iter::once(&p.module)
                    .chain(&p.tabs)
                    .chain(p.declared_tab.iter());
                (Arc::clone(&p.process), modules.cloned().collect())
            })
            .collect();
        out.sort_by_key(|(process, _): &(Arc<PluginProcess>, _)| process.manifest().ribbon_order);
        out
    }

    /// The contextual tabs (API v27) of alive, non-disabled plugins, as
    /// `(ribbon module id, rule)`.
    pub fn contextual_tabs<F: Fn(&str) -> bool>(
        &self,
        is_disabled: F,
    ) -> Vec<(&'static str, crate::ribbon::ContextualTab)> {
        let mut out = Vec::new();
        for p in &self.plugins {
            if is_disabled(p.process.id()) || !p.process.is_alive() {
                continue;
            }
            for (module, tab) in p.tabs.iter().zip(p.process.ribbon_tabs()) {
                if let Some(rule) = &tab.contextual {
                    out.push((crate::ribbon::CadModule::id(module), rule.clone()));
                }
            }
        }
        out
    }

    /// Dispatch `cmd` to each plugin until one handles it.
    ///
    /// `is_disabled` is called for each plugin id so the host can filter
    /// disabled plugins without exposing its set type to the crate.
    pub fn dispatch<F: Fn(&str) -> bool>(
        &self,
        host: &mut dyn HostApi,
        cmd: &str,
        is_disabled: F,
    ) -> DispatchResult {
        let mut result = DispatchResult::default();
        for p in &self.plugins {
            let id = p.process.id().to_string();
            if is_disabled(&id) {
                continue;
            }
            if !p.process.is_alive() {
                result.dead_plugins.push(id);
                continue;
            }
            let process = Arc::clone(&p.process);
            let mut on_start = |command_id: u64| {
                result.started = Some((Arc::clone(&process), command_id));
            };
            match p.process.dispatch(host, cmd, &mut on_start) {
                Ok(true) => {
                    result.handled = true;
                    return result;
                }
                Ok(false) => {}
                Err(e) => result.errors.push((id, e.to_string())),
            }
        }
        result
    }

    /// Plugin ids currently loaded.
    pub fn ids(&self) -> Vec<String> {
        self.plugins
            .iter()
            .map(|p| p.process.id().to_string())
            .collect()
    }

    /// Legacy runners have no reader thread to signal a disconnect.
    pub fn has_legacy_runners(&self) -> bool {
        self.plugins.iter().any(|p| !p.process.is_v4())
    }

    /// The process of the loaded plugin `id`, for host calls that outlive a
    /// manager borrow (AI tool calls serve nested HostApi requests).
    /// The loaded plugins that declare region decoders (API v66): id,
    /// library and declared decoders, to start their decoding instances
    /// ([`PluginProcess::spawn_region_decoder`]).
    pub fn region_decoder_sources(
        &self,
    ) -> Vec<(String, std::path::PathBuf, Vec<super::RegionDecoderSpec>)> {
        self.plugins
            .iter()
            .filter_map(|p| {
                let specs = p.process.region_decoder_specs();
                (!specs.is_empty()).then(|| {
                    (p.process.id().to_string(), p.library.clone(), specs)
                })
            })
            .collect()
    }

    pub fn process(&self, id: &str) -> Option<Arc<PluginProcess>> {
        self.plugins
            .iter()
            .find(|p| p.process.id() == id)
            .map(|p| Arc::clone(&p.process))
    }

    /// Ids of loaded plugins whose processes are currently alive (API v11).
    pub fn alive_ids(&self) -> Vec<String> {
        self.plugins
            .iter()
            .filter(|p| p.process.is_alive())
            .map(|p| p.process.id().to_string())
            .collect()
    }

    /// Live endpoint of one loaded plugin for custom-grip event routing (API
    /// v11): its process handle, its declared API version, and whether the
    /// process is alive. `None` when no plugin with that id is loaded.
    pub fn grip_endpoint(&self, id: &str) -> Option<(Arc<PluginProcess>, u32, bool)> {
        self.plugins.iter().find(|p| p.process.id() == id).map(|p| {
            (
                Arc::clone(&p.process),
                p.process.manifest().api_version,
                p.process.is_alive(),
            )
        })
    }

    /// The live, enabled plugins whose manifest `xdata_apps` name one of
    /// `apps`, in load order (API v53 double-click routing).
    pub fn xdata_owners(
        &self,
        apps: &[&str],
        disabled: impl Fn(&str) -> bool,
    ) -> Vec<Arc<PluginProcess>> {
        self.plugins
            .iter()
            .map(|p| &p.process)
            .filter(|process| !disabled(process.id()) && process.is_alive())
            .filter(|process| {
                process
                    .manifest()
                    .xdata_apps
                    .iter()
                    .any(|app| apps.iter().any(|a| a.eq_ignore_ascii_case(app)))
            })
            .map(Arc::clone)
            .collect()
    }

    /// Mark a plugin's boot as in flight: between this and [`Self::end_boot`],
    /// the owner-scoped declaration laws treat `id` as a live, authenticated
    /// transport (the spawn is actively talking to that process — see the
    /// docs on `BOOTING`). Callers must pair this with `end_boot` on
    /// every return path (a leaked marker would make a never-loaded id
    /// declare owner-scoped state forever).
    pub fn begin_boot(&self, id: &str) {
        BOOTING.with(|b| b.borrow_mut().insert(id.to_string()));
    }

    /// Close the in-flight boot marker for `id` (idempotent).
    pub fn end_boot(&self, id: &str) {
        BOOTING.with(|b| b.borrow_mut().remove(id));
    }

    /// Whether owner-scoped declarations from `id` are attributable to a real,
    /// current transport: either the loaded registry entry is alive, or the
    /// plugin's spawn/bootstrap is in flight right now (its manifest will
    /// confirm the id before the load returns). This is the declaration law's
    /// gate ONLY — grip event routing keeps the stricter live-channel check.
    pub fn declaration_endpoint_alive(&self, id: &str) -> bool {
        if self.grip_endpoint(id).is_some_and(|(_, _, alive)| alive) {
            return true;
        }
        BOOTING.with(|b| b.borrow().contains(id))
    }

    /// Command names advertised by every alive, non-disabled plugin: each
    /// ribbon tool's command id plus the manifest's `command_prefixes`. The
    /// host merges these into command-line autocomplete so plugin commands are
    /// discoverable by typing (#272).
    pub fn command_names<F: Fn(&str) -> bool>(&self, is_disabled: F) -> Vec<String> {
        let mut out = Vec::new();
        for p in &self.plugins {
            if is_disabled(p.process.id()) || !p.process.is_alive() {
                continue;
            }
            for group in p.process.ribbon() {
                out.append(&mut group.command_ids());
            }
            for tab in p.process.ribbon_tabs() {
                for group in &tab.groups {
                    out.append(&mut group.command_ids());
                }
            }
            out.extend(p.process.manifest().command_prefixes.iter().cloned());
        }
        out
    }

    /// Whether an alive, non-disabled plugin advertises `verb`: a ribbon
    /// tool's command id, or a word that starts with one of its manifest's
    /// `command_prefixes` (case-insensitive). The host asks this before a
    /// command runs, so that it can draw a frame first: a plugin command keeps
    /// the UI thread until it returns. A plugin may handle commands it does not
    /// advertise; those run without that frame.
    pub fn advertises_command<F: Fn(&str) -> bool>(&self, verb: &str, is_disabled: F) -> bool {
        self.command_advertiser(verb, is_disabled).is_some()
    }

    /// The name of the plugin that advertises `verb`
    /// ([`Self::advertises_command`]).
    pub fn command_advertiser<F: Fn(&str) -> bool>(
        &self,
        verb: &str,
        is_disabled: F,
    ) -> Option<String> {
        let verb = verb.to_ascii_uppercase();
        if verb.is_empty() {
            return None;
        }
        let plugin =
            self.plugins.iter().find(|p| {
                if is_disabled(p.process.id()) || !p.process.is_alive() {
                    return false;
                }
                p.process.manifest().command_prefixes.iter().any(|prefix| {
                    !prefix.is_empty() && verb.starts_with(&prefix.to_ascii_uppercase())
                }) || p
                    .process
                    .ribbon()
                    .iter()
                    .flat_map(|group| group.command_ids())
                    .any(|id| id.eq_ignore_ascii_case(&verb))
            })?;
        Some(plugin.process.manifest().name.clone())
    }

    /// The plugin to dispatch `verb` to without waiting (#3650): the one
    /// alive, non-disabled plugin that advertises it, if it speaks V4 and its
    /// notification channel is attached. `None` when no plugin or more than
    /// one advertises it, or that one cannot: dispatch the waiting way.
    pub fn detached_dispatch_target<F: Fn(&str) -> bool>(
        &self,
        verb: &str,
        is_disabled: F,
    ) -> Option<Arc<PluginProcess>> {
        let verb = verb.to_ascii_uppercase();
        if verb.is_empty() {
            return None;
        }
        let mut advertising = self.plugins.iter().filter(|p| {
            !is_disabled(p.process.id())
                && p.process.is_alive()
                && (p.process.manifest().command_prefixes.iter().any(|prefix| {
                    !prefix.is_empty() && verb.starts_with(&prefix.to_ascii_uppercase())
                }) || p
                    .process
                    .ribbon()
                    .iter()
                    .flat_map(|group| group.command_ids())
                    .any(|id| id.eq_ignore_ascii_case(&verb)))
        });
        let target = advertising.next()?;
        if advertising.next().is_some()
            || !target.process.is_v4()
            || self.notification_channel_attached(target.process.id()) != Some(true)
        {
            return None;
        }
        Some(Arc::clone(&target.process))
    }

    /// Entity-class declarations of every alive, non-disabled plugin that
    /// made one (API v10), in load order, as `(plugin id, declaration)`.
    ///
    /// The host consults this at display time only — never cached — so the
    /// result always mirrors the live loaded set: a plugin that failed to
    /// load, is disabled, was removed, or whose process has died contributes
    /// nothing, and entities it stamped fall back to their native type names.
    pub fn entity_class_declarations<F: Fn(&str) -> bool>(
        &self,
        is_disabled: F,
    ) -> Vec<(String, OwnedEntityClasses)> {
        let mut out = Vec::new();
        for p in &self.plugins {
            if is_disabled(p.process.id()) || !p.process.is_alive() {
                continue;
            }
            if let Some(classes) = p.process.manifest().entity_classes.clone() {
                out.push((p.process.id().to_string(), classes));
            }
        }
        out
    }

    /// The record schema declared for `app_name`, if any (API v47). A plugin's
    /// declarations are the JSON text from `PluginProcess::declarations()`,
    /// parsed once at spawn: top level key `record_schemas` holds a list of
    /// `{ "app", "schema_version", "schema" }`. Only schemas whose `app` is
    /// named in the same plugin's manifest (`xdata_apps`) count. Nothing is
    /// cached here. A plugin whose manifest names the app but whose
    /// declarations cannot be read answers
    /// [`RecordSchemaLookup::Unreadable`] — the write is refused, not left
    /// ungated. Two counting declarations for the same app answer
    /// [`RecordSchemaLookup::Conflicted`] instead of the first one winning.
    pub fn record_schema(&self, app_name: &str) -> RecordSchemaLookup<'_> {
        let mut first: Option<RecordSchemaRef<'_>> = None;
        for p in &self.plugins {
            let process = &p.process;
            if !process
                .manifest()
                .xdata_apps
                .iter()
                .any(|app| app == app_name)
            {
                continue;
            }
            // This plugin's manifest names the app, so its declarations
            // decide the gate for the app: what cannot be read is refused.
            let Some(json) = process.declarations_json() else {
                if process.declarations().is_some() {
                    return RecordSchemaLookup::Unreadable {
                        plugin_id: process.id(),
                        reason: "the declarations text is not valid JSON".to_owned(),
                    };
                }
                // No declarations at all: the plugin declares no schemas.
                continue;
            };
            let Some(entries) = json.get("record_schemas") else {
                // Declarations without schemas (capabilities only).
                continue;
            };
            let Some(entries) = entries.as_array() else {
                return RecordSchemaLookup::Unreadable {
                    plugin_id: process.id(),
                    reason: "record_schemas is not a list".to_owned(),
                };
            };
            for entry in entries {
                let Some(declared_app) = entry.get("app").and_then(|v| v.as_str()) else {
                    return RecordSchemaLookup::Unreadable {
                        plugin_id: process.id(),
                        reason: "an entry has no app name".to_owned(),
                    };
                };
                if declared_app != app_name {
                    continue;
                }
                let schema = entry
                    .get("schema")
                    .filter(|schema| schema.is_object() || schema.is_array());
                let schema_version = entry
                    .get("schema_version")
                    .and_then(|v| v.as_u64())
                    .and_then(|v| u32::try_from(v).ok());
                let (Some(schema), Some(schema_version)) = (schema, schema_version) else {
                    return RecordSchemaLookup::Unreadable {
                        plugin_id: process.id(),
                        reason: format!(
                            "the schema entry for {app_name:?} is malformed (schema_version \
                             must be a number, schema an object or array)"
                        ),
                    };
                };
                let found = RecordSchemaRef {
                    owner_plugin_id: process.id(),
                    schema_version,
                    schema,
                    process_serial: process.serial,
                };
                if let Some(previous) = &first {
                    return RecordSchemaLookup::Conflicted {
                        first: previous.owner_plugin_id,
                        second: found.owner_plugin_id,
                    };
                }
                first = Some(found);
                break;
            }
        }
        match first {
            Some(found) => RecordSchemaLookup::Declared(found),
            None => RecordSchemaLookup::Undeclared,
        }
    }

    /// Declared commands of every alive, non-disabled plugin (API v47,
    /// stage S07), in load order as `(plugin id, commands)` — the bridge
    /// read `plugin_commands` lists them. Consulted at read time only,
    /// never cached, so the result always mirrors the live loaded set: a
    /// plugin that failed to load, is disabled or whose process has died
    /// contributes nothing.
    pub fn declared_commands<F: Fn(&str) -> bool>(
        &self,
        is_disabled: F,
    ) -> Vec<(String, Vec<crate::ops::DeclaredCommand>)> {
        let mut out = Vec::new();
        for p in &self.plugins {
            if is_disabled(p.process.id()) || !p.process.is_alive() {
                continue;
            }
            let commands = p.process.commands().to_vec();
            if !commands.is_empty() {
                out.push((p.process.id().to_string(), commands));
            }
        }
        out
    }

    /// One declared command of one loaded plugin by ids (API v47, S07), for
    /// the bridge run `plugin_command`. An unknown plugin or command id
    /// answers none, exactly like [`Self::process`], and so does a plugin
    /// whose process has died — the list read serves no command of a dead
    /// process, and the run resolves through here.
    pub fn declared_command(
        &self,
        plugin_id: &str,
        command_id: &str,
    ) -> Option<crate::ops::DeclaredCommand> {
        let plugin = self
            .plugins
            .iter()
            .find(|p| p.process.id() == plugin_id)?;
        if !plugin.process.is_alive() {
            return None;
        }
        plugin
            .process
            .commands()
            .iter()
            .find(|command| command.id == command_id)
            .cloned()
    }

    /// Drain any plugin→host requests that have arrived asynchronously across
    /// all loaded plugins. Errors are logged; this is best-effort.
    /// `on_start_interactive` gets the interactive command a plugin starts
    /// outside a host call, say on a press of its panel's button.
    pub fn drain_requests(
        &self,
        host: &mut dyn HostApi,
        on_start_interactive: &mut dyn FnMut(&Arc<PluginProcess>, u64),
    ) {
        for p in &self.plugins {
            if !p.process.is_alive() {
                // A plugin that went away with an undo group open: the group
                // is closed exactly as the plugin's own end would close it,
                // so it lands its step or is discarded and stops blocking
                // the tab.
                host.close_plugin_undo_groups(p.process.id());
                continue;
            }
            let mut on_start = |command_id| on_start_interactive(&p.process, command_id);
            if let Err(e) = p.process.drain_requests(host, &mut on_start) {
                // An early error can leave additional frames in the queue.
                crate::process::note_background_work();
                eprintln!("[plugin] drain_requests failed for {}: {e}", p.process.id());
            }
        }
    }

    /// Answer the waiting requests for drawings that are no longer open: a
    /// plugin thread waiting for one would wait forever.
    pub fn refuse_closed_tabs(&self, is_open: &dyn Fn(u64) -> bool) {
        for p in self.plugins.iter().filter(|p| p.process.is_alive()) {
            if let Err(e) = p.process.refuse_closed_tabs(is_open) {
                eprintln!("[plugin] refuse_closed_tabs failed for {}: {e}", p.process.id());
            }
        }
    }

    /// Show the command-line messages plugins sent during calls that had no
    /// host surface (an interactive step, a prompt query).
    pub fn replay_held_messages(&self, host: &mut dyn HostApi) {
        for p in &self.plugins {
            p.process.replay_held_messages(host);
        }
    }

    /// Drain any plugin stdout/stderr lines that have accumulated across all
    /// loaded plugins. Errors are logged; this is best-effort.
    pub fn drain_io(&self) -> Vec<crate::process::PluginIoLine> {
        let mut out = Vec::new();
        for p in &self.plugins {
            // NO is_alive gate: the "dead" flag can be set by a mere call
            // timeout while the OS runner is alive and its stderr holds the
            // ONLY trace of the hang (e.g. a plugin's dispatch echo never
            // printed anywhere else). A dead process's pipes drain EOF
            // instantly, so the un-gated drain costs nothing.
            out.extend(p.process.drain_io());
        }
        out
    }

    /// Shut down and remove the plugin with `id` from the manager.
    ///
    /// Returns `true` if a plugin with that id was found and removed. The
    /// process is killed and waited on so its DLL is released; this is intended
    /// for uninstall, where the caller needs the files to become deletable on
    /// Windows.
    pub fn remove(&mut self, id: &str) -> bool {
        let Some(index) = self.plugins.iter().position(|p| p.process.id() == id) else {
            return false;
        };
        let plugin = self.plugins.remove(index);
        plugin
            .process
            .shutdown_and_wait(Duration::from_secs(5))
            .is_some()
    }

    /// Start every loaded plugin again from its library, in load order. A
    /// runner reads what the host passes at spawn (the UI language,
    /// `OCS_LANGUAGE`) once, so this is how a change of it reaches plugins.
    /// Each old runner is shut down before its new one starts; a plugin that
    /// fails to start again is dropped and its error returned.
    pub fn restart_all(
        &mut self,
        host: &mut dyn HostApi,
        known_kind: &dyn Fn(&str) -> bool,
        field_catalog: &dyn Fn(&str, &str) -> crate::recipe::RecipeFieldFact,
    ) -> Vec<(String, Result<(), PluginError>)> {
        let plugins = std::mem::take(&mut self.plugins);
        let mut results = Vec::with_capacity(plugins.len());
        for plugin in plugins {
            let id = plugin.process.id().to_string();
            plugin.process.shutdown();
            let result = self
                .load_with_expected_id(
                    &plugin.library,
                    plugin.expected_id.as_deref(),
                    host,
                    known_kind,
                    field_catalog,
                )
                .map(|_| ());
            results.push((id, result));
        }
        results
    }

    /// Begin asynchronous shutdown of every plugin process.
    ///
    /// Kills every child synchronously on the calling thread and moves the
    /// blocking `wait()` calls into a single detached reaper thread, so host
    /// shutdown is fast regardless of how many plugins are loaded.
    pub fn shutdown_all(&mut self) {
        let plugins = std::mem::take(&mut self.plugins);
        for p in plugins {
            p.process.shutdown();
        }
    }
}

impl Drop for PluginManager {
    fn drop(&mut self) {
        self.shutdown_all();
    }
}

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;

    /// The drain loop's teardown for a plugin whose process is gone: a
    /// crash, a disconnect, or a call that hit its time limit (which marks
    /// the connection dead) all leave `is_alive()` false, and the next
    /// drain pass closes the open undo groups the plugin left, so they
    /// cannot block the tab. Without the hook the drain pass serves no
    /// request for a dead process and the group would stay held.
    #[test]
    fn drain_requests_closes_the_undo_groups_of_a_dead_plugin() {
        use std::cell::RefCell;

        struct EmptyReader;
        impl crate::host::DocumentReader for EmptyReader {
            fn entity_count(&self) -> usize {
                0
            }
            fn for_each_entity(&self, _f: &mut dyn FnMut(crate::host::ReaderEntity<'_>)) {}
            fn layer_name(&self, _handle: document::Handle) -> Option<&str> {
                None
            }
            fn app_id_name(&self, _handle: document::Handle) -> Option<&str> {
                None
            }
        }

        /// Records the teardown calls the drain pass makes.
        struct RecordingHost {
            closed: RefCell<Vec<String>>,
        }
        impl HostApi for RecordingHost {
            fn tab_index(&self) -> usize {
                0
            }
            fn document(&self) -> &document::Document {
                panic!("not used")
            }
            fn document_mut(&mut self) -> &mut document::Document {
                panic!("not used")
            }
            fn document_reader(&self) -> Box<dyn crate::host::DocumentReader + '_> {
                Box::new(EmptyReader)
            }
            fn add_entity(&mut self, _entity: document::EntityType) -> document::Handle {
                panic!("not used")
            }
            fn bump_geometry(&mut self) {}
            fn read_record(
                &self,
                _handle: document::Handle,
                _app_name: &str,
            ) -> Option<&document::xdata::ExtendedDataRecord> {
                None
            }
            fn write_record(
                &mut self,
                _handle: document::Handle,
                _record: document::xdata::ExtendedDataRecord,
            ) -> bool {
                false
            }
            fn remove_record(
                &mut self,
                _handle: document::Handle,
                _app_name: &str,
            ) -> bool {
                false
            }
            fn push_undo(&mut self, _label: &str) {}
            fn set_dirty(&mut self) {}
            fn push_info(&mut self, _msg: &str) {}
            fn push_output(&mut self, _msg: &str) {}
            fn push_error(&mut self, _msg: &str) {}
            fn start_interactive(&mut self, _command: Box<dyn crate::host::InteractiveCommand>) {}
            fn plugin_state_any(
                &self,
                _plugin_id: &str,
            ) -> Option<&(dyn std::any::Any + Send + Sync)> {
                None
            }
            fn plugin_state_any_mut(
                &mut self,
                _plugin_id: &str,
            ) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
                None
            }
            fn ensure_plugin_state_any(
                &mut self,
                _plugin_id: &'static str,
                _init: &mut dyn FnMut() -> Box<dyn std::any::Any + Send + Sync>,
            ) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
                None
            }
            fn close_plugin_undo_groups(&mut self, plugin_id: &str) {
                self.closed.borrow_mut().push(plugin_id.to_owned());
            }
        }

        let manager = manager_with(vec![PluginProcess::fake(plain_manifest("test.dead"))]);
        manager.plugins[0]
            .process
            .shutdown_and_wait(Duration::from_secs(5))
            .expect("child shut down");
        assert!(
            !manager.plugins[0].process.is_alive(),
            "the test's stand-in process is dead"
        );
        let mut host = RecordingHost {
            closed: RefCell::new(Vec::new()),
        };
        manager.drain_requests(&mut host, &mut |_, _| {});
        assert_eq!(
            host.closed.borrow().as_slice(),
            ["test.dead".to_owned()],
            "the drain pass closes a dead plugin's open undo groups"
        );
    }

    #[test]
    fn dispatch_with_no_plugins_is_not_handled() {
        struct EmptyReader;
        impl crate::host::DocumentReader for EmptyReader {
            fn entity_count(&self) -> usize {
                0
            }
            fn for_each_entity(&self, _f: &mut dyn FnMut(crate::host::ReaderEntity<'_>)) {}
            fn layer_name(&self, _handle: document::Handle) -> Option<&str> {
                None
            }
            fn app_id_name(&self, _handle: document::Handle) -> Option<&str> {
                None
            }
        }

        struct DummyHost;
        impl HostApi for DummyHost {
            fn tab_index(&self) -> usize {
                0
            }
            fn document(&self) -> &document::Document {
                panic!("not used")
            }
            fn document_mut(&mut self) -> &mut document::Document {
                panic!("not used")
            }
            fn document_reader(&self) -> Box<dyn crate::host::DocumentReader + '_> {
                Box::new(EmptyReader)
            }
            fn add_entity(&mut self, _entity: document::EntityType) -> document::Handle {
                panic!("not used")
            }
            fn bump_geometry(&mut self) {}
            fn read_record(
                &self,
                _handle: document::Handle,
                _app_name: &str,
            ) -> Option<&document::xdata::ExtendedDataRecord> {
                None
            }
            fn write_record(
                &mut self,
                _handle: document::Handle,
                _record: document::xdata::ExtendedDataRecord,
            ) -> bool {
                false
            }
            fn remove_record(&mut self, _handle: document::Handle, _app_name: &str) -> bool {
                false
            }
            fn push_undo(&mut self, _label: &str) {}
            fn set_dirty(&mut self) {}
            fn push_info(&mut self, _msg: &str) {}
            fn push_output(&mut self, _msg: &str) {}
            fn push_error(&mut self, _msg: &str) {}
            fn start_interactive(&mut self, _command: Box<dyn crate::host::InteractiveCommand>) {}
            fn plugin_state_any(
                &self,
                _plugin_id: &str,
            ) -> Option<&(dyn std::any::Any + Send + Sync)> {
                None
            }
            fn plugin_state_any_mut(
                &mut self,
                _plugin_id: &str,
            ) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
                None
            }
            fn ensure_plugin_state_any(
                &mut self,
                _plugin_id: &'static str,
                _init: &mut dyn FnMut() -> Box<dyn std::any::Any + Send + Sync>,
            ) -> Option<&mut (dyn std::any::Any + Send + Sync)> {
                None
            }
        }

        let manager = PluginManager::new();
        let mut host = DummyHost;
        let result = manager.dispatch(&mut host, "FOO", |_| false);
        assert!(!result.handled);
        assert!(result.started.is_none());
    }

    fn manifest_with_entity_classes(id: &str) -> crate::ribbon::owned::OwnedPluginManifest {
        crate::ribbon::owned::OwnedPluginManifest {
            id: id.to_string(),
            name: format!("{id} name"),
            version: "0.1.0".to_string(),
            description: "test".to_string(),
            api_version: 10,
            ribbon_order: 0,
            xdata_apps: vec![],
            command_prefixes: vec![],
            entity_classes: Some(OwnedEntityClasses {
                app_id: "CVIFC".to_string(),
                class_prefix: "CVIFC-CLASS:".to_string(),
                labels: [("LINE".to_string(), "Linear Element".to_string())]
                    .into_iter()
                    .collect(),
            }),
        }
    }

    #[test]
    fn a_plugin_tab_takes_its_ribbon_module_title_or_else_the_name() {
        let mut titled = PluginProcess::fake(plain_manifest("test.titled"));
        titled.ribbon_title = Some("Hola".to_string());
        assert_eq!(titled.tab_title(), "Hola");
        // A plugin declaring v33 or older sends no title.
        let older = PluginProcess::fake(plain_manifest("test.older"));
        assert_eq!(older.tab_title(), "test.older name");
    }

    fn plain_manifest(id: &str) -> crate::ribbon::owned::OwnedPluginManifest {
        crate::ribbon::owned::OwnedPluginManifest {
            id: id.to_string(),
            name: format!("{id} name"),
            version: "0.1.0".to_string(),
            description: "test".to_string(),
            api_version: 10,
            ribbon_order: 0,
            xdata_apps: vec![],
            command_prefixes: vec![],
            entity_classes: None,
        }
    }

    #[test]
    fn entity_class_declarations_skip_disabled_and_undeclaring_plugins() {
        let mut manager = PluginManager::new();
        manager.plugins.push(LoadedPlugin {
            process: Arc::new(PluginProcess::fake(manifest_with_entity_classes(
                "test.live",
            ))),
            library: std::path::PathBuf::new(),
            expected_id: None,
            module: to_shared_module("test.live".into(), "Live".into(), vec![]),
            tabs: Vec::new(),
            declared_tab: None,
            attach: std::sync::Mutex::new(NotificationAttach {
                grace_deadline: Some(std::time::Instant::now() + notification_boot_grace()),
                ..Default::default()
            }),
        });
        manager.plugins.push(LoadedPlugin {
            process: Arc::new(PluginProcess::fake(plain_manifest("test.plain"))),
            library: std::path::PathBuf::new(),
            expected_id: None,
            module: to_shared_module("test.plain".into(), "Plain".into(), vec![]),
            tabs: Vec::new(),
            declared_tab: None,
            attach: std::sync::Mutex::new(NotificationAttach {
                grace_deadline: Some(std::time::Instant::now() + notification_boot_grace()),
                ..Default::default()
            }),
        });
        manager.plugins.push(LoadedPlugin {
            process: Arc::new(PluginProcess::fake(manifest_with_entity_classes(
                "test.off",
            ))),
            library: std::path::PathBuf::new(),
            expected_id: None,
            module: to_shared_module("test.off".into(), "Off".into(), vec![]),
            tabs: Vec::new(),
            declared_tab: None,
            attach: std::sync::Mutex::new(NotificationAttach {
                grace_deadline: Some(std::time::Instant::now() + notification_boot_grace()),
                ..Default::default()
            }),
        });

        // Alive + enabled + declaring → reported, with the declaration intact.
        let declarations = manager.entity_class_declarations(|id| id == "test.off");
        assert_eq!(
            declarations.len(),
            1,
            "only the live, enabled plugin reports"
        );
        assert_eq!(declarations[0].0, "test.live");
        assert_eq!(declarations[0].1.app_id, "CVIFC");
        assert_eq!(declarations[0].1.class_prefix, "CVIFC-CLASS:");
        assert_eq!(
            declarations[0].1.labels.get("LINE").map(String::as_str),
            Some("Linear Element")
        );

        // Everything disabled → nothing contributes.
        assert!(manager.entity_class_declarations(|_| true).is_empty());
    }

    #[test]
    fn entity_class_declarations_revert_when_the_plugin_process_dies() {
        let mut manager = PluginManager::new();
        manager.plugins.push(LoadedPlugin {
            process: Arc::new(PluginProcess::fake(manifest_with_entity_classes(
                "test.live",
            ))),
            library: std::path::PathBuf::new(),
            expected_id: None,
            module: to_shared_module("test.live".into(), "Live".into(), vec![]),
            tabs: Vec::new(),
            declared_tab: None,
            attach: std::sync::Mutex::new(NotificationAttach {
                grace_deadline: Some(std::time::Instant::now() + notification_boot_grace()),
                ..Default::default()
            }),
        });
        assert_eq!(
            manager.entity_class_declarations(|_| false).len(),
            1,
            "declaration visible while the process is alive"
        );

        manager.plugins[0]
            .process
            .shutdown_and_wait(Duration::from_secs(5))
            .expect("child shut down");

        assert!(
            manager.entity_class_declarations(|_| false).is_empty(),
            "a dead plugin process must contribute no declarations"
        );
    }

    /// API v47, S07: the run's resolution refuses a dead process's command
    /// the way the list read does — found while the process lives, none
    /// after it died.
    #[test]
    fn declared_command_hides_a_dead_plugins_command_like_the_list_read() {
        let declarations = r#"{
            "capabilities": ["entity.write.cogo_point@1"],
            "commands": [ { "id": "test.make_point", "title": "Make point",
                "kind": "HostOp", "op": "entity.create@1",
                "input_schema": { "type": "object" },
                "undo_label": "Plugin point" } ]
        }"#;
        let process = with_commands(
            PluginProcess::fake(owned_manifest_with_api("test.commands.plugin", 47)),
            declarations,
        );
        let manager = manager_with(vec![process]);
        assert!(
            manager
                .declared_command("test.commands.plugin", "test.make_point")
                .is_some(),
            "the command is found while the process lives"
        );
        assert!(
            manager
                .declared_command("test.commands.plugin", "test.nothere")
                .is_none(),
            "an unknown command id answers none"
        );
        manager.plugins[0]
            .process
            .shutdown_and_wait(Duration::from_secs(5))
            .expect("child shut down");
        assert!(
            manager
                .declared_command("test.commands.plugin", "test.make_point")
                .is_none(),
            "a dead process's command is refused like the list read refuses it"
        );
    }

    fn owned_manifest_with_api(
        id: &str,
        api_version: u32,
    ) -> crate::ribbon::owned::OwnedPluginManifest {
        crate::ribbon::owned::OwnedPluginManifest {
            id: id.to_string(),
            name: format!("{id} name"),
            version: "0.1.0".to_string(),
            description: "test".to_string(),
            api_version,
            ribbon_order: 0,
            xdata_apps: vec![],
            command_prefixes: vec![],
            entity_classes: None,
        }
    }

    /// A manifest whose `xdata_apps` name `apps` (API v47 schema lookups key
    /// on it).
    fn manifest_with_apps(id: &str, apps: &[&str]) -> crate::ribbon::owned::OwnedPluginManifest {
        let mut manifest = owned_manifest_with_api(id, 47);
        manifest.xdata_apps = apps.iter().map(|app| (*app).to_string()).collect();
        manifest
    }

    /// Sets a fake process's declarations the way a spawn does: the text and
    /// its parse-at-spawn (API v47).
    fn with_declarations(mut process: PluginProcess, text: &str) -> PluginProcess {
        process.declarations = Some(text.to_owned());
        process.declarations_json = serde_json::from_str(text).ok();
        process
    }

    /// Sets a fake process's declared commands the way a spawn does: parsed
    /// and validated from the declarations text (API v47, S07).
    fn with_commands(mut process: PluginProcess, text: &str) -> PluginProcess {
        let json = serde_json::from_str::<serde_json::Value>(text).expect("declarations JSON");
        let known = |_: &str| true;
        let (commands, problems) = crate::ops::parse_declared_commands(
            &json,
            &crate::ops::DeclaredCommandGate::kinds_only(crate::manifest::API_VERSION, &known),
        );
        assert!(problems.is_empty(), "{problems:?}");
        process.commands = commands;
        process
    }

    fn manager_with(processes: Vec<PluginProcess>) -> PluginManager {
        let mut manager = PluginManager::new();
        for process in processes {
            manager.plugins.push(LoadedPlugin {
                process: Arc::new(process),
                library: std::path::PathBuf::new(),
                expected_id: None,
                module: to_shared_module("test".into(), "Test".into(), vec![]),
                tabs: Vec::new(),
                declared_tab: None,
                attach: std::sync::Mutex::new(NotificationAttach {
                    attached: true,
                    ..Default::default()
                }),
            });
        }
        manager
    }

    /// Stage S07: the declared commands' tab joins the plugin's other
    /// ribbon modules in load order of the same ribbon_order, and a plugin
    /// without bindings contributes none. A disabled plugin drops out with
    /// its other modules.
    #[test]
    fn ribbon_modules_carry_the_declared_commands_tab() {
        use crate::ribbon::CadModule;
        let process = with_commands(
            PluginProcess::fake(plain_manifest("test.decl")),
            r#"{"capabilities":["ui.ribbon@1"],"commands":[
                { "id": "test.one", "title": "One", "kind": "Command",
                  "undo_label": "One",
                  "ribbon": { "tab": "Commands", "group": "Tools" } }]}"#,
        );
        let declared_tab = crate::ribbon::owned::declared_commands_tab(
            process.id(),
            process.commands(),
        )
        .map(|(title, groups)| {
            to_shared_module(format!("{}::declared_commands", process.id()), title, groups)
        });
        let mut manager = PluginManager::new();
        manager.plugins.push(LoadedPlugin {
            declared_tab,
            ..manager_with(vec![process]).plugins.remove(0)
        });
        let modules = manager.ribbon_modules(|_| false);
        let declared: Vec<_> = modules
            .iter()
            .map(|(_, module)| (CadModule::id(module), CadModule::title(module)))
            .filter(|(id, _)| id.ends_with("::declared_commands"))
            .collect();
        assert_eq!(
            declared,
            vec![("test.decl::declared_commands", "Commands")]
        );
        // The declared tab carries the group with the bound command.
        let (_, module) = modules
            .iter()
            .find(|(_, module)| CadModule::id(module) == "test.decl::declared_commands")
            .expect("the declared tab");
        let groups = module.ribbon_groups();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].title, "Tools");
        assert_eq!(groups[0].tools.len(), 1);

        // A plugin without bindings adds no declared tab.
        let plain = manager_with(vec![PluginProcess::fake(plain_manifest("test.plain"))]);
        let modules = plain.ribbon_modules(|_| false);
        assert!(
            modules
                .iter()
                .all(|(_, module)| !CadModule::id(module).ends_with("::declared_commands")),
            "{:?}",
            modules.iter().map(|(_, m)| CadModule::id(m)).collect::<Vec<_>>()
        );
        // A disabled plugin drops its declared tab with its other modules.
        let modules = manager.ribbon_modules(|id| id == "test.decl");
        assert!(modules.is_empty());
    }

    /// API v47: the schema for a record app is found on the plugin that
    /// declares it, and only when that plugin's own manifest names the app.
    #[test]
    fn record_schema_finds_a_declared_app_and_skips_undeclared_ones() {
        let declarations = r#"{
            "record_schemas": [
                { "app": "DEMO", "schema_version": 1,
                  "schema": { "type": "array", "items": { "type": "string" } } },
                { "app": "OTHER", "schema_version": 2, "schema": { "type": "array" } }
            ]
        }"#;
        let owner =
            with_declarations(PluginProcess::fake(manifest_with_apps("test.schema.owner", &["DEMO"])), declarations);
        // Declares DEMO too, but its manifest names no app: this declaration
        // must never count.
        let squatter = with_declarations(
            PluginProcess::fake(manifest_with_apps("test.schema.squatter", &[])),
            declarations,
        );

        let manager = manager_with(vec![owner, squatter]);

        let found = match manager.record_schema("DEMO") {
            RecordSchemaLookup::Declared(found) => found,
            other => panic!("expected the declaring plugin's schema, got {other:?}"),
        };
        assert_eq!(found.owner_plugin_id, "test.schema.owner");
        assert_eq!(found.schema_version, 1);
        assert_eq!(found.schema["items"]["type"], "string");

        assert!(matches!(
            manager.record_schema("UNDECLARED"),
            RecordSchemaLookup::Undeclared
        ));
        assert!(
            matches!(manager.record_schema("OTHER"), RecordSchemaLookup::Undeclared),
            "declared only by a plugin whose manifest does not name it"
        );
    }

    /// API v47, fail-closed: a plugin whose manifest names the app but whose
    /// declarations the host cannot read refuses the write instead of
    /// leaving the app ungated.
    #[test]
    fn record_schema_refuses_unreadable_declarations() {
        // Returns the refusal's plugin id and reason, or the unexpected
        // lookup outcome.
        let refused = |text: &str| -> Result<(String, String), String> {
            let manager = manager_with(vec![with_declarations(
                PluginProcess::fake(manifest_with_apps("test.schema.bad", &["DEMO"])),
                text,
            )]);
            match manager.record_schema("DEMO") {
                RecordSchemaLookup::Unreadable { plugin_id, reason } => {
                    Ok((plugin_id.to_owned(), reason))
                }
                other => Err(format!("expected a refusal, got {other:?}")),
            }
        };

        // Text that is not valid JSON.
        let (plugin_id, reason) = refused("{not json").expect("unparsable text refuses");
        assert_eq!(plugin_id, "test.schema.bad");
        assert!(reason.contains("not valid JSON"), "{reason}");
        // A malformed entry: no schema_version.
        let (_, reason) = refused(r#"{ "record_schemas": [ { "app": "DEMO", "schema": {} } ] }"#)
            .expect("an entry without a version refuses");
        assert!(reason.contains("malformed"), "{reason}");
        // A malformed entry: the schema is neither object nor array.
        let (_, reason) = refused(
            r#"{ "record_schemas": [ { "app": "DEMO", "schema_version": 1, "schema": "no" } ] }"#,
        )
        .expect("a scalar schema refuses");
        assert!(reason.contains("malformed"), "{reason}");
        // An entry without a text app cannot be attributed to any app.
        let (_, reason) =
            refused(r#"{ "record_schemas": [ { "schema_version": 1, "schema": {} } ] }"#)
                .expect("an entry without an app refuses");
        assert!(reason.contains("app name"), "{reason}");

        // Without any declarations the plugin opts out; the app stays ungated.
        let manager = manager_with(vec![PluginProcess::fake(manifest_with_apps(
            "test.schema.none",
            &["DEMO"],
        ))]);
        assert!(matches!(
            manager.record_schema("DEMO"),
            RecordSchemaLookup::Undeclared
        ));
    }

    /// API v47: two counting declarations for one app refuse the write with
    /// both plugins named — the first loaded does not win silently.
    #[test]
    fn record_schema_reports_two_declaring_plugins_as_a_conflict() {
        let declarations = r#"{
            "record_schemas": [
                { "app": "DEMO", "schema_version": 1, "schema": { "type": "array" } }
            ]
        }"#;
        let first = with_declarations(
            PluginProcess::fake(manifest_with_apps("test.conflict.first", &["DEMO"])),
            declarations,
        );
        let second = with_declarations(
            PluginProcess::fake(manifest_with_apps("test.conflict.second", &["DEMO"])),
            declarations,
        );
        let manager = manager_with(vec![first, second]);
        match manager.record_schema("DEMO") {
            RecordSchemaLookup::Conflicted { first, second } => {
                assert_eq!(first, "test.conflict.first");
                assert_eq!(second, "test.conflict.second");
            }
            other => panic!("expected a conflict, got {other:?}"),
        }

        // The second plugin does not count when its manifest does not name
        // the app: the first declaration stands.
        let first = with_declarations(
            PluginProcess::fake(manifest_with_apps("test.conflict.first", &["DEMO"])),
            declarations,
        );
        let squatter = with_declarations(
            PluginProcess::fake(manifest_with_apps("test.conflict.squatter", &[])),
            declarations,
        );
        let manager = manager_with(vec![first, squatter]);
        assert!(matches!(
            manager.record_schema("DEMO"),
            RecordSchemaLookup::Declared(_)
        ));
    }

    /// A V4-connected fake like [`crate::process::PluginProcess::fake`], but
    /// with a real `V4Connection` over a local socket pair (no subprocess, no
    /// cdylib): the sibling of the plain fake that `broadcast_for_api` can
    /// fan out to. Returns the runner-side peer stream the test reads the
    /// delivered frames from.
    fn v4_connected_process(
        manifest: crate::ribbon::owned::OwnedPluginManifest,
    ) -> (PluginProcess, interprocess::local_socket::Stream) {
        use interprocess::local_socket::{
            traits::{Listener, Stream as StreamTrait},
            GenericNamespaced, ListenerOptions, ToNsName,
        };

        static COUNTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let name = format!(
            "ocs_manager_v4_test_{}_{}",
            std::process::id(),
            COUNTER.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let name_ref = name
            .clone()
            .to_ns_name::<GenericNamespaced>()
            .expect("valid name");
        let listener = ListenerOptions::new()
            .name(name_ref)
            .create_sync()
            .expect("listener");
        let client_name = name.clone();
        let client = std::thread::spawn(move || {
            StreamTrait::connect(client_name.to_ns_name::<GenericNamespaced>().unwrap())
                .expect("connect")
        });
        let host_stream = listener.accept().expect("accept");
        let runner_stream = client.join().expect("client thread");

        // No runner child to watch (the test peer keeps the socket open), and
        // the V3 stream cell stays empty: the V4 path moved the stream into
        // the connection, exactly like `PluginProcess::spawn` does.
        let v4_connection = crate::process::v4::V4Connection::new(
            host_stream,
            Arc::new(|_: Option<u64>, _: PluginNotification| {}),
            None,
        )
        .expect("V4 connection over the socket pair");
        let process = PluginProcess {
            stream: Arc::new(std::sync::Mutex::new(None)),
            v4: Some(v4_connection),
            child: Arc::new(std::sync::Mutex::new(None)),
            id: manifest.id.clone(),
            manifest,
            ribbon: vec![],
            ribbon_tabs: vec![],
            declarations: None,
            declarations_json: None,
            commands: Vec::new(),
            serial: crate::process::next_process_serial(),
            ribbon_title: None,
            io_lines: std::sync::Mutex::new(None),
            held_messages: std::sync::Mutex::new(Vec::new()),
            shadow_copy: None,
        };
        (process, runner_stream)
    }

    /// Read the host→plugin frames the way a REAL runner would: notifications
    /// are collected, and the graceful `HostRequest::Shutdown` directive ends
    /// the connection (the peer closing its own socket is what unblocks the
    /// host's reader, so EOF-awaiting would deadlock the harness).
    fn collect_delivered_notifications(
        mut socket: interprocess::local_socket::Stream,
    ) -> Vec<HostNotification> {
        use crate::ipc::protocol::HostRequest;
        use crate::ipc::transport::recv;
        use crate::ipc::v4::protocol::{HostToPluginV4, NotificationEnvelope};

        let mut notifications = Vec::new();
        loop {
            match recv::<HostToPluginV4>(&mut socket) {
                Ok(HostToPluginV4::Notification(NotificationEnvelope {
                    command_id: _,
                    payload,
                })) => notifications.push(payload),
                Ok(HostToPluginV4::Request {
                    payload: HostRequest::Shutdown,
                    ..
                }) => return notifications,
                Ok(_) => continue,
                Err(_) => return notifications,
            }
        }
    }

    /// The per-endpoint routing of one document boundary ([`LoadedPlugin`]
    /// manifest api majors: 26 keeps the exact legacy v13 Regions stream, 27
    /// receives the categorized `DocumentChangedDelta` instead — and neither
    /// endpoint ever receives both).
    #[test]
    fn document_delta_broadcast_routes_per_endpoint_api_version() {
        let mut manager = PluginManager::new();
        let (pre27_process, pre27_peer) =
            v4_connected_process(owned_manifest_with_api("test.delta.pre27", 26));
        let (v27_process, v27_peer) =
            v4_connected_process(owned_manifest_with_api("test.delta.v27", 27));
        manager.plugins.push(LoadedPlugin {
            process: Arc::new(pre27_process),
            library: std::path::PathBuf::new(),
            expected_id: None,
            module: to_shared_module("test.delta.pre27".into(), "Pre27".into(), vec![]),
            tabs: Vec::new(),
            declared_tab: None,
            attach: std::sync::Mutex::new(NotificationAttach {
                attached: true,
                ..Default::default()
            }),
        });
        manager.plugins.push(LoadedPlugin {
            process: Arc::new(v27_process),
            library: std::path::PathBuf::new(),
            expected_id: None,
            module: to_shared_module("test.delta.v27".into(), "V27".into(), vec![]),
            tabs: Vec::new(),
            declared_tab: None,
            attach: std::sync::Mutex::new(NotificationAttach {
                attached: true,
                ..Default::default()
            }),
        });
        let handle_pre27 = std::thread::spawn(move || collect_delivered_notifications(pre27_peer));
        let handle_v27 = std::thread::spawn(move || collect_delivered_notifications(v27_peer));

        // One boundary, both representations — the exact pair
        // `publish_document_delta` offers to `broadcast_for_api`.
        let regions = HostNotification::DocumentChangedRegions {
            tab_id: 7,
            version: 41,
            entities: vec![document::Handle::from(0x2A)],
            records: vec![(document::Handle::from(0x8A), "CVIFC".to_owned())],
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
            full_refresh_required: false,
        };
        manager.broadcast_for_api(None, &|api: u32| {
            if api >= 27 {
                Some(delta.clone())
            } else {
                Some(regions.clone())
            }
        });

        // Dropping the manager requests the graceful shutdown (a
        // `HostRequest::Shutdown` frame per endpoint); the peer collectors end
        // on it — mirroring a real runner — and return what they gathered.
        // Every frame written above is still readable (the socket buffers
        // hold it), so nothing is lost to the teardown.
        drop(manager);
        let pre27 = handle_pre27.join().expect("pre-27 collector thread");
        let v27 = handle_v27.join().expect("v27 collector thread");

        // A pre-27 endpoint receives EXACTLY the legacy v13 Regions stream —
        // never the new variant.
        assert_eq!(
            pre27.len(),
            1,
            "a pre-27 endpoint receives exactly one notification: {pre27:?}"
        );
        assert!(
            matches!(pre27[0], HostNotification::DocumentChangedRegions { .. }),
            "a pre-27 endpoint keeps the v13 Regions stream: {pre27:?}"
        );
        assert!(
            !pre27
                .iter()
                .any(|n| matches!(n, HostNotification::DocumentChangedDelta { .. })),
            "a pre-27 endpoint must never receive the delta: {pre27:?}"
        );

        // A v27 endpoint receives EXACTLY the categorized delta — the
        // Regions stream is replaced, never duplicated.
        assert_eq!(
            v27.len(),
            1,
            "a v27 endpoint receives exactly one notification: {v27:?}"
        );
        assert!(
            matches!(v27[0], HostNotification::DocumentChangedDelta { .. }),
            "a v27 endpoint receives the categorized delta: {v27:?}"
        );
        assert!(
            !v27.iter()
                .any(|n| matches!(n, HostNotification::DocumentChangedRegions { .. })),
            "a v27 endpoint must never receive the legacy Regions stream: {v27:?}"
        );
    }

    /// The per-endpoint routing of the v53 entity activation: a double
    /// click that started no command and edited no table cell fans the
    /// notification out to every endpoint whose manifest api major passes
    /// the notification gate (53) — and one whose manifest declares 52
    /// receives NOTHING, not even a legacy stand-in (the notification has
    /// none: older runners decode unknown tags into the `Unknown`
    /// passthrough, so the host skips them at the send).
    #[test]
    fn entity_activated_broadcast_follows_the_notification_gate() {
        let mut manager = PluginManager::new();
        let (pre53_process, pre53_peer) =
            v4_connected_process(owned_manifest_with_api("test.activated.pre53", 52));
        let (v53_process, v53_peer) =
            v4_connected_process(owned_manifest_with_api("test.activated.v53", 53));
        manager.plugins.push(LoadedPlugin {
            process: Arc::new(pre53_process),
            library: std::path::PathBuf::new(),
            expected_id: None,
            module: to_shared_module("test.activated.pre53".into(), "Pre53".into(), vec![]),
            tabs: Vec::new(),
            declared_tab: None,
            attach: std::sync::Mutex::new(NotificationAttach {
                attached: true,
                ..Default::default()
            }),
        });
        manager.plugins.push(LoadedPlugin {
            process: Arc::new(v53_process),
            library: std::path::PathBuf::new(),
            expected_id: None,
            module: to_shared_module("test.activated.v53".into(), "V53".into(), vec![]),
            tabs: Vec::new(),
            declared_tab: None,
            attach: std::sync::Mutex::new(NotificationAttach {
                attached: true,
                ..Default::default()
            }),
        });
        let handle_pre53 = std::thread::spawn(move || collect_delivered_notifications(pre53_peer));
        let handle_v53 = std::thread::spawn(move || collect_delivered_notifications(v53_peer));

        // One qualifying double-click, offered through the same per-endpoint
        // closure `publish_entity_activated` hands `broadcast_for_api`.
        let activated = HostNotification::EntityActivated {
            tab_id: 7,
            handle: document::Handle::from(0x2A),
            kind: "cogo_point".to_owned(),
        };
        manager.broadcast_for_api(None, &|api: u32| {
            (api >= 53).then(|| activated.clone())
        });

        drop(manager);
        let pre53 = handle_pre53.join().expect("pre-53 collector thread");
        let v53 = handle_v53.join().expect("v53 collector thread");
        assert!(
            pre53.is_empty(),
            "a pre-53 endpoint receives no entity activation: {pre53:?}"
        );
        assert_eq!(
            v53.len(),
            1,
            "a v53 endpoint receives exactly one activation: {v53:?}"
        );
        assert!(
            matches!(v53[0], HostNotification::EntityActivated { .. }),
            "a v53 endpoint receives the entity activation: {v53:?}"
        );
    }

    /// A plugin built before API v114 cannot read the points of a preview, and
    /// one frame that it cannot read ends its connection.
    #[test]
    fn preview_points_go_only_to_plugins_that_know_them() {
        let mut manager = PluginManager::new();
        let mut heard = Vec::new();
        for api in [113, 114] {
            let id = format!("test.preview.v{api}");
            let (process, peer) = v4_connected_process(owned_manifest_with_api(&id, api));
            manager.plugins.push(LoadedPlugin {
                process: Arc::new(process),
                library: std::path::PathBuf::new(),
                expected_id: None,
                module: to_shared_module(id.clone(), id, vec![]),
                tabs: Vec::new(),
                declared_tab: None,
                attach: std::sync::Mutex::new(NotificationAttach {
                    attached: true,
                    ..Default::default()
                }),
            });
            heard.push(std::thread::spawn(move || {
                collect_delivered_notifications(peer)
            }));
        }
        let action = |value| HostNotification::PanelAction {
            panel_id: "sheet".into(),
            control_id: "picture".into(),
            action: "click".into(),
            value: Some(value),
        };
        let points = action(crate::dialog::DialogValue::PreviewPoints(vec![[1.0, 2.0]]));
        let text = action(crate::dialog::DialogValue::Text("a".into()));
        manager.broadcast_notification(None, points.clone());
        manager.broadcast_notification(None, text.clone());
        drop(manager);
        let heard: Vec<_> = heard.into_iter().map(|own| own.join().unwrap()).collect();
        assert_eq!(heard, [vec![text.clone()], vec![points, text]]);
    }
}
