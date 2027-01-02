//! Edits of the toolboxes of the Command List and their tools: a toolbox
//! added, renamed or deleted (an empty one only), a tool added, moved to
//! another toolbox or place, or deleted (an unused one only).
//!
//! A toolbox of a loaded partial file is edited in that file; one of the
//! main file or of the user's own in the user's file. Names and IDs come
//! as resolved: a partial file's with its group in front (`ET:Draw`).

use super::command::{places_of, CommandDef};
use super::edit::EditError;
use super::merge::{group_alias, without_group};
use super::{CuiFile, Image, Toolbox};

/// The files an edit may change: the user's and the loaded partial files.
pub struct Files<'a> {
    pub user: &'a mut CuiFile,
    pub partials: &'a mut [CuiFile],
}

impl<'a> Files<'a> {
    /// The partial file of `group`.
    pub fn partial(self, group: &str) -> Result<&'a mut CuiFile, EditError> {
        self.partials
            .iter_mut()
            .find(|p| p.group.eq_ignore_ascii_case(group))
            .ok_or(EditError::Missing)
    }
}

/// A new tool's fields, as typed in the dialog.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewTool {
    pub title: String,
    pub help: String,
    pub command: String,
    /// The small picture; the large one, empty when it is the small one.
    pub small: String,
    pub large: String,
}

fn same(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// The partial file `name` (a resolved toolbox name or command ID) belongs
/// to, and `name` as that file has it.
pub(super) fn partial_of<'n>(partials: &[CuiFile], name: &'n str) -> Option<(usize, &'n str)> {
    partials.iter().enumerate().find_map(|(index, partial)| {
        without_group(&partial.group, name).map(|own| (index, own))
    })
}

/// Set the order of toolbox `name` in `file` (adding the toolbox when the
/// file has none of that name).
pub(super) fn set_order(file: &mut CuiFile, name: &str, order: Vec<String>) {
    for toolbox in &mut file.toolboxes {
        if !same(&toolbox.name, name) {
            toolbox
                .order
                .retain(|id| !order.iter().any(|o| same(o, id)));
        }
    }
    match file.toolboxes.iter_mut().find(|t| same(&t.name, name)) {
        Some(toolbox) => toolbox.order = order,
        None => file.toolboxes.push(Toolbox {
            name: name.trim().to_string(),
            order,
            ..Toolbox::default()
        }),
    }
}

/// The resolved order of toolbox `name` with `id` put at `at` (the end
/// when `None`, or past the end).
pub(super) fn order_with(resolved: &CuiFile, name: &str, id: &str, at: Option<usize>) -> Vec<String> {
    let mut order: Vec<String> = resolved
        .toolbox_tools(name)
        .iter()
        .map(|c| c.id.clone())
        .filter(|other| !same(other, id))
        .collect();
    let at = at.unwrap_or(order.len()).min(order.len());
    order.insert(at, id.to_string());
    order
}

/// Without the group in front, for a partial file's own copy.
fn local(group: &str, id: &str) -> String {
    without_group(group, id).unwrap_or(id).to_string()
}

/// [`set_order`] of a partial file's toolbox, from the resolved `order`.
pub(super) fn set_partial_order(partial: &mut CuiFile, name: &str, order: &[String]) {
    let order = order.iter().map(|id| local(&partial.group, id)).collect();
    set_order(partial, name, order);
}

/// Add an empty toolbox `name` to the main file's group (`group` `None`,
/// kept in the user's file) or to the partial file of that group. Answers
/// its resolved name.
pub fn append_toolbox(
    files: Files<'_>,
    resolved: &CuiFile,
    group: Option<&str>,
    name: &str,
) -> Result<String, EditError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(EditError::BadTitle);
    }
    let shown = match group {
        Some(group) => group_alias(group, name),
        None => name.to_string(),
    };
    if resolved.toolbox(&shown).is_some() {
        return Err(EditError::NameTaken);
    }
    let file = match group {
        Some(group) => files
            .partials
            .iter_mut()
            .find(|p| same(&p.group, group))
            .ok_or(EditError::Missing)?,
        None => files.user,
    };
    file.toolboxes
        .retain(|t| !(t.deleted && same(&t.name, name)));
    file.toolboxes.push(Toolbox {
        name: name.to_string(),
        ..Toolbox::default()
    });
    Ok(shown)
}

