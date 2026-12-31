//! ATTEDIT with arguments, and -ATTEDIT: the attributes of block references
//! read and changed from the command line.

use super::*;

/// Every block reference of the drawing.
fn every_insert(app: &OpenCADStudio, i: usize) -> Vec<document::Handle> {
    app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Insert(_) => Some(entity.common().handle),
            _ => None,
        })
        .collect()
}

/// -ATTEDIT alone: asks what to change, among the attributes of the drawing.
fn ask_global_edit(app: &mut OpenCADStudio, i: usize) {
    use crate::modules::draw::modify::attedit::{
        AttributeCandidate, DashAtteditCommand,
    };
    let candidates: Vec<AttributeCandidate> = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Insert(insert) => Some(insert),
            _ => None,
        })
        .flat_map(|insert| {
            let on_screen = app.typed_point_in_view(
                i,
                glam::DVec3::new(
                    insert.insert_point.x,
                    insert.insert_point.y,
                    insert.insert_point.z,
                ),
            );
            let handle = insert.common.handle;
            insert
                .attributes
                .iter()
                .map(move |attr| AttributeCandidate {
                    handle,
                    block: insert.block_name.clone(),
                    tag: attr.tag.clone(),
                    value: attr.get_value().to_string(),
                    on_screen,
                })
        })
        .collect();
    let command = DashAtteditCommand::new(candidates);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
}

/// Renames the tag `old` on `targets`; with none, on every reference.
fn rename_tag(
    app: &mut OpenCADStudio,
    i: usize,
    mut targets: Vec<document::Handle>,
    old: &str,
    new: &str,
) {
    // No handle and no selection means the whole drawing: the
    // global rename every reference sees.
    if targets.is_empty() {
        targets = every_insert(app, i);
    }
    let old_up = old.to_uppercase();
    let mut reports = Vec::new();
    let mut changed = 0usize;
    let mut refs = 0usize;
    app.push_undo_snapshot(i, "ATTEDIT RENAME");
    for handle in &targets {
        if app.tabs[i].scene.is_layer_locked(*handle) {
            continue;
        }
        if let Some(document::EntityType::Insert(ins)) = app.tabs[i]
            .scene
            .session.document
            .entities_mut()
            .find(|e| e.common().handle == *handle)
        {
            let mut renamed_here = 0usize;
            for attr in &mut ins.attributes {
                if attr.tag.to_uppercase() == old_up {
                    let previous = attr.tag.clone();
                    attr.tag = new.to_string();
                    reports.push(format!(
                        "  Insert {handle:x}: [{previous}] -> [{new}]"
                    ));
                    changed += 1;
                    renamed_here += 1;
                }
            }
            if renamed_here > 0 {
                refs += 1;
            }
        }
    }
    if changed > 0 {
        app.tabs[i].dirty = true;
        for line in &reports {
            app.command_line.push_output(line);
        }
        app.command_line.push_output(
            crate::tf!(
                "ATTEDIT: renamed {changed} attribute(s) [{old_up}] -> [{new}] in {refs} reference(s)."
            )
            .as_ref(),
        );
    } else {
        app.command_line
            .push_error(crate::tf!("ATTEDIT: tag '{old_up}' not found.").as_ref());
    }
}

