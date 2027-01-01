// Plugin registry — external (dynamically-loaded) plugins only. OpenCADStudio
// ships no built-in add-ons; every plugin is a cdylib loaded from the plugins
// folder at startup (see `external`) and the marketplace installs them there.

use crate::app::OpenCADStudio;
use crate::modules::CadModule;

/// The tab of every loaded external add-on;
/// the tabs that come with OCS are read from `main.cui` by the ribbon.
pub fn all_ribbon_modules() -> Vec<Box<dyn CadModule>> {
    ribbon_modules_enabled(&rustc_hash::FxHashSet::default())
}

/// The tabs of loaded external plugins whose id is **not**
/// in `disabled` (sorted by `manifest.ribbon_order`).
pub fn ribbon_modules_enabled(disabled: &rustc_hash::FxHashSet<String>) -> Vec<Box<dyn CadModule>> {
    #[cfg_attr(target_arch = "wasm32", allow(unused_mut))]
    let mut tabs: Vec<Box<dyn CadModule>> = Vec::new();
    // Dynamically-loaded external plugins contribute tabs via the crate manager.
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::plugin::external::with_manager(|manager| {
            let addons = manager.ribbon_modules(|id| disabled.contains(id));
            tabs.extend(
                addons
                    .into_iter()
                    .map(|(_, module)| Box::new(module) as Box<dyn CadModule>),
            );
        });
    }
    let _ = disabled;
    tabs
}

/// The id of the plugin behind each ribbon tab of the loaded plugins not in
/// `disabled`, by the tab's id.
pub(crate) fn plugin_tab_owners(
    disabled: &rustc_hash::FxHashSet<String>,
) -> rustc_hash::FxHashMap<&'static str, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let plugins = crate::plugin::external::with_manager(|manager| {
            manager.plugin_modules(|id| disabled.contains(id))
        });
        plugins
            .iter()
            .flat_map(|(process, modules)| {
                modules.iter().map(|module| (module.id(), process.id().to_string()))
            })
            .collect()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = disabled;
        Default::default()
    }
}

/// The tools of each loaded plugin whose id is **not** in `disabled`, for
/// the Customize window: those on its ribbon tabs, then its declared
/// commands without a button. A plugin without tools is left out.
pub(crate) fn plugin_tools(
    disabled: &rustc_hash::FxHashSet<String>,
) -> Vec<crate::ui::ribbon::plugin_tools::PluginBox> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        use crate::ui::ribbon::plugin_tools::PluginBox;
        let plugins = crate::plugin::external::with_manager(|manager| {
            manager.plugin_modules(|id| disabled.contains(id))
        });
        plugins
            .into_iter()
            .map(|(process, modules)| {
                let mut tools = PluginBox::new(process.manifest().name.clone());
                for module in &modules {
                    tools.add_tab(module);
                }
                for command in process.commands() {
                    let prefix = ocs_plugin_api::ops::PLUGIN_COMMAND_PREFIX;
                    let line = format!("{prefix}{}:{}", process.id(), command.id);
                    tools.add_command(&line, &command.title);
                }
                tools
            })
            .filter(|tools| !tools.tools.is_empty())
            .collect()
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = disabled;
        Vec::new()
    }
}

/// Whether `entity` matches a contextual plugin tab's rule (API v27): an
/// XDATA record of the rule's application, holding a string that starts
/// with the rule's prefix when it has one.
#[cfg(not(target_arch = "wasm32"))]
fn contextual_rule_matches(
    rule: &ocs_plugin_api::ContextualTab,
    entity: &document::EntityType,
) -> bool {
    entity.common().extended_data.records().iter().any(|record| {
        record.application_name == rule.xdata_app
            && rule.value_prefix.as_deref().is_none_or(|prefix| {
                record.values.iter().any(|value| {
                    matches!(value, document::xdata::XDataValue::String(text) if text.starts_with(prefix))
                })
            })
    })
}

