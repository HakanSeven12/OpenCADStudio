use super::*;
use crate::ui::messages::ImageMsg;
use crate::command::result::DocumentEdit;
use crate::modules::draw::inquiry::measuregeom::MeasureGeomCommand;
use crate::ui::messages::SelectionEditMsg;

mod attedit;
mod constraints;
mod hatch;

// The system variables answered here, for HELP, the `VAR` badge and
// `SETVAR ?` (`modules::registry::VariableNames`).
inventory::submit!(crate::modules::registry::VariableNames(|| vec!["ATTDISP"]));

/// The names that attach a picture.
const IMAGE_ATTACH: &[&str] = &["IMAGE", "IMAGEATTACH", "IM"];

/// `IMAGE` / `IMAGEATTACH` / `-IMAGEATTACH` / `IM` [path]
/// A bare command opens the file picker. A path on the command line is
/// attached the way a dropped picture is, so a script can place a raster
/// reference without a dialog; the insertion point prompt then follows as
/// usual.
fn start_image_attach(app: &mut OpenCADStudio, cmd: &str, _i: usize) -> Option<Task<Message>> {
    let rest = words_after_verb(cmd);
    if rest.is_empty() {
        return Some(Task::done(Message::Image(ImageMsg::Pick)));
    }
    let path = std::path::PathBuf::from(rest.trim_matches('"'));
    Some(app.read_image_for_attach(path))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(IMAGE_ATTACH, start_image_attach));

// With a path after the name, or a `-` before it.
inventory::submit!(crate::app::commands::AppCommandMatch {
    matches: |cmd| {
        let verb = cmd.split_whitespace().next().unwrap_or_default();
        let name = verb.trim_start_matches('-');
        IMAGE_ATTACH.iter().any(|known| known.eq_ignore_ascii_case(name))
    },
    start: start_image_attach,
});

impl OpenCADStudio {
    /// CENTERRESET / CENTERDISASSOCIATE with no centre object preselected:
    /// ask for them.
    fn start_center_object_select(&mut self, cmd: &str, i: usize) {
        use crate::modules::draw::select::SelectObjectsCommand;
        let (prompt, apply) = if cmd == "CENTERRESET" {
            (
                crate::tr!("center-cmd", "reset-select"),
                "_CENTERRESET_APPLY",
            )
        } else {
            (
                crate::tr!("center-cmd", "disassociate-select"),
                "_CENTERDISASSOCIATE_APPLY",
            )
        };
        let prompt: &'static str = Box::leak(prompt.into_boxed_str());
        let select = SelectObjectsCommand::filtered(
            cmd,
            apply,
            prompt,
            crate::scene::centerline::is_center_carrier,
        );
        self.command_line.push_info(&select.prompt());
        self.tabs[i].active_cmd = Some(Box::new(select));
    }

    fn has_selected_center_object(&self, i: usize) -> bool {
        self.tabs[i]
            .scene
            .selected_handles_in_order()
            .iter()
            .any(|handle| self.tabs[i].scene.is_center_object(*handle))
    }
}

#[cfg(test)]
mod region_tests {
    use crate::app::OpenCADStudio;

