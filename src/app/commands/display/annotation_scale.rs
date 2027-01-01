//! The commands of the annotation scale and the scale list.

use super::*;

pub(super) fn start_annoallvisible_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let value = cmd.split_whitespace().nth(1).unwrap_or("");
    match value {
        "0" | "OFF" | "FALSE" => {
            app.tabs[i].scene.set_annotation_all_visible(false);
            app.tabs[i].dirty = true;
        }
        "1" | "ON" | "TRUE" => {
            app.tabs[i].scene.set_annotation_all_visible(true);
            app.tabs[i].dirty = true;
        }
        _ => app
            .command_line
            .push_error(crate::t!("ANNOALLVISIBLE: enter 0 or 1.").as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_annoautoscale_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    _i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let value = cmd.split_whitespace().nth(1).unwrap_or("");
    match value.parse::<i8>() {
        Ok(mode @ -4..=4) => app.anno_scale.annotation_auto_scale = mode,
        _ => app
            .command_line
            .push_error(crate::t!("ANNOAUTOSCALE: enter an integer from -4 through 4.").as_ref()),
    }
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_annoscale_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    // All the text after the command: an architectural name has spaces.
    let arg = command_text
        .split_once(char::is_whitespace)
        .map_or("", |(_, rest)| rest.trim());
    if arg.is_empty() {
        let name = app.tabs[i].scene.working_annotation_scale().0;
        app.command_line
            .push_output(crate::tf!("Current annotation scale: {name}").as_ref());
        return Some(Task::none());
    }
    let previous = app.tabs[i].scene.displayed_annotation_scale_handle();
    match app.set_working_annotation_scale(i, arg) {
        Some(handle) => {
            if app.anno_scale.annotation_auto_scale > 0 {
                app.tabs[i].scene.add_annotation_scale_to_objects(
                    handle,
                    previous,
                    app.anno_scale.annotation_auto_scale as u8,
                );
            }
            app.tabs[i].dirty = true;
            // The listed name, which can differ from what was typed.
            let arg = app.tabs[i].scene.working_annotation_scale().0;
            app.command_line
                .push_output(crate::tf!("Annotation scale: {arg}").as_ref());
        }
        None => app.command_line.push_error(
            crate::t!("Usage: ANNOSCALE <ratio>  e.g. 1:50, 2:1, or a factor").as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

/// SCALELISTEDIT with its words on the line (the bare command opens the
/// Scale List window, `commands/anno_scaling.rs`):
/// SCALELISTEDIT LIST         every scale with ratio and in-use count
/// SCALELISTEDIT ADD 1:50     add (name is a paper:drawing ratio)
/// SCALELISTEDIT ADD Site 1:50  add under a name of its own
/// SCALELISTEDIT DELETE 1:50  remove (not current, not in use, kept by no viewport)
/// SCALELISTEDIT DELETE FORCE 1:50  remove, drop its contexts, move its viewports off it
pub(super) fn start_scalelistedit_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd
        .trim_start_matches('-')
        .trim_start_matches("SCALELISTEDIT")
        .trim();
    let mut parts = rest.splitn(2, char::is_whitespace);
    let sub = parts.next().unwrap_or("").to_uppercase();
    let arg = parts.next().unwrap_or("").trim();
    match sub.as_str() {
        "ADD" => {
            // The ratio is the last word; words before it name
            // the scale. A ratio alone names the scale itself.
            let (arg, ratio) = match arg.rsplit_once(char::is_whitespace) {
                Some((name, ratio)) => (name.trim(), ratio),
                None => (arg, arg),
            };
            match ratio.split_once(':') {
                Some((p, d)) => match (scale_ratio_side(p), scale_ratio_side(d)) {
                    (Ok(paper), Ok(drawing)) if paper > 0.0 && drawing > 0.0 => {
                        app.push_undo_snapshot(i, "SCALELISTEDIT");
                        if app.tabs[i].scene.add_scale(arg, paper, drawing) {
                            app.tabs[i].dirty = true;
                            app.command_line
                                .push_output(crate::tf!("Added annotation scale {arg}.").as_ref());
                        } else {
                            app.command_line
                                .push_info(crate::tf!("Scale {arg} already exists.").as_ref());
                        }
                    }
                    _ => app.command_line.push_error(
                        crate::t!("SCALELISTEDIT ADD: use a ratio like 1:50.").as_ref(),
                    ),
                },
                None => app
                    .command_line
                    .push_error(crate::t!("SCALELISTEDIT ADD: use a ratio like 1:50.").as_ref()),
            }
        }
        "DELETE" | "REMOVE" => {
            let current = app.tabs[i]
                .scene
                .session
                .document
                .header
                .current_annotation_scale
                .clone();
            let (force, name) = match arg
                .split_once(char::is_whitespace)
                .map(|(first, rest)| (first, rest.trim()))
            {
                Some((first, rest)) if first.eq_ignore_ascii_case("FORCE") => (true, rest),
                _ => (false, arg),
            };
            if name.is_empty() {
                app.command_line.push_error(
                    crate::t!("Usage: SCALELISTEDIT DELETE [FORCE] <name>").as_ref(),
                );
            } else if name.eq_ignore_ascii_case(&current) {
                app.command_line.push_error(
                    crate::tf!("Cannot delete the current annotation scale ({name}).").as_ref(),
                );
            } else {
                let in_use = app.tabs[i].scene.scale_in_use_count(name);
                let viewports = app.tabs[i].scene.scale_viewport_count(name);
                if in_use > 0 && !force {
                    app.command_line.push_error(
                        crate::tf!(
                            "Cannot delete {name}: {in_use} annotative object(s) use it. Use SCALELISTEDIT DELETE FORCE {name} to remove it anyway."
                        )
                        .as_ref(),
                    );
                } else if viewports > 0 && !force {
                    // A viewport, the sheet's own among them, shows the
                    // annotative objects of the scale it keeps.
                    app.command_line.push_error(
                        crate::tf!(
                            "Cannot delete {name}: {viewports} viewport(s) keep it as their annotation scale. Use SCALELISTEDIT DELETE FORCE {name} to remove it anyway."
                        )
                        .as_ref(),
                    );
                } else {
                    app.push_undo_snapshot(i, "SCALELISTEDIT");
                    if app.tabs[i].scene.remove_scale(name) {
                        app.tabs[i].dirty = true;
                        app.command_line
                            .push_output(crate::tf!("Removed annotation scale {name}.").as_ref());
                    } else {
                        app.discard_last_undo_entry(i);
                        app.command_line.push_error(
                            crate::tf!("No annotation scale named {name}.").as_ref(),
                        );
                    }
                }
            }
        }
        "LIST" | "?" | "" => app.print_scale_list(i),
        _ => app.command_line.push_error(
            crate::t!("SCALELISTEDIT: use LIST, ADD <ratio> or DELETE <ratio>.").as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

/// ANNOSCALE / CANNOSCALE <ratio> — set the current annotation scale
/// (e.g. 1:50, 2:1, or a plain factor). Drives annotative-object size
/// in model space and is written to the drawing header.
pub(super) fn start_annoallvisible(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    use crate::command::ValuePromptCommand;
    let c = ValuePromptCommand::new("ANNOALLVISIBLE", "ANNOALLVISIBLE  new value [0/1]:");
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

pub(super) fn start_annoautoscale(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    use crate::command::ValuePromptCommand;
    let c = ValuePromptCommand::new("ANNOAUTOSCALE", "ANNOAUTOSCALE  new value [-4..4]:");
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

/// Add or remove a scale on the selected annotative objects. With
/// no preselection, gather one through the regular selection engine
/// before applying the action; a bare ADD/DELETE acts on the drawing's
/// active annotation scale, `ADD|DELETE <scale>` on that named scale.
pub(super) fn start_objectscale_add_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let adding = cmd == "OBJECTSCALE ADD" || cmd.starts_with("OBJECTSCALE ADD ");
    let explicit: Option<String> = if adding {
        cmd.strip_prefix("OBJECTSCALE ADD")
            .map(|r| r.trim().to_string())
    } else {
        cmd.strip_prefix("OBJECTSCALE DELETE")
            .map(|r| r.trim().to_string())
    };
    let explicit_scale = explicit
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string);
    let scale = if let Some(name) = explicit_scale.as_deref() {
        app.tabs[i].scene.scale_handle_ensuring(name)
    } else {
        app.tabs[i].scene.creation_annotation_scale_handle()
    };
    let Some(scale) = scale else {
        app.command_line.push_error(
            crate::t!("OBJECTSCALE: the active annotation scale is unavailable.").as_ref(),
        );
        return Some(Task::none());
    };
    let scale_label: &str = explicit_scale
        .as_deref()
        .unwrap_or("the current annotation scale");

    let selected: Vec<document::Handle> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .map(|(h, _)| *h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if selected.is_empty() {
        let command =
            crate::modules::annotate::annotation_scale::AnnotationScaleSelectionCommand::new(
                "OBJECTSCALE",
                if adding {
                    "OBJECTSCALE ADD"
                } else {
                    "OBJECTSCALE DELETE"
                },
            );
        app.command_line
            .push_info(&crate::command::CadCommand::prompt(&command));
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(Task::none());
    }

    let handles: Vec<_> = selected
        .into_iter()
        .filter(|handle| {
            let memberships = crate::scene::annotative::object_scale_memberships(
                &app.tabs[i].scene.session.document,
                *handle,
            );
            let member = memberships.iter().any(|(_, current)| *current == scale);
            if adding {
                !member
                    && app.tabs[i]
                        .scene
                        .session
                        .document
                        .get_entity(*handle)
                        .is_some_and(crate::scene::annotative::supports_annotation_context)
            } else {
                member
            }
        })
        .collect();
    if handles.is_empty() {
        app.command_line.push_info(
            if adding {
                crate::t!("OBJECTSCALE: the selected objects already have the current scale, or do not support annotation scales.")
            } else {
                crate::t!("OBJECTSCALE: the selected objects do not have the current scale.")
            }
            .as_ref(),
        );
        return Some(Task::none());
    }

    app.push_undo_snapshot(i, "OBJECTSCALE");
    let mut changed = Vec::new();
    for handle in handles {
        let ok = if adding {
            let created = crate::scene::annotative::create_annotation_context(
                &mut app.tabs[i].scene.session.document,
                handle,
                scale,
            );
            if created {
                crate::scene::annotative::set_entity_annotative(
                    &mut app.tabs[i].scene.session.document,
                    handle,
                    true,
                );
            }
            created
        } else {
            crate::scene::annotative::remove_annotation_context_for_scale(
                &mut app.tabs[i].scene.session.document,
                handle,
                scale,
            )
        };
        if ok {
            changed.push(handle);
        }
    }
    let changes: Vec<_> = changed
        .iter()
        .copied()
        .map(|handle| (handle, crate::scene::ChangeKind::Modified))
        .collect();
    app.tabs[i].scene.bump_entities(&changes);
    app.tabs[i].dirty = true;
    app.command_line.push_output(
        crate::tf!(
            "OBJECTSCALE: {} the scale on {} object(s) ({}).",
            if adding { "added" } else { "removed" },
            changed.len(),
            scale_label
        )
        .as_ref(),
    );
    Some(Task::none())
}

pub(super) fn start_annoupdate_any_case(
    app: &mut OpenCADStudio,
    _command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .session
        .document
        .entities()
        .filter(|entity| {
            crate::scene::annotative::is_annotative(&app.tabs[i].scene.session.document, entity)
        })
        .map(|entity| entity.common().handle)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        app.command_line
            .push_output(crate::t!("ANNOUPDATE: no annotative objects in this drawing.").as_ref());
        return Some(Task::none());
    }
    app.apply_annoupdate(i, handles);
    Some(Task::none())
}

/// One side of a typed scale ratio (`1:50`, `1:=2*25`): a factor.
fn scale_ratio_side(text: &str) -> Result<f64, crate::entities::entry::EntryError> {
    crate::entities::entry::parse_entry(text, crate::entities::entry::EntryKind::Scalar)
}

impl OpenCADStudio {
    /// Print the scale list with each ratio's factor and how many annotative
    /// objects depend on it, marking the current scale. Shared by the command
    /// form and `SCALELISTEDIT LIST`.
    fn print_scale_list(&mut self, i: usize) {
        let current = self.tabs[i]
            .scene
            .session
            .document
            .header
            .current_annotation_scale
            .clone();
        let rows = self.tabs[i].scene.scale_list();
        if rows.is_empty() {
            self.command_line
                .push_info(crate::t!("No annotation scales defined.").as_ref());
            return;
        }
        self.command_line
            .push_output(crate::tf!("Annotation scales ({}):", rows.len()).as_ref());
        for (name, _inverse, factor) in rows {
            let in_use = self.tabs[i].scene.scale_in_use_count(&name);
            let marker = if name.eq_ignore_ascii_case(&current) {
                "  (current)"
            } else {
                ""
            };
            self.command_line.push_output(&format!(
                "  {name}  factor={factor:.6}  in use: {in_use}{marker}"
            ));
        }
    }

    /// Re-solve the selected annotative objects for the current scale. Shared
    /// by the pick flow and `ANNOUPDATE ALL`; reports how many changed and
    /// how many were not annotative, as the reference application does.
    fn apply_annoupdate(&mut self, i: usize, handles: Vec<document::Handle>) {
        let scale = self.tabs[i].scene.creation_annotation_scale_handle();
        let paper_to_model = self.tabs[i].scene.creation_annotation_multiplier();
        let mut updated = 0usize;
        let mut skipped = 0usize;
        let mut changed = Vec::new();
        for handle in &handles {
            if crate::scene::annotative::update_entity_from_annotation_style(
                &mut self.tabs[i].scene.session.document,
                *handle,
                scale,
                paper_to_model,
            ) {
                updated += 1;
                changed.push((*handle, crate::scene::ChangeKind::Modified));
            } else {
                skipped += 1;
            }
        }
        if !changed.is_empty() {
            self.push_undo_snapshot(i, "ANNOUPDATE");
            self.tabs[i].scene.bump_entities(&changed);
            self.tabs[i].dirty = true;
        }
        if skipped > 0 {
            self.command_line.push_output(
                crate::tf!(
                    "ANNOUPDATE: updated {updated} object(s); {skipped} not annotative and left unchanged."
                )
                .as_ref(),
            );
        } else {
            self.command_line
                .push_output(crate::tf!("ANNOUPDATE: updated {updated} object(s).").as_ref());
        }
    }
}