/// The ids of the contextual plugin tabs (API v27) of loaded plugins not in
/// `disabled`, and the ones among them that `selected` matches.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn plugin_context_tabs<'a>(
    disabled: &rustc_hash::FxHashSet<String>,
    selected: impl Iterator<Item = &'a document::EntityType>,
) -> (rustc_hash::FxHashSet<&'static str>, rustc_hash::FxHashSet<&'static str>) {
    let rules = crate::plugin::external::with_manager(|manager| {
        manager.contextual_tabs(|id| disabled.contains(id))
    });
    let all = rules.iter().map(|(id, _)| *id).collect();
    let mut on = rustc_hash::FxHashSet::default();
    if !rules.is_empty() {
        for entity in selected {
            for (id, rule) in &rules {
                if contextual_rule_matches(rule, entity) {
                    on.insert(*id);
                }
            }
            if on.len() == rules.len() {
                break;
            }
        }
    }
    (all, on)
}

/// Command names contributed by loaded external plugins whose id is **not** in
/// `disabled` — every ribbon tool's command id plus manifest command prefixes.
/// The host merges these into command-line autocomplete so plugin commands are
/// discoverable by typing, not only via ribbon buttons (#272).
pub fn plugin_command_names(disabled: &rustc_hash::FxHashSet<String>) -> Vec<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::plugin::external::with_manager(|manager| {
            manager.command_names(|id| disabled.contains(id))
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = disabled;
        Vec::new()
    }
}

/// Whether `line` starts a command a loaded plugin advertises (a ribbon
/// command id or a manifest command prefix). Lisp lines never do.
pub(crate) fn advertises(app: &OpenCADStudio, line: &str) -> bool {
    let line = line.trim_start();
    if line.starts_with('(') {
        return false;
    }
    let Some(verb) = line.split_whitespace().next() else {
        return false;
    };
    let verb = verb.trim_start_matches(['_', '.']);
    #[cfg(test)]
    if TEST_ADVERTISED.with(|t| t.borrow().iter().any(|v| v.eq_ignore_ascii_case(verb))) {
        return true;
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let disabled = app.disabled_plugin_ids();
        crate::plugin::external::with_manager(|manager| {
            manager.advertises_command(verb, |id| disabled.contains(id))
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (app, verb);
        false
    }
}

/// The name of the loaded plugin that advertises the command `verb`.
pub(crate) fn advertiser(app: &OpenCADStudio, verb: &str) -> Option<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let disabled = app.disabled_plugin_ids();
        crate::plugin::external::with_manager(|manager| {
            manager.command_advertiser(verb, |id| disabled.contains(id))
        })
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (app, verb);
        None
    }
}

