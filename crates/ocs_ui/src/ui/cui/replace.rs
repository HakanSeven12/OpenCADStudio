//! Replace in the Customize window: another panel, tab, menu, toolbar or
//! command in the place of the one there. The place itself stays: where it
//! is, whether it shows, and how a ribbon button looks.

use super::edit::EditError;
use super::edit_workspace::{menus_of, WsList};
use super::ribbon::ContextRule;
use super::{edit, edit_ribbon, CuiFile, Tool};

/// Panel `alias` in the place of the `index`th of tab `tab`; it collapses
/// there as that one did.
pub fn tab_panel(
    user: &mut CuiFile,
    resolved: &CuiFile,
    tab: &str,
    index: usize,
    alias: &str,
) -> Result<(), EditError> {
    let now = resolved.ribbon_tab(tab).ok_or(EditError::Missing)?;
    let old = now.panels.get(index).cloned().ok_or(EditError::Missing)?;
    if resolved.ribbon_panel(alias).is_none() {
        return Err(EditError::Missing);
    }
    // Twice on one tab a panel cannot be told apart.
    if now.panels.iter().any(|p| p.eq_ignore_ascii_case(alias)) {
        return Ok(());
    }
    edit_ribbon::set_tab(user, resolved, tab, |tab| {
        if let Some(place) = tab.panels.get_mut(index) {
            *place = alias.to_string();
        }
        tab.collapse.retain(|(p, _)| !p.eq_ignore_ascii_case(alias));
        for (panel, _) in &mut tab.collapse {
            if panel.eq_ignore_ascii_case(&old) {
                *panel = alias.to_string();
            }
        }
    })
}

/// Tab `alias` in the place of the `index`th shown while `rule` holds.
pub fn state_tab(
    user: &mut CuiFile,
    resolved: &CuiFile,
    rule: &ContextRule,
    index: usize,
    alias: &str,
) -> Result<(), EditError> {
    if resolved.ribbon_tab(alias).is_none() {
        return Err(EditError::Missing);
    }
    let own = edit_ribbon::own_rule(user, resolved, rule);
    if own.tabs.iter().any(|t| t.eq_ignore_ascii_case(alias)) {
        return Ok(());
    }
    *own.tabs.get_mut(index).ok_or(EditError::Missing)? = alias.to_string();
    Ok(())
}

/// `id` (a menu, toolbar, tab or command) in the place of entry `index` of
/// list `which` of workspace `name`; it shows as that one did.
pub fn ws_ref(
    user: &mut CuiFile,
    resolved: &CuiFile,
    name: &str,
    which: WsList,
    index: usize,
    id: &str,
) -> Result<(), EditError> {
    let mut found = false;
    edit::edit_workspace(user, resolved, name, |w| {
        let place = match which {
            WsList::Menus => menus_of(resolved, w).get_mut(index).map(|m| &mut m.id),
            WsList::Toolbars => w.toolbars.get_mut(index).map(|t| &mut t.alias),
            WsList::Ribbon => {
                let tab = w.ribbon_tabs.as_mut().and_then(|t| t.get_mut(index));
                tab.map(|tab| {
                    // What was set of the old tab's panels is not of this one.
                    tab.panels.clear();
                    &mut tab.id
                })
            }
            WsList::OnSwitch => w.on_switch.get_mut(index),
            WsList::Panels => None,
        };
        if let Some(place) = place {
            *place = id.to_string();
            found = true;
        }
    })?;
    found.then_some(()).ok_or(EditError::Missing)
}

/// `new` in the place of `old`: only the item's own id stays. Its label, key
/// tip and state were about the old command.
pub fn tool(old: &Tool, new: Tool) -> Tool {
    Tool {
        id: old.id.clone(),
        cmd: String::new(),
        label: String::new(),
        keytip: String::new(),
        ribbon_id: String::new(),
        toggle: None,
        ..new
    }
}
