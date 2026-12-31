//! The geometric and dimensional constraint commands.

use super::*;
use crate::modules::parametric::DimConstraintAxis;
use crate::scene::parametric_constraints::ConstraintKind;

/// ── Persistent constraints ────────────────────────────────────
fn start_constraintbar(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::parametric::ConstraintBarOptionCommand;

    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() && cmd == "CONSTRAINTBAR" {
        use crate::modules::draw::select::SelectObjectsCommand;
        let command =
            SelectObjectsCommand::routed("CONSTRAINTBAR", "CONSTRAINTBAR_OPTIONS");
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else if handles.is_empty() {
        app.command_line.push_output("No objects selected.");
    } else {
        let command = ConstraintBarOptionCommand::new(handles);
        app.command_line.push_info(&command.prompt());
        app.command_line.set_step_options(command.options());
        app.tabs[i].active_cmd = Some(Box::new(command));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CONSTRAINTBAR"],
    start_constraintbar
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["CONSTRAINTBAR_OPTIONS"],
    start_constraintbar
));

fn start_gcshow(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else {
        let scope = app.tabs[i].current_parametric_scope();
        let dimensional = cmd.starts_with("DC");
        let visible = !matches!(cmd, "GCHIDE" | "DCHIDE");
        let count = app.tabs[i].scene.set_parametric_constraint_visibility(
            scope,
            Some(&handles),
            dimensional,
            visible,
        );
        app.command_line.push_output(
            format!("{} constraint indicator(s) updated.", count).as_str(),
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCSHOW", "GCHIDE", "DCSHOW", "DCHIDE"],
    start_gcshow
));

fn start_gcreset(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        app.command_line
            .push_error(crate::t!("No objects selected.").as_ref());
    } else {
        let scope = app.tabs[i].current_parametric_scope();
        let count = app.tabs[i].scene.set_parametric_constraint_visibility(
            scope,
            Some(&handles),
            false,
            true,
        );
        if count == 0 {
            app.command_line.push_output(
                crate::t!("No constraint indicators on the selection.").as_ref(),
            );
        } else {
            app.command_line.push_output(
                crate::tf!("{} constraint indicator(s) reset.", count).as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCRESET"],
    start_gcreset
));

fn start_constraintbar_reset(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        app.command_line.push_output("No objects selected.");
    } else {
        let scope = app.tabs[i].current_parametric_scope();
        let count = app.tabs[i].scene.set_parametric_constraint_visibility(
            scope,
            Some(&handles),
            false,
            true,
        );
        app.command_line
            .push_output(format!("{} constraint bar(s) reset.", count).as_str());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["CONSTRAINTBAR_RESET"],
    start_constraintbar_reset
));

fn start_gcshowall(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let scope = app.tabs[i].current_parametric_scope();
    let dimensional = cmd.starts_with("DC");
    let visible = matches!(cmd, "GCSHOWALL" | "DCSHOWALL");
    let count = app.tabs[i].scene.set_parametric_constraint_visibility(
        scope,
        None,
        dimensional,
        visible,
    );
    app.command_line
        .push_output(crate::tf!("{} constraint indicator(s) updated.", count).as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCSHOWALL", "GCHIDEALL", "DCSHOWALL", "DCHIDEALL"],
    start_gcshowall
));

fn start_delconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else {
        let scope = app.tabs[i].current_parametric_scope();
        let Some(before) = app.tabs[i].scene.parametric_constraint_set(scope).cloned()
        else {
            app.command_line.push_output("No constraints found.");
            return None;
        };
        let mut ids: Vec<_> = before
            .constraints
            .iter()
            .filter(|constraint| {
                constraint
                    .refs
                    .iter()
                    .any(|reference| handles.contains(&reference.entity))
            })
            .map(|constraint| constraint.id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        if ids.is_empty() {
            app.command_line.push_output("No constraints found.");
            return None;
        }
        let dimensions: Vec<document::Handle> = ids
            .iter()
            .filter_map(|id| before.dimensions.get(id).copied())
            .collect();
        let parameters: Vec<String> = ids
            .iter()
            .filter_map(|id| before.get(*id))
            .filter_map(|constraint| match &constraint.driving_param {
                Some(crate::scene::named_parameters::DrivingValue::Named(name)) => {
                    Some(name.clone())
                }
                _ => None,
            })
            .collect();
        let pending = app.begin_undo(
            i,
            "Delete constraints",
            handles.len(),
            dimensions.is_empty(),
        );
        app.tabs[i]
            .scene
            .record_undo_parametric_constraints_before(scope, before);
        let set = app.tabs[i].scene.parametric_constraint_set_mut(scope);
        for id in &ids {
            set.remove(*id);
        }
        app.purge_dimensional_extras(i, dimensions, parameters);
        app.tabs[i].scene.bump_constraints_epoch();
        let changes: Vec<_> = handles
            .iter()
            .copied()
            .map(|handle| (handle, crate::scene::ChangeKind::Modified))
            .collect();
        app.tabs[i].scene.bump_entities(&changes);
        app.tabs[i].dirty = true;
        app.refresh_properties();
        app.command_line
            .push_output(format!("{} constraint(s) deleted.", ids.len()).as_str());
        if let Some(pd) = pending {
            app.commit_undo_delta(i, pd);
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DELCONSTRAINT"],
    start_delconstraint
));

fn start_constraintsettings(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    app.auto_constrain.auto_constrain_saved = Some(app.prefs.auto_constrain.clone());
    app.auto_constrain.auto_constrain_selected_row = 0;
    app.auto_constrain.auto_constrain_distance_input =
        format!("{}", app.prefs.auto_constrain.distance_tolerance);
    app.auto_constrain.auto_constrain_angle_input =
        format!("{}", app.prefs.auto_constrain.angle_tolerance_deg);
    app.active_modal = Some(crate::app::ModalKind::AutoConstrainSettings);
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CONSTRAINTSETTINGS"],
    start_constraintsettings
));

fn start_autoconstrain(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::auto_constrain(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else {
        let scope = app.tabs[i].current_parametric_scope();
        let inferred = app.tabs[i].scene.inferred_parametric_constraints(
            scope,
            &handles,
            &app.prefs.auto_constrain,
        );
        if inferred.is_empty() {
            app.command_line.push_output(
                format!("0 constraint(s) applied to {} object(s).", handles.len())
                    .as_str(),
            );
            app.tabs[i].scene.session.deselect_all();
            app.refresh_selected_grips();
        } else {
            let before = app.tabs[i]
                .scene
                .parametric_constraint_set(scope)
                .cloned()
                .unwrap_or_else(|| {
                    crate::scene::parametric_constraints::ParametricConstraintSet::new(
                        scope,
                    )
                });
            let pending = app.begin_undo(i, "Auto constrain", handles.len(), true);
            app.tabs[i]
                .scene
                .record_undo_parametric_constraints_before(scope, before);
            let count = inferred.len();
            let mut per_kind: std::collections::BTreeMap<&'static str, usize> =
                std::collections::BTreeMap::new();
            for (kind, _) in &inferred {
                *per_kind.entry(kind.label()).or_default() += 1;
            }
            for (kind, refs) in inferred {
                let id = app.tabs[i]
                    .scene
                    .parametric_constraint_set_mut(scope)
                    .add(kind, refs, None);
                app.tabs[i].scene.note_parametric_constraint_applied(
                    scope,
                    id,
                    app.prefs.constraint_bar_display,
                );
            }
            let changes: Vec<_> = handles
                .iter()
                .copied()
                .map(|handle| (handle, crate::scene::ChangeKind::Modified))
                .collect();
            app.tabs[i].scene.bump_entities_after_constraint_added(
                &changes,
                &[],
                app.prefs.constraint_solve_mode,
                &[],
            );
            app.tabs[i].dirty = true;
            app.refresh_properties();
            app.command_line.push_output(
                format!(
                    "{} constraint(s) applied to {} object(s).",
                    count,
                    handles.len()
                )
                .as_str(),
            );
            let mut breakdown: Vec<(&str, usize)> = per_kind.into_iter().collect();
            breakdown.sort_by(|left, right| {
                right.1.cmp(&left.1).then_with(|| left.0.cmp(right.0))
            });
            for (name, n) in breakdown {
                app.command_line
                    .push_output(format!("{n} {name}").as_str());
            }
            app.report_pending_network_moves(i);
            if let Some(pd) = pending {
                app.commit_undo_delta(i, pd);
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["AUTOCONSTRAIN"],
    start_autoconstrain
));

fn start_gcsmooth(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::SmoothConstraintCommand;
    app.constraint_ui.geom_constraint_last = "Smooth";
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        let command = SmoothConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else if handles.len() != 2 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Smooth requires an open spline first and a target curve second.",
        );
        let command = SmoothConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        let first = app.tabs[i].scene.session.document.get_entity(handles[0]);
        let second = app.tabs[i].scene.session.document.get_entity(handles[1]);
        let refs = first.zip(second).and_then(|(first, second)| {
            SmoothConstraintCommand::preselected_refs(
                (first, handles[0]),
                (second, handles[1]),
            )
        });
        let Some(refs) = refs else {
            app.tabs[i].scene.session.deselect_all();
            app.command_line.push_error(
                "Smooth requires an open spline first and a line, arc, polyline segment or open spline second.",
            );
            let command = SmoothConstraintCommand::new();
            app.command_line.push_info(&command.prompt());
            app.tabs[i].active_cmd = Some(Box::new(command));
            return None;
        };
        use crate::command::CmdResult;
        return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddParametricConstraint {
            kind: ConstraintKind::Smooth,
            refs,
            driving_param: None,
            label: "Smooth constraint",
        })));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCSMOOTH"],
    start_gcsmooth
));