    #[test]
    fn region_respects_delobj_and_preserves_unconverted_sources() {
        for delete_sources in [false, true] {
            let mut app = OpenCADStudio::new_for_test();
            app.automation_op(r#"{"op":"new"}"#);
            app.automation_op(r#"{"op":"run","cmd":"CIRCLE 5,5 3"}"#);
            app.automation_op(r#"{"op":"run","cmd":"LINE 0,0 10,10"}"#);
            let i = app.active_tab;
            let sources: Vec<_> = app.tabs[i]
                .scene
                .session.document
                .entities()
                .map(|entity| {
                    (
                        entity.common().handle,
                        matches!(entity, document::EntityType::Circle(_)),
                    )
                })
                .collect();
            assert_eq!(sources.len(), 2);
            let handles: Vec<_> = sources.iter().map(|(handle, _)| *handle).collect();
            app.tabs[i].scene.select_entities(&handles);
            app.prefs.delete_objects = i16::from(delete_sources);

            let _ = app.dispatch_command("REGION");

            for (handle, is_circle) in &sources {
                assert_eq!(
                    app.tabs[i].scene.session.document.get_entity(*handle).is_some(),
                    !delete_sources || !is_circle,
                );
            }
            let region_count = app.tabs[i]
                .scene
                .session.document
                .entities()
                .filter(|entity| matches!(entity, document::EntityType::Region(_)))
                .count();
            assert_eq!(region_count, 1);

            app.automation_op(r#"{"op":"undo"}"#);
            for (handle, _) in &sources {
                assert!(app.tabs[i].scene.session.document.get_entity(*handle).is_some());
            }
            assert_eq!(app.tabs[i].scene.session.document.entities().count(), 2);
        }
    }
}

impl OpenCADStudio {
    /// Customize User Interface, opened (or brought forward) on its
    /// Keyboard Shortcuts: where Options and the old Keyboard Shortcuts
    /// window lead now.
    pub(in crate::app) fn open_cui_keys_page(&mut self) {
        self.open_cui();
        self.show_cui_keys();
    }

    /// Customize User Interface on its Command Aliases (ALIASEDIT).
    pub(in crate::app) fn open_cui_aliases_page(&mut self) {
        self.open_cui();
        self.show_cui_aliases();
    }

    /// Customize User Interface, opened or brought forward as it is.
    pub(in crate::app) fn open_cui(&mut self) {
        if self.cui_editor.is_none() {
            let _ = self.open_customize(None);
        }
    }

    /// The Command Aliases of Customize User Interface: the first visit
    /// loads the aliases in use into the editor's rows; later visits keep
    /// the rows as they were left.
    pub(in crate::app) fn show_cui_aliases(&mut self) {
        let Some(state) = self.cui_editor.as_mut() else {
            return;
        };
        state.node = crate::ui::window::cui_editor::Node::Aliases;
        state.command_pick = None;
        if std::mem::replace(&mut state.aliases_loaded, true) {
            return;
        }
        let mut rows: Vec<(String, String)> = self
            .command_aliases
            .iter()
            .map(|(alias, command)| (alias.clone(), command.clone()))
            .collect();
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        self.alias_editor = crate::ui::window::alias_editor::AliasEditor {
            alias_editor_rows: rows,
            ..Default::default()
        };
        self.cui_aliases_read();
    }

    /// The Keyboard Shortcuts of Customize User Interface: the first visit
    /// loads the saved keys into the editor's rows; later visits keep the
    /// rows as they were left.
    pub(in crate::app) fn show_cui_keys(&mut self) {
        let Some(state) = self.cui_editor.as_mut() else {
            return;
        };
        state.node = crate::ui::window::cui_editor::Node::Keyboard;
        state.command_pick = None;
        if std::mem::replace(&mut state.keys_loaded, true) {
            return;
        }
        let editor = &mut self.shortcut_editor;
        let keys = editor.shortcut_bindings.clone();
        editor.show_rows(&keys);
        editor.shortcut_filter.clear();
        self.cui_keys_read();
    }

    /// Read the rows of the keys and aliases pages again, where they were
    /// read before: what is in effect changed under them. The search and
    /// the sorting stay.
    pub(in crate::app) fn reload_cui_keys_and_aliases(&mut self) {
        let Some(state) = self.cui_editor.as_mut() else {
            return;
        };
        let (node, picked) = (state.node, state.command_pick.clone());
        let keys = std::mem::take(&mut state.keys_loaded);
        let aliases = std::mem::take(&mut state.aliases_loaded);
        if keys {
            let editor = &mut self.shortcut_editor;
            let filter = std::mem::take(&mut editor.shortcut_filter);
            // The row picked stays picked, by its key.
            let picked = editor.shortcut_selected;
            let picked = picked.and_then(|at| editor.shortcut_editor_rows.get(at).cloned());
            self.show_cui_keys();
            let editor = &mut self.shortcut_editor;
            editor.shortcut_filter = filter;
            let mut rows = editor.shortcut_editor_rows.iter();
            editor.shortcut_selected =
                picked.and_then(|(key, _)| rows.position(|(its, _)| !key.is_empty() && *its == key));
        }
        if aliases {
            let filter = std::mem::take(&mut self.alias_editor.alias_filter);
            let sort = self.alias_editor.alias_sort;
            self.show_cui_aliases();
            self.alias_editor.alias_filter = filter;
            self.alias_editor.alias_sort = sort;
            self.alias_editor.sort_rows();
        }
        if let Some(state) = self.cui_editor.as_mut() {
            state.node = node;
            state.command_pick = picked;
        }
    }
}

inventory::submit!(crate::command::CommandStart::new(&["EDCONSTRAINT"], || {
    Box::new(crate::modules::parametric::EqualDistanceConstraintCommand::new())
}));

inventory::submit!(crate::command::CommandStart::new(
    &["IMPRINT"],
    || Box::new(crate::modules::model::solidedit_cmd::SolidEditCommand::imprint())
));

impl OpenCADStudio {
    /// ERASE / Delete of `handles` as one undo step. A polyline picked by
    /// segment or vertex (Ctrl+click) loses only those; the rest stays, open
    /// at an erased segment (#3552). A mesh loses its picked faces.
    pub(in crate::app) fn erase_selected_handles(
        &mut self,
        i: usize,
        handles: &[document::Handle],
    ) {
        // Faces picked on a solid (Ctrl+click) are deleted from it; the solid
        // stays.
        let mut handles = handles.to_vec();
        self.picked_face_edits(i, &mut handles, None, |picks, handle| {
            Some(crate::command::SolidEditRequest {
                handle,
                picks,
                action: crate::command::SolidEditAction::DeleteFaces,
            })
        });
        // A grading shown for a grading record kept as it is stays: said.
        let document = &self.tabs[i].scene.session.document;
        let before = handles.len();
        handles.retain(|h| !crate::scene::grading::kept_as_record(document, *h));
        if handles.len() < before {
            self.command_line.push_error(&crate::t!(crate::scene::grading::KEPT_REFUSAL));
        }
        if handles.is_empty() {
            return;
        }
        let handles = &handles[..];
        let remains: Vec<document::EntityType> = handles
            .iter()
            .filter_map(|h| {
                let scene = &self.tabs[i].scene;
                scene.polyline_without_picked_segments(*h).or_else(|| scene.mesh_without_picked_parts(*h))
            })
            .flatten()
            .collect();
        // Erase is delta-safe unless a target is in a group (group cleanup
        // rewrites document.objects).
        let delta_safe = self.delta_erase_safe(i, handles);
        let pending = self.begin_undo(i, "ERASE", handles.len(), delta_safe);
        // Stash the erased entities so OOPS can restore them.
        self.copied.oops_cache = handles
            .iter()
            .filter_map(|h| self.tabs[i].scene.session.document.get_entity_arc(*h))
            .collect();
        self.tabs[i].scene.erase_entities(handles);
        for piece in remains {
            self.tabs[i].scene.add_entity_clone(piece);
        }
        self.tabs[i].dirty = true;
        self.refresh_properties();
        if let Some(pd) = pending {
            self.commit_undo_delta(i, pd);
        }
    }
}

/// ── Draw commands ──────────────────────────────────────────────
fn start_mline(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::mline::MlineCommand;
    let header = &app.tabs[i].scene.session.document.header;
    let style_name = header.multiline_style.clone();
    let scale = header.multiline_scale;
    let justification = header.multiline_justification;
    let styles = app.tabs[i]
        .scene
        .session.document
        .objects
        .iter()
        .filter_map(|(handle, object)| match object {
            document::objects::ObjectType::MLineStyle(style) => {
                Some((*handle, style.clone()))
            }
            _ => None,
        })
        .collect();
    let cmd_obj = MlineCommand::with_styles(styles, style_name, scale, justification);
    app.command_line.push_info(&cmd_obj.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd_obj));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MLINE"],
    start_mline
));

fn start_revcloud(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::draw::revcloud::RevCloudCommand;
    // REVCLOUDAPPROXARCLEN, or (while it is 0) a twentieth of the
    // view's diagonal.
    let stored = crate::io::drawing_variable(
        &app.tabs[i].scene.session.document,
        crate::entities::revcloud::ARC_LENGTH_VARIABLE,
    )
    .and_then(|value| value.trim().parse::<f64>().ok())
    .filter(|value| value.is_finite() && *value > 0.0);
    let view_height = app.tabs[i].scene.view_state.camera.borrow().ortho_size() as f64 * 2.0;
    let arc_length = stored.unwrap_or_else(|| {
        crate::entities::revcloud::view_arc_length(
            view_height,
            app.tabs[i].scene.view_aspect(),
        )
        .max(1.0e-6)
    });
    let mut command = RevCloudCommand::new(arc_length, stored.is_some());
    let mut prompt = command.prompt();
    // The ribbon's Rectangular / Polygonal / Freehand choose the
    // type first, as `_R` / `_P` / `_F` after the command.
    if let Some(mode) = cmd.strip_prefix("REVCLOUD_") {
        app.command_line.push_info(&prompt);
        command.on_text_input(&mode[..1]);
        prompt = command.prompt();
    }
    app.command_line.push_info(&prompt);
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &[
        "REVCLOUD",
        "REVCLOUD_RECTANGULAR",
        "REVCLOUD_POLYGONAL",
        "REVCLOUD_FREEHAND"
    ],
    start_revcloud
));

fn start_circle_ttr(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::circle::CircleTTRCommand;
    let new_cmd = CircleTTRCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.point_input.pre_cmd_tangent = Some(app.snapper.is_on(crate::snap::SnapType::Tangent));
    app.snapper.enabled.insert(crate::snap::SnapType::Tangent);
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CIRCLE_TTR"],
    start_circle_ttr
));

fn start_circle_ttt(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::circle::CircleTTTCommand;
    let new_cmd = CircleTTTCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.point_input.pre_cmd_tangent = Some(app.snapper.is_on(crate::snap::SnapType::Tangent));
    app.snapper.enabled.insert(crate::snap::SnapType::Tangent);
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CIRCLE_TTT"],
    start_circle_ttt
));

fn start_rect(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::shapes::RectCommand;
    let new_cmd = RectCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    if app.drafting_settings.ortho_mode {
        app.drafting_settings.rect_suppressed_ortho = true;
        app.drafting_settings.ortho_mode = false;
    }
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RECT", "RECTANG"],
    start_rect
));

fn start_rect_rot(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::shapes::RectRotCommand;
    let new_cmd = RectRotCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    if app.drafting_settings.ortho_mode {
        app.drafting_settings.rect_suppressed_ortho = true;
        app.drafting_settings.ortho_mode = false;
    }
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RECT_ROT"],
    start_rect_rot
));