/// Rename toolbox `name` to `new`. `below` is what is under the user's
/// file (to know a toolbox of the main file from one of the user's own).
/// Answers its resolved new name.
pub fn rename_toolbox(
    files: Files<'_>,
    below: &CuiFile,
    resolved: &CuiFile,
    name: &str,
    new: &str,
) -> Result<String, EditError> {
    let new = new.trim();
    if new.is_empty() {
        return Err(EditError::BadTitle);
    }
    if resolved.toolbox(name).is_none() {
        return Err(EditError::Missing);
    }
    if let Some((index, old)) = partial_of(files.partials, name) {
        let partial = &mut files.partials[index];
        let shown = group_alias(&partial.group, new);
        if !same(&shown, name) && resolved.toolbox(&shown).is_some() {
            return Err(EditError::NameTaken);
        }
        for command in &mut partial.commands {
            if same(&command.group, old) {
                command.group = new.to_string();
            }
        }
        match partial.toolboxes.iter_mut().find(|t| same(&t.name, old)) {
            Some(toolbox) => toolbox.name = new.to_string(),
            None => partial.toolboxes.push(Toolbox {
                name: new.to_string(),
                ..Toolbox::default()
            }),
        }
        return Ok(shown);
    }
    if !same(new, name) && resolved.toolbox(new).is_some() {
        return Err(EditError::NameTaken);
    }
    let user = files.user;
    for command in &mut user.commands {
        if same(&command.group, name) {
            command.group = new.to_string();
        }
    }
    match user.toolboxes.iter_mut().find(|t| same(&t.name, name)) {
        Some(toolbox) => {
            if toolbox.was.trim().is_empty() && below.toolbox(name).is_some() {
                toolbox.was = name.trim().to_string();
            }
            toolbox.name = new.to_string();
        }
        None => user.toolboxes.push(Toolbox {
            name: new.to_string(),
            was: name.trim().to_string(),
            ..Toolbox::default()
        }),
    }
    Ok(new.to_string())
}

/// Delete toolbox `name`: refused while it holds tools.
pub fn delete_toolbox(
    files: Files<'_>,
    below: &CuiFile,
    resolved: &CuiFile,
    name: &str,
) -> Result<(), EditError> {
    if resolved.toolbox(name).is_none() {
        return Err(EditError::Missing);
    }
    if !resolved.toolbox_tools(name).is_empty() {
        return Err(EditError::NotEmpty);
    }
    if let Some((index, old)) = partial_of(files.partials, name) {
        files.partials[index]
            .toolboxes
            .retain(|t| !same(&t.name, old));
        return Ok(());
    }
    let user = files.user;
    let was = user
        .toolboxes
        .iter()
        .find(|t| same(&t.name, name))
        .map(|t| {
            if t.was.trim().is_empty() {
                t.name.clone()
            } else {
                t.was.clone()
            }
        })
        .unwrap_or_else(|| name.trim().to_string());
    user.toolboxes.retain(|t| !same(&t.name, name));
    if below.toolbox(&was).is_some() {
        user.toolboxes.push(Toolbox {
            name: was,
            deleted: true,
            ..Toolbox::default()
        });
    }
    Ok(())
}

/// Add a new tool to toolbox `toolbox` at place `at` (the end when
/// `None`): a new command. Answers its resolved ID.
pub fn add_tool(
    files: Files<'_>,
    resolved: &CuiFile,
    toolbox: &str,
    at: Option<usize>,
    tool: &NewTool,
) -> Result<String, EditError> {
    if resolved.toolbox(toolbox).is_none() {
        return Err(EditError::Missing);
    }
    let title = tool.title.trim();
    if title.is_empty() {
        return Err(EditError::BadTitle);
    }
    let small = Image::from_attr(tool.small.trim());
    let large = match tool.large.trim() {
        "" => small.clone(),
        large => Image::from_attr(large),
    };
    let command = |id: String, group: String| CommandDef {
        id,
        name: title.to_string(),
        macro_: tool.command.trim().to_string(),
        help: tool.help.trim().to_string(),
        small: small.clone(),
        large: large.clone(),
        group,
        ..CommandDef::default()
    };
    match partial_of(files.partials, toolbox) {
        Some((index, local_box)) => {
            let local_box = local_box.to_string();
            let partial = &mut files.partials[index];
            let group = partial.group.clone();
            let own = super::ids::new_command_id(title, |id| {
                resolved.command(&group_alias(&group, id)).is_some()
                    || partial.command(id).is_some()
            });
            let id = group_alias(&group, &own);
            partial.commands.push(command(own, local_box.clone()));
            set_partial_order(partial, &local_box, &order_with(resolved, toolbox, &id, at));
            Ok(id)
        }
        None => {
            let user = files.user;
            let id = super::ids::new_command_id(title, |id| {
                resolved.command(id).is_some() || user.command(id).is_some()
            });
            user.commands
                .push(command(id.clone(), toolbox.trim().to_string()));
            set_order(user, toolbox, order_with(resolved, toolbox, &id, at));
            Ok(id)
        }
    }
}