/// A pre-selection is not used: the reference always asks, and it
/// gathers associative dimensions only.
fn start_dcconvert(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::select::SelectObjectsCommand;
    app.tabs[i].scene.session.deselect_all();
    let sel = SelectObjectsCommand::associative_dimensions(
        cmd,
        "DCCONVERTAPPLY",
        "Select associative dimensions to convert:",
    );
    app.command_line.push_info(&sel.prompt());
    app.tabs[i].active_cmd = Some(Box::new(sel));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCCONVERT"],
    start_dcconvert
));

fn start_gchorizontal(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::command::{CmdResult, HorizontalConstraintSelection};
    use crate::modules::parametric::HorizontalConstraintCommand;

    // Vertical is Horizontal mirrored onto the working plane's Y
    // axis: same picks, same 2Points flow, same reference types.
    let vertical = cmd != "GCHORIZONTAL";
    let (kind, axis, label) = if vertical {
        (ConstraintKind::Vertical, "Vertical", "Vertical constraint")
    } else {
        (
            ConstraintKind::Horizontal,
            "Horizontal",
            "Horizontal constraint",
        )
    };
    app.constraint_ui.geom_constraint_last = axis;
    let new_command = || {
        if vertical {
            HorizontalConstraintCommand::vertical()
        } else {
            HorizontalConstraintCommand::new()
        }
    };
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        let command = new_command();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else if handles.len() != 1 {
        app.command_line
            .push_error(&format!("{axis}: select exactly one compatible object."));
    } else {
        let handle = handles[0];
        let reference =
            app.tabs[i]
                .scene
                .session.document
                .get_entity(handle)
                .and_then(|entity| {
                    HorizontalConstraintCommand::preselected_reference(entity, handle)
                });
        if let Some(reference) = reference {
            let plane = app.tabs[i].ucs_xform().working_plane();
            let direction = if vertical { plane.y } else { plane.x };
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddHorizontalConstraint {
                kind,
                selection: HorizontalConstraintSelection::Reference(reference),
                direction: document::types::Vector3::new(
                    direction.x,
                    direction.y,
                    direction.z,
                ),
                label,
            })));
        }
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(&format!(
            "Invalid selection for {axis}. Select a line segment, polyline segment, text, MText, major or minor axis of ellipse or elliptical arc."
        ));
        let command = new_command();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCHORIZONTAL", "VCONSTRAINT", "GCVERTICAL"],
    start_gchorizontal
));