fn start_rect_cen(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::shapes::RectCenCommand;
    let new_cmd = RectCenCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    if app.drafting_settings.ortho_mode {
        app.drafting_settings.rect_suppressed_ortho = true;
        app.drafting_settings.ortho_mode = false;
    }
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["RECT_CEN"],
    start_rect_cen
));

fn start_poly_e(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::draw::shapes::PolyECommand;
    let new_cmd = if cmd == "_POLY_E_EDGE" {
        PolyECommand::at_first_endpoint()
    } else {
        PolyECommand::new()
    };
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POLY_E"],
    start_poly_e
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_POLY_E_EDGE"],
    start_poly_e
));

fn start_edge(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::face3d::FaceEdgeCommand;
    let faces = app.tabs[i]
        .scene
        .session.document
        .entities()
        .filter_map(|entity| match entity {
            document::EntityType::Face3D(face) => {
                Some((face.common.handle, face.as_ref().clone()))
            }
            _ => None,
        })
        .collect();
    let new_cmd = FaceEdgeCommand::new(faces);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["EDGE"],
    start_edge
));

/// 2D filled solid. Reached via SO / SOLID2D — the bare SOLID verb is
/// currently the shaded-display toggle (token collision tracked).
fn start_centerline(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::centerline::CenterLineCommand;
    let settings = app.tabs[i].scene.centerline_settings();
    let names = app.tabs[i].scene.session.layer_names_for_center();
    let new_cmd = CenterLineCommand::new(settings, names);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CENTERLINE"],
    start_centerline
));

fn start_centermark(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::dimcenter::CenterMarkCommand;
    let settings = app.tabs[i].scene.centerline_settings();
    let names = app.tabs[i].scene.session.layer_names_for_center();
    let new_cmd = CenterMarkCommand::new(settings, names);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CENTERMARK"],
    start_centermark
));

fn start_sketch(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::sketch::SketchCommand;
    let header = &app.tabs[i].scene.session.document.header;
    let new_cmd = SketchCommand::new(
        header.sketch_type,
        header.sketch_increment,
        header.sketch_tolerance,
    );
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SKETCH"],
    start_sketch
));

fn start_reverse(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::modify::reverse::ReverseCommand;
    if app.tabs[i].scene.session.selection_set.selected.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let selection = SelectObjectsCommand::new("REVERSE");
        app.command_line.push_info(&selection.prompt());
        app.tabs[i].active_cmd = Some(Box::new(selection));
    } else {
        let replacements = app.tabs[i]
            .scene
            .selected_entities()
            .into_iter()
            .filter(|(handle, _)| !app.tabs[i].scene.is_layer_locked(*handle))
            .filter_map(|(handle, entity)| {
                ReverseCommand::reversed(entity)
                    .map(|reversed| (handle, vec![reversed]))
            })
            .collect::<Vec<_>>();
        if !replacements.is_empty() {
            return Some(app.apply_cmd_result(
                crate::command::CmdResult::Edit(DocumentEdit::ReplaceMany(replacements, Vec::new())),
            ));
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REVERSE"],
    start_reverse
));

/// GAPCHECK steps through small openings between the loose ends
/// of the selected curves; it changes nothing.
fn start_gapcheck(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::manage::gapcheck::{curve_ends, GapCheckCommand};
    if app.tabs[i].scene.session.selection_set.selected.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let selection = SelectObjectsCommand::new("GAPCHECK");
        app.command_line.push_info(&selection.prompt());
        app.tabs[i].active_cmd = Some(Box::new(selection));
    } else {
        let ends = curve_ends(app.tabs[i].scene.selected_entities());
        let command = GapCheckCommand::new(ends);
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["GAPCHECK"],
    start_gapcheck
));

/// ── Modify commands ────────────────────────────────────────────
/// MOVE works from picked points, so it already relocates entities
/// in 3D; 3DMOVE is the same operation.
fn start_move(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("MOVE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::translate::MoveCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = MoveCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MOVE", "3DMOVE"],
    start_move
));

fn start_rotate(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ROTATE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::rotate::RotateCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = RotateCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ROTATE"],
    start_rotate
));

/// MOCORO: move, copy, rotate and scale from one repeating prompt. Objects on
/// locked layers are left out, as in MOVE.
fn start_mocoro(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("MOCORO");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::mocoro::MocoroCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = MocoroCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MOCORO"],
    start_mocoro
));

fn start_torient(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("TORIENT");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::torient::TorientCommand;
        let entities: Vec<_> = handles
            .iter()
            .filter_map(|&h| {
                app.tabs[i]
                    .scene
                    .session.document
                    .get_entity(h)
                    .cloned()
                    .map(|e| (h, e))
            })
            .collect();
        let cam_rot = app.tabs[i].scene.view_state.camera.borrow().rotation;
        let right = cam_rot * glam::Vec3::X;
        let view_twist = right.y.atan2(right.x) as f64;
        let new_cmd = TorientCommand::new(entities, view_twist);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TORIENT"],
    start_torient
));

fn start_point(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::draw::point::PointCommand;
    let new_cmd = if cmd == "MULTIPOINT" {
        PointCommand::multiple()
    } else {
        PointCommand::new()
    };
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POINT", "MULTIPOINT"],
    start_point
));

fn start_ellipse_center(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::ellipse::EllipseCommand;
    let pellipse = app.tabs[i]
        .scene
        .session.document
        .header
        .create_ellipse_as_polyline;
    crate::modules::draw::defaults::set_pellipse(pellipse);
    app.sync_iso_axes();
    let new_cmd = EllipseCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["ELLIPSE_CENTER"],
    start_ellipse_center
));

fn start_ellipse(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::ellipse::EllipseAxisCommand;
    let pellipse = app.tabs[i]
        .scene
        .session.document
        .header
        .create_ellipse_as_polyline;
    crate::modules::draw::defaults::set_pellipse(pellipse);
    app.sync_iso_axes();
    let new_cmd = EllipseAxisCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ELLIPSE", "ELLIPSE_AXIS"],
    start_ellipse
));

fn start_ellipse_arc(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::ellipse::EllipseArcCommand;
    let pellipse = app.tabs[i]
        .scene
        .session.document
        .header
        .create_ellipse_as_polyline;
    crate::modules::draw::defaults::set_pellipse(pellipse);
    app.sync_iso_axes();
    let new_cmd = EllipseArcCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ELLIPSE_ARC"],
    start_ellipse_arc
));

fn start_ellipse_iso(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::ellipse::EllipseIsoCommand;
    let pellipse = app.tabs[i]
        .scene
        .session.document
        .header
        .create_ellipse_as_polyline;
    crate::modules::draw::defaults::set_pellipse(pellipse);
    app.sync_iso_axes();
    let new_cmd = EllipseIsoCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["ELLIPSE_ISO"],
    start_ellipse_iso
));

impl OpenCADStudio {
    /// Hand the isometric drafting axes to the drawing commands (ELLIPSE
    /// Isocircle), after any change of the mode or the plane.
    pub(crate) fn sync_iso_axes(&self) {
        crate::modules::draw::defaults::set_iso_axes(
            self.prefs
                .isometric_drafting
                .then(|| self.prefs.iso_plane.angles()),
        );
    }
}