// Commands the tests treat as advertised by a plugin, without loading one.
#[cfg(test)]
thread_local! {
    pub(crate) static TEST_ADVERTISED: std::cell::RefCell<Vec<String>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

/// Dispatch `cmd` to a loaded external plugin (skipping disabled ones).
/// Returns true if one handled it.
///
/// Deterministic boot (API v12 hardening): while a plugin runner is still in
/// its boot window, an unhandled dispatch of a command a loaded plugin lists
/// by exact name is retried a bounded number of times, healing spawn/
/// handshake races; a command still refused after the retries gets a visible
/// headline instead of a silent "unknown command".
pub(crate) fn try_dispatch(app: &mut OpenCADStudio, tab: usize, cmd: &str) -> bool {
    #[cfg(not(target_arch = "wasm32"))]
    {
        let disabled = app.disabled_plugin_ids();
        let (mut handled, mut result) = dispatch_with_boot_retry(app, tab, cmd, &disabled);
        // A plugin whose process died is started again and asked once more,
        // so its commands do not stay unknown until the program restarts
        // (#5219). Not from inside another plugin call, which holds the
        // plugin manager.
        if !handled && !result.dead_plugins.is_empty() && crate::plugin::external::manager_free() {
            let mut restarted = false;
            for id in std::mem::take(&mut result.dead_plugins) {
                match crate::plugin::external::reload_plugin(&id, app) {
                    Ok(_) => {
                        restarted = true;
                        app.command_line.push_info(&format!(
                            "Plugin '{id}' process died; it was started again."
                        ));
                    }
                    Err(err) => app.push_plugin_error(&format!(
                        "Plugin '{id}' process died and could not be started again: {err}"
                    )),
                }
            }
            if restarted {
                (handled, result) = dispatch_with_boot_retry(app, tab, cmd, &disabled);
            }
        }
        for id in result.dead_plugins {
            app.push_plugin_error(&format!("Plugin '{id}' process died; skipping dispatch"));
        }
        for (id, err) in result.errors {
            app.push_plugin_error(&format!("Plugin '{id}' dispatch error: {err}"));
        }
        if let Some((process, command_id)) = result.started {
            app.set_active_command(
                tab,
                Box::new(
                    crate::app::plugin_host::PluginProcessInteractiveAdapter::new(
                        process, command_id,
                    ),
                ),
            );
        }
        handled
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (app, tab, cmd);
        false
    }
}

/// One dispatch attempt against the live manager.
#[cfg(not(target_arch = "wasm32"))]
fn dispatch_once(
    app: &mut OpenCADStudio,
    tab: usize,
    cmd: &str,
    disabled: &rustc_hash::FxHashSet<String>,
) -> (bool, ocs_plugin_api::process::DispatchResult) {
    use super::host::HostSession;
    let mut host = HostSession::new(app, tab);
    let result = crate::plugin::external::with_manager(|manager| {
        manager.dispatch(&mut host, cmd, |id| disabled.contains(id))
    });
    (result.handled, result)
}

/// The boot-race retry: when a runner has not attached its notification
/// channel yet, a loaded plugin lists the typed verb by exact name, and the
/// dispatch went unanswered with no error and no dead plugin, retry a
/// bounded number of times — and give a persistent refusal a visible
/// headline so the failure is never silent.
#[cfg(not(target_arch = "wasm32"))]
fn dispatch_with_boot_retry(
    app: &mut OpenCADStudio,
    tab: usize,
    cmd: &str,
    disabled: &rustc_hash::FxHashSet<String>,
) -> (bool, ocs_plugin_api::process::DispatchResult) {
    let (mut handled, mut result) = dispatch_once(app, tab, cmd, disabled);
    if handled || !result.errors.is_empty() || !result.dead_plugins.is_empty() {
        return (handled, result);
    }
    let booting_plugin_command = crate::plugin::external::with_manager(|manager| {
        let booting = manager
            .alive_ids()
            .iter()
            .any(|id| manager.notification_channel_attached(id) == Some(false));
        booting
            && manager
                .command_names(|id| disabled.contains(id))
                .iter()
                .any(|name| name == cmd)
    });
    if !booting_plugin_command {
        return (handled, result);
    }
    const RETRIES: usize = 2;
    const RETRY_PAUSE: std::time::Duration = std::time::Duration::from_millis(120);
    app.push_plugin_error(&format!(
        "'{cmd}' is listed by a loaded plugin but was not handled yet; retrying \
         ({RETRIES}x, {RETRY_PAUSE:?}) — a runner may still be finishing its boot handshake"
    ));
    for _ in 0..RETRIES {
        std::thread::sleep(RETRY_PAUSE);
        let disabled = app.disabled_plugin_ids();
        let (again, retried) = dispatch_once(app, tab, cmd, &disabled);
        handled = again;
        // Keep the last result's diagnostics; started-commands surfaced above.
        if retried.started.is_some() {
            result.started = retried.started;
        }
        result.errors = retried.errors;
        result.dead_plugins = retried.dead_plugins;
        if handled {
            break;
        }
    }
    if !handled {
        app.push_plugin_error(&format!(
            "plugin command '{cmd}' is listed by its (alive) plugin but the dispatch still \
             went unhandled; the runner may be wedged"
        ));
    }
    (handled, result)
}
