//! The declared commands' placements in the host UI (API v47, stage S07).
//!
//! A command declares where it appears — the `ribbon` key places a button
//! in the plugin's commands tab, `"quad": true` declares a context-menu
//! entry — and the `applies_to` key names the kinds it applies to. The
//! parse ([`ocs_plugin_api::ops::parse_declared_commands`]) validated the
//! declaration once at spawn; this module serves the three things the host
//! does with it:
//!
//! - **Placement**: the ribbon tab is synthesized at load in the plugin
//!   manager ([`ocs_plugin_api::ribbon::owned::declared_commands_tab`]);
//!   the quad entries join the registered panels in the quad feed
//!   (`plugin_host::quad`). Every button and entry dispatches the
//!   [`PLUGIN_COMMAND_PREFIX`] scheme, so one route serves the ribbon
//!   click, the quad pick and typed input alike.
//! - **The run**: [`split_plugin_command`] parses the scheme for the
//!   dispatcher; the run itself is `app::automation`'s
//!   `plugin_command_ui_run`, which shares the bridge run's checks (the
//!   disabled and dead plugin refusals, the identity and the capability
//!   law) and adds the `applies_to` check against the active selection.
//! - **Enablement**: [`command_applies`] decides, [`refresh_declared_command_tools`]
//!   applies it to the ribbon tools on every selection change — a command
//!   with kinds is enabled only while the selection carries one of them.
//!
//! Kind ids come from the host's kind registry
//! ([`crate::plugin::kinds`]); nothing here names a particular kind. The
//! same registry check ran at load, so an id that arrives here is served.

use document::Handle;

/// The dispatch scheme of a placed declared command, the contract crate's
/// constant — the single source of the literal for the synthesis (ribbon
/// buttons, quad entries) and this route.
pub(crate) use ocs_plugin_api::ops::PLUGIN_COMMAND_PREFIX;

/// Parses a `plugincommand:` dispatch string into its
/// `(plugin id, command id)`. The scheme prefix matches in any letter
/// case (the command line uppercases a typed verb); the ids are the rest
/// after the first colon, verbatim — the caller canonicalizes them, since
/// both are the same in any letter case by their own laws. Anything else
/// refuses — a malformed string is never a dispatchable command.
pub(crate) fn split_plugin_command(cmd: &str) -> Option<(&str, &str)> {
    let rest = cmd
        .get(PLUGIN_COMMAND_PREFIX.len()..)
        .filter(|_| {
            cmd.get(..PLUGIN_COMMAND_PREFIX.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(PLUGIN_COMMAND_PREFIX))
        })?;
    let (plugin_id, command_id) = rest.split_once(':')?;
    if plugin_id.is_empty() || command_id.is_empty() {
        return None;
    }
    Some((plugin_id, command_id))
}

/// The canonical `(plugin id, command id)` for a pair that may arrive in
/// any letter case — the command line uppercases a typed verb whole, so
/// a multi-byte letter arrives in its uppercase form too. Both ids are
/// compared over the uppercase forms of the two sides, the way the
/// declaration parse refuses a repeated command id and the host's
/// command dispatch compare the names they run: an id that carries `é`,
/// `д` or any other letter is the same in any letter case, and no two
/// commands of one plugin share an uppercase form, so the match is
/// unique. The first plugin whose id matches and that declares a
/// matching command wins; `None` when no loaded plugin declares the
/// pair.
pub(crate) fn canonical_plugin_command(
    plugin_id: &str,
    command_id: &str,
) -> Option<(String, String)> {
    let typed_plugin = plugin_id.to_uppercase();
    let typed_command = command_id.to_uppercase();
    crate::plugin::ops::declared_commands_all(&|_| false).into_iter().find_map(
        |(loaded_id, commands)| {
            if loaded_id.to_uppercase() != typed_plugin {
                return None;
            }
            let command = commands
                .iter()
                .find(|command| command.id.to_uppercase() == typed_command)?;
            Some((loaded_id, command.id.clone()))
        },
    )
}

/// The registered kinds of the selected handles, in selection order (a
/// handle outside every registered kind contributes nothing — another
/// entity type, or a dangling handle).
pub(crate) fn selection_kinds(
    document: &document::Document,
    handles: &[Handle],
) -> Vec<&'static str> {
    handles
        .iter()
        .filter_map(|handle| crate::plugin::reads::kind_of_handle(document, *handle))
        .map(|kind| kind.id)
        .collect()
}