fn start_fxconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CmdResult;
    use crate::modules::parametric::FixConstraintCommand;

    app.constraint_ui.geom_constraint_last = "Fix";

    // One preselected whole curve applies at once (ribbon
    // "select first, then click"); anything else goes through
    // the reference's own point-or-object prompt.
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if let [handle] = handles.as_slice() {
        let reference =
            app.tabs[i]
                .scene
                .session.document
                .get_entity(*handle)
                .and_then(|entity| {
                    FixConstraintCommand::preselected_reference(entity, *handle)
                });
        if let Some(reference) = reference {
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddParametricConstraint {
                kind: ConstraintKind::Fixed,
                refs: vec![reference],
                driving_param: None,
                label: "Fixed constraint",
            })));
        }
    }
    if !handles.is_empty() {
        app.tabs[i].scene.session.deselect_all();
    }
    let command = FixConstraintCommand::new();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FXCONSTRAINT", "GCFIX"],
    start_fxconstraint
));

fn start_cconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::CoincidentConstraintCommand;
    app.constraint_ui.geom_constraint_last = "Coincident";
    let new_cmd = CoincidentConstraintCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CCONSTRAINT", "GCCOINCIDENT"],
    start_cconstraint
));

fn start_geomconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::GeomConstraintCommand;
    let new_cmd = GeomConstraintCommand::new(app.constraint_ui.geom_constraint_last);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GEOMCONSTRAINT"],
    start_geomconstraint
));

fn start_dimconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::DimConstraintMenuCommand;
    app.command_line.push_output(&format!(
        "Current settings:  Constraint form = {}",
        app.constraint_form_name()
    ));
    let new_cmd = DimConstraintMenuCommand::new(app.constraint_ui.dim_constraint_last);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DIMCONSTRAINT"],
    start_dimconstraint
));

fn start_dcform(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::ConstraintFormCommand;
    let new_cmd = ConstraintFormCommand::new(app.constraint_ui.constraint_form_annotational);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCFORM"],
    start_dcform
));

fn start_dcradius(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::parametric::DimConstraintCommand;
    use crate::scene::parametric_constraints::next_radial_parameter_name;
    let diameter = cmd == "DCDIAMETER";
    // Run on its own either one leaves DIMCONSTRAINT's default
    // alone; the Dispatch arm sets it when DIMCONSTRAINT is what
    // asked for this command.
    // The reference asks for the circle itself, whatever is
    // selected, so a pick-first set is left alone.
    let name =
        next_radial_parameter_name(app.tabs[i].scene.named_parameters(), diameter);
    let command = DimConstraintCommand::new(
        if diameter {
            DimConstraintAxis::Diameter
        } else {
            DimConstraintAxis::Radius
        },
        name,
    )
    .with_text_format(
        app.tabs[i].scene.parametrics.constraint_name_format,
        app.constraint_ui.constraint_form_annotational,
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCRADIUS", "DCDIAMETER"],
    start_dcradius
));

fn start_dconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if handles.len() != 1 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Select exactly one line or circle, then run this constraint again.",
        );
    } else {
        use crate::modules::parametric::{DistanceConstraintCommand, DistanceMode};
        let (command_name, mode) = match cmd {
            "DCLINEAR" => ("DCLINEAR", DistanceMode::Linear),
            "DCHORIZONTAL" => ("DCHORIZONTAL", DistanceMode::X),
            "DCVERTICAL" => ("DCVERTICAL", DistanceMode::Y),
            "DCALIGNED" => ("DCALIGNED", DistanceMode::Aligned),
            _ => ("DCONSTRAINT", DistanceMode::Auto),
        };
        match DistanceConstraintCommand::with_mode(
            &app.tabs[i].scene,
            handles[0],
            command_name,
            mode,
        ) {
            Some(new_cmd) => {
                app.command_line.push_info(&new_cmd.prompt());
                app.tabs[i].active_cmd = Some(Box::new(new_cmd));
            }
            None => {
                app.tabs[i].scene.session.deselect_all();
                app.command_line.push_error(
                    "Select a line, circle or arc for a distance constraint.",
                );
            }
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCONSTRAINT"],
    start_dconstraint
));