/// Move tool `id` into toolbox `to` at place `at` (the end when `None`):
/// within its toolbox it changes place. Into another file it is copied;
/// the one it came from goes when it is the user's own or a partial
/// file's and nothing uses it. Answers its resolved ID where it landed.
pub fn move_tool(
    files: Files<'_>,
    base: &[CommandDef],
    resolved: &CuiFile,
    id: &str,
    to: &str,
    at: Option<usize>,
) -> Result<String, EditError> {
    let command = resolved.command(id).cloned().ok_or(EditError::Missing)?;
    if resolved.toolbox(to).is_none() {
        return Err(EditError::Missing);
    }
    let from = partial_of(files.partials, id).map(|(index, _)| index);
    let into = partial_of(files.partials, to).map(|(index, _)| index);
    if from == into {
        return Ok(match into {
            Some(index) => {
                let partial = &mut files.partials[index];
                let group = partial.group.clone();
                let own = local(&group, id);
                let local_box = local(&group, to);
                if let Some(c) = partial.commands.iter_mut().find(|c| same(&c.id, &own)) {
                    c.group = local_box.clone();
                }
                set_partial_order(partial, &local_box, &order_with(resolved, to, id, at));
                id.to_string()
            }
            None => {
                let user = files.user;
                if !same(&command.group, to) {
                    super::edit_command::set_command(user, resolved, id, |c| {
                        c.group = to.trim().to_string();
                    })?;
                }
                set_order(user, to, order_with(resolved, to, id, at));
                id.to_string()
            }
        });
    }
    // Into another file: a copy there.
    let source_group = from.map(|index| files.partials[index].group.clone());
    let plain = match &source_group {
        Some(group) => local(group, id),
        None => id.to_string(),
    };
    let landed = match into {
        Some(index) => {
            let partial = &mut files.partials[index];
            let group = partial.group.clone();
            let local_box = local(&group, to);
            let own = super::ids::new_command_id(&plain, |id| {
                resolved.command(&group_alias(&group, id)).is_some()
                    || partial.command(id).is_some()
            });
            let own = if partial.command(&plain).is_none()
                && resolved.command(&group_alias(&group, &plain)).is_none()
            {
                plain.clone()
            } else {
                own
            };
            let landed = group_alias(&group, &own);
            partial.commands.push(CommandDef {
                id: own,
                group: local_box.clone(),
                ..command
            });
            set_partial_order(partial, &local_box, &order_with(resolved, to, &landed, at));
            landed
        }
        None => {
            let user = &mut *files.user;
            let landed = if resolved.command(&plain).is_none() && user.command(&plain).is_none() {
                plain.clone()
            } else {
                super::ids::new_command_id(&plain, |id| {
                    resolved.command(id).is_some() || user.command(id).is_some()
                })
            };
            user.commands.push(CommandDef {
                id: landed.clone(),
                group: to.trim().to_string(),
                ..command
            });
            set_order(user, to, order_with(resolved, to, &landed, at));
            landed
        }
    };
    // The one it came from goes, when it may.
    if places_of(resolved, id).is_empty() {
        match from {
            Some(index) => {
                let partial = &mut files.partials[index];
                partial.commands.retain(|c| !same(&c.id, &plain));
                for toolbox in &mut partial.toolboxes {
                    toolbox.order.retain(|o| !same(o, &plain));
                }
            }
            None if !super::edit_command::is_shipped(base, id) => {
                files.user.commands.retain(|c| !same(&c.id, id));
                for toolbox in &mut files.user.toolboxes {
                    toolbox.order.retain(|o| !same(o, id));
                }
            }
            None => {}
        }
    }
    Ok(landed)
}

/// Delete tool `id`: refused while a toolbar, menu, shortcut menu, ribbon
/// panel or the Quick Access Toolbar uses it (the places named), and for
/// one that comes with OCS.
pub fn delete_tool(
    files: Files<'_>,
    base: &[CommandDef],
    resolved: &CuiFile,
    id: &str,
) -> Result<(), EditError> {
    if resolved.command(id).is_none() {
        return Err(EditError::Missing);
    }
    let places = places_of(resolved, id);
    if !places.is_empty() {
        return Err(EditError::InUse(places));
    }
    if let Some((index, own)) = partial_of(files.partials, id) {
        let own = own.to_string();
        let partial = &mut files.partials[index];
        let places = super::command::mouse_places(partial, &own);
        if !places.is_empty() {
            return Err(EditError::InUse(places));
        }
        partial.commands.retain(|c| !same(&c.id, &own));
        for toolbox in &mut partial.toolboxes {
            toolbox.order.retain(|o| !same(o, &own));
        }
        return Ok(());
    }
    if super::edit_command::is_shipped(base, id) {
        return Err(EditError::Shipped);
    }
    files.user.commands.retain(|c| !same(&c.id, id));
    for toolbox in &mut files.user.toolboxes {
        toolbox.order.retain(|o| !same(o, id));
    }
    Ok(())
}

#[cfg(test)]
#[path = "edit_toolbox_tests.rs"]
mod tests;