/// Whether `command` applies to a selection that carries `kinds`: an empty
/// `applies_to` is universal, otherwise one of the selection's kinds must
/// be declared. The same verdict the enablement and the run both apply.
pub(crate) fn command_applies(command: &ocs_plugin_api::ops::DeclaredCommand, kinds: &[&str]) -> bool {
    command.applies_to.is_empty()
        || command
            .applies_to
            .iter()
            .any(|declared| kinds.iter().any(|kind| kind == declared))
}

/// Puts every visible plugin's declared command buttons in their selection
/// state: a command with an `applies_to` list is enabled exactly while the
/// active tab's selection carries one of its kinds, joining the tools a
/// plugin greyed in the ribbon's disabled-tool set (the v42 mechanism). A
/// command without a list stays at the ribbon default (enabled). Called on
/// every selection change and after a load — and on every ribbon draw, so
/// a stale state never outlives the selection that made it.
pub(crate) fn refresh_declared_command_tools(app: &crate::app::OpenCADStudio) {
    let Some(tab) = app.tabs.get(app.active_tab) else {
        return;
    };
    let handles = tab.scene.selected_handles_in_order();
    let kinds = selection_kinds(&tab.scene.session.document, &handles);
    // The ribbon takes the whole disabled set at once: the tools a plugin
    // greyed in this drawing (`HostApi::set_ribbon_enabled`) keep their
    // grey whatever the selection, and the declared commands whose kinds
    // the selection does not carry join them — an id the selection no
    // longer disables simply drops out of the rebuilt set.
    let mut disabled = tab.plugin_disabled_tools.clone();
    let disabled_plugins = &app.plugin_ui.disabled_plugins;
    for (plugin_id, commands) in
        crate::plugin::ops::declared_commands_all(&|id| disabled_plugins.contains(id))
    {
        for command in commands {
            if command.applies_to.is_empty() || command_applies(&command, &kinds) {
                continue;
            }
            disabled.insert(format!("{PLUGIN_COMMAND_PREFIX}{plugin_id}:{}", command.id));
        }
    }
    crate::ui::ribbon::set_disabled_tools(&disabled);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_plugin_command_parses_strict_pairs() {
        assert_eq!(
            split_plugin_command("plugincommand:opencad.python:test.make_point"),
            Some(("opencad.python", "test.make_point"))
        );
        // The command id is the rest, verbatim: a colon inside it survives.
        assert_eq!(
            split_plugin_command("plugincommand:a:b:c:d"),
            Some(("a", "b:c:d"))
        );
        assert_eq!(split_plugin_command("plugincommand:a:"), None);
        assert_eq!(split_plugin_command("plugincommand::b"), None);
        assert_eq!(split_plugin_command("plugincommand:"), None);
        assert_eq!(split_plugin_command("plugincommand:a"), None);
        assert_eq!(split_plugin_command("LINE"), None);
        assert_eq!(split_plugin_command(""), None);
        // The quad scheme is a different door.
        assert_eq!(split_plugin_command("quadplugin:a:b:c"), None);
    }

    /// `command_applies` is the one verdict: an empty list is universal, a
    /// declared list matches on any of the selection's kinds.
    #[test]
    fn command_applies_matches_the_selections_kinds() {
        let command = |applies_to: &[&str]| ocs_plugin_api::ops::DeclaredCommand {
            id: "test.command".to_owned(),
            title: "T".to_owned(),
            kind: ocs_plugin_api::ops::DeclaredCommandKind::HostOp,
            op: Some("entity.create@1".to_owned()),
            input_schema: None,
            undo_label: "U".to_owned(),
            applies_to: applies_to.iter().map(|kind| kind.to_string()).collect(),
            ribbon: None,
            quad: false,
            recipe: None,
        };
        let universal = command(&[]);
        assert!(command_applies(&universal, &[]));
        assert!(command_applies(&universal, &["tin_surface"]));
        let surface_only = command(&["tin_surface"]);
        assert!(command_applies(&surface_only, &["tin_surface", "cogo_point"]));
        assert!(!command_applies(&surface_only, &["cogo_point"]));
        assert!(!command_applies(&surface_only, &[]));
    }
}