fn start_aconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::parametric::DimConstraintCommand;
    use crate::scene::parametric_constraints::{
        angle_decimals, next_angular_parameter_name,
    };
    app.constraint_ui.dim_constraint_last = "ANgular";
    let name = next_angular_parameter_name(app.tabs[i].scene.named_parameters());
    let decimals = angle_decimals(&app.tabs[i].scene.session.document, None);
    // Both sides are picked inside the command.
    app.tabs[i].scene.session.deselect_all();
    let command = DimConstraintCommand::new(DimConstraintAxis::Angular, name)
        .with_angle_decimals(decimals)
        .with_text_format(
            app.tabs[i].scene.parametrics.constraint_name_format,
            app.constraint_ui.constraint_form_annotational,
        );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ACONSTRAINT", "DCANGULAR"],
    start_aconstraint
));

fn start_dcdisplay_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let visible = match cmd["DCDISPLAY ".len()..]
        .trim()
        .to_ascii_uppercase()
        .as_str()
    {
        "" | "S" | "SHOW" => true,
        "H" | "HIDE" => false,
        _ => {
            app.command_line
                .push_error(crate::t!("Usage: DCDISPLAY [Show|Hide]").as_ref());
            return Some(app.finish_dispatch(cmd));
        }
    };
    let handles = app.tabs[i].scene.selected_handles_in_order();
    let scope = app.tabs[i].current_parametric_scope();
    let count = app.tabs[i].scene.set_parametric_constraint_visibility(
        scope,
        Some(&handles),
        true,
        visible,
    );
    app.command_line
        .push_output(crate::tf!("{} constraint indicator(s) updated.", count).as_ref());
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DCDISPLAY ",
    start: start_dcdisplay_args,
});

/// DCFORM's answer: convert the selected dimensional constraints,
/// or, with nothing selected, set the form new ones will use.
fn start_dcform_set_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::parametric::DimConstraintMenuCommand;
    let annotational = cmd
        .trim_start_matches("DCFORM_SET ")
        .trim()
        .eq_ignore_ascii_case("Annotational");
    let dimensions = app.tabs[i]
        .scene
        .selected_dimensional_constraint_dimensions();
    if !dimensions.is_empty() {
        let form = app.constraint_form_name();
        let changing: Vec<_> = dimensions
            .iter()
            .copied()
            .filter(|handle| {
                app.tabs[i].scene.dimension_is_annotational(*handle) != annotational
            })
            .collect();
        if changing.is_empty() {
            app.constraint_ui.constraint_form_annotational = annotational;
            app.command_line.push_output(&format!(
                "The selected dimensional constraint already uses the {form} form."
            ));
            app.tabs[i].active_cmd = None;
            app.tabs[i].snap_result = None;
            return Some(app.finish_dispatch(cmd));
        }
        let layer = app.tabs[i].active_layer.clone();
        let pending = app.begin_undo(i, "Constraint form", changing.len(), false);
        let mut converted = 0;
        for handle in &changing {
            if app.tabs[i].scene.set_dimensional_constraint_form(
                *handle,
                annotational,
                &layer,
            ) {
                converted += 1;
            }
        }
        if converted > 0 {
            app.constraint_ui.constraint_form_annotational = annotational;
            app.tabs[i].scene.refresh_dynamic_dimension_texts();
            app.tabs[i].scene.refresh_dynamic_dimension_scales(true);
            app.tabs[i].scene.refresh_hidden_dynamic_dimensions();
            app.tabs[i].dirty = true;
            app.refresh_properties();
        }
        let failed = changing.len() - converted;
        if failed > 0 {
            app.command_line.push_error(&format!(
                "{failed} of {} dimensional constraints could not be changed; a locked layer or a read-only dimension blocks them.",
                changing.len()
            ));
        } else {
            app.command_line.push_output(&format!(
                "{converted} dimensional constraint{} converted to the {form} form.",
                if converted == 1 { "" } else { "s" }
            ));
        }
        app.tabs[i].active_cmd = None;
        app.tabs[i].snap_result = None;
        if let Some(pd) = pending {
            if converted > 0 {
                app.commit_undo_delta(i, pd);
            } else {
                // Nothing changed, so the recording must not
                // become an empty history step.
                let _ = app.tabs[i].scene.session.take_undo_recording();
            }
        }
        return Some(app.finish_dispatch(cmd));
    }
    if !app.tabs[i].scene.selected_handles_in_order().is_empty() {
        app.command_line.push_error(
            "No dimensional constraint is selected; select its dimension and run DCFORM again.",
        );
        app.tabs[i].active_cmd = None;
        app.tabs[i].snap_result = None;
        return Some(app.finish_dispatch(cmd));
    }
    app.constraint_ui.constraint_form_annotational = annotational;
    app.command_line.push_output(&format!(
        "Current settings:  Constraint form = {} (used by new dimensional constraints).",
        app.constraint_form_name()
    ));
    let new_cmd = DimConstraintMenuCommand::new(app.constraint_ui.dim_constraint_last);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DCFORM_SET ",
    start: start_dcform_set_args,
});