fn start_spline(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::draw::spline::SplineCommand;
    let new_cmd = if cmd == "SPLINECV" {
        SplineCommand::control_vertices()
    } else {
        SplineCommand::new()
    }
    .with_document(&app.tabs[i].scene.session.document);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SPLINE", "SPLINECV"],
    start_spline
));

fn start_mirror(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("MIRROR");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::mirror::MirrorCommand;
        let (wires, text_ghosts) = app.tabs[i].scene.mirror_preview_parts(&handles);
        let mirror_text = app.tabs[i].scene.session.document.header.mirror_text;
        let new_cmd = MirrorCommand::new(handles, wires, text_ghosts, mirror_text);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MIRROR"],
    start_mirror
));

fn start_erase(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    // A selected Block Editor parameter/action erases like Delete.
    if app.tabs[i].selected_authoring.is_some()
        && app.tabs[i].scene.session.selection_set.selected.is_empty()
    {
        return Some(app.update(Message::SelectionEdit(SelectionEditMsg::DeleteSelected)));
    }
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("ERASE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        // Erasing an associative hatch drops its link to its boundary.
        let associative_hatch = handles.iter().any(|h| {
            matches!(
                app.tabs[i].scene.session.document.get_entity(*h),
                Some(document::EntityType::Hatch(hatch)) if hatch.is_associative
            )
        });
        app.erase_selected_handles(i, &handles);
        if associative_hatch {
            app.command_line
                .push_output(&crate::tr!("hatch-cmd", "associativity-removed"));
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ERASE"],
    start_erase
));

fn start_shell(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::shell_cmd::ShellCommand;
    let selected = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter(|handle| !app.tabs[i].scene.is_layer_locked(*handle))
        .filter(|handle| {
            matches!(
                app.tabs[i].scene.session.document.get_entity(*handle),
                Some(document::EntityType::Solid3D(_))
            )
        })
        .collect::<Vec<_>>();
    // `then_some` evaluates its argument eagerly: indexing an empty
    // selection here crashed the app when SHELL was started with
    // nothing selected.
    let target = match selected.as_slice() {
        [handle] => Some(*handle),
        _ => None,
    };
    let new_cmd = ShellCommand::direct(target);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SHELL"],
    start_shell
));

fn start_xedges(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::solidedit_cmd::ExtractEdgesCommand;
    let selected = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(handle, entity)| (handle, entity.clone()))
        .collect();
    let new_cmd = ExtractEdgesCommand::new(selected);
    if let Some(result) = new_cmd.ready() {
        return Some(app.apply_cmd_result(result));
    }
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["XEDGES"],
    start_xedges
));

/// ── Solid booleans ─────────────────────────────────────────────
fn start_union(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::boolean_cmd::BoolOp;
    if app.union_ready() {
        return Some(app.solid_boolean(BoolOp::Union));
    }
    use crate::modules::draw::select::SelectObjectsCommand;
    let selection = SelectObjectsCommand::plain("UNION", "UNIONAPPLY");
    app.command_line.push_info(&selection.prompt());
    app.tabs[i].active_cmd = Some(Box::new(selection));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["UNION"],
    start_union
));

fn start_unionapply(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    use crate::modules::model::boolean_cmd::BoolOp;
    Some(app.solid_boolean(BoolOp::Union))
}

inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["UNIONAPPLY"],
    start_unionapply
));

fn start_intersect(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::model::boolean_cmd::BoolOp;
    if !app.intersect_ready() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let selection = SelectObjectsCommand::new(cmd);
        app.command_line.push_info(&selection.prompt());
        app.tabs[i].active_cmd = Some(Box::new(selection));
    } else {
        return Some(app.solid_boolean(BoolOp::Intersect));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["INTERSECT"],
    start_intersect
));

fn start_subtract(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::boolean_cmd::SubtractCommand;
    let (bases, bases_have_mesh) = {
        let scene = &app.tabs[i].scene;
        let bases = scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| !scene.is_layer_locked(*handle))
            .filter(|handle| {
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(
                        document::EntityType::Solid3D(_)
                            | document::EntityType::Region(_)
                            | document::EntityType::Surface(_)
                            | document::EntityType::Mesh(_)
                            | document::EntityType::PolygonMesh(_)
                            | document::EntityType::PolyfaceMesh(_)
                    )
                )
            })
            .collect::<Vec<_>>();
        let bases_have_mesh = bases.iter().any(|handle| {
            matches!(
                scene.session.document.get_entity(*handle),
                Some(
                    document::EntityType::Mesh(_)
                        | document::EntityType::PolygonMesh(_)
                        | document::EntityType::PolyfaceMesh(_)
                )
            )
        });
        (bases, bases_have_mesh)
    };
    app.tabs[i].scene.session.deselect_all();
    let subtract = SubtractCommand::new(bases, bases_have_mesh);
    app.command_line.push_info(&subtract.prompt());
    app.tabs[i].active_cmd = Some(Box::new(subtract));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SUBTRACT"],
    start_subtract
));

/// SECTIONCULL — erase what lies outside a section object.
fn start_sectioncull(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.section_cull())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SECTIONCULL"],
    start_sectioncull
));

/// INTERFERE — non-destructive intersect: solid from the overlap.
fn start_interfere(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.solid_interfere())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["INTERFERE"],
    start_interfere
));

/// FLATSHOT — flatten the selected solid's edges to 2D lines at Z=0.
fn start_flatshot(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.solid_flatshot())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["FLATSHOT"],
    start_flatshot
));

fn start_polysolid(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::polysolid_cmd::PolysolidCommand;
    let preselected = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .find(|(_, entity)| {
            matches!(
                entity,
                document::EntityType::Line(_)
                    | document::EntityType::Arc(_)
                    | document::EntityType::Circle(_)
                    | document::EntityType::Ellipse(_)
                    | document::EntityType::LwPolyline(_)
                    | document::EntityType::Spline(_)
            )
        })
        .map(|(handle, entity)| (handle, entity.clone()));
    let c = PolysolidCommand::new(preselected);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["POLYSOLID"],
    start_polysolid
));

/// SPLINEFIT — fit a smooth spline through the selected polyline's points.
fn start_splinefit(app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(app.fit_spline())
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SPLINEFIT", "FITSPLINE"],
    start_splinefit
));

fn start_sectionplane(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::sectionplane_cmd::SectionPlaneCommand;
    let (bounds, next_name) = {
        let scene = &mut app.tabs[i].scene;
        let solid_handles = scene
            .session.document
            .entities()
            .filter_map(|entity| {
                matches!(
                    entity,
                    document::EntityType::Solid3D(_)
                        | document::EntityType::Surface(_)
                        | document::EntityType::Region(_)
                        | document::EntityType::Body(_)
                )
                .then_some(entity.common().handle)
            })
            .collect::<Vec<_>>();
        scene.restore_solid_models(&solid_handles);
        let bounds = solid_handles
            .iter()
            .filter_map(|handle| scene.models.solid_models.get(handle))
            .filter_map(crate::scene::model::solid_model::extent)
            .fold(None::<(glam::DVec3, glam::DVec3)>, |bounds, (low, high)| {
                let low = glam::DVec3::from_array(low);
                let high = glam::DVec3::from_array(high);
                Some(match bounds {
                    None => (low, high),
                    Some((min, max)) => (min.min(low), max.max(high)),
                })
            });
        let next_name = scene
            .session.document
            .entities()
            .filter_map(|entity| {
                let document::EntityType::Extended(extended) = entity else {
                    return None;
                };
                let document::entities::ExtendedEntityData::SectionObject(data) =
                    &extended.data
                else {
                    return None;
                };
                data.name
                    .strip_prefix("Section Plane (")
                    .and_then(|name| name.strip_suffix(')'))
                    .and_then(|name| name.parse::<usize>().ok())
            })
            .max()
            .unwrap_or(0)
            + 1;
        (bounds, next_name)
    };
    let command = SectionPlaneCommand::new(bounds, next_name);
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SECTIONPLANE"],
    start_sectionplane
));

