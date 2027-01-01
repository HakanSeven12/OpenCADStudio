//! Commands and toolboxes of the Command List moved or copied into a loaded
//! partial file. OCS's own go in too: here they are what is asked for.
//!
//! One of the user's own that nothing uses moves; any other is copied. A
//! copy made before is used again, so doing it twice adds nothing.

use super::command::{self, CommandDef};
use super::edit::EditError;
use super::edit_toolbox::Files;
use super::merge::{group_alias, without_group};
use super::partial::{owner, plain_id, same, same_command};
use super::partial_move::{Taken, What};
use super::{CuiFile, Toolbox};

/// Whether command `id` is the user's own and used nowhere: it can leave the
/// user's file.
fn command_moves(
    user: &CuiFile,
    main: &CuiFile,
    partials: &[CuiFile],
    resolved: &CuiFile,
    id: &str,
) -> bool {
    let runs = |other: &String| same(other, id);
    let on_switch = resolved.workspaces.iter().flat_map(|w| &w.on_switch);
    let keys = resolved.accelerators.iter().map(|a| &a.command);
    user.command(id).is_some()
        && main.command(id).is_none()
        && owner(partials, id).is_none()
        && command::uses_of(resolved, id).is_empty()
        && !on_switch.chain(keys).any(runs)
}

/// Whether `what` (a command or a toolbox) moves into a partial file; else
/// it is copied.
pub fn moves(
    user: &CuiFile,
    main: &CuiFile,
    partials: &[CuiFile],
    resolved: &CuiFile,
    what: &What,
) -> bool {
    match what {
        What::Command(id) => command_moves(user, main, partials, resolved, id),
        What::Toolbox(name) => {
            main.toolbox(name).is_none()
                && owner(partials, name).is_none()
                && resolved
                    .toolbox_tools(name)
                    .iter()
                    .all(|c| command_moves(user, main, partials, resolved, &c.id))
        }
        _ => false,
    }
}

/// Put `command` in toolbox `toolbox` of `partial`, last: its id there. One
/// that is there already is used again.
fn put(
    partial: &mut CuiFile,
    main: &CuiFile,
    command: &CommandDef,
    plain: &str,
    toolbox: &str,
) -> String {
    let there = partial
        .commands
        .iter()
        .find(|c| same_command(c, command) && same(c.group.trim(), toolbox.trim()));
    if let Some(there) = there {
        return there.id.clone();
    }
    // Not the name of one of OCS's: what the file refers to stays OCS's.
    let taken = |id: &str| partial.command(id).is_some() || main.command(id).is_some();
    let id = if taken(plain) {
        super::ids::new_command_id(plain, taken)
    } else {
        plain.to_string()
    };
    partial.commands.push(CommandDef {
        id: id.clone(),
        group: toolbox.to_string(),
        ..command.clone()
    });
    let at = partial
        .toolboxes
        .iter()
        .position(|t| same(t.name.trim(), toolbox.trim()));
    if let Some(at) = at {
        partial.toolboxes[at].order.push(id.clone());
    }
    id
}

/// Put `what`, a command or a toolbox with its commands, in the partial file
/// of `group`: its name in effect there.
pub fn take(
    files: Files<'_>,
    main: &CuiFile,
    resolved: &CuiFile,
    what: &What,
    group: &str,
) -> Result<Taken, EditError> {
    let Files { user, partials } = files;
    let at = partials
        .iter()
        .position(|p| same(&p.group, group))
        .ok_or(EditError::Missing)?;
    let group = partials[at].group.clone();
    let (name, commands): (&str, Vec<CommandDef>) = match what {
        What::Command(id) => {
            let command = resolved.command(id).ok_or(EditError::Missing)?;
            (command.group.as_str(), vec![command.clone()])
        }
        What::Toolbox(name) => {
            resolved.toolbox(name).ok_or(EditError::Missing)?;
            let tools = resolved.toolbox_tools(name);
            (name.as_str(), tools.into_iter().cloned().collect())
        }
        _ => return Err(EditError::Missing),
    };
    let asked = match what {
        What::Command(id) => id.as_str(),
        _ => name,
    };
    if owner(partials, asked) == Some(at) {
        return Err(EditError::Missing);
    }
    let moving = moves(user, main, partials, resolved, what);
    let groups: Vec<String> = partials.iter().map(|p| p.group.clone()).collect();
    let plain = |id: &str| plain_id(id, groups.iter().map(String::as_str)).to_string();
    let toolbox = plain(name.trim());
    let partial = &mut partials[at];
    if !toolbox.is_empty() && partial.toolbox(&toolbox).is_none() {
        // The commands filed under it without a toolbox of its name keep
        // their order.
        let order = partial.toolbox_tools(&toolbox);
        let order = order.iter().map(|c| c.id.clone()).collect();
        partial.toolboxes.push(Toolbox {
            name: toolbox.clone(),
            order,
            ..Toolbox::default()
        });
    }
    let mut landed = String::new();
    for command in &commands {
        landed = put(partial, main, command, &plain(&command.id), &toolbox);
    }
    if moving {
        let gone = |id: &str| commands.iter().any(|c| same(&c.id, id));
        user.commands.retain(|c| !gone(&c.id));
        for toolbox in &mut user.toolboxes {
            toolbox.order.retain(|id| !gone(id));
        }
        if matches!(what, What::Toolbox(_)) {
            user.toolboxes.retain(|t| !same(t.name.trim(), name.trim()));
        }
    }
    let alias = match what {
        What::Command(_) => landed,
        _ => toolbox,
    };
    Ok(Taken {
        alias: if without_group(&group, &alias).is_some() {
            alias
        } else {
            group_alias(&group, &alias)
        },
        ..Taken::default()
    })
}