/// A dynamic dimension's value prompt (double-click).
fn start_dcvalue_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.trim_start_matches("DCVALUE ").trim();
    if let Some((name, input)) = rest.split_once(' ') {
        app.apply_parameter_input(i, name.trim(), input);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "DCVALUE ",
    start: start_dcvalue_args,
});

fn start_parameters_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let rest = cmd.trim_start_matches("-PARAMETERS ").trim();
    let (op, args) = rest.split_once(' ').unwrap_or((rest, ""));
    match op {
        "LIST" => {
            let rule = "-".repeat(74);
            let rows: Vec<String> = {
                let table = app.tabs[i].scene.named_parameters();
                table
                    .iter()
                    .map(|parameter| {
                        let value =
                            app.tabs[i].scene.parameter_value_text(&parameter.name);
                        format!(
                            "Parameter: {:<12} Expression: {:<21} Value: {value}",
                            parameter.name, parameter.source
                        )
                    })
                    .collect()
            };
            app.command_line.push_output(&rule);
            for row in rows {
                app.command_line.push_output(&row);
            }
            app.command_line.push_output(&rule);
        }
        "NEW" => {
            if let Some((name, expression)) = args.split_once(' ') {
                app.create_parameter(i, name.trim(), expression.trim());
            }
        }
        "EDIT" => {
            use crate::modules::parametric::ParametersCliCommand;
            let name = args.trim().to_string();
            let old = {
                let table = app.tabs[i].scene.named_parameters();
                table.get(&name).map(|parameter| {
                    let value = app.tabs[i].scene.parameter_value_text(&name);
                    format!("Old Expression = {}, Value = {value}", parameter.source)
                })
            };
            match old {
                Some(line) => {
                    app.command_line.push_output(&line);
                    let new_cmd = ParametersCliCommand::edit_expression(name);
                    app.command_line.push_info(&new_cmd.prompt());
                    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
                }
                None => app
                    .command_line
                    .push_error(&format!("Parameter {name} not found.")),
            }
        }
        "SET" => {
            if let Some((name, expression)) = args.split_once(' ') {
                app.apply_parameter_input(i, name.trim(), expression.trim());
            }
        }
        "RENAME" => {
            if let Some((old, new)) = args.split_once(' ') {
                if let Err(error) = app.rename_parameter(i, old.trim(), new.trim()) {
                    app.command_line.push_error(&error);
                }
            }
        }
        "DELETE" => app.delete_parameter(i, args.trim()),
        _ => {}
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "-PARAMETERS ",
    start: start_parameters_args,
});