/// Swaps the string `old` for `new` in the values of `targets`; with none,
/// of every reference. `specs` narrows it: block name, tag, value, and
/// `VISIBLE` for the references on screen only.
fn replace_in_values(
    app: &mut OpenCADStudio,
    i: usize,
    mut targets: Vec<document::Handle>,
    old: &str,
    new: &str,
    specs: &[&str],
) {
    // No handle and no selection means the whole drawing.
    if targets.is_empty() {
        targets = every_insert(app, i);
    }
    // The reference narrows the global edit with block-name,
    // tag and value specifications, in that order.
    let block_spec = specs.first().copied().unwrap_or("*");
    let tag_spec = specs.get(1).copied().unwrap_or("*");
    let value_spec = specs.get(2).copied().unwrap_or("*");
    // The global question flow appends its on-screen answer.
    let visible_only = specs
        .get(3)
        .is_some_and(|flag| flag.eq_ignore_ascii_case("VISIBLE"));
    let on_screen: std::collections::HashSet<document::Handle> = if visible_only {
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|entity| match entity {
                document::EntityType::Insert(insert)
                    if app.typed_point_in_view(
                        i,
                        glam::DVec3::new(
                            insert.insert_point.x,
                            insert.insert_point.y,
                            insert.insert_point.z,
                        ),
                    ) =>
                {
                    Some(entity.common().handle)
                }
                _ => None,
            })
            .collect()
    } else {
        std::collections::HashSet::new()
    };
    let mut changed = 0usize;
    let mut occurrences = 0usize;
    app.push_undo_snapshot(i, "ATTEDIT REPLACE");
    for handle in &targets {
        if app.tabs[i].scene.is_layer_locked(*handle) {
            continue;
        }
        if visible_only && !on_screen.contains(handle) {
            continue;
        }
        if let Some(document::EntityType::Insert(ins)) = app.tabs[i]
            .scene
            .session.document
            .entities_mut()
            .find(|e| e.common().handle == *handle)
        {
            if !crate::wildcard::wildcard_match(&ins.block_name, block_spec) {
                continue;
            }
            for attr in &mut ins.attributes {
                if !crate::wildcard::wildcard_match(&attr.tag, tag_spec) {
                    continue;
                }
                let value = attr.get_value().to_string();
                if crate::wildcard::wildcard_match(&value, value_spec)
                    && value.contains(old)
                {
                    occurrences += value.matches(old).count();
                    attr.set_value(value.replace(old, new));
                    changed += 1;
                }
            }
        }
    }
    if changed > 0 {
        app.tabs[i].dirty = true;
        app.command_line.push_output(
            crate::tf!(
                "ATTEDIT: replaced {occurrences} occurrence(s) of '{old}' with '{new}' in {changed} attribute(s)."
            )
            .as_ref(),
        );
    } else {
        app.command_line
            .push_error(crate::tf!("ATTEDIT: string '{old}' not found.").as_ref());
    }
}

/// Lists the attributes of `targets`, or the one tag `args` names.
fn list_attributes(app: &mut OpenCADStudio, i: usize, targets: &[document::Handle], args: &[&str]) {
    let mut lines = Vec::new();
    let mut found_any = false;
    for handle in targets {
        if let Some(document::EntityType::Insert(ins)) =
            app.tabs[i].scene.session.document.get_entity(*handle)
        {
            found_any = true;
            if args.is_empty() {
                if ins.attributes.is_empty() {
                    lines.push(format!(
                        "  Insert {:x}: no attributes.",
                        handle.value()
                    ));
                } else {
                    for attr in &ins.attributes {
                        lines.push(format!(
                            "  [{}] = {}",
                            attr.tag,
                            attr.get_value()
                        ));
                    }
                }
            } else if args.len() == 1 {
                // Individual mode: list the one tag asked for.
                let tag_up = args[0].to_uppercase();
                for attr in &ins.attributes {
                    if attr.tag.to_uppercase() == tag_up {
                        lines.push(format!(
                            "  [{}] = {}",
                            attr.tag,
                            attr.get_value()
                        ));
                    }
                }
            }
        }
    }
    if !found_any {
        app.command_line.push_error(
            crate::t!("ATTEDIT: no Insert entities in selection.").as_ref(),
        );
    }
    for line in lines {
        app.command_line.push_output(&line);
    }
}

/// Sets the attribute `tag` of `targets` to `new_val`.
fn set_attribute_value(
    app: &mut OpenCADStudio,
    i: usize,
    targets: &[document::Handle],
    tag: &str,
    new_val: &str,
) {
    let tag_up = tag.to_uppercase();
    let mut changed = 0usize;
    let mut reports = Vec::new();
    app.push_undo_snapshot(i, "ATTEDIT");
    for handle in targets {
        if app.tabs[i].scene.is_layer_locked(*handle) {
            continue;
        }
        if let Some(document::EntityType::Insert(ins)) = app.tabs[i]
            .scene
            .session.document
            .entities_mut()
            .find(|e| e.common().handle == *handle)
        {
            for attr in &mut ins.attributes {
                if attr.tag.to_uppercase() == tag_up {
                    let previous = attr.get_value().to_string();
                    attr.set_value(new_val);
                    reports.push(format!(
                        "  Insert {:x}: [{}] '{}' -> '{}'",
                        handle.value(),
                        attr.tag,
                        previous,
                        new_val
                    ));
                    changed += 1;
                }
            }
        }
    }
    if changed > 0 {
        app.tabs[i].dirty = true;
        for line in &reports {
            app.command_line.push_output(line);
        }
        app.command_line.push_output(
            crate::tf!(
            "ATTEDIT: updated {changed} attribute(s) [{tag_up}] = {new_val}."
        )
            .as_ref(),
        );
    } else {
        app.command_line.push_error(
            crate::tf!("ATTEDIT: tag '{tag_up}' not found in selection.")
                .as_ref(),
        );
    }
}

