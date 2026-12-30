//! What a double-click on an object and the mouse buttons run
//! (`DoubleClickRoot` and `MouseButtonRoot`).
//!
//! A double-click action goes by the kind of object it is for, one a kind;
//! a mouse button by its group (the keys held with it) and its place in the
//! group. Both refer to a command of the command list. The user's own go
//! over the shipped ones; a loaded partial file only fills the kinds and
//! buttons that have none, as with keyboard shortcuts.

use super::command::CommandDef;
use super::edit::EditError;
use super::edit_toolbox::Files;
use super::merge::{group_alias, unprefixed, without_group};
use super::partial::{copy_own_commands, owner};
use super::{shortcut, CuiFile};

/// What a double-click on an object of one kind runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DoubleClick {
    /// The kind of object, by the key its right-click menu has too
    /// (`CIRCLE`, `ACAD_TABLE`), or as the file names one OCS lacks.
    pub kind: String,
    /// A name of its own; empty: the kind's, in the user's language.
    pub name: String,
    /// The command, by its ID; empty: nothing happens.
    pub command: String,
    /// The ID the file gives it.
    pub uid: String,
}

/// What one mouse button runs.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonSlot {
    /// The command, by its ID; empty: what the button does by itself.
    pub command: String,
    pub uid: String,
    /// The file says nothing of this button: the files below do. It only
    /// holds the place of one before a button the file does say.
    pub inherit: bool,
}

/// The mouse buttons with the same keys held: the right one, the middle
/// one, then those OCS keeps without using them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ButtonGroup {
    /// `AUX1`…`AUX4` for [`GROUPS`]; any other is kept.
    pub alias: String,
    pub uid: String,
    pub slots: Vec<ButtonSlot>,
}

/// The groups OCS uses: a click, with Shift, with Ctrl, with both.
pub const GROUPS: [&str; 4] = ["AUX1", "AUX2", "AUX3", "AUX4"];

/// The place of the right and the middle button in a group.
pub const RIGHT: usize = 0;
pub const MIDDLE: usize = 1;

/// The buttons OCS uses.
pub const BUTTONS: [usize; 2] = [RIGHT, MIDDLE];

/// The group for the keys held.
pub fn group_for(shift: bool, ctrl: bool) -> &'static str {
    GROUPS[usize::from(shift) + 2 * usize::from(ctrl)]
}

/// The group and button a key name of the settings stands for:
/// `CTRL+RIGHTCLICK`, `SHIFT+MIDDLECLICK`.
pub fn button_of_key(key: &str) -> Option<(&'static str, usize)> {
    let key = key.trim().to_ascii_uppercase();
    let (keys, button) = match key.rsplit_once('+') {
        Some((keys, button)) => (keys, button),
        None => ("", key.as_str()),
    };
    let button = match button {
        "RIGHTCLICK" => RIGHT,
        "MIDDLECLICK" => MIDDLE,
        _ => return None,
    };
    let (mut shift, mut ctrl) = (false, false);
    for held in keys.split('+').filter(|k| !k.is_empty()) {
        match held {
            "SHIFT" => shift = true,
            "CTRL" => ctrl = true,
            _ => return None,
        }
    }
    Some((group_for(shift, ctrl), button))
}

/// The kinds a double-click tells apart beside those of the right-click
/// menus ([`shortcut::OBJECT_KINDS`]), and their shown names.
pub const MORE_KINDS: &[(&str, &str)] = &[
    ("ATTDYNBLOCKREF", "Dynamic Block with Attributes"),
    ("DYNBLOCKREF", "Dynamic Block"),
    ("REVIEWNOTE", "Review Note"),
];

/// The kinds OCS has under another name than files give them: the file's
/// name and OCS's. The first one of a kind is what OCS writes.
const FILE_KINDS: &[(&str, &str)] = &[
    ("TABLE", "ACAD_TABLE"),
    ("PLANESURFACE", "PLANESURF"),
    ("2DPOLYLINE", "2DPOLYLINE"),
    ("POLYLINE", "2DPOLYLINE"),
    ("ACAD_PROXY_ENTITY", "ACAD_PROXY_ENTITY"),
    ("ACAD_PROXY_E", "ACAD_PROXY_ENTITY"),
];

/// The kind a file means by DXF name `name`.
pub fn kind_from_file(name: &str) -> String {
    let name = name.trim();
    FILE_KINDS
        .iter()
        .find(|(file, _)| file.eq_ignore_ascii_case(name))
        .map_or_else(|| name.to_string(), |(_, kind)| kind.to_string())
}

/// The DXF name `kind` has in a file.
pub fn file_kind(kind: &str) -> &str {
    FILE_KINDS
        .iter()
        .find(|(_, own)| own.eq_ignore_ascii_case(kind))
        .map_or(kind, |(file, _)| file)
}