/// ── Annotate commands ──────────────────────────────────────────
fn start_text(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::text::TextCommand;
    let (defaults, styles, annotation_multiplier) = {
        let scene = &app.tabs[i].scene;
        let annotation_multiplier = scene.creation_annotation_multiplier();
        let defaults =
            crate::scene::creation_style::current_text_defaults(&scene.session.document);
        let styles = scene.session.document.text_styles.iter().cloned().collect();
        (defaults, styles, annotation_multiplier)
    };
    let new_cmd = TextCommand::with_defaults(
        defaults,
        styles,
        annotation_multiplier,
        app.tabs[i].id,
    );
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TEXT"],
    start_text
));

fn start_ddedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::ddedit::DdeditCommand;
    // A single text entity already selected opens its in-place
    // editor directly; otherwise prompt for a pick.
    let sel = app.tabs[i].scene.selected_entities();
    let editable = (sel.len() == 1).then(|| sel[0].0).filter(|h| {
        app.tabs[i].scene.session.document.get_entity(*h).is_some_and(|e| {
            super::super::text_inline::read_text_field(e).is_some()
                || matches!(e, document::EntityType::Leader(_))
        })
    });
    if let Some(h) = editable {
        return Some(app.begin_text_edit(h));
    }
    if sel.len() == 1 {
        app.command_line
            .push_error(crate::t!("DDEDIT: selected entity is not text.").as_ref());
    } else {
        let cmd = DdeditCommand::new();
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["DDEDIT"],
    start_ddedit
));

fn start_mtext(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::mtext::MTextCommand;
    let height = crate::scene::creation_style::current_text_defaults(
        &app.tabs[i].scene.session.document,
    )
    .height;
    let style = app.tabs[i]
        .scene
        .session.document
        .header
        .current_text_style_name
        .clone();
    // An annotative style's default height is on paper; the editor
    // and the entity work in the model height of this scale.
    let height = if crate::scene::annotative::text_style_is_annotative(
        &app.tabs[i].scene.session.document,
        &style,
    ) {
        height * app.tabs[i].scene.creation_annotation_multiplier()
    } else {
        height
    };
    let annotative = crate::scene::annotative::text_style_is_annotative(
        &app.tabs[i].scene.session.document,
        &style,
    );
    let new_cmd =
        MTextCommand::with_defaults(height, style).with_annotative(annotative);
    // -MTEXT (scripts, LISP) reads its text on the command line.
    let new_cmd = if app.hatch_ui.hatch_dash_start { new_cmd.with_typed_text() } else { new_cmd };
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["MTEXT"],
    start_mtext
));

fn start_textedit(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::textedit::TexteditCommand;
    let mode_str = if app.prefs.texteditmode {
        "Single"
    } else {
        "Multiple"
    };
    app.command_line
        .push_output(crate::tf!("Current settings: Edit mode = {}", mode_str).as_ref());
    let new_cmd = TexteditCommand::new(app.prefs.texteditmode);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TEXTEDIT", "TEDIT"],
    start_textedit
));

/// WIPEOUT's Frames option: a new mode regenerates twice (the
/// reference prints it twice); the current mode changes nothing.
fn start_wipeout_frames_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let mode = cmd["_WIPEOUT_FRAMES ".len()..]
        .trim()
        .parse::<i16>()
        .unwrap_or(1);
    let current = crate::modules::draw::draw::wipeout::wipeout_frame_mode(
        &app.tabs[i].scene.session.document,
    );
    if mode != current {
        let task = app.dispatch_command(&format!("WIPEOUTFRAME {mode}"));
        app.command_line
            .push_output(crate::t!("Regenerating model.").as_ref());
        return Some(task);
    }
    Some(Task::none())
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "_WIPEOUT_FRAMES ",
    start: start_wipeout_frames_args,
});

/// `ATTDISP <mode>`; the ATTMODE commands start it too.
pub(super) fn start_attdisp_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let cmd = command_text;
    let mode = match cmd[8..].trim().to_ascii_uppercase().as_str() {
        "OFF" => 0,
        "ON" => 2,
        "NORMAL" | "N" => 1,
        _ => {
            app.command_line.push_rejection("Invalid option keyword.");
            return Some(Task::none());
        }
    };
    if app.tabs[i].scene.session.document.header.attribute_visibility != mode {
        app.push_undo_snapshot(i, "ATTDISP");
        app.tabs[i].scene.session.document.header.attribute_visibility = mode;
        app.tabs[i].dirty = true;
        app.tabs[i].scene.bump_geometry();
    }
    app.command_line.push_output("Regenerating model.");
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ATTDISP ",
    start: start_attdisp_args,
});

/// `FILL ON` / `FILL OFF` sets FILLMODE, `FILL TOGGLE` (the menu) the other one.
fn start_fill_args(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
) -> Option<Task<Message>> {
    let current = app.tabs[i].scene.session.document.header.fill_mode;
    let on = match command_text[5..].trim().to_ascii_uppercase().as_str() {
        "ON" | "1" => true,
        "OFF" | "0" => false,
        "TOGGLE" | "T" => !current,
        _ => {
            app.command_line.push_rejection("Invalid option keyword.");
            return Some(Task::none());
        }
    };
    if on != current {
        app.push_undo_snapshot(i, "FILL");
        app.tabs[i].scene.session.document.header.fill_mode = on;
        app.tabs[i].dirty = true;
        app.tabs[i].scene.bump_geometry();
    }
    app.command_line
        .push_output(&format!("FILLMODE = {}", on as u8));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "FILL ",
    start: start_fill_args,
});

inventory::submit!(crate::command::CommandStart::new(&["FILL"], || {
    Box::new(crate::command::KeywordCommand::new(
        "FILL",
        "FILL  [On / Off / Toggle]:",
        vec![("On", "ON", None), ("Off", "OFF", None), ("Toggle", "TOGGLE", None)],
    ))
}));

fn start_section_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<String> = cmd
        .split_whitespace()
        .skip(1)
        .map(|s| s.to_uppercase())
        .collect();
    let (axis, val_idx) = match parts.first().map(String::as_str) {
        Some("X") => (0, 1),
        Some("Y") => (1, 1),
        Some("Z") => (2, 1),
        _ => (2, 0),
    };
    match parts
        .get(val_idx)
        .and_then(|s| crate::entities::common::parse_length(s))
    {
        Some(v) => return Some(app.solid_section(axis, v)),
        None => app.command_line.push_error(
            crate::t!(
                "Usage: SECTION [X|Y|Z] <value>   (cross-sections the selected solid)"
            )
            .as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SECTION ",
    start: start_section_args,
});