fn start_dcdisplay(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::command::ValuePromptCommand;
    use crate::modules::draw::select::SelectObjectsCommand;
    if app.tabs[i].scene.selected_handles_in_order().is_empty() {
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else {
        let c = ValuePromptCommand::new(
            "DCDISPLAY",
            "DCDISPLAY  Enter an option [Show/Hide] <Show>:",
        );
        app.command_line.push_info(&c.prompt());
        app.tabs[i].active_cmd = Some(Box::new(c));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DCDISPLAY"],
    start_dcdisplay
));

/// A dimension that becomes a constraint: its handle, the constraint's kind
/// and references, and the name, expression and value of the parameter that
/// drives it.
type DimensionConversion = (
    document::Handle,
    ConstraintKind,
    Vec<crate::scene::parametric_constraints::ParametricRef>,
    String,
    String,
    f64,
);

/// The constraint the associative dimension `handle` stands for, its new
/// parameter added to `table`; `None` for one that cannot be converted.
fn constraint_of_dimension(
    scene: &crate::scene::Scene,
    handle: document::Handle,
    table: &mut crate::scene::named_parameters::ParameterTable,
) -> Option<DimensionConversion> {
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::{
        next_angular_parameter_name, next_dimensional_parameter_name, next_radial_parameter_name,
    };

    if scene.is_layer_locked(handle) {
        return None;
    }
    // A dimension already driving a constraint is not converted
    // a second time.
    if crate::scene::parametric_constraints::dynamic_dimension_constraint(
        &scene.session.parametric_constraints,
        handle,
    )
    .is_some()
    {
        return None;
    }
    let (kind, refs, value) = crate::scene::dimension_assoc::constraint_from_associative_dimension(
        &scene.session.document,
        handle,
    )?;
    let DrivingValue::Literal(measured) = value else {
        return None;
    };
    if scene
        .validate_parametric_constraint(
            kind,
            &refs,
            Some(&DrivingValue::Literal(measured)),
        )
        .is_err()
    {
        return None;
    }
    // The parameter is named after the constraint it drives,
    // as a constraint made by hand would be.
    let name = match kind {
        ConstraintKind::Radius => next_radial_parameter_name(table, false),
        ConstraintKind::Diameter => next_radial_parameter_name(table, true),
        ConstraintKind::Angle | ConstraintKind::Angle3Point => {
            next_angular_parameter_name(table)
        }
        _ => next_dimensional_parameter_name(table),
    };
    let expression =
        crate::scene::parametric_constraints::measured_expression(measured);
    if table.set(&name, &expression).is_err() {
        return None;
    }
    Some((handle, kind, refs, name, expression, measured))
}

/// The gathered dimensions become dimensional constraints: each one
/// keeps its dimension, which turns into the constraint's dynamic
/// (or annotational) dimension driven by a new parameter.
fn start_dcconvertapply(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::scene::named_parameters::DrivingValue;
    use crate::scene::parametric_constraints::dynamic_dimension_text;

    let scope = app.tabs[i].current_parametric_scope();
    let handles = app.tabs[i].scene.selected_handles_in_order();
    let annotational = app.constraint_ui.constraint_form_annotational;
    let mut table = app.tabs[i].scene.named_parameters().clone();
    let mut conversions = Vec::new();
    let mut refused = 0usize;
    for handle in handles {
        match constraint_of_dimension(&app.tabs[i].scene, handle, &mut table) {
            Some(conversion) => conversions.push(conversion),
            None => refused += 1,
        }
    }
    if conversions.is_empty() {
        app.command_line
            .push_output(crate::t!("0 associative dimensions converted").as_ref());
        app.command_line.push_output(
            crate::tf!("{refused} associative dimension(s) could not be converted")
                .as_ref(),
        );
        app.tabs[i].scene.session.deselect_all();
        app.refresh_properties();
        return Some(app.finish_dispatch(command_text));
    }
    let constraints_before = app.tabs[i]
        .scene
        .parametric_constraint_set(scope)
        .cloned()
        .unwrap_or_else(|| {
            crate::scene::parametric_constraints::ParametricConstraintSet::new(scope)
        });
    let mut touched: Vec<_> = conversions
        .iter()
        .flat_map(|(_, _, refs, _, _, _)| refs.iter().map(|r| r.entity))
        .collect();
    touched.sort_unstable();
    touched.dedup();
    // The constraints layer is made before the recording opens: a
    // new layer inside it would cost the delta its entity undo.
    if !annotational {
        app.tabs[i].scene.ensure_dynamic_dimension_layer();
    }
    let pending = app.begin_undo(
        i,
        "Convert dimensions to constraints",
        touched.len() + conversions.len(),
        false,
    );
    app.tabs[i]
        .scene
        .record_undo_parametric_constraints_before(scope, constraints_before);
    app.tabs[i].scene.session.record_undo_named_parameters_before();
    app.tabs[i].scene.session.named_parameters = table;
    let format = app.tabs[i].scene.parametrics.constraint_name_format;
    let converted = conversions.len();
    for (handle, kind, refs, name, expression, measured) in conversions {
        let angular =
            matches!(kind, ConstraintKind::Angle | ConstraintKind::Angle3Point);
        let decimals = angular.then(|| {
            crate::scene::parametric_constraints::angle_decimals(
                &app.tabs[i].scene.session.document,
                None,
            )
        });
        let text = dynamic_dimension_text(
            &name,
            measured,
            format,
            false,
            Some(&expression),
            annotational,
            decimals,
        );
        if let Some(document::EntityType::Dimension(mut dimension)) =
            app.tabs[i].scene.session.document.get_entity(handle).cloned()
        {
            let before = app.tabs[i].scene.session.document.get_entity_arc(handle);
            app.tabs[i].scene.record_undo_before(handle, before);
            crate::entities::dimension::set_dimension_text_override(
                dimension.base_mut(),
                Some(text),
            );
            // The dynamic form lives on the reference's hidden
            // constraints layer in the constraint grey; the
            // annotational form stays where the dimension is.
            if !annotational {
                dimension.base_mut().common.layer =
                    crate::scene::parametric_constraints::DYNAMIC_DIMENSION_LAYER
                        .to_string();
                dimension.base_mut().common.color = document::types::Color::Rgb {
                    r: 103,
                    g: 109,
                    b: 118,
                };
            }
            app.tabs[i]
                .scene
                .update_entity(document::EntityType::Dimension(dimension));
        }
        let set = app.tabs[i].scene.parametric_constraint_set_mut(scope);
        let id = set.add(kind, refs, Some(DrivingValue::Named(name)));
        set.dimensions.insert(id, handle);
        app.tabs[i].scene.note_parametric_constraint_applied(
            scope,
            id,
            app.prefs.constraint_bar_display,
        );
    }
    let changes: Vec<_> = touched
        .into_iter()
        .map(|handle| (handle, crate::scene::ChangeKind::Modified))
        .collect();
    app.tabs[i]
        .scene
        .bump_entities_after_constraint_added(&changes, &[], false, &[]);
    app.tabs[i].scene.refresh_hidden_dynamic_dimensions();
    app.tabs[i].scene.refresh_dynamic_dimension_scales(true);
    app.tabs[i].scene.session.deselect_all();
    app.tabs[i].dirty = true;
    app.refresh_properties();
    app.command_line.push_output(
        crate::tf!("{converted} associative dimensions converted").as_ref(),
    );
    app.command_line.push_output(
        crate::tf!("{refused} associative dimension(s) could not be converted")
            .as_ref(),
    );
    app.report_pending_network_moves(i);
    if let Some(pd) = pending {
        app.commit_undo_delta(i, pd);
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["DCCONVERTAPPLY"],
    start_dcconvertapply
));

fn start_qconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CmdResult;
    use crate::modules::parametric::PerpendicularConstraintCommand;

    app.constraint_ui.geom_constraint_last = "Perpendicular";
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        let command = PerpendicularConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else if handles.len() != 2 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line
            .push_error("Select exactly two perpendicular-compatible objects.");
    } else {
        let picks = handles
            .iter()
            .filter_map(|handle| {
                let entity = app.tabs[i].scene.session.document.get_entity(*handle)?;
                PerpendicularConstraintCommand::preselected_reference(entity, *handle)
            })
            .collect::<Vec<_>>();
        if picks.len() == 2 && picks[0].reference != picks[1].reference {
            return Some(app.apply_cmd_result(
                CmdResult::Edit(DocumentEdit::AddPerpendicularConstraint {
                    first: picks[0].reference,
                    second: picks[1].reference,
                    first_fixed: picks[0].fixed_reference,
                    second_start: picks[1].start_reference,
                    label: "Perpendicular constraint",
                }),
            ));
        }
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Invalid selection for Perpendicular. Select a line segment, polyline segment, text, MText, major or minor axis of ellipse or elliptical arc.",
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["QCONSTRAINT", "GCPERPENDICULAR"],
    start_qconstraint
));