/// The kind that answers for `kind` when it has no action of its own.
pub(super) fn stand_in(kind: &str) -> Option<&'static str> {
    Some(match kind {
        "MTEXT" => "TEXT",
        "DYNBLOCKREF" | "PARAMBLOCKREF" => "BLOCKREF",
        "ATTDYNBLOCKREF" => "ATTBLOCKREF",
        "PATHARRAY" | "POLARARRAY" => "ARRAY",
        "KEYNOTE_LEGEND" => "ACAD_TABLE",
        "COMPOSITE_SURFACE" => "SURFACE",
        _ => return None,
    })
}

/// The shown name of a kind of object, in English (its key when OCS has
/// none for it).
pub fn kind_name(kind: &str) -> &str {
    MORE_KINDS
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(kind))
        .map_or_else(|| shortcut::kind_name(kind), |(_, name)| name)
}

/// [`kind_name`] in the user's language.
pub fn kind_title(kind: &str) -> String {
    crate::t!(kind_name(kind)).into_owned()
}

/// Every kind OCS knows, by key.
pub fn all_kinds() -> impl Iterator<Item = &'static str> {
    shortcut::OBJECT_KINDS
        .iter()
        .chain(MORE_KINDS)
        .map(|(key, _)| *key)
}

/// A group's shown name.
pub fn group_title(alias: &str) -> String {
    match alias.to_ascii_uppercase().as_str() {
        "AUX1" => crate::tr!("cui", "mouse-click"),
        "AUX2" => crate::tr!("cui", "mouse-shift-click"),
        "AUX3" => crate::tr!("cui", "mouse-ctrl-click"),
        "AUX4" => crate::tr!("cui", "mouse-shift-ctrl-click"),
        _ => alias.to_string(),
    }
}

/// A button's shown name.
pub fn button_title(button: usize) -> String {
    if button == RIGHT {
        crate::tr!("cui", "mouse-right")
    } else {
        crate::tr!("cui", "mouse-middle")
    }
}

impl DoubleClick {
    /// Its shown name: its own, else its kind's.
    pub fn title(&self) -> String {
        if self.name.trim().is_empty() {
            kind_title(&self.kind)
        } else {
            self.name.clone()
        }
    }
}

impl ButtonGroup {
    /// What the group says of a button; `None` when it says nothing.
    pub fn slot(&self, button: usize) -> Option<&ButtonSlot> {
        self.slots.get(button).filter(|slot| !slot.inherit)
    }
}

impl CuiFile {
    /// The double-click action for exactly `kind`.
    pub fn double_click(&self, kind: &str) -> Option<&DoubleClick> {
        self.double_clicks
            .iter()
            .find(|d| d.kind.eq_ignore_ascii_case(kind))
    }

    /// The double-click action an object of `kind` has: its own, else that
    /// of the kind that stands in for it.
    pub fn double_click_for(&self, kind: &str) -> Option<&DoubleClick> {
        self.double_click(kind)
            .or_else(|| self.double_click(stand_in(kind)?))
    }

    /// What the file says of a button of group `alias`.
    pub fn mouse_button(&self, alias: &str, button: usize) -> Option<&ButtonSlot> {
        self.mouse_buttons
            .iter()
            .find(|g| g.alias.eq_ignore_ascii_case(alias))?
            .slot(button)
    }
}

/// Put `slot` at `button` of group `alias`; the buttons before it the
/// group says nothing of stay unsaid.
pub(super) fn set_slot(
    groups: &mut Vec<ButtonGroup>,
    alias: &str,
    button: usize,
    slot: ButtonSlot,
) {
    let at = match groups
        .iter()
        .position(|g| g.alias.eq_ignore_ascii_case(alias))
    {
        Some(at) => at,
        None => {
            groups.push(ButtonGroup {
                alias: alias.to_string(),
                ..ButtonGroup::default()
            });
            groups.len() - 1
        }
    };
    let slots = &mut groups[at].slots;
    while slots.len() <= button {
        slots.push(ButtonSlot {
            inherit: true,
            ..ButtonSlot::default()
        });
    }
    let uid = std::mem::take(&mut slots[button].uid);
    slots[button] = slot;
    if slots[button].uid.is_empty() {
        slots[button].uid = uid;
    }
}

/// Take what `groups` say of a button out again; a group that says nothing
/// more goes.
pub(super) fn drop_slot(groups: &mut Vec<ButtonGroup>, alias: &str, button: usize) {
    let is = |g: &ButtonGroup| g.alias.eq_ignore_ascii_case(alias);
    if let Some(slot) = groups
        .iter_mut()
        .find(|g| is(g))
        .and_then(|g| g.slots.get_mut(button))
    {
        *slot = ButtonSlot {
            inherit: true,
            ..ButtonSlot::default()
        };
    }
    groups.retain(|g| !is(g) || g.slots.iter().any(|slot| !slot.inherit));
}