fn start_wipeout_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::draw::draw::wipeout::WipeoutCommand;
    let args = cmd
        .split_once(' ')
        .map(|(_, r)| r.trim().to_uppercase())
        .unwrap_or_default();
    let wo_cmd = match args.as_str() {
        "P" | "POLYLINE" => WipeoutCommand::new_polyline(),
        "R" | "RECTANGULAR" => WipeoutCommand::new_rectangular(),
        _ => WipeoutCommand::new_polygonal(
            crate::modules::draw::draw::wipeout::wipeout_frame_mode(
                &app.tabs[i].scene.session.document,
            ),
        ),
    };
    app.command_line.push_info(&wo_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(wo_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["WIPEOUT"],
    start_wipeout_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "WIPEOUT ",
    start: start_wipeout_args,
});

/// SOLIDEDIT, and the ribbon's `SOLIDEDIT FACE EXTRUDE` style
/// entries that start it at one of its options.
fn start_solidedit_args(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::model::solidedit_cmd::SolidEditCommand;
    let new_cmd = SolidEditCommand::new()
        .with_options(cmd.strip_prefix("SOLIDEDIT").unwrap_or_default());
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SOLIDEDIT"],
    start_solidedit_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SOLIDEDIT ",
    start: start_solidedit_args,
});

/// PYRAMID <radius> <height> [sides] keeps the direct numeric form.
fn start_pyramid_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // Tokens that are no length (a typed point) are skipped, as before.
    let nums: Vec<f64> = cmd
        .split_whitespace()
        .skip(1)
        .filter_map(crate::entities::common::parse_length)
        .collect();
    if nums.len() >= 2 && nums[0] > 0.0 && nums[1] > 0.0 {
        let sides = nums.get(2).map(|s| *s as usize).unwrap_or(4);
        return Some(app.solid_pyramid(nums[0], nums[1], sides));
    }
    app.command_line.push_error(
        crate::t!("Usage: PYRAMID <radius> <height> [sides]   (default 4 sides)")
            .as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PYRAMID ",
    start: start_pyramid_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "PYR ",
    start: start_pyramid_args,
});

fn start_3dmirror_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<String> = cmd
        .split_whitespace()
        .skip(1)
        .map(|s| s.to_uppercase())
        .collect();
    let axis = match parts.first().map(String::as_str) {
        Some("X") => 0,
        Some("Y") => 1,
        Some("Z") => 2,
        _ => {
            app.command_line.push_error(
                crate::t!("Usage: 3DMIRROR [X|Y|Z]   (mirrors the selected solid across that plane)").as_ref(),
            );
            return None;
        }
    };
    Some(app.solid_mirror3d(axis))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "3DMIRROR ",
    start: start_3dmirror_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "MIRROR3D ",
    start: start_3dmirror_args,
});

fn start_3drotate_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<String> = cmd
        .split_whitespace()
        .skip(1)
        .map(|s| s.to_uppercase())
        .collect();
    let axis = match parts.first().map(String::as_str) {
        Some("X") => 0,
        Some("Y") => 1,
        _ => 2,
    };
    // In degrees, as the rotation takes it.
    let angle: Option<f64> = parts
        .iter()
        .find_map(|s| crate::entities::common::parse_angle(s))
        .map(f64::to_degrees);
    match angle {
        Some(a) => return Some(app.solid_rotate3d(axis, a)),
        None => app.command_line.push_error(
            crate::t!("Usage: 3DROTATE [X|Y|Z] <angle>   (rotates the selected solid)")
                .as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "3DROTATE ",
    start: start_3drotate_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ROTATE3D ",
    start: start_3drotate_args,
});

fn start_slice_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let parts: Vec<String> = cmd
        .split_whitespace()
        .skip(1)
        .map(|s| s.to_uppercase())
        .collect();
    let (axis, val_idx) = match parts.first().map(String::as_str) {
        Some("X") => (0, 1),
        Some("Y") => (1, 1),
        Some("Z") => (2, 1),
        _ => (2, 0), // default Z plane
    };
    let value: Option<f64> = parts.get(val_idx).and_then(|s| s.parse().ok());
    let keep_low = !parts.iter().any(|s| s == "TOP");
    match value {
        Some(v) => {
            // Each world axis with the two after it as the plane's own axes.
            let (origin, x_axis, y_axis, normal) = match axis {
                0 => ([v, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
                1 => ([0.0, v, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
                _ => ([0.0, 0.0, v], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
            };
            let plane = ocs_geom::space::Plane { origin, x_axis, y_axis };
            let side = glam::DVec3::from_array(origin)
                + glam::DVec3::from_array(normal) * if keep_low { -1.0 } else { 1.0 };
            return Some(app.slice_selected(plane, Some(side)));
        }
        None => app.command_line.push_error(
            crate::t!(
                "Usage: SLICE [X|Y|Z] <value> [TOP|BOTTOM]   (cuts the selected solid)"
            )
            .as_ref(),
        ),
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SLICE ",
    start: start_slice_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "SL ",
    start: start_slice_args,
});

/// ATTDISP sets ATTMODE: 0 hides every attribute, 1 shows the
/// visible ones, 2 shows them all. The definitions are not touched.
fn start_attdisp(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let command = crate::modules::draw::draw::attdef::AttdispCommand::new(
        app.tabs[i].scene.session.document.header.attribute_visibility,
    );
    app.command_line.push_info(&command.prompt());
    app.tabs[i].active_cmd = Some(Box::new(command));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ATTDISP"],
    start_attdisp
));

fn start_circle(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::circle::CircleCommand;
    let new_cmd = CircleCommand::new();
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CIRCLE"],
    start_circle
));

fn start_box(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    use crate::modules::model::primitive_cmd::PrimitiveCommand;
    let new_cmd = PrimitiveCommand::new(cmd);
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["BOX", "WEDGE", "CONE", "SPHERE", "PYRAMID", "PYR", "TORUS"],
    start_box
));

/// REGION — convert exact closed planar profiles into regions.
fn start_region(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    if app.tabs[i].scene.selected_entities().is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let command = SelectObjectsCommand::new("REGION");
        app.command_line.push_info(&command.prompt());
        app.tabs[i].active_cmd = Some(Box::new(command));
        return Some(iced::Task::none());
    }
    use document::entities::Region;
    use document::types::Vector3;
    let mut regions = Vec::new();
    let mut sources = Vec::new();
    for (handle, e) in app.tabs[i].scene.selected_entities().iter() {
        if !matches!(e, document::EntityType::Region(_)) {
            let Some((plane, loops, true)) =
                crate::scene::model::presspull_model::profile_geometry(e)
            else {
                continue;
            };
            let Some(body) = ocs_solid::model::planar_region(plane, &loops) else {
                continue;
            };
            let mut region = Region::new();
            region.point_of_reference =
                Vector3::new(plane.origin[0], plane.origin[1], plane.origin[2]);
            region.common.layer = app.tabs[i].active_layer.clone();
            regions.push((region, body));
            sources.push(*handle);
        }
    }
    // Open inputs must share one geometric plane, independently of the UCS.
    let open_curves: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .iter()
        .filter(|(handle, _)| !sources.contains(handle))
        .filter_map(|(_, entity)| crate::entities::curve::entity_curve(entity))
        .collect();
    let open_plane = ocs_geom::space::common_curve_plane(&open_curves, 1.0e-6);
    let open_plane_rejected = !open_curves.is_empty() && open_plane.is_none();
    if let Some(plane) = open_plane {
        let working_plane = crate::command::WorkingPlane::new(
            glam::DVec3::from_array(plane.origin),
            glam::DVec3::from_array(plane.x_axis),
            glam::DVec3::from_array(plane.y_axis),
        );
        let selected_handles: rustc_hash::FxHashSet<_> = app.tabs[i]
            .scene
            .selected_entities()
            .iter()
            .map(|(handle, _)| *handle)
            .collect();
        let mut boundary_sources = app.tabs[i]
            .scene
            .boundary_sources_on_plane(working_plane, 1.0e-6);
        boundary_sources.retain(|handle, _| {
            selected_handles.contains(handle) && !sources.contains(handle)
        });
        for ring in crate::scene::boundary_faces(&boundary_sources, 1.0e-6) {
            let paths = crate::scene::exact_hatch_paths(
                std::slice::from_ref(&ring),
                &[true],
                &boundary_sources,
                1.0e-6,
            );
            let Some(path) = paths.first() else {
                continue;
            };
            let Some(curves) = path
                .edges
                .iter()
                .map(crate::entities::hatch::edge_curve)
                .collect::<Option<Vec<_>>>()
            else {
                continue;
            };
            let Some(body) = ocs_solid::model::planar_region(plane, &[curves]) else {
                continue;
            };
            let mut region = Region::new();
            region.point_of_reference =
                Vector3::new(plane.origin[0], plane.origin[1], plane.origin[2]);
            region.common.layer = app.tabs[i].active_layer.clone();
            regions.push((region, body));
            sources.extend(crate::scene::ring_source_handles(&ring, &boundary_sources));
        }
    } else if open_plane_rejected {
        app.command_line.push_error(
            "REGION: open objects must form coplanar, noncollinear boundaries.",
        );
    }
    if regions.is_empty() {
        if !open_plane_rejected {
            app.command_line.push_error(
                "REGION: select closed planar profiles or connected coplanar edges.",
            );
        }
    } else {
        app.push_undo_snapshot(i, "REGION");
        let count = regions.len();
        let mut created = Vec::with_capacity(count);
        for (region, body) in regions {
            let handle = app.add_region_model(region, body);
            if handle.is_null() {
                app.tabs[i].scene.rollback_new_entities(&created);
                app.discard_last_undo_entry(i);
                return Some(iced::Task::none());
            }
            created.push(handle);
        }
        if app.prefs.delete_objects != 0 {
            sources.sort_by_key(|handle| handle.value());
            sources.dedup();
            app.tabs[i].scene.erase_entities(&sources);
            app.refresh_properties();
        }
        // The command consumes the selection, kept sources included.
        app.tabs[i].scene.session.deselect_all();
        app.refresh_properties();
        app.tabs[i].dirty = true;
        app.command_line
            .push_output(crate::tf!("REGION: created {count} region(s).").as_ref());
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["REGION", "REG"],
    start_region
));