fn start_tconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CmdResult;
    use crate::modules::parametric::TangentConstraintCommand;

    app.constraint_ui.geom_constraint_last = "Tangent";
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        let command = TangentConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else if handles.len() != 2 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line
            .push_error("Select exactly two tangent-compatible objects.");
    } else {
        let refs = handles
            .iter()
            .filter_map(|handle| {
                let entity = app.tabs[i].scene.session.document.get_entity(*handle)?;
                TangentConstraintCommand::preselected_reference(entity, *handle)
            })
            .collect::<Vec<_>>();
        if refs.len() == 2 && refs[0] != refs[1] {
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddTangentConstraint {
                first: refs[0],
                second: refs[1],
                label: "Tangent constraint",
            })));
        }
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Invalid selection for Tangent. Select a line, polyline segment, circle, arc or ellipse.",
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TCONSTRAINT", "GCTANGENT"],
    start_tconstraint
));

fn start_econstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CmdResult;
    use crate::modules::parametric::EqualConstraintCommand;
    app.constraint_ui.geom_constraint_last = "Equal";
    // A live selection is the set the constraint is about: the
    // umbrella dispatches the type while the picks are still in
    // place, and the reference consumes a pickfirst selection
    // there too. The first object is the datum, as it is for a
    // first-then-second pick; with nothing selected the command
    // picks its own two objects.
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.len() >= 2 {
        let refs = handles
            .iter()
            .filter_map(|handle| {
                let entity = app.tabs[i].scene.session.document.get_entity(*handle)?;
                EqualConstraintCommand::preselected_reference(entity, *handle)
            })
            .collect::<Vec<_>>();
        if refs.len() == handles.len() {
            if let Some((first, others)) = refs.split_first() {
                return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddEqualConstraint {
                    first: *first,
                    others: others.to_vec(),
                    multiple: false,
                    label: "Equal constraint",
                })));
            }
        }
        app.command_line
            .push_error(EqualConstraintCommand::INVALID_OBJECT);
    }
    app.tabs[i].scene.session.deselect_all();
    let command = EqualConstraintCommand::new();
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ECONSTRAINT", "GCEQUAL"],
    start_econstraint
));

fn start_gcconcentric(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::CmdResult;
    use crate::modules::parametric::ConcentricConstraintCommand;

    app.constraint_ui.geom_constraint_last = "Concentric";
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        let command = ConcentricConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        let refs = handles
            .iter()
            .filter_map(|handle| {
                let entity = app.tabs[i].scene.session.document.get_entity(*handle)?;
                ConcentricConstraintCommand::preselected_reference(entity, *handle)
            })
            .collect::<Vec<_>>();
        if handles.len() == 2 && refs.len() == 2 && refs[0] != refs[1] {
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddConcentricConstraint {
                first: refs[0],
                second: refs[1],
                label: "Concentric constraint",
            })));
        }
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Invalid selection for Concentric. Select a circle, arc, ellipse or polyline arc segment.",
        );
        let command = refs
            .first()
            // Unlike the perpendicular and tangent refusals, this
            // one keeps a pick that did convert: the command asks
            // for the partner of a circle it already holds.
            .copied()
            .map(ConcentricConstraintCommand::with_first)
            .unwrap_or_else(ConcentricConstraintCommand::new);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GCCONCENTRIC"],
    start_gcconcentric
));

fn start_syconstraint(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    app.constraint_ui.geom_constraint_last = "Symmetric";
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::parametric::SymmetricConstraintCommand;
        let command = SymmetricConstraintCommand::new();
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    } else {
        use crate::command::{CmdResult, SymmetricConstraintSelection};
        use crate::modules::parametric::SymmetricConstraintCommand;

        let refs = (handles.len() == 3)
            .then(|| {
                let first = app.tabs[i].scene.session.document.get_entity(handles[0])?;
                let second = app.tabs[i].scene.session.document.get_entity(handles[1])?;
                let axis = app.tabs[i].scene.session.document.get_entity(handles[2])?;
                SymmetricConstraintCommand::preselected_refs(
                    (first, handles[0]),
                    (second, handles[1]),
                    (axis, handles[2]),
                )
            })
            .flatten();
        if let Some([first, second, axis]) = refs {
            return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddSymmetricConstraint {
                selection: SymmetricConstraintSelection::Objects(first, second),
                axis,
                label: "Symmetric constraint",
            })));
        }
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Symmetric: select two compatible objects followed by a line axis.",
        );
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SYCONSTRAINT", "GCSYMMETRIC"],
    start_syconstraint
));