/// Put `action` in `list` in place of the one for its kind.
pub(super) fn put_double_click(list: &mut Vec<DoubleClick>, action: DoubleClick) {
    match list
        .iter_mut()
        .find(|d| d.kind.eq_ignore_ascii_case(&action.kind))
    {
        Some(have) => *have = action,
        None => list.push(action),
    }
}

/// Whether `macro_` opens the snap menu: OCS's own command, or as other
/// programs write it.
pub fn opens_snap_menu(macro_: &str) -> bool {
    let text: String = macro_
        .trim()
        .trim_start_matches("^C")
        .split_whitespace()
        .collect();
    text.eq_ignore_ascii_case("$P0=SNAP$P0=*")
        || text
            .trim_start_matches(['\'', '_', '.'])
            .eq_ignore_ascii_case("SNAPMENU")
}

/// Whether OCS can run `macro_`: it starts a command OCS has. A menu swap
/// (`$M=…` for a grip menu) or another program's command is not.
fn runs(macro_: &str) -> bool {
    opens_snap_menu(macro_) || crate::ui::runnable::is_command(macro_)
}

/// The command a loaded file's reference runs here: `None` when OCS cannot
/// run it, OCS's own Snap Menu for a macro that opens that.
fn usable(commands: &[CommandDef], id: &str) -> Option<String> {
    let find = |id: &str| commands.iter().find(|c| c.id.eq_ignore_ascii_case(id));
    let command = find(id)?;
    if opens_snap_menu(&command.macro_) {
        if let Some(own) = find("snapmenu") {
            return Some(own.id.clone());
        }
    }
    runs(&command.macro_).then(|| command.id.clone())
}

/// `partial`'s actions for the kinds and buttons `out` has none for: a
/// loaded file never changes what one already does. What OCS cannot run is
/// left out. The names are as in effect.
pub(super) fn fill(out: &mut CuiFile, partial: &OfPartial) {
    for action in &partial.double_clicks {
        if out.double_click(&action.kind).is_some() {
            continue;
        }
        if let Some(command) = usable(&out.commands, &action.command) {
            out.double_clicks.push(DoubleClick {
                command,
                ..action.clone()
            });
        }
    }
    for group in &partial.mouse_buttons {
        for (button, slot) in group.slots.iter().enumerate() {
            let taken = out
                .mouse_button(&group.alias, button)
                .is_some_and(|have| !have.command.is_empty());
            if taken || slot.inherit {
                continue;
            }
            if let Some(command) = usable(&out.commands, &slot.command) {
                let slot = ButtonSlot {
                    command,
                    ..slot.clone()
                };
                set_slot(&mut out.mouse_buttons, &group.alias, button, slot);
            }
        }
    }
}

/// The user's actions over those in `out`, one to take a button's command
/// away or do nothing included.
pub(super) fn lay_over(
    out: &mut CuiFile,
    double_clicks: Vec<DoubleClick>,
    groups: Vec<ButtonGroup>,
) {
    for action in double_clicks {
        put_double_click(&mut out.double_clicks, action);
    }
    for group in groups {
        for (button, slot) in group.slots.into_iter().enumerate() {
            if !slot.inherit {
                set_slot(&mut out.mouse_buttons, &group.alias, button, slot);
            }
        }
    }
}

/// Another program's `file` as the user's own: an empty button says nothing
/// of what OCS's does, nor does an action OCS cannot run.
pub(super) fn only_usable(file: &mut CuiFile, main: &CuiFile) {
    let known: Vec<CommandDef> = file
        .commands
        .iter()
        .chain(&main.commands)
        .cloned()
        .collect();
    file.double_clicks
        .retain_mut(|action| match usable(&known, &action.command) {
            Some(command) => {
                action.command = command;
                true
            }
            None => false,
        });
    for group in &mut file.mouse_buttons {
        for slot in &mut group.slots {
            match usable(&known, &slot.command) {
                Some(command) => slot.command = command,
                None => {
                    slot.command.clear();
                    slot.inherit = true;
                }
            }
        }
    }
    file.mouse_buttons
        .retain(|g| g.slots.iter().any(|slot| !slot.inherit));
}

/// A partial file's own actions, its commands by their names in effect: the
/// Mouse page shows them under that file.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OfPartial {
    pub group: String,
    pub double_clicks: Vec<DoubleClick>,
    pub mouse_buttons: Vec<ButtonGroup>,
}

// ── Edits ──────────────────────────────────────────────────────────────────

