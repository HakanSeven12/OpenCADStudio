//! Edits of the command list: a command changed (for every place that uses
//! it), reverted, made new or deleted (an unused one only). The user's file
//! keeps a command of its own, or its override of a shipped or partial
//! one under the same id.

use super::command::CommandDef;
use super::edit::EditError;
use super::CuiFile;

/// Whether `id` names a command of the shipped or a partial file.
pub fn is_shipped(base: &[CommandDef], id: &str) -> bool {
    base.iter().any(|c| c.id.eq_ignore_ascii_case(id))
}

/// Whether the user's file changes the shipped or partial command `id`.
pub fn is_edited(user: &CuiFile, base: &[CommandDef], id: &str) -> bool {
    user.command(id).is_some() && is_shipped(base, id)
}

/// Change command `id` with `change`: the user's own, or the user's
/// override of the one in effect.
pub fn set_command(
    user: &mut CuiFile,
    resolved: &CuiFile,
    id: &str,
    change: impl FnOnce(&mut CommandDef),
) -> Result<(), EditError> {
    let mut command = resolved.command(id).cloned().ok_or(EditError::Missing)?;
    change(&mut command);
    command.id = id.to_string();
    match user
        .commands
        .iter_mut()
        .find(|c| c.id.eq_ignore_ascii_case(id))
    {
        Some(slot) => *slot = command,
        None => user.commands.push(command),
    }
    Ok(())
}

/// Drop the user's override of the shipped or partial command `id`.
/// Answers whether there was one.
pub fn revert_command(user: &mut CuiFile, base: &[CommandDef], id: &str) -> bool {
    if !is_shipped(base, id) {
        return false;
    }
    let before = user.commands.len();
    user.commands.retain(|c| !c.id.eq_ignore_ascii_case(id));
    user.commands.len() != before
}