/// A constraint of `kind` that puts a point on one selected entity; `cmd` is
/// the command's name.
fn start_point_on_entity(
    app: &mut OpenCADStudio,
    cmd: &'static str,
    i: usize,
    kind: ConstraintKind,
    label: &'static str,
) -> Option<Task<Message>> {
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if handles.len() != 1 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Select exactly one entity (the circle or line the point should attach to), then run this constraint again.",
        );
    } else {
        use crate::modules::parametric::PointOnEntityConstraintCommand;
        let new_cmd =
            PointOnEntityConstraintCommand::new(cmd, kind, handles[0], label);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(cmd))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["CPCONSTRAINT"], |app, _, i| {
    let label = "Center point constraint";
    start_point_on_entity(app, "CPCONSTRAINT", i, ConstraintKind::CenterPoint, label)
}));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["MPCONSTRAINT"], |app, _, i| {
    start_point_on_entity(app, "MPCONSTRAINT", i, ConstraintKind::Midpoint, "Midpoint constraint")
}));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["OCCONSTRAINT"], |app, _, i| {
    let label = "Point on curve constraint";
    start_point_on_entity(app, "OCCONSTRAINT", i, ConstraintKind::PointOnCurve, label)
}));

/// A dimensional constraint along `axis`, named `last` when DIMCONSTRAINT
/// offers it again.
fn start_dim_constraint(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
    axis: DimConstraintAxis,
    last: &'static str,
) -> Option<Task<Message>> {
    use crate::modules::parametric::DimConstraintCommand;
    use crate::scene::parametric_constraints::next_dimensional_parameter_name;
    app.constraint_ui.dim_constraint_last = last;
    let name = next_dimensional_parameter_name(app.tabs[i].scene.named_parameters());
    // Both constraint points are picked inside the command.
    app.tabs[i].scene.session.deselect_all();
    let command = DimConstraintCommand::new(axis, name).with_text_format(
        app.tabs[i].scene.parametrics.constraint_name_format,
        app.constraint_ui.constraint_form_annotational,
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["DCLINEAR"], |app, cmd, i| {
    start_dim_constraint(app, cmd, i, DimConstraintAxis::Linear, "Linear")
}));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["DCHORIZONTAL"], |app, cmd, i| {
    start_dim_constraint(app, cmd, i, DimConstraintAxis::Horizontal, "Horizontal")
}));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["DCVERTICAL"], |app, cmd, i| {
    start_dim_constraint(app, cmd, i, DimConstraintAxis::Vertical, "Vertical")
}));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["DCALIGNED"], |app, cmd, i| {
    start_dim_constraint(app, cmd, i, DimConstraintAxis::Aligned, "Aligned")
}));

/// A constraint of `kind` between two selected entities.
fn start_two_entity_constraint(
    app: &mut OpenCADStudio,
    cmd: &str,
    i: usize,
    kind: ConstraintKind,
    label: &'static str,
) -> Option<Task<Message>> {
    let handles = app.tabs[i].scene.selected_handles_in_order();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let sel = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&sel.prompt());
        app.tabs[i].active_cmd = Some(Box::new(sel));
    } else if handles.len() != 2 {
        app.tabs[i].scene.session.deselect_all();
        app.command_line.push_error(
            "Select exactly two entities (first = reference, second = the one that moves), then run this constraint again.",
        );
    } else {
        use crate::command::CmdResult;
        use crate::scene::parametric_constraints::ParametricRef;
        return Some(app.apply_cmd_result(CmdResult::Edit(DocumentEdit::AddParametricConstraint {
            kind,
            refs: vec![
                ParametricRef::whole(handles[0]),
                ParametricRef::whole(handles[1]),
            ],
            driving_param: None,
            label,
        })));
    }
    Some(app.finish_dispatch(cmd))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["PCONSTRAINT", "GCPARALLEL"],
    |app, cmd, i| {
        app.constraint_ui.geom_constraint_last = "Parallel";
        start_two_entity_constraint(app, cmd, i, ConstraintKind::Parallel, "Parallel constraint")
    }
));
inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["LCONSTRAINT", "GCCOLLINEAR"],
    |app, cmd, i| {
        app.constraint_ui.geom_constraint_last = "Collinear";
        start_two_entity_constraint(app, cmd, i, ConstraintKind::Colinear, "Colinear constraint")
    }
));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["NRCONSTRAINT"], |app, cmd, i| {
    start_two_entity_constraint(app, cmd, i, ConstraintKind::Normal, "Normal constraint")
}));

#[cfg(test)]
mod degenerate_constraint_tests {
    use crate::app::OpenCADStudio;

    /// Retaining a zero-length line's size used to hand the solver a NaN
    /// Jacobian, and its SVD fallback never returned.
    #[test]
    fn equal_constraint_with_a_zero_length_line_returns() {
        let mut app = OpenCADStudio::new_for_test();
        app.automation_op(r#"{"op":"new"}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 0,0 "}"#);
        app.automation_op(r#"{"op":"run","cmd":"LINE 5,5 20,7 "}"#);
        app.automation_op(r#"{"op":"select","type":"Line"}"#);
        app.automation_op(r#"{"op":"run","cmd":"ECONSTRAINT"}"#);
        let lines = app.automation_op(r#"{"op":"query","type":"Line","detail":"geometry"}"#);
        assert_eq!(lines["ok"], true, "{lines}");
    }
}
