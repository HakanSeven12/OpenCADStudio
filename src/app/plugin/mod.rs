// Open CAD Studio plugin runtime. Plugins are out-of-process cdylibs loaded
// from the application bundle or user plugins folder (see `external`).
// See `docs/plugin-architecture.md`. The wasm build has no plugin surface:
// the modules that touch processes are gated out and `v4_support` is
// replaced with a stub.

/// The `quadplugin:` dispatch scheme (API v15): the prefix of every plugin
/// quad item's command, `quadplugin:<plugin_id>:<panel_id>:<control_id>`.
/// The single source of truth for the scheme literal — the quad pick router
/// (`app::update::context_menu`) strips it for the pick path's own host
/// dispatch (`app::commands` `quad_plugin_action`; the generic dispatcher
/// answers it as an unknown command), and the quad model feed
/// (`app::plugin_host`) builds commands with it.
pub(crate) const QUAD_PLUGIN_PREFIX: &str = "quadplugin:";

/// The dependents lookup (S03c): the objects that depend on one civil
/// object, found by one scan over the document's entities. The bounded
/// read `entity.dependents@1` ([`crate::plugin::reads`]) answers it; the
/// delete stage (S05) reuses the same lookup for its dependency closure.
/// Host data over the document, so the web build has no use for it.
#[cfg(not(target_arch = "wasm32"))]
pub mod dependents;
/// The codec of the opaque read texts (S03d): page cursors and dependents
/// tokens share one shape — JSON fields, hexadecimal, checksum prefix —
/// with one prefix per kind. Shared by [`crate::plugin::reads`], which
/// serves both.
#[cfg(not(target_arch = "wasm32"))]
pub mod cursors;
pub mod entity_labels;
pub mod external;
#[cfg(not(target_arch = "wasm32"))]
pub mod grip_points;
pub mod host;
/// The host's kind registry and the field catalog of a kind (S03a). Host
/// data over the application's record schema, so the web build — which has
/// no plugin operation registry — has no use for it.
#[cfg(not(target_arch = "wasm32"))]
pub mod kinds;
/// The bounded reads of entity values (S03b): `entity.get@1`, `entity.page@1`
/// and `entity.resolve@1`, answered from the active document under each
/// op's caps. Host data over the document, so the web build has no use for
/// it either.
#[cfg(not(target_arch = "wasm32"))]
pub mod reads;
/// The boundary of a solid (API v82): `solid.boundary@1`, the faces, their
/// surfaces and the edges between them. Host data over the scene's bodies, so
/// the web build has no use for it.
#[cfg(not(target_arch = "wasm32"))]
pub mod solid_boundary;
/// The read grants (S03d): `entity.read_grant@1` and the per-plugin,
/// per-document budget the object-data reads spend against. Host state
/// over the tab, so the web build has no use for it.
#[cfg(not(target_arch = "wasm32"))]
pub mod grants;
/// The change and delete ops (S05b): `entity.update@1` and `entity.delete@1`,
/// served from the kind registry through the host's own change and removal
/// functions, behind the same write capability as the create op. Mutates
/// the document and opens undo steps, so the web build — which has no
/// plugin operation registry — has no use for it.
#[cfg(not(target_arch = "wasm32"))]
pub mod updates;
/// Object picks answered as references (API v52, stage S09 part 1): a pick
/// made for a plugin resolves through the kind registry into the picked
/// object's kind and, where the kind's record carries an element collection,
/// the slot of the element under the pick point. Reads the document only,
/// so the web build — which has no plugin pick path — has no use for it.
#[cfg(not(target_arch = "wasm32"))]
pub mod picks;
/// Graphics a plugin shows with existing objects (API v89): display state
/// of the open drawing, served to plugins only, so not in the web build.
#[cfg(not(target_arch = "wasm32"))]
pub mod graphics;
#[cfg(not(target_arch = "wasm32"))]
pub mod native_edits;
/// The drawing's objects and layers in the contract's own types (API v90):
/// `drawing.read@1`, `drawing.layers@1`, `drawing.write@1` and
/// `drawing.records@1`.
#[cfg(not(target_arch = "wasm32"))]
pub mod drawing;
/// The provisional preview overlays (API v52, stage S09 part 3):
/// `entity.stage@1` and `entity.stage_discard@1` and the per-tab overlay
/// store they serve — display-session state, never persisted, never in
/// undo, so the web build has no use for it.
#[cfg(not(target_arch = "wasm32"))]
pub mod staging;
pub mod marketplace;
/// The declared commands' placements in the host UI (S07): the
/// `plugincommand:` route, the selection's kinds, and the ribbon tools'
/// selection state. Host UI and kind registry, so the web build has no use
/// for it.
#[cfg(not(target_arch = "wasm32"))]
pub mod bindings;
#[cfg(not(target_arch = "wasm32"))]
pub mod ops;
/// The create op (S05a): `entity.create@1`, served from the kind registry
/// through the host's own creation functions, behind the calling plugin's
/// write capability. Mutates the document and opens undo steps, so the web
/// build — which has no plugin operation registry — has no use for it.
#[cfg(not(target_arch = "wasm32"))]
pub mod writes;
#[cfg(not(target_arch = "wasm32"))]
pub mod recipes;
#[cfg(target_arch = "wasm32")]
pub mod ops {
    //! The web build has no plugin surface and builds the contract crate
    //! without its `host` feature, so it has no operation registry. The
    //! bridge read answers an empty catalog; its fingerprint is the hash of
    //! that empty catalog, so a cache keyed on it never matches a real one.
    pub fn catalog_entries() -> Vec<serde_json::Value> {
        Vec::new()
    }