/// SECTION [X|Y|Z] <value> — draw the cross-section outline of the solid.
fn start_section(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::command::SelectThenKeywordCommand;
    let has_sel = !app.tabs[i].scene.selected_entities().is_empty();
    let c = SelectThenKeywordCommand::new(
        "SECTION",
        "SECTION  cutting-plane axis  [X / Y / Z]:",
        vec![
            ("X", "X", Some("SECTION  offset along X:")),
            ("Y", "Y", Some("SECTION  offset along Y:")),
            ("Z", "Z", Some("SECTION  offset along Z:")),
        ],
        has_sel,
    );
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SECTION"],
    start_section
));

/// 3DMIRROR — mirror any objects across a plane in space.
fn start_3dmirror(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("3DMIRROR");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::mirror3d::Mirror3dCommand;
        let (wires, text_ghosts) = app.tabs[i].scene.mirror_preview_parts(&handles);
        let mirror_text = app.tabs[i].scene.session.document.header.mirror_text;
        let new_cmd = Mirror3dCommand::new(handles, wires, text_ghosts, mirror_text);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["3DMIRROR", "MIRROR3D"],
    start_3dmirror
));

/// 3DROTATE [X|Y|Z] <angle> — rotate the selected solid about an axis.
/// 3DROTATE — any objects about an axis through a base point.
fn start_3drotate(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("3DROTATE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::rotate::RotateCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = RotateCommand::new_3d(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["3DROTATE", "ROTATE3D"],
    start_3drotate
));

fn start_slice(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::model::slice_cmd::SliceCommand;
    let (targets, centre, radius, view_normal) = {
        let scene = &mut app.tabs[i].scene;
        let mut targets = scene
            .selected_handles_in_order()
            .into_iter()
            .filter(|handle| !scene.is_layer_locked(*handle))
            .filter(|handle| {
                matches!(
                    scene.session.document.get_entity(*handle),
                    Some(
                        document::EntityType::Solid3D(_)
                            | document::EntityType::Surface(_)
                            | document::EntityType::Mesh(_)
                            | document::EntityType::PolygonMesh(_)
                            | document::EntityType::PolyfaceMesh(_)
                    )
                )
            })
            .collect::<Vec<_>>();
        scene.restore_solid_models(&targets);
        let mesh_extent = |handle: &document::Handle| {
            let entity = scene.session.document.get_entity(*handle)?;
            let (vertices, _) = crate::entities::mesh::mesh_polygons(entity)?;
            vertices.iter().fold(None, |bounds, point| {
                let (mut min, mut max) = bounds.unwrap_or((*point, *point));
                for axis in 0..3 {
                    min[axis] = f64::min(min[axis], point[axis]);
                    max[axis] = f64::max(max[axis], point[axis]);
                }
                Some((min, max))
            })
        };
        targets.retain(|handle| {
            scene.models.solid_models.contains_key(handle) || mesh_extent(handle).is_some()
        });
        let bounds = targets
            .iter()
            .filter_map(|handle| match scene.models.solid_models.get(handle) {
                Some(body) => crate::scene::model::solid_model::extent(body),
                None => mesh_extent(handle),
            })
            .fold(None::<([f64; 3], [f64; 3])>, |bounds, (low, high)| {
                Some(match bounds {
                    None => (low, high),
                    Some((mut min, mut max)) => {
                        for axis in 0..3 {
                            min[axis] = min[axis].min(low[axis]);
                            max[axis] = max[axis].max(high[axis]);
                        }
                        (min, max)
                    }
                })
            });
        let (centre, radius) =
            bounds.map_or((glam::DVec3::ZERO, 10.0), |(min, max)| {
                let min = glam::DVec3::from_array(min);
                let max = glam::DVec3::from_array(max);
                ((min + max) * 0.5, (max - min).length().max(2.0) * 0.65)
            });
        (targets, centre, radius, scene.active_gaze_dir().as_dvec3())
    };
    let c = SliceCommand::new(targets, view_normal, centre, radius);
    app.command_line.push_info(&c.prompt());
    app.tabs[i].active_cmd = Some(Box::new(c));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SLICE", "SL"],
    start_slice
));

fn start_texteditmode(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::annotate::textedit::TexteditmodeCommand;
    let cmd = TexteditmodeCommand::new(app.prefs.texteditmode);
    app.command_line.push_info(&cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["TEXTEDITMODE"],
    start_texteditmode
));