/// Command-line attribute editing on selected Insert entities. Bare
/// ATTEDIT and the ATE alias launch the interactive editor instead
/// (see the ATTEDIT arm in the inquiry family); the dash form is the
/// command-line entry point.
/// Usage:
/// -ATTEDIT                        — ask the measured question flow
/// -ATTEDIT REPLACE <old> <new> [block] [tag] [value]
/// — swap one string inside matching values
/// ATTEDIT <tag> <v>               — quick-set attribute <tag> to <v>
fn start_attedit_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd
        .strip_prefix("-ATTEDIT")
        .or_else(|| cmd.strip_prefix("ATTEDIT"))
        .unwrap_or("")
        .trim();
    if rest.is_empty() {
        ask_global_edit(app, i);
        return Some(Task::none());
    }
    let tokens: Vec<&str> = rest.split_whitespace().collect();
    let selection: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .collect();
    // A leading token names a block reference when the drawing has
    // an Insert with that handle; otherwise it is a tag filter.
    let first_handle = tokens.first().and_then(|token| {
        let hex = token
            .strip_prefix("0x")
            .or_else(|| token.strip_prefix("0X"))
            .unwrap_or(token);
        let value = u64::from_str_radix(hex, 16).ok()?;
        let handle = document::Handle::new(value);
        app.tabs[i]
            .scene
            .session.document
            .get_entity(handle)
            .filter(|entity| matches!(entity, document::EntityType::Insert(_)))
            .map(|_| handle)
    });
    let targets: Vec<document::Handle> = match first_handle {
        Some(handle) => vec![handle],
        None => selection,
    };
    let args = &tokens[usize::from(first_handle.is_some())..];
    let option = args.first().map(|arg| arg.to_ascii_uppercase());
    match option.as_deref() {
        Some("RENAME") => {
            let (Some(old), Some(new)) = (args.get(1), args.get(2)) else {
                app.command_line.push_error(
                    crate::t!("ATTEDIT: usage is -ATTEDIT RENAME <old tag> <new tag>.")
                        .as_ref(),
                );
                return Some(Task::none());
            };
            rename_tag(app, i, targets, old, new);
        }
        Some("REPLACE") => {
            let (Some(old), Some(new)) = (args.get(1), args.get(2)) else {
                app.command_line.push_error(
                    crate::t!(
                        "ATTEDIT: usage is -ATTEDIT REPLACE <old string> <new string>."
                    )
                    .as_ref(),
                );
                return Some(Task::none());
            };
            replace_in_values(app, i, targets, old, new, &args[3..]);
        }
        _ if targets.is_empty() => {
            // No handle and nothing selected: ask for the reference
            // instead of refusing to start.
            if args.is_empty() {
                use crate::modules::draw::modify::attedit::AtteditCommand;
                let command = AtteditCommand::new(
                    crate::modules::draw::modify::attedit::AtteditKind::Classic,
                    None,
                );
                app.command_line.push_info(&command.prompt());
                app.tabs[i].active_cmd = Some(Box::new(command));
            } else {
                app.command_line.push_error(
                    crate::t!("ATTEDIT: no Insert entities in selection.").as_ref(),
                );
            }
        }
        _ => {
            list_attributes(app, i, &targets, args);
            // Tag and value supplied: set it on every target.
            if let [tag, value, ..] = args {
                set_attribute_value(app, i, &targets, tag, value);
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["-ATTEDIT"],
    start_attedit_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ATTEDIT ",
    start: start_attedit_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-ATTEDIT ",
    start: start_attedit_args,
});