    pub fn catalog_fingerprint() -> String {
        // FNV-1a of no text: the offset basis.
        "fnv1a64-cbf29ce484222325".to_owned()
    }

    /// The web build serves no read grants; the bridge read advertises no
    /// maxima.
    pub fn read_grant_maxima() -> serde_json::Value {
        serde_json::Value::Null
    }
}
#[cfg(not(target_arch = "wasm32"))]
pub mod plugin_classes;
#[cfg(not(target_arch = "wasm32"))]
pub mod pictures;
#[cfg(not(target_arch = "wasm32"))]
pub mod region_decoders;
#[cfg(not(target_arch = "wasm32"))]
pub mod quad;
#[cfg(not(target_arch = "wasm32"))]
pub mod record_schemas;
pub mod registry;
#[cfg(not(target_arch = "wasm32"))]
pub mod v4_support;
#[cfg(target_arch = "wasm32")]
pub mod v4_support {
    pub fn publish_panel_action(
        _panel_id: String,
        _control_id: String,
        _action: String,
        _value: Option<ocs_plugin_api::dialog::DialogValue>,
    ) {
    }

    pub fn publish_panel_submit(
        _panel_id: String,
        _control_id: String,
        _value: Option<ocs_plugin_api::dialog::DialogValue>,
    ) {
    }

    pub fn publish_panel_action_to_plugin(
        _plugin_id: Option<&str>,
        _command_id: Option<u64>,
        _panel_id: String,
        _control_id: String,
        _action: String,
        _value: Option<ocs_plugin_api::dialog::DialogValue>,
    ) {
    }

    pub fn publish_quad_action(
        _plugin_id: &str,
        _panel_id: &str,
        _control_id: &str,
        _handles: Vec<document::Handle>,
        _type_keys: Vec<String>,
        _pick_point: [f64; 3],
    ) {
    }
}

pub(crate) use registry::try_dispatch;
pub(crate) use registry::{plugin_tab_owners, plugin_tools};
pub use registry::{all_ribbon_modules, plugin_command_names, ribbon_modules_enabled};

/// Run a plugin entry point under a panic guard so a buggy external plugin
/// can't take down the host. Returns `None` (after logging) when the plugin
/// panicked; the caller substitutes a safe default. Catches Rust panics across
/// the cdylib boundary — it does NOT contain genuine UB (a plugin that
/// segfaults or violates memory safety via `unsafe` can still crash the host;
/// only out-of-process isolation would). (#145)
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn guard<T>(what: &str, f: impl FnOnce() -> T) -> Option<T> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => Some(v),
        Err(payload) => {
            let msg = payload
                .downcast_ref::<&str>()
                .map(|s| (*s).to_string())
                .or_else(|| payload.downcast_ref::<String>().cloned())
                .unwrap_or_else(|| "panic".to_string());
            let line = format!("Plugin {what} panicked: {msg} — call ignored");
            eprintln!("[plugin] {line}");
            // The plugin hooks run deep inside the update / render loop where
            // the app's command line isn't reachable, so queue the error and
            // let the next update tick drain it into the command line. (#145)
            with_errors(|errors| errors.push(line));
            None
        }
    }
}

/// Queue of plugin-guard errors waiting to surface in the host's
/// command-line history. Flushed by [`drain_errors`] from the app loop.
///
/// Process-wide in the app. Under `cfg(test)` each thread has its own, so
/// tests running in parallel drain only the errors their own app queued:
/// errors are queued and drained on the thread that runs the app's update.
#[cfg(not(target_arch = "wasm32"))]
fn with_errors<R>(f: impl FnOnce(&mut Vec<String>) -> R) -> R {
    #[cfg(test)]
    {
        use std::cell::RefCell;
        thread_local! {
            static E: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        }
        E.with(|errors| f(&mut errors.borrow_mut()))
    }
    #[cfg(not(test))]
    {
        static E: std::sync::OnceLock<std::sync::Mutex<Vec<String>>> = std::sync::OnceLock::new();
        let errors = E.get_or_init(|| std::sync::Mutex::new(Vec::new()));
        f(&mut errors.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

/// Take and return every queued plugin-guard error since the last drain.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn drain_errors() -> Vec<String> {
    with_errors(std::mem::take)
}

/// Queue one line for the command-line history from plugin paths that cannot
/// route through [`guard`] directly (e.g. out-of-process event-delivery
/// failures). Surfaced by [`drain_errors`] on the next update tick.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn push_guard_error(line: String) {
    with_errors(|errors| errors.push(line));
}

#[cfg(test)]
mod tests {
    use super::guard;

    #[test]
    fn returns_value_on_success() {
        let r = guard("ok", || 42);
        assert_eq!(r, Some(42));
    }

    #[test]
    fn swallows_panic_and_queues_error_message() {
        let _ = super::drain_errors(); // clear anything from earlier tests
                                       // Silence the default panic-hook stderr noise during the test (the
                                       // guard's own eprintln stays — that's the diagnostic we want).
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let r: Option<i32> = guard("boom", || panic!("plugin went wrong"));
        std::panic::set_hook(prev);
        assert_eq!(r, None);
        // The user-visible message lands in the plugin error queue (the app
        // loop drains it into the command line on the next tick).
        let queued = super::drain_errors();
        assert!(
            queued
                .iter()
                .any(|m| m.contains("boom") && m.contains("plugin went wrong")),
            "expected an error queued for the command line, got: {queued:?}"
        );
    }
}