/// MEASUREGEOM as `new_cmd`: with its options, or at one of them.
fn start_measuregeom(
    app: &mut OpenCADStudio,
    command_text: &str,
    i: usize,
    new_cmd: MeasureGeomCommand,
) -> Option<Task<Message>> {
    app.command_line.push_info(&new_cmd.prompt());
    app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(&["MEASUREGEOM"], |app, cmd, i| {
    // A first arc or length segment leaves where the drawing's last line or
    // arc ended.
    let direction = app.point_input.cont_anchor.map(|(_, direction)| direction);
    start_measuregeom(app, cmd, i, MeasureGeomCommand::new().with_last_direction(direction))
}));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["MEASURERADIUS"], |app, cmd, i| {
    start_measuregeom(app, cmd, i, MeasureGeomCommand::radius())
}));
inventory::submit!(crate::app::commands::AppCommandStart::new(&["MEASUREANGLE"], |app, cmd, i| {
    start_measuregeom(app, cmd, i, MeasureGeomCommand::angle())
}));

fn start_copy(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("COPY");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::copy::CopyCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = CopyCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["COPY"],
    start_copy
));

fn start_centerreset(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // They work on the preselected centre objects, or ask for them.
    if cmd == "CENTERRESET" && !app.has_selected_center_object(i) {
        app.start_center_object_select(cmd, i);
        return Some(app.finish_dispatch(cmd));
    }
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter(|handle| app.tabs[i].scene.is_center_object(*handle))
        .collect();
    app.tabs[i].scene.session.deselect_all();
    // An empty selection ends the command without a report.
    if handles.is_empty() {
        return Some(app.finish_dispatch(cmd));
    }
    app.push_undo_snapshot(i, "CENTERRESET");
    let count = app.tabs[i].scene.reset_centerlines(&handles)
        + app.tabs[i].scene.reset_center_marks(&handles);
    if count > 0 {
        app.tabs[i].dirty = true;
    }
    app.command_line.push_output(&crate::tr!(
        "center-cmd",
        "reset-done",
        count = count
    ));
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CENTERRESET"],
    start_centerreset
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_CENTERRESET_APPLY"],
    start_centerreset
));

fn start_centerdisassociate(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    // They work on the preselected centre objects, or ask for them.
    if cmd == "CENTERDISASSOCIATE" && !app.has_selected_center_object(i) {
        app.start_center_object_select(cmd, i);
        return Some(app.finish_dispatch(cmd));
    }
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_handles_in_order()
        .into_iter()
        .filter(|handle| app.tabs[i].scene.is_center_object(*handle))
        .collect();
    app.tabs[i].scene.session.deselect_all();
    if handles.is_empty() {
        return Some(app.finish_dispatch(cmd));
    }
    let was_associated: Vec<(bool, bool)> = handles
        .iter()
        .filter_map(|handle| app.tabs[i].scene.session.center_object_state(*handle))
        .collect();
    app.push_undo_snapshot(i, "CENTERDISASSOCIATE");
    let count = app.tabs[i]
        .scene
        .set_centerline_association(&handles, false)
        + app.tabs[i]
            .scene
            .set_center_mark_association(&handles, false);
    if count > 0 {
        app.tabs[i].dirty = true;
    }
    app.command_line.push_output(&crate::tr!(
        "center-cmd",
        "disassociate-done",
        count = count
    ));
    for (mark, associated) in was_associated {
        if associated {
            app.command_line.push_output(&if mark {
                crate::tr!("center-cmd", "mark-disassociated")
            } else {
                crate::tr!("center-cmd", "line-disassociated")
            });
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["CENTERDISASSOCIATE"],
    start_centerdisassociate
));
inventory::submit!(crate::app::commands::AppCommandStart::internal(
    &["_CENTERDISASSOCIATE_APPLY"],
    start_centerdisassociate
));

fn start_scale(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    let handles: Vec<_> = app.tabs[i]
        .scene
        .selected_entities()
        .into_iter()
        .map(|(h, _)| h)
        .collect();
    if handles.is_empty() {
        use crate::modules::draw::select::SelectObjectsCommand;
        let cmd = SelectObjectsCommand::new("SCALE");
        app.command_line.push_info(&cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(cmd));
    } else {
        use crate::modules::draw::modify::scale::ScaleCommand;
        let wires = app.tabs[i].scene.wire_models_for(&handles);
        let new_cmd = ScaleCommand::new(handles, wires);
        app.command_line.push_info(&new_cmd.prompt());
        app.tabs[i].active_cmd = Some(Box::new(new_cmd));
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["SCALE"],
    start_scale
));

fn start_arc_cont(app: &mut OpenCADStudio, command_text: &str, i: usize) -> Option<Task<Message>> {
    use crate::modules::draw::draw::arc::{continue_anchor, ArcContCommand};
    // Prefer the anchor recorded when the last line/arc was drawn (it
    // knows the true drawing-end tangent); otherwise fall back to the
    // last line/arc found in the document (e.g. after a file load).
    let seed = app.point_input.cont_anchor.or_else(|| {
        app.tabs[i]
            .scene
            .session.document
            .entities()
            .filter_map(|e| continue_anchor(e, None))
            .last()
    });
    match seed {
        Some((s, tangent)) => {
            app.point_input.last_point = Some(s);
            let new_cmd = ArcContCommand::new(s, tangent);
            app.command_line.push_info(&new_cmd.prompt());
            app.tabs[i].active_cmd = Some(Box::new(new_cmd));
        }
        None => {
            app.command_line.push_info(
                crate::t!("ARC Continue  No previous line or arc to continue.")
                    .as_ref(),
            );
        }
    }
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["ARC_CONT"],
    start_arc_cont
));

/// 3DALIGN <18 numbers> — align the selected solid by 3 source→3 dest points.
fn start_3dalign_args(app: &mut OpenCADStudio, command_text: &str, _i: usize) -> Option<Task<Message>> {
    let cmd = command_text;
    let n: Vec<f64> = cmd
        .split_whitespace()
        .skip(1)
        // Points may be typed as `x,y,z` too.
        .flat_map(|word| word.split(','))
        .filter_map(crate::entities::common::parse_length)
        .collect();
    if n.len() >= 18 {
        let src = [[n[0], n[1], n[2]], [n[3], n[4], n[5]], [n[6], n[7], n[8]]];
        let dst = [
            [n[9], n[10], n[11]],
            [n[12], n[13], n[14]],
            [n[15], n[16], n[17]],
        ];
        return Some(app.solid_align3d(src, dst));
    }
    app.command_line.push_error(
        crate::t!("Usage: 3DALIGN <sx1 sy1 sz1 … sx3 sy3 sz3  dx1 dy1 dz1 … dx3 dy3 dz3>  (18 numbers: 3 source then 3 destination points)").as_ref(),
    );
    Some(app.finish_dispatch(command_text))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["3DALIGN", "ALIGN3D"],
    start_3dalign_args
));

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "3DALIGN ",
    start: start_3dalign_args,
});

inventory::submit!(crate::app::commands::AppCommandPrefix {
    prefix: "ALIGN3D ",
    start: start_3dalign_args,
});

fn start_imageembed_args(_app: &mut OpenCADStudio, _command_text: &str, _i: usize) -> Option<Task<Message>> {
    Some(Task::done(Message::Image(ImageMsg::EmbedPick)))
}

inventory::submit!(crate::app::commands::AppCommandStart::new(
    &["IMAGEEMBED"],
    start_imageembed_args
));