/// `one`, a double-click action or mouse button as in effect, as the partial
/// file at `at` names its command. A command of the user's own goes along.
fn for_partial(files: &mut Files<'_>, resolved: &CuiFile, at: usize, mut one: CuiFile) -> CuiFile {
    let main = super::main_cui();
    let partial = &mut files.partials[at];
    copy_own_commands(&mut one, main, resolved, files.user, partial);
    unprefixed(&one, partial)
}

/// The command `partial` names `id`, by its name in effect.
fn in_effect(partial: &CuiFile, id: &str) -> String {
    if !id.is_empty() && partial.command(id).is_some() {
        group_alias(&partial.group, id)
    } else {
        id.to_string()
    }
}

/// Change the double-click action `id`: a kind of object, with a partial
/// file's group in front for one of that file (`ET:CIRCLE`), which is
/// edited there. Made when there is none.
pub fn set_double_click(
    mut files: Files<'_>,
    resolved: &CuiFile,
    id: &str,
    change: impl FnOnce(&mut DoubleClick),
) -> Result<(), EditError> {
    let at = owner(files.partials, id);
    let mut action = match at {
        Some(at) => {
            let partial = &files.partials[at];
            let kind = without_group(&partial.group, id).unwrap_or(id);
            let mut action = partial.double_click(kind).cloned().unwrap_or_default();
            action.kind = kind.to_string();
            action.command = in_effect(partial, &action.command);
            action
        }
        None => {
            let mut action = resolved.double_click(id).cloned().unwrap_or_default();
            action.kind = id.to_string();
            action
        }
    };
    if action.kind.trim().is_empty() {
        return Err(EditError::Missing);
    }
    change(&mut action);
    let name = action.name.trim();
    if name == kind_title(&action.kind) || name.eq_ignore_ascii_case(kind_name(&action.kind)) {
        action.name.clear();
    }
    match at {
        Some(at) => {
            let one = CuiFile {
                double_clicks: vec![action],
                ..CuiFile::default()
            };
            for action in for_partial(&mut files, resolved, at, one).double_clicks {
                put_double_click(&mut files.partials[at].double_clicks, action);
            }
        }
        None => {
            // As OCS has it again: no change of the user's.
            let shipped = super::main_cui()
                .double_click(&action.kind)
                .is_some_and(|d| d.name == action.name && d.command == action.command);
            if shipped {
                let list = &mut files.user.double_clicks;
                list.retain(|d| !d.kind.eq_ignore_ascii_case(&action.kind));
            } else {
                put_double_click(&mut files.user.double_clicks, action);
            }
        }
    }
    Ok(())
}

/// Take double-click action `id` out of the user's file, or out of the
/// partial file its group names.
pub fn remove_double_click(files: Files<'_>, id: &str) -> Result<(), EditError> {
    let (list, kind) = match owner(files.partials, id) {
        Some(at) => {
            let partial = &mut files.partials[at];
            let kind = without_group(&partial.group, id).unwrap_or(id);
            (&mut partial.double_clicks, kind)
        }
        None => (&mut files.user.double_clicks, id),
    };
    let before = list.len();
    list.retain(|d| !d.kind.eq_ignore_ascii_case(kind));
    if list.len() == before {
        return Err(EditError::Missing);
    }
    Ok(())
}

/// Give a button of group `alias` (`ET:AUX2` for a partial file's) command
/// `command`; an empty one clears it.
pub fn set_mouse_button(
    mut files: Files<'_>,
    resolved: &CuiFile,
    alias: &str,
    button: usize,
    command: &str,
) -> Result<(), EditError> {
    match owner(files.partials, alias) {
        Some(at) => {
            let group = files.partials[at].group.clone();
            let alias = without_group(&group, alias).unwrap_or(alias);
            let mut one = CuiFile::default();
            put_button(&mut one, alias, button, command);
            let one = for_partial(&mut files, resolved, at, one);
            if let Some(slot) = one.mouse_button(alias, button).cloned() {
                set_slot(&mut files.partials[at].mouse_buttons, alias, button, slot);
            }
        }
        None => put_button(files.user, alias, button, command),
    }
    Ok(())
}

/// Give a button of the user's file command `command`; an empty one clears
/// it.
pub fn put_button(user: &mut CuiFile, alias: &str, button: usize, command: &str) {
    let slot = ButtonSlot {
        command: command.to_string(),
        ..ButtonSlot::default()
    };
    set_slot(&mut user.mouse_buttons, alias, button, slot);
}

/// Take what the user's file says of a button out again.
pub fn revert_mouse_button(user: &mut CuiFile, alias: &str, button: usize) {
    drop_slot(&mut user.mouse_buttons, alias, button);
}

#[cfg(test)]
#[path = "mouse_tests.rs"]
mod tests;
